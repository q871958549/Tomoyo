//! ClearType GDI typography, shell icon blit, preview pane, action menu, and footer pass.

use super::filter_sidebar::paint_sidebar_gdi;
use super::gdi::{
    dip_rect, draw_multiline_gdi, draw_text_gdi, draw_text_highlighted_gdi, DibSurface, FontPack,
};
use super::row_style::{self, IconTextMode, VisualKind};
use super::theme::Rgb;
use super::{FrameLayout, RenderState};
use crate::icons::IconCache;
use crate::image_icons::ImageIconCache;
use std::path::Path;
use tomoyo_core::{current_process_stats, highlight_title_ranges, Lang};
use tomoyo_protocol::{extension_short_tag, IconSpec, ResultCategory, ResultItem};
use windows::Win32::Graphics::Gdi::{BitBlt, GdiFlush, HDC, SRCCOPY, DT_CENTER, DT_LEFT, DT_RIGHT};

#[allow(clippy::too_many_arguments)]
pub(super) fn paint_gdi_pass(
    surface: &mut DibSurface,
    fonts: &FontPack,
    icons: &mut IconCache,
    image_icons: &mut ImageIconCache,
    width: i32,
    height: i32,
    scale: f32,
    lay: &FrameLayout,
    state: &RenderState<'_>,
    screen_hdc: HDC,
) {
    let pal = state.theme;
    unsafe {
        let _ = GdiFlush();

        let mut header_right_x = lay.w_dip - 16.0;
        if let Some(mode) = state.mode_badge {
            let pill_w = (mode.chars().count() as f32 * 9.5 + 22.0).clamp(58.0, 130.0);
            let px0 = header_right_x - pill_w;
            draw_text_gdi(surface, &fonts.chip_active, pal.chip_active_text, mode, dip_rect(px0, 19.0, header_right_x, 43.0, scale), DT_CENTER);
            header_right_x = px0 - 8.0;
        }
        if let Some(cap) = state.attached_capsule {
            let cap_w = (cap.chars().count() as f32 * 8.5 + 24.0).clamp(96.0, 210.0);
            let cx0 = header_right_x - cap_w;
            draw_text_gdi(surface, &fonts.chip, pal.text_primary, cap, dip_rect(cx0 + 6.0, 18.0, header_right_x - 6.0, 44.0, scale), DT_CENTER);
        }

        if state.filter_bar_visible {
            paint_sidebar_gdi(surface, fonts, lay, state, scale);
        }

        for (slot, sg) in lay.slots.iter().enumerate() {
            let idx = sg.idx;
            let Some(item) = state.items.get(idx) else { break };
            if let Some((grp, cnt, hy0)) = sg.header {
                let hdr = format!("{} · {cnt}", grp.label(state.lang == Lang::Zh));
                draw_text_gdi(surface, &fonts.badge, pal.text_muted, &hdr, dip_rect(lay.list_x0 + 18.0, hy0 + 2.0, lay.list_x1 - 20.0, hy0 + 19.0, scale), DT_LEFT);
            }
            let y0 = sg.y0;
            let kind = row_style::classify_item(item);
            let is_sel = idx == state.selected;
            let icon_top = y0 + (lay.row_h - 32.0) * 0.5;
            let badge_top = y0 + (lay.row_h - 21.0) * 0.5;
            let key_top = y0 + (lay.row_h - 20.0) * 0.5;

            let icon_px = (32.0 * scale).round() as u32;
            let drew_rgba_icon = match &item.icon {
                IconSpec::ImageFile(path) => image_icons.get_cached(path, icon_px).is_some(),
                IconSpec::ShellPath(path) => icons.get_cached(path, icon_px).is_some(),
                _ => false,
            };
            if !drew_rgba_icon {
                let label = fallback_badge_label(item);
                match row_style::icon_text_mode(kind) {
                    IconTextMode::None => {}
                    IconTextMode::FileBand(fg) => draw_text_gdi(surface, &fonts.badge, fg, label, dip_rect(lay.list_x0 + 21.0, icon_top + 15.5, lay.list_x0 + 53.0, icon_top + 28.0, scale), DT_CENTER),
                    IconTextMode::CenterFull(fg) => draw_text_gdi(surface, &fonts.badge, fg, label, dip_rect(lay.list_x0 + 21.0, icon_top, lay.list_x0 + 53.0, icon_top + 32.0, scale), DT_CENTER),
                }
            }

            let mut text_right = lay.list_x1 - 20.0;
            let compact_row = lay.has_preview && lay.list_w_dip < 520.0;
            if let Some((_, done)) = state.launching_row.filter(|(li, _)| *li == idx) {
                let lbl = if done {
                    state.lang.pick("✓ 已启动", "✓ Opened")
                } else {
                    state.lang.pick("启动中…", "Opening…")
                };
                let pw = 74.0;
                draw_text_gdi(surface, &fonts.badge, Rgb(0xFF, 0xFF, 0xFF), lbl, dip_rect(text_right - pw, badge_top - 1.0, text_right, badge_top + 22.0, scale), DT_CENTER);
                text_right -= pw + 8.0;
            } else if is_sel {
                let (key, kw) = crate::renderer::footer_hints::selected_action(state.lang, item, compact_row);
                draw_text_gdi(surface, &fonts.badge, pal.chip_active_text, key, dip_rect(text_right - kw, key_top, text_right, key_top + 20.0, scale), DT_CENTER);
                text_right -= kw + 6.0;
            } else if !compact_row && slot < 8 {
                let sc = format!("Alt+{}", slot + 1);
                draw_text_gdi(surface, &fonts.footer, pal.text_muted, &sc, dip_rect(text_right - 42.0, key_top, text_right, key_top + 20.0, scale), DT_CENTER);
                text_right -= 48.0;
            }
            if (!compact_row || is_sel) && let Some(badge) = &item.badge {
                let (_, _, p_fg) = row_style::badge_pill_colors(kind, &pal);
                let bw = (badge.chars().count() as f32 * 6.8 + 18.0).clamp(44.0, 120.0);
                let bx0 = text_right - bw;
                draw_text_gdi(surface, &fonts.badge, p_fg, badge, dip_rect(bx0, badge_top, text_right, badge_top + 21.0, scale), DT_CENTER);
                text_right = bx0 - 10.0;
            }
            let hl_spans = highlight_title_ranges(state.query, &item.title);
            draw_text_highlighted_gdi(
                surface,
                &fonts.title,
                pal.text_primary,
                pal.accent,
                &item.title,
                &hl_spans,
                dip_rect(lay.list_x0 + 62.0, y0 + 3.0, text_right, y0 + lay.row_h * 0.55, scale),
            );
            let sub_txt: std::borrow::Cow<'_, str> = if is_sel && matches!(kind, VisualKind::Plugin { disabled: false, .. }) && !item.subtitle.contains("Ctrl+Enter") {
                std::borrow::Cow::Owned(format!("{}  ·  {}", item.subtitle, state.lang.pick("Ctrl+Enter 快捷设置", "Ctrl+Enter Settings")))
            } else {
                std::borrow::Cow::Borrowed(&item.subtitle)
            };
            draw_text_gdi(surface, &fonts.subtitle, pal.text_secondary, &sub_txt, dip_rect(lay.list_x0 + 62.0, y0 + lay.row_h * 0.55, text_right, y0 + lay.row_h - 3.0, scale), DT_LEFT);
        }

        if lay.has_preview
            && let Some(prev) = state.preview {
                let (px0, px1) = (lay.list_x1 + 14.0, lay.w_dip - 14.0);
                draw_text_gdi(surface, &fonts.title, pal.text_primary, &prev.title, dip_rect(px0, lay.header_h + 10.0, px1, lay.header_h + 32.0, scale), DT_LEFT);
                draw_text_gdi(surface, &fonts.footer, pal.text_secondary, &prev.meta_line, dip_rect(px0, lay.header_h + 32.0, px1, lay.header_h + 50.0, scale), DT_LEFT);
                let mut badge_shift = 0.0f32;
                if !prev.badges.is_empty() {
                    let mut bx = px0;
                    let by = lay.header_h + 52.0;
                    for b in prev.badges.iter().take(5) {
                        let bw = (b.chars().count() as f32 * 6.5 + 14.0).clamp(36.0, 110.0);
                        if bx + bw > px1 { break; }
                        draw_text_gdi(surface, &fonts.badge, pal.accent, b, dip_rect(bx, by, bx + bw, by + 18.0, scale), DT_CENTER);
                        bx += bw + 6.0;
                    }
                    badge_shift = 24.0;
                }
                let body_font = if prev.is_monospace { &fonts.preview_mono } else { &fonts.preview_body };
                let body_top = if let Some((iw, ih, _)) = &prev.image_rgba {
                    let avail_w = (px1 - px0).max(40.0);
                    let avail_h = (lay.fy0 - (lay.header_h + 60.0) - 52.0).clamp(60.0, 210.0);
                    let dh = (*ih as f32 * (avail_w / (*iw as f32)).min(avail_h / (*ih as f32)).min(1.0)).max(16.0);
                    lay.header_h + 66.0 + dh
                } else {
                    lay.header_h + 58.0 + badge_shift
                };
                draw_multiline_gdi(surface, body_font, pal.text_primary, &prev.body, dip_rect(px0, body_top, px1, lay.fy0 - 10.0, scale));
            }

        if state.action_menu_open
            && let Some(sel) = state.items.get(state.selected) {
                let n = sel.actions.len().min(6);
                let (mx1, my1) = (lay.list_x1 - 14.0, lay.fy0 - 10.0);
                let (mx0, my0) = (mx1 - 240.0, (my1 - (n as f32 * 30.0 + 16.0)).max(lay.list_top + 4.0));
                for (ai, act) in sel.actions.iter().take(n).enumerate() {
                    let ay0 = my0 + 8.0 + (ai as f32) * 30.0;
                    let is_act_sel = ai == state.selected_action;
                    let (fnt, col) = if is_act_sel {
                        (&fonts.chip_active, pal.chip_active_text)
                    } else {
                        (&fonts.chip, pal.text_primary)
                    };
                    draw_text_gdi(surface, fnt, col, &act.label, dip_rect(mx0 + 14.0, ay0, mx1 - 14.0, ay0 + 28.0, scale), DT_LEFT);
                }
            }

        let left_text = super::footer_hints::resolve_footer_left_text(state);

        let left_right = if let Some(ver) = state.update_badge {
            let uw = (ver.chars().count() as f32 * 7.2 + 18.0).clamp(64.0, 120.0);
            let ux0 = lay.w_dip - 190.0 - uw;
            if ux0 > 220.0 {
                draw_text_gdi(surface, &fonts.badge, pal.chip_active_text, ver, dip_rect(ux0, lay.fy0 + 5.0, lay.w_dip - 190.0, lay.fy0 + 25.0, scale), DT_CENTER);
                ux0 - 10.0
            } else {
                lay.w_dip - 186.0
            }
        } else {
            lay.w_dip - 186.0
        };
        let footer_col = if let Some(t) = state.toast {
            if t.starts_with('✗') {
                if pal.is_dark { Rgb(0xF8, 0x71, 0x71) } else { Rgb(0xDC, 0x26, 0x26) }
            } else if t.starts_with('✓') {
                if pal.is_dark { Rgb(0x34, 0xD3, 0x99) } else { Rgb(0x05, 0x96, 0x69) }
            } else if t.starts_with('⏳') || state.launching_row.is_some() {
                pal.accent
            } else {
                pal.text_secondary
            }
        } else {
            pal.text_secondary
        };
        draw_text_gdi(surface, &fonts.footer, footer_col, &left_text, dip_rect(28.0, lay.fy0, left_right, lay.h_dip, scale), DT_LEFT);

        let stats = current_process_stats();
        let mem_text = match state.lang {
            Lang::Zh => format!("{} 项 · 内存 {:.1} MB", state.items.len(), stats.working_set_mb()),
            Lang::En => format!("{} hits · RAM {:.1} MB", state.items.len(), stats.working_set_mb()),
        };
        draw_text_gdi(surface, &fonts.footer, pal.text_muted, &mem_text, dip_rect(lay.w_dip - 186.0, lay.fy0, lay.w_dip - 18.0, lay.h_dip, scale), DT_RIGHT);

        let _ = BitBlt(screen_hdc, 0, 0, width, height, Some(surface.mem_dc), 0, 0, SRCCOPY);
    }
}

fn fallback_badge_label(item: &ResultItem) -> &str {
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
