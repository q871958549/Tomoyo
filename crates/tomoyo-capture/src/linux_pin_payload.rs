//! Linux Pin-to-Desktop payload loading, monitor geometry clamping & Pango text/color card rendering.

use crate::export::{load_png_as_bgra, read_clipboard_image_bgra};
use crate::pin_ocr_select::OcrWordBox;
use crate::pin_resample::parse_color_literal_rgb;
use std::ffi::{c_char, c_int, c_void, CStr, CString};
use std::path::{Path, PathBuf};

#[repr(C)]
struct TomoyoCapTextBox {
    x0: i32,
    y0: i32,
    x1: i32,
    y1: i32,
    byte_start: i32,
    byte_len: i32,
    line_idx: i32,
    char_count: i32,
    char_xs: *mut f32,
}

unsafe extern "C" {
    fn tomoyo_cap_free(p: *mut c_void);
    fn tomoyo_cap_clip_get_text() -> *mut c_char;
    fn tomoyo_cap_clip_get_uris() -> *mut c_char;
    fn tomoyo_cap_render_text_card_ex(
        text: *const c_char, meta: *const c_char, swatch_rgb: c_int,
        bg: u32, fg: u32, muted: u32, border: u32, accent: u32, scale: f64,
        ow: *mut c_int, oh: *mut c_int, olen: *mut usize,
        out_boxes: *mut *mut TomoyoCapTextBox, out_count: *mut c_int,
    ) -> *mut u8;
    fn tomoyo_cap_free_text_boxes(boxes: *mut TomoyoCapTextBox, count: c_int);
    fn tomoyo_cap_active_monitor_info(
        ox: *mut c_int, oy: *mut c_int, ow: *mut c_int, oh: *mut c_int, oscale: *mut c_int,
    ) -> c_int;
}

pub fn active_monitor_metrics() -> (i32, i32, i32, i32, f32) {
    let (mut x, mut y, mut w, mut h, mut sf) = (0, 0, 1920, 1080, 1);
    if unsafe { tomoyo_cap_active_monitor_info(&mut x, &mut y, &mut w, &mut h, &mut sf) != 0 } {
        return (x, y, w.max(320), h.max(240), (sf as f32).clamp(1.0, 3.0));
    }
    (0, 0, 1920, 1080, 1.0)
}

#[cfg_attr(not(test), allow(dead_code))]
pub(crate) fn compute_pin_logical_size(
    phys_w: u32, phys_h: u32, scale: f32, work_w: i32, work_h: i32,
) -> (i32, i32) {
    let sc = scale.clamp(1.0, 3.0);
    let mut lw = (phys_w as f32 / sc).round().max(48.0);
    let mut lh = (phys_h as f32 / sc).round().max(32.0);
    let max_w = (work_w as f32 * 0.85).max(320.0);
    let max_h = (work_h as f32 * 0.85).max(240.0);
    let fit = (max_w / lw).min(max_h / lh);
    if fit < 1.0 {
        lw = (lw * fit).round().max(48.0);
        lh = (lh * fit).round().max(32.0);
    }
    (lw as i32, lh as i32)
}

pub(crate) fn clamp_pin_pos(
    sx: i32, sy: i32, size: (i32, i32), work: (i32, i32, i32, i32),
) -> (i32, i32) {
    if sx <= -30_000 || sy <= -30_000 { return (sx, sy); }
    let ((lw, lh), (mx, my, mw, mh)) = (size, work);
    let keep = 44.min(lw).min(lh);
    let min_x = mx - lw + keep;
    let max_x = (mx + mw - keep).max(min_x);
    let min_y = my - lh + keep;
    let max_y = (my + mh - keep).max(min_y);
    (sx.clamp(min_x, max_x), sy.clamp(min_y, max_y))
}

pub struct PinPayload {
    pub width: u32,
    pub height: u32,
    pub bgra: Vec<u8>,
    pub source_text: Option<String>,
    pub text_boxes: Vec<OcrWordBox>,
}

