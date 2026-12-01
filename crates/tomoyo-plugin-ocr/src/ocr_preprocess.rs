#![cfg_attr(not(windows), allow(dead_code))]

//! Pure-Rust adaptive upscaling, glyph-height estimation, ClearType 3x RGB subpixel decoding,
//! centered green-channel extraction, directional high-contrast normalization, and border removal.

/// Returns `(scaled_w, scaled_h, pad_px, needs_transform)` respecting `max_dim` after padding.
pub fn compute_ocr_layout(src_w: u32, src_h: u32, max_dim: u32, raw_mode: bool) -> (u32, u32, u32, bool) {
    if src_w == 0 || src_h == 0 || max_dim == 0 {
        return (src_w, src_h, 0, false);
    }
    let (max_side, min_side) = (src_w.max(src_h), src_w.min(src_h));
    if max_side > max_dim {
        let scale = max_dim as f64 / max_side as f64;
        return (((src_w as f64 * scale).round() as u32).max(1), ((src_h as f64 * scale).round() as u32).max(1), 0, true);
    }
    if raw_mode {
        return (src_w, src_h, 0, false);
    }
    let pad = if min_side <= 360 { 48 } else { 24 };
    let avail = max_dim.saturating_sub(pad * 2).max(256);
    let desired = if min_side <= 96 || max_side <= 440 { 4.0 }
        else if min_side <= 220 || max_side <= 900 { 3.0 }
        else if max_side <= 1600 { 2.0 }
        else if max_dim >= 2600 && max_side <= 2200 { 1.5 }
        else { 1.0 };
    let scale = (avail as f64 / max_side as f64).min(desired);
    if scale >= 1.15 {
        (((src_w as f64 * scale).round() as u32).min(avail).max(1), ((src_h as f64 * scale).round() as u32).min(avail).max(1), pad, true)
    } else {
        (src_w, src_h, if max_side + pad * 2 <= max_dim { pad } else { 0 }, false)
    }
}

fn dir_diff(a: u8, b: u8, is_dark: bool) -> u8 {
    if is_dark { a.saturating_sub(b) } else { b.saturating_sub(a) }
}

fn bg_is_dark(bg: (u8, u8, u8)) -> bool {
    (bg.0 as u32 * 3 + bg.1 as u32 * 6 + bg.2 as u32) / 10 < 128
}

/// Estimates primary text line height in pixels by scanning horizontal foreground bands.
pub fn estimate_glyph_height_px(bgra: &[u8], w: u32, h: u32, bg: (u8, u8, u8)) -> Option<u32> {
    if w < 8 || h < 8 || bgra.len() < (w as usize) * (h as usize) * 4 {
        return None;
    }
    let (uw, uh, is_dark) = (w as usize, h as usize, bg_is_dark(bg));
    let step_x = (uw / 180).max(1);
    let min_cols = ((uw / step_x) / 25).max(3);
    let (mut bands, mut run) = (Vec::new(), 0u32);
    for y in 0..uh {
        let fg = (0..uw).step_by(step_x).filter(|&x| {
            let o = (y * uw + x) * 4;
            dir_diff(bgra[o + 2], bg.0, is_dark).max(dir_diff(bgra[o + 1], bg.1, is_dark)).max(dir_diff(bgra[o], bg.2, is_dark)) >= 32
        }).count();
        if fg >= min_cols {
            run += 1;
        } else {
            if (6..=h.saturating_sub(1)).contains(&run) { bands.push(run); }
            run = 0;
        }
    }
    if run >= 6 && (run < h || bands.is_empty()) { bands.push(run.min(h)); }
    if bands.is_empty() { return None; }
    bands.sort_unstable();
    Some(bands[bands.len() / 2])
}

