//! Cross-platform pin image resampling (box downscale / nearest upscale / fast interactive bilinear).
//! Overlay drawing, sub-rect extraction, and color helpers live in `pin_resample_fx`.

#![cfg_attr(not(any(windows, target_os = "linux")), allow(dead_code))]

#[cfg(target_os = "linux")]
pub(crate) use crate::pin_resample_fx::draw_pin_border;
pub(crate) use crate::pin_resample_fx::{
    draw_pin_crop_rect, draw_pin_scrollbars_f32, draw_pixel_grid_f32,
    extract_bgra_subrect, fill_rect_blend, format_color, parse_color_literal_rgb,
    sample_pixel_rgb, stroke_rect_blend, ColorCopyFormat,
};

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub(crate) enum PixelFilterMode {
    #[default]
    Auto,
    Nearest,
    Smooth,
}

impl PixelFilterMode {
    pub(crate) fn next(self) -> Self {
        match self {
            Self::Auto => Self::Nearest,
            Self::Nearest => Self::Smooth,
            Self::Smooth => Self::Auto,
        }
    }

    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::Auto => "自动",
            Self::Nearest => "锐利像素",
            Self::Smooth => "平滑",
        }
    }
}

#[inline]
fn sample_clamped(src: &[u8], iw: i32, ih: i32, x: i32, y: i32) -> [u8; 4] {
    let cx = x.clamp(0, iw - 1) as usize;
    let cy = y.clamp(0, ih - 1) as usize;
    let i = (cy * iw as usize + cx) * 4;
    [src[i], src[i + 1], src[i + 2], src[i + 3]]
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn resample_crop_bgra(
    src: &[u8], img_w: u32, img_h: u32,
    sx: i32, sy: i32, sw: i32, sh: i32,
    dst: &mut [u8], dw: i32, dh: i32,
    scale: f32, mode: PixelFilterMode,
) {
    if img_w == 0 || img_h == 0 || dw <= 0 || dh <= 0 || sw <= 0 || sh <= 0 {
        return;
    }
    let (iw, ih) = (img_w as i32, img_h as i32);
    let need_src = (img_w as usize) * (img_h as usize) * 4;
    let need_dst = (dw as usize) * (dh as usize) * 4;
    if src.len() < need_src || dst.len() < need_dst {
        return;
    }

    if dw == sw && dh == sh {
        for dy in 0..dh {
            let cy = (sy + dy).clamp(0, ih - 1) as usize;
            let dst_row = (dy * dw) as usize * 4;
            if sx >= 0 && sx + sw <= iw {
                let src_row = (cy * iw as usize + sx as usize) * 4;
                dst[dst_row..dst_row + dw as usize * 4].copy_from_slice(&src[src_row..src_row + sw as usize * 4]);
            } else {
                for dx in 0..dw {
                    let px = sample_clamped(src, iw, ih, sx + dx, sy + dy);
                    let o = dst_row + dx as usize * 4;
                    dst[o..o + 4].copy_from_slice(&px);
                }
            }
        }
        return;
    }

    let downscale = dw < sw || dh < sh;
    let use_nearest = mode == PixelFilterMode::Nearest || (mode == PixelFilterMode::Auto && !downscale && scale >= 2.0);
    let use_box = downscale && mode != PixelFilterMode::Nearest;

    let rx = sw as f32 / dw as f32;
    let ry = sh as f32 / dh as f32;

    for dy in 0..dh {
        let dst_row = (dy * dw) as usize * 4;
        if use_nearest {
            let src_y = (sy + ((dy as f32 + 0.5) * ry).floor() as i32).clamp(0, ih - 1);
            for dx in 0..dw {
                let src_x = (sx + ((dx as f32 + 0.5) * rx).floor() as i32).clamp(0, iw - 1);
                let px = sample_clamped(src, iw, ih, src_x, src_y);
                let o = dst_row + dx as usize * 4;
                dst[o..o + 4].copy_from_slice(&px);
            }
        } else if use_box {
            let fy0 = sy as f32 + dy as f32 * ry;
            let fy1 = (fy0 + ry).min((sy + sh) as f32);
            let iy0 = fy0.floor() as i32;
            let iy1 = fy1.ceil() as i32;
            for dx in 0..dw {
                let fx0 = sx as f32 + dx as f32 * rx;
                let fx1 = (fx0 + rx).min((sx + sw) as f32);
                let ix0 = fx0.floor() as i32;
                let ix1 = fx1.ceil() as i32;
                let (mut sb, mut sg, mut sr, mut sa, mut wsum) = (0.0f32, 0.0f32, 0.0f32, 0.0f32, 0.0f32);
                for iy in iy0..iy1 {
                    let wy = ((iy + 1) as f32).min(fy1) - (iy as f32).max(fy0);
                    if wy <= 0.0 { continue; }
                    let cy = iy.clamp(0, ih - 1) as usize;
                    for ix in ix0..ix1 {
                        let wx = ((ix + 1) as f32).min(fx1) - (ix as f32).max(fx0);
                        if wx <= 0.0 { continue; }
                        let wt = wx * wy;
                        let cx = ix.clamp(0, iw - 1) as usize;
                        let i = (cy * iw as usize + cx) * 4;
                        sb += src[i] as f32 * wt;
                        sg += src[i + 1] as f32 * wt;
                        sr += src[i + 2] as f32 * wt;
                        sa += src[i + 3] as f32 * wt;
                        wsum += wt;
                    }
                }
                let inv = if wsum > 0.0 { 1.0 / wsum } else { 1.0 };
                let o = dst_row + dx as usize * 4;
                dst[o] = (sb * inv).round().clamp(0.0, 255.0) as u8;
                dst[o + 1] = (sg * inv).round().clamp(0.0, 255.0) as u8;
                dst[o + 2] = (sr * inv).round().clamp(0.0, 255.0) as u8;
                dst[o + 3] = (sa * inv).round().clamp(0.0, 255.0) as u8;
            }
        } else {
            let fy = (sy as f32 + (dy as f32 + 0.5) * ry - 0.5).clamp(0.0, (ih - 1) as f32);
            let y0 = fy.floor() as i32;
            let ty = fy - y0 as f32;
            for dx in 0..dw {
                let fx = (sx as f32 + (dx as f32 + 0.5) * rx - 0.5).clamp(0.0, (iw - 1) as f32);
                let x0 = fx.floor() as i32;
                let tx = fx - x0 as f32;
                let p00 = sample_clamped(src, iw, ih, x0, y0);
                let p10 = sample_clamped(src, iw, ih, x0 + 1, y0);
                let p01 = sample_clamped(src, iw, ih, x0, y0 + 1);
                let p11 = sample_clamped(src, iw, ih, x0 + 1, y0 + 1);
                let o = dst_row + dx as usize * 4;
                for c in 0..4 {
                    let top = p00[c] as f32 * (1.0 - tx) + p10[c] as f32 * tx;
                    let bot = p01[c] as f32 * (1.0 - tx) + p11[c] as f32 * tx;
                    dst[o + c] = (top * (1.0 - ty) + bot * ty).round().clamp(0.0, 255.0) as u8;
                }
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn resample_viewport_bgra(
    src: &[u8], img_w: u32, img_h: u32, view_x: f32, view_y: f32, scale: f32,
    dst: &mut [u8], dw: i32, dh: i32, mode: PixelFilterMode, fast_interactive: bool,
) {
    if img_w == 0 || img_h == 0 || dw <= 0 || dh <= 0 { return; }
    let (iw, ih) = (img_w as i32, img_h as i32);
    if src.len() < (img_w as usize) * (img_h as usize) * 4 || dst.len() < (dw as usize) * (dh as usize) * 4 { return; }
    let sc = scale.max(0.0001);
    let inv = 1.0 / sc;
    if (sc - 1.0).abs() < 0.0005 && (view_x - view_x.round()).abs() < 0.001 && (view_y - view_y.round()).abs() < 0.001 {
        let (sx, sy) = (view_x.round() as i32, view_y.round() as i32);
        resample_crop_bgra(src, img_w, img_h, sx, sy, dw, dh, dst, dw, dh, 1.0, mode);
        return;
    }
    let use_nearest = mode == PixelFilterMode::Nearest || (mode == PixelFilterMode::Auto && sc >= 2.0);
    let use_box = !fast_interactive && sc < 0.999 && mode != PixelFilterMode::Nearest;
    for dy in 0..dh {
        let dst_row = (dy * dw) as usize * 4;
        if use_nearest {
            let sy = (view_y + (dy as f32 + 0.5) * inv).floor() as i32;
            let cy = sy.clamp(0, ih - 1) as usize;
            let srow = cy * iw as usize * 4;
            for dx in 0..dw {
                let cx = (view_x + (dx as f32 + 0.5) * inv).floor() as i32;
                let si = srow + cx.clamp(0, iw - 1) as usize * 4;
                let di = dst_row + dx as usize * 4;
                dst[di..di + 4].copy_from_slice(&src[si..si + 4]);
            }
        } else if use_box {
            let fy0 = view_y + dy as f32 * inv;
            let fy1 = fy0 + inv;
            let (iy0, iy1) = (fy0.floor() as i32, fy1.ceil() as i32);
            for dx in 0..dw {
                let fx0 = view_x + dx as f32 * inv;
                let fx1 = fx0 + inv;
                let (ix0, ix1) = (fx0.floor() as i32, fx1.ceil() as i32);
                let (mut sb, mut sg, mut sr, mut sa, mut wsum) = (0.0f32, 0.0f32, 0.0f32, 0.0f32, 0.0f32);
                for iy in iy0..iy1 {
                    let wy = ((iy + 1) as f32).min(fy1) - (iy as f32).max(fy0);
                    if wy <= 0.0 { continue; }
                    let cy = iy.clamp(0, ih - 1) as usize;
                    for ix in ix0..ix1 {
                        let wx = ((ix + 1) as f32).min(fx1) - (ix as f32).max(fx0);
                        if wx <= 0.0 { continue; }
                        let wt = wx * wy;
                        let i = (cy * iw as usize + ix.clamp(0, iw - 1) as usize) * 4;
                        sb += src[i] as f32 * wt; sg += src[i + 1] as f32 * wt; sr += src[i + 2] as f32 * wt; sa += src[i + 3] as f32 * wt; wsum += wt;
                    }
                }
                let inv_w = if wsum > 0.0 { 1.0 / wsum } else { 1.0 };
                let o = dst_row + dx as usize * 4;
                dst[o] = (sb * inv_w).round().clamp(0.0, 255.0) as u8;
                dst[o + 1] = (sg * inv_w).round().clamp(0.0, 255.0) as u8;
                dst[o + 2] = (sr * inv_w).round().clamp(0.0, 255.0) as u8;
                dst[o + 3] = (sa * inv_w).round().clamp(0.0, 255.0) as u8;
            }
        } else {
            let fy = (view_y + (dy as f32 + 0.5) * inv - 0.5).clamp(0.0, (ih - 1) as f32);
            let y0 = fy.floor() as i32;
            let ty = fy - y0 as f32;
            let (ty_i, ity_i) = ((ty * 256.0).round() as u32, 256 - (ty * 256.0).round() as u32);
            let r0 = y0.clamp(0, ih - 1) as usize * iw as usize * 4;
            let r1 = (y0 + 1).clamp(0, ih - 1) as usize * iw as usize * 4;
            for dx in 0..dw {
                let fx = (view_x + (dx as f32 + 0.5) * inv - 0.5).clamp(0.0, (iw - 1) as f32);
                let x0 = fx.floor() as i32;
                let tx_i = ((fx - x0 as f32) * 256.0).round() as u32;
                let itx_i = 256 - tx_i;
                let x0i = x0.clamp(0, iw - 1) as usize * 4;
                let x1i = (x0 + 1).clamp(0, iw - 1) as usize * 4;
                let o = dst_row + dx as usize * 4;
                for c in 0..4 {
                    let top = (src[r0 + x0i + c] as u32 * itx_i + src[r0 + x1i + c] as u32 * tx_i) >> 8;
                    let bot = (src[r1 + x0i + c] as u32 * itx_i + src[r1 + x1i + c] as u32 * tx_i) >> 8;
                    dst[o + c] = ((top * ity_i + bot * ty_i) >> 8).min(255) as u8;
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pin_resample_fx::draw_pixel_grid;
    use crate::screen::ScreenRect;

    #[test]
    fn color_format_and_sample_roundtrip() {
        let bgra = [0xEB, 0x63, 0x25, 255]; // #2563EB
        let rgb = sample_pixel_rgb(&bgra, 1, 1, 0, 0).unwrap();
        assert_eq!(rgb, (0x25, 0x63, 0xEB));
        assert_eq!(format_color(rgb.0, rgb.1, rgb.2, ColorCopyFormat::Hex), "#2563EB");
        assert_eq!(format_color(rgb.0, rgb.1, rgb.2, ColorCopyFormat::Rgb), "rgb(37, 99, 235)");
        assert!(format_color(rgb.0, rgb.1, rgb.2, ColorCopyFormat::Hsl).starts_with("hsl("));
    }

    #[test]
    fn box_downscale_nearest_upscale_grid_and_subrect() {
        let src = [
            0, 0, 0, 255, 200, 200, 200, 255,
            200, 200, 200, 255, 0, 0, 0, 255,
        ];
        let mut down = [0u8; 4];
        resample_crop_bgra(&src, 2, 2, 0, 0, 2, 2, &mut down, 1, 1, 0.5, PixelFilterMode::Auto);
        assert_eq!(down[0], 100);
        assert_eq!(down[3], 255);

        let mut up = vec![0u8; 8 * 8 * 4];
        resample_crop_bgra(&src, 2, 2, 0, 0, 2, 2, &mut up, 8, 8, 4.0, PixelFilterMode::Auto);
        assert_eq!(&up[0..4], &[0, 0, 0, 255]);
        assert_eq!(&up[4 * 4..4 * 4 + 4], &[200, 200, 200, 255]);
        draw_pixel_grid(&mut up, 8, 8, 4.0, 0, 0);
        assert!(up[4 * 4] != 200);

        let (cw, ch, sub) = extract_bgra_subrect(&src, 2, 2, ScreenRect { x: -1, y: 0, w: 3, h: 2 }).unwrap();
        assert_eq!((cw, ch), (2, 2));
        assert_eq!(sub.len(), 16);

        let mut fast = vec![0u8; 4];
        resample_viewport_bgra(&src, 2, 2, 0.0, 0.0, 0.5, &mut fast, 1, 1, PixelFilterMode::Auto, true);
        let mut hq = vec![0u8; 4];
        resample_viewport_bgra(&src, 2, 2, 0.0, 0.0, 0.5, &mut hq, 1, 1, PixelFilterMode::Auto, false);
        assert_eq!(hq[0], 100);
        assert_eq!(fast[3], 255);
    }
}
