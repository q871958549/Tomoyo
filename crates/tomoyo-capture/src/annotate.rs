#![cfg_attr(not(windows), allow(dead_code))]

//! Editable vector annotation data model with 8-handle resize, unified modern tapered free-bend
//! arrows, hover/click direct manipulation, mouse-wheel sizing, Shift constraints & Undo/Redo.

use crate::annotate_geom::point_seg_dist;
pub use crate::annotate_geom::{
    active_box_handles, bezier_ctrl_from_midpoint, constrain_shift_line,
    constrain_shift_point_rect, eval_quad_bezier,
};
use crate::screen::ScreenRect;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ToolKind {
    Select,
    Rect,
    Ellipse,
    Arrow,
    Pen,
    Highlighter,
    Mosaic,
    StepNumber,
    Text,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AnnotColor(pub u8, pub u8, pub u8);

pub const COLOR_PRESETS: [AnnotColor; 6] = [
    AnnotColor(0xEF, 0x44, 0x44), // Red
    AnnotColor(0xF5, 0x9E, 0x0B), // Amber
    AnnotColor(0x10, 0xB9, 0x81), // Green
    AnnotColor(0x3B, 0x82, 0xF6), // Blue
    AnnotColor(0x18, 0x18, 0x1B), // Ink
    AnnotColor(0xFF, 0xFF, 0xFF), // White
];

#[derive(Debug, Clone)]
pub enum Annotation {
    Rect { rect: ScreenRect, color: AnnotColor, thickness: i32, filled: bool },
    Ellipse { rect: ScreenRect, color: AnnotColor, thickness: i32, filled: bool },
    /// Unified modern tapered arrow: `(cx, cy)` is the **on-curve midpoint** (`B(0.5)`), so the
    /// amber bend handle stays glued directly onto the shaft under the cursor!
    Arrow { x0: i32, y0: i32, cx: i32, cy: i32, x1: i32, y1: i32, color: AnnotColor, thickness: i32 },
    Pen { points: Vec<(i32, i32)>, color: AnnotColor, thickness: i32, highlighter: bool },
    Mosaic { rect: ScreenRect, block: i32, blur: bool },
    StepNumber { cx: i32, cy: i32, number: u32, radius: i32, color: AnnotColor },
    Text { x: i32, y: i32, text: String, size: i32, color: AnnotColor, bold: bool },
}

pub fn text_line_height(size: i32) -> i32 {
    let s = size.clamp(12, 64);
    ((s as f32 * 1.32).round() as i32).max(s + 4)
}

pub fn text_bounds_estimate(x: i32, y: i32, text: &str, size: i32, bold: bool) -> ScreenRect {
    let (s, lh, scale) = (size.clamp(12, 64), text_line_height(size), if bold { 1.07 } else { 1.0 });
    let (mut max_w, mut lines) = (48i32, 0i32);
    for line in text.split('\n') {
        lines += 1;
        let lw: f32 = line.trim_end_matches('\r').chars().map(|c| {
            s as f32 * if c == ' ' { 0.34 } else if c.is_ascii() { 0.58 } else { 1.02 }
        }).sum();
        max_w = max_w.max((lw * scale).ceil() as i32);
    }
    ScreenRect { x: x - 8, y: y - 6, w: max_w + 18, h: lines.max(1) * lh + 12 }
}

impl Annotation {
    pub fn arrow(x0: i32, y0: i32, x1: i32, y1: i32, color: AnnotColor, thickness: i32) -> Self {
        Self::Arrow { x0, y0, cx: (x0 + x1) / 2, cy: (y0 + y1) / 2, x1, y1, color, thickness }
    }

    pub fn is_arrow_curved(&self) -> bool {
        if let Self::Arrow { x0, y0, cx, cy, x1, y1, .. } = *self {
            let (mx, my) = ((x0 + x1) as f32 * 0.5, (y0 + y1) as f32 * 0.5);
            ((cx as f32 - mx).powi(2) + (cy as f32 - my).powi(2)).sqrt() > 3.5
        } else { false }
    }

    pub fn straighten_arrow(&mut self) {
        if let Self::Arrow { x0, y0, cx, cy, x1, y1, .. } = self {
            *cx = (*x0 + *x1) / 2;
            *cy = (*y0 + *y1) / 2;
        }
    }

    /// Returns all 8/3 canonical control handles (used by unit tests).
    #[cfg(test)]
    pub fn control_points(&self) -> Vec<(i32, i32)> {
        match self {
            Self::Rect { rect, .. } | Self::Ellipse { rect, .. } | Self::Mosaic { rect, .. } => {
                let (mx, my) = (rect.x + rect.w / 2, rect.y + rect.h / 2);
                vec![
                    (rect.x, rect.y), (mx, rect.y), (rect.right(), rect.y),
                    (rect.x, my),                   (rect.right(), my),
                    (rect.x, rect.bottom()), (mx, rect.bottom()), (rect.right(), rect.bottom()),
                ]
            }
            Self::Arrow { x0, y0, cx, cy, x1, y1, .. } => vec![(*x0, *y0), (*cx, *cy), (*x1, *y1)],
            Self::StepNumber { .. } | Self::Text { .. } | Self::Pen { .. } => Vec::new(),
        }
    }

    pub fn active_control_points(&self) -> Vec<(usize, i32, i32)> {
        match self {
            Self::Rect { rect, .. } | Self::Ellipse { rect, .. } | Self::Mosaic { rect, .. } => active_box_handles(*rect),
            Self::Arrow { x0, y0, cx, cy, x1, y1, .. } => {
                let chord = (((*x1 - *x0) as f32).powi(2) + ((*y1 - *y0) as f32).powi(2)).sqrt();
                if chord >= 28.0 || self.is_arrow_curved() {
                    vec![(0, *x0, *y0), (1, *cx, *cy), (2, *x1, *y1)]
                } else { vec![(0, *x0, *y0), (2, *x1, *y1)] }
            }
            _ => Vec::new(),
        }
    }

    pub fn hit_test_control(&self, px: i32, py: i32) -> Option<usize> {
        let base_r = match self {
            Self::Rect { rect, .. } | Self::Ellipse { rect, .. } | Self::Mosaic { rect, .. } => (rect.w.min(rect.h) / 4).clamp(4, 6),
            Self::Arrow { .. } => crate::annotate_interact::ARROW_END_HIT_RADIUS,
            _ => return None,
        };
        let is_arrow = matches!(self, Self::Arrow { .. });
        self.active_control_points().into_iter()
            .filter_map(|(i, hx, hy)| {
                let r = if is_arrow && i == 1 { crate::annotate_interact::ARROW_BEND_HIT_RADIUS } else { base_r };
                let d2 = (px - hx).pow(2) + (py - hy).pow(2);
                (d2 <= r * r).then_some((d2, i))
            })
            .min_by_key(|&(d2, _)| d2).map(|(_, i)| i)
    }

    pub fn hit_test(&self, px: i32, py: i32) -> bool {
        if self.hit_test_control(px, py).is_some() { return true; }
        match self {
            Self::Rect { rect, thickness, filled, .. } => {
                let tol = (*thickness / 2 + 4).clamp(5, 9);
                let outer = ScreenRect { x: rect.x - tol, y: rect.y - tol, w: rect.w + tol * 2, h: rect.h + tol * 2 };
                if *filled { rect.contains(px, py) }
                else if rect.w <= 28 && rect.h <= 28 { outer.contains(px, py) }
                else {
                    let inner = ScreenRect { x: rect.x + tol, y: rect.y + tol, w: (rect.w - tol * 2).max(0), h: (rect.h - tol * 2).max(0) };
                    outer.contains(px, py) && !inner.contains(px, py)
                }
            }
            Self::Ellipse { rect, thickness, filled, .. } => {
                if rect.w < 4 || rect.h < 4 { return false; }
                let (rx, ry) = (rect.w as f32 * 0.5, rect.h as f32 * 0.5);
                let (dx, dy) = (px as f32 - (rect.x as f32 + rx), py as f32 - (rect.y as f32 + ry));
                let (ux, uy) = (dx / rx, dy / ry);
                let k1 = (ux * ux + uy * uy).sqrt();
                if *filled {
                    k1 <= 1.04
                } else {
                    let k2 = ((ux / rx).powi(2) + (uy / ry).powi(2)).sqrt();
                    let sd = if k2 > 1e-6 { k1 * (k1 - 1.0) / k2 } else { -rx.min(ry) };
                    sd.abs() <= (*thickness as f32 * 0.5 + 8.0)
                }
            }
            Self::Arrow { x0, y0, cx, cy, x1, y1, thickness, .. } => {
                let tol = (*thickness as f32 * 0.6 + 6.0).max(8.0);
                let p0 = (*x0 as f32, *y0 as f32);
                let p1 = (*x1 as f32, *y1 as f32);
                let pc = bezier_ctrl_from_midpoint(p0, (*cx as f32, *cy as f32), p1);
                let mut prev = p0;
                for i in 1..=20 {
                    let t = i as f32 / 20.0;
                    let pt = eval_quad_bezier(p0, pc, p1, t);
                    if point_seg_dist(px as f32, py as f32, prev.0, prev.1, pt.0, pt.1) <= tol {
                        return true;
                    }
                    prev = pt;
                }
                false
            }
            Self::Pen { points, thickness, .. } => {
                let tol = *thickness as f32 * 0.5 + 8.0;
                points.windows(2).any(|w| {
                    point_seg_dist(px as f32, py as f32, w[0].0 as f32, w[0].1 as f32, w[1].0 as f32, w[1].1 as f32) <= tol
                })
            }
            Self::Mosaic { rect, .. } => rect.contains(px, py),
            Self::StepNumber { cx, cy, radius, .. } => {
                (((px - *cx) as f32).powi(2) + ((py - *cy) as f32).powi(2)).sqrt() <= (*radius as f32 + 6.0)
            }
            Self::Text { x, y, text, size, bold, .. } => {
                text_bounds_estimate(*x, *y, text, *size, *bold).contains(px, py)
            }
        }
    }

    pub fn translate(&mut self, dx: i32, dy: i32) {
        match self {
            Self::Rect { rect, .. } | Self::Ellipse { rect, .. } | Self::Mosaic { rect, .. } => {
                rect.x += dx; rect.y += dy;
            }
            Self::Arrow { x0, y0, cx, cy, x1, y1, .. } => {
                *x0 += dx; *y0 += dy; *cx += dx; *cy += dy; *x1 += dx; *y1 += dy;
            }
            Self::Pen { points, .. } => { for p in points { p.0 += dx; p.1 += dy; } }
            Self::StepNumber { cx, cy, .. } => { *cx += dx; *cy += dy; }
            Self::Text { x, y, .. } => { *x += dx; *y += dy; }
        }
    }

    pub fn move_control(&mut self, idx: usize, nx: i32, ny: i32) {
        match self {
            Self::Rect { rect, .. } | Self::Ellipse { rect, .. } | Self::Mosaic { rect, .. } => {
                let (mut l, mut t, mut r, mut b) = (rect.x, rect.y, rect.right(), rect.bottom());
                match idx {
                    0 => { l = nx; t = ny; } 1 => t = ny, 2 => { r = nx; t = ny; }
                    3 => l = nx, 4 => r = nx, 5 => { l = nx; b = ny; }
                    6 => b = ny, 7 => { r = nx; b = ny; } _ => {}
                }
                *rect = ScreenRect::from_points(l, t, r, b);
            }
            Self::Arrow { x0, y0, cx, cy, x1, y1, .. } => {
                let (off_x, off_y) = (*cx - (*x0 + *x1) / 2, *cy - (*y0 + *y1) / 2);
                match idx {
                    0 => { *x0 = nx; *y0 = ny; *cx = (*x0 + *x1) / 2 + off_x; *cy = (*y0 + *y1) / 2 + off_y; }
                    1 => {
                        let (sx, sy) = crate::annotate_interact::snap_arrow_midpoint_to_straight(*x0, *y0, *x1, *y1, nx, ny);
                        *cx = sx;
                        *cy = sy;
                    }
                    2 => { *x1 = nx; *y1 = ny; *cx = (*x0 + *x1) / 2 + off_x; *cy = (*y0 + *y1) / 2 + off_y; }
                    _ => {}
                }
            }
            Self::StepNumber { cx, cy, .. } => { *cx = nx; *cy = ny; }
            Self::Text { x, y, .. } => { *x = nx; *y = ny; }
            Self::Pen { .. } => {}
        }
    }

    pub fn adjust_size(&mut self, delta: i32) -> i32 {
        match self {
            Self::Rect { thickness, .. } | Self::Ellipse { thickness, .. } | Self::Arrow { thickness, .. } => {
                *thickness = (*thickness + delta).clamp(1, 20);
                *thickness
            }
            Self::Pen { thickness, highlighter, .. } => {
                let max_t = if *highlighter { 36 } else { 24 };
                *thickness = (*thickness + delta * if *highlighter { 2 } else { 1 }).clamp(2, max_t);
                *thickness
            }
            Self::Mosaic { block, .. } => { *block = (*block + delta * 2).clamp(6, 36); *block }
            Self::StepNumber { radius, .. } => { *radius = (*radius + delta).clamp(10, 26); *radius }
            Self::Text { size, .. } => { *size = (*size + delta * 2).clamp(12, 64); *size }
        }
    }

    pub fn set_color(&mut self, c: AnnotColor) {
        match self {
            Self::Rect { color, .. }
            | Self::Ellipse { color, .. }
            | Self::Arrow { color, .. }
            | Self::Pen { color, .. }
            | Self::StepNumber { color, .. }
            | Self::Text { color, .. } => *color = c,
            Self::Mosaic { .. } => {}
        }
    }
}

#[derive(Debug, Default)]
pub struct AnnotationStack {
    items: Vec<Annotation>,
    undo_history: Vec<Vec<Annotation>>,
    redo_history: Vec<Vec<Annotation>>,
    pub selected: Option<usize>,
    next_step: u32,
}

impl AnnotationStack {
    fn sync_step_counter(&mut self) {
        self.next_step = self
            .items
            .iter()
            .filter_map(|a| match a { Annotation::StepNumber { number, .. } => Some(*number), _ => None })
            .max()
            .unwrap_or(0);
    }

    pub fn save_undo_snapshot(&mut self) {
        self.redo_history.clear();
        if self.undo_history.len() >= 80 { self.undo_history.remove(0); }
        self.undo_history.push(self.items.clone());
    }

    pub fn push(&mut self, item: Annotation) {
        self.save_undo_snapshot();
        if self.items.len() < 256 {
            self.items.push(item);
            self.selected = Some(self.items.len() - 1);
            self.sync_step_counter();
        }
    }

    pub fn delete_selected(&mut self) -> bool {
        if let Some(idx) = self.selected.filter(|&i| i < self.items.len()) {
            self.save_undo_snapshot();
            self.items.remove(idx);
            self.selected = None;
            self.sync_step_counter();
            return true;
        }
        false
    }

    pub fn hit_test_top(&self, px: i32, py: i32) -> Option<usize> {
        (0..self.items.len()).rev().find(|&i| self.items[i].hit_test(px, py))
    }

    pub fn hit_test_any_control(&self, px: i32, py: i32) -> Option<(usize, usize)> {
        if let Some(sel) = self.selected.filter(|&i| i < self.items.len())
            && let Some(h) = self.items[sel].hit_test_control(px, py)
        {
            return Some((sel, h));
        }
        (0..self.items.len()).rev().find_map(|i| {
            matches!(self.items[i], Annotation::Arrow { .. })
                .then(|| self.items[i].hit_test_control(px, py).map(|h| (i, h)))
                .flatten()
        })
    }

    pub fn next_step_number(&self) -> u32 { self.next_step + 1 }

    pub fn undo(&mut self) -> bool {
        if let Some(prev) = self.undo_history.pop() {
            self.redo_history.push(std::mem::replace(&mut self.items, prev));
            self.selected = None;
            self.sync_step_counter();
            true
        } else { false }
    }

    pub fn redo(&mut self) -> bool {
        if let Some(next) = self.redo_history.pop() {
            self.undo_history.push(std::mem::replace(&mut self.items, next));
            self.selected = None;
            self.sync_step_counter();
            true
        } else { false }
    }

    pub fn take_at(&mut self, idx: usize) -> Option<Annotation> {
        if idx >= self.items.len() { return None; }
        self.save_undo_snapshot();
        self.selected = None;
        let item = self.items.remove(idx);
        self.sync_step_counter();
        Some(item)
    }

    pub fn items(&self) -> &[Annotation] { &self.items }
    pub fn items_mut(&mut self) -> &mut [Annotation] { &mut self.items }
}
