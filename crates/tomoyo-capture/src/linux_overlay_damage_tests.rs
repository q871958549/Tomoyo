//! Compare every pixel against the original full renderer, and separately
//! replay only the GTK damage rectangles onto the previously visible frame.
use super::*;
use crate::annotate::COLOR_PRESETS;
use crate::linux_overlay::{CaptureMode, new_overlay};
use crate::overlay_draw::{compose_overlay_pixels, precompute_dimmed};
use crate::snap_detect::{SnapCandidate, SnapContext, SnapKind};
use crate::snap_motion::SnapMotion;

const W: i32 = 640;
const H: i32 = 480;
fn overlay() -> Box<OverlayState> {
    let snap = DesktopSnapshot {
        width: W,
        height: H,
        origin_x: 0,
        origin_y: 0,
        bgra: (0..W * H)
            .flat_map(|i| [i as u8, (i / 11) as u8, (i / 259) as u8, 255])
            .collect(),
    };
    new_overlay(
        CaptureMode::Region,
        snap,
        SnapContext::new(vec![], vec![], W, H),
        (320, 200),
        Default::default(),
        false,
    )
}

fn verify(st: &mut OverlayState, partial: bool) {
    let mut visible = st.frame_buf.clone();
    let eligible = Paint::prepare(st);
    assert_eq!(eligible, partial, "cursor {:?}, selection {:?}", st.cursor, st.sel);
    if !eligible {
        st.paint.reset();
    }
    let areas = st.paint.changes.clone();
    Paint::compose(st);
    let mut expected = vec![0; visible.len()];
    compose_overlay_pixels(
        &mut expected,
        &st.snap,
        &precompute_dimmed(&st.snap.bgra),
        &precompute_hover_dimmed(&st.snap.bgra),
        st.sel,
        st.snap_motion.visual_rect(),
        st.ann_stack.items(),
        st.ann_stack.selected,
        None,
        st.live_ann.as_ref(),
        st.cursor,
        st.sel.is_none() || matches!(st.drag, Drag::Creating(..) | Drag::Resizing(..)),
        st.snap_motion.fast_moving,
        &st.layout,
        None,
        st.wheel_hud.as_ref().map(|h| h.0.as_str()),
    );
    let check = |label, pixels: &[u8]| {
        if let Some(i) = pixels.iter().zip(&expected).position(|(a, b)| a != b) {
            panic!(
                "{label} differs at ({},{}), cursor {:?}, selection {:?}",
                i / 4 % W as usize,
                i / 4 / W as usize,
                st.cursor,
                st.sel
            );
        }
    };
    check("composite", &st.frame_buf);
    if partial {
        for r in areas {
            copy_rect(&mut visible, &st.frame_buf, W, r);
        }
        check("damage", &visible);
    }
}

#[test]
fn loupe_shadow_crosshairs_and_coalesced_motion_match_full_draws() {
    let mut st = overlay();
    st.snap_motion = SnapMotion::new(None, 0);
    verify(&mut st, false);
    for pos in [(0, 0), (639, 479), (453, 265), (454, 266), (451, 267), (0, 479)] {
        st.cursor = (250, 200);
        assert!(Paint::prepare(&mut st));
        st.cursor = pos;
        st.snap_motion.fast_moving = !st.snap_motion.fast_moving;
        verify(&mut st, true);
    }
    assert_eq!(st.paint.shade.len() + st.paint.base.len(), 2 * st.snap.bgra.len());
}

#[test]
fn badge_relocation_reuses_the_background_until_the_snap_target_changes() {
    let mut st = overlay();
    let target = SnapCandidate {
        rect: Rect::from_points(20, 110, 605, 440),
        kind: SnapKind::Window,
    };
    st.snap_motion = SnapMotion::new(Some(target), 0);
    st.cursor = (290, 190);
    verify(&mut st, false);
    st.cursor = (310, 200);
    verify(&mut st, true);
    st.cursor = (50, 40);
    verify(&mut st, true);
    st.cursor = (55, 40);
    verify(&mut st, true);
    st.snap_motion = SnapMotion::new(None, 0);
    verify(&mut st, false);
}

#[test]
fn drag_resize_move_and_cancel_restore_the_correct_shade() {
    let mut st = overlay();
    st.drag = Drag::Creating(100, 90);
    st.sel = Some(Rect::from_points(100, 90, 190, 220));
    verify(&mut st, false);
    for pos in [(580, 410), (6, 8), (105, 95), (540, 360), (634, 478)] {
        st.cursor = pos;
        st.sel = Some(Rect::from_points(100, 90, pos.0, pos.1));
        verify(&mut st, true);
    }
    let r = st.sel.unwrap();
    st.drag = Drag::Resizing(0, r);
    st.cursor = (0, 0);
    st.sel = Some(Rect::from_points(0, 0, 634, 478));
    verify(&mut st, true);
    st.drag = Drag::Moving(0, 0, r);
    st.sel = Some(Rect::from_points(30, 60, 564, 448));
    verify(&mut st, true);
    st.drag = Drag::None;
    st.sel = None;
    verify(&mut st, false);
}

#[test]
fn translucent_shapes_restore_old_ink_and_respect_chrome() {
    let mut st = overlay();
    st.sel = Some(Rect::from_points(15, 15, 625, 440));
    st.ann_stack.push(Annotation::Rect {
        rect: Rect::from_points(70, 100, 240, 260),
        color: COLOR_PRESETS[1],
        thickness: 10,
        filled: true,
    });
    st.ann_stack.selected = None;
    st.rebuild_layout();
    st.drag = Drag::Annotating(96, 105);
    for (x, y, ellipse, partial) in [
        (230, 290, false, false),
        (360, 160, false, true),
        (335, 325, true, true),
        (309, 252, true, true),
        (16, 45, false, false),
    ] {
        let rect = Rect::from_points(96, 105, x, y);
        let color = COLOR_PRESETS[0];
        st.live_ann = Some(if ellipse {
            Annotation::Ellipse {
                rect,
                color,
                thickness: 20,
                filled: true,
            }
        } else {
            Annotation::Rect {
                rect,
                color,
                thickness: 4,
                filled: true,
            }
        });
        verify(&mut st, partial);
    }
}

#[test]
fn ordinary_motion_invalidates_only_a_small_fraction_of_a_1440p_screen() {
    let frame = |x| Frame {
        layer: Layer::Selection(Rect::from_points(100, 90, x, 1100)),
        pointer: Some((x, 1100)),
    };
    let mut clips = Vec::new();
    frame(1910).changes(frame(1920), 2560, 1440, &mut clips);
    let pixels: i32 = clips.iter().map(|r| r.w * r.h).sum();
    assert!(pixels > 0 && pixels < 2560 * 1440 / 8, "updated {pixels} pixels");
}

#[test]
fn wheel_tip_expiry_drops_the_old_layer_and_fresh_motion_is_partial_again() {
    let mut st = overlay();
    st.snap_motion = SnapMotion::new(None, 0);
    verify(&mut st, false);
    st.wheel_hud = Some((
        "4 px".into(),
        std::time::Instant::now() + std::time::Duration::from_secs(60),
    ));
    verify(&mut st, false);
    st.wheel_hud.as_mut().unwrap().1 = std::time::Instant::now();
    verify(&mut st, false);
    assert!(st.wheel_hud.is_none());
    st.cursor = (388, 213);
    verify(&mut st, true);
}
