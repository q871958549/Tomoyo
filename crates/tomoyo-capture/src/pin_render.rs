//! Atomic `UpdateLayeredWindow` pin compositor with premultiplied-alpha soft shadow gutter,
//! dual-speed resampling + 120ms HQ refine, OCR overlay & floating Copy|Translate pill.

#![cfg(windows)]

use crate::annotate::AnnotColor;
use crate::overlay_icons::{fill_rounded_rect_aa, stroke_rounded_rect_aa};
use crate::pin_ocr_select::paint_ocr_overlay_f32;
use crate::pin_resample::{
    draw_pin_crop_rect, draw_pin_scrollbars_f32, draw_pixel_grid_f32, format_color,
    resample_viewport_bgra, sample_pixel_rgb, ColorCopyFormat, PixelFilterMode,
};
use crate::pin_view::screen_to_image_f32;
use crate::pin_window::{PinState, TIMER_FRAME_FLUSH};
use crate::screen::ScreenRect;
use std::ffi::c_void;
use std::time::{Duration, Instant};
use tomoyo_core::dwrite::{draw_text, DWriteAlign};
use windows::Win32::Foundation::{COLORREF, HWND, POINT, RECT, SIZE};
use windows::Win32::Graphics::Gdi::{
    CreateCompatibleDC, CreateDIBSection, DeleteDC, DeleteObject, SelectObject, AC_SRC_ALPHA,
    AC_SRC_OVER, BITMAPINFO, BITMAPINFOHEADER, BI_RGB, BLENDFUNCTION, DIB_RGB_COLORS, HBITMAP,
    HDC,
};
use windows::Win32::UI::WindowsAndMessaging::{
    KillTimer, SetTimer, SetWindowPos, UpdateLayeredWindow, SWP_NOACTIVATE, SWP_NOREDRAW,
    SWP_NOSIZE, SWP_NOZORDER, ULW_ALPHA,
};

pub(crate) const PIN_SHADOW_PAD: i32 = 6;

#[derive(Clone, Copy, PartialEq, Eq)]
struct CacheKey {
    cw: i32,
    ch: i32,
    vx_q: i32,
    vy_q: i32,
    scale_bits: u32,
    filter: u8,
    grid: bool,
    fast: bool,
}

pub(crate) struct PinRenderCache {
    mem_dc: HDC,
    dib_bmp: HBITMAP,
    dib_bits: *mut u8,
    dib_w: i32,
    dib_h: i32,
    shadow_key: (i32, i32),
    key: Option<CacheKey>,
    base: Vec<u8>,
    frame: Vec<u8>,
}

impl Default for PinRenderCache {
    fn default() -> Self {
        Self {
            mem_dc: HDC::default(), dib_bmp: HBITMAP::default(), dib_bits: std::ptr::null_mut(),
            dib_w: 0, dib_h: 0, shadow_key: (0, 0), key: None, base: Vec::new(), frame: Vec::new(),
        }
    }
}

impl Drop for PinRenderCache {
    fn drop(&mut self) {
        unsafe {
            if !self.dib_bmp.is_invalid() { let _ = DeleteObject(self.dib_bmp.into()); }
            if !self.mem_dc.is_invalid() { let _ = DeleteDC(self.mem_dc); }
        }
    }
}

impl PinRenderCache {
    fn ensure_dib(&mut self, w: i32, h: i32) -> bool {
        if self.dib_w == w && self.dib_h == h && !self.dib_bits.is_null() && !self.mem_dc.is_invalid() {
            return true;
        }
        unsafe {
            if self.mem_dc.is_invalid() {
                self.mem_dc = CreateCompatibleDC(None);
                if self.mem_dc.is_invalid() { return false; }
            }
            let bmi = BITMAPINFO {
                bmiHeader: BITMAPINFOHEADER {
                    biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                    biWidth: w, biHeight: -h, biPlanes: 1, biBitCount: 32, biCompression: BI_RGB.0,
                    ..Default::default()
                },
                ..Default::default()
            };
            let mut bits: *mut c_void = std::ptr::null_mut();
            let Ok(bmp) = CreateDIBSection(Some(self.mem_dc), &bmi, DIB_RGB_COLORS, &mut bits, None, 0) else {
                return false;
            };
            if bmp.is_invalid() || bits.is_null() { return false; }
            let _ = SelectObject(self.mem_dc, bmp.into());
            if !self.dib_bmp.is_invalid() { let _ = DeleteObject(self.dib_bmp.into()); }
            self.dib_bmp = bmp;
            self.dib_bits = bits as *mut u8;
            self.dib_w = w;
            self.dib_h = h;
            self.shadow_key = (0, 0);
            true
        }
    }
}

