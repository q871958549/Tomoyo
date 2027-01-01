use super::*;
use tomoyo_core::{IndexedText, PluginSummary};

struct MockBridge(Vec<PluginSearchEntry>);
impl ExternalPluginBridge for MockBridge {
    fn matches_keyword(&self, kw: &str) -> bool {
        self.0.iter().any(|p| p.enabled && p.keywords.iter().any(|k| k.eq_ignore_ascii_case(kw)))
    }
    fn query_keyword(&self, _: &str, _: &QueryContext) -> Vec<ResultItem> { Vec::new() }
    fn query_global(&self, _: &QueryContext) -> Vec<ResultItem> { Vec::new() }
    fn reload(&self) {}
    fn reap_idle(&self) {}
    fn summary_lines(&self) -> Vec<PluginSummary> { Vec::new() }
    fn search_entries(&self) -> Vec<PluginSearchEntry> { self.0.clone() }
}

fn mk_entry(id: &str, name: &str, desc: &str, tags: &[&str], kws: &[&str], enabled: bool, ui: Option<ActionKind>) -> PluginSearchEntry {
    PluginSearchEntry {
        id: id.into(), name: name.into(), description: desc.into(), runtime_badge: "STDIO".into(),
        keywords: kws.iter().map(|s| (*s).into()).collect(),
        tags: tags.iter().map(|s| (*s).into()).collect(),
        enabled, icon_path: None, ui_open_action: ui, quick_entries: Vec::new(),
        name_idx: IndexedText::new(name),
        desc_idx: IndexedText::new(desc),
        tags_idx: IndexedText::new(&tags.join(" ")),
    }
}

#[test]
fn matches_plugin_by_chinese_pinyin_tags_and_plugin_filter() {
    let ui = Some(ActionKind::OpenWebView {
        plugin_id: "dev.tomoyo.notes".into(), title: "备忘录".into(),
        entry_path: "index.html".into(), utools_compat: false, initial_query: String::new(),
        width: 960, height: 640, max_memory_mb: 256, icon_path: None, display_mode: Some("window".into()),
    });
    let br = MockBridge(vec![
        mk_entry("dev.tomoyo.notes", "随手备忘录", "Markdown 笔记本", &["笔记"], &["note", "bw"], true, ui),
        mk_entry("dev.tomoyo.capture", "极速截图", "滚动长截图与贴图", &["长截图"], &["cap", "jt"], false, None),
    ]);
    let hits = query_installed_plugins("sys", &br, &QueryContext::new("备忘录", 1, 10), Lang::Zh);
    assert_eq!(hits.len(), 1);
    assert!(hits[0].score >= 7_700);
    assert!(matches!(hits[0].actions[0].kind, ActionKind::OpenWebView { .. }));

    assert_eq!(query_installed_plugins("sys", &br, &QueryContext::new("bwl", 1, 10), Lang::Zh).len(), 1);
    assert_eq!(query_installed_plugins("sys", &br, &QueryContext::new("长截图", 1, 10), Lang::Zh).len(), 1);

    let all_plug = query_installed_plugins("sys", &br, &QueryContext::new("", 1, 10).with_filter(SearchFilter::Plugin), Lang::Zh);
    assert_eq!(all_plug.len(), 3); // 2 plugins + Store entry
    let br_off = MockBridge(vec![
        mk_entry("official-notes", "随手备忘录 (官方插件)", "Markdown 笔记本", &["笔记"], &["note", "bw", "md", "extra"], true, None),
    ]);
    let off = query_installed_plugins("sys", &br_off, &QueryContext::new("note", 1, 10), Lang::Zh);
    assert_eq!(off[0].title, "随手备忘录");
    assert_eq!(off[0].badge.as_deref(), Some("官方插件"));
    assert!(off[0].subtitle.contains("Markdown 笔记本") && !off[0].subtitle.contains("extra"));
}
