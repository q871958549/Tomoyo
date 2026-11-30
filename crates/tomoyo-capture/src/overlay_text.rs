//! Pure-CPU DirectWrite monochrome alpha text rasterizer + linear-light BGRA compositor
//! (zero ClearType RGB fringing, zero GDI handles, identical across live overlay & PNG/JPEG export).

#![cfg(windows)]

use crate::annotate::{text_line_height, AnnotColor, Annotation};
use crate::pin_card::resolve_ui_font_face;
use std::collections::HashMap;
use tomoyo_core::color_lut::blend_bgra_linear;
use tomoyo_core::dwrite::{create_dwrite_font, measure_text, rasterize_alpha_mask};

#[derive(Clone)]
pub struct CachedTextMask {
    pub w: i32,
    pub h: i32,
    pub alpha: Vec<u8>,
}

#[derive(Default)]
pub struct TextMaskCache {
    entries: HashMap<(String, i32, bool), CachedTextMask>,
}

impl TextMaskCache {
    pub fn get_or_rasterize(
        &mut self,
        text: &str,
        size: i32,
        bold: bool,
        font_face: &str,
    ) -> Option<&CachedTextMask> {
        let key = (text.to_string(), size.clamp(12, 64), bold);
        if !self.entries.contains_key(&key) {
            if self.entries.len() >= 64 {
                self.entries.clear();
            }
            let mask = rasterize_text_mask(text, key.1, bold, font_face)?;
            self.entries.insert(key.clone(), mask);
        }
        self.entries.get(&key)
    }
}

#[inline]
fn text_weight(bold: bool) -> u16 {
    if bold { 700 } else { 500 }
}

/// Measures logical pixel width of the first `char_count` characters of a single line,
/// matching the DirectWrite rasterizer to exact layout precision.
pub fn measure_line_prefix_px(
    line: &str,
    char_count: usize,
    size_px: i32,
    bold: bool,
    font_face: &str,
) -> i32 {
    if char_count == 0 || line.is_empty() {
        return 0;
    }
    let prefix: String = line.chars().take(char_count).collect();
    if prefix.is_empty() {
        return 0;
    }
    let Some(font) = create_dwrite_font(font_face, size_px.clamp(12, 64) as f32, text_weight(bold)) else {
        return 0;
    };
    measure_text(&font, &prefix, 4096.0, false).0.round() as i32
}

/// Measures multi-line text logical bounding `(width_px, height_px)`.
pub fn measure_multiline_px(text: &str, size_px: i32, bold: bool, font_face: &str) -> (i32, i32) {
    let s = size_px.clamp(12, 64);
    let lh = text_line_height(s);
    let lines: Vec<&str> = text.split('\n').map(|l| l.trim_end_matches('\r')).collect();
    let Some(font) = create_dwrite_font(font_face, s as f32, text_weight(bold)) else {
        return (0, (lines.len().max(1) as i32 * lh).min(2000));
    };
    let max_w = lines
        .iter()
        .filter(|l| !l.is_empty())
        .map(|l| measure_text(&font, l, 4096.0, false).0.ceil() as i32)
        .max()
        .unwrap_or(0);
    (max_w.min(3600), (lines.len().max(1) as i32 * lh).min(2000))
}

/// Rasterizes multi-line text with DirectWrite `NATURAL_SYMMETRIC` into a crisp monochrome alpha
/// mask (zero ClearType color fringes on exported images, zero GDI handles).
pub fn rasterize_text_mask(
    text: &str,
    size_px: i32,
    bold: bool,
    font_face: &str,
) -> Option<CachedTextMask> {
    if text.is_empty() {
        return None;
    }
    let s = size_px.clamp(12, 64);
    let font = create_dwrite_font(font_face, s as f32, text_weight(bold))?;
    let (w, h, alpha) = rasterize_alpha_mask(&font, text, text_line_height(s))?;
    Some(CachedTextMask { w, h, alpha })
}