fn filter_id(m: PixelFilterMode) -> u8 {
    match m { PixelFilterMode::Auto => 0, PixelFilterMode::Nearest => 1, PixelFilterMode::Smooth => 2 }
}

fn paint_shadow_gutter(dib: &mut [u8], dib_w: i32, dib_h: i32, cw: i32, ch: i32) {
    let pad = PIN_SHADOW_PAD;
    let (x0, y0, x1, y1) = (pad, pad, pad + cw, pad + ch);
    dib.fill(0);
    for y in 0..dib_h {
        let row = &mut dib[(y as usize) * (dib_w as usize) * 4..((y + 1) as usize) * (dib_w as usize) * 4];
        for (x, px) in (0..dib_w).zip(row.as_chunks_mut::<4>().0.iter_mut()) {
            if x >= x0 && x < x1 && y >= y0 && y < y1 {
                continue;
            }
            // Crisp 1px dark contrast halo right around content so white screenshots separate on white pages.
            let on_ring = x >= x0 - 1 && x <= x1 && y >= y0 - 1 && y <= y1
                && (x == x0 - 1 || x == x1 || y == y0 - 1 || y == y1);
            if on_ring {
                let a = 174u32; // ~0.68 alpha on slate-900 (15, 23, 42) premultiplied BGRA
                *px = [((42 * a) / 255) as u8, ((23 * a) / 255) as u8, ((15 * a) / 255) as u8, a as u8];
                continue;
            }
            let sy = y - 2; // subtle +2px drop offset
            let dx = if x < x0 { x0 - x } else if x >= x1 { x - (x1 - 1) } else { 0 };
            let dy = if sy < y0 { y0 - sy } else if sy >= y1 { sy - (y1 - 1) } else { 0 };
            let dist = ((dx * dx + dy * dy) as f32).sqrt();
            if dist <= pad as f32 {
                let t = (1.0 - dist / pad as f32).clamp(0.0, 1.0);
                let a = (t * t * 56.0).round() as u8;
                *px = [0, 0, 0, a];
            }
        }
    }
}

fn draw_inner_pin_frame(buf: &mut [u8], cw: i32, ch: i32, rgb: (u8, u8, u8), preserve_top_accent: bool) {
    if cw < 3 || ch < 3 {
        return;
    }
    let y_start = if preserve_top_accent { 3 } else { 0 };
    for x in 0..cw {
        if !preserve_top_accent {
            let top = (x as usize) * 4;
            buf[top..top + 3].copy_from_slice(&[rgb.2, rgb.1, rgb.0]);
        }
        let bot = (((ch - 1) as usize) * (cw as usize) + (x as usize)) * 4;
        buf[bot..bot + 3].copy_from_slice(&[rgb.2, rgb.1, rgb.0]);
    }
    for y in y_start..ch {
        let l = ((y as usize) * (cw as usize)) * 4;
        let r = l + ((cw - 1) as usize) * 4;
        buf[l..l + 3].copy_from_slice(&[rgb.2, rgb.1, rgb.0]);
        buf[r..r + 3].copy_from_slice(&[rgb.2, rgb.1, rgb.0]);
    }
}

impl PinState {
    fn blend_fn(&self) -> BLENDFUNCTION {
        let alpha = ((self.opacity_pct as u16 * 255) / 100).clamp(50, 255) as u8;
        BLENDFUNCTION { BlendOp: AC_SRC_OVER as u8, BlendFlags: 0, SourceConstantAlpha: alpha, AlphaFormat: AC_SRC_ALPHA as u8 }
    }

    pub(crate) fn move_layered_only(&self, hwnd: HWND) {
        unsafe {
            let _ = SetWindowPos(
                hwnd, None, self.win_x - PIN_SHADOW_PAD, self.win_y - PIN_SHADOW_PAD, 0, 0,
                SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_NOREDRAW,
            );
        }
    }

    pub(crate) fn request_present(&mut self, hwnd: HWND, fast_interactive: bool) {
        if self.last_present_at.is_none_or(|t| t.elapsed() >= Duration::from_millis(16)) {
            self.present_layered(hwnd, fast_interactive);
        } else {
            self.present_dirty = true;
            self.present_dirty_fast = fast_interactive;
            unsafe { let _ = SetTimer(Some(hwnd), TIMER_FRAME_FLUSH, 16, None); }
        }
    }

    pub(crate) fn flush_pending_present(&mut self, hwnd: HWND) {
        unsafe { let _ = KillTimer(Some(hwnd), TIMER_FRAME_FLUSH); }
        if self.present_dirty {
            self.present_layered(hwnd, self.present_dirty_fast);
        }
    }

