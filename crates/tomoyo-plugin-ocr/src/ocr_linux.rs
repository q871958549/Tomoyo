//! Native Linux dual-engine offline OCR: PP-OCRv4 Mobile (via dynamic `libonnxruntime.so`) + `tesseract` TSV fallback.

use crate::ocr_engine::{clean_cjk_spaces, EnginePref, LangPref, OcrBox, OcrOutput};
use crate::ocr_tsv::{build_tsv_text, DecodedSpan};
use crate::ppocr_det::TextBox;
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

fn unfilter_png_row(filt: u8, row: &mut [u8], prev: &[u8], bpp: usize) -> Result<(), String> {
    match filt {
        0 => {}
        1 => for i in bpp..row.len() { row[i] = row[i].wrapping_add(row[i - bpp]); }
        2 => for i in 0..row.len() { row[i] = row[i].wrapping_add(prev[i]); }
        3 => for i in 0..row.len() {
            let l = if i >= bpp { row[i - bpp] as u16 } else { 0 };
            row[i] = row[i].wrapping_add(((l + prev[i] as u16) / 2) as u8);
        }
        4 => for i in 0..row.len() {
            let (a, b, c) = (
                if i >= bpp { row[i - bpp] as i32 } else { 0 },
                prev[i] as i32,
                if i >= bpp { prev[i - bpp] as i32 } else { 0 },
            );
            let p = a + b - c;
            let paeth = match ((p - a).abs(), (p - b).abs(), (p - c).abs()) {
                (da, db, dc) if da <= db && da <= dc => a,
                (_, db, dc) if db <= dc => b,
                _ => c,
            };
            row[i] = row[i].wrapping_add(paeth as u8);
        }
        _ => return Err("不支持的 PNG 滤镜类型".into()),
    }
    Ok(())
}

pub(crate) fn decode_png_bytes_bgra(raw: &[u8]) -> Result<(u32, u32, Vec<u8>), String> {
    use std::io::Read;
    if raw.len() < 33 || &raw[0..8] != b"\x89PNG\r\n\x1a\n" { return Err("无效 PNG 文件头".into()); }
    let (mut pos, mut w, mut h, mut bpp, mut idat) = (8usize, 0u32, 0u32, 0usize, Vec::new());
    while pos + 12 <= raw.len() {
        let len = u32::from_be_bytes([raw[pos], raw[pos + 1], raw[pos + 2], raw[pos + 3]]) as usize;
        let kind = &raw[pos + 4..pos + 8];
        let d0 = pos + 8;
        if d0 + len + 4 > raw.len() { break; }
        let data = &raw[d0..d0 + len];
        if kind == b"IHDR" && data.len() >= 13 {
            w = u32::from_be_bytes([data[0], data[1], data[2], data[3]]);
            h = u32::from_be_bytes([data[4], data[5], data[6], data[7]]);
            if data[8] != 8 || data[12] != 0 { return Err("仅直接解码 8bit 非隔行 PNG".into()); }
            bpp = match data[9] { 0 => 1, 2 => 3, 4 => 2, 6 => 4, _ => return Err("非灰度/RGB PNG".into()) };
        } else if kind == b"IDAT" {
            idat.extend_from_slice(data);
        } else if kind == b"IEND" {
            break;
        }
        pos = d0 + len + 4;
    }
    let stride = (w as usize).checked_mul(bpp).ok_or("PNG 尺寸溢出")?;
    let need = (stride + 1).checked_mul(h as usize).ok_or("PNG 尺寸溢出")?;
    if w == 0 || h == 0 || bpp == 0 || idat.is_empty() { return Err("缺少有效 IHDR/IDAT".into()); }
    let mut inflated = Vec::with_capacity(need);
    flate2::read::ZlibDecoder::new(idat.as_slice()).read_to_end(&mut inflated).map_err(|e| format!("zlib 解压失败: {e}"))?;
    if inflated.len() < need { return Err("PNG 像素数据不完整".into()); }
    let mut bgra = Vec::with_capacity((w as usize) * (h as usize) * 4);
    let mut prev = vec![0u8; stride];
    for r in 0..(h as usize) {
        let off = r * (stride + 1);
        let filt = inflated[off];
        let row = &mut inflated[off + 1..off + 1 + stride];
        unfilter_png_row(filt, row, &prev, bpp)?;
        prev.copy_from_slice(row);
        match bpp {
            1 => {
                for &g in row.iter() { bgra.extend_from_slice(&[g, g, g, 255]); }
            }
            2 => {
                for px in row.as_chunks::<2>().0 { bgra.extend_from_slice(&[px[0], px[0], px[0], 255]); }
            }
            3 => {
                for px in row.as_chunks::<3>().0 { bgra.extend_from_slice(&[px[2], px[1], px[0], 255]); }
            }
            _ => {
                for px in row.as_chunks::<4>().0 { bgra.extend_from_slice(&[px[2], px[1], px[0], 255]); }
            }
        }
    }
    Ok((w, h, bgra))
}

