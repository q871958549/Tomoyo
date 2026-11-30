//! Zero-dependency pure-Rust SDF anti-aliased 32-bit BGRA software rasterizer & RGBA thumbnail blitter.

use super::color_lut::{blend_bgra_linear, linear_to_srgb, srgb_to_linear};
use super::theme::Rgb;

pub struct Canvas<'a> {
    pub buf: &'a mut [u8],
    pub w: i32,
    pub h: i32,
    pub scale: f32,
}

impl<'a> Canvas<'a> {
    pub fn clear(&mut self, c: Rgb) {
        let px_u32 = u32::from_le_bytes([c.2, c.1, c.0, 255]);
        // Fast aligned fill for clear background pass
        for chunk in self.buf.as_chunks_mut::<4>().0 {
            chunk.copy_from_slice(&px_u32.to_le_bytes());
        }
    }

    pub fn fill_rect_dip(&mut self, x0: f32, y0: f32, x1: f32, y1: f32, c: Rgb) {
        let ix0 = (x0 * self.scale).floor().max(0.0) as i32;
        let iy0 = (y0 * self.scale).floor().max(0.0) as i32;
        let ix1 = (x1 * self.scale).ceil().min(self.w as f32) as i32;
        let iy1 = (y1 * self.scale).ceil().min(self.h as f32) as i32;
        self.fill_rect_px(ix0, iy0, ix1, iy1, c);
    }

    fn fill_rect_px(&mut self, ix0: i32, iy0: i32, ix1: i32, iy1: i32, c: Rgb) {
        let x0 = ix0.max(0);
        let y0 = iy0.max(0);
        let x1 = ix1.min(self.w);
        let y1 = iy1.min(self.h);
        if x0 >= x1 || y0 >= y1 {
            return;
        }
        let px = [c.2, c.1, c.0, 255];
        for y in y0..y1 {
            let row = (y * self.w) as usize * 4;
            let start = row + (x0 as usize) * 4;
            let end = row + (x1 as usize) * 4;
            for cell in self.buf[start..end].as_chunks_mut::<4>().0 {
                cell.copy_from_slice(&px);
            }
        }
    }

    pub fn fill_rounded_rect(&mut self, x0: f32, y0: f32, x1: f32, y1: f32, r_dip: f32, c: Rgb) {
        let (px0, py0, px1, py1) = (
            x0 * self.scale,
            y0 * self.scale,
            x1 * self.scale,
            y1 * self.scale,
        );
        if px1 <= px0 || py1 <= py0 {
            return;
        }
        let r = (r_dip * self.scale)
            .min((px1 - px0) * 0.5)
            .min((py1 - py0) * 0.5);
        let (cx, cy) = ((px0 + px1) * 0.5, (py0 + py1) * 0.5);
        let (hx, hy) = ((px1 - px0) * 0.5 - r, (py1 - py0) * 0.5 - r);

        let ix0 = (px0.floor() as i32 - 1).max(0);
        let iy0 = (py0.floor() as i32 - 1).max(0);
        let ix1 = (px1.ceil() as i32 + 1).min(self.w);
        let iy1 = (py1.ceil() as i32 + 1).min(self.h);

        // Interior fast path: avoid `sqrt()` on all non-corner interior pixels!
        let core_x0 = (px0 + r + 1.0).ceil() as i32;
        let core_x1 = (px1 - r - 1.0).floor() as i32;
        let core_y0 = (py0 + 1.0).ceil() as i32;
        let core_y1 = (py1 - 1.0).floor() as i32;
        let band_y0 = (py0 + r + 1.0).ceil() as i32;
        let band_y1 = (py1 - r - 1.0).floor() as i32;

        if core_x0 < core_x1 && core_y0 < core_y1 {
            self.fill_rect_px(core_x0, core_y0, core_x1, core_y1, c);
        }
        if band_y0 < band_y1 {
            let left_x0 = (px0 + 1.0).ceil() as i32;
            let right_x1 = (px1 - 1.0).floor() as i32;
            if left_x0 < core_x0 {
                self.fill_rect_px(left_x0, band_y0, core_x0.min(right_x1), band_y1, c);
            }
            if core_x1 < right_x1 {
                self.fill_rect_px(core_x1.max(left_x0), band_y0, right_x1, band_y1, c);
            }
        }

        for y in iy0..iy1 {
            let in_mid_y = y >= band_y0 && y < band_y1;
            let dy = (y as f32 + 0.5 - cy).abs() - hy;
            let row = (y * self.w) as usize * 4;
            for x in ix0..ix1 {
                if in_mid_y && x >= (px0 + 1.0).ceil() as i32 && x < (px1 - 1.0).floor() as i32 {
                    continue;
                }
                if y >= core_y0 && y < core_y1 && x >= core_x0 && x < core_x1 {
                    continue;
                }
                let dx = (x as f32 + 0.5 - cx).abs() - hx;
                let dist =
                    (dx.max(0.0).powi(2) + dy.max(0.0).powi(2)).sqrt() + dx.max(dy).min(0.0) - r;
                let alpha = (0.5 - dist).clamp(0.0, 1.0);
                if alpha > 0.0 {
                    blend_pixel(&mut self.buf[row + (x as usize) * 4..], c, alpha);
                }
            }
        }
    }

