//! Live Vertical & Horizontal Scrolling Long-Screenshot capture session (`tomoyo-capture.exe`).
//!
//! Frameless DWM rounded Light/Dark adaptive HUD + interactive preview strip,
//! anti-cursor-fight pause, `Ctrl+Z` 5-step undo, horizontal `Shift+Wheel` fallback, and 0 idle RAM.

#![cfg(windows)]

use crate::pin_card::resolve_ui_font_face;
use crate::screen::ScreenRect;
use crate::scroll_hud::{
    apply_scroll_dwm, capture_region_bgra, cursor_pos, frame_wndproc, init_scroll_log,
    install_scroll_key_hook, log_scroll_event, paint_hud_canvas, pick_scroll_target,
    send_scroll_step, sync_capture_exclusion, HudCmd, HUD_H, HUD_W, WM_APP_SCROLL_CMD,
};
use crate::scroll_preview::{LivePreviewStrip, WM_APP_PREVIEW_TOGGLE, WM_APP_PREVIEW_WHEEL};
use crate::scroll_preview_core::place_hud_outside;
use crate::scroll_state::{
    initial_wheel_delta, ScrollState, HINT_MANUAL, TIMER_CAPTURE, TIMER_INTERVAL_MS,
};
use crate::stitch::{frame_changed_ratio, ScrollAxis, StitchCanvas};
use std::ffi::c_void;
use tomoyo_core::dwrite::create_dwrite_font;
use windows::core::w;
use windows::Win32::Foundation::{COLORREF, HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::Graphics::Gdi::{
    BeginPaint, BitBlt, CreateCompatibleDC, CreateDIBSection, EndPaint, InvalidateRect,
    SelectObject, BITMAPINFO, BITMAPINFOHEADER, BI_RGB, DIB_RGB_COLORS, PAINTSTRUCT, SRCCOPY,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Input::KeyboardAndMouse::{GetKeyState, VK_CONTROL, VK_ESCAPE, VK_MENU, VK_RETURN, VK_SHIFT, VK_SPACE};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, GetMessageW,
    GetSystemMetrics, GetWindowLongPtrW, LoadCursorW, PostQuitMessage, RegisterClassW,
    SetLayeredWindowAttributes, SetTimer, SetWindowLongPtrW, ShowWindow, TranslateMessage,
    GWLP_USERDATA, IDC_ARROW, LWA_COLORKEY, MA_NOACTIVATE, MSG, SM_CXVIRTUALSCREEN,
    SM_CYVIRTUALSCREEN, SM_XVIRTUALSCREEN, SM_YVIRTUALSCREEN, SW_SHOWNOACTIVATE, WM_DESTROY,
    WM_ERASEBKGND, WM_KEYDOWN, WM_LBUTTONDOWN, WM_MOUSEACTIVATE, WM_MOUSEMOVE, WM_PAINT, WM_TIMER,
    WNDCLASSW, WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST,
    WS_EX_TRANSPARENT, WS_POPUP,
};

pub use crate::scroll_state::ScrollOutcome;

pub fn run_scroll_capture(
    screen_x: i32, screen_y: i32, w: i32, h: i32, save_dir: String,
) -> Result<ScrollOutcome, String> {
    let first = capture_region_bgra(screen_x, screen_y, w, h)
        .ok_or_else(|| "Initial region capture failed".to_string())?;
    let last_raw = first.clone();
    let last_stitched = first.clone();
    let canvas = StitchCanvas::new(ScrollAxis::Vertical, w as u32, h as u32, first);
    let is_light = canvas.is_light_content();

    unsafe {
        let hinst = GetModuleHandleW(None).map_err(|e| format!("{e}"))?;
        let frame_cls = w!("TomoyoScrollFrameClass");
        let _ = RegisterClassW(&WNDCLASSW {
            lpfnWndProc: Some(frame_wndproc), hInstance: hinst.into(), lpszClassName: frame_cls,
            ..Default::default()
        });
        let hud_cls = w!("TomoyoScrollHudClass");
        let _ = RegisterClassW(&WNDCLASSW {
            lpfnWndProc: Some(hud_wndproc), hInstance: hinst.into(),
            hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(), lpszClassName: hud_cls,
            ..Default::default()
        });

        let pad = 3;
        let frame_hwnd = CreateWindowExW(
            WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_NOACTIVATE,
            frame_cls, w!(""), WS_POPUP,
            screen_x - pad, screen_y - pad, w + pad * 2, h + pad * 2,
            None, None, Some(hinst.into()), None,
        ).map_err(|e| format!("Scroll frame create failed: {e}"))?;
        SetWindowLongPtrW(frame_hwnd, GWLP_USERDATA, 0);
        let _ = SetLayeredWindowAttributes(frame_hwnd, COLORREF(0x00FF_00FF), 0, LWA_COLORKEY);
        let _ = ShowWindow(frame_hwnd, SW_SHOWNOACTIVATE);

        let vscreen = ScreenRect {
            x: GetSystemMetrics(SM_XVIRTUALSCREEN), y: GetSystemMetrics(SM_YVIRTUALSCREEN),
            w: GetSystemMetrics(SM_CXVIRTUALSCREEN), h: GetSystemMetrics(SM_CYVIRTUALSCREEN),
        };
        let region = ScreenRect { x: screen_x, y: screen_y, w, h };
        let (hud_w, hud_h) = crate::scroll_preview_core::guidance::hud_size(vscreen.w, HUD_W, HUD_H);
        let hud_placed = place_hud_outside(region, vscreen, hud_w, hud_h);
        let hud_rect = hud_placed.rect;

        let mem_dc = CreateCompatibleDC(None);
        let bmi = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: hud_rect.w, biHeight: -hud_rect.h, biPlanes: 1, biBitCount: 32, biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut bits: *mut c_void = std::ptr::null_mut();
        let dib_bmp = CreateDIBSection(Some(mem_dc), &bmi, DIB_RGB_COLORS, &mut bits, None, 0)
            .map_err(|e| format!("HUD DIB failed: {e}"))?;
        let _ = SelectObject(mem_dc, dib_bmp.into());
        let font = create_dwrite_font(resolve_ui_font_face(), 12.0, 400);

        let hud_hwnd = CreateWindowExW(
            WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE, hud_cls, w!("Tomoyo Long Capture"), WS_POPUP,
            hud_rect.x, hud_rect.y, hud_rect.w, hud_rect.h, None, None, Some(hinst.into()), None,
        ).map_err(|e| format!("HUD window create failed: {e}"))?;
        sync_capture_exclusion(hud_hwnd, hud_placed.overlaps_region);
        apply_scroll_dwm(hud_hwnd, !is_light);

        let mut preview = LivePreviewStrip::create(hinst.into(), hud_hwnd, region, hud_rect, vscreen, is_light);
        if let Some(p) = preview.as_mut() {
            p.redraw(&canvas, font.as_ref());
        }

        init_scroll_log();
        log_scroll_event(&format!(
            "session start {w}x{h} at ({screen_x},{screen_y}) hud_overlap={}",
            hud_placed.overlaps_region
        ));
        let mut st = Box::new(ScrollState {
            region, hud_rect, save_dir, canvas, last_raw, last_stitched,
            auto_scroll: false, awaiting_settle: false, settle_ticks: 0, quiet_ticks: 0,
            wheel_delta: initial_wheel_delta(ScrollAxis::Vertical, w, h),
            no_move_steps: 0, no_stitch_steps: 0, target_attempt: 0, horiz_shift_mode: false,
            last_auto_cursor: None, status_hint: HINT_MANUAL, hovered: None, btns: Vec::new(),
            frame_hwnd, preview, mem_dc, dib_bmp, dib_bits: bits as *mut u8, font, outcome: None,
        });
        st.rebuild_btns();

        SetWindowLongPtrW(hud_hwnd, GWLP_USERDATA, &mut *st as *mut ScrollState as isize);
        let _key_hook = install_scroll_key_hook(hud_hwnd);
        let _ = ShowWindow(hud_hwnd, SW_SHOWNOACTIVATE);
        let _ = SetTimer(Some(hud_hwnd), TIMER_CAPTURE, TIMER_INTERVAL_MS, None);

        let mut msg = MSG::default();
        while GetMessageW(&mut msg, None, 0, 0).into() {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
        let _ = DestroyWindow(frame_hwnd);
        Ok(st.outcome.take().unwrap_or(ScrollOutcome::Done))
    }
}

unsafe extern "system" fn hud_wndproc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    let ptr = unsafe { GetWindowLongPtrW(hwnd, GWLP_USERDATA) } as *mut ScrollState;
    if ptr.is_null() { return unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }; }
    let st = unsafe { &mut *ptr };
    match msg {
        WM_ERASEBKGND => LRESULT(1),
        WM_MOUSEACTIVATE => LRESULT(MA_NOACTIVATE as isize),
        WM_APP_PREVIEW_TOGGLE => {
            if let Some(p) = st.preview.as_mut() { p.toggle_collapsed(&st.canvas, st.font.as_ref()); }
            LRESULT(0)
        }
        WM_APP_PREVIEW_WHEEL => {
            let delta = (wparam.0 as i32) as i16;
            if let Some(p) = st.preview.as_mut() { p.scroll_review(delta, &st.canvas, st.font.as_ref()); }
            LRESULT(0)
        }
        WM_APP_SCROLL_CMD => {
            if let Some(cmd) = HudCmd::from_usize(wparam.0) { st.execute(hwnd, cmd); }
            LRESULT(0)
        }
        WM_TIMER if wparam.0 == TIMER_CAPTURE => {
            if st.hovered.is_some() && cursor_pos().is_some_and(|(x, y)| !st.hud_rect.contains(x, y)) {
                st.hovered = None;
                unsafe { let _ = InvalidateRect(Some(hwnd), None, false); }
            }
            if let Some(frame) = capture_region_bgra(st.region.x, st.region.y, st.region.w, st.region.h) {
                let changed = frame_changed_ratio(&st.last_raw, &frame, st.region.w as u32, st.region.h as u32);
                if st.auto_scroll {
                    if !st.awaiting_settle {
                        if let Some((lx, ly)) = st.last_auto_cursor
                            && let Some((mx, my)) = cursor_pos()
                            && ((mx - lx).abs() > 36 || (my - ly).abs() > 36 || st.hud_rect.contains(mx, my))
                        {
                            st.stop_auto(hwnd, "移动鼠标已暂停");
                            return LRESULT(0);
                        }
                        st.last_raw = frame;
                        let (tx, ty) = pick_scroll_target(st.region, st.target_attempt, st.hud_rect, st.preview.as_ref().map(|p| p.rect()));
                        send_scroll_step(tx, ty, st.canvas.axis, st.wheel_delta, st.horiz_shift_mode);
                        st.last_auto_cursor = cursor_pos().or(Some((tx, ty)));
                        (st.awaiting_settle, st.settle_ticks, st.quiet_ticks) = (true, 0, 0);
                    } else {
                        st.settle_ticks += 1;
                        st.quiet_ticks = if changed <= 0.0003 { st.quiet_ticks + 1 } else { 0 };
                        st.last_raw = frame.clone();
                        if (st.settle_ticks >= 2 && st.quiet_ticks >= 2) || st.settle_ticks >= 9 {
                            st.awaiting_settle = false;
                            st.feed_settled_frame(hwnd, &frame);
                        }
                    }
                } else if changed > 0.0005 && st.settle_ticks < 3 {
                    st.last_raw = frame;
                    st.settle_ticks += 1;
                } else if st.settle_ticks != 0 || changed > 0.0005 {
                    // Settle each candidate once, including a rejected frame or a rollback.
                    st.last_raw.copy_from_slice(&frame);
                    st.settle_ticks = 0;
                    if frame_changed_ratio(&st.last_stitched, &frame, st.region.w as u32, st.region.h as u32) > 0.0002 {
                        st.feed_settled_frame(hwnd, &frame);
                    } else if st.canvas.alignment_lost {
                        st.canvas.alignment_lost = false;
                        st.status_hint = HINT_MANUAL;
                        if let Some(p) = st.preview.as_mut() { p.redraw(&st.canvas, st.font.as_ref()); }
                        unsafe { let _ = InvalidateRect(Some(hwnd), None, false); }
                    }
                }
            }
            LRESULT(0)
        }
        WM_MOUSEMOVE => {
            let (x, y) = ((lparam.0 & 0xFFFF) as i16 as i32, ((lparam.0 >> 16) & 0xFFFF) as i16 as i32);
            let next = st.btns.iter().find(|b| b.rect.contains(x, y)).map(|b| b.cmd);
            if next != st.hovered { st.hovered = next; unsafe { let _ = InvalidateRect(Some(hwnd), None, false); } }
            LRESULT(0)
        }
        WM_LBUTTONDOWN => {
            let (x, y) = ((lparam.0 & 0xFFFF) as i16 as i32, ((lparam.0 >> 16) & 0xFFFF) as i16 as i32);
            if let Some(b) = st.btns.iter().find(|b| b.enabled && b.rect.contains(x, y)).copied() { st.execute(hwnd, b.cmd); }
            LRESULT(0)
        }
        WM_KEYDOWN => {
            let vk = wparam.0 as u16;
            let ctrl = unsafe { GetKeyState(VK_CONTROL.0 as i32) < 0 };
            let alt = unsafe { GetKeyState(VK_MENU.0 as i32) < 0 };
            let shift = unsafe { GetKeyState(VK_SHIFT.0 as i32) < 0 };
            let plain = !ctrl && !alt && !shift;
            if plain && vk == VK_ESCAPE.0 { st.execute(hwnd, HudCmd::Cancel); }
            else if plain && vk == VK_RETURN.0 { st.execute(hwnd, HudCmd::Copy); }
            else if plain && vk == VK_SPACE.0 { st.execute(hwnd, HudCmd::ToggleAuto); }
            else if ctrl && !alt && !shift && vk == b'Z' as u16 { st.execute(hwnd, HudCmd::Undo); }
            else if ctrl && !alt && !shift && vk == b'S' as u16 { st.execute(hwnd, HudCmd::Save); }
            LRESULT(0)
        }
        WM_PAINT => {
            let mut ps = PAINTSTRUCT::default();
            let hdc = unsafe { BeginPaint(hwnd, &mut ps) };
            paint_hud_canvas(st.dib_bits, st.hud_rect, st.font.as_ref(), &st.canvas, st.status_hint, st.auto_scroll, &st.btns, st.hovered);
            unsafe {
                let _ = BitBlt(hdc, 0, 0, st.hud_rect.w, st.hud_rect.h, Some(st.mem_dc), 0, 0, SRCCOPY);
                let _ = EndPaint(hwnd, &ps);
            }
            LRESULT(0)
        }
        WM_DESTROY => {
            st.preview = None;
            unsafe { let _ = DestroyWindow(st.frame_hwnd); PostQuitMessage(0); }
            LRESULT(0)
        }
        _ => unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) },
    }
}
