//! Pango text drawing helper, icon hint extraction, and badge fallbacks for the Linux renderer.

use crate::renderer::Rgb;
use std::ffi::{c_char, c_int, c_void, CString};
use std::path::Path;
use tomoyo_protocol::{extension_short_tag, IconSpec, ResultCategory, ResultItem};

#[derive(Clone, Copy)]
pub(super) struct PangoFont<'a> {
    pub family: &'a str,
    pub weight: i32,
    pub size_px: f64,
    pub tnum: bool,
}

unsafe extern "C" {
    fn tomoyo_pango_draw_text(
        cr: *mut c_void, family: *const c_char, weight: c_int, size_px: f64, tabular_nums: c_int,
        rgb: u32, align: c_int, single_line: c_int, text: *const c_char, x: f64, y: f64, w: f64, h: f64,
        hl_pairs: *const u32, hl_count: usize, hl_rgb: u32,
    );
}

#[inline]
pub(super) fn rgb_u32(c: Rgb) -> u32 {
    ((c.0 as u32) << 16) | ((c.1 as u32) << 8) | (c.2 as u32)
}

#[allow(clippy::too_many_arguments)]
pub(super) fn draw_pango(
    cr: *mut c_void, font: PangoFont<'_>, color: Rgb, align: c_int, single: bool,
    text: &str, x: f32, y: f32, w: f32, h: f32, scale: f32, hl: &[u32], hl_rgb: Rgb,
) {
    if text.is_empty() || w <= 2.0 || h <= 2.0 { return; }
    let Ok(cf) = CString::new(font.family) else { return };
    let Ok(ct) = CString::new(text) else { return };
    unsafe {
        tomoyo_pango_draw_text(
            cr, cf.as_ptr(), font.weight, font.size_px, c_int::from(font.tnum),
            rgb_u32(color), align, c_int::from(single), ct.as_ptr(),
            (x * scale) as f64, (y * scale) as f64, (w * scale) as f64, (h * scale) as f64,
            if hl.is_empty() { std::ptr::null() } else { hl.as_ptr() }, hl.len() / 2, rgb_u32(hl_rgb),
        );
    }
}

pub(super) fn extract_icon_hint(item: &ResultItem) -> Option<&str> {
    if let IconSpec::ImageFile(p) = &item.icon {
        return Some(p.as_str());
    }
    if let IconSpec::ShellPath(p) = &item.icon
        && p.ends_with(".desktop")
        && let Some(start) = item.subtitle.rfind('[')
        && item.subtitle.ends_with(']')
    {
        return Some(&item.subtitle[start + 1..item.subtitle.len() - 1]);
    }
    None
}

pub(super) fn strip_icon_tag(sub: &str) -> &str {
    if let Some(i) = sub.rfind(" [") && sub.ends_with(']') {
        return &sub[..i];
    }
    sub
}

pub(super) fn char_spans_to_byte_pairs(s: &str, spans: &[(usize, usize)]) -> Vec<u32> {
    if spans.is_empty() { return Vec::new(); }
    let idx: Vec<usize> = s.char_indices().map(|(b, _)| b).chain(std::iter::once(s.len())).collect();
    let mut out = Vec::with_capacity(spans.len() * 2);
    for &(cs, ce) in spans {
        if let (Some(&bs), Some(&be)) = (idx.get(cs), idx.get(ce)) && bs < be {
            out.push(bs as u32);
            out.push(be as u32);
        }
    }
    out
}

pub(super) fn fallback_badge_label(item: &ResultItem) -> &str {
    match &item.icon {
        IconSpec::Monogram(m) => m.as_str(),
        IconSpec::Symbol(s) => s.as_str(),
        IconSpec::ImageFile(_) => item.category.short_label(),
        IconSpec::ShellPath(p) => {
            if item.category == ResultCategory::File {
                let ext = Path::new(p).extension().and_then(|e| e.to_str()).unwrap_or("");
                if !ext.is_empty() {
                    return extension_short_tag(&ext.to_ascii_lowercase());
                }
            }
            item.category.short_label()
        }
    }
}
