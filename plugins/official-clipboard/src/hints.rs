use crate::PLUGIN_ID;
use serde_json::json;
use tomoyo_sdk::{ActionKind, ActionSpec, IconSpec, ResultCategory, ResultItem};

pub fn build_filter_hints(tags: &[(String, usize)], apps: &[(String, usize)]) -> Vec<ResultItem> {
    let mut items = Vec::new();
    let mut push_hint = |id: String, mono: &str, title: String, sub: &str, badge: String, score: i64, fill: String| {
        items.push(ResultItem {
            id, provider_id: PLUGIN_ID.into(), title, subtitle: sub.into(),
            category: ResultCategory::Clipboard, score, icon: IconSpec::Monogram(mono.into()),
            badge: Some(badge), copy_text: None, preview: None,
            actions: vec![ActionSpec {
                id: "fill".into(), label: "应用筛选".into(), shortcut: Some("Enter".into()),
                kind: ActionKind::FillQuery { query: fill },
            }],
        });
    };
    let presets = [
        ("@pin", "置顶收藏记录"), ("@img", "仅图片/截图记录"), ("@text", "仅文本记录"),
        ("@link", "仅网址链接"), ("@file", "仅复制的文件/路径"), ("@code", "仅代码 / JSON 片段"),
        ("@color", "仅色值 (#HEX / rgb)"), ("@today", "今天复制的记录"),
        ("@7d", "最近 7 天记录"), ("@30d", "最近 30 天记录"),
    ];
    for (i, (tok, zh)) in presets.iter().enumerate() {
        push_hint(
            format!("cb:hint:{tok}"), "FLT", format!("cb {tok} — {zh}"),
            "回车填入筛选前缀，可继续叠加类型 / 时间 / 来源 / 关键词", (*tok).into(), 9_800 - (i as i64 * 10), format!("cb {tok} "),
        );
    }
    for (i, (app, count)) in apps.iter().take(4).enumerate() {
        push_hint(
            format!("cb:app:{app}"), "APP", format!("cb @app:{app} — 来自 {app}（{count} 条）"),
            "回车按来源应用过滤剪贴板历史", format!("{count}"), 9_680 - (i as i64 * 10), format!("cb @app:{app} "),
        );
    }
    for (i, (tag, count)) in tags.iter().take(8).enumerate() {
        push_hint(
            format!("cb:tag:{tag}"), "TAG", format!("cb #{tag} — 标签分组（{count} 条）"),
            "回车按自定义标签过滤剪贴板历史", format!("{count}"), 9_620 - (i as i64 * 10), format!("cb #{tag} "),
        );
    }
    items
}

pub fn empty_clipboard_item(filter: &str) -> ResultItem {
    ResultItem {
        id: "cb:empty".into(),
        provider_id: PLUGIN_ID.into(),
        title: if filter.is_empty() {
            "剪贴板历史为空".into()
        } else {
            format!("未找到匹配「{filter}」的剪贴板记录")
        },
        subtitle: "支持 @pin / @img / @link / @file / @code / @today / @app:应用 / #标签 筛选，或回车打开工作台".into(),
        category: ResultCategory::Clipboard,
        score: 5_000,
        icon: IconSpec::Monogram("CB".into()),
        badge: Some("0".into()),
        copy_text: None,
        actions: vec![ActionSpec {
            id: "open_workbench".into(),
            label: "打开剪贴板工作台".into(),
            shortcut: Some("Enter".into()),
            kind: ActionKind::PluginExecute {
                plugin_id: PLUGIN_ID.into(),
                action_id: "open_workbench".into(),
                payload: json!({}),
            },
        }],
        preview: None,
    }
}
