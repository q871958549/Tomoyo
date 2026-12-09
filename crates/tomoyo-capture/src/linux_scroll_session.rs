//! Pure-Rust frame settlement, streaming stitch session & auto-scroll state machine for Linux.

use crate::screen::ScreenRect;
use crate::scroll_preview_core::pick_scroll_target;
use crate::stitch::{frame_changed_ratio, ScrollAxis, StitchCanvas, StitchOutcome};
use std::time::{Duration, Instant};

#[cfg(test)]
#[path = "linux_scroll_session_tests.rs"]
mod tests;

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
    pub frame_w: u32,
    pub frame_h: u32,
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
            frame_w: w,
            frame_h: h,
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

    pub fn toggle_axis_current(&mut self, fresh: Vec<u8>) {
        let next = if self.canvas.axis == ScrollAxis::Vertical {
            ScrollAxis::Horizontal
        } else {
            ScrollAxis::Vertical
        };
        let need = (self.frame_w as usize) * (self.frame_h as usize) * 4;
        let frame = if fresh.len() >= need { fresh[..need].to_vec() } else { self.last_raw.clone() };
        self.last_raw = frame.clone();
        self.last_stitched = frame.clone();
        self.canvas = StitchCanvas::new(next, self.frame_w, self.frame_h, frame);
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
        let need = (self.frame_w as usize) * (self.frame_h as usize) * 4;
        if self.limit_hit || w != self.frame_w || h != self.frame_h || frame.len() < need {
            return FrameFeed::Idle;
        }
        let frame = &frame[..need];
        let delta_raw = frame_changed_ratio(&self.last_raw, frame, w, h);
        if delta_raw > 0.0005 {
            self.last_raw.copy_from_slice(frame);
            self.moving_ticks = self.moving_ticks.saturating_add(1);
            self.quiet_ticks = 0;
            if self.moving_ticks >= 2 && frame_changed_ratio(&self.last_stitched, frame, w, h) >= 0.015 {
                return self.try_stitch(frame, true);
            }
            return FrameFeed::Moving;
        }
        self.moving_ticks = 0;
        self.quiet_ticks = self.quiet_ticks.saturating_add(1);
        if frame_changed_ratio(&self.last_stitched, frame, w, h) > 0.0005 {
            return self.try_stitch(frame, false);
        }
        FrameFeed::Idle
    }

    pub fn feed_quiet_tick(&mut self) -> FrameFeed {
        let need = (self.frame_w as usize) * (self.frame_h as usize) * 4;
        if self.limit_hit || self.last_raw.len() < need {
            return FrameFeed::Idle;
        }
        self.moving_ticks = 0;
        self.quiet_ticks = self.quiet_ticks.saturating_add(1);
        if frame_changed_ratio(&self.last_stitched, &self.last_raw, self.frame_w, self.frame_h) > 0.0005 {
            let raw = self.last_raw.clone();
            return self.try_stitch(&raw, false);
        }
        FrameFeed::Idle
    }

    pub fn try_stitch(&mut self, frame: &[u8], streaming: bool) -> FrameFeed {
        let (w, h) = (self.frame_w, self.frame_h);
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

    pub fn on_settled(
        &mut self,
        session: &mut ScrollSession,
        feed: Option<FrameFeed>,
        delta_st: f32,
        region: ScreenRect,
    ) -> (bool, AutoAction) {
        let (frames, axis) = (session.canvas.frames, session.canvas.axis);
        let outcome = match feed {
            Some(FrameFeed::Stitched(o)) => Some(o),
            _ => None,
        };
        let base_dirty = matches!(feed, Some(FrameFeed::Stitched(_) | FrameFeed::Missed(_)));
        match outcome {
            Some(StitchOutcome::Appended { delta_px }) => {
                (self.no_move_steps, self.no_stitch_steps) = (0, 0);
                let ext = if axis == ScrollAxis::Vertical { region.h } else { region.w }.max(1) as u32;
                if delta_px < ext / 7 { self.wheel_steps = (self.wheel_steps + 1).min(3); }
                else if delta_px > ext * 45 / 100 { self.wheel_steps = (self.wheel_steps - 1).max(1); }
                (true, AutoAction::None)
            }
            Some(StitchOutcome::LimitReached) => {
                self.enabled = false;
                (true, AutoAction::Stop("已达 16384px 上限 · 可复制"))
            }
            _ if delta_st <= 0.0005 => {
                self.no_move_steps += 1;
                if axis == ScrollAxis::Horizontal && !self.horiz_shift_mode && self.no_move_steps == 1 {
                    (self.horiz_shift_mode, self.target_attempt) = (true, 0);
                    (true, AutoAction::None)
                } else if self.no_move_steps == 4 {
                    self.target_attempt = self.target_attempt.wrapping_add(1);
                    (false, AutoAction::ScrollKey { axis })
                } else if self.no_move_steps >= 5 {
                    self.enabled = false;
                    let msg = if frames <= 1 { "未响应滚轮 · 先点击目标窗口" } else { "已滚到底部 · 可复制" };
                    session.set_note(msg, 2000);
                    (true, AutoAction::Stop(msg))
                } else {
                    self.target_attempt = self.target_attempt.wrapping_add(1);
                    (false, AutoAction::None)
                }
            }
            _ => {
                self.wheel_steps = 1;
                self.no_stitch_steps += 1;
                if self.no_stitch_steps >= 4 {
                    self.enabled = false;
                    let msg = "拼接未对齐 · 请手动微调";
                    session.set_note(msg, 2000);
                    (true, AutoAction::Stop(msg))
                } else {
                    (base_dirty, AutoAction::None)
                }
            }
        }
    }
}