/// Computes target `(scaled_w, scaled_h, pad)` aimed at WinRT's ~32px optimal glyph height.
pub fn compute_adaptive_scale(src_w: u32, src_h: u32, max_dim: u32, glyph_h: Option<u32>) -> (u32, u32, u32) {
    let (min_side, max_side) = (src_w.min(src_h), src_w.max(src_h).max(1));
    let pad = if min_side <= 360 { 48 } else { 24 };
    let avail = max_dim.saturating_sub(pad * 2).max(256);
    let desired = match glyph_h {
        Some(gh) if gh >= 16 => (32.0 / gh as f64).clamp(1.25, 2.5),
        Some(gh) if gh >= 6 => (32.0 / gh as f64).clamp(1.6, 3.2),
        _ => if min_side <= 96 { 2.4 } else if max_side <= 900 { 2.0 } else { 1.4 },
    };
    let scale = (avail as f64 / max_side as f64).min(desired).max(1.0);
    (((src_w as f64 * scale).round() as u32).min(avail).max(1), ((src_h as f64 * scale).round() as u32).min(avail).max(1), pad)
}

/// Estimates dominant canvas background RGB via 4-bit quantized histogram (works on light & dark UI).
pub fn estimate_bg_rgb(bgra: &[u8], w: u32, h: u32) -> (u8, u8, u8) {
    if bgra.len() < 4 || w == 0 || h == 0 {
        return (255, 255, 255);
    }
    let mut counts = vec![0u32; 4096];
    let mut sums = vec![(0u64, 0u64, 0u64); 4096];
    let (step_x, step_y) = ((w / 96).max(1) as usize, (h / 96).max(1) as usize);
    let (uw, uh) = (w as usize, h as usize);
    for y in (0..uh).step_by(step_y) {
        for x in (0..uw).step_by(step_x) {
            let o = (y * uw + x) * 4;
            let (b, g, r) = (bgra[o], bgra[o + 1], bgra[o + 2]);
            let key = (((r as usize) >> 4) << 8) | (((g as usize) >> 4) << 4) | ((b as usize) >> 4);
            counts[key] += 1;
            sums[key].0 += r as u64;
            sums[key].1 += g as u64;
            sums[key].2 += b as u64;
        }
    }
    let best = counts.iter().enumerate().max_by_key(|&(_, &c)| c).map(|(i, _)| i).unwrap_or(4095);
    let c = counts[best].max(1) as u64;
    ((sums[best].0 / c) as u8, (sums[best].1 / c) as u8, (sums[best].2 / c) as u8)
}

/// Pads a BGRA buffer uniformly on all 4 sides with `bg_rgb` so edge-hugging lines are never clipped.
pub fn pad_bgra(src: &[u8], w: u32, h: u32, pad: u32, bg: (u8, u8, u8)) -> (u32, u32, Vec<u8>) {
    if pad == 0 {
        return (w, h, src.to_vec());
    }
    let (nw, nh) = (w + pad * 2, h + pad * 2);
    let mut out = vec![0u8; (nw as usize) * (nh as usize) * 4];
    for px in out.as_chunks_mut::<4>().0 { px.copy_from_slice(&[bg.2, bg.1, bg.0, 255]); }
    let (row_bytes, dst_stride, pad_bytes) = ((w as usize) * 4, (nw as usize) * 4, (pad as usize) * 4);
    for y in 0..(h as usize) {
        let (s, d) = (y * row_bytes, (y + pad as usize) * dst_stride + pad_bytes);
        out[d..d + row_bytes].copy_from_slice(&src[s..s + row_bytes]);
    }
    (nw, nh, out)
}

fn percentile_hi(hist: &[u32; 256], n: usize, pct: f64) -> u32 {
    let target = ((n as f64) * pct) as u32;
    let mut acc = 0u32;
    for (v, &cnt) in hist.iter().enumerate() {
        acc += cnt;
        if acc >= target { return (v as u32).max(48); }
    }
    180
}

fn pack_gray_padded(gray: &[u8], w: usize, h: usize, pad: u32) -> (u32, u32, Vec<u8>) {
    let (nw, nh, upad) = (w + (pad as usize) * 2, h + (pad as usize) * 2, pad as usize);
    let mut out = vec![255u8; nw * nh * 4];
    for y in 0..h {
        for x in 0..w {
            let v = gray[y * w + x];
            let o = ((y + upad) * nw + (x + upad)) * 4;
            out[o..o + 3].copy_from_slice(&[v, v, v]);
        }
    }
    (nw as u32, nh as u32, out)
}

