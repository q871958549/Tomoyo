//! Low-level `WH_MOUSE_LL` callback, button state machine & unit tests for Super Panel trigger.

use super::trigger::{
    arm_button, armed_screen_point, now_ms, point_in_rect, post_host,
    release_swallowed_into_real_down, within_window, ARM_BUTTON, BTN_MIDDLE, BTN_NONE, BTN_RIGHT,
    CLICK_NOTIFY_MSG, CLICK_WATCH_ACTIVE, DISMISS_GRACE_MS, DOWN_TIME, DOWN_X, DOWN_Y,
    DRAG_CANCEL_PX, MIDDLE_CLICK_MAX_MS, MODE_MIDDLE_CLICK, MODE_MIDDLE_HOLD, MODE_RIGHT_HOLD,
    MSG_FIRE, PANEL_B, PANEL_DISMISS_MSG, PANEL_HWND, PANEL_L, PANEL_OPEN, PANEL_OPENED_AT,
    PANEL_R, PANEL_T, SWALLOWED_DOWN, SWALLOW_UP_BUTTON, TARGET_HWND, TRIGGER_MODE,
};
use super::trigger_guard::{replay_mouse_button, should_bypass_on_down, REPLAY_EXTRA_INFO};
use std::ffi::c_void;
use std::sync::atomic::Ordering;
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::UI::WindowsAndMessaging::{
    CallNextHookEx, PostMessageW, MSLLHOOKSTRUCT, WM_LBUTTONDOWN, WM_MBUTTONDOWN, WM_MBUTTONUP,
    WM_MOUSEMOVE, WM_RBUTTONDOWN, WM_RBUTTONUP, WM_XBUTTONDOWN,
};

