#![cfg_attr(not(windows), allow(dead_code))]

//! High-contrast dual-stroke 32-bit ARGB Win32 tool cursors and live canvas tool reticles.
//!
//! Replaces Win32 monochrome XOR cursors (`IDC_CROSS`, `IDC_IBEAM`) which become nearly
//! invisible against mid-gray (`~#808080`) backgrounds, and draws a crisp cursor reticle
//! when an annotation tool is active inside the selected region.

use crate::annotate::{AnnotColor, ToolKind};
use crate::overlay_icons::{fill_circle_aa, stroke_box, stroke_circle_aa};
use crate::screen::ScreenRect;

pub const CURSOR_SIZE: i32 = 32;
pub const CURSOR_HOTSPOT: i32 = 16;
const HALO: [u8; 4] = [0x19, 0x0F, 0x0B, 0xFF]; // #0B0F19 dark obsidian (BGRA)
const CORE: [u8; 4] = [0xFF, 0xFF, 0xFF, 0xFF]; // #FFFFFF pure white (BGRA)

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ToolReticle {
    pub tool: ToolKind,
    pub color: AnnotColor,
    pub thickness: i32,
    pub step_radius: i32,
}

fn wrap_with_8neighbor_halo(core_mask: &[bool; 1024]) -> Vec<u8> {
    let n = CURSOR_SIZE as usize;
    let mut bgra = vec![0u8; n * n * 4];
    for y in 0..n {
        for x in 0..n {
            let idx = y * n + x;
            let off = idx * 4;
            if core_mask[idx] {
                bgra[off..off + 4].copy_from_slice(&CORE);
                continue;
            }
            let mut near_core = false;
            for dy in -1i32..=1 {
                for dx in -1i32..=1 {
                    let nx = x as i32 + dx;
                    let ny = y as i32 + dy;
                    if (0..CURSOR_SIZE).contains(&nx)
                        && (0..CURSOR_SIZE).contains(&ny)
                        && core_mask[(ny as usize) * n + (nx as usize)]
                    {
                        near_core = true;
                        break;
                    }
                }
                if near_core {
                    break;
                }
            }
            if near_core {
                bgra[off..off + 4].copy_from_slice(&HALO);
            }
        }
    }
    bgra
}

/// Generates a 32×32 BGRA precision crosshair with a `#FFFFFF` core, `#0B0F19` 1px outer halo,
/// and an unobstructed open 5×5 center around hotspot `(16, 16)` for high visibility on `#808080`.
pub fn build_high_contrast_crosshair_bgra() -> Vec<u8> {
    let n = CURSOR_SIZE as usize;
    let c = CURSOR_HOTSPOT as usize;
    let mut core = [false; 1024];
    for d in 4..=12 {
        core[c * n + (c - d)] = true;
        core[c * n + (c + d)] = true;
        core[(c - d) * n + c] = true;
        core[(c + d) * n + c] = true;
    }
    wrap_with_8neighbor_halo(&core)
}

/// Generates a 32×32 BGRA high-contrast I-beam cursor (`#FFFFFF` + `#0B0F19` halo) centered at `(16, 16)`.
pub fn build_high_contrast_ibeam_bgra() -> Vec<u8> {
    let n = CURSOR_SIZE as usize;
    let c = CURSOR_HOTSPOT as usize;
    let mut core = [false; 1024];
    for y in 7..=25 {
        core[y * n + c] = true;
    }
    for x in 12..=20 {
        core[7 * n + x] = true;
        core[25 * n + x] = true;
    }
    wrap_with_8neighbor_halo(&core)
}