/// Blits an alpha mask onto a BGRA buffer with linear-light compositing and soft contrast shadow.
pub fn blit_text_mask_bgra(
    bgra: &mut [u8],
    dst_w: i32,
    dst_h: i32,
    x: i32,
    y: i32,
    mask: &CachedTextMask,
    color: AnnotColor,
) {
    let lum = (77u32 * color.0 as u32 + 150 * color.1 as u32 + 29 * color.2 as u32) >> 8;
    let is_dark_text = lum < 72;
    let shadow = if is_dark_text { (0xFF, 0xFF, 0xFF) } else { (0x0A, 0x0E, 0x16) };
    let (sh_a1, sh_a2) = if is_dark_text { (0.42f32, 0.22f32) } else { (0.46f32, 0.20f32) };
    let fg = (color.0, color.1, color.2);

    let blend_at = |buf: &mut [u8], px_x: i32, px_y: i32, rgb: (u8, u8, u8), a: f32| {
        if px_x >= 0 && px_y >= 0 && px_x < dst_w && px_y < dst_h {
            let off = ((px_y as usize) * (dst_w as usize) + (px_x as usize)) * 4;
            if off + 4 <= buf.len() {
                blend_bgra_linear(&mut buf[off..off + 4], rgb, a);
            }
        }
    };

    let bw = mask.w as usize;
    for py in 0..mask.h {
        let dy = y + py;
        if dy < -2 || dy >= dst_h + 2 {
            continue;
        }
        let row = (py as usize) * bw;
        for px in 0..mask.w {
            let a_u8 = mask.alpha[row + px as usize];
            if a_u8 == 0 {
                continue;
            }
            let a = a_u8 as f32 / 255.0;
            let dx = x + px;
            blend_at(bgra, dx + 1, dy + 1, shadow, a * sh_a1);
            blend_at(bgra, dx, dy + 1, shadow, a * sh_a2);
        }
    }
    for py in 0..mask.h {
        let dy = y + py;
        if dy < 0 || dy >= dst_h {
            continue;
        }
        let row = (py as usize) * bw;
        for px in 0..mask.w {
            let a_u8 = mask.alpha[row + px as usize];
            if a_u8 == 0 {
                continue;
            }
            blend_at(bgra, x + px, dy, fg, a_u8 as f32 / 255.0);
        }
    }
}

/// Renders all committed `Annotation::Text` entries directly into a BGRA buffer (live & export).
#[allow(clippy::too_many_arguments)]
pub fn render_text_annotations_bgra(
    bgra: &mut [u8],
    width: i32,
    height: i32,
    offset_x: i32,
    offset_y: i32,
    annotations: &[Annotation],
    font_face: &str,
    mut cache: Option<&mut TextMaskCache>,
) {
    for ann in annotations {
        let Annotation::Text { x, y, text, size, color, bold } = ann else { continue };
        if text.trim().is_empty() {
            continue;
        }
        let (tx, ty) = (x - offset_x - 1, y - offset_y - 1);
        if let Some(c) = cache.as_deref_mut() {
            if let Some(mask) = c.get_or_rasterize(text, *size, *bold, font_face) {
                blit_text_mask_bgra(bgra, width, height, tx, ty, mask, *color);
            }
        } else if let Some(mask) = rasterize_text_mask(text, *size, *bold, font_face) {
            blit_text_mask_bgra(bgra, width, height, tx, ty, &mask, *color);
        }
    }
}

/// Bakes `Annotation::Text` entries into a cropped BGRA buffer with DirectWrite anti-aliasing.
pub fn bake_text_annotations_into_bgra(
    bgra: &mut [u8],
    width: i32,
    height: i32,
    offset_x: i32,
    offset_y: i32,
    annotations: &[Annotation],
) {
    if !annotations.iter().any(|a| matches!(a, Annotation::Text { text, .. } if !text.trim().is_empty())) {
        return;
    }
    render_text_annotations_bgra(
        bgra,
        width,
        height,
        offset_x,
        offset_y,
        annotations,
        resolve_ui_font_face(),
        None,
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dwrite_prefix_measure_and_bake_match_cleanly() {
        let face = "Microsoft YaHei UI";
        let w1 = measure_line_prefix_px("Tomoyo 截图", 3, 20, false, face);
        let w2 = measure_line_prefix_px("Tomoyo 截图", 8, 20, false, face);
        assert!(w1 > 10 && w2 > w1);
        let mask = rasterize_text_mask("Tomoyo\n第二行", 18, true, face).unwrap();
        assert!(mask.w > 40 && mask.h > 30 && mask.alpha.iter().any(|&a| a > 120));
    }
}
