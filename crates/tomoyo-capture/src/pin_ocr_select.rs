//! Live-Text OCR overlay for Desktop Pins: JSON box parsing, link detection,
//! reading-order & rectangular column selection, smart CJK/Latin/TSV joining, and painting.

#![cfg_attr(not(any(windows, target_os = "linux")), allow(dead_code))]

use crate::pin_resample::{fill_rect_blend, stroke_rect_blend};
use crate::pin_view::image_to_screen;
use crate::screen::ScreenRect;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct OcrWordBox {
    pub x0: i32,
    pub y0: i32,
    pub x1: i32,
    pub y1: i32,
    pub text: String,
    pub line_idx: usize,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct DetectedLink {
    pub box_idx: usize,
    pub url: String,
}

#[derive(Clone, Copy, Debug)]
enum DragSelectMode {
    Linear { anchor: usize, current: usize },
    Rect { x0: i32, y0: i32, x1: i32, y1: i32 },
}

#[derive(Clone, Debug, Default)]
pub(crate) struct PinOcrOverlay {
    pub active: bool,
    pub boxes: Vec<OcrWordBox>,
    pub links: Vec<DetectedLink>,
    pub full_text: String,
    selected: Vec<bool>,
    drag_mode: Option<DragSelectMode>,
}

fn extract_link(text: &str) -> Option<String> {
    let trimmed = text.trim().trim_matches(|c: char| matches!(c, '(' | ')' | '[' | ']' | '<' | '>' | ',' | ';' | '"' | '\''));
    for tok in trimmed.split_whitespace() {
        let t = tok.trim_matches(|c: char| matches!(c, '(' | ')' | '[' | ']' | '<' | '>' | ',' | ';' | '.' | '"' | '\''));
        if t.starts_with("http://") || t.starts_with("https://") {
            return Some(t.to_string());
        }
        if t.starts_with("www.") && t.contains('.') && t.len() >= 7 {
            return Some(format!("https://{t}"));
        }
        let is_win_abs = t.len() >= 4
            && t.as_bytes()[0].is_ascii_alphabetic()
            && t.as_bytes()[1] == b':'
            && matches!(t.as_bytes()[2], b'\\' | b'/');
        let is_unix_abs = (t.starts_with("/home/") || t.starts_with("/etc/") || t.starts_with("/usr/") || t.starts_with("/tmp/"))
            && t.len() >= 6;
        if is_win_abs || is_unix_abs {
            return Some(t.to_string());
        }
    }
    None
}

pub(crate) fn parse_ocr_boxes_json(val: &serde_json::Value) -> PinOcrOverlay {
    let full_text = val.get("text").and_then(|v| v.as_str()).unwrap_or("").trim().to_string();
    let mut boxes = Vec::new();
    let mut links = Vec::new();
    if let Some(arr) = val.get("boxes").and_then(|v| v.as_array()) {
        for item in arr {
            let x0 = item.get("x0").and_then(|v| v.as_i64()).unwrap_or(0) as i32;
            let y0 = item.get("y0").and_then(|v| v.as_i64()).unwrap_or(0) as i32;
            let x1 = item.get("x1").and_then(|v| v.as_i64()).unwrap_or(0) as i32;
            let y1 = item.get("y1").and_then(|v| v.as_i64()).unwrap_or(0) as i32;
            let text = item.get("text").and_then(|v| v.as_str()).unwrap_or("").trim();
            let line_idx = item.get("line_idx").and_then(|v| v.as_u64()).unwrap_or(0) as usize;
            if x1 <= x0 || y1 <= y0 || text.is_empty() {
                continue;
            }
            let idx = boxes.len();
            if let Some(url) = extract_link(text) {
                links.push(DetectedLink { box_idx: idx, url });
            }
            boxes.push(OcrWordBox { x0, y0, x1, y1, text: text.to_string(), line_idx });
        }
    }
    let selected = vec![false; boxes.len()];
    PinOcrOverlay { active: false, boxes, links, full_text, selected, drag_mode: None }
}

fn is_cjk(c: char) -> bool {
    matches!(c, '\u{2E80}'..='\u{9FFF}' | '\u{F900}'..='\u{FAFF}' | '\u{FF00}'..='\u{FFEF}')
}

impl PinOcrOverlay {
    pub(crate) fn hit_box_at(&self, ix: i32, iy: i32) -> Option<usize> {
        let pad = 4;
        self.boxes.iter().enumerate().find_map(|(i, b)| {
            (ix >= b.x0 - pad && ix <= b.x1 + pad && iy >= b.y0 - pad && iy <= b.y1 + pad).then_some(i)
        })
    }

    pub(crate) fn hit_link_at(&self, ix: i32, iy: i32) -> Option<&str> {
        let idx = self.hit_box_at(ix, iy)?;
        self.links.iter().find(|l| l.box_idx == idx).map(|l| l.url.as_str())
    }

    pub(crate) fn has_selection(&self) -> bool {
        self.selected.iter().any(|&v| v)
    }

    pub(crate) fn selected_indices(&self) -> Vec<usize> {
        self.selected.iter().enumerate().filter_map(|(i, &v)| v.then_some(i)).collect()
    }

    pub(crate) fn clear_selection(&mut self) {
        self.selected.fill(false);
        self.drag_mode = None;
    }

    pub(crate) fn select_all(&mut self) {
        self.selected.fill(true);
        self.drag_mode = None;
    }

    pub(crate) fn begin_drag(&mut self, ix: i32, iy: i32) {
        if let Some(idx) = self.hit_box_at(ix, iy) {
            self.drag_mode = Some(DragSelectMode::Linear { anchor: idx, current: idx });
            self.apply_drag_selection();
        } else {
            self.drag_mode = Some(DragSelectMode::Rect { x0: ix, y0: iy, x1: ix, y1: iy });
            self.selected.fill(false);
        }
    }

    pub(crate) fn update_drag(&mut self, ix: i32, iy: i32) {
        match self.drag_mode {
            Some(DragSelectMode::Linear { anchor, .. }) => {
                let next_idx = self.hit_box_at(ix, iy).or_else(|| {
                    self.boxes.iter().enumerate().min_by_key(|(_, b)| {
                        let cx = (b.x0 + b.x1) / 2;
                        let cy = (b.y0 + b.y1) / 2;
                        (cx - ix).pow(2) as i64 + (cy - iy).pow(2) as i64 * 4
                    }).map(|(i, _)| i)
                });
                if let Some(idx) = next_idx {
                    self.drag_mode = Some(DragSelectMode::Linear { anchor, current: idx });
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

    pub(crate) fn end_drag(&mut self) {
        self.drag_mode = None;
    }

    fn apply_drag_selection(&mut self) {
        self.selected.fill(false);
        match self.drag_mode {
            Some(DragSelectMode::Linear { anchor, current }) => {
                let (lo, hi) = (anchor.min(current), anchor.max(current));
                for s in self.selected.iter_mut().take(hi + 1).skip(lo) {
                    *s = true;
                }
            }
            Some(DragSelectMode::Rect { x0, y0, x1, y1 }) => {
                let (lx, rx) = (x0.min(x1), x0.max(x1));
                let (ty, by) = (y0.min(y1), y0.max(y1));
                for (i, b) in self.boxes.iter().enumerate() {
                    if b.x0 <= rx && b.x1 >= lx && b.y0 <= by && b.y1 >= ty {
                        self.selected[i] = true;
                    }
                }
            }
            None => {}
        }
    }

    pub(crate) fn extract_selected_text(&self) -> Option<(String, bool)> {
        let mut idxs = self.selected_indices();
        if idxs.is_empty() {
            return None;
        }
        idxs.sort_by_key(|&i| {
            let b = &self.boxes[i];
            (b.line_idx, (b.y0 + b.y1) / 2, b.x0)
        });
        let mut rows: Vec<Vec<usize>> = Vec::new();
        for idx in idxs {
            let b = &self.boxes[idx];
            let cy = (b.y0 + b.y1) / 2;
            let same_row = rows.last().is_some_and(|row| {
                let last = &self.boxes[*row.last().unwrap_or(&idx)];
                let lcy = (last.y0 + last.y1) / 2;
                let max_h = (b.y1 - b.y0).max(last.y1 - last.y0).max(6);
                (b.line_idx == last.line_idx) || (cy - lcy).abs() <= max_h / 2
            });
            if same_row {
                if let Some(row) = rows.last_mut() { row.push(idx); }
            } else {
                rows.push(vec![idx]);
            }
        }
        let mut out = String::new();
        let mut has_tabs = false;
        for (ri, row) in rows.iter_mut().enumerate() {
            if ri > 0 { out.push('\n'); }
            row.sort_by_key(|&i| self.boxes[i].x0);
            for (bi, &idx) in row.iter().enumerate() {
                let cur = &self.boxes[idx];
                if bi > 0 {
                    let prev = &self.boxes[row[bi - 1]];
                    let gap = cur.x0 - prev.x1;
                    let min_h = (cur.y1 - cur.y0).min(prev.y1 - prev.y0).max(8) as f32;
                    if gap as f32 > min_h * 1.4 {
                        out.push('\t');
                        has_tabs = true;
                    } else {
                        let pc = prev.text.chars().last();
                        let cc = cur.text.chars().next();
                        if pc.is_some_and(|c| !is_cjk(c)) && cc.is_some_and(|c| !is_cjk(c)) {
                            out.push(' ');
                        }
                    }
                }
                out.push_str(&cur.text);
            }
        }
        (!out.is_empty()).then_some((out, has_tabs))
    }

    pub(crate) fn drag_screen_rect(&self, scale: f32, vx: i32, vy: i32) -> Option<ScreenRect> {
        let Some(DragSelectMode::Rect { x0, y0, x1, y1 }) = self.drag_mode else { return None };
        let (sx0, sy0) = image_to_screen(x0.min(x1), y0.min(y1), scale, vx, vy);
        let (sx1, sy1) = image_to_screen(x0.max(x1), y0.max(y1), scale, vx, vy);
        Some(ScreenRect { x: sx0, y: sy0, w: (sx1 - sx0).max(1), h: (sy1 - sy0).max(1) })
    }
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn paint_ocr_overlay(
    buf: &mut [u8], dw: i32, dh: i32, scale: f32, vx: i32, vy: i32,
    overlay: &PinOcrOverlay, hovered_idx: Option<usize>,
) {
    if !overlay.active {
        return;
    }
    for (i, b) in overlay.boxes.iter().enumerate() {
        let (sx0, sy0) = image_to_screen(b.x0, b.y0, scale, vx, vy);
        let (sx1, sy1) = image_to_screen(b.x1, b.y1, scale, vx, vy);
        let rect = ScreenRect { x: sx0, y: sy0, w: (sx1 - sx0).max(2), h: (sy1 - sy0).max(2) };
        if rect.right() <= 0 || rect.bottom() <= 0 || rect.x >= dw || rect.y >= dh {
            continue;
        }
        let is_sel = overlay.selected.get(i).copied().unwrap_or(false);
        let is_hov = hovered_idx == Some(i);
        let is_link = overlay.links.iter().any(|l| l.box_idx == i);
        if is_sel {
            fill_rect_blend(buf, dw, dh, rect, (37, 99, 235), 0.34);
            stroke_rect_blend(buf, dw, dh, rect, (37, 99, 235), 0.85);
        } else if is_hov {
            fill_rect_blend(buf, dw, dh, rect, (16, 185, 129), 0.16);
            stroke_rect_blend(buf, dw, dh, rect, (16, 185, 129), 0.65);
        } else {
            stroke_rect_blend(buf, dw, dh, rect, (148, 163, 184), 0.25);
        }
        if is_link {
            let line = ScreenRect { x: rect.x, y: rect.bottom() - 2, w: rect.w, h: 2 };
            fill_rect_blend(buf, dw, dh, line, (14, 165, 233), 0.92);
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

    fn sample_overlay() -> PinOcrOverlay {
        let val = serde_json::json!({
            "text": "你好 世界 https://example.com\nColA ColB",
            "boxes": [
                { "x0": 10, "y0": 10, "x1": 50, "y1": 30, "text": "你好", "line_idx": 0 },
                { "x0": 52, "y0": 10, "x1": 92, "y1": 30, "text": "世界", "line_idx": 0 },
                { "x0": 110, "y0": 10, "x1": 240, "y1": 30, "text": "https://example.com", "line_idx": 0 },
                { "x0": 10, "y0": 50, "x1": 60, "y1": 70, "text": "ColA", "line_idx": 1 },
                { "x0": 120, "y0": 50, "x1": 170, "y1": 70, "text": "ColB", "line_idx": 1 }
            ]
        });
        parse_ocr_boxes_json(&val)
    }

    #[test]
    fn parses_boxes_links_and_joins_cjk_latin_and_tsv() {
        let mut ov = sample_overlay();
        assert_eq!(ov.boxes.len(), 5);
        assert_eq!(ov.hit_link_at(150, 20), Some("https://example.com"));

        ov.begin_drag(15, 15);
        ov.update_drag(60, 15);
        assert_eq!(ov.extract_selected_text(), Some(("你好世界".into(), false)));

        ov.clear_selection();
        ov.begin_drag(0, 40);
        ov.update_drag(180, 80);
        assert_eq!(ov.extract_selected_text(), Some(("ColA\tColB".into(), true)));

        ov.select_all();
        assert_eq!(ov.selected_indices().len(), 5);
    }
}
