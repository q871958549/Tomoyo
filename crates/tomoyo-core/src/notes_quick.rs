//! Shared quick-capture daily Markdown appender, `[[wikilink]]` & task parser.
//!
//! Used by both `tomoyo-providers::KnowledgeHubProvider` (`hub + ...`, `hub todo ...`)
//! and `plugins/official-notes` (`append_daily`) with zero duplicated frontmatter logic.

use chrono::Local;
use std::fs;
use std::path::{Path, PathBuf};

const MAX_WIKILINKS: usize = 8;
const MAX_TAGS: usize = 6;

/// Single Markdown task item extracted with its 0-based index into frontmatter-stripped `body.lines()`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NoteTodoLine {
    pub line_idx: usize,
    pub done: bool,
    pub text: String,
}

/// Strips optional leading YAML frontmatter (`---\n...\n---`) matching `official-notes` 1:1.
pub fn strip_note_frontmatter_body(raw: &str) -> String {
    let normalized = raw.replace("\r\n", "\n");
    let Some(rest) = normalized.strip_prefix("---\n") else {
        return normalized;
    };
    let mut lines = rest.lines();
    let mut closed = false;
    for line in lines.by_ref() {
        if line.trim() == "---" {
            closed = true;
            break;
        }
    }
    if !closed {
        return normalized;
    }
    let remainder: Vec<&str> = lines.collect();
    remainder.join("\n").trim_start_matches('\n').to_string()
}

/// Extracts up to 24 checkbox todo lines whose `line_idx` aligns 1:1 with `official-notes::toggle_todo_in_body`.
pub fn extract_note_todo_lines(raw_markdown: &str) -> Vec<NoteTodoLine> {
    let body = strip_note_frontmatter_body(raw_markdown);
    let mut out = Vec::new();
    for (line_idx, line) in body.lines().enumerate() {
        let t = line.trim_start();
        let parsed = t
            .strip_prefix("- [ ] ")
            .or_else(|| t.strip_prefix("* [ ] "))
            .map(|s| (false, s))
            .or_else(|| {
                t.strip_prefix("- [x] ")
                    .or_else(|| t.strip_prefix("- [X] "))
                    .or_else(|| t.strip_prefix("* [x] "))
                    .or_else(|| t.strip_prefix("* [X] "))
                    .map(|s| (true, s))
            });
        if let Some((done, rest)) = parsed {
            let text = rest.trim();
            if !text.is_empty() {
                out.push(NoteTodoLine { line_idx, done, text: text.chars().take(120).collect() });
                if out.len() >= 24 {
                    break;
                }
            }
        }
    }
    out
}

/// Extracts unique `[[Target]]` wikilinks (supporting `[[Target|Alias]]`) and task counts.
pub fn extract_note_wikilinks_and_todos(body: &str) -> (Vec<String>, usize, usize) {
    let mut links = Vec::new();
    let mut rest = body;
    while let Some(open) = rest.find("[[") {
        let after = &rest[open + 2..];
        let Some(close) = after.find("]]") else { break };
        let inner = &after[..close];
        rest = &after[close + 2..];
        let target = inner.split('|').next().unwrap_or("").trim();
        if !target.is_empty()
            && !target.contains('\n')
            && !target.contains('\r')
            && !links.iter().any(|x: &String| x.eq_ignore_ascii_case(target))
        {
            links.push(target.chars().take(64).collect());
            if links.len() >= MAX_WIKILINKS {
                break;
            }
        }
    }
    let (mut open_cnt, mut done_cnt) = (0usize, 0usize);
    for line in body.lines() {
        let t = line.trim_start();
        if t.starts_with("- [ ] ") || t.starts_with("* [ ] ") {
            open_cnt += 1;
        } else if t.starts_with("- [x] ")
            || t.starts_with("- [X] ")
            || t.starts_with("* [x] ")
            || t.starts_with("* [X] ")
        {
            done_cnt += 1;
        }
    }
    (links, open_cnt, done_cnt)
}

