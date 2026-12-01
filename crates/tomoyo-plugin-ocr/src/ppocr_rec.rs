//! Pure-Rust PP-OCRv4 SVTR recognition preprocessing, CTC greedy decoding, and line assembly.

use crate::ocr_preprocess::{estimate_bg_rgb, pad_bgra};
use crate::ort_ffi::OrtSessionHandle;
use crate::ppocr_det::{extract_det_boxes, group_into_reading_lines, prepare_det_input, TextBox};
use crate::ppocr_models::model_paths;
use std::path::Path;
use std::sync::OnceLock;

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
    list.push(String::new()); // Index 0 = CTC blank
    for line in raw.lines() {
        list.push(line.trim_end_matches(&['\r', '\n'][..]).to_string());
    }
    list.push(" ".to_string()); // RapidOCR trailing space token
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
    match res {
        Ok(r) => Ok(r),
        Err(e) => Err(e.clone()),
    }
}

/// Crops `bx` from `bgra` and bilinearly scales to `[1, 3, 48, rec_w]` BGR normalized `[-1, 1]`.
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

/// Decodes `[1, T, C]` (or `[T, C]`) CTC logits via greedy argmax with collapse + blank removal.
pub fn ctc_greedy_decode(logits: &[f32], steps: usize, classes: usize, dict: &[String]) -> (String, f32) {
    if steps == 0 || classes == 0 || logits.len() < steps * classes {
        return (String::new(), 0.0);
    }
    let mut out = String::new();
    let mut prev = 0usize;
    let mut conf_sum = 0.0f32;
    let mut conf_cnt = 0usize;
    for t in 0..steps {
        let row = &logits[t * classes..(t + 1) * classes];
        let mut best_i = 0usize;
        let mut best_v = f32::NEG_INFINITY;
        for (i, &v) in row.iter().enumerate() {
            if v > best_v {
                best_v = v;
                best_i = i;
            }
        }
        if best_i != 0 && best_i != prev
            && let Some(tok) = dict.get(best_i)
        {
            out.push_str(tok);
            conf_sum += best_v;
            conf_cnt += 1;
        }
        prev = best_i;
    }
    let mean_conf = if conf_cnt > 0 { conf_sum / conf_cnt as f32 } else { 0.0 };
    (out.trim().to_string(), mean_conf)
}

fn run_rec_box(rt: &PpocrRuntime, bgra: &[u8], w: u32, h: u32, bx: TextBox) -> Result<(String, f32), String> {
    let (tensor, rec_w) = prepare_rec_crop(bgra, w, h, bx);
    let (dims, out) = rt.rec.run_f32(&rt.dll_path, &tensor, &[1, 3, REC_H as i64, rec_w as i64])?;
    let (steps, classes) = match dims.as_slice() {
        [_, t, c] => (*t as usize, *c as usize),
        [t, c] => (*t as usize, *c as usize),
        _ => return Err(format!("意外的识别张量维度: {:?}", dims)),
    };
    Ok(ctc_greedy_decode(&out, steps, classes, &rt.dict))
}

/// Runs PP-OCRv4 Mobile text detection + recognition over a raw 1x BGRA image buffer.
pub fn recognize_bgra_with_ppocr(bgra: &[u8], src_w: u32, src_h: u32) -> Result<Vec<String>, String> {
    if src_w < 2 || src_h < 2 {
        return Ok(Vec::new());
    }
    let rt = runtime()?;
    let bg = estimate_bg_rgb(bgra, src_w, src_h);
    let (det_in, layout) = prepare_det_input(bgra, src_w, src_h, bg);
    let (_det_dims, det_out) = rt.det.run_f32(&rt.dll_path, &det_in, &[1, 3, layout.det_h as i64, layout.det_w as i64])?;
    let boxes = extract_det_boxes(&det_out, layout);
    let line_groups = group_into_reading_lines(&boxes);

    let mut lines = Vec::with_capacity(line_groups.len());
    let mut total_conf = 0.0f32;
    let mut box_cnt = 0usize;
    for group in &line_groups {
        let mut parts = Vec::with_capacity(group.len());
        for &bx in group {
            let (txt, conf) = run_rec_box(rt, bgra, src_w, src_h, bx)?;
            if !txt.is_empty() {
                parts.push(txt);
                total_conf += conf;
                box_cnt += 1;
            }
        }
        if !parts.is_empty() {
            lines.push(parts.join(" "));
        }
    }

    // Direct single-line crop rescue: tiny UI strip captures sometimes truncate side letters or miss det.
    let narrow_single = boxes.len() == 1 && (boxes[0].x1 - boxes[0].x0) < src_w * 65 / 100;
    if src_h <= 80 && src_w <= 640 && (lines.is_empty() || narrow_single) {
        let (pw, ph, padded) = pad_bgra(bgra, src_w, src_h, 6, bg);
        let full_bx = TextBox { x0: 0, y0: 0, x1: pw, y1: ph };
        if let Ok((ftxt, fconf)) = run_rec_box(rt, &padded, pw, ph, full_bx)
            && !ftxt.is_empty()
        {
            let cur_avg = if box_cnt > 0 { total_conf / box_cnt as f32 } else { 0.0 };
            let cur_chars: usize = lines.iter().map(|s| s.chars().count()).sum();
            if lines.is_empty() || ftxt.chars().count() > cur_chars || (ftxt.chars().count() == cur_chars && fconf > cur_avg) {
                lines = vec![ftxt];
            }
        }
    }
    Ok(lines)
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

        // Steps: [电, 电, blank, 子, 烟, blank, space]
        let seq = [1usize, 1, 0, 2, 3, 0, 4];
        let c = dict.len();
        let mut logits = vec![0.05f32; seq.len() * c];
        for (t, &idx) in seq.iter().enumerate() {
            logits[t * c + idx] = 0.92;
        }
        let (txt, conf) = ctc_greedy_decode(&logits, seq.len(), c, &dict);
        assert_eq!(txt, "电子烟");
        assert!(conf > 0.9);
    }
}
