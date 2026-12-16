//! Pointer & wheel interaction and cursor feedback for `tomoyo-capture`'s overlay.

#![cfg(windows)]

use crate::annotate::{Annotation, ToolKind, COLOR_PRESETS};
use crate::annotate_interact::{
    build_live_annotation, decide_annotation_press, exceeded_deadzone, resolve_hover,
    snap_point_to_box_edge, LiveDrawOpts, PressAction,
};
use crate::overlay::{DragMode, OverlayState, TIMER_SNAP_MOTION};
use crate::overlay_cursor::{CursorKind, ToolReticle};
use crate::overlay_draw::{hit_test_handle, resize_rect_by_handle, ToolbarCmd};
use crate::overlay_text_editor::{InlineTextEditor, TextHitZone};
use crate::screen::ScreenRect;
use crate::snap_motion::SnapTickRequest;
use windows::Win32::Foundation::HWND;
use windows::Win32::Graphics::Gdi::InvalidateRect;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetKeyState, SetCapture, VK_CONTROL, VK_MENU, VK_SHIFT,
};
use windows::Win32::UI::WindowsAndMessaging::{
    KillTimer, SetCursor, IDC_HAND, IDC_SIZEALL, IDC_SIZENESW, IDC_SIZENS, IDC_SIZENWSE, IDC_SIZEWE,
};

fn key_down(vk: u16) -> bool {
    unsafe { (GetKeyState(vk as i32) as u16 & 0x8000) != 0 }
}

fn handle_cursor(st: &OverlayState, idx: usize, h_idx: usize) -> CursorKind {
    match st.stack.items().get(idx) {
        Some(Annotation::Rect { .. } | Annotation::Ellipse { .. } | Annotation::Mosaic { .. }) => box_handle_cursor(h_idx),
        Some(Annotation::Arrow { .. }) => CursorKind::System(IDC_HAND),
        _ => CursorKind::System(IDC_SIZEALL),
    }
}

pub(crate) fn refresh_hover_at_cursor(st: &mut OverlayState, hwnd: HWND) {
    let (x, y) = st.cursor;
    let h = resolve_hover(&st.stack, st.tool, key_down(VK_CONTROL.0), x, y);
    st.hovered_ctrl = h.ctrl;
    st.hovered_annot = h.annot;
    st.hovered_arrow_preview = h.preview_arrow;
    if let Some(cur) = st.cursors.resolve(cursor_for_hover(st)) { unsafe { SetCursor(Some(cur)); } }
    unsafe { let _ = InvalidateRect(Some(hwnd), None, false); }
}

fn box_handle_cursor(h_idx: usize) -> CursorKind {
    let id = match h_idx {
        0 | 7 => IDC_SIZENWSE,
        2 | 5 => IDC_SIZENESW,
        1 | 6 => IDC_SIZENS,
        3 | 4 => IDC_SIZEWE,
        _ => IDC_SIZEALL,
    };
    CursorKind::System(id)
}

pub fn cursor_for_hover(st: &OverlayState) -> CursorKind {
    if st.hovered_cmd.is_some() { return CursorKind::System(IDC_HAND); }
    if let DragMode::EditControl(idx, h_idx) = st.drag { return handle_cursor(st, idx, h_idx); }
    if matches!(st.drag, DragMode::PendingDrawOrSelect(..)) { return CursorKind::Crosshair; }
    if matches!(st.drag, DragMode::MoveAnnot(..) | DragMode::PendingMoveAnnot(..) | DragMode::MoveTextEditor(..) | DragMode::Moving(..)) {
        return CursorKind::System(IDC_SIZEALL);
    }
    if let DragMode::Resizing(h_idx, _) = st.drag { return box_handle_cursor(h_idx); }
    if let Some(ed) = &st.text_editor {
        match ed.hit_test(st.cursor.0, st.cursor.1) {
            TextHitZone::FrameDrag => return CursorKind::System(IDC_SIZEALL),
            TextHitZone::Body => return CursorKind::IBeam,
            TextHitZone::Outside => {}
        }
    }
    if st.drag == DragMode::None && st.sel.is_some() {
        if let Some((idx, h_idx)) = st.hovered_ctrl { return handle_cursor(st, idx, h_idx); }
        if let Some(s) = st.sel
            && let Some(h_idx) = hit_test_handle(s, st.cursor.0, st.cursor.1)
        {
            return box_handle_cursor(h_idx);
        }
        if st.hovered_annot.is_some() { return CursorKind::System(IDC_SIZEALL); }
        if st.tool == ToolKind::Text && st.sel.is_some_and(|s| s.contains(st.cursor.0, st.cursor.1)) {
            return CursorKind::IBeam;
        }
        if st.tool == ToolKind::Select && st.sel.is_some_and(|s| s.contains(st.cursor.0, st.cursor.1)) {
            return CursorKind::System(IDC_SIZEALL);
        }
    }
    CursorKind::Crosshair
}

