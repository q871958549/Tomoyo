//! Pin-window viewport geometry: uniform fit, scroll clamping and source-rect cropping.
//!
//! A pinned long screenshot is never stretched into the window ceiling again: the window
//! shows a crop of the source at one uniform scale and hides the rest behind scrolling.

#![cfg_attr(not(any(windows, target_os = "linux")), allow(dead_code))]

use crate::screen::ScreenRect;

/// Hard window ceiling (same value the old `StretchDIBits` path used, now a viewport bound).
pub const PIN_MAX_WINDOW_EDGE: i32 = 4_096;
pub(crate) const MIN_WINDOW_EDGE: i32 = 48;
/// Fraction of the work area a fresh pin may occupy.
pub(crate) const FIT_RATIO: f32 = 0.82;
/// Below this whole-image scale the pin switches to "readable width + scroll".
const MIN_FIT_SCALE: f32 = 0.35;
pub(crate) const ZOOM_STOPS: &[f32] = &[
    0.1, 0.25, 0.33, 0.5, 0.67, 0.75, 1.0, 1.25, 1.5, 2.0, 3.0, 4.0, 6.0, 8.0,
];

/// Uniform scale and window size for a freshly pinned image.
pub fn fit_pin(img_w: u32, img_h: u32, work_w: i32, work_h: i32) -> (f32, i32, i32) {
    let iw = img_w.max(1) as f32;
    let ih = img_h.max(1) as f32;
    let ww = work_w.max(320) as f32;
    let wh = work_h.max(240) as f32;
    let fit_w = (ww * FIT_RATIO / iw).min(1.0);
    let fit_h = (wh * FIT_RATIO / ih).min(1.0);
    let mut scale = fit_w.min(fit_h);
    if scale < MIN_FIT_SCALE && fit_w > scale {
        scale = fit_w;
    }
    let mut win_h = ((ih * scale).round() as i32).clamp(MIN_WINDOW_EDGE, PIN_MAX_WINDOW_EDGE);
    if win_h > (wh * FIT_RATIO) as i32 {
        win_h = ((wh * FIT_RATIO) as i32).max(MIN_WINDOW_EDGE);
    }
    let win_w = ((iw * scale).round() as i32).clamp(MIN_WINDOW_EDGE, PIN_MAX_WINDOW_EDGE);
    (scale, win_w, win_h)
}

/// Window size for a zoom level, bounded by the work area so a pin never balloons off-screen.
///
/// Capping at the work area (instead of a flat 4096) is what keeps zooming smooth: once the
/// frame reaches the screen it stops resizing and further notches only change the crop.
pub fn zoom_window(img_w: u32, img_h: u32, scale: f32, max_w: i32, max_h: i32) -> (i32, i32) {
    let cap_w = max_w.clamp(MIN_WINDOW_EDGE, PIN_MAX_WINDOW_EDGE);
    let cap_h = max_h.clamp(MIN_WINDOW_EDGE, PIN_MAX_WINDOW_EDGE);
    let w = ((img_w.max(1) as f32) * scale).round() as i32;
    let h = ((img_h.max(1) as f32) * scale).round() as i32;
    (w.clamp(MIN_WINDOW_EDGE, cap_w), h.clamp(MIN_WINDOW_EDGE, cap_h))
}

/// Applies one wheel gesture to a zoom level; a full notch (120) maps to x1.1 or /1.1.
///
/// Precision wheels send sub-notch deltas, so the factor stays proportional instead of
/// snapping a full 10% on every event (which is what made zooming feel like shaking).
pub fn zoom_step(scale: f32, delta: i16) -> f32 {
    let notches = (delta as f32 / 120.0).clamp(-2.0, 2.0);
    let next = (scale * 1.1f32.powf(notches)).clamp(0.05, 8.0);
    // Crossing 100% snaps to exactly 1:1 so the pixel-crisp state is always one notch away.
    if (scale < 1.0) != (next < 1.0) && (next - 1.0).abs() <= 0.06 {
        return 1.0;
    }
    next
}

/// Largest useful scroll offset in source pixels.
pub fn max_view(img_w: u32, img_h: u32, scale: f32, win_w: i32, win_h: i32) -> (i32, i32) {
    let inv = if scale > 0.0001 { 1.0 / scale } else { 1.0 };
    let vis_w = (win_w as f32 * inv).ceil() as i32;
    let vis_h = (win_h as f32 * inv).ceil() as i32;
    // A single leftover pixel is rounding noise, not a scroll range.
    (
        (img_w as i32 - vis_w - 1).max(0),
        (img_h as i32 - vis_h - 1).max(0),
    )
}

