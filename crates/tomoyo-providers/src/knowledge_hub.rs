//! Built-in SQLite-free Unified Local Knowledge Hub (`hub` / `mem` + global Top-3 recall).
//!
//! Unifies Notes (`*.md`/`*.txt` with `[[wikilinks]]`, backlinks & todo counts),
//! Pinned/Tagged Clipboard mirror, Snippets, Workflows, and instant daily quick-write
//! (`hub + <text>` / `hub todo <text>`).

use crate::knowledge_hub_scan::{HubCache, HubEntry, HubPaths, HubSource};
use std::sync::{Arc, RwLock};
use tomoyo_core::{expand_snippet_template, score_match, Lang, Provider, TomoyoConfig};
use tomoyo_protocol::{
    ActionKind, ActionSpec, IconSpec, InternalCommandKind, PreviewSpec, QueryContext,
    ResultCategory, ResultItem,
};

pub struct KnowledgeHubProvider {
    config: Arc<RwLock<TomoyoConfig>>,
    paths: Option<HubPaths>,
    cache: RwLock<HubCache>,
}

impl KnowledgeHubProvider {
    pub fn new(config: Arc<RwLock<TomoyoConfig>>) -> Self {
        Self { config, paths: None, cache: RwLock::new(HubCache::default()) }
    }

    #[cfg(test)]
    fn with_paths(config: Arc<RwLock<TomoyoConfig>>, paths: HubPaths) -> Self {
        Self { config, paths: Some(paths), cache: RwLock::new(HubCache::default()) }
    }

    fn lang(&self) -> Lang {
        self.config.read().map(|c| c.lang()).unwrap_or(Lang::Zh)
    }

    fn active_paths(&self) -> HubPaths {
        self.paths.clone().unwrap_or_else(HubPaths::from_env)
    }
}

fn parse_hub_filter(raw: &str) -> (Option<HubSource>, &str) {
    let t = raw.trim();
    for (tok, src) in [
        ("#note", HubSource::Note), ("#clip", HubSource::Clip),
        ("#snip", HubSource::Snippet), ("#flow", HubSource::Flow),
    ] {
        if let Some(rest) = t.strip_prefix(tok)
            && (rest.is_empty() || rest.starts_with(char::is_whitespace))
        {
            return (Some(src), rest.trim());
        }
    }
    (None, t)
}

fn parse_quick_append(raw: &str, clip_text: &str) -> Option<(String, bool)> {
    let t = raw.trim();
    if let Some(rest) = t.strip_prefix('+') {
        let body = rest.trim();
        let chosen = if !body.is_empty() { body } else { clip_text.trim() };
        return (!chosen.is_empty()).then(|| (chosen.to_string(), false));
    }
    if let Some(rest) = t.strip_prefix("todo ") {
        let body = rest.trim();
        return (!body.is_empty()).then(|| (format!("todo: {body}"), true));
    }
    None
}

fn build_quick_append_item(provider_id: &str, entry_text: String, is_todo: bool, lang: Lang) -> ResultItem {
    let display = entry_text.strip_prefix("todo: ").unwrap_or(&entry_text);
    let title = if is_todo {
        format!("{} {display}", lang.pick("追加待办:", "Add Todo:"))
    } else {
        format!("{} {display}", lang.pick("追记今日速记:", "Append Daily:"))
    };
    ResultItem {
        id: "hub:quick_append".into(),
        provider_id: provider_id.into(),
        title,
        subtitle: lang.pick("写入 YYYY-MM-DD.md · 支持 #标签 与 [[双链]]", "Appends to YYYY-MM-DD.md · supports #tags & [[wikilinks]]").into(),
        category: ResultCategory::Plugin,
        score: 9_960,
        icon: IconSpec::Monogram("NEW".into()),
        badge: Some(if is_todo { "TODO" } else { "QUICK" }.into()),
        copy_text: Some(entry_text.clone()),
        actions: vec![
            ActionSpec {
                id: "append_daily".into(),
                label: lang.pick("立即追记到今日速记", "Append to Today's Note").into(),
                shortcut: Some("Enter".into()),
                kind: ActionKind::PluginExecute {
                    plugin_id: tomoyo_core::PLUGIN_NOTES.into(),
                    action_id: "append_daily".into(),
                    payload: serde_json::json!({ "text": entry_text }),
                },
            },
            ActionSpec {
                id: "open_daily_wb".into(),
                label: lang.pick("打开今日速记工作台", "Open Today's Note Workbench").into(),
                shortcut: Some("Ctrl+Enter".into()),
                kind: ActionKind::PluginExecute {
                    plugin_id: tomoyo_core::PLUGIN_NOTES.into(),
                    action_id: "open_workbench".into(),
                    payload: serde_json::json!({ "daily": true }),
                },
            },
        ],
        preview: Some(PreviewSpec::Text {
            title: lang.pick("今日速记预览", "Daily Quick Note").into(),
            body: if is_todo { format!("- [ ] {display}") } else { format!("- **HH:MM** {display}") },
        }),
    }
}

