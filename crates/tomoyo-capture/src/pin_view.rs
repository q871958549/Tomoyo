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

/// Window size for an explicit zoom level (aspect preserved, never above the ceiling).
pub fn window_size(img_w: u32, img_h: u32, scale: f32) -> (i32, i32) {
    let iw = img_w.max(1) as f32;
    let ih = img_h.max(1) as f32;
    let w = ((iw * scale).round() as i32).clamp(MIN_WINDOW_EDGE, PIN_MAX_WINDOW_EDGE);
    let h = ((ih * scale).round() as i32).clamp(MIN_WINDOW_EDGE, PIN_MAX_WINDOW_EDGE);
    (w, h)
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

    #[test]
    fn zoom_respects_the_window_ceiling_without_stretching_the_source() {
        let (w, h) = window_size(1920, 12_000, 1.0);
        assert_eq!((w, h), (1920, PIN_MAX_WINDOW_EDGE));
        let (_, _, sw, sh) = visible_source(1920, 12_000, 1.0, 0, 0, w, h);
        assert_eq!((sw, sh), (1920, PIN_MAX_WINDOW_EDGE));
    }
}
