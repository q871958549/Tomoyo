//! Zero-thread Win32 `WH_MOUSE_LL` trigger & click-outside dismiss hook for Tomoyo Super Panel.
//!
//! Uses strictly balanced **Swallow-and-Replay** (`(0 DOWN, 0 UP)` when Super Panel triggers,
//! `(1 DOWN, 1 UP)` for normal short clicks, drags, or chords) so `win32k` NEVER desynchronizes
//! button state or locks implicit mouse capture onto background windows / Taskbar.

pub use super::trigger_guard::should_avoid_super_panel;
use super::trigger_guard::{replay_mouse_button, set_excluded_apps};
use super::trigger_hook::mouse_ll_proc;
use std::ffi::c_void;
use std::sync::atomic::{AtomicBool, AtomicI32, AtomicIsize, AtomicU32, AtomicU8, Ordering};
use std::sync::OnceLock;
use std::time::Instant;
use tomoyo_core::SuperPanelConfig;
use windows::Win32::Foundation::{HWND, POINT, WPARAM, LPARAM};
use windows::Win32::UI::WindowsAndMessaging::{
    PostMessageW, SetWindowsHookExW, UnhookWindowsHookEx, HHOOK, MSLLHOOKSTRUCT, WH_MOUSE_LL,
};

pub const BTN_NONE: u8 = 0;
pub const BTN_RIGHT: u8 = 1;
pub const BTN_MIDDLE: u8 = 2;

pub(super) const MODE_OFF: u8 = 0;
pub(super) const MODE_RIGHT_HOLD: u8 = 1;
pub(super) const MODE_MIDDLE_HOLD: u8 = 2;
pub(super) const MODE_MIDDLE_CLICK: u8 = 3;

pub(super) const DRAG_CANCEL_PX: i32 = 8;
pub(super) const MIDDLE_CLICK_MAX_MS: u32 = 420;
const HOLD_MAX_AGE_MS: u32 = 2500;
pub(super) const DISMISS_GRACE_MS: u32 = 80;

pub(super) static TARGET_HWND: AtomicIsize = AtomicIsize::new(0);
static HOOK_HANDLE: AtomicIsize = AtomicIsize::new(0);
static MSG_ARM: AtomicU32 = AtomicU32::new(0);
pub(super) static MSG_FIRE: AtomicU32 = AtomicU32::new(0);
pub(super) static TRIGGER_MODE: AtomicU8 = AtomicU8::new(MODE_OFF);
pub(super) static CLICK_WATCH_ACTIVE: AtomicBool = AtomicBool::new(false);
pub(super) static CLICK_NOTIFY_MSG: AtomicU32 = AtomicU32::new(0);

pub(super) static PANEL_OPEN: AtomicBool = AtomicBool::new(false);
pub(super) static PANEL_HWND: AtomicIsize = AtomicIsize::new(0);
pub(super) static PANEL_DISMISS_MSG: AtomicU32 = AtomicU32::new(0);
pub(super) static PANEL_OPENED_AT: AtomicU32 = AtomicU32::new(0);
pub(super) static PANEL_L: AtomicI32 = AtomicI32::new(0);
pub(super) static PANEL_T: AtomicI32 = AtomicI32::new(0);
pub(super) static PANEL_R: AtomicI32 = AtomicI32::new(0);
pub(super) static PANEL_B: AtomicI32 = AtomicI32::new(0);

pub(super) static ARM_BUTTON: AtomicU8 = AtomicU8::new(BTN_NONE);
static ARM_GEN: AtomicU32 = AtomicU32::new(0);
pub(super) static DOWN_X: AtomicI32 = AtomicI32::new(0);
pub(super) static DOWN_Y: AtomicI32 = AtomicI32::new(0);
pub(super) static DOWN_TIME: AtomicU32 = AtomicU32::new(0);
static DOWN_MS: AtomicU32 = AtomicU32::new(0);

pub(super) static SWALLOWED_DOWN: AtomicU8 = AtomicU8::new(BTN_NONE);
pub(super) static SWALLOW_UP_BUTTON: AtomicU8 = AtomicU8::new(BTN_NONE);
static EPOCH: OnceLock<Instant> = OnceLock::new();

#[inline]
pub(super) fn now_ms() -> u32 {
    EPOCH.get_or_init(Instant::now).elapsed().as_millis() as u32
}

