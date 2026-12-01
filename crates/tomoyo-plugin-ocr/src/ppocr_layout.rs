//! Column-aware reading-order layout engine for PP-OCRv4 detected text boxes.
//! Recursive XY-Cut separates UI sidebars/cards without scrambling aligned tables or KV grids.

use crate::ppocr_det::TextBox;

#[derive(Debug, Clone)]
pub struct LayoutLine {
    pub boxes: Vec<TextBox>,
    /// True before the right-hand block of an X-Cut column split so callers can separate columns cleanly.
    pub column_break_before: bool,
}

pub fn median_box_height(boxes: &[TextBox]) -> u32 {
    if boxes.is_empty() {
        return 16;
    }
    let mut hs: Vec<u32> = boxes.iter().map(|b| (b.y1 - b.y0).max(1)).collect();
    hs.sort_unstable();
    hs[hs.len() / 2].max(1)
}

/// Orders detected `TextBox`es into top-to-bottom, left-to-right visual reading lines with XY-Cut column segmentation.
pub fn order_reading_lines(boxes: &[TextBox]) -> Vec<LayoutLine> {
    if boxes.is_empty() {
        return Vec::new();
    }
    let median_h = median_box_height(boxes);
    let all_idx: Vec<usize> = (0..boxes.len()).collect();
    let mut out = Vec::new();
    partition_blocks(&all_idx, boxes, median_h, 0, false, &mut out);
    out
}

fn partition_blocks(
    indices: &[usize],
    boxes: &[TextBox],
    median_h: u32,
    depth: usize,
    mark_col_break: bool,
    out: &mut Vec<LayoutLine>,
) {
    if indices.is_empty() {
        return;
    }
    if depth < 4 && indices.len() >= 4 {
        let x_gap = ((median_h as f32 * 2.2).round() as u32).max(28);
        if let Some(split_x) = find_widest_x_cut(indices, boxes, x_gap) {
            let (left, right): (Vec<usize>, Vec<usize>) =
                indices.iter().copied().partition(|&i| boxes[i].x1 <= split_x);
            if left.len() >= 2 && right.len() >= 2 && !looks_like_aligned_table(&left, &right, boxes) {
                partition_blocks(&left, boxes, median_h, depth + 1, mark_col_break, out);
                partition_blocks(&right, boxes, median_h, depth + 1, true, out);
                return;
            }
        }
    }

    if depth < 4 && indices.len() >= 2 {
        let y_gap = ((median_h as f32 * 1.35).round() as u32).max(16);
        if let Some(split_y) = find_widest_y_cut(indices, boxes, y_gap) {
            let (top, bottom): (Vec<usize>, Vec<usize>) =
                indices.iter().copied().partition(|&i| boxes[i].y1 <= split_y);
            if !top.is_empty() && !bottom.is_empty() {
                partition_blocks(&top, boxes, median_h, depth + 1, mark_col_break, out);
                partition_blocks(&bottom, boxes, median_h, depth + 1, false, out);
                return;
            }
        }
    }

    let lines = group_leaf_lines(indices, boxes);
    for (i, line_boxes) in lines.into_iter().enumerate() {
        out.push(LayoutLine {
            boxes: line_boxes,
            column_break_before: i == 0 && mark_col_break,
        });
    }
}

fn find_widest_y_cut(indices: &[usize], boxes: &[TextBox], min_gap: u32) -> Option<u32> {
    let mut intervals: Vec<(u32, u32)> = indices.iter().map(|&i| (boxes[i].y0, boxes[i].y1)).collect();
    intervals.sort_unstable();
    let mut merged_end = intervals[0].1;
    let mut best: Option<(u32, u32)> = None;
    for &(s, e) in &intervals[1..] {
        if s > merged_end {
            let gap = s - merged_end;
            if gap >= min_gap && best.is_none_or(|(bg, _)| gap > bg) {
                best = Some((gap, (merged_end + s) / 2));
            }
        }
        merged_end = merged_end.max(e);
    }
    best.map(|(_, mid)| mid)
}

