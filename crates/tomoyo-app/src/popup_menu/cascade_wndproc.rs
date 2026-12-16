//! Win32 message loop (`popup_wndproc`) and keyboard handler for cascading popup menus.

use super::cascade::{
    close_child_panel, close_session, invoke_command, is_deactivate_suppressed, open_child_submenu,
    MenuSession, SUBMENU_SWITCH_TIMER,
};
use super::paint::paint_panel;
use super::panel::{hit_test_item, step_selection, PanelState};
use super::PopupEntry;
use crate::renderer::FontPack;
use std::ffi::c_void;
use std::sync::atomic::Ordering;
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::{BeginPaint, EndPaint, InvalidateRect, PAINTSTRUCT};
use windows::Win32::UI::Controls::WM_MOUSELEAVE;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    TrackMouseEvent, TME_LEAVE, TRACKMOUSEEVENT, VK_DOWN, VK_ESCAPE, VK_LEFT, VK_RETURN, VK_RIGHT,
    VK_UP,
};
use windows::Win32::UI::WindowsAndMessaging::{
    DefWindowProcW, GetClientRect, GetForegroundWindow, GetWindowLongPtrW,
    GetWindowThreadProcessId, KillTimer, SetTimer, GWLP_USERDATA, WM_ACTIVATE, WM_ERASEBKGND,
    WM_KEYDOWN, WM_LBUTTONUP, WM_MOUSEMOVE, WM_PAINT, WM_RBUTTONUP, WM_TIMER,
};

fn is_menu_family_hwnd(sess: &MenuSession<'_>, other: HWND) -> bool {
    !other.is_invalid()
        && (other == sess.lvl1.hwnd || sess.lvl2.as_ref().is_some_and(|c| c.hwnd == other))
}

pub(super) unsafe extern "system" fn popup_wndproc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    let ptr = unsafe { GetWindowLongPtrW(hwnd, GWLP_USERDATA) } as *mut MenuSession<'_>;
    if ptr.is_null() {
        return unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) };
    }
    let sess = unsafe { &mut *ptr };
    let is_child = sess.lvl2.as_ref().is_some_and(|c| c.hwnd == hwnd);

    match msg {
        WM_ERASEBKGND => LRESULT(1),
        WM_ACTIVATE => {
            if (wparam.0 & 0xFFFF) == 0 && !is_deactivate_suppressed() {
                let other = HWND(lparam.0 as *mut c_void);
                if !is_menu_family_hwnd(sess, other) {
                    let target = if !other.is_invalid() { other } else { unsafe { GetForegroundWindow() } };
                    let mut pid = 0u32;
                    if !target.is_invalid() {
                        unsafe { GetWindowThreadProcessId(target, Some(&mut pid)); }
                    }
                    if pid != 0 && pid != std::process::id() {
                        sess.external_deactivate.store(true, Ordering::SeqCst);
                    }
                    close_session(sess);
                }
            }
            LRESULT(0)
        }
        WM_TIMER => {
            if wparam.0 == SUBMENU_SWITCH_TIMER && !is_child {
                unsafe { let _ = KillTimer(Some(hwnd), SUBMENU_SWITCH_TIMER); }
                if sess.lvl2.as_ref().is_some_and(|c| c.mouse_tracked) {
                    return LRESULT(0);
                }
                match sess.pending_sub_idx.take() {
                    Some(idx) => open_child_submenu(sess, idx),
                    None => {
                        close_child_panel(sess);
                        unsafe { let _ = InvalidateRect(Some(sess.lvl1.hwnd), None, false); }
                    }
                }
            }
            LRESULT(0)
        }
        WM_MOUSEMOVE => {
            let y_dip = (((lparam.0 >> 16) & 0xFFFF) as i16 as f32) / sess.scale;
            let panel = panel_mut(sess, is_child);
            if !panel.mouse_tracked {
                panel.mouse_tracked = true;
                let mut tme = TRACKMOUSEEVENT {
                    cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32,
                    dwFlags: TME_LEAVE,
                    hwndTrack: hwnd,
                    dwHoverTime: 0,
                };
                unsafe { let _ = TrackMouseEvent(&mut tme); }
            }
            let hit = hit_test_item(&panel.metrics, y_dip);
            if hit != panel.hovered {
                panel.hovered = hit;
                unsafe { let _ = InvalidateRect(Some(hwnd), None, false); }
            }
            if !is_child {
                let wants_sub = hit.filter(|&i| matches!(sess.lvl1.entries.get(i), Some(PopupEntry::Submenu { .. })));
                if wants_sub != sess.lvl1.active_sub_idx {
                    sess.pending_sub_idx = wants_sub;
                    let delay = if wants_sub.is_some() { 90 } else { 180 };
                    unsafe { let _ = SetTimer(Some(hwnd), SUBMENU_SWITCH_TIMER, delay, None); }
                } else {
                    unsafe { let _ = KillTimer(Some(hwnd), SUBMENU_SWITCH_TIMER); }
                }
            } else {
                unsafe { let _ = KillTimer(Some(sess.lvl1.hwnd), SUBMENU_SWITCH_TIMER); }
            }
            LRESULT(0)
        }
        WM_MOUSELEAVE => {
            let keep_sub_hover = !is_child && sess.lvl2.is_some();
            let active_sub = sess.lvl1.active_sub_idx;
            let panel = panel_mut(sess, is_child);
            panel.mouse_tracked = false;
            if keep_sub_hover && panel.hovered == active_sub {
                return LRESULT(0);
            }
            if panel.hovered.take().is_some() {
                unsafe { let _ = InvalidateRect(Some(hwnd), None, false); }
            }
            LRESULT(0)
        }
        WM_LBUTTONUP => {
            let y_dip = (((lparam.0 >> 16) & 0xFFFF) as i16 as f32) / sess.scale;
            let panel = panel_mut(sess, is_child);
            if let Some(idx) = hit_test_item(&panel.metrics, y_dip) {
                match panel.entries.get(idx).cloned() {
                    Some(PopupEntry::Submenu { .. }) if !is_child => open_child_submenu(sess, idx),
                    Some(PopupEntry::Item { id, .. }) => invoke_command(sess, id),
                    _ => {}
                }
            }
            LRESULT(0)
        }
        WM_RBUTTONUP => LRESULT(0),
        WM_KEYDOWN => {
            handle_menu_keydown(sess, wparam.0 as u16);
            LRESULT(0)
        }
        WM_PAINT => {
            let mut ps = PAINTSTRUCT::default();
            let hdc = unsafe { BeginPaint(hwnd, &mut ps) };
            let mut rc = RECT::default();
            let _ = unsafe { GetClientRect(hwnd, &mut rc) };
            let (w, h) = (rc.right - rc.left, rc.bottom - rc.top);
            let (pal, scale) = (sess.pal, sess.scale);
            let fonts_ptr = &sess.fonts as *const FontPack;
            let panel = panel_mut(sess, is_child);
            paint_panel(hdc, w, h, pal, scale, unsafe { &*fonts_ptr }, panel);
            let _ = unsafe { EndPaint(hwnd, &ps) };
            LRESULT(0)
        }
        _ => unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) },
    }
}

