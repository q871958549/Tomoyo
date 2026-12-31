//! State container and HUD command dispatcher for Windows scrolling long-screenshot capture.

#![cfg(windows)]

use crate::export::{copy_bgra_to_clipboard, save_bgra_by_path};
use crate::save_dialog::prompt_save_image_path;
use crate::screen::ScreenRect;
use crate::scroll_hud::{
    build_hud_buttons, capture_region_bgra, log_scroll_event, pick_scroll_target,
    send_scroll_key_fallback, send_scroll_wm_wheel, set_scroll_key_hook_paused, HudBtn, HudCmd,
};
use crate::scroll_preview::LivePreviewStrip;
use crate::scroll_preview_core::guidance::{alignment_hint, distributed_change};
use crate::stitch::{frame_changed_ratio, ScrollAxis, StitchCanvas, StitchOutcome};
use tomoyo_core::dwrite::DWriteFont;
use windows::Win32::Foundation::HWND;
use windows::Win32::Graphics::Gdi::{DeleteDC, DeleteObject, InvalidateRect, HBITMAP, HDC};
use windows::Win32::UI::WindowsAndMessaging::{
    DestroyWindow, KillTimer, SetTimer, SetWindowLongPtrW, ShowWindow, GWLP_USERDATA, SW_HIDE,
    SW_SHOWNOACTIVATE,
};

pub(crate) const TIMER_CAPTURE: usize = 701;
pub(crate) const TIMER_INTERVAL_MS: u32 = 85;
pub(crate) use crate::scroll_preview_core::{
    SCROLL_HINT_AUTO as HINT_AUTO, SCROLL_HINT_MANUAL as HINT_MANUAL,
};

pub(crate) fn initial_wheel_delta(axis: ScrollAxis, w: i32, h: i32) -> i32 {
    let ext = if axis == ScrollAxis::Vertical { h } else { w };
    if ext >= 700 { 240 } else { 120 }
}

pub enum ScrollOutcome {
    Done,
    Pin { width: u32, height: u32, bgra: Vec<u8>, screen_x: i32, screen_y: i32 },
}

pub(crate) struct ScrollState {
    pub(crate) region: ScreenRect,
    pub(crate) hud_rect: ScreenRect,
    pub(crate) save_dir: String,
    pub(crate) canvas: StitchCanvas,
    pub(crate) last_raw: Vec<u8>,
    pub(crate) last_stitched: Vec<u8>,
    pub(crate) auto_scroll: bool,
    pub(crate) awaiting_settle: bool,
    pub(crate) settle_ticks: u32,
    pub(crate) quiet_ticks: u32,
    pub(crate) wheel_delta: i32,
    pub(crate) no_move_steps: u32,
    pub(crate) no_stitch_steps: u32,
    pub(crate) target_attempt: u8,
    pub(crate) horiz_shift_mode: bool,
    pub(crate) last_auto_cursor: Option<(i32, i32)>,
    pub(crate) status_hint: &'static str,
    pub(crate) hovered: Option<HudCmd>,
    pub(crate) btns: Vec<HudBtn>,
    pub(crate) frame_hwnd: HWND,
    pub(crate) preview: Option<LivePreviewStrip>,
    pub(crate) mem_dc: HDC,
    pub(crate) dib_bmp: HBITMAP,
    pub(crate) dib_bits: *mut u8,
    pub(crate) font: Option<DWriteFont>,
    pub(crate) outcome: Option<ScrollOutcome>,
}

impl Drop for ScrollState {
    fn drop(&mut self) {
        unsafe {
            if !self.dib_bmp.is_invalid() { let _ = DeleteObject(self.dib_bmp.into()); }
            if !self.mem_dc.is_invalid() { let _ = DeleteDC(self.mem_dc); }
        }
    }
}

impl ScrollState {
    pub(crate) fn rebuild_btns(&mut self) {
        self.btns = build_hud_buttons(self.canvas.axis, self.auto_scroll, self.canvas.can_undo(), self.hud_rect.w);
    }

    pub(crate) fn stop_auto(&mut self, hwnd: HWND, hint: &'static str) {
        (self.auto_scroll, self.awaiting_settle, self.settle_ticks, self.quiet_ticks) = (false, false, 0, 0);
        self.last_auto_cursor = None;
        self.status_hint = hint;
        self.rebuild_btns();
        unsafe { let _ = InvalidateRect(Some(hwnd), None, false); }
    }

