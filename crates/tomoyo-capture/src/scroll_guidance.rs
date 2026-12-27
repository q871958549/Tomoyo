//! Crop-aware feedback for both scroll-capture UIs. Never draw on the export.
use crate::annotate::AnnotColor;
use crate::overlay_icons::fill_box;
use crate::screen::ScreenRect;
use crate::scroll_preview_core::{PreviewLayout, scroll_axis_label};
use crate::stitch::{ScrollAxis, StitchCanvas};

pub(crate) fn format_scroll_metrics(canvas: &StitchCanvas) -> String {
    let (w, h) = (canvas.width, canvas.height);
    let direction = scroll_axis_label(canvas.axis);
    if canvas.frames < 2 {
        format!("{direction} · 1帧 · {w}×{h}")
    } else {
        format!("{direction} +{}px · {w}×{h}", canvas.added_extent())
    }
}

pub(crate) fn alignment_hint(axis: ScrollAxis) -> &'static str {
    match axis {
        ScrollAxis::Vertical => "未对齐 · 向上回滚到已截内容再继续",
        ScrollAxis::Horizontal => "未对齐 · 向左回滚到已截内容再继续",
    }
}

pub(crate) fn review_ratio(current: Option<f32>, wheel: i32) -> Option<f32> {
    if wheel == 0 { return None; } // Click returns to the live edge.
    let next = current.unwrap_or(1.0) + if wheel > 0 { -0.14 } else { 0.14 };
    (next < 0.985).then_some(next.max(0.0))
}

// The last captured *scrolling* row/column is before a fixed footer or sidebar.
// Convert its exclusive pixel edge to this specific thumbnail's viewport.
fn edge_marker(c: &StitchCanvas, lo: &PreviewLayout, pad: i32) -> Option<ScreenRect> {
    let vertical = c.axis == ScrollAxis::Vertical;
    let (edge, start, span, len) = if vertical {
        (c.act_y1, lo.src_y0, lo.src_h, lo.draw_h)
    } else {
        (c.act_x1, lo.src_x0, lo.src_w, lo.draw_w)
    };
    let pos = (edge + c.added_extent()) as f32 - start;
    if pos <= 0.0 || pos > span + 0.5 || len < 2 { return None; }
    let end = pad + ((pos / span * len as f32).round() as i32).clamp(2, len);
    Some(if vertical {
        ScreenRect { x: pad, y: end - 2, w: lo.draw_w, h: 2 }
    } else {
        ScreenRect { x: end - 2, y: pad, w: 2, h: lo.draw_h }
    })
}

pub(crate) fn preview_caption(
    pixels: &mut [u8], stride: i32, pad: i32, canvas: &StitchCanvas, lo: &PreviewLayout,
) -> String {
    if lo.scroll_pos < 0.985 {
        return "回看中 · 点击回到末尾".into();
    }
    if canvas.alignment_lost && let Some(edge) = edge_marker(canvas, lo, pad) {
        fill_box(pixels, stride, (pixels.len() / 4) as i32 / stride, edge, AnnotColor(0xF5, 0x9E, 0x0B));
        return "已截到橙线处".into();
    }
    format!("{}帧 · {}×{}", canvas.frames, canvas.width, canvas.height)
}

pub(crate) fn distributed_change(a: &[u8], b: &[u8], w: u32, h: u32, axis: ScrollAxis) -> bool {
    let vertical = axis == ScrollAxis::Vertical;
    let extent = if vertical { h } else { w };
    let (mut lo, mut hi) = (extent, 0);
    for y in (0..h).step_by(2) {
        for x in (0..w).step_by(2) {
            let i = (y as usize * w as usize + x as usize) * 4;
            if (0..3).map(|k| a[i+k].abs_diff(b[i+k]) as u32).sum::<u32>() > 12 {
                let p = if vertical { y } else { x };
                lo = lo.min(p);
                hi = hi.max(p);
                if hi - lo >= extent / 3 { return true; }
                if vertical { break; }
            }
        }
    }
    false
}

/// Keep desktop coordinates unchanged. On 320–570px screens reserve a
/// second text line and wrap at the logical Save/Pin boundary.
pub(crate) fn hud_size(available: i32, w: i32, h: i32) -> (i32, i32) {
    if available >= w + 16 { (w, h) } else { (290, 120) }
}

