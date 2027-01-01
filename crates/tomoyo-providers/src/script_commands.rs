//! Zero-daemon single-file Script Commands provider (`<data_dir>/scripts/*.{sh,py,ps1,bat,cmd}`).
//!
//! Caches `@tomoyo.*` header metadata by file `(mtime, len)` (`< 0.1 ms` queries, 0 bytes daemon
//! RAM) and executes scripts safely via direct `Command::new(interpreter).arg(path).arg(user_arg)`
//! without ever invoking `sh -c` or `cmd /C` string interpolation.

#[path = "script_commands_exec.rs"]
mod exec;

pub use exec::{
    parse_inline_stdout, spawn_script_async, spawn_script_async_in_dir,
};

use exec::{build_catalog_item, run_inline_script};
use std::collections::{HashMap, HashSet};
use std::io::{BufRead, BufReader, Read};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, RwLock};
use std::time::{Duration, SystemTime};
use tomoyo_core::{score_match, IndexedText, Lang, Provider, TomoyoConfig};
use tomoyo_protocol::{QueryContext, ResultItem};

const MAX_SCRIPT_FILES: usize = 64;
const MAX_HEADER_LINES: usize = 30;
const INLINE_TIMEOUT: Duration = Duration::from_millis(1_800);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ScriptMode {
    Inline,
    Exec,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ScriptExt {
    Sh,
    Py,
    Ps1,
    Bat,
    Cmd,
}

impl ScriptExt {
    pub fn from_path(path: &Path) -> Option<Self> {
        match path.extension()?.to_str()?.to_ascii_lowercase().as_str() {
            "sh" => Some(Self::Sh),
            "py" => Some(Self::Py),
            "ps1" => Some(Self::Ps1),
            "bat" => Some(Self::Bat),
            "cmd" => Some(Self::Cmd),
            _ => None,
        }
    }

    pub fn badge(self) -> &'static str {
        match self {
            Self::Sh => "SH",
            Self::Py => "PY",
            Self::Ps1 => "PS1",
            Self::Bat | Self::Cmd => "BAT",
        }
    }
}

#[derive(Debug, Clone)]
pub struct ScriptMeta {
    pub path: PathBuf,
    pub ext: ScriptExt,
    pub title: String,
    pub keyword: String,
    pub description: String,
    pub mode: ScriptMode,
    pub arg_hint: Option<String>,
}

struct IndexedScript {
    meta: ScriptMeta,
    indexed: IndexedText,
}

struct CachedFile {
    modified: Option<SystemTime>,
    len: u64,
    parsed: Option<Arc<IndexedScript>>,
}

#[derive(Default)]
struct ScriptCache {
    by_path: HashMap<PathBuf, CachedFile>,
    ordered: Vec<Arc<IndexedScript>>,
}

pub struct ScriptCommandsProvider {
    config: Arc<RwLock<TomoyoConfig>>,
    custom_dir: Option<PathBuf>,
    pub(crate) inline_timeout: Duration,
    cache: RwLock<ScriptCache>,
    parse_count: AtomicU64,
}

impl ScriptCommandsProvider {
    pub fn new(config: Arc<RwLock<TomoyoConfig>>) -> Self {
        Self {
            config,
            custom_dir: None,
            inline_timeout: INLINE_TIMEOUT,
            cache: RwLock::new(ScriptCache::default()),
            parse_count: AtomicU64::new(0),
        }
    }

    pub fn with_dir(config: Arc<RwLock<TomoyoConfig>>, dir: PathBuf) -> Self {
        Self { custom_dir: Some(dir), ..Self::new(config) }
    }

    pub fn scripts_dir(&self) -> PathBuf {
        self.custom_dir.clone().unwrap_or_else(default_scripts_dir)
    }

    pub fn parse_count(&self) -> u64 {
        self.parse_count.load(Ordering::Relaxed)
    }

    fn lang(&self) -> Lang {
        self.config.read().map(|c| c.lang()).unwrap_or(Lang::Zh)
    }

