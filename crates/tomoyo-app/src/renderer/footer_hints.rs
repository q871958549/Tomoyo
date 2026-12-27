//! Context-sensitive dynamic footer shortcut hints & cross-platform plugin/tray UX helpers.

use super::RenderState;
use tomoyo_core::Lang;
use tomoyo_protocol::{ActionKind, InternalCommandKind, ResultCategory, ResultItem};

const MAX_FOOTER_HINTS: usize = 4;

fn push_hint(out: &mut Vec<&'static str>, hint: &'static str) {
    if out.len() < MAX_FOOTER_HINTS && !out.contains(&hint) {
        out.push(hint);
    }
}

fn primary_enter_hint(lang: Lang, item: Option<&ResultItem>) -> &'static str {
    let Some(first) = item.and_then(|i| i.actions.first()) else {
        return lang.pick("↵ 打开", "↵ Open");
    };
    match &first.kind {
        ActionKind::CopyText { paste_immediately: true, .. }
        | ActionKind::CopyImage { paste_immediately: true, .. } => lang.pick("↵ 粘贴", "↵ Paste"),
        ActionKind::CopyText { .. } | ActionKind::CopyImage { .. } => lang.pick("↵ 复制", "↵ Copy"),
        _ => lang.pick("↵ 打开", "↵ Open"),
    }
}

/// The keycap and both text renderers must reserve exactly the same width.
pub(crate) fn selected_action(lang: Lang, item: &ResultItem, compact: bool) -> (&'static str, f32) {
    let Some(action) = item.actions.first() else { return ("—", 32.0); };
    let hint = match &action.kind {
        ActionKind::InternalCommand { command: InternalCommandKind::RunFlow { .. } } => lang.pick("↵ 运行流程", "↵ Run flow"),
        ActionKind::LaunchPath { .. } if !compact && item.category == ResultCategory::File => lang.pick("↵ 打开文件", "↵ Open file"),
        ActionKind::CopyText { .. } | ActionKind::CopyImage { .. } => primary_enter_hint(lang, Some(item)),
        ActionKind::FillQuery { .. } if action.id == "file_examples" => lang.pick("↵ 看示例", "↵ Examples"),
        ActionKind::FillQuery { .. } => lang.pick("↵ 填入", "↵ Fill"),
        ActionKind::FocusWindow { .. } => lang.pick("↵ 切换", "↵ Switch"),
        ActionKind::SystemCommand { .. } => lang.pick("↵ 执行", "↵ Run"),
        ActionKind::OpenUrl { .. } | ActionKind::LaunchPath { .. } | ActionKind::OpenWebView { .. } => lang.pick("↵ 打开", "↵ Open"),
        _ => return ("Enter", 44.0),
    };
    (hint, if hint.chars().count() > 5 && (lang == Lang::Zh || hint.len() > 10) { 86.0 } else { 62.0 })
}

fn item_has_workbench_upgrade(item: &ResultItem) -> bool {
    if item.actions.iter().any(|a| {
        matches!(
            a.id.as_str(),
            "edit_workbench" | "open_workbench" | "open_tr" | "open_quiet_md" | "launch_qm"
        ) || matches!(a.kind, ActionKind::OpenWebView { .. })
    }) {
        return true;
    }
    resolve_item_plugin_id(item).is_some_and(|pid| {
        matches!(
            pid,
            "dev.tomoyo.clipboard"
                | "dev.tomoyo.notes"
                | "dev.tomoyo.translate"
                | "dev.tomoyo.ocr"
                | "dev.tomoyo.markdown-editor"
        )
    })
}

/// Extracts the owning external plugin ID from a `ResultItem` when present.
pub fn resolve_item_plugin_id(item: &ResultItem) -> Option<&str> {
    for act in &item.actions {
        match &act.kind {
            ActionKind::PluginExecute { plugin_id, .. }
            | ActionKind::OpenWebView { plugin_id, .. } => return Some(plugin_id.as_str()),
            ActionKind::InternalCommand {
                command: InternalCommandKind::OpenSettingsRoute { route },
            } => {
                if let Some(pid) = route.strip_prefix("plugins:").filter(|s| !s.is_empty()) {
                    return Some(pid);
                }
            }
            _ => {}
        }
    }
    let pid = item.provider_id.trim();
    (!pid.is_empty() && !pid.starts_with("builtin.")).then_some(pid)
}

