//! Pure-CPU DirectWrite (`DWRITE_RENDERING_MODE_NATURAL_SYMMETRIC` + `3x1` ClearType)
//! text rasterizer compositing via linear-light LUT into 32-bit BGRA or monochrome alpha masks.
//! Zero Direct2D / WARP / GPU / GDI-handle dependencies.

use crate::dwrite_renderer::{CpuGlyphRenderer, DrawCtx, Target};
use std::cell::RefCell;
use std::ffi::c_void;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{OnceLock, RwLock};
use windows::core::{w, IUnknown, Interface, PCWSTR};
use windows::Win32::Foundation::RECT;
use windows::Win32::Graphics::DirectWrite::{
    DWriteCreateFactory, IDWriteFactory, IDWriteFontCollection, IDWriteInlineObject,
    IDWriteTextFormat, IDWriteTextRenderer, DWRITE_FACTORY_TYPE_SHARED, DWRITE_FONT_STRETCH_NORMAL,
    DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_WEIGHT, DWRITE_HIT_TEST_METRICS, DWRITE_LINE_METRICS,
    DWRITE_PARAGRAPH_ALIGNMENT_CENTER, DWRITE_PARAGRAPH_ALIGNMENT_NEAR,
    DWRITE_TEXT_ALIGNMENT_CENTER, DWRITE_TEXT_ALIGNMENT_LEADING,
    DWRITE_TEXT_ALIGNMENT_TRAILING, DWRITE_TEXT_METRICS, DWRITE_TEXT_RANGE, DWRITE_TRIMMING,
    DWRITE_TRIMMING_GRANULARITY_CHARACTER, DWRITE_WORD_WRAPPING_NO_WRAP,
    DWRITE_WORD_WRAPPING_WRAP,
};

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum DWriteAlign {
    Left,
    Center,
    Right,
}

static FONT_COLLECTION_EPOCH: AtomicU64 = AtomicU64::new(1);

/// Marks the DirectWrite system font collection stale so newly installed per-user fonts resolve immediately.
pub fn refresh_system_font_collection() {
    FONT_COLLECTION_EPOCH.fetch_add(1, Ordering::AcqRel);
}

struct DWriteSession {
    factory: IDWriteFactory,
    renderer: IDWriteTextRenderer,
    highlight_marker: Option<IUnknown>,
    collection_cache: RwLock<(u64, Option<IDWriteFontCollection>)>,
}
unsafe impl Send for DWriteSession {}
unsafe impl Sync for DWriteSession {}

static DWRITE_SESSION: OnceLock<Option<DWriteSession>> = OnceLock::new();

fn acquire_session() -> Option<&'static DWriteSession> {
    DWRITE_SESSION
        .get_or_init(|| unsafe {
            let factory: IDWriteFactory = DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED).ok()?;
            let renderer: IDWriteTextRenderer = CpuGlyphRenderer.into();
            let marker_r: IDWriteTextRenderer = CpuGlyphRenderer.into();
            let highlight_marker = marker_r.cast::<IUnknown>().ok();
            let mut coll = None;
            let _ = factory.GetSystemFontCollection(&mut coll, false);
            Some(DWriteSession {
                factory,
                renderer,
                highlight_marker,
                collection_cache: RwLock::new((FONT_COLLECTION_EPOCH.load(Ordering::Acquire), coll)),
            })
        })
        .as_ref()
}

fn current_font_collection(session: &DWriteSession) -> Option<IDWriteFontCollection> {
    let epoch = FONT_COLLECTION_EPOCH.load(Ordering::Acquire);
    if let Ok(g) = session.collection_cache.read()
        && g.0 == epoch
    {
        return g.1.clone();
    }
    let mut fresh = None;
    unsafe {
        let _ = session.factory.GetSystemFontCollection(&mut fresh, true);
    }
    if let Ok(mut g) = session.collection_cache.write() {
        *g = (epoch, fresh.clone());
    }
    fresh
}

thread_local! {
    static ALPHA_SCRATCH: RefCell<Vec<u8>> = const { RefCell::new(Vec::new()) };
}

