//! Pure-Rust Light/Dark Cairo buffer renderers for the Linux scroll HUD and docked preview strip.

use crate::annotate::AnnotColor;
use crate::screen::ScreenRect;
use crate::scroll_preview_core::{
    compute_preview_layout, draw_box_filtered, pill_colors, resolve_scroll_status_text,
    scroll_action_hint, scroll_auto_label, scroll_axis_label, surface_colors, theme_palette,
    ScrollHudAction,
};
use crate::stitch::{ScrollAxis, StitchCanvas};
use std::ffi::{c_char, c_int, c_void, CString};

unsafe extern "C" {
    fn tomoyo_cap_cairo_blit_bgra(cr: *mut c_void, bgra: *const u8, w: c_int, h: c_int, dw: c_int, dh: c_int);
    fn tomoyo_cap_pango_draw(
        cr: *mut c_void, font: *const c_char, rgb: u32, align: c_int, wrap: c_int,
        text: *const c_char, x: f64, y: f64, w: f64, h: f64,
    );
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum ScrollCmd { Axis, Auto, Preview, Undo, Pin, Text, Translate, Save, Copy, Cancel }

impl ScrollCmd {
    pub fn to_shared(self) -> ScrollHudAction {
        match self {
            Self::Axis => ScrollHudAction::Axis,
            Self::Auto => ScrollHudAction::Auto,
            Self::Preview => ScrollHudAction::Preview,
            Self::Undo => ScrollHudAction::Undo,
            Self::Pin => ScrollHudAction::Pin,
            Self::Text => ScrollHudAction::OcrText,
            Self::Translate => ScrollHudAction::Translate,
            Self::Save => ScrollHudAction::Save,
            Self::Copy => ScrollHudAction::Copy,
            Self::Cancel => ScrollHudAction::Cancel,
        }
    }
}

pub(crate) const HUD_W: i32 = 560;
pub(crate) const HUD_H: i32 = 68;

pub(crate) struct HudBtn {
    pub cmd: ScrollCmd, pub rect: ScreenRect, pub label: &'static str,
    pub accent: bool, pub active: bool, pub enabled: bool, pub danger: bool,
}

pub(crate) fn build_hud_buttons(
    axis: ScrollAxis,
    auto_scroll: bool,
    preview_open: bool,
    can_undo: bool,
    offline: bool,
    width: i32,
) -> [HudBtn; 10] {
    let ax = scroll_axis_label(axis);
    let au = scroll_auto_label(auto_scroll, offline);
    let pv = if preview_open { "收起" } else { "预览" };
    let y = 32;
    let mut buttons = [
        HudBtn { cmd: ScrollCmd::Axis, rect: ScreenRect { x: 10, y, w: 46, h: 28 }, label: ax, accent: false, active: !offline, enabled: !offline, danger: false },
        HudBtn { cmd: ScrollCmd::Auto, rect: ScreenRect { x: 61, y, w: 68, h: 28 }, label: au, accent: false, active: auto_scroll && !offline, enabled: true, danger: false },
        HudBtn { cmd: ScrollCmd::Preview, rect: ScreenRect { x: 134, y, w: 44, h: 28 }, label: pv, accent: false, active: preview_open, enabled: true, danger: false },
        HudBtn { cmd: ScrollCmd::Undo, rect: ScreenRect { x: 183, y, w: 44, h: 28 }, label: "撤销", accent: false, active: false, enabled: can_undo, danger: false },
        HudBtn { cmd: ScrollCmd::Save, rect: ScreenRect { x: 232, y, w: 44, h: 28 }, label: "保存", accent: false, active: false, enabled: true, danger: false },
        HudBtn { cmd: ScrollCmd::Pin, rect: ScreenRect { x: 281, y, w: 44, h: 28 }, label: "贴图", accent: false, active: false, enabled: true, danger: false },
        HudBtn { cmd: ScrollCmd::Text, rect: ScreenRect { x: 330, y, w: 44, h: 28 }, label: "取字", accent: false, active: false, enabled: true, danger: false },
        HudBtn { cmd: ScrollCmd::Translate, rect: ScreenRect { x: 379, y, w: 44, h: 28 }, label: "翻译", accent: false, active: false, enabled: true, danger: false },
        HudBtn { cmd: ScrollCmd::Copy, rect: ScreenRect { x: 430, y, w: 84, h: 28 }, label: "复制长图", accent: true, active: false, enabled: true, danger: false },
        HudBtn { cmd: ScrollCmd::Cancel, rect: ScreenRect { x: 519, y, w: 31, h: 28 }, label: "✕", accent: false, active: false, enabled: true, danger: true },
    ];
    if width < HUD_W {
        crate::scroll_preview_core::guidance::wrap_buttons(buttons.iter_mut().map(|b| &mut b.rect), 5);
    }
    buttons
}

#[inline]
fn rr_sdf(px: f32, py: f32, cx: f32, cy: f32, hx: f32, hy: f32, rad: f32) -> f32 {
    let qx = (px - cx).abs() - (hx - rad).max(0.0);
    let qy = (py - cy).abs() - (hy - rad).max(0.0);
    (qx.max(0.0).powi(2) + qy.max(0.0).powi(2)).sqrt() + qx.max(qy).min(0.0) - rad
}

#[inline]
fn blend_premul(dst: &mut [u8], w: i32, h: i32, x: i32, y: i32, c: AnnotColor, alpha: f32) {
    if x < 0 || y < 0 || x >= w || y >= h || alpha <= 0.004 { return; }
    let off = ((y as usize) * (w as usize) + (x as usize)) * 4;
    if off + 3 >= dst.len() { return; }
    let a = alpha.clamp(0.0, 1.0);
    let inv = 1.0 - a;
    dst[off] = (c.2 as f32 * a + dst[off] as f32 * inv).round().clamp(0.0, 255.0) as u8;
    dst[off + 1] = (c.1 as f32 * a + dst[off + 1] as f32 * inv).round().clamp(0.0, 255.0) as u8;
    dst[off + 2] = (c.0 as f32 * a + dst[off + 2] as f32 * inv).round().clamp(0.0, 255.0) as u8;
    dst[off + 3] = (255.0 * a + dst[off + 3] as f32 * inv).round().clamp(0.0, 255.0) as u8;
}

fn paint_rr_premul(dst: &mut [u8], w: i32, h: i32, r: ScreenRect, radius: f32, fill: Option<(AnnotColor, f32)>, stroke: Option<(AnnotColor, f32)>) {
    if r.w <= 0 || r.h <= 0 { return; }
    let (cx, cy) = (r.x as f32 + r.w as f32 * 0.5, r.y as f32 + r.h as f32 * 0.5);
    let (hx, hy) = (r.w as f32 * 0.5, r.h as f32 * 0.5);
    let rad = radius.min(hx).min(hy);
    let (sx, sy) = ((hx - 0.5).max(0.5), (hy - 0.5).max(0.5));
    let srad = (radius - 0.5).max(0.0).min(sx).min(sy);
    for y in (r.y - 1).max(0)..(r.bottom() + 1).min(h) {
        let py = y as f32 + 0.5;
        for x in (r.x - 1).max(0)..(r.right() + 1).min(w) {
            let px = x as f32 + 0.5;
            if let Some((fc, fa)) = fill {
                let d = rr_sdf(px, py, cx, cy, hx, hy, rad);
                if d < 0.75 { blend_premul(dst, w, h, x, y, fc, (0.5 - d).clamp(0.0, 1.0) * fa); }
            }
            if let Some((sc, sa)) = stroke {
                let d = rr_sdf(px, py, cx, cy, sx, sy, srad).abs();
                if d < 1.3 { blend_premul(dst, w, h, x, y, sc, (1.0 - d).clamp(0.0, 1.0) * sa); }
            }
        }
    }
}

fn paint_circle_premul(dst: &mut [u8], w: i32, h: i32, center: (f32, f32), radius: f32, c: AnnotColor, alpha: f32) {
    let ((cx, cy), pad) = (center, radius.ceil() as i32 + 2);
    for y in (cy.floor() as i32 - pad).max(0)..(cy.ceil() as i32 + pad).min(h) {
        let dy = (y as f32 + 0.5) - cy;
        for x in (cx.floor() as i32 - pad).max(0)..(cx.ceil() as i32 + pad).min(w) {
            let dx = (x as f32 + 0.5) - cx;
            let d = (dx * dx + dy * dy).sqrt() - radius;
            if d < 0.75 { blend_premul(dst, w, h, x, y, c, (0.5 - d).clamp(0.0, 1.0) * alpha); }
        }
    }
}

fn rgb_u32(c: (u8, u8, u8)) -> u32 { ((c.0 as u32) << 16) | ((c.1 as u32) << 8) | (c.2 as u32) }

#[allow(clippy::too_many_arguments)]
pub(crate) fn paint_linux_hud(
    cr: *mut c_void, w: i32, h: i32, buf: &mut Vec<u8>,
    is_light: bool, axis: ScrollAxis, auto_scroll: bool, offline: bool,
    metrics: &str, note: Option<&str>, dot_kind: u8, btns: &[HudBtn; 10], hovered: Option<usize>,
) {
    let need = (w.max(1) as usize) * (h.max(1) as usize) * 4;
    if buf.len() != need { buf.resize(need, 0); }
    buf.fill(0);
    let pal = theme_palette(is_light);
    let pill = ScreenRect { x: 1, y: 1, w: w - 2, h: h - 2 };
    let (bg_c, bg_a, bd_c, bd_a) = if is_light { (pal.bg, 0.96, pal.border, 0.95) } else { (AnnotColor(0x16, 0x18, 0x20), 0.94, AnnotColor(0x38, 0x3D, 0x4F), 0.92) };
    paint_rr_premul(buf, w, h, pill, 11.0, Some((bg_c, bg_a)), Some((bd_c, bd_a)));
    let dot = match dot_kind { 1 => AnnotColor(0x3B, 0x82, 0xF6), 2 => AnnotColor(0xF5, 0x9E, 0x0B), _ => AnnotColor(0x10, 0xB9, 0x81) };
    paint_circle_premul(buf, w, h, (16.0, 17.0), 4.2, dot, 1.0);
    for (i, b) in btns.iter().enumerate() {
        let hov = b.enabled && hovered == Some(i);
        let (fill, stroke) = if b.accent {
            (Some((if hov { AnnotColor(29, 78, 216) } else { AnnotColor(37, 99, 235) }, 1.0)), None)
        } else if b.danger {
            (Some((AnnotColor(239, 68, 68), if hov { 0.34 } else { 0.16 })), None)
        } else if !b.enabled {
            let dc = if is_light { AnnotColor(226, 232, 240) } else { AnnotColor(255, 255, 255) };
            (Some((dc, if is_light { 0.45 } else { 0.04 })), None)
        } else if b.active {
            (Some((pal.accent, if is_light { 0.16 } else { 0.22 })), Some((pal.accent, 0.85)))
        } else {
            let bc = if is_light { AnnotColor(226, 232, 240) } else { AnnotColor(255, 255, 255) };
            (Some((bc, if hov { if is_light { 0.9 } else { 0.18 } } else if is_light { 0.55 } else { 0.08 })), Some((pal.border, 0.85)))
        };
        paint_rr_premul(buf, w, h, b.rect, 6.0, fill, stroke);
    }
    unsafe { tomoyo_cap_cairo_blit_bgra(cr, buf.as_ptr(), w, h, w, h); }
    let fnt = c"sans-serif 11.5px";
    let sm_fnt = c"sans-serif 11px";
    if let Ok(cs) = CString::new(metrics) {
        unsafe { tomoyo_cap_pango_draw(cr, fnt.as_ptr(), rgb_u32(pal.text), 0, 0, cs.as_ptr(), 26.0, 6.0, 194.0, 22.0); }
    }
    let hov_hint = hovered
        .and_then(|i| btns.get(i))
        .map(|b| scroll_action_hint(b.cmd.to_shared(), axis, auto_scroll, offline));
    let status_txt = resolve_scroll_status_text(hov_hint, note, auto_scroll);
    let hint_rgb = if hov_hint.is_none() && dot_kind == 2 && note.is_some() {
        0xF59E0B
    } else if hov_hint.is_some() || auto_scroll {
        rgb_u32((pal.accent.0, pal.accent.1, pal.accent.2))
    } else {
        rgb_u32(pal.muted)
    };
    if let Ok(cs) = CString::new(status_txt) {
        let (x, y, align) = if w < HUD_W { (12, 27, 0) } else { (222, 6, 2) };
        unsafe { tomoyo_cap_pango_draw(cr, sm_fnt.as_ptr(), hint_rgb, align, 0, cs.as_ptr(), x as f64, y as f64, (w - x - 12).max(40) as f64, 22.0); }
    }
    for b in btns {
        let rgb = if !b.enabled { rgb_u32(pal.muted) } else if b.accent { 0xFFFFFF } else if b.danger { if is_light { 0xDC2626 } else { 0xFCA5A5 } } else if b.active { rgb_u32((pal.accent.0, pal.accent.1, pal.accent.2)) } else { rgb_u32(pal.text) };
        if let Ok(cs) = CString::new(b.label) {
            unsafe { tomoyo_cap_pango_draw(cr, fnt.as_ptr(), rgb, 1, 0, cs.as_ptr(), b.rect.x as f64, b.rect.y as f64, b.rect.w as f64, b.rect.h as f64); }
        }
    }
}

pub(crate) const PV_PAD: i32 = 5;
pub(crate) const PV_TRACK: i32 = 4;

pub(crate) fn preview_target_dims(canvas: &StitchCanvas, scr_w: i32, scr_h: i32, collapsed: bool) -> (i32, i32) {
    if collapsed { return (92, 30); }
    if canvas.axis == ScrollAxis::Vertical {
        let max_vh = (scr_h - 64).clamp(200, 520);
        let lo = compute_preview_layout(canvas.width, canvas.height, canvas.axis, 210 - PV_PAD * 2 - PV_TRACK - 4, max_vh, None);
        (210, (lo.view_h + PV_PAD * 2).clamp(48, max_vh + PV_PAD * 2))
    } else {
        let max_vw = (scr_w - 40).min(444) - PV_PAD * 2;
        let lo = compute_preview_layout(canvas.width, canvas.height, canvas.axis, max_vw, 128 - PV_PAD * 2 - PV_TRACK - 4, None);
        ((lo.view_w + PV_PAD * 2).clamp(160, 444), 128)
    }
}

/// Only this bounded thumbnail crosses the thread boundary, never the full canvas.
pub(crate) struct Preview {
    pub w: i32, pub h: i32, pub toggle: ScreenRect,
    pixels: Vec<u8>, badge: Option<ScreenRect>, info: String, light: bool,
}

pub(crate) fn render_preview(canvas: &StitchCanvas, screen: ScreenRect, collapsed: bool, scroll_ratio: Option<f32>) -> Preview {
    let (w, h) = preview_target_dims(canvas, screen.w, screen.h, collapsed);
    let mut pixels = vec![0; (w * h * 4) as usize];
    let buf = &mut pixels;
    let light = canvas.is_light_content();
    let (pal, pill) = (theme_palette(light), pill_colors(light));
    surface_colors(buf, w, w, h, pal.bg, pal.border);
    if collapsed {
        return Preview { w, h, pixels, toggle: ScreenRect { x: 0, y: 0, w, h }, light, badge: None, info: "展开预览".into() };
    }
    let (mv_w, mv_h) = if canvas.axis == ScrollAxis::Vertical { ((w - PV_PAD * 2 - PV_TRACK - 4).max(32), (h - PV_PAD * 2).max(24)) } else { ((w - PV_PAD * 2).max(32), (h - PV_PAD * 2 - PV_TRACK - 4).max(24)) };
    let lo = compute_preview_layout(canvas.width, canvas.height, canvas.axis, mv_w, mv_h, scroll_ratio);
    draw_box_filtered(buf, w, PV_PAD, PV_PAD, &canvas.bgra, canvas.width, &lo);
    if canvas.axis == ScrollAxis::Vertical {
        let tx = PV_PAD + lo.view_w + 3;
        paint_rr_premul(buf, w, h, ScreenRect { x: tx, y: PV_PAD, w: PV_TRACK, h: lo.view_h }, 2.0, Some((pill, 0.9)), None);
        let th = ((lo.view_h as f32) * lo.thumb_ratio).round().max(16.0).min(lo.view_h as f32) as i32;
        let ty = PV_PAD + ((lo.view_h - th) as f32 * lo.scroll_pos).round() as i32;
        paint_rr_premul(buf, w, h, ScreenRect { x: tx, y: ty, w: PV_TRACK, h: th }, 2.0, Some((pal.accent, 1.0)), None);
    } else {
        let ty = PV_PAD + lo.view_h + 3;
        paint_rr_premul(buf, w, h, ScreenRect { x: PV_PAD, y: ty, w: lo.view_w, h: PV_TRACK }, 2.0, Some((pill, 0.9)), None);
        let tw = ((lo.view_w as f32) * lo.thumb_ratio).round().max(20.0).min(lo.view_w as f32) as i32;
        let tx = PV_PAD + ((lo.view_w - tw) as f32 * lo.scroll_pos).round() as i32;
        paint_rr_premul(buf, w, h, ScreenRect { x: tx, y: ty, w: tw, h: PV_TRACK }, 2.0, Some((pal.accent, 1.0)), None);
    }
    let info = crate::scroll_preview_core::guidance::preview_caption(buf, w, PV_PAD, canvas, &lo);
    let badge_w = (w - PV_PAD * 2 - 28).clamp(84, 152);
    let by = if canvas.alignment_lost && canvas.axis == ScrollAxis::Vertical { PV_PAD + 2 }
        else { h - PV_PAD - 22 - if canvas.axis == ScrollAxis::Horizontal { PV_TRACK + 3 } else { 0 } };
    let badge = ScreenRect { x: PV_PAD + 4, y: by, w: badge_w, h: 20 };
    let tog = ScreenRect { x: w - PV_PAD - 22, y: PV_PAD + 2, w: 20, h: 20 };
    paint_rr_premul(buf, w, h, badge, 5.0, Some((pill, 0.90)), None);
    paint_rr_premul(buf, w, h, tog, 5.0, Some((pill, 0.90)), None);
    Preview { w, h, pixels, toggle: tog, light, badge: Some(badge), info }
}

pub(crate) fn paint_linux_preview(cr: *mut c_void, w: i32, h: i32, p: &Preview) {
    unsafe { tomoyo_cap_cairo_blit_bgra(cr, p.pixels.as_ptr(), p.w, p.h, w, h); }
    let pal = theme_palette(p.light);
    let fnt = c"sans-serif 11px";
    let tog = p.toggle;
    let Some(badge) = p.badge else {
        unsafe { tomoyo_cap_pango_draw(cr, fnt.as_ptr(), rgb_u32(pal.text), 1, 0, c"展开预览".as_ptr(), 4.0, 2.0, (w - 8) as f64, (h - 4) as f64); }
        return;
    };
    if let Ok(cs) = CString::new(p.info.as_str()) { unsafe { tomoyo_cap_pango_draw(cr, fnt.as_ptr(), rgb_u32(pal.text), 0, 0, cs.as_ptr(), (badge.x + 6) as f64, badge.y as f64, (badge.w - 10) as f64, badge.h as f64); } }
    unsafe { tomoyo_cap_pango_draw(cr, fnt.as_ptr(), rgb_u32(pal.muted), 1, 0, c"−".as_ptr(), tog.x as f64, tog.y as f64, tog.w as f64, tog.h as f64); }
}
