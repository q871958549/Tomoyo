//! Pin overlay drawing primitives (pixel grid, scrollbars, crop marquee, border),
//! sub-rect extraction, and pixel color sampling/formatting helpers.

#![cfg_attr(not(any(windows, target_os = "linux")), allow(dead_code))]

use crate::screen::ScreenRect;

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub(crate) enum ColorCopyFormat {
    #[default]
    Hex,
    Rgb,
    Hsl,
}

impl ColorCopyFormat {
    pub(crate) fn next(self) -> Self {
        match self {
            Self::Hex => Self::Rgb,
            Self::Rgb => Self::Hsl,
            Self::Hsl => Self::Hex,
        }
    }
}

pub(crate) fn format_color(r: u8, g: u8, b: u8, fmt: ColorCopyFormat) -> String {
    match fmt {
        ColorCopyFormat::Hex => format!("#{r:02X}{g:02X}{b:02X}"),
        ColorCopyFormat::Rgb => format!("rgb({r}, {g}, {b})"),
        ColorCopyFormat::Hsl => {
            let (rf, gf, bf) = (r as f32 / 255.0, g as f32 / 255.0, b as f32 / 255.0);
            let max = rf.max(gf).max(bf);
            let min = rf.min(gf).min(bf);
            let delta = max - min;
            let l = (max + min) * 0.5;
            let (h, s) = if delta <= 1e-6 {
                (0.0, 0.0)
            } else {
                let s = delta / (1.0 - (2.0 * l - 1.0).abs()).max(1e-6);
                let h = if (max - rf).abs() <= 1e-6 {
                    60.0 * (((gf - bf) / delta).rem_euclid(6.0))
                } else if (max - gf).abs() <= 1e-6 {
                    60.0 * ((bf - rf) / delta + 2.0)
                } else {
                    60.0 * ((rf - gf) / delta + 4.0)
                };
                (h, s)
            };
            format!("hsl({}, {}%, {}%)", h.round() as i32, (s * 100.0).round() as i32, (l * 100.0).round() as i32)
        }
    }
}

#[inline]
pub(crate) fn blend_px(buf: &mut [u8], stride: i32, x: i32, y: i32, h: i32, rgb: (u8, u8, u8), alpha: f32) {
    if x < 0 || y < 0 || x >= stride || y >= h {
        return;
    }
    let idx = ((y * stride + x) as usize) * 4;
    if idx + 3 >= buf.len() {
        return;
    }
    let a = alpha.clamp(0.0, 1.0);
    let inv = 1.0 - a;
    buf[idx] = (buf[idx] as f32 * inv + rgb.2 as f32 * a).round() as u8;
    buf[idx + 1] = (buf[idx + 1] as f32 * inv + rgb.1 as f32 * a).round() as u8;
    buf[idx + 2] = (buf[idx + 2] as f32 * inv + rgb.0 as f32 * a).round() as u8;
    buf[idx + 3] = 255;
}

pub(crate) fn fill_rect_blend(buf: &mut [u8], dw: i32, dh: i32, r: ScreenRect, rgb: (u8, u8, u8), alpha: f32) {
    let x0 = r.x.max(0);
    let y0 = r.y.max(0);
    let x1 = r.right().min(dw);
    let y1 = r.bottom().min(dh);
    for y in y0..y1 {
        for x in x0..x1 {
            blend_px(buf, dw, x, y, dh, rgb, alpha);
        }
    }
}

pub(crate) fn stroke_rect_blend(buf: &mut [u8], dw: i32, dh: i32, r: ScreenRect, rgb: (u8, u8, u8), alpha: f32) {
    if r.w <= 0 || r.h <= 0 {
        return;
    }
    for x in r.x.max(0)..r.right().min(dw) {
        blend_px(buf, dw, x, r.y, dh, rgb, alpha);
        blend_px(buf, dw, x, r.bottom() - 1, dh, rgb, alpha);
    }
    for y in (r.y + 1).max(0)..(r.bottom() - 1).min(dh) {
        blend_px(buf, dw, r.x, y, dh, rgb, alpha);
        blend_px(buf, dw, r.right() - 1, y, dh, rgb, alpha);
    }
}