/// Clamps a scroll offset so the crop stays inside the source.
#[cfg(test)]
pub fn clamp_view(
    img_w: u32,
    img_h: u32,
    scale: f32,
    win_w: i32,
    win_h: i32,
    view_x: i32,
    view_y: i32,
) -> (i32, i32) {
    let (mx, my) = max_view(img_w, img_h, scale, win_w, win_h);
    (view_x.clamp(0, mx), view_y.clamp(0, my))
}

/// Source rectangle (`x, y, w, h`) currently visible through the window.
#[cfg(test)]
pub fn visible_source(
    img_w: u32,
    img_h: u32,
    scale: f32,
    view_x: i32,
    view_y: i32,
    win_w: i32,
    win_h: i32,
) -> (i32, i32, i32, i32) {
    let inv = if scale > 0.0001 { 1.0 / scale } else { 1.0 };
    let (vx, vy) = clamp_view(img_w, img_h, scale, win_w, win_h, view_x, view_y);
    let sw = ((win_w as f32 * inv).ceil() as i32).clamp(1, img_w as i32);
    let sh = ((win_h as f32 * inv).ceil() as i32).clamp(1, img_h as i32);
    (vx.min((img_w as i32 - sw).max(0)), vy.min((img_h as i32 - sh).max(0)), sw, sh)
}

/// Keeps the source pixel under the cursor fixed while the crop is re-scaled.
///
/// `cursor_offset` is the cursor position inside the *new* frame; combining it with the
/// old view/scale yields a deterministic view, so zooming a capped (screen-filling) pin
/// magnifies around the cursor instead of sliding the image.
#[cfg(test)]
pub fn anchored_view(
    img: (u32, u32),
    view: (i32, i32),
    scales: (f32, f32),
    cursor_offset: (i32, i32),
    win: (i32, i32),
) -> (i32, i32) {
    let (px, py) = (cursor_offset.0 as f32, cursor_offset.1 as f32);
    let old = scales.0.max(0.0001);
    let new = scales.1.max(0.0001);
    let sx = view.0 as f32 + px / old;
    let sy = view.1 as f32 + py / old;
    let vx = (sx - px / new).round() as i32;
    let vy = (sy - py / new).round() as i32;
    clamp_view(img.0, img.1, scales.1, win.0, win.1, vx, vy)
}

/// True when the crop is smaller than the source on that axis.
pub fn can_scroll(img_w: u32, img_h: u32, scale: f32, win_w: i32, win_h: i32) -> (bool, bool) {
    let (mx, my) = max_view(img_w, img_h, scale, win_w, win_h);
    (mx > 0, my > 0)
}

/// Steps smoothly through preset zoom stops for keyboard `+`/`-` gestures.
pub(crate) fn zoom_keyboard_step(scale: f32, zoom_in: bool) -> f32 {
    if zoom_in {
        for &s in ZOOM_STOPS {
            if s > scale + 0.01 {
                return s;
            }
        }
        8.0
    } else {
        for &s in ZOOM_STOPS.iter().rev() {
            if s < scale - 0.01 {
                return s;
            }
        }
        0.1
    }
}

/// Saved full viewport snapshot while collapsed into a mini thumbnail.
#[derive(Clone, Copy, Debug)]
pub(crate) struct MiniThumbState {
    pub scale: f32,
    pub view_x: i32,
    pub view_y: i32,
}

