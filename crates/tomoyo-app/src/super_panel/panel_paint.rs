//! Minimalist pure-Rust SDF + ClearType GDI painter for Tomoyo Super Panel.

use super::panel_layout::{SuperHit, SuperPanelLayout, PAD_X};
use super::{InlineTransState, SuperAction, SuperActionKind, SuperContext};
use crate::context_card::TextKind;
use crate::renderer::{
    dip_rect, draw_multiline_gdi, draw_text_gdi, Canvas, DibSurface, FontPack, Rgb, ThemePalette,
};
use std::path::Path;
use tomoyo_core::Lang;
use windows::Win32::Graphics::Gdi::{BitBlt, GdiFlush, HDC, DT_CENTER, DT_LEFT, DT_RIGHT, SRCCOPY};

fn action_tile_colors(kind: &SuperActionKind, pal: &ThemePalette) -> (Rgb, Rgb, Rgb) {
    let dark = pal.is_dark;
    let tint = |lr, lg, lb, dr, dg, db| if dark { Rgb(dr, dg, db) } else { Rgb(lr, lg, lb) };
    match kind {
        SuperActionKind::QuickTranslate | SuperActionKind::OpenTranslator(_) => (
            tint(238, 242, 255, 39, 44, 78),
            tint(199, 210, 254, 67, 74, 128),
            tint(79, 70, 229, 165, 180, 252),
        ),
        SuperActionKind::CopyText { .. } => (
            tint(236, 253, 245, 22, 54, 43),
            tint(167, 243, 208, 40, 96, 76),
            tint(5, 150, 105, 110, 231, 183),
        ),
        SuperActionKind::OpenUrl(_) | SuperActionKind::WebSearch(_) => (
            tint(255, 247, 237, 66, 44, 24),
            tint(254, 215, 170, 120, 74, 38),
            tint(217, 119, 6, 251, 191, 36),
        ),
        SuperActionKind::RunFlow { .. } | SuperActionKind::RunScript { .. } => (
            tint(245, 243, 255, 52, 36, 76),
            tint(221, 214, 254, 88, 60, 128),
            tint(124, 58, 237, 196, 181, 253),
        ),
        SuperActionKind::AttachFiles(_) | SuperActionKind::CoreAction(_) => (
            tint(240, 249, 255, 24, 48, 68),
            tint(186, 230, 253, 44, 86, 120),
            tint(2, 132, 199, 125, 211, 252),
        ),
        SuperActionKind::FillLauncher(_) => (pal.pill_bg, pal.divider, pal.accent),
    }
}

