//! Table-aware TSV generator for recognized OCR spans (ready for direct Excel / spreadsheet paste).

use crate::ppocr_det::TextBox;

#[derive(Debug, Clone)]
pub struct DecodedSpan {
    pub bx: TextBox,
    pub text: String,
    pub conf: f32,
}

#[derive(Debug, Clone)]
struct CellSpan {
    x0: u32,
    x1: u32,
    text: String,
}

fn is_cjk_or_punct(c: char) -> bool {
    ('\u{4E00}'..='\u{9FFF}').contains(&c)
        || ('\u{3400}'..='\u{4DBF}').contains(&c)
        || ('\u{3000}'..='\u{303F}').contains(&c)
        || ('\u{FF00}'..='\u{FFEF}').contains(&c)
}

fn sanitize_cell(s: &str) -> String {
    s.chars()
        .map(|c| if matches!(c, '\t' | '\r' | '\n') { ' ' } else { c })
        .collect::<String>()
        .trim()
        .to_string()
}

fn split_line_cells(spans: &[DecodedSpan], median_h: u32) -> Vec<CellSpan> {
    let col_gap = ((median_h as f32 * 1.1).round() as u32).max(10);
    let tight_gap = ((median_h as f32 * 0.45).round() as u32).max(2);
    let mut cells: Vec<CellSpan> = Vec::new();
    for sp in spans {
        let part = sanitize_cell(&sp.text);
        if part.is_empty() {
            continue;
        }
        if let Some(last) = cells.last_mut() {
            let gap = sp.bx.x0.saturating_sub(last.x1);
            if gap < col_gap {
                let prev_cjk = last.text.chars().last().is_some_and(is_cjk_or_punct);
                let next_cjk = part.chars().next().is_some_and(is_cjk_or_punct);
                if !(prev_cjk && next_cjk && gap < tight_gap) {
                    last.text.push(' ');
                }
                last.text.push_str(&part);
                last.x1 = last.x1.max(sp.bx.x1);
                continue;
            }
        }
        cells.push(CellSpan { x0: sp.bx.x0, x1: sp.bx.x1, text: part });
    }
    cells
}

fn format_table_block(rows: &[Vec<CellSpan>]) -> Vec<String> {
    if rows.len() < 2 {
        return rows
            .iter()
            .map(|r| r.iter().map(|c| c.text.as_str()).collect::<Vec<_>>().join("\t"))
            .collect();
    }
    // Seed column X-intervals from densest rows first so empty-cell rows stay aligned without false merges.
    let mut order: Vec<usize> = (0..rows.len()).collect();
    order.sort_by(|&a, &b| rows[b].len().cmp(&rows[a].len()));
    let mut cols: Vec<(u32, u32)> = Vec::new();
    for ri in order {
        let mut next_cols = cols.clone();
        let mut row_ok = true;
        for cell in &rows[ri] {
            let ov_idx = next_cols.iter().position(|&(cx0, cx1)| cell.x0 <= cx1 + 4 && cell.x1 + 4 >= cx0);
            if let Some(ci) = ov_idx {
                next_cols[ci] = (next_cols[ci].0.min(cell.x0), next_cols[ci].1.max(cell.x1));
            } else {
                next_cols.push((cell.x0, cell.x1));
            }
        }
        next_cols.sort_by_key(|c| c.0);
        for w in next_cols.windows(2) {
            if w[0].1 + 4 >= w[1].0 {
                row_ok = false;
                break;
            }
        }
        if row_ok {
            cols = next_cols;
        }
    }
    if cols.len() < 2 {
        return rows
            .iter()
            .map(|r| r.iter().map(|c| c.text.as_str()).collect::<Vec<_>>().join("\t"))
            .collect();
    }

    rows.iter()
        .map(|row| {
            let mapped: Vec<usize> = row
                .iter()
                .map(|cell| {
                    cols.iter()
                        .enumerate()
                        .max_by_key(|&(_, &(cx0, cx1))| {
                            let ov = cell.x1.min(cx1).saturating_sub(cell.x0.max(cx0));
                            let c_mid = (cell.x0 + cell.x1) / 2;
                            let k_mid = (cx0 + cx1) / 2;
                            (ov as i64 * 1000) - (c_mid.abs_diff(k_mid) as i64)
                        })
                        .map(|(i, _)| i)
                        .unwrap_or(0)
                })
                .collect();
            let strictly_inc = mapped.windows(2).all(|w| w[0] < w[1]);
            if !strictly_inc {
                return row.iter().map(|c| c.text.as_str()).collect::<Vec<_>>().join("\t");
            }
            let mut slots = vec![""; cols.len()];
            for (cell, ci) in row.iter().zip(mapped) {
                slots[ci] = cell.text.as_str();
            }
            while slots.last() == Some(&"") {
                slots.pop();
            }
            slots.join("\t")
        })
        .collect()
}

