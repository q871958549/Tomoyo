//! Pure-Rust Linux display scale factor resolver and physical surface sizing helpers.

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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolves_standard_and_fractional_scales() {
        assert!((resolve_linux_display_scale(1, 96.0, 1.0) - 1.0).abs() < 1e-6);
        assert!((resolve_linux_display_scale(1, 120.0, 1.0) - 1.25).abs() < 1e-6);
        assert!((resolve_linux_display_scale(1, 144.0, 1.0) - 1.5).abs() < 1e-6);
        assert!((resolve_linux_display_scale(1, 168.0, 1.0) - 1.75).abs() < 1e-6);
        assert!((resolve_linux_display_scale(1, 192.0, 1.0) - 2.0).abs() < 1e-6);
        assert!((resolve_linux_display_scale(2, 96.0, 1.0) - 2.0).abs() < 1e-6);
    }

    #[test]
    fn enforces_precedence_and_clamps_invalid_inputs() {
        // cairo_scale > 1.05 takes precedence over monitor_int and xft_dpi.
        assert!((resolve_linux_display_scale(2, 192.0, 1.5) - 1.5).abs() < 1e-6);
        assert!((resolve_linux_display_scale(2, 144.0, 1.25) - 1.25).abs() < 1e-6);
        // cairo_scale <= 1.05 falls back to monitor_int, then xft_dpi.
        assert!((resolve_linux_display_scale(2, 120.0, 1.05) - 2.0).abs() < 1e-6);
        assert!((resolve_linux_display_scale(1, 120.0, 1.0) - 1.25).abs() < 1e-6);
        // Invalid/negative values fall back to 1.0; huge values clamp to 4.0.
        assert!((resolve_linux_display_scale(0, f64::NAN, f64::INFINITY) - 1.0).abs() < 1e-6);
        assert!((resolve_linux_display_scale(-2, -96.0, 0.5) - 1.0).abs() < 1e-6);
        assert!((resolve_linux_display_scale(6, 96.0, 1.0) - 4.0).abs() < 1e-6);
        assert!((resolve_linux_display_scale(1, 576.0, 1.0) - 4.0).abs() < 1e-6);
        assert!((resolve_linux_display_scale(1, 96.0, 8.0) - 4.0).abs() < 1e-6);
    }

    #[test]
    fn computes_physical_surface_size_with_rounding_and_guards() {
        assert_eq!(physical_surface_size(840, 400, 1.0), (840, 400));
        assert_eq!(physical_surface_size(840, 400, 1.25), (1050, 500));
        assert_eq!(physical_surface_size(840, 400, 1.5), (1260, 600));
        assert_eq!(physical_surface_size(840, 400, 1.75), (1470, 700));
        assert_eq!(physical_surface_size(840, 400, 2.0), (1680, 800));
        assert_eq!(physical_surface_size(841, 401, 1.25), (1051, 501));
        assert_eq!(physical_surface_size(0, 400, 1.5), (0, 0));
        assert_eq!(physical_surface_size(840, -1, 1.5), (0, 0));
        assert_eq!(physical_surface_size(840, 400, f32::NAN), (840, 400));
        assert_eq!(physical_surface_size(840, 400, 9.0), (3360, 1600));
    }
}
