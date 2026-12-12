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
    Stitched(StitchOutcome),
    Missed(&'static str),
}

pub(crate) struct ScrollSession {
    pub canvas: StitchCanvas,
    pub frame_w: u32,
    pub frame_h: u32,
    pub last_raw: Vec<u8>,
    pending_since: Option<Instant>,
    changed_at: Option<Instant>,
    pub attempts: u32,
    pub match_time: Duration,
    pub rejected: u32,
    pub consecutive_miss: u32,
    pub limit_hit: bool,
    pub alert_until: Option<Instant>,
    pub note: Option<(String, Instant)>,
}

impl ScrollSession {
    pub fn new(axis: ScrollAxis, w: u32, h: u32, first: Vec<u8>) -> Self {
        let last_raw = first.clone();
        Self {
            canvas: StitchCanvas::new(axis, w, h, first),
            frame_w: w,
            frame_h: h,
            last_raw,
            pending_since: None,
            changed_at: None,
            attempts: 0,
            match_time: Duration::ZERO,
            rejected: 0,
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
        self.canvas = StitchCanvas::new(next, self.frame_w, self.frame_h, frame);
        self.pending_since = None;
        self.changed_at = None;
        self.consecutive_miss = 0;
        self.limit_hit = false;
        self.alert_until = None;
        self.set_note(if next == ScrollAxis::Vertical { "已切换：纵向长截图" } else { "已切换：横向长截图" }, 1600);
    }

    pub fn undo(&mut self) -> bool {
        if !self.canvas.undo_last() {
            return false;
        }
        // Keep the displayed raw frame so the very next duplicate cannot redo the undo.
        self.pending_since = None;
        self.changed_at = None;
        self.consecutive_miss = 0;
        self.limit_hit = false;
        self.alert_until = None;
        self.set_note(format!("已撤销 · {}帧", self.canvas.frames), 1400);
        true
    }

    // A timeout and an identical buffer both mean silence. Only changed
    // content creates a candidate, and even a failed match consumes it.
    pub fn observe(&mut self, frame: Option<&[u8]>, now: Instant) -> bool {
        let Some(f) = frame.filter(|f| f.len() == self.last_raw.len()) else { return false; };
        if self.limit_hit || frame_changed_ratio(&self.last_raw, f, self.frame_w, self.frame_h) <= CHANGE {
            return false;
        }
        self.last_raw.copy_from_slice(f);
        self.pending_since.get_or_insert(now);
        self.changed_at = Some(now);
        true
    }

    fn manual(&mut self, now: Instant) -> FrameFeed {
        let (Some(start), Some(last)) = (self.pending_since, self.changed_at) else { return FrameFeed::Idle; };
        let quiet = now.duration_since(last) >= Duration::from_millis(40);
        if quiet || now.duration_since(start) >= Duration::from_millis(85) {
            return self.settle(!quiet);
        }
        FrameFeed::Idle
    }

    pub fn settle(&mut self, streaming: bool) -> FrameFeed {
        if self.pending_since.take().is_none() || self.limit_hit { return FrameFeed::Idle; }
        let delta = frame_changed_ratio(self.canvas.prev_frame_slice(), &self.last_raw, self.frame_w, self.frame_h);
        if delta <= CHANGE { return FrameFeed::Idle; }
        let start = Instant::now();
        self.attempts += 1;
        let outcome = self.try_stitch(streaming, delta);
        self.match_time += start.elapsed();
        outcome
    }

    fn try_stitch(&mut self, streaming: bool, chg: f32) -> FrameFeed {
        let frame = &self.last_raw;
        let (w, h) = (self.frame_w, self.frame_h);
        let res = self.canvas.push_frame(frame, w, h);
        match res {
            StitchOutcome::Appended { .. } => {
                self.consecutive_miss = 0;
                if self.alert_until.take().is_some() { self.note = None; }
                FrameFeed::Stitched(res)
            }
            StitchOutcome::LimitReached => {
                self.limit_hit = true;
                self.alert_until = Some(Instant::now() + Duration::from_millis(1200));
                self.set_note("已达 16384px 上限 · 可复制", 2400);
                FrameFeed::Stitched(res)
            }
            StitchOutcome::Unchanged => {
                self.rejected += 1;
                // A blinking caret or a highlighted card is not a failed scroll.
                // Always try the match first to preserve sparse text pages.
                if !distributed_change(self.canvas.prev_frame_slice(), frame, w, h, self.canvas.axis) {
                    return FrameFeed::Idle;
                }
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

const CHANGE: f32 = 0.0005;

fn distributed_change(a: &[u8], b: &[u8], w: u32, h: u32, axis: ScrollAxis) -> bool {
    let vertical = axis == ScrollAxis::Vertical;
    let extent = if vertical { h } else { w };
    let (mut lo, mut hi) = (extent, 0);
    for y in (0..h).step_by(2) {
        for x in (0..w).step_by(2) {
            let i = (y as usize * w as usize + x as usize) * 4;
            if (0..3).map(|k| a[i+k].abs_diff(b[i+k]) as u32).sum::<u32>() > 12 {
                let p = if vertical { y } else { x };
                lo = lo.min(p);
                hi = hi.max(p);
                if hi - lo >= extent / 3 { return true; }
                if vertical { break; }
            }
        }
    }
    false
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
    sent_at: Option<Instant>,
    last_motion: Option<Instant>,
    pub wheel_steps: i32,
    pub no_move_steps: u32,
    pub target_attempt: u8,
    pub horiz_shift_mode: bool,
    pub last_cursor: Option<(i32, i32)>,
}

impl AutoScrollState {
    pub fn new(axis: ScrollAxis, region: ScreenRect) -> Self {
        let ext = if axis == ScrollAxis::Vertical { region.h } else { region.w };
        Self {
            enabled: false,
            sent_at: None,
            last_motion: None,
            wheel_steps: if ext >= 700 { 2 } else { 1 },
            no_move_steps: 0,
            target_attempt: 0,
            horiz_shift_mode: false,
            last_cursor: None,
        }
    }

    pub fn reset(&mut self, axis: ScrollAxis, region: ScreenRect) {
        *self = Self::new(axis, region);
    }

    pub fn sent(&mut self, now: Instant) {
        self.sent_at = Some(now);
        self.last_motion = None;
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
        match outcome {
            Some(StitchOutcome::Appended { delta_px }) => {
                self.no_move_steps = 0;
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
                // More wheel events can only widen an unaligned gap.
                self.enabled = false;
                let msg = "未对齐，已暂停 · 请回滚续拼";
                session.set_note(msg, 3000);
                (true, AutoAction::Stop(msg))
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn drive_scroll_tick(
    now: Instant,
    session: &mut ScrollSession,
    auto: &mut AutoScrollState,
    frame_opt: Option<&[u8]>,
    region: ScreenRect,
    hud_rect: ScreenRect,
    prev_rect: Option<ScreenRect>,
    cursor: Option<(i32, i32)>,
) -> (bool, AutoAction) {
    let changed = session.observe(frame_opt, now);
    if !auto.enabled {
        let feed = session.manual(now);
        return (feed != FrameFeed::Idle, AutoAction::None);
    }
    if session.limit_hit {
        auto.enabled = false;
        let msg = "已达 16384px 上限 · 可复制";
        session.set_note(msg, 2400);
        return (true, AutoAction::Stop(msg));
    }
    let Some(sent) = auto.sent_at else {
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
        auto.sent(now);
        return (false, AutoAction::ScrollWheel {
            x: tx, y: ty, axis: session.canvas.axis, steps: auto.wheel_steps, shift_mode: auto.horiz_shift_mode,
        });
    };
    // Hover changes caused by positioning the pointer are not evidence
    // that the target handled the wheel event.
    if changed && (auto.last_motion.is_some() || distributed_change(
        session.canvas.prev_frame_slice(), &session.last_raw, session.frame_w, session.frame_h, session.canvas.axis,
    )) {
        auto.last_motion = Some(now);
    }
    // Wait longer for the first response than for the end of an animation.
    // A truly static page may never send another PipeWire buffer.
    let elapsed = now.duration_since(sent);
    let ready = match auto.last_motion {
        Some(last) => now.duration_since(last) >= Duration::from_millis(90),
        None => elapsed >= Duration::from_millis(360),
    };
    if !ready && elapsed < Duration::from_millis(600) {
        return (false, AutoAction::None);
    }
    auto.sent_at = None;
    let delta = if auto.last_motion.is_some() {
        frame_changed_ratio(session.canvas.prev_frame_slice(), &session.last_raw, session.frame_w, session.frame_h)
    } else { 0.0 };
    let feed = session.settle(false);
    // A compositor stall can make an intermediate frame look settled. Keep
    // waiting for this wheel's response without retrying the same frame or
    // injecting more input. A genuine gap still pauses at the deadline.
    if ready && delta > CHANGE && !matches!(feed, FrameFeed::Stitched(_))
        && elapsed < Duration::from_millis(420)
    {
        auto.sent_at = Some(sent);
        return (false, AutoAction::None);
    }
    if !ready {
        auto.enabled = false;
        let msg = "页面仍在变化 · 已暂停自动滚动";
        session.set_note(msg, 2200);
        return (true, AutoAction::Stop(msg));
    }
    let (dirty, action) = auto.on_settled(session, Some(feed), delta, region);
    if matches!(action, AutoAction::ScrollKey { .. }) {
        auto.sent(now);
    }
    (dirty, action)
}
