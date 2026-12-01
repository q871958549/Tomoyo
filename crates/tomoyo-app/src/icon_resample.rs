//! Premultiplied linear-light Mitchell-Netravali icon resampler, tight un-padder, and 1-bit mask anti-aliaser.

use crate::renderer::color_lut::{linear_to_srgb, srgb_to_linear};

pub type DecodedRgba = (u32, u32, Vec<u8>);

/// Fixes Windows Shell quirk where a 32x32/48x48 legacy icon sits inside the top-left corner
/// of a much larger transparent canvas, returning a tight square crop if severely corner-padded.
pub(crate) fn unpad_corner_anchored(w: u32, h: u32, rgba: Vec<u8>) -> DecodedRgba {
    let (mut min_x, mut min_y, mut max_x, mut max_y) = (w, h, 0u32, 0u32);
    for y in 0..h {
        let row = (y * w) as usize * 4;
        for x in 0..w {
            if rgba[row + (x as usize) * 4 + 3] > 6 {
                min_x = min_x.min(x);
                min_y = min_y.min(y);
                max_x = max_x.max(x);
                max_y = max_y.max(y);
            }
        }
    }
    if max_x < min_x || max_y < min_y {
        return (w, h, rgba);
    }
    let bw = max_x - min_x + 1;
    let bh = max_y - min_y + 1;
    let side = bw.max(bh);
    if min_x <= 4 && min_y <= 4 && side * 100 <= w.min(h) * 65 && side >= 16 {
        let crop_side = (side + 2).min(w).min(h);
        let mut out = vec![0u8; (crop_side * crop_side * 4) as usize];
        for y in 0..crop_side {
            let src_off = (y * w) as usize * 4;
            let dst_off = (y * crop_side) as usize * 4;
            let len = (crop_side as usize) * 4;
            out[dst_off..dst_off + len].copy_from_slice(&rgba[src_off..src_off + len]);
        }
        return (crop_side, crop_side, out);
    }
    (w, h, rgba)
}

/// Gently anti-aliases 1-bit `hbmMask` silhouettes to eliminate stair-step edges on legacy icons.
pub(crate) fn soften_binary_silhouette_edges(bgra: &mut [u8], w: usize, h: usize) {
    if w < 3 || h < 3 {
        return;
    }
    let alpha_orig: Vec<u8> = bgra.as_chunks::<4>().0.iter().map(|p| p[3]).collect();
    for y in 1..h - 1 {
        for x in 1..w - 1 {
            let idx = y * w + x;
            if alpha_orig[idx] != 255 {
                continue;
            }
            let empty_n = [
                alpha_orig[idx - 1],
                alpha_orig[idx + 1],
                alpha_orig[idx - w],
                alpha_orig[idx + w],
            ]
            .into_iter()
            .filter(|&a| a == 0)
            .count();
            if empty_n == 1 {
                bgra[idx * 4 + 3] = 216;
            } else if empty_n >= 2 {
                bgra[idx * 4 + 3] = 168;
            }
        }
    }
}

