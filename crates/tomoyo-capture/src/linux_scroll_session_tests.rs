use super::*;

fn clock() -> impl FnMut() -> Instant {
    let mut now = Instant::now();
    move || {
        now += Duration::from_millis(45);
        now
    }
}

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
    let mut tick = clock();
    let (w, vh) = (180, 140);
    let page = textured_page(w, 320);
    let f0 = slice_view(&page, w, 0, vh);
    let f1 = slice_view(&page, w, 24, vh);
    let reg = ScreenRect { x: 0, y: 0, w: 600, h: 720 };
    let hud = ScreenRect { x: 20, y: 740, w: 648, h: 44 };
    let mut sess = ScrollSession::new(ScrollAxis::Vertical, w, vh, f0.clone());
    let mut auto = AutoScrollState::new(ScrollAxis::Vertical, reg);

    // Single notch delivers 1 frame then PipeWire goes quiet (None).
    let (d1, a1) = drive_scroll_tick(tick(), &mut sess, &mut auto, Some(&f1), reg, hud, None, None);
    assert!(!d1 && a1 == AutoAction::None && sess.canvas.frames == 1);
    let (d2, a2) = drive_scroll_tick(tick(), &mut sess, &mut auto, None, reg, hud, None, None);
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
    assert_eq!(drive_scroll_tick(tick(), &mut ss, &mut sa, Some(&sf1), reg, hud, None, None), (false, AutoAction::None));
    assert_eq!(drive_scroll_tick(tick(), &mut ss, &mut sa, None, reg, hud, None, None), (true, AutoAction::None));
    assert_eq!(ss.canvas.frames, 2);
    assert_eq!(ss.canvas.height, svh + 48);
}

