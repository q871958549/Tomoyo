#![cfg_attr(not(windows), allow(dead_code))]

//! Pixel diff, static-chrome detection, and full-overlap row-signature matching for `stitch.rs`.

#[derive(Clone, Copy)]
struct RowSig {
    bins: [u16; 16],
    edge: u16,
}

fn build_row_sigs(buf: &[u8], fw: u32, ax0: u32, ax1: u32, ay0: u32, ay1: u32) -> Vec<RowSig> {
    let act_w = ax1.saturating_sub(ax0).max(1);
    let dx_step = (act_w / 128).clamp(1, 3);
    let mut out = Vec::with_capacity((ay1 - ay0) as usize);
    for y in ay0..ay1 {
        let row = (y as usize) * (fw as usize) * 4;
        let mut sums = [0u32; 16];
        let mut cnts = [0u32; 16];
        let mut edge = 0u16;
        let mut prev_luma: Option<i32> = None;
        let mut x = ax0;
        while x < ax1 {
            let o = row + (x as usize) * 4;
            let s = buf[o] as i32 + buf[o + 1] as i32 + buf[o + 2] as i32;
            let b = (((x - ax0) * 16) / act_w).min(15) as usize;
            sums[b] += s as u32;
            cnts[b] += 1;
            if let Some(pl) = prev_luma && (s - pl).abs() > 36 {
                edge = edge.saturating_add(1);
            }
            prev_luma = Some(s);
            x += dx_step;
        }
        let mut bins = [0u16; 16];
        for i in 0..16 {
            bins[i] = if cnts[i] > 0 { (sums[i] / cnts[i]) as u16 } else { 0 };
        }
        out.push(RowSig { bins, edge });
    }
    out
}

pub(crate) fn find_vertical_delta(
    prev: &[u8], curr: &[u8], fw: u32, ax0: u32, ax1: u32, ay0: u32, ay1: u32,
) -> Option<(u32, f32, f32, f32)> {
    let act_h = ay1.saturating_sub(ay0);
    let max_delta = (act_h * 82 / 100).min(act_h.saturating_sub(32));
    if max_delta < 4 { return None; }

    let prev_sigs = build_row_sigs(prev, fw, ax0, ax1, ay0, ay1);
    let curr_sigs = build_row_sigs(curr, fw, ax0, ax1, ay0, ay1);
    let mut sig_scores: Vec<(u32, f32)> = Vec::with_capacity((max_delta - 3) as usize);

    for d in 4..=max_delta {
        let ov = (act_h - d) as usize;
        let r_step = if ov > 180 { 2 } else { 1 };
        let (mut num, mut den) = (0u64, 0u64);
        let mut r = 0usize;
        while r < ov {
            let (p, c) = (&prev_sigs[d as usize + r], &curr_sigs[r]);
            let w = if p.edge > 0 || c.edge > 0 { 4u64 } else { 1u64 };
            let mut bd = 0u32;
            for i in 0..16 { bd += p.bins[i].abs_diff(c.bins[i]) as u32; }
            num += w * (bd as u64 + p.edge.abs_diff(c.edge) as u64 * 12);
            den += w;
            r += r_step;
        }
        sig_scores.push((d, num as f32 / den.max(1) as f32));
    }

    sig_scores.sort_by(|a, b| a.1.total_cmp(&b.1));
    let mut seeds: Vec<u32> = Vec::with_capacity(6);
    for &(d, _) in &sig_scores {
        if seeds.iter().all(|&s| s.abs_diff(d) >= 6) {
            seeds.push(d);
            if seeds.len() >= 6 { break; }
        }
    }

    let (mut best_d, mut best_sad) = (0u32, f32::MAX);
    let mut refined: Vec<(u32, f32)> = Vec::with_capacity(seeds.len() * 7);
    for seed in seeds {
        let lo = seed.saturating_sub(3).max(4);
        let hi = (seed + 3).min(max_delta);
        for d in lo..=hi {
            let trim = 2u32.min((act_h - d) / 8);
            let ov_h = (act_h - d).saturating_sub(trim * 2).max(12);
            let s = sad_v(prev, fw, ay0 + d + trim, curr, fw, ay0 + trim, ov_h, ax0, ax1, 2);
            refined.push((d, s));
            if s < best_sad { best_sad = s; best_d = d; }
        }
    }
    if best_d == 0 { return None; }

    let trim = 2u32.min((act_h - best_d) / 8);
    let ov_h = (act_h - best_d).saturating_sub(trim * 2).max(12);
    let full_best = sad_v(prev, fw, ay0 + best_d + trim, curr, fw, ay0 + trim, ov_h, ax0, ax1, 1);
    let full_zero = sad_v(prev, fw, ay0 + trim, curr, fw, ay0 + trim, ov_h, ax0, ax1, 1);
    let mut second_sad = refined.iter().filter(|&&(d, _)| d.abs_diff(best_d) >= 10).map(|&(_, s)| s).fold(f32::MAX, f32::min);
    if !second_sad.is_finite()
        && let Some(&(alt_d, _)) = sig_scores.iter().find(|&&(d, _)| d.abs_diff(best_d) >= 10)
    {
        let at = 2u32.min((act_h - alt_d) / 8);
        let aov = (act_h - alt_d).saturating_sub(at * 2).max(12);
        second_sad = sad_v(prev, fw, ay0 + alt_d + at, curr, fw, ay0 + at, aov, ax0, ax1, 2);
    }
    Some((best_d, full_best, second_sad, full_zero))
}

