use super::*;

#[test]
fn builds_minimalist_contextual_actions_capped_at_six() {
    let cfg = TomoyoConfig::default();
    let host = PluginHost::new(vec![]);
    let text_acts = build_actions_for_context(
        &SuperContext::Text { raw: "hello world".into(), kind: TextKind::Plain },
        &cfg,
        &host,
        Lang::Zh,
    );
    assert!(text_acts.len() <= 6);
    assert!(text_acts.iter().any(|a| a.id == "sp:open_tr"));
    assert!(text_acts.iter().any(|a| a.id == "sp:web_search"));
    assert!(text_acts.iter().any(|a| a.id == "sp:append_daily"));

    let url_acts = build_actions_for_context(
        &SuperContext::Text { raw: "https://example.com".into(), kind: TextKind::Url },
        &cfg,
        &host,
        Lang::Zh,
    );
    assert!(url_acts.iter().any(|a| a.id == "sp:open_url"));
    for actions in [&text_acts, &url_acts] {
        assert_eq!(actions[0].id, "sp:open_tr");
        assert_eq!(actions[1].id, "sp:copy_plain");
    }

    let empty_acts = build_actions_for_context(&SuperContext::Empty, &cfg, &host, Lang::Zh);
    assert!(empty_acts.len() <= 6);
    assert!(empty_acts.iter().any(|a| a.id == "sp:cap_region"));
}
