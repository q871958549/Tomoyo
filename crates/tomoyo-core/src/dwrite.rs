//! Pure-CPU DirectWrite (`DWRITE_RENDERING_MODE_NATURAL_SYMMETRIC` + `3x1` ClearType)
//! text rasterizer compositing via linear-light LUT into 32-bit BGRA or monochrome alpha masks.
//! Zero Direct2D / WARP / GPU / GDI-handle dependencies.

use crate::color_lut::{blend_bgra_cleartype_linear, blend_bgra_linear};
use std::cell::RefCell;
use std::ffi::c_void;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{OnceLock, RwLock};
use windows::core::{implement, w, IUnknown, Interface, PCWSTR, Ref, Result, BOOL};
use windows::Win32::Foundation::RECT;
use windows::Win32::Graphics::DirectWrite::{
    DWriteCreateFactory, IDWriteFactory, IDWriteFontCollection, IDWriteInlineObject,
    IDWritePixelSnapping_Impl, IDWriteTextFormat, IDWriteTextRenderer, IDWriteTextRenderer_Impl,
    DWRITE_FACTORY_TYPE_SHARED, DWRITE_FONT_STRETCH_NORMAL, DWRITE_FONT_STYLE_NORMAL,
    DWRITE_FONT_WEIGHT, DWRITE_GLYPH_RUN, DWRITE_GLYPH_RUN_DESCRIPTION, DWRITE_MATRIX,
    DWRITE_MEASURING_MODE, DWRITE_PARAGRAPH_ALIGNMENT_CENTER, DWRITE_PARAGRAPH_ALIGNMENT_NEAR,
    DWRITE_RENDERING_MODE_NATURAL_SYMMETRIC, DWRITE_STRIKETHROUGH, DWRITE_TEXT_ALIGNMENT_CENTER,
    DWRITE_TEXT_ALIGNMENT_LEADING, DWRITE_TEXT_ALIGNMENT_TRAILING, DWRITE_TEXT_METRICS,
    DWRITE_TEXT_RANGE, DWRITE_TEXTURE_ALIASED_1x1, DWRITE_TEXTURE_CLEARTYPE_3x1, DWRITE_TRIMMING,
    DWRITE_TRIMMING_GRANULARITY_CHARACTER, DWRITE_UNDERLINE, DWRITE_WORD_WRAPPING_NO_WRAP,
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

enum Target<'a> {
    Bgra(&'a mut [u8]),
    AlphaMask(&'a mut [u8]),
}

struct DrawCtx<'a> {
    factory: &'a IDWriteFactory,
    renderer: &'a IDWriteTextRenderer,
    target: Target<'a>,
    w: i32,
    h: i32,
    clip: RECT,
    base_color: (u8, u8, u8),
    hl_color: (u8, u8, u8),
    scratch: &'a mut Vec<u8>,
}

#[implement(IDWriteTextRenderer)]
struct CpuGlyphRenderer;

impl IDWritePixelSnapping_Impl for CpuGlyphRenderer_Impl {
    fn IsPixelSnappingDisabled(&self, _ctx: *const c_void) -> Result<BOOL> {
        Ok(false.into())
    }
    fn GetCurrentTransform(&self, _ctx: *const c_void, transform: *mut DWRITE_MATRIX) -> Result<()> {
        if !transform.is_null() {
            unsafe {
                *transform = DWRITE_MATRIX { m11: 1.0, m12: 0.0, m21: 0.0, m22: 1.0, dx: 0.0, dy: 0.0 };
            }
        }
        Ok(())
    }
    fn GetPixelsPerDip(&self, _ctx: *const c_void) -> Result<f32> {
        Ok(1.0)
    }
}

impl IDWriteTextRenderer_Impl for CpuGlyphRenderer_Impl {
    fn DrawGlyphRun(
        &self,
        client_ctx: *const c_void,
        baseline_x: f32,
        baseline_y: f32,
        measuring_mode: DWRITE_MEASURING_MODE,
        glyph_run: *const DWRITE_GLYPH_RUN,
        _desc: *const DWRITE_GLYPH_RUN_DESCRIPTION,
        effect: Ref<IUnknown>,
    ) -> Result<()> {
        if client_ctx.is_null() || glyph_run.is_null() {
            return Ok(());
        }
        unsafe {
            if (*glyph_run).glyphCount == 0 {
                return Ok(());
            }
            let ctx = &mut *(client_ctx as *mut DrawCtx<'_>);
            let col = if effect.is_some() { ctx.hl_color } else { ctx.base_color };
            let analysis = ctx.factory.CreateGlyphRunAnalysis(
                glyph_run,
                1.0,
                None,
                DWRITE_RENDERING_MODE_NATURAL_SYMMETRIC,
                measuring_mode,
                baseline_x,
                baseline_y,
            )?;
            let bounds = analysis.GetAlphaTextureBounds(DWRITE_TEXTURE_CLEARTYPE_3x1)?;
            let (bw, bh) = (bounds.right - bounds.left, bounds.bottom - bounds.top);
            if bw <= 0 || bh <= 0 {
                return Ok(());
            }
            let needed_3x1 = (bw as usize) * (bh as usize) * 3;
            if ctx.scratch.len() < needed_3x1 {
                ctx.scratch.resize(needed_3x1, 0);
            }
            let x0 = bounds.left.max(ctx.clip.left).max(0);
            let y0 = bounds.top.max(ctx.clip.top).max(0);
            let x1 = bounds.right.min(ctx.clip.right).min(ctx.w);
            let y1 = bounds.bottom.min(ctx.clip.bottom).min(ctx.h);
            if x0 >= x1 || y0 >= y1 {
                return Ok(());
            }
            if analysis
                .CreateAlphaTexture(DWRITE_TEXTURE_CLEARTYPE_3x1, &bounds, &mut ctx.scratch[..needed_3x1])
                .is_ok()
            {
                for y in y0..y1 {
                    let sy = (y - bounds.top) as usize;
                    let src_row = sy * (bw as usize) * 3;
                    match &mut ctx.target {
                        Target::Bgra(buf) => {
                            let dst_row = (y as usize) * (ctx.w as usize) * 4;
                            for x in x0..x1 {
                                let sx = (x - bounds.left) as usize * 3;
                                let di = dst_row + (x as usize) * 4;
                                blend_bgra_cleartype_linear(
                                    &mut buf[di..di + 4],
                                    col,
                                    ctx.scratch[src_row + sx],
                                    ctx.scratch[src_row + sx + 1],
                                    ctx.scratch[src_row + sx + 2],
                                );
                            }
                        }
                        Target::AlphaMask(alpha) => {
                            let dst_row = (y as usize) * (ctx.w as usize);
                            for x in x0..x1 {
                                let sx = (x - bounds.left) as usize * 3;
                                let lum = ((77 * ctx.scratch[src_row + sx] as u32
                                    + 150 * ctx.scratch[src_row + sx + 1] as u32
                                    + 29 * ctx.scratch[src_row + sx + 2] as u32
                                    + 128)
                                    >> 8) as u16;
                                let di = dst_row + (x as usize);
                                let old = alpha[di] as u16;
                                alpha[di] = (old + ((lum * (255 - old) + 127) / 255)).min(255) as u8;
                            }
                        }
                    }
                }
            } else if let Ok(ab) = analysis.GetAlphaTextureBounds(DWRITE_TEXTURE_ALIASED_1x1) {
                let (aw, ah) = (ab.right - ab.left, ab.bottom - ab.top);
                if aw > 0 && ah > 0 {
                    let need1 = (aw as usize) * (ah as usize);
                    if ctx.scratch.len() < need1 {
                        ctx.scratch.resize(need1, 0);
                    }
                    if analysis.CreateAlphaTexture(DWRITE_TEXTURE_ALIASED_1x1, &ab, &mut ctx.scratch[..need1]).is_ok() {
                        for y in ab.top.max(ctx.clip.top).max(0)..ab.bottom.min(ctx.clip.bottom).min(ctx.h) {
                            let sy = (y - ab.top) as usize;
                            for x in ab.left.max(ctx.clip.left).max(0)..ab.right.min(ctx.clip.right).min(ctx.w) {
                                let cov = ctx.scratch[sy * (aw as usize) + (x - ab.left) as usize];
                                match &mut ctx.target {
                                    Target::Bgra(buf) => {
                                        let di = ((y as usize) * (ctx.w as usize) + (x as usize)) * 4;
                                        blend_bgra_linear(&mut buf[di..di + 4], col, cov as f32 / 255.0);
                                    }
                                    Target::AlphaMask(alpha) => {
                                        let di = (y as usize) * (ctx.w as usize) + (x as usize);
                                        alpha[di] = alpha[di].max(cov);
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
        Ok(())
    }

    fn DrawUnderline(&self, _: *const c_void, _: f32, _: f32, _: *const DWRITE_UNDERLINE, _: Ref<IUnknown>) -> Result<()> {
        Ok(())
    }

    fn DrawStrikethrough(&self, _: *const c_void, _: f32, _: f32, _: *const DWRITE_STRIKETHROUGH, _: Ref<IUnknown>) -> Result<()> {
        Ok(())
    }

    fn DrawInlineObject(
        &self,
        client_ctx: *const c_void,
        origin_x: f32,
        origin_y: f32,
        inline_obj: Ref<IDWriteInlineObject>,
        is_sideways: BOOL,
        is_rtl: BOOL,
        effect: Ref<IUnknown>,
    ) -> Result<()> {
        if !client_ctx.is_null()
            && let Ok(obj) = inline_obj.ok()
        {
            unsafe {
                let ctx = &*(client_ctx as *const DrawCtx<'_>);
                obj.Draw(
                    Some(client_ctx),
                    ctx.renderer,
                    origin_x,
                    origin_y,
                    is_sideways.as_bool(),
                    is_rtl.as_bool(),
                    effect.as_ref(),
                )?;
            }
        }
        Ok(())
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