pub(crate) fn search_best_1d(lo: u32, hi: u32, mut eval: impl FnMut(u32, u32) -> f32) -> (u32, f32, f32) {
    let mut scores = Vec::with_capacity(((hi - lo) / 2 + 2) as usize);
    let mut p = lo;
    while p <= hi { scores.push((p, eval(p, 3))); p += 2; }
    let coarse = scores.iter().min_by(|a, b| a.1.total_cmp(&b.1)).map(|&(x, _)| x).unwrap_or(lo);
    let (mut best_p, mut best_s) = (coarse, f32::MAX);
    for fp in coarse.saturating_sub(3).max(lo)..=(coarse + 3).min(hi) {
        let s = eval(fp, 1);
        if s < best_s { best_s = s; best_p = fp; }
    }
    let second = scores.iter().filter(|&&(x, _)| x.abs_diff(best_p) >= 14).map(|&(_, s)| s).fold(f32::MAX, f32::min);
    (best_p, best_s, second)
}

pub fn frame_changed_ratio(a: &[u8], b: &[u8], w: u32, h: u32) -> f32 {
    let n_bytes = (w as usize) * (h as usize) * 4;
    if a.len() < n_bytes || b.len() < n_bytes { return 1.0; }
    let (mut chg, mut total, mut y) = (0u64, 0u64, 0u32);
    while y < h {
        let row = (y as usize) * (w as usize) * 4;
        let mut x = 0u32;
        while x < w {
            let o = row + (x as usize) * 4;
            let d = (a[o] as i32 - b[o] as i32).unsigned_abs()
                + (a[o + 1] as i32 - b[o + 1] as i32).unsigned_abs()
                + (a[o + 2] as i32 - b[o + 2] as i32).unsigned_abs();
            if d > 12 { chg += 1; }
            total += 1;
            x += 4;
        }
        y += 4;
    }
    if total == 0 { 0.0 } else { chg as f32 / total as f32 }
}