/// Converts colored or dark-mode UI text into crisp black-on-white via polarity-aware background
/// distance, suppresses thin UI border lines, sharpens, and pads with pure white.
pub fn build_high_contrast_bgra(src: &[u8], w: u32, h: u32, pad: u32, bg: (u8, u8, u8)) -> (u32, u32, Vec<u8>) {
    let n = (w as usize) * (h as usize);
    let bg_luma = (bg.0 as u32 * 3 + bg.1 as u32 * 6 + bg.2 as u32) / 10;
    let is_dark = bg_luma < 128;
    let (mut ink, mut hist) = (vec![0u8; n], [0u32; 256]);

    for (i, px) in src.as_chunks::<4>().0.iter().take(n).enumerate() {
        let (dr, dg, db) = (dir_diff(px[2], bg.0, is_dark) as u32, dir_diff(px[1], bg.1, is_dark) as u32, dir_diff(px[0], bg.2, is_dark) as u32);
        let (d_max, d_min, d_luma) = (dr.max(dg).max(db), dr.min(dg).min(db), (dr * 3 + dg * 6 + db) / 10);
        let v = if !is_dark && bg_luma >= 160 && d_luma < 140 && d_max - d_min > 36 {
            ((d_luma * 3 + d_max) / 4).min(255) as u8
        } else {
            ((d_max * 3 + d_luma) / 4).min(255) as u8
        };
        ink[i] = v;
        hist[v as usize] += 1;
    }

    let span = percentile_hi(&hist, n, 0.985).saturating_sub(12).max(1);
    let mut gray: Vec<u8> = ink.iter().map(|&iv| {
        let norm = (((iv.saturating_sub(12) as u32) * 255) / span).min(255) as f32 / 255.0;
        255 - (norm.powf(0.84) * 255.0).clamp(0.0, 255.0) as u8
    }).collect();

    suppress_thin_ui_borders(&mut gray, w as usize, h as usize);
    let sharp = unsharp_gray(&gray, w as usize, h as usize);
    pack_gray_padded(&sharp, w as usize, h as usize, pad)
}

/// Extracts the phase-centered green channel aligned to background polarity and resizes via 4-tap
/// Catmull-Rom cubic interpolation to `dst_w x dst_h`, avoiding RGB subpixel phase halos on tinted UI.
pub fn build_green_channel_bgra(
    src: &[u8], w: u32, h: u32, dst_w: u32, dst_h: u32, pad: u32, bg: (u8, u8, u8),
) -> (u32, u32, Vec<u8>) {
    let (n, is_dark) = ((w as usize) * (h as usize), bg_is_dark(bg));
    let (mut deltas, mut hist) = (vec![0u8; n], [0u32; 256]);
    for (i, px) in src.as_chunks::<4>().0.iter().take(n).enumerate() {
        let d = dir_diff(px[1], bg.1, is_dark);
        deltas[i] = d;
        hist[d as usize] += 1;
    }
    let span = percentile_hi(&hist, n, 0.985).saturating_sub(4).max(40) as f32;
    let gray: Vec<u8> = deltas.iter().map(|&d| {
        let ink = (d.saturating_sub(4) as f32 / span).clamp(0.0, 1.0).powf(1.10);
        (255.0 - ink * 255.0).round().clamp(0.0, 255.0) as u8
    }).collect();
    let mut scaled = resize_gray_cubic(&gray, w as usize, h as usize, dst_w as usize, dst_h as usize);
    suppress_thin_ui_borders(&mut scaled, dst_w as usize, dst_h as usize);
    pack_gray_padded(&scaled, dst_w as usize, dst_h as usize, pad)
}

fn suppress_thin_ui_borders(gray: &mut [u8], w: usize, h: usize) {
    if w < 32 || h < 20 { return; }
    let max_bar = ((h.min(w)) / 14).clamp(4, 12);
    let mut y = 0;
    while y < h {
        if gray[y * w..(y + 1) * w].iter().filter(|&&v| v < 195).count() * 100 < w * 68 { y += 1; continue; }
        let start = y;
        while y < h && gray[y * w..(y + 1) * w].iter().filter(|&&v| v < 195).count() * 100 >= w * 68 { y += 1; }
        if y - start <= max_bar { gray[start * w..y * w].fill(255); }
    }
    let dark_cols: Vec<bool> = (0..w).map(|x| (0..h).filter(|&r| gray[r * w + x] < 195).count() * 100 >= h * 65).collect();
    let mut x = 0;
    while x < w {
        if !dark_cols[x] { x += 1; continue; }
        let start = x;
        while x < w && dark_cols[x] { x += 1; }
        if x - start <= max_bar {
            for r in 0..h { gray[r * w + start..r * w + x].fill(255); }
        }
    }
}

