//! Win32 message dispatch for Pin windows: drag-first movement (zero focus-steal, native
//! SetWindowPos), 60fps throttled resize/select, double-click/Shift/T OCR selection,
//! floating Copy|Translate pill, and event-time wheel anchoring.

#![cfg(windows)]

use crate::export::handoff_to_ocr_or_translate;
use crate::pin_clipboard::{clamp_pin_origin, virtual_desktop_rect};
use crate::pin_render::PIN_SHADOW_PAD;
use crate::pin_view::{self, ResizeEdge};
use crate::pin_window::{
    set_transparent_ex_style, work_rect_for, DragMode, DragState, PinState, TIMER_FRAME_FLUSH,
    TIMER_GHOST_PEEK, TIMER_PIN_UI,
};
use crate::screen::ScreenRect;
use std::time::Instant;
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::{ScreenToClient, ValidateRect};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, ReleaseCapture, SetCapture, SetFocus, VK_CONTROL, VK_ESCAPE, VK_MENU,
    VK_SHIFT, VK_SPACE,
};
use windows::Win32::UI::WindowsAndMessaging::{
    DefWindowProcW, GetCursorPos, GetWindowLongPtrW, KillTimer, LoadCursorW,
    PostQuitMessage, SetCursor, SetForegroundWindow, ShowWindow, GWLP_USERDATA, HTCLIENT,
    IDC_CROSS, IDC_HAND, IDC_IBEAM, IDC_SIZEALL, IDC_SIZENESW, IDC_SIZENS,
    IDC_SIZENWSE, IDC_SIZEWE, MA_NOACTIVATE, SW_HIDE, SW_SHOWNOACTIVATE, WM_CAPTURECHANGED,
    WM_CHAR, WM_CLOSE, WM_DESTROY, WM_ERASEBKGND, WM_IME_COMPOSITION, WM_IME_SETCONTEXT,
    WM_IME_STARTCOMPOSITION, WM_KEYDOWN, WM_KEYUP, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MBUTTONDOWN,
    WM_MBUTTONUP, WM_MOUSEACTIVATE, WM_MOUSEMOVE, WM_MOUSEWHEEL, WM_NCMBUTTONUP,
    WM_NCRBUTTONUP, WM_PAINT, WM_RBUTTONDOWN, WM_RBUTTONUP, WM_SETCURSOR, WM_SYSKEYDOWN,
    WM_SYSKEYUP, WM_TIMER,
};

const WM_DPICHANGED_MSG: u32 = 0x02E0;
const EDGE_GRIP: i32 = 5;

fn key_down(vk: u16) -> bool { unsafe { (GetAsyncKeyState(vk as i32) as u16 & 0x8000) != 0 } }
fn screen_pt(lparam: LPARAM) -> POINT { POINT { x: (lparam.0 & 0xFFFF) as i16 as i32, y: ((lparam.0 >> 16) & 0xFFFF) as i16 as i32 } }
fn content_pt(lparam: LPARAM) -> POINT {
    let raw = screen_pt(lparam);
    POINT { x: raw.x - PIN_SHADOW_PAD, y: raw.y - PIN_SHADOW_PAD }
}

fn live_client_pt(hwnd: HWND) -> POINT {
    let mut pt = POINT::default();
    unsafe { let _ = GetCursorPos(&mut pt); let _ = ScreenToClient(hwnd, &mut pt); }
    POINT { x: pt.x - PIN_SHADOW_PAD, y: pt.y - PIN_SHADOW_PAD }
}

fn focus_pin(hwnd: HWND) {
    unsafe { let _ = SetForegroundWindow(hwnd); let _ = SetFocus(Some(hwnd)); }
}

fn select_mode_ready(st: &PinState, shift: bool) -> bool {
    !st.ocr.boxes.is_empty() && st.mini_thumb.is_none() && (st.ocr.active || shift || st.ocr.has_selection())
}

fn cursor_for_edge(edge: ResizeEdge) -> windows::core::PCWSTR {
    match edge {
        ResizeEdge::Left | ResizeEdge::Right => IDC_SIZEWE,
        ResizeEdge::Top | ResizeEdge::Bottom => IDC_SIZENS,
        ResizeEdge::TopLeft | ResizeEdge::BottomRight => IDC_SIZENWSE,
        _ => IDC_SIZENESW,
    }
}

