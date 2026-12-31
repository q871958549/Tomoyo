//! Clipboard copy, async OCR/translate, link open & timer polling actions for Windows Pin windows.

#![cfg(windows)]

use crate::export::{copy_bgra_to_clipboard, copy_text_to_clipboard, handoff_to_ocr_or_translate};
use crate::export_handoff::{run_offline_ocr_boxes, run_offline_ocr_copy_text};
use crate::pin_clipboard::handoff_text_to_translator;
use crate::pin_history::{self, ClosedPinMeta, SavedOcrBox};
use crate::pin_ocr_select::parse_ocr_boxes_json;
use crate::pin_resample::{
    extract_bgra_subrect, format_color, parse_color_literal_rgb, resample_viewport_bgra,
    sample_pixel_rgb,
};
use crate::pin_view::{self, screen_to_image_f32};
use crate::pin_window::PinState;
use crate::screen::ScreenRect;
use std::time::Instant;
use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::HWND;
use windows::Win32::UI::Shell::ShellExecuteW;
use windows::Win32::UI::WindowsAndMessaging::{DestroyWindow, SW_SHOW};

impl PinState {
    pub(crate) fn save_closed_snapshot(&mut self) {
        if self.saved_on_close {
            return;
        }
        self.saved_on_close = true;
        let (scale, view_x, view_y, win_w, win_h) = if let Some(prev) = self.mini_thumb {
            let work = crate::pin_window::work_rect_for(windows::Win32::Foundation::POINT {
                x: self.win_x,
                y: self.win_y,
            });
            let (nw, nh) = pin_view::zoom_window(
                self.img_w,
                self.img_h,
                prev.scale,
                ((work.right - work.left) as f32 * pin_view::FIT_RATIO) as i32,
                ((work.bottom - work.top) as f32 * pin_view::FIT_RATIO) as i32,
            );
            (prev.scale, prev.view_x as f32, prev.view_y as f32, nw, nh)
        } else {
            (self.scale, self.view_x, self.view_y, self.win_w, self.win_h)
        };
        let text_boxes = if self.source_text.is_some() {
            self.ocr.boxes.iter().map(SavedOcrBox::from).collect()
        } else {
            Vec::new()
        };
        let meta = ClosedPinMeta {
            width: self.img_w,
            height: self.img_h,
            win_x: self.win_x,
            win_y: self.win_y,
            win_w,
            win_h,
            scale,
            view_x,
            view_y,
            opacity_pct: self.opacity_pct,
            topmost: self.topmost,
            is_long_initial: self.is_long_initial,
            source_text: self.source_text.clone(),
            text_boxes,
            closed_at_ms: pin_history::now_epoch_ms(),
        };
        pin_history::save_closed_pin(&meta, &self.bgra);
    }

    pub(crate) fn close_pin(&mut self, hwnd: HWND) {
        self.save_closed_snapshot();
        unsafe {
            let _ = DestroyWindow(hwnd);
        }
    }

    pub(crate) fn reopen_last_pin(&mut self, hwnd: HWND) {
        if !pin_history::has_closed_pins() {
            self.show_toast(hwnd, "暂无最近关闭的贴图");
            return;
        }
        match pin_history::spawn_reopen_last_pin() {
            Ok(()) => self.show_toast(hwnd, "↺ 已恢复最近关闭的贴图"),
            Err(e) => self.show_toast(hwnd, format!("恢复贴图失败: {e}")),
        }
    }

    pub(crate) fn copy_primary(&mut self, hwnd: HWND) {
        if self.ocr.has_selection()
            && let Some((txt, has_tabs)) = self.ocr.extract_selected_text()
        {
            copy_text_to_clipboard(&txt);
            let n = txt.chars().count();
            self.trigger_copy_flash(hwnd);
            self.show_toast(
                hwnd,
                if has_tabs {
                    format!("✓ 已复制 {n} 字（含表格制表符）")
                } else {
                    format!("✓ 已复制 {n} 字")
                },
            );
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
        } else {
            self.show_toast(hwnd, "复制图片失败");
        }
    }

    pub(crate) fn copy_current_view(&mut self, hwnd: HWND) {
        let (cw, ch) = (self.win_w.max(1), self.win_h.max(1));
        let mut buf = vec![0u8; (cw as usize) * (ch as usize) * 4];
        resample_viewport_bgra(
            &self.bgra, self.img_w, self.img_h, self.view_x, self.view_y, self.scale,
            &mut buf, cw, ch, self.filter_mode, false,
        );
        if copy_bgra_to_clipboard(cw as u32, ch as u32, &buf).is_ok() {
            self.trigger_copy_flash(hwnd);
            self.show_toast(hwnd, format!("✓ 已复制视野 {cw}×{ch}"));
        } else {
            self.show_toast(hwnd, "复制视野失败");
        }
    }

    pub(crate) fn copy_crop_rect(&mut self, hwnd: HWND, rect: ScreenRect) {
        let (ix0, iy0) = screen_to_image_f32(rect.x, rect.y, self.scale, self.view_x, self.view_y);
        let (ix1, iy1) = screen_to_image_f32(rect.right(), rect.bottom(), self.scale, self.view_x, self.view_y);
        let src_r = ScreenRect {
            x: ix0.min(ix1),
            y: iy0.min(iy1),
            w: (ix1 - ix0).abs().max(1),
            h: (iy1 - iy0).abs().max(1),
        };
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
        if self.source_text.is_some() || self.ocr_rx.is_some() || !self.ocr.boxes.is_empty() {
            return;
        }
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
        if self.ocr_rx.is_some() {
            self.ocr_silent_load = false;
            self.show_toast(hwnd, "正在识别文字…");
            return;
        }
        let (tx, rx) = std::sync::mpsc::channel();
        let (w, h, bgra) = (self.img_w, self.img_h, self.bgra.clone());
        std::thread::spawn(move || { let _ = tx.send(run_offline_ocr_boxes(w, h, &bgra)); });
        self.ocr_silent_load = false;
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

    pub(crate) fn start_async_translate(&mut self, hwnd: HWND) {
        if self.ocr.has_selection() && let Some((txt, _)) = self.ocr.extract_selected_text() {
            handoff_text_to_translator(&txt);
            return;
        }
        if let Some(txt) = &self.source_text {
            handoff_text_to_translator(txt);
            return;
        }
        if !self.ocr.full_text.is_empty() {
            handoff_text_to_translator(&self.ocr.full_text);
            return;
        }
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
}
