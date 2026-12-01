//! Pure-Rust PP-OCRv4 DBNet text detector pre- & post-processing (zero OpenCV dependencies).

use crate::ocr_preprocess::pad_bgra;
use std::collections::VecDeque;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TextBox {
    pub x0: u32,
    pub y0: u32,
    pub x1: u32,
    pub y1: u32,
}

#[derive(Debug, Clone, Copy)]
pub struct DetLayout {
    pub det_w: u32,
    pub det_h: u32,
    pub pad_src: u32,
    pub scale_x: f32,
    pub scale_y: f32,
    pub src_w: u32,
    pub src_h: u32,
}

/// Pads `src` with `bg` (`pad_src = 16`), resizes to `[1, 3, det_h, det_w]` (multiples of 32),
/// and normalizes BGR channels with ImageNet mean/std for DBNet inference.
pub fn prepare_det_input(bgra: &[u8], src_w: u32, src_h: u32, bg: (u8, u8, u8)) -> (Vec<f32>, DetLayout) {
    let pad_src = 16u32;
    let (pw, ph, padded) = pad_bgra(bgra, src_w, src_h, pad_src, bg);
    let max_side = pw.max(ph).max(1) as f32;
    let scale = if max_side > 1280.0 {
        1280.0 / max_side
    } else if max_side < 256.0 {
        (320.0 / max_side).min(2.0)
    } else {
        1.0
    };
    let rw = ((pw as f32 * scale).round() as u32).max(8);
    let rh = ((ph as f32 * scale).round() as u32).max(8);
    let det_w = rw.div_ceil(32) * 32;
    let det_h = rh.div_ceil(32) * 32;

    let plane = (det_w as usize) * (det_h as usize);
    let mut tensor = vec![0.0f32; plane * 3];
    let bg_norm = [
        (bg.2 as f32 / 255.0 - 0.485) / 0.229,
        (bg.1 as f32 / 255.0 - 0.456) / 0.224,
        (bg.0 as f32 / 255.0 - 0.406) / 0.225,
    ];
    for ch in 0..3 {
        tensor[ch * plane..(ch + 1) * plane].fill(bg_norm[ch]);
    }

    let (upw, uph) = (pw as usize, ph as usize);
    let (udw, urw, urh) = (det_w as usize, rw as usize, rh as usize);
    let sx = pw as f32 / rw as f32;
    let sy = ph as f32 / rh as f32;
    for y in 0..urh {
        let fy = ((y as f32 + 0.5) * sy - 0.5).clamp(0.0, (uph - 1) as f32);
        let y0 = fy.floor() as usize;
        let y1 = (y0 + 1).min(uph - 1);
        let wy = fy - y0 as f32;
        for x in 0..urw {
            let fx = ((x as f32 + 0.5) * sx - 0.5).clamp(0.0, (upw - 1) as f32);
            let x0 = fx.floor() as usize;
            let x1 = (x0 + 1).min(upw - 1);
            let wx = fx - x0 as f32;
            let i00 = (y0 * upw + x0) * 4;
            let i10 = (y0 * upw + x1) * 4;
            let i01 = (y1 * upw + x0) * 4;
            let i11 = (y1 * upw + x1) * 4;
            let out_i = y * udw + x;
            for ch in 0..3 {
                let t0 = padded[i00 + ch] as f32 * (1.0 - wx) + padded[i10 + ch] as f32 * wx;
                let t1 = padded[i01 + ch] as f32 * (1.0 - wx) + padded[i11 + ch] as f32 * wx;
                let v = (t0 * (1.0 - wy) + t1 * wy) / 255.0;
                let mean = [0.485, 0.456, 0.406][ch];
                let std = [0.229, 0.224, 0.225][ch];
                tensor[ch * plane + out_i] = (v - mean) / std;
            }
        }
    }
    let layout = DetLayout {
        det_w,
        det_h,
        pad_src,
        scale_x: rw as f32 / pw as f32,
        scale_y: rh as f32 / ph as f32,
        src_w,
        src_h,
    };
    (tensor, layout)
}

