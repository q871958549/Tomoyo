//! Win32 message procedure for the WebView2 container window.

use crate::inline_dock::clear_inline_hwnd_marker;
use crate::single_instance::{
    handle_activate_plugin_msg, handle_activate_settings_msg, navigate_settings_route,
    reactivate_webview_with_query, WM_APP_ACTIVATE_PLUGIN, WM_APP_ACTIVATE_SETTINGS,
};
use crate::win_host::{
    HostWindowState, TIMER_REACTIVATE_FLUSH, TIMER_REVEAL_FALLBACK, WM_APP_PICK_FOLDER,
    WM_APP_WEBVIEW_EVENT,
};
use crate::win_theme::{
    destroy_owned_icons, handle_frameless_erasebkgnd, handle_frameless_getminmaxinfo,
    handle_frameless_nccalcsize, handle_frameless_nchittest, handle_frameless_paint,
    reveal_host_window_and_notify, set_webview_bounds_for_window,
};
use std::time::{Duration, Instant};
use windows::core::{HSTRING, PCWSTR};
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::UI::WindowsAndMessaging::{
    DefWindowProcW, DestroyWindow, GetWindowLongPtrW, KillTimer, PostQuitMessage, SetTimer,
    GWLP_USERDATA, WM_ACTIVATE, WM_CLOSE, WM_DESTROY, WM_ERASEBKGND, WM_GETMINMAXINFO,
    WM_NCCALCSIZE, WM_NCHITTEST, WM_PAINT, WM_SIZE, WM_TIMER,
};

