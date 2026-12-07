//! Global & attached-capsule search over declarative plugin `[[quick_entries]]`.

use serde_json::json;
use tomoyo_core::{
    score_match, ExternalPluginBridge, IndexedText, Lang, PluginQuickSearchEntry, PLUGIN_CAPTURE,
};
use tomoyo_protocol::{
    ActionKind, ActionSpec, AttachedContext, IconSpec, InternalCommandKind, PreviewSpec,
    QueryContext, ResultCategory, ResultItem, SearchFilter,
};

fn score_quick_entry(q: &str, q_low: &str, single_ascii: bool, qe: &PluginQuickSearchEntry) -> Option<i64> {
    if qe.keywords.iter().any(|k| k.eq_ignore_ascii_case(q_low)) {
        return Some(9_500);
    }
    if single_ascii {
        return None;
    }
    let mut best: Option<i64> = None;
    if let Some(s) = score_match(q, &qe.title_idx) {
        let boosted = if s >= 8_200 {
            9_300
        } else if s >= 6_200 {
            8_950
        } else if s >= 4_200 {
            8_600
        } else {
            (s + 4_500).min(8_200)
        };
        best = Some(best.map_or(boosted, |b| b.max(boosted)));
    }
    if let Some(s) = score_match(q, &qe.kw_idx) {
        let boosted = if s >= 7_800 {
            9_200
        } else if s >= 4_200 {
            8_500
        } else {
            (s + 4_000).min(8_000)
        };
        best = Some(best.map_or(boosted, |b| b.max(boosted)));
    }
    best
}

fn build_quick_item(
    provider_id: &str,
    qe: &PluginQuickSearchEntry,
    action: ActionKind,
    score: i64,
    lang: Lang,
) -> ResultItem {
    let icon = match qe.icon_path.as_deref() {
        Some(p) if !p.trim().is_empty() && std::path::Path::new(p).exists() => {
            IconSpec::ImageFile(p.to_string())
        }
        _ => IconSpec::Monogram(qe.badge.chars().take(4).collect()),
    };
    let kw_str = if qe.keywords.is_empty() {
        qe.plugin_name.clone()
    } else {
        format!("{} · {}", qe.plugin_name, qe.keywords.join(" / "))
    };
    let subtitle = if qe.subtitle.trim().is_empty() {
        kw_str.clone()
    } else {
        qe.subtitle.clone()
    };
    ResultItem {
        id: format!("plugin-quick:{}:{}", qe.plugin_id, qe.entry_id),
        provider_id: provider_id.into(),
        title: qe.title.clone(),
        subtitle,
        category: ResultCategory::Plugin,
        score,
        icon,
        badge: Some(qe.badge.clone()),
        copy_text: None,
        actions: vec![
            ActionSpec {
                id: "exec".into(),
                label: qe.title.clone(),
                shortcut: Some("Enter".into()),
                kind: action,
            },
            ActionSpec {
                id: "plugin_settings".into(),
                label: lang.pick("打开所属插件设置", "Open Plugin Settings").into(),
                shortcut: Some("Ctrl+Enter".into()),
                kind: ActionKind::InternalCommand {
                    command: InternalCommandKind::OpenSettingsRoute {
                        route: format!("plugins:{}", qe.plugin_id),
                    },
                },
            },
        ],
        preview: Some(PreviewSpec::KeyValue {
            title: qe.title.clone(),
            entries: vec![
                (lang.pick("所属插件", "Plugin").into(), qe.plugin_name.clone()),
                (lang.pick("关联词", "Keywords").into(), kw_str),
            ],
        }),
    }
}

pub(super) fn query_plugin_quick_entries(
    provider_id: &str,
    bridge: &dyn ExternalPluginBridge,
    ctx: &QueryContext,
    lang: Lang,
) -> Vec<ResultItem> {
    if !matches!(
        ctx.filter,
        SearchFilter::All | SearchFilter::App | SearchFilter::Plugin
    ) {
        return Vec::new();
    }
    let q = ctx.trimmed.trim();
    if q.is_empty() || q.starts_with(':') {
        return Vec::new();
    }
    let q_low = q.to_ascii_lowercase();
    let single_ascii = q.is_ascii() && q.len() == 1;
    let mut out = Vec::new();
    for p in bridge.search_entries() {
        if !p.enabled {
            continue;
        }
        for qe in &p.quick_entries {
            if let Some(s) = score_quick_entry(q, &q_low, single_ascii, qe) {
                out.push(build_quick_item(provider_id, qe, qe.action.clone(), s, lang));
            }
        }
    }
    out
}