pub(crate) fn detect_active_rect(a: &[u8], b: &[u8], w: u32, h: u32, vertical: bool) -> Option<(u32, u32, u32, u32)> {
    let sb_r = if vertical { w.saturating_sub(26).max(w * 4 / 5) } else { w };
    let sb_b = if !vertical { h.saturating_sub(26).max(h * 4 / 5) } else { h };
    let mut row_ch = vec![false; h as usize];
    for y in 0..sb_b {
        let row = (y as usize) * (w as usize) * 4;
        let (mut diff, mut x) = (0u32, 1u32);
        while x < sb_r {
            let o = row + (x as usize) * 4;
            if (a[o] as i32 - b[o] as i32).unsigned_abs() + (a[o + 1] as i32 - b[o + 1] as i32).unsigned_abs() + (a[o + 2] as i32 - b[o + 2] as i32).unsigned_abs() > 12 {
                diff += 1;
                if diff >= 2 { row_ch[y as usize] = true; break; }
            }
            x += 2;
        }
    }
    let y0 = row_ch.iter().position(|&v| v)? as u32;
    let y1 = (row_ch.iter().rposition(|&v| v)? as u32) + 1;
    if y1.saturating_sub(y0) < 20 { return None; }

    let mut col_ch = vec![false; sb_r as usize];
    for x in 0..sb_r {
        let (mut diff, mut y) = (0u32, y0);
        while y < y1 {
            let o = ((y as usize) * (w as usize) + (x as usize)) * 4;
            if (a[o] as i32 - b[o] as i32).unsigned_abs() + (a[o + 1] as i32 - b[o + 1] as i32).unsigned_abs() + (a[o + 2] as i32 - b[o + 2] as i32).unsigned_abs() > 12 {
                diff += 1;
                if diff >= 2 { col_ch[x as usize] = true; break; }
            }
            y += 2;
        }
    }
    let x0 = col_ch.iter().position(|&v| v)? as u32;
    let x1 = (col_ch.iter().rposition(|&v| v)? as u32) + 1;
    if x1.saturating_sub(x0) < 20 { return None; }
    Some((x0, x1, y0, y1))
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn band_has_chrome(
    buf: &[u8], w: u32, h: u32, y0: u32, y1: u32, x0: u32, x1: u32, body_y0: u32, body_y1: u32,
) -> bool {
    let iy0 = y0.min(h);
    let iy1 = y1.saturating_sub(2).min(h);
    let ix0 = x0.min(w);
    let ix1 = x1.saturating_sub(1).min(w);
    if iy1 <= iy0 + 1 || ix1 <= ix0 + 1 { return false; }
    let (mut gsum, mut cnt) = (0u64, 0u64);
    let mut y = iy0;
    while y + 1 < iy1 {
        let (r0, r1) = ((y as usize) * (w as usize) * 4, ((y + 1) as usize) * (w as usize) * 4);
        let mut x = ix0;
        while x + 1 < ix1 {
            let ox = (x as usize) * 4;
            let o = r0 + ox;
            gsum += (buf[o] as i32 - buf[o + 4] as i32).unsigned_abs() as u64
                + (buf[o + 1] as i32 - buf[o + 5] as i32).unsigned_abs() as u64
                + (buf[o + 2] as i32 - buf[o + 6] as i32).unsigned_abs() as u64
                + (buf[o] as i32 - buf[r1 + ox] as i32).unsigned_abs() as u64;
            cnt += 1;
            x += 2;
        }
        y += 2;
    }
    if cnt > 0 && (gsum as f32 / cnt as f32) >= 1.2 {
        return true;
    }
    if body_y1 > body_y0 + 4 && ix1 > ix0 + 4 {
        let bx = (((ix0 + ix1) / 2) as usize) * 4;
        let bo = ((iy0 + iy1) / 2) as usize * (w as usize) * 4 + bx;
        let mut diff_cnt = 0u32;
        for step in 1..=3 {
            let sy = body_y0 + (body_y1 - body_y0) * step / 4;
            let mo = (sy as usize) * (w as usize) * 4 + bx;
            let cd = (buf[bo] as i32 - buf[mo] as i32).unsigned_abs()
                + (buf[bo + 1] as i32 - buf[mo + 1] as i32).unsigned_abs()
                + (buf[bo + 2] as i32 - buf[mo + 2] as i32).unsigned_abs();
            if cd > 12 { diff_cnt += 1; }
        }
        if diff_cnt >= 2 { return true; }
    }
    false
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn build_clean_sidebar_row(
    first: &[u8], fw: u32, ay0: u32, ay1: u32, ax0: u32, ax1: u32, fixed_left: bool, fixed_right: bool,
) -> Vec<u8> {
    let stride = (fw as usize) * 4;
    if !fixed_left && !fixed_right { return Vec::new(); }
    let (sx0, sx1) = if fixed_left { (4, ax0.saturating_sub(4)) } else { (ax1 + 4, fw.saturating_sub(4)) };
    let (mut best_y, mut best_grad) = (ay0, u64::MAX);
    for y in ay0..ay1 {
        let row = (y as usize) * stride;
        let mut g = 0u64;
        for x in sx0..sx1 {
            let o = row + (x as usize) * 4;
            g += (first[o] as i32 - first[o + 4] as i32).unsigned_abs() as u64
                + (first[o + 1] as i32 - first[o + 5] as i32).unsigned_abs() as u64
                + (first[o + 2] as i32 - first[o + 6] as i32).unsigned_abs() as u64;
        }
        if g < best_grad { best_grad = g; best_y = y; }
    }
    first[(best_y as usize) * stride..(best_y as usize + 1) * stride].to_vec()
}

#[allow(clippy::too_many_arguments)]
fn sad_v(a: &[u8], aw: u32, ay: u32, b: &[u8], bw: u32, by: u32, sh: u32, x0: u32, x1: u32, step: u32) -> f32 {
    let (mut sum, mut n, mut r, st) = (0u64, 0u64, 0u32, step.max(1));
    while r < sh {
        let (ar, br) = (((ay + r) as usize) * (aw as usize) * 4, ((by + r) as usize) * (bw as usize) * 4);
        let mut x = x0;
        while x < x1 {
            let (ao, bo) = (ar + (x as usize) * 4, br + (x as usize) * 4);
            sum += (a[ao] as i32 - b[bo] as i32).unsigned_abs() as u64
                + (a[ao + 1] as i32 - b[bo + 1] as i32).unsigned_abs() as u64
                + (a[ao + 2] as i32 - b[bo + 2] as i32).unsigned_abs() as u64;
            n += 3; x += st;
        }
        r += st;
    }
    if n == 0 { 255.0 } else { sum as f32 / n as f32 }
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn sad_h(a: &[u8], aw: u32, ax: u32, b: &[u8], bw: u32, bx: u32, sw: u32, y0: u32, y1: u32, step: u32) -> f32 {
    let (mut sum, mut n, mut y, st) = (0u64, 0u64, y0, step.max(1));
    while y < y1 {
        let (ar, br) = ((y as usize) * (aw as usize) * 4, (y as usize) * (bw as usize) * 4);
        let mut c = 0;
        while c < sw {
            let (ao, bo) = (ar + ((ax + c) as usize) * 4, br + ((bx + c) as usize) * 4);
            sum += (a[ao] as i32 - b[bo] as i32).unsigned_abs() as u64
                + (a[ao + 1] as i32 - b[bo + 1] as i32).unsigned_abs() as u64
                + (a[ao + 2] as i32 - b[bo + 2] as i32).unsigned_abs() as u64;
            n += 3; c += st;
        }
        y += st;
    }
    if n == 0 { 255.0 } else { sum as f32 / n as f32 }
}
