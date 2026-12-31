//! Windows click-driven Remote/Local hotkey context controller & tray status indicator.

use super::hotkey_avoid;
use super::hotkeys_win::unregister_yieldable_hotkeys_keep_host;
use super::{AppShell, WM_APP_POINTER_CLICK};
use std::time::Instant;
use windows::Win32::Foundation::POINT;

impl AppShell {
    pub(super) fn shortcut_context_line(&self) -> String {
        let cfg = self.config.read().ok();
        let key = cfg.as_ref().map_or("", |cfg| cfg.hotkey_local_toggle.as_str());
        self.hotkey_ctx.tray_context_line(self.lang, self.hotkeys_paused, key, self.host_toggle_registered)
    }

    pub(super) fn refresh_tray_tooltip(&mut self) {
        let tip = if self.hotkeys_paused || self.hotkey_ctx.is_local_override() || self.hotkey_ctx.should_yield() {
            self.shortcut_context_line()
        } else {
            self.hotkey_label.clone()
        };
        if let Some(tray) = &mut self.tray { tray.update_tooltip(&tip); }
    }

    fn show_switch_hint(&mut self, manual: bool) {
        if self.hotkey_ctx.show_context_hint(manual, Instant::now())
            && let Some(tray) = &self.tray
        {
            tray.show_context_hint(&self.shortcut_context_line());
        }
    }

    pub(super) fn prepare_local_capture(&mut self, plugin_id: &str, action: &str) {
        if plugin_id != tomoyo_core::PLUGIN_CAPTURE { return; }
        if let Some(tray) = &self.tray { tray.show_context_hint(""); }
        if matches!(action, "region" | "run_region") && self.hotkey_ctx.consume_local_capture() {
            self.apply_hotkey_context(false);
        }
    }

    pub(super) fn sync_remote_click_watch(&self) {
        let restore_enabled = self
            .config
            .read()
            .map(|c| c.hotkey_yield_taskbar_restore)
            .unwrap_or(true);
        let active = self.tray.is_some()
            && !self.hotkeys_paused
            && restore_enabled
            && self.hotkey_ctx.allows_pointer_restore();
        crate::super_panel::trigger::set_remote_click_watch(self.hwnd, WM_APP_POINTER_CLICK, active);
    }

    pub(super) fn apply_hotkey_context(&mut self, rebind: bool) {
        hotkey_avoid::set_local_override_active(self.hotkey_ctx.is_local_override());
        let want_yield = self.hotkey_ctx.should_yield();
        if rebind || want_yield != self.hotkeys_auto_yielded {
            self.hotkeys_auto_yielded = want_yield;
            if want_yield {
                let cfg = self.config.read().map(|c| c.clone()).unwrap_or_default();
                self.host_toggle_registered = unregister_yieldable_hotkeys_keep_host(self.hwnd, &cfg);
                tracing::info!(host_key = self.host_toggle_registered, "Auto-yielded Windows hotkeys");
            } else {
                if let Some(tray) = &self.tray { tray.show_context_hint(""); }
                self.apply_registered_hotkeys();
                tracing::info!("Restored Windows hotkeys after returning to local context");
            }
        }
        self.sync_remote_click_watch();
        self.refresh_tray_tooltip();
    }

    pub(super) fn on_fg_changed_event(&mut self) {
        if self.hotkeys_paused { return; }
        let target = hotkey_avoid::query_yield_target(self.hwnd);
        let entering = self.hotkey_ctx.on_foreground_activated(target);
        self.apply_hotkey_context(false);
        if entering { self.show_switch_hint(false); }
    }

    pub(super) fn sync_hotkey_context_from_fg(&mut self, rebind: bool) {
        if self.hotkeys_paused {
            self.hotkeys_auto_yielded = false;
            hotkey_avoid::set_local_override_active(false);
            self.sync_remote_click_watch();
            return;
        }
        let target = hotkey_avoid::query_yield_target(self.hwnd);
        self.hotkey_ctx.sync_foreground_state(target);
        self.apply_hotkey_context(rebind);
    }

    pub(super) fn on_pointer_click_event(&mut self, x: i32, y: i32) {
        if self.hotkeys_paused || !self.hotkey_ctx.allows_pointer_restore() {
            return;
        }
        let restore_enabled = self
            .config
            .read()
            .map(|c| c.hotkey_yield_taskbar_restore)
            .unwrap_or(true);
        if !restore_enabled { return; }
        match hotkey_avoid::is_point_in_remote_canvas(POINT { x, y }) {
            Some(false) if self.hotkey_ctx.on_local_pointer_intent() => {
                tracing::info!(x, y, "Restored Windows local hotkeys after click outside remote canvas");
                self.apply_hotkey_context(false);
            }
            Some(true) if self.hotkey_ctx.on_remote_canvas_intent(true) => {
                tracing::info!(x, y, "Re-yielded Windows hotkeys after click inside remote canvas");
                self.apply_hotkey_context(false);
            }
            _ => {}
        }
    }

    pub(super) fn toggle_local_context_override(&mut self) {
        if self.hotkeys_paused { return; }
        let target = hotkey_avoid::query_yield_target(self.hwnd);
        let changed = self.hotkey_ctx.on_host_key_pressed(target);
        tracing::info!(
            ctx = ?self.hotkey_ctx.context(),
            changed,
            "Host Key toggled Windows remote/local hotkey context"
        );
        self.apply_hotkey_context(false);
        if changed { self.show_switch_hint(true); }
    }
}