/// Builds 3–4 contextually relevant shortcut hints for the shared launcher footer bar.
pub fn build_contextual_footer_hints(
    lang: Lang,
    query: &str,
    selected_item: Option<&ResultItem>,
    preview_relevant: bool,
    filter_bar_visible: bool,
    inline_dock_active: bool,
) -> String {
    if inline_dock_active {
        return lang
            .pick(
                "Esc 返回搜索 · Ctrl+E 独立窗 · Ctrl+, 设置",
                "Esc Back to Search · Ctrl+E Pop Out · Ctrl+, Settings",
            )
            .to_string();
    }

    let has_workbench = selected_item.is_some_and(item_has_workbench_upgrade);
    let has_delete = selected_item.is_some_and(|i| i.actions.iter().any(|a| a.id == "delete"));
    let has_pin = selected_item
        .is_some_and(|i| i.actions.iter().any(|a| matches!(a.id.as_str(), "pin" | "toggle_pin")));
    let is_empty_default = query.trim().is_empty()
        && !has_workbench
        && !has_delete
        && !has_pin
        && matches!(selected_item.map(|i| i.category), None | Some(ResultCategory::App));

    if is_empty_default {
        return lang
            .pick(
                "↵ 打开 · Tab/Ctrl+K 动作 · / 指令速查 · Ctrl+, 设置",
                "↵ Open · Tab/Ctrl+K Actions · / Commands · Ctrl+, Settings",
            )
            .to_string();
    }

    let mut hints = Vec::with_capacity(MAX_FOOTER_HINTS);
    if let Some(item) = selected_item.filter(|i| !i.actions.is_empty()) {
        let (key, _) = selected_action(lang, item, false);
        push_hint(&mut hints, if key == "Enter" { lang.pick("↵ 执行", "↵ Run") } else { key });
    }

    if has_workbench {
        push_hint(&mut hints, lang.pick("Ctrl+E 独立窗编辑", "Ctrl+E Workbench"));
    }
    if has_delete {
        push_hint(&mut hints, lang.pick("Ctrl+D 删除", "Ctrl+D Delete"));
    }
    if has_pin {
        push_hint(&mut hints, lang.pick("Ctrl+Shift+P 置顶", "Ctrl+Shift+P Pin"));
    }

    let has_preview = preview_relevant || selected_item.is_some_and(|i| i.preview.is_some());
    if has_preview {
        push_hint(&mut hints, lang.pick("Ctrl+P 预览", "Ctrl+P Preview"));
    }
    if selected_item.is_none_or(|i| !i.actions.is_empty()) {
        push_hint(&mut hints, lang.pick("Tab/Ctrl+K 动作", "Tab/Ctrl+K Actions"));
    }
    if filter_bar_visible {
        push_hint(&mut hints, lang.pick("Ctrl+Tab 分组", "Ctrl+Tab Filter"));
    }
    push_hint(&mut hints, lang.pick("/ 指令速查", "/ Commands"));
    push_hint(&mut hints, lang.pick("Ctrl+, 设置", "Ctrl+, Settings"));

    hints.join(" · ")
}

pub(crate) fn resolve_footer_left_text(state: &RenderState<'_>) -> String {
    if let Some(toast) = state.toast {
        return toast.to_string();
    }
    if state.action_menu_open {
        return state
            .lang
            .pick(
                "动作菜单：↑↓ 选择 · ↵ 执行 · Esc 返回",
                "Actions: ↑↓ Select · ↵ Execute · Esc Close",
            )
            .to_string();
    }
    build_contextual_footer_hints(
        state.lang,
        state.query,
        state.items.get(state.selected),
        state.preview.is_some(),
        state.filter_bar_visible,
        state.inline_dock_active,
    )
}

pub fn format_tray_hotkey_toggle_label(lang: Lang, paused: bool) -> &'static str {
    if paused {
        lang.pick("恢复全局快捷键（已停用）", "Resume Global Hotkeys (Paused)")
    } else {
        lang.pick("停用全局快捷键", "Pause Global Hotkeys")
    }
}

