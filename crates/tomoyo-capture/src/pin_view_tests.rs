//! Unit tests for `pin_view` and `pin_resize` viewport geometry.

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

const CAP_W: i32 = 1_574;
const CAP_H: i32 = 852;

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
    assert_eq!(hit_resize_edge(-1, 60, 200, 120, 6), ResizeEdge::Left);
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
