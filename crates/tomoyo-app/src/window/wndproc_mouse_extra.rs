//! Mouse leave/capture/release, double-click execution, and wheel scroll handlers.

use super::wndproc_mouse::{current_scrollbar_metrics, unpack_xy};
use super::AppShell;
use crate::renderer::{compute_sidebar_layout, FOOTER_HEIGHT_DIP, HEADER_HEIGHT_DIP};
use windows::Win32::Foundation::{LPARAM, LRESULT, POINT, WPARAM};
use windows::Win32::Graphics::Gdi::ScreenToClient;
use windows::Win32::UI::Input::KeyboardAndMouse::ReleaseCapture;
use windows::Win32::UI::WindowsAndMessaging::GetCursorPos;

pub(super) fn handle_mouse_leave(app: &mut AppShell) -> LRESULT {
    app.inter.mouse_tracked = false;
    app.inter.pressed_logo = false;
    let changed = app.inter.hovered.take().is_some()
        | app.inter.hovered_filter.take().is_some()
        | std::mem::replace(&mut app.inter.hovered_add_tag, false)
        | std::mem::replace(&mut app.inter.hovered_overflow, false)
        | std::mem::replace(&mut app.inter.hovered_logo, false)
        | (app.inter.dragging_scrollbar.is_none() && app.inter.scrollbar_hover.take().is_some());
    if changed { app.invalidate(); }
    LRESULT(0)
}

pub(super) fn handle_capture_changed(app: &mut AppShell) -> LRESULT {
    let mut dirty = false;
    if app.inter.dragging_scrollbar.take().is_some() { app.inter.scrollbar_hover = None; dirty = true; }
    if app.inter.dragging_divider { app.inter.dragging_divider = false; dirty = true; }
    if app.cancel_sidebar_tab_drag() { dirty = true; }
    if dirty { app.invalidate(); }
    LRESULT(0)
}

pub(super) fn handle_lbutton_up(app: &mut AppShell) -> LRESULT {
    app.inter.drag_origin = None;
    if app.finish_sidebar_tab_drag() { return LRESULT(0); }
    if app.inter.dragging_scrollbar.take().is_some() {
        unsafe { let _ = ReleaseCapture(); }
        let mut pt = POINT::default();
        unsafe { let _ = GetCursorPos(&mut pt); let _ = ScreenToClient(app.hwnd, &mut pt); }
        let scale = app.dpi_scale.max(1.0);
        app.inter.scrollbar_hover = current_scrollbar_metrics(app).and_then(|sb| sb.hit_test(pt.x as f32 / scale, pt.y as f32 / scale));
        app.invalidate();
        return LRESULT(0);
    }
    if app.inter.pressed_logo {
        app.inter.pressed_logo = false;
        let mut pt = POINT::default();
        unsafe { let _ = GetCursorPos(&mut pt); let _ = ScreenToClient(app.hwnd, &mut pt); }
        if app.hit_test_logo_icon(pt.x, pt.y) { app.open_settings_center(); return LRESULT(0); }
    }
    if app.inter.dragging_divider {
        app.inter.dragging_divider = false;
        unsafe { let _ = ReleaseCapture(); }
        app.persist_window_geometry();
    }
    LRESULT(0)
}

pub(super) fn handle_lbutton_dblclk(app: &mut AppShell, lparam: LPARAM) -> LRESULT {
    app.inter.drag_origin = None;
    app.inter.last_click = None;
    let (x, y) = unpack_xy(lparam);
    let scale = app.dpi_scale.max(1.0);
    if current_scrollbar_metrics(app)
        .and_then(|sb| sb.hit_test(x as f32 / scale, y as f32 / scale))
        .is_some()
    {
        return LRESULT(0);
    }
    if let Some(idx) = app.hit_test_row(x, y) {
        app.selected = idx;
        app.execute_selected(0);
    }
    LRESULT(0)
}

pub(super) fn handle_mouse_wheel(app: &mut AppShell, wparam: WPARAM) -> LRESULT {
    let delta = ((wparam.0 >> 16) & 0xFFFF) as i16;
    if delta == 0 {
        return LRESULT(0);
    }
    let mut pt = POINT::default();
    unsafe {
        let _ = GetCursorPos(&mut pt);
        let _ = ScreenToClient(app.hwnd, &mut pt);
    }
    if app.hit_test_sidebar(pt.x, pt.y).is_some() {
        let (_, h_dip) = app.current_client_dip();
        let tabs = app.visible_filter_tabs();
        let sl = compute_sidebar_layout(HEADER_HEIGHT_DIP as f32, h_dip - FOOTER_HEIGHT_DIP as f32, &tabs, app.inter.sidebar_scroll);
        let step = if delta < 0 { 28.0 } else { -28.0 };
        let next = (app.inter.sidebar_scroll + step).clamp(0.0, sl.max_scroll);
        if (next - app.inter.sidebar_scroll).abs() > 0.1 {
            app.inter.sidebar_scroll = next;
            app.invalidate();
        }
        return LRESULT(0);
    }
    if app.results.is_empty() {
        return LRESULT(0);
    }
    if let Some(sb) = current_scrollbar_metrics(app) {
        let step = 2usize;
        let next = if delta < 0 {
            (app.scroll_offset + step).min(sb.max_scroll)
        } else {
            app.scroll_offset.saturating_sub(step)
        };
        if next != app.scroll_offset {
            app.scroll_offset = next;
            let mut pt = POINT::default();
            unsafe {
                let _ = GetCursorPos(&mut pt);
                let _ = ScreenToClient(app.hwnd, &mut pt);
            }
            app.inter.hovered = app.hit_test_row(pt.x, pt.y);
            app.invalidate();
        }
    } else {
        if delta < 0 && app.selected + 1 < app.results.len() {
            app.selected += 1;
        } else if delta > 0 && app.selected > 0 {
            app.selected -= 1;
        }
        app.ensure_selected_visible();
        app.refresh_selected_preview();
        app.resize_to_fit_results();
        app.invalidate();
    }
    LRESULT(0)
}
