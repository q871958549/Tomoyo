//! SQLite-free `(mtime, len)`-cached scanner for the Unified Local Knowledge Hub.
//!
//! Aggregates:
//! 1. Local Markdown/Text notes (`notes/*.md` & `*.txt`)
//! 2. Pinned / tagged clipboard mirror (`pinned_clips.json`)
//! 3. Snippets (`snippets.toml`)
//! 4. Workflows (`flows.toml`)

use serde::Deserialize;
use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;
use tomoyo_core::{
    data_dir, flows_file_path, load_or_init_snippets_at, sanitize_workflows, snippets_file_path,
    sync_root_dir, IndexedText, WorkflowDef,
};

const MAX_NOTES_FILES: usize = 128;
const MAX_NOTE_READ_BYTES: u64 = 128 * 1024;
const MAX_CLIP_MIRROR_ITEMS: usize = 64;
const MAX_PREVIEW_CHARS: usize = 2_400;

#[derive(Debug, Clone)]
pub(crate) struct HubPaths {
    pub notes_dirs: Vec<PathBuf>,
    pub pinned_clips_path: PathBuf,
    pub snippets_path: PathBuf,
    pub flows_path: PathBuf,
}

impl HubPaths {
    pub(crate) fn from_env() -> Self {
        let mut notes_dirs = Vec::new();
        if let Ok(custom) = std::env::var("TOMOYO_NOTES_DIR")
            && !custom.trim().is_empty()
        {
            notes_dirs.push(PathBuf::from(custom.trim()));
        } else {
            let sync_notes = sync_root_dir().join("notes");
            let data_notes = data_dir().join("notes");
            if sync_notes.is_dir() {
                notes_dirs.push(sync_notes.clone());
            }
            if data_notes != sync_notes && data_notes.is_dir() {
                notes_dirs.push(data_notes);
            }
            if notes_dirs.is_empty() {
                notes_dirs.push(sync_notes);
            }
        }
        Self {
            notes_dirs,
            pinned_clips_path: data_dir().join("pinned_clips.json"),
            snippets_path: snippets_file_path(),
            flows_path: flows_file_path(),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum HubSource {
    Note,
    Clip,
    Snippet,
    Flow,
}

#[derive(Debug, Clone)]
pub(crate) struct HubEntry {
    pub source: HubSource,
    pub id: String,
    pub title: String,
    pub subtitle: String,
    pub body: String,
    pub keyword: String,
    pub path: Option<PathBuf>,
    pub pinned: bool,
    pub mtime_unix: u64,
    pub wikilinks: Vec<String>,
    pub backlinks: Vec<String>,
    pub todo_open: usize,
    pub todo_done: usize,
    pub indexed: IndexedText,
    pub primary_lower: String,
    pub body_lower: String,
}

#[derive(Default)]
pub(crate) struct HubCache {
    pub stamp: String,
    pub entries: Vec<HubEntry>,
    note_cache: HashMap<PathBuf, (u128, u64, HubEntry)>,
}

#[derive(Deserialize)]
struct ClipMirrorRow {
    #[serde(default)]
    text: String,
    #[serde(default)]
    tag: String,
    #[serde(default)]
    note: String,
    #[serde(default)]
    source_app: String,
    #[serde(default)]
    captured_at_unix: i64,
    #[serde(default)]
    pinned: bool,
}

#[derive(Deserialize)]
struct FlowsDoc {
    #[serde(default)]
    flows: Vec<WorkflowDef>,
}

fn file_sig(path: &Path) -> (u128, u64) {
    let Ok(m) = fs::metadata(path) else { return (0, 0); };
    let ns = m.modified().ok().and_then(|t| t.duration_since(UNIX_EPOCH).ok()).map_or(0, |d| d.as_nanos());
    (ns, m.len())
}

fn compute_dir_stamp(dirs: &[PathBuf]) -> String {
    let mut parts = Vec::new();
    for dir in dirs {
        let mut count = 0usize;
        let mut max_ns = 0u128;
        let mut total_len = 0u64;
        if let Ok(rd) = fs::read_dir(dir) {
            for ent in rd.flatten().take(MAX_NOTES_FILES) {
                let p = ent.path();
                if is_note_file(&p) {
                    let (ns, len) = file_sig(&p);
                    count += 1;
                    max_ns = max_ns.max(ns);
                    total_len = total_len.saturating_add(len);
                }
            }
        }
        parts.push(format!("{}:{count}:{max_ns}:{total_len}", dir.display()));
    }
    parts.join("|")
}

fn is_note_file(path: &Path) -> bool {
    path.is_file()
        && path
            .extension()
            .and_then(|e| e.to_str())
            .is_some_and(|e| e.eq_ignore_ascii_case("md") || e.eq_ignore_ascii_case("txt"))
}

fn parse_note_frontmatter(raw: &str) -> (Vec<String>, bool, &str) {
    let Some(rest) = raw.strip_prefix("---\n").or_else(|| raw.strip_prefix("---\r\n")) else {
        return (Vec::new(), false, raw);
    };
    let Some(end_idx) = rest.find("\n---").map(|i| i + 1) else {
        return (Vec::new(), false, raw);
    };
    let fm = &rest[..end_idx];
    let after = &rest[end_idx + 3..];
    let body = after.strip_prefix("\r\n").or_else(|| after.strip_prefix('\n')).unwrap_or(after);
    let mut tags = Vec::new();
    let mut pinned = false;
    let mut in_tags = false;
    for line in fm.lines() {
        let t = line.trim();
        if let Some(v) = t.strip_prefix("pinned:") {
            pinned = v.trim().eq_ignore_ascii_case("true");
            in_tags = false;
        } else if let Some(v) = t.strip_prefix("tags:") {
            let trimmed = v.trim();
            if trimmed.starts_with('[') && trimmed.ends_with(']') {
                for tok in trimmed[1..trimmed.len() - 1].split(',') {
                    let clean = tok.trim().trim_matches(|c| c == '"' || c == '\'').trim_start_matches('#');
                    if !clean.is_empty() { tags.push(clean.to_string()); }
                }
                in_tags = false;
            } else {
                in_tags = trimmed.is_empty();
            }
        } else if in_tags && let Some(item) = t.strip_prefix('-') {
            let clean = item.trim().trim_matches(|c| c == '"' || c == '\'').trim_start_matches('#');
            if !clean.is_empty() { tags.push(clean.to_string()); }
        } else if !t.is_empty() {
            in_tags = false;
        }
    }
    (tags, pinned, body)
}

fn truncate_chars(s: &str, max_chars: usize) -> String {
    let mut it = s.chars();
    let out: String = it.by_ref().take(max_chars).collect();
    if it.next().is_some() { format!("{out}…") } else { out }
}

fn parse_note_entry(path: &Path, ns: u128) -> Option<HubEntry> {
    let meta = fs::metadata(path).ok()?;
    if meta.len() > MAX_NOTE_READ_BYTES { return None; }
    let raw = fs::read_to_string(path).ok()?;
    let (tags, pinned, body) = parse_note_frontmatter(&raw);
    let stem = path.file_stem()?.to_string_lossy().into_owned();
    let title = body
        .lines()
        .find_map(|l| {
            let t = l.trim().trim_start_matches('#').trim();
            (!t.is_empty()).then(|| truncate_chars(t, 64))
        })
        .unwrap_or_else(|| stem.clone());
    let body_trimmed = body.trim();
    let body_preview = truncate_chars(body_trimmed, MAX_PREVIEW_CHARS);
    let first_line = body_trimmed
        .lines()
        .map(str::trim)
        .find(|l| !l.is_empty() && l.trim_start_matches('#').trim() != title)
        .unwrap_or("");
    let tag_s = if tags.is_empty() { String::new() } else { tags.iter().map(|t| format!("#{t}")).collect::<Vec<_>>().join(" ") };
    let subtitle = if !tag_s.is_empty() && !first_line.is_empty() {
        format!("{tag_s} · {}", truncate_chars(first_line, 68))
    } else if !tag_s.is_empty() {
        tag_s.clone()
    } else {
        truncate_chars(first_line, 88)
    };
    let primary = format!("{title} {tag_s}");
    let excerpt = truncate_chars(body_trimmed, 280);
    let mtime_unix = (ns / 1_000_000_000) as u64;
    let (wikilinks, todo_open, todo_done) = tomoyo_core::extract_note_wikilinks_and_todos(body_trimmed);
    Some(HubEntry {
        source: HubSource::Note,
        id: format!("hub:note:{}", path.file_name()?.to_string_lossy()),
        title,
        subtitle,
        body: body_preview,
        keyword: stem,
        path: Some(path.to_path_buf()),
        pinned,
        mtime_unix,
        wikilinks,
        backlinks: Vec::new(),
        todo_open,
        todo_done,
        indexed: IndexedText::new(&format!("{primary} {excerpt}")),
        primary_lower: primary.to_ascii_lowercase(),
        body_lower: body_trimmed.to_ascii_lowercase(),
    })
}

impl HubCache {
    pub(crate) fn refresh_if_needed(&mut self, paths: &HubPaths) {
        let clip_sig = file_sig(&paths.pinned_clips_path);
        let snip_sig = file_sig(&paths.snippets_path);
        let flow_sig = file_sig(&paths.flows_path);
        let dir_stamp = compute_dir_stamp(&paths.notes_dirs);
        let stamp = format!("{dir_stamp}|c:{}:{}|s:{}:{}|f:{}:{}", clip_sig.0, clip_sig.1, snip_sig.0, snip_sig.1, flow_sig.0, flow_sig.1);
        if self.stamp == stamp {
            return;
        }
        self.stamp = stamp;
        let mut entries = Vec::new();
        let mut seen_notes = Vec::new();
        for dir in &paths.notes_dirs {
            let Ok(rd) = fs::read_dir(dir) else { continue };
            for ent in rd.flatten().take(MAX_NOTES_FILES) {
                let p = ent.path();
                if !is_note_file(&p) { continue; }
                let (ns, len) = file_sig(&p);
                seen_notes.push(p.clone());
                let cached = self.note_cache.get(&p).is_some_and(|(cns, clen, _)| *cns == ns && *clen == len);
                if !cached && let Some(item) = parse_note_entry(&p, ns) {
                    self.note_cache.insert(p.clone(), (ns, len, item));
                }
                if let Some((_, _, item)) = self.note_cache.get(&p) {
                    entries.push(item.clone());
                }
            }
        }
        self.note_cache.retain(|k, _| seen_notes.contains(k));

        if let Ok(raw) = fs::read_to_string(&paths.pinned_clips_path)
            && let Ok(rows) = serde_json::from_str::<Vec<ClipMirrorRow>>(&raw)
        {
            for (i, r) in rows.into_iter().take(MAX_CLIP_MIRROR_ITEMS).enumerate() {
                if r.text.trim().is_empty() { continue; }
                let single = r.text.replace(['\r', '\n', '\t'], " ");
                let title = truncate_chars(single.trim(), 64);
                let tag_part = if r.tag.is_empty() { String::new() } else { format!("#{}", r.tag) };
                let meta = [tag_part.as_str(), r.note.as_str(), r.source_app.as_str()].into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join(" · ");
                let primary = format!("{} {} {}", r.tag, r.note, r.source_app);
                entries.push(HubEntry {
                    source: HubSource::Clip,
                    id: format!("hub:clip:{i}:{}", r.captured_at_unix),
                    title,
                    subtitle: if meta.is_empty() { "Pinned Clipboard".into() } else { meta.clone() },
                    body: truncate_chars(&r.text, MAX_PREVIEW_CHARS),
                    keyword: r.tag,
                    path: None,
                    pinned: r.pinned,
                    mtime_unix: r.captured_at_unix.max(0) as u64,
                    wikilinks: Vec::new(), backlinks: Vec::new(), todo_open: 0, todo_done: 0,
                    indexed: IndexedText::new(&format!("{primary} {}", truncate_chars(&r.text, 280))),
                    primary_lower: format!("{primary} {}", single.to_ascii_lowercase()).to_ascii_lowercase(),
                    body_lower: r.text.to_ascii_lowercase(),
                });
            }
        }

        for s in load_or_init_snippets_at(&paths.snippets_path) {
            let primary = format!("{} {} {}", s.keyword, s.title, s.tags.join(" "));
            entries.push(HubEntry {
                source: HubSource::Snippet,
                id: format!("hub:snip:{}", s.keyword),
                title: format!("{} · {}", s.keyword, s.title),
                subtitle: truncate_chars(&s.template.replace(['\r', '\n'], " "), 84),
                body: s.template,
                keyword: s.keyword,
                path: Some(paths.snippets_path.clone()),
                pinned: false,
                mtime_unix: 0,
                wikilinks: Vec::new(), backlinks: Vec::new(), todo_open: 0, todo_done: 0,
                indexed: IndexedText::new(&primary),
                primary_lower: primary.to_ascii_lowercase(),
                body_lower: String::new(),
            });
        }

        if let Ok(raw) = fs::read_to_string(&paths.flows_path)
            && let Ok(doc) = toml::from_str::<FlowsDoc>(&raw)
        {
            for f in sanitize_workflows(doc.flows).into_iter().filter(|f| f.enabled) {
                let primary = format!("{} {} {} {}", f.keyword, f.id, f.name, f.description);
                entries.push(HubEntry {
                    source: HubSource::Flow,
                    id: format!("hub:flow:{}", f.id),
                    title: f.name,
                    subtitle: if f.description.is_empty() { format!("flow {}", f.keyword) } else { f.description.clone() },
                    body: format!("flow {} — {} steps", f.keyword, f.steps.len()),
                    keyword: f.keyword,
                    path: Some(paths.flows_path.clone()),
                    pinned: f.pin_to_super_panel,
                    mtime_unix: 0,
                    wikilinks: Vec::new(), backlinks: Vec::new(), todo_open: 0, todo_done: 0,
                    indexed: IndexedText::new(&primary),
                    primary_lower: primary.to_ascii_lowercase(),
                    body_lower: f.description.to_ascii_lowercase(),
                });
            }
        }
        // Resolve reverse [[wikilink]] backlinks across scanned notes (capped at 6 per note).
        let link_sources: Vec<(String, Vec<String>)> = entries
            .iter()
            .filter(|e| e.source == HubSource::Note && !e.wikilinks.is_empty())
            .map(|e| (e.title.clone(), e.wikilinks.clone()))
            .collect();
        for entry in &mut entries {
            if entry.source != HubSource::Note { continue; }
            for (src_title, links) in &link_sources {
                if src_title == &entry.title { continue; }
                let hit = links.iter().any(|lk| {
                    lk.eq_ignore_ascii_case(&entry.title) || lk.eq_ignore_ascii_case(&entry.keyword)
                });
                if hit && !entry.backlinks.contains(src_title) {
                    entry.backlinks.push(src_title.clone());
                    if entry.backlinks.len() >= 6 { break; }
                }
            }
        }
        self.entries = entries;
    }
}
