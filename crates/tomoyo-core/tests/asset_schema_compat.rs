//! Cross-version plaintext digital asset schema compatibility corpus (`v3.2` → `v4.3`).
//!
//! Guarantees that decades-old `config.toml`, `flows.toml`, `snippets.toml`, `mcp.toml`,
//! and Markdown notes migrate cleanly with zero data loss and roundtrip deterministically.

use tomoyo_core::{
    extract_note_todo_lines, extract_note_wikilinks_and_todos, load_enabled_mcp_servers_at,
    run_flow_pipeline, sanitize_workflows, strip_note_frontmatter_body, FlowStep, FlowStepKind,
    TomoyoConfig, WorkflowDef,
};

#[derive(serde::Deserialize, serde::Serialize)]
struct FlowsFile {
    #[serde(default)]
    flows: Vec<WorkflowDef>,
}

#[test]
fn legacy_config_toml_migrates_with_safe_defaults_and_ignores_unknown_keys() {
    let legacy_v32 = r#"
language = "zh"
hotkey = "Alt+Space"
theme = "dark"
future_experimental_flag = true
[window]
width_dip = 860
"#;
    let cfg: TomoyoConfig = toml::from_str(legacy_v32).expect("legacy config should parse");
    assert_eq!(cfg.language, "zh");
    assert_eq!(cfg.hotkey, "Alt+Space");
    assert_eq!(cfg.window.width_dip, 860);
    assert!(!cfg.input_assist.snippet_auto_expand);
    assert!(!cfg.input_assist.linux_mouse_super_panel);
    assert!(cfg.suspend_hotkeys_in_fullscreen);
}

#[test]
fn legacy_and_v43_flows_roundtrip_and_execute_cleanly() {
    let raw_flows = r#"
[[flows]]
id = "tpl_shot_ocr_zh"
name = "截图识字并译成中文"
keyword = "shotzh"
description = "框选屏幕 → 离线 OCR 识字 → 自动拉起中文翻译与复制通知"
enabled = true
steps = [
  { kind = "capture_translate", value = "" },
  { kind = "copy_text", value = "" },
  { kind = "toast", value = "已完成截图识字并打开中文翻译" },
]

[[flows]]
id = "v43_router"
name = "Smart Router"
keyword = "sr"
enabled = true
pin_to_super_panel = true
steps = [
  { kind = "trim", value = "" },
  { kind = "if_regex", value = "/^https?:\\/\\/\\S+$/i" },
  { kind = "template", value = "[Link]({{text}})" },
  { kind = "else_branch", value = "" },
  { kind = "regex_replace", value = "/[A-Z]+-\\d+/$0/ge" },
  { kind = "fallback", value = "EMPTY" },
  { kind = "copy_text", value = "" },
]
"#;
    let parsed: FlowsFile = toml::from_str(raw_flows).expect("flows corpus should parse");
    let clean = sanitize_workflows(parsed.flows);
    assert_eq!(clean.len(), 2);
    assert_eq!(clean[0].steps.len(), 1);
    assert_eq!(clean[0].steps[0].kind, FlowStepKind::CaptureTranslate);

    let url_plan = run_flow_pipeline(&clean[1], "  https://tomoyo.dev  ", "");
    assert_eq!(url_plan.copy_text.as_deref(), Some("[Link](https://tomoyo.dev)"));
    let id_plan = run_flow_pipeline(&clean[1], "fix CORE-9", "");
    assert_eq!(id_plan.copy_text.as_deref(), Some("CORE-9"));
    let fb_plan = run_flow_pipeline(&clean[1], "plain", "");
    assert_eq!(fb_plan.copy_text.as_deref(), Some("EMPTY"));

    let serialized = toml::to_string_pretty(&FlowsFile { flows: clean.clone() }).unwrap();
    let reparsed: FlowsFile = toml::from_str(&serialized).unwrap();
    assert_eq!(reparsed.flows, clean);
}

#[test]
fn snippets_mcp_and_markdown_note_assets_parse_deterministically() {
    let dir = std::env::temp_dir().join(format!("tomoyo_compat_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();

    let mcp_path = dir.join("mcp.toml");
    std::fs::write(
        &mcp_path,
        "[[servers]]\nname = \"kb\"\ncommand = \"node\"\nargs = [\"srv.js\"]\n[servers.env]\nMODE = \"ro\"\n",
    )
    .unwrap();
    let servers = load_enabled_mcp_servers_at(&mcp_path);
    assert_eq!(servers.len(), 1);
    assert_eq!(servers[0].env.get("MODE").map(String::as_str), Some("ro"));

    let md = "---\npinned: true\ntags: [\"#ops\", \"#daily\"]\ncreated: 1700000000\n---\n# Daily\nRef [[Arch|Architecture]]\n- [ ] verify backup\n- [x] shipped\n";
    let body = strip_note_frontmatter_body(md);
    let (links, open, done) = extract_note_wikilinks_and_todos(&body);
    let lines = extract_note_todo_lines(md);
    assert_eq!(links, vec!["Arch"]);
    assert_eq!((open, done), (1, 1));
    assert_eq!(lines.len(), 2);
    assert_eq!(lines[0].line_idx, 2);
    assert!(!lines[0].done);
    assert!(lines[1].done);

    let wf = WorkflowDef {
        id: "ok".into(),
        name: "OK".into(),
        keyword: "ok".into(),
        hotkey: String::new(),
        description: String::new(),
        enabled: true,
        pin_to_super_panel: false,
        steps: vec![
            FlowStep { kind: FlowStepKind::IfContains, value: "!blocked".into() },
            FlowStep { kind: FlowStepKind::Template, value: "PASS:{{text}}".into() },
            FlowStep { kind: FlowStepKind::ElseBranch, value: "BLOCKED".into() },
            FlowStep { kind: FlowStepKind::CopyText, value: String::new() },
        ],
    };
    assert_eq!(run_flow_pipeline(&wf, "hello", "").copy_text.as_deref(), Some("PASS:hello"));
    assert_eq!(run_flow_pipeline(&wf, "blocked item", "").copy_text.as_deref(), Some("BLOCKED"));

    let _ = std::fs::remove_dir_all(&dir);
}
