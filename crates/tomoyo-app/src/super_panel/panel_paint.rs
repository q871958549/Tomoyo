//! Minimalist pure-Rust SDF + ClearType GDI painter for Tomoyo Super Panel.

use super::panel_layout::{SuperHit, SuperPanelLayout, PAD_X};
use super::{InlineTransState, SuperAction, SuperContext};
use crate::renderer::{
    dip_rect, draw_multiline_gdi, draw_text_gdi, Canvas, DibSurface, FontPack, ThemePalette,
};
use std::path::Path;
use tomoyo_core::Lang;
use windows::Win32::Graphics::Gdi::{BitBlt, GdiFlush, HDC, DT_CENTER, DT_LEFT, DT_RIGHT, SRCCOPY};

#[allow(clippy::too_many_arguments)]
pub fn paint_super_panel(
    screen_hdc: HDC,
    width: i32,
    height: i32,
    scale: f32,
    pal: ThemePalette,
    lang: Lang,
    fonts: &FontPack,
    surface: &mut Option<DibSurface>,
    ctx: &SuperContext,
    trans: &InlineTransState,
    actions: &[SuperAction],
    layout: &SuperPanelLayout,
    hovered: Option<SuperHit>,
    selected_row: Option<usize>,
) {
    if width <= 0 || height <= 0 {
        return;
    }
    if surface.as_ref().map(|s| (s.width, s.height)) != Some((width, height)) {
        *surface = None;
        *surface = DibSurface::create(screen_hdc, width, height);
    }
    let Some(surf) = surface.as_mut() else {
        return;
    };

    {
        let mut canvas = Canvas { buf: surf.pixels_mut(), w: width, h: height, scale };
        canvas.clear(pal.pop_bg);

        if let Some(area) = layout.trans_area {
            let card_bg = if hovered == Some(SuperHit::CopyTranslation) {
                pal.card_sel
            } else {
                pal.footer_bg
            };
            canvas.fill_rounded_rect(area.x0, area.y0, area.x1, area.y1, 8.0, card_bg);
            canvas.stroke_rounded_rect(area.x0, area.y0, area.x1, area.y1, 8.0, pal.divider);
        }
        if let Some(rc) = layout.retry_btn
            && hovered == Some(SuperHit::RetryTranslation)
        {
            canvas.fill_rounded_rect(rc.x0, rc.y0, rc.x1, rc.y1, 5.0, pal.chip_active_bg);
        }
        if let Some(rc) = layout.copy_btn
            && hovered == Some(SuperHit::CopyTranslation)
        {
            canvas.fill_rounded_rect(rc.x0, rc.y0, rc.x1, rc.y1, 5.0, pal.chip_active_bg);
        }
        if let Some(rc) = layout.open_tr_btn
            && hovered == Some(SuperHit::OpenTranslator)
        {
            canvas.fill_rounded_rect(rc.x0, rc.y0, rc.x1, rc.y1, 5.0, pal.chip_active_bg);
        }

        if let Some(dy) = layout.divider_y {
            canvas.fill_rect_dip(10.0, dy, layout.w_dip - 10.0, dy + 1.0, pal.divider);
        }

        for (idx, rc) in layout.row_rects.iter().enumerate() {
            if hovered == Some(SuperHit::Row(idx)) || selected_row == Some(idx) {
                canvas.fill_rounded_rect(rc.x0, rc.y0 + 1.0, rc.x1, rc.y1 - 1.0, 6.0, pal.chip_active_bg);
            }
        }

        canvas.stroke_rounded_rect(0.5, 0.5, layout.w_dip - 0.5, layout.h_dip - 0.5, 8.0, pal.border);
    }

    unsafe {
        let _ = GdiFlush();

        if let Some(cy) = layout.caption_y {
            let cap = format_caption(ctx, lang);
            draw_text_gdi(
                surf, &fonts.footer, pal.text_muted, &cap,
                dip_rect(PAD_X + 6.0, cy + 1.0, layout.w_dip - PAD_X - 6.0, cy + 20.0, scale), DT_LEFT,
            );
        }

        if let Some(area) = layout.trans_area {
            paint_trans_block(surf, fonts, pal, lang, scale, ctx, trans, layout, area, hovered);
        }

        for (idx, (act, rc)) in actions.iter().zip(layout.row_rects.iter()).enumerate() {
            let is_hov = hovered == Some(SuperHit::Row(idx)) || selected_row == Some(idx);
            let fg = if is_hov { pal.chip_active_text } else { pal.text_primary };
            let glyph_col = if is_hov { pal.accent } else { pal.text_muted };
            draw_text_gdi(
                surf, &fonts.footer, glyph_col, &act.glyph,
                dip_rect(rc.x0 + 4.0, rc.y0, rc.x0 + 24.0, rc.y1, scale), DT_CENTER,
            );
            draw_text_gdi(
                surf, if is_hov { &fonts.chip_active } else { &fonts.chip }, fg, &act.label,
                dip_rect(rc.x0 + 26.0, rc.y0, rc.x1 - 24.0, rc.y1, scale), DT_LEFT,
            );
            if idx < 6 {
                let digit = (idx + 1).to_string();
                let hint_col = if is_hov { pal.accent } else { pal.text_muted };
                draw_text_gdi(
                    surf, &fonts.footer, hint_col, &digit,
                    dip_rect(rc.x1 - 22.0, rc.y0, rc.x1 - 6.0, rc.y1, scale), DT_RIGHT,
                );
            }
        }

        let _ = BitBlt(screen_hdc, 0, 0, width, height, Some(surf.mem_dc), 0, 0, SRCCOPY);
    }
}

