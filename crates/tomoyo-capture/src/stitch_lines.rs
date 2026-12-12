//! Line signatures and detailed overlap evidence for scrolling capture.

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) struct LineSig {
    pub(super) bins: [u16; 16],
    pub(super) edge: u16,
}

pub(super) fn build_row_sigs(buf: &[u8], fw: u32, ax0: u32, ax1: u32, ay0: u32, ay1: u32) -> Vec<LineSig> {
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

pub(super) fn build_col_sigs(buf: &[u8], fw: u32, ax0: u32, ax1: u32, ay0: u32, ay1: u32) -> Vec<LineSig> {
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

// A hover tint can make a neighbouring card cheaper than the true overlap.
// Prefer a single strongly supported shift among the existing candidates.
// Count changed lines with detail, excluding stationary text and flat fills.
pub(super) fn detail_shift(prev: &[LineSig], curr: &[LineSig], candidates: &[(u32, f32)]) -> Option<u32> {
    let (mut shift, mut peak, mut runner_up) = (0, 0, 0);
    for &(d, _) in candidates {
        if d == shift { continue; }
        let votes = curr.iter().zip(&prev[d as usize..]).zip(prev)
            .filter(|&((c, aligned), still)| c.edge >= 6 && c == aligned && c != still)
            .count();
        if votes > peak {
            runner_up = peak;
            peak = votes;
            shift = d;
        } else {
            runner_up = runner_up.max(votes);
        }
    }
    (peak >= 12 && peak > 2 * runner_up).then_some(shift)
}
