//! Linux Pin-to-Desktop clipboard copy, Live-Text OCR, zoom, mini-thumb & menu actions.

use crate::export::{
    copy_text_to_clipboard, handoff_text_to_translator, handoff_to_ocr_or_translate,
    save_bgra_by_path,
};
use crate::export_handoff::{run_offline_ocr_boxes, run_offline_ocr_copy_text};
use crate::linux_pin::{
    active_monitor_metrics, tomoyo_cap_pin_set_click_through, tomoyo_cap_pin_set_opacity,
    tomoyo_cap_schedule_redraw, tomoyo_cap_win_get_pos, tomoyo_cap_win_move_resize_top,
    tomoyo_cap_win_quit, tomoyo_cap_win_redraw, tomoyo_cap_win_resize_top, PinState,
};
use crate::pin_resample::{
    extract_bgra_subrect, format_color, parse_color_literal_rgb, resample_crop_bgra,
    sample_pixel_rgb,
};
use crate::pin_view::{self, MiniThumbState, ResizeEdge};
use crate::save_dialog::prompt_save_image_path;
use crate::screen::ScreenRect;
use std::ffi::c_int;
use std::process::Command;
use std::time::{Duration, Instant};

#[derive(Default, Clone, Copy, PartialEq, Eq)]
pub(crate) enum DragMode {
    #[default]
    None,
    PendingMove,
    PanView,
    ResizeEdge(ResizeEdge),
    CropSelect,
    OcrSelect,
}

#[derive(Default)]
pub(crate) struct DragState {
    pub mode: DragMode,
    pub moved: bool,
    pub start_x: i32,
    pub start_y: i32,
    pub start_win: ScreenRect,
    pub start_view: (i32, i32),
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) struct CacheKey {
    pub cw: i32,
    pub ch: i32,
    pub sx: i32,
    pub sy: i32,
    pub sw: i32,
    pub sh: i32,
    pub scale_bits: u32,
    pub filter: u8,
    pub grid: bool,
}

impl PinState {
    pub(crate) fn show_toast(&mut self, msg: impl Into<String>) {
        self.toast_text = msg.into();
        self.toast_until = Some(Instant::now() + Duration::from_millis(880));
        self.schedule_poll();
        unsafe { tomoyo_cap_win_redraw(); }
    }

    pub(crate) fn trigger_flash(&mut self) {
        self.copy_flash_until = Some(Instant::now() + Duration::from_millis(320));
        self.schedule_poll();
        unsafe { tomoyo_cap_win_redraw(); }
    }

    pub(crate) fn schedule_poll(&mut self) {
        if !self.poll_scheduled {
            self.poll_scheduled = true;
            unsafe { tomoyo_cap_schedule_redraw(80); }
        }
    }

    pub(crate) fn copy_primary(&mut self) {
        if self.ocr.active && self.ocr.has_selection()
            && let Some((txt, has_tabs)) = self.ocr.extract_selected_text()
        {
            copy_text_to_clipboard(&txt);
            self.trigger_flash();
            let n = txt.chars().count();
            self.show_toast(if has_tabs { format!("✓ 已复制 {n} 字（含表格制表符）") } else { format!("✓ 已复制 {n} 字") });
            return;
        }
        if let Some(txt) = self.source_text.clone() {
            copy_text_to_clipboard(&txt);
            self.trigger_flash();
            self.show_toast(format!("✓ 已复制 {} 字", txt.chars().count()));
        } else {
            self.copy_full_image();
        }
    }

    pub(crate) fn copy_full_image(&mut self) {
        match crate::linux_clip::write_image(self.w, self.h, &self.bgra) {
            Ok(_) => {
                self.trigger_flash();
                self.show_toast(format!("✓ 已复制原图 {}×{}", self.w, self.h));
            }
            Err(_) => self.show_toast("复制图片失败"),
        }
    }

    pub(crate) fn copy_current_view(&mut self) {
        let (cw, ch) = (self.win_w.max(1), self.win_h.max(1));
        let (sx, sy, sw, sh) = pin_view::visible_source(self.w, self.h, self.scale, self.view_x, self.view_y, cw, ch);
        let mut buf = vec![0u8; (cw as usize) * (ch as usize) * 4];
        resample_crop_bgra(&self.bgra, self.w, self.h, sx, sy, sw, sh, &mut buf, cw, ch, self.scale, self.filter_mode);
        if crate::linux_clip::write_image(cw as u32, ch as u32, &buf).is_ok() {
            self.trigger_flash();
            self.show_toast(format!("✓ 已复制视野 {cw}×{ch}"));
        } else {
            self.show_toast("复制视野失败");
        }
    }

