//! Native Linux GTK3/Cairo fullscreen capture overlay with smart pre-selection & Pango HUD.

use crate::annotate::{Annotation, AnnotationStack, ToolKind};
use crate::annotate_render::render_annotations;
use crate::export::{
    copy_bgra_to_clipboard, handoff_ocr_copy_direct, handoff_to_ocr_or_translate,
};
use crate::linux_overlay_draw::on_draw;
use crate::linux_overlay_input::{on_key_cb, on_mouse_cb};
use crate::linux_record::{has_valid_monitor_token, RecAudio, RecFormat, RecordRequest};
use crate::overlay_draw::{
    build_toolbar_layout, precompute_dimmed, precompute_hover_dimmed, ToolbarCmd, ToolbarLayout,
    ToolbarStyleState,
};
use crate::screen::{capture_virtual_desktop, DesktopSnapshot, ScreenRect};
use crate::snap_detect::{build_linux_snap_context, SnapContext};
use crate::snap_motion::{SnapMotion, SnapTickRequest};
use std::ffi::{c_char, c_int, c_void, CString};
use tomoyo_core::{CaptureToolHotkeys, TomoyoConfig};

unsafe extern "C" {
    fn tomoyo_cap_win_run(
        w: c_int, h: c_int, fullscreen: c_int, x: c_int, y: c_int, ctx: *mut c_void,
        on_draw: unsafe extern "C" fn(*mut c_void, *mut c_void, c_int, c_int),
        on_key: unsafe extern "C" fn(*mut c_void, u32, u32) -> c_int,
        on_mouse: unsafe extern "C" fn(*mut c_void, c_int, c_int, c_int, c_int, c_int) -> c_int,
    ) -> *mut c_void;
    pub(super) fn tomoyo_cap_win_redraw();
    pub(super) fn tomoyo_cap_schedule_redraw(ms: c_int);
    pub(super) fn tomoyo_cap_set_cursor(kind: c_int);
    fn tomoyo_cap_bake_pango_text(
        bgra: *mut u8, w: c_int, h: c_int, font_desc: *const c_char, rgb: u32, text: *const c_char, x: f64, y: f64,
    );
    pub(super) fn tomoyo_cap_prompt_text(title: *const c_char) -> *mut c_char;
    pub(super) fn tomoyo_cap_free(p: *mut c_void);
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CaptureMode { Region, QuickOcr, QuickTranslate, Record, ScrollLong }

pub enum CaptureOutcome {
    Done,
    SaveAs { width: u32, height: u32, bgra: Vec<u8>, save_dir: String },
    Pin { width: u32, height: u32, bgra: Vec<u8>, screen_x: i32, screen_y: i32 },
    ScrollLong(crate::linux_scroll::ScrollRequest),
    Record(RecordRequest),
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Drag {
    None,
    Creating(i32, i32),
    Moving(i32, i32, ScreenRect),
    Resizing(usize, ScreenRect),
    Annotating(i32, i32),
    MoveAnnot(usize, i32, i32),
    PendingMoveAnnot(usize, i32, i32),
    PendingDrawOrSelect(i32, i32, Option<usize>),
    EditControl(usize, usize),
}

pub(super) struct OverlayState {
    pub mode: CaptureMode,
    pub snap: DesktopSnapshot,
    pub snap_ctx: SnapContext,
    pub snap_motion: SnapMotion,
    pub start_time: std::time::Instant,
    pub snap_timer_deadline: Option<std::time::Instant>,
    pub dimmed: Vec<u8>,
    pub hover_dimmed: Vec<u8>,
    pub frame_buf: Vec<u8>,
    pub sel: Option<ScreenRect>,
    pub drag: Drag,
    pub cursor: (i32, i32),
    pub cursor_kind: c_int,
    pub export_on_exit: Option<ToolbarCmd>,
    pub tool: ToolKind,
    pub color_idx: usize,
    pub thickness: i32,
    pub step_radius: i32,
    pub text_size: i32,
    pub shape_filled: bool,
    pub mosaic_blur: bool,
    pub hex_lower: bool,
    pub rgb_mode: bool,
    pub record_open: bool,
    pub rec_is_gif: bool,
    pub rec_fps: u8,
    pub rec_audio: u8,
    pub rec_cursor: bool,
    pub has_monitor_token: bool,
    pub ann_stack: AnnotationStack,
    pub live_ann: Option<Annotation>,
    pub pen_pts: Vec<(i32, i32)>,
    pub hovered_annot: Option<usize>,
    pub hovered_arrow_preview: Option<usize>,
    pub hovered_ctrl: Option<(usize, usize)>,
    pub wheel_hud: Option<(String, std::time::Instant)>,
    pub layout: ToolbarLayout,
    pub hovered_cmd: Option<ToolbarCmd>,
    pub save_dir: String,
    pub hotkeys: CaptureToolHotkeys,
    pub outcome: CaptureOutcome,
    pub win_dims: (i32, i32),
}

impl OverlayState {
    pub(super) fn now_ms(&self) -> u64 {
        self.start_time.elapsed().as_millis() as u64
    }

    pub(super) fn schedule_snap_tick(&mut self, tick: SnapTickRequest) {
        if let Some(ms) = tick.next_timer_ms {
            let want = std::time::Instant::now() + std::time::Duration::from_millis(ms.max(10) as u64);
            let need = self.snap_timer_deadline.is_none_or(|cur| want < cur);
            if need {
                self.snap_timer_deadline = Some(want);
                unsafe { tomoyo_cap_schedule_redraw(ms.max(10) as c_int); }
            }
        }
    }

    pub(super) fn map_pt(&self, wx: i32, wy: i32) -> (i32, i32) {
        let (ww, wh) = (self.win_dims.0.max(1) as i64, self.win_dims.1.max(1) as i64);
        (
            ((((wx as i64) * (self.snap.width as i64)) / ww) as i32).clamp(0, self.snap.width - 1),
            ((((wy as i64) * (self.snap.height as i64)) / wh) as i32).clamp(0, self.snap.height - 1),
        )
    }

    pub(super) fn rebuild_layout(&mut self) {
        self.layout = match self.sel.filter(|r| r.is_valid()) {
            Some(sel) => build_toolbar_layout(
                sel,
                self.snap.width,
                self.snap.height,
                &ToolbarStyleState {
                    active_tool: self.tool,
                    active_color: self.color_idx,
                    active_thickness: self.thickness,
                    text_size: self.text_size,
                    text_bold: false,
                    shape_filled: self.shape_filled,
                    mosaic_blur: self.mosaic_blur,
                    allow_record: true,
                    record_open: self.record_open,
                    rec_is_gif: self.rec_is_gif,
                    rec_fps: self.rec_fps,
                    rec_audio: self.rec_audio,
                    rec_cursor: self.rec_cursor,
                },
                &self.hotkeys,
            ),
            None => ToolbarLayout::default(),
        };
    }

    pub(super) fn show_wheel_hud(&mut self, msg: String) {
        self.wheel_hud = Some((msg, std::time::Instant::now() + std::time::Duration::from_millis(900)));
        unsafe { tomoyo_cap_schedule_redraw(920); }
    }

    pub(super) fn update_hover_cursor(&mut self) {
        let handle_kind = |idx: usize, h_idx: usize| match self.ann_stack.items().get(idx) {
            Some(Annotation::Rect { .. } | Annotation::Ellipse { .. } | Annotation::Mosaic { .. }) => cursor_kind_for_handle(h_idx),
            Some(Annotation::Arrow { .. }) => 1,
            _ => 2,
        };
        let kind = if self.hovered_cmd.is_some() { 1 }
        else if let Drag::EditControl(idx, h_idx) = self.drag { handle_kind(idx, h_idx) }
        else if matches!(self.drag, Drag::PendingDrawOrSelect(..)) { 0 }
        else if matches!(self.drag, Drag::Moving(..) | Drag::MoveAnnot(..) | Drag::PendingMoveAnnot(..)) { 2 }
        else if let Drag::Resizing(h, _) = self.drag { cursor_kind_for_handle(h) }
        else if self.drag == Drag::None && let Some((idx, h_idx)) = self.hovered_ctrl { handle_kind(idx, h_idx) }
        else if self.hovered_annot.is_some() { 2 }
        else if let Some(s) = self.sel.filter(|_| self.drag == Drag::None && self.tool == ToolKind::Select) {
            if let Some(h) = crate::overlay_draw::hit_test_handle(s, self.cursor.0, self.cursor.1) { cursor_kind_for_handle(h) }
            else if s.contains(self.cursor.0, self.cursor.1) { 2 } else { 0 }
        } else { 0 };
        if self.cursor_kind != kind {
            self.cursor_kind = kind;
            unsafe { tomoyo_cap_set_cursor(kind); }
        }
    }

    fn save_record_prefs(&self) {
        let mut cfg = TomoyoConfig::load_or_create();
        cfg.capture.record_format = if self.rec_is_gif { "gif" } else { "mp4" }.into();
        cfg.capture.record_fps = self.rec_fps;
        cfg.capture.record_audio = match self.rec_audio { 1 => "system", 2 => "mic", 3 => "both", _ => "none" }.into();
        cfg.capture.record_cursor = self.rec_cursor;
        let _ = cfg.save();
    }

    fn export_sel(&self) -> Option<(u32, u32, Vec<u8>, ScreenRect)> {
        let r = self.sel?.clamp_to(self.snap.width, self.snap.height);
        crate::region_prefs::save_last_region(self.snap.origin_x, self.snap.origin_y, r);
        let (w, h, mut buf) = self.snap.crop_bgra(r)?;
        if !self.ann_stack.items().is_empty() {
            render_annotations(&mut buf, w as i32, h as i32, r.x, r.y, self.ann_stack.items());
            for ann in self.ann_stack.items() {
                if let Annotation::Text { x, y, text, size, color, bold } = ann
                    && !text.trim().is_empty()
                    && let Ok(cs) = CString::new(text.as_str())
                {
                    let wt = if *bold { "Bold " } else { "Medium " };
                    let f = CString::new(format!("sans-serif {wt}{}px", (*size).max(12))).unwrap();
                    let rgb = ((color.0 as u32) << 16) | ((color.1 as u32) << 8) | (color.2 as u32);
                    unsafe {
                        tomoyo_cap_bake_pango_text(
                            buf.as_mut_ptr(), w as i32, h as i32, f.as_ptr(), rgb, cs.as_ptr(),
                            (x - r.x) as f64, (y - r.y) as f64,
                        );
                    }
                }
            }
        }
        Some((w, h, buf, r))
    }

    pub(super) fn exec_cmd(&mut self, cmd: ToolbarCmd) -> bool {
        match cmd {
            ToolbarCmd::Tool(t) => {
                self.record_open = false;
                self.tool = if self.tool == t { ToolKind::Select } else { t };
                if self.tool != ToolKind::Select { self.ann_stack.selected = None; }
                self.rebuild_layout();
            }
            ToolbarCmd::Record => {
                self.record_open = !self.record_open;
                if self.record_open { self.tool = ToolKind::Select; self.ann_stack.selected = None; }
                self.rebuild_layout();
            }
            ToolbarCmd::RecFormat(gif) => { self.rec_is_gif = gif; if gif && self.rec_fps > 30 { self.rec_fps = 15; } self.rebuild_layout(); }
            ToolbarCmd::RecFps(f) => { self.rec_fps = f; self.rebuild_layout(); }
            ToolbarCmd::RecAudio(a) => { self.rec_audio = a; self.rebuild_layout(); }
            ToolbarCmd::RecCursor => { self.rec_cursor = !self.rec_cursor; self.rebuild_layout(); }
            ToolbarCmd::RecStart => {
                if let Some(r) = self.sel.filter(|s| s.is_valid()) {
                    self.save_record_prefs();
                    self.outcome = CaptureOutcome::Record(RecordRequest {
                        rect: r.clamp_to(self.snap.width, self.snap.height),
                        snap_w: self.snap.width,
                        snap_h: self.snap.height,
                        monitors: self.snap_ctx.monitors.clone(),
                        format: if self.rec_is_gif { RecFormat::Gif } else { RecFormat::Mp4 },
                        fps: self.rec_fps,
                        audio: match self.rec_audio { 1 => RecAudio::System, 2 => RecAudio::Mic, 3 => RecAudio::Both, _ => RecAudio::None },
                        include_cursor: self.rec_cursor,
                        save_dir: self.save_dir.clone(),
                    });
                    return true;
                }
            }
            ToolbarCmd::Color(i) => { self.color_idx = i; self.rebuild_layout(); }
            ToolbarCmd::Thickness(t) => { self.thickness = t; self.show_wheel_hud(format!("粗细 {t} px")); self.rebuild_layout(); }
            ToolbarCmd::ShapeFilled(f) => { self.shape_filled = f; self.rebuild_layout(); }
            ToolbarCmd::TextBold(_) => {}
            ToolbarCmd::MosaicBlur(b) => { self.mosaic_blur = b; self.rebuild_layout(); }
            ToolbarCmd::Undo => { self.ann_stack.undo(); }
            ToolbarCmd::Cancel => { self.outcome = CaptureOutcome::Done; return true; }
            ToolbarCmd::Copy | ToolbarCmd::Save | ToolbarCmd::Pin |
            ToolbarCmd::Ocr | ToolbarCmd::OcrCopy | ToolbarCmd::Translate => {
                if self.sel.is_some_and(ScreenRect::is_valid) {
                    self.export_on_exit = Some(cmd);
                    return true;
                }
            }
            ToolbarCmd::ScrollLong => {
                if let Some(r) = self.sel.filter(|s| s.is_valid()) {
                    let cl = r.clamp_to(self.snap.width, self.snap.height);
                    crate::region_prefs::save_last_region(self.snap.origin_x, self.snap.origin_y, cl);
                    self.outcome = CaptureOutcome::ScrollLong(crate::linux_scroll::ScrollRequest {
                        rect: cl, snap_w: self.snap.width, snap_h: self.snap.height, initial_x11: None,
                        monitors: self.snap_ctx.monitors.clone(), save_dir: self.save_dir.clone(),
                    });
                    return true;
                }
            }
        }
        unsafe { tomoyo_cap_win_redraw(); }
        false
    }
}

fn cursor_kind_for_handle(idx: usize) -> c_int {
    match idx { 0 | 7 => 3, 2 | 5 => 4, 1 | 6 => 5, 3 | 4 => 6, _ => 2 }
}

pub fn run_capture_overlay(mode: CaptureMode) -> Result<CaptureOutcome, String> {
    let snap = capture_virtual_desktop()?;
    let start_time = std::time::Instant::now();
    let (mut snap_ctx, init_cursor) = build_linux_snap_context(&snap);
    let initial_snap = snap_ctx.hover_at(&snap, init_cursor.0, init_cursor.1);
    let snap_motion = SnapMotion::new(initial_snap, 0);
    let dimmed = precompute_dimmed(&snap.bgra);
    let hover_dimmed = precompute_hover_dimmed(&snap.bgra);
    let cfg = TomoyoConfig::load_or_create();
    let frame_buf = vec![0u8; snap.bgra.len()];
    let (w, h) = (snap.width, snap.height);
    let cap = cfg.capture.with_plugin_overrides(cfg.plugin_settings.get(tomoyo_core::PLUGIN_CAPTURE));
    let mut state = Box::new(OverlayState {
        mode,
        snap,
        snap_ctx,
        snap_motion,
        start_time,
        snap_timer_deadline: None,
        dimmed,
        hover_dimmed,
        frame_buf,
        sel: None,
        drag: Drag::None,
        cursor: init_cursor,
        cursor_kind: 0,
        export_on_exit: None,
        tool: ToolKind::Select,
        color_idx: 0,
        thickness: 4,
        step_radius: 13,
        text_size: 20,
        shape_filled: false,
        mosaic_blur: false,
        hex_lower: cap.copy_hex_lowercase,
        rgb_mode: false,
        record_open: mode == CaptureMode::Record,
        rec_is_gif: cap.record_format.eq_ignore_ascii_case("gif"),
        rec_fps: cap.record_fps,
        rec_audio: match cap.record_audio.as_str() { "system" => 1, "mic" => 2, "both" => 3, _ => 0 },
        rec_cursor: cap.record_cursor,
        has_monitor_token: has_valid_monitor_token(),
        ann_stack: AnnotationStack::default(),
        live_ann: None,
        pen_pts: Vec::new(),
        hovered_annot: None,
        hovered_arrow_preview: None,
        hovered_ctrl: None,
        wheel_hud: None,
        layout: ToolbarLayout::default(),
        hovered_cmd: None,
        save_dir: cap.save_dir,
        hotkeys: cap.tool_hotkeys,
        outcome: CaptureOutcome::Done,
        win_dims: (w.max(1), h.max(1)),
    });
    let ptr = &mut *state as *mut OverlayState as *mut c_void;
    unsafe { tomoyo_cap_win_run(w, h, 1, 0, 0, ptr, on_draw, on_key_cb, on_mouse_cb); }
    // GTK has destroyed and flushed the overlay. Keep the helper alive
    // through annotation rendering, PNG encoding and clipboard handoff.
    if let Some(cmd) = state.export_on_exit {
        let (width, height, bgra, r) = state.export_sel().ok_or("无法导出选区")?;
        let (screen_x, screen_y) = (state.snap.origin_x + r.x, state.snap.origin_y + r.y);
        let save_dir = std::mem::take(&mut state.save_dir);
        drop(state);
        match cmd {
            ToolbarCmd::Pin => return Ok(CaptureOutcome::Pin { width, height, bgra, screen_x, screen_y }),
            ToolbarCmd::Save => return Ok(CaptureOutcome::SaveAs { width, height, bgra, save_dir }),
            ToolbarCmd::Copy => copy_bgra_to_clipboard(width, height, &bgra)?,
            ToolbarCmd::OcrCopy => handoff_ocr_copy_direct(width, height, &bgra)?,
            ToolbarCmd::Ocr | ToolbarCmd::Translate =>
                handoff_to_ocr_or_translate(width, height, &bgra, cmd == ToolbarCmd::Translate)?,
            _ => unreachable!("only export actions are deferred"),
        }
        return Ok(CaptureOutcome::Done);
    }
    // X11 clients (notably Chrome) may not have repainted after the fullscreen
    // overlay was unmapped. Start from the exact pixels the user selected.
    if let CaptureOutcome::ScrollLong(req) = &mut state.outcome
        && std::env::var_os("WAYLAND_DISPLAY").is_none_or(|v| v.is_empty())
    {
        req.initial_x11 = state.snap.crop_bgra(req.rect).map(|(_, _, pixels)| pixels);
    }
    Ok(state.outcome)
}
