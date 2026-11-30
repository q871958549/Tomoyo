//! Pure-Rust anti-aliased 32-bit BGRA rasterizer with analytic-SDF modern tapered free-bend
//! arrows, true-Euclidean uniform-stroke ellipses, rounded rects, smooth pen/highlighter,
//! mosaic/blur, step badges & hover/selection handles.

use crate::annotate::{eval_quad_bezier, text_bounds_estimate, AnnotColor, Annotation};
use crate::annotate_arrow::draw_modern_tapered_arrow;
use crate::overlay_icons::{
    blend_px, draw_aa_line, fill_circle_aa, fill_rounded_rect_aa, stroke_circle_aa,
    stroke_rounded_rect_aa,
};
use crate::screen::ScreenRect;

pub fn render_annotations(
    bgra: &mut [u8],
    width: i32,
    height: i32,
    offset_x: i32,
    offset_y: i32,
    annotations: &[Annotation],
) {
    for ann in annotations {
        render_single(bgra, width, height, offset_x, offset_y, ann);
    }
}

pub fn render_single(bgra: &mut [u8], w: i32, h: i32, ox: i32, oy: i32, ann: &Annotation) {
    match ann {
        Annotation::Rect { rect, color, thickness, filled } => {
            let r = ScreenRect { x: rect.x - ox, y: rect.y - oy, w: rect.w, h: rect.h };
            let t = (*thickness).clamp(1, 20) as f32;
            if *filled {
                fill_rounded_rect_aa(bgra, w, h, r, 4.0, *color, 0.28);
            }
            stroke_rounded_rect_aa(bgra, w, h, r, 3.0, t, *color, 1.0);
        }
        Annotation::Ellipse { rect, color, thickness, filled } => {
            let r = ScreenRect { x: rect.x - ox, y: rect.y - oy, w: rect.w, h: rect.h };
            draw_ellipse(bgra, w, h, r, *color, (*thickness).clamp(1, 20), *filled);
        }
        Annotation::Arrow { x0, y0, cx, cy, x1, y1, color, thickness } => {
            draw_modern_tapered_arrow(
                bgra, w, h,
                (x0 - ox) as f32, (y0 - oy) as f32,
                (cx - ox) as f32, (cy - oy) as f32,
                (x1 - ox) as f32, (y1 - oy) as f32,
                *color, (*thickness).clamp(1, 20),
            );
        }
        Annotation::Pen { points, color, thickness, highlighter } => {
            let t = (*thickness).clamp(2, 36) as f32;
            let alpha = if *highlighter { 0.38 } else { 1.0 };
            if points.len() == 1 {
                fill_circle_aa(bgra, w, h, (points[0].0 - ox) as f32, (points[0].1 - oy) as f32, t * 0.5, *color, alpha);
            } else {
                draw_smooth_pen(bgra, w, h, ox, oy, points, t, *color, alpha);
            }
        }
        Annotation::Mosaic { rect, block, blur } => {
            let r = ScreenRect { x: rect.x - ox, y: rect.y - oy, w: rect.w, h: rect.h };
            if *blur {
                apply_box_blur(bgra, w, h, r, ((*block) / 2).clamp(3, 18));
            } else {
                apply_mosaic(bgra, w, h, r, (*block).clamp(6, 36));
            }
        }
        Annotation::StepNumber { cx, cy, number, radius, color } => {
            draw_step_badge(bgra, w, h, (cx - ox, cy - oy), *number, (*radius).clamp(10, 26), *color);
        }
        Annotation::Text { .. } => {}
    }
}

/// Sleek micro-geometric handle renderer shared between boxes and the capture region.
/// Renders compact rounded white corner anchors (`5x5` / `7x7`) and micro-pill edge sliders (`11x5` / `5x11`).
pub fn draw_box_handles(
    bgra: &mut [u8],
    w: i32,
    h: i32,
    r: ScreenRect,
    accent: AnnotColor,
    alpha: f32,
    active: &[(usize, i32, i32)],
) {
    let shadow = AnnotColor(0x0F, 0x17, 0x2A);
    let white = AnnotColor(0xFF, 0xFF, 0xFF);
    let compact = r.w.min(r.h) < 32;
    for &(idx, hx, hy) in active {
        let (hw, hh, rad, stroke_w) = match idx {
            1 | 6 => (5, 2, 2.5, 1.15),
            3 | 4 => (2, 5, 2.5, 1.15),
            _ if compact => (2, 2, 1.3, 1.15),
            _ => (3, 3, 1.8, 1.25),
        };
        let (rw, rh) = (hw * 2 + 1, hh * 2 + 1);
        let cushion = ScreenRect { x: hx - hw - 1, y: hy - hh - 1, w: rw + 2, h: rh + 2 };
        let body = ScreenRect { x: hx - hw, y: hy - hh, w: rw, h: rh };
        fill_rounded_rect_aa(bgra, w, h, cushion, rad + 0.7, shadow, alpha * 0.34);
        fill_rounded_rect_aa(bgra, w, h, body, rad, white, alpha);
        stroke_rounded_rect_aa(bgra, w, h, body, rad, stroke_w, accent, alpha);
    }
}