fn context_pill_spec(ctx: &SuperContext, pal: &ThemePalette) -> (&'static str, Rgb, Rgb, Rgb) {
    let dark = pal.is_dark;
    let tint = |lr, lg, lb, dr, dg, db| if dark { Rgb(dr, dg, db) } else { Rgb(lr, lg, lb) };
    match ctx {
        SuperContext::Files { all_images: true, .. } => ("IMG", tint(240, 249, 255, 24, 48, 68), tint(186, 230, 253, 44, 86, 120), tint(2, 132, 199, 125, 211, 252)),
        SuperContext::Files { .. } => ("FILE", tint(255, 251, 235, 62, 48, 24), tint(253, 230, 138, 114, 84, 34), tint(180, 83, 9, 252, 211, 77)),
        SuperContext::Text { kind: TextKind::Url, .. } => ("URL", tint(238, 242, 255, 39, 44, 78), tint(199, 210, 254, 67, 74, 128), tint(79, 70, 229, 165, 180, 252)),
        SuperContext::Text { kind: TextKind::Path, .. } => ("PATH", tint(255, 251, 235, 62, 48, 24), tint(253, 230, 138, 114, 84, 34), tint(180, 83, 9, 252, 211, 77)),
        SuperContext::Text { kind: TextKind::Color, .. } => ("CLR", tint(245, 243, 255, 52, 36, 76), tint(221, 214, 254, 88, 60, 128), tint(124, 58, 237, 196, 181, 253)),
        SuperContext::Text { kind: TextKind::Json, .. } => ("JSON", tint(236, 253, 245, 22, 54, 43), tint(167, 243, 208, 40, 96, 76), tint(5, 150, 105, 110, 231, 183)),
        _ => ("TXT", pal.pill_bg, pal.divider, pal.text_muted),
    }
}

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
    focused_btn: Option<SuperHit>,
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

    let (pill_lbl, pill_bg, pill_bd, pill_fg) = context_pill_spec(ctx, &pal);
    let pill_w = 34.0;
    {
        let mut canvas = Canvas { buf: surf.pixels_mut(), w: width, h: height, scale };
        canvas.clear(pal.pop_bg);

        if let Some(cy) = layout.caption_y {
            canvas.fill_rounded_rect(PAD_X + 2.0, cy + 2.0, PAD_X + 2.0 + pill_w, cy + 18.0, 4.0, pill_bg);
            canvas.stroke_rounded_rect(PAD_X + 2.0, cy + 2.0, PAD_X + 2.0 + pill_w, cy + 18.0, 4.0, pill_bd);
        }

        if let Some(area) = layout.trans_area {
            let card_bg = if hovered == Some(SuperHit::CopyTranslation) && layout.copy_btn.is_some() {
                pal.card_sel
            } else {
                pal.footer_bg
            };
            canvas.fill_rounded_rect(area.x0, area.y0, area.x1, area.y1, 8.0, card_bg);
            canvas.stroke_rounded_rect(area.x0, area.y0, area.x1, area.y1, 8.0, pal.divider);
        }
        for (rc_opt, hit) in [
            (layout.retry_btn, SuperHit::RetryTranslation),
            (layout.copy_btn, SuperHit::CopyTranslation),
            (layout.open_tr_btn, SuperHit::OpenTranslator),
        ] {
            if let Some(rc) = rc_opt {
                let is_hov = hovered == Some(hit);
                let is_foc = focused_btn == Some(hit);
                if is_hov || is_foc {
                    canvas.fill_rounded_rect(rc.x0, rc.y0, rc.x1, rc.y1, 5.0, pal.chip_active_bg);
                }
                if is_foc {
                    canvas.stroke_rounded_rect(rc.x0, rc.y0, rc.x1, rc.y1, 5.0, pal.accent);
                }
            }
        }

        if let Some(dy) = layout.divider_y {
            canvas.fill_rect_dip(10.0, dy, layout.w_dip - 10.0, dy + 1.0, pal.divider);
        }

        for (idx, (act, rc)) in actions.iter().zip(layout.row_rects.iter()).enumerate() {
            if hovered == Some(SuperHit::Row(idx)) || selected_row == Some(idx) {
                canvas.fill_rounded_rect(rc.x0, rc.y0 + 1.0, rc.x1, rc.y1 - 1.0, 6.0, pal.card_sel);
                canvas.stroke_rounded_rect(rc.x0, rc.y0 + 1.0, rc.x1, rc.y1 - 1.0, 6.0, pal.sel_border);
                canvas.fill_rounded_rect(rc.x0 + 0.5, rc.y0 + 6.0, rc.x0 + 3.5, rc.y1 - 6.0, 1.5, pal.accent);
            }
            let (sq_bg, sq_bd, _) = action_tile_colors(&act.kind, &pal);
            canvas.fill_rounded_rect(rc.x0 + 8.0, rc.y0 + 4.0, rc.x0 + 32.0, rc.y0 + 28.0, 6.0, sq_bg);
            canvas.stroke_rounded_rect(rc.x0 + 8.0, rc.y0 + 4.0, rc.x0 + 32.0, rc.y0 + 28.0, 6.0, sq_bd);
        }

        canvas.stroke_rounded_rect(0.5, 0.5, layout.w_dip - 0.5, layout.h_dip - 0.5, 8.0, pal.border);
    }

    unsafe {
        let _ = GdiFlush();

        if let Some(cy) = layout.caption_y {
            draw_text_gdi(
                surf, &fonts.footer, pill_fg, pill_lbl,
                dip_rect(PAD_X + 2.0, cy + 2.0, PAD_X + 2.0 + pill_w, cy + 18.0, scale), DT_CENTER,
            );
            let cap = format_caption(ctx, lang);
            draw_text_gdi(
                surf, &fonts.footer, pal.text_muted, &cap,
                dip_rect(PAD_X + pill_w + 8.0, cy + 1.0, layout.w_dip - PAD_X - 4.0, cy + 20.0, scale), DT_LEFT,
            );
        }

        if let Some(area) = layout.trans_area {
            paint_trans_block(surf, fonts, pal, lang, scale, trans, layout, area, hovered, focused_btn);
        }

        for (idx, (act, rc)) in actions.iter().zip(layout.row_rects.iter()).enumerate() {
            let is_hov = hovered == Some(SuperHit::Row(idx)) || selected_row == Some(idx);
            let fg = if is_hov { pal.chip_active_text } else { pal.text_primary };
            let (_, _, sq_fg) = action_tile_colors(&act.kind, &pal);
            draw_text_gdi(
                surf, &fonts.footer, sq_fg, &act.glyph,
                dip_rect(rc.x0 + 8.0, rc.y0 + 4.0, rc.x0 + 32.0, rc.y0 + 28.0, scale), DT_CENTER,
            );
            draw_text_gdi(
                surf, if is_hov { &fonts.chip_active } else { &fonts.chip }, fg, &act.label,
                dip_rect(rc.x0 + 38.0, rc.y0, rc.x1 - 24.0, rc.y1, scale), DT_LEFT,
            );
            if idx < 8 {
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
    trans: &InlineTransState,
    layout: &SuperPanelLayout,
    area: super::panel_layout::DipRect,
    hovered: Option<SuperHit>,
    focused_btn: Option<SuperHit>,
) {
    unsafe {
        match trans {
            InlineTransState::Loading => {
                draw_text_gdi(
                    surf, &fonts.footer, pal.accent, lang.pick("正在翻译…", "Translating…"),
                    dip_rect(area.x0 + 8.0, area.y0 + 2.0, area.x1 - 8.0, area.y1 - 2.0, scale), DT_LEFT,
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
            let fg = if hovered == Some(SuperHit::RetryTranslation) || focused_btn == Some(SuperHit::RetryTranslation) { pal.accent } else { pal.text_muted };
            draw_text_gdi(surf, &fonts.footer, fg, lang.pick("重试", "Retry"), dip_rect(rc.x0, rc.y0, rc.x1, rc.y1, scale), DT_CENTER);
        }
        if let Some(rc) = layout.copy_btn {
            let fg = if hovered == Some(SuperHit::CopyTranslation) || focused_btn == Some(SuperHit::CopyTranslation) { pal.accent } else { pal.text_muted };
            draw_text_gdi(surf, &fonts.footer, fg, lang.pick("复制", "Copy"), dip_rect(rc.x0, rc.y0, rc.x1, rc.y1, scale), DT_CENTER);
        }
        if let Some(rc) = layout.open_tr_btn {
            let fg = if hovered == Some(SuperHit::OpenTranslator) || focused_btn == Some(SuperHit::OpenTranslator) { pal.accent } else { pal.text_muted };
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
