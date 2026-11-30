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

#[test]
fn detects_card_inside_maximized_window_and_cycles_layers() {
    let (sw, sh) = (800, 600);
    let mut bgra = vec![0x20u8; (sw * sh * 4) as usize];
    for px in bgra.as_chunks_mut::<4>().0 {
        px[3] = 255;
    }
    let card = ScreenRect { x: 180, y: 120, w: 260, h: 180 };
    paint_card(&mut bgra, sw, card, [0x38, 0x3E, 0x4C], [0x68, 0x72, 0x86]);
    let snap = DesktopSnapshot { origin_x: 0, origin_y: 0, width: sw, height: sh, bgra };
    let max_win = ScreenRect { x: 0, y: 20, w: 800, h: 580 };
    let mut ctx = SnapContext::new(vec![max_win], vec![ScreenRect { x: 0, y: 0, w: 800, h: 600 }], sw, sh);

    let first = ctx.hover_at(&snap, 300, 200).expect("panel candidate");
    assert_eq!(first.kind, SnapKind::Panel);
    assert!((first.rect.x - card.x).abs() <= 2 && (first.rect.y - card.y).abs() <= 2);
    assert!((first.rect.w - card.w).abs() <= 4 && (first.rect.h - card.h).abs() <= 4);

    let mut noisy = snap.clone();
    paint_card(&mut noisy.bgra, sw, ScreenRect { x: 250, y: 170, w: 72, h: 36 }, [0xF0, 0xF2, 0xF8], [0xFF, 0xFF, 0xFF]);
    assert_eq!(ctx.hover_at(&noisy, 286, 188).expect("panel stays locked").rect, first.rect);
    assert_eq!(ctx.hover_at(&noisy, card.x - 4, 200).expect("border hysteresis holds").rect, first.rect);

    let second = ctx.cycle_next(&snap, 286, 188).expect("pane/window candidate");
    assert_eq!(second.kind, SnapKind::Window);
    assert_eq!(second.rect, max_win);
    assert_eq!(ctx.hover_at(&noisy, 300, 195).expect("tab cycle holds").kind, SnapKind::Window);
}

#[test]
fn detects_dark_ide_sidebar_and_ignores_text_rows() {
    let (sw, sh) = (900, 640);
    let mut bgra = vec![0u8; (sw * sh * 4) as usize];
    for y in 0..sh {
        for x in 0..sw {
            let off = ((y * sw + x) * 4) as usize;
            let c = if x < 220 || y < 56 { [0x15u8, 0x14, 0x14] } else { [0x08u8, 0x07, 0x07] };
            bgra[off..off + 4].copy_from_slice(&[c[0], c[1], c[2], 255]);
        }
    }
    // Paint noisy text lines inside sidebar (x=24..180, every 24px vertically)
    for row in (90..560).step_by(24) {
        for x in (24..176).step_by(4) {
            let off = ((row * sw + x) * 4) as usize;
            bgra[off..off + 4].copy_from_slice(&[0xD0, 0xD0, 0xD4, 255]);
        }
    }
    let snap = DesktopSnapshot { origin_x: 0, origin_y: 0, width: sw, height: sh, bgra };
    let max_win = ScreenRect { x: 0, y: 0, w: sw, h: sh };
    let mut ctx = SnapContext::new(vec![max_win], vec![max_win], sw, sh);

    let side = ctx.hover_at(&snap, 110, 240).expect("sidebar pane");
    assert!(matches!(side.kind, SnapKind::Pane | SnapKind::Panel));
    assert!(side.rect.x.abs() <= 2 && (side.rect.right() - 220).abs() <= 2);
    assert!(side.rect.y.abs() <= 2 && (side.rect.bottom() - sh).abs() <= 2);

    let main = ctx.hover_at(&snap, 500, 300).expect("main pane");
    assert!(matches!(main.kind, SnapKind::Pane | SnapKind::Panel));
    assert!((main.rect.x - 220).abs() <= 2 && (main.rect.y - 56).abs() <= 2);
    assert!((main.rect.right() - sw).abs() <= 2 && (main.rect.bottom() - sh).abs() <= 2);

    let mut fs_ctx = SnapContext::with_fullscreen(vec![max_win], vec![max_win], vec![max_win], sw, sh);
    let fs_hit = fs_ctx.hover_at(&snap, 110, 240).expect("fullscreen window");
    assert_eq!(fs_hit.rect, max_win);
    assert_eq!(fs_ctx.cycle_count, 1);
}
