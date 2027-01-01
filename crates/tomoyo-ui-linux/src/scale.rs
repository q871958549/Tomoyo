//! Pure-Rust Linux display scale factor resolver, mixed-DPI multi-monitor workarea clamping,
//! and per-output physical-to-logical coordinate mapping helpers.

/// Usable logical workarea `(x, y, width, height)` and effective scale factor of a Linux monitor.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MonitorWorkarea {
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
    pub scale: f32,
}

impl MonitorWorkarea {
    pub fn new(x: i32, y: i32, width: i32, height: i32, scale: f32) -> Self {
        let eff_scale = if scale.is_finite() { scale.clamp(1.0, 4.0) } else { 1.0 };
        Self {
            x,
            y,
            width: width.max(1),
            height: height.max(1),
            scale: eff_scale,
        }
    }

    /// Constructs a logical `MonitorWorkarea` from a logical origin `(x, y)` and physical pixel
    /// resolution `(phys_w, phys_h)` at fractional or integer `scale` (e.g. `3840x2160 @ 1.5` -> `2560x1440`).
    pub fn from_physical_size(x: i32, y: i32, phys_w: i32, phys_h: i32, scale: f32) -> Self {
        let eff = if scale.is_finite() { scale.clamp(1.0, 4.0) as f64 } else { 1.0 };
        let lw = ((phys_w.max(1) as f64) / eff).round().clamp(1.0, i32::MAX as f64) as i32;
        let lh = ((phys_h.max(1) as f64) / eff).round().clamp(1.0, i32::MAX as f64) as i32;
        Self::new(x, y, lw, lh, eff as f32)
    }

    pub fn contains_point(self, px: i32, py: i32) -> bool {
        px >= self.x
            && px < self.x.saturating_add(self.width)
            && py >= self.y
            && py < self.y.saturating_add(self.height)
    }

    fn squared_distance_to_point(self, px: i32, py: i32) -> i64 {
        let max_x = self.x.saturating_add(self.width).saturating_sub(1).max(self.x);
        let max_y = self.y.saturating_add(self.height).saturating_sub(1).max(self.y);
        let dx = (px.clamp(self.x, max_x) as i64) - (px as i64);
        let dy = (py.clamp(self.y, max_y) as i64) - (py as i64);
        dx.saturating_mul(dx).saturating_add(dy.saturating_mul(dy))
    }
}

/// Resolves the effective Linux display scale factor in `[1.0, 4.0]`.
///
/// Precedence:
/// 1. `cairo_scale` when finite and `> 1.05`
/// 2. `monitor_int` when `> 1`
/// 3. `xft_dpi / 96.0` when finite and `> 96.0`
/// 4. Fallback `1.0`
pub fn resolve_linux_display_scale(monitor_int: i32, xft_dpi: f64, cairo_scale: f64) -> f32 {
    let raw = if cairo_scale.is_finite() && cairo_scale > 1.05 {
        cairo_scale
    } else if monitor_int > 1 {
        monitor_int as f64
    } else if xft_dpi.is_finite() && xft_dpi > 96.0 {
        xft_dpi / 96.0
    } else {
        1.0
    };
    raw.clamp(1.0, 4.0) as f32
}

/// Converts logical dimensions `(logical_w, logical_h)` to physical pixel dimensions
/// using `scale` clamped to `[1.0, 4.0]`. Non-positive dimensions return `(0, 0)`.
pub fn physical_surface_size(logical_w: i32, logical_h: i32, scale: f32) -> (i32, i32) {
    if logical_w <= 0 || logical_h <= 0 {
        return (0, 0);
    }
    let eff = if scale.is_finite() {
        scale.clamp(1.0, 4.0) as f64
    } else {
        1.0
    };
    let pw = ((logical_w as f64) * eff).round().clamp(1.0, i32::MAX as f64) as i32;
    let ph = ((logical_h as f64) * eff).round().clamp(1.0, i32::MAX as f64) as i32;
    (pw, ph)
}

/// Selects the monitor owning `(point_x, point_y)`, or the nearest monitor workarea when the
/// point falls into mixed-DPI multi-monitor dead space (e.g. staggered `1080p@1.0` + `4K@1.5`).
pub fn select_target_monitor(
    monitors: &[MonitorWorkarea],
    point_x: i32,
    point_y: i32,
) -> Option<MonitorWorkarea> {
    if let Some(&hit) = monitors.iter().find(|m| m.contains_point(point_x, point_y)) {
        return Some(hit);
    }
    monitors
        .iter()
        .copied()
        .min_by_key(|m| m.squared_distance_to_point(point_x, point_y))
}

