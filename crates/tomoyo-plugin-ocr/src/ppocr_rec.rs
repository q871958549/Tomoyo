//! Pure-Rust PP-OCRv4 SVTR recognition preprocessing, width-bucketed batching, CTC decoding, and layout assembly.

use crate::ocr_engine::OcrBox;
use crate::ocr_postprocess::clean_cjk_spaces;
use crate::ocr_preprocess::{estimate_bg_rgb, pad_bgra};
use crate::ocr_tsv::{build_tsv_text, DecodedSpan};
use crate::ort_ffi::OrtSessionHandle;
use crate::ppocr_det::{extract_det_boxes, prepare_det_input, TextBox};
use crate::ppocr_layout::{join_line_spans, median_box_height, order_reading_lines};
use crate::ppocr_models::model_paths;
use std::path::Path;
use std::sync::OnceLock;

pub struct PpocrResult {
    pub lines: Vec<String>,
    pub tsv_text: String,
    pub boxes: Vec<OcrBox>,
}

const REC_H: u32 = 48;

struct PpocrRuntime {
    det: OrtSessionHandle,
    rec: OrtSessionHandle,
    dict: Vec<String>,
    dll_path: std::path::PathBuf,
}

static PPOCR_RUNTIME: OnceLock<Result<PpocrRuntime, String>> = OnceLock::new();

pub fn load_ppocr_dict(path: &Path) -> Result<Vec<String>, String> {
    let raw = std::fs::read_to_string(path).map_err(|e| format!("读取字典失败: {e}"))?;
    let mut list = Vec::with_capacity(6700);
    list.push(String::new());
    for line in raw.lines() {
        list.push(line.trim_end_matches(&['\r', '\n'][..]).to_string());
    }
    list.push(" ".to_string());
    Ok(list)
}

fn runtime() -> Result<&'static PpocrRuntime, String> {
    let paths = model_paths();
    let res = PPOCR_RUNTIME.get_or_init(|| {
        let det = OrtSessionHandle::load(&paths.ort_dll, &paths.det_onnx)?;
        let rec = OrtSessionHandle::load(&paths.ort_dll, &paths.rec_onnx)?;
        let dict = load_ppocr_dict(&paths.dict_txt)?;
        Ok(PpocrRuntime { det, rec, dict, dll_path: paths.ort_dll })
    });
    res.as_ref().map_err(Clone::clone)
}

/// Crops `bx` from `bgra` and bilinearly scales to `[3, 48, rec_w]` BGR normalized `[-1, 1]`.
pub fn prepare_rec_crop(bgra: &[u8], src_w: u32, src_h: u32, bx: TextBox) -> (Vec<f32>, u32) {
    let crop_w = bx.x1.saturating_sub(bx.x0).max(1);
    let crop_h = bx.y1.saturating_sub(bx.y0).max(1);
    let rec_w = ((crop_w as f32 * REC_H as f32 / crop_h as f32).ceil() as u32).clamp(48, 1600);
    let plane = (rec_w as usize) * (REC_H as usize);
    let mut tensor = vec![0.0f32; plane * 3];
    let sx = crop_w as f32 / rec_w as f32;
    let sy = crop_h as f32 / REC_H as f32;
    let (uw, uh) = (src_w as usize, src_h as usize);

    for y in 0..(REC_H as usize) {
        let fy = bx.y0 as f32 + ((y as f32 + 0.5) * sy - 0.5).clamp(0.0, (crop_h - 1) as f32);
        let y0 = (fy.floor() as usize).min(uh - 1);
        let y1 = (y0 + 1).min(uh - 1);
        let wy = fy - y0 as f32;
        for x in 0..(rec_w as usize) {
            let fx = bx.x0 as f32 + ((x as f32 + 0.5) * sx - 0.5).clamp(0.0, (crop_w - 1) as f32);
            let x0 = (fx.floor() as usize).min(uw - 1);
            let x1 = (x0 + 1).min(uw - 1);
            let wx = fx - x0 as f32;
            let (i00, i10, i01, i11) = ((y0 * uw + x0) * 4, (y0 * uw + x1) * 4, (y1 * uw + x0) * 4, (y1 * uw + x1) * 4);
            let out_i = y * (rec_w as usize) + x;
            for ch in 0..3 {
                let t0 = bgra[i00 + ch] as f32 * (1.0 - wx) + bgra[i10 + ch] as f32 * wx;
                let t1 = bgra[i01 + ch] as f32 * (1.0 - wx) + bgra[i11 + ch] as f32 * wx;
                let v = (t0 * (1.0 - wy) + t1 * wy) / 255.0;
                tensor[ch * plane + out_i] = (v - 0.5) / 0.5;
            }
        }
    }
    (tensor, rec_w)
}

