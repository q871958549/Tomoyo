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

#[test]
fn translation_handoff_never_treats_stale_clipboard_as_ocr_or_translation() {
    let mut flow = default_workflows().into_iter().find(|f| f.id == "shot_ocr_tr").unwrap();
    // A saved v4.0 template may still contain copy and toast after the handoff.
    for kind in [FlowStepKind::CopyText, FlowStepKind::PasteText, FlowStepKind::Toast, FlowStepKind::LlmTransform] {
        flow.steps.push(FlowStep { kind, value: "should not run".into() });
    }
    for input in ["", "old input"] {
        let plan = run_flow_pipeline_with_llm(&flow, input, "sentinel", |_, _| panic!("unexpected network step")).unwrap();
        assert_eq!(plan.capture_mode.as_deref(), Some("translate"));
        assert!(plan.final_text.is_empty() && plan.copy_text.is_none() && plan.toast.is_none());
        assert!(!plan.paste_after_hide);
    }
}

#[test]
fn only_stock_capture_templates_are_relabelled_on_upgrade() {
    let mut old = WorkflowDef {
        id: "tpl_shot_ocr_zh_2".into(), name: "截图识字并译成中文 #2".into(),
        description: "框选屏幕 → 离线 OCR 识字 → 自动拉起中文翻译与复制通知".into(),
        keyword: "custom".into(), hotkey: "Alt+Shift+S".into(), enabled: false, pin_to_super_panel: true,
        steps: vec![
            FlowStep { kind: FlowStepKind::CaptureTranslate, value: String::new() },
            FlowStep { kind: FlowStepKind::CopyText, value: String::new() },
            FlowStep { kind: FlowStepKind::Toast, value: "已完成截图识字并打开中文翻译".into() },
        ],
    };
    let mut expected = old.clone();
    expected.steps.truncate(1);
    expected.name = "截图识字，打开翻译 #2".into();
    expected.description = "框选后离线识字，再打开翻译。自行选择复制原文或译文。".into();
    assert_eq!(sanitize_workflows(vec![old.clone()]), vec![expected]);
    old.steps[1].value = "custom".into();
    assert_eq!(sanitize_workflows(vec![old.clone()]), vec![old]);
}

#[test]
fn run_script_step_executes_and_supports_fallback_and_background_check() {
    let flow = WorkflowDef {
        id: "scr_flow".into(),
        name: "Script Flow".into(),
        keyword: "sflow".into(),
        hotkey: String::new(),
        description: String::new(),
        enabled: true,
        pin_to_super_panel: false,
        steps: vec![
            FlowStep { kind: FlowStepKind::Trim, value: String::new() },
            FlowStep { kind: FlowStepKind::RunScript, value: "sha".into() },
            FlowStep { kind: FlowStepKind::Fallback, value: "fallback:{{input}}".into() },
            FlowStep { kind: FlowStepKind::CopyText, value: String::new() },
        ],
    };
    assert!(flow.needs_background_worker());
    let ok = run_flow_pipeline_with_handlers(
        &flow,
        "  hello  ",
        "",
        |_, t| Ok(t.into()),
        |spec, txt, _| Ok(format!("{spec}:{txt}")),
    )
    .unwrap();
    assert_eq!(ok.copy_text.as_deref(), Some("sha:hello"));

    let fb = run_flow_pipeline_with_handlers(
        &flow,
        "  hello  ",
        "",
        |_, t| Ok(t.into()),
        |_, _, _| Err("missing script".into()),
    )
    .unwrap();
    assert_eq!(fb.copy_text.as_deref(), Some("fallback:  hello  "));

    assert_eq!(
        crate::script_exec::extract_script_output("SHA-256\t64 chars\tdeadbeef\n"),
        "deadbeef"
    );
    assert_eq!(
        crate::script_exec::extract_script_output("plain line\nsecond\n"),
        "plain line\nsecond"
    );
}

