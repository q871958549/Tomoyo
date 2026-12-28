//! Atomic `UpdateLayeredWindow` pin compositor (zero resize-before-paint tear, dual-speed
//! resampling with 120ms HQ refine, char-level OCR overlay, floating Copy|Translate pill).

#![cfg(windows)]

use crate::annotate::AnnotColor;
use crate::export::{copy_bgra_to_clipboard, copy_text_to_clipboard, handoff_to_ocr_or_translate};
use crate::export_handoff::{run_offline_ocr_boxes, run_offline_ocr_copy_text};
use crate::overlay_icons::{fill_rounded_rect_aa, stroke_rounded_rect_aa};
use crate::pin_clipboard::handoff_text_to_translator;
use crate::pin_ocr_select::{paint_ocr_overlay_f32, parse_ocr_boxes_json};
use crate::pin_resample::{
    draw_pin_border, draw_pin_crop_rect, draw_pin_scrollbars_f32, draw_pixel_grid_f32,
    extract_bgra_subrect, format_color, parse_color_literal_rgb, resample_viewport_bgra,
    sample_pixel_rgb, ColorCopyFormat, PixelFilterMode,
};
use crate::pin_view::screen_to_image_f32;
use crate::pin_window::{PinState, TIMER_FRAME_FLUSH};
use crate::screen::ScreenRect;
use std::ffi::c_void;
use std::time::{Duration, Instant};
use tomoyo_core::dwrite::{draw_text, DWriteAlign};
use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::{COLORREF, HWND, POINT, RECT, SIZE};
use windows::Win32::Graphics::Gdi::{
    CreateCompatibleDC, CreateDIBSection, DeleteDC, DeleteObject, SelectObject, AC_SRC_ALPHA,
    AC_SRC_OVER, BITMAPINFO, BITMAPINFOHEADER, BI_RGB, BLENDFUNCTION, DIB_RGB_COLORS, HBITMAP,
    HDC,
};
use windows::Win32::UI::Shell::ShellExecuteW;
use windows::Win32::UI::WindowsAndMessaging::{
    KillTimer, SetTimer, SetWindowPos, SWP_NOACTIVATE, SWP_NOREDRAW, SWP_NOSIZE, SWP_NOZORDER,
};
use windows::Win32::UI::WindowsAndMessaging::{UpdateLayeredWindow, SW_SHOW, ULW_ALPHA};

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
    key: Option<CacheKey>,
    base: Vec<u8>,
}

impl Default for PinRenderCache {
    fn default() -> Self {
        Self { mem_dc: HDC::default(), dib_bmp: HBITMAP::default(), dib_bits: std::ptr::null_mut(), dib_w: 0, dib_h: 0, key: None, base: Vec::new() }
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
            true
        }
    }
}

fn filter_id(m: PixelFilterMode) -> u8 {
    match m { PixelFilterMode::Auto => 0, PixelFilterMode::Nearest => 1, PixelFilterMode::Smooth => 2 }
}

impl PinState {
    fn blend_fn(&self) -> BLENDFUNCTION {
        let alpha = ((self.opacity_pct as u16 * 255) / 100).clamp(50, 255) as u8;
        BLENDFUNCTION { BlendOp: AC_SRC_OVER as u8, BlendFlags: 0, SourceConstantAlpha: alpha, AlphaFormat: AC_SRC_ALPHA as u8 }
    }