/// Registers the active Super Panel screen bounds so outside clicks anywhere on Windows
/// dismiss it immediately and deterministically (even over taskbar or elevated apps).
pub fn set_panel_bounds(hwnd: HWND, x: i32, y: i32, w: i32, h: i32, dismiss_msg: u32, fresh_open: bool) {
    PANEL_L.store(x, Ordering::Release);
    PANEL_T.store(y, Ordering::Release);
    PANEL_R.store(x + w, Ordering::Release);
    PANEL_B.store(y + h, Ordering::Release);
    PANEL_HWND.store(hwnd.0 as isize, Ordering::Release);
    PANEL_DISMISS_MSG.store(dismiss_msg, Ordering::Release);
    if fresh_open {
        PANEL_OPENED_AT.store(now_ms(), Ordering::Release);
    }
    ARM_BUTTON.store(BTN_NONE, Ordering::Release);
    PANEL_OPEN.store(true, Ordering::Release);
}

#[inline]
pub fn clear_panel_open() {
    PANEL_OPEN.store(false, Ordering::Release);
    PANEL_HWND.store(0, Ordering::Release);
}

#[inline]
pub fn is_panel_open() -> bool {
    PANEL_OPEN.load(Ordering::Acquire)
}

#[inline]
pub(super) fn armed_screen_point() -> POINT {
    POINT { x: DOWN_X.load(Ordering::Acquire), y: DOWN_Y.load(Ordering::Acquire) }
}

/// Synchronizes the zero-thread `WH_MOUSE_LL` hook with `SuperPanelConfig`.
pub fn sync_trigger_hook(hwnd: HWND, cfg: &SuperPanelConfig, msg_arm: u32, msg_fire: u32) {
    TARGET_HWND.store(hwnd.0 as isize, Ordering::SeqCst);
    MSG_ARM.store(msg_arm, Ordering::SeqCst);
    MSG_FIRE.store(msg_fire, Ordering::SeqCst);
    set_excluded_apps(&cfg.excluded_apps);

    let mode = if !cfg.enabled {
        MODE_OFF
    } else {
        match cfg.trigger_mode.as_str() {
            "middle_hold" => MODE_MIDDLE_HOLD,
            "middle_click" => MODE_MIDDLE_CLICK,
            _ => MODE_RIGHT_HOLD,
        }
    };
    TRIGGER_MODE.store(mode, Ordering::SeqCst);

    if mode == MODE_OFF {
        if !CLICK_WATCH_ACTIVE.load(Ordering::Relaxed) {
            uninstall_trigger_hook();
        }
        return;
    }
    if HOOK_HANDLE.load(Ordering::SeqCst) != 0 {
        return;
    }
    match unsafe { SetWindowsHookExW(WH_MOUSE_LL, Some(mouse_ll_proc), None, 0) } {
        Ok(hhook) => {
            HOOK_HANDLE.store(hhook.0 as isize, Ordering::SeqCst);
            tracing::info!(
                mode = %cfg.trigger_mode,
                hold_ms = cfg.hold_ms,
                "Installed balanced low-level mouse trigger hook for Super Panel"
            );
        }
        Err(e) => tracing::warn!("SetWindowsHookExW(WH_MOUSE_LL) failed for Super Panel: {e}"),
    }
}

pub fn set_remote_click_watch(hwnd: HWND, notify_msg: u32, active: bool) {
    TARGET_HWND.store(hwnd.0 as isize, Ordering::SeqCst);
    CLICK_NOTIFY_MSG.store(notify_msg, Ordering::SeqCst);
    CLICK_WATCH_ACTIVE.store(active, Ordering::SeqCst);
    if !active {
        if TRIGGER_MODE.load(Ordering::SeqCst) == MODE_OFF { uninstall_trigger_hook(); }
        return;
    }
    if HOOK_HANDLE.load(Ordering::SeqCst) != 0 { return; }
    if let Ok(hhook) = unsafe { SetWindowsHookExW(WH_MOUSE_LL, Some(mouse_ll_proc), None, 0) } {
        HOOK_HANDLE.store(hhook.0 as isize, Ordering::SeqCst);
    }
}