    pub fn stroke_rounded_rect(&mut self, x0: f32, y0: f32, x1: f32, y1: f32, r_dip: f32, c: Rgb) {
        let (px0, py0, px1, py1) = (
            x0 * self.scale,
            y0 * self.scale,
            x1 * self.scale,
            y1 * self.scale,
        );
        let r = (r_dip * self.scale)
            .min((px1 - px0) * 0.5)
            .min((py1 - py0) * 0.5);
        let half_stroke = 0.5 * self.scale;
        let (cx, cy) = ((px0 + px1) * 0.5, (py0 + py1) * 0.5);
        let (hx, hy) = ((px1 - px0) * 0.5 - r, (py1 - py0) * 0.5 - r);

        let ix0 = (px0.floor() as i32 - 2).max(0);
        let iy0 = (py0.floor() as i32 - 2).max(0);
        let ix1 = (px1.ceil() as i32 + 2).min(self.w);
        let iy1 = (py1.ceil() as i32 + 2).min(self.h);

        let skip_x0 = (px0 + 3.0 * self.scale).ceil() as i32;
        let skip_x1 = (px1 - 3.0 * self.scale).floor() as i32;
        let skip_y0 = (py0 + 3.0 * self.scale).ceil() as i32;
        let skip_y1 = (py1 - 3.0 * self.scale).floor() as i32;

        for y in iy0..iy1 {
            let in_skip_y = y >= skip_y0 && y < skip_y1;
            let dy = (y as f32 + 0.5 - cy).abs() - hy;
            let row = (y * self.w) as usize * 4;
            for x in ix0..ix1 {
                if in_skip_y && x >= skip_x0 && x < skip_x1 {
                    continue;
                }
                let dx = (x as f32 + 0.5 - cx).abs() - hx;
                let dist =
                    (dx.max(0.0).powi(2) + dy.max(0.0).powi(2)).sqrt() + dx.max(dy).min(0.0) - r;
                let edge_dist = dist.abs() - half_stroke;
                let alpha = (0.5 - edge_dist).clamp(0.0, 1.0);
                if alpha > 0.0 {
                    blend_pixel(&mut self.buf[row + (x as usize) * 4..], c, alpha);
                }
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub fn draw_rgba_image(
        &mut self,
        x0_dip: f32,
        y0_dip: f32,
        w_dip: f32,
        h_dip: f32,
        src_w: u32,
        src_h: u32,
        rgba: &[u8],
    ) {
        if src_w == 0 || src_h == 0 || rgba.len() < (src_w as usize * src_h as usize * 4) {
            return;
        }
        let px0 = (x0_dip * self.scale).round() as i32;
        let py0 = (y0_dip * self.scale).round() as i32;
        let pw = (w_dip * self.scale).round().max(1.0) as i32;
        let ph = (h_dip * self.scale).round().max(1.0) as i32;

        let (x_start, y_start) = (px0.max(0), py0.max(0));
        let (x_end, y_end) = ((px0 + pw).min(self.w), (py0 + ph).min(self.h));

        // 1:1 exact pixel fast path (zero resampling blur for pre-sized Hi-DPI icons!)
        if src_w as i32 == pw && src_h as i32 == ph {
            for y in y_start..y_end {
                let sy = (y - py0) as usize;
                let row = (y * self.w) as usize * 4;
                for x in x_start..x_end {
                    let sx = (x - px0) as usize;
                    let si = (sy * src_w as usize + sx) * 4;
                    let a = rgba[si + 3] as f32 / 255.0;
                    if a > 0.0 {
                        blend_pixel(
                            &mut self.buf[row + (x as usize) * 4..],
                            Rgb(rgba[si], rgba[si + 1], rgba[si + 2]),
                            a,
                        );
                    }
                }
            }
            return;
        }

        let (swf, shf, pwf, phf) = (src_w as f32, src_h as f32, pw as f32, ph as f32);
        let (sx_step, sy_step) = (swf / pwf, shf / phf);
        if sx_step > 1.05 || sy_step > 1.05 {
            // Linear-light premultiplied box-area downsampling eliminates thumbnail shimmer & halos.
            for y in y_start..y_end {
                let fy0 = (y - py0) as f32 * sy_step;
                let fy1 = ((y - py0 + 1) as f32 * sy_step).min(shf);
                let iy0 = fy0.floor().max(0.0) as usize;
                let iy1 = (fy1.ceil().min(shf) as usize).max(iy0 + 1);
                let row = (y * self.w) as usize * 4;
                for x in x_start..x_end {
                    let fx0 = (x - px0) as f32 * sx_step;
                    let fx1 = ((x - px0 + 1) as f32 * sx_step).min(swf);
                    let ix0 = fx0.floor().max(0.0) as usize;
                    let ix1 = (fx1.ceil().min(swf) as usize).max(ix0 + 1);
                    let (mut lr, mut lg, mut lb, mut pa, mut wsum) = (0.0f32, 0.0, 0.0, 0.0, 0.0);
                    for sy in iy0..iy1 {
                        let wy = ((sy as f32 + 1.0).min(fy1) - (sy as f32).max(fy0)).max(0.0);
                        let srow = sy * src_w as usize;
                        for sx in ix0..ix1 {
                            let wx = ((sx as f32 + 1.0).min(fx1) - (sx as f32).max(fx0)).max(0.0);
                            let w = wx * wy;
                            let i = (srow + sx) * 4;
                            let aw = (rgba[i + 3] as f32 / 255.0) * w;
                            lr += srgb_to_linear(rgba[i]) * aw;
                            lg += srgb_to_linear(rgba[i + 1]) * aw;
                            lb += srgb_to_linear(rgba[i + 2]) * aw;
                            pa += aw;
                            wsum += w;
                        }
                    }
                    if wsum > 1e-6 {
                        let a = (pa / wsum).clamp(0.0, 1.0);
                        if a > 1e-4 {
                            let inv = 1.0 / pa;
                            blend_pixel(
                                &mut self.buf[row + (x as usize) * 4..],
                                Rgb(linear_to_srgb(lr * inv), linear_to_srgb(lg * inv), linear_to_srgb(lb * inv)),
                                a,
                            );
                        }
                    }
                }
            }
            return;
        }
        // Linear-light premultiplied bilinear upscaling
        for y in y_start..y_end {
            let fy = (((y - py0) as f32 + 0.5) * sy_step - 0.5).clamp(0.0, shf - 1.0);
            let y0 = fy.floor() as usize;
            let y1 = (y0 + 1).min(src_h as usize - 1);
            let ty = fy - y0 as f32;
            let row = (y * self.w) as usize * 4;
            for x in x_start..x_end {
                let fx = (((x - px0) as f32 + 0.5) * sx_step - 0.5).clamp(0.0, swf - 1.0);
                let x0 = fx.floor() as usize;
                let x1 = (x0 + 1).min(src_w as usize - 1);
                let tx = fx - x0 as f32;
                let sample = |sx: usize, sy: usize, w: f32| -> (f32, f32, f32, f32) {
                    let i = (sy * src_w as usize + sx) * 4;
                    let a = (rgba[i + 3] as f32 / 255.0) * w;
                    (srgb_to_linear(rgba[i]) * a, srgb_to_linear(rgba[i + 1]) * a, srgb_to_linear(rgba[i + 2]) * a, a)
                };
                let s00 = sample(x0, y0, (1.0 - tx) * (1.0 - ty));
                let s10 = sample(x1, y0, tx * (1.0 - ty));
                let s01 = sample(x0, y1, (1.0 - tx) * ty);
                let s11 = sample(x1, y1, tx * ty);
                let a = (s00.3 + s10.3 + s01.3 + s11.3).clamp(0.0, 1.0);
                if a > 1e-4 {
                    let inv = 1.0 / a;
                    blend_pixel(
                        &mut self.buf[row + (x as usize) * 4..],
                        Rgb(
                            linear_to_srgb((s00.0 + s10.0 + s01.0 + s11.0) * inv),
                            linear_to_srgb((s00.1 + s10.1 + s01.1 + s11.1) * inv),
                            linear_to_srgb((s00.2 + s10.2 + s01.2 + s11.2) * inv),
                        ),
                        a,
                    );
                }
            }
        }
    }
}

#[inline(always)]
fn blend_pixel(dst: &mut [u8], src: Rgb, alpha: f32) {
    blend_bgra_linear(dst, src, alpha);
}