/// Decodes `[T, C]` CTC logits via greedy argmax, returning `(text, mean_conf, per_char_norm_xs)`.
pub fn ctc_greedy_decode_with_spans(
    logits: &[f32], steps: usize, norm_steps: f32, classes: usize, dict: &[String],
) -> (String, f32, Vec<[f32; 2]>) {
    if steps == 0 || classes == 0 || logits.len() < steps * classes {
        return (String::new(), 0.0, Vec::new());
    }
    let denom = norm_steps.max(1.0);
    let mut raw_chars: Vec<(char, [f32; 2])> = Vec::new();
    let mut prev = 0usize;
    let mut conf_sum = 0.0f32;
    let mut conf_cnt = 0usize;
    let mut run_start = 0usize;
    let mut run_tok: Option<&str> = None;
    let flush_run = |out: &mut Vec<(char, [f32; 2])>, tok: &str, t0: usize, t1: usize| {
        let n = tok.chars().count().max(1);
        let x0 = (t0 as f32 / denom).clamp(0.0, 1.0);
        let x1 = ((t1 + 1) as f32 / denom).clamp(0.0, 1.0).max((x0 + 0.001).min(1.0));
        for (i, ch) in tok.chars().enumerate() {
            let a = x0 + (x1 - x0) * (i as f32 / n as f32);
            let b = x0 + (x1 - x0) * ((i + 1) as f32 / n as f32);
            out.push((ch, [a.clamp(0.0, 1.0), b.clamp(0.0, 1.0)]));
        }
    };
    for t in 0..steps {
        let row = &logits[t * classes..(t + 1) * classes];
        let (mut best_i, mut best_v) = (0usize, f32::NEG_INFINITY);
        for (i, &v) in row.iter().enumerate() {
            if v > best_v { best_v = v; best_i = i; }
        }
        if best_i != prev {
            if let Some(tok) = run_tok.take() {
                flush_run(&mut raw_chars, tok, run_start, t.saturating_sub(1));
            }
            if best_i != 0 && let Some(tok) = dict.get(best_i) {
                run_start = t;
                run_tok = Some(tok.as_str());
                conf_sum += best_v;
                conf_cnt += 1;
            }
        }
        prev = best_i;
    }
    if let Some(tok) = run_tok.take() {
        flush_run(&mut raw_chars, tok, run_start, steps - 1);
    }
    let first = raw_chars.iter().position(|(c, _)| !c.is_whitespace()).unwrap_or(raw_chars.len());
    let last = raw_chars.iter().rposition(|(c, _)| !c.is_whitespace()).map(|i| i + 1).unwrap_or(first);
    let trimmed = &raw_chars[first..last];
    let text: String = trimmed.iter().map(|(c, _)| *c).collect();
    let xs: Vec<[f32; 2]> = trimmed.iter().map(|(_, p)| *p).collect();
    let mean_conf = if conf_cnt > 0 { conf_sum / conf_cnt as f32 } else { 0.0 };
    (text, mean_conf, xs)
}

type RecDecodeOut = (String, f32, Vec<[f32; 2]>);

fn char_width_weight(c: char) -> f32 {
    if c.is_whitespace() { 0.55 }
    else if matches!(c, '\u{3000}'..='\u{9FFF}' | '\u{F900}'..='\u{FAFF}' | '\u{FF00}'..='\u{FFEF}') { 1.9 }
    else if c.is_ascii_uppercase() { 1.15 }
    else { 0.95 }
}