pub(crate) fn parse_ppm_p6_bgra(raw: &[u8]) -> Result<(u32, u32, Vec<u8>), String> {
    if !raw.starts_with(b"P6") { return Err("无效 PPM 头".into()); }
    let (mut i, mut toks) = (2usize, [0u32; 3]);
    for tok in &mut toks {
        loop {
            while i < raw.len() && raw[i].is_ascii_whitespace() { i += 1; }
            if i < raw.len() && raw[i] == b'#' { while i < raw.len() && raw[i] != b'\n' { i += 1; } } else { break; }
        }
        let s = i;
        while i < raw.len() && !raw[i].is_ascii_whitespace() { i += 1; }
        *tok = std::str::from_utf8(&raw[s..i]).ok().and_then(|v| v.parse().ok()).ok_or("无效 PPM 参数")?;
    }
    if i >= raw.len() || !raw[i].is_ascii_whitespace() || toks[2] != 255 { return Err("不支持的 PPM 格式".into()); }
    let pixels = &raw[i + 1..];
    let need = (toks[0] as usize).checked_mul(toks[1] as usize).and_then(|n| n.checked_mul(3)).ok_or("PPM 尺寸溢出")?;
    if pixels.len() < need { return Err("PPM 像素数据不足".into()); }
    let mut bgra = Vec::with_capacity((toks[0] as usize) * (toks[1] as usize) * 4);
    for px in pixels[..need].as_chunks::<3>().0 { bgra.extend_from_slice(&[px[2], px[1], px[0], 255]); }
    Ok((toks[0], toks[1], bgra))
}

fn decode_image_bgra_linux(path: &Path) -> Result<(u32, u32, Vec<u8>), String> {
    if path.extension().and_then(|e| e.to_str()).is_some_and(|e| e.eq_ignore_ascii_case("png"))
        && let Ok(bytes) = std::fs::read(path)
        && let Ok(res) = decode_png_bytes_bgra(&bytes)
    {
        return Ok(res);
    }
    let out = Command::new("ffmpeg")
        .args(["-loglevel", "error", "-i"]).arg(path)
        .args(["-frames:v", "1", "-pix_fmt", "rgb24", "-f", "image2pipe", "-vcodec", "ppm", "-"])
        .output().map_err(|e| format!("调用 ffmpeg 转码失败: {e}"))?;
    if !out.status.success() { return Err("ffmpeg 转码失败".into()); }
    parse_ppm_p6_bgra(&out.stdout)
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
        if idx == 0 && row.starts_with("level\t") { continue; }
        let cols: Vec<&str> = row.split('\t').collect();
        if cols.len() < 12 || cols[0].trim().parse::<u32>().unwrap_or(0) != 5 { continue; }
        let text = cols[11..].join("\t");
        let trimmed = text.trim();
        if trimmed.is_empty() { continue; }
        let (page, block, par, line) = (
            cols[1].trim().parse().unwrap_or(0), cols[2].trim().parse().unwrap_or(0),
            cols[3].trim().parse().unwrap_or(0), cols[4].trim().parse().unwrap_or(0),
        );
        let (left, top, width, height): (u32, u32, u32, u32) = (
            cols[6].trim().parse().unwrap_or(0), cols[7].trim().parse().unwrap_or(0),
            cols[8].trim().parse().unwrap_or(0), cols[9].trim().parse().unwrap_or(0),
        );
        if width == 0 || height == 0 { continue; }
        let conf_pct: f32 = cols[10].trim().parse().unwrap_or(0.0);
        let conf = if conf_pct < 0.0 { 0.0 } else { (conf_pct / 100.0).clamp(0.0, 1.0) };
        let bx = TextBox { x0: left, y0: top, x1: left.saturating_add(width), y1: top.saturating_add(height) };
        heights.push(height);
        let span = DecodedSpan { bx, text: trimmed.to_string(), conf };
        let key: LineKey = (page, block, par, line);
        if let Some((_, list)) = grouped.iter_mut().find(|(k, _)| *k == key) {
            list.push(span);
        } else {
            grouped.push((key, vec![span]));
        }
    }

    if grouped.is_empty() { return (Vec::new(), Vec::new(), Vec::new(), String::new()); }
    heights.sort_unstable();
    let median_h = heights.get(heights.len() / 2).copied().unwrap_or(20).max(8);

    let (mut raw_lines, mut lines, mut boxes) = (Vec::with_capacity(grouped.len()), Vec::with_capacity(grouped.len()), Vec::new());
    let mut tsv_input: Vec<(bool, Vec<DecodedSpan>)> = Vec::with_capacity(grouped.len());
    let mut prev_block: Option<(u32, u32)> = None;

    for (line_idx, ((page, block, _, _), mut spans)) in grouped.into_iter().enumerate() {
        spans.sort_by_key(|s| s.bx.x0);
        let raw_line = spans.iter().map(|s| s.text.as_str()).collect::<Vec<_>>().join(" ");
        let clean_line = if raw_mode { raw_line.clone() } else { clean_cjk_spaces(&raw_line) };
        for sp in &spans {
            boxes.push(OcrBox {
                x0: sp.bx.x0, y0: sp.bx.y0, x1: sp.bx.x1, y1: sp.bx.y1,
                text: sp.text.clone(), line_idx, conf: sp.conf, char_xs: Vec::new(),
            });
        }
        let col_break = prev_block.is_some_and(|pb| pb != (page, block));
        prev_block = Some((page, block));
        raw_lines.push(raw_line);
        lines.push(clean_line);
        tsv_input.push((col_break, spans));
    }
    (raw_lines, lines, boxes, build_tsv_text(&tsv_input, median_h))
}