/// Normalizes inline `#tag` tokens (capped at 6 tags) while preserving the cleaned entry text.
pub fn parse_quick_capture_tags(raw: &str) -> (String, Vec<String>) {
    let mut tags = Vec::new();
    for tok in raw.split_whitespace() {
        if let Some(after) = tok.strip_prefix('#') {
            let clean: String = after
                .chars()
                .take_while(|c| c.is_alphanumeric() || matches!(c, '_' | '-'))
                .collect();
            if !clean.is_empty() {
                let norm = format!("#{}", clean.to_lowercase());
                if !tags.iter().any(|t: &String| t == &norm) && tags.len() < MAX_TAGS {
                    tags.push(norm);
                }
            }
        }
    }
    (raw.trim().to_string(), tags)
}

fn format_quick_bullet(entry: &str, hm: &str) -> String {
    let t = entry.trim();
    if let Some(rest) = t
        .strip_prefix("todo:")
        .or_else(|| t.strip_prefix("TODO:"))
        .or_else(|| t.strip_prefix("[ ] "))
    {
        format!("- [ ] {}", rest.trim())
    } else {
        format!("- **{hm}** {t}")
    }
}

fn merge_frontmatter_tags_and_updated(raw: &str, new_tags: &[String], now_unix: u64) -> String {
    let Some(rest) = raw.strip_prefix("---\n").or_else(|| raw.strip_prefix("---\r\n")) else {
        return raw.to_string();
    };
    let Some(end_idx) = rest.find("\n---").map(|i| i + 1) else {
        return raw.to_string();
    };
    let fm = &rest[..end_idx];
    let tail = &rest[end_idx..];
    let mut lines: Vec<String> = fm.lines().map(String::from).collect();
    let mut saw_updated = false;
    let mut saw_inline_tags = false;

    for line in &mut lines {
        let trimmed = line.trim();
        if trimmed.starts_with("updated:") {
            *line = format!("updated: {now_unix}");
            saw_updated = true;
        } else if let Some(val) = trimmed.strip_prefix("tags:") {
            let v = val.trim();
            if v.starts_with('[') && v.ends_with(']') {
                saw_inline_tags = true;
                let mut existing: Vec<String> = v[1..v.len() - 1]
                    .split(',')
                    .map(|s| s.trim().trim_matches(|c| c == '"' || c == '\'').to_string())
                    .filter(|s| !s.is_empty())
                    .collect();
                for tg in new_tags {
                    if !existing.iter().any(|e| e.eq_ignore_ascii_case(tg)) {
                        existing.push(tg.clone());
                    }
                }
                let joined = existing
                    .iter()
                    .map(|t| format!("\"{t}\""))
                    .collect::<Vec<_>>()
                    .join(", ");
                *line = format!("tags: [{joined}]");
            }
        }
    }
    if !saw_updated {
        lines.push(format!("updated: {now_unix}"));
    }
    if !saw_inline_tags && !new_tags.is_empty() && !lines.iter().any(|l| l.trim().starts_with("tags:")) {
        let joined = new_tags.iter().map(|t| format!("\"{t}\"")).collect::<Vec<_>>().join(", ");
        lines.push(format!("tags: [{joined}]"));
    }
    format!("---\n{}\n{tail}", lines.join("\n"))
}

fn write_atomic(path: &Path, body: &str) -> Result<(), String> {
    let tmp = path.with_extension("md.tmp");
    fs::write(&tmp, body).map_err(|e| format!("写入临时速记失败: {e}"))?;
    if fs::rename(&tmp, path).is_err() {
        fs::copy(&tmp, path).map_err(|e| format!("覆盖速记文件失败: {e}"))?;
        let _ = fs::remove_file(&tmp);
    }
    Ok(())
}