    fn snapshot(&self) -> Vec<Arc<IndexedScript>> {
        let Ok(rd) = std::fs::read_dir(self.scripts_dir()) else {
            if self.cache.read().is_ok_and(|g| !g.by_path.is_empty())
                && let Ok(mut w) = self.cache.write()
            {
                *w = ScriptCache::default();
            }
            return Vec::new();
        };
        let mut files: Vec<(PathBuf, Option<SystemTime>, u64, ScriptExt)> = rd
            .flatten()
            .filter_map(|ent| {
                let fname = ent.file_name();
                if is_ignored_filename(fname.to_str()?) {
                    return None;
                }
                let path = ent.path();
                let ext = ScriptExt::from_path(&path)?;
                let meta = std::fs::metadata(&path).ok()?;
                meta.is_file().then(|| (path, meta.modified().ok(), meta.len(), ext))
            })
            .collect();
        files.sort_by(|a, b| a.0.file_name().cmp(&b.0.file_name()));
        files.truncate(MAX_SCRIPT_FILES);

        if let Ok(g) = self.cache.read()
            && g.by_path.len() == files.len()
            && files.iter().all(|(p, m, l, _)| g.by_path.get(p).is_some_and(|c| c.modified == *m && c.len == *l))
        {
            return g.ordered.clone();
        }

        let Ok(mut guard) = self.cache.write() else { return Vec::new() };
        let mut next_map = HashMap::with_capacity(files.len());
        let mut ordered = Vec::with_capacity(files.len());
        let mut seen_kw = HashSet::new();
        for (path, modified, len, ext) in files {
            let entry = match guard.by_path.remove(&path) {
                Some(prev) if prev.modified == modified && prev.len == len => prev,
                _ => {
                    self.parse_count.fetch_add(1, Ordering::Relaxed);
                    let parsed = parse_script_file(&path, ext).map(|meta| {
                        let corpus = format!("{} {} {} script 脚本", meta.keyword, meta.title, meta.description);
                        Arc::new(IndexedScript { indexed: IndexedText::new(&corpus), meta })
                    });
                    CachedFile { modified, len, parsed }
                }
            };
            if let Some(sc) = &entry.parsed && seen_kw.insert(sc.meta.keyword.clone()) {
                ordered.push(sc.clone());
            }
            next_map.insert(path, entry);
        }
        guard.by_path = next_map;
        guard.ordered = ordered.clone();
        ordered
    }
}

pub fn default_scripts_dir() -> PathBuf {
    tomoyo_core::data_dir().join("scripts")
}

pub fn is_ignored_filename(name: &str) -> bool {
    name.starts_with(['.', '~']) || name.ends_with('~') || [".tmp", ".swp", ".bak"].iter().any(|s| name.ends_with(s))
}

pub fn parse_script_headers(lines: &[&str], path: &Path, ext: ScriptExt) -> Result<ScriptMeta, String> {
    let (mut title, mut keyword, mut arg_hint) = (None, None, None);
    let mut description = String::new();
    let mut mode = ScriptMode::Inline;
    for raw in lines.iter().take(MAX_HEADER_LINES) {
        let Some(tag_rest) = strip_comment_tag(raw) else { continue };
        let (k, v) = tag_rest
            .split_once(char::is_whitespace)
            .map_or((tag_rest.trim_end_matches(':'), ""), |(k, v)| (k.trim_end_matches(':'), v.trim()));
        match k {
            "title" if !v.is_empty() => title = Some(v.to_string()),
            "keyword" if !v.is_empty() => {
                if v.contains(char::is_whitespace) || v.starts_with([':', '@']) {
                    return Err(format!("invalid @tomoyo.keyword `{v}`"));
                }
                keyword = Some(v.to_ascii_lowercase());
            }
            "description" => description = v.to_string(),
            "mode" if !v.is_empty() => {
                mode = match v.to_ascii_lowercase().as_str() {
                    "inline" => ScriptMode::Inline,
                    "exec" => ScriptMode::Exec,
                    other => return Err(format!("unsupported @tomoyo.mode `{other}` (use inline|exec)")),
                };
            }
            "arg" if !v.is_empty() => arg_hint = Some(v.to_string()),
            _ => {}
        }
    }
    Ok(ScriptMeta {
        path: path.to_path_buf(),
        ext,
        title: title.ok_or_else(|| "missing required `@tomoyo.title`".to_string())?,
        keyword: keyword.ok_or_else(|| "missing required `@tomoyo.keyword`".to_string())?,
        description,
        mode,
        arg_hint,
    })
}