pub fn format_tray_update_label(lang: Lang, update_info: Option<(&str, bool)>) -> String {
    match update_info {
        Some((ver, true)) => match lang {
            Lang::Zh => format!("立即自动更新 v{ver} 并重启"),
            Lang::En => format!("Auto-Update to v{ver} & Restart"),
        },
        Some((ver, false)) => match lang {
            Lang::Zh => format!("发现新版本 v{ver}"),
            Lang::En => format!("New Version v{ver}"),
        },
        None => lang.pick("检查更新", "Check for Updates").to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tomoyo_protocol::{ActionSpec, IconSpec, PreviewSpec};

    fn dummy_item(
        provider_id: &str,
        category: ResultCategory,
        action_ids: &[&str],
        with_preview: bool,
    ) -> ResultItem {
        ResultItem {
            id: "test:item".into(),
            provider_id: provider_id.into(),
            title: "Demo".into(),
            subtitle: "Sub".into(),
            category,
            score: 100,
            icon: IconSpec::Monogram("D".into()),
            badge: None,
            copy_text: None,
            actions: action_ids
                .iter()
                .map(|id| ActionSpec {
                    id: (*id).into(),
                    label: (*id).into(),
                    shortcut: None,
                    kind: ActionKind::FillQuery { query: String::new() },
                })
                .collect(),
            preview: with_preview.then(|| PreviewSpec::Text {
                title: "P".into(),
                body: "Body".into(),
            }),
        }
    }

    #[test]
    fn selected_row_labels_reflect_the_actual_action() {
        let mut row = dummy_item("builtin.flows", ResultCategory::System, &["flow"], false);
        row.actions[0].kind = ActionKind::InternalCommand {
            command: InternalCommandKind::RunFlow { flow_id: "clean".into(), input: String::new() },
        };
        assert_eq!(selected_action(Lang::Zh, &row, false).0, "↵ 运行流程");
        assert!(build_contextual_footer_hints(Lang::Zh, "cmd", Some(&row), false, false, false).starts_with("↵ 运行流程"));
        row.actions[0].kind = ActionKind::FillQuery { query: "f ".into() };
        assert_eq!(selected_action(Lang::En, &row, true).0, "↵ Fill");
        row.actions.clear();
        assert_eq!(selected_action(Lang::Zh, &row, true).0, "—");
    }

    #[test]
    fn empty_query_default_app_shows_starter_guidance_in_zh_and_en() {
        let app = dummy_item("builtin.apps", ResultCategory::App, &["open", "reveal"], true);
        let zh = build_contextual_footer_hints(Lang::Zh, "", Some(&app), true, false, false);
        assert_eq!(zh, "↵ 打开 · Tab/Ctrl+K 动作 · / 指令速查 · Ctrl+, 设置");
        let en = build_contextual_footer_hints(Lang::En, "", Some(&app), true, false, false);
        assert_eq!(en, "↵ Open · Tab/Ctrl+K Actions · / Commands · Ctrl+, Settings");
    }

    #[test]
    fn workbench_delete_and_pin_actions_surface_capped_at_four_hints() {
        let cb = dummy_item(
            "dev.tomoyo.clipboard",
            ResultCategory::Clipboard,
            &["paste", "edit_workbench", "pin", "delete"],
            true,
        );
        let zh = build_contextual_footer_hints(Lang::Zh, "cb ", Some(&cb), true, true, false);
        assert!(zh.contains("Ctrl+E 独立窗编辑"));
        assert!(zh.contains("Ctrl+D 删除"));
        assert!(zh.contains("Ctrl+Shift+P 置顶"));
        assert_eq!(zh.split(" · ").count(), 4);

        let en = build_contextual_footer_hints(Lang::En, "cb ", Some(&cb), true, true, false);
        assert!(en.contains("Ctrl+E Workbench"));
        assert!(en.contains("Ctrl+D Delete"));
        assert!(en.contains("Ctrl+Shift+P Pin"));
        assert_eq!(en.split(" · ").count(), 4);
    }

    #[test]
    fn preview_hint_surfaces_in_both_zh_and_en() {
        let file = dummy_item("builtin.everything", ResultCategory::File, &["open", "reveal"], true);
        let zh = build_contextual_footer_hints(Lang::Zh, "f report", Some(&file), false, true, false);
        let en = build_contextual_footer_hints(Lang::En, "f report", Some(&file), false, true, false);
        assert!(zh.contains("Ctrl+P 预览"));
        assert!(en.contains("Ctrl+P Preview"));
        assert!(en.split(" · ").count() <= 4);
    }

    #[test]
    fn inline_dock_active_shows_escape_and_popout_hints() {
        let zh = build_contextual_footer_hints(Lang::Zh, "md ", None, true, false, true);
        assert!(zh.contains("Esc 返回搜索"));
        assert!(zh.contains("Ctrl+E 独立窗"));
        let en = build_contextual_footer_hints(Lang::En, "md ", None, true, false, true);
        assert!(en.contains("Esc Back to Search"));
        assert!(en.contains("Ctrl+E Pop Out"));
    }

    #[test]
    fn resolve_item_plugin_id_detects_plugins_and_ignores_builtins() {
        let builtin = dummy_item("builtin.apps", ResultCategory::App, &["open"], false);
        assert_eq!(resolve_item_plugin_id(&builtin), None);
        let note = dummy_item("dev.tomoyo.notes", ResultCategory::Plugin, &["open_workbench"], true);
        assert_eq!(resolve_item_plugin_id(&note), Some("dev.tomoyo.notes"));
    }

    #[test]
    fn tray_labels_avoid_raw_command_clutter() {
        assert_eq!(format_tray_update_label(Lang::Zh, None), "检查更新");
        assert_eq!(format_tray_update_label(Lang::En, None), "Check for Updates");
        assert_eq!(
            format_tray_update_label(Lang::Zh, Some(("2.8.0", true))),
            "立即自动更新 v2.8.0 并重启"
        );
        assert_eq!(format_tray_hotkey_toggle_label(Lang::Zh, false), "停用全局快捷键");
        assert_eq!(format_tray_hotkey_toggle_label(Lang::En, true), "Resume Global Hotkeys (Paused)");
    }
}
