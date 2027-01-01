//! Built-in SQLite-free Unified Local Knowledge Hub (`hub` / `mem` + global Top-3 recall).
//!
//! Unifies Notes (`*.md`/`*.txt`), Pinned/Tagged Clipboard mirror (`pinned_clips.json`),
//! Snippets (`snippets.toml`), and Workflows (`flows.toml`) with zero `rusqlite` overhead.

use crate::knowledge_hub_scan::{HubCache, HubEntry, HubPaths, HubSource};
use std::sync::{Arc, RwLock};
use tomoyo_core::{
    expand_snippet_template, score_match, Lang, Provider, TomoyoConfig,
};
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
        Self {
            config,
            paths: None,
            cache: RwLock::new(HubCache::default()),
        }
    }

    #[cfg(test)]
    fn with_paths(config: Arc<RwLock<TomoyoConfig>>, paths: HubPaths) -> Self {
        Self {
            config,
            paths: Some(paths),
            cache: RwLock::new(HubCache::default()),
        }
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
        ("#note", HubSource::Note),
        ("#clip", HubSource::Clip),
        ("#snip", HubSource::Snippet),
        ("#flow", HubSource::Flow),
    ] {
        if let Some(rest) = t.strip_prefix(tok)
            && (rest.is_empty() || rest.starts_with(char::is_whitespace))
        {
            return (Some(src), rest.trim());
        }
    }
    (None, t)
}

fn build_actions(entry: &HubEntry, clip_text: &str, lang: Lang) -> Vec<ActionSpec> {
    match entry.source {
        HubSource::Note => {
            let mut acts = vec![ActionSpec {
                id: "copy_note".into(),
                label: lang.pick("复制备忘正文", "Copy Note Body").into(),
                shortcut: Some("Enter".into()),
                kind: ActionKind::CopyText {
                    text: entry.body.clone(),
                    paste_immediately: false,
                },
            }];
            if let Some(p) = &entry.path {
                acts.push(ActionSpec {
                    id: "open_note".into(),
                    label: lang.pick("打开原文件", "Open Markdown File").into(),
                    shortcut: Some("Ctrl+Enter".into()),
                    kind: ActionKind::LaunchPath {
                        path: p.to_string_lossy().into_owned(),
                        args: None,
                        working_dir: None,
                    },
                });
            }
            acts
        }
        HubSource::Clip => vec![
            ActionSpec {
                id: "paste_clip".into(),
                label: lang.pick("直贴回原窗口", "Paste Clip").into(),
                shortcut: Some("Enter".into()),
                kind: ActionKind::CopyText {
                    text: entry.body.clone(),
                    paste_immediately: true,
                },
            },
            ActionSpec {
                id: "copy_clip".into(),
                label: lang.pick("仅复制到剪贴板", "Copy Only").into(),
                shortcut: Some("Ctrl+Enter".into()),
                kind: ActionKind::CopyText {
                    text: entry.body.clone(),
                    paste_immediately: false,
                },
            },
        ],
        HubSource::Snippet => {
            let expanded = expand_snippet_template(&entry.body, clip_text);
            vec![
                ActionSpec {
                    id: "paste_snip".into(),
                    label: lang.pick("展开并粘贴片段", "Paste Expanded Snippet").into(),
                    shortcut: Some("Enter".into()),
                    kind: ActionKind::CopyText {
                        text: expanded.clone(),
                        paste_immediately: true,
                    },
                },
                ActionSpec {
                    id: "copy_snip".into(),
                    label: lang.pick("仅复制展开结果", "Copy Only").into(),
                    shortcut: Some("Ctrl+Enter".into()),
                    kind: ActionKind::CopyText {
                        text: expanded,
                        paste_immediately: false,
                    },
                },
            ]
        }
        HubSource::Flow => {
            let flow_id = entry.id.strip_prefix("hub:flow:").unwrap_or(&entry.id).to_string();
            let fill = if entry.keyword.is_empty() {
                "flow ".to_string()
            } else {
                format!("flow {}", entry.keyword)
            };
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
                    kind: ActionKind::InternalCommand {
                        command: InternalCommandKind::RunFlow {
                            flow_id,
                            input: String::new(),
                        },
                    },
                },
            ]
        }
    }
}

