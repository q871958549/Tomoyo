//! Pure-CPU pin window compositor (cached box/nearest resampling, pixel grid, Live-Text
//! OCR overlay, crop marquee, thin scrollbars, state border, fading toast) and async actions.

#![cfg(windows)]

use crate::annotate::AnnotColor;
use crate::export::{copy_bgra_to_clipboard, copy_text_to_clipboard};
use crate::export_handoff::{run_offline_ocr_boxes, run_offline_ocr_copy_text};
use crate::overlay_icons::{fill_rounded_rect_aa, stroke_rounded_rect_aa};
use crate::pin_ocr_select::{paint_ocr_overlay, parse_ocr_boxes_json};
use crate::pin_resample::{
    draw_pin_border, draw_pin_crop_rect, draw_pin_scrollbars, draw_pixel_grid,
    extract_bgra_subrect, format_color, parse_color_literal_rgb, resample_crop_bgra,
    sample_pixel_rgb, ColorCopyFormat, PixelFilterMode,
};
use crate::pin_view::{screen_to_image, visible_source};
use crate::pin_window::PinState;
use crate::screen::ScreenRect;
use std::time::{Duration, Instant};
use tomoyo_core::dwrite::{draw_text, DWriteAlign};
use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::{HWND, RECT};
use windows::Win32::Graphics::Gdi::{
    BeginPaint, EndPaint, InvalidateRect, StretchDIBits, BITMAPINFO, BITMAPINFOHEADER, BI_RGB,
    DIB_RGB_COLORS, PAINTSTRUCT, SRCCOPY,
};
use windows::Win32::UI::Shell::ShellExecuteW;
use windows::Win32::UI::WindowsAndMessaging::{GetClientRect, SW_SHOW};

#[derive(Clone, Copy, PartialEq, Eq, Default)]
struct CacheKey {
    cw: i32,
    ch: i32,
    sx: i32,
    sy: i32,
    sw: i32,
    sh: i32,
    scale_bits: u32,
    filter: u8,
    grid: bool,
}

#[derive(Default)]
pub(crate) struct PinRenderCache {
    key: Option<CacheKey>,
    base: Vec<u8>,
    frame: Vec<u8>,
}

fn filter_id(m: PixelFilterMode) -> u8 {
    match m {
        PixelFilterMode::Auto => 0,
        PixelFilterMode::Nearest => 1,
        PixelFilterMode::Smooth => 2,
    }
}

impl PinState {
    pub(crate) fn show_toast(&mut self, hwnd: HWND, msg: impl Into<String>) {
        self.toast_text = msg.into();
        self.toast_until = Some(Instant::now() + Duration::from_millis(880));
        self.ensure_ui_timer(hwnd);
        unsafe { let _ = InvalidateRect(Some(hwnd), None, false); }
    }

    pub(crate) fn trigger_copy_flash(&mut self, hwnd: HWND) {
        self.copy_flash_until = Some(Instant::now() + Duration::from_millis(320));
        self.ensure_ui_timer(hwnd);
        unsafe { let _ = InvalidateRect(Some(hwnd), None, false); }
    }

    pub(crate) fn copy_primary(&mut self, hwnd: HWND) {
        if self.ocr.active && self.ocr.has_selection()
            && let Some((txt, has_tabs)) = self.ocr.extract_selected_text()
        {
            copy_text_to_clipboard(&txt);
            let count = txt.chars().count();
            self.trigger_copy_flash(hwnd);
            let note = if has_tabs { format!("✓ 已复制 {count} 字（含表格制表符）") } else { format!("✓ 已复制 {count} 字") };
            self.show_toast(hwnd, note);
            return;
        }
        if let Some(txt) = self.source_text.clone() {
            copy_text_to_clipboard(&txt);
            let count = txt.chars().count();
            self.trigger_copy_flash(hwnd);
            self.show_toast(hwnd, format!("✓ 已复制 {count} 字"));
        } else {
            self.copy_full_image(hwnd);
        }
    }

    pub(crate) fn copy_full_image(&mut self, hwnd: HWND) {
        if copy_bgra_to_clipboard(self.img_w, self.img_h, &self.bgra).is_ok() {
            self.trigger_copy_flash(hwnd);
            self.show_toast(hwnd, format!("✓ 已复制原图 {}×{}", self.img_w, self.img_h));
        } else {
            self.show_toast(hwnd, "复制图片失败");
        }
    }

