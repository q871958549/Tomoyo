//! Pure-CPU DirectWrite (`DWRITE_RENDERING_MODE_NATURAL_SYMMETRIC` + `3x1` ClearType)
//! text rasterizer compositing via linear-light LUT directly into `DibSurface` 32-bit BGRA.
//! Zero Direct2D / WARP / GPU dependencies; strict 0 GDI-handle leak and hibernation cleanup.

use super::color_lut::{blend_bgra_cleartype_linear, blend_bgra_linear};
use super::theme::Rgb;
use std::cell::RefCell;
use std::ffi::c_void;
use std::sync::OnceLock;
use windows::core::{implement, w, IUnknown, Interface, PCWSTR, Ref, Result, BOOL};
use windows::Win32::Foundation::RECT;
use windows::Win32::Graphics::DirectWrite::{
    DWriteCreateFactory, IDWriteFactory, IDWriteInlineObject, IDWritePixelSnapping_Impl,
    IDWriteTextFormat, IDWriteTextRenderer, IDWriteTextRenderer_Impl, DWRITE_FACTORY_TYPE_SHARED,
    DWRITE_FONT_STRETCH_NORMAL, DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_WEIGHT, DWRITE_GLYPH_RUN,
    DWRITE_GLYPH_RUN_DESCRIPTION, DWRITE_MATRIX, DWRITE_MEASURING_MODE,
    DWRITE_PARAGRAPH_ALIGNMENT_CENTER, DWRITE_PARAGRAPH_ALIGNMENT_NEAR,
    DWRITE_RENDERING_MODE_NATURAL_SYMMETRIC, DWRITE_STRIKETHROUGH, DWRITE_TEXT_ALIGNMENT_CENTER,
    DWRITE_TEXT_ALIGNMENT_LEADING, DWRITE_TEXT_ALIGNMENT_TRAILING, DWRITE_TEXT_RANGE,
    DWRITE_TEXTURE_ALIASED_1x1, DWRITE_TEXTURE_CLEARTYPE_3x1, DWRITE_TRIMMING,
    DWRITE_TRIMMING_GRANULARITY_CHARACTER, DWRITE_UNDERLINE, DWRITE_WORD_WRAPPING_NO_WRAP,
    DWRITE_WORD_WRAPPING_WRAP,
};
use windows::Win32::Graphics::Gdi::{DRAW_TEXT_FORMAT, DT_CENTER, DT_RIGHT};

struct SendSyncFactory(Option<IDWriteFactory>);
unsafe impl Send for SendSyncFactory {}
unsafe impl Sync for SendSyncFactory {}

struct SendSyncMarker(IUnknown);
unsafe impl Send for SendSyncMarker {}
unsafe impl Sync for SendSyncMarker {}

fn dwrite_factory() -> Option<&'static IDWriteFactory> {
    static FACTORY: OnceLock<SendSyncFactory> = OnceLock::new();
    FACTORY
        .get_or_init(|| SendSyncFactory(unsafe { DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED).ok() }))
        .0
        .as_ref()
}

fn highlight_effect_marker() -> Option<&'static IUnknown> {
    static MARKER: OnceLock<Option<SendSyncMarker>> = OnceLock::new();
    MARKER
        .get_or_init(|| {
            let r: IDWriteTextRenderer = CpuGlyphRenderer.into();
            r.cast::<IUnknown>().ok().map(SendSyncMarker)
        })
        .as_ref()
        .map(|m| &m.0)
}

thread_local! {
    static ALPHA_SCRATCH: RefCell<Vec<u8>> = const { RefCell::new(Vec::new()) };
}

pub struct DWriteFont {
    pub format: IDWriteTextFormat,
    pub ellipsis: Option<IDWriteInlineObject>,
}

pub fn create_dwrite_font(family: &str, px_height: f32, weight: u16) -> Option<DWriteFont> {
    let factory = dwrite_factory()?;
    let fam_w: Vec<u16> = family.encode_utf16().chain(std::iter::once(0)).collect();
    unsafe {
        let format = factory
            .CreateTextFormat(
                PCWSTR(fam_w.as_ptr()),
                None,
                DWRITE_FONT_WEIGHT(weight as i32),
                DWRITE_FONT_STYLE_NORMAL,
                DWRITE_FONT_STRETCH_NORMAL,
                px_height.max(6.0),
                w!("zh-CN"),
            )
            .ok()?;
        let ellipsis = factory.CreateEllipsisTrimmingSign(&format).ok();
        Some(DWriteFont { format, ellipsis })
    }
}

