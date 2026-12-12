#![cfg_attr(not(windows), allow(dead_code))]

//! Pixel diff, luminance detection, static-chrome detection, and full-overlap 16-bin
//! row/column signature matching for vertical & horizontal `stitch.rs`.

#[derive(Clone, Copy)]
struct LineSig {
    bins: [u16; 16],
    edge: u16,
}

fn build_row_sigs(buf: &[u8], fw: u32, ax0: u32, ax1: u32, ay0: u32, ay1: u32) -> Vec<LineSig> {
    let act_w = ax1.saturating_sub(ax0).max(1);
    let dx_step = (act_w / 128).clamp(1, 3);
    let mut out = Vec::with_capacity((ay1 - ay0) as usize);
    for y in ay0..ay1 {
        let row = (y as usize) * (fw as usize) * 4;
        let (mut sums, mut cnts, mut edge, mut prev_luma) = ([0u32; 16], [0u32; 16], 0u16, None::<i32>);
        let mut x = ax0;
        while x < ax1 {
            let o = row + (x as usize) * 4;
            let s = buf[o] as i32 + buf[o + 1] as i32 + buf[o + 2] as i32;
            let b = (((x - ax0) * 16) / act_w).min(15) as usize;
            sums[b] += s as u32;
            cnts[b] += 1;
            if let Some(pl) = prev_luma && (s - pl).abs() > 36 { edge = edge.saturating_add(1); }
            prev_luma = Some(s);
            x += dx_step;
        }
        let mut bins = [0u16; 16];
        for i in 0..16 { if let Some(v) = sums[i].checked_div(cnts[i]) { bins[i] = v as u16; } }
        out.push(LineSig { bins, edge });
    }
    out
}

fn build_col_sigs(buf: &[u8], fw: u32, ax0: u32, ax1: u32, ay0: u32, ay1: u32) -> Vec<LineSig> {
    let act_h = ay1.saturating_sub(ay0).max(1);
    let dy_step = (act_h / 128).clamp(1, 3);
    let mut out = Vec::with_capacity((ax1 - ax0) as usize);
    for x in ax0..ax1 {
        let (mut sums, mut cnts, mut edge, mut prev_luma) = ([0u32; 16], [0u32; 16], 0u16, None::<i32>);
        let mut y = ay0;
        while y < ay1 {
            let o = ((y as usize) * (fw as usize) + (x as usize)) * 4;
            let s = buf[o] as i32 + buf[o + 1] as i32 + buf[o + 2] as i32;
            let b = (((y - ay0) * 16) / act_h).min(15) as usize;
            sums[b] += s as u32;
            cnts[b] += 1;
            if let Some(pl) = prev_luma && (s - pl).abs() > 36 { edge = edge.saturating_add(1); }
            prev_luma = Some(s);
            y += dy_step;
        }
        let mut bins = [0u16; 16];
        for i in 0..16 { if let Some(v) = sums[i].checked_div(cnts[i]) { bins[i] = v as u16; } }
        out.push(LineSig { bins, edge });
    }
    out
}