pub fn draw_selection_handles(bgra: &mut [u8], w: i32, h: i32, ann: &Annotation, is_hover_only: bool) {
    if matches!(ann, Annotation::StepNumber { .. }) {
        return;
    }
    if let Annotation::Text { x, y, text, size, bold, .. } = ann {
        let r = text_bounds_estimate(*x, *y, text, *size, *bold);
        draw_dashed_frame(bgra, w, h, r, AnnotColor(0x3B, 0x82, 0xF6), if is_hover_only { 0.55 } else { 0.90 });
        return;
    }
    if let Annotation::Pen { points, .. } = ann {
        if points.len() >= 2 {
            let (mut lx, mut ly, mut rx, mut ry) = (i32::MAX, i32::MAX, i32::MIN, i32::MIN);
            for &(px, py) in points { lx = lx.min(px); ly = ly.min(py); rx = rx.max(px); ry = ry.max(py); }
            let r = ScreenRect::from_points(lx - 3, ly - 3, rx + 3, ry + 3);
            draw_dashed_frame(bgra, w, h, r, AnnotColor(0x3B, 0x82, 0xF6), if is_hover_only { 0.55 } else { 0.85 });
        }
        return;
    }
    if let Annotation::Rect { rect, .. } | Annotation::Ellipse { rect, .. } | Annotation::Mosaic { rect, .. } = ann {
        if is_hover_only {
            let hr = ScreenRect { x: rect.x - 2, y: rect.y - 2, w: rect.w + 4, h: rect.h + 4 };
            draw_dashed_frame(bgra, w, h, hr, AnnotColor(0x3B, 0x82, 0xF6), 0.55);
        } else {
            if !matches!(ann, Annotation::Rect { .. }) {
                draw_dashed_frame(bgra, w, h, *rect, AnnotColor(0x3B, 0x82, 0xF6), 0.45);
            }
            draw_box_handles(bgra, w, h, *rect, AnnotColor(0x25, 0x63, 0xEB), 1.0, &ann.active_control_points());
        }
        return;
    }
    let alpha = if is_hover_only { 0.70 } else { 1.0 };
    for (idx, hx, hy) in ann.active_control_points() {
        let is_bend = idx == 1;
        let rad = if is_hover_only { 2.6 } else if is_bend { 3.4 } else { 3.2 };
        let fill = if is_bend { AnnotColor(0xF5, 0x9E, 0x0B) } else { AnnotColor(0xFF, 0xFF, 0xFF) };
        let ring = if is_bend { AnnotColor(0xFF, 0xFF, 0xFF) } else { AnnotColor(0x25, 0x63, 0xEB) };
        let stroke_w = if is_bend { 1.15 } else { 1.25 };
        stroke_circle_aa(bgra, w, h, hx as f32 + 0.5, hy as f32 + 0.5, rad + 0.8, 1.0, AnnotColor(0x0F, 0x17, 0x2A), alpha * 0.42);
        fill_circle_aa(bgra, w, h, hx as f32 + 0.5, hy as f32 + 0.5, rad, fill, alpha);
        stroke_circle_aa(bgra, w, h, hx as f32 + 0.5, hy as f32 + 0.5, rad, stroke_w, ring, alpha);
    }
}

/// Crisp `1px` dashed bounding frame (used for text editors, freehand paths, and subtle hover states).
pub fn draw_dashed_frame(bgra: &mut [u8], w: i32, h: i32, r: ScreenRect, color: AnnotColor, alpha: f32) {
    if r.w < 4 || r.h < 4 { return; }
    let (x0, y0, x1, y1) = (r.x, r.y, r.right() - 1, r.bottom() - 1);
    let shadow = AnnotColor(0x0B, 0x0F, 0x19);
    let mut plot = |px: i32, py: i32, step: i32| {
        if (step % 8) < 4 {
            blend_px(bgra, w, h, px + 1, py + 1, shadow, alpha * 0.35);
            blend_px(bgra, w, h, px, py, color, alpha);
        }
    };
    for x in x0..=x1 { let s = x - x0; plot(x, y0, s); plot(x, y1, s); }
    for y in y0..=y1 { let s = y - y0; plot(x0, y, s); plot(x1, y, s); }
}