#[cfg(test)]
pub(crate) fn draw_pixel_grid(buf: &mut [u8], dw: i32, dh: i32, scale: f32, sx: i32, sy: i32) {
    if scale < 4.0 || dw <= 0 || dh <= 0 {
        return;
    }
    let grid_rgb = (148, 163, 184);
    let mut prev_ix = sx;
    for x in 1..dw {
        let ix = (sx as f32 + x as f32 / scale).floor() as i32;
        if ix != prev_ix {
            prev_ix = ix;
            for y in 0..dh {
                blend_px(buf, dw, x, y, dh, grid_rgb, 0.24);
            }
        }
    }
    let mut prev_iy = sy;
    for y in 1..dh {
        let iy = (sy as f32 + y as f32 / scale).floor() as i32;
        if iy != prev_iy {
            prev_iy = iy;
            for x in 0..dw {
                blend_px(buf, dw, x, y, dh, grid_rgb, 0.24);
            }
        }
    }
}

pub(crate) fn draw_pixel_grid_f32(buf: &mut [u8], dw: i32, dh: i32, scale: f32, vx: f32, vy: f32) {
    if scale < 4.0 || dw <= 0 || dh <= 0 {
        return;
    }
    let inv = 1.0 / scale;
    let grid_rgb = (148, 163, 184);
    let mut prev_ix = vx.floor() as i32;
    for x in 1..dw {
        let ix = (vx + x as f32 * inv).floor() as i32;
        if ix != prev_ix {
            prev_ix = ix;
            for y in 0..dh {
                blend_px(buf, dw, x, y, dh, grid_rgb, 0.24);
            }
        }
    }
    let mut prev_iy = vy.floor() as i32;
    for y in 1..dh {
        let iy = (vy + y as f32 * inv).floor() as i32;
        if iy != prev_iy {
            prev_iy = iy;
            for x in 0..dw {
                blend_px(buf, dw, x, y, dh, grid_rgb, 0.24);
            }
        }
    }
}

pub(crate) fn extract_bgra_subrect(src: &[u8], img_w: u32, img_h: u32, rect: ScreenRect) -> Option<(u32, u32, Vec<u8>)> {
    if img_w == 0 || img_h == 0 || rect.w <= 0 || rect.h <= 0 {
        return None;
    }
    let x0 = rect.x.clamp(0, img_w as i32);
    let y0 = rect.y.clamp(0, img_h as i32);
    let x1 = rect.right().clamp(0, img_w as i32);
    let y1 = rect.bottom().clamp(0, img_h as i32);
    let (cw, ch) = (x1 - x0, y1 - y0);
    if cw < 2 || ch < 2 {
        return None;
    }
    let mut out = vec![0u8; (cw as usize) * (ch as usize) * 4];
    for row in 0..ch as usize {
        let si = ((y0 as usize + row) * img_w as usize + x0 as usize) * 4;
        let di = row * cw as usize * 4;
        out[di..di + cw as usize * 4].copy_from_slice(&src[si..si + cw as usize * 4]);
    }
    Some((cw as u32, ch as u32, out))
}

pub(crate) fn parse_color_literal_rgb(text: &str) -> Option<(u8, u8, u8)> {
    let s = text.trim();
    if let Some(hex) = s.strip_prefix('#') {
        if hex.len() == 3 && hex.bytes().all(|b| b.is_ascii_hexdigit()) {
            let b = hex.as_bytes();
            let d = |c: u8| -> Option<u8> { u8::from_str_radix(&format!("{0}{0}", c as char), 16).ok() };
            return Some((d(b[0])?, d(b[1])?, d(b[2])?));
        }
        if (hex.len() == 6 || hex.len() == 8) && hex.bytes().all(|b| b.is_ascii_hexdigit()) {
            let r = u8::from_str_radix(&hex[0..2], 16).ok()?;
            let g = u8::from_str_radix(&hex[2..4], 16).ok()?;
            let b = u8::from_str_radix(&hex[4..6], 16).ok()?;
            return Some((r, g, b));
        }
    }
    let low = s.to_ascii_lowercase();
    if let Some(inner) = low.strip_prefix("rgb(").or_else(|| low.strip_prefix("rgba(")).and_then(|v| v.strip_suffix(')')) {
        let mut parts = inner.split(',').map(|p| p.trim().parse::<f32>().ok());
        let (r, g, b) = (parts.next()??, parts.next()??, parts.next()??);
        return Some((r.clamp(0.0, 255.0) as u8, g.clamp(0.0, 255.0) as u8, b.clamp(0.0, 255.0) as u8));
    }
    None
}