pub fn recognize_image_linux(
    path: &Path,
    pref: LangPref,
    raw_mode: bool,
    engine_pref: EnginePref,
) -> Result<OcrOutput, String> {
    let started = Instant::now();
    if !path.is_file() {
        return Err(format!("图片文件不存在: {}", path.display()));
    }

    let mut ppocr_note: Option<String> = None;
    let ppocr_ok = crate::ppocr_models::ppocr_status().installed;
    if !raw_mode && engine_pref != EnginePref::Winrt {
        if ppocr_ok {
            if let Ok((src_w, src_h, bgra)) = decode_image_bgra_linux(path) {
                match crate::ppocr_rec::recognize_bgra_with_ppocr(&bgra, src_w, src_h) {
                    Ok(res) if !res.lines.is_empty() => {
                        let text = res.lines.join("\n");
                        return Ok(OcrOutput {
                            raw_text: text.clone(), text, tsv_text: res.tsv_text, lines: res.lines, boxes: res.boxes,
                            lang_tag: "PP-OCRv4".into(), src_dims: (src_w, src_h), proc_dims: (src_w, src_h),
                            elapsed_ms: started.elapsed().as_millis() as u64, lang_note: None,
                        });
                    }
                    Ok(_) => {}
                    Err(e) => {
                        ppocr_note = Some(format!("PP-OCRv4 推理异常，已自动回退 Tesseract：{e}"));
                    }
                }
            }
        } else if engine_pref == EnginePref::Ppocr {
            ppocr_note = Some("尚未安装离线 PP-OCRv4 模型包，已回退 Tesseract（可输入 `ocr setup` 一键安装）。".into());
        }
    }

    let installed = available_ocr_languages_linux();
    if installed.is_empty() {
        return Err(
            "未检测到 tesseract 或任何语言包。Arch/CachyOS 请安装: sudo pacman -S tesseract tesseract-data-eng tesseract-data-chi_sim"
                .into(),
        );
    }
    let has = |name: &str| installed.iter().any(|l| l.eq_ignore_ascii_case(name));
    let (has_zh, has_en) = (has("chi_sim"), has("eng"));
    let (tess_lang, mut lang_note) = match pref {
        LangPref::En if has_en => ("eng".to_string(), None),
        LangPref::En => (installed[0].clone(), Some(format!("未安装英文 eng 语言包（当前仅 {:?}），已回退默认语言。", installed))),
        LangPref::Zh if has_zh && has_en => ("chi_sim+eng".to_string(), None),
        LangPref::Zh if has_zh => ("chi_sim".to_string(), None),
        LangPref::Zh => (
            if has_en { "eng".into() } else { installed[0].clone() },
            Some("未检测到中文 tessdata (chi_sim)，已回退英文识别。Arch/CachyOS 可执行: sudo pacman -S tesseract-data-chi_sim".into()),
        ),
        LangPref::Auto if has_zh && has_en => ("chi_sim+eng".to_string(), None),
        LangPref::Auto if has_zh => ("chi_sim".to_string(), None),
        LangPref::Auto if has_en => ("eng".into(), Some("当前仅检测到英文 Tesseract 语言包 (eng)；若需中英混排请安装 tesseract-data-chi_sim".into())),
        LangPref::Auto => (installed[0].clone(), None),
    };
    if lang_note.is_none() { lang_note = ppocr_note; }

    let run = |psm: Option<&str>, tsv_mode: bool| {
        let mut cmd = Command::new("tesseract");
        cmd.arg(path).arg("stdout").args(["-l", &tess_lang]);
        if let Some(p) = psm { cmd.args(["--psm", p]); }
        if tsv_mode { cmd.arg("tsv"); }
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
                text, raw_text, lines, boxes,
                lang_tag: format!("tesseract:{tess_lang}"),
                src_dims, proc_dims: src_dims,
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
        return Err(format!("Tesseract 识别失败: {}", String::from_utf8_lossy(&out.stderr).trim()));
    }
    let stdout = String::from_utf8_lossy(&out.stdout);
    let raw_lines: Vec<String> = stdout.lines().map(str::trim_end).filter(|l| !l.trim().is_empty()).map(ToString::to_string).collect();
    let raw_text = raw_lines.join("\n");
    let lines: Vec<String> = if raw_mode { raw_lines } else { raw_lines.iter().map(|l| clean_cjk_spaces(l)).collect() };
    let text = lines.join("\n");
    Ok(OcrOutput {
        tsv_text: text.clone(), text, raw_text, lines, boxes: Vec::new(),
        lang_tag: format!("tesseract:{tess_lang}"),
        src_dims, proc_dims: src_dims,
        elapsed_ms: started.elapsed().as_millis() as u64, lang_note,
    })
}