/// True Euclidean gradient-normalized ellipse SDF: uniform stroke width `t` around the entire
/// perimeter at ANY aspect ratio (even 500×20), with generous unclipped bounding box.
fn draw_ellipse(bgra: &mut [u8], w: i32, h: i32, r: ScreenRect, c: AnnotColor, t: i32, filled: bool) {
    if r.w < 4 || r.h < 4 { return; }
    let (rx, ry) = (r.w as f32 * 0.5, r.h as f32 * 0.5);
    let (cx, cy) = (r.x as f32 + rx, r.y as f32 + ry);
    let half_t = t as f32 * 0.5;
    let pad = (t + 4).max(6);
    let (sx, sy) = ((r.x - pad).max(0), (r.y - pad).max(0));
    let (ex, ey) = ((r.right() + pad).min(w), (r.bottom() + pad).min(h));
    for y in sy..ey {
        let dy = (y as f32 + 0.5) - cy;
        let uy = dy / ry;
        let gy = uy / ry;
        for x in sx..ex {
            let dx = (x as f32 + 0.5) - cx;
            let ux = dx / rx;
            let k1 = (ux * ux + uy * uy).sqrt();
            let gx = ux / rx;
            let k2 = (gx * gx + gy * gy).sqrt();
            let signed_dist = if k2 > 1e-6 { k1 * (k1 - 1.0) / k2 } else { -rx.min(ry) };
            if filled && signed_dist < -half_t {
                blend_px(bgra, w, h, x, y, c, 0.28);
            }
            let dist = signed_dist.abs();
            if dist <= half_t + 0.85 {
                blend_px(bgra, w, h, x, y, c, (half_t + 0.5 - dist).clamp(0.0, 1.0));
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_smooth_pen(
    bgra: &mut [u8], w: i32, h: i32, ox: i32, oy: i32,
    points: &[(i32, i32)], thickness: f32, color: AnnotColor, alpha: f32,
) {
    if alpha < 0.99 {
        let half = thickness * 0.5;
        let pad = half.ceil() as i32 + 2;
        let (mut lx, mut ly, mut rx, mut ry) = (i32::MAX, i32::MAX, i32::MIN, i32::MIN);
        for &(px, py) in points { lx = lx.min(px - ox); ly = ly.min(py - oy); rx = rx.max(px - ox); ry = ry.max(py - oy); }
        let (sx, sy, ex, ey) = ((lx - pad).max(0), (ly - pad).max(0), (rx + pad).min(w), (ry + pad).min(h));
        for y in sy..ey {
            let fy = y as f32 + 0.5;
            for x in sx..ex {
                let fx = x as f32 + 0.5;
                let mut best = f32::MAX;
                for seg in points.windows(2) {
                    let (x0, y0) = ((seg[0].0 - ox) as f32, (seg[0].1 - oy) as f32);
                    let (x1, y1) = ((seg[1].0 - ox) as f32, (seg[1].1 - oy) as f32);
                    let (dx, dy) = (x1 - x0, y1 - y0);
                    let lsq = dx * dx + dy * dy;
                    let t = if lsq > 0.001 { (((fx - x0) * dx + (fy - y0) * dy) / lsq).clamp(0.0, 1.0) } else { 0.0 };
                    let d = ((fx - (x0 + t * dx)).powi(2) + (fy - (y0 + t * dy)).powi(2)).sqrt();
                    if d < best { best = d; }
                }
                if best < half + 0.8 { blend_px(bgra, w, h, x, y, color, (half + 0.5 - best).clamp(0.0, 1.0) * alpha); }
            }
        }
        return;
    }
    if points.len() == 2 {
        draw_aa_line(bgra, w, h, (points[0].0 - ox) as f32, (points[0].1 - oy) as f32, (points[1].0 - ox) as f32, (points[1].1 - oy) as f32, thickness, color, 1.0);
        return;
    }
    let mut prev = ((points[0].0 - ox) as f32, (points[0].1 - oy) as f32);
    for i in 1..points.len() - 1 {
        let cur = ((points[i].0 - ox) as f32, (points[i].1 - oy) as f32);
        let nxt = ((points[i + 1].0 - ox) as f32, (points[i + 1].1 - oy) as f32);
        let mid = ((cur.0 + nxt.0) * 0.5, (cur.1 + nxt.1) * 0.5);
        for s in 1..=4 {
            let p = eval_quad_bezier(prev, cur, mid, s as f32 * 0.25);
            draw_aa_line(bgra, w, h, prev.0, prev.1, p.0, p.1, thickness, color, 1.0);
            prev = p;
        }
    }
    let last = ((points[points.len() - 1].0 - ox) as f32, (points[points.len() - 1].1 - oy) as f32);
    draw_aa_line(bgra, w, h, prev.0, prev.1, last.0, last.1, thickness, color, 1.0);
}

fn apply_mosaic(bgra: &mut [u8], w: i32, h: i32, r: ScreenRect, block: i32) {
    let c = r.clamp_to(w, h);
    if c.w <= 0 || c.h <= 0 { return; }
    let mut y = c.y;
    while y < c.bottom() {
        let y_end = (y + block).min(c.bottom());
        let mut x = c.x;
        while x < c.right() {
            let x_end = (x + block).min(c.right());
            let (mut sb, mut sg, mut sr, mut n) = (0u64, 0u64, 0u64, 0u64);
            for py in y..y_end {
                for px in x..x_end {
                    let off = ((py as usize) * (w as usize) + (px as usize)) * 4;
                    sb += bgra[off] as u64; sg += bgra[off + 1] as u64; sr += bgra[off + 2] as u64; n += 1;
                }
            }
            if let (Some(ab), Some(ag), Some(ar)) = (sb.checked_div(n), sg.checked_div(n), sr.checked_div(n)) {
                let (ab, ag, ar) = (ab as u8, ag as u8, ar as u8);
                for py in y..y_end {
                    for px in x..x_end {
                        let off = ((py as usize) * (w as usize) + (px as usize)) * 4;
                        bgra[off] = ab; bgra[off + 1] = ag; bgra[off + 2] = ar;
                    }
                }
            }
            x += block;
        }
        y += block;
    }
}

fn apply_box_blur(bgra: &mut [u8], w: i32, h: i32, r: ScreenRect, radius: i32) {
    let c = r.clamp_to(w, h);
    if c.w <= 2 || c.h <= 2 { return; }
    let (rw, rh) = (c.w as usize, c.h as usize);
    let mut tmp = vec![0u8; rw * rh * 4];
    for row in 0..rh {
        let sy = c.y + row as i32;
        for col in 0..rw {
            let (mut sb, mut sg, mut sr, mut n) = (0u32, 0u32, 0u32, 0u32);
            let x0 = (c.x + col as i32 - radius).max(c.x);
            let x1 = (c.x + col as i32 + radius).min(c.right() - 1);
            for sx in x0..=x1 {
                let off = ((sy as usize) * (w as usize) + (sx as usize)) * 4;
                sb += bgra[off] as u32; sg += bgra[off + 1] as u32; sr += bgra[off + 2] as u32; n += 1;
            }
            let doff = (row * rw + col) * 4;
            tmp[doff] = (sb / n) as u8; tmp[doff + 1] = (sg / n) as u8; tmp[doff + 2] = (sr / n) as u8;
        }
    }
    for row in 0..rh {
        let y0 = (row as i32 - radius).max(0) as usize;
        let y1 = (row as i32 + radius).min(rh as i32 - 1) as usize;
        for col in 0..rw {
            let (mut sb, mut sg, mut sr, mut n) = (0u32, 0u32, 0u32, 0u32);
            for ry in y0..=y1 {
                let soff = (ry * rw + col) * 4;
                sb += tmp[soff] as u32; sg += tmp[soff + 1] as u32; sr += tmp[soff + 2] as u32; n += 1;
            }
            let off = (((c.y + row as i32) as usize) * (w as usize) + ((c.x + col as i32) as usize)) * 4;
            bgra[off] = (sb / n) as u8; bgra[off + 1] = (sg / n) as u8; bgra[off + 2] = (sr / n) as u8;
        }
    }
}

const DIGIT_FONT: [[u8; 7]; 10] = [
    [0b01110, 0b10001, 0b10011, 0b10101, 0b11001, 0b10001, 0b01110],
    [0b00100, 0b01100, 0b00100, 0b00100, 0b00100, 0b00100, 0b01110],
    [0b01110, 0b10001, 0b00001, 0b00110, 0b01000, 0b10000, 0b11111],
    [0b01110, 0b10001, 0b00001, 0b00110, 0b00001, 0b10001, 0b01110],
    [0b00010, 0b00110, 0b01010, 0b10010, 0b11111, 0b00010, 0b00010],
    [0b11111, 0b10000, 0b11110, 0b00001, 0b00001, 0b10001, 0b01110],
    [0b00110, 0b01000, 0b10000, 0b11110, 0b10001, 0b10001, 0b01110],
    [0b11111, 0b00001, 0b00010, 0b00100, 0b01000, 0b01000, 0b01000],
    [0b01110, 0b10001, 0b10001, 0b01110, 0b10001, 0b10001, 0b01110],
    [0b01110, 0b10001, 0b10001, 0b01111, 0b00001, 0b00010, 0b01100],
];

fn draw_step_badge(bgra: &mut [u8], w: i32, h: i32, (cx, cy): (i32, i32), number: u32, radius: i32, col: AnnotColor) {
    let text_col = if col.0 > 220 && col.1 > 220 && col.2 > 220 { AnnotColor(0x18, 0x18, 0x1B) } else { AnnotColor(0xFF, 0xFF, 0xFF) };
    let r = radius as f32;
    fill_circle_aa(bgra, w, h, cx as f32, cy as f32, r + 1.6, AnnotColor(0xFF, 0xFF, 0xFF), 1.0);
    fill_circle_aa(bgra, w, h, cx as f32, cy as f32, r, col, 1.0);
    let scale = if radius >= 18 { 2 } else { 1 };
    let digits: Vec<usize> = number.clamp(1, 99).to_string().bytes().map(|b| (b - b'0') as usize).collect();
    let total_w = (digits.len() as i32) * (6 * scale) - scale;
    let (start_x, start_y) = (cx - total_w / 2, cy - (7 * scale) / 2);
    for (di, &d) in digits.iter().enumerate() {
        let gx = start_x + (di as i32) * (6 * scale);
        for (ry, &row_bits) in DIGIT_FONT[d].iter().enumerate() {
            for rx in 0..5 {
                if (row_bits & (1 << (4 - rx))) != 0 {
                    for sy in 0..scale {
                        for sx in 0..scale {
                            blend_px(bgra, w, h, gx + rx * scale + sx, start_y + (ry as i32) * scale + sy, text_col, 1.0);
                        }
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::annotate::{AnnotationStack, COLOR_PRESETS};

    #[test]
    fn small_boxes_adapt_handles_and_unselected_handles_never_steal_clicks() {
        let small = Annotation::Rect { rect: ScreenRect { x: 40, y: 40, w: 30, h: 20 }, color: COLOR_PRESETS[0], thickness: 2, filled: false };
        assert_eq!(small.active_control_points().iter().map(|&(i, _, _)| i).collect::<Vec<_>>(), vec![0, 2, 5, 7]);
        assert_eq!(small.hit_test_control(55, 40), None);
        assert!(small.hit_test(55, 40));
        let tiny = Annotation::Rect { rect: ScreenRect { x: 40, y: 40, w: 14, h: 14 }, color: COLOR_PRESETS[0], thickness: 2, filled: false };
        assert_eq!(tiny.active_control_points().iter().map(|&(i, _, _)| i).collect::<Vec<_>>(), vec![0, 7]);
        assert!(tiny.hit_test(47, 47) && tiny.hit_test_control(47, 47).is_none());
        let mut stack = AnnotationStack::default();
        stack.push(small);
        stack.push(Annotation::Rect { rect: ScreenRect { x: 140, y: 140, w: 60, h: 40 }, color: COLOR_PRESETS[1], thickness: 2, filled: false });
        assert_eq!((stack.hit_test_any_control(40, 40), stack.hit_test_any_control(140, 140)), (None, Some((1, 0))));
    }

    #[test]
    fn micro_handles_stay_compact_and_hover_uses_subtle_frame() {
        let b = Annotation::Rect { rect: ScreenRect { x: 30, y: 30, w: 36, h: 28 }, color: COLOR_PRESETS[0], thickness: 2, filled: false };
        let (mut sel_buf, mut hov_buf) = (vec![0u8; 40_000], vec![0u8; 40_000]);
        draw_selection_handles(&mut sel_buf, 100, 100, &b, false);
        let mut max_r = 0i32;
        for y in 20i32..41 { for x in 20i32..41 {
            if sel_buf[((y * 100 + x) * 4 + 3) as usize] > 0 { max_r = max_r.max((x - 30).abs()).max((y - 30).abs()); }
        } }
        assert!((2..=5).contains(&max_r), "corner radius <= 5px, got {max_r}");
        draw_selection_handles(&mut hov_buf, 100, 100, &b, true);
        assert_eq!(hov_buf[((30 * 100 + 30) * 4 + 3) as usize], 0);
    }
}
