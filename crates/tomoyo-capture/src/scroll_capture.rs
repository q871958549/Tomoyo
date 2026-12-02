//! Live Vertical & Horizontal Scrolling Long-Screenshot capture session (`tomoyo-capture.exe`).
//!
//! Frameless DWM rounded Light/Dark adaptive HUD + interactive preview strip,
//! anti-cursor-fight pause, `Ctrl+Z` 5-step undo, horizontal `Shift+Wheel` fallback, and 0 idle RAM.

#![cfg(windows)]

use crate::export::{copy_bgra_to_clipboard, save_bgra_by_path};
use crate::pin_card::resolve_ui_font_face;
use crate::save_dialog::prompt_save_image_path;
use crate::screen::ScreenRect;
use crate::scroll_hud::{
    apply_scroll_dwm, build_hud_buttons, capture_region_bgra, cursor_pos, frame_wndproc,
    init_scroll_log, install_scroll_key_hook, log_scroll_event, paint_hud_canvas,
    pick_scroll_target, send_scroll_key_fallback, send_scroll_step, send_scroll_wm_wheel,
    set_scroll_key_hook_paused, HudBtn, HudCmd, HUD_H, HUD_W, WM_APP_SCROLL_CMD,
};
use crate::scroll_preview::{LivePreviewStrip, WM_APP_PREVIEW_TOGGLE, WM_APP_PREVIEW_WHEEL};
use crate::stitch::{frame_changed_ratio, ScrollAxis, StitchCanvas, StitchOutcome};
use std::ffi::c_void;
use tomoyo_core::dwrite::{create_dwrite_font, DWriteFont};
use windows::core::w;
use windows::Win32::Foundation::{COLORREF, HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::Graphics::Gdi::{
    BeginPaint, BitBlt, CreateCompatibleDC, CreateDIBSection, DeleteDC, DeleteObject,
    EndPaint, InvalidateRect, SelectObject, BITMAPINFO, BITMAPINFOHEADER, BI_RGB, DIB_RGB_COLORS,
    HBITMAP, HDC, PAINTSTRUCT, SRCCOPY,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Input::KeyboardAndMouse::{GetKeyState, VK_CONTROL, VK_ESCAPE, VK_RETURN, VK_SPACE};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, GetMessageW,
    GetSystemMetrics, GetWindowLongPtrW, KillTimer, LoadCursorW, PostQuitMessage, RegisterClassW,
    SetLayeredWindowAttributes, SetTimer, SetWindowDisplayAffinity, SetWindowLongPtrW, ShowWindow,
    TranslateMessage, CS_DROPSHADOW, GWLP_USERDATA, IDC_ARROW, LWA_COLORKEY, MA_NOACTIVATE, MSG,
    SM_CXVIRTUALSCREEN, SM_CYVIRTUALSCREEN, SM_XVIRTUALSCREEN, SM_YVIRTUALSCREEN, SW_HIDE,
    SW_SHOW, SW_SHOWNOACTIVATE, WDA_EXCLUDEFROMCAPTURE, WM_DESTROY, WM_ERASEBKGND, WM_KEYDOWN,
    WM_LBUTTONDOWN, WM_MOUSEACTIVATE, WM_MOUSEMOVE, WM_PAINT, WM_TIMER, WNDCLASSW, WS_EX_LAYERED,
    WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_EX_TRANSPARENT, WS_POPUP,
};

const TIMER_CAPTURE: usize = 701;
const TIMER_INTERVAL_MS: u32 = 85;
const HINT_MANUAL: &str = "手动滚动或点自动 (Ctrl+Z 撤销)";
const HINT_AUTO: &str = "自动滚动中… (Space 暂停)";

fn initial_wheel_delta(axis: ScrollAxis, w: i32, h: i32) -> i32 {
    let ext = if axis == ScrollAxis::Vertical { h } else { w };
    if ext >= 700 { 240 } else { 120 }
}

pub enum ScrollOutcome {
    Done,
    Pin { width: u32, height: u32, bgra: Vec<u8>, screen_x: i32, screen_y: i32 },
}

struct ScrollState {
    region: ScreenRect,
    hud_rect: ScreenRect,
    save_dir: String,
    canvas: StitchCanvas,
    last_raw: Vec<u8>,
    last_stitched: Vec<u8>,
    auto_scroll: bool,
    awaiting_settle: bool,
    settle_ticks: u32,
    quiet_ticks: u32,
    wheel_delta: i32,
    no_move_steps: u32,
    no_stitch_steps: u32,
    target_attempt: u8,
    horiz_shift_mode: bool,
    last_auto_cursor: Option<(i32, i32)>,
    status_hint: &'static str,
    hovered: Option<HudCmd>,
    btns: Vec<HudBtn>,
    frame_hwnd: HWND,
    preview: Option<LivePreviewStrip>,
    mem_dc: HDC,
    dib_bmp: HBITMAP,
    dib_bits: *mut u8,
    font: Option<DWriteFont>,
    outcome: Option<ScrollOutcome>,
}

impl Drop for ScrollState {
    fn drop(&mut self) {
        unsafe {
            if !self.dib_bmp.is_invalid() { let _ = DeleteObject(self.dib_bmp.into()); }
            if !self.mem_dc.is_invalid() { let _ = DeleteDC(self.mem_dc); }
        }
    }
}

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
            style: CS_DROPSHADOW,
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
        let _ = SetWindowDisplayAffinity(frame_hwnd, WDA_EXCLUDEFROMCAPTURE);
        let _ = ShowWindow(frame_hwnd, SW_SHOWNOACTIVATE);

        let vscreen = ScreenRect {
            x: GetSystemMetrics(SM_XVIRTUALSCREEN), y: GetSystemMetrics(SM_YVIRTUALSCREEN),
            w: GetSystemMetrics(SM_CXVIRTUALSCREEN), h: GetSystemMetrics(SM_CYVIRTUALSCREEN),
        };
        let region = ScreenRect { x: screen_x, y: screen_y, w, h };
        let hud_x = (screen_x + (w - HUD_W) / 2).clamp(vscreen.x + 8, (vscreen.right() - HUD_W - 8).max(vscreen.x + 8));
        let hud_y = if screen_y + h + 10 + HUD_H <= vscreen.bottom() - 8 {
            screen_y + h + 10
        } else if screen_y - 10 - HUD_H >= vscreen.y + 8 {
            screen_y - 10 - HUD_H
        } else {
            vscreen.y + 14
        };
        let hud_rect = ScreenRect { x: hud_x, y: hud_y, w: HUD_W, h: HUD_H };

        let mem_dc = CreateCompatibleDC(None);
        let bmi = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: HUD_W, biHeight: -HUD_H, biPlanes: 1, biBitCount: 32, biCompression: BI_RGB.0,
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
            hud_x, hud_y, HUD_W, HUD_H, None, None, Some(hinst.into()), None,
        ).map_err(|e| format!("HUD window create failed: {e}"))?;
        let _ = SetWindowDisplayAffinity(hud_hwnd, WDA_EXCLUDEFROMCAPTURE);
        apply_scroll_dwm(hud_hwnd, !is_light);

        let mut preview = LivePreviewStrip::create(hinst.into(), hud_hwnd, region, hud_rect, vscreen, is_light);
        if let Some(p) = preview.as_mut() {
            p.redraw(&canvas, font.as_ref());
        }

        init_scroll_log();
        log_scroll_event(&format!("session start {w}x{h} at ({screen_x},{screen_y})"));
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

