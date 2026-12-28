//! Windows WinRT `OcrResult` word-level bounding box extraction mapped back to source pixels.

#![cfg(windows)]

use crate::ocr_engine::OcrBox;
use windows::Media::Ocr::OcrResult;

pub(crate) fn extract_winrt_word_boxes(
    res: &OcrResult,
    pad: u32,
    scale_x: f32,
    scale_y: f32,
    src_w: u32,
    src_h: u32,
) -> Vec<OcrBox> {
    let sx = if scale_x > 0.001 { scale_x } else { 1.0 };
    let sy = if scale_y > 0.001 { scale_y } else { 1.0 };
    let pf = pad as f32;
    let Ok(lines) = res.Lines() else { return Vec::new() };
    let mut boxes = Vec::new();
    let mut line_idx = 0usize;
    for li in 0..lines.Size().unwrap_or(0) {
        let Ok(ln) = lines.GetAt(li) else { continue };
        let Ok(words) = ln.Words() else { continue };
        let mut added_any = false;
        for wi in 0..words.Size().unwrap_or(0) {
            let Ok(word) = words.GetAt(wi) else { continue };
            let Ok(txt) = word.Text() else { continue };
            let text = txt.to_string();
            let clean = text.trim();
            if clean.is_empty() { continue; }
            let Ok(rc) = word.BoundingRect() else { continue };
            let x0 = ((rc.X - pf) / sx).floor().clamp(0.0, src_w.saturating_sub(1) as f32) as u32;
            let y0 = ((rc.Y - pf) / sy).floor().clamp(0.0, src_h.saturating_sub(1) as f32) as u32;
            let x1 = ((rc.X + rc.Width - pf) / sx).ceil().clamp((x0 + 1) as f32, src_w.max(1) as f32) as u32;
            let y1 = ((rc.Y + rc.Height - pf) / sy).ceil().clamp((y0 + 1) as f32, src_h.max(1) as f32) as u32;
            if x1 <= x0 || y1 <= y0 { continue; }
            boxes.push(OcrBox {
                x0, y0, x1, y1,
                text: clean.to_string(),
                line_idx,
                conf: 0.9,
                char_xs: Vec::new(),
            });
            added_any = true;
        }
        if added_any {
            line_idx += 1;
        }
    }
    boxes
}
