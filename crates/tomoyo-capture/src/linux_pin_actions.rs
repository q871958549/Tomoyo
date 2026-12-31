//! Linux Pin-to-Desktop clipboard copy, Live-Text OCR, subpixel zoom, mini-thumb & menu actions.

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
    extract_bgra_subrect, format_color, parse_color_literal_rgb, resample_viewport_bgra,
    sample_pixel_rgb,
};
use crate::pin_view::{self, MiniThumbState, ResizeEdge};
use crate::save_dialog::prompt_save_image_path;
use crate::screen::ScreenRect;
use std::ffi::c_int;
use std::process::Command;
use std::time::{Duration, Instant};

#[derive(Default, Clone, Copy, PartialEq, Eq)]
pub(crate) enum DragMode { #[default] None, PendingMove, PanView, ResizeEdge(ResizeEdge), CropSelect, OcrSelect, PendingClose }

#[derive(Default)]
pub(crate) struct DragState {
    pub mode: DragMode, pub moved: bool, pub start_x: i32, pub start_y: i32,
    pub start_win: ScreenRect, pub start_view: (f32, f32),
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) struct CacheKey {
    pub cw: i32, pub ch: i32, pub vx_q: i32, pub vy_q: i32,
    pub scale_bits: u32, pub filter: u8, pub grid: bool, pub fast: bool,
}

impl PinState {
    pub(crate) fn schedule_hq_refine(&mut self) {
        self.hq_refine_at = Some(Instant::now() + Duration::from_millis(120));
        self.schedule_poll();
    }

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
        if self.ocr.has_selection()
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
        } else { self.copy_full_image(); }
    }

    pub(crate) fn copy_full_image(&mut self) {
        if crate::linux_clip::write_image(self.w, self.h, &self.bgra).is_ok() {
            self.trigger_flash();
            self.show_toast(format!("✓ 已复制原图 {}×{}", self.w, self.h));
        } else { self.show_toast("复制图片失败"); }
    }

    pub(crate) fn copy_current_view(&mut self) {
        let (cw, ch) = (self.win_w.max(1), self.win_h.max(1));
        let mut buf = vec![0u8; (cw as usize) * (ch as usize) * 4];
        resample_viewport_bgra(&self.bgra, self.w, self.h, self.view_x, self.view_y, self.scale, &mut buf, cw, ch, self.filter_mode, false);
        if crate::linux_clip::write_image(cw as u32, ch as u32, &buf).is_ok() {
            self.trigger_flash();
            self.show_toast(format!("✓ 已复制视野 {cw}×{ch}"));
        } else { self.show_toast("复制视野失败"); }
    }

    pub(crate) fn copy_crop_rect(&mut self, crop: ScreenRect) {
        let (ix0, iy0) = pin_view::screen_to_image_f32(crop.x, crop.y, self.scale, self.view_x, self.view_y);
        let (ix1, iy1) = pin_view::screen_to_image_f32(crop.right(), crop.bottom(), self.scale, self.view_x, self.view_y);
        let src_r = ScreenRect { x: ix0.min(ix1), y: iy0.min(iy1), w: (ix1 - ix0).abs().max(1), h: (iy1 - iy0).abs().max(1) };
        if let Some((w, h, sub)) = extract_bgra_subrect(&self.bgra, self.w, self.h, src_r) {
            if crate::linux_clip::write_image(w, h, &sub).is_ok() {
                self.trigger_flash();
                self.show_toast(format!("✓ 已复制局部 {w}×{h}"));
            } else { self.show_toast("复制局部失败"); }
        }
    }

    pub(crate) fn copy_color(&mut self, cycle_fmt: bool) {
        if cycle_fmt { self.color_fmt = self.color_fmt.next(); }
        let rgb = self.source_text.as_deref().and_then(parse_color_literal_rgb).or_else(|| {
            let (px, py) = self.hover_pt.unwrap_or((self.win_w / 2, self.win_h / 2));
            let (ix, iy) = pin_view::screen_to_image_f32(px, py, self.scale, self.view_x, self.view_y);
            sample_pixel_rgb(&self.bgra, self.w, self.h, ix, iy)
        });
        if let Some((r, g, b)) = rgb {
            let txt = format_color(r, g, b, self.color_fmt);
            copy_text_to_clipboard(&txt);
            self.trigger_flash();
            self.show_toast(format!("✓ 已复制 {txt}"));
        }
    }

    pub(crate) fn start_auto_bg_ocr(&mut self) {
        if self.source_text.is_some() || self.ocr_rx.is_some() || !self.ocr.boxes.is_empty() { return; }
        let (tx, rx) = std::sync::mpsc::channel();
        let (w, h, bgra) = (self.w, self.h, self.bgra.clone());
        std::thread::spawn(move || { let _ = tx.send(run_offline_ocr_boxes(w, h, &bgra)); });
        self.ocr_silent_load = true;
        self.ocr_rx = Some(rx);
        self.schedule_poll();
    }

    pub(crate) fn toggle_live_ocr(&mut self) {
        if self.ocr.active {
            self.ocr.active = false; self.ocr.clear_selection(); self.ocr_hovered = None;
            self.show_toast("已切回拖动模式"); return;
        }
        if !self.ocr.boxes.is_empty() {
            self.ocr.active = true;
            self.show_toast("划选模式已开启 · 再按 T/Esc 退出"); return;
        }
        if self.ocr_rx.is_some() { self.ocr_silent_load = false; self.show_toast("正在识别文字…"); return; }
        let (tx, rx) = std::sync::mpsc::channel();
        let (w, h, bgra) = (self.w, self.h, self.bgra.clone());
        std::thread::spawn(move || { let _ = tx.send(run_offline_ocr_boxes(w, h, &bgra)); });
        self.ocr_silent_load = false; self.ocr_rx = Some(rx);
        self.show_toast("正在识别图中文字…");
    }

    pub(crate) fn start_silent_ocr(&mut self) {
        if self.silent_ocr_rx.is_some() { self.show_toast("正在静默识别…"); return; }
        if !self.ocr.full_text.is_empty() {
            copy_text_to_clipboard(&self.ocr.full_text);
            self.trigger_flash();
            self.show_toast(format!("✓ 已识别并复制 {} 字", self.ocr.full_text.chars().count())); return;
        }
        let (tx, rx) = std::sync::mpsc::channel();
        let (w, h, bgra) = (self.w, self.h, self.bgra.clone());
        std::thread::spawn(move || { let _ = tx.send(run_offline_ocr_copy_text(w, h, &bgra)); });
        self.silent_ocr_rx = Some(rx);
        self.show_toast("正在静默识别文字…");
    }

    pub(crate) fn start_async_translate(&mut self) {
        if self.ocr.has_selection() && let Some((txt, _)) = self.ocr.extract_selected_text() {
            handoff_text_to_translator(&txt); return;
        }
        if let Some(txt) = &self.source_text { handoff_text_to_translator(txt); return; }
        if !self.ocr.full_text.is_empty() { handoff_text_to_translator(&self.ocr.full_text); return; }
        let (w, h, bgra) = (self.w, self.h, self.bgra.clone());
        std::thread::spawn(move || { let _ = handoff_to_ocr_or_translate(w, h, &bgra, true); });
        self.show_toast("正在识别并打开翻译…");
    }

    pub(crate) fn apply_zoom(&mut self, new_scale: f32, cursor: Option<(i32, i32)>) {
        if self.mini_thumb.is_some() { self.toggle_mini_thumb(); }
        let old = self.scale;
        let (_, _, mw, mh, _) = active_monitor_metrics();
        let (nw, nh) = pin_view::zoom_window(self.w, self.h, new_scale, (mw as f32 * pin_view::FIT_RATIO) as i32, (mh as f32 * pin_view::FIT_RATIO) as i32);
        let off = match cursor {
            Some((px, py)) => ((px as f32, py as f32), ((px as f32).min(nw as f32), (py as f32).min(nh as f32))),
            None => ((self.win_w as f32 * 0.5, self.win_h as f32 * 0.5), (nw as f32 * 0.5, nh as f32 * 0.5)),
        };
        let (vx, vy) = pin_view::anchored_view_f32((self.w, self.h), (self.view_x, self.view_y), (old, new_scale), off.0, off.1, (nw, nh));
        (self.scale, self.view_x, self.view_y) = (new_scale, vx, vy);
        if nw != self.win_w || nh != self.win_h {
            (self.win_w, self.win_h) = (nw, nh);
            unsafe { tomoyo_cap_win_resize_top(nw, nh); }
        }
        self.schedule_hq_refine();
        self.show_toast(format!("{}%", (new_scale * 100.0).round() as i32));
    }

    pub(crate) fn fit_to_screen(&mut self) {
        self.mini_thumb = None;
        let (_, _, mw, mh, _) = active_monitor_metrics();
        let (s, nw, nh) = pin_view::fit_pin(self.w, self.h, mw, mh);
        (self.scale, self.view_x, self.view_y, self.win_w, self.win_h) = (s, 0.0, 0.0, nw, nh);
        unsafe { tomoyo_cap_win_resize_top(nw, nh); }
        self.schedule_hq_refine();
        self.show_toast(format!("适配 {}%", (s * 100.0).round() as i32));
    }

    pub(crate) fn toggle_mini_thumb(&mut self) {
        let (mut wx, mut wy) = (0, 0);
        let has_pos = unsafe { tomoyo_cap_win_get_pos(&mut wx, &mut wy) != 0 };
        if let Some(prev) = self.mini_thumb.take() {
            let (mx, my, mw, mh, _) = active_monitor_metrics();
            let (nw, nh) = pin_view::zoom_window(self.w, self.h, prev.scale, (mw as f32 * pin_view::FIT_RATIO) as i32, (mh as f32 * pin_view::FIT_RATIO) as i32);
            (self.scale, self.view_x, self.view_y, self.win_w, self.win_h) = (prev.scale, prev.view_x as f32, prev.view_y as f32, nw, nh);
            if has_pos {
                let (cx, cy) = crate::linux_pin::clamp_pin_pos(wx, wy, (nw, nh), (mx, my, mw, mh));
                unsafe { tomoyo_cap_win_move_resize_top(cx, cy, nw, nh); }
            } else {
                unsafe { tomoyo_cap_win_resize_top(nw, nh); }
            }
            self.schedule_hq_refine();
            self.show_toast(format!("已还原 {}%", (prev.scale * 100.0).round() as i32));
        } else {
            let (tw, th) = pin_view::mini_thumb_size(self.w, self.h);
            self.mini_thumb = Some(MiniThumbState { scale: self.scale, view_x: self.view_x.round() as i32, view_y: self.view_y.round() as i32 });
            (self.win_w, self.win_h) = (tw, th);
            unsafe { tomoyo_cap_win_resize_top(tw, th); tomoyo_cap_win_redraw(); }
        }
    }

    pub(crate) fn save_closed_snapshot(&mut self) {
        if self.saved_on_close { return; }
        self.saved_on_close = true;
        let (mut wx, mut wy) = (i32::MIN, i32::MIN);
        let has_pos = unsafe { tomoyo_cap_win_get_pos(&mut wx, &mut wy) != 0 };
        if !has_pos { (wx, wy) = (i32::MIN, i32::MIN); }
        let (scale, view_x, view_y, win_w, win_h) = if let Some(prev) = self.mini_thumb {
            let (_, _, mw, mh, _) = active_monitor_metrics();
            let (nw, nh) = pin_view::zoom_window(self.w, self.h, prev.scale, (mw as f32 * pin_view::FIT_RATIO) as i32, (mh as f32 * pin_view::FIT_RATIO) as i32);
            (prev.scale, prev.view_x as f32, prev.view_y as f32, nw, nh)
        } else {
            (self.scale, self.view_x, self.view_y, self.win_w, self.win_h)
        };
        let text_boxes = if self.source_text.is_some() {
            self.ocr.boxes.iter().map(crate::pin_history::SavedOcrBox::from).collect()
        } else { Vec::new() };
        let meta = crate::pin_history::ClosedPinMeta {
            width: self.w, height: self.h, win_x: wx, win_y: wy, win_w, win_h,
            scale, view_x, view_y, opacity_pct: (self.opacity * 100.0).round().clamp(20.0, 100.0) as u8,
            topmost: true, is_long_initial: self.is_long_initial,
            source_text: self.source_text.clone(), text_boxes, closed_at_ms: crate::pin_history::now_epoch_ms(),
        };
        crate::pin_history::save_closed_pin(&meta, &self.bgra);
    }

    pub(crate) fn exec_menu_cmd(&mut self, cmd: c_int) {
        match cmd {
            1 => self.copy_primary(),
            10 => if self.source_text.is_some() { self.copy_full_image(); } else { self.copy_current_view(); },
            11 => self.copy_color(false),
            2 => if let Some(dest) = prompt_save_image_path(&self.save_dir) {
                match save_bgra_by_path(&dest, self.w, self.h, &self.bgra) {
                    Ok(()) => { self.trigger_flash(); self.show_toast("✓ 已保存图片"); }
                    Err(e) => self.show_toast(format!("保存失败: {e}")),
                }
            },
            3 => { let _ = handoff_to_ocr_or_translate(self.w, self.h, &self.bgra, false); }
            4 => self.start_async_translate(),
            5 => { if self.click_through { self.toggle_click_through(); } self.opacity = 1.0; unsafe { tomoyo_cap_pin_set_opacity(1.0); } self.apply_zoom(1.0, None); }
            6 => { self.opacity = (self.opacity - 0.15).clamp(0.2, 1.0); unsafe { tomoyo_cap_pin_set_opacity(self.opacity); } self.show_toast(format!("透明度 {}%", (self.opacity * 100.0).round() as i32)); }
            7 => { self.opacity = (self.opacity + 0.15).clamp(0.2, 1.0); unsafe { tomoyo_cap_pin_set_opacity(self.opacity); } self.show_toast(format!("透明度 {}%", (self.opacity * 100.0).round() as i32)); }
            8 => self.toggle_click_through(),
            9 => { self.save_closed_snapshot(); unsafe { tomoyo_cap_win_quit(); } },
            21 => {
                if !crate::pin_history::has_closed_pins() { self.show_toast("暂无最近关闭的贴图"); }
                else if let Err(e) = crate::pin_history::spawn_reopen_last_pin() { self.show_toast(format!("恢复贴图失败: {e}")); }
                else { self.show_toast("↺ 已恢复最近关闭的贴图"); }
            }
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
        } else { self.show_toast("已取消鼠标穿透"); }
    }
}
