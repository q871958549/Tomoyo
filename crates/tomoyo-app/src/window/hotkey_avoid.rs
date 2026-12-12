//! Zero-polling fullscreen & remote-desktop hotkey avoidance guard.
//!
//! Uses `SetWinEventHook(EVENT_SYSTEM_FOREGROUND)` + WTS session notifications (0 timers)
//! to dynamically release/restore OS hotkeys when excluded apps own focus, plus per-fire guard.

use std::ffi::c_void;
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{OnceLock, RwLock};
use std::time::{SystemTime, UNIX_EPOCH};
use windows::core::PWSTR;
use windows::Win32::Foundation::{CloseHandle, HWND, LPARAM, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::{GetMonitorInfoW, MonitorFromWindow, MONITORINFO, MONITOR_DEFAULTTONEAREST};
use windows::Win32::System::RemoteDesktop::{
    WTSRegisterSessionNotification, WTSUnRegisterSessionNotification, NOTIFY_FOR_THIS_SESSION,
};
use windows::Win32::System::Threading::{
    OpenProcess, QueryFullProcessImageNameW, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION,
};
use windows::Win32::UI::Accessibility::{SetWinEventHook, UnhookWinEvent, HWINEVENTHOOK};
use windows::Win32::UI::Shell::{
    SHQueryUserNotificationState, QUERY_USER_NOTIFICATION_STATE, QUNS_PRESENTATION_MODE,
    QUNS_RUNNING_D3D_FULL_SCREEN,
};
use windows::Win32::UI::WindowsAndMessaging::{
    GetForegroundWindow, GetWindowLongW, GetWindowRect, GetWindowThreadProcessId, IsWindowVisible,
    PostMessageW, EVENT_SYSTEM_FOREGROUND, GWL_STYLE, WINEVENT_OUTOFCONTEXT,
    WINEVENT_SKIPOWNPROCESS, WS_CAPTION,
};

static SUSPEND_FULLSCREEN: AtomicBool = AtomicBool::new(true);
static EXCLUDED_APPS: OnceLock<RwLock<Vec<String>>> = OnceLock::new();
static LAST_YIELD_LOG_MS: AtomicU64 = AtomicU64::new(0);
static FG_NOTIFY_HWND: AtomicUsize = AtomicUsize::new(0);
static FG_EVENT_HOOK: AtomicUsize = AtomicUsize::new(0);

pub(super) fn norm_exe_token(raw: &str) -> String {
    let lower = raw.trim().replace('\\', "/").to_ascii_lowercase();
    let base = lower.rsplit('/').next().unwrap_or(&lower);
    base.strip_suffix(".exe").unwrap_or(base).to_string()
}

pub(super) fn is_small_rustdesk_cm_rect(w: i32, h: i32) -> bool {
    w < 540 || h < 340
}

#[inline]
fn is_fullscreen_quns_state(state: QUERY_USER_NOTIFICATION_STATE) -> bool {
    state == QUNS_RUNNING_D3D_FULL_SCREEN || state == QUNS_PRESENTATION_MODE
}

fn log_hotkey_yield(exe_lower: &str, reason: &str) {
    let now_ms = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as u64);
    let prev = LAST_YIELD_LOG_MS.load(Ordering::Relaxed);
    if now_ms.saturating_sub(prev) >= 3000
        && LAST_YIELD_LOG_MS
            .compare_exchange(prev, now_ms, Ordering::AcqRel, Ordering::Relaxed)
            .is_ok()
    {
        tracing::info!(exe = %exe_lower, reason = reason, "Yielded global hotkey to foreground window");
    }
}

fn excluded_store() -> &'static RwLock<Vec<String>> {
    EXCLUDED_APPS.get_or_init(|| {
        RwLock::new(tomoyo_core::default_hotkey_excluded_apps().iter().map(|s| norm_exe_token(s)).collect())
    })
}

/// Refreshes the in-memory avoidance settings on startup & config hot-reload.
pub(super) fn sync_hotkey_avoidance(suspend_fullscreen: bool, excluded_apps: &[String]) {
    SUSPEND_FULLSCREEN.store(suspend_fullscreen, Ordering::Relaxed);
    if let Ok(mut guard) = excluded_store().write() {
        *guard = excluded_apps.iter().map(|s| norm_exe_token(s)).filter(|s| !s.is_empty()).collect();
    }
}

unsafe extern "system" fn fg_win_event_proc(
    _hook: HWINEVENTHOOK, _event: u32, _hwnd: HWND, _id_object: i32,
    _id_child: i32, _id_event_thread: u32, _dwms_event_time: u32,
) {
    let raw = FG_NOTIFY_HWND.load(Ordering::Acquire);
    if raw != 0 {
        unsafe { let _ = PostMessageW(Some(HWND(raw as *mut c_void)), super::WM_APP_FG_CHANGED, WPARAM(0), LPARAM(0)); }
    }
}

pub(super) fn install_foreground_watch(hwnd: HWND) {
    uninstall_foreground_watch();
    FG_NOTIFY_HWND.store(hwnd.0 as usize, Ordering::Release);
    let hook = unsafe {
        SetWinEventHook(
            EVENT_SYSTEM_FOREGROUND, EVENT_SYSTEM_FOREGROUND, None, Some(fg_win_event_proc),
            0, 0, WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS,
        )
    };
    if !hook.is_invalid() { FG_EVENT_HOOK.store(hook.0 as usize, Ordering::Release); }
    else { tracing::warn!("SetWinEventHook(EVENT_SYSTEM_FOREGROUND) returned invalid hook"); }
}

