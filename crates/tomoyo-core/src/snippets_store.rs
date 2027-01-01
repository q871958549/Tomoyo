//! Shared `snippets.toml` storage, placeholder expansion, and zero-regex suffix trigger matcher.

use chrono::Local;
use serde::{Deserialize, Serialize};
use std::collections::VecDeque;
use std::path::{Path, PathBuf};

const MAX_SNIPPETS: usize = 500;
const RING_CAPACITY: usize = 32;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SnippetEntry {
    pub keyword: String,
    pub title: String,
    #[serde(default)]
    pub tags: Vec<String>,
    pub template: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct SnippetsFile {
    #[serde(default)]
    snippets: Vec<SnippetEntry>,
}

pub fn snippets_file_path() -> PathBuf {
    crate::sync_root_dir().join("snippets.toml")
}

pub fn expand_snippet_template(tpl: &str, clipboard_text: &str) -> String {
    let now = Local::now();
    let date = now.format("%Y-%m-%d").to_string();
    let datetime = now.format("%Y-%m-%d %H:%M:%S").to_string();
    let unix = now.timestamp().to_string();
    let mut out = tpl
        .replace("{{date}}", &date)
        .replace("{{datetime}}", &datetime)
        .replace("{{unix}}", &unix)
        .replace("{{clipboard}}", clipboard_text);
    if out.contains("{{uuid}}") {
        out = out.replace("{{uuid}}", &crate::flows_eval::gen_flow_uuid());
    }
    out
}

pub fn default_snippets_toml() -> String {
    r#"# Tomoyo Code Snippets & Quick Templates (`snip <keyword>` or global fuzzy search)
# Placeholders: {{date}}, {{datetime}}, {{unix}}, {{uuid}}, {{clipboard}}

[[snippets]]
keyword = "iso"
title = "当前日期时间 (ISO)"
tags = ["date", "time", "shijian"]
template = "{{datetime}}"

[[snippets]]
keyword = "today"
title = "今日日期 YYYY-MM-DD"
tags = ["riqi", "date"]
template = "{{date}}"

[[snippets]]
keyword = "uuid"
title = "随机生成 UUID v4"
tags = ["id", "guid"]
template = "{{uuid}}"

[[snippets]]
keyword = "stamp"
title = "当前 Unix 秒级时间戳"
tags = ["timestamp", "epoch"]
template = "{{unix}}"

[[snippets]]
keyword = "quote"
title = "Markdown 引用当前剪贴板内容"
tags = ["md", "markdown", "clipboard"]
template = "> {{clipboard}}"
"#
    .to_string()
}

pub fn load_or_init_snippets_at(path: &Path) -> Vec<SnippetEntry> {
    if !path.is_file() {
        if let Some(parent) = path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        let _ = std::fs::write(path, default_snippets_toml());
    }
    let raw = std::fs::read_to_string(path).unwrap_or_else(|_| default_snippets_toml());
    let parsed: SnippetsFile = toml::from_str(&raw).unwrap_or(SnippetsFile {
        snippets: Vec::new(),
    });
    parsed.snippets.into_iter().take(MAX_SNIPPETS).collect()
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SnippetExpandMatch {
    pub keyword: String,
    pub template: String,
    pub erase_chars: usize,
}

/// Deterministic bounded ring-buffer matcher for opt-in global snippet auto-expansion.
pub struct SnippetSuffixMatcher {
    prefix: String,
    entries: Vec<(String, String, bool)>, // (lower_kw, template, has_longer_prefix_sibling)
    buf: VecDeque<char>,
}

impl SnippetSuffixMatcher {
    pub fn new(prefix: &str, snippets: Vec<SnippetEntry>) -> Self {
        let norm_prefix = crate::config::sanitize_trigger_prefix(prefix);
        let lowers: Vec<String> = snippets
            .iter()
            .map(|e| e.keyword.trim().to_ascii_lowercase())
            .collect();
        let mut entries = Vec::with_capacity(snippets.len());
        for (entry, low) in snippets.into_iter().zip(lowers.iter()) {
            if low.is_empty() || low.len() > 24 {
                continue;
            }
            let has_sibling = lowers
                .iter()
                .any(|other| other.len() > low.len() && other.starts_with(low.as_str()));
            entries.push((low.clone(), entry.template, has_sibling));
        }
        entries.sort_by_key(|a| std::cmp::Reverse(a.0.len()));
        Self {
            prefix: norm_prefix,
            entries,
            buf: VecDeque::with_capacity(RING_CAPACITY),
        }
    }

    pub fn reset(&mut self) {
        self.buf.clear();
    }

    pub fn pop_backspace(&mut self) {
        self.buf.pop_back();
    }

    pub fn push_char(&mut self, ch: char) -> Option<SnippetExpandMatch> {
        if !ch.is_ascii() || ch.is_ascii_control() {
            self.reset();
            return None;
        }
        let is_delim = ch == ' ' || ch == '\t';
        if self.buf.len() >= RING_CAPACITY {
            self.buf.pop_front();
        }
        self.buf.push_back(ch);

        let cur: String = self.buf.iter().copied().collect();
        let low = cur.to_ascii_lowercase();
        let prefix_len = self.prefix.chars().count();

        let matched = self.entries.iter().find_map(|(kw, tpl, needs_delim)| {
            let needle = if *needs_delim {
                if !is_delim {
                    return None;
                }
                format!("{}{kw}{ch}", self.prefix)
            } else {
                format!("{}{kw}", self.prefix)
            };
            low.ends_with(&needle).then(|| SnippetExpandMatch {
                keyword: kw.clone(),
                template: tpl.clone(),
                erase_chars: prefix_len + kw.chars().count() + usize::from(*needs_delim),
            })
        });
        if matched.is_some() {
            self.reset();
            return matched;
        }
        if is_delim {
            self.reset();
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(kw: &str, tpl: &str) -> SnippetEntry {
        SnippetEntry { keyword: kw.into(), title: kw.into(), tags: vec![], template: tpl.into() }
    }

    #[test]
    fn matches_unambiguous_and_delimited_prefix_snippets() {
        let mut m = SnippetSuffixMatcher::new(
            ";",
            vec![
                entry("today", "{{date}}"),
                entry("ip", "127.0.0.1"),
                entry("ip6", "::1"),
            ],
        );
        for c in "hi ;todax".chars() {
            assert!(m.push_char(c).is_none());
        }
        m.pop_backspace();
        let hit = m.push_char('y').expect("expected ;today match");
        assert_eq!(hit.keyword, "today");
        assert_eq!(hit.erase_chars, 6);

        for c in ";ip".chars() {
            assert!(m.push_char(c).is_none(), "ambiguous prefix should wait");
        }
        let ip_hit = m.push_char(' ').expect("delimiter should match ;ip");
        assert_eq!(ip_hit.keyword, "ip");
        assert_eq!(ip_hit.erase_chars, 4);

        for c in ";ip".chars() {
            assert!(m.push_char(c).is_none());
        }
        let ip6_hit = m.push_char('6').expect("unambiguous ;ip6 matches immediately");
        assert_eq!(ip6_hit.keyword, "ip6");
        assert_eq!(ip6_hit.erase_chars, 4);
    }
}