fn strip_comment_tag(line: &str) -> Option<&str> {
    let t = line.trim_start_matches('\u{feff}').trim();
    let body = if let Some(r) = t.strip_prefix('#').or_else(|| t.strip_prefix("//")).or_else(|| t.strip_prefix("::")) {
        r.trim_start()
    } else if t.len() >= 4 && t[..4].eq_ignore_ascii_case("rem ") {
        t[4..].trim_start()
    } else if t.len() >= 5 && t[..5].eq_ignore_ascii_case("@rem ") {
        t[5..].trim_start()
    } else {
        return None;
    };
    body.strip_prefix("@tomoyo.")
}

fn parse_script_file(path: &Path, ext: ScriptExt) -> Option<ScriptMeta> {
    let mut reader = BufReader::new(std::fs::File::open(path).ok()?.take(8 * 1024));
    let (mut lines, mut buf) = (Vec::with_capacity(MAX_HEADER_LINES), String::new());
    while lines.len() < MAX_HEADER_LINES && reader.read_line(&mut buf).ok().is_some_and(|n| n > 0) {
        lines.push(buf.trim_end_matches(['\r', '\n']).to_string());
        buf.clear();
    }
    let refs: Vec<&str> = lines.iter().map(String::as_str).collect();
    parse_script_headers(&refs, path, ext).ok()
}

impl Provider for ScriptCommandsProvider {
    fn id(&self) -> &'static str { "builtin.scripts" }
    fn name(&self) -> &'static str { "Zero-Daemon Script Commands" }
    fn matches_prefix(&self, token_lower: &str) -> bool {
        self.snapshot().iter().any(|s| s.meta.keyword == token_lower)
    }
    fn triggers_prefix_immediately(&self, token_lower: &str) -> bool {
        self.matches_prefix(token_lower)
    }
    fn is_slow_prefix(&self, token_lower: &str) -> bool {
        self.snapshot().iter().any(|s| s.meta.keyword == token_lower && s.meta.mode == ScriptMode::Inline)
    }
    fn query(&self, ctx: &QueryContext) -> Vec<ResultItem> {
        let (lang, list) = (self.lang(), self.snapshot());
        if list.is_empty() { return Vec::new(); }
        if let Some(kw) = ctx.keyword.as_deref()
            && let Some(sc) = list.iter().find(|s| s.meta.keyword == kw)
        {
            return match sc.meta.mode {
                ScriptMode::Inline => run_inline_script(
                    &sc.meta,
                    ctx.args.trim(),
                    ctx.clipboard.as_ref().map_or("", |c| c.text.as_str()),
                    self.inline_timeout,
                    lang,
                    ctx.limit,
                ),
                ScriptMode::Exec => vec![build_catalog_item(&sc.meta, 9_900, ctx.args.trim(), lang)],
            };
        }
        let needle = ctx.trimmed.trim();
        let mut out: Vec<ResultItem> = list
            .iter()
            .filter_map(|sc| {
                let s = if needle.is_empty() { 7_400 } else { score_match(needle, &sc.indexed)? };
                Some(build_catalog_item(&sc.meta, s, "", lang))
            })
            .collect();
        out.sort_by_key(|a| std::cmp::Reverse(a.score));
        out.truncate(if needle.is_empty() { ctx.limit.min(8) } else { ctx.limit.min(20) });
        out
    }
    fn reload(&self) {
        if let Ok(mut w) = self.cache.write() {
            *w = ScriptCache::default();
        }
    }
    fn trim_memory(&self) {
        self.reload();
    }
}

#[cfg(test)]
#[path = "script_commands_tests.rs"]
mod tests;
