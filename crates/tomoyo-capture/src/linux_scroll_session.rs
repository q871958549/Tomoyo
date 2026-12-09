//! Pure-Rust frame settlement, streaming stitch session & auto-scroll state machine for Linux.

use crate::screen::ScreenRect;
use crate::scroll_preview_core::pick_scroll_target;
use crate::stitch::{frame_changed_ratio, ScrollAxis, StitchCanvas, StitchOutcome};
use std::time::{Duration, Instant};

pub(crate) fn normalize_frame_bgra(buf: &mut [u8], is_rgb0: bool) {
    for px in buf.as_chunks_mut::<4>().0 {
        if is_rgb0 {
            px.swap(0, 2);
        }
        px[3] = 255;
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum FrameFeed {
    Idle,
    Moving,
    Stitched(StitchOutcome),
    Missed(&'static str),
}

pub(crate) struct ScrollSession {
    pub canvas: StitchCanvas,
    pub last_raw: Vec<u8>,
    pub last_stitched: Vec<u8>,
    pub moving_ticks: u32,
    pub quiet_ticks: u32,
    pub consecutive_miss: u32,
    pub limit_hit: bool,
    pub alert_until: Option<Instant>,
    pub note: Option<(String, Instant)>,
}

impl ScrollSession {
    pub fn new(axis: ScrollAxis, w: u32, h: u32, first: Vec<u8>) -> Self {
        let last_raw = first.clone();
        let last_stitched = first.clone();
        Self {
            canvas: StitchCanvas::new(axis, w, h, first),
            last_raw,
            last_stitched,
            moving_ticks: 0,
            quiet_ticks: 0,
            consecutive_miss: 0,
            limit_hit: false,
            alert_until: None,
            note: Some(("手动滚动或点「自动」".into(), Instant::now() + Duration::from_millis(2400))),
        }
    }

    pub fn set_note(&mut self, msg: impl Into<String>, ms: u64) {
        self.note = Some((msg.into(), Instant::now() + Duration::from_millis(ms)));
    }

    pub fn is_alert_active(&self) -> bool {
        self.alert_until.is_some_and(|t| Instant::now() < t)
    }

    pub fn toggle_axis_with_frame(&mut self, fresh: Vec<u8>, w: u32, h: u32) {
        let next = if self.canvas.axis == ScrollAxis::Vertical {
            ScrollAxis::Horizontal
        } else {
            ScrollAxis::Vertical
        };
        self.last_raw = fresh.clone();
        self.last_stitched = fresh.clone();
        self.canvas = StitchCanvas::new(next, w, h, fresh);
        self.moving_ticks = 0;
        self.quiet_ticks = 0;
        self.consecutive_miss = 0;
        self.limit_hit = false;
        self.alert_until = None;
        self.set_note(if next == ScrollAxis::Vertical { "已切换：纵向长截图" } else { "已切换：横向长截图" }, 1600);
    }

    pub fn undo(&mut self) -> bool {
        if !self.canvas.undo_last() {
            return false;
        }
        let prev = self.canvas.prev_frame_slice().to_vec();
        self.last_raw = prev.clone();
        self.last_stitched = prev;
        self.moving_ticks = 0;
        self.quiet_ticks = 0;
        self.consecutive_miss = 0;
        self.limit_hit = false;
        self.alert_until = None;
        self.set_note(format!("已撤销 · {}帧", self.canvas.frames), 1400);
        true
    }

    pub fn feed_live_frame(&mut self, frame: &[u8], w: u32, h: u32) -> FrameFeed {
        if self.limit_hit || frame.len() < (w as usize) * (h as usize) * 4 {
            return FrameFeed::Idle;
        }
        let delta_raw = frame_changed_ratio(&self.last_raw, frame, w, h);
        if delta_raw > 0.0005 {
            self.last_raw.copy_from_slice(frame);
            self.moving_ticks = self.moving_ticks.saturating_add(1);
            self.quiet_ticks = 0;
            if self.moving_ticks >= 2 && frame_changed_ratio(&self.last_stitched, frame, w, h) >= 0.015 {
                return self.try_stitch(frame, w, h, true);
            }
            return FrameFeed::Moving;
        }
        self.moving_ticks = 0;
        self.quiet_ticks = self.quiet_ticks.saturating_add(1);
        if frame_changed_ratio(&self.last_stitched, frame, w, h) > 0.0005 {
            return self.try_stitch(frame, w, h, false);
        }
        FrameFeed::Idle
    }

    pub fn try_stitch(&mut self, frame: &[u8], w: u32, h: u32, streaming: bool) -> FrameFeed {
        let res = self.canvas.push_frame(frame, w, h);
        match res {
            StitchOutcome::Appended { .. } => {
                self.last_stitched.copy_from_slice(frame);
                self.moving_ticks = 0;
                self.consecutive_miss = 0;
                self.alert_until = None;
                FrameFeed::Stitched(res)
            }
            StitchOutcome::LimitReached => {
                self.limit_hit = true;
                self.alert_until = Some(Instant::now() + Duration::from_millis(1200));
                self.set_note("已达 16384px 上限 · 可复制", 2400);
                FrameFeed::Stitched(res)
            }
            StitchOutcome::Unchanged => {
                let chg = frame_changed_ratio(&self.last_stitched, frame, w, h);
                if self.canvas.is_reverse_scroll(frame, w, h) {
                    self.consecutive_miss = 0;
                    self.set_note("检测到反向回滚 · 请向目标方向滚", 1400);
                    return FrameFeed::Missed("检测到反向回滚 · 请向目标方向滚");
                }
                if !streaming || chg >= 0.025 {
                    self.consecutive_miss = self.consecutive_miss.saturating_add(1);
                    if self.consecutive_miss >= if streaming { 3 } else { 1 } {
                        self.alert_until = Some(Instant::now() + Duration::from_millis(900));
                        let msg = "滚动过快或无重叠 · 请放慢并略回滚";
                        self.set_note(msg, 1800);
                        return FrameFeed::Missed(msg);
                    }
                }
                FrameFeed::Idle
            }
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum AutoAction {
    None,
    ScrollWheel { x: i32, y: i32, axis: ScrollAxis, steps: i32, shift_mode: bool },
    ScrollKey { axis: ScrollAxis },
    Stop(&'static str),
}

pub(crate) struct AutoScrollState {
    pub enabled: bool,
    pub awaiting_settle: bool,
    pub settle_ticks: u32,
    pub quiet_ticks: u32,
    pub wheel_steps: i32,
    pub no_move_steps: u32,
    pub no_stitch_steps: u32,
    pub target_attempt: u8,
    pub horiz_shift_mode: bool,
    pub last_cursor: Option<(i32, i32)>,
}

impl AutoScrollState {
    pub fn new(axis: ScrollAxis, region: ScreenRect) -> Self {
        let ext = if axis == ScrollAxis::Vertical { region.h } else { region.w };
        Self {
            enabled: false,
            awaiting_settle: false,
            settle_ticks: 0,
            quiet_ticks: 0,
            wheel_steps: if ext >= 700 { 2 } else { 1 },
            no_move_steps: 0,
            no_stitch_steps: 0,
            target_attempt: 0,
            horiz_shift_mode: false,
            last_cursor: None,
        }
    }

    pub fn reset(&mut self, axis: ScrollAxis, region: ScreenRect) {
        *self = Self::new(axis, region);
    }

    #[allow(clippy::too_many_arguments)]
    pub fn step(
        &mut self,
        delta_raw: f32,
        delta_stitched: f32,
        outcome: Option<StitchOutcome>,
        region: ScreenRect,
        hud_rect: ScreenRect,
        prev_rect: Option<ScreenRect>,
        cursor: Option<(i32, i32)>,
        frames: usize,
        axis: ScrollAxis,
    ) -> AutoAction {
        if !self.enabled {
            return AutoAction::None;
        }
        if !self.awaiting_settle {
            if let Some((lx, ly)) = self.last_cursor
                && let Some((mx, my)) = cursor
                && ((mx - lx).abs() > 36 || (my - ly).abs() > 36 || hud_rect.contains(mx, my))
            {
                self.enabled = false;
                return AutoAction::Stop("移动鼠标已暂停自动滚动");
            }
            let (tx, ty) = pick_scroll_target(region, self.target_attempt, hud_rect, prev_rect);
            self.last_cursor = cursor.or(Some((tx, ty)));
            self.awaiting_settle = true;
            self.settle_ticks = 0;
            self.quiet_ticks = 0;
            return AutoAction::ScrollWheel { x: tx, y: ty, axis, steps: self.wheel_steps, shift_mode: self.horiz_shift_mode };
        }
        self.settle_ticks += 1;
        if delta_raw <= 0.0005 { self.quiet_ticks += 1; } else { self.quiet_ticks = 0; }
        if !((self.settle_ticks >= 2 && self.quiet_ticks >= 2) || self.settle_ticks >= 12) {
            return AutoAction::None;
        }
        self.awaiting_settle = false;
        match outcome {
            Some(StitchOutcome::Appended { delta_px }) => {
                (self.no_move_steps, self.no_stitch_steps) = (0, 0);
                let ext = if axis == ScrollAxis::Vertical { region.h } else { region.w }.max(1) as u32;
                if delta_px < ext / 7 { self.wheel_steps = (self.wheel_steps + 1).min(3); }
                else if delta_px > ext * 45 / 100 { self.wheel_steps = (self.wheel_steps - 1).max(1); }
                AutoAction::None
            }
            Some(StitchOutcome::LimitReached) => { self.enabled = false; AutoAction::Stop("已达 16384px 上限 · 可复制") }
            _ if delta_stitched <= 0.0005 => {
                self.no_move_steps += 1;
                if axis == ScrollAxis::Horizontal && !self.horiz_shift_mode && self.no_move_steps == 1 {
                    (self.horiz_shift_mode, self.target_attempt) = (true, 0);
                    AutoAction::None
                } else if self.no_move_steps == 4 {
                    self.target_attempt = self.target_attempt.wrapping_add(1);
                    AutoAction::ScrollKey { axis }
                } else if self.no_move_steps >= 5 {
                    self.enabled = false;
                    AutoAction::Stop(if frames <= 1 { "未响应滚轮 · 先点击目标窗口" } else { "已滚到底部 · 可复制" })
                } else {
                    self.target_attempt = self.target_attempt.wrapping_add(1);
                    AutoAction::None
                }
            }
            _ => {
                self.wheel_steps = 1;
                self.no_stitch_steps += 1;
                if self.no_stitch_steps >= 4 {
                    self.enabled = false;
                    AutoAction::Stop("拼接未对齐 · 请手动微调")
                } else {
                    AutoAction::None
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn textured_page(w: u32, total_h: u32) -> Vec<u8> {
        let mut out = vec![0u8; (w * total_h * 4) as usize];
        for y in 0..total_h {
            for x in 0..w {
                let i = ((y * w + x) * 4) as usize;
                let band = ((y / 7) * 37 + (x / 11) * 19 + (y % 5) * 13) & 0xFF;
                out[i] = band as u8;
                out[i + 1] = ((band * 3 + y) & 0xFF) as u8;
                out[i + 2] = ((255 - band + x) & 0xFF) as u8;
                out[i + 3] = 255;
            }
        }
        out
    }

    fn slice_view(page: &[u8], w: u32, y_off: u32, vh: u32) -> Vec<u8> {
        let row = (w * 4) as usize;
        page[(y_off as usize) * row..((y_off + vh) as usize) * row].to_vec()
    }

    #[test]
    fn streaming_session_stitches_detects_reverse_and_stops_auto_at_bottom() {
        let (w, vh) = (160, 120);
        let page = textured_page(w, 240);
        let f0 = slice_view(&page, w, 0, vh);
        let f1 = slice_view(&page, w, 44, vh);
        let f2 = slice_view(&page, w, 80, vh);
        let mut sess = ScrollSession::new(ScrollAxis::Vertical, w, vh, f0.clone());
        assert_eq!(sess.feed_live_frame(&f1, w, vh), FrameFeed::Moving);
        assert_eq!(sess.feed_live_frame(&f2, w, vh), FrameFeed::Stitched(StitchOutcome::Appended { delta_px: 80 }));
        assert_eq!(sess.canvas.height, vh + 80);
        assert!(sess.canvas.is_reverse_scroll(&f0, w, vh));
        sess.toggle_axis_with_frame(f2.clone(), w, vh);
        assert_eq!(sess.canvas.axis, ScrollAxis::Horizontal);

        let reg = ScreenRect { x: 100, y: 100, w: 600, h: 720 };
        let hud = ScreenRect { x: 120, y: 830, w: 500, h: 44 };
        let mut auto = AutoScrollState::new(ScrollAxis::Vertical, reg);
        auto.enabled = true;
        assert!(matches!(auto.step(0.0, 0.0, None, reg, hud, None, None, 2, ScrollAxis::Vertical), AutoAction::ScrollWheel { .. }));
        auto.awaiting_settle = false;
        assert_eq!(auto.step(0.0, 0.0, None, reg, hud, None, Some((900, 900)), 2, ScrollAxis::Vertical), AutoAction::Stop("移动鼠标已暂停自动滚动"));
    }
}
