//! Sub-builders for `:stats`, `:plugins`, `:theme` and shared diagnostic action helper.

use super::diagnostics::ev_status_label;
use tomoyo_core::{current_process_stats, Lang, PluginSummary};
use tomoyo_protocol::{
    ActionKind, ActionSpec, IconSpec, InternalCommandKind, PreviewSpec, ResultCategory, ResultItem,
};

#[allow(clippy::too_many_arguments)]
pub(super) fn append_stats_item(
    items: &mut Vec<ResultItem>,
    provider_id: &str,
    plugins: &[PluginSummary],
    active_plugins: usize,
    plugin_ram_mb: f64,
    cur_theme: &str,
    cur_hotkey: &str,
    lang: Lang,
) {
    let stats = current_process_stats();
    let ev_status = ev_status_label();
    let summary = format!(
        "WS: {:.1} MB · Private: {:.1} MB · GDI: {} · USER: {} · 句柄: {}",
        stats.working_set_mb(),
        stats.private_mb(),
        stats.gdi_objects,
        stats.user_objects,
        stats.handle_count
    );
    items.push(ResultItem {
        id: "diag:stats".into(),
        provider_id: provider_id.into(),
        title: format!(":stats — {summary}"),
        subtitle: match lang {
            Lang::Zh => format!(
                "运行 {}s · 休眠整理 {} 次 · {} · 活跃插件 {}/{} ({:.1} MB)",
                stats.uptime_secs, stats.hibernation_cycles, ev_status, active_plugins, plugins.len(), plugin_ram_mb
            ),
            Lang::En => format!(
                "Uptime {}s · Hibernations: {} · {} · Plugins: {}/{} active ({:.1} MB)",
                stats.uptime_secs, stats.hibernation_cycles, ev_status, active_plugins, plugins.len(), plugin_ram_mb
            ),
        },
        category: ResultCategory::System,
        score: 10_000,
        icon: IconSpec::Monogram("MEM".into()),
        badge: Some(format!("{:.1} MB", stats.working_set_mb())),
        copy_text: Some(summary),
        actions: vec![ActionSpec {
            id: "refresh".into(),
            label: lang.pick("刷新实时统计", "Refresh Live Stats").into(),
            shortcut: Some("Enter".into()),
            kind: ActionKind::InternalCommand { command: InternalCommandKind::RefreshQuery },
        }],
        preview: Some(PreviewSpec::KeyValue {
            title: lang.pick("Tomoyo 实时资源遥测", "Tomoyo Live Telemetry").into(),
            entries: vec![
                (lang.pick("工作集 WS", "Working Set").into(), format!("{:.2} MB", stats.working_set_mb())),
                (lang.pick("私有内存", "Private Commit").into(), format!("{:.2} MB", stats.private_mb())),
                ("GDI".into(), stats.gdi_objects.to_string()),
                ("USER".into(), stats.user_objects.to_string()),
                (lang.pick("内核句柄", "Kernel Handles").into(), stats.handle_count.to_string()),
                (lang.pick("休眠次数", "Hibernations").into(), stats.hibernation_cycles.to_string()),
                ("Everything".into(), ev_status.into()),
                (lang.pick("当前主题", "Active Theme").into(), cur_theme.into()),
                (lang.pick("全局热键", "Global Hotkey").into(), cur_hotkey.into()),
            ],
        }),
    });
}

