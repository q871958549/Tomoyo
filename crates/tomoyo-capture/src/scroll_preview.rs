#![cfg_attr(not(windows), allow(dead_code))]

//! Frameless, content-adaptive live docked preview strip for Long-Screenshot capture.
//!
//! Uses DWM native rounded corners + `CS_DROPSHADOW` (zero outer black frame), automatically
//! switches between Porcelain Light and Obsidian Dark palettes, shifts into a wide horizontal
//! filmstrip in horizontal mode, supports Box-Filter sharp downscaling, wheel review, and collapse.

use crate::screen::ScreenRect;
use crate::scroll_hud::{apply_scroll_dwm, pill_colors, surface_colors, theme_palette};
pub(crate) use crate::scroll_preview_core::{compute_preview_layout, draw_box_filtered, PreviewLayout};
use crate::stitch::{ScrollAxis, StitchCanvas};
use std::ffi::c_void;
use tomoyo_core::dwrite::{draw_text, DWriteAlign, DWriteFont};
use windows::core::w;
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::{
    BeginPaint, BitBlt, CreateCompatibleDC, CreateDIBSection, DeleteDC, DeleteObject, EndPaint,
    InvalidateRect, SelectObject, BITMAPINFO, BITMAPINFOHEADER, BI_RGB, DIB_RGB_COLORS, HBITMAP,
    HDC, PAINTSTRUCT, SRCCOPY,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, GetClientRect, GetWindowLongPtrW, PostMessageW,
    RegisterClassW, SetWindowDisplayAffinity, SetWindowLongPtrW, SetWindowPos, ShowWindow,
    CS_DROPSHADOW, GWLP_USERDATA, HWND_TOPMOST, SWP_NOACTIVATE, SWP_NOZORDER, SW_SHOWNOACTIVATE,
    WDA_EXCLUDEFROMCAPTURE, WM_APP, WM_ERASEBKGND, WM_LBUTTONDOWN, WM_MOUSEACTIVATE,
    WM_MOUSEWHEEL, WM_PAINT, WNDCLASSW, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST,
    WS_POPUP, MA_NOACTIVATE,
};

pub(crate) const WM_APP_PREVIEW_TOGGLE: u32 = WM_APP + 71;
pub(crate) const WM_APP_PREVIEW_WHEEL: u32 = WM_APP + 72;

const MAX_DIB_W: i32 = 460;
const MAX_DIB_H: i32 = 540;
const V_PANEL_W: i32 = 220;
const H_PANEL_MAX_W: i32 = 444;
const H_PANEL_H: i32 = 128;
const PAD: i32 = 5;
const TRACK_T: i32 = 4;

struct PreviewWndCtx {
    mem_dc: HDC,
    hud_hwnd: HWND,
    toggle_rect: ScreenRect,
}

pub struct LivePreviewStrip {
    pub hwnd: HWND,
    ctx: Box<PreviewWndCtx>,
    region: ScreenRect,
    hud_rect: ScreenRect,
    vscreen: ScreenRect,
    x: i32,
    y: i32,
    width: i32,
    height: i32,
    collapsed: bool,
    scroll_ratio: Option<f32>,
    is_light: bool,
    mem_dc: HDC,
    dib_bmp: HBITMAP,
    dib_bits: *mut u8,
}

impl Drop for LivePreviewStrip {
    fn drop(&mut self) {
        unsafe {
            if !self.hwnd.is_invalid() { let _ = DestroyWindow(self.hwnd); }
            if !self.dib_bmp.is_invalid() { let _ = DeleteObject(self.dib_bmp.into()); }
            if !self.mem_dc.is_invalid() { let _ = DeleteDC(self.mem_dc); }
        }
    }
}