fn find_axis_delta(
    prev_sigs: &[LineSig], curr_sigs: &[LineSig], act_ext: u32, eval_sad: impl Fn(u32, u32, bool) -> f32,
) -> Option<(u32, f32, f32, f32)> {
    let max_delta = (act_ext * 82 / 100).min(act_ext.saturating_sub(32));
    if max_delta < 4 || prev_sigs.len() < act_ext as usize || curr_sigs.len() < act_ext as usize {
        return None;
    }
    let mut sig_scores: Vec<(u32, f32)> = Vec::with_capacity(max_delta as usize);
    for d in 1..=max_delta {
        let ov = (act_ext - d) as usize;
        let step = if ov > 180 { 2 } else { 1 };
        let (mut num, mut den, mut r) = (0u64, 0u64, 0usize);
        while r < ov {
            let (p, c) = (&prev_sigs[d as usize + r], &curr_sigs[r]);
            let w = if p.edge > 0 || c.edge > 0 { 6u64 } else { 1u64 };
            let mut bd = 0u32;
            for i in 0..16 { bd += p.bins[i].abs_diff(c.bins[i]) as u32; }
            num += w * (bd as u64 + p.edge.abs_diff(c.edge) as u64 * 12);
            den += w;
            r += step;
        }
        sig_scores.push((d, num as f32 / den.max(1) as f32));
    }

    sig_scores.sort_by(|a, b| a.1.total_cmp(&b.1));
    let mut seeds: Vec<u32> = Vec::with_capacity(8);
    for &(d, _) in &sig_scores {
        if seeds.iter().all(|&s| s.abs_diff(d) >= 6) {
            seeds.push(d);
            if seeds.len() >= 8 { break; }
        }
    }

    let (mut best_d, mut best_sad) = (0u32, f32::MAX);
    let mut refined: Vec<(u32, f32)> = Vec::with_capacity(seeds.len() * 9);
    for seed in seeds {
        let lo = seed.saturating_sub(4).max(1);
        let hi = (seed + 4).min(max_delta);
        for d in lo..=hi {
            let s = eval_sad(d, 2, true);
            refined.push((d, s));
            if s < best_sad { best_sad = s; best_d = d; }
        }
    }
    if best_d == 0 { return None; }

    // A smooth wheel animation often ends with only 1–3 pixels of motion.
    // Resolve adjacent candidates at full resolution before committing a seam.
    let mut full_best = eval_sad(best_d, 1, true);
    if full_best > 0.0 {
        let center = best_d;
        for d in center.saturating_sub(1).max(1)..=(center + 1).min(max_delta) {
            if d == center { continue; }
            let score = eval_sad(d, 1, true);
            if score < full_best { best_d = d; full_best = score; }
        }
    }
    // A hover can change the colour of a whole card. A repeating list
    // still aligns better at rest. Count detailed, unchanged lines only,
    // excluding blank space and ties, before accepting apparent motion.
    if full_best > 0.0 {
        let d = best_d as usize;
        let (mut stationary, mut moved) = (0, 0);
        for (i, current) in curr_sigs[..act_ext as usize - d].iter().enumerate() {
            if current.edge == 0 { continue; }
            let same = |p: &LineSig| p.edge == current.edge && p.bins == current.bins;
            match (same(&prev_sigs[i]), same(&prev_sigs[i + d])) {
                (true, false) => stationary += 1,
                (false, true) => moved += 1,
                _ => {}
            }
        }
        if stationary >= 8 && stationary > moved * 2 { return None; }
    }
    let full_zero = eval_sad(0, 1, false);
    let mut second_sad = refined.iter().filter(|&&(d, _)| d.abs_diff(best_d) >= 10).map(|&(_, s)| s).fold(f32::MAX, f32::min);
    if !second_sad.is_finite()
        && let Some(&(alt_d, _)) = sig_scores.iter().find(|&&(d, _)| d.abs_diff(best_d) >= 10)
    {
        second_sad = eval_sad(alt_d, 2, true);
    }
    Some((best_d, full_best, second_sad, full_zero))
}

pub(crate) fn find_vertical_delta(
    prev: &[u8], curr: &[u8], fw: u32, ax0: u32, ax1: u32, ay0: u32, ay1: u32,
) -> Option<(u32, f32, f32, f32)> {
    let act_h = ay1.saturating_sub(ay0);
    let prev_sigs = build_row_sigs(prev, fw, ax0, ax1, ay0, ay1);
    let curr_sigs = build_row_sigs(curr, fw, ax0, ax1, ay0, ay1);
    find_axis_delta(&prev_sigs, &curr_sigs, act_h, |d, step, trim_out| {
        let trim = 2u32.min((act_h.saturating_sub(d)) / 8);
        let ov_h = act_h.saturating_sub(d).saturating_sub(trim * 2).max(12);
        sad_v(prev, fw, ay0 + d + trim, curr, fw, ay0 + trim, ov_h, ax0, ax1, step, trim_out)
    })
}

pub(crate) fn find_horizontal_delta(
    prev: &[u8], curr: &[u8], fw: u32, ax0: u32, ax1: u32, ay0: u32, ay1: u32,
) -> Option<(u32, f32, f32, f32)> {
    let act_w = ax1.saturating_sub(ax0);
    let prev_sigs = build_col_sigs(prev, fw, ax0, ax1, ay0, ay1);
    let curr_sigs = build_col_sigs(curr, fw, ax0, ax1, ay0, ay1);
    find_axis_delta(&prev_sigs, &curr_sigs, act_w, |d, step, trim_out| {
        let trim = 2u32.min((act_w.saturating_sub(d)) / 8);
        let ov_w = act_w.saturating_sub(d).saturating_sub(trim * 2).max(12);
        sad_h(prev, fw, ax0 + d + trim, curr, fw, ax0 + trim, ov_w, ay0, ay1, step, trim_out)
    })
}