pub(super) fn query_attached_quick_entries(
    provider_id: &str,
    bridge: &dyn ExternalPluginBridge,
    filter_text: &str,
    attached: &AttachedContext,
    lang: Lang,
) -> Vec<ResultItem> {
    let q = filter_text.trim();
    if q.is_empty() {
        return Vec::new();
    }
    let q_low = q.to_ascii_lowercase();
    let single_ascii = q.is_ascii() && q.len() == 1;
    let attached_images: Vec<String> = match attached {
        AttachedContext::Image { path, .. } => vec![path.clone()],
        AttachedContext::Files { paths } => paths
            .iter()
            .filter(|p| tomoyo_core::image_decode::is_supported_image_path(std::path::Path::new(p)))
            .cloned()
            .collect(),
    };

    let mut out = Vec::new();
    for p in bridge.search_entries() {
        if !p.enabled {
            continue;
        }
        for qe in &p.quick_entries {
            let Some(s) = score_quick_entry(q, &q_low, single_ascii, qe) else {
                continue;
            };
            let mut action = qe.action.clone();
            if qe.plugin_id == PLUGIN_CAPTURE
                && let ActionKind::PluginExecute { action_id, payload, .. } = &mut action
                && (action_id.starts_with("merge") || action_id == "open_merge_studio")
                && !attached_images.is_empty()
            {
                let mut obj = payload.as_object().cloned().unwrap_or_default();
                obj.insert("paths".into(), json!(attached_images));
                *payload = serde_json::Value::Object(obj);
            }
            out.push(build_quick_item(provider_id, qe, action, s + 400, lang));
        }
    }
    let _ = IndexedText::new("");
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use tomoyo_core::PluginSearchEntry;

    struct StubBridge(Vec<PluginSearchEntry>);
    impl ExternalPluginBridge for StubBridge {
        fn matches_keyword(&self, _: &str) -> bool { false }
        fn query_keyword(&self, _: &str, _: &QueryContext) -> Vec<ResultItem> { Vec::new() }
        fn query_global(&self, _: &QueryContext) -> Vec<ResultItem> { Vec::new() }
        fn reload(&self) {}
        fn reap_idle(&self) {}
        fn summary_lines(&self) -> Vec<tomoyo_core::PluginSummary> { Vec::new() }
        fn search_entries(&self) -> Vec<PluginSearchEntry> { self.0.clone() }
    }

    #[test]
    fn quick_entries_match_chinese_pinyin_and_inject_attached_images() {
        let br = StubBridge(vec![PluginSearchEntry {
            id: PLUGIN_CAPTURE.into(),
            name: "原生截图".into(),
            description: String::new(),
            runtime_badge: "STDIO".into(),
            keywords: vec!["cap".into()],
            tags: vec![],
            enabled: true,
            icon_path: None,
            ui_open_action: None,
            quick_entries: vec![PluginQuickSearchEntry {
                plugin_id: PLUGIN_CAPTURE.into(),
                plugin_name: "原生截图".into(),
                entry_id: "merge".into(),
                title: "合并图片 / 拼图工作台".into(),
                subtitle: "多图竖拼/横拼/宫格".into(),
                badge: "拼图".into(),
                keywords: vec!["pintu".into(), "merge".into()],
                icon_path: None,
                action: ActionKind::PluginExecute {
                    plugin_id: PLUGIN_CAPTURE.into(),
                    action_id: "open_merge_studio".into(),
                    payload: json!({}),
                },
                title_idx: IndexedText::new("合并图片 / 拼图工作台"),
                kw_idx: IndexedText::new("pintu merge"),
            }],
            name_idx: IndexedText::new("原生截图"),
            desc_idx: IndexedText::new(""),
            tags_idx: IndexedText::new(""),
        }]);
        let ctx = QueryContext::new("拼图", 1, 10);
        let hits = query_plugin_quick_entries("sys", &br, &ctx, Lang::Zh);
        assert_eq!(hits.len(), 1);
        assert!(hits[0].score >= 8_500);

        let attached = AttachedContext::Files {
            paths: vec!["1.png".into(), "2.jpg".into()],
        };
        let ahits = query_attached_quick_entries("sys", &br, "pintu", &attached, Lang::Zh);
        assert_eq!(ahits.len(), 1);
        if let ActionKind::PluginExecute { payload, .. } = &ahits[0].actions[0].kind {
            assert_eq!(payload["paths"].as_array().unwrap().len(), 2);
        } else {
            panic!("expected PluginExecute");
        }
    }
}
