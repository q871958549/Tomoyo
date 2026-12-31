//! Linux Pin-to-Desktop Cairo dual-speed rendering, async OCR polling & modeless pointer dispatch.

use crate::linux_pin::{
    active_monitor_metrics, on_pin_menu_cmd, tomoyo_cap_cairo_blit_bgra,
    tomoyo_cap_cairo_draw_toast, tomoyo_cap_pin_popup_menu, tomoyo_cap_pin_set_opacity,
    tomoyo_cap_set_cursor, tomoyo_cap_win_begin_drag, tomoyo_cap_win_get_pos,
    tomoyo_cap_win_move_resize_top, tomoyo_cap_win_redraw, PinState,
};
use crate::linux_pin_actions::{CacheKey, DragMode, DragState};
use crate::pin_ocr_select::{paint_ocr_overlay_f32, parse_ocr_boxes_json};
use crate::pin_resample::{
    draw_pin_border, draw_pin_crop_rect, draw_pin_scrollbars_f32, draw_pixel_grid_f32,
    fill_rect_blend, format_color, resample_viewport_bgra, sample_pixel_rgb, stroke_rect_blend,
    ColorCopyFormat, PixelFilterMode,
};
use crate::pin_view::{self, ResizeEdge};
use crate::screen::ScreenRect;
use std::ffi::{c_char, c_int, c_void, CString};
use std::process::Command;
use std::time::Instant;

unsafe extern "C" {
    fn tomoyo_cap_pango_draw(
        cr: *mut c_void, font_desc: *const c_char, rgb: u32, align: c_int, wrap: c_int,
        text: *const c_char, x: f64, y: f64, w: f64, h: f64,
    );
}

fn filter_id(m: PixelFilterMode) -> u8 {
    match m { PixelFilterMode::Auto => 0, PixelFilterMode::Nearest => 1, PixelFilterMode::Smooth => 2 }
}