pub(crate) fn avg_luma_bgra(bgra: &[u8], w: u32, h: u32) -> u8 {
    let n_bytes = (w as usize) * (h as usize) * 4;
    if w == 0 || h == 0 || bgra.len() < n_bytes { return 255; }
    let (mut sum, mut cnt, mut y) = (0u64, 0u64, 0u32);
    let step = (w.max(h) / 48).clamp(4, 16);
    while y < h {
        let row = (y as usize) * (w as usize) * 4;
        let mut x = 0u32;
        while x < w {
            let o = row + (x as usize) * 4;
            sum += (bgra[o] as u64 + 2 * bgra[o + 1] as u64 + bgra[o + 2] as u64) >> 2;
            cnt += 1;
            x += step;
        }
        y += step;
    }
    sum.checked_div(cnt).map_or(255, |v| v.min(255) as u8)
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
            x += 2;
        }
        y += 2;
    }
    if total == 0 { 0.0 } else { chg as f32 / total as f32 }
}

pub(crate) fn detect_active_rect(a: &[u8], b: &[u8], w: u32, h: u32, vertical: bool) -> Option<(u32, u32, u32, u32)> {
    let sb_r = if vertical { w.saturating_sub(34).max(w * 4 / 5) } else { w };
    let sb_b = if !vertical { h.saturating_sub(34).max(h * 4 / 5) } else { h };
    let row_min = (sb_r / 280).clamp(3, 8);
    let mut row_ch = vec![false; h as usize];
    for y in 0..sb_b {
        let row = (y as usize) * (w as usize) * 4;
        let (mut diff, mut x) = (0u32, 1u32);
        while x < sb_r {
            let o = row + (x as usize) * 4;
            if (a[o] as i32 - b[o] as i32).unsigned_abs() + (a[o + 1] as i32 - b[o + 1] as i32).unsigned_abs() + (a[o + 2] as i32 - b[o + 2] as i32).unsigned_abs() > 12 {
                diff += 1;
                if diff >= row_min { row_ch[y as usize] = true; break; }
            }
            x += 2;
        }
    }
    let n = h as usize;
    let y0 = (0..n.saturating_sub(7))
        .find(|&i| row_ch[i] && row_ch[i..i + 8].iter().filter(|&&v| v).count() >= 5)
        .or_else(|| (0..n.saturating_sub(1)).find(|&i| row_ch[i] && row_ch[i + 1]))
        .or_else(|| row_ch.iter().position(|&v| v))? as u32;
    let y1 = (7..n).rev()
        .find(|&i| row_ch[i] && row_ch[i - 7..=i].iter().filter(|&&v| v).count() >= 5)
        .or_else(|| (1..n).rev().find(|&i| row_ch[i] && row_ch[i - 1]))
        .or_else(|| row_ch.iter().rposition(|&v| v))? as u32 + 1;
    if y1.saturating_sub(y0) < 20 { return None; }

    let col_min = (y1.saturating_sub(y0) / 280).clamp(3, 8);
    let mut col_ch = vec![false; sb_r as usize];
    for x in 0..sb_r {
        let (mut diff, mut y) = (0u32, y0);
        while y < y1 {
            let o = ((y as usize) * (w as usize) + (x as usize)) * 4;
            if (a[o] as i32 - b[o] as i32).unsigned_abs() + (a[o + 1] as i32 - b[o + 1] as i32).unsigned_abs() + (a[o + 2] as i32 - b[o + 2] as i32).unsigned_abs() > 12 {
                diff += 1;
                if diff >= col_min { col_ch[x as usize] = true; break; }
            }
            y += 2;
        }
    }
    let x0 = col_ch.iter().position(|&v| v)? as u32;
    let x1 = (col_ch.iter().rposition(|&v| v)? as u32) + 1;
    if x1.saturating_sub(x0) < 20 { return None; }
    Some((x0, x1, y0, y1))
}

