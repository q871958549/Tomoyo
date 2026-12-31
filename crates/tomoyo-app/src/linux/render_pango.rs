//! Hybrid SDF + PangoCairo Linux renderer reusing `paint_sdf_pass` and GTK icon theme cache.

use super::pango_text::{
    char_spans_to_byte_pairs, extract_icon_hint, fallback_badge_label, rgb_u32, strip_icon_tag,
};
pub(super) use super::pango_text::{draw_pango, PangoFont};
use crate::renderer::{
    compute_frame_layout, paint_sdf_pass,
    row_style::{self, IconTextMode, VisualKind},
    Canvas, FrameLayout, RenderState, Rgb,
};
use lru::LruCache;
use std::borrow::Cow;
use std::ffi::{c_char, c_int, c_void, CString};
use std::num::NonZeroUsize;
use std::path::PathBuf;
use tomoyo_core::{current_process_stats, highlight_title_ranges, Lang};
use tomoyo_protocol::IconSpec;

unsafe extern "C" {
    fn tomoyo_cairo_target_scale(cr: *mut c_void) -> f64;
    fn tomoyo_opaque_cairo_begin(bgra: *mut u8, w: c_int, h: c_int) -> *mut c_void;
    fn tomoyo_opaque_cairo_end(cr: *mut c_void);
    fn tomoyo_cairo_begin_rounded(cr: *mut c_void, w: f64, h: f64, r: f64);
    fn tomoyo_cairo_end_rounded(cr: *mut c_void, w: f64, h: f64, r: f64, border_rgb: u32);
    fn tomoyo_cairo_blit_rgb24_scaled(cr: *mut c_void, bgra: *const u8, pw: c_int, ph: c_int, lw: f64, lh: f64);
    fn tomoyo_cairo_blit_bgra(cr: *mut c_void, bgra: *const u8, w: c_int, h: c_int, x: f64, y: f64, dw: f64, dh: f64);
    fn tomoyo_linux_resolve_icon_path(icon_name: *const c_char, sz: c_int, out: *mut c_char, out_len: usize) -> c_int;
    fn tomoyo_linux_load_icon_bgra(icon_name_or_path: *const c_char, sz: c_int, out: *mut u8, out_len: usize) -> c_int;
    fn tomoyo_offscreen_cairo_create(w: c_int, h: c_int, bgra: *mut u8) -> *mut c_void;
    fn tomoyo_offscreen_cairo_destroy(cr: *mut c_void);
}

pub struct LinuxRenderer {
    pixels: Vec<u8>,
    icon_cache: LruCache<String, Option<Vec<u8>>>,
    font_family: &'static str,
    placeholder: Option<&'static str>,
}

impl LinuxRenderer {
    pub fn new(font_family: &'static str) -> Self {
        Self {
            pixels: Vec::new(),
            icon_cache: LruCache::new(NonZeroUsize::new(256).unwrap()),
            font_family,
            placeholder: None,
        }
    }

    pub fn set_placeholder(&mut self, ph: Option<&'static str>) {
        self.placeholder = ph;
    }

    pub fn hibernate_release(&mut self) {
        self.pixels.clear();
        self.pixels.shrink_to_fit();
        self.icon_cache.clear();
    }

    pub fn is_hibernated(&self) -> bool {
        self.pixels.is_empty() && self.icon_cache.is_empty()
    }

    pub fn paint_offscreen_for_test(&mut self, w_px: i32, h_px: i32, state: &RenderState<'_>) {
        if w_px <= 0 || h_px <= 0 {
            return;
        }
        let mut surface_out = vec![0u8; (w_px * h_px * 4) as usize];
        let cr = unsafe { tomoyo_offscreen_cairo_create(w_px, h_px, surface_out.as_mut_ptr()) };
        if !cr.is_null() {
            self.paint_cairo(cr, w_px, h_px, state);
            unsafe { tomoyo_offscreen_cairo_destroy(cr); }
        }
    }