/// Aspect-preserving thumbnail dimensions (longest edge 128px, shortest >= 64px clamped to image).
pub(crate) fn mini_thumb_size(img_w: u32, img_h: u32) -> (i32, i32) {
    let iw = img_w.max(1) as f32;
    let ih = img_h.max(1) as f32;
    let longest = iw.max(ih);
    let mut s = (128.0 / longest).min(1.0);
    let shortest = iw.min(ih);
    if shortest * s < 64.0 && shortest >= 64.0 {
        s = (64.0 / shortest).min(1.0);
    }
    let w = (iw * s).round().clamp(48.0, 220.0) as i32;
    let h = (ih * s).round().clamp(48.0, 220.0) as i32;
    (w, h)
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub(crate) enum ResizeEdge {
    #[default]
    None,
    Left,
    Right,
    Top,
    Bottom,
    TopLeft,
    TopRight,
    BottomLeft,
    BottomRight,
}

pub(crate) fn hit_resize_edge(px: i32, py: i32, w: i32, h: i32, grip: i32) -> ResizeEdge {
    if px < 0 || py < 0 || px >= w || py >= h || w < grip * 4 || h < grip * 4 {
        return ResizeEdge::None;
    }
    let l = px < grip;
    let r = px >= w - grip;
    let t = py < grip;
    let b = py >= h - grip;
    match (l, r, t, b) {
        (true, _, true, _) => ResizeEdge::TopLeft,
        (_, true, true, _) => ResizeEdge::TopRight,
        (true, _, _, true) => ResizeEdge::BottomLeft,
        (_, true, _, true) => ResizeEdge::BottomRight,
        (true, _, _, _) => ResizeEdge::Left,
        (_, true, _, _) => ResizeEdge::Right,
        (_, _, true, _) => ResizeEdge::Top,
        (_, _, _, true) => ResizeEdge::Bottom,
        _ => ResizeEdge::None,
    }
}

/// Computes an aspect-locked, anchor-preserving window resize constrained to `[MIN, work * FIT_RATIO]`.
pub(crate) fn compute_edge_resize(
    edge: ResizeEdge,
    start: ScreenRect,
    dx: i32,
    dy: i32,
    img_w: u32,
    img_h: u32,
    work: ScreenRect,
) -> (ScreenRect, f32) {
    let max_w = ((work.w as f32 * FIT_RATIO).round() as i32).clamp(MIN_WINDOW_EDGE, PIN_MAX_WINDOW_EDGE);
    let max_h = ((work.h as f32 * FIT_RATIO).round() as i32).clamp(MIN_WINDOW_EDGE, PIN_MAX_WINDOW_EDGE);
    let iw = img_w.max(1) as f32;
    let ih = img_h.max(1) as f32;
    let want_w = match edge {
        ResizeEdge::Right | ResizeEdge::TopRight | ResizeEdge::BottomRight => start.w + dx,
        ResizeEdge::Left | ResizeEdge::TopLeft | ResizeEdge::BottomLeft => start.w - dx,
        _ => start.w,
    };
    let want_h = match edge {
        ResizeEdge::Bottom | ResizeEdge::BottomLeft | ResizeEdge::BottomRight => start.h + dy,
        ResizeEdge::Top | ResizeEdge::TopLeft | ResizeEdge::TopRight => start.h - dy,
        _ => start.h,
    };
    let raw_scale = match edge {
        ResizeEdge::Left | ResizeEdge::Right => want_w as f32 / iw,
        ResizeEdge::Top | ResizeEdge::Bottom => want_h as f32 / ih,
        _ => {
            // Project onto the image aspect vector to avoid 45-degree diagonal flip jumps.
            let denom = iw * iw + ih * ih;
            ((want_w as f32 * iw + want_h as f32 * ih) / denom).max(0.01)
        }
    };
    let max_fit_scale = (max_w as f32 / iw).min(max_h as f32 / ih);
    let capped_max = max_fit_scale.max(start.w as f32 / iw).clamp(0.05, 8.0);
    let scale = raw_scale.clamp(0.05, capped_max);
    let (nw, nh) = zoom_window(img_w, img_h, scale, max_w, max_h);
    let eff_scale = if nw >= max_w && nh >= max_h { max_fit_scale.max(scale) } else { scale };
    let nx = match edge {
        ResizeEdge::Left | ResizeEdge::TopLeft | ResizeEdge::BottomLeft => start.right() - nw,
        _ => start.x,
    };
    let ny = match edge {
        ResizeEdge::Top | ResizeEdge::TopLeft | ResizeEdge::TopRight => start.bottom() - nh,
        _ => start.y,
    };
    (ScreenRect { x: nx, y: ny, w: nw, h: nh }, eff_scale)
}

#[inline]
pub(crate) fn clamp_view_f32(img_w: u32, img_h: u32, scale: f32, win_w: i32, win_h: i32, vx: f32, vy: f32) -> (f32, f32) {
    let inv = 1.0 / scale.max(0.0001);
    let mx = (img_w as f32 - win_w as f32 * inv).max(0.0);
    let my = (img_h as f32 - win_h as f32 * inv).max(0.0);
    (vx.clamp(0.0, mx), vy.clamp(0.0, my))
}

#[inline]
pub(crate) fn anchored_view_f32(
    img: (u32, u32), view: (f32, f32), scales: (f32, f32),
    old_offset: (f32, f32), new_offset: (f32, f32), win: (i32, i32),
) -> (f32, f32) {
    let old = scales.0.max(0.0001);
    let new = scales.1.max(0.0001);
    let sx = view.0 + old_offset.0 / old;
    let sy = view.1 + old_offset.1 / old;
    clamp_view_f32(img.0, img.1, new, win.0, win.1, sx - new_offset.0 / new, sy - new_offset.1 / new)
}

#[inline]
pub(crate) fn screen_to_image_f32(px: i32, py: i32, scale: f32, vx: f32, vy: f32) -> (i32, i32) {
    let inv = 1.0 / scale.max(0.0001);
    ((vx + px as f32 * inv).floor() as i32, (vy + py as f32 * inv).floor() as i32)
}

#[inline]
pub(crate) fn image_to_screen_f32(ix: f32, iy: f32, scale: f32, vx: f32, vy: f32) -> (i32, i32) {
    (((ix - vx) * scale).round() as i32, ((iy - vy) * scale).round() as i32)
}

#[cfg(test)]
#[inline]
pub(crate) fn screen_to_image(px: i32, py: i32, scale: f32, vx: i32, vy: i32) -> (i32, i32) {
    let inv = 1.0 / scale.max(0.0001);
    (vx + (px as f32 * inv).floor() as i32, vy + (py as f32 * inv).floor() as i32)
}

#[cfg(test)]
#[inline]
pub(crate) fn image_to_screen(ix: i32, iy: i32, scale: f32, vx: i32, vy: i32) -> (i32, i32) {
    (((ix - vx) as f32 * scale).round() as i32, ((iy - vy) as f32 * scale).round() as i32)
}

/// Only initial long-screenshot pins treat plain wheel as scroll so zoomed normal pins can zoom back out.
pub(crate) fn should_wheel_scroll(ctrl: bool, is_long_initial: bool, can_x: bool, can_y: bool) -> bool {
    !ctrl && is_long_initial && (can_x || can_y)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn long_screenshot_fits_width_and_scrolls_instead_of_squashing() {
        let (scale, w, h) = fit_pin(1920, 12_000, 1920, 1_040);
        assert!((scale - 0.82).abs() < 0.01, "long pins keep a readable width");
        assert!((1500..=1600).contains(&w));
        assert!(h <= 900, "window must stay inside the work area, got {h}");
        let (can_x, can_y) = can_scroll(1920, 12_000, scale, w, h);
        assert!(!can_x && can_y);
        let (_, _, sw, sh) = visible_source(1920, 12_000, scale, 0, 0, w, h);
        assert!(sw <= 1920 && sh < 12_000);
    }

    #[test]
    fn short_screenshot_fits_whole_without_scroll() {
        let (scale, w, h) = fit_pin(1920, 1080, 1920, 1_040);
        assert!((scale - 0.79).abs() < 0.02);
        assert!(h <= 900);
        let (can_x, can_y) = can_scroll(1920, 1080, scale, w, h);
        assert!(!can_x && !can_y);
    }

    #[test]
    fn crop_and_scroll_never_leave_the_source() {
        let (scale, w, h) = fit_pin(1920, 12_000, 1920, 1_040);
        let (mx, my) = max_view(1920, 12_000, scale, w, h);
        assert_eq!(mx, 0);
        assert!(my > 0);
        let (vx, vy) = clamp_view(1920, 12_000, scale, w, h, 999_999, 999_999);
        assert_eq!(vx, 0);
        assert_eq!(vy, my);
        let (sx, sy, sw, sh) = visible_source(1920, 12_000, scale, vx, vy, w, h);
        assert_eq!(sx, 0);
        assert!(sy + sh <= 12_000);
        assert_eq!(sw, 1920);
    }

    const CAP_W: i32 = 1_574; // 82% of a 1920px work area
    const CAP_H: i32 = 852; // 82% of a 1040px work area

    #[test]
    fn zoom_caps_the_frame_at_the_work_area_instead_of_ballooning() {
        let (w, h) = zoom_window(1920, 12_000, 1.0, CAP_W, CAP_H);
        assert_eq!((w, h), (CAP_W, CAP_H));
        let (_, _, sw, sh) = visible_source(1920, 12_000, 1.0, 0, 0, w, h);
        assert_eq!((sw, sh), (CAP_W, CAP_H));
        assert_eq!(zoom_window(800, 600, 3.0, CAP_W, CAP_H), (CAP_W, CAP_H));
    }

    #[test]
    fn zoom_never_jumps_the_frame_of_a_long_pin() {
        let (mut scale, mut prev_w, mut prev_h) = fit_pin(1920, 12_000, 1920, 1_040);
        for _ in 0..12 {
            scale = zoom_step(scale, 120);
            let (w, h) = zoom_window(1920, 12_000, scale, CAP_W, CAP_H);
            assert!(w <= CAP_W && h <= CAP_H);
            assert!((w - prev_w).abs() <= 1, "frame width jumped {prev_w} -> {w}");
            assert!((h - prev_h).abs() <= 1, "frame height jumped {prev_h} -> {h}");
            (prev_w, prev_h) = (w, h);
        }
    }

    #[test]
    fn zoom_keeps_the_source_point_under_the_cursor() {
        let (old_scale, new_scale) = (0.82f32, 0.95f32);
        let (vx, vy) = anchored_view((1920, 12_000), (0, 400), (old_scale, new_scale), (700, 500), (CAP_W, CAP_H));
        let before = (700.0 / old_scale, 400.0 + 500.0 / old_scale);
        let after = (vx as f32 + 700.0 / new_scale, vy as f32 + 500.0 / new_scale);
        assert!((after.0 - before.0).abs() <= 1.5, "x drifted {before:?} -> {after:?}");
        assert!((after.1 - before.1).abs() <= 1.5, "y drifted {before:?} -> {after:?}");
    }

    #[test]
    fn zoom_lands_on_pixel_exact_hundred_percent() {
        assert_eq!(zoom_step(0.96, 120), 1.0);
        assert_eq!(zoom_step(1.04, -120), 1.0);
        assert!(zoom_step(0.80, 120) < 1.0);
    }

    #[test]
    fn zoom_steps_proportionally_to_the_wheel_delta() {
        assert!((zoom_step(1.0, 120) - 1.1).abs() < 0.001);
        assert!((zoom_step(1.0, -120) - 1.0 / 1.1).abs() < 0.001);
        assert!((zoom_step(1.0, 10) - 1.008).abs() < 0.002, "precision wheels must not jump a full notch");
        assert!(zoom_step(0.06, -240) >= 0.05);
        assert!(zoom_step(7.0, 240) <= 8.0);
    }

    #[test]
    fn keyboard_stops_thumb_edge_resize_and_wheel_policy_work() {
        assert_eq!(zoom_keyboard_step(1.0, true), 1.25);
        assert_eq!(zoom_keyboard_step(1.0, false), 0.75);
        assert_eq!(zoom_keyboard_step(8.0, true), 8.0);

        let (tw, th) = mini_thumb_size(1200, 600);
        assert_eq!((tw, th), (128, 64));

        assert_eq!(hit_resize_edge(2, 2, 200, 120, 6), ResizeEdge::TopLeft);
        assert_eq!(hit_resize_edge(100, 60, 200, 120, 6), ResizeEdge::None);
        let work = ScreenRect { x: 0, y: 0, w: 1920, h: 1080 };
        let start = ScreenRect { x: 100, y: 100, w: 400, h: 200 };
        let (nr, ns) = compute_edge_resize(ResizeEdge::Left, start, -100, 0, 400, 200, work);
        assert_eq!(nr.right(), start.right());
        assert!((ns - 1.25).abs() < 0.01);

        assert!(!should_wheel_scroll(false, false, true, true));
        assert!(should_wheel_scroll(false, true, false, true));
        assert!(!should_wheel_scroll(true, true, false, true));
        assert_eq!(screen_to_image(100, 50, 2.0, 10, 20), (60, 45));
        assert_eq!(image_to_screen(60, 45, 2.0, 10, 20), (100, 50));

        let (avx, avy) = anchored_view_f32((1920, 4000), (100.0, 200.0), (1.0, 2.0), (300.0, 200.0), (250.0, 180.0), (800, 600));
        assert!(((avx + 250.0 / 2.0) - (100.0 + 300.0 / 1.0)).abs() < 0.01);
        assert!(((avy + 180.0 / 2.0) - (200.0 + 200.0 / 1.0)).abs() < 0.01);
        let (_, cs) = compute_edge_resize(ResizeEdge::BottomRight, ScreenRect { x: 0, y: 0, w: 800, h: 400 }, 2000, 2000, 800, 400, work);
        assert!(cs <= 2.0 + 0.05, "capped edge resize must not secretly zoom past screen cap: {cs}");
    }
}