#[test]
fn script_meta_super_panel_header_roundtrips_and_lists() {
    let tmp = std::env::temp_dir().join(format!("tomoyo_sp_meta_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&tmp);
    std::fs::create_dir_all(&tmp).unwrap();
    let p = tmp.join("demo.py");
    std::fs::write(&p, "#!/usr/bin/env python3\n# @tomoyo.title Demo\n# @tomoyo.keyword demo\nprint('ok')\n").unwrap();
    let m0 = crate::parse_script_file_checked(&p, crate::ScriptExt::Py).unwrap();
    assert!(!m0.super_panel);
    crate::set_script_super_panel_flag(&p, crate::ScriptExt::Py, true).unwrap();
    let listed = crate::list_super_panel_scripts_in(&tmp);
    assert_eq!(listed.len(), 1);
    assert_eq!(listed[0].keyword, "demo");
    crate::set_script_super_panel_flag(&p, crate::ScriptExt::Py, false).unwrap();
    assert!(crate::list_super_panel_scripts_in(&tmp).is_empty());
    let _ = std::fs::remove_dir_all(&tmp);
}

#[test]
fn regex_replace_step_extracts_replaces_and_falls_back() {
    let flow = WorkflowDef {
        id: "rx_flow".into(), name: "Regex".into(), keyword: "rx".into(), hotkey: String::new(),
        description: String::new(), enabled: true, pin_to_super_panel: false,
        steps: vec![
            FlowStep { kind: FlowStepKind::RegexReplace, value: r"/[A-Z]+-\d+/$0/ge".into() },
            FlowStep { kind: FlowStepKind::Fallback, value: "NONE".into() },
            FlowStep { kind: FlowStepKind::CopyText, value: String::new() },
        ],
    };
    let hit = run_flow_pipeline(&flow, "check PROJ-42 and QA-7", "");
    assert_eq!(hit.copy_text.as_deref(), Some("PROJ-42\nQA-7"));
    let miss = run_flow_pipeline(&flow, "nothing here", "");
    assert_eq!(miss.copy_text.as_deref(), Some("NONE"));
}

#[test]
fn mcp_call_step_escapes_json_vars_and_falls_back_cleanly() {
    let expanded = crate::flows_eval::expand_flow_vars(
        r#"demo/echo {"q": {{text_json}}}"#,
        "line1\n\"quoted\"",
        "",
        "",
    );
    assert_eq!(expanded, r#"demo/echo {"q": "line1\n\"quoted\""}"#);

    let flow = WorkflowDef {
        id: "mcp_fb".into(), name: "MCP".into(), keyword: "mcpfb".into(), hotkey: String::new(),
        description: String::new(), enabled: true, pin_to_super_panel: false,
        steps: vec![
            FlowStep { kind: FlowStepKind::McpCall, value: "missing_srv/tool".into() },
            FlowStep { kind: FlowStepKind::Fallback, value: "MCP_ERR".into() },
            FlowStep { kind: FlowStepKind::CopyText, value: String::new() },
        ],
    };
    assert!(flow.needs_background_worker());
    let plan = run_flow_pipeline(&flow, "hello", "");
    assert_eq!(plan.copy_text.as_deref(), Some("MCP_ERR"));
}

#[test]
fn if_regex_else_branch_negation_and_fallback_work() {
    let router = WorkflowDef {
        id: "smart_route".into(), name: "Smart Route".into(), keyword: "sr".into(), hotkey: String::new(),
        description: String::new(), enabled: true, pin_to_super_panel: false,
        steps: vec![
            FlowStep { kind: FlowStepKind::Trim, value: String::new() },
            FlowStep { kind: FlowStepKind::IfRegex, value: r"/^https?:\/\/\S+$/i".into() },
            FlowStep { kind: FlowStepKind::Template, value: "[Link]({{text}})".into() },
            FlowStep { kind: FlowStepKind::ElseBranch, value: String::new() },
            FlowStep { kind: FlowStepKind::SingleLine, value: String::new() },
            FlowStep { kind: FlowStepKind::Fallback, value: "EMPTY_FALLBACK".into() },
            FlowStep { kind: FlowStepKind::CopyText, value: String::new() },
        ],
    };
    let url_hit = run_flow_pipeline(&router, "  https://tomoyo.dev/a  ", "");
    assert_eq!(url_hit.copy_text.as_deref(), Some("[Link](https://tomoyo.dev/a)"));
    let txt_hit = run_flow_pipeline(&router, "  hello\n   world  ", "");
    assert_eq!(txt_hit.copy_text.as_deref(), Some("hello world"));
    let empty_hit = run_flow_pipeline(&router, "   ", "");
    assert_eq!(empty_hit.copy_text.as_deref(), Some("EMPTY_FALLBACK"));

    let inline_else = WorkflowDef {
        id: "inl".into(), name: "Inline Else".into(), keyword: "ie".into(), hotkey: String::new(),
        description: String::new(), enabled: true, pin_to_super_panel: false,
        steps: vec![
            FlowStep { kind: FlowStepKind::IfContains, value: "!error|panic".into() },
            FlowStep { kind: FlowStepKind::Template, value: "OK:{{text}}".into() },
            FlowStep { kind: FlowStepKind::ElseBranch, value: "ALERT:{{input}}".into() },
            FlowStep { kind: FlowStepKind::CopyText, value: String::new() },
        ],
    };
    assert_eq!(run_flow_pipeline(&inline_else, "healthy", "").copy_text.as_deref(), Some("OK:healthy"));
    assert_eq!(run_flow_pipeline(&inline_else, "PANIC now", "").copy_text.as_deref(), Some("ALERT:PANIC now"));

    let bad_rx = WorkflowDef {
        id: "bad_rx".into(), name: "Bad Rx".into(), keyword: "br".into(), hotkey: String::new(),
        description: String::new(), enabled: true, pin_to_super_panel: false,
        steps: vec![
            FlowStep { kind: FlowStepKind::IfRegex, value: "/[unclosed/".into() },
            FlowStep { kind: FlowStepKind::Template, value: "YES".into() },
            FlowStep { kind: FlowStepKind::Fallback, value: "BAD_RX_CAUGHT".into() },
            FlowStep { kind: FlowStepKind::CopyText, value: String::new() },
        ],
    };
    assert_eq!(run_flow_pipeline(&bad_rx, "abc", "").copy_text.as_deref(), Some("BAD_RX_CAUGHT"));
}