impl PinState {
    pub(crate) fn update_hover_at(&mut self, x: i32, y: i32, shift: bool, force_redraw: bool) {
        let explicit_select = !self.ocr.boxes.is_empty() && self.mini_thumb.is_none() && (self.ocr.active || shift);
        let select_ready = explicit_select || (!self.ocr.boxes.is_empty() && self.mini_thumb.is_none() && self.ocr.has_selection());
        let edge = if self.mini_thumb.is_none() { pin_view::hit_resize_edge(x, y, self.win_w, self.win_h, 5) } else { ResizeEdge::None };
        let (ix, iy) = pin_view::screen_to_image_f32(x, y, self.scale, self.view_x, self.view_y);
        let pill_hit = self.ocr.action_pill_rects(self.win_w, self.win_h, self.scale, self.view_x, self.view_y).is_some_and(|(bg, _, _)| bg.contains(x, y));
        let h = if select_ready { self.ocr.hit_box_at(ix, iy) } else { None };
        let c = if pill_hit { 1 } else if edge != ResizeEdge::None {
            match edge { ResizeEdge::Left | ResizeEdge::Right => 6, ResizeEdge::Top | ResizeEdge::Bottom => 5, ResizeEdge::TopLeft | ResizeEdge::BottomRight => 3, _ => 4 }
        } else if self.space_held { 1 } else if h.is_some() { 7 } else if explicit_select { 0 } else { 2 };
        unsafe { tomoyo_cap_set_cursor(c); }
        let dirty = h != self.ocr_hovered;
        if dirty { self.ocr_hovered = h; }
        if dirty || force_redraw || (self.scale >= 4.0 && self.mini_thumb.is_none()) { unsafe { tomoyo_cap_win_redraw(); } }
    }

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
                    if !self.ocr_silent_load {
                        if !self.ocr.boxes.is_empty() {
                            self.ocr.active = true;
                            self.show_toast("划选模式已开启 · 可直接拖选文字（再按 T/Esc 退出）");
                        } else {
                            self.show_toast(if self.ocr.full_text.is_empty() { "未检测到文字" } else { "引擎未返回词框" });
                        }
                    }
                }
                Ok(Err(e)) => if !self.ocr_silent_load { self.show_toast(format!("识别失败: {e}")); },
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
        if self.hq_refine_at.is_some_and(|t| now >= t) { self.hq_refine_at = None; }
        if self.toast_until.is_some_and(|u| now >= u) { self.toast_until = None; self.toast_text.clear(); }
        if self.copy_flash_until.is_some_and(|u| now >= u) { self.copy_flash_until = None; }
        let fast = self.hq_refine_at.is_some();
        let (cw, ch) = (dw.max(1), dh.max(1));
        (self.win_w, self.win_h) = (cw, ch);
        let draw_scale = if self.mini_thumb.is_some() {
            (cw as f32 / self.w.max(1) as f32).min(ch as f32 / self.h.max(1) as f32).max(0.05)
        } else { self.scale };
        let (vx, vy) = if self.mini_thumb.is_some() { (0.0f32, 0.0f32) } else { (self.view_x, self.view_y) };
        let need_grid = self.mini_thumb.is_none() && self.show_pixel_grid && draw_scale >= 4.0;
        let key = CacheKey { cw, ch, vx_q: (vx * 16.0).round() as i32, vy_q: (vy * 16.0).round() as i32, scale_bits: draw_scale.to_bits(), filter: filter_id(self.filter_mode), grid: need_grid, fast };
        let needed = (cw as usize) * (ch as usize) * 4;
        if self.cache_key != Some(key) || self.cache_base.len() != needed {
            self.cache_base.resize(needed, 0);
            resample_viewport_bgra(&self.bgra, self.w, self.h, vx, vy, draw_scale, &mut self.cache_base, cw, ch, self.filter_mode, fast);
            if need_grid { draw_pixel_grid_f32(&mut self.cache_base, cw, ch, draw_scale, vx, vy); }
            self.cache_key = Some(key);
        }
        self.cache_frame.resize(needed, 0);
        self.cache_frame.copy_from_slice(&self.cache_base);
        let mut pill_opt = None;
        if self.mini_thumb.is_none() {
            paint_ocr_overlay_f32(&mut self.cache_frame, cw, ch, draw_scale, vx, vy, &self.ocr, self.ocr_hovered);
            if let Some((bg, cp, tr)) = self.ocr.action_pill_rects(cw, ch, draw_scale, vx, vy) {
                fill_rect_blend(&mut self.cache_frame, cw, ch, bg, (15, 23, 42), 0.90);
                stroke_rect_blend(&mut self.cache_frame, cw, ch, bg, (100, 116, 139), 0.72);
                fill_rect_blend(&mut self.cache_frame, cw, ch, ScreenRect { x: bg.x + bg.w / 2, y: bg.y + 5, w: 1, h: (bg.h - 10).max(1) }, (148, 163, 184), 0.45);
                pill_opt = Some((cp, tr));
            }
            if let Some(c) = self.crop_rect { draw_pin_crop_rect(&mut self.cache_frame, cw, ch, c); }
            draw_pin_scrollbars_f32(&mut self.cache_frame, cw, ch, self.w, self.h, draw_scale, vx, vy);
        }
        let border = if self.copy_flash_until.is_some() { (34, 197, 94) }
            else if self.click_through { (139, 92, 246) }
            else if self.ocr.active { (16, 185, 129) }
            else { (59, 130, 246) };
        let preserve_top = self.source_text.is_some() && self.copy_flash_until.is_none()
            && !self.click_through && !self.ocr.active && self.mini_thumb.is_none();
        if !preserve_top {
            draw_pin_border(&mut self.cache_frame, cw, ch, border);
        }
        unsafe { tomoyo_cap_cairo_blit_bgra(cr, self.cache_frame.as_ptr(), cw, ch, cw, ch); }
        if let Some((cp, tr)) = pill_opt {
            unsafe {
                tomoyo_cap_pango_draw(cr, c"Sans 9".as_ptr(), 0xF8FAFC, 1, 0, c"复制".as_ptr(), cp.x as f64, cp.y as f64, cp.w as f64, cp.h as f64);
                tomoyo_cap_pango_draw(cr, c"Sans 9".as_ptr(), 0xF8FAFC, 1, 0, c"翻译".as_ptr(), tr.x as f64, tr.y as f64, tr.w as f64, tr.h as f64);
            }
        }
        let mut toast = if !self.toast_text.is_empty() && self.toast_until.is_some() { self.toast_text.clone() } else { String::new() };
        if toast.is_empty() && pill_opt.is_none() && self.mini_thumb.is_none() && draw_scale >= 4.0 && let Some((px, py)) = self.hover_pt {
            let (ix, iy) = pin_view::screen_to_image_f32(px, py, draw_scale, vx, vy);
            if let Some((r, g, b)) = sample_pixel_rgb(&self.bgra, self.w, self.h, ix, iy) {
                toast = format!("({ix},{iy}) {}", format_color(r, g, b, ColorCopyFormat::Hex));
            }
        }
        if !toast.is_empty() && let Ok(cs) = CString::new(toast) {
            unsafe { tomoyo_cap_cairo_draw_toast(cr, cs.as_ptr(), cw, ch); }
        }
        if self.hq_refine_at.is_some() || self.toast_until.is_some() || self.copy_flash_until.is_some() || self.ocr_rx.is_some() || self.silent_ocr_rx.is_some() {
            self.schedule_poll();
        }
    }

    pub(crate) fn handle_mouse(&mut self, kind: c_int, x: c_int, y: c_int, d: c_int, btn: c_int) -> c_int {
        let ctx_ptr = self as *mut PinState as *mut c_void;
        match kind {
            3 if btn == 1 => {
                let shift = (d & (1 << 0)) != 0 || self.shift_held;
                let word_ctx = !self.ocr.boxes.is_empty() && self.mini_thumb.is_none() && (self.ocr.active || shift || self.ocr.has_selection());
                let (ix, iy) = pin_view::screen_to_image_f32(x, y, self.scale, self.view_x, self.view_y);
                if word_ctx && self.ocr.hit_box_at(ix, iy).is_some() {
                    self.drag.mode = DragMode::None;
                    self.click_streak = 3;
                    self.ocr.select_line_at(ix, iy);
                    unsafe { tomoyo_cap_win_redraw(); }
                }
                0
            }
            2 if btn == 1 => {
                let shift = (d & (1 << 0)) != 0 || self.shift_held;
                let word_ctx = !self.ocr.boxes.is_empty() && self.mini_thumb.is_none() && (self.ocr.active || shift || self.ocr.has_selection());
                let (ix, iy) = pin_view::screen_to_image_f32(x, y, self.scale, self.view_x, self.view_y);
                if self.mini_thumb.is_some() {
                    self.drag.mode = DragMode::None;
                    self.toggle_mini_thumb();
                } else if word_ctx && self.ocr.hit_box_at(ix, iy).is_some() {
                    self.drag.mode = DragMode::None;
                    self.ocr.select_word_at(ix, iy);
                    unsafe { tomoyo_cap_win_redraw(); }
                } else if !self.ocr.active {
                    self.drag.mode = DragMode::PendingClose;
                } else {
                    self.drag.mode = DragMode::None;
                    if self.ocr.has_selection() { self.ocr.clear_selection(); unsafe { tomoyo_cap_win_redraw(); } }
                }
                0
            }
            1 if btn == 3 => {
                let fl = CString::new(self.filter_mode.label()).unwrap_or_default();
                let has_closed = c_int::from(crate::pin_history::has_closed_pins());
                unsafe {
                    tomoyo_cap_pin_popup_menu(
                        c_int::from(self.source_text.is_some()), self.opacity, c_int::from(self.click_through),
                        c_int::from(self.ocr.active), c_int::from(self.mini_thumb.is_some()), c_int::from(self.show_pixel_grid),
                        has_closed, fl.as_ptr(), on_pin_menu_cmd, ctx_ptr,
                    );
                }
                0
            }
            1 if btn == 2 => {
                self.drag = DragState { mode: DragMode::PanView, moved: false, start_x: x, start_y: y, start_win: ScreenRect::default(), start_view: (self.view_x, self.view_y) };
                0
            }
            1 if btn == 1 => {
                if self.mini_thumb.is_none()
                    && let Some((bg, cp_r, tr_r)) = self.ocr.action_pill_rects(self.win_w, self.win_h, self.scale, self.view_x, self.view_y)
                {
                    if cp_r.contains(x, y) {
                        self.copy_primary();
                        if !self.ocr.active { self.ocr.clear_selection(); unsafe { tomoyo_cap_win_redraw(); } }
                        return 0;
                    }
                    if tr_r.contains(x, y) { self.start_async_translate(); return 0; }
                    if bg.contains(x, y) { return 0; }
                }
                let (shift, ctrl, alt) = ((d & (1 << 0)) != 0 || self.shift_held, (d & (1 << 2)) != 0, (d & (1 << 3)) != 0);
                let edge = if self.mini_thumb.is_none() { pin_view::hit_resize_edge(x, y, self.win_w, self.win_h, 5) } else { ResizeEdge::None };
                let (ix, iy) = pin_view::screen_to_image_f32(x, y, self.scale, self.view_x, self.view_y);
                let (mut wx, mut wy) = (0, 0);
                let has_pos = unsafe { tomoyo_cap_win_get_pos(&mut wx, &mut wy) != 0 };
                let hit_ocr = if !self.ocr.boxes.is_empty() && self.mini_thumb.is_none() { self.ocr.hit_box_at(ix, iy) } else { None };
                let explicit_select = !self.ocr.boxes.is_empty() && self.mini_thumb.is_none() && (self.ocr.active || shift);
                if edge != ResizeEdge::None {
                    let (sx, sy, win_x) = if has_pos { (wx + x, wy + y, wx) } else { (x, y, i32::MIN) };
                    self.drag = DragState { mode: DragMode::ResizeEdge(edge), moved: false, start_x: sx, start_y: sy, start_win: ScreenRect { x: win_x, y: wy, w: self.win_w, h: self.win_h }, start_view: (self.view_x, self.view_y) };
                } else if alt && self.mini_thumb.is_none() {
                    self.crop_rect = Some(ScreenRect { x, y, w: 1, h: 1 });
                    self.drag = DragState { mode: DragMode::CropSelect, moved: false, start_x: x, start_y: y, start_win: ScreenRect::default(), start_view: (0.0, 0.0) };
                } else if self.space_held && self.mini_thumb.is_none() {
                    self.drag = DragState { mode: DragMode::PanView, moved: false, start_x: x, start_y: y, start_win: ScreenRect::default(), start_view: (self.view_x, self.view_y) };
                } else if ctrl && hit_ocr.is_some() && let Some(url) = self.ocr.hit_link_at(ix, iy).map(str::to_string) {
                    let _ = Command::new("xdg-open").arg(&url).spawn();
                    self.show_toast("已打开链接"); return 0;
                } else if explicit_select || (hit_ocr.is_some() && self.ocr.has_selection()) {
                    let now = Instant::now();
                    let near = (x - self.last_click_pt.0).abs() <= 4 && (y - self.last_click_pt.1).abs() <= 4;
                    self.click_streak = if near && self.last_click_at.is_some_and(|t| now.duration_since(t).as_millis() <= 420) { (self.click_streak % 3) + 1 } else { 1 };
                    (self.last_click_at, self.last_click_pt) = (Some(now), (x, y));
                    if self.click_streak == 2 { self.ocr.select_word_at(ix, iy); }
                    else if self.click_streak == 3 { self.ocr.select_line_at(ix, iy); }
                    else { self.ocr.begin_drag(ix, iy); }
                    self.drag = DragState { mode: DragMode::OcrSelect, moved: false, start_x: x, start_y: y, start_win: ScreenRect::default(), start_view: (0.0, 0.0) };
                    unsafe { tomoyo_cap_win_redraw(); }
                } else {
                    if self.ocr.has_selection() { self.ocr.clear_selection(); unsafe { tomoyo_cap_win_redraw(); } }
                    self.drag = DragState { mode: DragMode::PendingMove, moved: false, start_x: x, start_y: y, start_win: ScreenRect { x: wx, y: wy, w: self.win_w, h: self.win_h }, start_view: (0.0, 0.0) };
                }
                0
            }
            5 => {
                self.hover_pt = Some((x, y));
                if self.drag.mode == DragMode::None {
                    let shift = (d & (1 << 0)) != 0 || self.shift_held;
                    self.update_hover_at(x, y, shift, false);
                    return 0;
                }
                if (x - self.drag.start_x).abs() >= 1 || (y - self.drag.start_y).abs() >= 1 { self.drag.moved = true; }
                match self.drag.mode {
                    DragMode::PendingMove if self.drag.moved => {
                        let (mut wx, mut wy) = (0, 0);
                        unsafe { let _ = tomoyo_cap_win_get_pos(&mut wx, &mut wy); }
                        self.drag.mode = DragMode::None;
                        unsafe { tomoyo_cap_win_begin_drag(1, wx + x, wy + y); }
                    }
                    DragMode::PanView => {
                        let inv = 1.0 / self.scale.max(0.05);
                        let (nx, ny) = pin_view::clamp_view_f32(self.w, self.h, self.scale, self.win_w, self.win_h, self.drag.start_view.0 - (x - self.drag.start_x) as f32 * inv, self.drag.start_view.1 - (y - self.drag.start_y) as f32 * inv);
                        if (nx - self.view_x).abs() > 0.25 || (ny - self.view_y).abs() > 0.25 { (self.view_x, self.view_y) = (nx, ny); self.schedule_hq_refine(); unsafe { tomoyo_cap_win_redraw(); } }
                    }
                    DragMode::ResizeEdge(edge) => {
                        let (mx, my, mw, mh, _) = active_monitor_metrics();
                        if self.drag.start_win.x == i32::MIN {
                            let sr = ScreenRect { x: 0, y: 0, w: self.drag.start_win.w, h: self.drag.start_win.h };
                            let (nr, ns) = pin_view::compute_edge_resize(edge, sr, x - self.drag.start_x, y - self.drag.start_y, self.w, self.h, ScreenRect { x: 0, y: 0, w: mw, h: mh });
                            if nr.w != self.win_w || nr.h != self.win_h {
                                self.scale = ns;
                                let (vx, vy) = pin_view::clamp_view_f32(self.w, self.h, ns, nr.w, nr.h, self.view_x, self.view_y);
                                (self.view_x, self.view_y, self.win_w, self.win_h) = (vx, vy, nr.w, nr.h);
                                unsafe { crate::linux_pin::tomoyo_cap_win_resize_top(nr.w, nr.h); }
                                self.schedule_hq_refine();
                                self.show_toast(format!("{}%", (ns * 100.0).round() as i32));
                            }
                        } else {
                            let (mut wx, mut wy) = (0, 0);
                            unsafe { let _ = tomoyo_cap_win_get_pos(&mut wx, &mut wy); }
                            let (nr, ns) = pin_view::compute_edge_resize(edge, self.drag.start_win, (wx + x) - self.drag.start_x, (wy + y) - self.drag.start_y, self.w, self.h, ScreenRect { x: mx, y: my, w: mw, h: mh });
                            if nr.w != self.win_w || nr.h != self.win_h {
                                self.scale = ns;
                                let (vx, vy) = pin_view::clamp_view_f32(self.w, self.h, ns, nr.w, nr.h, self.view_x, self.view_y);
                                (self.view_x, self.view_y, self.win_w, self.win_h) = (vx, vy, nr.w, nr.h);
                                unsafe { tomoyo_cap_win_move_resize_top(nr.x, nr.y, nr.w, nr.h); }
                                self.schedule_hq_refine();
                                self.show_toast(format!("{}%", (ns * 100.0).round() as i32));
                            }
                        }
                    }
                    DragMode::CropSelect => {
                        self.crop_rect = Some(ScreenRect { x: self.drag.start_x.min(x), y: self.drag.start_y.min(y), w: (x - self.drag.start_x).abs().max(1), h: (y - self.drag.start_y).abs().max(1) });
                        unsafe { tomoyo_cap_win_redraw(); }
                    }
                    DragMode::OcrSelect if self.click_streak <= 1 => {
                        let (ix, iy) = pin_view::screen_to_image_f32(x, y, self.scale, self.view_x, self.view_y);
                        self.ocr.update_drag(ix, iy);
                        unsafe { tomoyo_cap_win_redraw(); }
                    }
                    _ => {}
                }
                0
            }
            4 => {
                let (mode, moved) = (self.drag.mode, self.drag.moved);
                self.drag.mode = DragMode::None;
                if mode == DragMode::PendingClose && btn == 1 { self.save_closed_snapshot(); return 1; }
                if btn == 2 && !moved { self.save_closed_snapshot(); return 1; }
                if mode == DragMode::CropSelect && let Some(crop) = self.crop_rect.take() {
                    if crop.w >= 6 && crop.h >= 6 { self.copy_crop_rect(crop); }
                    unsafe { tomoyo_cap_win_redraw(); }
                } else if mode == DragMode::OcrSelect {
                    self.ocr.end_drag();
                    unsafe { tomoyo_cap_win_redraw(); }
                }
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
                    let step = (132.0 / self.scale.max(0.05)).max(1.0);
                    let sign = if d > 0 { -1.0 } else { 1.0 };
                    let (nx, ny) = if can_y && !(shift && can_x) {
                        pin_view::clamp_view_f32(self.w, self.h, self.scale, self.win_w, self.win_h, self.view_x, self.view_y + sign * step)
                    } else {
                        pin_view::clamp_view_f32(self.w, self.h, self.scale, self.win_w, self.win_h, self.view_x + sign * step, self.view_y)
                    };
                    if (nx - self.view_x).abs() > 0.2 || (ny - self.view_y).abs() > 0.2 {
                        (self.view_x, self.view_y) = (nx, ny);
                        self.schedule_hq_refine();
                        unsafe { tomoyo_cap_win_redraw(); }
                    }
                }
                0
            }
            _ => 0,
        }
    }
}
