//! Pure geometric handle, Bezier curve, and Shift-constraint helpers for vector annotations.

use crate::screen::ScreenRect;

pub fn active_box_handles(r: ScreenRect) -> Vec<(usize, i32, i32)> {
    let (mx, my, rb, bb) = (r.x + r.w / 2, r.y + r.h / 2, r.right(), r.bottom());
    if r.w < 20 && r.h < 20 {
        return vec![(0, r.x, r.y), (7, rb, bb)];
    }
    let mut v = vec![(0, r.x, r.y), (2, rb, r.y), (5, r.x, bb), (7, rb, bb)];
    if r.w >= 48 {
        v.push((1, mx, r.y));
        v.push((6, mx, bb));
    }
    if r.h >= 48 {
        v.push((3, r.x, my));
        v.push((4, rb, my));
    }
    v
}

/// Converts an on-curve midpoint `M = B(0.5)` into the quadratic Bezier control point `Pc`.
#[inline]
pub fn bezier_ctrl_from_midpoint(p0: (f32, f32), mid: (f32, f32), p1: (f32, f32)) -> (f32, f32) {
    (2.0 * mid.0 - 0.5 * (p0.0 + p1.0), 2.0 * mid.1 - 0.5 * (p0.1 + p1.1))
}

pub fn eval_quad_bezier(p0: (f32, f32), pc: (f32, f32), p1: (f32, f32), t: f32) -> (f32, f32) {
    let u = 1.0 - t;
    (
        u * u * p0.0 + 2.0 * u * t * pc.0 + t * t * p1.0,
        u * u * p0.1 + 2.0 * u * t * pc.1 + t * t * p1.1,
    )
}

pub fn constrain_shift_point_rect(sx: i32, sy: i32, x: i32, y: i32) -> (i32, i32) {
    let (dx, dy) = (x - sx, y - sy);
    let side = dx.abs().max(dy.abs());
    (
        sx + if dx >= 0 { side } else { -side },
        sy + if dy >= 0 { side } else { -side },
    )
}

pub fn constrain_shift_line(sx: i32, sy: i32, x: i32, y: i32) -> (i32, i32) {
    let (dx, dy) = ((x - sx) as f32, (y - sy) as f32);
    let len = (dx * dx + dy * dy).sqrt();
    if len < 1.0 {
        return (x, y);
    }
    let snapped = (dy.atan2(dx) / std::f32::consts::FRAC_PI_4).round() * std::f32::consts::FRAC_PI_4;
    (
        sx + (snapped.cos() * len).round() as i32,
        sy + (snapped.sin() * len).round() as i32,
    )
}

pub(crate) fn point_seg_dist(px: f32, py: f32, x0: f32, y0: f32, x1: f32, y1: f32) -> f32 {
    let (dx, dy) = (x1 - x0, y1 - y0);
    let len_sq = dx * dx + dy * dy;
    let t = if len_sq > 0.001 {
        (((px - x0) * dx + (py - y0) * dy) / len_sq).clamp(0.0, 1.0)
    } else {
        0.0
    };
    ((px - (x0 + t * dx)).powi(2) + (py - (y0 + t * dy)).powi(2)).sqrt()
}

#[cfg(test)]
mod tests {
    use crate::annotate::{Annotation, AnnotationStack, COLOR_PRESETS};
    use crate::annotate_render::render_annotations;
    use crate::screen::ScreenRect;

    #[test]
    fn editable_annotations_support_8handle_resize_and_free_bend_tapered_arrow() {
        let mut buf = vec![0x80u8; 160 * 120 * 4];
        let mut stack = AnnotationStack::default();
        stack.push(Annotation::Rect {
            rect: ScreenRect { x: 10, y: 10, w: 40, h: 30 },
            color: COLOR_PRESETS[0], thickness: 3, filled: false,
        });
        assert_eq!(stack.items()[0].control_points().len(), 8);
        stack.items_mut()[0].move_control(4, 70, 25);
        assert!(matches!(stack.items()[0], Annotation::Rect { rect, .. } if rect.w == 60));

        stack.push(Annotation::arrow(15, 70, 115, 70, COLOR_PRESETS[2], 4));
        assert!(!stack.items()[1].is_arrow_curved());
        stack.items_mut()[1].move_control(1, 65, 35);
        assert!(stack.items()[1].is_arrow_curved());
        render_annotations(&mut buf, 160, 120, 0, 0, stack.items());
        stack.items_mut()[1].straighten_arrow();
        assert!(!stack.items()[1].is_arrow_curved());
    }

    #[test]
    fn arrow_drag_sweep_never_panics_and_wide_ellipse_has_uniform_unclipped_stroke() {
        let mut buf = vec![0xFFu8; 640 * 360 * 4];
        for t in [1, 2, 4, 8, 14, 20] {
            for len in [0, 1, 2, 3, 4, 5, 6, 8, 12, 18, 30, 80, 240] {
                let mut a = Annotation::arrow(40, 40, 40 + len, 40 + len / 4, COLOR_PRESETS[0], t);
                render_annotations(&mut buf, 640, 360, 0, 0, &[a.clone()]);
                a.move_control(1, 40 + len / 2, 10);
                render_annotations(&mut buf, 640, 360, 0, 0, &[a]);
            }
        }

        let mut ebuf = vec![0xFFu8; 600 * 200 * 4];
        let ell = Annotation::Ellipse {
            rect: ScreenRect { x: 70, y: 72, w: 460, h: 56 },
            color: COLOR_PRESETS[0],
            thickness: 4,
            filled: false,
        };
        render_annotations(&mut ebuf, 600, 200, 0, 0, &[ell]);
        let is_red = |x: i32, y: i32| {
            let o = ((y as usize) * 600 + (x as usize)) * 4;
            ebuf[o + 2] > 200 && ebuf[o] < 180
        };
        let top_span = (60..90).filter(|&y| is_red(300, y)).count();
        let left_span = (55..95).filter(|&x| is_red(x, 100)).count();
        let right_span = (510..550).filter(|&x| is_red(x, 100)).count();
        assert!((3..=6).contains(&top_span), "unexpected top stroke width: {top_span}");
        assert!((3..=7).contains(&left_span), "left pole bloated or clipped: {left_span}");
        assert!((3..=7).contains(&right_span), "right pole bloated or clipped: {right_span}");
    }
}