pub(crate) fn wrap_buttons<'a>(rects: impl Iterator<Item = &'a mut ScreenRect>, second_row: usize) {
    let mut offset = 0;
    for (i, rect) in rects.enumerate() {
        if i == second_row { offset = rect.x - 10; }
        rect.x -= offset;
        rect.y = if i < second_row { 52 } else { 84 };
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scroll_preview_core::compute_preview_layout;

    #[test]
    fn overlay_uses_actual_growth_and_excludes_sticky_edges() {
        for axis in [ScrollAxis::Vertical, ScrollAxis::Horizontal] {
            let mut c = StitchCanvas::new(axis, 120, 120, vec![0; 120 * 120 * 4]);
            assert_eq!(format_scroll_metrics(&c), format!("{} · 1帧 · 120×120", scroll_axis_label(axis)));
            let vertical = axis == ScrollAxis::Vertical;
            if vertical { c.height += 180; c.act_y1 = 100; } else { c.width += 180; c.act_x1 = 100; }
            c.frames = 4;
            c.alignment_lost = true;
            c.bgra.resize((c.width * c.height * 4) as usize, 0);
            assert_eq!(format_scroll_metrics(&c), if vertical { "纵向 +180px · 120×300" } else { "横向 +180px · 300×120" });
            let lo = compute_preview_layout(c.width, c.height, axis, 60, 60, None);
            // 20px of static content occupy the last 10px in a half-size preview.
            let line = edge_marker(&c, &lo, 4).unwrap();
            assert_eq!(if vertical { line.bottom() } else { line.right() }, 54);
            let mut preview = vec![0; 68 * 68 * 4];
            assert_eq!(preview_caption(&mut preview, 68, 4, &c, &lo), "已截到橙线处");
            assert_eq!(preview.as_chunks::<4>().0.iter().filter(|p| p[3] != 0).count(), 2 * 60);
            assert!(c.bgra.iter().all(|&v| v == 0));
            let old = compute_preview_layout(c.width, c.height, axis, 60, 60, Some(0.0));
            assert!(edge_marker(&c, &old, 4).is_none());
            assert!(preview_caption(&mut preview, 68, 4, &c, &old).contains("点击回到末尾"));
        }
    }

    #[test]
    fn clicking_the_review_returns_to_live_tail() {
        let back = review_ratio(None, 120);
        assert!(back.is_some());
        assert_eq!(review_ratio(back, 0), None);
        assert_eq!(review_ratio(back, -120), None);
        assert_eq!(review_ratio(Some(0.0), 120), Some(0.0));
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn a_roll_back_to_the_last_good_frame_clears_the_marker() {
        use crate::linux_scroll_session::{FrameFeed, ScrollSession};
        use std::time::Instant;
        for axis in [ScrollAxis::Vertical, ScrollAxis::Horizontal] {
            let frame = vec![0; 120 * 120 * 4];
            let bad = vec![255; frame.len()];
            let mut session = ScrollSession::new(axis, 120, 120, frame.clone());
            assert!(session.observe(Some(&bad), Instant::now()));
            assert_eq!(session.settle(false), FrameFeed::Missed(alignment_hint(axis)));
            assert!(session.canvas.alignment_lost);
            assert!(session.observe(Some(&frame), Instant::now()));
            assert_eq!(session.settle(false), FrameFeed::Realigned);
            assert!(!session.canvas.alignment_lost);
            assert_eq!(session.canvas.added_extent(), 0);
            assert_eq!(session.canvas.bgra, frame);
        }
    }
}

#[cfg(all(test, any(windows, target_os = "linux")))]
mod sizing {
    use super::*;

    #[test]
    fn compact_hud_never_clips_targets_or_changes_desktop_locations() {
        #[cfg(target_os = "linux")]
        use crate::linux_scroll_render::{HUD_H, HUD_W, build_hud_buttons};
        #[cfg(windows)]
        use crate::scroll_hud::{HUD_H, HUD_W, build_hud_buttons};
        for available in [320, 480, 540, 1280] {
            let (w, h) = hud_size(available, HUD_W, HUD_H);
            #[cfg(target_os = "linux")]
            let buttons = build_hud_buttons(ScrollAxis::Vertical, false, true, true, false, w);
            #[cfg(windows)]
            let buttons = build_hud_buttons(ScrollAxis::Vertical, false, true, w);
            assert!(w + 16 <= available);
            let copy = buttons.iter().find(|b| b.accent).unwrap();
            assert_eq!(copy.label, "复制长图");
            if available == 1280 {
                assert_eq!((w, h), (HUD_W, HUD_H));
                #[cfg(target_os = "linux")]
                assert_eq!((copy.rect.x, copy.rect.y), (430, 32));
            }
            for (i, b) in buttons.iter().enumerate() {
                let r = b.rect;
                assert!(r.right() <= w - 8 && r.bottom() <= h - 8);
                assert!(r.y >= if w < HUD_W { 52 } else { 32 });
                assert!(buttons[..i].iter().all(|p| p.rect.bottom() <= r.y || p.rect.right() < r.x));
            }
        }
    }
}