/// Draws a live dual-contrast tool reticle at `cursor` inside the capture selection.
pub fn draw_active_tool_reticle(
    dst: &mut [u8],
    w: i32,
    h: i32,
    cursor: (i32, i32),
    reticle: ToolReticle,
) {
    let (cx, cy) = (cursor.0 as f32 + 0.5, cursor.1 as f32 + 0.5);
    let halo = AnnotColor(0x0B, 0x0F, 0x19);
    let white = AnnotColor(0xFF, 0xFF, 0xFF);
    match reticle.tool {
        ToolKind::Select => {}
        ToolKind::Pen | ToolKind::Highlighter => {
            let t = if reticle.tool == ToolKind::Highlighter {
                (reticle.thickness * 3).clamp(12, 36)
            } else {
                reticle.thickness
            };
            let r = (t as f32 * 0.5).max(4.0);
            stroke_circle_aa(dst, w, h, cx, cy, r + 1.1, 1.5, halo, 0.92);
            stroke_circle_aa(dst, w, h, cx, cy, r, 1.1, white, 0.96);
            let pip_x = (cx + r + 7.5).min((w - 6) as f32);
            let pip_y = (cy + r + 7.5).min((h - 6) as f32);
            fill_circle_aa(dst, w, h, pip_x, pip_y, 3.3, reticle.color, 1.0);
            stroke_circle_aa(dst, w, h, pip_x, pip_y, 3.8, 1.1, white, 0.95);
            stroke_circle_aa(dst, w, h, pip_x, pip_y, 4.8, 1.0, halo, 0.88);
        }
        ToolKind::StepNumber => {
            let r = reticle.step_radius.clamp(10, 26) as f32;
            stroke_circle_aa(dst, w, h, cx, cy, r + 1.3, 1.6, halo, 0.92);
            stroke_circle_aa(dst, w, h, cx, cy, r, 1.6, reticle.color, 0.96);
            stroke_circle_aa(dst, w, h, cx, cy, (r - 1.5).max(3.0), 0.9, white, 0.92);
        }
        ToolKind::Mosaic => {
            let half = 7;
            let outer = ScreenRect { x: cursor.0 - half - 1, y: cursor.1 - half - 1, w: half * 2 + 3, h: half * 2 + 3 };
            let inner = ScreenRect { x: cursor.0 - half, y: cursor.1 - half, w: half * 2 + 1, h: half * 2 + 1 };
            stroke_box(dst, w, h, outer, 1, halo);
            stroke_box(dst, w, h, inner, 1, white);
        }
        ToolKind::Rect | ToolKind::Ellipse | ToolKind::Arrow | ToolKind::Text => {
            let pip_x = if cursor.0 + 16 < w { cx + 11.0 } else { (cx - 11.0).max(5.0) };
            let pip_y = if cursor.1 + 16 < h { cy + 11.0 } else { (cy - 11.0).max(5.0) };
            stroke_circle_aa(dst, w, h, pip_x, pip_y, 3.6, 1.0, halo, 0.85);
            stroke_circle_aa(dst, w, h, pip_x, pip_y, 2.8, 1.0, white, 0.94);
            fill_circle_aa(dst, w, h, pip_x, pip_y, 2.1, reticle.color, 1.0);
        }
    }
}

#[cfg(windows)]
mod win_cursors {
    use super::{build_high_contrast_crosshair_bgra, build_high_contrast_ibeam_bgra, CURSOR_HOTSPOT, CURSOR_SIZE};
    use std::ffi::c_void;
    use windows::core::{BOOL, PCWSTR};
    use windows::Win32::Graphics::Gdi::{
        CreateBitmap, CreateDIBSection, DeleteObject, BITMAPINFO, BITMAPINFOHEADER, BI_RGB, DIB_RGB_COLORS,
    };
    use windows::Win32::UI::WindowsAndMessaging::{
        CreateIconIndirect, DestroyCursor, LoadCursorW, HCURSOR, ICONINFO, IDC_CROSS, IDC_IBEAM,
    };

    #[derive(Debug, Clone, Copy)]
    pub enum CursorKind {
        System(PCWSTR),
        Crosshair,
        IBeam,
    }

    pub struct OverlayCursors {
        crosshair: HCURSOR,
        ibeam: HCURSOR,
        owned_crosshair: bool,
        owned_ibeam: bool,
    }

    fn create_argb_cursor(bgra: &[u8]) -> Option<HCURSOR> {
        if bgra.len() != (CURSOR_SIZE * CURSOR_SIZE * 4) as usize {
            return None;
        }
        unsafe {
            let bmi = BITMAPINFO {
                bmiHeader: BITMAPINFOHEADER {
                    biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                    biWidth: CURSOR_SIZE,
                    biHeight: -CURSOR_SIZE,
                    biPlanes: 1,
                    biBitCount: 32,
                    biCompression: BI_RGB.0,
                    ..Default::default()
                },
                ..Default::default()
            };
            let mut bits: *mut c_void = std::ptr::null_mut();
            let hbm_color = CreateDIBSection(None, &bmi, DIB_RGB_COLORS, &mut bits, None, 0).ok()?;
            if bits.is_null() {
                let _ = DeleteObject(hbm_color.into());
                return None;
            }
            std::ptr::copy_nonoverlapping(bgra.as_ptr(), bits as *mut u8, bgra.len());
            let mask_bits = [0u8; 128];
            let hbm_mask = CreateBitmap(CURSOR_SIZE, CURSOR_SIZE, 1, 1, Some(mask_bits.as_ptr().cast()));
            if hbm_mask.is_invalid() {
                let _ = DeleteObject(hbm_color.into());
                return None;
            }
            let ii = ICONINFO {
                fIcon: BOOL(0),
                xHotspot: CURSOR_HOTSPOT as u32,
                yHotspot: CURSOR_HOTSPOT as u32,
                hbmMask: hbm_mask,
                hbmColor: hbm_color,
            };
            let icon = CreateIconIndirect(&ii).ok();
            let _ = DeleteObject(hbm_color.into());
            let _ = DeleteObject(hbm_mask.into());
            icon.map(|h| HCURSOR(h.0))
        }
    }

