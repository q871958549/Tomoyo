//! Fuzzy/Pinyin search over installed plugins + quick direct jump into Settings Center.

use tomoyo_core::{score_match, ExternalPluginBridge, Lang, PluginSearchEntry};
use tomoyo_protocol::{
    ActionKind, ActionSpec, IconSpec, InternalCommandKind, PreviewSpec, QueryContext,
    ResultCategory, ResultItem, SearchFilter,
};

fn is_settings_intent_token(tok_lower: &str) -> bool {
    matches!(
        tok_lower,
        "设置" | "配置" | "首选项" | "管理" | "setting" | "settings" | "config" | "cfg" | "pref" | "prefs" | "option" | "options"
    )
}

fn is_plugin_browse_token(tok_lower: &str) -> bool {
    matches!(tok_lower, "插件" | "plugin" | "plugins" | "plug")
}

fn score_plugin_match(target: &str, p: &PluginSearchEntry) -> Option<i64> {
    let mut best: Option<i64> = None;
    let mut bump = |v: i64| best = Some(best.map_or(v, |prev| prev.max(v)));

    if let Some(s) = score_match(target, &p.name_idx) {
        let boosted = if s >= 4_200 { s.max(7_700) } else { s.max(5_200) };
        bump(boosted);
    }

    let low = target.to_ascii_lowercase();
    for kw in &p.keywords {
        let kw_low = kw.trim().to_ascii_lowercase();
        if kw_low.is_empty() {
            continue;
        }
        if kw_low == low {
            bump(9_500);
        } else if kw_low.starts_with(&low) && low.len() >= 2 {
            bump(8_500);
        } else if kw_low.contains(&low) && low.len() >= 2 {
            bump(7_400);
        }
    }

    if let Some(s) = score_match(target, &p.tags_idx) {
        let boosted = if s >= 4_200 { s.max(7_600) } else { (s + 1_200).max(4_800) };
        bump(boosted);
    }

    let id_low = p.id.to_ascii_lowercase();
    if id_low == low {
        bump(9_000);
    } else if id_low.contains(&low) && low.len() >= 3 {
        bump(7_000);
    }

    if target.chars().count() >= 2
        && !p.description.trim().is_empty()
        && let Some(s) = score_match(target, &p.desc_idx)
    {
        bump((s * 3 / 4).max(4_200));
    }
    best
}

fn strip_official_suffix(name: &str) -> (&str, bool) {
    for suf in [" (官方插件)", "（官方插件）", " (Official Plugin)", "(官方插件)"] {
        if let Some(s) = name.strip_suffix(suf) {
            return (s.trim_end(), true);
        }
    }
    (name, false)
}

fn compact_desc(desc: &str, max_chars: usize) -> String {
    let d = desc.trim();
    if d.chars().count() <= max_chars {
        return d.to_string();
    }
    let mut s: String = d.chars().take(max_chars.saturating_sub(1)).collect();
    s.push('…');
    s
}