fn unsharp_gray(src: &[u8], w: usize, h: usize) -> Vec<u8> {
    if w < 3 || h < 3 { return src.to_vec(); }
    let mut out = src.to_vec();
    for y in 1..(h - 1) {
        for x in 1..(w - 1) {
            let idx = y * w + x;
            let c = src[idx] as i32;
            let blur = (src[idx - w - 1] as i32 + src[idx - w] as i32 * 2 + src[idx - w + 1] as i32
                + src[idx - 1] as i32 * 2 + c * 4 + src[idx + 1] as i32 * 2
                + src[idx + w - 1] as i32 + src[idx + w] as i32 * 2 + src[idx + w + 1] as i32) / 16;
            out[idx] = (c + ((c - blur) * 50) / 100).clamp(0, 255) as u8;
        }
    }
    out
}

fn cubic_taps(pos: usize, ratio: f32, lim: usize) -> ([usize; 4], [f32; 4], f32) {
    let f = (pos as f32 + 0.5) * ratio - 0.5;
    let i = f.floor() as isize;
    let w = [-1isize, 0, 1, 2].map(|k| {
        let a = (f - (i + k) as f32).abs();
        if a <= 1.0 { 1.5 * a * a * a - 2.5 * a * a + 1.0 }
        else if a < 2.0 { -0.5 * a * a * a + 2.5 * a * a - 4.0 * a + 2.0 }
        else { 0.0 }
    });
    let idx = [-1isize, 0, 1, 2].map(|k| (i + k).clamp(0, lim as isize - 1) as usize);
    (idx, w, w.iter().sum())
}

fn resize_gray_cubic(src: &[u8], w: usize, h: usize, nw: usize, nh: usize) -> Vec<u8> {
    if w == 0 || h == 0 || nw == 0 || nh == 0 { return Vec::new(); }
    let horiz = if nw == w {
        src.to_vec()
    } else {
        let mut buf = vec![255u8; nw * h];
        let sx = w as f32 / nw as f32;
        for x in 0..nw {
            let (cols, wt, wsum) = cubic_taps(x, sx, w);
            for y in 0..h {
                let s: f32 = (0..4).map(|k| src[y * w + cols[k]] as f32 * wt[k]).sum();
                buf[y * nw + x] = (s / wsum).round().clamp(0.0, 255.0) as u8;
            }
        }
        buf
    };
    if nh == h { return horiz; }
    let mut out = vec![255u8; nw * nh];
    let sy = h as f32 / nh as f32;
    for y in 0..nh {
        let (rows, wt, wsum) = cubic_taps(y, sy, h);
        for x in 0..nw {
            let s: f32 = (0..4).map(|k| horiz[rows[k] * nw + x] as f32 * wt[k]).sum();
            out[y * nw + x] = (s / wsum).round().clamp(0.0, 255.0) as u8;
        }
    }
    out
}