pub(crate) fn expand_ctc_char_spans(text: &str, peaks: &[[f32; 2]]) -> Vec<[f32; 2]> {
    let chars: Vec<char> = text.chars().collect();
    let n = chars.len();
    if n == 0 || peaks.len() != n { return peaks.to_vec(); }
    let w: Vec<f32> = chars.iter().map(|&c| char_width_weight(c)).collect();
    let c: Vec<f32> = peaks.iter().map(|p| 0.5 * (p[0] + p[1])).collect();
    if n == 1 {
        let half = (0.5 * (peaks[0][1] - peaks[0][0])).clamp(0.28, 0.45);
        return vec![[(c[0] - half).max(0.0), (c[0] + half).min(1.0)]];
    }
    let mut ratios: Vec<f32> = (0..n - 1)
        .map(|i| (c[i + 1] - c[i]).max(0.002) / (0.5 * (w[i] + w[i + 1])))
        .collect();
    ratios.sort_by(|a, b| a.total_cmp(b));
    let unit_w = ratios[ratios.len() / 2];
    let half: Vec<f32> = (0..n).map(|i| (0.54 * w[i] * unit_w).max(0.5 * (peaks[i][1] - peaks[i][0]))).collect();
    let mut l: Vec<f32> = (0..n).map(|i| (c[i] - half[i]).max(0.0)).collect();
    let mut r: Vec<f32> = (0..n).map(|i| (c[i] + half[i]).min(1.0)).collect();
    for i in 0..n - 1 {
        let mid = ((c[i] * w[i + 1] + c[i + 1] * w[i]) / (w[i] + w[i + 1])).clamp(0.0, 1.0);
        if (c[i + 1] - c[i]) <= (half[i] + half[i + 1]) * 1.35 {
            r[i] = mid;
            l[i + 1] = mid;
        } else {
            r[i] = r[i].min(mid);
            l[i + 1] = l[i + 1].max(mid);
        }
    }
    (0..n).map(|i| {
        let a = l[i].clamp(0.0, 1.0);
        let b = r[i].clamp(0.0, 1.0).max((a + 0.001).min(1.0));
        [a, b]
    }).collect()
}

fn align_char_xs_to_cleaned(raw: &str, raw_xs: &[[f32; 2]], clean: &str) -> Vec<[f32; 2]> {
    if raw_xs.len() != raw.chars().count() || clean.is_empty() { return Vec::new(); }
    let mut out = Vec::with_capacity(clean.chars().count());
    let mut ri = raw.chars().zip(raw_xs.iter().copied());
    for cc in clean.chars() {
        let mut found = None;
        for (rc, rx) in ri.by_ref() {
            if rc == cc { found = Some(rx); break; }
        }
        match found {
            Some(rx) => out.push(rx),
            None => return Vec::new(),
        }
    }
    out
}

struct CropTask {
    line_idx: usize,
    box_idx: usize,
    rec_w: u32,
    tensor: Vec<f32>,
}

fn run_rec_batch(rt: &PpocrRuntime, batch: &[CropTask]) -> Result<Vec<RecDecodeOut>, String> {
    let b = batch.len();
    let batch_w = batch.iter().map(|c| c.rec_w).max().unwrap_or(48).max(48);
    let dst_plane = (REC_H as usize) * (batch_w as usize);
    let mut buf = vec![0.0f32; b * 3 * dst_plane];
    for (bi, crop) in batch.iter().enumerate() {
        let src_w = crop.rec_w as usize;
        let src_plane = (REC_H as usize) * src_w;
        for ch in 0..3 {
            let s_ch = &crop.tensor[ch * src_plane..(ch + 1) * src_plane];
            let d_ch = &mut buf[(bi * 3 + ch) * dst_plane..(bi * 3 + ch + 1) * dst_plane];
            for y in 0..(REC_H as usize) {
                let s_row = &s_ch[y * src_w..(y + 1) * src_w];
                let d_row = &mut d_ch[y * (batch_w as usize)..y * (batch_w as usize) + src_w];
                d_row.copy_from_slice(s_row);
            }
        }
    }
    let (dims, out) = rt.rec.run_f32(&rt.dll_path, &buf, &[b as i64, 3, REC_H as i64, batch_w as i64])?;
    let (steps, classes) = match dims.as_slice() {
        [_, t, c] => (*t as usize, *c as usize),
        [t, c] => (*t as usize, *c as usize),
        _ => return Err(format!("意外的识别张量维度: {:?}", dims)),
    };
    let stride = steps * classes;
    Ok(batch.iter().enumerate().map(|(bi, crop)| {
        let valid_steps = (((crop.rec_w as usize) * steps) / (batch_w as usize) + 2).min(steps);
        let norm_steps = ((crop.rec_w as f32) * (steps as f32) / (batch_w as f32)).max(1.0);
        let slice = out.get(bi * stride..(bi + 1) * stride).unwrap_or(&[]);
        ctc_greedy_decode_with_spans(slice, valid_steps, norm_steps, classes, &rt.dict)
    }).collect())
}