fn to_result_item(entry: &HubEntry, provider_id: &str, score: i64, clip_text: &str, lang: Lang) -> ResultItem {
    let (mono, badge, preview_title) = match entry.source {
        HubSource::Note => ("NOTE", "NOTE", format!("Note · {}", entry.title)),
        HubSource::Clip => ("CLIP", if entry.pinned { "PIN" } else { "TAG" }, "Pinned / Tagged Clipboard".into()),
        HubSource::Snippet => ("SNP", "SNIPPET", format!("Snippet · {}", entry.keyword)),
        HubSource::Flow => ("WF", "FLOW", format!("Flow · {}", entry.title)),
    };
    let body = if entry.source == HubSource::Snippet {
        expand_snippet_template(&entry.body, clip_text)
    } else {
        entry.body.clone()
    };
    ResultItem {
        id: entry.id.clone(),
        provider_id: provider_id.into(),
        title: entry.title.clone(),
        subtitle: entry.subtitle.clone(),
        category: ResultCategory::Plugin,
        score,
        icon: IconSpec::Monogram(mono.into()),
        badge: Some(badge.into()),
        copy_text: Some(body.clone()),
        actions: build_actions(entry, clip_text, lang),
        preview: Some(PreviewSpec::Text {
            title: preview_title,
            body,
        }),
    }
}

