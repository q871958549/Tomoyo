//! Linux GTK3/Cairo overlay rendering & Pango badge pass for `linux_overlay`.

use crate::annotate::Annotation;
use crate::linux_overlay::{Drag, OverlayState};
use crate::overlay_draw::{
    compose_overlay_pixels_ex, dim_badge_rect, loupe_rect, rec_hint_rect,
    snap_badge_rect_avoiding, tooltip_rect_for, wheel_hud_rect,
};
use std::ffi::{c_char, c_int, c_void, CString};

unsafe extern "C" {
    fn tomoyo_cap_cairo_blit_bgra(
        cr: *mut c_void,
        bgra: *const u8,
        w: c_int,
        h: c_int,
        dw: c_int,
        dh: c_int,
    );
    fn tomoyo_cap_pango_draw(
        cr: *mut c_void,
        font: *const c_char,
        rgb: u32,
        align: c_int,
        wrap: c_int,
        text: *const c_char,
        x: f64,
        y: f64,
        w: f64,
        h: f64,
    );
}

fn draw_txt(cr: *mut c_void, fnt: &CString, rgb: u32, align: c_int, txt: &str, r: [f64; 4]) {
    if let Ok(cs) = CString::new(txt) {
        unsafe {
            tomoyo_cap_pango_draw(cr, fnt.as_ptr(), rgb, align, 0, cs.as_ptr(), r[0], r[1], r[2], r[3]);
        }
    }
}

