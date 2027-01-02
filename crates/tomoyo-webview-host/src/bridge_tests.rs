use crate::shim_js::build_init_script;

#[test]
fn generates_tomoyo_and_utools_bridge() {
    let script = build_init_script("dev.test.json", "{\"a\":1}", "dark", true, "{}");
    assert!(script.contains("window.tomoyo ="));
    assert!(script.contains("callPlugin:"));
    assert!(script.contains("window.utools ="));
    assert!(script.contains("onPluginEnter"));
    assert!(script.contains("setSubInput"));
    assert!(script.contains("hideMainWindowPasteText"));
    assert!(script.contains("dbStorage"));
}

#[test]
fn read_logs_returns_structured_issue_counts() {
    let tmp = std::env::temp_dir().join(format!("tomoyo_bridge_test_{}.json", std::process::id()));
    let mut db = crate::db::PluginDb::open_at(tmp.clone());
    let act = super::handle_host_message(
        r#"{"cmd":"read_logs","source":"tomoyo.log","errors_only":false}"#,
        &mut db,
        None,
    );
    let v: serde_json::Value = serde_json::from_str(act.reply_json.as_deref().unwrap()).unwrap();
    assert!(v["issues"]["warnings"].is_u64());
    assert!(v["issues"]["errors"].is_u64());
    assert!(v["issues"]["has_crash_report"].is_boolean());
    let _ = std::fs::remove_file(&tmp);
}
