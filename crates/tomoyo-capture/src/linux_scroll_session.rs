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

pub(crate) fn render_scroll_preview_bgra(canvas: &StitchCanvas, dst_w: u32, dst_h: u32) -> Vec<u8> {
    let (dw, dh) = (dst_w.max(16) as usize, dst_h.max(16) as usize);
    let mut out = vec![0u8; dw * dh * 4];
    for y in 0..dh {
        for x in 0..dw {
            let border = x == 0 || y == 0 || x + 1 == dw || y + 1 == dh;
            let px = if border { [0x4F, 0x3D, 0x38, 0xFF] } else { [0x1C, 0x19, 0x16, 0xEC] };
            out[(y * dw + x) * 4..(y * dw + x + 1) * 4].copy_from_slice(&px);
        }
    }
    let (cw, ch) = (canvas.width.max(1) as f32, canvas.height.max(1) as f32);
    let (aw, ah) = ((dw - 4) as f32, (dh - 4) as f32);
    let (sx0, sy0, sw, sh, out_w, out_h) = if canvas.axis == ScrollAxis::Vertical {
        let scale = (aw / cw).min(1.0);
        let vw = (cw * scale).round().max(1.0) as usize;
        let vis_h = (ah / scale).min(ch);
        let vh = (vis_h * scale).round().max(1.0) as usize;
        (0.0, (ch - vis_h).max(0.0), cw, vis_h, vw.min(dw - 4), vh.min(dh - 4))
    } else {
        let scale = (ah / ch).min(1.0);
        let vh = (ch * scale).round().max(1.0) as usize;
        let vis_w = (aw / scale).min(cw);
        let vw = (vis_w * scale).round().max(1.0) as usize;
        ((cw - vis_w).max(0.0), 0.0, vis_w, ch, vw.min(dw - 4), vh.min(dh - 4))
    };
    let ox = 2 + ((dw - 4).saturating_sub(out_w)) / 2;
    let oy = 2 + ((dh - 4).saturating_sub(out_h)) / 2;
    let stride = (canvas.width as usize) * 4;
    for dy in 0..out_h {
        let sy_a = (sy0 + (dy as f32 / out_h as f32) * sh) as usize;
        let sy_b = (sy_a + ((sh / out_h as f32) * 0.5) as usize).min(canvas.height.saturating_sub(1) as usize);
        for dx in 0..out_w {
            let sx_a = (sx0 + (dx as f32 / out_w as f32) * sw) as usize;
            let sx_b = (sx_a + ((sw / out_w as f32) * 0.5) as usize).min(canvas.width.saturating_sub(1) as usize);
            let mut sum = [0u32; 3];
            for &(sx, sy) in &[(sx_a, sy_a), (sx_b, sy_a), (sx_a, sy_b), (sx_b, sy_b)] {
                let off = sy * stride + sx * 4;
                if off + 3 < canvas.bgra.len() {
                    sum[0] += canvas.bgra[off] as u32;
                    sum[1] += canvas.bgra[off + 1] as u32;
                    sum[2] += canvas.bgra[off + 2] as u32;
                }
            }
            let di = ((oy + dy) * dw + (ox + dx)) * 4;
            out[di] = (sum[0] / 4) as u8;
            out[di + 1] = (sum[1] / 4) as u8;
            out[di + 2] = (sum[2] / 4) as u8;
            out[di + 3] = 255;
        }
    }
    out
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
        let pv = render_scroll_preview_bgra(&sess.canvas, 120, 64);
        assert_eq!(pv.len(), 120 * 64 * 4);
    }
}
