//! Cross-OS annotation interaction engine for `tomoyo-capture`:
//! intent-aware press/hover routing, unselected arrow bend-handle direct grab,
//! 3px deadzone, straight-snap, box-edge soft-snap, and hot-handle halo rendering.

use crate::annotate::{
    constrain_shift_line, constrain_shift_point_rect, AnnotColor, Annotation, AnnotationStack,
    ToolKind,
};
use crate::screen::ScreenRect;

pub struct LiveDrawOpts {
    pub tool: ToolKind,
    pub color: AnnotColor,
    pub thickness: i32,
    pub shape_filled: bool,
    pub mosaic_blur: bool,
    pub shift: bool,
    pub alt: bool,
}

pub fn build_live_annotation(
    stack: &AnnotationStack,
    pen_pts: &mut Vec<(i32, i32)>,
    sx: i32,
    sy: i32,
    x: i32,
    y: i32,
    o: LiveDrawOpts,
) -> Option<Annotation> {
    let (ex, ey) = if o.shift && matches!(o.tool, ToolKind::Rect | ToolKind::Ellipse) {
        constrain_shift_point_rect(sx, sy, x, y)
    } else if o.shift && o.tool == ToolKind::Arrow {
        constrain_shift_line(sx, sy, x, y)
    } else if o.tool == ToolKind::Arrow {
        snap_point_to_box_edge(stack, None, x, y, o.alt)
    } else {
        (x, y)
    };
    let mosaic_blk = (o.thickness * 3).clamp(6, 36);
    match o.tool {
        ToolKind::Rect => Some(Annotation::Rect {
            rect: ScreenRect::from_points(sx, sy, ex, ey),
            color: o.color, thickness: o.thickness, filled: o.shape_filled,
        }),
        ToolKind::Ellipse => Some(Annotation::Ellipse {
            rect: ScreenRect::from_points(sx, sy, ex, ey),
            color: o.color, thickness: o.thickness, filled: o.shape_filled,
        }),
        ToolKind::Arrow => Some(Annotation::arrow(sx, sy, ex, ey, o.color, o.thickness)),
        ToolKind::Mosaic => Some(Annotation::Mosaic {
            rect: ScreenRect::from_points(sx, sy, ex, ey),
            block: mosaic_blk, blur: o.mosaic_blur,
        }),
        ToolKind::Pen | ToolKind::Highlighter => {
            pen_pts.push((x, y));
            let hl = o.tool == ToolKind::Highlighter;
            let t = if hl { (o.thickness * 3).clamp(12, 36) } else { o.thickness };
            Some(Annotation::Pen { points: pen_pts.clone(), color: o.color, thickness: t, highlighter: hl })
        }
        _ => None,
    }
}