pub(super) fn uninstall_foreground_watch() {
    FG_NOTIFY_HWND.store(0, Ordering::Release);
    let prev = FG_EVENT_HOOK.swap(0, Ordering::AcqRel);
    if prev != 0 { unsafe { let _ = UnhookWinEvent(HWINEVENTHOOK(prev as *mut c_void)); } }
}

pub(super) fn register_session_notify(hwnd: HWND) {
    unsafe {
        if WTSRegisterSessionNotification(hwnd, NOTIFY_FOR_THIS_SESSION).is_err() {
            tracing::debug!("WTSRegisterSessionNotification unavailable in current session");
        }
    }
}

pub(super) fn unregister_session_notify(hwnd: HWND) {
    unsafe { let _ = WTSUnRegisterSessionNotification(hwnd); }
}

/// Returns `true` when Tomoyo should yield a global hotkey to the current foreground window.
pub(crate) fn should_avoid_hotkey(self_hwnd: HWND) -> bool {
    unsafe {
        if !self_hwnd.is_invalid() && IsWindowVisible(self_hwnd).as_bool() {
            return false;
        }
        let fg = GetForegroundWindow();
        if fg.is_invalid() || fg == self_hwnd {
            return false;
        }
        let mut fg_pid = 0u32;
        GetWindowThreadProcessId(fg, Some(&mut fg_pid));
        if fg_pid == 0 || fg_pid == std::process::id() {
            return false;
        }

        let exe_lower = query_process_basename_lower(fg_pid).unwrap_or_default();
        let token = norm_exe_token(&exe_lower);
        if !token.is_empty()
            && let Ok(guard) = excluded_store().try_read()
                && guard.iter().any(|ex| ex == &token) {
                    if token == "rustdesk" {
                        let mut wr = RECT::default();
                        if GetWindowRect(fg, &mut wr).is_ok()
                            && is_small_rustdesk_cm_rect(wr.right - wr.left, wr.bottom - wr.top)
                        {
                            return false;
                        }
                    }
                    log_hotkey_yield(&exe_lower, "excluded_app");
                    return true;
                }

        if !SUSPEND_FULLSCREEN.load(Ordering::Relaxed) {
            return false;
        }
        // Desktop / shell host (`explorer.exe`) must never be treated as a fullscreen game.
        if exe_lower == "explorer.exe" || exe_lower == "shellexperiencehost.exe" {
            return false;
        }

        if let Ok(state) = SHQueryUserNotificationState()
            && is_fullscreen_quns_state(state) {
                log_hotkey_yield(&exe_lower, "fullscreen_quns");
                return true;
            }

        // Borderless fullscreen game / media player check: covers entire monitor AND has no caption bar
        let style = GetWindowLongW(fg, GWL_STYLE) as u32;
        if (style & WS_CAPTION.0) == 0 {
            let mut wr = RECT::default();
            if GetWindowRect(fg, &mut wr).is_ok() {
                let hmon = MonitorFromWindow(fg, MONITOR_DEFAULTTONEAREST);
                let mut mi = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
                if GetMonitorInfoW(hmon, &mut mi).as_bool() {
                    let mr = mi.rcMonitor;
                    if wr.left <= mr.left && wr.top <= mr.top && wr.right >= mr.right && wr.bottom >= mr.bottom {
                        log_hotkey_yield(&exe_lower, "borderless_fullscreen");
                        return true;
                    }
                }
            }
        }
    }
    false
}

pub(crate) fn query_process_basename_lower(pid: u32) -> Option<String> {
    unsafe {
        let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let mut buf = [0u16; 320];
        let mut len = buf.len() as u32;
        let ok = QueryFullProcessImageNameW(h, PROCESS_NAME_WIN32, PWSTR(buf.as_mut_ptr()), &mut len).is_ok();
        let _ = CloseHandle(h);
        if !ok || len == 0 {
            return None;
        }
        let full = String::from_utf16_lossy(&buf[..len as usize]);
        Path::new(&full)
            .file_name()
            .and_then(|s| s.to_str())
            .map(|s| s.to_ascii_lowercase())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::Win32::UI::Shell::{QUNS_ACCEPTS_NOTIFICATIONS, QUNS_BUSY};

    #[test]
    fn quns_busy_does_not_suppress_hotkeys() {
        assert!(is_fullscreen_quns_state(QUNS_RUNNING_D3D_FULL_SCREEN));
        assert!(is_fullscreen_quns_state(QUNS_PRESENTATION_MODE));
        assert!(!is_fullscreen_quns_state(QUNS_BUSY));
        assert!(!is_fullscreen_quns_state(QUNS_ACCEPTS_NOTIFICATIONS));
    }

    #[test]
    fn norm_exe_token_and_rustdesk_cm_rect_handle_controlled_side() {
        assert_eq!(norm_exe_token("RustDesk.exe"), "rustdesk");
        assert_eq!(norm_exe_token(r"C:\Program Files\RustDesk\RustDesk.exe"), "rustdesk");
        assert_eq!(norm_exe_token("rustdesk"), "rustdesk");
        assert!(is_small_rustdesk_cm_rect(160, 28));
        assert!(is_small_rustdesk_cm_rect(360, 450));
        assert!(!is_small_rustdesk_cm_rect(1280, 720));
    }
}
