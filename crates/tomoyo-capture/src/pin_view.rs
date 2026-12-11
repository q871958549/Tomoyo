//! Pin-window viewport geometry: uniform fit, scroll clamping and source-rect cropping.
//!
//! A pinned long screenshot is never stretched into the window ceiling again: the window
//! shows a crop of the source at one uniform scale and hides the rest behind scrolling.

/// Hard window ceiling (same value the old `StretchDIBits` path used, now a viewport bound).
pub const PIN_MAX_WINDOW_EDGE: i32 = 4_096;
const MIN_WINDOW_EDGE: i32 = 48;
/// Fraction of the work area a fresh pin may occupy.
const FIT_RATIO: f32 = 0.82;
/// Below this whole-image scale the pin switches to "readable width + scroll".
const MIN_FIT_SCALE: f32 = 0.35;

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
}
