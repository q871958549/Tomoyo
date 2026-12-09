use super::*;

fn textured_page(w: u32, total_h: u32) -> Vec<u8> {
    let mut out = vec![0u8; (w * total_h * 4) as usize];
    for y in 0..total_h {
        for x in 0..w {
            let i = ((y * w + x) * 4) as usize;
            let band = ((y / 7) * 37 + (x / 11) * 19 + (y % 5) * 13) & 0xFF;
            out[i] = band as u8;
            out[i + 1] = ((band * 3 + y) & 0xFF) as u8;
            out[i + 2] = ((255 - band + x) & 0xFF) as u8;
            out[i + 3] = 255;
        }
    }
    out
}

fn sparse_page(w: u32, total_h: u32) -> Vec<u8> {
    let mut out = vec![252u8; (w * total_h * 4) as usize];
    for row_idx in 0..(total_h / 24) {
        let y = row_idx * 24 + 8;
        let bar_w = 18 + ((row_idx * 29) % 24);
        let x_start = 24 + ((row_idx * 17) % (w - 90).max(20));
        for x in x_start..(x_start + bar_w).min(w - 8) {
            if (x + row_idx * 5) % 4 != 0 {
                let o = ((y * w + x) * 4) as usize;
                out[o] = 90;
                out[o + 1] = 95;
                out[o + 2] = 108;
            }
        }
    }
    out
}

fn slice_view(page: &[u8], w: u32, y_off: u32, vh: u32) -> Vec<u8> {
    let row = (w * 4) as usize;
    page[(y_off as usize) * row..((y_off + vh) as usize) * row].to_vec()
}

fn slice_h_view(page: &[u8], pw: u32, vw: u32, vh: u32, x_off: u32) -> Vec<u8> {
    let mut out = vec![255u8; (vw * vh * 4) as usize];
    for y in 0..vh {
        let s = ((y * pw + x_off) * 4) as usize;
        let d = (y * vw * 4) as usize;
        out[d..d + (vw as usize) * 4].copy_from_slice(&page[s..s + (vw as usize) * 4]);
    }
    out
}

#[test]
fn wayland_damage_driven_manual_scroll_stitches_single_notch_and_sparse_page() {
    let (w, vh) = (180, 140);
    let page = textured_page(w, 320);
    let f0 = slice_view(&page, w, 0, vh);
    let f1 = slice_view(&page, w, 24, vh);
    let reg = ScreenRect { x: 0, y: 0, w: 600, h: 720 };
    let hud = ScreenRect { x: 20, y: 740, w: 648, h: 44 };
    let mut sess = ScrollSession::new(ScrollAxis::Vertical, w, vh, f0.clone());
    let mut auto = AutoScrollState::new(ScrollAxis::Vertical, reg);

    // Single notch delivers 1 frame then PipeWire goes quiet (None).
    let (d1, a1) = drive_scroll_tick(&mut sess, &mut auto, Some(&f1), reg, hud, None, None);
    assert!(!d1 && a1 == AutoAction::None && sess.canvas.frames == 1);
    let (d2, a2) = drive_scroll_tick(&mut sess, &mut auto, None, reg, hud, None, None);
    assert!(d2 && a2 == AutoAction::None);
    assert_eq!(sess.canvas.frames, 2);
    assert_eq!(sess.canvas.height, vh + 24);
    assert!(sess.canvas.is_reverse_scroll(&f0, w, vh));

    // Sparse <1.5% changed text page also stitches on quiet tick.
    let sp = sparse_page(240, 600);
    let (sw, svh) = (240, 200);
    let sf0 = slice_view(&sp, sw, 0, svh);
    let sf1 = slice_view(&sp, sw, 48, svh);
    assert!(frame_changed_ratio(&sf0, &sf1, sw, svh) < 0.015);
    let mut ss = ScrollSession::new(ScrollAxis::Vertical, sw, svh, sf0);
    let mut sa = AutoScrollState::new(ScrollAxis::Vertical, reg);
    assert_eq!(drive_scroll_tick(&mut ss, &mut sa, Some(&sf1), reg, hud, None, None), (false, AutoAction::None));
    assert_eq!(drive_scroll_tick(&mut ss, &mut sa, None, reg, hud, None, None), (true, AutoAction::None));
    assert_eq!(ss.canvas.frames, 2);
    assert_eq!(ss.canvas.height, svh + 48);
}

