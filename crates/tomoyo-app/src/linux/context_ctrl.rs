//! Linux Remote/Local hotkey context controller (KWin focus + taskbar/dock dwell + Host Key).

use crate::linux::hotkey_avoid;
use crate::linux::ipc::schedule_on_ui;
use crate::linux::shell_state::{with_current_core, AppCore};
use crate::linux::tomoyo_linux_tray_set_title;
use std::ffi::{c_int, c_void, CString};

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
    pub(super) fn refresh_tray_title(&self) {
        if self.ui.is_null() {
            return;
        }
        let label = if self.hotkeys.is_paused() {
            format!("Tomoyo ({})", self.hotkeys.active_label)
        } else if let Some(suffix) = self.hotkey_ctx.tray_status_suffix(self.lang) {
            format!("Tomoyo ({} · {suffix})", self.hotkeys.active_label)
        } else {
            format!("Tomoyo ({})", self.hotkeys.active_label)
        };
        if let Ok(cs) = CString::new(label) {
            unsafe { tomoyo_linux_tray_set_title(self.ui, cs.as_ptr()); }
        }
    }

    pub(super) fn apply_hotkey_context(&mut self) {
        let want_yield = self.hotkey_ctx.should_yield();
        if want_yield != self.hotkeys.is_auto_yielded() {
            let cfg = self.config.read().map(|c| c.clone()).unwrap_or_default();
            self.hotkeys.set_auto_yielded(want_yield, &cfg, &self.plugin_host);
        }
        self.refresh_tray_title();
    }

    pub(super) fn on_kwin_fg_activated(&mut self) {
        unsafe { tomoyo_kwin_zone_timer_cancel(); }
        if self.is_visible() || self.hotkeys.is_paused() {
            return;
        }
        let target = hotkey_avoid::query_yield_target(false);
        self.hotkey_ctx.on_foreground_activated(target);
        self.apply_hotkey_context();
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
    }
}
