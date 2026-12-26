//! Cross-platform layout, box-filter thumbnailing, theme palettes, and non-overlapping
//! placement helpers shared by Windows and Linux scrolling long-screenshot UIs.

use crate::annotate::AnnotColor;
use crate::screen::ScreenRect;
use crate::stitch::ScrollAxis;

pub(crate) struct ThemePalette {
    pub bg: AnnotColor,
    pub border: AnnotColor,
    pub text: (u8, u8, u8),
    pub muted: (u8, u8, u8),
    pub accent: AnnotColor,
}

pub(crate) fn theme_palette(is_light: bool) -> ThemePalette {
    if is_light {
        ThemePalette {
            bg: AnnotColor(250, 251, 253),
            border: AnnotColor(216, 222, 233),
            text: (24, 32, 48),
            muted: (100, 116, 139),
            accent: AnnotColor(37, 99, 235),
        }
    } else {
        ThemePalette {
            bg: AnnotColor(25, 28, 36),
            border: AnnotColor(50, 56, 70),
            text: (241, 245, 249),
            muted: (148, 163, 184),
            accent: AnnotColor(96, 165, 250),
        }
    }
}

pub(crate) fn pill_colors(is_light: bool) -> AnnotColor {
    if is_light { AnnotColor(241, 245, 249) } else { AnnotColor(40, 46, 62) }
}

