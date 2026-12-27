//! Linux Remote/Local hotkey context controller (KWin focus + taskbar/dock dwell + Host Key).

use crate::linux::hotkey_avoid;
use crate::linux::ipc::schedule_on_ui;
use crate::linux::shell_state::{with_current_core, AppCore};
use crate::linux::hotkeys::HOST_TOGGLE_SLOT_ID;
use crate::linux::{tomoyo_linux_context_hint, tomoyo_linux_tray_set_title};
use std::ffi::{c_int, c_void, CString};
use std::time::Instant;

const TASKBAR_ENTER_DELAY_MS: u32 = 150;
const CANVAS_RETURN_DELAY_MS: u32 = 650;

unsafe extern "C" {
    fn tomoyo_kwin_zone_timer_arm(
        delay_ms: u32,
        zone: c_int,
        cb: unsafe extern "C" fn(*mut c_void, c_int),
        ctx: *mut c_void,
    );
    fn tomoyo_kwin_zone_timer_cancel();
}

unsafe extern "C" fn on_zone_timer(_ctx: *mut c_void, zone: c_int) {
    schedule_on_ui(move || with_current_core(|st| st.on_zone_timer_fired(zone)));
}

impl AppCore {
    pub(super) fn shortcut_context_line(&self) -> String {
        let cfg = self.config.read().ok();
        let key = cfg.as_ref().map_or("", |cfg| cfg.hotkey_local_toggle.as_str());
        let registered = self.hotkeys.registered_ids.iter().any(|id| id == HOST_TOGGLE_SLOT_ID);
        self.hotkey_ctx.tray_context_line(self.lang, self.hotkeys.is_paused(), key, registered)
    }

    pub(super) fn refresh_tray_title(&self) {
        if self.ui.is_null() {
            return;
        }
        let status = self.shortcut_context_line();
        let label = if self.hotkeys.is_paused() || self.hotkey_ctx.allows_pointer_restore() || self.hotkey_ctx.should_yield() {
            format!("Tomoyo ({status})")
        } else {
            format!("Tomoyo ({})", self.hotkeys.active_label)
        };
        if let (Ok(cs), Ok(line)) = (CString::new(label), CString::new(status)) {
            let local = !self.hotkeys.is_paused() && !self.hotkeys.is_auto_yielded();
            unsafe { tomoyo_linux_tray_set_title(self.ui, cs.as_ptr(), line.as_ptr(), local.into()); }
        }
    }

    fn show_switch_hint(&mut self, manual: bool) {
        if self.hotkey_ctx.show_context_hint(manual, Instant::now())
            && let Ok(line) = CString::new(self.shortcut_context_line())
        {
            unsafe { tomoyo_linux_context_hint(line.as_ptr()); }
        }
    }

    pub(super) fn prepare_local_capture(&mut self, plugin_id: &str, action: &str) {
        if plugin_id != tomoyo_core::PLUGIN_CAPTURE { return; }
        unsafe { tomoyo_linux_context_hint(std::ptr::null()); }
        if matches!(action, "region" | "run_region") && self.hotkey_ctx.consume_local_capture() {
            unsafe { tomoyo_kwin_zone_timer_cancel(); }
            self.apply_hotkey_context();
        }
    }

    pub(super) fn apply_hotkey_context(&mut self) {
        let want_yield = self.hotkey_ctx.should_yield();
        if want_yield != self.hotkeys.is_auto_yielded() {
            let cfg = self.config.read().map(|c| c.clone()).unwrap_or_default();
            self.hotkeys.set_auto_yielded(want_yield, &cfg, &self.plugin_host);
            if !want_yield { unsafe { tomoyo_linux_context_hint(std::ptr::null()); } }
        }
        self.refresh_tray_title();
    }

    pub(super) fn on_kwin_fg_activated(&mut self, refresh: bool) {
        unsafe { tomoyo_kwin_zone_timer_cancel(); }
        if self.is_visible() || self.hotkeys.is_paused() {
            return;
        }
        let target = hotkey_avoid::query_yield_target(false);
        let entering = if refresh { self.hotkey_ctx.sync_foreground_state(target) }
            else { self.hotkey_ctx.on_foreground_activated(target) };
        self.apply_hotkey_context();
        if entering { self.show_switch_hint(false); }
    }

    pub(super) fn sync_hotkey_context_from_fg(&mut self) {
        if self.is_visible() || self.hotkeys.is_paused() {
            return;
        }
        let target = hotkey_avoid::query_yield_target(false);
        self.hotkey_ctx.sync_foreground_state(target);
        self.apply_hotkey_context();
    }

    pub(super) fn on_kwin_pointer_zone(&mut self, zone: i32) {
        self.last_pointer_zone = zone;
        let restore_enabled = self
            .config
            .read()
            .map(|c| c.hotkey_yield_taskbar_restore)
            .unwrap_or(true);
        if !restore_enabled
            || self.hotkeys.is_paused()
            || self.is_visible()
            || !self.hotkey_ctx.allows_pointer_restore()
        {
            unsafe { tomoyo_kwin_zone_timer_cancel(); }
            return;
        }
        if zone == 1 && self.hotkey_ctx.is_remote() {
            unsafe { tomoyo_kwin_zone_timer_arm(TASKBAR_ENTER_DELAY_MS, 1, on_zone_timer, std::ptr::null_mut()); }
        } else if zone == 0 && self.hotkey_ctx.is_pointer_override() {
            unsafe { tomoyo_kwin_zone_timer_arm(CANVAS_RETURN_DELAY_MS, 0, on_zone_timer, std::ptr::null_mut()); }
        } else {
            unsafe { tomoyo_kwin_zone_timer_cancel(); }
        }
    }

    fn on_zone_timer_fired(&mut self, zone: i32) {
        if self.hotkeys.is_paused() || self.is_visible() || self.last_pointer_zone != zone {
            return;
        }
        if zone == 1 && self.hotkey_ctx.on_local_pointer_intent() {
            tracing::info!("Restored Linux local hotkeys after taskbar/dock dwell");
            self.apply_hotkey_context();
        } else if zone == 0 && self.hotkey_ctx.on_remote_canvas_intent(false) {
            tracing::info!("Re-yielded Linux hotkeys after returning to remote canvas");
            self.apply_hotkey_context();
        }
    }

    pub(super) fn toggle_local_context_override(&mut self) {
        unsafe { tomoyo_kwin_zone_timer_cancel(); }
        if self.hotkeys.is_paused() {
            return;
        }
        let target = hotkey_avoid::query_yield_target(false);
        let changed = self.hotkey_ctx.on_host_key_pressed(target);
        tracing::info!(
            ctx = ?self.hotkey_ctx.context(),
            changed,
            "Host Key toggled Linux remote/local hotkey context"
        );
        self.apply_hotkey_context();
        if changed { self.show_switch_hint(true); }
    }
}
