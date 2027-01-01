//! SDF + ClearType GDI paint pass for the Quick Add/Edit Filter modal.

use super::{
    cond_chip_rect, expr_has_token, preset_rect, DlgHit, DlgRenderParams, CANCEL_BTN, CLOSE_BTN,
    COND_CHIPS, FIELD_RECTS, FOOTER_Y_DIP, HEADER_H_DIP, PRESETS, PREVIEW_BOX, SAVE_BTN,
};
use crate::renderer::{dip_rect, draw_text_gdi, Canvas, DibSurface, FontPack, Rgb};
use tomoyo_core::Lang;
use windows::Win32::Graphics::Gdi::{BitBlt, GdiFlush, HDC, SRCCOPY, DT_CENTER, DT_LEFT, DT_RIGHT};

pub(super) fn paint_dialog_surface(
    screen_dc: HDC,
    surf: &mut DibSurface,
    fonts: &FontPack,
    w: i32,
    h: i32,
    p: &DlgRenderParams<'_>,
) {
    let scale = p.scale.max(1.0);
    let pal = p.pal;
    let zh = p.lang == Lang::Zh;
    let err_col = if pal.is_dark { Rgb(0xF8, 0x71, 0x71) } else { Rgb(0xDC, 0x26, 0x26) };
    let (w_dip, h_dip) = (w as f32 / scale, h as f32 / scale);
    {
        let mut canvas = Canvas { buf: surf.pixels_mut(), w, h, scale };
        canvas.clear(pal.pop_bg);

        canvas.fill_rect_dip(0.0, HEADER_H_DIP, w_dip, HEADER_H_DIP + 1.0, pal.divider);
        if p.hovered == Some(DlgHit::Close) {
            canvas.fill_rounded_rect(CLOSE_BTN.0, CLOSE_BTN.1, CLOSE_BTN.2, CLOSE_BTN.3, 6.0, pal.card_hover);
        }

        for (i, &r) in FIELD_RECTS.iter().enumerate() {
            let is_foc = p.focused == Some(i as u8);
            canvas.fill_rounded_rect(r.0, r.1, r.2, r.3, 8.0, pal.bg);
            canvas.stroke_rounded_rect(r.0, r.1, r.2, r.3, 8.0, if is_foc { pal.accent } else { pal.border });
            if is_foc {
                canvas.stroke_rounded_rect(r.0 + 0.5, r.1 + 0.5, r.2 - 0.5, r.3 - 0.5, 7.5, pal.accent);
            }
        }

        for i in 0..PRESETS.len() {
            let r = preset_rect(i);
            let hov = p.hovered == Some(DlgHit::Preset(i));
            let (bg, bd) = if hov { (pal.chip_hover_bg, pal.chip_hover_border) } else { (pal.chip_bg, pal.chip_border) };
            canvas.fill_rounded_rect(r.0, r.1, r.2, r.3, 6.0, bg);
            canvas.stroke_rounded_rect(r.0, r.1, r.2, r.3, 6.0, bd);
        }

        for (i, (_, _, tok)) in COND_CHIPS.iter().enumerate() {
            let r = cond_chip_rect(i);
            let active = expr_has_token(p.live_expr, tok);
            let hov = p.hovered == Some(DlgHit::CondChip(i));
            let (bg, bd) = if active {
                (pal.chip_active_bg, pal.chip_active_border)
            } else if hov {
                (pal.chip_hover_bg, pal.chip_hover_border)
            } else {
                (pal.chip_bg, pal.chip_border)
            };
            canvas.fill_rounded_rect(r.0, r.1, r.2, r.3, 6.0, bg);
            canvas.stroke_rounded_rect(r.0, r.1, r.2, r.3, 6.0, bd);
        }

        canvas.fill_rounded_rect(PREVIEW_BOX.0, PREVIEW_BOX.1, PREVIEW_BOX.2, PREVIEW_BOX.3, 7.0, pal.footer_bg);
        canvas.stroke_rounded_rect(PREVIEW_BOX.0, PREVIEW_BOX.1, PREVIEW_BOX.2, PREVIEW_BOX.3, 7.0, pal.divider);
        let dot_col = if p.error.is_some() { err_col } else if p.has_rule { pal.accent } else { pal.text_muted };
        canvas.fill_rounded_rect(32.0, 337.0, 38.0, 343.0, 3.0, dot_col);

        canvas.fill_rect_dip(0.0, FOOTER_Y_DIP, w_dip, h_dip, pal.footer_bg);
        canvas.fill_rect_dip(0.0, FOOTER_Y_DIP, w_dip, FOOTER_Y_DIP + 1.0, pal.divider);

        let (cbg, cbd) = if p.hovered == Some(DlgHit::Cancel) { (pal.card_hover, pal.text_muted) } else { (pal.pill_bg, pal.border) };
        canvas.fill_rounded_rect(CANCEL_BTN.0, CANCEL_BTN.1, CANCEL_BTN.2, CANCEL_BTN.3, 7.0, cbg);
        canvas.stroke_rounded_rect(CANCEL_BTN.0, CANCEL_BTN.1, CANCEL_BTN.2, CANCEL_BTN.3, 7.0, cbd);

        let save_col = if p.hovered == Some(DlgHit::Save) {
            if pal.is_dark { Rgb(0x8D, 0x94, 0xFF) } else { Rgb(0x2F, 0x4E, 0xCC) }
        } else {
            pal.accent
        };
        canvas.fill_rounded_rect(SAVE_BTN.0, SAVE_BTN.1, SAVE_BTN.2, SAVE_BTN.3, 7.0, save_col);

        canvas.fill_rect_dip(0.0, 0.0, w_dip, 1.0, pal.border);
        canvas.fill_rect_dip(0.0, h_dip - 1.0, w_dip, h_dip, pal.border);
        canvas.fill_rect_dip(0.0, 0.0, 1.0, h_dip, pal.border);
        canvas.fill_rect_dip(w_dip - 1.0, 0.0, w_dip, h_dip, pal.border);
    }

    unsafe {
        let _ = GdiFlush();
        let title = match (p.is_edit, zh) {
            (true, true) => "编辑自定义标签",
            (true, false) => "Edit Custom Tag",
            (false, true) => "快速添加搜索标签",
            (false, false) => "Quick Add Search Tag",
        };
        let sub = if zh { "支持侧栏点击与 @标签 直达过滤" } else { "Instant sidebar filter & @tag syntax" };
        draw_text_gdi(surf, &fonts.title, pal.text_primary, title, dip_rect(22.0, 10.0, 374.0, 31.0, scale), DT_LEFT);
        draw_text_gdi(surf, &fonts.footer, pal.text_muted, sub, dip_rect(22.0, 31.0, 374.0, 49.0, scale), DT_LEFT);
        let close_col = if p.hovered == Some(DlgHit::Close) { pal.text_primary } else { pal.text_muted };
        draw_text_gdi(surf, &fonts.chip, close_col, "×", dip_rect(CLOSE_BTN.0, CLOSE_BTN.1, CLOSE_BTN.2, CLOSE_BTN.3, scale), DT_CENTER);

        let labels = if zh { ["标签名称", "文件扩展名", "高级筛选条件"] } else { ["Tag Name", "File Extensions", "Advanced Filter"] };
        for (i, lbl) in labels.iter().enumerate() {
            let y0 = FIELD_RECTS[i].1 - 20.0;
            draw_text_gdi(surf, &fonts.chip_active, pal.text_secondary, lbl, dip_rect(22.0, y0, 260.0, FIELD_RECTS[i].1 - 3.0, scale), DT_LEFT);
        }
        let f2_hint = if zh { "可选 · 点下方一键添加" } else { "Optional · Click chips" };
        draw_text_gdi(surf, &fonts.footer, pal.text_muted, f2_hint, dip_rect(240.0, FIELD_RECTS[2].1 - 20.0, 408.0, FIELD_RECTS[2].1 - 3.0, scale), DT_RIGHT);

        let tpl_lbl = if zh { "快捷预设" } else { "Presets" };
        draw_text_gdi(surf, &fonts.footer, pal.text_muted, tpl_lbl, dip_rect(22.0, 194.0, 78.0, 216.0, scale), DT_LEFT);
        for (i, (cz, ce, _)) in PRESETS.iter().enumerate() {
            let r = preset_rect(i);
            let col = if p.hovered == Some(DlgHit::Preset(i)) { pal.chip_hover_text } else { pal.chip_text };
            draw_text_gdi(surf, &fonts.footer, col, if zh { cz } else { ce }, dip_rect(r.0, r.1, r.2, r.3, scale), DT_CENTER);
        }

        for (i, (cz, ce, tok)) in COND_CHIPS.iter().enumerate() {
            let r = cond_chip_rect(i);
            let active = expr_has_token(p.live_expr, tok);
            let hov = p.hovered == Some(DlgHit::CondChip(i));
            let col = if active { pal.chip_active_text } else if hov { pal.chip_hover_text } else { pal.chip_text };
            draw_text_gdi(surf, &fonts.footer, col, if zh { cz } else { ce }, dip_rect(r.0, r.1, r.2, r.3, scale), DT_CENTER);
        }

        let (msg_text, msg_col) = if let Some(err) = p.error { (err, err_col) } else { (p.preview, pal.text_secondary) };
        draw_text_gdi(surf, &fonts.footer, msg_col, msg_text, dip_rect(46.0, 326.0, 400.0, 354.0, scale), DT_LEFT);

        let tip = if zh { "Enter 保存 · Esc 取消" } else { "Enter Save · Esc Cancel" };
        draw_text_gdi(surf, &fonts.footer, pal.text_muted, tip, dip_rect(22.0, 382.0, 216.0, 412.0, scale), DT_LEFT);

        let cancel_txt = if zh { "取消" } else { "Cancel" };
        let save_txt = if zh { "保存并应用" } else { "Save Tag" };
        draw_text_gdi(surf, &fonts.chip, pal.text_secondary, cancel_txt, dip_rect(CANCEL_BTN.0, CANCEL_BTN.1, CANCEL_BTN.2, CANCEL_BTN.3, scale), DT_CENTER);
        draw_text_gdi(surf, &fonts.chip_active, Rgb(0xFF, 0xFF, 0xFF), save_txt, dip_rect(SAVE_BTN.0, SAVE_BTN.1, SAVE_BTN.2, SAVE_BTN.3, scale), DT_CENTER);

        let _ = BitBlt(screen_dc, 0, 0, w, h, Some(surf.mem_dc), 0, 0, SRCCOPY);
    }
}
