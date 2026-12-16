//! Toolbar action execution, final crop/bake, and HUD timer helpers for `OverlayState`.

#![cfg(windows)]

use crate::annotate::{Annotation, ToolKind, COLOR_PRESETS};
use crate::annotate_render::render_annotations;
use crate::export::{
    copy_bgra_to_clipboard, handoff_ocr_copy_direct, handoff_to_ocr_or_translate, save_bgra_by_path,
};
use crate::overlay::{CaptureMode, CaptureOutcome, DragMode, OverlayState, TIMER_WHEEL_HUD};
use crate::overlay_draw::ToolbarCmd;
use crate::overlay_text::render_text_annotations_bgra;
use crate::overlay_text_editor::TIMER_TEXT_CARET;
use crate::save_dialog::prompt_save_image_path;
use crate::screen::ScreenRect;
use crate::win_record::{RecAudio, RecFormat, RecordRequest};
use tomoyo_core::TomoyoConfig;
use windows::Win32::Foundation::HWND;
use windows::Win32::Graphics::Gdi::InvalidateRect;
use windows::Win32::UI::Input::KeyboardAndMouse::SetFocus;
use windows::Win32::UI::WindowsAndMessaging::{
    DestroyWindow, KillTimer, SetForegroundWindow, SetTimer, ShowWindow, SW_HIDE, SW_SHOW,
};

impl OverlayState {
    pub(crate) fn finish_pointer_drag(&mut self, hwnd: HWND, prev: DragMode) -> bool {
        match prev {
            DragMode::Creating(_, _) => {
                if !self.sel.is_some_and(ScreenRect::is_valid) {
                    self.sel = self.snap_motion.target().map(|c| c.rect);
                }
                if self.sel.is_some_and(ScreenRect::is_valid) {
                    match self.mode {
                        CaptureMode::QuickOcr => { self.execute_action(hwnd, ToolbarCmd::Ocr); return true; }
                        CaptureMode::QuickTranslate => { self.execute_action(hwnd, ToolbarCmd::Translate); return true; }
                        CaptureMode::ScrollLong => { self.execute_action(hwnd, ToolbarCmd::ScrollLong); return true; }
                        CaptureMode::Record => { self.record_open = true; }
                        CaptureMode::Region => {}
                    }
                }
            }
            DragMode::Drawing(_, _) => {
                if let Some(a) = self.live_ann.take() && crate::annotate_interact::should_keep_drawn_annotation(&a) {
                    self.stack.push(a);
                }
                self.pen_pts.clear();
            }
            DragMode::PendingDrawOrSelect(_, _, hit_annot) => {
                self.stack.selected = hit_annot;
            }
            DragMode::PendingTextDrag(dx, dy, ..) => {
                if let Some(ed) = self.text_editor.as_mut() {
                    ed.place_caret_at(dx, dy, self.font_face);
                    self.restart_text_caret_timer(hwnd);
                }
            }
            DragMode::MoveTextEditor(..) => {
                if let Some(ed) = self.text_editor.as_mut() {
                    ed.update_layout_and_ime_anchor(self.font_face);
                    unsafe { let _ = SetFocus(Some(ed.hwnd)); }
                }
            }
            _ => {}
        }
        false
    }
    pub(crate) fn restart_text_caret_timer(&mut self, hwnd: HWND) {
        if let Some(ed) = self.text_editor.as_mut() {
            ed.caret_visible = true;
        }
        unsafe {
            let _ = KillTimer(Some(hwnd), TIMER_TEXT_CARET);
            let _ = SetTimer(Some(hwnd), TIMER_TEXT_CARET, 530, None);
        }
    }

    pub(crate) fn commit_text_if_open(&mut self, hwnd: HWND) -> bool {
        let Some(ed) = self.text_editor.take() else {
            return false;
        };
        unsafe {
            let _ = KillTimer(Some(hwnd), TIMER_TEXT_CARET);
        }
        if let Some(ann) = ed.commit_and_close() {
            self.stack.push(ann);
        }
        unsafe {
            let _ = SetFocus(Some(hwnd));
        }
        true
    }