pub fn trim_dwrite_scratch() {
    ALPHA_SCRATCH.with(|cell| {
        let mut buf = cell.borrow_mut();
        buf.clear();
        buf.shrink_to_fit();
    });
}

pub struct DWriteFont {
    pub format: IDWriteTextFormat,
    pub ellipsis: Option<IDWriteInlineObject>,
}

pub fn create_dwrite_font(family: &str, px_height: f32, weight: u16) -> Option<DWriteFont> {
    let session = acquire_session()?;
    let coll = current_font_collection(session);
    let fam_w: Vec<u16> = family.encode_utf16().chain(std::iter::once(0)).collect();
    unsafe {
        let format = session
            .factory
            .CreateTextFormat(
                PCWSTR(fam_w.as_ptr()),
                coll.as_ref(),
                DWRITE_FONT_WEIGHT(weight as i32),
                DWRITE_FONT_STYLE_NORMAL,
                DWRITE_FONT_STRETCH_NORMAL,
                px_height.max(6.0),
                w!("zh-CN"),
            )
            .ok()?;
        let ellipsis = session.factory.CreateEllipsisTrimmingSign(&format).ok();
        Some(DWriteFont { format, ellipsis })
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_layout_internal(
    buf: &mut [u8],
    w: i32,
    h: i32,
    font: &DWriteFont,
    base_color: (u8, u8, u8),
    hl_color: (u8, u8, u8),
    text: &str,
    spans: &[(usize, usize)],
    rect: RECT,
    align: DWriteAlign,
    multiline: bool,
) {
    if text.is_empty() || rect.right <= rect.left || rect.bottom <= rect.top {
        return;
    }
    let Some(session) = acquire_session() else { return };
    let wide: Vec<u16> = text.encode_utf16().collect();
    if wide.is_empty() {
        return;
    }
    let max_w = (rect.right - rect.left).max(1) as f32;
    let max_h = (rect.bottom - rect.top).max(1) as f32;
    unsafe {
        let Ok(layout) = session.factory.CreateTextLayout(&wide, &font.format, max_w, max_h) else { return };
        let h_align = match align {
            DWriteAlign::Center => DWRITE_TEXT_ALIGNMENT_CENTER,
            DWriteAlign::Right => DWRITE_TEXT_ALIGNMENT_TRAILING,
            DWriteAlign::Left => DWRITE_TEXT_ALIGNMENT_LEADING,
        };
        let _ = layout.SetTextAlignment(h_align);
        let _ = layout.SetParagraphAlignment(if multiline { DWRITE_PARAGRAPH_ALIGNMENT_NEAR } else { DWRITE_PARAGRAPH_ALIGNMENT_CENTER });
        let _ = layout.SetWordWrapping(if multiline { DWRITE_WORD_WRAPPING_WRAP } else { DWRITE_WORD_WRAPPING_NO_WRAP });
        let trim = DWRITE_TRIMMING { granularity: DWRITE_TRIMMING_GRANULARITY_CHARACTER, delimiter: 0, delimiterCount: 0 };
        let _ = layout.SetTrimming(&trim, font.ellipsis.as_ref());

        if !spans.is_empty()
            && let Some(marker) = session.highlight_marker.as_ref()
        {
            for &(s, e) in spans {
                if s < e && e <= text.len() && text.is_char_boundary(s) && text.is_char_boundary(e) {
                    let start = text[..s].encode_utf16().count() as u32;
                    let len = text[s..e].encode_utf16().count() as u32;
                    if len > 0 {
                        let _ = layout.SetDrawingEffect(marker, DWRITE_TEXT_RANGE { startPosition: start, length: len });
                    }
                }
            }
        }

        ALPHA_SCRATCH.with(|cell| {
            let mut scratch = cell.borrow_mut();
            let mut ctx = DrawCtx { factory: &session.factory, renderer: &session.renderer, target: Target::Bgra(buf), w, h, clip: rect, base_color, hl_color, scratch: &mut scratch };
            let _ = layout.Draw(Some(&mut ctx as *mut _ as *const c_void), &session.renderer, rect.left as f32, rect.top as f32);
        });
    }
}

#[allow(clippy::too_many_arguments)]
pub fn draw_text(buf: &mut [u8], w: i32, h: i32, font: &DWriteFont, color: (u8, u8, u8), text: &str, rect: RECT, align: DWriteAlign) {
    draw_layout_internal(buf, w, h, font, color, color, text, &[], rect, align, false);
}

#[allow(clippy::too_many_arguments)]
pub fn draw_text_highlighted(
    buf: &mut [u8], w: i32, h: i32, font: &DWriteFont, base_color: (u8, u8, u8), hl_color: (u8, u8, u8), text: &str, spans: &[(usize, usize)], rect: RECT,
) {
    draw_layout_internal(buf, w, h, font, base_color, hl_color, text, spans, rect, DWriteAlign::Left, false);
}

pub fn draw_multiline(buf: &mut [u8], w: i32, h: i32, font: &DWriteFont, color: (u8, u8, u8), text: &str, rect: RECT) {
    draw_layout_internal(buf, w, h, font, color, color, text, &[], rect, DWriteAlign::Left, true);
}

#[derive(Clone, Debug)]
pub struct TextLineBox {
    pub x0: i32,
    pub y0: i32,
    pub x1: i32,
    pub y1: i32,
    pub text: String,
    pub char_xs: Vec<[f32; 2]>,
}

/// Computes exact per-line and per-character layout boxes matching `draw_multiline`.
pub fn layout_multiline_boxes(font: &DWriteFont, text: &str, rect: RECT) -> Vec<TextLineBox> {
    if text.is_empty() || rect.right <= rect.left || rect.bottom <= rect.top {
        return Vec::new();
    }
    let Some(session) = acquire_session() else { return Vec::new() };
    let wide: Vec<u16> = text.encode_utf16().collect();
    if wide.is_empty() { return Vec::new(); }
    let max_w = (rect.right - rect.left).max(1) as f32;
    let max_h = (rect.bottom - rect.top).max(1) as f32;
    unsafe {
        let Ok(layout) = session.factory.CreateTextLayout(&wide, &font.format, max_w, max_h) else { return Vec::new() };
        let _ = layout.SetTextAlignment(DWRITE_TEXT_ALIGNMENT_LEADING);
        let _ = layout.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_NEAR);
        let _ = layout.SetWordWrapping(DWRITE_WORD_WRAPPING_WRAP);
        let mut line_cnt = 0u32;
        let _ = layout.GetLineMetrics(None, &mut line_cnt);
        if line_cnt == 0 { return Vec::new(); }
        let mut metrics = vec![DWRITE_LINE_METRICS::default(); line_cnt as usize];
        if layout.GetLineMetrics(Some(&mut metrics), &mut line_cnt).is_err() { return Vec::new(); }
        let mut out = Vec::new();
        let mut u16_pos = 0usize;
        let mut y_acc = 0.0f32;
        for m in metrics.iter().take(line_cnt as usize) {
            let total_len = m.length as usize;
            let body_len = total_len.saturating_sub(m.newlineLength as usize);
            let end_pos = (u16_pos + body_len).min(wide.len());
            if end_pos > u16_pos && y_acc < max_h {
                let line_str = String::from_utf16_lossy(&wide[u16_pos..end_pos]);
                if !line_str.trim().is_empty() {
                    let mut raw_xs: Vec<(f32, f32)> = Vec::new();
                    let (mut min_x, mut max_x) = (f32::MAX, f32::MIN);
                    let mut off = u16_pos;
                    for ch in line_str.chars() {
                        let (mut hx, mut hy, mut htm) = (0.0f32, 0.0f32, DWRITE_HIT_TEST_METRICS::default());
                        if layout.HitTestTextPosition(off as u32, false, &mut hx, &mut hy, &mut htm).is_ok() {
                            let l = htm.left;
                            let r = (htm.left + htm.width).max(l + 0.5);
                            min_x = min_x.min(l);
                            max_x = max_x.max(r);
                            raw_xs.push((l, r));
                        } else {
                            let fl = if min_x < f32::MAX { max_x } else { 0.0 };
                            raw_xs.push((fl, fl + 6.0));
                            min_x = min_x.min(fl);
                            max_x = max_x.max(fl + 6.0);
                        }
                        off += ch.len_utf16();
                    }
                    let span = (max_x - min_x).max(1.0);
                    let char_xs = raw_xs.iter().map(|&(l, r)| [((l - min_x) / span).clamp(0.0, 1.0), ((r - min_x) / span).clamp(0.0, 1.0)]).collect();
                    let x0 = (rect.left + min_x.floor() as i32).clamp(rect.left, rect.right - 1);
                    let x1 = (rect.left + max_x.ceil() as i32).clamp(x0 + 1, rect.right);
                    let y0 = (rect.top + y_acc.floor() as i32).clamp(rect.top, rect.bottom - 1);
                    let y1 = (rect.top + (y_acc + m.height).ceil() as i32).clamp(y0 + 1, rect.bottom);
                    out.push(TextLineBox { x0, y0, x1, y1, text: line_str, char_xs });
                }
            }
            u16_pos += total_len;
            y_acc += m.height;
        }
        out
    }
}

pub fn measure_text(font: &DWriteFont, text: &str, max_w: f32, multiline: bool) -> (f32, f32) {
    let Some(session) = acquire_session() else { return (0.0, 0.0) };
    let wide: Vec<u16> = text.encode_utf16().collect();
    if wide.is_empty() {
        return (0.0, 0.0);
    }
    unsafe {
        let Ok(layout) = session.factory.CreateTextLayout(&wide, &font.format, max_w.max(1.0), 4096.0) else { return (0.0, 0.0) };
        let _ = layout.SetWordWrapping(if multiline { DWRITE_WORD_WRAPPING_WRAP } else { DWRITE_WORD_WRAPPING_NO_WRAP });
        let mut metrics = DWRITE_TEXT_METRICS::default();
        if layout.GetMetrics(&mut metrics).is_ok() {
            (metrics.widthIncludingTrailingWhitespace, metrics.height)
        } else {
            (0.0, 0.0)
        }
    }
}

pub fn rasterize_alpha_mask(font: &DWriteFont, text: &str, line_height: i32) -> Option<(i32, i32, Vec<u8>)> {
    if text.is_empty() {
        return None;
    }
    let session = acquire_session()?;
    let lh = line_height.max(12);
    let lines: Vec<&str> = text.split('\n').map(|l| l.trim_end_matches('\r')).collect();
    let max_line_w = lines.iter().map(|l| measure_text(font, l, 4096.0, false).0.ceil() as i32).max().unwrap_or(0);
    let box_w = (max_line_w + 8).clamp(1, 3600);
    let box_h = (lines.len().max(1) as i32 * lh + 4).clamp(1, 2000);
    let mut alpha = vec![0u8; (box_w as usize) * (box_h as usize)];

    ALPHA_SCRATCH.with(|cell| {
        let mut scratch = cell.borrow_mut();
        let clip = RECT { left: 0, top: 0, right: box_w, bottom: box_h };
        let mut ctx = DrawCtx { factory: &session.factory, renderer: &session.renderer, target: Target::AlphaMask(&mut alpha), w: box_w, h: box_h, clip, base_color: (255, 255, 255), hl_color: (255, 255, 255), scratch: &mut scratch };
        for (li, line) in lines.iter().enumerate() {
            let wide: Vec<u16> = line.encode_utf16().collect();
            if wide.is_empty() {
                continue;
            }
            unsafe {
                let Ok(layout) = session.factory.CreateTextLayout(&wide, &font.format, 4096.0, lh as f32) else { continue };
                let _ = layout.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP);
                let _ = layout.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER);
                let oy = 1.0 + (li as i32 * lh) as f32;
                let _ = layout.Draw(Some(&mut ctx as *mut _ as *const c_void), &session.renderer, 1.0, oy);
            }
        }
    });
    Some((box_w, box_h, alpha))
}

#[cfg(test)]
#[path = "dwrite_tests.rs"]
mod tests;