#[allow(clippy::too_many_arguments)]
unsafe fn paint_trans_block(
    surf: &mut DibSurface,
    fonts: &FontPack,
    pal: ThemePalette,
    lang: Lang,
    scale: f32,
    ctx: &SuperContext,
    trans: &InlineTransState,
    layout: &SuperPanelLayout,
    area: super::panel_layout::DipRect,
    hovered: Option<SuperHit>,
) {
    unsafe {
        match trans {
            InlineTransState::Loading => {
                let snip = format_caption(ctx, lang);
                let src_line = if snip.is_empty() {
                    lang.pick("选区文本", "Selection").to_string()
                } else {
                    format!("“{snip}”")
                };
                draw_text_gdi(
                    surf, &fonts.footer, pal.text_primary, &src_line,
                    dip_rect(area.x0 + 8.0, area.y0 + 5.0, area.x1 - 8.0, area.y0 + 22.0, scale), DT_LEFT,
                );
                draw_text_gdi(
                    surf, &fonts.footer, pal.accent, lang.pick("正在翻译…", "Translating…"),
                    dip_rect(area.x0 + 8.0, area.y0 + 23.0, area.x1 - 8.0, area.y1 - 4.0, scale), DT_LEFT,
                );
            }
            InlineTransState::Error { message } => {
                let hdr_r = layout.retry_btn.map(|b| b.x0 - 4.0).unwrap_or(area.x1 - 8.0);
                draw_text_gdi(
                    surf, &fonts.footer, pal.text_muted, lang.pick("翻译暂不可用", "Translation unavailable"),
                    dip_rect(area.x0 + 8.0, area.y0 + 4.0, hdr_r, area.y0 + 22.0, scale), DT_LEFT,
                );
                draw_text_gdi(
                    surf, &fonts.footer, pal.text_secondary, message,
                    dip_rect(area.x0 + 8.0, area.y0 + 24.0, area.x1 - 8.0, area.y1 - 4.0, scale), DT_LEFT,
                );
            }
            InlineTransState::Ready { translated, engine_name, phonetic, dict } => {
                let short_engine = engine_name.split(" / ").next().unwrap_or(engine_name).trim();
                let meta = match phonetic.as_deref().filter(|p| !p.is_empty()) {
                    Some(ph) => format!("{short_engine} · {ph}"),
                    None => short_engine.to_string(),
                };
                let meta_r = layout.copy_btn.map(|b| b.x0 - 4.0).unwrap_or(area.x1 - 8.0);
                draw_text_gdi(
                    surf, &fonts.footer, pal.text_muted, &meta,
                    dip_rect(area.x0 + 8.0, area.y0 + 4.0, meta_r, area.y0 + 22.0, scale), DT_LEFT,
                );
                let primary_y0 = area.y0 + 24.0;
                let primary_y1 = layout.trans_dict_y.unwrap_or(area.y1 - 4.0) - 2.0;
                draw_multiline_gdi(
                    surf, &fonts.chip_active, pal.text_primary, translated,
                    dip_rect(area.x0 + 8.0, primary_y0, area.x1 - 8.0, primary_y1, scale),
                );
                if let Some(d) = dict.as_deref().filter(|s| !s.is_empty())
                    && let Some(dy0) = layout.trans_dict_y
                {
                    draw_multiline_gdi(
                        surf, &fonts.footer, pal.text_secondary, d,
                        dip_rect(area.x0 + 8.0, dy0, area.x1 - 8.0, area.y1 - 4.0, scale),
                    );
                }
            }
            InlineTransState::Hidden => {}
        }

        if let Some(rc) = layout.retry_btn {
            let fg = if hovered == Some(SuperHit::RetryTranslation) { pal.accent } else { pal.text_muted };
            draw_text_gdi(surf, &fonts.footer, fg, lang.pick("重试", "Retry"), dip_rect(rc.x0, rc.y0, rc.x1, rc.y1, scale), DT_CENTER);
        }
        if let Some(rc) = layout.copy_btn {
            let fg = if hovered == Some(SuperHit::CopyTranslation) { pal.accent } else { pal.text_muted };
            draw_text_gdi(surf, &fonts.footer, fg, lang.pick("复制", "Copy"), dip_rect(rc.x0, rc.y0, rc.x1, rc.y1, scale), DT_CENTER);
        }
        if let Some(rc) = layout.open_tr_btn {
            let fg = if hovered == Some(SuperHit::OpenTranslator) { pal.accent } else { pal.text_muted };
            draw_text_gdi(surf, &fonts.footer, fg, lang.pick("对照 ↗", "More ↗"), dip_rect(rc.x0, rc.y0, rc.x1, rc.y1, scale), DT_CENTER);
        }
    }
}

fn format_caption(ctx: &SuperContext, lang: Lang) -> String {
    match ctx {
        SuperContext::Empty => String::new(),
        SuperContext::Text { raw, .. } => {
            raw.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(24).collect()
        }
        SuperContext::Files { paths, .. } => {
            if paths.len() == 1 {
                paths[0]
                    .as_str()
                    .rsplit(['\\', '/'])
                    .next()
                    .unwrap_or(&paths[0])
                    .to_string()
            } else {
                let first = Path::new(&paths[0]).file_name().and_then(|s| s.to_str()).unwrap_or("");
                match lang {
                    Lang::Zh => format!("{first} 等 {} 项", paths.len()),
                    Lang::En => format!("{first} +{}", paths.len() - 1),
                }
            }
        }
    }
}