    pub fn paint_cairo(&mut self, cr: *mut c_void, width: i32, height: i32, state: &RenderState<'_>) {
        if cr.is_null() || width <= 0 || height <= 0 {
            return;
        }
        let dev_scale = unsafe { tomoyo_cairo_target_scale(cr) };
        let eff_scale = if dev_scale.is_finite() && dev_scale > 1.05 {
            dev_scale.clamp(1.0, 4.0) as f32
        } else if state.dpi_scale.is_finite() && state.dpi_scale > 1.0 {
            state.dpi_scale.clamp(1.0, 4.0)
        } else {
            1.0
        };
        let pw = (width as f64 * eff_scale as f64).round().clamp(1.0, 16384.0) as i32;
        let ph = (height as f64 * eff_scale as f64).round().clamp(1.0, 16384.0) as i32;
        let needed = (pw as usize).saturating_mul(ph as usize).saturating_mul(4);
        if self.pixels.len() != needed {
            self.pixels.resize(needed, 0);
        }
        let lay = compute_frame_layout(pw, ph, eff_scale, state);
        paint_sdf_pass(&mut self.pixels, pw, ph, eff_scale, &lay, state);

        // Draw category fallback rect for rows without loaded theme icons before blitting SDF
        self.draw_fallback_icon_tiles(&lay, pw, ph, eff_scale, state);
        let radius = 12.0;
        if dev_scale <= 1.25 && eff_scale <= 1.05 {
            let img_cr = unsafe { tomoyo_opaque_cairo_begin(self.pixels.as_mut_ptr(), pw, ph) };
            if !img_cr.is_null() {
                self.paint_pango_pass(img_cr, eff_scale, eff_scale, &lay, state);
                unsafe {
                    tomoyo_opaque_cairo_end(img_cr);
                    tomoyo_cairo_begin_rounded(cr, width as f64, height as f64, radius);
                    tomoyo_cairo_blit_rgb24_scaled(cr, self.pixels.as_ptr(), pw, ph, width as f64, height as f64);
                    tomoyo_cairo_end_rounded(cr, width as f64, height as f64, radius, rgb_u32(state.theme.border));
                }
                return;
            }
        }
        unsafe {
            tomoyo_cairo_begin_rounded(cr, width as f64, height as f64, radius);
            tomoyo_cairo_blit_rgb24_scaled(cr, self.pixels.as_ptr(), pw, ph, width as f64, height as f64);
        }
        self.paint_pango_pass(cr, 1.0, eff_scale, &lay, state);
        unsafe {
            tomoyo_cairo_end_rounded(cr, width as f64, height as f64, radius, rgb_u32(state.theme.border));
        }
    }

    fn draw_fallback_icon_tiles(
        &mut self,
        lay: &FrameLayout,
        width: i32,
        height: i32,
        scale: f32,
        state: &RenderState<'_>,
    ) {
        let icon_sz = (30.0 * scale).round() as i32;
        for sg in &lay.slots {
            let Some(item) = state.items.get(sg.idx) else { break };
            let y0 = sg.y0;
            let icon_top = y0 + (lay.row_h - 30.0) * 0.5;
            let has_theme_icon = extract_icon_hint(item)
                .and_then(|hint| self.load_cached_icon(hint, icon_sz))
                .is_some();
            if !has_theme_icon && matches!(item.icon, IconSpec::ShellPath(_) | IconSpec::ImageFile(_)) {
                let kind = row_style::classify_item(item);
                let mut c = Canvas {
                    buf: &mut self.pixels,
                    w: width,
                    h: height,
                    scale,
                };
                row_style::draw_semantic_icon_tile(&mut c, lay.list_x0 + 22.0, icon_top, 30.0, item, kind, &state.theme);
            }
        }
    }

    fn load_cached_icon(&mut self, hint: &str, sz: i32) -> Option<&[u8]> {
        let key = format!("{sz}:{hint}");
        if !self.icon_cache.contains(&key) {
            let mut resolved = hint.starts_with('/').then(|| PathBuf::from(hint));
            if resolved.is_none()
                && let Ok(cs) = CString::new(hint)
            {
                let mut pbuf = [0u8; 512];
                let ok = unsafe {
                    tomoyo_linux_resolve_icon_path(cs.as_ptr(), sz, pbuf.as_mut_ptr().cast(), pbuf.len()) != 0
                };
                if ok {
                    let end = pbuf.iter().position(|&b| b == 0).unwrap_or(pbuf.len());
                    resolved = Some(PathBuf::from(String::from_utf8_lossy(&pbuf[..end]).into_owned()));
                }
            }
            let bgra = resolved
                .as_deref()
                .and_then(|p| tomoyo_core::wic_thumb::decode_png_file_bgra_square(p, sz as u32))
                .or_else(|| {
                    let mut buf = vec![0u8; (sz * sz * 4) as usize];
                    let target = resolved.as_deref().and_then(|p| p.to_str()).unwrap_or(hint);
                    let ok = CString::new(target)
                        .ok()
                        .is_some_and(|cs| unsafe {
                            tomoyo_linux_load_icon_bgra(cs.as_ptr(), sz, buf.as_mut_ptr(), buf.len()) != 0
                        });
                    ok.then_some(buf)
                });
            self.icon_cache.put(key.clone(), bgra);
        }
        self.icon_cache.get(&key).and_then(|v| v.as_deref())
    }