    pub(crate) fn apply_opacity_layered(&self, hwnd: HWND) {
        let blend = self.blend_fn();
        unsafe { let _ = UpdateLayeredWindow(hwnd, None, None, None, None, None, COLORREF(0), Some(&blend), ULW_ALPHA); }
    }

    pub(crate) fn schedule_hq_refine(&mut self, hwnd: HWND) {
        self.hq_refine_at = Some(Instant::now() + Duration::from_millis(120));
        self.ensure_ui_timer(hwnd);
    }

    pub(crate) fn show_toast(&mut self, hwnd: HWND, msg: impl Into<String>) {
        self.toast_text = msg.into();
        self.toast_until = Some(Instant::now() + Duration::from_millis(880));
        self.ensure_ui_timer(hwnd);
        self.present_layered(hwnd, self.hq_refine_at.is_some());
    }

    pub(crate) fn show_toast_throttled(&mut self, hwnd: HWND, msg: impl Into<String>) {
        self.toast_text = msg.into();
        self.toast_until = Some(Instant::now() + Duration::from_millis(880));
        self.ensure_ui_timer(hwnd);
        self.request_present(hwnd, self.hq_refine_at.is_some());
    }

    pub(crate) fn trigger_copy_flash(&mut self, hwnd: HWND) {
        self.copy_flash_until = Some(Instant::now() + Duration::from_millis(320));
        self.ensure_ui_timer(hwnd);
    }