pub fn active_tool_reticle(st: &OverlayState) -> Option<ToolReticle> {
    let over_bar = st.layout.main_bar.is_some_and(|r| r.contains(st.cursor.0, st.cursor.1))
        || st.layout.sub_bar.is_some_and(|r| r.contains(st.cursor.0, st.cursor.1));
    let visible = !over_bar
        && st.sel.is_some_and(|s| s.contains(st.cursor.0, st.cursor.1))
        && st.hovered_cmd.is_none()
        && st.hovered_ctrl.is_none()
        && st.hovered_annot.is_none()
        && st.text_editor.is_none()
        && st.tool != ToolKind::Select
        && st.drag == DragMode::None;
    visible.then(|| ToolReticle {
        tool: st.tool,
        color: COLOR_PRESETS[st.color_idx],
        thickness: st.thickness,
        step_radius: st.step_radius,
    })
}

pub fn handle_mouse_wheel(st: &mut OverlayState, hwnd: HWND, wheel_delta: i32) {
    let step = if wheel_delta > 0 { 1 } else { -1 };
    if let Some(ed) = st.text_editor.as_mut() {
        ed.size = (ed.size + step * 2).clamp(12, 64);
        st.text_size = ed.size;
        ed.update_layout_and_ime_anchor(st.font_face);
        st.show_wheel_hud(hwnd, format!("字号 {} px", st.text_size));
        return;
    }
    let target = st.hovered_annot.or(st.stack.selected);
    if let Some(idx) = target.filter(|&i| i < st.stack.items().len()) {
        let sz = st.stack.items_mut()[idx].adjust_size(step);
        match st.stack.items()[idx] {
            Annotation::Rect { .. } | Annotation::Ellipse { .. } | Annotation::Arrow { .. } => {
                st.thickness = sz.clamp(1, 20);
            }
            Annotation::StepNumber { .. } => st.step_radius = sz,
            Annotation::Text { .. } => st.text_size = sz,
            _ => {}
        }
        st.show_wheel_hud(hwnd, format!("尺寸 {sz} px"));
        return;
    }
    match st.tool {
        ToolKind::Select => {}
        ToolKind::StepNumber => {
            st.step_radius = (st.step_radius + step).clamp(10, 26);
            st.show_wheel_hud(hwnd, format!("序号 {} px", st.step_radius));
        }
        ToolKind::Text => {
            st.text_size = (st.text_size + step * 2).clamp(12, 64);
            st.show_wheel_hud(hwnd, format!("字号 {} px", st.text_size));
        }
        _ => {
            st.thickness = (st.thickness + step).clamp(1, 20);
            st.show_wheel_hud(hwnd, format!("粗细 {} px", st.thickness));
        }
    }
}