pub(super) unsafe extern "C" fn on_draw(ctx: *mut c_void, cr: *mut c_void, ww: c_int, wh: c_int) {
    let st = unsafe { &mut *(ctx as *mut OverlayState) };
    st.win_dims = (ww.max(1), wh.max(1));
    if st.sel.is_none() && st.drag == Drag::None {
        let now = std::time::Instant::now();
        if st.snap_timer_deadline.is_some_and(|dl| now >= dl) {
            st.snap_timer_deadline = None;
        }
        let now_ms = st.now_ms();
        let tick = st.snap_motion.on_timer(&mut st.snap_ctx, &st.snap, now_ms);
        st.schedule_snap_tick(tick);
    }
    let show_loupe = st.sel.is_none() || matches!(st.drag, Drag::Creating(..) | Drag::Resizing(..));
    let hud_str = st.wheel_hud.as_ref().filter(|(_, exp)| std::time::Instant::now() < *exp).map(|(s, _)| s.as_str());
    let rec_first_hint = st.record_open && !st.has_monitor_token && st.layout.sub_bar.is_some();
    let vis_snap = st.snap_motion.visual_rect();
    let target_snap = st.snap_motion.target();
    let sel_ann = (!matches!(st.drag, Drag::MoveAnnot(..) | Drag::EditControl(..)))
        .then_some(st.ann_stack.selected).flatten();
    compose_overlay_pixels_ex(
        &mut st.frame_buf, &st.snap, &st.dimmed, &st.hover_dimmed, st.sel, vis_snap,
        st.ann_stack.items(), sel_ann, st.hovered_annot.or(st.hovered_arrow_preview), st.live_ann.as_ref(),
        st.cursor, show_loupe, st.snap_motion.fast_moving, &st.layout, st.hovered_cmd, hud_str, rec_first_hint,
    );
    if st.sel.is_some() && st.drag == Drag::None
        && let Some((idx, h_idx)) = st.hovered_ctrl
        && let Some(ann) = st.ann_stack.items().get(idx)
    {
        crate::annotate_interact::draw_hot_handle_halo(&mut st.frame_buf, st.snap.width, st.snap.height, ann, h_idx);
    }
    unsafe { tomoyo_cap_cairo_blit_bgra(cr, st.frame_buf.as_ptr(), st.snap.width, st.snap.height, ww, wh); }
    let sx = ww as f64 / st.snap.width.max(1) as f64;
    let sy = wh as f64 / st.snap.height.max(1) as f64;
    let fnt = CString::new("sans-serif 12px").unwrap();
    let sm_fnt = CString::new("sans-serif 10.5px").unwrap();

    if let Some(r) = st.sel.filter(|s| s.is_valid()) {
        let db = dim_badge_rect(r, st.snap.width);
        let badge = if st.record_open { format!("录制 {} × {}", r.w, r.h) } else { format!("{} × {}", r.w, r.h) };
        draw_txt(cr, &fnt, 0xF3F5FA, 1, &badge, [db.x as f64 * sx, db.y as f64 * sy, db.w as f64 * sx, db.h as f64 * sy]);
    } else if let Some(h) = target_snap {
        let vis_r = vis_snap.unwrap_or(h.rect);
        let avoid = show_loupe.then(|| loupe_rect(st.cursor, st.snap.width, st.snap.height));
        let sb = snap_badge_rect_avoiding(vis_r, st.snap.width, st.snap.height, avoid);
        let msg = if st.snap_ctx.cycle_count <= 1 {
            format!("{} {}×{} · 拖拽/单击 · Alt免吸附", h.kind.label(), h.rect.w, h.rect.h)
        } else {
            format!("{} {}×{} · 单击 · Tab切层 · Alt免", h.kind.label(), h.rect.w, h.rect.h)
        };
        draw_txt(cr, &fnt, 0xE0F2FE, 1, &msg, [sb.x as f64 * sx, sb.y as f64 * sy, sb.w as f64 * sx, sb.h as f64 * sy]);
    }
    if show_loupe {
        let lr = loupe_rect(st.cursor, st.snap.width, st.snap.height);
        let (r, g, b) = st.snap.pixel_rgb(st.cursor.0, st.cursor.1);
        let ctxt = if st.rgb_mode { format!("rgb({r},{g},{b})") }
            else if st.hex_lower { format!("#{r:02x}{g:02x}{b:02x}") }
            else { format!("#{r:02X}{g:02X}{b:02X}") };
        draw_txt(cr, &sm_fnt, 0xF8FAFC, 0, &ctxt, [(lr.x + 33) as f64 * sx, (lr.y + 148) as f64 * sy, 124.0 * sx, 18.0 * sy]);
        draw_txt(cr, &sm_fnt, 0x94A3B8, 0, &format!("({},{}) Shift/C", st.cursor.0, st.cursor.1), [(lr.x + 12) as f64 * sx, (lr.y + 168) as f64 * sy, 144.0 * sx, 16.0 * sy]);
    }
    for ann in st.ann_stack.items() {
        if let Annotation::Text { x, y, text, size, color, bold } = ann {
            let rgb = ((color.0 as u32) << 16) | ((color.1 as u32) << 8) | (color.2 as u32);
            let wt = if *bold { "Bold " } else { "Medium " };
            let tf = CString::new(format!("sans-serif {wt}{}px", (*size).max(12))).unwrap();
            draw_txt(cr, &tf, rgb, 0, text, [*x as f64 * sx, *y as f64 * sy, 480.0 * sx, 60.0 * sy]);
        }
    }
    for b in &st.layout.hits {
        if !b.pill_text.is_empty() {
            let rgb = if b.danger { 0xFFFFFF } else { 0xF3F5FA };
            draw_txt(cr, &sm_fnt, rgb, 1, b.pill_text, [b.rect.x as f64 * sx, b.rect.y as f64 * sy, b.rect.w as f64 * sx, b.rect.h as f64 * sy]);
        }
    }
    if let Some(cmd) = st.hovered_cmd
        && let Some(btn) = st.layout.hits.iter().find(|b| b.cmd == cmd)
        && let Some(tr) = tooltip_rect_for(btn, st.snap.width, st.snap.height)
    {
        draw_txt(cr, &fnt, 0xF3F5FA, 1, &btn.tooltip, [tr.x as f64 * sx, tr.y as f64 * sy, tr.w as f64 * sx, tr.h as f64 * sy]);
    }
    if let Some(msg) = hud_str {
        let wr = wheel_hud_rect(st.cursor, st.snap.width, st.snap.height);
        draw_txt(cr, &fnt, 0x93C5FD, 1, msg, [wr.x as f64 * sx, wr.y as f64 * sy, wr.w as f64 * sx, wr.h as f64 * sy]);
    }
    if rec_first_hint && let Some(sr) = st.layout.sub_bar {
        let hr = rec_hint_rect(sr, st.snap.width, st.snap.height);
        draw_txt(
            cr, &sm_fnt, 0xFCD34D, 1,
            "提示：首次录屏请在系统弹窗选「整个屏幕」，无需重复框选",
            [hr.x as f64 * sx, hr.y as f64 * sy, hr.w as f64 * sx, hr.h as f64 * sy],
        );
    }
}