fn build_actions(entry: &HubEntry, clip_text: &str, lang: Lang) -> Vec<ActionSpec> {
    match entry.source {
        HubSource::Note => {
            let mut acts = vec![ActionSpec {
                id: "copy_note".into(),
                label: lang.pick("复制备忘正文", "Copy Note Body").into(),
                shortcut: Some("Enter".into()),
                kind: ActionKind::CopyText { text: entry.body.clone(), paste_immediately: false },
            }];
            if let Some(p) = &entry.path {
                acts.push(ActionSpec {
                    id: "open_note".into(),
                    label: lang.pick("打开原文件", "Open Markdown File").into(),
                    shortcut: Some("Ctrl+Enter".into()),
                    kind: ActionKind::LaunchPath { path: p.to_string_lossy().into_owned(), args: None, working_dir: None },
                });
            }
            for target in entry.wikilinks.iter().take(3) {
                acts.push(ActionSpec {
                    id: format!("wl:{target}"),
                    label: format!("→ [[{target}]]"),
                    shortcut: None,
                    kind: ActionKind::FillQuery { query: format!("hub #note {target}") },
                });
            }
            for src in entry.backlinks.iter().take(2) {
                acts.push(ActionSpec {
                    id: format!("bl:{src}"),
                    label: format!("← {src}"),
                    shortcut: None,
                    kind: ActionKind::FillQuery { query: format!("hub #note {src}") },
                });
            }
            acts
        }
        HubSource::Clip => vec![
            ActionSpec {
                id: "paste_clip".into(),
                label: lang.pick("直贴回原窗口", "Paste Clip").into(),
                shortcut: Some("Enter".into()),
                kind: ActionKind::CopyText { text: entry.body.clone(), paste_immediately: true },
            },
            ActionSpec {
                id: "copy_clip".into(),
                label: lang.pick("仅复制到剪贴板", "Copy Only").into(),
                shortcut: Some("Ctrl+Enter".into()),
                kind: ActionKind::CopyText { text: entry.body.clone(), paste_immediately: false },
            },
        ],
        HubSource::Snippet => {
            let expanded = expand_snippet_template(&entry.body, clip_text);
            vec![
                ActionSpec {
                    id: "paste_snip".into(),
                    label: lang.pick("展开并粘贴片段", "Paste Expanded Snippet").into(),
                    shortcut: Some("Enter".into()),
                    kind: ActionKind::CopyText { text: expanded.clone(), paste_immediately: true },
                },
                ActionSpec {
                    id: "copy_snip".into(),
                    label: lang.pick("仅复制展开结果", "Copy Only").into(),
                    shortcut: Some("Ctrl+Enter".into()),
                    kind: ActionKind::CopyText { text: expanded, paste_immediately: false },
                },
            ]
        }
        HubSource::Flow => {
            let flow_id = entry.id.strip_prefix("hub:flow:").unwrap_or(&entry.id).to_string();
            let fill = if entry.keyword.is_empty() { "flow ".to_string() } else { format!("flow {}", entry.keyword) };
            vec![
                ActionSpec {
                    id: "fill_flow".into(),
                    label: lang.pick("预填工作流指令", "Fill Flow Query").into(),
                    shortcut: Some("Enter".into()),
                    kind: ActionKind::FillQuery { query: fill },
                },
                ActionSpec {
                    id: "run_flow".into(),
                    label: lang.pick("直接执行工作流", "Run Flow Now").into(),
                    shortcut: Some("Ctrl+Enter".into()),
                    kind: ActionKind::InternalCommand { command: InternalCommandKind::RunFlow { flow_id, input: String::new() } },
                },
            ]
        }
    }
}

