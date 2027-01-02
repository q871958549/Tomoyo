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
fn searches_links_backlinks_todos_and_quick_append() {
    let dir = std::env::temp_dir().join(format!("tomoyo_hub_test_{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    let notes_dir = dir.join("notes");
    fs::create_dir_all(&notes_dir).unwrap();
    let note_path = notes_dir.join("kwin.md");
    fs::write(
        &note_path,
        "---\ntags: [wayland]\npinned: true\n---\n# KWin Checklist\nLinks [[PortalDoc]] token42\n- [ ] check pin\n- [x] done\n",
    )
    .unwrap();
    fs::write(notes_dir.join("portal.md"), "# PortalDoc\nShortcut config notes\n").unwrap();
    let clips_path = dir.join("pinned_clips.json");
    fs::write(
        &clips_path,
        r#"[{"text":"api_secret_token42","tag":"ops","note":"staging","source_app":"kitty","captured_at_unix":1700000000,"pinned":true}]"#,
    )
    .unwrap();
    let snips_path = dir.join("snippets.toml");
    fs::write(&snips_path, "[[snippets]]\nkeyword = \"tok\"\ntitle = \"Token42 Hint\"\ntemplate = \"token42\"\n").unwrap();
    let flows_path = dir.join("flows.toml");
    fs::write(&flows_path, "[[flows]]\nid = \"f1\"\nname = \"Token42 Flow\"\nkeyword = \"tflow\"\nenabled = true\n[[flows.steps]]\nkind = \"trim\"\n").unwrap();

    let cfg = Arc::new(RwLock::new(TomoyoConfig::default()));
    let hub = KnowledgeHubProvider::with_paths(
        cfg,
        HubPaths {
            notes_dirs: vec![notes_dir.clone()],
            pinned_clips_path: clips_path,
            snippets_path: snips_path,
            flows_path,
        },
    );

    let qa = hub.query(&make_ctx(Some("hub"), "hub + note #kde", "+ note #kde"));
    assert_eq!(qa.len(), 1);
    assert_eq!(qa[0].id, "hub:quick_append");
    assert!(matches!(qa[0].actions[0].kind, ActionKind::PluginExecute { ref action_id, .. } if action_id == "append_daily"));

    let kwin = hub.query(&make_ctx(Some("hub"), "hub #note KWin", "#note KWin"));
    assert_eq!(kwin[0].badge.as_deref(), Some("☐ 1/2"));
    assert!(kwin[0].actions.iter().any(|a| a.id == "wl:PortalDoc"));
    assert!(kwin[0].actions.iter().any(|a| a.id == "toggle_first_todo"));

    let todos = hub.query(&make_ctx(Some("hub"), "hub #todo", "#todo"));
    assert_eq!(todos.len(), 2);
    assert_eq!(todos[0].badge.as_deref(), Some("TODO"));
    assert!(todos[0].title.contains("check pin"));
    assert!(matches!(
        &todos[0].actions[0].kind,
        ActionKind::PluginExecute { plugin_id, action_id, payload }
            if plugin_id == tomoyo_core::PLUGIN_NOTES
                && action_id == "toggle_todo"
                && payload["file_name"] == "kwin.md"
                && payload["line_idx"] == 2
    ));
    assert_eq!(todos[1].badge.as_deref(), Some("DONE"));

    let portal = hub.query(&make_ctx(Some("hub"), "hub #note PortalDoc", "#note PortalDoc"));
    assert!(portal[0].actions.iter().any(|a| a.id == "bl:KWin Checklist"));

    let filtered_todo = hub.query(&make_ctx(Some("hub"), "hub #todo pin", "#todo pin"));
    assert_eq!(filtered_todo.len(), 1);
    assert!(filtered_todo[0].title.contains("check pin"));

    assert!(hub.query(&make_ctx(None, "to", "")).is_empty());
    let global = hub.query(&make_ctx(None, "token42", ""));
    assert!(!global.is_empty() && global.len() <= 3);
    assert!(global.iter().all(|r| r.id.starts_with("hub:note:") || r.id.starts_with("hub:clip:")));
    let _ = fs::remove_dir_all(&dir);
}