/// Extracts, unclips, clamps, and reading-order sorts text boxes from DBNet probability map `[det_h, det_w]`.
pub fn extract_det_boxes(prob: &[f32], layout: DetLayout) -> Vec<TextBox> {
    let (det_w, det_h, pad_src, scale_x, scale_y, src_w, src_h) = (
        layout.det_w, layout.det_h, layout.pad_src, layout.scale_x, layout.scale_y, layout.src_w, layout.src_h,
    );
    let (w, h) = (det_w as usize, det_h as usize);
    if w == 0 || h == 0 || prob.len() < w * h {
        return Vec::new();
    }
    let thresh = 0.30f32;
    let mut visited = vec![false; w * h];
    let mut queue = VecDeque::new();
    let mut boxes = Vec::new();

    for y in 0..h {
        for x in 0..w {
            let start = y * w + x;
            if visited[start] || prob[start] <= thresh {
                continue;
            }
            visited[start] = true;
            queue.push_back((x, y));
            let (mut min_x, mut min_y, mut max_x, mut max_y) = (x, y, x, y);
            let (mut cnt, mut psum) = (0usize, 0.0f32);

            while let Some((cx, cy)) = queue.pop_front() {
                cnt += 1;
                psum += prob[cy * w + cx];
                min_x = min_x.min(cx);
                min_y = min_y.min(cy);
                max_x = max_x.max(cx);
                max_y = max_y.max(cy);
                for dy in -1isize..=1 {
                    for dx in -1isize..=1 {
                        if dx == 0 && dy == 0 { continue; }
                        let (nx, ny) = (cx as isize + dx, cy as isize + dy);
                        if nx >= 0 && ny >= 0 && (nx as usize) < w && (ny as usize) < h {
                            let ni = (ny as usize) * w + (nx as usize);
                            if !visited[ni] && prob[ni] > thresh {
                                visited[ni] = true;
                                queue.push_back((nx as usize, ny as usize));
                            }
                        }
                    }
                }
            }

            if cnt < 9 || (psum / cnt as f32) < 0.50 {
                continue;
            }
            let bw = (max_x - min_x + 1) as f32;
            let bh = (max_y - min_y + 1) as f32;
            let dist = (bw * bh) * 1.6 / (2.0 * (bw + bh)).max(1.0);
            let exp_x = (dist * 1.15).clamp(2.0, (bh * 0.95).max(2.0));
            let exp_y = (dist * 0.85).clamp(2.0, (bh * 0.65).max(2.0));

            let x0 = (((min_x as f32 - exp_x) / scale_x) - pad_src as f32).floor().max(0.0) as u32;
            let y0 = (((min_y as f32 - exp_y) / scale_y) - pad_src as f32).floor().max(0.0) as u32;
            let x1 = (((max_x as f32 + 1.0 + exp_x) / scale_x) - pad_src as f32).ceil().clamp(0.0, src_w as f32) as u32;
            let y1 = (((max_y as f32 + 1.0 + exp_y) / scale_y) - pad_src as f32).ceil().clamp(0.0, src_h as f32) as u32;
            if x1 > x0 + 3 && y1 > y0 + 3 {
                boxes.push(TextBox { x0, y0, x1, y1 });
            }
        }
    }
    group_into_reading_lines(&boxes).into_iter().flatten().collect()
}

/// Clusters detected `TextBox`es into top-to-bottom visual lines (left-to-right within each line).
pub fn group_into_reading_lines(boxes: &[TextBox]) -> Vec<Vec<TextBox>> {
    if boxes.is_empty() {
        return Vec::new();
    }
    let mut sorted = boxes.to_vec();
    sorted.sort_by_key(|b| (b.y0, b.x0));
    let mut lines: Vec<Vec<TextBox>> = Vec::new();
    for b in sorted {
        let bh = (b.y1 - b.y0).max(1);
        let placed = lines.iter_mut().find(|line| {
            let ref_box = line[0];
            let rh = (ref_box.y1 - ref_box.y0).max(1);
            let ov = b.y1.min(ref_box.y1).saturating_sub(b.y0.max(ref_box.y0));
            ov * 2 >= bh.min(rh)
        });
        if let Some(line) = placed {
            line.push(b);
        } else {
            lines.push(vec![b]);
        }
    }
    for line in &mut lines {
        line.sort_by_key(|b| b.x0);
    }
    lines.sort_by_key(|line| line.iter().map(|b| b.y0).min().unwrap_or(0));
    lines
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extracts_unclipped_reading_order_boxes_from_prob_map() {
        let (dw, dh) = (64u32, 64u32);
        let mut prob = vec![0.0f32; (dw * dh) as usize];
        // Line 1 right box & left box, thin 3px box (min>max clamp regression guard), plus Line 2
        for y in 20..26 { for x in 38..56 { prob[y * 64 + x] = 0.85; } }
        for y in 21..27 { for x in 18..32 { prob[y * 64 + x] = 0.85; } }
        for y in 30..33 { for x in 20..24 { prob[y * 64 + x] = 0.85; } }
        for y in 40..46 { for x in 20..44 { prob[y * 64 + x] = 0.88; } }
        let layout = DetLayout { det_w: dw, det_h: dh, pad_src: 16, scale_x: 1.0, scale_y: 1.0, src_w: 48, src_h: 48 };
        let boxes = extract_det_boxes(&prob, layout);
        let lines = group_into_reading_lines(&boxes);
        assert_eq!(lines.len(), 3);
        assert_eq!(lines[0].len(), 2);
        assert!(lines[0][0].x0 < lines[0][1].x0);
        assert!(lines[2][0].y0 > lines[0][0].y0);
    }
}