fn read_png_dims(path: &Path) -> Option<(u32, u32)> {
    use std::io::Read;
    let mut f = std::fs::File::open(path).ok()?;
    let mut hdr = [0u8; 24];
    if f.read_exact(&mut hdr).is_err() || &hdr[0..8] != b"\x89PNG\r\n\x1a\n" { return None; }
    Some((
        u32::from_be_bytes([hdr[16], hdr[17], hdr[18], hdr[19]]),
        u32::from_be_bytes([hdr[20], hdr[21], hdr[22], hdr[23]]),
    ))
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
        assert_eq!(boxes[0], OcrBox { x0: 20, y0: 20, x1: 60, y1: 40, text: "名称".into(), line_idx: 0, conf: 0.955, char_xs: Vec::new() });
        assert_eq!(boxes[5].line_idx, 2);
        assert_eq!(tsv, "名称\tTomoyo\n版本\tv4.0\n\n你好世界");
    }

    #[test]
    fn decodes_minimal_png_and_ppm_to_bgra() {
        use std::io::Write;
        let mut png = Vec::from(&b"\x89PNG\r\n\x1a\n"[..]);
        let mut chunk = |tag: &[u8; 4], data: &[u8]| {
            png.extend_from_slice(&(data.len() as u32).to_be_bytes());
            png.extend_from_slice(tag);
            png.extend_from_slice(data);
            png.extend_from_slice(&[0u8; 4]);
        };
        chunk(b"IHDR", &[0, 0, 0, 2, 0, 0, 0, 1, 8, 2, 0, 0, 0]);
        let mut enc = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::fast());
        enc.write_all(&[1, 10, 20, 30, 5, 0, 0]).unwrap();
        chunk(b"IDAT", &enc.finish().unwrap());
        chunk(b"IEND", &[]);
        assert_eq!(decode_png_bytes_bgra(&png).unwrap(), (2, 1, vec![30, 20, 10, 255, 30, 20, 15, 255]));
        assert_eq!(parse_ppm_p6_bgra(b"P6\n2 1\n255\n\x0a\x14\x1e\x28\x32\x3c").unwrap(), (2, 1, vec![30, 20, 10, 255, 60, 50, 40, 255]));
    }
}