    pub(crate) fn feed_settled_frame(&mut self, hwnd: HWND, frame: &[u8]) {
        match self.canvas.push_frame(frame, self.region.w as u32, self.region.h as u32) {
            StitchOutcome::Appended { delta_px } => {
                self.last_stitched = frame.to_vec();
                (self.no_move_steps, self.no_stitch_steps) = (0, 0);
                let extent = if self.canvas.axis == ScrollAxis::Vertical { self.region.h } else { self.region.w }.max(1) as u32;
                if delta_px < extent / 7 { self.wheel_delta = (self.wheel_delta + 120).min(360); }
                else if delta_px > extent * 45 / 100 { self.wheel_delta = (self.wheel_delta - 120).max(120); }
                log_scroll_event(&format!("append +{}px ({} frames) wd={}", delta_px, self.canvas.frames, self.wheel_delta));
                self.status_hint = if self.auto_scroll { HINT_AUTO } else { HINT_MANUAL };
                self.rebuild_btns();
                if let Some(p) = self.preview.as_mut() { p.redraw(&self.canvas, self.font.as_ref()); }
                unsafe { let _ = InvalidateRect(Some(hwnd), None, false); }
            }
            StitchOutcome::LimitReached => { self.stop_auto(hwnd, "已达长度上限 · 可复制"); }
            StitchOutcome::Unchanged if distributed_change(&self.last_stitched, frame, self.region.w as u32, self.region.h as u32, self.canvas.axis) => {
                // Do not send another wheel step into a genuine gap.
                self.canvas.alignment_lost = true;
                self.stop_auto(hwnd, alignment_hint(self.canvas.axis));
                if let Some(p) = self.preview.as_mut() { p.redraw(&self.canvas, self.font.as_ref()); }
            }
            StitchOutcome::Unchanged => if self.auto_scroll {
                let moved = frame_changed_ratio(&self.last_stitched, frame, self.region.w as u32, self.region.h as u32) > 0.0003;
                if !moved {
                    self.no_move_steps += 1;
                    let (tx, ty) = pick_scroll_target(self.region, self.target_attempt, self.hud_rect, self.preview.as_ref().map(|p| p.rect()));
                    if self.canvas.axis == ScrollAxis::Horizontal && !self.horiz_shift_mode && self.no_move_steps == 1 {
                        (self.horiz_shift_mode, self.target_attempt, self.status_hint) = (true, 0, "切换 Shift+滚轮横滚…");
                        unsafe { let _ = InvalidateRect(Some(hwnd), None, false); }
                    } else if self.no_move_steps == 1 {
                        send_scroll_wm_wheel(tx, ty, self.canvas.axis, self.wheel_delta);
                        self.target_attempt = self.target_attempt.wrapping_add(1);
                    } else if self.no_move_steps == 4 {
                        send_scroll_key_fallback(self.canvas.axis);
                        self.target_attempt = self.target_attempt.wrapping_add(1);
                    } else if self.no_move_steps >= 5 {
                        log_scroll_event(&format!("stop nomove frames={}", self.canvas.frames));
                        self.stop_auto(hwnd, if self.canvas.frames <= 1 { "未响应滚轮 · 先点击网页" } else { "已滚到底部 · 可复制" });
                    } else {
                        self.target_attempt = self.target_attempt.wrapping_add(1);
                    }
                } else {
                    self.wheel_delta = 120;
                    self.no_stitch_steps += 1;
                    log_scroll_event(&format!("unchanged moved try={} {}", self.no_stitch_steps, self.canvas.last_match_diag()));
                    if self.no_stitch_steps >= 4 { self.stop_auto(hwnd, "拼接未对齐 · 手动微调"); }
                }
            }
        }
    }