/// High-quality linear-light premultiplied Mitchell-Netravali resampler (zero dark halos, zero ringing).
pub fn resample_rgba_premul(src: &[u8], sw: u32, sh: u32, dw: u32, dh: u32) -> DecodedRgba {
    let (swf, shf, dwf, dhf) = (sw as f32, sh as f32, dw as f32, dh as f32);
    let (scale_x, scale_y) = (swf / dwf, shf / dhf);
    let (radius_x, radius_y) = ((2.0 * scale_x.max(1.0)).ceil(), (2.0 * scale_y.max(1.0)).ceil());
    let (inv_sx, inv_sy) = (1.0 / scale_x.max(1.0), 1.0 / scale_y.max(1.0));

    let mut out = vec![0u8; (dw as usize) * (dh as usize) * 4];
    for dy in 0..dh {
        let cy = (dy as f32 + 0.5) * scale_y - 0.5;
        let (y0, y1) = ((cy - radius_y).floor().max(0.0) as i32, (cy + radius_y).ceil().min(shf - 1.0) as i32);
        for dx in 0..dw {
            let cx = (dx as f32 + 0.5) * scale_x - 0.5;
            let (x0, x1) = ((cx - radius_x).floor().max(0.0) as i32, (cx + radius_x).ceil().min(swf - 1.0) as i32);
            let (mut pr, mut pg, mut pb, mut pa, mut wsum) = (0.0f32, 0.0f32, 0.0f32, 0.0f32, 0.0f32);
            for sy in y0..=y1 {
                let wy = mitchell_netravali((sy as f32 - cy) * inv_sy);
                if wy == 0.0 {
                    continue;
                }
                let row = (sy as usize) * (sw as usize) * 4;
                for sx in x0..=x1 {
                    let w = mitchell_netravali((sx as f32 - cx) * inv_sx) * wy;
                    if w == 0.0 {
                        continue;
                    }
                    let idx = row + (sx as usize) * 4;
                    let aw = (src[idx + 3] as f32 / 255.0) * w;
                    pr += srgb_to_linear(src[idx]) * aw;
                    pg += srgb_to_linear(src[idx + 1]) * aw;
                    pb += srgb_to_linear(src[idx + 2]) * aw;
                    pa += aw;
                    wsum += w;
                }
            }
            let di = ((dy * dw + dx) as usize) * 4;
            if wsum > 1e-6 {
                let a_out = (pa / wsum).clamp(0.0, 1.0);
                if a_out > 1e-4 {
                    let inv_a = 1.0 / (a_out * wsum);
                    out[di] = linear_to_srgb(pr * inv_a);
                    out[di + 1] = linear_to_srgb(pg * inv_a);
                    out[di + 2] = linear_to_srgb(pb * inv_a);
                    out[di + 3] = (a_out * 255.0).round().clamp(0.0, 255.0) as u8;
                }
            }
        }
    }
    (dw, dh, out)
}

#[inline]
fn mitchell_netravali(x: f32) -> f32 {
    let ax = x.abs();
    if ax < 1.0 {
        (7.0 * ax * ax * ax - 12.0 * ax * ax + 16.0 / 3.0) / 6.0
    } else if ax < 2.0 {
        ((-7.0 / 3.0) * ax * ax * ax + 12.0 * ax * ax - 20.0 * ax + 32.0 / 3.0) / 6.0
    } else {
        0.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn premultiplied_lanczos_preserves_clean_edges_without_dark_halo() {
        let mut src = vec![0u8; 64 * 64 * 4];
        for y in 16..48 {
            for x in 16..48 {
                let i = (y * 64 + x) * 4;
                src[i] = 255;
                src[i + 1] = 255;
                src[i + 2] = 255;
                src[i + 3] = 255;
            }
        }
        let (dw, dh, dst) = resample_rgba_premul(&src, 64, 64, 32, 32);
        assert_eq!((dw, dh), (32, 32));
        let mid = (16 * 32 + 16) * 4;
        assert_eq!(&dst[mid..mid + 4], &[255, 255, 255, 255]);
        for px in dst.as_chunks::<4>().0 {
            if px[3] > 20 {
                assert!(px[0] >= 240 && px[1] >= 240 && px[2] >= 240, "dark halo detected: {px:?}");
            }
        }
    }

    #[test]
    fn unpads_top_left_corner_anchored_legacy_icon() {
        let mut src = vec![0u8; 128 * 128 * 4];
        for y in 0..32 {
            for x in 0..32 {
                let i = (y * 128 + x) * 4;
                src[i] = 40;
                src[i + 1] = 120;
                src[i + 2] = 240;
                src[i + 3] = 255;
            }
        }
        let (cw, ch, cropped) = unpad_corner_anchored(128, 128, src);
        assert_eq!(cw, 34);
        assert_eq!(ch, 34);
        assert_eq!(cropped.len(), 34 * 34 * 4);
    }
}
