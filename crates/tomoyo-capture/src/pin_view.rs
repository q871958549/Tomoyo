//! Pin-window viewport geometry: uniform fit, scroll clamping and source-rect cropping.
//!
//! A pinned long screenshot is never stretched into the window ceiling again: the window
//! shows a crop of the source at one uniform scale and hides the rest behind scrolling.

#![cfg_attr(not(any(windows, target_os = "linux")), allow(dead_code))]

pub(crate) use crate::pin_resize::{
    compute_edge_resize, hit_resize_edge, mini_thumb_size, MiniThumbState, ResizeEdge,
};
#[cfg(test)]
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
#[path = "pin_view_tests.rs"]
mod tests;