/// Background-normalized ClearType 3x RGB subpixel decoding + vertical Catmull-Rom 3x upscale.
/// Normalizes each RGB channel against `bg` first so tinted backgrounds become pure flat white (255).
pub fn build_cleartype_subpixel_bgra(src: &[u8], w: u32, h: u32, pad: u32, bg: (u8, u8, u8)) -> (u32, u32, Vec<u8>) {
    let (uw, uh, is_dark) = (w as usize, h as usize, bg_is_dark(bg));
    let (sw, n) = (uw * 3, uw * uh);
    let (mut hists, mut deltas) = ([[0u32; 256]; 3], vec![[0u8; 3]; n]);
    for (i, px) in src.as_chunks::<4>().0.iter().take(n).enumerate() {
        let d = [dir_diff(px[2], bg.0, is_dark), dir_diff(px[1], bg.1, is_dark), dir_diff(px[0], bg.2, is_dark)];
        deltas[i] = d;
        for ch in 0..3 { hists[ch][d[ch] as usize] += 1; }
    }
    let spans = [0, 1, 2].map(|ch| percentile_hi(&hists[ch], n, 0.985).saturating_sub(4).max(40) as f32);
    let (mut sub, mut row_raw) = (vec![255u8; sw * uh], vec![255u8; sw]);
    for y in 0..uh {
        for x in 0..uw {
            for ch in 0..3 {
                let ink = (deltas[y * uw + x][ch].saturating_sub(4) as f32 / spans[ch]).clamp(0.0, 1.0).powf(1.15);
                row_raw[x * 3 + ch] = ((1.0 - ink) * 255.0).round().clamp(0.0, 255.0) as u8;
            }
        }
        for x in 0..sw {
            let (l, c, r) = (row_raw[x.saturating_sub(1)] as u16, row_raw[x] as u16, row_raw[(x + 1).min(sw - 1)] as u16);
            sub[y * sw + x] = ((l + 4 * c + r + 3) / 6) as u8;
        }
    }
    let mut gray = resize_gray_cubic(&sub, sw, uh, sw, uh * 3);
    suppress_thin_ui_borders(&mut gray, sw, uh * 3);
    pack_gray_padded(&gray, sw, uh * 3, pad)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scales_tiny_ui_crops_up_to_4x_with_quiet_padding() {
        let (w, h, pad, scaled) = compute_ocr_layout(305, 57, 2600, false);
        assert!(scaled);
        assert_eq!((w, h, pad), (1220, 228, 48));
        assert!(w + pad * 2 <= 2600 && h + pad * 2 <= 2600);
    }

    #[test]
    fn cleartype_subpixel_preserves_horizontal_resolution_and_eliminates_tinted_stripes() {
        let (w, h) = (12u32, 6u32);
        let mut bgra = vec![255u8; (w * h * 4) as usize];
        for y in 1..5 {
            let o = (y * w as usize + 4) * 4;
            bgra[o] = 20; bgra[o + 1] = 250; bgra[o + 2] = 20;
        }
        let (nw, nh, out) = build_cleartype_subpixel_bgra(&bgra, w, h, 8, (255, 255, 255));
        assert_eq!((nw, nh), (12 * 3 + 16, 6 * 3 + 16));
        let row = (8 + 7) * nw as usize + 8;
        let (sub_r, sub_g, sub_b) = (out[(row + 12) * 4], out[(row + 13) * 4], out[(row + 14) * 4]);
        assert!(sub_g > sub_r && sub_g > sub_b);

        let mut mint = vec![0u8; (w * h * 4) as usize];
        for px in mint.as_chunks_mut::<4>().0 { px.copy_from_slice(&[212, 234, 173, 255]); }
        let (_, _, mout) = build_cleartype_subpixel_bgra(&mint, w, h, 4, (173, 234, 212));
        assert!(mout.as_chunks::<4>().0.iter().all(|px| px[0] == 255 && px[1] == 255 && px[2] == 255));
    }

    #[test]
    fn green_channel_and_high_contrast_extract_glyphs_without_white_border_artifacts() {
        let (w, h, bg) = (100u32, 40u32, (173u8, 234u8, 212u8));
        let mut bgra = vec![0u8; (w * h * 4) as usize];
        for px in bgra.as_chunks_mut::<4>().0 { px.copy_from_slice(&[bg.2, bg.1, bg.0, 255]); }
        for x in 0..w as usize { bgra[x * 4..x * 4 + 4].copy_from_slice(&[255, 255, 255, 255]); }
        for y in 12..32 {
            for x in 40..44 { bgra[(y * w as usize + x) * 4..((y * w as usize + x) * 4) + 4].copy_from_slice(&[80, 120, 40, 255]); }
        }
        assert_eq!(estimate_glyph_height_px(&bgra, w, h, bg), Some(20));
        let (gw, gh, gout) = build_green_channel_bgra(&bgra, w, h, 160, 64, 8, bg);
        assert_eq!((gw, gh), (176, 80));
        assert_eq!(gout[(8 * gw as usize + 8) * 4], 255);
        assert!(gout[((8 + 32) * gw as usize + 8 + 67) * 4] < 80);
    }
}