#[inline]
pub(super) fn moved_past_threshold(x0: i32, y0: i32, x1: i32, y1: i32) -> bool {
    (x1 - x0).abs() > DRAG_CANCEL_PX || (y1 - y0).abs() > DRAG_CANCEL_PX
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum UpResolution {
    PassThrough,
    SwallowSilent,
    FireMiddleAndSwallow,
    ReplayClickAndSwallow,
}

pub(super) fn resolve_button_up(
    btn: u8,
    swallowed_down: u8,
    was_armed: bool,
    was_fired: bool,
    mode: u8,
    stationary: bool,
    elapsed_ms: u32,
) -> UpResolution {
    if swallowed_down != btn {
        return UpResolution::PassThrough;
    }
    if was_fired {
        return UpResolution::SwallowSilent;
    }
    if mode == MODE_MIDDLE_CLICK
        && btn == BTN_MIDDLE
        && was_armed
        && stationary
        && elapsed_ms <= MIDDLE_CLICK_MAX_MS
    {
        return UpResolution::FireMiddleAndSwallow;
    }
    UpResolution::ReplayClickAndSwallow
}

pub(super) unsafe extern "system" fn mouse_ll_proc(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if code >= 0 && lparam.0 != 0 {
        let info = unsafe { &*(lparam.0 as *const MSLLHOOKSTRUCT) };
        if info.dwExtraInfo != REPLAY_EXTRA_INFO {
            let msg = wparam.0 as u32;
            let mode = TRIGGER_MODE.load(Ordering::Relaxed);

            if CLICK_WATCH_ACTIVE.load(Ordering::Relaxed)
                && matches!(msg, WM_LBUTTONDOWN | WM_RBUTTONDOWN)
            {
                let c_msg = CLICK_NOTIFY_MSG.load(Ordering::Relaxed);
                let host = TARGET_HWND.load(Ordering::Acquire);
                if host != 0 && c_msg != 0 {
                    unsafe {
                        let _ = PostMessageW(
                            Some(HWND(host as *mut c_void)),
                            c_msg,
                            WPARAM(info.pt.x as u32 as usize),
                            LPARAM(info.pt.y as isize),
                        );
                    }
                }
            }

            if matches!(msg, WM_RBUTTONUP | WM_MBUTTONUP) {
                let btn = if msg == WM_RBUTTONUP { BTN_RIGHT } else { BTN_MIDDLE };
                let sw = SWALLOWED_DOWN.load(Ordering::Acquire);
                if sw == btn {
                    SWALLOWED_DOWN.store(BTN_NONE, Ordering::Release);
                    let was_armed = ARM_BUTTON.swap(BTN_NONE, Ordering::AcqRel) == btn;
                    let was_fired = SWALLOW_UP_BUTTON.swap(BTN_NONE, Ordering::AcqRel) == btn;
                    let elapsed = info.time.wrapping_sub(DOWN_TIME.load(Ordering::Acquire));
                    let stationary = !moved_past_threshold(
                        DOWN_X.load(Ordering::Acquire),
                        DOWN_Y.load(Ordering::Acquire),
                        info.pt.x,
                        info.pt.y,
                    );
                    match resolve_button_up(btn, sw, was_armed, was_fired, mode, stationary, elapsed) {
                        UpResolution::SwallowSilent => return LRESULT(1),
                        UpResolution::FireMiddleAndSwallow => {
                            post_host(MSG_FIRE.load(Ordering::Relaxed), BTN_MIDDLE as usize, 0);
                            return LRESULT(1);
                        }
                        UpResolution::ReplayClickAndSwallow => {
                            replay_mouse_button(btn, true, true);
                            return LRESULT(1);
                        }
                        UpResolution::PassThrough => {}
                    }
                }
            }

            if PANEL_OPEN.load(Ordering::Acquire) {
                if matches!(msg, WM_LBUTTONDOWN | WM_RBUTTONDOWN | WM_MBUTTONDOWN | WM_XBUTTONDOWN)
                    && !within_window(now_ms(), PANEL_OPENED_AT.load(Ordering::Acquire), DISMISS_GRACE_MS)
                    && !point_in_rect(
                        info.pt.x, info.pt.y,
                        PANEL_L.load(Ordering::Acquire), PANEL_T.load(Ordering::Acquire),
                        PANEL_R.load(Ordering::Acquire), PANEL_B.load(Ordering::Acquire),
                    )
                {
                    let p_hwnd = PANEL_HWND.load(Ordering::Acquire);
                    let p_msg = PANEL_DISMISS_MSG.load(Ordering::Acquire);
                    if p_hwnd != 0 && p_msg != 0 {
                        unsafe {
                            let _ = PostMessageW(Some(HWND(p_hwnd as *mut c_void)), p_msg, WPARAM(0), LPARAM(0));
                        }
                    }
                }
                return unsafe { CallNextHookEx(None, code, wparam, lparam) };
            }

            let host_hwnd = HWND(TARGET_HWND.load(Ordering::Acquire) as *mut c_void);
            match msg {
                WM_RBUTTONDOWN if mode == MODE_RIGHT_HOLD => {
                    if SWALLOWED_DOWN.load(Ordering::Acquire) == BTN_NONE
                        && !should_bypass_on_down(info.pt, host_hwnd)
                    {
                        arm_button(BTN_RIGHT, info, true);
                        return LRESULT(1);
                    }
                }
                WM_MBUTTONDOWN if mode == MODE_MIDDLE_HOLD || mode == MODE_MIDDLE_CLICK => {
                    if SWALLOWED_DOWN.load(Ordering::Acquire) == BTN_NONE
                        && !should_bypass_on_down(info.pt, host_hwnd)
                    {
                        arm_button(BTN_MIDDLE, info, mode == MODE_MIDDLE_HOLD);
                        return LRESULT(1);
                    }
                }
                WM_MOUSEMOVE => {
                    if ARM_BUTTON.load(Ordering::Relaxed) != BTN_NONE {
                        let _ = armed_screen_point();
                        if moved_past_threshold(
                            DOWN_X.load(Ordering::Relaxed),
                            DOWN_Y.load(Ordering::Relaxed),
                            info.pt.x,
                            info.pt.y,
                        ) {
                            release_swallowed_into_real_down();
                        }
                    }
                }
                WM_LBUTTONDOWN | WM_XBUTTONDOWN
                    if ARM_BUTTON.load(Ordering::Relaxed) != BTN_NONE =>
                {
                    release_swallowed_into_real_down();
                }
                _ => {}
            }
        }
    }
    unsafe { CallNextHookEx(None, code, wparam, lparam) }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::super_panel::trigger_guard::is_protected_shell_class;

    #[test]
    fn movement_bounds_and_balanced_swallow_replay_transitions_work() {
        assert!(!moved_past_threshold(100, 200, 108, 208));
        assert!(moved_past_threshold(100, 200, 109, 200));
        assert!(point_in_rect(120, 140, 100, 100, 300, 300));
        assert!(!point_in_rect(300, 140, 100, 100, 300, 300));
        assert!(is_protected_shell_class("Shell_TrayWnd"));
        assert!(is_protected_shell_class("#32768"));
        assert!(!is_protected_shell_class("Chrome_WidgetWin_1"));
        assert_eq!(
            resolve_button_up(BTN_RIGHT, BTN_RIGHT, false, true, MODE_RIGHT_HOLD, true, 500),
            UpResolution::SwallowSilent
        );
        assert_eq!(
            resolve_button_up(BTN_RIGHT, BTN_RIGHT, true, false, MODE_RIGHT_HOLD, true, 120),
            UpResolution::ReplayClickAndSwallow
        );
        assert_eq!(
            resolve_button_up(BTN_MIDDLE, BTN_MIDDLE, true, false, MODE_MIDDLE_CLICK, true, 140),
            UpResolution::FireMiddleAndSwallow
        );
        assert_eq!(
            resolve_button_up(BTN_MIDDLE, BTN_MIDDLE, true, false, MODE_MIDDLE_CLICK, true, 600),
            UpResolution::ReplayClickAndSwallow
        );
        assert_eq!(
            resolve_button_up(BTN_RIGHT, BTN_NONE, false, false, MODE_RIGHT_HOLD, true, 100),
            UpResolution::PassThrough
        );
    }
}