pub(crate) fn surface_colors(dst: &mut [u8], stride: i32, w: i32, h: i32, bg: AnnotColor, border: AnnotColor) {
    for y in 0..h {
        let row = (y as usize) * (stride as usize) * 4;
        for x in 0..w {
            let o = row + (x as usize) * 4;
            let c = if x == 0 || y == 0 || x + 1 == w || y + 1 == h { border } else { bg };
            dst[o] = c.2;
            dst[o + 1] = c.1;
            dst[o + 2] = c.0;
            dst[o + 3] = 255;
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct PreviewLayout {
    pub view_w: i32,
    pub view_h: i32,
    pub draw_w: i32,
    pub draw_h: i32,
    pub src_x0: f32,
    pub src_y0: f32,
    pub src_w: f32,
    pub src_h: f32,
    pub thumb_ratio: f32,
    pub scroll_pos: f32,
}

pub(crate) fn compute_preview_layout(
    canvas_w: u32,
    canvas_h: u32,
    axis: ScrollAxis,
    max_view_w: i32,
    max_view_h: i32,
    scroll_ratio: Option<f32>,
) -> PreviewLayout {
    let cw = canvas_w.max(1) as f32;
    let ch = canvas_h.max(1) as f32;
    let pos = scroll_ratio.unwrap_or(1.0).clamp(0.0, 1.0);
    match axis {
        ScrollAxis::Vertical => {
            let scale = max_view_w as f32 / cw;
            let scaled_h = (ch * scale).round() as i32;
            if scaled_h <= max_view_h {
                let vh = scaled_h.max(28);
                PreviewLayout { view_w: max_view_w, view_h: vh, draw_w: max_view_w, draw_h: scaled_h.clamp(1, vh), src_x0: 0.0, src_y0: 0.0, src_w: cw, src_h: ch, thumb_ratio: 1.0, scroll_pos: 1.0 }
            } else {
                let vis_h = (max_view_h as f32 / scale).min(ch);
                let sy0 = (ch - vis_h).max(0.0) * pos;
                PreviewLayout { view_w: max_view_w, view_h: max_view_h, draw_w: max_view_w, draw_h: max_view_h, src_x0: 0.0, src_y0: sy0, src_w: cw, src_h: vis_h, thumb_ratio: (vis_h / ch).clamp(0.10, 1.0), scroll_pos: pos }
            }
        }
        ScrollAxis::Horizontal => {
            let scale = max_view_h as f32 / ch;
            let scaled_w = (cw * scale).round() as i32;
            if scaled_w <= max_view_w {
                let vw = scaled_w.max(48);
                PreviewLayout { view_w: vw, view_h: max_view_h, draw_w: vw, draw_h: max_view_h, src_x0: 0.0, src_y0: 0.0, src_w: cw, src_h: ch, thumb_ratio: 1.0, scroll_pos: 1.0 }
            } else {
                let vis_w = (max_view_w as f32 / scale).min(cw);
                let sx0 = (cw - vis_w).max(0.0) * pos;
                PreviewLayout { view_w: max_view_w, view_h: max_view_h, draw_w: max_view_w, draw_h: max_view_h, src_x0: sx0, src_y0: 0.0, src_w: vis_w, src_h: ch, thumb_ratio: (vis_w / cw).clamp(0.10, 1.0), scroll_pos: pos }
            }
        }
    }
}

pub(crate) fn draw_box_filtered(dst: &mut [u8], dst_stride: i32, vx: i32, vy: i32, src: &[u8], cw: u32, lo: &PreviewLayout) {
    let cs = cw as usize;
    let max_y = (src.len() / (cs.max(1) * 4)).saturating_sub(1) as f32;
    let max_x = cw.saturating_sub(1) as f32;
    let spp_x = (lo.src_w / lo.draw_w.max(1) as f32).ceil().clamp(1.0, 4.0) as u32;
    let spp_y = (lo.src_h / lo.draw_h.max(1) as f32).ceil().clamp(1.0, 4.0) as u32;
    let spp = spp_x * spp_y;
    for dy in 0..lo.draw_h {
        let y0 = lo.src_y0 + (dy as f32) * lo.src_h / (lo.draw_h as f32);
        let y1 = lo.src_y0 + ((dy + 1) as f32) * lo.src_h / (lo.draw_h as f32);
        let drow = ((vy + dy) as usize) * (dst_stride as usize);
        for dx in 0..lo.draw_w {
            let x0 = lo.src_x0 + (dx as f32) * lo.src_w / (lo.draw_w as f32);
            let x1 = lo.src_x0 + ((dx + 1) as f32) * lo.src_w / (lo.draw_w as f32);
            let (mut b, mut g, mut r) = (0u32, 0u32, 0u32);
            for sy_i in 0..spp_y {
                let sy = (y0 + (sy_i as f32 + 0.5) * (y1 - y0) / spp_y as f32).clamp(0.0, max_y) as usize;
                for sx_i in 0..spp_x {
                    let sx = (x0 + (sx_i as f32 + 0.5) * (x1 - x0) / spp_x as f32).clamp(0.0, max_x) as usize;
                    let o = (sy * cs + sx) * 4;
                    if o + 2 < src.len() {
                        b += src[o] as u32;
                        g += src[o + 1] as u32;
                        r += src[o + 2] as u32;
                    }
                }
            }
            let doff = (drow + (vx + dx) as usize) * 4;
            if doff + 3 < dst.len() {
                dst[doff] = (b / spp) as u8;
                dst[doff + 1] = (g / spp) as u8;
                dst[doff + 2] = (r / spp) as u8;
                dst[doff + 3] = 255;
            }
        }
    }
}

pub(crate) fn pick_scroll_target(
    region: ScreenRect,
    attempt: u8,
    avoid_a: ScreenRect,
    avoid_b: Option<ScreenRect>,
) -> (i32, i32) {
    const ANCHORS: [(i32, i32, i32, i32); 5] = [
        (1, 2, 11, 20), (1, 2, 7, 10), (3, 5, 11, 20), (2, 5, 11, 20), (1, 2, 2, 5),
    ];
    let start = (attempt as usize) % ANCHORS.len();
    for step in 0..ANCHORS.len() {
        let (nx, dx, ny, dy) = ANCHORS[(start + step) % ANCHORS.len()];
        let x = (region.x + region.w * nx / dx).clamp(region.x + 8, (region.right() - 8).max(region.x + 8));
        let y = (region.y + region.h * ny / dy).clamp(region.y + 8, (region.bottom() - 8).max(region.y + 8));
        if !avoid_a.contains(x, y) && !avoid_b.is_some_and(|b| b.contains(x, y)) {
            return (x, y);
        }
    }
    (region.x + region.w / 2, region.y + region.h * 11 / 20)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct PlacedRect {
    pub rect: ScreenRect,
    pub overlaps_region: bool,
}

pub(crate) fn rects_overlap(a: ScreenRect, b: ScreenRect) -> bool {
    a.x < b.right() && a.right() > b.x && a.y < b.bottom() && a.bottom() > b.y
}

fn inside_screen(r: ScreenRect, screen: ScreenRect, margin: i32) -> bool {
    r.x >= screen.x + margin
        && r.y >= screen.y + margin
        && r.right() <= screen.right() - margin
        && r.bottom() <= screen.bottom() - margin
}

pub(crate) fn place_hud_outside(region: ScreenRect, screen: ScreenRect, w: i32, h: i32) -> PlacedRect {
    let cx = (region.x + (region.w - w) / 2).clamp(screen.x + 8, (screen.right() - w - 8).max(screen.x + 8));
    let cy_bot = (region.bottom() - h).clamp(screen.y + 8, (screen.bottom() - h - 8).max(screen.y + 8));
    let cands = [
        ScreenRect { x: cx, y: region.bottom() + 10, w, h },
        ScreenRect { x: cx, y: region.y - 10 - h, w, h },
        ScreenRect { x: region.right() + 10, y: cy_bot, w, h },
        ScreenRect { x: region.x - 10 - w, y: cy_bot, w, h },
    ];
    for c in cands {
        if inside_screen(c, screen, 6) && !rects_overlap(c, region) {
            return PlacedRect { rect: c, overlaps_region: false };
        }
    }
    let fb = ScreenRect { x: cx, y: (screen.bottom() - h - 14).max(screen.y + 8), w, h };
    PlacedRect { rect: fb, overlaps_region: rects_overlap(fb, region) }
}

pub(crate) fn place_preview_outside(
    region: ScreenRect,
    hud: ScreenRect,
    screen: ScreenRect,
    axis: ScrollAxis,
    w: i32,
    h: i32,
) -> PlacedRect {
    let try_side_y = |x: i32| -> Option<ScreenRect> {
        let ys = [
            region.y.clamp(screen.y + 8, (screen.bottom() - h - 8).max(screen.y + 8)),
            hud.y - h - 8,
            hud.bottom() + 8,
            screen.y + 8,
        ];
        for y in ys {
            let r = ScreenRect { x, y, w, h };
            if inside_screen(r, screen, 4) && !rects_overlap(r, region) && !rects_overlap(r, hud) {
                return Some(r);
            }
        }
        None
    };
    let cx = (region.x + (region.w - w) / 2).clamp(screen.x + 8, (screen.right() - w - 8).max(screen.x + 8));
    let above = ScreenRect { x: cx, y: region.y - 10 - h, w, h };
    let below = ScreenRect { x: cx, y: region.bottom() + 10, w, h };
    let order = if axis == ScrollAxis::Vertical { [0, 1, 2, 3] } else { [2, 3, 0, 1] };
    for slot in order {
        let hit = match slot {
            0 => try_side_y(region.right() + 12),
            1 => try_side_y(region.x - 12 - w),
            2 if inside_screen(above, screen, 4) && !rects_overlap(above, region) && !rects_overlap(above, hud) => Some(above),
            3 if inside_screen(below, screen, 4) && !rects_overlap(below, region) && !rects_overlap(below, hud) => Some(below),
            _ => None,
        };
        if let Some(rect) = hit {
            return PlacedRect { rect, overlaps_region: false };
        }
    }
    let fb = ScreenRect {
        x: (screen.right() - w - 12).max(screen.x + 8),
        y: region.y.clamp(screen.y + 8, (screen.bottom() - h - 8).max(screen.y + 8)),
        w,
        h,
    };
    PlacedRect { rect: fb, overlaps_region: rects_overlap(fb, region) }
}

#[cfg(any(windows, test))]
pub(crate) fn should_exclude_recording_hud(mode: u8, hud_rect: ScreenRect, capture_rect: ScreenRect) -> bool {
    mode <= 1 && rects_overlap(hud_rect, capture_rect)
}

pub(crate) const SCROLL_HINT_MANUAL: &str = "滚轮或 Space 自动 · Enter 完成 · Esc 取消";
pub(crate) const SCROLL_HINT_AUTO: &str = "自动滚动中 · Space 暂停 · Enter 完成";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(windows, allow(dead_code))]
pub(crate) enum ScrollHudAction {
    Axis, Auto, Preview, Undo, Save, Pin, OcrText, Translate, Copy, Cancel,
}

pub(crate) fn scroll_axis_label(axis: ScrollAxis) -> &'static str {
    if axis == ScrollAxis::Vertical { "纵向" } else { "横向" }
}

pub(crate) fn scroll_auto_label(auto_scroll: bool, offline: bool) -> &'static str {
    if offline { "重连" } else if auto_scroll { "暂停自动" } else { "自动滚动" }
}

pub(crate) fn format_scroll_metrics(axis: ScrollAxis, frames: usize, w: u32, h: u32) -> String {
    format!("{} · {}帧 · {}×{}", scroll_axis_label(axis), frames, w, h)
}

pub(crate) fn scroll_action_hint(action: ScrollHudAction, axis: ScrollAxis, auto_scroll: bool, offline: bool) -> &'static str {
    match action {
        ScrollHudAction::Axis => if axis == ScrollAxis::Vertical { "切换为横向长截图" } else { "切换为纵向长截图" },
        ScrollHudAction::Auto => if offline { "重新连接屏幕采集源" } else if auto_scroll { "暂停自动滚动 (Space)" } else { "自动滚动拼接 (Space)" },
        ScrollHudAction::Preview => "显示 / 隐藏实时拼接预览",
        ScrollHudAction::Undo => "撤销上一帧拼接 (Ctrl+Z)",
        ScrollHudAction::Save => "保存长图 PNG (Ctrl+S)",
        ScrollHudAction::Pin => "贴图到桌面浮窗",
        ScrollHudAction::OcrText => "识字提取长图文字",
        ScrollHudAction::Translate => "长图全文翻译",
        ScrollHudAction::Copy => "完成并复制长图 (Enter)",
        ScrollHudAction::Cancel => "取消长截图 (Esc)",
    }
}

