//! Win32 message dispatch (cursors, edge resize, Space/middle pan, Alt crop, OCR select & keys) for Pin windows.

#![cfg(windows)]

use crate::export::handoff_to_ocr_or_translate;
use crate::pin_clipboard::{clamp_pin_origin, handoff_text_to_translator, virtual_desktop_rect};
use crate::pin_view::{self, ResizeEdge};
use crate::pin_window::{
    set_transparent_ex_style, work_rect_for, DragMode, DragState, PinState, TIMER_GHOST_PEEK,
    TIMER_PIN_UI,
};
use crate::screen::ScreenRect;
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::InvalidateRect;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, GetKeyState, ReleaseCapture, SetCapture, VK_CONTROL, VK_ESCAPE, VK_MENU,
    VK_SHIFT, VK_SPACE,
};
use windows::Win32::UI::WindowsAndMessaging::{
    DefWindowProcW, DestroyWindow, GetCursorPos, GetWindowLongPtrW, GetWindowRect, KillTimer,
    LoadCursorW, PostQuitMessage, SetCursor, SetWindowPos, ShowWindow, GWLP_USERDATA, HTCLIENT,
    IDC_CROSS, IDC_HAND, IDC_IBEAM, IDC_SIZEALL, IDC_SIZENESW, IDC_SIZENS, IDC_SIZENWSE,
    IDC_SIZEWE, SWP_NOACTIVATE, SWP_NOSIZE, SWP_NOZORDER, SW_HIDE, SW_SHOWNOACTIVATE,
    WM_CAPTURECHANGED, WM_CHAR, WM_DESTROY, WM_ERASEBKGND, WM_IME_COMPOSITION, WM_IME_SETCONTEXT,
    WM_IME_STARTCOMPOSITION, WM_KEYDOWN, WM_LBUTTONDBLCLK, WM_LBUTTONDOWN, WM_LBUTTONUP,
    WM_MBUTTONDOWN, WM_MBUTTONUP, WM_MOUSEMOVE, WM_MOUSEWHEEL, WM_NCLBUTTONDBLCLK, WM_NCMBUTTONUP,
    WM_NCRBUTTONUP, WM_PAINT, WM_RBUTTONUP, WM_SETCURSOR, WM_SYSKEYDOWN, WM_TIMER,
};

const WM_DPICHANGED_MSG: u32 = 0x02E0;
const EDGE_GRIP: i32 = 6;

fn key_pressed(vk: u16) -> bool {
    unsafe { (GetKeyState(vk as i32) as u16 & 0x8000) != 0 }
}

