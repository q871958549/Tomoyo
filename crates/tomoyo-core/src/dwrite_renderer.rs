//! Pure-CPU DirectWrite `IDWriteTextRenderer` glyph rasterizer & linear-light ClearType blender.

use crate::color_lut::{blend_bgra_cleartype_linear, blend_bgra_linear};
use std::ffi::c_void;
use windows::core::{implement, IUnknown, Ref, Result, BOOL};
use windows::Win32::Foundation::RECT;
use windows::Win32::Graphics::DirectWrite::{
    IDWriteFactory, IDWriteInlineObject, IDWritePixelSnapping_Impl, IDWriteTextRenderer,
    IDWriteTextRenderer_Impl, DWRITE_GLYPH_RUN, DWRITE_GLYPH_RUN_DESCRIPTION, DWRITE_MATRIX,
    DWRITE_MEASURING_MODE, DWRITE_RENDERING_MODE_NATURAL_SYMMETRIC, DWRITE_STRIKETHROUGH,
    DWRITE_TEXTURE_ALIASED_1x1, DWRITE_TEXTURE_CLEARTYPE_3x1, DWRITE_UNDERLINE,
};

pub(crate) enum Target<'a> {
    Bgra(&'a mut [u8]),
    AlphaMask(&'a mut [u8]),
}

pub(crate) struct DrawCtx<'a> {
    pub(crate) factory: &'a IDWriteFactory,
    pub(crate) renderer: &'a IDWriteTextRenderer,
    pub(crate) target: Target<'a>,
    pub(crate) w: i32,
    pub(crate) h: i32,
    pub(crate) clip: RECT,
    pub(crate) base_color: (u8, u8, u8),
    pub(crate) hl_color: (u8, u8, u8),
    pub(crate) scratch: &'a mut Vec<u8>,
}

#[implement(IDWriteTextRenderer)]
pub(crate) struct CpuGlyphRenderer;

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