    pub(crate) fn present_layered(&mut self, hwnd: HWND, fast_interactive: bool) {
        let (cw, ch) = (self.win_w.max(1), self.win_h.max(1));
        let (dib_w, dib_h) = (cw + PIN_SHADOW_PAD * 2, ch + PIN_SHADOW_PAD * 2);
        if !self.render_cache.ensure_dib(dib_w, dib_h) { return; }
        let draw_scale = if self.mini_thumb.is_some() {
            (cw as f32 / self.img_w.max(1) as f32).min(ch as f32 / self.img_h.max(1) as f32).max(0.05)
        } else { self.scale };
        let (vx, vy) = if self.mini_thumb.is_some() { (0.0f32, 0.0f32) } else { (self.view_x, self.view_y) };
        let need_grid = self.mini_thumb.is_none() && self.show_pixel_grid && draw_scale >= 4.0;
        let key = CacheKey {
            cw, ch, vx_q: (vx * 16.0).round() as i32, vy_q: (vy * 16.0).round() as i32,
            scale_bits: draw_scale.to_bits(), filter: filter_id(self.filter_mode), grid: need_grid, fast: fast_interactive,
        };
        let frame_bytes = (cw as usize) * (ch as usize) * 4;
        if self.render_cache.key != Some(key) || self.render_cache.base.len() != frame_bytes {
            self.render_cache.base.resize(frame_bytes, 0);
            resample_viewport_bgra(&self.bgra, self.img_w, self.img_h, vx, vy, draw_scale, &mut self.render_cache.base, cw, ch, self.filter_mode, fast_interactive);
            if need_grid { draw_pixel_grid_f32(&mut self.render_cache.base, cw, ch, draw_scale, vx, vy); }
            self.render_cache.key = Some(key);
        }
        self.render_cache.frame.resize(frame_bytes, 0);
        let buf = &mut self.render_cache.frame;
        buf.copy_from_slice(&self.render_cache.base);
        if self.mini_thumb.is_none() {
            paint_ocr_overlay_f32(buf, cw, ch, draw_scale, vx, vy, &self.ocr, self.ocr_hovered);
            if let Some((bg, cp, tr)) = self.ocr.action_pill_rects(cw, ch, draw_scale, vx, vy) {
                fill_rounded_rect_aa(buf, cw, ch, bg, 6.0, AnnotColor(15, 23, 42), 0.90);
                stroke_rounded_rect_aa(buf, cw, ch, bg, 6.0, 1.0, AnnotColor(71, 85, 105), 0.7);
                if self.pill_hovered == Some(0) { fill_rounded_rect_aa(buf, cw, ch, cp, 4.0, AnnotColor(37, 99, 235), 0.85); }
                if self.pill_hovered == Some(1) { fill_rounded_rect_aa(buf, cw, ch, tr, 4.0, AnnotColor(37, 99, 235), 0.85); }
                if let Some(ref f) = self.font {
                    draw_text(buf, cw, ch, f, (248, 250, 252), "复制", RECT { left: cp.x, top: cp.y, right: cp.right(), bottom: cp.bottom() }, DWriteAlign::Center);
                    draw_text(buf, cw, ch, f, (248, 250, 252), "翻译", RECT { left: tr.x, top: tr.y, right: tr.right(), bottom: tr.bottom() }, DWriteAlign::Center);
                }
            }
            if let Some(crop) = self.crop_rect { draw_pin_crop_rect(buf, cw, ch, crop); }
            draw_pin_scrollbars_f32(buf, cw, ch, self.img_w, self.img_h, draw_scale, vx, vy);
        }
        let now = Instant::now();
        let copy_flash = self.copy_flash_until.is_some_and(|t| now < t);
        let state_active = copy_flash || self.click_through || self.ocr.active;
        let border_rgb = if copy_flash { (34, 197, 94) }
            else if self.click_through { (139, 92, 246) }
            else if self.ocr.active { (16, 185, 129) }
            else if self.source_text.is_some() { (228, 228, 231) }
            else { (59, 130, 246) };
        let preserve_top = self.source_text.is_some() && !state_active && self.mini_thumb.is_none();
        draw_inner_pin_frame(buf, cw, ch, border_rgb, preserve_top);
        if self.mini_thumb.is_none() && draw_scale >= 4.0 && cw >= 168 && ch >= 52 && let Some((px, py)) = self.hover_pt {
            let (ix, iy) = screen_to_image_f32(px, py, draw_scale, vx, vy);
            if let Some((r, g, b)) = sample_pixel_rgb(&self.bgra, self.img_w, self.img_h, ix, iy) {
                let lbl = format!("({ix},{iy}) {}", format_color(r, g, b, ColorCopyFormat::Hex));
                let pr = ScreenRect { x: 8, y: ch - 30, w: 146.min(cw - 16), h: 22 };
                fill_rounded_rect_aa(buf, cw, ch, pr, 6.0, AnnotColor(15, 23, 42), 0.82);
                stroke_rounded_rect_aa(buf, cw, ch, pr, 6.0, 1.0, AnnotColor(71, 85, 105), 0.65);
                if let Some(ref f) = self.font { draw_text(buf, cw, ch, f, (241, 245, 249), &lbl, RECT { left: pr.x + 6, top: pr.y, right: pr.right() - 6, bottom: pr.bottom() }, DWriteAlign::Center); }
            }
        }
        if let Some(u) = self.toast_until && !self.toast_text.is_empty() && now < u {
            let alpha = (u.saturating_duration_since(now).as_millis() as f32 / 260.0).clamp(0.0, 1.0);
            let tw = ((self.toast_text.chars().count() as i32) * 11 + 28).clamp(76, (cw - 16).max(60));
            let th = 26;
            let tr = ScreenRect { x: ((cw - tw) / 2).max(4), y: (if ch >= 80 { ch - th - 12 } else { (ch - th) / 2 }).max(4), w: tw.min(cw - 8).max(40), h: th };
            fill_rounded_rect_aa(buf, cw, ch, tr, 8.0, AnnotColor(15, 23, 42), 0.88 * alpha);
            stroke_rounded_rect_aa(buf, cw, ch, tr, 8.0, 1.0, AnnotColor(100, 116, 139), 0.5 * alpha);
            if let Some(ref f) = self.font { draw_text(buf, cw, ch, f, (248, 250, 252), &self.toast_text, RECT { left: tr.x + 6, top: tr.y, right: tr.right() - 6, bottom: tr.bottom() }, DWriteAlign::Center); }
        }
        for px in buf.as_chunks_mut::<4>().0 { px[3] = 255; }
        let dib_bytes = (dib_w as usize) * (dib_h as usize) * 4;
        let dib = unsafe { std::slice::from_raw_parts_mut(self.render_cache.dib_bits, dib_bytes) };
        if self.render_cache.shadow_key != (cw, ch) {
            paint_shadow_gutter(dib, dib_w, dib_h, cw, ch);
            self.render_cache.shadow_key = (cw, ch);
        }
        let src_row_bytes = (cw as usize) * 4;
        let dst_stride = (dib_w as usize) * 4;
        let pad_x = (PIN_SHADOW_PAD as usize) * 4;
        for y in 0..(ch as usize) {
            let src = &buf[y * src_row_bytes..(y + 1) * src_row_bytes];
            let dst_off = (y + PIN_SHADOW_PAD as usize) * dst_stride + pad_x;
            dib[dst_off..dst_off + src_row_bytes].copy_from_slice(src);
        }
        let pt_dst = POINT { x: self.win_x - PIN_SHADOW_PAD, y: self.win_y - PIN_SHADOW_PAD };
        let (sz, pt_src, blend) = (SIZE { cx: dib_w, cy: dib_h }, POINT { x: 0, y: 0 }, self.blend_fn());
        unsafe { let _ = UpdateLayeredWindow(hwnd, None, Some(&pt_dst), Some(&sz), Some(self.render_cache.mem_dc), Some(&pt_src), COLORREF(0), Some(&blend), ULW_ALPHA); }
        self.last_present_at = Some(Instant::now());
        self.present_dirty = false;
    }
}