pub(super) fn append_plugins_items(
    items: &mut Vec<ResultItem>,
    provider_id: &str,
    cmd: &str,
    plugins: &[PluginSummary],
    active_plugins: usize,
) {
    if cmd == ":plugins" {
        if plugins.is_empty() {
            items.push(ResultItem {
                id: "diag:plugins:none".into(),
                provider_id: provider_id.into(),
                title: "No external plugins discovered".into(),
                subtitle: "Use `tomoyo-cli new` or drop folders into ./plugins".into(),
                category: ResultCategory::Plugin,
                score: 9_800,
                icon: IconSpec::Monogram("EXT".into()),
                badge: Some("0".into()),
                copy_text: None,
                actions: vec![],
                preview: None,
            });
            return;
        }
        for (idx, p) in plugins.iter().enumerate() {
            let state = if p.running {
                match p.working_set_bytes {
                    Some(b) => format!("LIVE · {:.1} MB", b as f64 / (1024.0 * 1024.0)),
                    None => "LIVE (In-Sandbox)".into(),
                }
            } else {
                "SLEEPING (0 MB)".into()
            };
            let fill_kw = p.keywords.split(',').next().map(|k| format!("{} ", k.trim())).unwrap_or_default();
            items.push(ResultItem {
                id: format!("diag:plugin:{idx}:{}", p.id),
                provider_id: provider_id.into(),
                title: format!("{}  [{}]", p.name, p.keywords),
                subtitle: format!("Runtime: {} · {} · Cap: {} MB", p.runtime_badge, state, p.max_memory_mb),
                category: ResultCategory::Plugin,
                score: 9_800 - idx as i64 * 10,
                icon: IconSpec::Monogram(p.runtime_badge.chars().take(3).collect()),
                badge: Some(p.runtime_badge.clone()),
                copy_text: Some(fill_kw.clone()),
                actions: vec![ActionSpec {
                    id: "try_plugin".into(),
                    label: "Trigger Plugin".into(),
                    shortcut: Some("Enter".into()),
                    kind: ActionKind::FillQuery { query: fill_kw },
                }],
                preview: Some(PreviewSpec::KeyValue {
                    title: p.name.clone(),
                    entries: vec![
                        ("Plugin ID".into(), p.id.clone()),
                        ("Runtime".into(), p.runtime_badge.clone()),
                        ("Triggers".into(), p.keywords.clone()),
                        ("Status".into(), state),
                        ("Memory Cap".into(), format!("{} MB", p.max_memory_mb)),
                    ],
                }),
            });
        }
        return;
    }

    items.push(ResultItem {
        id: "diag:plugins:cmd".into(),
        provider_id: provider_id.into(),
        title: format!(":plugins — Manage Extensions ({} installed)", plugins.len()),
        subtitle: "Inspect STDIO, WASM sandbox, and on-demand WebView plugins".into(),
        category: ResultCategory::Plugin,
        score: 9_750,
        icon: IconSpec::Monogram("EXT".into()),
        badge: Some(format!("{active_plugins}/{}", plugins.len())),
        copy_text: None,
        actions: vec![ActionSpec {
            id: "open_plugins".into(),
            label: "Inspect Plugins".into(),
            shortcut: Some("Enter".into()),
            kind: ActionKind::FillQuery { query: ":plugins".into() },
        }],
        preview: None,
    });
}

pub(super) fn append_theme_items(items: &mut Vec<ResultItem>, provider_id: &str, cmd: &str, cur_theme: &str) {
    let arg = cmd.strip_prefix(":theme").unwrap_or("").trim();
    if cmd.starts_with(":theme") {
        for (name, desc, score) in [
            ("dark", "Dark Obsidian (默认深色)", 9_700),
            ("light", "Light Neutral (浅色)", 9_680),
            ("midnight", "Midnight Indigo (午夜蓝)", 9_660),
        ] {
            if arg.is_empty() || name.starts_with(arg) {
                let active = cur_theme.eq_ignore_ascii_case(name);
                items.push(diag_action(
                    provider_id,
                    &format!("diag:theme:{name}"),
                    format!(":theme {name} — {desc}"),
                    if active { "Currently active theme" } else { "Enter to apply immediately & save" }.into(),
                    score,
                    "THM",
                    if active { "ACTIVE" } else { "THEME" },
                    &format!("Switch to `{name}` theme"),
                    InternalCommandKind::SetTheme { theme: name.into() },
                ));
            }
        }
        return;
    }

    items.push(ResultItem {
        id: "diag:theme:hint".into(),
        provider_id: provider_id.into(),
        title: format!(":theme — Switch Theme (current: {cur_theme})"),
        subtitle: "Live switch between dark, light, and midnight presets".into(),
        category: ResultCategory::System,
        score: 9_680,
        icon: IconSpec::Monogram("THM".into()),
        badge: Some(cur_theme.to_uppercase()),
        copy_text: None,
        actions: vec![ActionSpec {
            id: "fill_theme".into(),
            label: "Choose Theme".into(),
            shortcut: Some("Enter".into()),
            kind: ActionKind::FillQuery { query: ":theme ".into() },
        }],
        preview: None,
    });
}

#[allow(clippy::too_many_arguments)]
pub(super) fn diag_action(
    provider_id: &str,
    id: &str,
    title: String,
    subtitle: String,
    score: i64,
    icon: &str,
    badge: &str,
    action_label: &str,
    command: InternalCommandKind,
) -> ResultItem {
    ResultItem {
        id: id.into(),
        provider_id: provider_id.into(),
        title,
        subtitle,
        category: ResultCategory::System,
        score,
        icon: IconSpec::Monogram(icon.into()),
        badge: Some(badge.into()),
        copy_text: None,
        actions: vec![ActionSpec {
            id: id.into(),
            label: action_label.into(),
            shortcut: Some("Enter".into()),
            kind: ActionKind::InternalCommand { command },
        }],
        preview: None,
    }
}
