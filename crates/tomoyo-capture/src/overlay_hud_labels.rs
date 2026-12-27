//! Pure-CPU DirectWrite HUD label compositor for `tomoyo-capture`'s interactive overlay.
//! Renders crisp ClearType pill labels, dimension/snap badges, tooltips, wheel HUD & loupe readouts
//! directly into the overlay BGRA buffer with zero GDI handles.

#![cfg(windows)]

use crate::overlay::{DragMode, OverlayState};
use crate::overlay_cursor::draw_active_tool_reticle;
use crate::overlay_draw::{
    build_toolbar_layout, compose_overlay_canvas, compose_overlay_hud, dim_badge_rect, loupe_rect,
    snap_badge_rect_avoiding, tooltip_rect_for, wheel_hud_rect, ToolbarCmd, ToolbarLayout,
    ToolbarStyleState,
};
use crate::overlay_input::active_tool_reticle;
use crate::overlay_text::render_text_annotations_bgra;
use crate::screen::{DesktopSnapshot, ScreenRect};
use crate::snap_detect::SnapCandidate;
use tomoyo_core::dwrite::{draw_text, DWriteAlign, DWriteFont};
use windows::Win32::Foundation::{HWND, RECT};
use windows::Win32::Graphics::Gdi::{BeginPaint, BitBlt, EndPaint, PAINTSTRUCT, SRCCOPY};

pub(crate) fn paint_overlay_window(st: &mut OverlayState, hwnd: HWND) {
    let mut ps = PAINTSTRUCT::default();
    let hdc = unsafe { BeginPaint(hwnd, &mut ps) };
    let style = ToolbarStyleState {
        active_tool: st.tool,
        active_color: st.color_idx,
        active_thickness: st.thickness,
        text_size: st.text_editor.as_ref().map_or(st.text_size, |e| e.size),
        text_bold: st.text_editor.as_ref().map_or(st.text_bold, |e| e.bold),
        shape_filled: st.shape_filled,
        mosaic_blur: st.mosaic_blur,
        allow_record: true,
        expanded: st.toolbar_expanded, favorite: st.favorite,
        record_open: st.record_open,
        rec_is_gif: st.rec_is_gif,
        rec_fps: st.rec_fps,
        rec_audio: st.rec_audio,
        rec_cursor: st.rec_cursor,
    };
    st.layout = st.sel.filter(|r| r.is_valid()).map_or_else(ToolbarLayout::default, |s| {
        build_toolbar_layout(s, st.snap.width, st.snap.height, &style, &st.tool_hotkeys)
    });
    if st.drag == DragMode::None {
        st.hovered_cmd = crate::toolbar_compact::hit_test_toolbar(&st.layout, st.cursor.0, st.cursor.1);
    }
    let show_loupe = st.sel.is_none() || matches!(st.drag, DragMode::Creating(_, _) | DragMode::Resizing(_, _));
    let byte_len = (st.snap.width as usize) * (st.snap.height as usize) * 4;
    let dst = unsafe { std::slice::from_raw_parts_mut(st.dib_bits, byte_len) };
    let shade = if st.sel.is_some() { &st.dimmed } else { &st.hover_dimmed };
    let selected_ann = (!matches!(st.drag, DragMode::MoveAnnot(..) | DragMode::EditControl(..)))
        .then_some(st.stack.selected)
        .flatten();
    compose_overlay_canvas(
        dst, &st.snap, shade, st.sel, st.snap_motion.visual_rect(), st.stack.items(),
        selected_ann, st.hovered_annot.or(st.hovered_arrow_preview), st.live_ann.as_ref(),
        st.cursor, show_loupe, false,
    );
    if st.sel.is_some() && st.drag == DragMode::None
        && let Some((idx, h_idx)) = st.hovered_ctrl
        && let Some(ann) = st.stack.items().get(idx)
    {
        crate::annotate_interact::draw_hot_handle_halo(dst, st.snap.width, st.snap.height, ann, h_idx);
    }
    if st.sel.is_some() {
        render_text_annotations_bgra(
            dst, st.snap.width, st.snap.height, 0, 0, st.stack.items(), st.font_face,
            Some(&mut st.text_cache),
        );
        if let Some(ed) = &st.text_editor {
            ed.paint_into_bgra(dst, st.snap.width, st.snap.height, st.font_face, &mut st.text_cache);
        }
        if let Some(r) = active_tool_reticle(st) {
            draw_active_tool_reticle(dst, st.snap.width, st.snap.height, st.cursor, r);
        }
    }
    compose_overlay_hud(
        dst, &st.snap, st.cursor, show_loupe, st.snap_motion.fast_moving,
        &st.layout, st.hovered_cmd, st.wheel_hud.as_deref(), false, false,
    );
    paint_overlay_dwrite_labels(
        dst, st.hud_font.as_ref(), &st.snap, st.sel, st.snap_motion.target(),
        st.snap_motion.visual_rect(), st.snap_ctx.cycle_count,
        st.cursor, show_loupe, &st.layout, st.hovered_cmd, st.hex_lower, st.rgb_mode, st.wheel_hud.as_deref(),
    );
    unsafe {
        let _ = BitBlt(hdc, 0, 0, st.snap.width, st.snap.height, Some(st.mem_dc), 0, 0, SRCCOPY);
        let _ = EndPaint(hwnd, &ps);
    }
}

