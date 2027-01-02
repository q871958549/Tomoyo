//! Inline `#todo` query items and `toggle_todo` action helpers for `KnowledgeHubProvider`.

use crate::knowledge_hub_scan::{HubEntry, HubSource};
use std::path::Path;
use tomoyo_core::Lang;
use tomoyo_protocol::{ActionKind, ActionSpec, IconSpec, PreviewSpec, ResultCategory, ResultItem};

pub(crate) fn parse_todo_query(raw: &str) -> Option<&str> {
    let t = raw.trim();
    t.strip_prefix("#todo")
        .filter(|rest| rest.is_empty() || rest.starts_with(char::is_whitespace))
        .map(str::trim)
}

pub(crate) fn read_note_todos(path: &Path) -> Vec<tomoyo_core::NoteTodoLine> {
    if std::fs::metadata(path).map(|m| m.len()).unwrap_or(u64::MAX) > 128 * 1024 {
        return Vec::new();
    }
    std::fs::read_to_string(path)
        .map(|raw| tomoyo_core::extract_note_todo_lines(&raw))
        .unwrap_or_default()
}

pub(crate) fn make_toggle_todo_action(
    path: &Path,
    line_idx: usize,
    id: String,
    label: String,
    shortcut: Option<String>,
) -> Option<ActionSpec> {
    let fname = path.file_name()?.to_string_lossy().into_owned();
    let parent = path.parent()?.to_string_lossy().into_owned();
    Some(ActionSpec {
        id,
        label,
        shortcut,
        kind: ActionKind::PluginExecute {
            plugin_id: tomoyo_core::PLUGIN_NOTES.into(),
            action_id: "toggle_todo".into(),
            payload: serde_json::json!({ "file_name": fname, "dir": parent, "line_idx": line_idx }),
        },
    })
}

pub(crate) fn build_todo_items(
    entries: &[HubEntry],
    needle: &str,
    provider_id: &str,
    limit: usize,
    lang: Lang,
) -> Vec<ResultItem> {
    let needle_low = needle.to_ascii_lowercase();
    let mut rows = Vec::new();
    for entry in entries {
        if entry.source != HubSource::Note || entry.todo_open + entry.todo_done == 0 {
            continue;
        }
        let Some(p) = entry.path.as_ref() else { continue; };
        let Some(fname) = p.file_name().map(|s| s.to_string_lossy().into_owned()) else { continue; };
        let full_path = p.to_string_lossy().into_owned();
        let title_low = entry.title.to_ascii_lowercase();
        for td in read_note_todos(p) {
            if !needle_low.is_empty()
                && !td.text.to_ascii_lowercase().contains(&needle_low)
                && !title_low.contains(&needle_low)
            {
                continue;
            }
            let Some(toggle_act) = make_toggle_todo_action(
                p,
                td.line_idx,
                "toggle_todo".into(),
                lang.pick(
                    if td.done { "重新打开待办" } else { "勾选完成待办" },
                    if td.done { "Reopen Todo" } else { "Mark Done" },
                )
                .into(),
                Some("Enter".into()),
            ) else {
                continue;
            };
            let mark = if td.done { "☑" } else { "☐" };
            let hint = lang.pick(
                if td.done { "回车重新打开待办" } else { "回车直接勾选完成" },
                if td.done { "Enter to reopen todo" } else { "Enter to mark done" },
            );
            let item = ResultItem {
                id: format!("hub:todo:{fname}:{}", td.line_idx),
                provider_id: provider_id.into(),
                title: format!("{mark} {}", td.text),
                subtitle: format!("{} · {hint}", entry.title),
                category: ResultCategory::Plugin,
                score: if td.done { 7_800 } else { 9_200 } + (entry.mtime_unix / 86_400).min(120) as i64,
                icon: IconSpec::Monogram(if td.done { "OK" } else { "DO" }.into()),
                badge: Some(if td.done { "DONE" } else { "TODO" }.into()),
                copy_text: Some(td.text.clone()),
                actions: vec![
                    toggle_act,
                    ActionSpec {
                        id: "open_note".into(),
                        label: lang.pick("打开原文件", "Open Markdown File").into(),
                        shortcut: Some("Ctrl+Enter".into()),
                        kind: ActionKind::LaunchPath { path: full_path.clone(), args: None, working_dir: None },
                    },
                ],
                preview: Some(PreviewSpec::Text {
                    title: format!("{} · Todo", entry.title),
                    body: format!("{mark} {}\n\n{}", td.text, entry.body),
                }),
            };
            rows.push((td.done, entry.mtime_unix, td.line_idx, item));
        }
    }
    rows.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| b.1.cmp(&a.1)).then_with(|| a.2.cmp(&b.2)));
    rows.into_iter().take(limit).map(|(_, _, _, it)| it).collect()
}
