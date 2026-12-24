//! Win32 message/timer constants and process-global re-entrant atomic RAII guards.

use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use windows::Win32::UI::WindowsAndMessaging::WM_APP;

pub(super) const HOTKEY_ID: i32 = 1;
pub(super) const HOTKEY_SUPER_PANEL_ID: i32 = 2;
pub(super) const HOTKEY_LOCAL_TOGGLE_ID: i32 = 3;
pub(super) const EDIT_CTRL_ID: usize = 101;
pub(super) const EDIT_SUBCLASS_ID: usize = 1;
pub(super) const WM_APP_RESULTS_READY: u32 = WM_APP + 1;
pub(super) const WM_APP_EDIT_KEY: u32 = WM_APP + 2;
pub(super) const WM_APP_PASTE_INTERCEPT: u32 = WM_APP + 3;
pub const WM_APP_UPDATE_READY: u32 = WM_APP + 4;
pub(super) const WM_APP_CONFIG_SAVED: u32 = WM_APP + 20;
pub const WM_APP_WAKE_EXISTING: u32 = WM_APP + 21;
pub(super) const WM_APP_UPDATE_INSTALLED: u32 = WM_APP + 22;
pub(super) const WM_APP_FLOW_DONE: u32 = WM_APP + 24;
pub(super) const WM_APP_LAUNCH_DONE: u32 = WM_APP + 25;
pub(super) const WM_APP_SHOW_CONTEXT_MENU: u32 = WM_APP + 26;
pub(super) const WM_APP_PLUGIN_EVENT_DONE: u32 = WM_APP + 27;
pub(super) const WM_APP_PLUGIN_EXEC_DONE: u32 = WM_APP + 28;
pub(super) const WM_APP_FG_CHANGED: u32 = WM_APP + 29;
pub(super) const WM_APP_POINTER_CLICK: u32 = WM_APP + 30;
pub(super) const TIMER_HIBERNATE: usize = 1001;
pub(super) const TIMER_CLEAR_TOAST: usize = 1002;
pub(super) const TIMER_FOCUS_GUARD: usize = 1003;
pub(super) const TIMER_LAUNCH_HIDE: usize = 1004;
pub(super) const TIMER_SETTINGS_HIDE: usize = 1005;
pub(super) const TIMER_FADE_HIDE: usize = 1006;
pub(super) const TIMER_LAUNCH_TICK: usize = 1007;
pub(super) const EM_SETCUEBANNER: u32 = 0x1501;
pub(super) const EM_GETSEL: u32 = 0x00B0;
pub(super) const EM_SETSEL: u32 = 0x00B1;

static MODAL_OVERLAY_DEPTH: AtomicUsize = AtomicUsize::new(0);
static ASYNC_MODAL_OVERLAY: AtomicBool = AtomicBool::new(false);
static SUPPRESS_EDIT_CHANGE_DEPTH: AtomicUsize = AtomicUsize::new(0);

/// RAII guard for synchronous modal Win32 loops (context menus, OLE drag-drop).
/// Uses process-global atomics rather than a `&mut AppShell` bool so LLVM `noalias`
/// dead-store elimination cannot elide the store before a re-entrant Win32 callback.
pub(super) struct ModalOverlayGuard;

impl Drop for ModalOverlayGuard {
    fn drop(&mut self) {
        MODAL_OVERLAY_DEPTH.fetch_sub(1, Ordering::SeqCst);
    }
}

pub(super) fn enter_modal_overlay() -> ModalOverlayGuard {
    MODAL_OVERLAY_DEPTH.fetch_add(1, Ordering::SeqCst);
    ModalOverlayGuard
}

pub(super) fn set_async_modal_overlay(active: bool) {
    ASYNC_MODAL_OVERLAY.store(active, Ordering::SeqCst);
}

pub(super) fn is_modal_overlay_active() -> bool {
    MODAL_OVERLAY_DEPTH.load(Ordering::SeqCst) > 0 || ASYNC_MODAL_OVERLAY.load(Ordering::SeqCst)
}

/// RAII guard suppressing synchronous `WM_COMMAND(EN_CHANGE)` callbacks during `SetWindowTextW`.
pub(super) struct EditChangeSuppressGuard;

impl Drop for EditChangeSuppressGuard {
    fn drop(&mut self) {
        SUPPRESS_EDIT_CHANGE_DEPTH.fetch_sub(1, Ordering::SeqCst);
    }
}

pub(super) fn suppress_edit_change() -> EditChangeSuppressGuard {
    SUPPRESS_EDIT_CHANGE_DEPTH.fetch_add(1, Ordering::SeqCst);
    EditChangeSuppressGuard
}

pub(super) fn is_edit_change_suppressed() -> bool {
    SUPPRESS_EDIT_CHANGE_DEPTH.load(Ordering::SeqCst) > 0
}

#[cfg(test)]
mod guard_tests {
    use super::*;

    #[test]
    fn reentrant_atomic_guards_nest_and_reset_cleanly() {
        set_async_modal_overlay(false);
        assert!(!is_modal_overlay_active());
        assert!(!is_edit_change_suppressed());

        {
            let _outer = enter_modal_overlay();
            assert!(is_modal_overlay_active());
            {
                let _inner = enter_modal_overlay();
                assert!(is_modal_overlay_active());
            }
            assert!(is_modal_overlay_active());
        }
        assert!(!is_modal_overlay_active());

        set_async_modal_overlay(true);
        assert!(is_modal_overlay_active());
        {
            let _scoped = enter_modal_overlay();
            assert!(is_modal_overlay_active());
        }
        assert!(is_modal_overlay_active());
        set_async_modal_overlay(false);
        assert!(!is_modal_overlay_active());

        {
            let _e1 = suppress_edit_change();
            assert!(is_edit_change_suppressed());
            {
                let _e2 = suppress_edit_change();
                assert!(is_edit_change_suppressed());
            }
            assert!(is_edit_change_suppressed());
        }
        assert!(!is_edit_change_suppressed());
    }
}