    pub(crate) fn copy_current_view(&mut self, hwnd: HWND) {
        let (cw, ch) = self.client_size_px(hwnd);
        let (sx, sy, sw, sh) = visible_source(self.img_w, self.img_h, self.scale, self.view_x, self.view_y, cw, ch);
        let mut buf = vec![0u8; (cw as usize) * (ch as usize) * 4];
        resample_crop_bgra(&self.bgra, self.img_w, self.img_h, sx, sy, sw, sh, &mut buf, cw, ch, self.scale, self.filter_mode);
        if copy_bgra_to_clipboard(cw as u32, ch as u32, &buf).is_ok() {
            self.trigger_copy_flash(hwnd);
            self.show_toast(hwnd, format!("✓ 已复制视野 {cw}×{ch}"));
        } else {
            self.show_toast(hwnd, "复制视野失败");
        }
    }

    pub(crate) fn copy_crop_rect(&mut self, hwnd: HWND, rect: ScreenRect) {
        let (cw, ch) = self.client_size_px(hwnd);
        let (sx, sy, _, _) = visible_source(self.img_w, self.img_h, self.scale, self.view_x, self.view_y, cw, ch);
        let (ix0, iy0) = screen_to_image(rect.x, rect.y, self.scale, sx, sy);
        let (ix1, iy1) = screen_to_image(rect.right(), rect.bottom(), self.scale, sx, sy);
        let src_r = ScreenRect { x: ix0.min(ix1), y: iy0.min(iy1), w: (ix1 - ix0).abs().max(1), h: (iy1 - iy0).abs().max(1) };
        if let Some((w, h, sub)) = extract_bgra_subrect(&self.bgra, self.img_w, self.img_h, src_r) {
            if copy_bgra_to_clipboard(w, h, &sub).is_ok() {
                self.trigger_copy_flash(hwnd);
                self.show_toast(hwnd, format!("✓ 已复制局部 {w}×{h}"));
            } else {
                self.show_toast(hwnd, "复制局部失败");
            }
        }
    }

    pub(crate) fn copy_color_at_cursor(&mut self, hwnd: HWND, cycle_fmt: bool) {
        if cycle_fmt {
            self.color_fmt = self.color_fmt.next();
        }
        let rgb_opt = self
            .source_text
            .as_deref()
            .and_then(parse_color_literal_rgb)
            .or_else(|| {
                let (cw, ch) = self.client_size_px(hwnd);
                let (sx, sy, _, _) = visible_source(self.img_w, self.img_h, self.scale, self.view_x, self.view_y, cw, ch);
                let (px, py) = self.hover_pt.unwrap_or((cw / 2, ch / 2));
                let (ix, iy) = screen_to_image(px, py, self.scale, sx, sy);
                sample_pixel_rgb(&self.bgra, self.img_w, self.img_h, ix, iy)
            });
        if let Some((r, g, b)) = rgb_opt {
            let txt = format_color(r, g, b, self.color_fmt);
            copy_text_to_clipboard(&txt);
            self.trigger_copy_flash(hwnd);
            self.show_toast(hwnd, format!("✓ 已复制 {txt}"));
        } else {
            self.show_toast(hwnd, "未能采样像素");
        }
    }

    pub(crate) fn toggle_live_ocr(&mut self, hwnd: HWND) {
        if self.source_text.is_some() {
            self.show_toast(hwnd, "文本卡片请直接 Ctrl+C");
            return;
        }
        if self.ocr.active {
            self.ocr.active = false;
            self.ocr.clear_selection();
            self.ocr_hovered = None;
            self.show_toast(hwnd, "已退出原位划词");
            return;
        }
        if !self.ocr.boxes.is_empty() {
            self.ocr.active = true;
            self.show_toast(hwnd, format!("原位划词已开启 · {} 处文字", self.ocr.boxes.len()));
            return;
        }
        if self.ocr_rx.is_some() {
            self.show_toast(hwnd, "正在识别文字…");
            return;
        }
        let (tx, rx) = std::sync::mpsc::channel();
        let (w, h, bgra) = (self.img_w, self.img_h, self.bgra.clone());
        std::thread::spawn(move || { let _ = tx.send(run_offline_ocr_boxes(w, h, &bgra)); });
        self.ocr_rx = Some(rx);
        self.ensure_ui_timer(hwnd);
        self.show_toast(hwnd, "正在识别图中文字…");
    }