pub const DRAG_DEADZONE_PX: i32 = 3;
pub const ARROW_BEND_HIT_RADIUS: i32 = 10;
pub const ARROW_END_HIT_RADIUS: i32 = 8;
pub const ARROW_STRAIGHT_SNAP_PX: f32 = 4.5;
pub const BOX_EDGE_SNAP_PX: i32 = 5;

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct HoverState {
    pub ctrl: Option<(usize, usize)>,
    pub annot: Option<usize>,
    pub preview_arrow: Option<usize>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PressAction {
    EditControl(usize, usize),
    PendingMove(usize),
    PendingDrawOrSelect { hit_annot: Option<usize> },
    StartToolImmediate,
    FallthroughToRegion,
}

pub fn resolve_hover(stack: &AnnotationStack, tool: ToolKind, ctrl_down: bool, x: i32, y: i32) -> HoverState {
    if let Some((idx, h)) = stack.hit_test_any_control(x, y) {
        return HoverState { ctrl: Some((idx, h)), annot: Some(idx), preview_arrow: None };
    }
    if tool == ToolKind::Select || ctrl_down {
        return HoverState { ctrl: None, annot: stack.hit_test_top(x, y), preview_arrow: None };
    }
    if let Some(sel) = stack.selected
        && stack.items().get(sel).is_some_and(|a| a.hit_test(x, y))
    {
        return HoverState { ctrl: None, annot: Some(sel), preview_arrow: None };
    }
    let preview_arrow = (0..stack.items().len())
        .rev()
        .find(|&i| matches!(stack.items()[i], Annotation::Arrow { .. }) && stack.items()[i].hit_test(x, y));
    HoverState { ctrl: None, annot: None, preview_arrow }
}

pub fn decide_annotation_press(stack: &AnnotationStack, tool: ToolKind, ctrl_down: bool, x: i32, y: i32) -> PressAction {
    if let Some((idx, h)) = stack.hit_test_any_control(x, y) {
        return PressAction::EditControl(idx, h);
    }
    if tool == ToolKind::Select || ctrl_down {
        return match stack.hit_test_top(x, y) {
            Some(hit) => PressAction::PendingMove(hit),
            None => PressAction::FallthroughToRegion,
        };
    }
    if let Some(sel) = stack.selected
        && stack.items().get(sel).is_some_and(|a| a.hit_test(x, y))
    {
        return PressAction::PendingMove(sel);
    }
    if matches!(tool, ToolKind::StepNumber | ToolKind::Text) {
        PressAction::StartToolImmediate
    } else {
        PressAction::PendingDrawOrSelect { hit_annot: stack.hit_test_top(x, y) }
    }
}

pub fn exceeded_deadzone(sx: i32, sy: i32, x: i32, y: i32) -> bool {
    (x - sx).abs().max((y - sy).abs()) > DRAG_DEADZONE_PX
}

pub fn snap_arrow_midpoint_to_straight(x0: i32, y0: i32, x1: i32, y1: i32, nx: i32, ny: i32) -> (i32, i32) {
    let chord = ((x1 - x0) as f32).hypot((y1 - y0) as f32);
    let mx = (x0 + x1) as f32 * 0.5;
    let my = (y0 + y1) as f32 * 0.5;
    if chord >= 12.0 && (nx as f32 - mx).hypot(ny as f32 - my) < ARROW_STRAIGHT_SNAP_PX {
        (mx.round() as i32, my.round() as i32)
    } else {
        (nx, ny)
    }
}

pub fn snap_point_to_box_edge(
    stack: &AnnotationStack,
    ignore_idx: Option<usize>,
    x: i32,
    y: i32,
    disable_snap: bool,
) -> (i32, i32) {
    if disable_snap {
        return (x, y);
    }
    let max_d2 = BOX_EDGE_SNAP_PX * BOX_EDGE_SNAP_PX;
    let mut best: Option<(i32, i32, i32)> = None;
    let mut consider = |cx: i32, cy: i32| {
        let d2 = (x - cx) * (x - cx) + (y - cy) * (y - cy);
        if d2 <= max_d2 && best.is_none_or(|(bd2, _, _)| d2 < bd2) {
            best = Some((d2, cx, cy));
        }
    };
    for (i, ann) in stack.items().iter().enumerate() {
        if ignore_idx == Some(i) {
            continue;
        }
        let Annotation::Rect { rect, .. } = ann else { continue };
        if rect.w < 8 || rect.h < 8 {
            continue;
        }
        let (x0, x1, y0, y1) = (rect.x, rect.x + rect.w, rect.y, rect.y + rect.h);
        if y >= y0 - BOX_EDGE_SNAP_PX && y <= y1 + BOX_EDGE_SNAP_PX {
            consider(x0, y.clamp(y0, y1));
            consider(x1, y.clamp(y0, y1));
        }
        if x >= x0 - BOX_EDGE_SNAP_PX && x <= x1 + BOX_EDGE_SNAP_PX {
            consider(x.clamp(x0, x1), y0);
            consider(x.clamp(x0, x1), y1);
        }
    }
    best.map_or((x, y), |(_, cx, cy)| (cx, cy))
}

pub fn should_keep_drawn_annotation(ann: &Annotation) -> bool {
    match ann {
        Annotation::Rect { rect, .. } | Annotation::Ellipse { rect, .. } | Annotation::Mosaic { rect, .. } => {
            rect.w >= 4 || rect.h >= 4
        }
        Annotation::Arrow { x0, y0, x1, y1, .. } => (x1 - x0).abs() + (y1 - y0).abs() >= 6,
        Annotation::Pen { points, .. } => points.len() >= 2,
        _ => true,
    }
}

fn blend_px(bgra: &mut [u8], idx: usize, b: u8, g: u8, r: u8, a: f32) {
    let inv = 1.0 - a;
    bgra[idx] = (bgra[idx] as f32 * inv + b as f32 * a).round().clamp(0.0, 255.0) as u8;
    bgra[idx + 1] = (bgra[idx + 1] as f32 * inv + g as f32 * a).round().clamp(0.0, 255.0) as u8;
    bgra[idx + 2] = (bgra[idx + 2] as f32 * inv + r as f32 * a).round().clamp(0.0, 255.0) as u8;
}

pub fn draw_hot_handle_halo(bgra: &mut [u8], w: i32, h: i32, ann: &Annotation, handle_idx: usize) {
    if w <= 0 || h <= 0 || bgra.len() < (w as usize) * (h as usize) * 4 {
        return;
    }
    let Some((_, hx, hy)) = ann.active_control_points().into_iter().find(|&(i, _, _)| i == handle_idx) else {
        return;
    };
    let is_arrow_bend = matches!(ann, Annotation::Arrow { .. }) && handle_idx == 1;
    let outer_r = if is_arrow_bend { 7.5_f32 } else { 6.5_f32 };
    let inner_r = if is_arrow_bend { 4.6_f32 } else { 4.0_f32 };
    let (cr, cg, cb) = if is_arrow_bend { (0xF5_u8, 0x9E_u8, 0x0B_u8) } else { (0x00_u8, 0x67_u8, 0xC0_u8) };
    let pad = outer_r.ceil() as i32 + 1;
    let y0 = (hy - pad).max(0);
    let y1 = (hy + pad).min(h - 1);
    let x0 = (hx - pad).max(0);
    let x1 = (hx + pad).min(w - 1);
    for py in y0..=y1 {
        for px in x0..=x1 {
            let d = ((px - hx) as f32).hypot((py - hy) as f32);
            if d > outer_r + 0.8 {
                continue;
            }
            let idx = ((py as usize) * (w as usize) + (px as usize)) * 4;
            if d > inner_r + 0.4 {
                let aa = (outer_r + 0.5 - d).clamp(0.0, 1.0) * 0.42;
                if aa > 0.01 {
                    blend_px(bgra, idx, cb, cg, cr, aa);
                }
            } else {
                let border = if is_arrow_bend { 1.1 } else { 1.3 };
                let aa = (inner_r + 0.5 - d).clamp(0.0, 1.0);
                if d >= inner_r - border {
                    blend_px(bgra, idx, 255, 255, 255, aa);
                } else {
                    blend_px(bgra, idx, cb, cg, cr, aa);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::annotate::COLOR_PRESETS;
    use crate::screen::ScreenRect;

    fn sample_rect(x: i32, y: i32, w: i32, h: i32) -> Annotation {
        Annotation::Rect { rect: ScreenRect { x, y, w, h }, color: COLOR_PRESETS[0], thickness: 3, filled: false }
    }

    #[test]
    fn unselected_arrow_bend_is_directly_editable_while_unselected_box_never_steals_draw() {
        let mut stack = AnnotationStack::default();
        stack.push(sample_rect(50, 50, 120, 80));
        stack.push(Annotation::arrow(220, 100, 340, 100, COLOR_PRESETS[0], 3));
        stack.selected = Some(0); // Box selected, arrow (1) is UNSELECTED.

        // Clicking unselected arrow's midpoint triggers EditControl directly!
        assert_eq!(decide_annotation_press(&stack, ToolKind::Arrow, false, 286, 105), PressAction::EditControl(1, 1));
        assert_eq!(decide_annotation_press(&stack, ToolKind::Arrow, false, 224, 103), PressAction::EditControl(1, 0));

        // Hovering unselected arrow shaft shows bend preview without turning cursor into Move!
        assert_eq!(resolve_hover(&stack, ToolKind::Arrow, false, 250, 100), HoverState { ctrl: None, annot: None, preview_arrow: Some(1) });
        assert_eq!(resolve_hover(&stack, ToolKind::Arrow, false, 286, 105), HoverState { ctrl: Some((1, 1)), annot: Some(1), preview_arrow: None });

        // Starting an arrow right on an unselected box border starts PendingDrawOrSelect (never hijacks Move)!
        stack.selected = None;
        assert_eq!(resolve_hover(&stack, ToolKind::Arrow, false, 50, 80), HoverState::default());
        assert_eq!(decide_annotation_press(&stack, ToolKind::Arrow, false, 50, 80), PressAction::PendingDrawOrSelect { hit_annot: Some(0) });
        // Holding Ctrl immediately promotes any hovered box into PendingMove.
        assert_eq!(resolve_hover(&stack, ToolKind::Arrow, true, 50, 80), HoverState { ctrl: None, annot: Some(0), preview_arrow: None });
        assert_eq!(decide_annotation_press(&stack, ToolKind::Arrow, true, 50, 80), PressAction::PendingMove(0));
        assert_eq!(decide_annotation_press(&stack, ToolKind::StepNumber, false, 50, 80), PressAction::StartToolImmediate);
    }

    #[test]
    fn deadzone_straight_snap_edge_snap_and_keep_filters_work() {
        assert!(!exceeded_deadzone(100, 100, 103, 98));
        assert!(exceeded_deadzone(100, 100, 104, 100));

        assert_eq!(snap_arrow_midpoint_to_straight(100, 100, 200, 100, 152, 103), (150, 100));
        assert_eq!(snap_arrow_midpoint_to_straight(100, 100, 200, 100, 150, 112), (150, 112));

        let mut stack = AnnotationStack::default();
        stack.push(sample_rect(100, 100, 80, 60));
        assert_eq!(snap_point_to_box_edge(&stack, None, 97, 130, false), (100, 130));
        assert_eq!(snap_point_to_box_edge(&stack, None, 97, 130, true), (97, 130));
        assert_eq!(snap_point_to_box_edge(&stack, Some(0), 97, 130, false), (97, 130));

        assert!(!should_keep_drawn_annotation(&sample_rect(0, 0, 2, 2)));
        assert!(should_keep_drawn_annotation(&sample_rect(0, 0, 12, 8)));
        assert!(!should_keep_drawn_annotation(&Annotation::arrow(10, 10, 12, 11, COLOR_PRESETS[0], 3)));
        assert!(should_keep_drawn_annotation(&Annotation::arrow(10, 10, 30, 10, COLOR_PRESETS[0], 3)));
    }
}