/// Maps a physical pixel point `phys_point` on a monitor with physical origin `mon_phys_origin`
/// into mixed-DPI global logical DIP coordinates anchored at `mon_logical.(x, y)`.
///
/// Prevents global-origin division drift (e.g. dividing `x = 1920 + dx` by `1.5` on a secondary
/// monitor instead of `1920 + dx / 1.5`).
pub fn map_mixed_dpi_point_to_logical(
    mon_logical: MonitorWorkarea,
    mon_phys_origin: (i32, i32),
    phys_point: (i32, i32),
) -> (i32, i32) {
    let eff = if mon_logical.scale.is_finite() {
        mon_logical.scale.clamp(1.0, 4.0) as f64
    } else {
        1.0
    };
    let dx = ((phys_point.0 as f64) - (mon_phys_origin.0 as f64)) / eff;
    let dy = ((phys_point.1 as f64) - (mon_phys_origin.1 as f64)) / eff;
    let lx = (mon_logical.x as f64 + dx).round().clamp(i32::MIN as f64, i32::MAX as f64) as i32;
    let ly = (mon_logical.y as f64 + dy).round().clamp(i32::MIN as f64, i32::MAX as f64) as i32;
    (lx, ly)
}

/// Clamps a launcher or popup window `(x, y, w, h)` in logical DIPs strictly within `work`
/// respecting `margin_dip` on all four sides. When `desired_pos` is `None`, centers horizontally
/// and places at the upper fifth (`max(height / 5, 80)`) before clamping vertical overflow.
pub fn clamp_window_to_monitor_workarea(
    work: MonitorWorkarea,
    desired_pos: Option<(i32, i32)>,
    desired_w: i32,
    desired_h: i32,
    margin_dip: i32,
) -> (i32, i32, i32, i32) {
    let sw = work.width.max(1);
    let sh = work.height.max(1);
    let mx = margin_dip.max(0).min((sw - 1).max(0) / 2);
    let my = margin_dip.max(0).min((sh - 1).max(0) / 2);
    let usable_w = (sw - mx * 2).max(1);
    let usable_h = (sh - my * 2).max(1);
    let w = desired_w.max(1).min(usable_w);
    let h = desired_h.max(1).min(usable_h);
    let min_x = work.x.saturating_add(mx);
    let min_y = work.y.saturating_add(my);
    let max_x = work.x.saturating_add(sw - mx - w).max(min_x);
    let max_y = work.y.saturating_add(sh - my - h).max(min_y);
    let (raw_x, raw_y) = match desired_pos {
        Some((cx, cy)) => (cx, cy),
        None => (
            work.x.saturating_add((sw - w) / 2),
            work.y.saturating_add((sh / 5).max(80)),
        ),
    };
    (raw_x.clamp(min_x, max_x), raw_y.clamp(min_y, max_y), w, h)
}