fn build_plugin_card(
    provider_id: &str,
    p: &PluginSearchEntry,
    raw_score: i64,
    settings_intent: bool,
    l: Lang,
) -> ResultItem {
    let route = format!("plugins:{}", p.id);
    let settings_act = ActionSpec {
        id: "plugin_settings".into(),
        label: l.pick("打开插件设置", "Plugin Settings").into(),
        shortcut: Some(if settings_intent || !p.enabled { "Enter" } else { "Ctrl+Enter" }.into()),
        kind: ActionKind::InternalCommand { command: InternalCommandKind::OpenSettingsRoute { route } },
    };

    let primary_kw = p.keywords.iter().find(|k| !k.trim().is_empty()).map(|k| k.trim().to_string());
    let use_act = if p.enabled {
        if let Some(open_ui) = &p.ui_open_action {
            Some(ActionSpec { id: "plugin_open_ui".into(), label: l.pick("打开插件窗口", "Open Plugin Window").into(), shortcut: None, kind: open_ui.clone() })
        } else {
            primary_kw.as_ref().map(|kw| ActionSpec { id: "plugin_fill_kw".into(), label: format!("{} ({kw} …)", l.pick("进入插件指令", "Use Keyword")), shortcut: None, kind: ActionKind::FillQuery { query: format!("{kw} ") } })
        }
    } else {
        None
    };

    let mut actions = Vec::new();
    if settings_intent || !p.enabled {
        actions.push(settings_act);
        if let Some(u) = use_act { actions.push(u); }
    } else if let Some(u) = use_act {
        let has_ui = matches!(u.kind, ActionKind::OpenWebView { .. });
        actions.push(u);
        actions.push(settings_act);
        if has_ui && let Some(kw) = &primary_kw {
            actions.push(ActionSpec { id: "plugin_fill_kw".into(), label: format!("{} ({kw} …)", l.pick("填充搜索关键词", "Fill Keyword")), shortcut: None, kind: ActionKind::FillQuery { query: format!("{kw} ") } });
        }
    } else {
        actions.push(settings_act);
    }

    let (clean_name, had_official) = strip_official_suffix(&p.name);
    let is_official = had_official || p.id.starts_with("official-") || p.id.starts_with("builtin-");

    let icon = match p.icon_path.as_deref() {
        Some(path) if !path.trim().is_empty() && std::path::Path::new(path).exists() => {
            IconSpec::ImageFile(path.to_string())
        }
        _ => IconSpec::Monogram(clean_name.chars().take(2).collect::<String>().to_uppercase()),
    };

    let kw_str = if p.keywords.is_empty() {
        l.pick("无触发词", "No keyword").to_string()
    } else {
        p.keywords.join(" / ")
    };
    let kw3 = p.keywords.iter().filter(|k| !k.trim().is_empty()).take(3).map(|k| k.trim()).collect::<Vec<_>>().join(" / ");

    let (title, subtitle, badge) = if !p.enabled {
        (
            format!("{clean_name} ({})", l.pick("已禁用", "Disabled")),
            format!("{} · {}", l.pick("Enter 打开插件设置以启用", "Enter opens Plugin Settings to enable"), p.id),
            l.pick("已禁用", "OFF"),
        )
    } else if settings_intent {
        (
            format!("⚙ {clean_name} · {}", l.pick("插件设置", "Settings")),
            format!("{} · {} · {}", p.id, if kw3.is_empty() { &kw_str } else { &kw3 }, l.pick("Enter 直达插件设置抽屉", "Enter opens settings drawer")),
            l.pick("插件设置", "CFG"),
        )
    } else {
        let short_desc = compact_desc(&p.description, 36);
        let sub = if !short_desc.is_empty() && !kw3.is_empty() {
            format!("{short_desc}  ·  {kw3}")
        } else if !short_desc.is_empty() {
            short_desc
        } else {
            let hint = if p.ui_open_action.is_some() {
                l.pick("Enter 打开独立窗口", "Enter Open UI")
            } else if primary_kw.is_some() {
                l.pick("Enter 进入插件", "Enter Use Plugin")
            } else {
                l.pick("Enter 打开插件设置", "Enter Open Settings")
            };
            if kw3.is_empty() { hint.to_string() } else { format!("{hint}  ·  {kw3}") }
        };
        let b = if is_official { l.pick("官方插件", "OFFICIAL") } else { l.pick("插件", "PLUGIN") };
        (clean_name.to_string(), sub, b)
    };

    let score = if settings_intent { raw_score + 700 } else if p.enabled { raw_score + 200 } else { raw_score - 450 };
    let preview_body = if p.description.trim().is_empty() {
        format!("ID: {}\nRuntime: {}\nKeywords: {kw_str}", p.id, p.runtime_badge)
    } else {
        format!("{}\n\nID: {}\nRuntime: {}\nKeywords: {kw_str}", p.description.trim(), p.id, p.runtime_badge)
    };

    ResultItem {
        id: format!("plugin-entry:{}", p.id),
        provider_id: provider_id.into(),
        title,
        subtitle,
        category: ResultCategory::Plugin,
        score,
        icon,
        badge: Some(badge.into()),
        copy_text: Some(p.id.clone()),
        actions,
        preview: Some(PreviewSpec::RichCard {
            title: clean_name.to_string(),
            subtitle: p.id.clone(),
            badges: vec![
                p.runtime_badge.clone(),
                if p.enabled { l.pick("已启用", "Enabled").into() } else { l.pick("已禁用", "Disabled").into() },
            ],
            rows: vec![
                (l.pick("触发词", "Keywords").into(), kw_str),
                (l.pick("运行形态", "Runtime").into(), p.runtime_badge.clone()),
            ],
            body: preview_body,
        }),
    }
}