/// Appends a timestamped bullet (or `- [ ] ` todo item) to `<dir>/YYYY-MM-DD.md`.
pub fn append_daily_quick_note_in(dir: &Path, raw_entry: &str) -> Result<PathBuf, String> {
    let (cleaned, tags) = parse_quick_capture_tags(raw_entry);
    if cleaned.is_empty() {
        return Err("速记内容不能为空".into());
    }
    fs::create_dir_all(dir).map_err(|e| format!("创建备忘录目录失败: {e}"))?;
    let now = Local::now();
    let ymd = now.format("%Y-%m-%d").to_string();
    let hm = now.format("%H:%M").to_string();
    let now_unix = now.timestamp().max(0) as u64;
    let bullet = format_quick_bullet(&cleaned, &hm);
    let path = dir.join(format!("{ymd}.md"));

    let next_body = if path.is_file() {
        let existing = fs::read_to_string(&path).map_err(|e| format!("读取今日速记失败: {e}"))?;
        let merged = merge_frontmatter_tags_and_updated(&existing, &tags, now_unix);
        if merged.ends_with('\n') {
            format!("{merged}{bullet}\n")
        } else {
            format!("{merged}\n{bullet}\n")
        }
    } else {
        let mut all_tags = vec!["#daily".to_string()];
        for tg in &tags {
            if !all_tags.iter().any(|t| t.eq_ignore_ascii_case(tg)) {
                all_tags.push(tg.clone());
            }
        }
        let tags_json = all_tags.iter().map(|t| format!("\"{t}\"")).collect::<Vec<_>>().join(", ");
        format!(
            "---\npinned: false\ntags: [{tags_json}]\ncreated: {now_unix}\nupdated: {now_unix}\nsource: \"hub\"\n---\n# {ymd} 每日速记\n\n{bullet}\n"
        )
    };
    write_atomic(&path, &next_body)?;
    Ok(path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_wikilinks_todos_and_appends_daily_note_atomically() {
        let body = "See [[Wayland]] and [[KWin|Window Mgr]] and [[Wayland]].\n- [ ] task A\n- [x] task B\n* [ ] task C\n";
        let (links, open, done) = extract_note_wikilinks_and_todos(body);
        assert_eq!(links, vec!["Wayland", "KWin"]);
        assert_eq!((open, done), (2, 1));

        let dir = std::env::temp_dir().join(format!("tomoyo_notes_quick_{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let p1 = append_daily_quick_note_in(&dir, "Check [[Portal]] #kde").unwrap();
        let p2 = append_daily_quick_note_in(&dir, "todo: ship patch #dev").unwrap();
        assert_eq!(p1, p2);
        let saved = fs::read_to_string(&p1).unwrap();
        assert!(saved.contains("#daily") && saved.contains("#kde") && saved.contains("#dev"));
        assert!(saved.contains("Check [[Portal]] #kde"));
        assert!(saved.contains("- [ ] ship patch #dev"));
        assert!(append_daily_quick_note_in(&dir, "   ").is_err());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn extracts_todo_lines_with_body_relative_indices() {
        let raw = "---\ntags: [ops]\npinned: true\n---\n\n# Sprint\n- [ ] first task\n* [x] done task\n  - [ ] nested\n";
        let body = strip_note_frontmatter_body(raw);
        let body_lines: Vec<&str> = body.lines().collect();
        let todos = extract_note_todo_lines(raw);
        assert_eq!(todos.len(), 3);
        assert_eq!((todos[0].line_idx, todos[0].done, todos[0].text.as_str()), (1, false, "first task"));
        assert!(body_lines[todos[0].line_idx].contains("first task"));
        assert_eq!((todos[1].line_idx, todos[1].done), (2, true));
        assert_eq!((todos[2].line_idx, todos[2].done, todos[2].text.as_str()), (3, false, "nested"));
        assert!(body_lines[todos[2].line_idx].contains("nested"));
    }
}
