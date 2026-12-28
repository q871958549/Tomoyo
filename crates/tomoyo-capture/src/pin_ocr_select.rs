//! Character-level Live-Text OCR & text-card overlay for Desktop Pins:
//! JSON `cx` + weighted fallback char spans, intra-line partial drag selection,
//! double-click word / triple-click line, TSV table rect selection, and floating action pill.

#![cfg_attr(not(any(windows, target_os = "linux")), allow(dead_code))]

use crate::pin_resample::{fill_rect_blend, stroke_rect_blend};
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
    sel_ranges: Vec<Option<(usize, usize)>>,
    drag_mode: Option<DragSelectMode>,
}

fn is_cjk(c: char) -> bool {
    matches!(c, '\u{2E80}'..='\u{9FFF}' | '\u{F900}'..='\u{FAFF}' | '\u{FF00}'..='\u{FFEF}')
}

fn is_word_char(c: char) -> bool {
    c.is_alphanumeric() || matches!(c, '_' | '-' | '.' | '/' | ':' | '#' | '@')
}

pub(crate) fn ensure_char_xs(text: &str, raw_xs: Vec<[f32; 2]>) -> Vec<[f32; 2]> {
    let chars: Vec<char> = text.chars().collect();
    if chars.is_empty() { return Vec::new(); }
    if raw_xs.len() == chars.len() { return raw_xs; }
    let weights: Vec<f32> = chars.iter().map(|&c| {
        if c.is_whitespace() { 0.55 } else if is_cjk(c) { 1.9 } else if c.is_ascii_uppercase() { 1.15 } else { 0.95 }
    }).collect();
    let total: f32 = weights.iter().sum::<f32>().max(0.001);
    let mut acc = 0.0f32;
    weights.into_iter().map(|w| {
        let a = acc / total;
        acc += w;
        [a.clamp(0.0, 1.0), (acc / total).clamp(0.0, 1.0)]
    }).collect()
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
        Self { active: n > 0, boxes, links, full_text, sel_ranges: vec![None; n], drag_mode: None }
    }

    pub(crate) fn hit_box_at(&self, ix: i32, iy: i32) -> Option<usize> {
        let pad = 3;
        self.boxes.iter().enumerate().find_map(|(i, b)| {
            (ix >= b.x0 - pad && ix <= b.x1 + pad && iy >= b.y0 - pad && iy <= b.y1 + pad).then_some(i)
        })
    }

    pub(crate) fn hit_link_at(&self, ix: i32, iy: i32) -> Option<&str> {
        let idx = self.hit_box_at(ix, iy)?;
        self.links.iter().find(|l| l.box_idx == idx).map(|l| l.url.as_str())
    }

    fn char_px_bounds(&self, idx: usize, ci: usize) -> (f32, f32) {
        let b = &self.boxes[idx];
        let bw = (b.x1 - b.x0).max(1) as f32;
        let [a, e] = b.char_xs.get(ci).copied().unwrap_or([0.0, 1.0]);
        (b.x0 as f32 + a * bw, b.x0 as f32 + e * bw)
    }

    fn char_at_x(&self, idx: usize, ix: i32) -> usize {
        let b = &self.boxes[idx];
        let n = b.char_xs.len();
        if n == 0 { return 0; }
        let fx = ix as f32;
        for i in 0..n {
            let (_, r) = self.char_px_bounds(idx, i);
            if fx <= r { return i; }
        }
        n.saturating_sub(1)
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
                    self.boxes.iter().enumerate().min_by_key(|(_, b)| {
                        let cx = (b.x0 + b.x1) / 2;
                        let cy = (b.y0 + b.y1) / 2;
                        (cx - ix).pow(2) as i64 + (cy - iy).pow(2) as i64 * 4
                    }).map(|(i, _)| i)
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
        if self.drag_mode.is_some() || !self.has_selection() || dw < 126 || dh < 40 { return None; }
        let (mut min_x, mut min_y, mut max_x, mut max_y) = (i32::MAX, i32::MAX, i32::MIN, i32::MIN);
        for (i, r) in self.sel_ranges.iter().enumerate() {
            let Some((s, e)) = r else { continue };
            let (lx, _) = self.char_px_bounds(i, *s);
            let (_, rx) = self.char_px_bounds(i, e.saturating_sub(1));
            let (sx0, sy0) = image_to_screen_f32(lx, self.boxes[i].y0 as f32, scale, vx, vy);
            let (sx1, sy1) = image_to_screen_f32(rx, self.boxes[i].y1 as f32, scale, vx, vy);
            min_x = min_x.min(sx0); min_y = min_y.min(sy0); max_x = max_x.max(sx1); max_y = max_y.max(sy1);
        }
        if min_x == i32::MAX { return None; }
        let (pw, ph) = (116, 26);
        let px = ((min_x + max_x - pw) / 2).clamp(6, (dw - pw - 6).max(6));
        let py = if max_y + 8 + ph <= dh - 6 { max_y + 8 } else if min_y - 8 - ph >= 6 { min_y - 8 - ph } else { (dh - ph - 8).max(6) };
        let bg = ScreenRect { x: px, y: py, w: pw, h: ph };
        let copy = ScreenRect { x: px + 2, y: py + 2, w: 55, h: ph - 4 };
        let trans = ScreenRect { x: px + 59, y: py + 2, w: 55, h: ph - 4 };
        Some((bg, copy, trans))
    }

    pub(crate) fn drag_screen_rect(&self, scale: f32, vx: f32, vy: f32) -> Option<ScreenRect> {
        let Some(DragSelectMode::Rect { x0, y0, x1, y1 }) = self.drag_mode else { return None };
        let (sx0, sy0) = image_to_screen_f32(x0.min(x1) as f32, y0.min(y1) as f32, scale, vx, vy);
        let (sx1, sy1) = image_to_screen_f32(x0.max(x1) as f32, y0.max(y1) as f32, scale, vx, vy);
        Some(ScreenRect { x: sx0, y: sy0, w: (sx1 - sx0).max(1), h: (sy1 - sy0).max(1) })
    }
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn paint_ocr_overlay_f32(
    buf: &mut [u8], dw: i32, dh: i32, scale: f32, vx: f32, vy: f32,
    overlay: &PinOcrOverlay, hovered_idx: Option<usize>,
) {
    if !overlay.active { return; }
    for (i, b) in overlay.boxes.iter().enumerate() {
        let (sx0, sy0) = image_to_screen_f32(b.x0 as f32, b.y0 as f32, scale, vx, vy);
        let (sx1, sy1) = image_to_screen_f32(b.x1 as f32, b.y1 as f32, scale, vx, vy);
        let rect = ScreenRect { x: sx0, y: sy0, w: (sx1 - sx0).max(2), h: (sy1 - sy0).max(2) };
        if rect.right() <= 0 || rect.bottom() <= 0 || rect.x >= dw || rect.y >= dh { continue; }
        if hovered_idx == Some(i) && overlay.sel_ranges[i].is_none() {
            fill_rect_blend(buf, dw, dh, rect, (16, 185, 129), 0.14);
        }
        if let Some((s, e)) = overlay.sel_ranges[i] {
            let (lx, _) = overlay.char_px_bounds(i, s);
            let (_, rx) = overlay.char_px_bounds(i, e.saturating_sub(1));
            let (x0, _) = image_to_screen_f32(lx, b.y0 as f32, scale, vx, vy);
            let (x1, _) = image_to_screen_f32(rx, b.y1 as f32, scale, vx, vy);
            let sr = ScreenRect { x: x0, y: rect.y, w: (x1 - x0).max(3), h: rect.h };
            fill_rect_blend(buf, dw, dh, sr, (37, 99, 235), 0.36);
            stroke_rect_blend(buf, dw, dh, sr, (37, 99, 235), 0.78);
        }
        if overlay.links.iter().any(|l| l.box_idx == i) {
            fill_rect_blend(buf, dw, dh, ScreenRect { x: rect.x, y: rect.bottom() - 2, w: rect.w, h: 2 }, (14, 165, 233), 0.9);
        }
    }
    if let Some(marq) = overlay.drag_screen_rect(scale, vx, vy) {
        fill_rect_blend(buf, dw, dh, marq, (16, 185, 129), 0.14);
        stroke_rect_blend(buf, dw, dh, marq, (16, 185, 129), 0.9);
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
        assert!(ov.active);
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
    }
}
