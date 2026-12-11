//! Master-pixel contract — the single policy for when an image may be resampled.
//!
//! Contract: pixels that leave the pipeline (disk, clipboard, pin buffer, merge output)
//! stay source pixels. The only legal downscale is a hard budget overflow, and every
//! forced downscale is appended to `logs/pixel_contract.log` so a blurry long image can
//! always be traced back to the site that shrank it.

use std::io::Write;

/// Hard decode ceiling: WIC rejects sources wider or taller than this.
pub const MAX_MASTER_EDGE: u32 = 24_000;
/// Hard master budget (4 bytes per pixel ≈ 256 MB per buffer).
pub const MAX_MASTER_PIXELS: u64 = 64_000_000;
/// Longest edge allowed for on-screen previews (HUD strip, result panel, merge studio).
pub const PREVIEW_MAX_EDGE: u32 = 3_840;
/// Metadata probe ceiling: decode only to learn dimensions, never to keep pixels.
pub const PROBE_MAX_EDGE: u32 = 4_096;
/// Thumbnail ceiling for list rows, icons and the merge sidebar.
pub const THUMB_MAX_EDGE: u32 = 160;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PixelRole {
    /// Ingested once and must stay bit-identical to the screen or source file.
    Master,
    /// On-screen only: may be scaled, must never be persisted.
    Preview,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PixelPlan {
    pub width: u32,
    pub height: u32,
    pub scaled: bool,
}

impl PixelPlan {
    pub fn is_identity(self) -> bool {
        !self.scaled
    }
}

/// Plans a master ingest: identity unless the source breaks the hard budget.
pub fn master_plan(sw: u32, sh: u32) -> PixelPlan {
    plan(PixelRole::Master, sw, sh)
}

/// Plans a bounded on-screen preview.
pub fn preview_plan(sw: u32, sh: u32) -> PixelPlan {
    plan(PixelRole::Preview, sw, sh)
}

pub fn plan(role: PixelRole, sw: u32, sh: u32) -> PixelPlan {
    let (w, h) = (sw.max(1), sh.max(1));
    let edge = match role {
        PixelRole::Master => MAX_MASTER_EDGE,
        PixelRole::Preview => PREVIEW_MAX_EDGE,
    };
    let mut scale = (edge as f64 / w as f64)
        .min(edge as f64 / h as f64)
        .min(1.0);
    if role == PixelRole::Master {
        let px = (w as u64) * (h as u64);
        if px > MAX_MASTER_PIXELS {
            scale = scale.min((MAX_MASTER_PIXELS as f64 / px as f64).sqrt());
        }
    }
    if scale >= 0.9999 {
        return PixelPlan { width: w, height: h, scaled: false };
    }
    // Floor (never round up) so a budget-limited plan can never exceed the budget.
    PixelPlan {
        width: ((w as f64) * scale).floor().max(1.0) as u32,
        height: ((h as f64) * scale).floor().max(1.0) as u32,
        scaled: true,
    }
}

/// Appends a forced master downscale record; called only on the rare budget overflow.
pub fn audit_master_downscale(site: &str, src: (u32, u32), out: (u32, u32)) {
    let path = crate::logs_dir().join("pixel_contract.log");
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(&path) {
        let _ = writeln!(f, "downscale site={site} src={}x{} out={}x{}", src.0, src.1, out.0, out.1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn master_keeps_a_long_image_at_one_to_one() {
        for (w, h) in [(1920u32, 12_000u32), (16384, 1920), (1080, 16_000)] {
            let p = master_plan(w, h);
            assert!(!p.scaled, "{w}x{h} must stay native");
            assert_eq!((p.width, p.height), (w, h));
        }
    }

    #[test]
    fn preview_bounds_a_long_image() {
        let p = preview_plan(1920, 12_000);
        assert!(p.scaled);
        assert_eq!(p.height, PREVIEW_MAX_EDGE);
        assert!(p.width < 620);
    }

    #[test]
    fn master_budget_is_the_only_forced_downscale() {
        let p = master_plan(4_000, 20_000);
        assert!(p.scaled);
        assert!((p.width as u64) * (p.height as u64) <= MAX_MASTER_PIXELS);
    }
}