fn run_rec_box(rt: &PpocrRuntime, bgra: &[u8], w: u32, h: u32, bx: TextBox) -> Result<RecDecodeOut, String> {
    let (tensor, rec_w) = prepare_rec_crop(bgra, w, h, bx);
    let mut res = run_rec_batch(rt, &[CropTask { line_idx: 0, box_idx: 0, rec_w, tensor }])?;
    Ok(res.pop().unwrap_or_default())
}

/// Runs PP-OCRv4 Mobile detection + width-bucketed batch recognition over raw BGRA pixels.
pub fn recognize_bgra_with_ppocr(bgra: &[u8], src_w: u32, src_h: u32) -> Result<PpocrResult, String> {
    if src_w < 2 || src_h < 2 {
        return Ok(PpocrResult { lines: Vec::new(), tsv_text: String::new(), boxes: Vec::new() });
    }
    let rt = runtime()?;
    let bg = estimate_bg_rgb(bgra, src_w, src_h);
    let (det_in, layout) = prepare_det_input(bgra, src_w, src_h, bg);
    let (_det_dims, det_out) = rt.det.run_f32(&rt.dll_path, &det_in, &[1, 3, layout.det_h as i64, layout.det_w as i64])?;
    let boxes = extract_det_boxes(&det_out, layout);
    let median_h = median_box_height(&boxes);
    let layout_lines = order_reading_lines(&boxes);

    let mut crops = Vec::with_capacity(boxes.len());
    let mut decoded: Vec<Vec<DecodedSpan>> = Vec::with_capacity(layout_lines.len());
    let mut decoded_xs: Vec<Vec<Vec<[f32; 2]>>> = Vec::with_capacity(layout_lines.len());
    for (li, line) in layout_lines.iter().enumerate() {
        let mut row = Vec::with_capacity(line.boxes.len());
        let mut xs_row = Vec::with_capacity(line.boxes.len());
        for (bi, &bx) in line.boxes.iter().enumerate() {
            let (tensor, rec_w) = prepare_rec_crop(bgra, src_w, src_h, bx);
            crops.push(CropTask { line_idx: li, box_idx: bi, rec_w, tensor });
            row.push(DecodedSpan { bx, text: String::new(), conf: 0.0 });
            xs_row.push(Vec::new());
        }
        decoded.push(row);
        decoded_xs.push(xs_row);
    }
    crops.sort_by_key(|c| c.rec_w);

    let (mut total_conf, mut box_cnt) = (0.0f32, 0usize);
    let mut start = 0usize;
    while start < crops.len() {
        let min_w = crops[start].rec_w;
        let mut end = start + 1;
        while end < crops.len() && end - start < 6 && crops[end].rec_w <= (min_w * 3) / 2 {
            end += 1;
        }
        let batch_out = run_rec_batch(rt, &crops[start..end])?;
        for (crop, (txt, conf, raw_xs)) in crops[start..end].iter().zip(batch_out) {
            if !txt.is_empty() {
                let clean = clean_cjk_spaces(&txt);
                let aligned = align_char_xs_to_cleaned(&txt, &raw_xs, clean.trim());
                decoded_xs[crop.line_idx][crop.box_idx] = expand_ctc_char_spans(clean.trim(), &aligned);
                decoded[crop.line_idx][crop.box_idx].text = clean;
                decoded[crop.line_idx][crop.box_idx].conf = conf;
                total_conf += conf;
                box_cnt += 1;
            }
        }
        start = end;
    }

    let mut lines = Vec::with_capacity(layout_lines.len());
    let mut out_boxes = Vec::with_capacity(boxes.len());
    for (li, spans) in decoded.iter().enumerate() {
        let pairs: Vec<(TextBox, String)> = spans.iter().map(|s| (s.bx, s.text.clone())).collect();
        let joined = join_line_spans(&pairs, median_h);
        if !joined.is_empty() {
            if layout_lines[li].column_break_before && !lines.is_empty() {
                lines.push(String::new());
            }
            let out_line_idx = lines.len();
            for (bi, sp) in spans.iter().enumerate() {
                let clean = sp.text.trim();
                if !clean.is_empty() {
                    out_boxes.push(OcrBox {
                        x0: sp.bx.x0, y0: sp.bx.y0, x1: sp.bx.x1, y1: sp.bx.y1,
                        text: clean.to_string(),
                        line_idx: out_line_idx,
                        conf: sp.conf.clamp(0.0, 1.0),
                        char_xs: std::mem::take(&mut decoded_xs[li][bi]),
                    });
                }
            }
            lines.push(joined);
        }
    }
    let tsv_pairs: Vec<(bool, Vec<DecodedSpan>)> = layout_lines
        .iter()
        .zip(decoded)
        .map(|(l, s)| (l.column_break_before, s))
        .collect();
    let mut tsv_text = build_tsv_text(&tsv_pairs, median_h);

    let narrow_single = boxes.len() == 1 && (boxes[0].x1 - boxes[0].x0) < src_w * 65 / 100;
    if src_h <= 80 && src_w <= 640 && (lines.is_empty() || narrow_single) {
        let (pw, ph, padded) = pad_bgra(bgra, src_w, src_h, 6, bg);
        let full_bx = TextBox { x0: 0, y0: 0, x1: pw, y1: ph };
        if let Ok((ftxt, fconf, fraw_xs)) = run_rec_box(rt, &padded, pw, ph, full_bx) && !ftxt.is_empty() {
            let clean = clean_cjk_spaces(&ftxt);
            let cur_avg = if box_cnt > 0 { total_conf / box_cnt as f32 } else { 0.0 };
            let cur_chars: usize = lines.iter().map(|s| s.chars().count()).sum();
            if lines.is_empty() || clean.chars().count() > cur_chars || (clean.chars().count() == cur_chars && fconf > cur_avg) {
                let aligned = align_char_xs_to_cleaned(&ftxt, &fraw_xs, clean.trim());
                let expanded = expand_ctc_char_spans(clean.trim(), &aligned);
                let sw = src_w.max(1) as f32;
                let cxs = expanded.into_iter().map(|[a, b]| {
                    [((a * pw as f32 - 6.0) / sw).clamp(0.0, 1.0), ((b * pw as f32 - 6.0) / sw).clamp(0.0, 1.0)]
                }).collect();
                lines = vec![clean.clone()];
                tsv_text = clean.clone();
                out_boxes = vec![OcrBox {
                    x0: 0, y0: 0, x1: src_w, y1: src_h,
                    text: clean, line_idx: 0, conf: fconf.clamp(0.0, 1.0), char_xs: cxs,
                }];
            }
        }
    }
    Ok(PpocrResult { lines, tsv_text, boxes: out_boxes })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ctc_decode_handles_blanks_repeats_and_trailing_space() {
        let tmp = std::env::temp_dir().join(format!("tomoyo_ppdict_{}.txt", std::process::id()));
        std::fs::write(&tmp, "电\n子\n烟\n").unwrap();
        let dict = load_ppocr_dict(&tmp).unwrap();
        let _ = std::fs::remove_file(&tmp);
        assert_eq!(dict.as_slice(), ["", "电", "子", "烟", " "]);

        let seq = [1usize, 1, 0, 2, 3, 0, 4];
        let c = dict.len();
        let mut logits = vec![0.05f32; seq.len() * c];
        for (t, &idx) in seq.iter().enumerate() {
            logits[t * c + idx] = 0.92;
        }
        let (txt, conf, xs) = ctc_greedy_decode_with_spans(&logits, seq.len(), seq.len() as f32, c, &dict);
        assert_eq!(txt, "电子烟");
        assert!(conf > 0.9);
        assert_eq!(xs.len(), 3);
        assert!(xs[0][0] < xs[1][0] && xs[1][0] < xs[2][0]);
        assert!(xs[0][0] >= 0.0 && xs[2][1] <= 1.0);
        let (_, _, comp) = ctc_greedy_decode_with_spans(&logits, seq.len(), 5.0, c, &dict);
        assert!(comp[2][1] > xs[2][1], "norm_steps < valid_steps removes right-pad compression");
        let aligned = align_char_xs_to_cleaned("电 子烟", &[xs[0], [0.25, 0.3], xs[1], xs[2]], "电子烟");
        assert_eq!(aligned.len(), 3);
        let spikes = expand_ctc_char_spans("缩放与拖拽防抖", &[
            [0.091, 0.121], [0.212, 0.242], [0.333, 0.364], [0.455, 0.485],
            [0.576, 0.606], [0.727, 0.758], [0.848, 0.879],
        ]);
        assert!(spikes[0][0] < 0.06 && spikes[6][1] > 0.90, "outer glyphs expand past 3px CTC spike");
        assert!((spikes[0][1] - spikes[1][0]).abs() < 1e-4, "adjacent chars touch seamlessly");
        let icon_off = expand_ctc_char_spans("已修复", &[[0.429, 0.476], [0.619, 0.667], [0.762, 0.810]]);
        assert!(icon_off[0][0] > 0.32, "offset box must not stretch onto leading icon");
    }
}
