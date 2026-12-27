//! The worker owns the source and full canvas. GTK sends commands and takes
//! only the newest status and preview, even when several frames arrive at once.
use crate::linux_scroll_input::{
    CaptureSource, FrameStatus, emit_auto_action, log_scroll_event, query_cursor_if_x11,
};
use crate::linux_scroll_render::{Preview, render_preview};
use crate::linux_scroll_session::{AutoAction, AutoScrollState, ScrollSession, drive_scroll_tick};
use crate::screen::ScreenRect;
use crate::scroll_preview_core::format_scroll_metrics;
use crate::stitch::ScrollAxis;
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

pub(crate) struct Snapshot {
    pub preview: Preview,
    pub axis: ScrollAxis,
    pub can_undo: bool,
    pub light: bool,
    pub automatic: bool,
    pub limit: bool,
    pub alignment_lost: bool,
    pub offline: bool,
    pub alert_until: Option<Instant>,
    pub note: Option<(String, Instant)>,
    pub metrics: String,
}

pub(crate) enum Command {
    SetAuto(bool),
    Undo,
    Axis,
    Layout(ScreenRect, Option<ScreenRect>),
    Preview(bool, Option<f32>),
    Stop,
}

#[derive(Default)]
pub(crate) struct Mailbox {
    latest: Mutex<Option<Snapshot>>,
    queue: Mutex<Vec<Command>>,
    wake: Condvar,
}

impl Mailbox {
    pub fn send(&self, cmd: Command) {
        self.queue.lock().unwrap().push(cmd);
        self.wake.notify_one();
    }

    pub fn take_view(&self) -> Option<Snapshot> {
        self.latest.lock().unwrap().take()
    }

    fn drain(&self, wait: bool, batch: &mut Vec<Command>) {
        let mut queue = self.queue.lock().unwrap();
        while wait && queue.is_empty() {
            queue = self.wake.wait(queue).unwrap();
        }
        std::mem::swap(batch, &mut *queue);
    }
}

pub(crate) struct Worker {
    pub src: CaptureSource,
    pub session: ScrollSession,
    pub auto: AutoScrollState,
    pub offline: bool,
    pub region: ScreenRect,
    pub screen: ScreenRect,
    pub hud: ScreenRect,
    pub preview_rect: Option<ScreenRect>,
    pub collapsed: bool,
    pub ratio: Option<f32>,
}

impl Worker {
    pub fn snapshot(&self) -> Snapshot {
        let s = &self.session;
        let c = &s.canvas;
        Snapshot {
            preview: render_preview(c, self.screen, self.collapsed, self.ratio),
            axis: c.axis,
            can_undo: c.can_undo(),
            light: c.is_light_content(),
            automatic: self.auto.enabled,
            limit: s.limit_hit,
            alignment_lost: c.alignment_lost,
            offline: self.offline,
            alert_until: s.alert_until,
            note: s.note.clone(),
            metrics: format_scroll_metrics(c),
        }
    }

    fn command(&mut self, cmd: Command) -> bool {
        match cmd {
            Command::Layout(hud, prev) => {
                self.hud = hud;
                self.preview_rect = prev;
                return false;
            }
            Command::Preview(collapsed, ratio) => {
                self.collapsed = collapsed;
                self.ratio = ratio;
            }
            Command::Undo => {
                self.auto.enabled = false;
                self.session.undo();
            }
            Command::Axis if !self.offline => {
                self.session.toggle_axis_current(self.session.last_raw.clone());
                self.auto.reset(self.session.canvas.axis, self.region);
                self.ratio = None;
            }
            Command::SetAuto(enable) if !self.offline && enable != self.auto.enabled => {
                self.session.settle(false);
                self.auto.reset(self.session.canvas.axis, self.region);
                self.auto.enabled = enable;
                if enable {
                    self.session.note = None;
                } else {
                    self.session.set_note("已暂停 · 可继续手动滚动", 1500);
                }
            }
            _ => return false,
        }
        true
    }

    fn disconnect(&mut self) {
        self.auto.enabled = false;
        self.offline = true;
        self.session.settle(false);
        log_scroll_event("capture stream disconnected; preserving stitched canvas");
    }

    fn tick(&mut self, frame: Option<&[u8]>) -> (bool, AutoAction) {
        let cursor = if self.auto.enabled { query_cursor_if_x11(self.src.has_wayland) } else { None };
        let attempts = self.session.attempts;
        let tick = drive_scroll_tick(Instant::now(), &mut self.session, &mut self.auto, frame, self.region, self.hud, self.preview_rect, cursor);
        if (attempts != self.session.attempts || matches!(tick.1, AutoAction::Stop(_)))
            && std::env::var_os("TOMOYO_SCROLL_TRACE").is_some()
        {
            let canvas = &self.session.canvas;
            let stop = if let AutoAction::Stop(msg) = tick.1 { msg } else { "" };
            log_scroll_event(&format!("frames={} {} {stop}", canvas.frames, canvas.last_match_diag()));
        }
        tick
    }