    fn paint_pango_pass(&mut self, cr: *mut c_void, scale: f32, icon_scale: f32, lay: &FrameLayout, state: &RenderState<'_>) {
        let pal = state.theme;
        let eff_family: Cow<'_, str> = if state.typography.font_family.is_empty() {
            Cow::Borrowed(self.font_family)
        } else {
            Cow::Owned(format!("{}, sans-serif", state.typography.font_family))
        };
        let fam = eff_family.as_ref();
        let sub_dip = state.typography.subtitle_size_dip() as f64;
        let chip_dip = sub_dip.clamp(11.5, 13.5);
        let sc = scale as f64;
        let f_reg = PangoFont { family: fam, weight: 400, size_px: 13.0 * sc, tnum: false };
        let f_title = PangoFont { family: fam, weight: state.typography.title_weight.clamp(300, 700) as i32, size_px: state.typography.title_size as f64 * sc, tnum: false };
        let f_sub = PangoFont { family: fam, weight: state.typography.subtitle_weight.clamp(300, 600) as i32, size_px: sub_dip * sc, tnum: false };
        let f_sub_num = PangoFont { tnum: true, ..f_sub };
        let f_chip = PangoFont { family: fam, weight: state.typography.subtitle_weight.clamp(300, 500) as i32, size_px: chip_dip * sc, tnum: false };
        let f_chip_active = PangoFont { family: fam, weight: 600, size_px: chip_dip * sc, tnum: false };
        let f_badge = PangoFont { family: fam, weight: 500, size_px: 10.5 * sc, tnum: true };
        let f_mono = PangoFont { family: "monospace", weight: 400, size_px: 11.5 * sc, tnum: true };

        let mut header_right_x = lay.w_dip - 16.0;
        if let Some(mode) = state.mode_badge {
            let pill_w = (mode.chars().count() as f32 * 9.5 + 22.0).clamp(58.0, 130.0);
            let px0 = header_right_x - pill_w;
            draw_pango(cr, f_badge, pal.chip_active_text, 1, true, mode, px0, 19.0, pill_w, 24.0, scale, &[], pal.accent);
            header_right_x = px0 - 8.0;
        }
        if let Some(cap) = state.attached_capsule {
            let cap_w = (cap.chars().count() as f32 * 8.5 + 24.0).clamp(96.0, 210.0);
            let cx0 = header_right_x - cap_w;
            draw_pango(cr, f_chip, pal.text_primary, 1, true, cap, cx0 + 6.0, 18.0, cap_w - 12.0, 26.0, scale, &[], pal.accent);
            header_right_x = cx0 - 8.0;
        }
        if state.query.is_empty() && let Some(ph) = self.placeholder {
            let ph_col = crate::renderer::filter_sidebar::blend_rgb(pal.text_muted, pal.bg, 0.28);
            let f_ph = PangoFont { family: fam, weight: 400, size_px: (state.typography.title_size as f64).clamp(15.0, 18.0) * sc, tnum: false };
            draw_pango(cr, f_ph, ph_col, 0, true, ph, 65.0, 14.0, (header_right_x - 68.0).max(40.0), 34.0, scale, &[], pal.accent);
        }

        if state.filter_bar_visible {
            super::render_sidebar::paint_sidebar_pango(cr, scale, lay, state, f_chip, f_chip_active, f_sub_num);
        }