impl LivePreviewStrip {
    pub fn create(
        hinst: windows::Win32::Foundation::HINSTANCE,
        hud_hwnd: HWND,
        region: ScreenRect,
        hud_rect: ScreenRect,
        vscreen: ScreenRect,
        is_light: bool,
    ) -> Option<Self> {
        let cls = w!("TomoyoScrollPreviewClass");
        unsafe {
            let _ = RegisterClassW(&WNDCLASSW {
                style: CS_DROPSHADOW,
                lpfnWndProc: Some(preview_wndproc),
                hInstance: hinst,
                lpszClassName: cls,
                ..Default::default()
            });
            let mem_dc = CreateCompatibleDC(None);
            let bmi = BITMAPINFO {
                bmiHeader: BITMAPINFOHEADER {
                    biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                    biWidth: MAX_DIB_W, biHeight: -MAX_DIB_H, biPlanes: 1, biBitCount: 32, biCompression: BI_RGB.0,
                    ..Default::default()
                },
                ..Default::default()
            };
            let mut bits: *mut c_void = std::ptr::null_mut();
            let dib_bmp = CreateDIBSection(Some(mem_dc), &bmi, DIB_RGB_COLORS, &mut bits, None, 0).ok()?;
            let _ = SelectObject(mem_dc, dib_bmp.into());

            let init_w = V_PANEL_W;
            let init_h = 120;
            let hwnd = CreateWindowExW(
                WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
                cls, w!("Tomoyo Preview"), WS_POPUP,
                vscreen.x, vscreen.y, init_w, init_h, None, None, Some(hinst), None,
            ).ok()?;
            let _ = SetWindowDisplayAffinity(hwnd, WDA_EXCLUDEFROMCAPTURE);
            apply_scroll_dwm(hwnd, !is_light);
            let mut ctx = Box::new(PreviewWndCtx { mem_dc, hud_hwnd, toggle_rect: ScreenRect::default() });
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, &mut *ctx as *mut PreviewWndCtx as isize);
            let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
            let _ = SetWindowPos(hwnd, Some(HWND_TOPMOST), vscreen.x, vscreen.y, init_w, init_h, SWP_NOACTIVATE);

            Some(Self {
                hwnd, ctx, region, hud_rect, vscreen, x: vscreen.x, y: vscreen.y, width: init_w, height: init_h,
                collapsed: false, scroll_ratio: None, is_light, mem_dc, dib_bmp, dib_bits: bits as *mut u8,
            })
        }
    }

    pub fn rect(&self) -> ScreenRect {
        ScreenRect { x: self.x, y: self.y, w: self.width, h: self.height }
    }

    pub fn toggle_collapsed(&mut self, canvas: &StitchCanvas, font: Option<&DWriteFont>) {
        self.collapsed = !self.collapsed;
        self.redraw(canvas, font);
    }

    pub fn scroll_review(&mut self, wheel_delta: i16, canvas: &StitchCanvas, font: Option<&DWriteFont>) {
        if self.collapsed { return; }
        let cur = self.scroll_ratio.unwrap_or(1.0);
        let step = if wheel_delta > 0 { -0.14 } else { 0.14 };
        let next = (cur + step).clamp(0.0, 1.0);
        self.scroll_ratio = if next >= 0.985 { None } else { Some(next) };
        self.redraw(canvas, font);
    }

    fn place_window(&self, axis: ScrollAxis, pw: i32, ph: i32) -> (i32, i32) {
        let (vx, vy, vw, vh) = (self.vscreen.x, self.vscreen.y, self.vscreen.w, self.vscreen.h);
        if self.collapsed || axis == ScrollAxis::Vertical {
            let x = if self.region.right() + 12 + pw <= vx + vw - 8 {
                self.region.right() + 12
            } else if self.region.x - 12 - pw >= vx + 8 {
                self.region.x - 12 - pw
            } else {
                (vx + vw - pw - 12).max(vx + 8)
            };
            let y = self.region.y.clamp(vy + 8, (vy + vh - ph - 8).max(vy + 8));
            (x, y)
        } else {
            let x = (self.region.x + (self.region.w - pw) / 2).clamp(vx + 8, (vx + vw - pw - 8).max(vx + 8));
            let top_y = self.region.y - 10 - ph;
            let bot_y = self.region.bottom() + 10;
            let cands = [top_y, bot_y, vy + 10, (vy + vh - ph - 10).max(vy + 8)];
            for cy in cands {
                if cy >= vy + 6 && cy + ph <= vy + vh - 6 {
                    let cand = ScreenRect { x, y: cy, w: pw, h: ph };
                    let overlaps_hud = cand.x < self.hud_rect.right() && cand.right() > self.hud_rect.x
                        && cand.y < self.hud_rect.bottom() && cand.bottom() > self.hud_rect.y;
                    if !overlaps_hud { return (x, cy); }
                }
            }
            (x, top_y.clamp(vy + 8, (vy + vh - ph - 8).max(vy + 8)))
        }
    }

    pub fn redraw(&mut self, canvas: &StitchCanvas, font: Option<&DWriteFont>) {
        self.is_light = canvas.is_light_content();
        let pal = theme_palette(self.is_light);
        let pill_bg = pill_colors(self.is_light);
        let (pw, ph, lo_opt) = if self.collapsed {
            (88, 30, None)
        } else if canvas.axis == ScrollAxis::Vertical {
            let max_vh = (self.vscreen.h - 48).clamp(220, MAX_DIB_H - PAD * 2 - TRACK_T - 4);
            let lo = compute_preview_layout(canvas.width, canvas.height, canvas.axis, V_PANEL_W - PAD * 2 - TRACK_T - 4, max_vh, self.scroll_ratio);
            (V_PANEL_W, (lo.view_h + PAD * 2).clamp(48, max_vh + PAD * 2), Some(lo))
        } else {
            let max_vw = (self.vscreen.w - 40).min(H_PANEL_MAX_W) - PAD * 2;
            let view_h = H_PANEL_H - PAD * 2 - TRACK_T - 4;
            let lo = compute_preview_layout(canvas.width, canvas.height, canvas.axis, max_vw, view_h, self.scroll_ratio);
            ((lo.view_w + PAD * 2).clamp(160, H_PANEL_MAX_W), H_PANEL_H, Some(lo))
        };

        let (nx, ny) = self.place_window(canvas.axis, pw, ph);
        if pw != self.width || ph != self.height || nx != self.x || ny != self.y {
            (self.width, self.height, self.x, self.y) = (pw, ph, nx, ny);
            unsafe { let _ = SetWindowPos(self.hwnd, None, nx, ny, pw, ph, SWP_NOZORDER | SWP_NOACTIVATE); }
        }

        let dst = unsafe { std::slice::from_raw_parts_mut(self.dib_bits, (MAX_DIB_W * MAX_DIB_H * 4) as usize) };
        surface_colors(dst, MAX_DIB_W, pw, ph, pal.bg, pal.border);

        if let Some(lo) = lo_opt {
            draw_box_filtered(dst, MAX_DIB_W, PAD, PAD, &canvas.bgra, canvas.width, &lo);
            if canvas.axis == ScrollAxis::Vertical {
                let tx = PAD + lo.view_w + 3;
                let track = ScreenRect { x: tx, y: PAD, w: TRACK_T, h: lo.view_h };
                crate::overlay_icons::fill_rounded_rect_aa(dst, MAX_DIB_W, MAX_DIB_H, track, 2.0, pill_bg, 0.9);
                let th = ((lo.view_h as f32) * lo.thumb_ratio).round().clamp(16.0, lo.view_h as f32) as i32;
                let ty = PAD + ((lo.view_h - th) as f32 * lo.scroll_pos).round() as i32;
                crate::overlay_icons::fill_rounded_rect_aa(dst, MAX_DIB_W, MAX_DIB_H, ScreenRect { x: tx, y: ty, w: TRACK_T, h: th }, 2.0, pal.accent, 1.0);
            } else {
                let ty = PAD + lo.view_h + 3;
                let track = ScreenRect { x: PAD, y: ty, w: lo.view_w, h: TRACK_T };
                crate::overlay_icons::fill_rounded_rect_aa(dst, MAX_DIB_W, MAX_DIB_H, track, 2.0, pill_bg, 0.9);
                let tw = ((lo.view_w as f32) * lo.thumb_ratio).round().clamp(20.0, lo.view_w as f32) as i32;
                let tx = PAD + ((lo.view_w - tw) as f32 * lo.scroll_pos).round() as i32;
                crate::overlay_icons::fill_rounded_rect_aa(dst, MAX_DIB_W, MAX_DIB_H, ScreenRect { x: tx, y: ty, w: tw, h: TRACK_T }, 2.0, pal.accent, 1.0);
            }
            let badge_w = (pw - PAD * 2 - 28).clamp(84, 152);
            let badge = ScreenRect { x: PAD + 4, y: ph - PAD - 22 - if canvas.axis == ScrollAxis::Horizontal { TRACK_T + 3 } else { 0 }, w: badge_w, h: 20 };
            crate::overlay_icons::fill_rounded_rect_aa(dst, MAX_DIB_W, MAX_DIB_H, badge, 5.0, pill_bg, 0.90);
            let tog = ScreenRect { x: pw - PAD - 22, y: PAD + 2, w: 20, h: 20 };
            crate::overlay_icons::fill_rounded_rect_aa(dst, MAX_DIB_W, MAX_DIB_H, tog, 5.0, pill_bg, 0.90);
            self.ctx.toggle_rect = tog;
            if let Some(font) = font {
                let info = if self.scroll_ratio.is_some() {
                    format!("{}帧 · 回看中", canvas.frames)
                } else {
                    format!("{}帧 · {}×{}", canvas.frames, canvas.width, canvas.height)
                };
                draw_text(dst, MAX_DIB_W, MAX_DIB_H, font, pal.text, &info, RECT { left: badge.x + 6, top: badge.y, right: badge.right() - 4, bottom: badge.bottom() }, DWriteAlign::Left);
                draw_text(dst, MAX_DIB_W, MAX_DIB_H, font, pal.muted, "−", RECT { left: tog.x, top: tog.y, right: tog.right(), bottom: tog.bottom() }, DWriteAlign::Center);
            }
        } else {
            let full = ScreenRect { x: 0, y: 0, w: pw, h: ph };
            self.ctx.toggle_rect = full;
            if let Some(font) = font {
                draw_text(dst, MAX_DIB_W, MAX_DIB_H, font, pal.text, "展开预览", RECT { left: 4, top: 2, right: pw - 4, bottom: ph - 2 }, DWriteAlign::Center);
            }
        }
        unsafe { let _ = InvalidateRect(Some(self.hwnd), None, false); }
    }
}