pub(crate) fn band_has_chrome(
    buf: &[u8], w: u32, h: u32, band: (u32, u32, u32, u32), body: (u32, u32, u32, u32),
) -> bool {
    let (y0, y1, x0, x1) = band;
    let (by0, by1, bx0, bx1) = body;
    let (iy0, iy1) = (y0.min(h), y1.saturating_sub(3).min(h));
    let (ix0, ix1) = (x0.min(w), x1.saturating_sub(3).min(w));
    if iy1 <= iy0 + 1 || ix1 <= ix0 + 1 { return false; }
    let (mut gsum, mut cnt, mut edges) = (0u64, 0u64, 0u32);
    let mut y = iy0;
    while y + 2 < iy1 {
        let (r0, r2) = ((y as usize) * (w as usize) * 4, ((y + 2) as usize) * (w as usize) * 4);
        let mut x = ix0;
        while x + 2 < ix1 {
            let ox = (x as usize) * 4;
            let o = r0 + ox;
            let g = (buf[o] as i32 - buf[o + 8] as i32).unsigned_abs() as u64
                + (buf[o + 1] as i32 - buf[o + 9] as i32).unsigned_abs() as u64
                + (buf[o + 2] as i32 - buf[o + 10] as i32).unsigned_abs() as u64
                + (buf[o] as i32 - buf[r2 + ox] as i32).unsigned_abs() as u64;
            gsum += g;
            if g > 24 { edges += 1; }
            cnt += 1;
            x += 2;
        }
        y += 2;
    }
    if (cnt > 0 && (gsum as f32 / cnt as f32) >= 1.2) || edges >= 16 {
        return true;
    }
    if by1 > by0 + 4 && bx1 > bx0 + 4 {
        let bo = (((iy0 + iy1) / 2) as usize * (w as usize) + ((ix0 + ix1) / 2) as usize) * 4;
        let mut diff_cnt = 0u32;
        for step in 1..=3 {
            let sy = by0 + (by1 - by0) * step / 4;
            let sx = bx0 + (bx1 - bx0) * step / 4;
            let mo = ((sy as usize) * (w as usize) + (sx as usize)) * 4;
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

fn mean_line_diffs(mut diffs: Vec<f32>, trim_outliers: bool) -> f32 {
    if diffs.is_empty() { return 255.0; }
    if trim_outliers && diffs.len() >= 32 {
        diffs.sort_by(|a, b| a.total_cmp(b));
        let drop = (diffs.len() / 16).min(20);
        diffs.truncate(diffs.len() - drop);
    }
    diffs.iter().sum::<f32>() / (diffs.len() as f32)
}

#[allow(clippy::too_many_arguments)]
fn sad_v(a: &[u8], aw: u32, ay: u32, b: &[u8], bw: u32, by: u32, sh: u32, x0: u32, x1: u32, step: u32, trim_outliers: bool) -> f32 {
    let st = step.max(1);
    let mut diffs = Vec::with_capacity(sh.div_ceil(st) as usize);
    let mut r = 0u32;
    while r < sh {
        let (ar, br) = (((ay + r) as usize) * (aw as usize) * 4, ((by + r) as usize) * (bw as usize) * 4);
        let (mut sum, mut n, mut x) = (0u64, 0u64, x0);
        while x < x1 {
            let (ao, bo) = (ar + (x as usize) * 4, br + (x as usize) * 4);
            sum += (a[ao] as i32 - b[bo] as i32).unsigned_abs() as u64
                + (a[ao + 1] as i32 - b[bo + 1] as i32).unsigned_abs() as u64
                + (a[ao + 2] as i32 - b[bo + 2] as i32).unsigned_abs() as u64;
            n += 3; x += st;
        }
        if n > 0 { diffs.push(sum as f32 / n as f32); }
        r += st;
    }
    mean_line_diffs(diffs, trim_outliers)
}

#[allow(clippy::too_many_arguments)]
fn sad_h(a: &[u8], aw: u32, ax: u32, b: &[u8], bw: u32, bx: u32, sw: u32, y0: u32, y1: u32, step: u32, trim_outliers: bool) -> f32 {
    let st = step.max(1);
    let mut col_sums = vec![0u64; sw.div_ceil(st) as usize];
    let (mut y, mut y_cnt) = (y0, 0u64);
    while y < y1 {
        let (ar, br) = ((y as usize) * (aw as usize) * 4, (y as usize) * (bw as usize) * 4);
        let (mut c, mut idx) = (0u32, 0usize);
        while c < sw {
            let (ao, bo) = (ar + ((ax + c) as usize) * 4, br + ((bx + c) as usize) * 4);
            col_sums[idx] += (a[ao] as i32 - b[bo] as i32).unsigned_abs() as u64
                + (a[ao + 1] as i32 - b[bo + 1] as i32).unsigned_abs() as u64
                + (a[ao + 2] as i32 - b[bo + 2] as i32).unsigned_abs() as u64;
            c += st; idx += 1;
        }
        y += st; y_cnt += 1;
    }
    if y_cnt == 0 { return 255.0; }
    let diffs = col_sums.into_iter().map(|s| s as f32 / (y_cnt * 3) as f32).collect();
    mean_line_diffs(diffs, trim_outliers)
}
