//! Character span expansion, collision-avoiding floating action pill placement,
//! and glyph-aligned overlay painting for Desktop Pin OCR / text cards.

#![cfg_attr(not(any(windows, target_os = "linux")), allow(dead_code))]

use crate::pin_ocr_select::PinOcrOverlay;
use crate::pin_resample::{fill_rect_blend, stroke_rect_blend};
use crate::pin_view::image_to_screen_f32;
use crate::screen::ScreenRect;

pub(crate) fn is_cjk(c: char) -> bool {
    matches!(c, '\u{2E80}'..='\u{9FFF}' | '\u{F900}'..='\u{FAFF}' | '\u{FF00}'..='\u{FFEF}')
}

fn char_weight(c: char) -> f32 {
    if c.is_whitespace() { 0.55 } else if is_cjk(c) { 1.9 } else if c.is_ascii_uppercase() { 1.15 } else { 0.95 }
}

fn expand_char_spans(chars: &[char], peaks: &[[f32; 2]]) -> Vec<[f32; 2]> {
    let n = chars.len();
    if n == 0 || peaks.len() != n { return peaks.to_vec(); }
    let w: Vec<f32> = chars.iter().map(|&c| char_weight(c)).collect();
    let c: Vec<f32> = peaks.iter().map(|p| 0.5 * (p[0] + p[1])).collect();
    if n == 1 {
        let half = (0.5 * (peaks[0][1] - peaks[0][0])).clamp(0.28, 0.45);
        return vec![[(c[0] - half).max(0.0), (c[0] + half).min(1.0)]];
    }
    let mut ratios: Vec<f32> = (0..n - 1)
        .map(|i| (c[i + 1] - c[i]).max(0.002) / (0.5 * (w[i] + w[i + 1])))
        .collect();
    ratios.sort_by(|a, b| a.total_cmp(b));
    let unit_w = ratios[ratios.len() / 2];
    let half: Vec<f32> = (0..n).map(|i| (0.54 * w[i] * unit_w).max(0.5 * (peaks[i][1] - peaks[i][0]))).collect();
    let mut l: Vec<f32> = (0..n).map(|i| (c[i] - half[i]).max(0.0)).collect();
    let mut r: Vec<f32> = (0..n).map(|i| (c[i] + half[i]).min(1.0)).collect();
    for i in 0..n - 1 {
        let mid = ((c[i] * w[i + 1] + c[i + 1] * w[i]) / (w[i] + w[i + 1])).clamp(0.0, 1.0);
        if (c[i + 1] - c[i]) <= (half[i] + half[i + 1]) * 1.35 {
            r[i] = mid;
            l[i + 1] = mid;
        } else {
            r[i] = r[i].min(mid);
            l[i + 1] = l[i + 1].max(mid);
        }
    }
    (0..n).map(|i| {
        let a = l[i].clamp(0.0, 1.0);
        let b = r[i].clamp(0.0, 1.0).max((a + 0.001).min(1.0));
        [a, b]
    }).collect()
}

pub(crate) fn ensure_char_xs(text: &str, raw_xs: Vec<[f32; 2]>) -> Vec<[f32; 2]> {
    let chars: Vec<char> = text.chars().collect();
    if chars.is_empty() { return Vec::new(); }
    if raw_xs.len() == chars.len() {
        let n = chars.len();
        let mean_w = raw_xs.iter().map(|p| (p[1] - p[0]).max(0.0)).sum::<f32>() / n as f32;
        let spike = if n == 1 {
            mean_w < 0.25
        } else {
            let c0 = 0.5 * (raw_xs[0][0] + raw_xs[0][1]);
            let c1 = 0.5 * (raw_xs[n - 1][0] + raw_xs[n - 1][1]);
            mean_w < 0.45 * ((c1 - c0).max(0.0) / (n - 1) as f32)
        };
        return if spike { expand_char_spans(&chars, &raw_xs) } else { raw_xs };
    }
    let weights: Vec<f32> = chars.iter().map(|&c| char_weight(c)).collect();
    let total: f32 = weights.iter().sum::<f32>().max(0.001);
    let mut acc = 0.0f32;
    weights.into_iter().map(|w| {
        let a = acc / total;
        acc += w;
        [a.clamp(0.0, 1.0), (acc / total).clamp(0.0, 1.0)]
    }).collect()
}

fn overlap_area(a: ScreenRect, b: ScreenRect) -> i64 {
    let ow = (a.right().min(b.right()) - a.x.max(b.x)).max(0) as i64;
    let oh = (a.bottom().min(b.bottom()) - a.y.max(b.y)).max(0) as i64;
    ow * oh
}