/// Anchors and clamps the Super Panel near `cursor_dip` onto the single mixed-DPI monitor owning
/// the cursor so the popup never straddles a `1.0x`/`1.5x` seam or clips off-screen.
pub fn clamp_super_panel_to_monitors(
    monitors: &[MonitorWorkarea],
    cursor_dip: (i32, i32),
    panel_w: i32,
    panel_h: i32,
    cursor_offset_dip: (i32, i32),
    margin_dip: i32,
) -> (i32, i32, i32, i32) {
    let target = select_target_monitor(monitors, cursor_dip.0, cursor_dip.1)
        .unwrap_or_else(|| MonitorWorkarea::new(0, 0, 1920, 1080, 1.0));
    let desired = (
        cursor_dip.0.saturating_add(cursor_offset_dip.0),
        cursor_dip.1.saturating_add(cursor_offset_dip.1),
    );
    clamp_window_to_monitor_workarea(target, Some(desired), panel_w, panel_h, margin_dip)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolves_standard_and_fractional_scales() {
        assert!((resolve_linux_display_scale(1, 96.0, 1.0) - 1.0).abs() < 1e-6);
        assert!((resolve_linux_display_scale(1, 120.0, 1.0) - 1.25).abs() < 1e-6);
        assert!((resolve_linux_display_scale(1, 144.0, 1.0) - 1.5).abs() < 1e-6);
        assert!((resolve_linux_display_scale(1, 168.0, 1.75) - 1.75).abs() < 1e-6);
        assert!((resolve_linux_display_scale(2, 96.0, 1.0) - 2.0).abs() < 1e-6);
    }

    #[test]
    fn enforces_precedence_and_clamps_invalid_inputs() {
        assert!((resolve_linux_display_scale(2, 192.0, 1.5) - 1.5).abs() < 1e-6);
        assert!((resolve_linux_display_scale(2, 144.0, 1.25) - 1.25).abs() < 1e-6);
        assert!((resolve_linux_display_scale(2, 120.0, 1.05) - 2.0).abs() < 1e-6);
        assert!((resolve_linux_display_scale(0, f64::NAN, f64::INFINITY) - 1.0).abs() < 1e-6);
        assert!((resolve_linux_display_scale(-2, -96.0, 0.5) - 1.0).abs() < 1e-6);
        assert!((resolve_linux_display_scale(6, 96.0, 1.0) - 4.0).abs() < 1e-6);
    }

    #[test]
    fn computes_physical_surface_size_with_rounding_and_guards() {
        assert_eq!(physical_surface_size(840, 400, 1.0), (840, 400));
        assert_eq!(physical_surface_size(840, 400, 1.5), (1260, 600));
        assert_eq!(physical_surface_size(840, 400, 2.0), (1680, 800));
        assert_eq!(physical_surface_size(841, 401, 1.25), (1051, 501));
        assert_eq!(physical_surface_size(0, 400, 1.5), (0, 0));
        assert_eq!(physical_surface_size(840, 400, f32::NAN), (840, 400));
    }

    #[test]
    fn clamps_mixed_dpi_dual_screen_bounds_without_origin_drift_or_clipping() {
        // Left: 1920x1080 @ 1.0x; Right: 3840x2160 @ 1.5x -> logical 2560x1440 at x=1920.
        let left = MonitorWorkarea::new(0, 360, 1920, 1040, 1.0);
        let right = MonitorWorkarea::from_physical_size(1920, 0, 3840, 2160, 1.5);
        assert_eq!((right.width, right.height), (2560, 1440));
        let monitors = [left, right];

        // Physical cursor (2520, 900) on right monitor (phys origin 1920, 0) -> logical (1920 + 400, 600).
        let logical_pt = map_mixed_dpi_point_to_logical(right, (1920, 0), (2520, 900));
        assert_eq!(logical_pt, (2320, 600));
        assert_eq!(select_target_monitor(&monitors, logical_pt.0, logical_pt.1), Some(right));

        // Dead-zone coordinate (400, 80) above shorter left monitor recovers to left monitor.
        let recovered = select_target_monitor(&monitors, 400, 80).unwrap();
        assert_eq!(recovered, left);
        let (wx, wy, ww, wh) = clamp_window_to_monitor_workarea(recovered, Some((400, 80)), 840, 520, 8);
        assert_eq!((wx, wy, ww, wh), (400, 368, 840, 520));

        // Super panel near right seam of left monitor (1890, 1370) stays strictly on left monitor.
        let (sx, sy, sw, sh) =
            clamp_super_panel_to_monitors(&monitors, (1890, 1370), 320, 240, (12, 12), 8);
        assert_eq!((sx, sy, sw, sh), (1920 - 8 - 320, 360 + 1040 - 8 - 240, 320, 240));
    }

    #[test]
    fn clamps_oversized_window_and_default_position_on_2x_hidpi_laptop_output() {
        // 2560x1440 @ 2.0x with top/bottom panels -> logical 1280x680 workarea on negative left monitor.
        let hidpi = MonitorWorkarea::new(-1280, 0, 1280, 680, 2.0);
        let (x, y, w, h) = clamp_window_to_monitor_workarea(hidpi, None, 1360, 640, 10);
        assert_eq!(w, 1260);
        assert_eq!(h, 640);
        assert_eq!(x, -1270);
        // Default sh/5 = 136 would push bottom to 776 > 680; clamp keeps bottom at 670 (680 - 10).
        assert_eq!(y, 30);
        assert!(y + h <= hidpi.y + hidpi.height - 10);
    }
}