fn to_result_item(entry: &HubEntry, provider_id: &str, score: i64, clip_text: &str, lang: Lang) -> ResultItem {
    let (mono, badge, preview_title) = match entry.source {
        HubSource::Note => {
            let b = if entry.todo_open + entry.todo_done > 0 {
                format!("☐ {}/{}", entry.todo_open, entry.todo_open + entry.todo_done)
            } else {
                "NOTE".into()
            };
            ("NOTE", b, format!("Note · {}", entry.title))
        }
        HubSource::Clip => ("CLIP", if entry.pinned { "PIN" } else { "TAG" }.into(), "Pinned / Tagged Clipboard".into()),
        HubSource::Snippet => ("SNP", "SNIPPET".into(), format!("Snippet · {}", entry.keyword)),
        HubSource::Flow => ("WF", "FLOW".into(), format!("Flow · {}", entry.title)),
    };
    let mut body = if entry.source == HubSource::Snippet {
        expand_snippet_template(&entry.body, clip_text)
    } else {
        entry.body.clone()
    };
    if entry.source == HubSource::Note && (!entry.wikilinks.is_empty() || !entry.backlinks.is_empty()) {
        body.push_str("\n\n---");
        if !entry.wikilinks.is_empty() {
            body.push_str(&format!("\nWikilinks: {}", entry.wikilinks.iter().map(|l| format!("[[{l}]]")).collect::<Vec<_>>().join(" ")));
        }
        if !entry.backlinks.is_empty() {
            body.push_str(&format!("\nBacklinks: {}", entry.backlinks.join(", ")));
        }
    }
    ResultItem {
        id: entry.id.clone(),
        provider_id: provider_id.into(),
        title: entry.title.clone(),
        subtitle: entry.subtitle.clone(),
        category: ResultCategory::Plugin,
        score,
        icon: IconSpec::Monogram(mono.into()),
        badge: Some(badge),
        copy_text: Some(body.clone()),
        actions: build_actions(entry, clip_text, lang),
        preview: Some(PreviewSpec::Text { title: preview_title, body }),
    }
}