    pub(crate) fn cancel_text_if_open(&mut self, hwnd: HWND) -> bool {
        let Some(ed) = self.text_editor.take() else {
            return false;
        };
        unsafe {
            let _ = KillTimer(Some(hwnd), TIMER_TEXT_CARET);
        }
        if let Some(orig) = ed.cancel_and_close() {
            self.stack.push(orig);
        }
        unsafe {
            let _ = SetFocus(Some(hwnd));
        }
        true
    }

    fn finalize_cropped(&mut self, hwnd: HWND) -> Option<(u32, u32, Vec<u8>, ScreenRect)> {
        self.commit_text_if_open(hwnd);
        let sel = self.sel?.clamp_to(self.snap.width, self.snap.height);
        if !sel.is_valid() {
            return None;
        }
        crate::region_prefs::save_last_region(self.snap.origin_x, self.snap.origin_y, sel);
        let (cw, ch, mut buf) = self.snap.crop_bgra(sel)?;
        render_annotations(&mut buf, cw as i32, ch as i32, sel.x, sel.y, self.stack.items());
        render_text_annotations_bgra(&mut buf, cw as i32, ch as i32, sel.x, sel.y, self.stack.items(), self.font_face, None);
        Some((cw, ch, buf, sel))
    }

    pub(crate) fn show_wheel_hud(&mut self, hwnd: HWND, msg: String) {
        self.wheel_hud = Some(msg);
        unsafe {
            let _ = KillTimer(Some(hwnd), TIMER_WHEEL_HUD);
            let _ = SetTimer(Some(hwnd), TIMER_WHEEL_HUD, 900, None);
            let _ = InvalidateRect(Some(hwnd), None, false);
        }
    }

