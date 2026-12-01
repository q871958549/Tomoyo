use super::*;

fn paint_card(bgra: &mut [u8], sw: i32, r: ScreenRect, fill: [u8; 3], border: [u8; 3]) {
    for y in r.y..r.bottom() {
        for x in r.x..r.right() {
            let is_b = x == r.x || x == r.right() - 1 || y == r.y || y == r.bottom() - 1;
            let c = if is_b { border } else { fill };
            let off = ((y * sw + x) * 4) as usize;
            bgra[off..off + 4].copy_from_slice(&[c[2], c[1], c[0], 255]);
        }
    }
}

fn fixture_scene() -> (DesktopSnapshot, SnapContext, ScreenRect, ScreenRect, ScreenRect) {
    let (sw, sh) = (960, 640);
    let mut bgra = vec![0x20u8; (sw * sh * 4) as usize];
    for px in bgra.as_chunks_mut::<4>().0 {
        px[3] = 255;
    }
    let card_a = ScreenRect { x: 60, y: 80, w: 220, h: 180 };
    let card_b = ScreenRect { x: 300, y: 120, w: 280, h: 200 };
    paint_card(&mut bgra, sw, card_a, [0x3E, 0x46, 0x56], [0x3E, 0x46, 0x56]);
    paint_card(&mut bgra, sw, card_b, [0x3C, 0x4A, 0x5A], [0x3C, 0x4A, 0x5A]);
    let win = ScreenRect { x: 0, y: 0, w: sw, h: sh };
    let ctx = SnapContext::new(vec![win], vec![win], sw, sh);
    (DesktopSnapshot { origin_x: 0, origin_y: 0, width: sw, height: sh, bgra }, ctx, card_a, card_b, win)
}

#[test]
fn fast_swipe_freezes_target_until_dwell_settles() {
    let (snap, mut ctx, card_a, card_b, _) = fixture_scene();
    let init = ctx.hover_at(&snap, 160, 160);
    let mut mot = SnapMotion::new(init, 0);
    assert_eq!(mot.target().unwrap().rect, card_a);
    let _ = mot.on_pointer_move(&mut ctx, &snap, 160, 160, false, 0);

    // Large jump (> 42px) in 10ms triggers fast swipe freeze + dwell timer.
    let tick = mot.on_pointer_move(&mut ctx, &snap, 440, 220, false, 10);
    assert!(mot.fast_moving);
    assert_eq!(mot.target().unwrap().rect, card_a);
    assert!(tick.next_timer_ms.is_some());

    // Before dwell deadline (68ms), still frozen on previous target.
    let _ = mot.on_timer(&mut ctx, &snap, 50);
    assert_eq!(mot.target().unwrap().rect, card_a);

    // Once dwell expires (>= 68ms), locks cleanly onto card_b.
    let done = mot.on_timer(&mut ctx, &snap, 72);
    assert!(done.needs_redraw);
    assert!(!mot.fast_moving);
    assert_eq!(mot.target().unwrap().rect, card_b);
}

#[test]
fn panel_to_window_fallback_holds_briefly_and_skips_flash_on_reentry() {
    let (snap, mut ctx, card_a, card_b, win) = fixture_scene();
    let init = ctx.hover_at(&snap, 170, 180);
    let mut mot = SnapMotion::new(init, 0);
    assert_eq!(mot.target().unwrap().rect, card_a);
    let _ = mot.on_pointer_move(&mut ctx, &snap, 205, 180, false, 90);
    let _ = mot.on_pointer_move(&mut ctx, &snap, 240, 180, false, 180);
    let _ = mot.on_pointer_move(&mut ctx, &snap, 275, 180, false, 270);
    assert_eq!(mot.target().unwrap().rect, card_a);

    // Slow drift out of card_a into 20px gap -> holds card_a instead of flashing full `win`.
    let gap_tick = mot.on_pointer_move(&mut ctx, &snap, 290, 180, false, 330);
    assert_eq!(mot.target().unwrap().rect, card_a);
    assert!(gap_tick.next_timer_ms.is_some());

    // Move slowly onto card_b before fallback hold expires -> switches straight to card_b without `win` flash.
    let _ = mot.on_pointer_move(&mut ctx, &snap, 328, 180, false, 385);
    assert_ne!(mot.target().unwrap().rect, win);
    let _ = mot.on_pointer_move(&mut ctx, &snap, 366, 180, false, 440);
    assert_eq!(mot.target().unwrap().rect, card_b);

    // Drift back slowly to gap and let hold timer expire -> falls back cleanly to `win`.
    let _ = mot.on_pointer_move(&mut ctx, &snap, 328, 180, false, 510);
    let _ = mot.on_pointer_move(&mut ctx, &snap, 290, 180, false, 580);
    assert_eq!(mot.target().unwrap().rect, card_b);
    let _ = mot.on_timer(&mut ctx, &snap, 710);
    assert_eq!(mot.target().unwrap().rect, win);
}

#[test]
fn visual_rect_glides_smoothly_and_stops_timer_when_settled() {
    let (snap, mut ctx, card_a, card_b, _) = fixture_scene();
    let mut mot = SnapMotion::new(ctx.hover_at(&snap, 160, 160), 0);
    let _ = mot.on_pointer_move(&mut ctx, &snap, 440, 220, false, 150);
    assert_eq!(mot.target().unwrap().rect, card_b);
    let mid = mot.visual_rect().unwrap();
    assert!(mid.x > card_a.x && mid.x < card_b.x);

    let mut t = 166;
    let mut last = SnapTickRequest::default();
    for _ in 0..24 {
        last = mot.on_timer(&mut ctx, &snap, t);
        if last.next_timer_ms.is_none() {
            break;
        }
        t += 16;
    }
    assert!(last.next_timer_ms.is_none());
    assert_eq!(mot.visual_rect().unwrap(), card_b);
}

#[test]
fn alt_bypass_hides_snap_and_restores_on_release() {
    let (snap, mut ctx, card_a, _, _) = fixture_scene();
    let mut mot = SnapMotion::new(ctx.hover_at(&snap, 160, 160), 0);
    let t1 = mot.on_alt_changed(&mut ctx, &snap, 160, 160, true, 50);
    assert!(t1.needs_redraw);
    assert!(t1.next_timer_ms.is_none());
    assert!(mot.target().is_none());
    assert!(mot.visual_rect().is_none());

    let t2 = mot.on_alt_changed(&mut ctx, &snap, 160, 160, false, 90);
    assert!(t2.needs_redraw);
    assert_eq!(mot.target().unwrap().rect, card_a);
    assert_eq!(mot.visual_rect().unwrap(), card_a);
}