pub(crate) fn sample_pixel_rgb(bgra: &[u8], img_w: u32, img_h: u32, ix: i32, iy: i32) -> Option<(u8, u8, u8)> {
    if ix < 0 || iy < 0 || ix >= img_w as i32 || iy >= img_h as i32 {
        return None;
    }
    let i = (iy as usize * img_w as usize + ix as usize) * 4;
    if i + 2 >= bgra.len() {
        return None;
    }
    Some((bgra[i + 2], bgra[i + 1], bgra[i]))
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn draw_pin_scrollbars_f32(buf: &mut [u8], dw: i32, dh: i32, img_w: u32, img_h: u32, scale: f32, vx: f32, vy: f32) {
    draw_pin_scrollbars(buf, dw, dh, img_w, img_h, scale, vx.round() as i32, vy.round() as i32);
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn draw_pin_scrollbars(buf: &mut [u8], dw: i32, dh: i32, img_w: u32, img_h: u32, scale: f32, vx: i32, vy: i32) {
    let vw = (dw as f32 / scale.max(0.05)).min(img_w as f32);
    let vh = (dh as f32 / scale.max(0.05)).min(img_h as f32);
    let can_x = (img_w as f32 - vw) > 1.0;
    let can_y = (img_h as f32 - vh) > 1.0;
    if can_y && dh >= 28 {
        let track_h = dh - 12;
        let thumb_h = ((vh / img_h as f32) * track_h as f32).round().clamp(18.0, track_h as f32) as i32;
        let ratio = (vy as f32 / (img_h as f32 - vh).max(1.0)).clamp(0.0, 1.0);
        let ty = 6 + ((track_h - thumb_h) as f32 * ratio).round() as i32;
        fill_rect_blend(buf, dw, dh, ScreenRect { x: dw - 9, y: 6, w: 4, h: track_h }, (15, 23, 42), 0.16);
        fill_rect_blend(buf, dw, dh, ScreenRect { x: dw - 9, y: ty, w: 4, h: thumb_h }, (241, 245, 249), 0.72);
    }
    if can_x && dw >= 28 {
        let track_w = dw - 12;
        let thumb_w = ((vw / img_w as f32) * track_w as f32).round().clamp(18.0, track_w as f32) as i32;
        let ratio = (vx as f32 / (img_w as f32 - vw).max(1.0)).clamp(0.0, 1.0);
        let tx = 6 + ((track_w - thumb_w) as f32 * ratio).round() as i32;
        fill_rect_blend(buf, dw, dh, ScreenRect { x: 6, y: dh - 9, w: track_w, h: 4 }, (15, 23, 42), 0.16);
        fill_rect_blend(buf, dw, dh, ScreenRect { x: tx, y: dh - 9, w: thumb_w, h: 4 }, (241, 245, 249), 0.72);
    }
}

pub(crate) fn draw_pin_crop_rect(buf: &mut [u8], dw: i32, dh: i32, r: ScreenRect) {
    fill_rect_blend(buf, dw, dh, r, (37, 99, 235), 0.18);
    stroke_rect_blend(buf, dw, dh, r, (59, 130, 246), 0.95);
}

#[cfg(target_os = "linux")]
pub(crate) fn draw_pin_border(buf: &mut [u8], dw: i32, dh: i32, inner_rgb: (u8, u8, u8)) {
    stroke_rect_blend(buf, dw, dh, ScreenRect { x: 0, y: 0, w: dw, h: dh }, (30, 41, 59), 1.0);
    if dw > 4 && dh > 4 {
        stroke_rect_blend(buf, dw, dh, ScreenRect { x: 1, y: 1, w: dw - 2, h: dh - 2 }, inner_rgb, 1.0);
    }
}
