//! Structured JSON, CSV/TSV & binary extension preview formatting helpers.

use crate::preview::MAX_PREVIEW_LINES;

pub(crate) fn format_json_preview(raw: &str) -> Option<String> {
    let val = serde_json::from_str::<serde_json::Value>(raw).ok()?;
    let pretty = serde_json::to_string_pretty(&val).ok()?;
    let mut lines: Vec<&str> = pretty.lines().take(MAX_PREVIEW_LINES).collect();
    let total = pretty.lines().count();
    let mut out = lines.join("\n");
    if total > lines.len() {
        out.push_str(&format!("\n... (+{} lines)", total - lines.len()));
    }
    lines.clear();
    Some(out)
}

pub(crate) fn format_delimited_table_preview(raw: &str, is_tsv: bool) -> Option<(usize, usize, String)> {
    let sep = if is_tsv { '\t' } else { ',' };
    let mut rows: Vec<Vec<String>> = Vec::new();
    for line in raw.lines().filter(|l| !l.trim().is_empty()).take(22) {
        let cells = parse_delimited_row(line, sep, 8);
        if !cells.is_empty() {
            rows.push(cells);
        }
    }
    format_aligned_table(&rows, 8)
}

pub(crate) fn format_aligned_table(
    rows: &[Vec<String>],
    max_cols: usize,
) -> Option<(usize, usize, String)> {
    if rows.is_empty() {
        return None;
    }
    let clean: Vec<Vec<String>> = rows
        .iter()
        .map(|r| r.iter().take(max_cols).map(|c| truncate_cell(c, 18)).collect())
        .collect();
    let col_count = clean.iter().map(Vec::len).max().unwrap_or(0).clamp(1, max_cols.max(1));
    let mut widths = vec![1usize; col_count];
    for r in &clean {
        for (i, c) in r.iter().enumerate().take(col_count) {
            widths[i] = widths[i].max(c.chars().count());
        }
    }
    let fmt_row = |cells: &[String]| -> String {
        (0..col_count)
            .map(|i| {
                let s = cells.get(i).map(String::as_str).unwrap_or("");
                let pad = widths[i].saturating_sub(s.chars().count());
                format!("{s}{}", " ".repeat(pad))
            })
            .collect::<Vec<_>>()
            .join(" │ ")
    };
    let mut out_lines = Vec::with_capacity(clean.len() + 1);
    out_lines.push(fmt_row(&clean[0]));
    if clean.len() > 1 {
        let sep_line = widths.iter().map(|&w| "─".repeat(w)).collect::<Vec<_>>().join("─┼─");
        out_lines.push(sep_line);
        for r in &clean[1..] {
            out_lines.push(fmt_row(r));
        }
    }
    Some((col_count, clean.len(), out_lines.join("\n")))
}

fn parse_delimited_row(line: &str, sep: char, max_cols: usize) -> Vec<String> {
    let mut cols = Vec::new();
    let mut cur = String::new();
    let mut in_quotes = false;
    let mut chars = line.chars().peekable();
    while let Some(ch) = chars.next() {
        if ch == '"' {
            if in_quotes && chars.peek() == Some(&'"') {
                cur.push('"');
                let _ = chars.next();
            } else {
                in_quotes = !in_quotes;
            }
        } else if ch == sep && !in_quotes {
            cols.push(cur.trim().to_string());
            cur.clear();
            if cols.len() >= max_cols {
                return cols;
            }
        } else {
            cur.push(ch);
        }
    }
    if cols.len() < max_cols {
        cols.push(cur.trim().to_string());
    }
    cols
}

fn truncate_cell(s: &str, max_chars: usize) -> String {
    let cnt = s.chars().count();
    if cnt <= max_chars {
        s.to_string()
    } else {
        let head: String = s.chars().take(max_chars.saturating_sub(1)).collect();
        format!("{head}…")
    }
}

pub(crate) fn is_known_binary_ext(ext: &str) -> bool {
    matches!(
        ext,
        "exe"
            | "dll"
            | "pdb"
            | "lnk"
            | "png"
            | "jpg"
            | "jpeg"
            | "gif"
            | "webp"
            | "bmp"
            | "ico"
            | "mp4"
            | "mkv"
            | "mp3"
            | "wav"
            | "zip"
            | "7z"
            | "rar"
            | "tar"
            | "gz"
            | "pdf"
            | "docx"
            | "xlsx"
            | "pptx"
            | "wasm"
            | "db"
            | "sqlite"
    )
}

pub(crate) fn format_size(bytes: u64) -> String {
    const UNITS: [&str; 5] = ["B", "KB", "MB", "GB", "TB"];
    let mut v = bytes as f64;
    let mut i = 0;
    while v >= 1024.0 && i < UNITS.len() - 1 {
        v /= 1024.0;
        i += 1;
    }
    if i == 0 {
        format!("{bytes} B")
    } else {
        format!("{v:.1} {}", UNITS[i])
    }
}