pub fn uninstall_trigger_hook() {
    TRIGGER_MODE.store(MODE_OFF, Ordering::SeqCst);
    CLICK_WATCH_ACTIVE.store(false, Ordering::SeqCst);
    ARM_BUTTON.store(BTN_NONE, Ordering::SeqCst);
    SWALLOWED_DOWN.store(BTN_NONE, Ordering::SeqCst);
    SWALLOW_UP_BUTTON.store(BTN_NONE, Ordering::SeqCst);
    clear_panel_open();
    let raw = HOOK_HANDLE.swap(0, Ordering::SeqCst);
    if raw != 0 {
        unsafe { let _ = UnhookWindowsHookEx(HHOOK(raw as *mut c_void)); }
        tracing::info!("Uninstalled Super Panel mouse trigger hook");
    }
}

/// Validates that a hold timer expiration still matches a stationary swallowed physical press,
/// and marks its upcoming button-up to be silently dropped (yielding 0 DOWN + 0 UP to `win32k`).
pub fn consume_hold_if_valid(expected_gen: u32, btn: u8) -> Option<POINT> {
    if PANEL_OPEN.load(Ordering::Acquire)
        || ARM_BUTTON.load(Ordering::Acquire) != btn
        || ARM_GEN.load(Ordering::Acquire) != expected_gen
        || SWALLOWED_DOWN.load(Ordering::Acquire) != btn
        || !within_window(now_ms(), DOWN_MS.load(Ordering::Acquire), HOLD_MAX_AGE_MS)
    {
        return None;
    }
    ARM_BUTTON.store(BTN_NONE, Ordering::Release);
    SWALLOW_UP_BUTTON.store(btn, Ordering::Release);
    Some(armed_screen_point())
}

/// If a hold timer is rejected while the button is still swallowed, replays the synthetic
/// button-down so the user's real physical button-up pairs cleanly with `win32k`.
pub fn abort_armed_hold(expected_gen: u32, btn: u8) {
    if ARM_GEN.load(Ordering::Acquire) == expected_gen
        && SWALLOWED_DOWN.compare_exchange(btn, BTN_NONE, Ordering::AcqRel, Ordering::Relaxed).is_ok()
    {
        ARM_BUTTON.store(BTN_NONE, Ordering::Release);
        SWALLOW_UP_BUTTON.store(BTN_NONE, Ordering::Release);
        replay_mouse_button(btn, true, false);
    }
}

#[inline]
pub(super) fn release_swallowed_into_real_down() {
    let btn = SWALLOWED_DOWN.swap(BTN_NONE, Ordering::AcqRel);
    ARM_BUTTON.store(BTN_NONE, Ordering::Release);
    SWALLOW_UP_BUTTON.store(BTN_NONE, Ordering::Release);
    if btn != BTN_NONE {
        replay_mouse_button(btn, true, false);
    }
}

#[inline]
pub(super) fn within_window(now: u32, since: u32, limit: u32) -> bool {
    now.wrapping_sub(since) <= limit
}

#[inline]
pub(super) fn point_in_rect(x: i32, y: i32, l: i32, t: i32, r: i32, b: i32) -> bool {
    x >= l && x < r && y >= t && y < b
}

pub(super) fn arm_button(btn: u8, info: &MSLLHOOKSTRUCT, post_arm_timer: bool) {
    let seq = ARM_GEN.fetch_add(1, Ordering::AcqRel).wrapping_add(1);
    DOWN_X.store(info.pt.x, Ordering::Release);
    DOWN_Y.store(info.pt.y, Ordering::Release);
    DOWN_TIME.store(info.time, Ordering::Release);
    DOWN_MS.store(now_ms(), Ordering::Release);
    SWALLOW_UP_BUTTON.store(BTN_NONE, Ordering::Release);
    SWALLOWED_DOWN.store(btn, Ordering::Release);
    ARM_BUTTON.store(btn, Ordering::Release);
    if post_arm_timer {
        post_host(MSG_ARM.load(Ordering::Relaxed), seq as usize, btn as isize);
    }
}

#[inline]
pub(super) fn post_host(msg: u32, wparam: usize, lparam: isize) {
    let raw = TARGET_HWND.load(Ordering::Acquire);
    if raw != 0 && msg != 0 {
        unsafe {
            let _ = PostMessageW(Some(HWND(raw as *mut c_void)), msg, WPARAM(wparam), LPARAM(lparam));
        }
    }
}