unsafe extern "system" fn preview_wndproc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    let ptr = unsafe { GetWindowLongPtrW(hwnd, GWLP_USERDATA) } as *mut PreviewWndCtx;
    if ptr.is_null() { return unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }; }
    let ctx = unsafe { &*ptr };
    match msg {
        WM_ERASEBKGND => LRESULT(1),
        WM_MOUSEACTIVATE => LRESULT(MA_NOACTIVATE as isize),
        WM_LBUTTONDOWN => {
            let (x, y) = ((lparam.0 & 0xFFFF) as i16 as i32, ((lparam.0 >> 16) & 0xFFFF) as i16 as i32);
            if ctx.toggle_rect.contains(x, y) {
                unsafe { let _ = PostMessageW(Some(ctx.hud_hwnd), WM_APP_PREVIEW_TOGGLE, WPARAM(0), LPARAM(0)); }
            }
            LRESULT(0)
        }
        WM_MOUSEWHEEL => {
            let delta = ((wparam.0 >> 16) & 0xFFFF) as i16;
            unsafe { let _ = PostMessageW(Some(ctx.hud_hwnd), WM_APP_PREVIEW_WHEEL, WPARAM(delta as i32 as usize), LPARAM(0)); }
            LRESULT(0)
        }
        WM_PAINT => {
            let mut ps = PAINTSTRUCT::default();
            let hdc = unsafe { BeginPaint(hwnd, &mut ps) };
            let mut rc = RECT::default();
            unsafe {
                let _ = GetClientRect(hwnd, &mut rc);
                let _ = BitBlt(hdc, 0, 0, rc.right - rc.left, rc.bottom - rc.top, Some(ctx.mem_dc), 0, 0, SRCCOPY);
                let _ = EndPaint(hwnd, &ps);
            }
            LRESULT(0)
        }
        _ => unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) },
    }
}