fn build_browse_all_cards(
    provider_id: &str,
    entries: Vec<PluginSearchEntry>,
    settings_intent: bool,
    lang: Lang,
) -> Vec<ResultItem> {
    let mut out: Vec<ResultItem> = entries
        .into_iter()
        .enumerate()
        .map(|(i, p)| {
            let base = if p.enabled { 9_000 } else { 7_600 } - (i as i64) * 15;
            build_plugin_card(provider_id, &p, base, settings_intent, lang)
        })
        .collect();
    out.push(ResultItem {
        id: "plugin-entry:store".into(),
        provider_id: provider_id.into(),
        title: lang.pick("打开 Tomoyo 插件市场 · 发现与一键安装", "Open Plugin Store · Browse & Install").into(),
        subtitle: lang.pick("Enter 直达插件中心安装新插件或管理权限", "Enter jumps directly to Plugin Store").into(),
        category: ResultCategory::Plugin,
        score: 7_400,
        icon: IconSpec::Monogram("店".into()),
        badge: Some(lang.pick("市场 ↗", "STORE ↗").into()),
        copy_text: None,
        actions: vec![ActionSpec {
            id: "open_store".into(),
            label: lang.pick("打开插件市场", "Open Plugin Store").into(),
            shortcut: Some("Enter".into()),
            kind: ActionKind::InternalCommand {
                command: InternalCommandKind::OpenSettingsRoute {
                    route: "plugins:store".into(),
                },
            },
        }],
        preview: Some(PreviewSpec::RichCard {
            title: lang.pick("Tomoyo 插件市场", "Tomoyo Plugin Store").into(),
            subtitle: "plugins:store".into(),
            badges: vec![
                lang.pick("插件市场", "Store").into(),
                lang.pick("一键安装", "1-Click").into(),
            ],
            rows: vec![
                (lang.pick("入口", "Route").into(), lang.pick("设置 → 插件 → 插件市场", "Settings → Plugins → Store").into()),
                (lang.pick("支持形态", "Runtimes").into(), "WebView / WASM / Python / Native".into()),
            ],
            body: lang.pick(
                "浏览、安装并管理官方与社区扩展，所有插件默认按需拉起、关闭即释放内存。",
                "Browse, install, and manage official and community extensions. Plugins launch on demand and free memory on close.",
            ).into(),
        }),
    });
    out
}

pub(super) fn query_installed_plugins(
    provider_id: &str,
    bridge: &dyn ExternalPluginBridge,
    ctx: &QueryContext,
    lang: Lang,
) -> Vec<ResultItem> {
    if !matches!(ctx.filter, SearchFilter::All | SearchFilter::Plugin) {
        return Vec::new();
    }
    let trimmed = ctx.trimmed.trim();
    if trimmed.starts_with(':') {
        return Vec::new();
    }
    let entries = bridge.search_entries();
    if trimmed.is_empty() {
        return if ctx.filter == SearchFilter::Plugin {
            build_browse_all_cards(provider_id, entries, false, lang)
        } else {
            Vec::new()
        };
    }

    let mut settings_intent = false;
    let mut plugin_browse = false;
    let mut rest_tokens: Vec<&str> = Vec::new();
    for tok in trimmed.split_whitespace() {
        let low = tok.to_ascii_lowercase();
        if is_settings_intent_token(&low) {
            settings_intent = true;
        } else if is_plugin_browse_token(&low) {
            plugin_browse = true;
        } else {
            rest_tokens.push(tok);
        }
    }

    let target = rest_tokens.join(" ");
    if target.is_empty() {
        if !plugin_browse && ctx.filter != SearchFilter::Plugin {
            return Vec::new();
        }
        return build_browse_all_cards(provider_id, entries, settings_intent, lang);
    }

    let single_ascii = target.is_ascii() && target.len() == 1;
    let mut out = Vec::new();
    for p in entries {
        if single_ascii
            && !settings_intent
            && !plugin_browse
            && !p.keywords.iter().any(|k| k.eq_ignore_ascii_case(&target))
        {
            continue;
        }
        if let Some(s) = score_plugin_match(&target, &p) {
            out.push(build_plugin_card(provider_id, &p, s, settings_intent, lang));
        }
    }
    out
}

pub(super) fn query_attached_plugins(
    provider_id: &str,
    bridge: &dyn ExternalPluginBridge,
    filter_text: &str,
    lang: Lang,
) -> Vec<ResultItem> {
    let trimmed = filter_text.trim();
    if trimmed.is_empty() {
        return Vec::new();
    }
    let entries = bridge.search_entries();
    let low = trimmed.to_ascii_lowercase();
    if is_plugin_browse_token(&low) {
        return build_browse_all_cards(provider_id, entries, false, lang);
    }
    let single_ascii = trimmed.is_ascii() && trimmed.len() == 1;
    let mut out = Vec::new();
    for p in entries {
        if !p.enabled {
            continue;
        }
        if single_ascii && !p.keywords.iter().any(|k| k.eq_ignore_ascii_case(trimmed)) {
            continue;
        }
        if let Some(s) = score_plugin_match(trimmed, &p) {
            out.push(build_plugin_card(provider_id, &p, s + 1_200, false, lang));
        }
    }
    out
}

#[cfg(test)]
mod tests {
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
}