        let icon_sz = (30.0 * icon_scale).round() as i32;
        let icon_dst = if (scale - icon_scale).abs() < 0.001 { icon_sz as f64 } else { (30.0 * scale) as f64 };
        let compact_row = lay.has_preview && lay.list_w_dip < 520.0;
        for (slot, sg) in lay.slots.iter().enumerate() {
            let idx = sg.idx;
            let Some(item) = state.items.get(idx) else { break };
            if let Some((grp, cnt, hy0)) = sg.header {
                let hdr = format!("{} · {cnt}", grp.label(state.lang == Lang::Zh));
                draw_pango(cr, f_badge, pal.text_muted, 0, true, &hdr, lay.list_x0 + 18.0, hy0 + 2.0, (lay.list_w_dip - 38.0).max(40.0), 17.0, scale, &[], pal.accent);
            }
            let y0 = sg.y0;
            let kind = row_style::classify_item(item);
            let icon_top = y0 + (lay.row_h - 30.0) * 0.5;
            let badge_top = y0 + (lay.row_h - 21.0) * 0.5;
            let key_top = y0 + (lay.row_h - 20.0) * 0.5;
            let is_sel = idx == state.selected;

            let mut drew_icon = false;
            if let Some(hint) = extract_icon_hint(item)
                && let Some(bgra) = self.load_cached_icon(hint, icon_sz)
            {
                unsafe {
                    tomoyo_cairo_blit_bgra(
                        cr, bgra.as_ptr(), icon_sz, icon_sz,
                        ((lay.list_x0 + 22.0) * scale).round() as f64, (icon_top * scale).round() as f64, icon_dst, icon_dst,
                    );
                }
                drew_icon = true;
            }
            if !drew_icon {
                let lbl = fallback_badge_label(item);
                match row_style::icon_text_mode(kind) {
                    IconTextMode::None => {}
                    IconTextMode::FileBand(fg) => draw_pango(cr, f_badge, fg, 1, true, lbl, lay.list_x0 + 22.0, icon_top + 14.5, 30.0, 12.0, scale, &[], pal.accent),
                    IconTextMode::CenterFull(fg) => draw_pango(cr, f_badge, fg, 1, true, lbl, lay.list_x0 + 22.0, icon_top, 30.0, 30.0, scale, &[], pal.accent),
                }
            }

            let mut text_right = lay.list_x1 - 20.0;
            if let Some((_, done)) = state.launching_row.filter(|(li, _)| *li == idx) {
                let lbl = if done { state.lang.pick("✓ 已启动", "✓ Opened") } else { state.lang.pick("启动中…", "Opening…") };
                draw_pango(cr, f_badge, Rgb(0xFF, 0xFF, 0xFF), 1, true, lbl, text_right - 74.0, badge_top - 1.0, 74.0, 23.0, scale, &[], pal.accent);
                text_right -= 82.0;
            } else if is_sel {
                let (key, kw) = crate::renderer::footer_hints::selected_action(state.lang, item, compact_row);
                draw_pango(cr, f_badge, pal.chip_active_text, 1, true, key, text_right - kw, key_top, kw, 20.0, scale, &[], pal.accent);
                text_right -= kw + 6.0;
            } else if !compact_row && slot < 8 {
                let sc_lbl = format!("Alt+{}", slot + 1);
                draw_pango(cr, f_sub_num, pal.text_muted, 1, true, &sc_lbl, text_right - 42.0, key_top, 42.0, 20.0, scale, &[], pal.accent);
                text_right -= 48.0;
            }
            if (!compact_row || is_sel) && let Some(badge) = &item.badge {
                let (_, _, p_fg) = row_style::badge_pill_colors(kind, &pal);
                let bw = (badge.chars().count() as f32 * 6.8 + 18.0).clamp(44.0, 120.0);
                draw_pango(cr, f_badge, p_fg, 1, true, badge, text_right - bw, badge_top, bw, 21.0, scale, &[], pal.accent);
                text_right -= bw + 10.0;
            }
            let text_left = lay.list_x0 + 62.0;
            let hl_chars = highlight_title_ranges(state.query, &item.title);
            let hl_bytes = char_spans_to_byte_pairs(&item.title, &hl_chars);
            draw_pango(cr, f_title, pal.text_primary, 0, true, &item.title, text_left, y0 + 5.0, (text_right - text_left).max(20.0), lay.row_h * 0.48, scale, &hl_bytes, pal.accent);
            let clean_sub = strip_icon_tag(&item.subtitle);
            let sub_txt: Cow<'_, str> = if is_sel && matches!(kind, VisualKind::Plugin { disabled: false, .. }) && !clean_sub.contains("Ctrl+Enter") {
                Cow::Owned(format!("{clean_sub}  ·  {}", state.lang.pick("Ctrl+Enter 快捷设置", "Ctrl+Enter Settings")))
            } else {
                Cow::Borrowed(clean_sub)
            };
            draw_pango(cr, f_sub, pal.text_secondary, 0, true, &sub_txt, text_left, y0 + lay.row_h * 0.50, (text_right - text_left).max(20.0), lay.row_h * 0.44, scale, &[], pal.accent);
        }

        if lay.has_preview && let Some(prev) = state.preview {
            let (px0, px1) = (lay.list_x1 + 14.0, lay.w_dip - 14.0);
            draw_pango(cr, f_title, pal.text_primary, 0, true, &prev.title, px0, lay.header_h + 10.0, px1 - px0, 22.0, scale, &[], pal.accent);
            draw_pango(cr, f_sub, pal.text_secondary, 0, true, &prev.meta_line, px0, lay.header_h + 32.0, px1 - px0, 18.0, scale, &[], pal.accent);
            let mut bx = px0;
            for b in prev.badges.iter().take(5) {
                let bw = (b.chars().count() as f32 * 6.5 + 14.0).clamp(36.0, 110.0);
                if bx + bw > px1 { break; }
                draw_pango(cr, f_badge, pal.accent, 1, true, b, bx, lay.header_h + 52.0, bw, 18.0, scale, &[], pal.accent);
                bx += bw + 6.0;
            }
            let bshift = if prev.badges.is_empty() { 0.0 } else { 24.0 };
            let body_top = if let Some((iw, ih, _)) = &prev.image_rgba {
                let (aw, ah) = ((px1 - px0).max(40.0), (lay.fy0 - (lay.header_h + 60.0) - 52.0).clamp(60.0, 210.0));
                lay.header_h + 66.0 + (*ih as f32 * (aw / *iw as f32).min(ah / *ih as f32).min(1.0)).max(16.0)
            } else { lay.header_h + 58.0 + bshift };
            draw_pango(cr, if prev.is_monospace { f_mono } else { f_reg }, pal.text_primary, 0, false, &prev.body, px0, body_top, (px1 - px0).max(20.0), (lay.fy0 - 10.0 - body_top).max(20.0), scale, &[], pal.accent);
        }

        if state.action_menu_open && let Some(sel) = state.items.get(state.selected) {
            let n = sel.actions.len().min(6);
            let (mx1, my1) = (lay.list_x1 - 14.0, lay.fy0 - 10.0);
            let (mx0, my0) = (mx1 - 240.0, (my1 - (n as f32 * 30.0 + 16.0)).max(lay.list_top + 4.0));
            for (ai, act) in sel.actions.iter().take(n).enumerate() {
                let col = if ai == state.selected_action { pal.chip_active_text } else { pal.text_primary };
                draw_pango(cr, f_chip, col, 0, true, &act.label, mx0 + 14.0, my0 + 8.0 + (ai as f32) * 30.0, 212.0, 28.0, scale, &[], pal.accent);
            }
        }

        self.paint_footer(cr, scale, lay, state, f_sub, f_sub_num, f_badge);
    }

    #[allow(clippy::too_many_arguments)]
    fn paint_footer(&self, cr: *mut c_void, scale: f32, lay: &FrameLayout, state: &RenderState<'_>, f_sub: PangoFont<'_>, f_sub_num: PangoFont<'_>, f_badge: PangoFont<'_>) {
        let pal = state.theme;
        let left_text = crate::renderer::footer_hints::resolve_footer_left_text(state);
        let left_right = if let Some(ver) = state.update_badge {
            let uw = (ver.chars().count() as f32 * 7.2 + 18.0).clamp(64.0, 120.0);
            let ux0 = lay.w_dip - 190.0 - uw;
            if ux0 > 220.0 {
                draw_pango(cr, f_badge, pal.chip_active_text, 1, true, ver, ux0, lay.fy0 + 5.0, uw, 20.0, scale, &[], pal.accent);
                ux0 - 10.0
            } else { lay.w_dip - 186.0 }
        } else { lay.w_dip - 186.0 };
        draw_pango(cr, f_sub, pal.text_secondary, 0, true, &left_text, 28.0, lay.fy0, (left_right - 28.0).max(40.0), lay.h_dip - lay.fy0, scale, &[], pal.accent);

        let stats = current_process_stats();
        let mem = match state.lang {
            Lang::Zh => format!("{} 项 · 内存 {:.1} MB", state.items.len(), stats.private_mb()),
            Lang::En => format!("{} hits · RAM {:.1} MB", state.items.len(), stats.private_mb()),
        };
        draw_pango(cr, f_sub_num, pal.text_muted, 2, true, &mem, lay.w_dip - 186.0, lay.fy0, 168.0, lay.h_dip - lay.fy0, scale, &[], pal.accent);
    }
}