    pub(crate) fn copy_crop_rect(&mut self, crop: ScreenRect) {
        let (sx, sy, _, _) = pin_view::visible_source(self.w, self.h, self.scale, self.view_x, self.view_y, self.win_w.max(1), self.win_h.max(1));
        let (ix0, iy0) = pin_view::screen_to_image(crop.x, crop.y, self.scale, sx, sy);
        let (ix1, iy1) = pin_view::screen_to_image(crop.right(), crop.bottom(), self.scale, sx, sy);
        let src_r = ScreenRect { x: ix0.min(ix1), y: iy0.min(iy1), w: (ix1 - ix0).abs().max(1), h: (iy1 - iy0).abs().max(1) };
        if let Some((w, h, sub)) = extract_bgra_subrect(&self.bgra, self.w, self.h, src_r) {
            if crate::linux_clip::write_image(w, h, &sub).is_ok() {
                self.trigger_flash();
                self.show_toast(format!("✓ 已复制局部 {w}×{h}"));
            } else {
                self.show_toast("复制局部失败");
            }
        }
    }

    pub(crate) fn copy_color(&mut self, cycle_fmt: bool) {
        if cycle_fmt {
            self.color_fmt = self.color_fmt.next();
        }
        let rgb = self.source_text.as_deref().and_then(parse_color_literal_rgb).or_else(|| {
            let (sx, sy, _, _) = pin_view::visible_source(self.w, self.h, self.scale, self.view_x, self.view_y, self.win_w.max(1), self.win_h.max(1));
            let (px, py) = self.hover_pt.unwrap_or((self.win_w / 2, self.win_h / 2));
            let (ix, iy) = pin_view::screen_to_image(px, py, self.scale, sx, sy);
            sample_pixel_rgb(&self.bgra, self.w, self.h, ix, iy)
        });
        if let Some((r, g, b)) = rgb {
            let txt = format_color(r, g, b, self.color_fmt);
            copy_text_to_clipboard(&txt);
            self.trigger_flash();
            self.show_toast(format!("✓ 已复制 {txt}"));
        }
    }

    pub(crate) fn toggle_live_ocr(&mut self) {
        if self.source_text.is_some() { self.show_toast("文本卡片请直接 Ctrl+C"); return; }
        if self.ocr.active {
            self.ocr.active = false;
            self.ocr.clear_selection();
            self.ocr_hovered = None;
            self.show_toast("已退出原位划词");
            return;
        }
        if !self.ocr.boxes.is_empty() {
            self.ocr.active = true;
            self.show_toast(format!("原位划词已开启 · {} 处文字", self.ocr.boxes.len()));
            return;
        }
        if self.ocr_rx.is_some() { self.show_toast("正在识别文字…"); return; }
        let (tx, rx) = std::sync::mpsc::channel();
        let (w, h, bgra) = (self.w, self.h, self.bgra.clone());
        std::thread::spawn(move || { let _ = tx.send(run_offline_ocr_boxes(w, h, &bgra)); });
        self.ocr_rx = Some(rx);
        self.show_toast("正在识别图中文字…");
    }

    pub(crate) fn start_silent_ocr(&mut self) {
        if self.silent_ocr_rx.is_some() { self.show_toast("正在静默识别…"); return; }
        if !self.ocr.full_text.is_empty() {
            copy_text_to_clipboard(&self.ocr.full_text);
            self.trigger_flash();
            self.show_toast(format!("✓ 已识别并复制 {} 字", self.ocr.full_text.chars().count()));
            return;
        }
        let (tx, rx) = std::sync::mpsc::channel();
        let (w, h, bgra) = (self.w, self.h, self.bgra.clone());
        std::thread::spawn(move || { let _ = tx.send(run_offline_ocr_copy_text(w, h, &bgra)); });
        self.silent_ocr_rx = Some(rx);
        self.show_toast("正在静默识别文字…");
    }

    pub(crate) fn apply_zoom(&mut self, new_scale: f32, cursor: Option<(i32, i32)>) {
        if self.mini_thumb.is_some() { self.toggle_mini_thumb(); }
        let old = self.scale;
        let (_, _, mw, mh, _) = active_monitor_metrics();
        let (nw, nh) = pin_view::zoom_window(self.w, self.h, new_scale, (mw as f32 * pin_view::FIT_RATIO) as i32, (mh as f32 * pin_view::FIT_RATIO) as i32);
        let (vx, vy) = match cursor {
            Some((px, py)) => pin_view::anchored_view((self.w, self.h), (self.view_x, self.view_y), (old, new_scale), (px, py), (nw, nh)),
            None => (0, 0),
        };
        self.scale = new_scale;
        self.view_x = vx;
        self.view_y = vy;
        if nw != self.win_w || nh != self.win_h {
            self.win_w = nw;
            self.win_h = nh;
            unsafe { tomoyo_cap_win_resize_top(nw, nh); }
        }
        self.show_toast(format!("{}%", (new_scale * 100.0).round() as i32));
    }

