//! Global hotkey registration, conflict-rescue telemetry, tray pause & session restore.

use super::hotkey_override::{sync_conflict_override_hook, uninstall_conflict_override_hook};
use super::{AppShell, HOTKEY_ID, HOTKEY_LOCAL_TOGGLE_ID, HOTKEY_SUPER_PANEL_ID};
use tomoyo_core::{
    parse_hotkey, save_hotkey_health, HotkeyHealthReport, HotkeySlotStatus, Lang, TomoyoConfig,
};
use windows::Win32::Foundation::HWND;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    RegisterHotKey, UnregisterHotKey, HOT_KEY_MODIFIERS, MOD_CONTROL, MOD_NOREPEAT, MOD_SHIFT,
    VK_SPACE,
};

impl AppShell {
    pub(super) fn apply_registered_hotkeys(&mut self) {
        let cfg = self.config.read().map(|c| c.clone()).unwrap_or_default();
        unregister_all_hotkeys(self.hwnd);
        let (active, conflict, plug_hks, flow_hks) = register_all_hotkeys(
            self.hwnd,
            &cfg,
            &self.plugin_host,
            &mut self.host_toggle_registered,
        );
        self.hotkey_label = active;
        self.hotkey_conflict = conflict;
        self.plugin_hotkeys = plug_hks;
        self.flow_hotkeys = flow_hks;
        if let Some(tray) = &mut self.tray {
            tray.update_tooltip(&self.hotkey_label);
        }
    }

    pub(super) fn toggle_hotkeys_paused(&mut self) {
        self.hotkeys_paused = !self.hotkeys_paused;
        self.hotkeys_auto_yielded = false;
        super::hotkey_avoid::set_local_override_active(false);
        if self.hotkeys_paused {
            self.hotkey_ctx.on_foreground_activated(None);
            unregister_all_hotkeys(self.hwnd);
            self.sync_remote_click_watch();
            self.hotkey_label = self.lang.pick("快捷键已停用", "Hotkeys Paused").into();
            if let Some(tray) = &mut self.tray {
                tray.update_tooltip(&self.hotkey_label);
            }
            tracing::info!("Windows global hotkeys paused via tray toggle");
        } else {
            self.on_wts_session_restored();
            tracing::info!("Windows global hotkeys resumed via tray toggle");
        }
    }

    pub(super) fn sync_auto_yield_hotkeys(&mut self) {
        self.sync_hotkey_context_from_fg(false);
    }

    pub(super) fn on_wts_session_restored(&mut self) {
        if self.hotkeys_paused {
            self.resync_clipboard_listener_after_session_change();
            return;
        }
        let target = super::hotkey_avoid::query_yield_target(self.hwnd);
        self.hotkey_ctx.on_foreground_activated(target);
        self.apply_hotkey_context(true);
        self.sync_super_panel_hook();
        self.resync_clipboard_listener_after_session_change();
    }
}

pub(super) fn register_configured_hotkey(hwnd: HWND, spec: &str) -> (String, Option<String>) {
    if let Some(parsed) = parse_hotkey(spec) {
        unsafe {
            if RegisterHotKey(
                Some(hwnd),
                HOTKEY_ID,
                HOT_KEY_MODIFIERS(parsed.modifiers),
                parsed.vk,
            )
            .is_ok()
            {
                return (spec.to_string(), None);
            }
        }
    }
    let fallback_ok = unsafe {
        RegisterHotKey(
            Some(hwnd),
            HOTKEY_ID,
            HOT_KEY_MODIFIERS(MOD_CONTROL.0 | MOD_SHIFT.0 | MOD_NOREPEAT.0),
            VK_SPACE.0 as u32,
        )
        .is_ok()
    };
    if fallback_ok {
        ("Ctrl+Shift+Space".to_string(), Some(spec.to_string()))
    } else {
        ("Unbound".to_string(), Some(spec.to_string()))
    }
}