fn refresh_cursor(hwnd: HWND, st: &PinState) {
    let id = match st.drag.mode {
        DragMode::MoveWindow | DragMode::PendingClose => IDC_SIZEALL,
        DragMode::PanView => IDC_HAND,
        DragMode::ResizeEdge(edge) => cursor_for_edge(edge),
        DragMode::CropSelect => IDC_CROSS,
        DragMode::OcrSelect => IDC_IBEAM,
        DragMode::None => {
            let cp = live_client_pt(hwnd);
            let (cw, ch) = (st.win_w.max(1), st.win_h.max(1));
            let pill_hit = st.ocr.action_pill_rects(cw, ch, st.scale, st.view_x, st.view_y)
                .is_some_and(|(bg, _, _)| bg.contains(cp.x, cp.y));
            let edge = if st.mini_thumb.is_none() { pin_view::hit_resize_edge(cp.x, cp.y, cw, ch, EDGE_GRIP) } else { ResizeEdge::None };
            let (ix, iy) = pin_view::screen_to_image_f32(cp.x, cp.y, st.scale, st.view_x, st.view_y);
            let shift = key_down(VK_SHIFT.0);
            let explicit_select = !st.ocr.boxes.is_empty() && st.mini_thumb.is_none() && (st.ocr.active || shift);
            if pill_hit { IDC_HAND }
            else if edge != ResizeEdge::None { cursor_for_edge(edge) }
            else if key_down(VK_MENU.0) && st.mini_thumb.is_none() { IDC_CROSS }
            else if key_down(VK_SPACE.0) && st.mini_thumb.is_none() { IDC_HAND }
            else if select_mode_ready(st, shift) && st.ocr.hit_box_at(ix, iy).is_some() {
                if key_down(VK_CONTROL.0) && st.ocr.hit_link_at(ix, iy).is_some() { IDC_HAND } else { IDC_IBEAM }
            } else if explicit_select { IDC_CROSS }
            else { IDC_SIZEALL }
        }
    };
    if let Ok(h) = unsafe { LoadCursorW(None, id) } { unsafe { SetCursor(Some(h)); } }
}

fn sync_hover(hwnd: HWND, st: &mut PinState, cp: POINT, shift: bool) {
    let mut dirty = false;
    if st.mini_thumb.is_none() {
        let ph = st.ocr.action_pill_rects(st.win_w, st.win_h, st.scale, st.view_x, st.view_y)
            .and_then(|(_, cp_r, tr_r)| if cp_r.contains(cp.x, cp.y) { Some(0) } else if tr_r.contains(cp.x, cp.y) { Some(1) } else { None });
        if ph != st.pill_hovered { st.pill_hovered = ph; dirty = true; }
        let h = if select_mode_ready(st, shift) {
            let (ix, iy) = pin_view::screen_to_image_f32(cp.x, cp.y, st.scale, st.view_x, st.view_y);
            st.ocr.hit_box_at(ix, iy)
        } else { None };
        if h != st.ocr_hovered { st.ocr_hovered = h; dirty = true; }
    }
    if dirty || (st.scale >= 4.0 && st.mini_thumb.is_none()) { st.request_present(hwnd, false); }
}

