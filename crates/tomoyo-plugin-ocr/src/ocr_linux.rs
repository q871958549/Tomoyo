//! Native Linux offline OCR adapter powered by system `tesseract` CLI (TSV word boxes + table TSV).

use crate::ocr_engine::{clean_cjk_spaces, LangPref, OcrBox, OcrOutput};
use crate::ocr_tsv::{build_tsv_text, DecodedSpan, TextBox};
use std::path::Path;
use std::process::Command;
use std::time::Instant;

pub fn available_ocr_languages_linux() -> Vec<String> {
    let Ok(out) = Command::new("tesseract").arg("--list-langs").output() else {
        return Vec::new();
    };
    if !out.status.success() {
        return Vec::new();
    }
    String::from_utf8_lossy(&out.stdout)
        .lines()
        .skip(1)
        .map(str::trim)
        .filter(|l| !l.is_empty() && !l.starts_with("List of") && *l != "osd")
        .map(ToString::to_string)
        .collect()
}

/// Parses `tesseract <img > stdout tsv` output into `(raw_lines, cleaned_lines, boxes, tsv_text)`.
pub(crate) fn parse_tesseract_tsv(
    tsv: &str,
    raw_mode: bool,
) -> (Vec<String>, Vec<String>, Vec<OcrBox>, String) {
    type LineKey = (u32, u32, u32, u32);
    let mut grouped: Vec<(LineKey, Vec<DecodedSpan>)> = Vec::new();
    let mut heights: Vec<u32> = Vec::new();

    for (idx, row) in tsv.lines().enumerate() {
        if idx == 0 && row.starts_with("level\t") {
            continue;
        }
        let cols: Vec<&str> = row.split('\t').collect();
        if cols.len() < 12 {
            continue;
        }
        let level: u32 = cols[0].trim().parse().unwrap_or(0);
        if level != 5 {
            continue;
        }
        let text = cols[11..].join("\t");
        let trimmed = text.trim();
        if trimmed.is_empty() {
            continue;
        }
        let page: u32 = cols[1].trim().parse().unwrap_or(0);
        let block: u32 = cols[2].trim().parse().unwrap_or(0);
        let par: u32 = cols[3].trim().parse().unwrap_or(0);
        let line: u32 = cols[4].trim().parse().unwrap_or(0);
        let left: u32 = cols[6].trim().parse().unwrap_or(0);
        let top: u32 = cols[7].trim().parse().unwrap_or(0);
        let width: u32 = cols[8].trim().parse().unwrap_or(0);
        let height: u32 = cols[9].trim().parse().unwrap_or(0);
        if width == 0 || height == 0 {
            continue;
        }
        let conf_pct: f32 = cols[10].trim().parse().unwrap_or(0.0);
        let conf = if conf_pct < 0.0 { 0.0 } else { (conf_pct / 100.0).clamp(0.0, 1.0) };
        let bx = TextBox {
            x0: left,
            y0: top,
            x1: left.saturating_add(width),
            y1: top.saturating_add(height),
        };
        heights.push(height);
        let span = DecodedSpan { bx, text: trimmed.to_string(), conf };
        let key: LineKey = (page, block, par, line);
        if let Some((_, list)) = grouped.iter_mut().find(|(k, _)| *k == key) {
            list.push(span);
        } else {
            grouped.push((key, vec![span]));
        }
    }

    if grouped.is_empty() {
        return (Vec::new(), Vec::new(), Vec::new(), String::new());
    }

    heights.sort_unstable();
    let median_h = heights.get(heights.len() / 2).copied().unwrap_or(20).max(8);

    let mut raw_lines = Vec::with_capacity(grouped.len());
    let mut lines = Vec::with_capacity(grouped.len());
    let mut boxes = Vec::new();
    let mut tsv_input: Vec<(bool, Vec<DecodedSpan>)> = Vec::with_capacity(grouped.len());
    let mut prev_block: Option<(u32, u32)> = None;

    for (line_idx, ((page, block, _par, _line), mut spans)) in grouped.into_iter().enumerate() {
        spans.sort_by_key(|s| s.bx.x0);
        let raw_line = spans.iter().map(|s| s.text.as_str()).collect::<Vec<_>>().join(" ");
        let clean_line = if raw_mode { raw_line.clone() } else { clean_cjk_spaces(&raw_line) };
        for sp in &spans {
            boxes.push(OcrBox {
                x0: sp.bx.x0,
                y0: sp.bx.y0,
                x1: sp.bx.x1,
                y1: sp.bx.y1,
                text: sp.text.clone(),
                line_idx,
                conf: sp.conf,
            });
        }
        let col_break = prev_block.is_some_and(|pb| pb != (page, block));
        prev_block = Some((page, block));
        raw_lines.push(raw_line);
        lines.push(clean_line);
        tsv_input.push((col_break, spans));
    }

    let tsv_text = build_tsv_text(&tsv_input, median_h);
    (raw_lines, lines, boxes, tsv_text)
}

