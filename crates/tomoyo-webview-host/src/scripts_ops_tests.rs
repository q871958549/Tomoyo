use super::*;

#[test]
fn preset_install_toggle_create_delete_and_traversal_guard() {
    let dir = std::env::temp_dir().join(format!("tomoyo_scripts_ops_test_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);

    assert!(list_script_commands_at(&dir).is_empty());
    let presets = list_script_presets_at(&dir);
    assert!(presets.iter().any(|p| p.id == "jwt-decode" && !p.installed));

    let msg = install_script_preset_at(&dir, "jwt-decode").unwrap();
    assert!(msg.contains("jwt"));
    let list = list_script_commands_at(&dir);
    assert_eq!(list.len(), 1);
    assert!(list[0].enabled && list[0].valid && list[0].keyword == "jwt");

    // Disable -> rename to .disabled
    toggle_script_command_at(&dir, "json-jwt-decode.py", false).unwrap();
    let list = list_script_commands_at(&dir);
    assert_eq!(list.len(), 1);
    assert!(!list[0].enabled && list[0].file_name == "json-jwt-decode.py.disabled");

    // Re-enable -> rename back to .py
    toggle_script_command_at(&dir, "json-jwt-decode.py.disabled", true).unwrap();
    let list = list_script_commands_at(&dir);
    assert!(list[0].enabled && list[0].file_name == "json-jwt-decode.py");

    // Malformed script still appears for UI editing/removal
    std::fs::write(dir.join("bad.py"), "# missing headers\n").unwrap();
    let list = list_script_commands_at(&dir);
    assert_eq!(list.len(), 2);
    let bad = list.iter().find(|r| r.file_name == "bad.py").unwrap();
    assert!(!bad.valid && !bad.error.is_empty());

    // Toggle super_panel pin
    toggle_script_super_panel_at(&dir, "json-jwt-decode.py", true).unwrap();
    let list = list_script_commands_at(&dir);
    assert!(list.iter().find(|r| r.file_name == "json-jwt-decode.py").unwrap().super_panel);
    toggle_script_super_panel_at(&dir, "json-jwt-decode.py", false).unwrap();
    assert!(!list_script_commands_at(&dir).iter().find(|r| r.file_name == "json-jwt-decode.py").unwrap().super_panel);

    // Create & delete
    create_script_command_at(&dir, "Quick Demo", "py").unwrap();
    assert!(dir.join("quick-demo.py").is_file());
    assert!(create_script_command_at(&dir, "Quick Demo", "py").is_err());
    delete_script_command_at(&dir, "quick-demo.py").unwrap();
    assert!(!dir.join("quick-demo.py").exists());

    // Strict traversal guard
    assert!(toggle_script_command_at(&dir, "../evil.sh", false).is_err());
    assert!(delete_script_command_at(&dir, "..\\evil.ps1").is_err());
    assert!(delete_script_command_at(&dir, "sub/evil.py").is_err());
    assert!(delete_script_command_at(&dir, "notes.txt").is_err());

    let (reply, ok) = scripts_updated_reply(&dir, Ok("ok".into()));
    let v: serde_json::Value = serde_json::from_str(&reply).unwrap();
    assert!(ok && v["event"] == "scripts_updated" && v["scripts"].is_array());

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn duplicate_active_and_disabled_twin_prefers_active() {
    let dir = std::env::temp_dir().join(format!("tomoyo_scripts_twin_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let valid = "# @tomoyo.title Twin\n# @tomoyo.keyword twin\n";
    std::fs::write(dir.join("twin.py"), valid).unwrap();
    std::fs::write(dir.join("twin.py.disabled"), valid).unwrap();

    let rows = list_script_commands_at(&dir);
    assert_eq!(rows.len(), 1);
    assert!(rows[0].enabled && rows[0].file_name == "twin.py");

    let _ = std::fs::remove_dir_all(&dir);
}