pub(crate) unsafe extern "system" fn pin_wndproc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    let ptr = unsafe { GetWindowLongPtrW(hwnd, GWLP_USERDATA) } as *mut PinState;
    if ptr.is_null() { return unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }; }
    let st = unsafe { &mut *ptr };
    if st.toggle_msg != 0 && msg == st.toggle_msg {
        st.hidden_by_boss = !st.hidden_by_boss;
        unsafe { let _ = ShowWindow(hwnd, if st.hidden_by_boss { SW_HIDE } else { SW_SHOWNOACTIVATE }); }
        return LRESULT(0);
    }
    match msg {
        WM_ERASEBKGND => LRESULT(1),
        WM_PAINT => { unsafe { let _ = ValidateRect(Some(hwnd), None); } LRESULT(0) }
        WM_MOUSEACTIVATE => LRESULT(MA_NOACTIVATE as isize),
        WM_TIMER if wparam.0 == TIMER_GHOST_PEEK => {
            if st.click_through {
                let alt = key_down(VK_MENU.0);
                if alt != st.ghost_alt_paused { st.ghost_alt_paused = alt; set_transparent_ex_style(hwnd, !alt); }
            }
            LRESULT(0)
        }
        WM_TIMER if wparam.0 == TIMER_PIN_UI => { st.poll_async_and_toast(hwnd); LRESULT(0) }
        WM_TIMER if wparam.0 == TIMER_FRAME_FLUSH => { st.flush_pending_present(hwnd); LRESULT(0) }
        WM_DPICHANGED_MSG => {
            if st.mini_thumb.is_none() && lparam.0 != 0 {
                let sug = unsafe { *(lparam.0 as *const RECT) };
                let nw = ((sug.right - sug.left) - PIN_SHADOW_PAD * 2).max(48);
                let nh = ((sug.bottom - sug.top) - PIN_SHADOW_PAD * 2).max(48);
                let ratio = nw as f32 / st.win_w.max(1) as f32;
                st.scale = (st.scale * ratio).clamp(0.05, 8.0);
                (st.win_x, st.win_y, st.win_w, st.win_h) = (sug.left + PIN_SHADOW_PAD, sug.top + PIN_SHADOW_PAD, nw, nh);
                if st.drag.mode == DragMode::MoveWindow {
                    st.drag.start_win = RECT { left: st.win_x, top: st.win_y, right: st.win_x + nw, bottom: st.win_y + nh };
                    let mut cur = POINT::default();
                    unsafe { let _ = GetCursorPos(&mut cur); }
                    st.drag.start_cursor = cur;
                }
                st.present_layered(hwnd, false);
            }
            LRESULT(0)
        }
        WM_SETCURSOR if (lparam.0 & 0xFFFF) as u16 == HTCLIENT as u16 => { refresh_cursor(hwnd, st); LRESULT(1) }
        WM_RBUTTONDOWN => { focus_pin(hwnd); LRESULT(0) }
        WM_LBUTTONDOWN | WM_MBUTTONDOWN => {
            let (mut pt, cp) = (POINT::default(), content_pt(lparam));
            unsafe { let _ = GetCursorPos(&mut pt); SetCapture(hwnd); }
            let (cw, ch) = (st.win_w.max(1), st.win_h.max(1));
            let rc = RECT { left: st.win_x, top: st.win_y, right: st.win_x + cw, bottom: st.win_y + ch };
            if msg == WM_LBUTTONDOWN && st.mini_thumb.is_none()
                && let Some((bg, cp_r, tr_r)) = st.ocr.action_pill_rects(cw, ch, st.scale, st.view_x, st.view_y)
            {
                if cp_r.contains(cp.x, cp.y) {
                    focus_pin(hwnd);
                    unsafe { let _ = ReleaseCapture(); }
                    st.copy_primary(hwnd);
                    if !st.ocr.active { st.ocr.clear_selection(); st.present_layered(hwnd, false); }
                    return LRESULT(0);
                }
                if tr_r.contains(cp.x, cp.y) {
                    focus_pin(hwnd);
                    unsafe { let _ = ReleaseCapture(); }
                    st.start_async_translate(hwnd);
                    return LRESULT(0);
                }
                if bg.contains(cp.x, cp.y) {
                    unsafe { let _ = ReleaseCapture(); }
                    return LRESULT(0);
                }
            }
            let (shift, ctrl, alt) = (key_down(VK_SHIFT.0), key_down(VK_CONTROL.0), key_down(VK_MENU.0));
            let edge = if st.mini_thumb.is_none() { pin_view::hit_resize_edge(cp.x, cp.y, cw, ch, EDGE_GRIP) } else { ResizeEdge::None };
            let (ix, iy) = pin_view::screen_to_image_f32(cp.x, cp.y, st.scale, st.view_x, st.view_y);
            let hit_ocr = if !st.ocr.boxes.is_empty() && st.mini_thumb.is_none() { st.ocr.hit_box_at(ix, iy) } else { None };
            let mode = if msg == WM_MBUTTONDOWN { DragMode::PanView }
            else if edge != ResizeEdge::None { DragMode::ResizeEdge(edge) }
            else if alt && st.mini_thumb.is_none() {
                focus_pin(hwnd);
                st.crop_rect = Some(ScreenRect { x: cp.x, y: cp.y, w: 1, h: 1 });
                DragMode::CropSelect
            } else if key_down(VK_SPACE.0) && st.mini_thumb.is_none() { DragMode::PanView }
            else if ctrl && let Some(url) = st.ocr.hit_link_at(ix, iy).map(str::to_string) && !st.ocr.boxes.is_empty() {
                focus_pin(hwnd);
                st.open_link_or_copy(hwnd, &url);
                unsafe { let _ = ReleaseCapture(); }
                return LRESULT(0);
            } else {
                let explicit_select = !st.ocr.boxes.is_empty() && st.mini_thumb.is_none() && (st.ocr.active || shift);
                let word_select_ctx = explicit_select || (!st.ocr.boxes.is_empty() && st.mini_thumb.is_none() && st.ocr.has_selection());
                let now = Instant::now();
                let near = (cp.x - st.last_click_pt.x).abs() <= 4 && (cp.y - st.last_click_pt.y).abs() <= 4;
                let streak = if near && st.last_click_at.is_some_and(|t| now.duration_since(t).as_millis() <= 380) {
                    (st.click_streak % 3) + 1
                } else { 1 };
                st.click_streak = streak;
                (st.last_click_at, st.last_click_pt) = (Some(now), cp);
                if streak == 2 && st.mini_thumb.is_some() {
                    st.click_streak = 0; st.last_click_at = None;
                    unsafe { let _ = ReleaseCapture(); }
                    st.toggle_mini_thumb(hwnd);
                    return LRESULT(0);
                } else if streak == 2 && word_select_ctx && hit_ocr.is_some() {
                    focus_pin(hwnd); st.ocr.select_word_at(ix, iy); st.present_layered(hwnd, false); DragMode::OcrSelect
                } else if streak == 3 && word_select_ctx && hit_ocr.is_some() {
                    focus_pin(hwnd); st.ocr.select_line_at(ix, iy); st.present_layered(hwnd, false); DragMode::OcrSelect
                } else if streak == 2 && !st.ocr.active {
                    st.click_streak = 0; st.last_click_at = None;
                    DragMode::PendingClose
                } else if streak == 2 && st.ocr.active {
                    if st.ocr.has_selection() { st.ocr.clear_selection(); st.present_layered(hwnd, false); }
                    DragMode::MoveWindow
                } else if explicit_select || (hit_ocr.is_some() && st.ocr.has_selection()) {
                    focus_pin(hwnd); st.ocr.begin_drag(ix, iy); st.present_layered(hwnd, false); DragMode::OcrSelect
                } else { DragMode::MoveWindow }
            };
            st.drag = DragState { mode, moved: false, start_cursor: pt, start_client: cp, start_win: rc, start_view: (st.view_x, st.view_y) };
            refresh_cursor(hwnd, st);
            LRESULT(0)
        }
        WM_MOUSEMOVE => {
            let cp = content_pt(lparam);
            st.hover_pt = Some((cp.x, cp.y));
            if st.drag.mode == DragMode::None {
                sync_hover(hwnd, st, cp, key_down(VK_SHIFT.0));
                return LRESULT(0);
            }
            let mut pt = POINT::default();
            unsafe { let _ = GetCursorPos(&mut pt); }
            let (dx, dy) = (pt.x - st.drag.start_cursor.x, pt.y - st.drag.start_cursor.y);
            if dx.abs() >= 3 || dy.abs() >= 3 { st.drag.moved = true; }
            match st.drag.mode {
                DragMode::MoveWindow if dx != 0 || dy != 0 => {
                    let (w, h) = ((st.drag.start_win.right - st.drag.start_win.left).max(1), (st.drag.start_win.bottom - st.drag.start_win.top).max(1));
                    let (nx, ny) = clamp_pin_origin(st.drag.start_win.left + dx, st.drag.start_win.top + dy, w, h, virtual_desktop_rect());
                    if (nx, ny) != (st.win_x, st.win_y) { (st.win_x, st.win_y) = (nx, ny); st.move_layered_only(hwnd); }
                }
                DragMode::PanView if dx != 0 || dy != 0 => {
                    let inv = 1.0 / st.scale.max(0.05);
                    let (nx, ny) = pin_view::clamp_view_f32(st.img_w, st.img_h, st.scale, st.win_w, st.win_h, st.drag.start_view.0 - dx as f32 * inv, st.drag.start_view.1 - dy as f32 * inv);
                    if (nx - st.view_x).abs() > 0.25 || (ny - st.view_y).abs() > 0.25 { (st.view_x, st.view_y) = (nx, ny); st.schedule_hq_refine(hwnd); st.request_present(hwnd, true); }
                }
                DragMode::ResizeEdge(edge) => {
                    let work_rc = work_rect_for(st.drag.start_cursor);
                    let work = ScreenRect { x: work_rc.left, y: work_rc.top, w: work_rc.right - work_rc.left, h: work_rc.bottom - work_rc.top };
                    let sr = ScreenRect { x: st.drag.start_win.left, y: st.drag.start_win.top, w: st.drag.start_win.right - st.drag.start_win.left, h: st.drag.start_win.bottom - st.drag.start_win.top };
                    let (nr, ns) = pin_view::compute_edge_resize(edge, sr, dx, dy, st.img_w, st.img_h, work);
                    if nr.w != st.win_w || nr.h != st.win_h || nr.x != st.win_x || nr.y != st.win_y {
                        (st.win_x, st.win_y, st.win_w, st.win_h, st.scale) = (nr.x, nr.y, nr.w, nr.h, ns);
                        let (vx, vy) = pin_view::clamp_view_f32(st.img_w, st.img_h, ns, nr.w, nr.h, st.view_x, st.view_y);
                        (st.view_x, st.view_y) = (vx, vy);
                        st.schedule_hq_refine(hwnd);
                        st.show_toast_throttled(hwnd, format!("{}%", (ns * 100.0).round() as i32));
                    }
                }
                DragMode::CropSelect => {
                    st.crop_rect = Some(ScreenRect { x: st.drag.start_client.x.min(cp.x), y: st.drag.start_client.y.min(cp.y), w: (cp.x - st.drag.start_client.x).abs().max(1), h: (cp.y - st.drag.start_client.y).abs().max(1) });
                    st.request_present(hwnd, false);
                }
                DragMode::OcrSelect if st.click_streak <= 1 => {
                    let (ix, iy) = pin_view::screen_to_image_f32(cp.x, cp.y, st.scale, st.view_x, st.view_y);
                    st.ocr.update_drag(ix, iy);
                    st.request_present(hwnd, false);
                }
                _ => {}
            }
            LRESULT(0)
        }
        WM_CAPTURECHANGED => {
            st.drag.mode = DragMode::None;
            if st.crop_rect.take().is_some() { st.request_present(hwnd, false); }
            st.ocr.end_drag();
            LRESULT(0)
        }
        WM_LBUTTONUP | WM_MBUTTONUP | WM_NCMBUTTONUP => {
            let (mode, moved) = (st.drag.mode, st.drag.moved);
            st.drag.mode = DragMode::None;
            unsafe { let _ = ReleaseCapture(); }
            if mode == DragMode::PendingClose { st.close_pin(hwnd); return LRESULT(0); }
            if matches!(msg, WM_MBUTTONUP | WM_NCMBUTTONUP) && !moved { st.close_pin(hwnd); return LRESULT(0); }
            if moved { st.click_streak = 0; st.last_click_at = None; }
            if mode == DragMode::MoveWindow && !moved {
                focus_pin(hwnd);
                if st.ocr.has_selection() { st.ocr.clear_selection(); st.present_layered(hwnd, false); }
            } else if mode == DragMode::CropSelect && let Some(crop) = st.crop_rect.take() {
                if crop.w >= 6 && crop.h >= 6 { st.copy_crop_rect(hwnd, crop); }
                st.present_layered(hwnd, false);
            } else if mode == DragMode::OcrSelect {
                st.ocr.end_drag();
                st.present_layered(hwnd, false);
            }
            refresh_cursor(hwnd, st);
            LRESULT(0)
        }
        WM_MOUSEWHEEL => {
            let ev_pt = screen_pt(lparam);
            st.on_wheel(hwnd, ((wparam.0 >> 16) & 0xFFFF) as i16, ev_pt);
            LRESULT(0)
        }
        WM_RBUTTONUP | WM_NCRBUTTONUP => { st.show_context_menu(hwnd); LRESULT(0) }
        WM_IME_SETCONTEXT | WM_IME_STARTCOMPOSITION | WM_IME_COMPOSITION | WM_CHAR => LRESULT(0),
        WM_KEYUP | WM_SYSKEYUP => {
            let vk = wparam.0 as u16;
            if matches!(vk, v if v == VK_SHIFT.0 || v == VK_MENU.0 || v == VK_SPACE.0) {
                refresh_cursor(hwnd, st);
                if vk == VK_SHIFT.0 { sync_hover(hwnd, st, live_client_pt(hwnd), false); }
            }
            LRESULT(0)
        }
        WM_SYSKEYDOWN => {
            if crate::overlay_ime::resolve_physical_vk(hwnd, wparam.0 as u16, lparam) == b'X' as u16 {
                st.set_click_through(hwnd, !st.click_through);
                LRESULT(0)
            } else { unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) } }
        }
        WM_KEYDOWN => {
            let vk = crate::overlay_ime::resolve_physical_vk(hwnd, wparam.0 as u16, lparam);
            let (ctrl, shift) = (key_down(VK_CONTROL.0), key_down(VK_SHIFT.0));
            if vk == VK_SHIFT.0 || vk == VK_SPACE.0 {
                refresh_cursor(hwnd, st);
                if vk == VK_SHIFT.0 { sync_hover(hwnd, st, live_client_pt(hwnd), true); }
                return LRESULT(0);
            }
            match vk {
                v if v == VK_ESCAPE.0 => {
                    if st.crop_rect.take().is_some() { st.present_layered(hwnd, false); }
                    else if st.ocr.has_selection() { st.ocr.clear_selection(); st.present_layered(hwnd, false); }
                    else if st.ocr.active { st.ocr.active = false; st.ocr_hovered = None; st.show_toast(hwnd, "已切回拖动模式"); }
                    else { st.close_pin(hwnd); }
                }
                v if ctrl && shift && v == b'Z' as u16 => st.reopen_last_pin(hwnd),
                v if ctrl && shift && v == b'C' as u16 => st.copy_current_view(hwnd),
                v if ctrl && v == b'C' as u16 => st.copy_primary(hwnd),
                v if ctrl && v == b'A' as u16 && !st.ocr.boxes.is_empty() => { st.ocr.select_all(); st.show_toast(hwnd, "已全选文字"); }
                v if ctrl && v == b'S' as u16 => st.save_image_interactive(hwnd),
                v if !ctrl && shift && v == b'O' as u16 => st.start_silent_ocr(hwnd),
                v if !ctrl && v == b'O' as u16 => { let _ = handoff_to_ocr_or_translate(st.img_w, st.img_h, &st.bgra, false); }
                v if !ctrl && v == b'T' as u16 => st.toggle_live_ocr(hwnd),
                v if !ctrl && v == b'L' as u16 => st.start_async_translate(hwnd),
                v if !ctrl && v == b'C' as u16 => st.copy_color_at_cursor(hwnd, shift),
                v if !ctrl && v == b'P' as u16 => { st.filter_mode = st.filter_mode.next(); st.show_toast(hwnd, format!("渲染: {}", st.filter_mode.label())); }
                v if !ctrl && v == b'M' as u16 => st.toggle_mini_thumb(hwnd),
                v if !ctrl && v == b'R' as u16 => st.reset_all(hwnd),
                0xBB | 0x6B => st.apply_zoom(hwnd, pin_view::zoom_keyboard_step(st.scale, true), None),
                0xBD | 0x6D => st.apply_zoom(hwnd, pin_view::zoom_keyboard_step(st.scale, false), None),
                v if v == b'1' as u16 || v == 0x61 => st.apply_zoom(hwnd, 1.0, None),
                v if (v == b'0' as u16 || v == 0x60) && shift => st.fit_to_screen(hwnd),
                v if v == b'0' as u16 || v == 0x60 => st.apply_zoom(hwnd, 1.0, None),
                _ => { let _ = st.on_scroll_key(hwnd, vk); }
            }
            LRESULT(0)
        }
        WM_CLOSE => { st.close_pin(hwnd); LRESULT(0) }
        WM_DESTROY => { unsafe { let _ = KillTimer(Some(hwnd), TIMER_GHOST_PEEK); let _ = KillTimer(Some(hwnd), TIMER_PIN_UI); let _ = KillTimer(Some(hwnd), TIMER_FRAME_FLUSH); PostQuitMessage(0); } LRESULT(0) }
        _ => unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) },
    }
}