pub fn recognize_image_linux(
    path: &Path,
    pref: LangPref,
    raw_mode: bool,
) -> Result<OcrOutput, String> {
    let started = Instant::now();
    if !path.is_file() {
        return Err(format!("图片文件不存在: {}", path.display()));
    }
    let installed = available_ocr_languages_linux();
    if installed.is_empty() {
        return Err(
            "未检测到 tesseract 或任何语言包。Arch/CachyOS 请安装: sudo pacman -S tesseract tesseract-data-eng tesseract-data-chi_sim"
                .into(),
        );
    }

    let has = |name: &str| installed.iter().any(|l| l.eq_ignore_ascii_case(name));
    let has_zh = has("chi_sim");
    let has_en = has("eng");
    let (tess_lang, lang_note) = match pref {
        LangPref::En => {
            if has_en {
                ("eng".to_string(), None)
            } else {
                (installed[0].clone(), Some(format!("未安装英文 eng 语言包（当前仅 {:?}），已回退使用默认语言。", installed)))
            }
        }
        LangPref::Zh => {
            if has_zh && has_en {
                ("chi_sim+eng".to_string(), None)
            } else if has_zh {
                ("chi_sim".to_string(), None)
            } else {
                let fb = if has_en { "eng".to_string() } else { installed[0].clone() };
                (fb, Some("未检测到中文 tessdata (chi_sim)，已回退英文识别。Arch/CachyOS 可执行: sudo pacman -S tesseract-data-chi_sim".into()))
            }
        }
        LangPref::Auto => {
            if has_zh && has_en {
                ("chi_sim+eng".to_string(), None)
            } else if has_zh {
                ("chi_sim".to_string(), None)
            } else if has_en {
                (
                    "eng".to_string(),
                    Some("当前仅检测到英文 Tesseract 语言包 (eng)；若需中英混排识字请安装 tesseract-data-chi_sim".into()),
                )
            } else {
                (installed[0].clone(), None)
            }
        }
    };

    let run = |psm: Option<&str>, tsv_mode: bool| {
        let mut cmd = Command::new("tesseract");
        cmd.arg(path).arg("stdout").args(["-l", &tess_lang]);
        if let Some(p) = psm {
            cmd.args(["--psm", p]);
        }
        if tsv_mode {
            cmd.arg("tsv");
        }
        cmd.output()
    };

    let tsv_out = match run(Some("6"), true) {
        Ok(o) if o.status.success() => Some(o),
        _ => run(None, true).ok().filter(|o| o.status.success()),
    };

    let src_dims = read_png_dims(path).unwrap_or((0, 0));

    if let Some(out) = tsv_out {
        let stdout = String::from_utf8_lossy(&out.stdout);
        let (raw_lines, lines, boxes, tsv_text) = parse_tesseract_tsv(&stdout, raw_mode);
        if !lines.is_empty() {
            let raw_text = raw_lines.join("\n");
            let text = lines.join("\n");
            return Ok(OcrOutput {
                tsv_text: if tsv_text.is_empty() { text.clone() } else { tsv_text },
                text,
                raw_text,
                lines,
                boxes,
                lang_tag: format!("tesseract:{tess_lang}"),
                src_dims,
                proc_dims: src_dims,
                elapsed_ms: started.elapsed().as_millis() as u64,
                lang_note,
            });
        }
    }

    let out = match run(Some("6"), false) {
        Ok(o) if o.status.success() => o,
        _ => run(None, false).map_err(|e| format!("调用 tesseract 失败: {e}"))?,
    };
    if !out.status.success() {
        let stderr = String::from_utf8_lossy(&out.stderr);
        return Err(format!("Tesseract 识别失败: {}", stderr.trim()));
    }

    let stdout = String::from_utf8_lossy(&out.stdout);
    let raw_lines: Vec<String> = stdout
        .lines()
        .map(str::trim_end)
        .filter(|l| !l.trim().is_empty())
        .map(ToString::to_string)
        .collect();
    let raw_text = raw_lines.join("\n");
    let lines: Vec<String> = if raw_mode {
        raw_lines
    } else {
        raw_lines.iter().map(|l| clean_cjk_spaces(l)).collect()
    };
    let text = lines.join("\n");

    Ok(OcrOutput {
        tsv_text: text.clone(),
        text,
        raw_text,
        lines,
        boxes: Vec::new(),
        lang_tag: format!("tesseract:{tess_lang}"),
        src_dims,
        proc_dims: src_dims,
        elapsed_ms: started.elapsed().as_millis() as u64,
        lang_note,
    })
}

