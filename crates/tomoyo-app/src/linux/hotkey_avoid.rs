//! Zero-polling fullscreen & remote-desktop hotkey avoidance guard for Linux (KDE/Hyprland/Sway/X11).

use std::ffi::{c_char, c_int, CStr};
use std::process::Command;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{OnceLock, RwLock};
use std::time::{SystemTime, UNIX_EPOCH};

unsafe extern "C" {
    fn tomoyo_kwin_get_fg_info(
        out_fs: *mut c_int,
        app_out: *mut c_char,
        app_len: usize,
        title_out: *mut c_char,
        title_len: usize,
        out_w: *mut c_int,
        out_h: *mut c_int,
        out_zone: *mut c_int,
    ) -> c_int;
    fn tomoyo_linux_x11_fg_fullscreen() -> c_int;
    fn tomoyo_linux_active_app_name() -> *mut c_char;
    fn tomoyo_linux_free_ptr(p: *mut std::ffi::c_void);
}

static SUSPEND_FULLSCREEN: AtomicBool = AtomicBool::new(true);
static EXCLUDED_APPS: OnceLock<RwLock<Vec<String>>> = OnceLock::new();
static SP_EXCLUDED_APPS: OnceLock<RwLock<Vec<String>>> = OnceLock::new();
static LAST_YIELD_LOG_MS: AtomicU64 = AtomicU64::new(0);

fn norm_app_token(s: &str) -> String {
    let low = s.trim().to_ascii_lowercase();
    let base = low.rsplit('/').next().unwrap_or(&low);
    base.strip_suffix(".exe").unwrap_or(base).to_string()
}

fn normalize_list(apps: &[String]) -> Vec<String> {
    apps.iter().map(|s| norm_app_token(s)).filter(|s| !s.is_empty()).collect()
}

fn excluded_store() -> &'static RwLock<Vec<String>> {
    EXCLUDED_APPS.get_or_init(|| RwLock::new(normalize_list(&tomoyo_core::default_hotkey_excluded_apps())))
}

fn sp_excluded_store() -> &'static RwLock<Vec<String>> {
    SP_EXCLUDED_APPS.get_or_init(|| RwLock::new(Vec::new()))
}

pub(super) fn sync_hotkey_avoidance(
    suspend_fullscreen: bool,
    excluded_apps: &[String],
    sp_excluded_apps: &[String],
) {
    SUSPEND_FULLSCREEN.store(suspend_fullscreen, Ordering::Relaxed);
    if let Ok(mut g) = excluded_store().write() { *g = normalize_list(excluded_apps); }
    if let Ok(mut g) = sp_excluded_store().write() { *g = normalize_list(sp_excluded_apps); }
}

fn log_hotkey_yield(app: &str, reason: &str) {
    let now_ms = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_millis() as u64);
    let prev = LAST_YIELD_LOG_MS.load(Ordering::Relaxed);
    if now_ms.saturating_sub(prev) >= 3000
        && LAST_YIELD_LOG_MS.compare_exchange(prev, now_ms, Ordering::AcqRel, Ordering::Relaxed).is_ok()
    {
        tracing::info!(app = %app, reason, "Yielded Linux global hotkey to foreground window");
    }
}

pub(super) fn parse_hypr_active_window(json_raw: &str) -> Option<(bool, String)> {
    let v: serde_json::Value = serde_json::from_str(json_raw).ok()?;
    let fs = v.get("fullscreen").and_then(|x| x.as_u64().map(|n| n > 0).or_else(|| x.as_bool())).unwrap_or(false);
    let cls = v.get("class").or_else(|| v.get("initialClass")).and_then(|x| x.as_str()).unwrap_or("");
    Some((fs, norm_app_token(cls)))
}

fn sway_focused_state(v: &serde_json::Value) -> Option<(bool, String)> {
    if v.get("focused").and_then(|x| x.as_bool()) == Some(true) {
        let fs = v.get("fullscreen_mode").and_then(|x| x.as_u64()).unwrap_or(0) > 0;
        let app = v.get("app_id").and_then(|x| x.as_str())
            .or_else(|| v.pointer("/window_properties/class").and_then(|x| x.as_str()))
            .unwrap_or("");
        return Some((fs, norm_app_token(app)));
    }
    for key in ["nodes", "floating_nodes"] {
        if let Some(arr) = v.get(key).and_then(|x| x.as_array()) {
            for child in arr {
                if let Some(hit) = sway_focused_state(child) { return Some(hit); }
            }
        }
    }
    None
}

