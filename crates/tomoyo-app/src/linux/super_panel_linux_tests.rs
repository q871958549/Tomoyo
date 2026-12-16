use super::*;

#[test]
fn builds_capped_contextual_actions_for_text_files_and_empty() {
    let mut cfg = TomoyoConfig::default();
    let host = PluginHost::new(Vec::new());
    let (_h, acts) = build_linux_super_actions(Some("https://github.com/q871958549/Tomoyo"), None, &cfg, &host, Lang::Zh);
    assert!(acts.len() <= 6 && acts.iter().any(|a| matches!(a.kind, LinuxSuperKind::OpenUrl(_))));
    let (_h2, facts) = build_linux_super_actions(None, Some(&["/tmp/a.png".into()]), &cfg, &host, Lang::Zh);
    assert!(facts.len() <= 6 && facts.iter().any(|a| matches!(a.kind, LinuxSuperKind::AttachFiles(_))));
    let (_h2m, mf) = build_linux_super_actions(None, Some(&["/tmp/a.png".into(), "/tmp/b.jpg".into()]), &cfg, &host, Lang::Zh);
    assert!(mf.len() <= 6 && mf.iter().any(|a| a.label.contains("拼长图")));
    cfg.disabled_plugins.push(PLUGIN_TRANSLATE.into());
    let (_h3, eacts) = build_linux_super_actions(None, None, &cfg, &host, Lang::Zh);
    assert!(eacts.len() <= 6 && !eacts.iter().any(|a| matches!(a.kind, LinuxSuperKind::OpenTranslator(_))));
}

#[test]
fn recent_rich_clipboard_beats_stale_primary_selection() {
    let files = vec!["/tmp/shot.png".to_string()];
    assert_eq!(pick_super_panel_source(Some("stale"), Some(&files), Some("clip"), true), (None, Some(files.as_slice())));
    assert_eq!(pick_super_panel_source(Some("fresh"), Some(&files), Some("clip"), false), (Some("fresh"), None));
    assert_eq!(pick_super_panel_source(Some("  "), Some(&files), Some("clip"), false), (None, Some(files.as_slice())));
    assert_eq!(pick_super_panel_source(None, None, Some("copied"), false), (Some("copied"), None));
}

#[test]
fn formats_inline_meta_and_checks_auto_translate_eligibility() {
    assert_eq!(format_inline_meta("Google 翻译", Some("həˈloʊ")), "/həˈloʊ/ · Google 翻译");
    assert_eq!(format_inline_meta("DeepL", None), "DeepL");
    assert!(should_auto_inline_translate("hello world", "plain", true));
    assert!(!should_auto_inline_translate("https://tomoyo.dev", "url", true));
}