fn handle_menu_keydown(sess: &mut MenuSession<'_>, vk: u16) {
    if vk == VK_ESCAPE.0 {
        close_session(sess);
        return;
    }
    let child_active = sess.lvl2.as_ref().is_some_and(|c| c.hovered.is_some());
    if vk == VK_LEFT.0 && sess.lvl2.is_some() {
        close_child_panel(sess);
        unsafe { let _ = InvalidateRect(Some(sess.lvl1.hwnd), None, false); }
        return;
    }
    if vk == VK_RIGHT.0
        && let Some(idx) = sess.lvl1.hovered
        && matches!(sess.lvl1.entries.get(idx), Some(PopupEntry::Submenu { .. }))
    {
        open_child_submenu(sess, idx);
        if let Some(c) = sess.lvl2.as_mut() {
            step_selection(c, true);
            unsafe { let _ = InvalidateRect(Some(c.hwnd), None, false); }
        }
        return;
    }
    if vk == VK_RETURN.0 {
        let target = if child_active {
            sess.lvl2.as_ref().and_then(|c| c.hovered.and_then(|i| c.entries.get(i).cloned()))
        } else {
            sess.lvl1.hovered.and_then(|i| sess.lvl1.entries.get(i).cloned())
        };
        match target {
            Some(PopupEntry::Submenu { .. }) => if let Some(idx) = sess.lvl1.hovered { open_child_submenu(sess, idx); },
            Some(PopupEntry::Item { id, .. }) => invoke_command(sess, id),
            _ => {}
        }
        return;
    }
    if vk == VK_DOWN.0 || vk == VK_UP.0 {
        let panel = if child_active { sess.lvl2.as_mut().unwrap() } else { &mut sess.lvl1 };
        step_selection(panel, vk == VK_DOWN.0);
        unsafe { let _ = InvalidateRect(Some(panel.hwnd), None, false); }
    }
}

fn panel_mut<'a>(sess: &'a mut MenuSession<'_>, is_child: bool) -> &'a mut PanelState {
    if is_child
        && let Some(child) = sess.lvl2.as_mut()
    {
        child
    } else {
        &mut sess.lvl1
    }
}