pub(crate) fn resolve_scroll_status_text<'a>(hovered_hint: Option<&'a str>, transient_note: Option<&'a str>, auto_scroll: bool) -> &'a str {
    hovered_hint
        .or_else(|| transient_note.filter(|s| !s.is_empty()))
        .unwrap_or(if auto_scroll { SCROLL_HINT_AUTO } else { SCROLL_HINT_MANUAL })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shared_scroll_hud_copy_and_keyboard_hints_match_across_platforms() {
        assert_eq!(format_scroll_metrics(ScrollAxis::Vertical, 3, 800, 1840), "纵向 · 3帧 · 800×1840");
        assert_eq!(format_scroll_metrics(ScrollAxis::Horizontal, 2, 1600, 500), "横向 · 2帧 · 1600×500");
        assert_eq!(scroll_auto_label(false, false), "自动滚动");
        assert_eq!(scroll_auto_label(true, false), "暂停自动");
        assert_eq!(scroll_auto_label(false, true), "重连");

        let manual = resolve_scroll_status_text(None, None, false);
        assert!(manual.contains("Space") && manual.contains("Enter") && manual.contains("Esc"));
        let auto = resolve_scroll_status_text(None, None, true);
        assert!(auto.contains("Space") && auto.contains("Enter"));

        assert_eq!(resolve_scroll_status_text(None, Some("已滚到底部 · 可复制"), false), "已滚到底部 · 可复制");
        let copy_tip = scroll_action_hint(ScrollHudAction::Copy, ScrollAxis::Vertical, false, false);
        assert!(copy_tip.contains("Enter"));
        assert_eq!(resolve_scroll_status_text(Some(copy_tip), Some("已滚到底部 · 可复制"), false), copy_tip);
        assert!(scroll_action_hint(ScrollHudAction::Cancel, ScrollAxis::Vertical, false, false).contains("Esc"));
        assert!(scroll_action_hint(ScrollHudAction::Auto, ScrollAxis::Vertical, false, false).contains("Space"));
    }

    #[test]
    fn preview_layout_supports_vertical_strip_horizontal_filmstrip_and_scroll_review() {
        let initial = compute_preview_layout(1000, 450, ScrollAxis::Vertical, 200, 500, None);
        assert_eq!((initial.view_w, initial.draw_h), (200, initial.view_h));
        assert!(initial.view_h < 120 && initial.thumb_ratio == 1.0);

        let tall_bottom = compute_preview_layout(1000, 4000, ScrollAxis::Vertical, 200, 500, None);
        let tall_top = compute_preview_layout(1000, 4000, ScrollAxis::Vertical, 200, 500, Some(0.0));
        assert_eq!(tall_top.src_y0, 0.0);
        assert!(tall_bottom.src_y0 > 1000.0 && tall_bottom.thumb_ratio < 0.8);

        let wide = compute_preview_layout(3600, 400, ScrollAxis::Horizontal, 434, 110, Some(0.5));
        assert_eq!((wide.view_w, wide.view_h), (434, 110));
        assert!(wide.src_x0 > 0.0 && wide.thumb_ratio < 0.7);
    }

    #[test]
    fn non_overlapping_placement_escapes_full_height_and_flags_fullscreen() {
        let scr = ScreenRect { x: 0, y: 0, w: 1920, h: 1080 };
        let full_h = ScreenRect { x: 600, y: 4, w: 680, h: 1072 };
        let hud = place_hud_outside(full_h, scr, 512, 44);
        assert!(!hud.overlaps_region && hud.rect.x >= full_h.right() + 10);

        let pv = place_preview_outside(full_h, hud.rect, scr, ScrollAxis::Vertical, 220, 420);
        assert!(!pv.overlaps_region && !rects_overlap(pv.rect, hud.rect));

        let fullscreen = ScreenRect { x: 0, y: 0, w: 1920, h: 1080 };
        let fs_hud = place_hud_outside(fullscreen, scr, 512, 44);
        assert!(fs_hud.overlaps_region);
        let fs_pv = place_preview_outside(fullscreen, fs_hud.rect, scr, ScrollAxis::Vertical, 220, 420);
        assert!(fs_pv.overlaps_region);
    }

    #[test]
    fn remote_visible_placement_disjoint_for_windowed_and_excluded_for_fullscreen() {
        let scr = ScreenRect { x: 0, y: 0, w: 1920, h: 1080 };
        let wecom = ScreenRect { x: 414, y: 151, w: 1502, h: 618 };
        let hud = place_hud_outside(wecom, scr, 486, 74);
        assert!(!hud.overlaps_region && !rects_overlap(hud.rect, wecom));

        let pv_v = place_preview_outside(wecom, hud.rect, scr, ScrollAxis::Vertical, 220, 420);
        assert!(!pv_v.overlaps_region && !rects_overlap(pv_v.rect, wecom) && !rects_overlap(pv_v.rect, hud.rect));

        let pv_h = place_preview_outside(wecom, hud.rect, scr, ScrollAxis::Horizontal, 444, 128);
        assert!(!pv_h.overlaps_region && !rects_overlap(pv_h.rect, wecom) && !rects_overlap(pv_h.rect, hud.rect));

        let rec_hud = place_hud_outside(wecom, scr, 326, 44);
        assert!(!should_exclude_recording_hud(0, rec_hud.rect, wecom));

        let fs_rec_hud = place_hud_outside(scr, scr, 326, 44);
        assert!(should_exclude_recording_hud(0, fs_rec_hud.rect, scr));
        assert!(should_exclude_recording_hud(1, fs_rec_hud.rect, scr));
        assert!(!should_exclude_recording_hud(2, fs_rec_hud.rect, scr));
        assert!(!should_exclude_recording_hud(3, fs_rec_hud.rect, scr));
        assert!(!should_exclude_recording_hud(4, fs_rec_hud.rect, scr));
    }
}