    pub(crate) fn fit_to_screen(&mut self) {
        self.mini_thumb = None;
        let (_, _, mw, mh, _) = active_monitor_metrics();
        let (s, nw, nh) = pin_view::fit_pin(self.w, self.h, mw, mh);
        self.scale = s;
        self.view_x = 0;
        self.view_y = 0;
        self.win_w = nw;
        self.win_h = nh;
        unsafe { tomoyo_cap_win_resize_top(nw, nh); }
        self.show_toast(format!("适配 {}%", (s * 100.0).round() as i32));
    }

    pub(crate) fn toggle_mini_thumb(&mut self) {
        if let Some(prev) = self.mini_thumb.take() {
            let (_, _, mw, mh, _) = active_monitor_metrics();
            let (nw, nh) = pin_view::zoom_window(self.w, self.h, prev.scale, (mw as f32 * pin_view::FIT_RATIO) as i32, (mh as f32 * pin_view::FIT_RATIO) as i32);
            self.scale = prev.scale;
            self.view_x = prev.view_x;
            self.view_y = prev.view_y;
            self.win_w = nw;
            self.win_h = nh;
            unsafe { tomoyo_cap_win_move_resize_top(prev.x, prev.y, nw, nh); }
            self.show_toast(format!("已还原 {}%", (prev.scale * 100.0).round() as i32));
        } else {
            let (mut wx, mut wy) = (0, 0);
            unsafe { let _ = tomoyo_cap_win_get_pos(&mut wx, &mut wy); }
            let (tw, th) = pin_view::mini_thumb_size(self.w, self.h);
            self.mini_thumb = Some(MiniThumbState { scale: self.scale, view_x: self.view_x, view_y: self.view_y, x: wx, y: wy });
            self.win_w = tw;
            self.win_h = th;
            unsafe { tomoyo_cap_win_resize_top(tw, th); tomoyo_cap_win_redraw(); }
        }
    }

    pub(crate) fn exec_menu_cmd(&mut self, cmd: c_int) {
        match cmd {
            1 => self.copy_primary(),
            10 => if self.source_text.is_some() { self.copy_full_image(); } else { self.copy_current_view(); },
            11 => self.copy_color(false),
            2 => if let Some(dest) = prompt_save_image_path(&self.save_dir) { let _ = save_bgra_by_path(&dest, self.w, self.h, &self.bgra); },
            3 => { let _ = handoff_to_ocr_or_translate(self.w, self.h, &self.bgra, false); }
            4 => if let Some(txt) = &self.source_text { handoff_text_to_translator(txt); } else { let _ = handoff_to_ocr_or_translate(self.w, self.h, &self.bgra, true); },
            5 => {
                if self.click_through { self.toggle_click_through(); }
                self.opacity = 1.0;
                unsafe { tomoyo_cap_pin_set_opacity(self.opacity); }
                self.apply_zoom(1.0, None);
            }
            6 => { self.opacity = (self.opacity - 0.15).clamp(0.2, 1.0); unsafe { tomoyo_cap_pin_set_opacity(self.opacity); } self.show_toast(format!("透明度 {}%", (self.opacity * 100.0).round() as i32)); }
            7 => { self.opacity = (self.opacity + 0.15).clamp(0.2, 1.0); unsafe { tomoyo_cap_pin_set_opacity(self.opacity); } self.show_toast(format!("透明度 {}%", (self.opacity * 100.0).round() as i32)); }
            8 => self.toggle_click_through(),
            9 => unsafe { tomoyo_cap_win_quit(); },
            12 => self.start_silent_ocr(),
            13 => self.toggle_live_ocr(),
            14 => self.fit_to_screen(),
            15 => self.toggle_mini_thumb(),
            16 => { self.filter_mode = self.filter_mode.next(); self.show_toast(format!("渲染: {}", self.filter_mode.label())); }
            17 => { self.show_pixel_grid = !self.show_pixel_grid; self.show_toast(if self.show_pixel_grid { "像素网格已开" } else { "像素网格已关" }); }
            20 => self.apply_zoom(1.0, None),
            _ => {}
        }
    }

    pub(crate) fn toggle_click_through(&mut self) {
        self.click_through = !self.click_through;
        unsafe { tomoyo_cap_pin_set_click_through(c_int::from(self.click_through)); }
        if self.click_through {
            let _ = Command::new("notify-send").args(["Tomoyo 贴图穿透", "已开启鼠标穿透，运行「隐藏/恢复所有贴图」可恢复交互"]).spawn();
            self.show_toast("鼠标穿透已开");
        } else {
            self.show_toast("已取消鼠标穿透");
        }
    }
}
