//! Reusable GDI DIB screen frame grabber with optional cursor & click-ripple compositing.

#![cfg(windows)]

use std::ffi::c_void;
use std::time::Instant;
use windows::Win32::Graphics::Gdi::{
    BitBlt, CreateCompatibleDC, CreateDIBSection, DeleteDC, DeleteObject, GetDC, ReleaseDC,
    SelectObject, BITMAPINFO, BITMAPINFOHEADER, BI_RGB, CAPTUREBLT, DIB_RGB_COLORS, HBITMAP, HDC,
    HGDIOBJ, SRCCOPY,
};
use windows::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, VK_LBUTTON, VK_RBUTTON};
use windows::Win32::UI::WindowsAndMessaging::{
    DrawIconEx, GetCursorInfo, GetCursorPos, GetIconInfo, CURSORINFO, CURSOR_SHOWING, DI_NORMAL,
    ICONINFO,
};

pub(crate) struct ScreenGrabber {
    screen_dc: HDC,
    mem_dc: HDC,
    dib_bmp: HBITMAP,
    dib_bits: *mut u8,
    old_obj: HGDIOBJ,
    x: i32,
    y: i32,
    w: i32,
    h: i32,
    prev_lbtn: bool,
    prev_rbtn: bool,
    ripples: Vec<(i32, i32, Instant, bool)>,
}

impl ScreenGrabber {
    pub(crate) fn new(x: i32, y: i32, w: i32, h: i32) -> Result<Self, String> {
        unsafe {
            let screen_dc = GetDC(None);
            if screen_dc.is_invalid() {
                return Err("获取屏幕 DC 失败".into());
            }
            let mem_dc = CreateCompatibleDC(Some(screen_dc));
            if mem_dc.is_invalid() {
                let _ = ReleaseDC(None, screen_dc);
                return Err("创建兼容 DC 失败".into());
            }
            let bmi = BITMAPINFO {
                bmiHeader: BITMAPINFOHEADER {
                    biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                    biWidth: w,
                    biHeight: -h, // top-down BGRA
                    biPlanes: 1,
                    biBitCount: 32,
                    biCompression: BI_RGB.0,
                    ..Default::default()
                },
                ..Default::default()
            };
            let mut bits: *mut c_void = std::ptr::null_mut();
            let dib_bmp = match CreateDIBSection(Some(mem_dc), &bmi, DIB_RGB_COLORS, &mut bits, None, 0) {
                Ok(b) if !b.is_invalid() && !bits.is_null() => b,
                _ => {
                    let _ = DeleteDC(mem_dc);
                    let _ = ReleaseDC(None, screen_dc);
                    return Err("创建录屏 DIB 缓冲失败".into());
                }
            };
            let old_obj = SelectObject(mem_dc, dib_bmp.into());
            Ok(Self {
                screen_dc,
                mem_dc,
                dib_bmp,
                dib_bits: bits as *mut u8,
                old_obj,
                x,
                y,
                w,
                h,
                prev_lbtn: false,
                prev_rbtn: false,
                ripples: Vec::with_capacity(4),
            })
        }
    }

    pub(crate) fn grab(&mut self, include_cursor: bool) -> &[u8] {
        unsafe {
            let _ = BitBlt(
                self.mem_dc,
                0,
                0,
                self.w,
                self.h,
                Some(self.screen_dc),
                self.x,
                self.y,
                SRCCOPY | CAPTUREBLT,
            );
            let slice =
                std::slice::from_raw_parts_mut(self.dib_bits, (self.w as usize) * (self.h as usize) * 4);
            if include_cursor {
                self.sample_and_draw_click_ripples(slice);
                draw_cursor_onto_dc(self.mem_dc, self.x, self.y);
            }
            slice
        }
    }

