//! Bounded custom Quick Scripts & Code Snippets provider (`snip <q>` + global fuzzy/Pinyin).
//!
//! Reads `%LOCALAPPDATA%\Tomoyo\snippets.toml` (zero timers, reloads on `:reload`), expands
//! dynamic placeholders (`{{date}}`, `{{datetime}}`, `{{unix}}`, `{{uuid}}`, `{{clipboard}}`),
//! and pastes immediately or opens `snippets.toml` for fast editing.

use std::path::PathBuf;
use std::sync::{Arc, RwLock};
use tomoyo_core::{
    expand_snippet_template, load_or_init_snippets_at, score_match, snippets_file_path,
    IndexedText, Lang, TomoyoConfig, Provider,
};
pub use tomoyo_core::SnippetEntry;
use tomoyo_protocol::{
    ActionKind, ActionSpec, IconSpec, PreviewSpec, QueryContext, ResultCategory, ResultItem,
};

struct IndexedSnippet {
    entry: SnippetEntry,
    indexed: IndexedText,
}

pub struct SnippetsProvider {
    config: Arc<RwLock<TomoyoConfig>>,
    entries: RwLock<Vec<IndexedSnippet>>,
    path: PathBuf,
}

impl SnippetsProvider {
    pub fn new(config: Arc<RwLock<TomoyoConfig>>) -> Self {
        let path = snippets_file_path();
        let entries = load_indexed_snippets(&path);
        Self {
            config,
            entries: RwLock::new(entries),
            path,
        }
    }

    fn lang(&self) -> Lang {
        self.config.read().map(|c| c.lang()).unwrap_or(Lang::Zh)
    }
}

impl Provider for SnippetsProvider {
    fn id(&self) -> &'static str {
        "builtin.snippets"
    }

    fn name(&self) -> &'static str {
        "Quick Scripts & Snippets"
    }

    fn prefixes(&self) -> &'static [&'static str] {
        &["snip"]
    }

    fn query(&self, ctx: &QueryContext) -> Vec<ResultItem> {
        let dedicated = ctx.keyword.is_some();
        let needle = if dedicated { ctx.args.trim() } else { ctx.trimmed.as_str() };
        if !dedicated && needle.chars().count() < 2 {
            return Vec::new();
        }
        let lang = self.lang();
        let clip_text = ctx
            .clipboard
            .as_ref()
            .map(|c| c.text.as_str())
            .unwrap_or("");
        let Ok(list) = self.entries.read() else {
            return Vec::new();
        };
        let path_str = self.path.to_string_lossy().into_owned();

        let mut out = Vec::new();
        for item in list.iter() {
            let score = if dedicated && needle.is_empty() {
                8_200
            } else if item.entry.keyword.eq_ignore_ascii_case(needle) {
                9_800
            } else {
                let Some(s) = score_match(needle, &item.indexed) else {
                    continue;
                };
                if dedicated { s + 1_200 } else { s }
            };
            let expanded = expand_template(&item.entry.template, clip_text);
            let single_line = expanded.replace(['\r', '\n'], " ");
            out.push(ResultItem {
                id: format!("snip:{}", item.entry.keyword),
                provider_id: self.id().into(),
                title: format!("{} · {}", item.entry.keyword, item.entry.title),
                subtitle: single_line.chars().take(90).collect(),
                category: ResultCategory::Plugin,
                score,
                icon: IconSpec::Monogram("SNP".into()),
                badge: Some("SNIPPET".into()),
                copy_text: Some(expanded.clone()),
                actions: vec![
                    ActionSpec {
                        id: "paste_snip".into(),
                        label: lang.pick("直接粘贴片段", "Paste Snippet").into(),
                        shortcut: Some("Enter".into()),
                        kind: ActionKind::CopyText {
                            text: expanded.clone(),
                            paste_immediately: true,
                        },
                    },
                    ActionSpec {
                        id: "copy_snip".into(),
                        label: lang.pick("仅复制到剪贴板", "Copy Only").into(),
                        shortcut: Some("Ctrl+Enter".into()),
                        kind: ActionKind::CopyText {
                            text: expanded.clone(),
                            paste_immediately: false,
                        },
                    },
                    ActionSpec {
                        id: "edit_snippets".into(),
                        label: lang.pick("编辑 snippets.toml", "Edit snippets.toml").into(),
                        shortcut: None,
                        kind: ActionKind::LaunchPath {
                            path: path_str.clone(),
                            args: None,
                            working_dir: None,
                        },
                    },
                ],
                preview: Some(PreviewSpec::Text {
                    title: format!("Snippet: {}", item.entry.title),
                    body: expanded,
                }),
            });
        }
        out.sort_by_key(|a| std::cmp::Reverse(a.score));
        out.truncate(ctx.limit.min(20));
        out
    }

    fn reload(&self) {
        let active_path = snippets_file_path();
        let fresh = load_indexed_snippets(&active_path);
        if let Ok(mut guard) = self.entries.write() {
            *guard = fresh;
        }
    }
}

pub fn expand_template(tpl: &str, clipboard_text: &str) -> String {
    expand_snippet_template(tpl, clipboard_text)
}

fn load_indexed_snippets(path: &std::path::Path) -> Vec<IndexedSnippet> {
    load_or_init_snippets_at(path)
        .into_iter()
        .map(|entry| {
            let corpus = format!("{} {} {}", entry.keyword, entry.title, entry.tags.join(" "));
            IndexedSnippet {
                indexed: IndexedText::new(&corpus),
                entry,
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn expands_dynamic_snippet_placeholders() {
        let rendered = expand_template("id={{uuid}} clip={{clipboard}}", "hello_tomoyo");
        assert!(rendered.contains("clip=hello_tomoyo"));
        assert!(!rendered.contains("{{uuid}}"));
        assert!(rendered.len() > 20);
    }
}
