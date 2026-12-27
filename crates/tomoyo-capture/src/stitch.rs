#![cfg_attr(not(windows), allow(dead_code))]

//! Pure-Rust vertical & horizontal scrolling long-screenshot stitching engine.
//!
//! Symmetrical full-overlap row/column signature search, frozen chrome locking,
//! light/dark luminance sensing, and 5-step frame undo (`Ctrl+Z`).

pub use crate::stitch_match::frame_changed_ratio;
use crate::stitch_match::{
    avg_luma_bgra, band_has_chrome, build_clean_sidebar_row, detect_active_rect,
    find_horizontal_delta, find_vertical_delta,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ScrollAxis { Vertical, Horizontal }

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StitchOutcome { Appended { delta_px: u32 }, Unchanged, LimitReached }

pub const MAX_STITCH_EXTENT: u32 = 16_384;

struct UndoEntry {
    prev_width: u32,
    prev_height: u32,
    prev_frame: Vec<u8>,
    prev_tail: Vec<u8>,
    prev_chrome_locked: bool,
    prev_act: (u32, u32, u32, u32),
    prev_fixed: (bool, bool),
}

pub struct StitchCanvas {
    pub axis: ScrollAxis,
    pub width: u32,
    pub height: u32,
    pub bgra: Vec<u8>,
    pub frames: usize,
    pub(crate) alignment_lost: bool,
    initial_extent: u32,
    prev_frame: Vec<u8>,
    first_frame: Vec<u8>,
    init_luma: u8,
    chrome_locked: bool,
    pub(crate) act_x0: u32,
    pub(crate) act_x1: u32,
    pub(crate) act_y0: u32,
    pub(crate) act_y1: u32,
    has_fixed_left: bool,
    has_fixed_right: bool,
    sidebar_fill_row: Vec<u8>,
    last_diag: String,
    undo_stack: Vec<UndoEntry>,
}

impl StitchCanvas {
    pub fn new(axis: ScrollAxis, width: u32, height: u32, first_frame: Vec<u8>) -> Self {
        let init_luma = avg_luma_bgra(&first_frame, width, height);
        Self {
            axis, width, height,
            prev_frame: first_frame.clone(), first_frame: first_frame.clone(), bgra: first_frame,
            frames: 1, init_luma, chrome_locked: false, alignment_lost: false,
            initial_extent: if axis == ScrollAxis::Vertical { height } else { width },
            act_x0: 0, act_x1: width, act_y0: 0, act_y1: height,
            has_fixed_left: false, has_fixed_right: false,
            sidebar_fill_row: Vec::new(), last_diag: String::new(), undo_stack: Vec::new(),
        }
    }

    pub(crate) fn added_extent(&self) -> u32 {
        let total = if self.axis == ScrollAxis::Vertical { self.height } else { self.width };
        total.saturating_sub(self.initial_extent)
    }

    pub fn is_light_content(&self) -> bool { self.init_luma >= 140 }
    pub fn can_undo(&self) -> bool { !self.undo_stack.is_empty() }
    pub fn prev_frame_slice(&self) -> &[u8] { &self.prev_frame }
    pub fn last_match_diag(&self) -> &str { &self.last_diag }

    #[cfg_attr(not(target_os = "linux"), allow(dead_code))]
    pub fn is_reverse_scroll(&self, frame: &[u8], fw: u32, fh: u32) -> bool {
        if self.frames <= 1 || frame.len() < (fw as usize) * (fh as usize) * 4 {
            return false;
        }
        let (ax0, ax1, ay0, ay1) = (self.act_x0, self.act_x1, self.act_y0, self.act_y1);
        match self.axis {
            ScrollAxis::Vertical if fw == self.width && ay1.saturating_sub(ay0) >= 48 => {
                find_vertical_delta(frame, &self.prev_frame, fw, ax0, ax1, ay0, ay1)
                    .is_some_and(|(d, bs, ss, fz)| d >= 6 && accept_delta(bs, ss, fz))
            }
            ScrollAxis::Horizontal if fh == self.height && ax1.saturating_sub(ax0) >= 48 => {
                find_horizontal_delta(frame, &self.prev_frame, fw, ax0, ax1, ay0, ay1)
                    .is_some_and(|(d, bs, ss, fz)| d >= 6 && accept_delta(bs, ss, fz))
            }
            _ => false,
        }
    }

    pub fn undo_last(&mut self) -> bool {
        let Some(u) = self.undo_stack.pop() else { return false; };
        match self.axis {
            ScrollAxis::Vertical => {
                let stride = (u.prev_width as usize) * 4;
                let keep = (u.prev_height as usize) * stride;
                self.bgra.truncate(keep);
                if !u.prev_tail.is_empty() && keep >= u.prev_tail.len() {
                    let off = keep - u.prev_tail.len();
                    self.bgra[off..keep].copy_from_slice(&u.prev_tail);
                }
            }
            ScrollAxis::Horizontal => {
                let (pw, cur_w, h) = (u.prev_width as usize, self.width as usize, u.prev_height as usize);
                let right_static = if h > 0 { u.prev_tail.len() / (h * 4) } else { 0 };
                let insert_x = pw.saturating_sub(right_static);
                let mut restored = vec![255u8; pw * h * 4];
                for row in 0..h {
                    let (dr, sr) = (row * pw * 4, row * cur_w * 4);
                    restored[dr..dr + insert_x * 4].copy_from_slice(&self.bgra[sr..sr + insert_x * 4]);
                    if right_static > 0 {
                        let tr = row * right_static * 4;
                        restored[dr + insert_x * 4..dr + pw * 4].copy_from_slice(&u.prev_tail[tr..tr + right_static * 4]);
                    }
                }
                self.bgra = restored;
            }
        }
        self.alignment_lost = false;
        self.width = u.prev_width;
        self.height = u.prev_height;
        self.prev_frame = u.prev_frame;
        self.frames = self.frames.saturating_sub(1).max(1);
        self.chrome_locked = u.prev_chrome_locked;
        (self.act_x0, self.act_x1, self.act_y0, self.act_y1) = u.prev_act;
        (self.has_fixed_left, self.has_fixed_right) = u.prev_fixed;
        true
    }

    pub fn push_frame(&mut self, frame: &[u8], fw: u32, fh: u32) -> StitchOutcome {
        if frame.len() < (fw as usize) * (fh as usize) * 4 || fw < 32 || fh < 32 {
            return StitchOutcome::Unchanged;
        }
        // A rejected candidate must not change the match area for a retry.
        let area = (self.act_x0, self.act_x1, self.act_y0, self.act_y1);
        let fixed = (self.has_fixed_left, self.has_fixed_right);
        let result = match self.axis {
            ScrollAxis::Vertical => self.push_vertical(frame, fw, fh),
            ScrollAxis::Horizontal => self.push_horizontal(frame, fw, fh),
        };
        if matches!(result, StitchOutcome::Appended { .. }) {
            self.alignment_lost = false;
        } else {
            (self.act_x0, self.act_x1, self.act_y0, self.act_y1) = area;
            (self.has_fixed_left, self.has_fixed_right) = fixed;
            if !self.chrome_locked { self.sidebar_fill_row.clear(); }
        }
        result
    }

    fn push_vertical(&mut self, frame: &[u8], fw: u32, fh: u32) -> StitchOutcome {
        if fw != self.width || self.prev_frame.len() != (fw as usize) * (fh as usize) * 4 {
            return StitchOutcome::Unchanged;
        }
        let Some((dx0, dx1, dy0, dy1)) = detect_active_rect(&self.prev_frame, frame, fw, fh, true) else {
            self.last_diag = "v:detect_active_rect=None".into();
            return StitchOutcome::Unchanged;
        };
        let prev_state = (self.chrome_locked, (self.act_x0, self.act_x1, self.act_y0, self.act_y1), (self.has_fixed_left, self.has_fixed_right));
        if !self.chrome_locked {
            let body = (dy0, dy1, dx0, dx1);
            let full_x1 = fw.saturating_sub(4).max(dx1);
            self.act_x0 = dx0;
            self.act_x1 = dx1;
            self.act_y0 = if dy0 > 0 && dy0 < fh * 55 / 100 && band_has_chrome(&self.prev_frame, fw, fh, (0, dy0, 4, full_x1), body) { dy0 } else { 0 };
            self.act_y1 = if dy1 < fh && fh.saturating_sub(dy1) < fh * 55 / 100 && band_has_chrome(&self.prev_frame, fw, fh, (dy1, fh, 4, full_x1), body) { dy1 } else { fh };
            self.has_fixed_left = dx0 >= 44 && band_has_chrome(&self.prev_frame, fw, fh, (self.act_y0, self.act_y1, 4, dx0), body);
            self.has_fixed_right = fw.saturating_sub(dx1) >= 44 && band_has_chrome(&self.prev_frame, fw, fh, (self.act_y0, self.act_y1, dx1 + 4, fw), body);
            if self.has_fixed_left || self.has_fixed_right {
                self.sidebar_fill_row = build_clean_sidebar_row(&self.first_frame, fw, self.act_y0, self.act_y1, self.act_x0, self.act_x1, self.has_fixed_left, self.has_fixed_right);
            }
        } else {
            self.act_x0 = self.act_x0.min(dx0);
            self.act_x1 = self.act_x1.max(dx1).min(fw.saturating_sub(34).max(dx1));
            self.act_y1 = self.act_y1.max(dy1);
        }

        let (ax0, ax1, ay0, mut ay1) = (self.act_x0, self.act_x1, self.act_y0, self.act_y1);
        if ax1.saturating_sub(ax0) < 24 || ay1.saturating_sub(ay0) < 48 {
            self.last_diag = format!("v:small_act=({ax0}..{ax1},{ay0}..{ay1})");
            return StitchOutcome::Unchanged;
        }

        let mut cand = find_vertical_delta(&self.prev_frame, frame, fw, ax0, ax1, ay0, ay1);
        let mut accepted = cand.is_some_and(|(_, bs, ss, fz)| accept_delta(bs, ss, fz));
        if !accepted && ay1.saturating_sub(ay0) >= 120 {
            let base_top = ay0.max(dy0).min(fh * 55 / 100);
            let q_y0 = (base_top + ay1.saturating_sub(base_top) / 4).min(fh * 55 / 100);
            let mut tries = [(false, 0u32, 0u32); 2];
            let mut tc = 0usize;
            if dy0 > ay0 && dy0 < fh * 55 / 100 { tries[tc] = (true, dy0, ay1.min(dy1)); tc += 1; }
            if q_y0 > ay0 && ay1.saturating_sub(q_y0) >= 64 { tries[tc] = (false, q_y0, ay1); tc += 1; }
            for &(lock_top, ry0, ry1) in &tries[..tc] {
                if ry1.saturating_sub(ry0) < 64 { continue; }
                let retry = find_vertical_delta(&self.prev_frame, frame, fw, ax0, ax1, ry0, ry1);
                if retry.is_some_and(|(_, bs, ss, fz)| bs < 2.2 && accept_delta(bs, ss, fz)) {
                    if lock_top { self.act_y0 = ry0; self.act_y1 = ry1; }
                    ay1 = ry1; cand = retry; accepted = true;
                    break;
                }
            }
        }
        let Some((delta, best_sad, second_sad, full_zero)) = cand else {
            self.last_diag = format!("v:find=None act=({ax0}..{ax1},{ay0}..{ay1}) det=({dx0}..{dx1},{dy0}..{dy1})");
            return StitchOutcome::Unchanged;
        };
        let micro = delta < 4;
        if accepted && micro && (best_sad >= 0.35 || full_zero < 0.08) {
            accepted = false;
        }
        // Adjacent hover highlights can resemble a whole-card scroll, especially
        // before fixed bars are known. Local motion or micro-deltas (<4px) need matching text edges.
        let local = dy1 - dy0 < fh / 3;
        if accepted && (local || micro || best_sad >= 1.0) {
            let rows = if local { 0..fh } else { ay0..ay1 };
            accepted = motion_agrees(&self.prev_frame, frame, fw, rows, delta, local || micro);
        }
        self.last_diag = format!(
            "v:ok={accepted} d={delta} bs={best_sad:.3} ss={second_sad:.3} fz={full_zero:.3} act=({ax0}..{ax1},{ay0}..{ay1}) det=({dx0}..{dx1},{dy0}..{dy1})"
        );
        if !accepted { return StitchOutcome::Unchanged; }
        if self.height + delta > MAX_STITCH_EXTENT { return StitchOutcome::LimitReached; }

        let bot_static = fh.saturating_sub(ay1) as usize;
        let stride = (fw as usize) * 4;
        let (old_h, new_h) = (self.height as usize, self.height as usize + delta as usize);
        // A browser may paint placeholders at the leading edge while scrolling.
        // Reuse confirmed overlap from the newer frame, away from the header.
        // Keep the replaced pixels in the same undo entry as the fixed footer.
        let overlap = (ay1 - ay0).saturating_sub(delta);
        let refresh = (overlap / 2).min(160).min(self.height - fh) as usize;
        let insert_y = old_h - bot_static;
        let src_base = (ay1 - delta) as usize;
        let fresh = &frame[(src_base - refresh) * stride..src_base * stride];
        let start = if fresh == &self.bgra[(insert_y - refresh) * stride..insert_y * stride] {
            insert_y
        } else { insert_y - refresh };
        self.save_undo_snapshot(prev_state, self.bgra[start * stride..].to_vec());

        self.chrome_locked = true;
        self.bgra.resize(new_h * stride, 255);
        let (cx0, cx1) = (if self.has_fixed_left { ax0 as usize } else { 0 }, if self.has_fixed_right { ax1 as usize } else { fw as usize });
        for row in start..insert_y + delta as usize {
            let (dst_off, src_off) = (row * stride, (src_base + row - insert_y) * stride);
            if row >= insert_y && !self.sidebar_fill_row.is_empty() {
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
        let prev_state = (self.chrome_locked, (self.act_x0, self.act_x1, self.act_y0, self.act_y1), (self.has_fixed_left, self.has_fixed_right));
        if !self.chrome_locked {
            let body = (dy0, dy1, dx0, dx1);
            self.act_x0 = if dx0 > 0 && dx0 < fw / 3 && band_has_chrome(&self.prev_frame, fw, fh, (dy0, dy1, 0, dx0), body) { dx0 } else { 0 };
            self.act_x1 = if dx1 < fw && fw.saturating_sub(dx1) < fw / 3 && band_has_chrome(&self.prev_frame, fw, fh, (dy0, dy1, dx1, fw), body) { dx1 } else { fw };
            self.act_y0 = dy0;
            self.act_y1 = dy1;
            self.has_fixed_left = self.act_x0 > 0;
        } else {
            self.act_x0 = self.act_x0.min(dx0);
            self.act_x1 = self.act_x1.max(dx1);
            self.act_y0 = self.act_y0.min(dy0);
            self.act_y1 = self.act_y1.max(dy1).min(fh.saturating_sub(26).max(dy1));
        }
        let (ax0, ax1, ay0, ay1) = (self.act_x0, self.act_x1, self.act_y0, self.act_y1);
        if ax1.saturating_sub(ax0) < 48 || ay1.saturating_sub(ay0) < 24 { return StitchOutcome::Unchanged; }

        let Some((delta, best_sad, second_sad, full_zero)) = find_horizontal_delta(&self.prev_frame, frame, fw, ax0, ax1, ay0, ay1) else {
            return StitchOutcome::Unchanged;
        };
        if !accept_delta(best_sad, second_sad, full_zero) { return StitchOutcome::Unchanged; }
        if delta < 4 && (best_sad >= 0.35 || full_zero < 0.08) { return StitchOutcome::Unchanged; }
        if self.width + delta > MAX_STITCH_EXTENT { return StitchOutcome::LimitReached; }

        let right_static = fw.saturating_sub(ax1) as usize;
        let (old_w, new_w, h) = (self.width as usize, self.width as usize + delta as usize, self.height as usize);
        let mut prev_tail = Vec::with_capacity(h * right_static * 4);
        if right_static > 0 {
            for row in 0..h {
                let off = (row * old_w + old_w - right_static) * 4;
                prev_tail.extend_from_slice(&self.bgra[off..off + right_static * 4]);
            }
        }
        self.save_undo_snapshot(prev_state, prev_tail);

        self.chrome_locked = true;
        let (insert_x, src_base) = (old_w.saturating_sub(right_static), (ax1 - delta) as usize);
        let mut next = vec![255u8; new_w * h * 4];
        for row in 0..h {
            let (dr, or, sr) = (row * new_w * 4, row * old_w * 4, row * (fw as usize) * 4);
            next[dr..dr + insert_x * 4].copy_from_slice(&self.bgra[or..or + insert_x * 4]);
            next[dr + insert_x * 4..dr + (insert_x + delta as usize) * 4].copy_from_slice(&frame[sr + src_base * 4..sr + (src_base + delta as usize) * 4]);
            if right_static > 0 {
                next[dr + (new_w - right_static) * 4..dr + new_w * 4].copy_from_slice(&frame[sr + (ax1 as usize) * 4..sr + (fw as usize) * 4]);
            }
        }
        self.bgra = next;
        self.prev_frame.copy_from_slice(&frame[..(fw as usize) * h * 4]);
        self.width = new_w as u32;
        self.frames += 1;
        StitchOutcome::Appended { delta_px: delta }
    }

    fn save_undo_snapshot(&mut self, prev_state: (bool, (u32, u32, u32, u32), (bool, bool)), prev_tail: Vec<u8>) {
        if self.undo_stack.len() >= 5 { self.undo_stack.remove(0); }
        self.undo_stack.push(UndoEntry {
            prev_width: self.width, prev_height: self.height,
            prev_frame: self.prev_frame.clone(), prev_tail,
            prev_chrome_locked: prev_state.0, prev_act: prev_state.1, prev_fixed: prev_state.2,
        });
    }
}

// Flat card backgrounds can hide mismatched titles in the mean colour error.
// Look at contrasting edges in the overlap. Count only lines that changed,
// including sparse text outside the initial block when motion is localized.
fn motion_agrees(prev: &[u8], curr: &[u8], w: u32, rows: std::ops::Range<u32>, delta: u32, local: bool) -> bool {
    let stride = w as usize * 4;
    let shift = delta as usize * stride;
    let (mut still, mut moved, mut different) = (0, 0, 0);
    for y in rows.start..rows.end.saturating_sub(delta) {
        let start = y as usize * stride;
        if curr[start..start+stride] == prev[start..start+stride] { continue; }
        for i in (start + 4..start + stride).step_by(4) {
            if (0..3).all(|k| curr[i+k].abs_diff(curr[i+k-4]) < 32) { continue; }
            let aligned = |off| (0..3).all(|k: usize| curr[i+k].abs_diff(prev[i+off+k]) <= 15
                && curr[i+k-4].abs_diff(prev[i+off+k-4]) <= 15);
            match (aligned(0), aligned(shift)) {
                (true, false) => still += 1,
                (false, true) => moved += 1,
                (false, false) => different += 1,
                _ => {}
            }
        }
    }
    (!local || moved > 0) && moved * 2 >= still && (different < 32 || moved >= different * 2)
}

fn accept_delta(best_sad: f32, second_sad: f32, full_zero: f32) -> bool {
    full_zero >= 0.025
        && best_sad <= 12.0
        && best_sad < full_zero * 0.55
        && (best_sad < 2.2
            || best_sad < full_zero * 0.25
            || (best_sad < 9.0 && second_sad > best_sad * 1.22 + 0.10))
}

#[cfg(test)]
#[path = "stitch_tests.rs"]
mod tests;