    pub(crate) fn start_silent_ocr(&mut self, hwnd: HWND) {
        if self.silent_ocr_rx.is_some() {
            self.show_toast(hwnd, "正在静默识别…");
            return;
        }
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
        let mut dirty = false;
        if let Some(rx) = self.ocr_rx.take() {
            match rx.try_recv() {
                Ok(Ok(val)) => {
                    self.ocr = parse_ocr_boxes_json(&val);
                    if !self.ocr.boxes.is_empty() {
                        self.ocr.active = true;
                        self.show_toast(hwnd, format!("原位划词 · {} 处文字（拖选复制 / Esc 退出）", self.ocr.boxes.len()));
                    } else if !self.ocr.full_text.is_empty() {
                        copy_text_to_clipboard(&self.ocr.full_text);
                        self.show_toast(hwnd, format!("引擎未返回词框 · 已复制 {} 字", self.ocr.full_text.chars().count()));
                    } else {
                        self.show_toast(hwnd, "未检测到可选择文字");
                    }
                    dirty = true;
                }
                Ok(Err(e)) => {
                    self.show_toast(hwnd, format!("识别失败: {e}"));
                    dirty = true;
                }
                Err(std::sync::mpsc::TryRecvError::Empty) => self.ocr_rx = Some(rx),
                Err(std::sync::mpsc::TryRecvError::Disconnected) => {}
            }
        }
        if let Some(rx) = self.silent_ocr_rx.take() {
            match rx.try_recv() {
                Ok(Ok(0)) => { self.show_toast(hwnd, "未识别到文字"); dirty = true; }
                Ok(Ok(n)) => {
                    self.trigger_copy_flash(hwnd);
                    self.show_toast(hwnd, format!("✓ 已识别并复制 {n} 字"));
                    dirty = true;
                }
                Ok(Err(e)) => { self.show_toast(hwnd, format!("识别失败: {e}")); dirty = true; }
                Err(std::sync::mpsc::TryRecvError::Empty) => self.silent_ocr_rx = Some(rx),
                Err(std::sync::mpsc::TryRecvError::Disconnected) => {}
            }
        }
        let now = Instant::now();
        if let Some(u) = self.toast_until {
            if now >= u {
                self.toast_until = None;
                self.toast_text.clear();
            }
            dirty = true;
        }
        if let Some(u) = self.copy_flash_until {
            if now >= u {
                self.copy_flash_until = None;
            }
            dirty = true;
        }
        if dirty {
            unsafe { let _ = InvalidateRect(Some(hwnd), None, false); }
        }
        self.stop_ui_timer_if_idle(hwnd);
    }