fn read_png_dims(path: &Path) -> Option<(u32, u32)> {
    use std::io::Read;
    let mut f = std::fs::File::open(path).ok()?;
    let mut hdr = [0u8; 24];
    if f.read_exact(&mut hdr).is_err() || &hdr[0..8] != b"\x89PNG\r\n\x1a\n" {
        return None;
    }
    let w = u32::from_be_bytes([hdr[16], hdr[17], hdr[18], hdr[19]]);
    let h = u32::from_be_bytes([hdr[20], hdr[21], hdr[22], hdr[23]]);
    Some((w, h))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_tesseract_tsv_into_boxes_cleaned_cjk_and_table_tsv() {
        let sample = "\
level\tpage_num\tblock_num\tpar_num\tline_num\tword_num\tleft\ttop\twidth\theight\tconf\ttext
4\t1\t1\t1\t1\t0\t10\t20\t400\t20\t-1\t
5\t1\t1\t1\t1\t1\t20\t20\t40\t20\t95.5\t名称
5\t1\t1\t1\t1\t2\t180\t20\t80\t20\t92.0\tTomoyo
5\t1\t1\t1\t2\t1\t20\t50\t40\t20\t96.0\t版本
5\t1\t1\t1\t2\t2\t180\t50\t60\t20\t88.0\tv4.0
5\t1\t2\t1\t1\t1\t20\t90\t36\t20\t91.0\t你好
5\t1\t2\t1\t1\t2\t60\t90\t36\t20\t90.0\t世界
malformed_row_ignored";
        let (_raw, lines, boxes, tsv) = parse_tesseract_tsv(sample, false);
        assert_eq!(lines, vec!["名称 Tomoyo", "版本 v4.0", "你好世界"]);
        assert_eq!(boxes.len(), 6);
        assert_eq!(boxes[0], OcrBox { x0: 20, y0: 20, x1: 60, y1: 40, text: "名称".into(), line_idx: 0, conf: 0.955 });
        assert_eq!(boxes[5].line_idx, 2);
        assert_eq!(tsv, "名称\tTomoyo\n版本\tv4.0\n\n你好世界");
    }
}