    pub(crate) fn execute_action(&mut self, hwnd: HWND, cmd: ToolbarCmd) {
        if !matches!(cmd, ToolbarCmd::Color(_) | ToolbarCmd::Thickness(_) | ToolbarCmd::TextBold(_)) {
            self.commit_text_if_open(hwnd);
        }
        match cmd {
            ToolbarCmd::Tool(t) => {
                self.record_open = false;
                self.tool = if self.tool == t { ToolKind::Select } else { t };
                if self.tool != ToolKind::Select {
                    self.stack.selected = None;
                }
            }
            ToolbarCmd::Color(i) => {
                self.color_idx = i.min(COLOR_PRESETS.len() - 1);
                if let Some(ed) = self.text_editor.as_mut() {
                    ed.color = COLOR_PRESETS[self.color_idx];
                    unsafe { let _ = SetFocus(Some(ed.hwnd)); }
                } else if let Some(sel_i) = self.stack.selected
                    && sel_i < self.stack.items().len()
                {
                    self.stack.save_undo_snapshot();
                    self.stack.items_mut()[sel_i].set_color(COLOR_PRESETS[self.color_idx]);
                }
            }
            ToolbarCmd::Thickness(t) => {
                let sel_is_text = self
                    .stack
                    .selected
                    .and_then(|i| self.stack.items().get(i))
                    .is_some_and(|a| matches!(a, Annotation::Text { .. }));
                if self.text_editor.is_some() || self.tool == ToolKind::Text || sel_is_text {
                    let sz = match t { 2 => 16, 4 => 22, 8 => 32, other => other.clamp(12, 64) };
                    self.text_size = sz;
                    if let Some(ed) = self.text_editor.as_mut() {
                        ed.size = sz;
                        ed.update_layout_and_ime_anchor(self.font_face);
                        unsafe { let _ = SetFocus(Some(ed.hwnd)); }
                    } else if let Some(sel_i) = self.stack.selected.filter(|&i| i < self.stack.items().len())
                        && matches!(self.stack.items().get(sel_i), Some(Annotation::Text { .. }))
                    {
                        self.stack.save_undo_snapshot();
                        if let Annotation::Text { size, .. } = &mut self.stack.items_mut()[sel_i] {
                            *size = sz;
                        }
                    }
                    self.show_wheel_hud(hwnd, format!("字号 {sz} px"));
                } else {
                    self.thickness = t.clamp(1, 20);
                    if let Some(sel_i) = self.stack.selected.filter(|&i| i < self.stack.items().len()) {
                        self.stack.save_undo_snapshot();
                        match &mut self.stack.items_mut()[sel_i] {
                            Annotation::Rect { thickness, .. }
                            | Annotation::Ellipse { thickness, .. }
                            | Annotation::Arrow { thickness, .. } => *thickness = self.thickness,
                            Annotation::Pen { thickness, highlighter, .. } => {
                                *thickness = if *highlighter {
                                    (self.thickness * 3).clamp(12, 36)
                                } else {
                                    self.thickness
                                };
                            }
                            Annotation::Mosaic { block, .. } => *block = (self.thickness * 3).clamp(6, 36),
                            _ => {}
                        }
                    }
                    self.show_wheel_hud(hwnd, format!("粗细 {} px", self.thickness));
                }
            }
            ToolbarCmd::TextBold(b) => {
                self.text_bold = b;
                if let Some(ed) = self.text_editor.as_mut() {
                    ed.bold = b;
                    ed.update_layout_and_ime_anchor(self.font_face);
                    unsafe { let _ = SetFocus(Some(ed.hwnd)); }
                } else if let Some(sel_i) = self.stack.selected.filter(|&i| i < self.stack.items().len())
                    && matches!(self.stack.items().get(sel_i), Some(Annotation::Text { .. }))
                {
                    self.stack.save_undo_snapshot();
                    if let Annotation::Text { bold, .. } = &mut self.stack.items_mut()[sel_i] {
                        *bold = b;
                    }
                }
            }
            ToolbarCmd::ShapeFilled(f) => {
                self.shape_filled = f;
                if let Some(sel_i) = self.stack.selected.filter(|&i| i < self.stack.items().len()) {
                    let changed = matches!(
                        &self.stack.items()[sel_i],
                        Annotation::Rect { filled, .. } | Annotation::Ellipse { filled, .. } if *filled != f
                    );
                    if changed {
                        self.stack.save_undo_snapshot();
                        match &mut self.stack.items_mut()[sel_i] {
                            Annotation::Rect { filled, .. } | Annotation::Ellipse { filled, .. } => {
                                *filled = f;
                            }
                            _ => {}
                        }
                    }
                }
            }
            ToolbarCmd::MosaicBlur(b) => {
                self.mosaic_blur = b;
                if let Some(sel_i) = self.stack.selected.filter(|&i| i < self.stack.items().len()) {
                    let changed = matches!(
                        &self.stack.items()[sel_i],
                        Annotation::Mosaic { blur, .. } if *blur != b
                    );
                    if changed {
                        self.stack.save_undo_snapshot();
                        if let Annotation::Mosaic { blur, .. } = &mut self.stack.items_mut()[sel_i] {
                            *blur = b;
                        }
                    }
                }
            }
            ToolbarCmd::Undo => {
                if self.stack.undo() {
                    self.show_wheel_hud(hwnd, "已撤销".into());
                }
            }
            ToolbarCmd::Record => {
                self.record_open = !self.record_open;
                if self.record_open {
                    self.tool = ToolKind::Select;
                    self.stack.selected = None;
                }
            }
            ToolbarCmd::RecFormat(g) => {
                self.rec_is_gif = g;
                if g && self.rec_fps > 30 {
                    self.rec_fps = 30;
                }
            }
            ToolbarCmd::RecFps(f) => { self.rec_fps = f; }
            ToolbarCmd::RecAudio(a) => { self.rec_audio = a; }
            ToolbarCmd::RecCursor => { self.rec_cursor = !self.rec_cursor; }
            ToolbarCmd::RecStart => {
                if let Some(s) = self.sel.filter(|r| r.is_valid()) {
                    let r = s.clamp_to(self.snap.width, self.snap.height);
                    let mut cfg = TomoyoConfig::load_or_create();
                    cfg.capture.record_format = if self.rec_is_gif { "gif" } else { "mp4" }.into();
                    cfg.capture.record_fps = self.rec_fps;
                    cfg.capture.record_audio = match self.rec_audio { 1 => "system", 2 => "mic", 3 => "both", _ => "none" }.into();
                    cfg.capture.record_cursor = self.rec_cursor;
                    let _ = cfg.save();
                    self.outcome = Some(CaptureOutcome::Record(RecordRequest {
                        screen_x: self.snap.origin_x + r.x,
                        screen_y: self.snap.origin_y + r.y,
                        width: r.w,
                        height: r.h,
                        format: if self.rec_is_gif { RecFormat::Gif } else { RecFormat::Mp4 },
                        fps: self.rec_fps,
                        audio: match self.rec_audio { 1 => RecAudio::System, 2 => RecAudio::Mic, 3 => RecAudio::Both, _ => RecAudio::None },
                        include_cursor: self.rec_cursor,
                        save_dir: self.save_dir.clone(),
                    }));
                    unsafe { let _ = DestroyWindow(hwnd); }
                    return;
                }
            }
            ToolbarCmd::ScrollLong => {
                if let Some(s) = self.sel.filter(|r| r.is_valid()) {
                    let r = s.clamp_to(self.snap.width, self.snap.height);
                    self.outcome = Some(CaptureOutcome::ScrollLong {
                        screen_x: self.snap.origin_x + r.x,
                        screen_y: self.snap.origin_y + r.y,
                        width: r.w,
                        height: r.h,
                        save_dir: self.save_dir.clone(),
                    });
                    unsafe { let _ = DestroyWindow(hwnd); }
                    return;
                }
            }
            ToolbarCmd::Cancel => {
                self.outcome = Some(CaptureOutcome::Done);
                unsafe { let _ = DestroyWindow(hwnd); }
                return;
            }
            ToolbarCmd::Copy => {
                if let Some((w, h, buf, _)) = self.finalize_cropped(hwnd) {
                    let _ = copy_bgra_to_clipboard(w, h, &buf);
                }
                self.outcome = Some(CaptureOutcome::Done);
                unsafe { let _ = DestroyWindow(hwnd); }
                return;
            }
            ToolbarCmd::Save => {
                if let Some((w, h, buf, _)) = self.finalize_cropped(hwnd) {
                    unsafe { let _ = ShowWindow(hwnd, SW_HIDE); }
                    if let Some(path) = prompt_save_image_path(None, &self.save_dir) {
                        let _ = save_bgra_by_path(&path, w, h, &buf);
                        let _ = copy_bgra_to_clipboard(w, h, &buf);
                        self.outcome = Some(CaptureOutcome::Done);
                        unsafe { let _ = DestroyWindow(hwnd); }
                        return;
                    }
                    unsafe {
                        let _ = ShowWindow(hwnd, SW_SHOW);
                        let _ = SetForegroundWindow(hwnd);
                        let _ = InvalidateRect(Some(hwnd), None, false);
                    }
                    return;
                }
                self.outcome = Some(CaptureOutcome::Done);
                unsafe { let _ = DestroyWindow(hwnd); }
                return;
            }
            ToolbarCmd::Pin => {
                self.outcome = Some(if let Some((w, h, buf, r)) = self.finalize_cropped(hwnd) {
                    CaptureOutcome::Pin {
                        width: w,
                        height: h,
                        bgra: buf,
                        screen_x: self.snap.origin_x + r.x,
                        screen_y: self.snap.origin_y + r.y,
                    }
                } else {
                    CaptureOutcome::Done
                });
                unsafe { let _ = DestroyWindow(hwnd); }
                return;
            }
            ToolbarCmd::OcrCopy => {
                if let Some((w, h, buf, _)) = self.finalize_cropped(hwnd) {
                    unsafe { let _ = DestroyWindow(hwnd); }
                    let _ = handoff_ocr_copy_direct(w, h, &buf);
                    self.outcome = Some(CaptureOutcome::Done);
                    return;
                }
                self.outcome = Some(CaptureOutcome::Done);
                unsafe { let _ = DestroyWindow(hwnd); }
                return;
            }
            ToolbarCmd::Ocr | ToolbarCmd::Translate => {
                let is_tr = cmd == ToolbarCmd::Translate;
                if let Some((w, h, buf, _)) = self.finalize_cropped(hwnd) {
                    unsafe { let _ = DestroyWindow(hwnd); }
                    let _ = handoff_to_ocr_or_translate(w, h, &buf, is_tr);
                    self.outcome = Some(CaptureOutcome::Done);
                    return;
                }
                self.outcome = Some(CaptureOutcome::Done);
                unsafe { let _ = DestroyWindow(hwnd); }
                return;
            }
        }
        unsafe { let _ = InvalidateRect(Some(hwnd), None, false); }
    }
}
