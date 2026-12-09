//! Pure-Rust Light/Dark Cairo buffer renderers for the Linux scroll HUD and docked preview strip.

use crate::annotate::AnnotColor;
use crate::overlay_icons::{draw_capsule, fill_circle_aa, fill_rounded_rect_aa, stroke_rounded_rect_aa};
use crate::screen::ScreenRect;
use crate::scroll_preview_core::{
    compute_preview_layout, draw_box_filtered, pill_colors, surface_colors, theme_palette,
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
pub(crate) enum ScrollCmd { Axis, Auto, Preview, Undo, Pin, Save, Copy, Cancel }

pub(crate) const HUD_W: i32 = 588;
pub(crate) const HUD_H: i32 = 44;

pub(crate) struct HudBtn {
    pub cmd: ScrollCmd,
    pub rect: ScreenRect,
    pub label: &'static str,
    pub accent: bool,
    pub active: bool,
    pub enabled: bool,
    pub danger: bool,
}

pub(crate) fn build_hud_buttons(axis: ScrollAxis, auto_scroll: bool, preview_open: bool, can_undo: bool) -> [HudBtn; 8] {
    let ax = if axis == ScrollAxis::Vertical { "纵向" } else { "横向" };
    let au = if auto_scroll { "暂停" } else { "自动" };
    let pv = if preview_open { "收起" } else { "预览" };
    let y = 8;
    [
        HudBtn { cmd: ScrollCmd::Axis, rect: ScreenRect { x: HUD_W - 418, y, w: 46, h: 28 }, label: ax, accent: false, active: false, enabled: true, danger: false },
        HudBtn { cmd: ScrollCmd::Auto, rect: ScreenRect { x: HUD_W - 367, y, w: 48, h: 28 }, label: au, accent: false, active: auto_scroll, enabled: true, danger: false },
        HudBtn { cmd: ScrollCmd::Preview, rect: ScreenRect { x: HUD_W - 314, y, w: 46, h: 28 }, label: pv, accent: false, active: preview_open, enabled: true, danger: false },
        HudBtn { cmd: ScrollCmd::Undo, rect: ScreenRect { x: HUD_W - 263, y, w: 46, h: 28 }, label: "撤销", accent: false, active: false, enabled: can_undo, danger: false },
        HudBtn { cmd: ScrollCmd::Pin, rect: ScreenRect { x: HUD_W - 212, y, w: 46, h: 28 }, label: "贴图", accent: false, active: false, enabled: true, danger: false },
        HudBtn { cmd: ScrollCmd::Save, rect: ScreenRect { x: HUD_W - 161, y, w: 46, h: 28 }, label: "另存", accent: false, active: false, enabled: true, danger: false },
        HudBtn { cmd: ScrollCmd::Copy, rect: ScreenRect { x: HUD_W - 110, y, w: 72, h: 28 }, label: "✓ 复制", accent: true, active: false, enabled: true, danger: false },
        HudBtn { cmd: ScrollCmd::Cancel, rect: ScreenRect { x: HUD_W - 32, y, w: 24, h: 28 }, label: "✕", accent: false, active: false, enabled: true, danger: true },
    ]
}

fn rgb_u32(c: (u8, u8, u8)) -> u32 {
    ((c.0 as u32) << 16) | ((c.1 as u32) << 8) | (c.2 as u32)
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn paint_linux_hud(
    cr: *mut c_void, w: i32, h: i32, buf: &mut Vec<u8>,
    is_light: bool, metrics: &str, dot_kind: u8, btns: &[HudBtn; 8], hovered: Option<usize>,
) {
    let need = (w.max(1) as usize) * (h.max(1) as usize) * 4;
    if buf.len() != need { buf.resize(need, 0); }
    buf.fill(0);
    let pal = theme_palette(is_light);
    if is_light {
        fill_rounded_rect_aa(buf, w, h, ScreenRect { x: 1, y: 1, w: w - 2, h: h - 2 }, 11.0, pal.bg, 0.96);
        stroke_rounded_rect_aa(buf, w, h, ScreenRect { x: 1, y: 1, w: w - 2, h: h - 2 }, 11.0, 1.0, pal.border, 0.95);
    } else {
        draw_capsule(buf, w, h, ScreenRect { x: 1, y: 1, w: w - 2, h: h - 2 }, 11.0);
    }
    let dot = match dot_kind {
        1 => AnnotColor(0x3B, 0x82, 0xF6),
        2 => AnnotColor(0xF5, 0x9E, 0x0B),
        _ => AnnotColor(0x10, 0xB9, 0x81),
    };
    fill_circle_aa(buf, w, h, 16.0, h as f32 * 0.5, 4.5, dot, 1.0);
    for (i, b) in btns.iter().enumerate() {
        let hov = b.enabled && hovered == Some(i);
        if b.accent {
            fill_rounded_rect_aa(buf, w, h, b.rect, 6.0, if hov { AnnotColor(29, 78, 216) } else { AnnotColor(37, 99, 235) }, 1.0);
        } else if b.danger {
            fill_rounded_rect_aa(buf, w, h, b.rect, 6.0, AnnotColor(239, 68, 68), if hov { 0.34 } else { 0.16 });
        } else if !b.enabled {
            let dis_col = if is_light { AnnotColor(226, 232, 240) } else { AnnotColor(255, 255, 255) };
            fill_rounded_rect_aa(buf, w, h, b.rect, 6.0, dis_col, if is_light { 0.45 } else { 0.03 });
        } else if b.active {
            fill_rounded_rect_aa(buf, w, h, b.rect, 6.0, pal.accent, if is_light { 0.16 } else { 0.22 });
            stroke_rounded_rect_aa(buf, w, h, b.rect, 6.0, 1.0, pal.accent, 0.85);
        } else {
            let base = if is_light { AnnotColor(226, 232, 240) } else { AnnotColor(255, 255, 255) };
            fill_rounded_rect_aa(buf, w, h, b.rect, 6.0, base, if hov { if is_light { 0.9 } else { 0.18 } } else if is_light { 0.55 } else { 0.08 });
            stroke_rounded_rect_aa(buf, w, h, b.rect, 6.0, 1.0, pal.border, 0.85);
        }
    }
    unsafe { tomoyo_cap_cairo_blit_bgra(cr, buf.as_ptr(), w, h, w, h); }
    let fnt = CString::new("sans-serif 11.5px").unwrap();
    let txt_rgb = if dot_kind == 2 { 0xF59E0B } else { rgb_u32(pal.text) };
    if let Ok(cs) = CString::new(metrics) {
        unsafe { tomoyo_cap_pango_draw(cr, fnt.as_ptr(), txt_rgb, 0, 0, cs.as_ptr(), 27.0, 0.0, (HUD_W - 450).max(80) as f64, h as f64); }
    }
    for b in btns {
        let rgb = if !b.enabled { rgb_u32(pal.muted) }
            else if b.accent { 0xFFFFFF }
            else if b.danger { if is_light { 0xDC2626 } else { 0xFCA5A5 } }
            else if b.active { rgb_u32((pal.accent.0, pal.accent.1, pal.accent.2)) }
            else { rgb_u32(pal.text) };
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

#[allow(clippy::too_many_arguments)]
pub(crate) fn paint_linux_preview(
    cr: *mut c_void, w: i32, h: i32, buf: &mut Vec<u8>,
    canvas: &StitchCanvas, collapsed: bool, scroll_ratio: Option<f32>, toggle_rect: &mut ScreenRect,
) {
    let need = (w.max(1) as usize) * (h.max(1) as usize) * 4;
    if buf.len() != need { buf.resize(need, 0); }
    let is_light = canvas.is_light_content();
    let pal = theme_palette(is_light);
    let pill = pill_colors(is_light);
    surface_colors(buf, w, w, h, pal.bg, pal.border);
    let fnt = CString::new("sans-serif 11px").unwrap();

    if collapsed {
        *toggle_rect = ScreenRect { x: 0, y: 0, w, h };
        unsafe { tomoyo_cap_cairo_blit_bgra(cr, buf.as_ptr(), w, h, w, h); }
        if let Ok(cs) = CString::new("展开预览") {
            unsafe { tomoyo_cap_pango_draw(cr, fnt.as_ptr(), rgb_u32(pal.text), 1, 0, cs.as_ptr(), 4.0, 2.0, (w - 8) as f64, (h - 4) as f64); }
        }
        return;
    }

    let (mv_w, mv_h) = if canvas.axis == ScrollAxis::Vertical {
        ((w - PV_PAD * 2 - PV_TRACK - 4).max(32), (h - PV_PAD * 2).max(24))
    } else {
        ((w - PV_PAD * 2).max(32), (h - PV_PAD * 2 - PV_TRACK - 4).max(24))
    };
    let lo = compute_preview_layout(canvas.width, canvas.height, canvas.axis, mv_w, mv_h, scroll_ratio);
    draw_box_filtered(buf, w, PV_PAD, PV_PAD, &canvas.bgra, canvas.width, &lo);
    if canvas.axis == ScrollAxis::Vertical {
        let tx = PV_PAD + lo.view_w + 3;
        fill_rounded_rect_aa(buf, w, h, ScreenRect { x: tx, y: PV_PAD, w: PV_TRACK, h: lo.view_h }, 2.0, pill, 0.9);
        let th = ((lo.view_h as f32) * lo.thumb_ratio).round().clamp(16.0, lo.view_h as f32) as i32;
        let ty = PV_PAD + ((lo.view_h - th) as f32 * lo.scroll_pos).round() as i32;
        fill_rounded_rect_aa(buf, w, h, ScreenRect { x: tx, y: ty, w: PV_TRACK, h: th }, 2.0, pal.accent, 1.0);
    } else {
        let ty = PV_PAD + lo.view_h + 3;
        fill_rounded_rect_aa(buf, w, h, ScreenRect { x: PV_PAD, y: ty, w: lo.view_w, h: PV_TRACK }, 2.0, pill, 0.9);
        let tw = ((lo.view_w as f32) * lo.thumb_ratio).round().clamp(20.0, lo.view_w as f32) as i32;
        let tx = PV_PAD + ((lo.view_w - tw) as f32 * lo.scroll_pos).round() as i32;
        fill_rounded_rect_aa(buf, w, h, ScreenRect { x: tx, y: ty, w: tw, h: PV_TRACK }, 2.0, pal.accent, 1.0);
    }
    let badge_w = (w - PV_PAD * 2 - 28).clamp(84, 152);
    let by = h - PV_PAD - 22 - if canvas.axis == ScrollAxis::Horizontal { PV_TRACK + 3 } else { 0 };
    let badge = ScreenRect { x: PV_PAD + 4, y: by, w: badge_w, h: 20 };
    fill_rounded_rect_aa(buf, w, h, badge, 5.0, pill, 0.90);
    let tog = ScreenRect { x: w - PV_PAD - 22, y: PV_PAD + 2, w: 20, h: 20 };
    fill_rounded_rect_aa(buf, w, h, tog, 5.0, pill, 0.90);
    *toggle_rect = tog;
    unsafe { tomoyo_cap_cairo_blit_bgra(cr, buf.as_ptr(), w, h, w, h); }

    let info = if scroll_ratio.is_some() { format!("{}帧 · 回看中", canvas.frames) } else { format!("{}帧 · {}×{}", canvas.frames, canvas.width, canvas.height) };
    if let Ok(cs) = CString::new(info) {
        unsafe { tomoyo_cap_pango_draw(cr, fnt.as_ptr(), rgb_u32(pal.text), 0, 0, cs.as_ptr(), (badge.x + 6) as f64, badge.y as f64, (badge.w - 10) as f64, badge.h as f64); }
    }
    if let Ok(cs) = CString::new("−") {
        unsafe { tomoyo_cap_pango_draw(cr, fnt.as_ptr(), rgb_u32(pal.muted), 1, 0, cs.as_ptr(), tog.x as f64, tog.y as f64, tog.w as f64, tog.h as f64); }
    }
}
