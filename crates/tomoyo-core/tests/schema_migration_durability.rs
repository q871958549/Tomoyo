//! Cross-decade plaintext asset & config schema migration durability tests (Stage 8).
//!
//! Guarantees historical v1–v4 TOML assets upgrade cleanly without manual editing and that
//! future-version unknown keys never break deserialization when syncing across machines.

use serde::Deserialize;
use tomoyo_core::{
    migrate_legacy_plugin_config, run_flow_pipeline_with_llm, sanitize_config,
    sanitize_workflows, FlowStepKind, LocalConfigOverride, TomoyoConfig, WorkflowDef,
    PLUGIN_CAPTURE, PLUGIN_CLIPBOARD, PLUGIN_TRANSLATE,
};

#[derive(Debug, Deserialize)]
struct FlowsFileCompat {
    #[serde(default)]
    flows: Vec<WorkflowDef>,
}

#[test]
fn config_toml_v1_minimal_migrates_with_safe_defaults() {
    let raw_v1 = r#"
hotkey = "Ctrl+Space"
theme = "midnight"
language = "zh"
"#;
    let mut cfg: TomoyoConfig = toml::from_str(raw_v1).expect("minimal v1 config.toml must parse");
    sanitize_config(&mut cfg);
    assert_eq!(cfg.hotkey, "Ctrl+Space");
    assert_eq!(cfg.theme, "midnight");
    assert_eq!(cfg.language, "zh");
    assert!(cfg.auto_preview);
    assert!(cfg.hibernate_delay_secs >= 1);
    assert!(cfg.apps.auto_detect_desktop_organizers);
}

#[test]
fn config_toml_v2_legacy_plugins_and_future_unknown_keys_survive() {
    let raw_v2_and_future = r#"
schema_version = 99
hotkey = "Alt+Space"
theme = "unknown_legacy_theme"
hibernate_delay_secs = 0

[typography]
font_family = "LXGW WenKai Screen"
title_weight = 9999
title_size = 99

[clipboard]
hotkey = "Alt+C"
max_persisted_items = 750

[capture]
hotkey = "F1"
ocr_hotkey = "F4"
record_format = "gif"

[translate]
hotkey = "Ctrl+Shift+T"

[future_v6_section]
experimental_flag = true
future_budget_mb = 24
"#;
    let mut cfg: TomoyoConfig =
        toml::from_str(raw_v2_and_future).expect("v2 + future unknown keys must still parse");
    sanitize_config(&mut cfg);
    assert!(migrate_legacy_plugin_config(&mut cfg));
    assert_eq!(cfg.theme, "dark");
    assert!(cfg.hibernate_delay_secs >= 1);
    assert!(cfg.typography.title_size <= 24);
    assert_eq!(
        cfg.plugin_hotkeys
            .get(&format!("{PLUGIN_CLIPBOARD}:open_cb"))
            .map(String::as_str),
        Some("Alt+C")
    );
    assert_eq!(
        cfg.plugin_hotkeys
            .get(&format!("{PLUGIN_CAPTURE}:ocr"))
            .map(String::as_str),
        Some("F4")
    );
    assert_eq!(
        cfg.plugin_hotkeys
            .get(&format!("{PLUGIN_TRANSLATE}:selection_translate"))
            .map(String::as_str),
        Some("Ctrl+Shift+T")
    );
    assert!(!migrate_legacy_plugin_config(&mut cfg));
}

#[test]
fn config_toml_dual_machine_local_override_roundtrip() {
    let mut work_pc = TomoyoConfig {
        theme: "light".into(),
        ..Default::default()
    };
    work_pc.apps.extra_dirs = vec!["D:/WorkTools".into()];
    work_pc.capture.save_dir = "D:/Captures/Work".into();
    work_pc.window.custom_x = Some(420);
    work_pc.window.custom_y = Some(190);
    let raw_local = toml::to_string_pretty(&LocalConfigOverride::from_config(&work_pc)).unwrap();
    let parsed_local: LocalConfigOverride = toml::from_str(&raw_local).unwrap();

    let mut synced_from_home = TomoyoConfig {
        theme: "midnight".into(),
        ..Default::default()
    };
    synced_from_home.apps.extra_dirs = vec!["/home/timmy/Applications".into()];
    synced_from_home.capture.save_dir = "/home/timmy/Pictures/Tomoyo".into();
    synced_from_home.window.custom_x = Some(10);

    parsed_local.apply_to(&mut synced_from_home);
    // Portable appearance stays from synced config; local paths stay machine-scoped.
    assert_eq!(synced_from_home.theme, "midnight");
    assert_eq!(synced_from_home.apps.extra_dirs, vec!["D:/WorkTools"]);
    assert_eq!(synced_from_home.capture.save_dir, "D:/Captures/Work");
    assert_eq!(synced_from_home.window.custom_x, Some(420));
    assert_eq!(synced_from_home.window.custom_y, Some(190));
}

#[test]
fn flows_toml_v2_to_v35_migration_and_pipeline_durability() {
    let raw_flows = r#"
[[flows]]
id = "legacy_v2_clean"
name = "旧版工作流"
keyword = "old"
enabled = true
steps = [
  { kind = "read_clipboard" },
  { kind = "single_line" },
  { kind = "copy_text" },
]

[[flows]]
id = "modern_v35_branch"
name = "智能错误分流"
keyword = "fix"
pin_to_super_panel = true
steps = [
  { kind = "if_contains", value = "error|panic" },
  { kind = "llm_transform", value = "explain" },
  { kind = "fallback", value = "NO_ERR:{{text}}" },
  { kind = "window_layout", value = "right_half" },
  { kind = "copy_text" },
]
"#;
    let parsed: FlowsFileCompat = toml::from_str(raw_flows).expect("flows.toml must parse cleanly");
    let sanitized = sanitize_workflows(parsed.flows);
    assert_eq!(sanitized.len(), 2);
    assert!(!sanitized[0].pin_to_super_panel);
    assert!(sanitized[1].pin_to_super_panel);
    assert_eq!(sanitized[1].steps[0].kind, FlowStepKind::IfContains);

    let err_plan = run_flow_pipeline_with_llm(&sanitized[1], "thread 'main' panicked", "", |_, _| {
        Err("offline".into())
    })
    .expect("fallback guards LLM failure");
    assert!(err_plan.final_text.starts_with("NO_ERR:"));
    assert_eq!(err_plan.window_layout.as_deref(), Some("right_half"));
}
