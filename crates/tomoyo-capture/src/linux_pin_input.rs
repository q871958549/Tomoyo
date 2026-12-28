//! Linux Pin-to-Desktop Cairo rendering, async OCR polling & pointer/wheel dispatch.

use crate::export::copy_text_to_clipboard;
use crate::linux_pin::{
    active_monitor_metrics, on_pin_menu_cmd, tomoyo_cap_cairo_blit_bgra,
    tomoyo_cap_cairo_draw_toast, tomoyo_cap_pin_popup_menu, tomoyo_cap_pin_set_opacity,
    tomoyo_cap_set_cursor, tomoyo_cap_win_begin_drag, tomoyo_cap_win_get_pos,
    tomoyo_cap_win_move_resize_top, tomoyo_cap_win_redraw, PinState,
};
use crate::linux_pin_actions::{CacheKey, DragMode, DragState};
use crate::pin_ocr_select::{paint_ocr_overlay, parse_ocr_boxes_json};
use crate::pin_resample::{
    draw_pin_border, draw_pin_crop_rect, draw_pin_scrollbars, draw_pixel_grid, format_color,
    resample_crop_bgra, sample_pixel_rgb, ColorCopyFormat, PixelFilterMode,
};
use crate::pin_view::{self, ResizeEdge};
use crate::screen::ScreenRect;
use std::ffi::{c_int, c_void, CString};
use std::process::Command;
use std::time::Instant;

fn filter_id(m: PixelFilterMode) -> u8 {
    match m {
        PixelFilterMode::Auto => 0,
        PixelFilterMode::Nearest => 1,
        PixelFilterMode::Smooth => 2,
    }
}

impl PinState {
    pub(crate) fn poll_and_draw(&mut self, cr: *mut c_void, dw: c_int, dh: c_int) {
        self.poll_scheduled = false;
        if !self.opacity_applied {
            self.opacity_applied = true;
            unsafe { tomoyo_cap_pin_set_opacity(self.opacity); }
        }
        if let Some(rx) = self.ocr_rx.take() {
            match rx.try_recv() {
                Ok(Ok(val)) => {
                    self.ocr = parse_ocr_boxes_json(&val);
                    if !self.ocr.boxes.is_empty() {
                        self.ocr.active = true;
                        self.show_toast(format!("原位划词 · {} 处文字", self.ocr.boxes.len()));
                    } else if !self.ocr.full_text.is_empty() {
                        copy_text_to_clipboard(&self.ocr.full_text);
                        self.show_toast(format!("无词框 · 已复制 {} 字", self.ocr.full_text.chars().count()));
                    } else { self.show_toast("未检测到文字"); }
                }
                Ok(Err(e)) => self.show_toast(format!("识别失败: {e}")),
                Err(std::sync::mpsc::TryRecvError::Empty) => self.ocr_rx = Some(rx),
                Err(std::sync::mpsc::TryRecvError::Disconnected) => {}
            }
        }
        if let Some(rx) = self.silent_ocr_rx.take() {
            match rx.try_recv() {
                Ok(Ok(0)) => self.show_toast("未识别到文字"),
                Ok(Ok(n)) => { self.trigger_flash(); self.show_toast(format!("✓ 已识别并复制 {n} 字")); }
                Ok(Err(e)) => self.show_toast(format!("识别失败: {e}")),
                Err(std::sync::mpsc::TryRecvError::Empty) => self.silent_ocr_rx = Some(rx),
                Err(std::sync::mpsc::TryRecvError::Disconnected) => {}
            }
        }
        let now = Instant::now();
        if self.toast_until.is_some_and(|u| now >= u) { self.toast_until = None; self.toast_text.clear(); }
        if self.copy_flash_until.is_some_and(|u| now >= u) { self.copy_flash_until = None; }
        let (cw, ch) = (dw.max(1), dh.max(1));
        (self.win_w, self.win_h) = (cw, ch);
        let draw_scale = if self.mini_thumb.is_some() {
            (cw as f32 / self.w.max(1) as f32).min(ch as f32 / self.h.max(1) as f32).max(0.05)
        } else { self.scale };
        let (sx, sy, sw, sh) = if self.mini_thumb.is_some() { (0, 0, self.w as i32, self.h as i32) }
        else { pin_view::visible_source(self.w, self.h, draw_scale, self.view_x, self.view_y, cw, ch) };
        let need_grid = self.mini_thumb.is_none() && self.show_pixel_grid && draw_scale >= 4.0;
        let key = CacheKey { cw, ch, sx, sy, sw, sh, scale_bits: draw_scale.to_bits(), filter: filter_id(self.filter_mode), grid: need_grid };
        let needed = (cw as usize) * (ch as usize) * 4;
        if self.cache_key != Some(key) || self.cache_base.len() != needed {
            self.cache_base.resize(needed, 0);
            resample_crop_bgra(&self.bgra, self.w, self.h, sx, sy, sw, sh, &mut self.cache_base, cw, ch, draw_scale, self.filter_mode);
            if need_grid { draw_pixel_grid(&mut self.cache_base, cw, ch, draw_scale, sx, sy); }
            self.cache_key = Some(key);
        }
        self.cache_frame.resize(needed, 0);
        self.cache_frame.copy_from_slice(&self.cache_base);
        if self.mini_thumb.is_none() {
            paint_ocr_overlay(&mut self.cache_frame, cw, ch, draw_scale, sx, sy, &self.ocr, self.ocr_hovered);
            if let Some(c) = self.crop_rect { draw_pin_crop_rect(&mut self.cache_frame, cw, ch, c); }
            draw_pin_scrollbars(&mut self.cache_frame, cw, ch, self.w, self.h, draw_scale, sx, sy);
        }
        let border = if self.copy_flash_until.is_some() { (34, 197, 94) } else if self.click_through { (139, 92, 246) } else if self.ocr.active { (16, 185, 129) } else { (59, 130, 246) };
        draw_pin_border(&mut self.cache_frame, cw, ch, border);
        unsafe { tomoyo_cap_cairo_blit_bgra(cr, self.cache_frame.as_ptr(), cw, ch, cw, ch); }
        let mut toast = if !self.toast_text.is_empty() && self.toast_until.is_some() { self.toast_text.clone() } else { String::new() };
        if toast.is_empty() && self.mini_thumb.is_none() && draw_scale >= 4.0 && let Some((px, py)) = self.hover_pt {
            let (ix, iy) = pin_view::screen_to_image(px, py, draw_scale, sx, sy);
            if let Some((r, g, b)) = sample_pixel_rgb(&self.bgra, self.w, self.h, ix, iy) {
                toast = format!("({ix},{iy}) {}", format_color(r, g, b, ColorCopyFormat::Hex));
            }
        }
        if !toast.is_empty() && let Ok(cs) = CString::new(toast) {
            unsafe { tomoyo_cap_cairo_draw_toast(cr, cs.as_ptr(), cw, ch); }
        }
        if self.toast_until.is_some() || self.copy_flash_until.is_some() || self.ocr_rx.is_some() || self.silent_ocr_rx.is_some() {
            self.schedule_poll();
        }
    }

