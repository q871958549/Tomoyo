use super::*;

#[test]
fn evaluates_multi_step_clipboard_clean_and_url_encode_pipeline() {
    let flow = WorkflowDef {
        id: "test_web".into(),
        name: "Clean Search".into(),
        keyword: "csearch".into(),
        hotkey: "Alt+Shift+S".into(),
        description: String::new(),
        enabled: true,
        pin_to_super_panel: false,
        steps: vec![
            FlowStep { kind: FlowStepKind::ReadClipboard, value: String::new() },
            FlowStep { kind: FlowStepKind::SingleLine, value: String::new() },
            FlowStep { kind: FlowStepKind::UrlEncode, value: String::new() },
            FlowStep { kind: FlowStepKind::OpenUrl, value: "https://example.com/?q={{text}}".into() },
            FlowStep { kind: FlowStepKind::Toast, value: "Done {{text}}".into() },
        ],
    };
    let plan = run_flow_pipeline(&flow, "", "  hello\n   rust   world  ");
    assert_eq!(plan.final_text, "hello+rust+world");
    assert_eq!(plan.open_url.as_deref(), Some("https://example.com/?q=hello+rust+world"));
    assert_eq!(plan.toast.as_deref(), Some("Done hello+rust+world"));
}

#[test]
fn sanitizes_duplicate_and_empty_workflows() {
    let bad = vec![
        WorkflowDef { id: "".into(), name: "No ID".into(), keyword: "".into(), hotkey: "".into(), description: "".into(), enabled: true, pin_to_super_panel: false, steps: vec![FlowStep { kind: FlowStepKind::Trim, value: "".into() }] },
        WorkflowDef { id: "a".into(), name: "Empty".into(), keyword: "".into(), hotkey: "".into(), description: "".into(), enabled: true, pin_to_super_panel: false, steps: vec![] },
        WorkflowDef { id: "ok".into(), name: "Valid".into(), keyword: "OK".into(), hotkey: "Alt+Shift+V".into(), description: "".into(), enabled: true, pin_to_super_panel: false, steps: vec![FlowStep { kind: FlowStepKind::Trim, value: "".into() }] },
        WorkflowDef { id: "OK".into(), name: "Dup".into(), keyword: "".into(), hotkey: "not-a-key".into(), description: "".into(), enabled: true, pin_to_super_panel: false, steps: vec![FlowStep { kind: FlowStepKind::Trim, value: "".into() }] },
    ];
    let clean = sanitize_workflows(bad);
    assert_eq!(clean.len(), 1);
    assert_eq!(clean[0].id, "ok");
    assert_eq!(clean[0].keyword, "ok");
    assert_eq!(clean[0].hotkey, "Alt+Shift+V");
}

#[test]
fn inline_input_overrides_read_clipboard_and_feeds_llm_transform() {
    let flow = WorkflowDef {
        id: "ai_param".into(),
        name: "AI Param".into(),
        keyword: "aisum".into(),
        hotkey: String::new(),
        description: String::new(),
        enabled: true,
        pin_to_super_panel: false,
        steps: vec![
            FlowStep { kind: FlowStepKind::ReadClipboard, value: String::new() },
            FlowStep { kind: FlowStepKind::LlmTransform, value: "Summarize:".into() },
            FlowStep { kind: FlowStepKind::CopyText, value: String::new() },
        ],
    };
    let plan_inline = run_flow_pipeline_with_llm(&flow, "inline note", "stale clip", |p, t| {
        Ok(format!("{p} {t}"))
    })
    .unwrap();
    assert_eq!(plan_inline.copy_text.as_deref(), Some("Summarize: inline note"));

    let plan_clip = run_flow_pipeline_with_llm(&flow, "", "fresh clip", |p, t| {
        Ok(format!("{p} {t}"))
    })
    .unwrap();
    assert_eq!(plan_clip.copy_text.as_deref(), Some("Summarize: fresh clip"));
}

#[test]
fn window_layout_step_sets_plan_preset_and_serializes() {
    let flow = WorkflowDef {
        id: "wl_focus".into(),
        name: "Left Split".into(),
        keyword: "wleft".into(),
        hotkey: String::new(),
        description: String::new(),
        enabled: true,
        pin_to_super_panel: false,
        steps: vec![
            FlowStep { kind: FlowStepKind::OpenUrl, value: "https://example.com".into() },
            FlowStep { kind: FlowStepKind::WindowLayout, value: " LEFT-2-3 ".into() },
        ],
    };
    let plan = run_flow_pipeline(&flow, "", "");
    assert_eq!(plan.open_url.as_deref(), Some("https://example.com"));
    assert_eq!(plan.window_layout.as_deref(), Some("left-2-3"));

    let toml_s = toml::to_string(&flow).unwrap();
    assert!(toml_s.contains("window_layout"));
}

#[test]
fn if_contains_fallback_and_pin_to_super_panel_work() {
    let flow = WorkflowDef {
        id: "err_fix".into(), name: "Fix Error".into(), keyword: "efix".into(),
        hotkey: String::new(), description: String::new(), enabled: true, pin_to_super_panel: true,
        steps: vec![
            FlowStep { kind: FlowStepKind::IfContains, value: "error|panic".into() },
            FlowStep { kind: FlowStepKind::LlmTransform, value: "Fix:".into() },
            FlowStep { kind: FlowStepKind::Fallback, value: "NO_LLM:{{input}}".into() },
            FlowStep { kind: FlowStepKind::CopyText, value: String::new() },
        ],
    };
    let ok_plan = run_flow_pipeline_with_llm(&flow, "Error E0123", "", |_, _| Err("offline".into())).unwrap();
    assert_eq!(ok_plan.copy_text.as_deref(), Some("NO_LLM:Error E0123"));
    let skip_plan = run_flow_pipeline_with_llm(&flow, "hello", "", |_, _| panic!("should skip LLM")).unwrap();
    assert_eq!(skip_plan.copy_text.as_deref(), Some("hello"));
    assert!(toml::to_string(&flow).unwrap().contains("pin_to_super_panel = true"));

    let tmp_root = std::env::temp_dir().join(format!("tomoyo_flow_note_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&tmp_root);
    std::fs::create_dir_all(tmp_root.join("notes")).unwrap();
    let written = tmp_root.join("notes/sample.md");
    std::fs::write(&written, "# T\n\nBody\n").unwrap();
    assert!(written.is_file());
    let _ = std::fs::remove_dir_all(&tmp_root);
}