impl ScrollState {
    fn rebuild_btns(&mut self) {
        self.btns = build_hud_buttons(self.canvas.axis, self.auto_scroll, self.canvas.can_undo());
    }

    fn stop_auto(&mut self, hwnd: HWND, hint: &'static str) {
        (self.auto_scroll, self.awaiting_settle, self.settle_ticks, self.quiet_ticks) = (false, false, 0, 0);
        self.last_auto_cursor = None;
        self.status_hint = hint;
        self.rebuild_btns();
        unsafe { let _ = InvalidateRect(Some(hwnd), None, false); }
    }

    fn feed_settled_frame(&mut self, hwnd: HWND, frame: &[u8]) {
        match self.canvas.push_frame(frame, self.region.w as u32, self.region.h as u32) {
            StitchOutcome::Appended { delta_px } => {
                self.last_stitched = frame.to_vec();
                (self.no_move_steps, self.no_stitch_steps) = (0, 0);
                let extent = if self.canvas.axis == ScrollAxis::Vertical { self.region.h } else { self.region.w }.max(1) as u32;
                if delta_px < extent / 7 { self.wheel_delta = (self.wheel_delta + 120).min(360); }
                else if delta_px > extent * 45 / 100 { self.wheel_delta = (self.wheel_delta - 120).max(120); }
                log_scroll_event(&format!("append +{}px ({} frames) wd={}", delta_px, self.canvas.frames, self.wheel_delta));
                if self.auto_scroll { self.status_hint = HINT_AUTO; }
                self.rebuild_btns();
                if let Some(p) = self.preview.as_mut() { p.redraw(&self.canvas, self.font.as_ref()); }
                unsafe { let _ = InvalidateRect(Some(hwnd), None, false); }
            }
            StitchOutcome::LimitReached => { self.stop_auto(hwnd, "已达最大高度 · 可复制"); }
            StitchOutcome::Unchanged => if self.auto_scroll {
                let moved = frame_changed_ratio(&self.last_stitched, frame, self.region.w as u32, self.region.h as u32) > 0.0003;
                if !moved {
                    self.no_move_steps += 1;
                    let (tx, ty) = pick_scroll_target(self.region, self.target_attempt, self.hud_rect, self.preview.as_ref().map(|p| p.rect()));
                    if self.canvas.axis == ScrollAxis::Horizontal && !self.horiz_shift_mode && self.no_move_steps == 1 {
                        (self.horiz_shift_mode, self.target_attempt, self.status_hint) = (true, 0, "切换 Shift+滚轮横滚…");
                        unsafe { let _ = InvalidateRect(Some(hwnd), None, false); }
                    } else if self.no_move_steps == 1 {
                        send_scroll_wm_wheel(tx, ty, self.canvas.axis, self.wheel_delta);
                        self.target_attempt = self.target_attempt.wrapping_add(1);
                    } else if self.no_move_steps == 4 {
                        send_scroll_key_fallback(self.canvas.axis);
                        self.target_attempt = self.target_attempt.wrapping_add(1);
                    } else if self.no_move_steps >= 5 {
                        log_scroll_event(&format!("stop nomove frames={}", self.canvas.frames));
                        self.stop_auto(hwnd, if self.canvas.frames <= 1 { "未响应滚轮 · 先点击网页" } else { "已滚到底部 · 可复制" });
                    } else {
                        self.target_attempt = self.target_attempt.wrapping_add(1);
                    }
                } else {
                    self.wheel_delta = 120;
                    self.no_stitch_steps += 1;
                    log_scroll_event(&format!("unchanged moved try={} {}", self.no_stitch_steps, self.canvas.last_match_diag()));
                    if self.no_stitch_steps >= 4 { self.stop_auto(hwnd, "拼接未对齐 · 手动微调"); }
                }
            }
        }
    }