#[allow(clippy::too_many_arguments)]
pub fn paint_overlay_dwrite_labels(
    dst: &mut [u8],
    font: Option<&DWriteFont>,
    snap: &DesktopSnapshot,
    sel: Option<ScreenRect>,
    hover_snap: Option<SnapCandidate>,
    hover_visual: Option<ScreenRect>,
    cycle_count: usize,
    cursor: (i32, i32),
    show_loupe: bool,
    layout: &ToolbarLayout,
    hovered_cmd: Option<ToolbarCmd>,
    hex_lower: bool,
    rgb_mode: bool,
    wheel_hud: Option<&str>,
) {
    let Some(font) = font else { return };
    let (w, h) = (snap.width, snap.height);

    for btn in &layout.hits {
        if btn.pill_text.is_empty() {
            continue;
        }
        let col = if btn.danger {
            (0xFF, 0xFF, 0xFF)
        } else if btn.active {
            (0x60, 0xA5, 0xFA)
        } else {
            (0xE2, 0xE8, 0xF0)
        };
        let rc = RECT { left: btn.rect.x, top: btn.rect.y, right: btn.rect.right(), bottom: btn.rect.bottom() };
        draw_text(dst, w, h, font, col, btn.pill_text, rc, DWriteAlign::Center);
    }

    if let Some(s) = sel.filter(|r| r.is_valid()) {
        let b = dim_badge_rect(s, w);
        let rc = RECT { left: b.x, top: b.y, right: b.right(), bottom: b.bottom() };
        let rec_open = layout.hits.iter().any(|hit| hit.cmd == ToolbarCmd::RecStart);
        let badge_txt = if rec_open { format!("录制 {} × {}", s.w, s.h) } else { format!("{} × {}", s.w, s.h) };
        draw_text(dst, w, h, font, (0xF8, 0xFA, 0xFC), &badge_txt, rc, DWriteAlign::Center);
    } else if let Some(hs) = hover_snap {
        let vis_r = hover_visual.unwrap_or(hs.rect);
        let avoid = show_loupe.then(|| loupe_rect(cursor, w, h));
        let b = snap_badge_rect_avoiding(vis_r, w, h, avoid);
        let rc = RECT { left: b.x, top: b.y, right: b.right(), bottom: b.bottom() };
        let txt = if cycle_count <= 1 {
            format!("{} {}×{} · 拖拽/单击 · Alt免吸附", hs.kind.label(), hs.rect.w, hs.rect.h)
        } else {
            format!("{} {}×{} · 单击 · Tab切层 · Alt免", hs.kind.label(), hs.rect.w, hs.rect.h)
        };
        draw_text(dst, w, h, font, (0xE0, 0xF2, 0xFE), &txt, rc, DWriteAlign::Center);
    }

    if wheel_hud.is_none() && let Some(cmd) = hovered_cmd
        && let Some(btn) = layout.hits.iter().find(|b| b.cmd == cmd)
        && let Some(tr) = tooltip_rect_for(btn, w, h)
    {
        let rc = RECT { left: tr.x, top: tr.y, right: tr.right(), bottom: tr.bottom() };
        draw_text(dst, w, h, font, (0xF8, 0xFA, 0xFC), &btn.tooltip, rc, DWriteAlign::Center);
    }

    if let Some(txt) = wheel_hud {
        let r = wheel_hud_rect(cursor, w, h);
        let rc = RECT { left: r.x, top: r.y, right: r.right(), bottom: r.bottom() };
        draw_text(dst, w, h, font, (0x60, 0xA5, 0xFA), txt, rc, DWriteAlign::Center);
    }

    if show_loupe {
        let lr = loupe_rect(cursor, w, h);
        let (r, g, b) = snap.pixel_rgb(cursor.0, cursor.1);
        let readout = if rgb_mode {
            format!("{r},{g},{b}")
        } else if hex_lower {
            format!("#{r:02x}{g:02x}{b:02x}")
        } else {
            format!("#{r:02X}{g:02X}{b:02X}")
        };
        let rc1 = RECT { left: lr.x + 33, top: lr.y + 148, right: lr.right() - 8, bottom: lr.y + 166 };
        let line1 = format!("{readout}  {},{}", cursor.0, cursor.1);
        draw_text(dst, w, h, font, (0xF8, 0xFA, 0xFC), &line1, rc1, DWriteAlign::Left);

        let rc2 = RECT { left: lr.x + 8, top: lr.y + 168, right: lr.right() - 8, bottom: lr.bottom() - 4 };
        draw_text(dst, w, h, font, (0x94, 0xA3, 0xB8), "C 复制 · Shift 切换", rc2, DWriteAlign::Center);
    }
}