    pub(crate) fn paint(&mut self, hwnd: HWND) {
        let mut ps = PAINTSTRUCT::default();
        let hdc = unsafe { BeginPaint(hwnd, &mut ps) };
        let mut rc = RECT::default();
        unsafe { let _ = GetClientRect(hwnd, &mut rc); }
        let cw = (rc.right - rc.left).max(1);
        let ch = (rc.bottom - rc.top).max(1);
        let draw_scale = if self.mini_thumb.is_some() {
            (cw as f32 / self.img_w.max(1) as f32).min(ch as f32 / self.img_h.max(1) as f32).max(0.05)
        } else {
            self.scale
        };
        let (sx, sy, sw, sh) = if self.mini_thumb.is_some() {
            (0, 0, self.img_w as i32, self.img_h as i32)
        } else {
            visible_source(self.img_w, self.img_h, draw_scale, self.view_x, self.view_y, cw, ch)
        };
        let need_grid = self.mini_thumb.is_none() && self.show_pixel_grid && draw_scale >= 4.0;
        let key = CacheKey { cw, ch, sx, sy, sw, sh, scale_bits: draw_scale.to_bits(), filter: filter_id(self.filter_mode), grid: need_grid };
        let needed = (cw as usize) * (ch as usize) * 4;
        if self.render_cache.key != Some(key) || self.render_cache.base.len() != needed {
            self.render_cache.base.resize(needed, 0);
            resample_crop_bgra(&self.bgra, self.img_w, self.img_h, sx, sy, sw, sh, &mut self.render_cache.base, cw, ch, draw_scale, self.filter_mode);
            if need_grid {
                draw_pixel_grid(&mut self.render_cache.base, cw, ch, draw_scale, sx, sy);
            }
            self.render_cache.key = Some(key);
        }
        self.render_cache.frame.resize(needed, 0);
        self.render_cache.frame.copy_from_slice(&self.render_cache.base);
        let buf = &mut self.render_cache.frame;

        if self.mini_thumb.is_none() {
            paint_ocr_overlay(buf, cw, ch, draw_scale, sx, sy, &self.ocr, self.ocr_hovered);
            if let Some(crop) = self.crop_rect {
                draw_pin_crop_rect(buf, cw, ch, crop);
            }
            draw_pin_scrollbars(buf, cw, ch, self.img_w, self.img_h, draw_scale, sx, sy);
        }

        let now = Instant::now();
        let border_rgb = if self.copy_flash_until.is_some_and(|t| now < t) {
            (34, 197, 94)
        } else if self.click_through {
            (139, 92, 246)
        } else if self.ocr.active {
            (16, 185, 129)
        } else {
            (59, 130, 246)
        };
        draw_pin_border(buf, cw, ch, border_rgb);

        if self.mini_thumb.is_none() && draw_scale >= 4.0 && cw >= 168 && ch >= 52
            && let Some((px, py)) = self.hover_pt
        {
            let (ix, iy) = screen_to_image(px, py, draw_scale, sx, sy);
            if let Some((r, g, b)) = sample_pixel_rgb(&self.bgra, self.img_w, self.img_h, ix, iy) {
                let lbl = format!("({ix},{iy}) {}", format_color(r, g, b, ColorCopyFormat::Hex));
                let pr = ScreenRect { x: 8, y: ch - 30, w: 146.min(cw - 16), h: 22 };
                fill_rounded_rect_aa(buf, cw, ch, pr, 6.0, AnnotColor(15, 23, 42), 0.82);
                stroke_rounded_rect_aa(buf, cw, ch, pr, 6.0, 1.0, AnnotColor(71, 85, 105), 0.65);
                if let Some(ref font) = self.font {
                    draw_text(buf, cw, ch, font, (241, 245, 249), &lbl, RECT { left: pr.x + 6, top: pr.y, right: pr.right() - 6, bottom: pr.bottom() }, DWriteAlign::Center);
                }
            }
        }

        if let Some(until) = self.toast_until && !self.toast_text.is_empty() && now < until {
            let rem_ms = until.saturating_duration_since(now).as_millis() as f32;
            let alpha = (rem_ms / 260.0).clamp(0.0, 1.0);
            let tw = ((self.toast_text.chars().count() as i32) * 11 + 28).clamp(76, (cw - 16).max(60));
            let th = 26;
            let tx = (cw - tw) / 2;
            let ty = if ch >= 80 { ch - th - 12 } else { (ch - th) / 2 };
            let tr = ScreenRect { x: tx.max(4), y: ty.max(4), w: tw.min(cw - 8).max(40), h: th };
            fill_rounded_rect_aa(buf, cw, ch, tr, 8.0, AnnotColor(15, 23, 42), 0.88 * alpha);
            stroke_rounded_rect_aa(buf, cw, ch, tr, 8.0, 1.0, AnnotColor(100, 116, 139), 0.5 * alpha);
            if let Some(ref font) = self.font {
                let c = (248, 250, 252);
                draw_text(buf, cw, ch, font, c, &self.toast_text, RECT { left: tr.x + 6, top: tr.y, right: tr.right() - 6, bottom: tr.bottom() }, DWriteAlign::Center);
            }
        }

        let bmi = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: cw,
                biHeight: -ch,
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };
        unsafe {
            StretchDIBits(hdc, 0, 0, cw, ch, 0, 0, cw, ch, Some(buf.as_ptr() as *const std::ffi::c_void), &bmi, DIB_RGB_COLORS, SRCCOPY);
            let _ = EndPaint(hwnd, &ps);
        }
    }
}