    fn send_input(&mut self, action: AutoAction) -> bool {
        if !matches!(action, AutoAction::ScrollWheel { .. } | AutoAction::ScrollKey { .. }) { return false; }
        let wl = self.src.has_wayland;
        if !emit_auto_action(wl, self.src.rd_active, self.src.crop, self.region, action) {
            self.auto.enabled = false;
            self.session.set_note("滚动指令失败 · 请手动滚动", 3500);
            log_scroll_event("scroll input failed; switched to manual mode");
            return true;
        }
        self.auto.sent(Instant::now());
        if !wl { self.auto.last_cursor = query_cursor_if_x11(false); }
        false
    }

    pub fn run(mut self: Box<Self>, mailbox: Arc<Mailbox>) -> Box<Self> {
        let mut scratch = Vec::new();
        // wait_first has already consumed the initial PipeWire frame.
        // Do not feed the compositor's outgoing selection back to the matcher.
        let mut seq = u64::from(self.src.has_wayland);
        let mut stats = Stats::default();
        let mut batch = Vec::new();
        'capture: loop {
            // Disconnected sources return immediately. Park until a command
            // arrives, while keeping the last good canvas available for export.
            let (mut dirty, action) = if self.offline {
                (false, AutoAction::None)
            } else {
                match self.src.wait_next_frame(&mut seq, &mut scratch) {
                    FrameStatus::Disconnected => {
                        self.disconnect();
                        (true, AutoAction::None)
                    }
                    FrameStatus::Fresh => { stats.received(); self.tick(Some(&scratch)) }
                    FrameStatus::Quiet => self.tick(None),
                }
            };
            // Check for pause/stop after matching and before sending input.
            mailbox.drain(self.offline && !dirty, &mut batch);
            for cmd in batch.drain(..) {
                if matches!(cmd, Command::Stop) { break 'capture; }
                dirty |= self.command(cmd);
            }
            if self.auto.enabled { dirty |= self.send_input(action); }
            if dirty {
                let view = self.snapshot();
                let old = mailbox.latest.lock().unwrap().replace(view);
                drop(old);
            }
        }
        stats.finish(&self.session);
        self
    }
}

#[derive(Default)]
struct Stats {
    last: Option<Instant>,
    frames: u64,
    gaps: Duration,
    longest: Duration,
}

impl Stats {
    fn received(&mut self) {
        let now = Instant::now();
        if let Some(last) = self.last.replace(now) {
            let gap = now.duration_since(last);
            self.gaps += gap;
            self.longest = self.longest.max(gap);
        }
        self.frames += 1;
    }

    fn finish(&self, s: &ScrollSession) {
        if std::env::var_os("TOMOYO_SCROLL_TRACE").is_some() {
            log_scroll_event(&format!(
                "buffers={} mean_gap_us={} max_gap_us={} matches={} match_us={} rejected={} last={}",
                self.frames, self.gaps.as_micros() / u128::from(self.frames.max(2) - 1), self.longest.as_micros(),
                s.attempts, s.match_time.as_micros(), s.rejected, s.canvas.last_match_diag()
            ));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::thread;

    #[test]
    fn disconnect_stops_input_but_commands_and_export_still_work() {
        let r = ScreenRect { x: 0, y: 0, w: 240, h: 160 };
        let src = CaptureSource {
            has_wayland: true, pw: std::ptr::null_mut(), rd_active: false,
            is_rgb0: false, crop: r, border: r, fw: 240, fh: 160,
        };
        let pixels = vec![222; 240 * 160 * 4];
        let session = ScrollSession::new(ScrollAxis::Vertical, 240, 160, pixels.clone());
        let mut worker = Worker {
            src, session, auto: AutoScrollState::new(ScrollAxis::Vertical, r), region: r, screen: r, hud: r,
            preview_rect: None, ratio: None, collapsed: false, offline: false,
        };
        worker.auto.enabled = true;
        let latest = Arc::new(Mailbox::default());
        let shared = latest.clone();
        let task = thread::spawn(move || Box::new(worker).run(shared));
        let start = Instant::now();
        let next = || loop {
            if let Some(view) = latest.take_view() { break view; }
            assert!(start.elapsed() < Duration::from_secs(3));
            thread::sleep(Duration::from_millis(2));
        };
        let view = next();
        assert!(view.offline && !view.automatic);
        latest.send(Command::Preview(true, None));
        assert_eq!(next().preview.h, 30);
        latest.send(Command::Stop);
        let result = task.join().unwrap();
        assert!(result.session.canvas.bgra == pixels);
    }
}