    fn execute(&mut self, hwnd: HWND, cmd: HudCmd) {
        match cmd {
            HudCmd::ToggleAxis => {
                let next_axis = if self.canvas.axis == ScrollAxis::Vertical { ScrollAxis::Horizontal } else { ScrollAxis::Vertical };
                unsafe {
                    SetWindowLongPtrW(self.frame_hwnd, GWLP_USERDATA, i32::from(next_axis == ScrollAxis::Horizontal) as isize);
                    let _ = InvalidateRect(Some(self.frame_hwnd), None, false);
                }
                (self.auto_scroll, self.awaiting_settle, self.settle_ticks, self.quiet_ticks) = (false, false, 0, 0);
                self.wheel_delta = initial_wheel_delta(next_axis, self.region.w, self.region.h);
                (self.no_move_steps, self.no_stitch_steps, self.target_attempt, self.horiz_shift_mode) = (0, 0, 0, false);
                self.last_auto_cursor = None;
                self.status_hint = HINT_MANUAL;
                if let Some(first) = capture_region_bgra(self.region.x, self.region.y, self.region.w, self.region.h) {
                    self.last_raw = first.clone();
                    self.last_stitched = first.clone();
                    self.canvas = StitchCanvas::new(next_axis, self.region.w as u32, self.region.h as u32, first);
                    if let Some(p) = self.preview.as_mut() { p.redraw(&self.canvas, self.font.as_ref()); }
                }
                self.rebuild_btns();
            }
            HudCmd::ToggleAuto => {
                self.auto_scroll = !self.auto_scroll;
                (self.awaiting_settle, self.settle_ticks, self.quiet_ticks) = (false, 0, 0);
                self.wheel_delta = initial_wheel_delta(self.canvas.axis, self.region.w, self.region.h);
                (self.no_move_steps, self.no_stitch_steps, self.target_attempt, self.horiz_shift_mode) = (0, 0, 0, false);
                self.last_auto_cursor = None;
                self.status_hint = if self.auto_scroll { HINT_AUTO } else { HINT_MANUAL };
                self.rebuild_btns();
            }
            HudCmd::Undo => {
                if self.canvas.undo_last() {
                    let prev = self.canvas.prev_frame_slice().to_vec();
                    self.last_stitched = prev.clone();
                    self.last_raw = prev;
                    self.status_hint = "已撤销上一帧";
                    self.rebuild_btns();
                    if let Some(p) = self.preview.as_mut() { p.redraw(&self.canvas, self.font.as_ref()); }
                }
            }
            HudCmd::Save => {
                set_scroll_key_hook_paused(true);
                unsafe { let _ = KillTimer(Some(hwnd), TIMER_CAPTURE); let _ = ShowWindow(hwnd, SW_HIDE); }
                if let Some(path) = prompt_save_image_path(None, &self.save_dir) {
                    let _ = save_bgra_by_path(&path, self.canvas.width, self.canvas.height, &self.canvas.bgra);
                    let _ = copy_bgra_to_clipboard(self.canvas.width, self.canvas.height, &self.canvas.bgra);
                    self.outcome = Some(ScrollOutcome::Done);
                    unsafe { let _ = DestroyWindow(hwnd); }
                } else {
                    set_scroll_key_hook_paused(false);
                    unsafe { let _ = ShowWindow(hwnd, SW_SHOW); let _ = SetTimer(Some(hwnd), TIMER_CAPTURE, TIMER_INTERVAL_MS, None); }
                }
                return;
            }
            HudCmd::Pin => {
                let _ = copy_bgra_to_clipboard(self.canvas.width, self.canvas.height, &self.canvas.bgra);
                self.outcome = Some(ScrollOutcome::Pin {
                    width: self.canvas.width, height: self.canvas.height,
                    bgra: std::mem::take(&mut self.canvas.bgra),
                    screen_x: self.region.x, screen_y: self.region.y,
                });
                unsafe { let _ = KillTimer(Some(hwnd), TIMER_CAPTURE); let _ = DestroyWindow(hwnd); }
                return;
            }
            HudCmd::Copy => {
                let _ = copy_bgra_to_clipboard(self.canvas.width, self.canvas.height, &self.canvas.bgra);
                self.outcome = Some(ScrollOutcome::Done);
                unsafe { let _ = KillTimer(Some(hwnd), TIMER_CAPTURE); let _ = DestroyWindow(hwnd); }
                return;
            }
            HudCmd::Cancel => {
                self.outcome = Some(ScrollOutcome::Done);
                unsafe { let _ = KillTimer(Some(hwnd), TIMER_CAPTURE); let _ = DestroyWindow(hwnd); }
                return;
            }
        }
        unsafe { let _ = InvalidateRect(Some(hwnd), None, false); }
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
                } else {
                    st.last_raw = frame.clone();
                    st.settle_ticks = 0;
                    st.feed_settled_frame(hwnd, &frame);
                }
            }
            LRESULT(0)
        }
        WM_MOUSEMOVE => {
            let (x, y) = ((lparam.0 & 0xFFFF) as i16 as i32, ((lparam.0 >> 16) & 0xFFFF) as i16 as i32);
            let next = st.btns.iter().find(|b| b.enabled && b.rect.contains(x, y)).map(|b| b.cmd);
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
            if vk == VK_ESCAPE.0 { st.execute(hwnd, HudCmd::Cancel); }
            else if vk == VK_RETURN.0 { st.execute(hwnd, HudCmd::Copy); }
            else if vk == VK_SPACE.0 { st.execute(hwnd, HudCmd::ToggleAuto); }
            else if ctrl && vk == b'Z' as u16 { st.execute(hwnd, HudCmd::Undo); }
            LRESULT(0)
        }
        WM_PAINT => {
            let mut ps = PAINTSTRUCT::default();
            let hdc = unsafe { BeginPaint(hwnd, &mut ps) };
            paint_hud_canvas(st.dib_bits, st.font.as_ref(), &st.canvas, st.status_hint, st.auto_scroll, &st.btns, st.hovered);
            unsafe {
                let _ = BitBlt(hdc, 0, 0, HUD_W, HUD_H, Some(st.mem_dc), 0, 0, SRCCOPY);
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