pub fn handle_lbutton_down(st: &mut OverlayState, hwnd: HWND, x: i32, y: i32) {
    st.cursor = (x, y);
    if let Some(hit) = st.layout.hits.iter().find(|h| h.rect.contains(x, y)) {
        let cmd = hit.cmd;
        st.execute_action(hwnd, cmd);
        return;
    }
    let mut committed_open_editor = false;
    if let Some(ed) = &st.text_editor {
        match ed.hit_test(x, y) {
            TextHitZone::FrameDrag => {
                st.drag = DragMode::MoveTextEditor(x, y, ed.x, ed.y);
                unsafe { SetCapture(hwnd); let _ = InvalidateRect(Some(hwnd), None, false); }
                return;
            }
            TextHitZone::Body => {
                st.drag = DragMode::PendingTextDrag(x, y, ed.x, ed.y);
                unsafe { SetCapture(hwnd); }
                return;
            }
            TextHitZone::Outside => {
                committed_open_editor = st.commit_text_if_open(hwnd);
            }
        }
    }
    if st.sel.is_some() {
        let action = decide_annotation_press(&st.stack, st.tool, key_down(VK_CONTROL.0), x, y);
        if !matches!(action, PressAction::EditControl(..))
            && let Some((h_idx, s)) = st.sel.and_then(|s| hit_test_handle(s, x, y).map(|i| (i, s)))
        {
            st.stack.selected = None;
            st.drag = DragMode::Resizing(h_idx, s);
            unsafe { SetCapture(hwnd); let _ = InvalidateRect(Some(hwnd), None, false); }
            return;
        }
        match action {
            PressAction::EditControl(idx, h_idx) => {
                st.stack.selected = Some(idx);
                st.stack.save_undo_snapshot();
                st.drag = DragMode::EditControl(idx, h_idx);
                unsafe { SetCapture(hwnd); let _ = InvalidateRect(Some(hwnd), None, false); }
                return;
            }
            PressAction::PendingMove(hit_idx) => {
                st.stack.selected = Some(hit_idx);
                st.drag = DragMode::PendingMoveAnnot(hit_idx, x, y);
                unsafe { SetCapture(hwnd); let _ = InvalidateRect(Some(hwnd), None, false); }
                return;
            }
            PressAction::PendingDrawOrSelect { hit_annot } => {
                if committed_open_editor && hit_annot.is_none() {
                    st.stack.selected = None;
                    unsafe { let _ = InvalidateRect(Some(hwnd), None, false); }
                    return;
                }
                st.drag = DragMode::PendingDrawOrSelect(x, y, hit_annot);
                unsafe { SetCapture(hwnd); let _ = InvalidateRect(Some(hwnd), None, false); }
                return;
            }
            PressAction::StartToolImmediate => {
                if !committed_open_editor && st.sel.is_some_and(|s| s.contains(x, y)) {
                    st.stack.selected = None;
                    if st.tool == ToolKind::StepNumber {
                        let n = st.stack.next_step_number();
                        st.stack.push(Annotation::StepNumber { cx: x, cy: y, number: n, radius: st.step_radius, color: COLOR_PRESETS[st.color_idx] });
                    } else if st.tool == ToolKind::Text {
                        st.text_editor = InlineTextEditor::spawn(hwnd, x, y, st.text_size, COLOR_PRESETS[st.color_idx], st.text_bold, st.font_face);
                        st.restart_text_caret_timer(hwnd);
                    }
                } else {
                    st.stack.selected = None;
                }
                unsafe { let _ = InvalidateRect(Some(hwnd), None, false); }
                return;
            }
            PressAction::FallthroughToRegion => {
                st.stack.selected = None;
                if committed_open_editor { unsafe { let _ = InvalidateRect(Some(hwnd), None, false); } return; }
            }
        }
    }
    if let Some((h_idx, s)) = st.sel.and_then(|s| hit_test_handle(s, x, y).map(|i| (i, s))) {
        st.drag = DragMode::Resizing(h_idx, s);
        unsafe { SetCapture(hwnd); }
        return;
    }
    if let Some(s) = st.sel.filter(|r| r.contains(x, y)) {
        st.drag = DragMode::Moving(x, y, s);
        unsafe { SetCapture(hwnd); }
        return;
    }
    st.drag = DragMode::Creating(x, y);
    st.sel = None;
    st.snap_motion.clear_pending();
    unsafe { let _ = KillTimer(Some(hwnd), TIMER_SNAP_MOTION); SetCapture(hwnd); }
}

pub fn handle_lbutton_dblclk(st: &mut OverlayState, hwnd: HWND, x: i32, y: i32) {
    if st.text_editor.is_some() {
        return;
    }
    if let Some((idx, 1)) = st.stack.hit_test_any_control(x, y)
        && matches!(st.stack.items().get(idx), Some(Annotation::Arrow { .. })) {
            st.stack.save_undo_snapshot();
            st.stack.items_mut()[idx].straighten_arrow();
            st.stack.selected = Some(idx);
            unsafe { let _ = InvalidateRect(Some(hwnd), None, false); }
            return;
        }
    if let Some(idx) = st.stack.hit_test_top(x, y)
        && matches!(st.stack.items().get(idx), Some(Annotation::Text { .. }))
        && let Some(orig) = st.stack.take_at(idx)
    {
        if let Annotation::Text { size, color, bold, .. } = &orig {
            st.text_size = *size;
            st.text_bold = *bold;
            if let Some(ci) = COLOR_PRESETS.iter().position(|c| c == color) {
                st.color_idx = ci;
            }
        }
        st.tool = ToolKind::Text;
        st.text_editor = InlineTextEditor::spawn_for_reedit(hwnd, orig, st.font_face);
        st.restart_text_caret_timer(hwnd);
        unsafe { let _ = InvalidateRect(Some(hwnd), None, false); }
        return;
    }
    if st.sel.is_some_and(ScreenRect::is_valid)
        && st.tool == ToolKind::Select
        && st.stack.hit_test_top(x, y).is_none()
    {
        let cmd = if st.record_open { ToolbarCmd::RecStart } else { ToolbarCmd::Copy };
        st.execute_action(hwnd, cmd);
    }
}