pub(super) fn unregister_all_hotkeys(hwnd: HWND) {
    uninstall_conflict_override_hook();
    super::plugin_hotkeys::unregister_plugin_hotkeys(hwnd);
    unsafe {
        let _ = UnregisterHotKey(Some(hwnd), HOTKEY_ID);
        let _ = UnregisterHotKey(Some(hwnd), HOTKEY_SUPER_PANEL_ID);
        let _ = UnregisterHotKey(Some(hwnd), HOTKEY_LOCAL_TOGGLE_ID);
    }
}

pub(super) fn unregister_yieldable_hotkeys_keep_host(hwnd: HWND, cfg: &TomoyoConfig) -> bool {
    unregister_all_hotkeys(hwnd);
    let spec = cfg.hotkey_local_toggle.trim();
    if register_optional_hotkey(hwnd, HOTKEY_LOCAL_TOGGLE_ID, spec) {
        return true;
    }
    cfg.override_conflict_hotkeys
        && parse_hotkey(spec).is_some_and(|p| {
            tracing::info!(slot = "local_toggle", hotkey = %spec, "Queued host toggle hotkey for WH_KEYBOARD_LL conflict rescue");
            sync_conflict_override_hook(hwnd, &[(HOTKEY_LOCAL_TOGGLE_ID, p.modifiers, p.vk)])
        })
}

#[allow(clippy::too_many_arguments)]
fn register_tracked_optional_slot(
    hwnd: HWND,
    id: i32,
    slot_name: &str,
    spec: &str,
    enabled: bool,
    allow_override: bool,
    lang: Lang,
    override_entries: &mut Vec<(i32, u32, u32)>,
) -> HotkeySlotStatus {
    let trimmed = spec.trim();
    if !enabled || trimmed.is_empty() {
        return HotkeySlotStatus { disabled: true, ..Default::default() };
    }
    if register_optional_hotkey(hwnd, id, trimmed) {
        return HotkeySlotStatus {
            spec: trimmed.into(),
            active: trimmed.into(),
            ok: true,
            disabled: false,
            overridden: false,
            reason: String::new(),
        };
    }
    if allow_override && let Some(p) = parse_hotkey(trimmed) {
        override_entries.push((id, p.modifiers, p.vk));
        tracing::info!(slot = slot_name, hotkey = %trimmed, id, "Queued hotkey for WH_KEYBOARD_LL conflict rescue");
        HotkeySlotStatus {
            spec: trimmed.into(),
            active: trimmed.into(),
            ok: true,
            disabled: false,
            overridden: true,
            reason: lang.pick("已高优先级接管生效", "Overridden via high-priority hook").into(),
        }
    } else {
        tracing::warn!(slot = slot_name, hotkey = %trimmed, "Optional global hotkey registration failed (occupied)");
        HotkeySlotStatus {
            spec: trimmed.into(),
            active: String::new(),
            ok: false,
            disabled: false,
            overridden: false,
            reason: lang.pick("热键被其他程序占用", "Hotkey occupied by another app").into(),
        }
    }
}