impl Provider for KnowledgeHubProvider {
    fn id(&self) -> &'static str {
        "builtin.knowledge_hub"
    }

    fn name(&self) -> &'static str {
        "Unified Local Knowledge Hub"
    }

    fn prefixes(&self) -> &'static [&'static str] {
        &["hub", "mem"]
    }

    fn query(&self, ctx: &QueryContext) -> Vec<ResultItem> {
        let dedicated = ctx.keyword.is_some();
        let (filter_src, needle) = if dedicated {
            parse_hub_filter(&ctx.args)
        } else {
            let trimmed = ctx.trimmed.as_str();
            if trimmed.chars().count() < 3 {
                return Vec::new();
            }
            (None, trimmed)
        };
        let needle_low = needle.to_ascii_lowercase();
        let paths = self.active_paths();
        let Ok(mut guard) = self.cache.write() else {
            return Vec::new();
        };
        guard.refresh_if_needed(&paths);
        let lang = self.lang();
        let clip_text = ctx.clipboard.as_ref().map(|c| c.text.as_str()).unwrap_or("");

        let mut scored = Vec::new();
        for entry in &guard.entries {
            if let Some(req) = filter_src
                && entry.source != req
            {
                continue;
            }
            if !dedicated && !matches!(entry.source, HubSource::Note | HubSource::Clip) {
                continue;
            }
            let score = if dedicated && needle.is_empty() {
                let pin_bonus = if entry.pinned { 300 } else { 0 };
                let recency = (entry.mtime_unix / 86_400).min(120) as i64;
                8_000 + pin_bonus + recency
            } else {
                let primary_hit = !needle_low.is_empty() && entry.primary_lower.contains(&needle_low);
                let body_hit = dedicated && !needle_low.is_empty() && entry.body_lower.contains(&needle_low);
                let fuzzy = score_match(needle, &entry.indexed).unwrap_or(0);
                if dedicated {
                    if !primary_hit && !body_hit && fuzzy == 0 { continue; }
                    let base = if primary_hit { fuzzy.max(5_200) + 1_800 } else if fuzzy > 0 { fuzzy + 1_000 } else { 4_200 };
                    base + if entry.pinned { 200 } else { 0 }
                } else {
                    if !primary_hit && fuzzy < 4_500 { continue; }
                    // Keep global recall below exact App launches while staying visible.
                    (5_600 + (fuzzy / 10)).min(6_900)
                }
            };
            scored.push((score, entry));
        }
        scored.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| b.1.mtime_unix.cmp(&a.1.mtime_unix)));
        let cap = if dedicated { ctx.limit.min(16) } else { 3 };
        scored
            .into_iter()
            .take(cap)
            .map(|(sc, e)| to_result_item(e, self.id(), sc, clip_text, lang))
            .collect()
    }

    fn reload(&self) {
        if let Ok(mut guard) = self.cache.write() {
            guard.stamp.clear();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn make_ctx(keyword: Option<&str>, raw: &str, args: &str) -> QueryContext {
        QueryContext {
            raw: raw.into(),
            trimmed: raw.trim().into(),
            keyword: keyword.map(String::from),
            args: args.into(),
            limit: 16,
            clipboard: None,
            generation: 0,
            attached: None,
            filter: Default::default(),
            plugin_settings: Default::default(),
            plugin_secrets: Default::default(),
        }
    }

    #[test]
    fn searches_all_four_sources_filters_and_refreshes_on_mtime_change() {
        let dir = std::env::temp_dir().join(format!("tomoyo_hub_test_{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let notes_dir = dir.join("notes");
        fs::create_dir_all(&notes_dir).unwrap();
        let note_path = notes_dir.join("kwin.md");
        fs::write(&note_path, "---\ntags: [wayland, kde]\npinned: true\n---\n# KWin Checklist\nVerify keepAbove token42\n").unwrap();
        let clips_path = dir.join("pinned_clips.json");
        fs::write(&clips_path, r#"[{"text":"api_secret_token42","tag":"ops","note":"staging","source_app":"kitty","captured_at_unix":1700000000,"pinned":true}]"#).unwrap();
        let snips_path = dir.join("snippets.toml");
        fs::write(&snips_path, "[[snippets]]\nkeyword = \"tok\"\ntitle = \"Token42 Hint\"\ntemplate = \"token42\"\n").unwrap();
        let flows_path = dir.join("flows.toml");
        fs::write(&flows_path, "[[flows]]\nid = \"f1\"\nname = \"Token42 Flow\"\nkeyword = \"tflow\"\nenabled = true\n[[flows.steps]]\nkind = \"trim\"\n").unwrap();

        let cfg = Arc::new(RwLock::new(TomoyoConfig::default()));
        let hub = KnowledgeHubProvider::with_paths(cfg, HubPaths {
            notes_dirs: vec![notes_dir.clone()],
            pinned_clips_path: clips_path.clone(),
            snippets_path: snips_path,
            flows_path,
        });

        let empty = hub.query(&make_ctx(Some("hub"), "hub", ""));
        assert_eq!(empty.len(), 4);

        let filtered = hub.query(&make_ctx(Some("hub"), "hub #clip token42", "#clip token42"));
        assert_eq!(filtered.len(), 1);
        assert!(filtered[0].id.starts_with("hub:clip:"));

        // Global recall (< 3 chars silent; >= 3 chars returns Notes + Clips only, max 3)
        assert!(hub.query(&make_ctx(None, "to", "")).is_empty());
        let global = hub.query(&make_ctx(None, "token42", ""));
        assert!(global.len() <= 3 && !global.is_empty());
        assert!(global.iter().all(|r| r.id.starts_with("hub:note:") || r.id.starts_with("hub:clip:")));

        // Cache invalidates when note changes
        fs::write(&note_path, "# Updated Title\nbrandnewmarker99\n").unwrap();
        let updated = hub.query(&make_ctx(Some("mem"), "mem brandnewmarker99", "brandnewmarker99"));
        assert_eq!(updated.len(), 1);
        assert_eq!(updated[0].title, "Updated Title");
        let _ = fs::remove_dir_all(&dir);
    }
}