    impl OverlayCursors {
        pub fn new() -> Self {
            let custom_cross = create_argb_cursor(&build_high_contrast_crosshair_bgra());
            let custom_ibeam = create_argb_cursor(&build_high_contrast_ibeam_bgra());
            let fallback_cross = unsafe { LoadCursorW(None, IDC_CROSS).unwrap_or_default() };
            let fallback_ibeam = unsafe { LoadCursorW(None, IDC_IBEAM).unwrap_or_default() };
            Self {
                crosshair: custom_cross.unwrap_or(fallback_cross),
                ibeam: custom_ibeam.unwrap_or(fallback_ibeam),
                owned_crosshair: custom_cross.is_some(),
                owned_ibeam: custom_ibeam.is_some(),
            }
        }

        pub fn resolve(&self, kind: CursorKind) -> Option<HCURSOR> {
            match kind {
                CursorKind::Crosshair => (!self.crosshair.is_invalid()).then_some(self.crosshair),
                CursorKind::IBeam => (!self.ibeam.is_invalid()).then_some(self.ibeam),
                CursorKind::System(id) => unsafe { LoadCursorW(None, id).ok() },
            }
        }

        #[cfg(test)]
        pub fn has_custom_cursors(&self) -> bool {
            self.owned_crosshair && self.owned_ibeam
        }
    }

    impl Drop for OverlayCursors {
        fn drop(&mut self) {
            unsafe {
                if self.owned_crosshair && !self.crosshair.is_invalid() {
                    let _ = DestroyCursor(self.crosshair);
                }
                if self.owned_ibeam && !self.ibeam.is_invalid() {
                    let _ = DestroyCursor(self.ibeam);
                }
            }
        }
    }
}

#[cfg(windows)]
pub use win_cursors::{CursorKind, OverlayCursors};

#[cfg(test)]
mod tests {
    use super::*;

    fn assert_high_contrast_against_mid_gray(buf: &[u8]) {
        assert_eq!(buf.len(), (CURSOR_SIZE * CURSOR_SIZE * 4) as usize);
        let mut bright_px = 0usize;
        let mut dark_px = 0usize;
        for px in buf.as_chunks::<4>().0 {
            if px[3] == 255 {
                if px[0] >= 240 && px[1] >= 240 && px[2] >= 240 {
                    bright_px += 1;
                } else if px[0] <= 30 && px[1] <= 30 && px[2] <= 30 {
                    dark_px += 1;
                }
            }
        }
        assert!(bright_px >= 20, "expected >= 20 pure-white core pixels, got {bright_px}");
        assert!(dark_px >= 40, "expected >= 40 dark-obsidian halo pixels, got {dark_px}");
    }

    #[test]
    fn custom_cursors_have_dual_contrast_and_open_crosshair_hotspot() {
        let cross = build_high_contrast_crosshair_bgra();
        assert_high_contrast_against_mid_gray(&cross);
        let center_off = ((CURSOR_HOTSPOT * CURSOR_SIZE + CURSOR_HOTSPOT) * 4) as usize;
        assert_eq!(cross[center_off + 3], 0, "crosshair center hotspot must stay unobstructed");

        let ibeam = build_high_contrast_ibeam_bgra();
        assert_high_contrast_against_mid_gray(&ibeam);
    }

    #[test]
    fn live_tool_reticle_stays_visible_on_mid_gray_canvas() {
        for tool in [ToolKind::Pen, ToolKind::StepNumber, ToolKind::Mosaic, ToolKind::Rect] {
            let mut canvas = vec![0x80u8; 80 * 80 * 4];
            draw_active_tool_reticle(
                &mut canvas,
                80,
                80,
                (40, 40),
                ToolReticle { tool, color: AnnotColor(0xEF, 0x44, 0x44), thickness: 6, step_radius: 13 },
            );
            let changed = canvas.as_chunks::<4>().0.iter().filter(|p| p[0] != 0x80 || p[1] != 0x80 || p[2] != 0x80).count();
            assert!(changed >= 12, "reticle for {tool:?} did not draw visible contrast pixels on gray");
        }
    }

    #[cfg(windows)]
    #[test]
    fn custom_cursors_create_and_destroy_cleanly() {
        let _gui_guard = crate::PROCESS_GUI_TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        for _ in 0..5 {
            let c = OverlayCursors::new();
            assert!(c.has_custom_cursors(), "CreateIconIndirect should succeed for both cursors");
            assert!(c.resolve(CursorKind::Crosshair).is_some());
            assert!(c.resolve(CursorKind::IBeam).is_some());
            drop(c);
        }
    }
}