pub(crate) fn action_pill_rects(
    ov: &PinOcrOverlay, dw: i32, dh: i32, scale: f32, vx: f32, vy: f32,
) -> Option<(ScreenRect, ScreenRect, ScreenRect)> {
    if ov.is_dragging() || !ov.has_selection() || dw < 114 || dh < 36 { return None; }
    let (mut min_x, mut min_y, mut max_x, mut max_y) = (i32::MAX, i32::MAX, i32::MIN, i32::MIN);
    for (i, r) in ov.sel_ranges.iter().enumerate() {
        let Some((s, e)) = r else { continue };
        let (lx, _) = ov.char_px_bounds(i, *s);
        let (_, rx) = ov.char_px_bounds(i, e.saturating_sub(1));
        let (sx0, sy0) = image_to_screen_f32(lx, ov.boxes[i].y0 as f32, scale, vx, vy);
        let (sx1, sy1) = image_to_screen_f32(rx, ov.boxes[i].y1 as f32, scale, vx, vy);
        min_x = min_x.min(sx0); min_y = min_y.min(sy0); max_x = max_x.max(sx1); max_y = max_y.max(sy1);
    }
    if min_x == i32::MAX { return None; }
    let (pw, ph) = (104, 24);
    let sel_rc = ScreenRect { x: min_x, y: min_y, w: (max_x - min_x).max(1), h: (max_y - min_y).max(1) };
    let other_rects: Vec<ScreenRect> = ov.boxes.iter().enumerate().filter_map(|(i, b)| {
        if ov.sel_ranges[i].is_some() { return None; }
        let (gl, gr) = ov.glyph_px_bounds(i);
        let (sx0, sy0) = image_to_screen_f32(gl, b.y0 as f32, scale, vx, vy);
        let (sx1, sy1) = image_to_screen_f32(gr, b.y1 as f32, scale, vx, vy);
        Some(ScreenRect { x: sx0, y: sy0, w: (sx1 - sx0).max(1), h: (sy1 - sy0).max(1) })
    }).collect();
    let max_px = (dw - pw - 6).max(6);
    let max_py = (dh - ph - 6).max(6);
    let cx = (min_x + max_x - pw) / 2;
    let cy = (min_y + max_y - ph) / 2;
    let candidates = [
        (cx, min_y - 6 - ph),
        (cx, max_y + 6),
        (max_x + 8, cy),
        (min_x - 8 - pw, cy),
        (dw - pw - 8, dh - ph - 8),
        (dw - pw - 8, 8),
    ];
    let mut best = ScreenRect { x: cx.clamp(6, max_px), y: (min_y - 6 - ph).clamp(6, max_py), w: pw, h: ph };
    let mut best_score = i64::MAX;
    for (idx, (raw_x, raw_y)) in candidates.into_iter().enumerate() {
        let rc = ScreenRect { x: raw_x.clamp(6, max_px), y: raw_y.clamp(6, max_py), w: pw, h: ph };
        let sel_ov = overlap_area(rc, sel_rc);
        let other_ov: i64 = other_rects.iter().map(|&o| overlap_area(rc, o)).sum();
        let score = sel_ov * 4 + other_ov + (idx as i64) * 16;
        if score < best_score {
            best_score = score;
            best = rc;
        }
    }
    let copy = ScreenRect { x: best.x + 2, y: best.y + 2, w: 49, h: ph - 4 };
    let trans = ScreenRect { x: best.x + 53, y: best.y + 2, w: 49, h: ph - 4 };
    Some((best, copy, trans))
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn paint_ocr_overlay_f32(
    buf: &mut [u8], dw: i32, dh: i32, scale: f32, vx: f32, vy: f32,
    overlay: &PinOcrOverlay, hovered_idx: Option<usize>,
) {
    if !overlay.active && !overlay.has_selection() && hovered_idx.is_none() && !overlay.is_dragging() { return; }
    for (i, b) in overlay.boxes.iter().enumerate() {
        let (gl, gr) = overlay.glyph_px_bounds(i);
        let (sx0, sy0) = image_to_screen_f32(gl, b.y0 as f32, scale, vx, vy);
        let (sx1, sy1) = image_to_screen_f32(gr, b.y1 as f32, scale, vx, vy);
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
        if (overlay.active || hovered_idx == Some(i)) && overlay.links.iter().any(|l| l.box_idx == i) {
            fill_rect_blend(buf, dw, dh, ScreenRect { x: rect.x, y: rect.bottom() - 2, w: rect.w, h: 2 }, (14, 165, 233), 0.9);
        }
    }
    if let Some(marq) = overlay.drag_screen_rect(scale, vx, vy) {
        fill_rect_blend(buf, dw, dh, marq, (16, 185, 129), 0.14);
        stroke_rect_blend(buf, dw, dh, marq, (16, 185, 129), 0.9);
    }
}
