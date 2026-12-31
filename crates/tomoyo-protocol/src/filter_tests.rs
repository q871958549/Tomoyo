use super::*;

#[test]
fn cycles_and_parses_builtin_and_custom_tags() {
    assert_eq!(SearchFilter::All.cycle(true), SearchFilter::App);
    assert_eq!(SearchFilter::App.cycle(true), SearchFilter::Plugin);
    assert_eq!(SearchFilter::All.cycle(false), SearchFilter::Archive);
    assert_eq!(SearchFilter::parse_inline_tag("@pdf"), Some(SearchFilter::Pdf));
    assert_eq!(SearchFilter::parse_inline_tag("@plugin"), Some(SearchFilter::Plugin));
    assert_eq!(SearchFilter::parse_inline_tag("@插件"), Some(SearchFilter::Plugin));
    let custom = vec![CustomFilterTab {
        id: "code".into(),
        label: "代码".into(),
        tag: "@code".into(),
        extensions: vec!["rs".into(), "ts".into()],
        everything_expr: String::new(),
        enabled: true,
    }];
    assert_eq!(
        SearchFilter::parse_inline_tag_with_custom("@code", &custom),
        Some(SearchFilter::Custom(0))
    );
    let vis = build_visible_filter_tabs(true, &["ppt".into()], &custom);
    assert!(!vis.iter().any(|t| t.filter == SearchFilter::Ppt));
    assert!(vis.iter().any(|t| t.filter == SearchFilter::Custom(0) && t.label == "代码"));

    let ordered = build_visible_filter_tabs_ordered(
        true,
        &["ppt".into()],
        &custom,
        &["custom:code".into(), "all".into(), "pdf".into()],
    );
    assert_eq!(ordered[0].filter, SearchFilter::All);
    assert_eq!(ordered[1].filter, SearchFilter::Custom(0));
    assert_eq!(ordered[2].filter, SearchFilter::Pdf);

    // Legacy saved order lacking newly added `plugin` keeps `Plugin` right after `App`.
    let legacy = build_visible_filter_tabs_ordered(
        true,
        &[],
        &custom,
        &["app".into(), "folder".into(), "pdf".into(), "custom:code".into()],
    );
    let idx_app = legacy.iter().position(|t| t.filter == SearchFilter::App).unwrap();
    let idx_plug = legacy.iter().position(|t| t.filter == SearchFilter::Plugin).unwrap();
    let idx_folder = legacy.iter().position(|t| t.filter == SearchFilter::Folder).unwrap();
    assert_eq!(idx_plug, idx_app + 1);
    assert!(idx_plug < idx_folder);
}