    pub(crate) fn move_layered_only(&self, hwnd: HWND) {
        unsafe {
            let _ = SetWindowPos(
                hwnd, None, self.win_x, self.win_y, 0, 0,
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

    pub(crate) fn copy_primary(&mut self, hwnd: HWND) {
        if self.ocr.has_selection()
            && let Some((txt, has_tabs)) = self.ocr.extract_selected_text()
        {
            copy_text_to_clipboard(&txt);
            let n = txt.chars().count();
            self.trigger_copy_flash(hwnd);
            self.show_toast(hwnd, if has_tabs { format!("✓ 已复制 {n} 字（含表格制表符）") } else { format!("✓ 已复制 {n} 字") });
            return;
        }
        if let Some(txt) = self.source_text.clone() {
            copy_text_to_clipboard(&txt);
            self.trigger_copy_flash(hwnd);
            self.show_toast(hwnd, format!("✓ 已复制 {} 字", txt.chars().count()));
        } else {
            self.copy_full_image(hwnd);
        }
    }

    pub(crate) fn copy_full_image(&mut self, hwnd: HWND) {
        if copy_bgra_to_clipboard(self.img_w, self.img_h, &self.bgra).is_ok() {
            self.trigger_copy_flash(hwnd);
            self.show_toast(hwnd, format!("✓ 已复制原图 {}×{}", self.img_w, self.img_h));
        } else { self.show_toast(hwnd, "复制图片失败"); }
    }

    pub(crate) fn copy_current_view(&mut self, hwnd: HWND) {
        let (cw, ch) = (self.win_w.max(1), self.win_h.max(1));
        let mut buf = vec![0u8; (cw as usize) * (ch as usize) * 4];
        resample_viewport_bgra(&self.bgra, self.img_w, self.img_h, self.view_x, self.view_y, self.scale, &mut buf, cw, ch, self.filter_mode, false);
        if copy_bgra_to_clipboard(cw as u32, ch as u32, &buf).is_ok() {
            self.trigger_copy_flash(hwnd);
            self.show_toast(hwnd, format!("✓ 已复制视野 {cw}×{ch}"));
        } else { self.show_toast(hwnd, "复制视野失败"); }
    }

    pub(crate) fn copy_crop_rect(&mut self, hwnd: HWND, rect: ScreenRect) {
        let (ix0, iy0) = screen_to_image_f32(rect.x, rect.y, self.scale, self.view_x, self.view_y);
        let (ix1, iy1) = screen_to_image_f32(rect.right(), rect.bottom(), self.scale, self.view_x, self.view_y);
        let src_r = ScreenRect { x: ix0.min(ix1), y: iy0.min(iy1), w: (ix1 - ix0).abs().max(1), h: (iy1 - iy0).abs().max(1) };
        if let Some((w, h, sub)) = extract_bgra_subrect(&self.bgra, self.img_w, self.img_h, src_r) {
            if copy_bgra_to_clipboard(w, h, &sub).is_ok() {
                self.trigger_copy_flash(hwnd);
                self.show_toast(hwnd, format!("✓ 已复制局部 {w}×{h}"));
            } else { self.show_toast(hwnd, "复制局部失败"); }
        }
    }

    pub(crate) fn copy_color_at_cursor(&mut self, hwnd: HWND, cycle_fmt: bool) {
        if cycle_fmt { self.color_fmt = self.color_fmt.next(); }
        let rgb = self.source_text.as_deref().and_then(parse_color_literal_rgb).or_else(|| {
            let (px, py) = self.hover_pt.unwrap_or((self.win_w / 2, self.win_h / 2));
            let (ix, iy) = screen_to_image_f32(px, py, self.scale, self.view_x, self.view_y);
            sample_pixel_rgb(&self.bgra, self.img_w, self.img_h, ix, iy)
        });
        if let Some((r, g, b)) = rgb {
            let txt = format_color(r, g, b, self.color_fmt);
            copy_text_to_clipboard(&txt);
            self.trigger_copy_flash(hwnd);
            self.show_toast(hwnd, format!("✓ 已复制 {txt}"));
        }
    }

    pub(crate) fn start_auto_bg_ocr(&mut self, hwnd: HWND) {
        if self.source_text.is_some() || self.ocr_rx.is_some() || !self.ocr.boxes.is_empty() { return; }
        let (tx, rx) = std::sync::mpsc::channel();
        let (w, h, bgra) = (self.img_w, self.img_h, self.bgra.clone());
        std::thread::spawn(move || { let _ = tx.send(run_offline_ocr_boxes(w, h, &bgra)); });
        self.ocr_silent_load = true;
        self.ocr_rx = Some(rx);
        self.ensure_ui_timer(hwnd);
    }

    pub(crate) fn toggle_live_ocr(&mut self, hwnd: HWND) {
        if self.ocr.active {
            self.ocr.active = false;
            self.ocr.clear_selection();
            self.ocr_hovered = None;
            self.show_toast(hwnd, "已切回拖动模式");
            return;
        }
        if !self.ocr.boxes.is_empty() {
            self.ocr.active = true;
            self.show_toast(hwnd, "划选模式已开启 · 再按 T/Esc 退出");
            return;
        }
        if self.ocr_rx.is_some() { self.ocr_silent_load = false; self.show_toast(hwnd, "正在识别文字…"); return; }
        let (tx, rx) = std::sync::mpsc::channel();
        let (w, h, bgra) = (self.img_w, self.img_h, self.bgra.clone());
        std::thread::spawn(move || { let _ = tx.send(run_offline_ocr_boxes(w, h, &bgra)); });
        self.ocr_silent_load = false;
        self.ocr_rx = Some(rx);
        self.ensure_ui_timer(hwnd);
        self.show_toast(hwnd, "正在识别图中文字…");
    }

    pub(crate) fn start_silent_ocr(&mut self, hwnd: HWND) {
        if self.silent_ocr_rx.is_some() { self.show_toast(hwnd, "正在静默识别…"); return; }
        if !self.ocr.full_text.is_empty() {
            copy_text_to_clipboard(&self.ocr.full_text);
            self.trigger_copy_flash(hwnd);
            self.show_toast(hwnd, format!("✓ 已识别并复制 {} 字", self.ocr.full_text.chars().count()));
            return;
        }
        let (tx, rx) = std::sync::mpsc::channel();
        let (w, h, bgra) = (self.img_w, self.img_h, self.bgra.clone());
        std::thread::spawn(move || { let _ = tx.send(run_offline_ocr_copy_text(w, h, &bgra)); });
        self.silent_ocr_rx = Some(rx);
        self.ensure_ui_timer(hwnd);
        self.show_toast(hwnd, "正在静默识别文字…");
    }

    pub(crate) fn start_async_translate(&mut self, hwnd: HWND) {
        if self.ocr.has_selection() && let Some((txt, _)) = self.ocr.extract_selected_text() {
            handoff_text_to_translator(&txt);
            return;
        }
        if let Some(txt) = &self.source_text { handoff_text_to_translator(txt); return; }
        if !self.ocr.full_text.is_empty() { handoff_text_to_translator(&self.ocr.full_text); return; }
        let (w, h, bgra) = (self.img_w, self.img_h, self.bgra.clone());
        std::thread::spawn(move || { let _ = handoff_to_ocr_or_translate(w, h, &bgra, true); });
        self.show_toast(hwnd, "正在识别并打开翻译…");
    }

    pub(crate) fn open_link_or_copy(&mut self, hwnd: HWND, target: &str) {
        if target.starts_with("http://") || target.starts_with("https://") {
            let wide: Vec<u16> = target.encode_utf16().chain(std::iter::once(0)).collect();
            unsafe { ShellExecuteW(None, w!("open"), PCWSTR(wide.as_ptr()), None, None, SW_SHOW); }
            self.show_toast(hwnd, "已打开链接");
        } else {
            let _ = tomoyo_core::reveal_file_in_file_manager(target);
            copy_text_to_clipboard(target);
            self.show_toast(hwnd, "已定位并复制路径");
        }
    }

    pub(crate) fn poll_async_and_toast(&mut self, hwnd: HWND) {
        let now = Instant::now();
        let mut need_present = false;
        let mut force_hq = false;
        if let Some(rx) = self.ocr_rx.take() {
            match rx.try_recv() {
                Ok(Ok(val)) => {
                    self.ocr = parse_ocr_boxes_json(&val);
                    if !self.ocr_silent_load {
                        if !self.ocr.boxes.is_empty() {
                            self.ocr.active = true;
                            self.show_toast(hwnd, "划选模式已开启 · 可直接拖选文字（再按 T/Esc 退出）");
                        } else {
                            self.show_toast(hwnd, if self.ocr.full_text.is_empty() { "未检测到文字" } else { "引擎未返回词框" });
                        }
                    }
                    need_present = true;
                }
                Ok(Err(e)) => if !self.ocr_silent_load { self.show_toast(hwnd, format!("识别失败: {e}")); need_present = true; },
                Err(std::sync::mpsc::TryRecvError::Empty) => self.ocr_rx = Some(rx),
                Err(std::sync::mpsc::TryRecvError::Disconnected) => {}
            }
        }
        if let Some(rx) = self.silent_ocr_rx.take() {
            match rx.try_recv() {
                Ok(Ok(0)) => { self.show_toast(hwnd, "未识别到文字"); need_present = true; }
                Ok(Ok(n)) => { self.trigger_copy_flash(hwnd); self.show_toast(hwnd, format!("✓ 已识别并复制 {n} 字")); need_present = true; }
                Ok(Err(e)) => { self.show_toast(hwnd, format!("识别失败: {e}")); need_present = true; }
                Err(std::sync::mpsc::TryRecvError::Empty) => self.silent_ocr_rx = Some(rx),
                Err(std::sync::mpsc::TryRecvError::Disconnected) => {}
            }
        }
        if let Some(t) = self.hq_refine_at && now >= t {
            self.hq_refine_at = None;
            need_present = true;
            force_hq = true;
        }
        if let Some(u) = self.toast_until {
            if now >= u { self.toast_until = None; self.toast_text.clear(); need_present = true; }
            else if u.saturating_duration_since(now).as_millis() <= 260 { need_present = true; }
        }
        if let Some(u) = self.copy_flash_until && now >= u { self.copy_flash_until = None; need_present = true; }
        if need_present { self.present_layered(hwnd, !force_hq && self.hq_refine_at.is_some()); }
        self.stop_ui_timer_if_idle(hwnd);
    }

    pub(crate) fn present_layered(&mut self, hwnd: HWND, fast_interactive: bool) {
        let (cw, ch) = (self.win_w.max(1), self.win_h.max(1));
        if !self.render_cache.ensure_dib(cw, ch) { return; }
        let draw_scale = if self.mini_thumb.is_some() {
            (cw as f32 / self.img_w.max(1) as f32).min(ch as f32 / self.img_h.max(1) as f32).max(0.05)
        } else { self.scale };
        let (vx, vy) = if self.mini_thumb.is_some() { (0.0f32, 0.0f32) } else { (self.view_x, self.view_y) };
        let need_grid = self.mini_thumb.is_none() && self.show_pixel_grid && draw_scale >= 4.0;
        let key = CacheKey { cw, ch, vx_q: (vx * 16.0).round() as i32, vy_q: (vy * 16.0).round() as i32, scale_bits: draw_scale.to_bits(), filter: filter_id(self.filter_mode), grid: need_grid, fast: fast_interactive };
        let needed = (cw as usize) * (ch as usize) * 4;
        if self.render_cache.key != Some(key) || self.render_cache.base.len() != needed {
            self.render_cache.base.resize(needed, 0);
            resample_viewport_bgra(&self.bgra, self.img_w, self.img_h, vx, vy, draw_scale, &mut self.render_cache.base, cw, ch, self.filter_mode, fast_interactive);
            if need_grid { draw_pixel_grid_f32(&mut self.render_cache.base, cw, ch, draw_scale, vx, vy); }
            self.render_cache.key = Some(key);
        }
        let buf = unsafe { std::slice::from_raw_parts_mut(self.render_cache.dib_bits, needed) };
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
        let border_rgb = if self.copy_flash_until.is_some_and(|t| now < t) { (34, 197, 94) }
            else if self.click_through { (139, 92, 246) }
            else if self.ocr.active { (16, 185, 129) }
            else { (59, 130, 246) };
        draw_pin_border(buf, cw, ch, border_rgb);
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
        let (pt_dst, sz, pt_src, blend) = (POINT { x: self.win_x, y: self.win_y }, SIZE { cx: cw, cy: ch }, POINT { x: 0, y: 0 }, self.blend_fn());
        unsafe { let _ = UpdateLayeredWindow(hwnd, None, Some(&pt_dst), Some(&sz), Some(self.render_cache.mem_dc), Some(&pt_src), COLORREF(0), Some(&blend), ULW_ALPHA); }
        self.last_present_at = Some(Instant::now());
        self.present_dirty = false;
    }
}