pub(crate) fn drive_scroll_tick(
    session: &mut ScrollSession,
    auto: &mut AutoScrollState,
    frame_opt: Option<&[u8]>,
    region: ScreenRect,
    hud_rect: ScreenRect,
    prev_rect: Option<ScreenRect>,
    cursor: Option<(i32, i32)>,
) -> (bool, AutoAction) {
    let (fw, fh) = (session.frame_w, session.frame_h);
    let need = (fw as usize) * (fh as usize) * 4;
    if !auto.enabled {
        let feed = match frame_opt {
            Some(frame) if frame.len() >= need => session.feed_live_frame(&frame[..need], fw, fh),
            _ => session.feed_quiet_tick(),
        };
        return (matches!(feed, FrameFeed::Stitched(_) | FrameFeed::Missed(_)), AutoAction::None);
    }
    if session.limit_hit {
        auto.enabled = false;
        let msg = "已达 16384px 上限 · 可复制";
        session.set_note(msg, 2400);
        return (true, AutoAction::Stop(msg));
    }
    let delta_raw = match frame_opt {
        Some(frame) if frame.len() >= need => {
            let f = &frame[..need];
            let d = frame_changed_ratio(&session.last_raw, f, fw, fh);
            session.last_raw.copy_from_slice(f);
            d
        }
        _ => 0.0,
    };
    if !auto.awaiting_settle {
        if let Some((lx, ly)) = auto.last_cursor
            && let Some((mx, my)) = cursor
            && ((mx - lx).abs() > 36 || (my - ly).abs() > 36 || hud_rect.contains(mx, my))
        {
            auto.enabled = false;
            let msg = "移动鼠标已暂停自动滚动";
            session.set_note(msg, 2000);
            return (true, AutoAction::Stop(msg));
        }
        let (tx, ty) = pick_scroll_target(region, auto.target_attempt, hud_rect, prev_rect);
        auto.last_cursor = cursor.or(Some((tx, ty)));
        auto.awaiting_settle = true;
        auto.settle_ticks = 0;
        auto.quiet_ticks = 0;
        return (false, AutoAction::ScrollWheel {
            x: tx, y: ty, axis: session.canvas.axis, steps: auto.wheel_steps, shift_mode: auto.horiz_shift_mode,
        });
    }
    auto.settle_ticks += 1;
    if delta_raw <= 0.0005 { auto.quiet_ticks += 1; } else { auto.quiet_ticks = 0; }
    if !((auto.settle_ticks >= 2 && auto.quiet_ticks >= 2) || auto.settle_ticks >= 12) {
        return (false, AutoAction::None);
    }
    auto.awaiting_settle = false;
    let delta_st = frame_changed_ratio(&session.last_stitched, &session.last_raw, fw, fh);
    let feed = if delta_st > 0.0005 {
        let raw = session.last_raw.clone();
        Some(session.try_stitch(&raw, false))
    } else {
        None
    };
    auto.on_settled(session, feed, delta_st, region)
}
