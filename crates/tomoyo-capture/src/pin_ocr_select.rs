//! Character-level Live-Text OCR & text-card selection model for Desktop Pins:
//! JSON `cx` parsing, glyph-aligned hit-testing, midpoint char picking,
//! double-click word / triple-click line, multi-column gutter guard, and TSV export.
//! Rendering & collision-avoiding action pill live in `pin_ocr_render`.

#![cfg_attr(not(any(windows, target_os = "linux")), allow(dead_code))]

use crate::pin_ocr_render::{action_pill_rects as compute_action_pill_rects, ensure_char_xs, is_cjk};
pub(crate) use crate::pin_ocr_render::paint_ocr_overlay_f32;
use crate::pin_view::image_to_screen_f32;
use crate::screen::ScreenRect;

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct OcrWordBox {
    pub x0: i32,
    pub y0: i32,
    pub x1: i32,
    pub y1: i32,
    pub text: String,
    pub line_idx: usize,
    pub char_xs: Vec<[f32; 2]>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct DetectedLink {
    pub box_idx: usize,
    pub url: String,
}

#[derive(Clone, Copy, Debug)]
enum DragSelectMode {
    Linear { anchor_box: usize, anchor_char: usize, cur_box: usize, cur_char: usize },
    Rect { x0: i32, y0: i32, x1: i32, y1: i32 },
}

#[derive(Clone, Debug, Default)]
pub(crate) struct PinOcrOverlay {
    pub active: bool,
    pub boxes: Vec<OcrWordBox>,
    pub links: Vec<DetectedLink>,
    pub full_text: String,
    pub(crate) sel_ranges: Vec<Option<(usize, usize)>>,
    drag_mode: Option<DragSelectMode>,
}

fn is_word_char(c: char) -> bool {
    c.is_alphanumeric() || matches!(c, '_' | '-' | '.' | '/' | ':' | '#' | '@')
}

fn extract_link(text: &str) -> Option<String> {
    let trim_set = |c: char| matches!(c, '(' | ')' | '[' | ']' | '<' | '>' | ',' | ';' | '"' | '\'');
    for tok in text.trim().trim_matches(trim_set).split_whitespace() {
        let t = tok.trim_matches(|c: char| trim_set(c) || c == '.');
        if t.starts_with("http://") || t.starts_with("https://") { return Some(t.to_string()); }
        if t.starts_with("www.") && t.contains('.') && t.len() >= 7 { return Some(format!("https://{t}")); }
        let is_win = t.len() >= 4 && t.as_bytes()[0].is_ascii_alphabetic() && t.as_bytes()[1] == b':' && matches!(t.as_bytes()[2], b'\\' | b'/');
        let is_unix = (t.starts_with("/home/") || t.starts_with("/etc/") || t.starts_with("/usr/") || t.starts_with("/tmp/")) && t.len() >= 6;
        if is_win || is_unix { return Some(t.to_string()); }
    }
    None
}

pub(crate) fn parse_ocr_boxes_json(val: &serde_json::Value) -> PinOcrOverlay {
    let full_text = val.get("text").and_then(|v| v.as_str()).unwrap_or("").trim().to_string();
    let mut boxes = Vec::new();
    if let Some(arr) = val.get("boxes").and_then(|v| v.as_array()) {
        for item in arr {
            let x0 = item.get("x0").and_then(|v| v.as_i64()).unwrap_or(0) as i32;
            let y0 = item.get("y0").and_then(|v| v.as_i64()).unwrap_or(0) as i32;
            let x1 = item.get("x1").and_then(|v| v.as_i64()).unwrap_or(0) as i32;
            let y1 = item.get("y1").and_then(|v| v.as_i64()).unwrap_or(0) as i32;
            let text = item.get("text").and_then(|v| v.as_str()).unwrap_or("").trim();
            let line_idx = item.get("line_idx").and_then(|v| v.as_u64()).unwrap_or(0) as usize;
            if x1 <= x0 || y1 <= y0 || text.is_empty() { continue; }
            let raw_xs: Vec<[f32; 2]> = item.get("cx").and_then(|v| v.as_array()).map(|a| {
                a.iter().filter_map(|pair| {
                    let p = pair.as_array()?;
                    Some([p.first()?.as_f64()? as f32, p.get(1)?.as_f64()? as f32])
                }).collect()
            }).unwrap_or_default();
            let char_xs = ensure_char_xs(text, raw_xs);
            boxes.push(OcrWordBox { x0, y0, x1, y1, text: text.to_string(), line_idx, char_xs });
        }
    }
    PinOcrOverlay::from_boxes(boxes, full_text)
}

impl PinOcrOverlay {
    pub(crate) fn from_boxes(mut boxes: Vec<OcrWordBox>, full_text: String) -> Self {
        let mut links = Vec::new();
        for (idx, b) in boxes.iter_mut().enumerate() {
            let raw = std::mem::take(&mut b.char_xs);
            b.char_xs = ensure_char_xs(&b.text, raw);
            if let Some(url) = extract_link(&b.text) {
                links.push(DetectedLink { box_idx: idx, url });
            }
        }
        let n = boxes.len();
        Self { active: false, boxes, links, full_text, sel_ranges: vec![None; n], drag_mode: None }
    }

    pub(crate) fn is_dragging(&self) -> bool { self.drag_mode.is_some() }

    pub(crate) fn char_px_bounds(&self, idx: usize, ci: usize) -> (f32, f32) {
        let b = &self.boxes[idx];
        let bw = (b.x1 - b.x0).max(1) as f32;
        let [a, e] = b.char_xs.get(ci).copied().unwrap_or([0.0, 1.0]);
        (b.x0 as f32 + a * bw, b.x0 as f32 + e * bw)
    }

    pub(crate) fn glyph_px_bounds(&self, idx: usize) -> (f32, f32) {
        let b = &self.boxes[idx];
        let n = b.char_xs.len();
        if n == 0 { return (b.x0 as f32, b.x1 as f32); }
        let (l, _) = self.char_px_bounds(idx, 0);
        let (_, r) = self.char_px_bounds(idx, n - 1);
        (l, r.max(l + 1.0))
    }

    pub(crate) fn hit_box_at(&self, ix: i32, iy: i32) -> Option<usize> {
        let fx = ix as f32;
        self.boxes.iter().enumerate().find_map(|(i, b)| {
            let (gl, gr) = self.glyph_px_bounds(i);
            (fx >= gl - 3.0 && fx <= gr + 3.0 && iy >= b.y0 - 2 && iy <= b.y1 + 2).then_some(i)
        })
    }

    pub(crate) fn hit_link_at(&self, ix: i32, iy: i32) -> Option<&str> {
        let idx = self.hit_box_at(ix, iy)?;
        self.links.iter().find(|l| l.box_idx == idx).map(|l| l.url.as_str())
    }

    fn char_at_x(&self, idx: usize, ix: i32) -> usize {
        let n = self.boxes[idx].char_xs.len();
        if n <= 1 { return 0; }
        let fx = ix as f32;
        for i in 0..n - 1 {
            let (_, r) = self.char_px_bounds(idx, i);
            let (nl, _) = self.char_px_bounds(idx, i + 1);
            if fx < 0.5 * (r + nl) { return i; }
        }
        n - 1
    }

    pub(crate) fn has_selection(&self) -> bool { self.sel_ranges.iter().any(Option::is_some) }
    pub(crate) fn clear_selection(&mut self) { self.sel_ranges.fill(None); self.drag_mode = None; }

    pub(crate) fn select_all(&mut self) {
        for (i, b) in self.boxes.iter().enumerate() {
            let n = b.char_xs.len();
            self.sel_ranges[i] = (n > 0).then_some((0, n));
        }
        self.drag_mode = None;
    }

    pub(crate) fn select_word_at(&mut self, ix: i32, iy: i32) -> bool {
        let Some(idx) = self.hit_box_at(ix, iy) else { return false };
        let chars: Vec<char> = self.boxes[idx].text.chars().collect();
        if chars.is_empty() { return false; }
        let ci = self.char_at_x(idx, ix).min(chars.len() - 1);
        let ch = chars[ci];
        let kind = if is_cjk(ch) { 1u8 } else if is_word_char(ch) { 2u8 } else if ch.is_whitespace() { 3u8 } else { 0u8 };
        let pred = |c: char| match kind {
            1 => is_cjk(c),
            2 => is_word_char(c),
            3 => c.is_whitespace(),
            _ => false,
        };
        let mut s = ci;
        while s > 0 && pred(chars[s - 1]) { s -= 1; }
        let mut e = ci + 1;
        while e < chars.len() && pred(chars[e]) { e += 1; }
        self.sel_ranges.fill(None);
        self.sel_ranges[idx] = Some((s, e));
        self.drag_mode = None;
        true
    }

    pub(crate) fn select_line_at(&mut self, ix: i32, iy: i32) -> bool {
        let Some(idx) = self.hit_box_at(ix, iy) else { return false };
        let li = self.boxes[idx].line_idx;
        self.sel_ranges.fill(None);
        for (i, b) in self.boxes.iter().enumerate() {
            if b.line_idx == li && !b.char_xs.is_empty() {
                self.sel_ranges[i] = Some((0, b.char_xs.len()));
            }
        }
        self.drag_mode = None;
        true
    }

    pub(crate) fn begin_drag(&mut self, ix: i32, iy: i32) {
        if let Some(idx) = self.hit_box_at(ix, iy) {
            let c = self.char_at_x(idx, ix);
            self.drag_mode = Some(DragSelectMode::Linear { anchor_box: idx, anchor_char: c, cur_box: idx, cur_char: c });
            self.apply_drag_selection();
        } else {
            self.drag_mode = Some(DragSelectMode::Rect { x0: ix, y0: iy, x1: ix, y1: iy });
            self.sel_ranges.fill(None);
        }
    }

    pub(crate) fn update_drag(&mut self, ix: i32, iy: i32) {
        match self.drag_mode {
            Some(DragSelectMode::Linear { anchor_box, anchor_char, .. }) => {
                let next_box = self.hit_box_at(ix, iy).or_else(|| {
                    let ab = self.boxes.get(anchor_box)?;
                    let same_line_y = iy >= ab.y0 - 8 && iy <= ab.y1 + 8;
                    let edge_dist = |i: usize, b: &OcrWordBox| -> (f32, i32) {
                        let (gl, gr) = self.glyph_px_bounds(i);
                        let dx = if (ix as f32) < gl { gl - ix as f32 } else if (ix as f32) > gr { ix as f32 - gr } else { 0.0 };
                        let dy = if iy < b.y0 { b.y0 - iy } else if iy > b.y1 { iy - b.y1 } else { 0 };
                        (dx, dy)
                    };
                    if same_line_y {
                        let near_line = self.boxes.iter().enumerate()
                            .filter(|(_, b)| b.line_idx == ab.line_idx)
                            .filter_map(|(i, b)| { let (dx, dy) = edge_dist(i, b); (dx <= 42.0 && dy <= 12).then_some((dx, i)) })
                            .min_by(|a, b| a.0.total_cmp(&b.0))
                            .map(|(_, i)| i);
                        return near_line.or(Some(anchor_box));
                    }
                    self.boxes.iter().enumerate()
                        .filter_map(|(i, b)| {
                            let (dx, dy) = edge_dist(i, b);
                            (dx <= 48.0 && dy <= 28).then_some(((dx * dx + (dy as f32 * dy as f32) * 4.0), i))
                        })
                        .min_by(|a, b| a.0.total_cmp(&b.0))
                        .map(|(_, i)| i)
                });
                if let Some(cb) = next_box {
                    let cc = self.char_at_x(cb, ix);
                    self.drag_mode = Some(DragSelectMode::Linear { anchor_box, anchor_char, cur_box: cb, cur_char: cc });
                }
                self.apply_drag_selection();
            }
            Some(DragSelectMode::Rect { x0, y0, .. }) => {
                self.drag_mode = Some(DragSelectMode::Rect { x0, y0, x1: ix, y1: iy });
                self.apply_drag_selection();
            }
            None => {}
        }
    }

    pub(crate) fn end_drag(&mut self) { self.drag_mode = None; }

    fn apply_drag_selection(&mut self) {
        self.sel_ranges.fill(None);
        match self.drag_mode {
            Some(DragSelectMode::Linear { anchor_box, anchor_char, cur_box, cur_char }) => {
                let ((sb, sc), (eb, ec)) = if (anchor_box, anchor_char) <= (cur_box, cur_char) {
                    ((anchor_box, anchor_char), (cur_box, cur_char))
                } else { ((cur_box, cur_char), (anchor_box, anchor_char)) };
                for i in sb..=eb.min(self.boxes.len().saturating_sub(1)) {
                    let n = self.boxes[i].char_xs.len();
                    if n == 0 { continue; }
                    let lo = if i == sb { sc.min(n - 1) } else { 0 };
                    let hi = if i == eb { (ec + 1).min(n) } else { n };
                    if hi > lo { self.sel_ranges[i] = Some((lo, hi)); }
                }
            }
            Some(DragSelectMode::Rect { x0, y0, x1, y1 }) => {
                let (lx, rx) = (x0.min(x1) as f32, x0.max(x1) as f32);
                let (ty, by) = (y0.min(y1), y0.max(y1));
                for (i, b) in self.boxes.iter().enumerate() {
                    if b.y0 > by || b.y1 < ty { continue; }
                    let (mut lo, mut hi) = (None, 0usize);
                    for ci in 0..b.char_xs.len() {
                        let (l, r) = self.char_px_bounds(i, ci);
                        if r >= lx && l <= rx { if lo.is_none() { lo = Some(ci); } hi = ci + 1; }
                    }
                    if let Some(s) = lo && hi > s { self.sel_ranges[i] = Some((s, hi)); }
                }
            }
            None => {}
        }
    }

    pub(crate) fn extract_selected_text(&self) -> Option<(String, bool)> {
        let mut idxs: Vec<usize> = self.sel_ranges.iter().enumerate().filter_map(|(i, r)| r.map(|_| i)).collect();
        if idxs.is_empty() { return None; }
        idxs.sort_by_key(|&i| (self.boxes[i].line_idx, (self.boxes[i].y0 + self.boxes[i].y1) / 2, self.boxes[i].x0));
        let mut rows: Vec<Vec<usize>> = Vec::new();
        for idx in idxs {
            let b = &self.boxes[idx];
            let cy = (b.y0 + b.y1) / 2;
            let same_row = rows.last().is_some_and(|row| {
                let last = &self.boxes[*row.last().unwrap_or(&idx)];
                let max_h = (b.y1 - b.y0).max(last.y1 - last.y0).max(6);
                b.line_idx == last.line_idx || (cy - (last.y0 + last.y1) / 2).abs() <= max_h / 2
            });
            if same_row { if let Some(row) = rows.last_mut() { row.push(idx); } } else { rows.push(vec![idx]); }
        }
        let (mut out, mut has_tabs) = (String::new(), false);
        for (ri, row) in rows.iter_mut().enumerate() {
            if ri > 0 { out.push('\n'); }
            row.sort_by_key(|&i| self.boxes[i].x0);
            for (bi, &idx) in row.iter().enumerate() {
                let cur = &self.boxes[idx];
                let Some((s, e)) = self.sel_ranges[idx] else { continue };
                let piece: String = cur.text.chars().skip(s).take(e - s).collect();
                if piece.is_empty() { continue; }
                if bi > 0 {
                    let prev = &self.boxes[row[bi - 1]];
                    let gap = cur.x0 - prev.x1;
                    let min_h = (cur.y1 - cur.y0).min(prev.y1 - prev.y0).max(8) as f32;
                    if gap as f32 > min_h * 1.4 { out.push('\t'); has_tabs = true; }
                    else if out.chars().next_back().is_some_and(|c| !is_cjk(c) && !c.is_whitespace())
                        && piece.chars().next().is_some_and(|c| !is_cjk(c) && !c.is_whitespace()) { out.push(' '); }
                }
                out.push_str(&piece);
            }
        }
        (!out.is_empty()).then_some((out, has_tabs))
    }

    pub(crate) fn action_pill_rects(&self, dw: i32, dh: i32, scale: f32, vx: f32, vy: f32) -> Option<(ScreenRect, ScreenRect, ScreenRect)> {
        compute_action_pill_rects(self, dw, dh, scale, vx, vy)
    }

    pub(crate) fn drag_screen_rect(&self, scale: f32, vx: f32, vy: f32) -> Option<ScreenRect> {
        let Some(DragSelectMode::Rect { x0, y0, x1, y1 }) = self.drag_mode else { return None };
        let (sx0, sy0) = image_to_screen_f32(x0.min(x1) as f32, y0.min(y1) as f32, scale, vx, vy);
        let (sx1, sy1) = image_to_screen_f32(x0.max(x1) as f32, y0.max(y1) as f32, scale, vx, vy);
        Some(ScreenRect { x: sx0, y: sy0, w: (sx1 - sx0).max(1), h: (sy1 - sy0).max(1) })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn partial_char_drag_word_line_tsv_and_pill_work() {
        let val = serde_json::json!({
            "text": "订单 PL-202612230001 金额\nColA ColB",
            "boxes": [
                { "x0": 0, "y0": 10, "x1": 230, "y1": 30, "text": "订单 PL-202612230001 金额", "line_idx": 0 },
                { "x0": 10, "y0": 50, "x1": 60, "y1": 70, "text": "ColA", "line_idx": 1 },
                { "x0": 120, "y0": 50, "x1": 170, "y1": 70, "text": "ColB", "line_idx": 1 }
            ]
        });
        let mut ov = parse_ocr_boxes_json(&val);
        assert!(!ov.active, "OCR boxes load silently in drag-first mode");
        assert_eq!(ov.boxes[0].char_xs.len(), "订单 PL-202612230001 金额".chars().count());

        assert!(ov.select_word_at(85, 20));
        assert_eq!(ov.extract_selected_text(), Some(("PL-202612230001".into(), false)));
        assert!(ov.action_pill_rects(300, 120, 1.0, 0.0, 0.0).is_some());

        ov.clear_selection();
        let (lx, _) = ov.char_px_bounds(0, 0);
        let (_, rx) = ov.char_px_bounds(0, 1);
        ov.begin_drag(lx as i32 + 1, 20);
        ov.update_drag(rx as i32 - 1, 20);
        assert_eq!(ov.extract_selected_text(), Some(("订单".into(), false)));

        assert!(ov.select_line_at(20, 60));
        assert_eq!(ov.extract_selected_text(), Some(("ColA\tColB".into(), true)));

        ov.clear_selection();
        ov.begin_drag(0, 40);
        ov.update_drag(180, 80);
        assert_eq!(ov.extract_selected_text(), Some(("ColA\tColB".into(), true)));
        let mut buf = vec![0u8; 200 * 100 * 4];
        paint_ocr_overlay_f32(&mut buf, 200, 100, 1.0, 0.0, 0.0, &ov, None);
        assert!(buf.iter().any(|&v| v != 0), "marquee rect must paint even when !overlay.active");
        ov.end_drag();
    }

    #[test]
    fn spike_expansion_midpoint_pick_gutter_guard_and_pill_avoidance() {
        let spike_json = serde_json::json!({
            "text": "缩放与拖拽防抖\n单字级原位选字\n已修复",
            "boxes": [
                {
                    "x0": 19, "y0": 66, "x1": 125, "y1": 86, "text": "缩放与拖拽防抖", "line_idx": 0,
                    "cx": [[0.091,0.121],[0.212,0.242],[0.333,0.364],[0.455,0.485],[0.576,0.606],[0.727,0.758],[0.848,0.879]]
                },
                { "x0": 19, "y0": 92, "x1": 125, "y1": 112, "text": "单字级原位选字", "line_idx": 1 },
                {
                    "x0": 185, "y0": 66, "x1": 258, "y1": 86, "text": "已修复", "line_idx": 0,
                    "cx": [[0.429,0.476],[0.619,0.667],[0.762,0.810]]
                }
            ]
        });
        let mut ov = parse_ocr_boxes_json(&spike_json);
        let (gl, gr) = ov.glyph_px_bounds(0);
        assert!(gl < 26.0 && gr > 114.0, "spike fallback expands glyphs: {gl}..{gr}");
        // Right half of char 0 stays on char 0 via midpoint picking
        let (c0l, c0r) = ov.char_px_bounds(0, 0);
        assert_eq!(ov.char_at_x(0, (c0l + (c0r - c0l) * 0.85) as i32), 0);
        // Leading checkbox icon before "已修复" must not be hit
        assert_eq!(ov.hit_box_at(192, 76), None);
        // Dragging into wide gutter between col 1 (x1=125) and col 2 (x0~212) stays on col 1
        ov.begin_drag(30, 76);
        ov.update_drag(168, 76);
        assert_eq!(ov.extract_selected_text(), Some(("缩放与拖拽防抖".into(), false)));
        ov.end_drag();
        // Pill avoids crowded row 2 directly below row 1
        let (pill, _, _) = ov.action_pill_rects(320, 180, 1.0, 0.0, 0.0).unwrap();
        let row2 = ScreenRect { x: 19, y: 92, w: 106, h: 20 };
        let overlap = (pill.right().min(row2.right()) - pill.x.max(row2.x)).max(0) * (pill.bottom().min(row2.bottom()) - pill.y.max(row2.y)).max(0);
        assert_eq!(overlap, 0, "pill should avoid row 2: {pill:?}");
    }
}