    fn sample_and_draw_click_ripples(&mut self, bgra: &mut [u8]) {
        let now = Instant::now();
        let ldown = unsafe { (GetAsyncKeyState(i32::from(VK_LBUTTON.0)) as u16 & 0x8000) != 0 };
        let rdown = unsafe { (GetAsyncKeyState(i32::from(VK_RBUTTON.0)) as u16 & 0x8000) != 0 };
        if (ldown && !self.prev_lbtn) || (rdown && !self.prev_rbtn) {
            let mut pt = windows::Win32::Foundation::POINT::default();
            if unsafe { GetCursorPos(&mut pt) }.is_ok() {
                let (lx, ly) = (pt.x - self.x, pt.y - self.y);
                if lx >= -24 && lx < self.w + 24 && ly >= -24 && ly < self.h + 24 {
                    self.ripples.push((lx, ly, now, rdown && !self.prev_rbtn));
                }
            }
        }
        self.prev_lbtn = ldown;
        self.prev_rbtn = rdown;
        self.ripples.retain(|&(_, _, t, _)| now.saturating_duration_since(t).as_millis() < 320);
        for &(cx, cy, t, is_right) in &self.ripples {
            let prog = (now.saturating_duration_since(t).as_millis() as f32 / 320.0).clamp(0.0, 1.0);
            let radius = 6.0 + prog * 18.0;
            let alpha = (1.0 - prog) * 0.78;
            let (cr, cg, cb) = if is_right { (245.0, 158.0, 11.0) } else { (37.0, 99.0, 235.0) };
            let r_i = radius.ceil() as i32 + 2;
            let (y0, y1) = ((cy - r_i).max(0), (cy + r_i).min(self.h - 1));
            let (x0, x1) = ((cx - r_i).max(0), (cx + r_i).min(self.w - 1));
            for py in y0..=y1 {
                let dy = (py - cy) as f32;
                for px in x0..=x1 {
                    let dist = ((px - cx) as f32).hypot(dy);
                    let ring = (1.0 - (dist - radius).abs() / 2.2).clamp(0.0, 1.0);
                    let a = ring * alpha;
                    if a > 0.02 {
                        let off = ((py as usize) * (self.w as usize) + (px as usize)) * 4;
                        let inv = 1.0 - a;
                        bgra[off] = (bgra[off] as f32 * inv + cb * a) as u8;
                        bgra[off + 1] = (bgra[off + 1] as f32 * inv + cg * a) as u8;
                        bgra[off + 2] = (bgra[off + 2] as f32 * inv + cr * a) as u8;
                    }
                }
            }
        }
    }
}

impl Drop for ScreenGrabber {
    fn drop(&mut self) {
        unsafe {
            let _ = SelectObject(self.mem_dc, self.old_obj);
            let _ = DeleteObject(self.dib_bmp.into());
            let _ = DeleteDC(self.mem_dc);
            let _ = ReleaseDC(None, self.screen_dc);
        }
    }
}

unsafe fn draw_cursor_onto_dc(dc: HDC, origin_x: i32, origin_y: i32) {
    let mut ci = CURSORINFO {
        cbSize: std::mem::size_of::<CURSORINFO>() as u32,
        ..Default::default()
    };
    if unsafe { GetCursorInfo(&mut ci) }.is_err()
        || (ci.flags.0 & CURSOR_SHOWING.0) == 0
        || ci.hCursor.is_invalid()
    {
        return;
    }
    let mut ii = ICONINFO::default();
    let (hx, hy) = if unsafe { GetIconInfo(ci.hCursor.into(), &mut ii) }.is_ok() {
        let hot = (ii.xHotspot as i32, ii.yHotspot as i32);
        unsafe {
            if !ii.hbmMask.is_invalid() { let _ = DeleteObject(ii.hbmMask.into()); }
            if !ii.hbmColor.is_invalid() { let _ = DeleteObject(ii.hbmColor.into()); }
        }
        hot
    } else {
        (0, 0)
    };
    let dx = ci.ptScreenPos.x - origin_x - hx;
    let dy = ci.ptScreenPos.y - origin_y - hy;
    let _ = unsafe { DrawIconEx(dc, dx, dy, ci.hCursor.into(), 0, 0, 0, None, DI_NORMAL) };
}
