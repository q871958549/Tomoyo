//! Pure-Rust frame settlement & stitch session controller for Linux scroll capture.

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

pub(crate) struct ScrollSession {
    pub canvas: StitchCanvas,
    last_raw: Vec<u8>,
    moving_ticks: u32,
    pub limit_hit: bool,
    pub note: Option<(String, Instant)>,
}

impl ScrollSession {
    pub fn new(axis: ScrollAxis, w: u32, h: u32, first: Vec<u8>) -> Self {
        let last_raw = first.clone();
        Self {
            canvas: StitchCanvas::new(axis, w, h, first),
            last_raw,
            moving_ticks: 0,
            limit_hit: false,
            note: Some(("请手动滚动目标页面".into(), Instant::now() + Duration::from_secs(3))),
        }
    }

    pub fn set_note(&mut self, msg: impl Into<String>) {
        self.note = Some((msg.into(), Instant::now() + Duration::from_millis(1600)));
    }

    pub fn toggle_axis(&mut self) -> bool {
        if self.canvas.frames > 1 {
            self.set_note("请先撤销至首帧再切换方向");
            return false;
        }
        let next = if self.canvas.axis == ScrollAxis::Vertical {
            ScrollAxis::Horizontal
        } else {
            ScrollAxis::Vertical
        };
        let (w, h, first) = (self.canvas.width, self.canvas.height, self.last_raw.clone());
        self.canvas = StitchCanvas::new(next, w, h, first);
        self.limit_hit = false;
        self.set_note(if next == ScrollAxis::Vertical { "已切换：纵向长截图" } else { "已切换：横向长截图" });
        true
    }

    pub fn undo(&mut self) -> bool {
        if !self.canvas.undo_last() {
            return false;
        }
        self.last_raw = self.canvas.prev_frame_slice().to_vec();
        self.moving_ticks = 0;
        self.limit_hit = false;
        self.set_note(format!("已撤销 · {}帧", self.canvas.frames));
        true
    }

    pub fn feed_frame(&mut self, frame: &[u8], w: u32, h: u32) -> Option<StitchOutcome> {
        if self.limit_hit || frame.len() < (w as usize) * (h as usize) * 4 {
            return None;
        }
        let delta_raw = frame_changed_ratio(&self.last_raw, frame, w, h);
        if delta_raw > 0.004 {
            self.last_raw.copy_from_slice(frame);
            self.moving_ticks = self.moving_ticks.saturating_add(1);
            if self.moving_ticks >= 3 {
                let res = self.canvas.push_frame(frame, w, h);
                match res {
                    StitchOutcome::Appended { .. } => { self.moving_ticks = 0; return Some(res); }
                    StitchOutcome::LimitReached => {
                        self.limit_hit = true;
                        self.set_note("已达 16384px 长度上限");
                        return Some(res);
                    }
                    StitchOutcome::Unchanged => {}
                }
            }
            return None;
        }
        self.moving_ticks = 0;
        if frame_changed_ratio(self.canvas.prev_frame_slice(), frame, w, h) > 0.004 {
            let res = self.canvas.push_frame(frame, w, h);
            if res == StitchOutcome::LimitReached {
                self.limit_hit = true;
                self.set_note("已达 16384px 长度上限");
            }
            return Some(res);
        }
        None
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
    fn rgba_to_bgra_swaps_channels_and_sets_opaque_alpha() {
        let mut px = vec![10, 20, 30, 0, 200, 150, 100, 128];
        normalize_frame_bgra(&mut px, true);
        assert_eq!(px, vec![30, 20, 10, 255, 100, 150, 200, 255]);
    }

    #[test]
    fn scroll_session_stitches_settled_frames_undoes_and_toggles_axis() {
        let (w, vh) = (160, 120);
        let page = textured_page(w, 260);
        let f0 = slice_view(&page, w, 0, vh);
        let f1 = slice_view(&page, w, 72, vh);
        let mut sess = ScrollSession::new(ScrollAxis::Vertical, w, vh, f0);
        assert!(sess.toggle_axis());
        assert_eq!(sess.canvas.axis, ScrollAxis::Horizontal);
        assert!(sess.toggle_axis());
        assert!(sess.feed_frame(&f1, w, vh).is_none());
        assert_eq!(sess.feed_frame(&f1, w, vh), Some(StitchOutcome::Appended { delta_px: 72 }));
        assert_eq!(sess.canvas.height, vh + 72);
        assert!(!sess.toggle_axis());
        assert!(sess.undo());
        assert_eq!(sess.canvas.height, vh);
        assert!(sess.toggle_axis());
    }
}