fn find_widest_x_cut(indices: &[usize], boxes: &[TextBox], min_gap: u32) -> Option<u32> {
    let mut intervals: Vec<(u32, u32)> = indices.iter().map(|&i| (boxes[i].x0, boxes[i].x1)).collect();
    intervals.sort_unstable();
    let mut merged_end = intervals[0].1;
    let mut best: Option<(u32, u32)> = None;
    for &(s, e) in &intervals[1..] {
        if s > merged_end {
            let gap = s - merged_end;
            if gap >= min_gap && best.is_none_or(|(bg, _)| gap > bg) {
                let mid = (merged_end + s) / 2;
                let lc = indices.iter().filter(|&&i| boxes[i].x1 <= mid).count();
                let rc = indices.len() - lc;
                if lc >= 2 && rc >= 2 {
                    best = Some((gap, mid));
                }
            }
        }
        merged_end = merged_end.max(e);
    }
    best.map(|(_, mid)| mid)
}

fn group_leaf_lines(indices: &[usize], boxes: &[TextBox]) -> Vec<Vec<TextBox>> {
    let mut sorted: Vec<TextBox> = indices.iter().map(|&i| boxes[i]).collect();
    sorted.sort_by_key(|b| (b.y0, b.x0));
    let mut bands: Vec<(u32, u32, Vec<TextBox>)> = Vec::new();
    for b in sorted {
        let bh = (b.y1 - b.y0).max(1);
        if let Some(band) = bands.iter_mut().find(|(ry0, ry1, _)| {
            let rh = (*ry1 - *ry0).max(1);
            let ov = b.y1.min(*ry1).saturating_sub(b.y0.max(*ry0));
            ov * 2 >= bh.min(rh)
        }) {
            band.0 = band.0.min(b.y0);
            band.1 = band.1.max(b.y1);
            band.2.push(b);
        } else {
            bands.push((b.y0, b.y1, vec![b]));
        }
    }
    for (_, _, line) in &mut bands {
        line.sort_by_key(|b| b.x0);
    }
    bands.sort_by_key(|(y0, _, _)| *y0);
    bands.into_iter().map(|(_, _, line)| line).collect()
}

/// Prevents breaking key-value / data tables: skips X-Cut if left and right halves align 1-to-1 row-by-row.
fn looks_like_aligned_table(left: &[usize], right: &[usize], boxes: &[TextBox]) -> bool {
    let l_lines = group_leaf_lines(left, boxes);
    let r_lines = group_leaf_lines(right, boxes);
    if l_lines.len() < 2 || r_lines.len() < 2 || l_lines.len().abs_diff(r_lines.len()) > 1 {
        return false;
    }
    let y_span = |line: &[TextBox]| -> (u32, u32) {
        (
            line.iter().map(|b| b.y0).min().unwrap_or(0),
            line.iter().map(|b| b.y1).max().unwrap_or(0),
        )
    };
    let mut used_right = vec![false; r_lines.len()];
    let mut matched = 0usize;
    for l in &l_lines {
        let (ly0, ly1) = y_span(l);
        let lh = (ly1 - ly0).max(1);
        if let Some((ri, _)) = r_lines.iter().enumerate().find(|(idx, r)| {
            if used_right[*idx] {
                return false;
            }
            let (ry0, ry1) = y_span(r);
            let rh = (ry1 - ry0).max(1);
            let ov = ly1.min(ry1).saturating_sub(ly0.max(ry0));
            ov * 2 >= lh.min(rh)
        }) {
            used_right[ri] = true;
            matched += 1;
        }
    }
    if matched * 5 < l_lines.len().max(r_lines.len()) * 4 {
        return false;
    }
    let mostly_single_cell = |lines: &[Vec<TextBox>]| -> bool {
        lines.iter().filter(|l| l.len() > 1).count() * 3 <= lines.len()
    };
    mostly_single_cell(&l_lines) && mostly_single_cell(&r_lines)
}

fn is_cjk_or_punct_char(c: char) -> bool {
    ('\u{4E00}'..='\u{9FFF}').contains(&c)
        || ('\u{3400}'..='\u{4DBF}').contains(&c)
        || ('\u{3000}'..='\u{303F}').contains(&c)
        || ('\u{FF00}'..='\u{FFEF}').contains(&c)
}

