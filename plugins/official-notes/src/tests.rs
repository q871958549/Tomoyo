use super::*;
use std::fs;
use store::{create_note_file, load_notes_from, save_note_file, toggle_todo_note};

#[test]
fn frontmatter_todos_backlinks_archive_and_rpc_work_end_to_end() {
    let dir = std::env::temp_dir().join(format!("tomoyo_notes_v2_{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    let p = create_note_file(&dir, "架构备忘", "- [ ] 实现独立工作台\n坚持微内核 #rust [[部署清单]]").unwrap();
    assert!(p.exists());
    let fname = p.file_name().unwrap().to_string_lossy().into_owned();

    let _p2 = create_note_file(&dir, "部署清单", "发布到 GitHub Releases").unwrap();
    let docs = load_notes_from(&dir);
    assert_eq!(docs.len(), 2);
    let linked = docs.iter().find(|d| d.title == "部署清单").unwrap();
    assert_eq!(linked.backlinks.len(), 1);
    assert_eq!(linked.backlinks[0].1, "架构备忘");

    let arch = docs.iter().find(|d| d.file_name == fname).unwrap();
    assert_eq!(arch.todo_open, 1);
    assert_eq!(arch.todo_done, 0);

    let toggled = toggle_todo_note(&dir, &fname, 2).unwrap();
    assert_eq!(toggled.todo_open, 0);
    assert_eq!(toggled.todo_done, 1);

    let mut settings = std::collections::BTreeMap::new();
    settings.insert("notes_dir".into(), serde_json::json!(dir.to_string_lossy()));
    settings.insert("default_tag".into(), serde_json::json!("inbox"));

    let list_res = NotesPlugin
        .call(&PluginCallRequest {
            method: "list".into(),
            params: serde_json::json!({ "filter": "all" }),
            plugin_settings: settings.clone(),
            plugin_secrets: Default::default(),
        })
        .unwrap();
    assert_eq!(list_res["total"], 2);

    let saved = save_note_file(&dir, &fname, "架构备忘 v2", "- [x] 完成\n[[部署清单]]", &["#v2".into()], true).unwrap();
    assert!(saved.pinned);
    assert!(saved.tags.iter().any(|t| t == "#v2"));
    assert!(store::safe_note_path(&dir, "../evil.md", false).is_err());

    archive_note(&dir, &fname).unwrap();
    assert_eq!(load_notes_from(&dir).len(), 1);
    assert_eq!(load_notes_with_archive(&dir, true).len(), 2);
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn query_empty_offers_workbench_and_selection_saves_note() {
    let dir = std::env::temp_dir().join(format!("tomoyo_notes_q_{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    let mut ctx = QueryContext::new("", 1, 15);
    ctx.plugin_settings.insert("notes_dir".into(), serde_json::json!(dir.to_string_lossy()));
    ctx.plugin_settings.insert("default_tag".into(), serde_json::json!("inbox"));

    let empty_hits = NotesPlugin.query(&ctx);
    assert_eq!(empty_hits[0].id, "note:workbench");

    let resp = NotesPlugin.execute(&ExecuteRequest {
        action_id: "save_selection_note".into(),
        item_id: String::new(),
        payload: serde_json::json!({ "text": "Super Panel 一键存备忘测试" }),
        plugin_settings: ctx.plugin_settings,
        plugin_secrets: Default::default(),
    });
    assert!(resp.toast.as_deref().unwrap_or("").contains("已一键存为本地备忘"));
    assert_eq!(load_notes_from(&dir).len(), 1);
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn execute_toggle_todo_flips_checkbox_and_requests_refresh() {
    let dir = std::env::temp_dir().join(format!("tomoyo_notes_toggle_{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    let p = create_note_file(&dir, "待办清单", "- [ ] 补齐热池测试").unwrap();
    let fname = p.file_name().unwrap().to_string_lossy().into_owned();

    let resp = NotesPlugin.execute(&ExecuteRequest {
        action_id: "toggle_todo".into(),
        item_id: String::new(),
        payload: serde_json::json!({
            "file_name": fname,
            "dir": dir.to_string_lossy(),
            "line_idx": 2
        }),
        plugin_settings: Default::default(),
        plugin_secrets: Default::default(),
    });
    assert!(!resp.hide_window);
    assert!(resp.refresh_query);
    assert!(resp.toast.as_deref().unwrap_or("").contains("剩余 0 项未完成"));
    let docs = load_notes_from(&dir);
    assert_eq!(docs[0].todo_open, 0);
    assert_eq!(docs[0].todo_done, 1);

    let err = NotesPlugin.execute(&ExecuteRequest {
        action_id: "toggle_todo".into(),
        item_id: String::new(),
        payload: serde_json::json!({ "file_name": fname, "dir": dir.to_string_lossy(), "line_idx": 99 }),
        plugin_settings: Default::default(),
        plugin_secrets: Default::default(),
    });
    assert!(err.toast.as_deref().unwrap_or("").contains("未找到"));
    let _ = fs::remove_dir_all(&dir);
}