pub fn handle_mouse_move(st: &mut OverlayState, hwnd: HWND, x: i32, y: i32) {
    st.cursor = (x, y);
    if st.drag == DragMode::None {
        st.hovered_cmd = st.layout.hits.iter().find(|h| h.rect.contains(x, y)).map(|h| h.cmd);
        if st.hovered_cmd.is_none() && st.sel.is_some() {
            let h = resolve_hover(&st.stack, st.tool, key_down(VK_CONTROL.0), x, y);
            st.hovered_ctrl = h.ctrl;
            st.hovered_annot = h.annot;
            st.hovered_arrow_preview = h.preview_arrow;
        } else {
            st.hovered_ctrl = None;
            st.hovered_annot = None;
            st.hovered_arrow_preview = None;
        }
    } else {
        st.hovered_cmd = None;
        st.hovered_ctrl = None;
        st.hovered_annot = None;
        st.hovered_arrow_preview = None;
    }
    let (shift, alt) = (key_down(VK_SHIFT.0), key_down(VK_MENU.0));
    match st.drag {
        DragMode::None => {
            if st.sel.is_none() {
                let now_ms = st.now_ms();
                let tick = st.snap_motion.on_pointer_move(&mut st.snap_ctx, &st.snap, x, y, alt, now_ms);
                st.apply_snap_tick(hwnd, SnapTickRequest { needs_redraw: false, ..tick });
            }
        }
        DragMode::Creating(sx, sy) => st.sel = Some(ScreenRect::from_points(sx, sy, x, y)),
        DragMode::Moving(sx, sy, orig) => {
            let nx = (orig.x + x - sx).clamp(0, (st.snap.width - orig.w).max(0));
            let ny = (orig.y + y - sy).clamp(0, (st.snap.height - orig.h).max(0));
            st.sel = Some(ScreenRect { x: nx, y: ny, w: orig.w, h: orig.h });
        }
        DragMode::Resizing(idx, orig) => st.sel = Some(resize_rect_by_handle(orig, idx, x, y)),
        DragMode::PendingMoveAnnot(idx, sx, sy) => {
            if exceeded_deadzone(sx, sy, x, y) && idx < st.stack.items().len() {
                st.stack.save_undo_snapshot();
                st.stack.items_mut()[idx].translate(x - sx, y - sy);
                st.drag = DragMode::MoveAnnot(idx, x, y);
            }
        }
        DragMode::MoveAnnot(idx, lx, ly) => {
            if idx < st.stack.items().len() {
                st.stack.items_mut()[idx].translate(x - lx, y - ly);
                st.drag = DragMode::MoveAnnot(idx, x, y);
            }
        }
        DragMode::EditControl(idx, h_idx) => {
            if idx < st.stack.items().len() {
                let (tx, ty) = if matches!(st.stack.items()[idx], Annotation::Arrow { .. }) && matches!(h_idx, 0 | 2) {
                    snap_point_to_box_edge(&st.stack, Some(idx), x, y, alt || shift)
                } else { (x, y) };
                st.stack.items_mut()[idx].move_control(h_idx, tx, ty);
            }
        }
        DragMode::PendingTextDrag(sx, sy, ox, oy) => if (x - sx).abs() > 4 || (y - sy).abs() > 4 {
            st.drag = DragMode::MoveTextEditor(sx, sy, ox, oy);
            move_text_editor_to(st, sx, sy, ox, oy, x, y);
        }
        DragMode::MoveTextEditor(sx, sy, ox, oy) => move_text_editor_to(st, sx, sy, ox, oy, x, y),
        DragMode::PendingDrawOrSelect(sx, sy, _) => if exceeded_deadzone(sx, sy, x, y) {
            st.stack.selected = None;
            let (ox, oy) = if st.tool == ToolKind::Arrow { snap_point_to_box_edge(&st.stack, None, sx, sy, alt || shift) } else { (sx, sy) };
            st.pen_pts.clear();
            st.pen_pts.push((ox, oy));
            st.drag = DragMode::Drawing(ox, oy);
            update_live_drawing(st, ox, oy, x, y, shift, alt);
        }
        DragMode::Drawing(sx, sy) => update_live_drawing(st, sx, sy, x, y, shift, alt),
    }
    unsafe { let _ = InvalidateRect(Some(hwnd), None, false); }
}

fn move_text_editor_to(st: &mut OverlayState, sx: i32, sy: i32, ox: i32, oy: i32, x: i32, y: i32) {
    if let Some(ed) = st.text_editor.as_mut() {
        ed.x = (ox + x - sx).clamp(4, (st.snap.width - 24).max(4));
        ed.y = (oy + y - sy).clamp(4, (st.snap.height - 24).max(4));
        ed.update_layout_and_ime_anchor(st.font_face);
    }
}

fn update_live_drawing(st: &mut OverlayState, sx: i32, sy: i32, x: i32, y: i32, shift: bool, alt: bool) {
    let opts = LiveDrawOpts {
        tool: st.tool, color: COLOR_PRESETS[st.color_idx], thickness: st.thickness,
        shape_filled: st.shape_filled, mosaic_blur: st.mosaic_blur, shift, alt,
    };
    st.live_ann = build_live_annotation(&st.stack, &mut st.pen_pts, sx, sy, x, y, opts);
}