    pub(crate) fn execute(&mut self, hwnd: HWND, cmd: HudCmd) {
        match cmd {
            HudCmd::ToggleAxis => {
                let next_axis = if self.canvas.axis == ScrollAxis::Vertical { ScrollAxis::Horizontal } else { ScrollAxis::Vertical };
                unsafe {
                    SetWindowLongPtrW(self.frame_hwnd, GWLP_USERDATA, i32::from(next_axis == ScrollAxis::Horizontal) as isize);
                    let _ = InvalidateRect(Some(self.frame_hwnd), None, false);
                }
                (self.auto_scroll, self.awaiting_settle, self.settle_ticks, self.quiet_ticks) = (false, false, 0, 0);
                self.wheel_delta = initial_wheel_delta(next_axis, self.region.w, self.region.h);
                (self.no_move_steps, self.no_stitch_steps, self.target_attempt, self.horiz_shift_mode) = (0, 0, 0, false);
                self.last_auto_cursor = None;
                self.status_hint = HINT_MANUAL;
                if let Some(first) = capture_region_bgra(self.region.x, self.region.y, self.region.w, self.region.h) {
                    self.last_raw = first.clone();
                    self.last_stitched = first.clone();
                    self.canvas = StitchCanvas::new(next_axis, self.region.w as u32, self.region.h as u32, first);
                    if let Some(p) = self.preview.as_mut() { p.redraw(&self.canvas, self.font.as_ref()); }
                }
                self.rebuild_btns();
            }
            HudCmd::ToggleAuto => {
                self.auto_scroll = !self.auto_scroll;
                (self.awaiting_settle, self.settle_ticks, self.quiet_ticks) = (false, 0, 0);
                self.wheel_delta = initial_wheel_delta(self.canvas.axis, self.region.w, self.region.h);
                (self.no_move_steps, self.no_stitch_steps, self.target_attempt, self.horiz_shift_mode) = (0, 0, 0, false);
                self.last_auto_cursor = None;
                self.status_hint = if self.auto_scroll { HINT_AUTO } else { HINT_MANUAL };
                self.rebuild_btns();
            }
            HudCmd::Undo => {
                if self.canvas.undo_last() {
                    let prev = self.canvas.prev_frame_slice().to_vec();
                    self.last_stitched = prev;
                    self.settle_ticks = 0;
                    self.status_hint = "已撤销上一帧";
                    self.rebuild_btns();
                    if let Some(p) = self.preview.as_mut() { p.redraw(&self.canvas, self.font.as_ref()); }
                }
            }
            HudCmd::Save => {
                set_scroll_key_hook_paused(true);
                unsafe {
                    let _ = KillTimer(Some(hwnd), TIMER_CAPTURE);
                    let _ = ShowWindow(hwnd, SW_HIDE);
                    let _ = ShowWindow(self.frame_hwnd, SW_HIDE);
                }
                if let Some(path) = prompt_save_image_path(None, &self.save_dir) {
                    if let Err(e) = save_bgra_by_path(&path, self.canvas.width, self.canvas.height, &self.canvas.bgra) {
                        log_scroll_event(&format!("save failed: {e}"));
                        set_scroll_key_hook_paused(false);
                        self.status_hint = "保存失败，请重试";
                        unsafe {
                            let _ = ShowWindow(self.frame_hwnd, SW_SHOWNOACTIVATE);
                            let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
                            let _ = SetTimer(Some(hwnd), TIMER_CAPTURE, TIMER_INTERVAL_MS, None);
                            let _ = InvalidateRect(Some(hwnd), None, false);
                        }
                        return;
                    }
                    let _ = copy_bgra_to_clipboard(self.canvas.width, self.canvas.height, &self.canvas.bgra);
                    self.outcome = Some(ScrollOutcome::Done);
                    unsafe { let _ = DestroyWindow(hwnd); }
                } else {
                    set_scroll_key_hook_paused(false);
                    unsafe {
                        let _ = ShowWindow(self.frame_hwnd, SW_SHOWNOACTIVATE);
                        let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
                        let _ = SetTimer(Some(hwnd), TIMER_CAPTURE, TIMER_INTERVAL_MS, None);
                    }
                }
                return;
            }
            HudCmd::Pin => {
                let _ = copy_bgra_to_clipboard(self.canvas.width, self.canvas.height, &self.canvas.bgra);
                self.outcome = Some(ScrollOutcome::Pin {
                    width: self.canvas.width, height: self.canvas.height,
                    bgra: std::mem::take(&mut self.canvas.bgra),
                    screen_x: self.region.x, screen_y: self.region.y,
                });
                unsafe { let _ = KillTimer(Some(hwnd), TIMER_CAPTURE); let _ = DestroyWindow(hwnd); }
                return;
            }
            HudCmd::Copy => {
                let _ = copy_bgra_to_clipboard(self.canvas.width, self.canvas.height, &self.canvas.bgra);
                self.outcome = Some(ScrollOutcome::Done);
                unsafe { let _ = KillTimer(Some(hwnd), TIMER_CAPTURE); let _ = DestroyWindow(hwnd); }
                return;
            }
            HudCmd::Cancel => {
                self.outcome = Some(ScrollOutcome::Done);
                unsafe { let _ = KillTimer(Some(hwnd), TIMER_CAPTURE); let _ = DestroyWindow(hwnd); }
                return;
            }
        }
        unsafe { let _ = InvalidateRect(Some(hwnd), None, false); }
    }
}
