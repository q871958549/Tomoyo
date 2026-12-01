#![cfg_attr(not(windows), allow(dead_code))]

//! Pure-Rust vertical & horizontal scrolling long-screenshot stitching engine.
//!
//! Full-overlap row-signature search + exact pixel verification calibrated for sparse white
//! documents, dense media, wide margins, and fixed chrome (headers/footers/sidebars).

pub use crate::stitch_match::frame_changed_ratio;
use crate::stitch_match::{
    band_has_chrome, build_clean_sidebar_row, detect_active_rect, find_vertical_delta, sad_h,
    search_best_1d,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ScrollAxis { Vertical, Horizontal }

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StitchOutcome { Appended { delta_px: u32 }, Unchanged, LimitReached }

pub const MAX_STITCH_EXTENT: u32 = 16_384;

pub struct StitchCanvas {
    pub axis: ScrollAxis,
    pub width: u32,
    pub height: u32,
    pub bgra: Vec<u8>,
    pub frames: usize,
    prev_frame: Vec<u8>,
    first_frame: Vec<u8>,
    chrome_locked: bool,
    pub(crate) act_x0: u32,
    pub(crate) act_x1: u32,
    pub(crate) act_y0: u32,
    pub(crate) act_y1: u32,
    has_fixed_left: bool,
    has_fixed_right: bool,
    sidebar_fill_row: Vec<u8>,
}

impl StitchCanvas {
    pub fn new(axis: ScrollAxis, width: u32, height: u32, first_frame: Vec<u8>) -> Self {
        Self {
            axis, width, height,
            prev_frame: first_frame.clone(), first_frame: first_frame.clone(), bgra: first_frame,
            frames: 1, chrome_locked: false,
            act_x0: 0, act_x1: width, act_y0: 0, act_y1: height,
            has_fixed_left: false, has_fixed_right: false, sidebar_fill_row: Vec::new(),
        }
    }

    pub fn push_frame(&mut self, frame: &[u8], fw: u32, fh: u32) -> StitchOutcome {
        if frame.len() < (fw as usize) * (fh as usize) * 4 || fw < 32 || fh < 32 {
            return StitchOutcome::Unchanged;
        }
        match self.axis {
            ScrollAxis::Vertical => self.push_vertical(frame, fw, fh),
            ScrollAxis::Horizontal => self.push_horizontal(frame, fw, fh),
        }
    }

    fn push_vertical(&mut self, frame: &[u8], fw: u32, fh: u32) -> StitchOutcome {
        if fw != self.width || self.prev_frame.len() != (fw as usize) * (fh as usize) * 4 {
            return StitchOutcome::Unchanged;
        }
        let Some((dx0, dx1, dy0, dy1)) = detect_active_rect(&self.prev_frame, frame, fw, fh, true) else {
            return StitchOutcome::Unchanged;
        };
        if !self.chrome_locked {
            self.act_x0 = dx0;
            self.act_x1 = dx1;
            self.act_y0 = if dy0 > 0 && dy0 < fh / 3 && band_has_chrome(&self.prev_frame, fw, fh, 0, dy0, dx0, dx1, dy0, dy1) {
                dy0
            } else {
                0
            };
            self.act_y1 = if dy1 < fh && fh.saturating_sub(dy1) < fh / 3 && band_has_chrome(&self.prev_frame, fw, fh, dy1, fh, dx0, dx1, self.act_y0, dy1) {
                dy1
            } else {
                fh
            };
            self.has_fixed_left = dx0 >= 44
                && band_has_chrome(&self.prev_frame, fw, fh, self.act_y0, self.act_y1, 4, dx0.saturating_sub(4), self.act_y0, self.act_y1);
            self.has_fixed_right = fw.saturating_sub(dx1) >= 44
                && band_has_chrome(&self.prev_frame, fw, fh, self.act_y0, self.act_y1, dx1 + 4, fw.saturating_sub(4), self.act_y0, self.act_y1);
            if self.has_fixed_left || self.has_fixed_right {
                self.sidebar_fill_row = build_clean_sidebar_row(
                    &self.first_frame, fw, self.act_y0, self.act_y1, self.act_x0, self.act_x1,
                    self.has_fixed_left, self.has_fixed_right,
                );
            }
        } else {
            self.act_x0 = self.act_x0.min(dx0);
            self.act_x1 = self.act_x1.max(dx1).min(fw.saturating_sub(26).max(dx1));
            self.act_y0 = self.act_y0.min(dy0);
            self.act_y1 = self.act_y1.max(dy1);
        }

        let (ax0, ax1, ay0, ay1) = (self.act_x0, self.act_x1, self.act_y0, self.act_y1);
        let (act_w, act_h) = (ax1.saturating_sub(ax0), ay1.saturating_sub(ay0));
        if act_w < 24 || act_h < 48 { return StitchOutcome::Unchanged; }

        let Some((delta, best_sad, second_sad, full_zero)) = find_vertical_delta(&self.prev_frame, frame, fw, ax0, ax1, ay0, ay1) else {
            return StitchOutcome::Unchanged;
        };
        let accept = full_zero >= 0.04
            && best_sad <= 11.0
            && best_sad < full_zero * 0.42
            && (best_sad < 2.2 || best_sad < full_zero * 0.22 || (best_sad < 8.5 && second_sad > best_sad * 1.25 + 0.12));
        if !accept { return StitchOutcome::Unchanged; }
        if self.height + delta > MAX_STITCH_EXTENT { return StitchOutcome::LimitReached; }

        self.chrome_locked = true;
        let bot_static = fh.saturating_sub(ay1) as usize;
        let stride = (fw as usize) * 4;
        let (old_h, new_h) = (self.height as usize, self.height as usize + delta as usize);
        self.bgra.resize(new_h * stride, 255);

        let cx0 = if self.has_fixed_left { ax0 as usize } else { 0 };
        let cx1 = if self.has_fixed_right { ax1 as usize } else { fw as usize };
        let insert_y = old_h.saturating_sub(bot_static);
        let src_base = (ay1 - delta) as usize;
        for row in 0..delta as usize {
            let (dst_off, src_off) = ((insert_y + row) * stride, (src_base + row) * stride);
            if !self.sidebar_fill_row.is_empty() {
                if cx0 > 0 { self.bgra[dst_off..dst_off + cx0 * 4].copy_from_slice(&self.sidebar_fill_row[..cx0 * 4]); }
                if cx1 < fw as usize { self.bgra[dst_off + cx1 * 4..dst_off + stride].copy_from_slice(&self.sidebar_fill_row[cx1 * 4..stride]); }
            }
            self.bgra[dst_off + cx0 * 4..dst_off + cx1 * 4].copy_from_slice(&frame[src_off + cx0 * 4..src_off + cx1 * 4]);
        }
        for row in 0..bot_static {
            let (dst_off, src_off) = ((new_h - bot_static + row) * stride, (ay1 as usize + row) * stride);
            self.bgra[dst_off..dst_off + stride].copy_from_slice(&frame[src_off..src_off + stride]);
        }
        self.prev_frame.copy_from_slice(&frame[..stride * (fh as usize)]);
        self.height = new_h as u32;
        self.frames += 1;
        StitchOutcome::Appended { delta_px: delta }
    }

    fn push_horizontal(&mut self, frame: &[u8], fw: u32, fh: u32) -> StitchOutcome {
        if fh != self.height || self.prev_frame.len() != (fw as usize) * (fh as usize) * 4 {
            return StitchOutcome::Unchanged;
        }
        let Some((dx0, dx1, dy0, dy1)) = detect_active_rect(&self.prev_frame, frame, fw, fh, false) else {
            return StitchOutcome::Unchanged;
        };
        if !self.chrome_locked {
            self.act_x0 = if dx0 > 0 && dx0 < fw / 3 && band_has_chrome(&self.prev_frame, fw, fh, dy0, dy1, 0, dx0, dy0, dy1) { dx0 } else { 0 };
            self.act_x1 = if dx1 < fw && fw.saturating_sub(dx1) < fw / 3 && band_has_chrome(&self.prev_frame, fw, fh, dy0, dy1, dx1, fw, dy0, dy1) { dx1 } else { fw };
            self.act_y0 = dy0;
            self.act_y1 = dy1;
        }
        let (ax0, ax1, ay0, ay1) = (self.act_x0, self.act_x1, self.act_y0, self.act_y1);
        let (act_w, act_h) = (ax1.saturating_sub(ax0), ay1.saturating_sub(ay0));
        if act_w < 48 || act_h < 24 { return StitchOutcome::Unchanged; }

        let strip_w = (act_w / 3).clamp(24, 96).min(act_w / 2);
        let tpl_x = ax1.saturating_sub(strip_w + 4).max(ax0 + 4);
        let zero_sad = sad_h(&self.prev_frame, fw, tpl_x, frame, fw, tpl_x, strip_w, ay0, ay1, 2);
        let max_cx = tpl_x.saturating_sub(4);
        if max_cx <= ax0 || zero_sad < 0.04 { return StitchOutcome::Unchanged; }

        let (best_x, best_sad, second_best) = search_best_1d(ax0, max_cx, |x, step| {
            sad_h(&self.prev_frame, fw, tpl_x, frame, fw, x, strip_w, ay0, ay1, step)
        });
        let delta = tpl_x.saturating_sub(best_x);
        if delta < 4 || delta + 24 > act_w || best_sad > 11.0 || best_sad >= zero_sad * 0.50 {
            return StitchOutcome::Unchanged;
        }

        let trim = 2u32.min((act_w - delta) / 8);
        let ov_w = (act_w - delta).saturating_sub(trim * 2).max(12);
        let full_sad = sad_h(&self.prev_frame, fw, ax0 + delta + trim, frame, fw, ax0 + trim, ov_w, ay0, ay1, 2);
        let full_zero = sad_h(&self.prev_frame, fw, ax0 + trim, frame, fw, ax0 + trim, ov_w, ay0, ay1, 2);
        if !(full_zero >= 0.04 && full_sad < full_zero * 0.42
            && (full_sad < 2.2 || full_sad < full_zero * 0.22 || (full_sad < 8.5 && second_best > best_sad * 1.25 + 0.12)))
        {
            return StitchOutcome::Unchanged;
        }
        if self.width + delta > MAX_STITCH_EXTENT { return StitchOutcome::LimitReached; }

        self.chrome_locked = true;
        let right_static = fw.saturating_sub(ax1) as usize;
        let (old_w, new_w, h) = (self.width as usize, self.width as usize + delta as usize, self.height as usize);
        let (insert_x, src_base) = (old_w.saturating_sub(right_static), (ax1 - delta) as usize);
        let mut next = vec![255u8; new_w * h * 4];
        for row in 0..h {
            let (dr, or, sr) = (row * new_w * 4, row * old_w * 4, row * (fw as usize) * 4);
            next[dr..dr + insert_x * 4].copy_from_slice(&self.bgra[or..or + insert_x * 4]);
            next[dr + insert_x * 4..dr + (insert_x + delta as usize) * 4]
                .copy_from_slice(&frame[sr + src_base * 4..sr + (src_base + delta as usize) * 4]);
            if right_static > 0 {
                next[dr + (new_w - right_static) * 4..dr + new_w * 4]
                    .copy_from_slice(&frame[sr + (ax1 as usize) * 4..sr + (fw as usize) * 4]);
            }
        }
        self.bgra = next;
        self.prev_frame.copy_from_slice(&frame[..(fw as usize) * h * 4]);
        self.width = new_w as u32;
        self.frames += 1;
        StitchOutcome::Appended { delta_px: delta }
    }
}

#[cfg(test)]
#[path = "stitch_tests.rs"]
mod tests;