struct DrawCtx<'a> {
    factory: &'a IDWriteFactory,
    buf: &'a mut [u8],
    w: i32,
    h: i32,
    clip: RECT,
    base_color: Rgb,
    hl_color: Rgb,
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
            let bw = bounds.right - bounds.left;
            let bh = bounds.bottom - bounds.top;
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
                    let dst_row = (y as usize) * (ctx.w as usize) * 4;
                    let src_row = sy * (bw as usize) * 3;
                    for x in x0..x1 {
                        let sx = (x - bounds.left) as usize * 3;
                        let di = dst_row + (x as usize) * 4;
                        blend_bgra_cleartype_linear(
                            &mut ctx.buf[di..di + 4],
                            col,
                            ctx.scratch[src_row + sx],
                            ctx.scratch[src_row + sx + 1],
                            ctx.scratch[src_row + sx + 2],
                        );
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
                            let dst_row = (y as usize) * (ctx.w as usize) * 4;
                            for x in ab.left.max(ctx.clip.left).max(0)..ab.right.min(ctx.clip.right).min(ctx.w) {
                                let a = ctx.scratch[sy * (aw as usize) + (x - ab.left) as usize] as f32 / 255.0;
                                let di = dst_row + (x as usize) * 4;
                                blend_bgra_linear(&mut ctx.buf[di..di + 4], col, a);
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
        if let Ok(obj) = inline_obj.ok() {
            let renderer: IDWriteTextRenderer = CpuGlyphRenderer.into();
            unsafe {
                obj.Draw(
                    Some(client_ctx),
                    &renderer,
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
    base_color: Rgb,
    hl_color: Rgb,
    text: &str,
    spans: &[(usize, usize)],
    rect: RECT,
    align: DRAW_TEXT_FORMAT,
    multiline: bool,
) {
    if text.is_empty() || rect.right <= rect.left || rect.bottom <= rect.top {
        return;
    }
    let Some(factory) = dwrite_factory() else { return };
    let wide: Vec<u16> = text.encode_utf16().collect();
    if wide.is_empty() {
        return;
    }
    let max_w = (rect.right - rect.left).max(1) as f32;
    let max_h = (rect.bottom - rect.top).max(1) as f32;
    unsafe {
        let Ok(layout) = factory.CreateTextLayout(&wide, &font.format, max_w, max_h) else { return };
        let h_align = if (align.0 & DT_CENTER.0) == DT_CENTER.0 {
            DWRITE_TEXT_ALIGNMENT_CENTER
        } else if (align.0 & DT_RIGHT.0) == DT_RIGHT.0 {
            DWRITE_TEXT_ALIGNMENT_TRAILING
        } else {
            DWRITE_TEXT_ALIGNMENT_LEADING
        };
        let _ = layout.SetTextAlignment(h_align);
        let _ = layout.SetParagraphAlignment(if multiline { DWRITE_PARAGRAPH_ALIGNMENT_NEAR } else { DWRITE_PARAGRAPH_ALIGNMENT_CENTER });
        let _ = layout.SetWordWrapping(if multiline { DWRITE_WORD_WRAPPING_WRAP } else { DWRITE_WORD_WRAPPING_NO_WRAP });
        let trim = DWRITE_TRIMMING { granularity: DWRITE_TRIMMING_GRANULARITY_CHARACTER, delimiter: 0, delimiterCount: 0 };
        let _ = layout.SetTrimming(&trim, font.ellipsis.as_ref());

        if !spans.is_empty()
            && let Some(marker) = highlight_effect_marker()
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

        let renderer: IDWriteTextRenderer = CpuGlyphRenderer.into();
        ALPHA_SCRATCH.with(|cell| {
            let mut scratch = cell.borrow_mut();
            let mut ctx = DrawCtx { factory, buf, w, h, clip: rect, base_color, hl_color, scratch: &mut scratch };
            let _ = layout.Draw(Some(&mut ctx as *mut _ as *const c_void), &renderer, rect.left as f32, rect.top as f32);
        });
    }
}

#[allow(clippy::too_many_arguments)]
pub fn draw_text_dwrite(buf: &mut [u8], w: i32, h: i32, font: &DWriteFont, color: Rgb, text: &str, rect: RECT, align: DRAW_TEXT_FORMAT) {
    draw_layout_internal(buf, w, h, font, color, color, text, &[], rect, align, false);
}

#[allow(clippy::too_many_arguments)]
pub fn draw_text_highlighted_dwrite(
    buf: &mut [u8], w: i32, h: i32, font: &DWriteFont, base_color: Rgb, hl_color: Rgb, text: &str, spans: &[(usize, usize)], rect: RECT,
) {
    draw_layout_internal(buf, w, h, font, base_color, hl_color, text, spans, rect, windows::Win32::Graphics::Gdi::DT_LEFT, false);
}

pub fn draw_multiline_dwrite(buf: &mut [u8], w: i32, h: i32, font: &DWriteFont, color: Rgb, text: &str, rect: RECT) {
    draw_layout_internal(buf, w, h, font, color, color, text, &[], rect, windows::Win32::Graphics::Gdi::DT_LEFT, true);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dwrite_natural_symmetric_renders_subpixel_cleartype_and_highlights() {
        let f = create_dwrite_font("Microsoft YaHei UI", 16.0, 500).expect("dwrite factory & font");
        let (w, h) = (260i32, 48i32);
        let mut buf = vec![0xFFu8; (w * h * 4) as usize];
        draw_text_highlighted_dwrite(
            &mut buf, w, h, &f, Rgb(20, 24, 32), Rgb(37, 99, 235), "Tomoyo 高清字体 123", &[(0, 6)],
            RECT { left: 8, top: 4, right: 252, bottom: 44 },
        );
        let non_white = buf.chunks_exact(4).filter(|p| p[0] < 250 || p[1] < 250 || p[2] < 250).count();
        let subpixel_edges = buf.chunks_exact(4).filter(|p| p[0] != p[1] || p[1] != p[2]).count();
        assert!(non_white >= 120, "expected >=120 painted text pixels, got {non_white}");
        assert!(subpixel_edges >= 40, "expected >=40 ClearType RGB subpixel edge pixels, got {subpixel_edges}");

        for _ in 0..50 {
            let mut b2 = vec![0x18u8; 160 * 32 * 4];
            draw_text_dwrite(&mut b2, 160, 32, &f, Rgb(245, 247, 250), "Soak 循环", RECT { left: 4, top: 2, right: 156, bottom: 30 }, DT_CENTER);
        }
    }
}