pub(crate) unsafe extern "system" fn wndproc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    let ptr = unsafe { GetWindowLongPtrW(hwnd, GWLP_USERDATA) } as *mut HostWindowState;
    match msg {
        WM_NCCALCSIZE if !ptr.is_null() && unsafe { (*ptr).settings_mode } => {
            unsafe { handle_frameless_nccalcsize(hwnd, wparam, lparam) }
        }
        WM_NCHITTEST if !ptr.is_null() && unsafe { (*ptr).settings_mode } => {
            unsafe { handle_frameless_nchittest(hwnd, lparam) }
        }
        WM_ERASEBKGND if !ptr.is_null() && unsafe { (*ptr).settings_mode } => {
            unsafe { handle_frameless_erasebkgnd(hwnd, wparam, &(*ptr).theme) }
        }
        WM_PAINT if !ptr.is_null() && unsafe { (*ptr).settings_mode } => {
            unsafe { handle_frameless_paint(hwnd, &(*ptr).theme) }
        }
        WM_GETMINMAXINFO if !ptr.is_null() && unsafe { (*ptr).settings_mode } => {
            unsafe { handle_frameless_getminmaxinfo(lparam) }
        }
        WM_SIZE => {
            if !ptr.is_null() {
                let st = unsafe { &*ptr };
                if let Some(ctrl) = &st.controller {
                    set_webview_bounds_for_window(hwnd, ctrl, st.settings_mode);
                }
            }
            LRESULT(0)
        }
        WM_APP_WEBVIEW_EVENT => {
            if !ptr.is_null() {
                let st = unsafe { &mut *ptr };
                while let Ok(json) = st.event_rx.try_recv() {
                    if let Some(wv) = &st.webview {
                        let jw = HSTRING::from(&json);
                        let _ = unsafe { wv.PostWebMessageAsJson(PCWSTR(jw.as_ptr())) };
                    }
                }
            }
            LRESULT(0)
        }
        WM_APP_PICK_FOLDER => {
            if !ptr.is_null() {
                let st = unsafe { &mut *ptr };
                if !st.picking_folder {
                    st.picking_folder = true;
                    let reply = if wparam.0 == 5 {
                        if let Some(zp) = crate::folder_picker::pick_plugin_package_zip(hwnd) {
                            crate::win_workers::spawn_install_plugin_worker(String::new(), zp, String::new(), st.notify_hwnd, st.event_tx.clone(), hwnd.0 as usize, WM_APP_WEBVIEW_EVENT);
                        }
                        String::new()
                    } else if wparam.0 == 4 {
                        if let Some((pid, key, is_file)) = st.pending_plugin_path.take() {
                            crate::folder_picker::pick_plugin_path(hwnd, &pid, &key, is_file)
                        } else {
                            serde_json::json!({ "event": "plugin_path_picked", "ok": false, "cancelled": true }).to_string()
                        }
                    } else if wparam.0 == 3 {
                        let (r, changed) = crate::folder_picker::pick_sync_folder(hwnd);
                        if changed && let Some(t) = st.notify_hwnd { crate::bridge_os::notify_parent_mode(t, 1); }
                        r
                    } else {
                        crate::folder_picker::pick_scan_folder(hwnd)
                    };
                    st.picking_folder = false;
                    if !reply.is_empty() && let Some(wv) = &st.webview {
                        let rw = HSTRING::from(&reply);
                        let _ = unsafe { wv.PostWebMessageAsJson(PCWSTR(rw.as_ptr())) };
                    }
                }
            }
            LRESULT(0)
        }
        WM_APP_ACTIVATE_SETTINGS if !ptr.is_null() => {
            let st = unsafe { &mut *ptr };
            unsafe { handle_activate_settings_msg(hwnd, st.webview.as_ref(), st.window_revealed, &mut st.pending_settings_route); }
            LRESULT(0)
        }
        WM_APP_ACTIVATE_PLUGIN if !ptr.is_null() => {
            let st = unsafe { &mut *ptr };
            unsafe {
                handle_activate_plugin_msg(hwnd, st.webview.as_ref(), &st.plugin_id, st.is_topmost, &mut st.pending_reactivate_query);
                if st.webview.is_none() && st.pending_reactivate_query.is_some() {
                    let _ = SetTimer(Some(hwnd), TIMER_REACTIVATE_FLUSH, 140, None);
                }
            }
            LRESULT(0)
        }
        WM_ACTIVATE => {
            if !ptr.is_null() && (wparam.0 & 0xFFFF) != 0 {
                let st = unsafe { &mut *ptr };
                if st.settings_mode
                    && !st.hk_capture.is_active()
                    && st.webview.is_some()
                    && st.last_activate_probe.elapsed() >= Duration::from_millis(1200)
                {
                    st.last_activate_probe = Instant::now();
                    if tomoyo_core::load_hotkey_health().has_unresolved_conflicts()
                        && let Some(p) = st.notify_hwnd
                    {
                        crate::bridge_os::notify_parent_mode(p, 4);
                    }
                    crate::win_workers::spawn_hotkey_health_worker(
                        st.event_tx.clone(),
                        hwnd.0 as usize,
                        WM_APP_WEBVIEW_EVENT,
                    );
                }
            }
            unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
        }
        WM_TIMER => {
            if wparam.0 == TIMER_REVEAL_FALLBACK && !ptr.is_null() {
                let st = unsafe { &mut *ptr };
                if !st.window_revealed {
                    st.window_revealed = true;
                    unsafe { reveal_host_window_and_notify(hwnd, TIMER_REVEAL_FALLBACK, st.notify_hwnd); }
                    if st.settings_mode && let Some(route) = st.pending_settings_route.take() && let Some(wv) = st.webview.as_ref() {
                        unsafe { navigate_settings_route(wv, &route); }
                    }
                }
            } else if wparam.0 == TIMER_REACTIVATE_FLUSH && !ptr.is_null() {
                let st = unsafe { &mut *ptr };
                if let Some(wv) = &st.webview {
                    let _ = unsafe { KillTimer(Some(hwnd), TIMER_REACTIVATE_FLUSH) };
                    if let Some(q) = st.pending_reactivate_query.take() {
                        unsafe { reactivate_webview_with_query(wv, &q); }
                    }
                }
            }
            LRESULT(0)
        }
        WM_CLOSE => {
            if !ptr.is_null() {
                let st = unsafe { &mut *ptr };
                if !st.settings_mode && let Some(wv) = &st.webview {
                    let jw = HSTRING::from("window.tomoyo && window.tomoyo.__firePluginOut && window.tomoyo.__firePluginOut();");
                    let _ = unsafe { wv.ExecuteScript(PCWSTR(jw.as_ptr()), None) };
                }
                st.hk_capture.stop();
                st.webview = None;
                if let Some(ctrl) = st.controller.take() {
                    let _ = unsafe { ctrl.Close() };
                }
            }
            crate::plugin_rpc::shutdown_rpc_host();
            let _ = unsafe { DestroyWindow(hwnd) };
            LRESULT(0)
        }
        WM_DESTROY => {
            unsafe {
                clear_inline_hwnd_marker(hwnd);
                if !ptr.is_null() {
                    let st = &*ptr;
                    destroy_owned_icons(st.icons.0, st.icons.1, st.icons.2);
                }
                PostQuitMessage(0);
            }
            LRESULT(0)
        }
        _ => unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) },
    }
}