#[test]
fn wayland_damage_driven_auto_scroll_completes_ten_steps_and_stops_at_bottom() {
    let (w, vh) = (180, 140);
    let page = textured_page(w, 900);
    let reg = ScreenRect { x: 100, y: 100, w: 600, h: 720 };
    let hud = ScreenRect { x: 120, y: 830, w: 648, h: 44 };
    let mut sess = ScrollSession::new(ScrollAxis::Vertical, w, vh, slice_view(&page, w, 0, vh));
    let mut auto = AutoScrollState::new(ScrollAxis::Vertical, reg);
    auto.enabled = true;

    for step in 1..=10u32 {
        let (_, act) = drive_scroll_tick(&mut sess, &mut auto, None, reg, hud, None, None);
        assert!(matches!(act, AutoAction::ScrollWheel { .. }), "step {step} should emit wheel");
        let frame = slice_view(&page, w, step * 52, vh);
        assert_eq!(drive_scroll_tick(&mut sess, &mut auto, Some(&frame), reg, hud, None, None), (false, AutoAction::None));
        assert_eq!(drive_scroll_tick(&mut sess, &mut auto, None, reg, hud, None, None), (false, AutoAction::None));
        let (dirty, act2) = drive_scroll_tick(&mut sess, &mut auto, None, reg, hud, None, None);
        assert!(dirty && act2 == AutoAction::None && auto.enabled);
    }
    assert_eq!(sess.canvas.frames, 11);
    assert_eq!(sess.canvas.height, vh + 520);

    for miss in 1..=5 {
        let (_, act) = drive_scroll_tick(&mut sess, &mut auto, None, reg, hud, None, None);
        assert!(matches!(act, AutoAction::ScrollWheel { .. }));
        assert_eq!(drive_scroll_tick(&mut sess, &mut auto, None, reg, hud, None, None), (false, AutoAction::None));
        let (_, end_act) = drive_scroll_tick(&mut sess, &mut auto, None, reg, hud, None, None);
        if miss == 4 {
            assert_eq!(end_act, AutoAction::ScrollKey { axis: ScrollAxis::Vertical });
        } else if miss == 5 {
            assert_eq!(end_act, AutoAction::Stop("已滚到底部 · 可复制"));
            assert!(!auto.enabled);
        } else {
            assert_eq!(end_act, AutoAction::None);
        }
    }
}

#[test]
fn continuous_x11_auto_scroll_completes_ten_steps_without_step5_abort() {
    let (w, vh) = (180, 140);
    let page = textured_page(w, 900);
    let reg = ScreenRect { x: 100, y: 100, w: 600, h: 720 };
    let hud = ScreenRect { x: 120, y: 830, w: 648, h: 44 };
    let mut sess = ScrollSession::new(ScrollAxis::Vertical, w, vh, slice_view(&page, w, 0, vh));
    let mut auto = AutoScrollState::new(ScrollAxis::Vertical, reg);
    auto.enabled = true;

    for step in 1..=10u32 {
        let cur = slice_view(&page, w, (step - 1) * 52, vh);
        let (_, act) = drive_scroll_tick(&mut sess, &mut auto, Some(&cur), reg, hud, None, Some((400, 500)));
        assert!(matches!(act, AutoAction::ScrollWheel { .. }));
        let mid = slice_view(&page, w, (step - 1) * 52 + 24, vh);
        let fin = slice_view(&page, w, step * 52, vh);
        // Simulate continuous X11 polling during animation + settle: must not prematurely stitch before settle.
        assert_eq!(drive_scroll_tick(&mut sess, &mut auto, Some(&mid), reg, hud, None, Some((400, 500))), (false, AutoAction::None));
        assert_eq!(drive_scroll_tick(&mut sess, &mut auto, Some(&fin), reg, hud, None, Some((400, 500))), (false, AutoAction::None));
        assert_eq!(drive_scroll_tick(&mut sess, &mut auto, Some(&fin), reg, hud, None, Some((400, 500))), (false, AutoAction::None));
        let (dirty, res) = drive_scroll_tick(&mut sess, &mut auto, Some(&fin), reg, hud, None, Some((400, 500)));
        assert!(dirty && res == AutoAction::None && auto.enabled, "aborted early at step {step}");
    }
    assert_eq!(sess.canvas.frames, 11);
    assert_eq!(sess.canvas.height, vh + 520);

    // Mouse movement stops auto-scroll cleanly.
    let (_, stop) = drive_scroll_tick(&mut sess, &mut auto, None, reg, hud, None, Some((900, 900)));
    assert_eq!(stop, AutoAction::Stop("移动鼠标已暂停自动滚动"));
}

#[test]
fn axis_toggle_and_viewport_dims_stay_consistent_after_stitching() {
    let (w, vh) = (180, 140);
    let vpage = textured_page(w, 400);
    let reg = ScreenRect { x: 0, y: 0, w: 600, h: 720 };
    let hud = ScreenRect { x: 20, y: 740, w: 648, h: 44 };
    let mut sess = ScrollSession::new(ScrollAxis::Vertical, w, vh, slice_view(&vpage, w, 0, vh));
    let mut auto = AutoScrollState::new(ScrollAxis::Vertical, reg);

    for step in 1..=3u32 {
        let f = slice_view(&vpage, w, step * 48, vh);
        drive_scroll_tick(&mut sess, &mut auto, Some(&f), reg, hud, None, None);
        drive_scroll_tick(&mut sess, &mut auto, None, reg, hud, None, None);
    }
    assert_eq!((sess.frame_w, sess.frame_h), (w, vh));
    assert_eq!(sess.canvas.height, vh + 144);

    let hpage = textured_page(480, vh);
    let hf0 = slice_h_view(&hpage, 480, w, vh, 0);
    sess.toggle_axis_current(hf0);
    assert_eq!(sess.canvas.axis, ScrollAxis::Horizontal);
    assert_eq!((sess.canvas.width, sess.canvas.height), (w, vh));
    assert_eq!(sess.canvas.bgra.len(), (sess.frame_w * sess.frame_h * 4) as usize);

    let hf1 = slice_h_view(&hpage, 480, w, vh, 56);
    drive_scroll_tick(&mut sess, &mut auto, Some(&hf1), reg, hud, None, None);
    let (dirty, _) = drive_scroll_tick(&mut sess, &mut auto, None, reg, hud, None, None);
    assert!(dirty);
    assert_eq!(sess.canvas.frames, 2);
    assert_eq!(sess.canvas.width, w + 56);
}