fn query_foreground_state() -> (bool, String, String, i32, i32) {
    let mut fs: c_int = 0;
    let mut w: c_int = 0;
    let mut h: c_int = 0;
    let mut zone: c_int = 0;
    let mut app_buf = [0 as c_char; 128];
    let mut title_buf = [0 as c_char; 160];
    if unsafe {
        tomoyo_kwin_get_fg_info(
            &mut fs,
            app_buf.as_mut_ptr(),
            app_buf.len(),
            title_buf.as_mut_ptr(),
            title_buf.len(),
            &mut w,
            &mut h,
            &mut zone,
        )
    } == 1
    {
        let app = unsafe { CStr::from_ptr(app_buf.as_ptr()) }.to_string_lossy();
        let title = unsafe { CStr::from_ptr(title_buf.as_ptr()) }.to_string_lossy().into_owned();
        return (fs != 0, norm_app_token(&app), title, w, h);
    }
    if std::env::var_os("HYPRLAND_INSTANCE_SIGNATURE").is_some_and(|v| !v.is_empty())
        && let Ok(out) = Command::new("hyprctl").args(["-j", "activewindow"]).output()
        && out.status.success()
        && let Some((fs, app)) = parse_hypr_active_window(&String::from_utf8_lossy(&out.stdout))
    {
        return (fs, app, String::new(), 0, 0);
    }
    if std::env::var_os("SWAYSOCK").is_some_and(|v| !v.is_empty())
        && let Ok(out) = Command::new("swaymsg").args(["-t", "get_tree"]).output()
        && out.status.success()
        && let Ok(v) = serde_json::from_slice::<serde_json::Value>(&out.stdout)
        && let Some((fs, app)) = sway_focused_state(&v)
    {
        return (fs, app, String::new(), 0, 0);
    }
    let x11_fs = unsafe { tomoyo_linux_x11_fg_fullscreen() != 0 };
    let ptr = unsafe { tomoyo_linux_active_app_name() };
    let app = if ptr.is_null() {
        String::new()
    } else {
        let s = unsafe { CStr::from_ptr(ptr) }.to_string_lossy().into_owned();
        unsafe { tomoyo_linux_free_ptr(ptr.cast()); }
        norm_app_token(&s)
    };
    (x11_fs, app, String::new(), 0, 0)
}

fn is_shell_app(app: &str) -> bool {
    matches!(app, "" | "plasmashell" | "kwin" | "kwin_wayland" | "kwin_x11" | "tomoyo" | "_tomoyo_rd_cm")
}

#[allow(clippy::too_many_arguments)]
pub(super) fn should_yield_for_window(
    is_fullscreen: bool,
    app: &str,
    title: &str,
    width: i32,
    height: i32,
    suspend_fullscreen: bool,
    excluded: &[String],
    sp_excluded: &[String],
    for_super_panel: bool,
) -> Option<&'static str> {
    if is_shell_app(app) && !is_fullscreen {
        return None;
    }
    if !app.is_empty()
        && (excluded.iter().any(|e| app == e || app.contains(e))
            || (for_super_panel && sp_excluded.iter().any(|e| app == e || app.contains(e))))
        && tomoyo_core::classify_excluded_window(app, title, width, height)
    {
        return Some("excluded_app");
    }
    (suspend_fullscreen && is_fullscreen && !is_shell_app(app)).then_some("fullscreen")
}

#[cfg(test)]
pub(super) fn should_yield_for_state(
    is_fullscreen: bool,
    app: &str,
    suspend_fullscreen: bool,
    excluded: &[String],
    sp_excluded: &[String],
    for_super_panel: bool,
) -> Option<&'static str> {
    should_yield_for_window(is_fullscreen, app, "", 0, 0, suspend_fullscreen, excluded, sp_excluded, for_super_panel)
}

pub(super) fn query_yield_target(for_super_panel: bool) -> Option<(String, &'static str)> {
    let (is_fs, app, title, w, h) = query_foreground_state();
    let suspend_fs = SUSPEND_FULLSCREEN.load(Ordering::Relaxed);
    let reason = excluded_store().try_read().ok().and_then(|ex| {
        let sp = sp_excluded_store().try_read().ok();
        let sp_slice = sp.as_deref().map(Vec::as_slice).unwrap_or(&[]);
        should_yield_for_window(is_fs, &app, &title, w, h, suspend_fs, &ex, sp_slice, for_super_panel)
    });
    if let Some(r) = reason {
        log_hotkey_yield(&app, r);
        return Some((app, r));
    }
    None
}

pub(super) fn should_avoid_hotkey(for_super_panel: bool) -> bool {
    query_yield_target(for_super_panel).is_some()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn yields_for_exe_stripped_excluded_apps_and_fullscreen_only() {
        let ex = normalize_list(&["RayLink.exe".into(), "rustdesk.exe".into(), "todesk".into(), "xfreerdp".into()]);
        let sp = normalize_list(&["blender".into()]);
        assert_eq!(should_yield_for_state(false, "rustdesk", true, &ex, &sp, false), Some("excluded_app"));
        assert_eq!(should_yield_for_state(false, "todesk", true, &ex, &sp, false), Some("excluded_app"));
        assert_eq!(should_yield_for_state(false, "xfreerdp", true, &ex, &sp, false), Some("excluded_app"));
        assert_eq!(should_yield_for_state(false, "_tomoyo_rd_cm", true, &ex, &sp, false), None);
        assert_eq!(should_yield_for_state(false, "blender", true, &ex, &sp, false), None);
        assert_eq!(should_yield_for_state(false, "blender", true, &ex, &sp, true), Some("excluded_app"));
        assert_eq!(should_yield_for_state(true, "mpv", true, &ex, &sp, false), Some("fullscreen"));
        assert_eq!(should_yield_for_state(true, "mpv", false, &ex, &sp, false), None);
        assert_eq!(should_yield_for_state(true, "plasmashell", true, &ex, &sp, false), None);
        assert_eq!(should_yield_for_window(false, "rustdesk", "RustDesk", 800, 600, true, &ex, &sp, false), None);
        assert_eq!(should_yield_for_window(false, "rustdesk", "WorkPC - RustDesk", 1920, 1080, true, &ex, &sp, false), Some("excluded_app"));
        assert_eq!(should_yield_for_window(false, "rustdesk", "WorkPC - RustDesk", 360, 450, true, &ex, &sp, false), None);
    }

    #[test]
    fn parses_hyprland_active_window_fullscreen_and_class() {
        let (fs, app) = parse_hypr_active_window(r#"{"class":"org.kde.konsole","fullscreen":2}"#).unwrap();
        assert!(fs && app == "org.kde.konsole");
    }
}
