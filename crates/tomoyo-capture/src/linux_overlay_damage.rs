//! Reuse the last painted background for cursor, selection and shape motion.
//! GTK can coalesce many input events. Always compare to the last draw, never
//! to the previous motion event, and rebuild on a change of layer or scale.
use crate::annotate::Annotation;
use crate::linux_overlay::{Drag, OverlayState, tomoyo_cap_win_redraw};
use crate::overlay_draw::{
    dim_badge_rect, dim_pixels, draw_capture_border, draw_pointer, loupe_rect, precompute_hover_dimmed,
    snap_badge_rect_avoiding,
};
use crate::screen::{DesktopSnapshot, ScreenRect as Rect};
use crate::snap_motion::SnapTickRequest;
use std::ffi::{c_int, c_void};

unsafe extern "C" {
    fn tomoyo_cap_request_tick(advance: unsafe extern "C" fn(*mut c_void) -> c_int);
    fn tomoyo_cap_damage(rects: *const Rect, count: usize, w: i32, h: i32);
}

pub(super) fn schedule_snap_tick(tick: SnapTickRequest) {
    if tick.next_timer_ms.is_some() {
        unsafe {
            tomoyo_cap_request_tick(advance_snap);
        }
    }
}

unsafe extern "C" fn advance_snap(ctx: *mut c_void) -> c_int {
    let st = unsafe { &mut *ctx.cast::<OverlayState>() };
    if st.sel.is_some() || st.drag != Drag::None {
        return 0;
    }
    let now = st.now_ms();
    let fast = st.snap_motion.fast_moving;
    let tick = st.snap_motion.on_timer(&mut st.snap_ctx, &st.snap, now);
    if (tick.needs_redraw || fast != st.snap_motion.fast_moving) && !Paint::queue(st) {
        st.paint.reset();
        unsafe {
            tomoyo_cap_win_redraw();
        }
    }
    c_int::from(tick.next_timer_ms.is_some())
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Layer {
    Hover(Option<Rect>, Option<Rect>),
    Selection(Rect),
    Shape(Rect),
}

#[derive(Clone, Copy, Debug)]
struct Frame {
    layer: Layer,
    pointer: Option<(i32, i32)>,
}

fn pad(r: Rect, n: i32) -> Rect {
    Rect {
        x: r.x - n,
        y: r.y - n,
        w: r.w + 2 * n,
        h: r.h + 2 * n,
    }
}

fn overlaps(a: Rect, b: Rect) -> bool {
    a.x < b.right() && b.x < a.right() && a.y < b.bottom() && b.y < a.bottom()
}

impl Frame {
    fn current(st: &OverlayState) -> Option<Self> {
        if st.wheel_hud.is_some() {
            return None;
        }
        let (w, h) = (st.snap.width, st.snap.height);
        match (st.drag, st.sel) {
            (Drag::None, None) => {
                let r = st.snap_motion.visual_rect();
                if r != st.snap_motion.target().map(|c| c.rect) {
                    return None;
                }
                let lr = loupe_rect(st.cursor, w, h);
                let badge = r.map(|r| snap_badge_rect_avoiding(r.clamp_to(w, h), w, h, Some(lr)));
                Some(Self {
                    layer: Layer::Hover(r, badge),
                    pointer: Some(st.cursor),
                })
            }
            (Drag::Creating(..) | Drag::Resizing(..) | Drag::Moving(..), Some(r))
                if r.is_valid() && st.ann_stack.items().is_empty() && st.layout.main_bar.is_none() =>
            {
                let pointer = (!matches!(st.drag, Drag::Moving(..))).then_some(st.cursor);
                Some(Self {
                    layer: Layer::Selection(r),
                    pointer,
                })
            }
            (Drag::Annotating(..), Some(sel)) => {
                let r = match st.live_ann.as_ref()? {
                    Annotation::Rect { rect, .. } => pad(*rect, 2),
                    Annotation::Ellipse { rect, thickness, .. } => pad(*rect, (*thickness + 4).max(6)),
                    _ => return None,
                };
                // A live shape normally goes below handles and the toolbar.
                // Only draw over the saved layer if the order cannot matter.
                let inner = pad(sel, -9);
                if r.x < inner.x
                    || r.y < inner.y
                    || r.right() > inner.right()
                    || r.bottom() > inner.bottom()
                    || overlaps(r, pad(dim_badge_rect(sel, w), 3))
                    || [st.layout.main_bar, st.layout.sub_bar]
                        .into_iter()
                        .flatten()
                        .any(|b| overlaps(r, pad(b, 16)))
                    || st.record_open
                    || st.ann_stack.selected.is_some()
                {
                    return None;
                }
                Some(Self {
                    layer: Layer::Shape(r),
                    pointer: None,
                })
            }
            _ => None,
        }
    }

    fn compatible(self, next: Self) -> bool {
        match (self.layer, next.layer) {
            (Layer::Selection(_), Layer::Selection(_)) | (Layer::Shape(_), Layer::Shape(_)) => true,
            (Layer::Hover(a, _), Layer::Hover(b, _)) => a == b,
            _ => false,
        }
    }

    fn changes(self, next: Self, w: i32, h: i32, out: &mut Vec<Rect>) {
        out.clear();
        for (x, y) in [self.pointer, next.pointer].into_iter().flatten() {
            out.push(Rect { x, y: 0, w: 1, h });
            out.push(Rect { x: 0, y, w, h: 1 });
            // Includes the 10px blurred shadow offset 3px down.
            out.push(pad(loupe_rect((x, y), w, h), 16));
        }
        match (self.layer, next.layer) {
            (Layer::Selection(a), Layer::Selection(b)) => {
                // Sweep the four edges, including their handles. The shared
                // interior remains frozen, even for a screen-sized selection.
                let (l, t) = (a.x.min(b.x), a.y.min(b.y));
                let (r, d) = (a.right().max(b.right()), a.bottom().max(b.bottom()));
                for (x, y) in [(a.x, b.x), (a.right(), b.right())] {
                    out.push(pad(Rect::from_points(x, t, y, d), 9));
                }
                for (x, y) in [(a.y, b.y), (a.bottom(), b.bottom())] {
                    out.push(pad(Rect::from_points(l, x, r, y), 9));
                }
                for sel in [a, b] {
                    out.push(pad(dim_badge_rect(sel, w), 6));
                }
            }
            (Layer::Shape(a), Layer::Shape(b)) => out.extend([a, b]),
            (Layer::Hover(_, Some(a)), Layer::Hover(_, Some(b))) => {
                out.push(pad(a, 6));
                if a != b {
                    out.push(pad(b, 6));
                }
            }
            _ => {}
        }
        for area in out {
            *area = area.clamp_to(w, h);
        }
    }
}

pub(super) struct Paint {
    shade: Vec<u8>,
    selected: bool,
    base: Vec<u8>,
    last: Option<Frame>,
    changes: Vec<Rect>,
}

impl Paint {
    pub fn new(snap: &DesktopSnapshot) -> Self {
        Self {
            shade: precompute_hover_dimmed(&snap.bgra),
            selected: false,
            base: Vec::new(),
            last: None,
            changes: Vec::with_capacity(12),
        }
    }

    pub fn reset(&mut self) {
        self.last = None;
        self.changes.clear();
    }

    fn prepare(st: &mut OverlayState) -> bool {
        let (Some(old), Some(new)) = (st.paint.last, Frame::current(st)) else {
            return false;
        };
        if !old.compatible(new) {
            return false;
        }
        let (w, h) = (st.snap.width, st.snap.height);
        old.changes(new, w, h, &mut st.paint.changes);
        true
    }

    pub fn queue(st: &mut OverlayState) -> bool {
        if !Self::prepare(st) {
            return false;
        }
        let (w, h) = (st.snap.width, st.snap.height);
        let regions = &st.paint.changes;
        unsafe {
            tomoyo_cap_damage(regions.as_ptr(), regions.len(), w, h);
        }
        true
    }

    // A cacheable hover/shape needs a clean background before drawing the
    // moving part. The inactive dimming buffer supplies that space.
    pub fn compose(st: &mut OverlayState) {
        if st
            .wheel_hud
            .as_ref()
            .is_some_and(|(_, end)| std::time::Instant::now() >= *end)
        {
            st.wheel_hud = None;
        }
        let current = Frame::current(st);
        let p = &mut st.paint;
        if p.selected != st.sel.is_some() {
            p.selected = !p.selected;
            p.shade.copy_from_slice(&st.snap.bgra);
            dim_pixels(&mut p.shade, if p.selected { 154 } else { 210 });
        }
        let cached = matches!(current.map(|f| f.layer), Some(Layer::Hover(..) | Layer::Shape(_)));
        let partial = !p.changes.is_empty() && p.last.zip(current).is_some_and(|(a, b)| a.compatible(b));
        if !partial && !p.changes.is_empty() {
            // A dwell timer may have changed the target after invalidation.
            unsafe {
                tomoyo_cap_win_redraw();
            }
        }
        p.last = current;
        let (w, h) = (st.snap.width, st.snap.height);
        let dst = &mut st.frame_buf;
        if !partial {
            let selected = (!matches!(st.drag, Drag::MoveAnnot(..) | Drag::EditControl(..)))
                .then_some(st.ann_stack.selected)
                .flatten();
            crate::overlay_draw::compose_overlay_pixels_ex(
                dst,
                &st.snap,
                &p.shade,
                st.sel,
                st.snap_motion.visual_rect(),
                st.ann_stack.items(),
                selected,
                st.hovered_annot.or(st.hovered_arrow_preview),
                if cached { None } else { st.live_ann.as_ref() },
                st.cursor,
                st.sel.is_none() || matches!(st.drag, Drag::Creating(..) | Drag::Resizing(..)),
                st.snap_motion.fast_moving,
                &st.layout,
                st.hovered_cmd,
                st.wheel_hud.as_ref().map(|(s, _)| s.as_str()),
                st.record_open && !st.has_monitor_token,
                cached,
            );
            if cached {
                p.base.clone_from(dst);
            }
        }
        if partial {
            for &r in &p.changes {
                let source = if cached { &p.base } else { &p.shade };
                copy_rect(dst, source, w, r);
                if !cached && let Some(s) = st.sel {
                    let mut inside = r;
                    inside.x = r.x.max(s.x);
                    inside.y = r.y.max(s.y);
                    inside.w = r.right().min(s.right()) - inside.x;
                    inside.h = r.bottom().min(s.bottom()) - inside.y;
                    if inside.w > 0 {
                        copy_rect(dst, &st.snap.bgra, w, inside);
                    }
                }
            }
            if !cached && let Some(s) = st.sel {
                draw_capture_border(dst, w, h, s, true);
            }
        }
        p.changes.clear();
        if let Some(f) = p.last {
            if let Layer::Hover(Some(r), Some(badge)) = f.layer {
                crate::overlay_draw::draw_hover_badge(dst, w, h, r.clamp_to(w, h), badge);
            }
            if let Layer::Shape(_) = f.layer
                && let Some(live) = &st.live_ann
            {
                crate::annotate_render::render_single(dst, w, h, 0, 0, live);
            }
            if (cached || partial)
                && let Some(cursor) = f.pointer
            {
                draw_pointer(dst, &st.snap, cursor, st.snap_motion.fast_moving);
            }
        }
    }
}

fn copy_rect(dst: &mut [u8], src: &[u8], w: i32, r: Rect) {
    for y in r.y..r.bottom() {
        let start = ((y * w + r.x) as usize) * 4;
        let range = start..start + r.w as usize * 4;
        dst[range.clone()].copy_from_slice(&src[range]);
    }
}

#[cfg(test)]
#[path = "linux_overlay_damage_tests.rs"]
mod tests;