/// Builds tab-separated TSV lines for multi-cell table regions while leaving single-cell prose intact.
pub fn build_tsv_text(lines: &[(bool, Vec<DecodedSpan>)], median_h: u32) -> String {
    let sep = if cfg!(windows) { "\r\n" } else { "\n" };
    let mut out_lines: Vec<String> = Vec::new();
    let mut table_buf: Vec<Vec<CellSpan>> = Vec::new();

    let flush_table = |buf: &mut Vec<Vec<CellSpan>>, out: &mut Vec<String>| {
        if !buf.is_empty() {
            out.extend(format_table_block(buf));
            buf.clear();
        }
    };

    for (col_break, spans) in lines {
        let cells = split_line_cells(spans, median_h);
        if cells.is_empty() {
            continue;
        }
        if *col_break {
            flush_table(&mut table_buf, &mut out_lines);
            if !out_lines.is_empty() {
                out_lines.push(String::new());
            }
        }
        if cells.len() >= 2 {
            table_buf.push(cells);
        } else {
            flush_table(&mut table_buf, &mut out_lines);
            out_lines.push(cells.into_iter().next().map(|c| c.text).unwrap_or_default());
        }
    }
    flush_table(&mut table_buf, &mut out_lines);
    out_lines.join(sep)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sp(x0: u32, x1: u32, text: &str) -> DecodedSpan {
        DecodedSpan { bx: TextBox { x0, y0: 20, x1, y1: 40 }, text: text.into(), conf: 0.95 }
    }

    #[test]
    fn formats_tables_with_empty_cells_kv_pairs_and_plain_prose() {
        let tbl = vec![
            (false, vec![sp(20, 80, "序号"), sp(140, 260, "备案号"), sp(320, 420, "数量")]),
            (false, vec![sp(20, 50, "1"), sp(320, 400, "3,480")]),
        ];
        let sep = if cfg!(windows) { "\r\n" } else { "\n" };
        assert_eq!(build_tsv_text(&tbl, 20), format!("序号\t备案号\t数量{sep}1\t\t3,480"));

        let kv = vec![
            (false, vec![sp(20, 80, "名称"), sp(160, 240, "Tomoyo")]),
            (false, vec![sp(20, 80, "引擎"), sp(160, 250, "PP-OCRv4")]),
        ];
        assert_eq!(build_tsv_text(&kv, 20), format!("名称\tTomoyo{sep}引擎\tPP-OCRv4"));

        let prose = vec![(false, vec![sp(20, 80, "欢迎"), sp(84, 130, "使用"), sp(134, 210, "Tomoyo")])];
        let out_prose = build_tsv_text(&prose, 20);
        assert_eq!(out_prose, "欢迎使用 Tomoyo");
        assert!(!out_prose.contains('\t'));
    }

    #[test]
    fn golden_four_column_cjk_ascii_table_preserves_sparse_slots() {
        let sep = if cfg!(windows) { "\r\n" } else { "\n" };
        let rows = vec![
            (false, vec![sp(10, 70, "模块"), sp(120, 210, "平台"), sp(270, 340, "体积"), sp(390, 460, "状态")]),
            (false, vec![sp(10, 68, "ocr"), sp(270, 336, "0.75MB"), sp(390, 440, "PASS")]),
            (false, vec![sp(120, 212, "Linux+Win"), sp(390, 440, "OK")]),
        ];
        assert_eq!(
            build_tsv_text(&rows, 20),
            format!("模块\t平台\t体积\t状态{sep}ocr\t\t0.75MB\tPASS{sep}\tLinux+Win\t\tOK")
        );
    }
}
