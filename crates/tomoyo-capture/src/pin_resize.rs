//! Mini-thumb state, resize-edge hit-testing & aspect-locked edge resizing for Pin windows.

use crate::pin_view::{zoom_window, FIT_RATIO, MIN_WINDOW_EDGE, PIN_MAX_WINDOW_EDGE};
use crate::screen::ScreenRect;

/// Saved full viewport snapshot while collapsed into a mini thumbnail.
#[derive(Clone, Copy, Debug)]
pub(crate) struct MiniThumbState {
    pub scale: f32,
    pub view_x: i32,
    pub view_y: i32,
}

/// Aspect-preserving thumbnail dimensions (longest edge 128px, shortest >= 64px clamped to image).
pub(crate) fn mini_thumb_size(img_w: u32, img_h: u32) -> (i32, i32) {
    let iw = img_w.max(1) as f32;
    let ih = img_h.max(1) as f32;
    let longest = iw.max(ih);
    let mut s = (128.0 / longest).min(1.0);
    let shortest = iw.min(ih);
    if shortest * s < 64.0 && shortest >= 64.0 {
        s = (64.0 / shortest).min(1.0);
    }
    let w = (iw * s).round().clamp(48.0, 220.0) as i32;
    let h = (ih * s).round().clamp(48.0, 220.0) as i32;
    (w, h)
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub(crate) enum ResizeEdge {
    #[default]
    None,
    Left,
    Right,
    Top,
    Bottom,
    TopLeft,
    TopRight,
    BottomLeft,
    BottomRight,
}

pub(crate) fn hit_resize_edge(px: i32, py: i32, w: i32, h: i32, grip: i32) -> ResizeEdge {
    let halo = 6;
    if px < -halo || py < -halo || px >= w + halo || py >= h + halo || w < grip * 4 || h < grip * 4 {
        return ResizeEdge::None;
    }
    let l = px < grip;
    let r = px >= w - grip;
    let t = py < grip;
    let b = py >= h - grip;
    match (l, r, t, b) {
        (true, _, true, _) => ResizeEdge::TopLeft,
        (_, true, true, _) => ResizeEdge::TopRight,
        (true, _, _, true) => ResizeEdge::BottomLeft,
        (_, true, _, true) => ResizeEdge::BottomRight,
        (true, _, _, _) => ResizeEdge::Left,
        (_, true, _, _) => ResizeEdge::Right,
        (_, _, true, _) => ResizeEdge::Top,
        (_, _, _, true) => ResizeEdge::Bottom,
        _ => ResizeEdge::None,
    }
}

/// Computes an aspect-locked, anchor-preserving window resize constrained to `[MIN, work * FIT_RATIO]`.
pub(crate) fn compute_edge_resize(
    edge: ResizeEdge,
    start: ScreenRect,
    dx: i32,
    dy: i32,
    img_w: u32,
    img_h: u32,
    work: ScreenRect,
) -> (ScreenRect, f32) {
    let max_w = ((work.w as f32 * FIT_RATIO).round() as i32).clamp(MIN_WINDOW_EDGE, PIN_MAX_WINDOW_EDGE);
    let max_h = ((work.h as f32 * FIT_RATIO).round() as i32).clamp(MIN_WINDOW_EDGE, PIN_MAX_WINDOW_EDGE);
    let iw = img_w.max(1) as f32;
    let ih = img_h.max(1) as f32;
    let want_w = match edge {
        ResizeEdge::Right | ResizeEdge::TopRight | ResizeEdge::BottomRight => start.w + dx,
        ResizeEdge::Left | ResizeEdge::TopLeft | ResizeEdge::BottomLeft => start.w - dx,
        _ => start.w,
    };
    let want_h = match edge {
        ResizeEdge::Bottom | ResizeEdge::BottomLeft | ResizeEdge::BottomRight => start.h + dy,
        ResizeEdge::Top | ResizeEdge::TopLeft | ResizeEdge::TopRight => start.h - dy,
        _ => start.h,
    };
    let raw_scale = match edge {
        ResizeEdge::Left | ResizeEdge::Right => want_w as f32 / iw,
        ResizeEdge::Top | ResizeEdge::Bottom => want_h as f32 / ih,
        _ => {
            let denom = iw * iw + ih * ih;
            ((want_w as f32 * iw + want_h as f32 * ih) / denom).max(0.01)
        }
    };
    let max_fit_scale = (max_w as f32 / iw).min(max_h as f32 / ih);
    let capped_max = max_fit_scale.max(start.w as f32 / iw).clamp(0.05, 8.0);
    let scale = raw_scale.clamp(0.05, capped_max);
    let (nw, nh) = zoom_window(img_w, img_h, scale, max_w, max_h);
    let eff_scale = if nw >= max_w && nh >= max_h { max_fit_scale.max(scale) } else { scale };
    let nx = match edge {
        ResizeEdge::Left | ResizeEdge::TopLeft | ResizeEdge::BottomLeft => start.right() - nw,
        _ => start.x,
    };
    let ny = match edge {
        ResizeEdge::Top | ResizeEdge::TopLeft | ResizeEdge::TopRight => start.bottom() - nh,
        _ => start.y,
    };
    (ScreenRect { x: nx, y: ny, w: nw, h: nh }, eff_scale)
}