pub fn render_text_or_color_pin_card(text: &str, theme: &str, dpi_scale: f32) -> Option<PinPayload> {
    let clean = text.replace("\r\n", "\n").replace('\r', "\n");
    let trimmed = clean.trim();
    if trimmed.is_empty() { return None; }
    let (bg, fg, muted, border, accent) = match theme.to_ascii_lowercase().as_str() {
        "dark" => (0x1B1D24u32, 0xF4F4F5u32, 0x9CA3AFu32, 0x333846u32, 0x6C7BF7u32),
        "midnight" => (0x111626u32, 0xF1F5F9u32, 0x94A3B8u32, 0x29354Fu32, 0x6366F1u32),
        _ => (0xFFFFFFu32, 0x18181Bu32, 0x71717Au32, 0xE4E4E7u32, 0x2563EBu32),
    };
    let scale = dpi_scale.clamp(1.0, 3.0) as f64;
    let parsed_col = parse_color_literal_rgb(trimmed);
    let swatch_rgb = parsed_col.map(|(r, g, b)| ((r as i32) << 16) | ((g as i32) << 8) | (b as i32)).unwrap_or(-1);
    let meta = if let Some((r, g, b)) = parsed_col {
        format!("rgb({r}, {g}, {b})")
    } else {
        format!("{} 字 · Ctrl+C 复制 · 右键菜单", trimmed.chars().count())
    };
    let c_text = CString::new(trimmed).ok()?;
    let c_meta = CString::new(meta.as_str()).ok()?;
    let (mut ow, mut oh, mut olen) = (0i32, 0i32, 0usize);
    let (mut boxes_ptr, mut box_count) = (std::ptr::null_mut::<TomoyoCapTextBox>(), 0i32);
    let ptr = unsafe {
        tomoyo_cap_render_text_card_ex(
            c_text.as_ptr(), c_meta.as_ptr(), swatch_rgb, bg, fg, muted, border, accent, scale,
            &mut ow, &mut oh, &mut olen, &mut boxes_ptr, &mut box_count,
        )
    };
    if ptr.is_null() || ow <= 0 || oh <= 0 || olen == 0 {
        if !boxes_ptr.is_null() { unsafe { tomoyo_cap_free_text_boxes(boxes_ptr, box_count); } }
        return None;
    }
    let bgra = unsafe { std::slice::from_raw_parts(ptr, olen) }.to_vec();
    unsafe { tomoyo_cap_free(ptr.cast()); }
    let mut text_boxes = Vec::new();
    if !boxes_ptr.is_null() {
        if box_count > 0 {
            let slice = unsafe { std::slice::from_raw_parts(boxes_ptr, box_count as usize) };
            for b in slice {
                let line_txt = if b.byte_start < 0 {
                    meta.clone()
                } else {
                    let s = b.byte_start as usize;
                    let e = (s + b.byte_len.max(0) as usize).min(trimmed.len());
                    trimmed.get(s..e).unwrap_or("").to_string()
                };
                if line_txt.is_empty() { continue; }
                let char_xs = if !b.char_xs.is_null() && b.char_count > 0 {
                    let raw = unsafe { std::slice::from_raw_parts(b.char_xs, b.char_count as usize * 2) };
                    raw.as_chunks::<2>().0.iter().map(|p| [p[0], p[1]]).collect()
                } else {
                    Vec::new()
                };
                text_boxes.push(OcrWordBox {
                    x0: b.x0, y0: b.y0, x1: b.x1, y1: b.y1,
                    text: line_txt, line_idx: b.line_idx.max(0) as usize, char_xs,
                });
            }
        }
        unsafe { tomoyo_cap_free_text_boxes(boxes_ptr, box_count); }
    }
    Some(PinPayload { width: ow as u32, height: oh as u32, bgra, source_text: Some(clean), text_boxes })
}

pub fn read_latest_clipboard_for_pin(theme: &str) -> Option<PinPayload> {
    if let Some((w, h, bgra)) = read_clipboard_image_bgra() {
        return Some(PinPayload { width: w, height: h, bgra, source_text: None, text_boxes: Vec::new() });
    }
    let uris_raw = unsafe { tomoyo_cap_clip_get_uris() };
    if !uris_raw.is_null() {
        let s = unsafe { CStr::from_ptr(uris_raw) }.to_string_lossy().into_owned();
        unsafe { tomoyo_cap_free(uris_raw.cast()); }
        let paths: Vec<PathBuf> = s.lines().map(str::trim).filter(|l| !l.is_empty())
            .map(|l| PathBuf::from(l.strip_prefix("file://").unwrap_or(l))).collect();
        for p in &paths {
            if matches!(
                p.extension().and_then(|e| e.to_str()).map(|s| s.to_ascii_lowercase()).as_deref(),
                Some("png" | "jpg" | "jpeg" | "bmp" | "webp" | "gif" | "ico" | "tif" | "tiff")
            ) && Path::new(p).is_file()
                && let Some((w, h, bgra)) = load_png_as_bgra(p).ok().or_else(|| tomoyo_core::image_master::decode_master_bgra(p).ok())
            {
                return Some(PinPayload { width: w, height: h, bgra, source_text: None, text_boxes: Vec::new() });
            }
        }
        let joined = paths.iter().map(|p| p.to_string_lossy()).collect::<Vec<_>>().join("\n");
        if !joined.trim().is_empty() {
            return render_text_or_color_pin_card(&joined, theme, active_monitor_metrics().4);
        }
    }
    let txt_raw = unsafe { tomoyo_cap_clip_get_text() };
    if !txt_raw.is_null() {
        let s = unsafe { CStr::from_ptr(txt_raw) }.to_string_lossy().into_owned();
        unsafe { tomoyo_cap_free(txt_raw.cast()); }
        return render_text_or_color_pin_card(&s, theme, active_monitor_metrics().4);
    }
    None
}