pub(super) fn register_all_hotkeys(
    hwnd: HWND,
    cfg: &TomoyoConfig,
    plugin_host: &tomoyo_plugin_host::PluginHost,
    host_toggle_registered: &mut bool,
) -> (String, Option<String>, Vec<tomoyo_plugin_host::ActivePluginHotkey>, Vec<String>) {
    super::hotkey_avoid::sync_hotkey_avoidance(cfg.suspend_hotkeys_in_fullscreen, &cfg.hotkey_excluded_apps);
    let lang = cfg.lang();
    let allow_override = cfg.override_conflict_hotkeys;
    let mut override_entries: Vec<(i32, u32, u32)> = Vec::new();
    let mut issues = Vec::new();

    let (mut active, main_conflict) = register_configured_hotkey(hwnd, &cfg.hotkey);
    let mut main_status = if let Some(orig) = main_conflict {
        if allow_override && let Some(p) = parse_hotkey(&orig) {
            unsafe { let _ = UnregisterHotKey(Some(hwnd), HOTKEY_ID); }
            override_entries.push((HOTKEY_ID, p.modifiers, p.vk));
            tracing::info!(slot = "main", hotkey = %orig, "Queued main hotkey for WH_KEYBOARD_LL conflict rescue");
            active = orig.clone();
            HotkeySlotStatus {
                spec: orig.clone(), active: orig, ok: true, disabled: false, overridden: true,
                reason: lang.pick("已高优先级接管生效", "Overridden via high-priority hook").into(),
            }
        } else {
            let msg = match lang {
                Lang::Zh => format!("主热键 {orig} 被占用，已改用 {active}"),
                Lang::En => format!("Main hotkey {orig} busy; using {active}"),
            };
            issues.push(msg.clone());
            HotkeySlotStatus { spec: orig, active: active.clone(), ok: false, disabled: false, overridden: false, reason: msg }
        }
    } else {
        HotkeySlotStatus { spec: cfg.hotkey.clone(), active: active.clone(), ok: true, disabled: false, overridden: false, reason: String::new() }
    };

    let disabled_slot = || HotkeySlotStatus { disabled: true, ..Default::default() };
    let (clip_status, tr_status, cap_status, pin_status, ocr_status, rec_status) = (
        disabled_slot(), disabled_slot(), disabled_slot(), disabled_slot(), disabled_slot(), disabled_slot(),
    );
    let mut plugin_health = std::collections::BTreeMap::new();
    let plug_hks = super::plugin_hotkeys::register_plugin_hotkeys(
        hwnd, cfg, plugin_host, &mut override_entries, &mut plugin_health, lang,
    );
    let flow_hks = super::plugin_hotkeys::register_flow_hotkeys(hwnd, cfg, &mut override_entries);
    let mut super_panel_status = register_tracked_optional_slot(
        hwnd, HOTKEY_SUPER_PANEL_ID, "super_panel", &cfg.super_panel.hotkey,
        cfg.super_panel.enabled, allow_override, lang, &mut override_entries,
    );
    let mut local_toggle_status = register_tracked_optional_slot(
        hwnd, HOTKEY_LOCAL_TOGGLE_ID, "local_toggle", &cfg.hotkey_local_toggle,
        true, allow_override, lang, &mut override_entries,
    );
    *host_toggle_registered = local_toggle_status.ok && !local_toggle_status.disabled;

    if !sync_conflict_override_hook(hwnd, &override_entries) {
        tracing::warn!("Failed to install low-level conflict override hook; conflicted hotkeys inactive");
        let hook_err = lang.pick("底层接管钩子挂载失败", "Override hook installation failed");
        for st in [&mut main_status, &mut super_panel_status, &mut local_toggle_status]
            .into_iter()
            .chain(plugin_health.values_mut())
        {
            if st.overridden {
                st.ok = false;
                st.overridden = false;
                st.reason = hook_err.into();
            }
        }
        *host_toggle_registered = local_toggle_status.ok && !local_toggle_status.disabled;
    }

    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
    save_hotkey_health(&HotkeyHealthReport {
        main: main_status, clipboard: clip_status, translate: tr_status, capture: cap_status,
        pin: pin_status, ocr: ocr_status, record: rec_status,
        super_panel: super_panel_status, local_toggle: local_toggle_status,
        plugins: plugin_health, updated_at_unix: now,
    });

    let summary = if issues.is_empty() { None } else {
        Some(match lang {
            Lang::Zh => format!("⚠ {}（按 Ctrl+, 调整）", issues.join("；")),
            Lang::En => format!("⚠ {} (Ctrl+, to change)", issues.join("; ")),
        })
    };
    (active, summary, plug_hks, flow_hks)
}

pub(super) fn register_optional_hotkey(hwnd: HWND, id: i32, spec: &str) -> bool {
    let trimmed = spec.trim();
    if trimmed.is_empty() {
        return false;
    }
    let Some(parsed) = parse_hotkey(trimmed) else {
        return false;
    };
    unsafe {
        RegisterHotKey(Some(hwnd), id, HOT_KEY_MODIFIERS(parsed.modifiers), parsed.vk).is_ok()
    }
}