#[test]
fn wayland_damage_driven_auto_scroll_completes_ten_steps_and_stops_at_bottom() {
    let mut tick = clock();
    let (w, vh) = (180, 140);
    let page = textured_page(w, 900);
    let reg = ScreenRect { x: 100, y: 100, w: 600, h: 720 };
    let hud = ScreenRect { x: 120, y: 830, w: 648, h: 44 };
    let mut sess = ScrollSession::new(ScrollAxis::Vertical, w, vh, slice_view(&page, w, 0, vh));
    let mut auto = AutoScrollState::new(ScrollAxis::Vertical, reg);
    auto.enabled = true;

    for step in 1..=10u32 {
        let (_, act) = drive_scroll_tick(tick(), &mut sess, &mut auto, None, reg, hud, None, None);
        assert!(matches!(act, AutoAction::ScrollWheel { .. }), "step {step} should emit wheel");
        let frame = slice_view(&page, w, step * 52, vh);
        assert_eq!(drive_scroll_tick(tick(), &mut sess, &mut auto, Some(&frame), reg, hud, None, None), (false, AutoAction::None));
        assert_eq!(drive_scroll_tick(tick(), &mut sess, &mut auto, None, reg, hud, None, None), (false, AutoAction::None));
        let (dirty, act2) = drive_scroll_tick(tick(), &mut sess, &mut auto, None, reg, hud, None, None);
        assert!(dirty && act2 == AutoAction::None && auto.enabled);
    }
    assert_eq!(sess.canvas.frames, 11);
    assert_eq!(sess.canvas.height, vh + 520);

    for miss in 1..=5 {
        if miss != 5 {
            let (_, act) = drive_scroll_tick(tick(), &mut sess, &mut auto, None, reg, hud, None, None);
            assert!(matches!(act, AutoAction::ScrollWheel { .. }));
        }
        // The fallback key is an input too. Give it its own response window.
        for _ in 0..7 {
            assert_eq!(drive_scroll_tick(tick(), &mut sess, &mut auto, None, reg, hud, None, None), (false, AutoAction::None));
        }
        let (_, end_act) = drive_scroll_tick(tick(), &mut sess, &mut auto, None, reg, hud, None, None);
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
    let mut tick = clock();
    let (w, vh) = (180, 140);
    let page = textured_page(w, 900);
    let reg = ScreenRect { x: 100, y: 100, w: 600, h: 720 };
    let hud = ScreenRect { x: 120, y: 830, w: 648, h: 44 };
    let mut sess = ScrollSession::new(ScrollAxis::Vertical, w, vh, slice_view(&page, w, 0, vh));
    let mut auto = AutoScrollState::new(ScrollAxis::Vertical, reg);
    auto.enabled = true;

    for step in 1..=10u32 {
        let cur = slice_view(&page, w, (step - 1) * 52, vh);
        let (_, act) = drive_scroll_tick(tick(), &mut sess, &mut auto, Some(&cur), reg, hud, None, Some((400, 500)));
        assert!(matches!(act, AutoAction::ScrollWheel { .. }));
        let mid = slice_view(&page, w, (step - 1) * 52 + 24, vh);
        let fin = slice_view(&page, w, step * 52, vh);
        // Simulate continuous X11 polling during animation + settle: must not prematurely stitch before settle.
        assert_eq!(drive_scroll_tick(tick(), &mut sess, &mut auto, Some(&mid), reg, hud, None, Some((400, 500))), (false, AutoAction::None));
        assert_eq!(drive_scroll_tick(tick(), &mut sess, &mut auto, Some(&fin), reg, hud, None, Some((400, 500))), (false, AutoAction::None));
        assert_eq!(drive_scroll_tick(tick(), &mut sess, &mut auto, Some(&fin), reg, hud, None, Some((400, 500))), (false, AutoAction::None));
        let (dirty, res) = drive_scroll_tick(tick(), &mut sess, &mut auto, Some(&fin), reg, hud, None, Some((400, 500)));
        assert!(dirty && res == AutoAction::None && auto.enabled, "aborted early at step {step}");
    }
    assert_eq!(sess.canvas.frames, 11);
    assert_eq!(sess.canvas.height, vh + 520);

    // Mouse movement stops auto-scroll cleanly.
    let (_, stop) = drive_scroll_tick(tick(), &mut sess, &mut auto, None, reg, hud, None, Some((900, 900)));
    assert_eq!(stop, AutoAction::Stop("移动鼠标已暂停自动滚动"));
}

#[test]
fn axis_toggle_and_viewport_dims_stay_consistent_after_stitching() {
    let mut tick = clock();
    let (w, vh) = (180, 140);
    let vpage = textured_page(w, 400);
    let reg = ScreenRect { x: 0, y: 0, w: 600, h: 720 };
    let hud = ScreenRect { x: 20, y: 740, w: 648, h: 44 };
    let mut sess = ScrollSession::new(ScrollAxis::Vertical, w, vh, slice_view(&vpage, w, 0, vh));
    let mut auto = AutoScrollState::new(ScrollAxis::Vertical, reg);

    for step in 1..=3u32 {
        let f = slice_view(&vpage, w, step * 48, vh);
        drive_scroll_tick(tick(), &mut sess, &mut auto, Some(&f), reg, hud, None, None);
        drive_scroll_tick(tick(), &mut sess, &mut auto, None, reg, hud, None, None);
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
    drive_scroll_tick(tick(), &mut sess, &mut auto, Some(&hf1), reg, hud, None, None);
    let (dirty, _) = drive_scroll_tick(tick(), &mut sess, &mut auto, None, reg, hud, None, None);
    assert!(dirty);
    assert_eq!(sess.canvas.frames, 2);
    assert_eq!(sess.canvas.width, w + 56);
}

#[test]
fn same_hover_is_consumed_once_across_timeouts_and_duplicate_frames() {
    let (w, h) = (924, 668);
    let page = textured_page(w, h + 80);
    let mut hover = slice_view(&page, w, 0, h);
    let mut s = ScrollSession::new(ScrollAxis::Vertical, w, h, hover.clone());
    for y in 80..98 {
        for x in 200..218 {
            let p = ((y * w + x) * 4) as usize;
            hover[p] = hover[p].wrapping_add(60);
        }
    }
    let mut tick = clock();
    assert!(s.observe(Some(&hover), tick()));
    for i in 0..25 {
        let now = tick();
        assert!(!s.observe((i % 2 == 0).then_some(hover.as_slice()), now));
        assert_eq!(s.manual(now), FrameFeed::Idle);
    }
    assert_eq!((s.attempts, s.consecutive_miss), (1, 0));
    assert!(s.alert_until.is_none());
    let scrolled = slice_view(&page, w, 80, h);
    s.observe(Some(&scrolled), tick());
    s.manual(tick());
    assert_eq!(s.canvas.height, h + 80);
    assert!(s.canvas.bgra == page);
    assert!(s.undo());
    assert!(!s.observe(Some(&scrolled), tick()));
    assert_eq!(s.manual(tick()), FrameFeed::Idle);
    assert_eq!(s.canvas.frames, 1);
}

#[test]
fn unrelated_page_does_not_refresh_warning_until_another_change() {
    let (w, h) = (180, 140);
    let mut s = ScrollSession::new(ScrollAxis::Vertical, w, h, textured_page(w, h));
    let bad = vec![255; (w * h * 4) as usize];
    let mut tick = clock();
    s.observe(Some(&bad), tick());
    assert!(matches!(s.manual(tick()), FrameFeed::Missed(_)));
    let deadline = s.alert_until.unwrap();
    for _ in 0..10 {
        s.observe(Some(&bad), tick());
        assert_eq!(s.manual(tick()), FrameFeed::Idle);
    }
    assert_eq!(s.alert_until, Some(deadline));
    assert_eq!(s.attempts, 1);
}

#[test]
fn manual_scroll_reconstructs_identical_pixels_at_different_refresh_rates() {
    let (w, h) = (180, 140);
    let page = textured_page(w, h + 100);
    for ms in [5, 16, 33, 45] {
        let mut s = ScrollSession::new(ScrollAxis::Vertical, w, h, slice_view(&page, w, 0, h));
        let start = Instant::now();
        for t in (ms..500).step_by(ms as usize).chain([500]) {
            let frame = slice_view(&page, w, t / 5, h);
            let now = start + Duration::from_millis(t.into());
            s.observe(Some(&frame), now);
            s.manual(now);
        }
        s.manual(start + Duration::from_millis(545));
        assert_eq!(s.canvas.height, h + 100, "frame interval {ms}ms");
        assert!(s.canvas.bgra == page, "seam or missing lines at {ms}ms");
        assert!(s.attempts <= 6);
    }
}

#[test]
fn automatic_scroll_waits_for_delayed_response_and_end_of_animation_at_200hz() {
    let (w, h) = (180, 140);
    let page = textured_page(w, h + 100);
    let region = ScreenRect { x: 0, y: 0, w: 180, h: 140 };
    let mut s = ScrollSession::new(ScrollAxis::Vertical, w, h, slice_view(&page, w, 0, h));
    let mut a = AutoScrollState::new(ScrollAxis::Vertical, region);
    a.enabled = true;
    let start = Instant::now();
    let mut step = |ms, f: Option<&[u8]>| drive_scroll_tick(start + Duration::from_millis(ms),
        &mut s, &mut a, f, region, ScreenRect::default(), None, None);
    assert!(matches!(step(0, None).1, AutoAction::ScrollWheel { .. }));
    for ms in (5..=150).step_by(5) { assert_eq!(step(ms, None), (false, AutoAction::None)); }
    for i in 1..=50 {
        let frame = slice_view(&page, w, i * 2, h);
        assert_eq!(step(150 + u64::from(i) * 5, Some(&frame)), (false, AutoAction::None));
    }
    assert_eq!(step(485, None), (false, AutoAction::None));
    assert_eq!(step(490, None), (true, AutoAction::None));
    assert_eq!((s.attempts, s.canvas.height), (1, h + 100));
    assert!(s.canvas.bgra == page);
}

#[test]
fn hover_does_not_end_the_response_window_or_trigger_a_second_wheel() {
    let (w, h) = (180, 140);
    let region = ScreenRect { x: 0, y: 0, w: 180, h: 140 };
    let page = textured_page(w, h + 50);
    let mut hover = slice_view(&page, w, 0, h);
    let mut s = ScrollSession::new(ScrollAxis::Vertical, w, h, hover.clone());
    hover[0..(w as usize * 4 * 8)].fill(255);
    let mut a = AutoScrollState::new(ScrollAxis::Vertical, region);
    a.enabled = true;
    let start = Instant::now();
    let mut step = |ms, frame: Option<&[u8]>| drive_scroll_tick(start + Duration::from_millis(ms),
        &mut s, &mut a, frame, region, ScreenRect::default(), None, None);
    assert!(matches!(step(0, None).1, AutoAction::ScrollWheel { .. }));
    assert_eq!(step(5, Some(&hover)), (false, AutoAction::None));
    assert_eq!(step(150, None), (false, AutoAction::None));
    assert_eq!(step(200, Some(&slice_view(&page, w, 50, h))), (false, AutoAction::None));
    assert_eq!(step(300, None), (true, AutoAction::None));
    assert_eq!(s.canvas.height, h + 50);
}

#[test]
fn continuously_animating_page_pauses_instead_of_stacking_inputs() {
    let (w, h) = (180, 140);
    let reg = ScreenRect { x: 0, y: 0, w: 180, h: 140 };
    let page = textured_page(w, h + 60);
    let mut s = ScrollSession::new(ScrollAxis::Vertical, w, h, slice_view(&page, w, 0, h));
    let mut a = AutoScrollState::new(ScrollAxis::Vertical, reg);
    a.enabled = true;
    let start = Instant::now();
    a.sent(start);
    for i in 1..=12 {
        let frame = slice_view(&page, w, i * 5, h);
        let now = start + Duration::from_millis(u64::from(i) * 50);
        let (_, action) = drive_scroll_tick(now, &mut s, &mut a, Some(&frame), reg, ScreenRect::default(), None, None);
        if i < 12 { assert_eq!(action, AutoAction::None); }
        else { assert!(matches!(action, AutoAction::Stop(_))); }
    }
    assert!(!a.enabled);
    assert!(s.canvas.bgra == page);
}

#[test]
fn failed_auto_step_pauses_before_next_wheel_and_manual_recovery_keeps_the_anchor() {
    let (w, h) = (180, 140);
    let region = ScreenRect { x: 0, y: 0, w: 180, h: 140 };
    let page = textured_page(w, h + 60);
    let mut s = ScrollSession::new(ScrollAxis::Vertical, w, h, slice_view(&page, w, 0, h));
    let mut a = AutoScrollState::new(ScrollAxis::Vertical, region);
    let start = Instant::now();
    a.enabled = true; a.sent(start);
    let jump = vec![255; (w * h * 4) as usize];
    let mut step = |ms, frame: Option<&[u8]>| drive_scroll_tick(start + Duration::from_millis(ms),
        &mut s, &mut a, frame, region, ScreenRect::default(), None, None);
    assert_eq!(step(20, Some(&jump)), (false, AutoAction::None));
    assert_eq!(step(120, None), (false, AutoAction::None));
    assert_eq!(step(300, None), (false, AutoAction::None));
    assert!(matches!(step(420, None), (true, AutoAction::Stop(_))));
    assert_eq!(step(490, None), (false, AutoAction::None));
    assert_eq!(step(530, Some(&slice_view(&page, w, 60, h))), (false, AutoAction::None));
    assert_eq!(step(580, None), (true, AutoAction::None));
    assert_eq!(s.attempts, 2);
    assert!(!a.enabled);
    assert!(s.canvas.bgra == page);
    assert!(s.alert_until.is_none());
}

#[test]
fn delayed_final_frame_recovers_without_an_extra_wheel() {
    let (w, h) = (180, 140);
    let region = ScreenRect { x: 0, y: 0, w: 180, h: 140 };
    let page = textured_page(w, h + 60);
    let mut s = ScrollSession::new(ScrollAxis::Vertical, w, h, slice_view(&page, w, 0, h));
    let mut a = AutoScrollState::new(ScrollAxis::Vertical, region);
    let start = Instant::now();
    a.enabled = true; a.sent(start);
    let mut step = |ms, frame: Option<&[u8]>| drive_scroll_tick(start + Duration::from_millis(ms),
        &mut s, &mut a, frame, region, ScreenRect::default(), None, None);
    assert_eq!(step(25, Some(&vec![255; (w * h * 4) as usize])), (false, AutoAction::None));
    assert_eq!(step(130, None), (false, AutoAction::None));
    assert_eq!(step(260, Some(&slice_view(&page, w, 60, h))), (false, AutoAction::None));
    assert_eq!(step(360, None), (true, AutoAction::None));
    assert!(a.enabled && s.alert_until.is_none());
    assert!(s.canvas.bgra == page);
}