impl Provider for KnowledgeHubProvider {
    fn id(&self) -> &'static str { "builtin.knowledge_hub" }
    fn name(&self) -> &'static str { "Unified Local Knowledge Hub" }
    fn prefixes(&self) -> &'static [&'static str] { &["hub", "mem"] }

    fn query(&self, ctx: &QueryContext) -> Vec<ResultItem> {
        let dedicated = ctx.keyword.is_some();
        let lang = self.lang();
        let clip_text = ctx.clipboard.as_ref().map(|c| c.text.as_str()).unwrap_or("");
        if dedicated && let Some((entry_text, is_todo)) = parse_quick_append(&ctx.args, clip_text) {
            return vec![build_quick_append_item(self.id(), entry_text, is_todo, lang)];
        }
        let (filter_src, needle) = if dedicated {
            parse_hub_filter(&ctx.args)
        } else {
            if ctx.trimmed.chars().count() < 3 { return Vec::new(); }
            (None, ctx.trimmed.as_str())
        };
        let needle_low = needle.to_ascii_lowercase();
        let paths = self.active_paths();
        let Ok(mut guard) = self.cache.write() else { return Vec::new(); };
        guard.refresh_if_needed(&paths);

        let mut scored = Vec::new();
        for entry in &guard.entries {
            if let Some(req) = filter_src && entry.source != req { continue; }
            if !dedicated && !matches!(entry.source, HubSource::Note | HubSource::Clip) { continue; }
            let score = if dedicated && needle.is_empty() {
                8_000 + if entry.pinned { 300 } else { 0 } + (entry.mtime_unix / 86_400).min(120) as i64
            } else {
                let primary_hit = !needle_low.is_empty() && entry.primary_lower.contains(&needle_low);
                let body_hit = dedicated && !needle_low.is_empty() && entry.body_lower.contains(&needle_low);
                let fuzzy = score_match(needle, &entry.indexed).unwrap_or(0);
                if dedicated {
                    if !primary_hit && !body_hit && fuzzy == 0 { continue; }
                    (if primary_hit { fuzzy.max(5_200) + 1_800 } else if fuzzy > 0 { fuzzy + 1_000 } else { 4_200 })
                        + if entry.pinned { 200 } else { 0 }
                } else {
                    if !primary_hit && fuzzy < 4_500 { continue; }
                    (5_600 + (fuzzy / 10)).min(6_900)
                }
            };
            scored.push((score, entry));
        }
        scored.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| b.1.mtime_unix.cmp(&a.1.mtime_unix)));
        let cap = if dedicated { ctx.limit.min(16) } else { 3 };
        scored.into_iter().take(cap).map(|(sc, e)| to_result_item(e, self.id(), sc, clip_text, lang)).collect()
    }

    fn reload(&self) {
        if let Ok(mut guard) = self.cache.write() { guard.stamp.clear(); }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn make_ctx(keyword: Option<&str>, raw: &str, args: &str) -> QueryContext {
        QueryContext {
            raw: raw.into(), trimmed: raw.trim().into(), keyword: keyword.map(String::from), args: args.into(),
            limit: 16, clipboard: None, generation: 0, attached: None, filter: Default::default(),
            plugin_settings: Default::default(), plugin_secrets: Default::default(),
        }
    }

    #[test]
    fn searches_links_backlinks_todos_and_quick_append() {
        let dir = std::env::temp_dir().join(format!("tomoyo_hub_test_{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let notes_dir = dir.join("notes");
        fs::create_dir_all(&notes_dir).unwrap();
        let note_path = notes_dir.join("kwin.md");
        fs::write(&note_path, "---\ntags: [wayland]\npinned: true\n---\n# KWin Checklist\nLinks [[PortalDoc]] token42\n- [ ] check pin\n- [x] done\n").unwrap();
        fs::write(notes_dir.join("portal.md"), "# PortalDoc\nShortcut config notes\n").unwrap();
        let clips_path = dir.join("pinned_clips.json");
        fs::write(&clips_path, r#"[{"text":"api_secret_token42","tag":"ops","note":"staging","source_app":"kitty","captured_at_unix":1700000000,"pinned":true}]"#).unwrap();
        let snips_path = dir.join("snippets.toml");
        fs::write(&snips_path, "[[snippets]]\nkeyword = \"tok\"\ntitle = \"Token42 Hint\"\ntemplate = \"token42\"\n").unwrap();
        let flows_path = dir.join("flows.toml");
        fs::write(&flows_path, "[[flows]]\nid = \"f1\"\nname = \"Token42 Flow\"\nkeyword = \"tflow\"\nenabled = true\n[[flows.steps]]\nkind = \"trim\"\n").unwrap();

        let cfg = Arc::new(RwLock::new(TomoyoConfig::default()));
        let hub = KnowledgeHubProvider::with_paths(cfg, HubPaths {
            notes_dirs: vec![notes_dir], pinned_clips_path: clips_path, snippets_path: snips_path, flows_path,
        });

        let qa = hub.query(&make_ctx(Some("hub"), "hub + note #kde", "+ note #kde"));
        assert_eq!(qa.len(), 1);
        assert_eq!(qa[0].id, "hub:quick_append");
        assert!(matches!(qa[0].actions[0].kind, ActionKind::PluginExecute { ref action_id, .. } if action_id == "append_daily"));

        let kwin = hub.query(&make_ctx(Some("hub"), "hub #note KWin", "#note KWin"));
        assert_eq!(kwin[0].badge.as_deref(), Some("☐ 1/2"));
        assert!(kwin[0].actions.iter().any(|a| a.id == "wl:PortalDoc"));

        let portal = hub.query(&make_ctx(Some("hub"), "hub #note PortalDoc", "#note PortalDoc"));
        assert!(portal[0].actions.iter().any(|a| a.id == "bl:KWin Checklist"));

        assert!(hub.query(&make_ctx(None, "to", "")).is_empty());
        let global = hub.query(&make_ctx(None, "token42", ""));
        assert!(!global.is_empty() && global.len() <= 3);
        assert!(global.iter().all(|r| r.id.starts_with("hub:note:") || r.id.starts_with("hub:clip:")));
        let _ = fs::remove_dir_all(&dir);
    }
}