/// Joins cleaned box strings within one line while preserving wide table/column horizontal gaps (`"  "`).
pub fn join_line_spans(spans: &[(TextBox, String)], median_h: u32) -> String {
    let mut out = String::new();
    let mut prev_x1: Option<u32> = None;
    let wide_gap = ((median_h as f32 * 1.8).round() as u32).max(20);
    let tight_gap = ((median_h as f32 * 0.45).round() as u32).max(2);
    for (bx, text) in spans {
        let part = text.trim();
        if part.is_empty() {
            continue;
        }
        if let Some(px1) = prev_x1 && !out.is_empty() {
            let gap = bx.x0.saturating_sub(px1);
            let prev_cjk = out.chars().last().is_some_and(is_cjk_or_punct_char);
            let next_cjk = part.chars().next().is_some_and(is_cjk_or_punct_char);
            if gap >= wide_gap {
                out.push_str("  ");
            } else if prev_cjk && next_cjk && gap < tight_gap {
                // Tight CJK continuation
            } else {
                out.push(' ');
            }
        }
        out.push_str(part);
        prev_x1 = Some(bx.x1);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bx(x0: u32, y0: u32, x1: u32, y1: u32) -> TextBox {
        TextBox { x0, y0, x1, y1 }
    }

    #[test]
    fn separates_two_column_settings_ui_without_merging_rows() {
        let boxes = vec![
            // Left sidebar (x=20..150)
            bx(20, 40, 140, 62),
            bx(20, 80, 140, 102),
            bx(20, 120, 140, 142),
            bx(20, 160, 140, 182),
            // Right cards (x=260..720), unevenly spaced vertically
            bx(260, 40, 520, 64),
            bx(260, 74, 480, 94),
            bx(260, 130, 380, 152),
            bx(400, 130, 560, 152),
            bx(580, 130, 720, 152),
        ];
        let lines = order_reading_lines(&boxes);
        let right_idx = lines.iter().position(|l| l.column_break_before).expect("column split");
        assert!(lines[..right_idx].iter().all(|l| l.boxes.iter().all(|b| b.x1 <= 200)));
        assert!(lines[right_idx..].iter().all(|l| l.boxes.iter().all(|b| b.x0 >= 250)));
    }

    #[test]
    fn preserves_full_width_header_above_two_columns() {
        let boxes = vec![
            bx(20, 10, 720, 32), // full-width header (crosses gutter!)
            bx(20, 80, 140, 100),
            bx(20, 120, 140, 140),
            bx(260, 80, 500, 100),
            bx(260, 150, 480, 170),
        ];
        let lines = order_reading_lines(&boxes);
        assert_eq!(lines[0].boxes, vec![bx(20, 10, 720, 32)]);
        let col_break = lines.iter().position(|l| l.column_break_before).unwrap();
        assert_eq!(col_break, 3);
    }

    #[test]
    fn keeps_aligned_kv_table_row_by_row() {
        let boxes = vec![
            bx(40, 40, 120, 60), bx(260, 40, 420, 60),
            bx(40, 76, 120, 96), bx(260, 76, 460, 96),
            bx(40, 112, 120, 132), bx(260, 112, 390, 132),
            bx(40, 148, 120, 168), bx(260, 148, 410, 168),
        ];
        let lines = order_reading_lines(&boxes);
        assert_eq!(lines.len(), 4);
        assert!(lines.iter().all(|l| l.boxes.len() == 2 && !l.column_break_before));
        let joined = join_line_spans(&[(lines[0].boxes[0], "名称".into()), (lines[0].boxes[1], "Tomoyo".into())], 20);
        assert_eq!(joined, "名称  Tomoyo");
    }

    #[test]
    fn preserves_single_column_paragraph_order() {
        let boxes = vec![bx(30, 20, 420, 40), bx(30, 52, 400, 72), bx(30, 84, 310, 104)];
        let lines = order_reading_lines(&boxes);
        assert_eq!(lines.len(), 3);
        assert_eq!(lines[0].boxes[0].y0, 20);
        assert_eq!(lines[2].boxes[0].y0, 84);
    }
}