fn client_pt(lparam: LPARAM) -> POINT {
    POINT { x: (lparam.0 & 0xFFFF) as i16 as i32, y: ((lparam.0 >> 16) & 0xFFFF) as i16 as i32 }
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
        WM_TIMER if wparam.0 == TIMER_GHOST_PEEK => {
            if st.click_through {
                let alt_down = unsafe { (GetAsyncKeyState(VK_MENU.0 as i32) as u16 & 0x8000) != 0 };
                if alt_down != st.ghost_alt_paused { st.ghost_alt_paused = alt_down; set_transparent_ex_style(hwnd, !alt_down); }
            }
            LRESULT(0)
        }
        WM_TIMER if wparam.0 == TIMER_PIN_UI => { st.poll_async_and_toast(hwnd); LRESULT(0) }
        WM_DPICHANGED_MSG => {
            if st.mini_thumb.is_none() && lparam.0 != 0 {
                let sug = unsafe { *(lparam.0 as *const RECT) };
                unsafe { let _ = SetWindowPos(hwnd, None, sug.left, sug.top, (sug.right - sug.left).max(48), (sug.bottom - sug.top).max(48), SWP_NOZORDER | SWP_NOACTIVATE); }
            }
            LRESULT(0)
        }
        WM_SETCURSOR if (lparam.0 & 0xFFFF) as u16 == HTCLIENT as u16 => {
            let (cw, ch) = st.client_size_px(hwnd);
            let id = if key_pressed(VK_MENU.0) && st.mini_thumb.is_none() { IDC_CROSS }
            else if st.ocr.active && st.mini_thumb.is_none() {
                if st.ocr_hovered.is_some_and(|i| st.ocr.links.iter().any(|l| l.box_idx == i)) { IDC_HAND } else { IDC_IBEAM }
            } else if st.mini_thumb.is_none() {
                let (px, py) = st.hover_pt.unwrap_or((cw / 2, ch / 2));
                match pin_view::hit_resize_edge(px, py, cw, ch, EDGE_GRIP) {
                    ResizeEdge::Left | ResizeEdge::Right => IDC_SIZEWE,
                    ResizeEdge::Top | ResizeEdge::Bottom => IDC_SIZENS,
                    ResizeEdge::TopLeft | ResizeEdge::BottomRight => IDC_SIZENWSE,
                    ResizeEdge::TopRight | ResizeEdge::BottomLeft => IDC_SIZENESW,
                    ResizeEdge::None => if key_pressed(VK_SPACE.0) { IDC_HAND } else { IDC_SIZEALL },
                }
            } else { IDC_SIZEALL };
            if let Ok(h) = unsafe { LoadCursorW(None, id) } { unsafe { SetCursor(Some(h)); } }
            LRESULT(1)
        }
        WM_LBUTTONDOWN | WM_MBUTTONDOWN => {
            let (mut pt, mut rc, cp) = (POINT::default(), RECT::default(), client_pt(lparam));
            unsafe { let _ = GetCursorPos(&mut pt); let _ = GetWindowRect(hwnd, &mut rc); SetCapture(hwnd); }
            let (cw, ch) = st.client_size_px(hwnd);
            let mode = if msg == WM_MBUTTONDOWN { DragMode::PanView }
            else if key_pressed(VK_MENU.0) && st.mini_thumb.is_none() { st.crop_rect = Some(ScreenRect { x: cp.x, y: cp.y, w: 1, h: 1 }); DragMode::CropSelect }
            else if key_pressed(VK_SPACE.0) && st.mini_thumb.is_none() { DragMode::PanView }
            else if st.mini_thumb.is_none() && pin_view::hit_resize_edge(cp.x, cp.y, cw, ch, EDGE_GRIP) != ResizeEdge::None {
                DragMode::ResizeEdge(pin_view::hit_resize_edge(cp.x, cp.y, cw, ch, EDGE_GRIP))
            } else if st.ocr.active && st.mini_thumb.is_none() {
                let (sx, sy, _, _) = pin_view::visible_source(st.img_w, st.img_h, st.scale, st.view_x, st.view_y, cw, ch);
                let (ix, iy) = pin_view::screen_to_image(cp.x, cp.y, st.scale, sx, sy);
                if let Some(url) = st.ocr.hit_link_at(ix, iy).map(str::to_string) && key_pressed(VK_CONTROL.0) {
                    st.open_link_or_copy(hwnd, &url);
                    unsafe { let _ = ReleaseCapture(); }
                    return LRESULT(0);
                }
                st.ocr.begin_drag(ix, iy);
                unsafe { let _ = InvalidateRect(Some(hwnd), None, false); }
                DragMode::OcrSelect
            } else { DragMode::MoveWindow };
            st.drag = DragState { mode, moved: false, start_cursor: pt, start_client: cp, start_win: rc, start_view: (st.view_x, st.view_y) };
            LRESULT(0)
        }
        WM_MOUSEMOVE => {
            let cp = client_pt(lparam);
            st.hover_pt = Some((cp.x, cp.y));
            if st.drag.mode == DragMode::None {
                if st.ocr.active && st.mini_thumb.is_none() {
                    let (cw, ch) = st.client_size_px(hwnd);
                    let (sx, sy, _, _) = pin_view::visible_source(st.img_w, st.img_h, st.scale, st.view_x, st.view_y, cw, ch);
                    let (ix, iy) = pin_view::screen_to_image(cp.x, cp.y, st.scale, sx, sy);
                    let h = st.ocr.hit_box_at(ix, iy);
                    if h != st.ocr_hovered { st.ocr_hovered = h; unsafe { let _ = InvalidateRect(Some(hwnd), None, false); } }
                } else if st.scale >= 4.0 && st.mini_thumb.is_none() {
                    unsafe { let _ = InvalidateRect(Some(hwnd), None, false); }
                }
                return LRESULT(0);
            }
            let mut pt = POINT::default();
            unsafe { let _ = GetCursorPos(&mut pt); }
            let (dx, dy) = (pt.x - st.drag.start_cursor.x, pt.y - st.drag.start_cursor.y);
            if dx.abs() >= 3 || dy.abs() >= 3 { st.drag.moved = true; }
            match st.drag.mode {
                DragMode::MoveWindow if st.drag.moved => {
                    let (w, h) = ((st.drag.start_win.right - st.drag.start_win.left).max(1), (st.drag.start_win.bottom - st.drag.start_win.top).max(1));
                    let (nx, ny) = clamp_pin_origin(st.drag.start_win.left + dx, st.drag.start_win.top + dy, w, h, virtual_desktop_rect());
                    unsafe { let _ = SetWindowPos(hwnd, None, nx, ny, 0, 0, SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE); }
                }
                DragMode::PanView if st.drag.moved => {
                    let (cw, ch) = st.client_size_px(hwnd);
                    let inv = 1.0 / st.scale.max(0.05);
                    let (nx, ny) = pin_view::clamp_view(st.img_w, st.img_h, st.scale, cw, ch, st.drag.start_view.0 - (dx as f32 * inv).round() as i32, st.drag.start_view.1 - (dy as f32 * inv).round() as i32);
                    if (nx, ny) != (st.view_x, st.view_y) { st.view_x = nx; st.view_y = ny; unsafe { let _ = InvalidateRect(Some(hwnd), None, false); } }
                }
                DragMode::ResizeEdge(edge) => {
                    let work_rc = work_rect_for(st.drag.start_cursor);
                    let work = ScreenRect { x: work_rc.left, y: work_rc.top, w: work_rc.right - work_rc.left, h: work_rc.bottom - work_rc.top };
                    let sr = ScreenRect { x: st.drag.start_win.left, y: st.drag.start_win.top, w: st.drag.start_win.right - st.drag.start_win.left, h: st.drag.start_win.bottom - st.drag.start_win.top };
                    let (nr, ns) = pin_view::compute_edge_resize(edge, sr, dx, dy, st.img_w, st.img_h, work);
                    st.scale = ns;
                    let (vx, vy) = pin_view::clamp_view(st.img_w, st.img_h, ns, nr.w, nr.h, st.view_x, st.view_y);
                    (st.view_x, st.view_y) = (vx, vy);
                    unsafe { let _ = SetWindowPos(hwnd, None, nr.x, nr.y, nr.w, nr.h, SWP_NOZORDER | SWP_NOACTIVATE); }
                    st.show_toast(hwnd, format!("{}%", (ns * 100.0).round() as i32));
                }
                DragMode::CropSelect => {
                    st.crop_rect = Some(ScreenRect { x: st.drag.start_client.x.min(cp.x), y: st.drag.start_client.y.min(cp.y), w: (cp.x - st.drag.start_client.x).abs().max(1), h: (cp.y - st.drag.start_client.y).abs().max(1) });
                    unsafe { let _ = InvalidateRect(Some(hwnd), None, false); }
                }
                DragMode::OcrSelect => {
                    let (cw, ch) = st.client_size_px(hwnd);
                    let (sx, sy, _, _) = pin_view::visible_source(st.img_w, st.img_h, st.scale, st.view_x, st.view_y, cw, ch);
                    let (ix, iy) = pin_view::screen_to_image(cp.x, cp.y, st.scale, sx, sy);
                    st.ocr.update_drag(ix, iy);
                    unsafe { let _ = InvalidateRect(Some(hwnd), None, false); }
                }
                _ => {}
            }
            LRESULT(0)
        }
        WM_LBUTTONUP | WM_MBUTTONUP | WM_NCMBUTTONUP | WM_CAPTURECHANGED => {
            let (mode, moved) = (st.drag.mode, st.drag.moved);
            st.drag.mode = DragMode::None;
            if msg != WM_CAPTURECHANGED { unsafe { let _ = ReleaseCapture(); } }
            if matches!(msg, WM_MBUTTONUP | WM_NCMBUTTONUP) && !moved {
                unsafe { let _ = DestroyWindow(hwnd); }
                return LRESULT(0);
            }
            if mode == DragMode::CropSelect && let Some(crop) = st.crop_rect.take() {
                if crop.w >= 6 && crop.h >= 6 { st.copy_crop_rect(hwnd, crop); }
                unsafe { let _ = InvalidateRect(Some(hwnd), None, false); }
            } else if mode == DragMode::OcrSelect {
                st.ocr.end_drag();
            }
            LRESULT(0)
        }
        WM_PAINT => { st.paint(hwnd); LRESULT(0) }
        WM_MOUSEWHEEL => { st.on_wheel(hwnd, ((wparam.0 >> 16) & 0xFFFF) as i16); LRESULT(0) }
        WM_LBUTTONDBLCLK | WM_NCLBUTTONDBLCLK => { if !st.ocr.active { st.toggle_mini_thumb(hwnd); } LRESULT(0) }
        WM_RBUTTONUP | WM_NCRBUTTONUP => { st.show_context_menu(hwnd); LRESULT(0) }
        WM_IME_SETCONTEXT | WM_IME_STARTCOMPOSITION | WM_IME_COMPOSITION | WM_CHAR => LRESULT(0),
        WM_SYSKEYDOWN => {
            if crate::overlay_ime::resolve_physical_vk(hwnd, wparam.0 as u16, lparam) == b'X' as u16 {
                st.set_click_through(hwnd, !st.click_through);
                LRESULT(0)
            } else { unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) } }
        }
        WM_KEYDOWN => {
            let vk = crate::overlay_ime::resolve_physical_vk(hwnd, wparam.0 as u16, lparam);
            let (ctrl, shift) = (key_pressed(VK_CONTROL.0), key_pressed(VK_SHIFT.0));
            match vk {
                v if v == VK_ESCAPE.0 => {
                    if st.crop_rect.take().is_some() { unsafe { let _ = InvalidateRect(Some(hwnd), None, false); } }
                    else if st.ocr.active { st.ocr.active = false; st.ocr.clear_selection(); st.show_toast(hwnd, "已退出原位划词"); }
                    else { unsafe { let _ = DestroyWindow(hwnd); } }
                }
                v if ctrl && shift && v == b'C' as u16 => st.copy_current_view(hwnd),
                v if ctrl && v == b'C' as u16 => st.copy_primary(hwnd),
                v if ctrl && v == b'A' as u16 && st.ocr.active => { st.ocr.select_all(); st.show_toast(hwnd, "已全选文字"); }
                v if ctrl && v == b'S' as u16 => st.save_image_interactive(hwnd),
                v if shift && v == b'O' as u16 => st.start_silent_ocr(hwnd),
                v if v == b'O' as u16 => { let _ = handoff_to_ocr_or_translate(st.img_w, st.img_h, &st.bgra, false); }
                v if v == b'T' as u16 => st.toggle_live_ocr(hwnd),
                v if v == b'L' as u16 => if let Some(txt) = &st.source_text { handoff_text_to_translator(txt); } else { let _ = handoff_to_ocr_or_translate(st.img_w, st.img_h, &st.bgra, true); },
                v if v == b'C' as u16 => st.copy_color_at_cursor(hwnd, shift),
                v if v == b'P' as u16 => { st.filter_mode = st.filter_mode.next(); st.show_toast(hwnd, format!("渲染: {}", st.filter_mode.label())); }
                v if v == b'R' as u16 => st.reset_all(hwnd),
                0xBB | 0x6B => st.apply_zoom(hwnd, pin_view::zoom_keyboard_step(st.scale, true), None),
                0xBD | 0x6D => st.apply_zoom(hwnd, pin_view::zoom_keyboard_step(st.scale, false), None),
                v if v == b'1' as u16 || v == 0x61 => st.apply_zoom(hwnd, 1.0, None),
                v if (v == b'0' as u16 || v == 0x60) && shift => st.fit_to_screen(hwnd),
                v if v == b'0' as u16 || v == 0x60 => st.apply_zoom(hwnd, 1.0, None),
                _ => { let _ = st.on_scroll_key(hwnd, vk); }
            }
            LRESULT(0)
        }
        WM_DESTROY => { unsafe { let _ = KillTimer(Some(hwnd), TIMER_GHOST_PEEK); let _ = KillTimer(Some(hwnd), TIMER_PIN_UI); PostQuitMessage(0); } LRESULT(0) }
        _ => unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) },
    }
}