    pub(crate) fn handle_mouse(&mut self, kind: c_int, x: c_int, y: c_int, d: c_int, btn: c_int) -> c_int {
        let ctx_ptr = self as *mut PinState as *mut c_void;
        match kind {
            2 if btn == 1 && !self.ocr.active => { self.drag.mode = DragMode::None; self.toggle_mini_thumb(); 0 }
            1 if btn == 3 => {
                let fl = CString::new(self.filter_mode.label()).unwrap_or_default();
                unsafe {
                    tomoyo_cap_pin_popup_menu(
                        c_int::from(self.source_text.is_some()), self.opacity, c_int::from(self.click_through),
                        c_int::from(self.ocr.active), c_int::from(self.mini_thumb.is_some()), c_int::from(self.show_pixel_grid),
                        fl.as_ptr(), on_pin_menu_cmd, ctx_ptr,
                    );
                }
                0
            }
            1 if btn == 2 => {
                self.drag = DragState { mode: DragMode::PanView, moved: false, start_x: x, start_y: y, start_win: ScreenRect::default(), start_view: (self.view_x, self.view_y) };
                0
            }
            1 if btn == 1 => {
                let (alt, ctrl, shift_space) = ((d & (1 << 3)) != 0, (d & (1 << 2)) != 0, self.space_held);
                let edge = if self.mini_thumb.is_none() { pin_view::hit_resize_edge(x, y, self.win_w, self.win_h, 6) } else { ResizeEdge::None };
                let (mut wx, mut wy) = (0, 0);
                unsafe { let _ = tomoyo_cap_win_get_pos(&mut wx, &mut wy); }
                if alt && self.mini_thumb.is_none() {
                    self.crop_rect = Some(ScreenRect { x, y, w: 1, h: 1 });
                    self.drag = DragState { mode: DragMode::CropSelect, moved: false, start_x: x, start_y: y, start_win: ScreenRect::default(), start_view: (0, 0) };
                } else if shift_space && self.mini_thumb.is_none() {
                    self.drag = DragState { mode: DragMode::PanView, moved: false, start_x: x, start_y: y, start_win: ScreenRect::default(), start_view: (self.view_x, self.view_y) };
                } else if edge != ResizeEdge::None {
                    self.drag = DragState { mode: DragMode::ResizeEdge(edge), moved: false, start_x: wx + x, start_y: wy + y, start_win: ScreenRect { x: wx, y: wy, w: self.win_w, h: self.win_h }, start_view: (self.view_x, self.view_y) };
                } else if self.ocr.active && self.mini_thumb.is_none() {
                    let (sx, sy, _, _) = pin_view::visible_source(self.w, self.h, self.scale, self.view_x, self.view_y, self.win_w.max(1), self.win_h.max(1));
                    let (ix, iy) = pin_view::screen_to_image(x, y, self.scale, sx, sy);
                    if ctrl && let Some(url) = self.ocr.hit_link_at(ix, iy).map(str::to_string) {
                        let _ = Command::new("xdg-open").arg(&url).spawn();
                        self.show_toast("已打开链接");
                        return 0;
                    }
                    self.ocr.begin_drag(ix, iy);
                    self.drag = DragState { mode: DragMode::OcrSelect, moved: false, start_x: x, start_y: y, start_win: ScreenRect::default(), start_view: (0, 0) };
                    unsafe { tomoyo_cap_win_redraw(); }
                } else {
                    self.drag = DragState { mode: DragMode::PendingMove, moved: false, start_x: x, start_y: y, start_win: ScreenRect { x: wx, y: wy, w: self.win_w, h: self.win_h }, start_view: (0, 0) };
                }
                0
            }
            5 => {
                self.hover_pt = Some((x, y));
                if self.drag.mode == DragMode::None {
                    if self.ocr.active && self.mini_thumb.is_none() {
                        let (sx, sy, _, _) = pin_view::visible_source(self.w, self.h, self.scale, self.view_x, self.view_y, self.win_w.max(1), self.win_h.max(1));
                        let (ix, iy) = pin_view::screen_to_image(x, y, self.scale, sx, sy);
                        let h = self.ocr.hit_box_at(ix, iy);
                        let is_link = h.is_some_and(|i| self.ocr.links.iter().any(|l| l.box_idx == i));
                        unsafe { tomoyo_cap_set_cursor(if is_link { 1 } else { 7 }); }
                        if h != self.ocr_hovered { self.ocr_hovered = h; unsafe { tomoyo_cap_win_redraw(); } }
                    } else if self.mini_thumb.is_none() {
                        let c = match pin_view::hit_resize_edge(x, y, self.win_w, self.win_h, 6) {
                            ResizeEdge::Left | ResizeEdge::Right => 6,
                            ResizeEdge::Top | ResizeEdge::Bottom => 5,
                            ResizeEdge::TopLeft | ResizeEdge::BottomRight => 3,
                            ResizeEdge::TopRight | ResizeEdge::BottomLeft => 4,
                            ResizeEdge::None => if self.space_held { 1 } else { 2 },
                        };
                        unsafe { tomoyo_cap_set_cursor(c); }
                        if self.scale >= 4.0 { unsafe { tomoyo_cap_win_redraw(); } }
                    }
                    return 0;
                }
                if (x - self.drag.start_x).abs() >= 3 || (y - self.drag.start_y).abs() >= 3 { self.drag.moved = true; }
                match self.drag.mode {
                    DragMode::PendingMove if self.drag.moved => {
                        let (mut wx, mut wy) = (0, 0);
                        unsafe { let _ = tomoyo_cap_win_get_pos(&mut wx, &mut wy); }
                        self.drag.mode = DragMode::None;
                        unsafe { tomoyo_cap_win_begin_drag(1, wx + x, wy + y); }
                    }
                    DragMode::PanView => {
                        let inv = 1.0 / self.scale.max(0.05);
                        let (nx, ny) = pin_view::clamp_view(self.w, self.h, self.scale, self.win_w, self.win_h, self.drag.start_view.0 - ((x - self.drag.start_x) as f32 * inv).round() as i32, self.drag.start_view.1 - ((y - self.drag.start_y) as f32 * inv).round() as i32);
                        if (nx, ny) != (self.view_x, self.view_y) { self.view_x = nx; self.view_y = ny; unsafe { tomoyo_cap_win_redraw(); } }
                    }
                    DragMode::ResizeEdge(edge) => {
                        let (mut wx, mut wy) = (0, 0);
                        unsafe { let _ = tomoyo_cap_win_get_pos(&mut wx, &mut wy); }
                        let (mx, my, mw, mh, _) = active_monitor_metrics();
                        let work = ScreenRect { x: mx, y: my, w: mw, h: mh };
                        let (nr, ns) = pin_view::compute_edge_resize(edge, self.drag.start_win, (wx + x) - self.drag.start_x, (wy + y) - self.drag.start_y, self.w, self.h, work);
                        self.scale = ns;
                        let (vx, vy) = pin_view::clamp_view(self.w, self.h, ns, nr.w, nr.h, self.view_x, self.view_y);
                        (self.view_x, self.view_y, self.win_w, self.win_h) = (vx, vy, nr.w, nr.h);
                        unsafe { tomoyo_cap_win_move_resize_top(nr.x, nr.y, nr.w, nr.h); }
                        self.show_toast(format!("{}%", (ns * 100.0).round() as i32));
                    }
                    DragMode::CropSelect => {
                        self.crop_rect = Some(ScreenRect { x: self.drag.start_x.min(x), y: self.drag.start_y.min(y), w: (x - self.drag.start_x).abs().max(1), h: (y - self.drag.start_y).abs().max(1) });
                        unsafe { tomoyo_cap_win_redraw(); }
                    }
                    DragMode::OcrSelect => {
                        let (sx, sy, _, _) = pin_view::visible_source(self.w, self.h, self.scale, self.view_x, self.view_y, self.win_w.max(1), self.win_h.max(1));
                        let (ix, iy) = pin_view::screen_to_image(x, y, self.scale, sx, sy);
                        self.ocr.update_drag(ix, iy);
                        unsafe { tomoyo_cap_win_redraw(); }
                    }
                    DragMode::None | DragMode::PendingMove => {}
                }
                0
            }
            4 => {
                let (mode, moved) = (self.drag.mode, self.drag.moved);
                self.drag.mode = DragMode::None;
                if btn == 2 && !moved { return 1; }
                if mode == DragMode::CropSelect && let Some(crop) = self.crop_rect.take() {
                    if crop.w >= 6 && crop.h >= 6 { self.copy_crop_rect(crop); }
                    unsafe { tomoyo_cap_win_redraw(); }
                } else if mode == DragMode::OcrSelect { self.ocr.end_drag(); }
                0
            }
            6 => {
                let (shift, ctrl, alt) = ((btn & (1 << 0)) != 0, (btn & (1 << 2)) != 0, (btn & (1 << 3)) != 0);
                if alt {
                    self.opacity = (self.opacity + if d > 0 { 0.1 } else { -0.1 }).clamp(0.2, 1.0);
                    unsafe { tomoyo_cap_pin_set_opacity(self.opacity); }
                    self.show_toast(format!("透明度 {}%", (self.opacity * 100.0).round() as i32));
                    return 0;
                }
                let (can_x, can_y) = pin_view::can_scroll(self.w, self.h, self.scale, self.win_w, self.win_h);
                let scroll = (shift && (can_x || can_y)) || pin_view::should_wheel_scroll(ctrl, self.is_long_initial, can_x, can_y);
                if !scroll {
                    self.apply_zoom(pin_view::zoom_step(self.scale, (d as i16) * 120), Some((x, y)));
                } else {
                    let step = (132.0 / self.scale.max(0.05)).round().max(1.0) as i32;
                    let sign = if d > 0 { -1 } else { 1 };
                    let (nx, ny) = if can_y && !(shift && can_x) {
                        pin_view::clamp_view(self.w, self.h, self.scale, self.win_w, self.win_h, self.view_x, self.view_y + sign * step)
                    } else {
                        pin_view::clamp_view(self.w, self.h, self.scale, self.win_w, self.win_h, self.view_x + sign * step, self.view_y)
                    };
                    if (nx, ny) != (self.view_x, self.view_y) { self.view_x = nx; self.view_y = ny; unsafe { tomoyo_cap_win_redraw(); } }
                }
                0
            }
            _ => 0,
        }
    }
}
