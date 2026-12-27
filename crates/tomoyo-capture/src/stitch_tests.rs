use super::*;

fn sparse_white_settings_doc(w: u32, h: u32) -> Vec<u8> {
    let mut buf = vec![252u8; (w * h * 4) as usize];
    for row_idx in 0..(h / 26) {
        let y = row_idx * 26 + 8;
        let bar_w = 40 + ((row_idx * 37) % (w - 80).max(20));
        let x_start = 16 + ((row_idx * 13) % 24);
        for dy in 0..3 {
            for x in x_start..(x_start + bar_w).min(w - 12) {
                if (x + row_idx * 7) % 5 != 0 {
                    let o = (((y + dy) * w + x) * 4) as usize;
                    buf[o] = 95; buf[o + 1] = 100; buf[o + 2] = 112;
                }
            }
        }
    }
    buf
}

fn compose_white_app(doc: &[u8], dw: u32, scroll_y: u32, vw: u32, vh: u32) -> Vec<u8> {
    let mut out = vec![255u8; (vw * vh * 4) as usize];
    let (hdr, ftr, side) = (24u32, 24u32, 64u32);
    for y in 0..hdr { for x in 0..vw { let o = ((y * vw + x) * 4) as usize; out[o] = 240; out[o + 1] = 242; out[o + 2] = 246; } }
    for y in (vh - ftr)..vh { for x in 0..vw { let o = ((y * vw + x) * 4) as usize; out[o] = 240; out[o + 1] = 242; out[o + 2] = 246; } }
    for y in hdr..(vh - ftr) {
        for x in 0..side {
            let o = ((y * vw + x) * 4) as usize;
            let nav = y < hdr + 60 && (y % 14 < 4) && x > 10 && x < side - 12;
            let c = if nav { 70 } else { 255 };
            out[o] = c; out[o + 1] = c; out[o + 2] = c;
        }
        let dy = scroll_y + (y - hdr);
        for x in 0..(vw - side) {
            let (so, doff) = (((dy * dw + x) * 4) as usize, ((y * vw + side + x) * 4) as usize);
            out[doff..doff + 4].copy_from_slice(&doc[so..so + 4]);
        }
    }
    out
}

fn crop_doc(doc: &[u8], dw: u32, y0: u32, vh: u32) -> Vec<u8> {
    let stride = (dw * 4) as usize;
    doc[(y0 as usize) * stride..((y0 + vh) as usize) * stride].to_vec()
}

#[test]
fn stitches_sparse_white_settings_window_with_fixed_sidebar_without_duplication() {
    let doc = sparse_white_settings_doc(240, 600);
    let f0 = compose_white_app(&doc, 240, 0, 304, 220);
    let f1 = compose_white_app(&doc, 240, 72, 304, 220);
    let f2 = compose_white_app(&doc, 240, 144, 304, 220);
    let mut cv = StitchCanvas::new(ScrollAxis::Vertical, 304, 220, f0);
    assert!(cv.is_light_content());
    assert_eq!(cv.push_frame(&f1, 304, 220), StitchOutcome::Appended { delta_px: 72 });
    assert_eq!(cv.push_frame(&f2, 304, 220), StitchOutcome::Appended { delta_px: 72 });
    assert_eq!(cv.push_frame(&f2, 304, 220), StitchOutcome::Unchanged);
    assert_eq!(cv.height, 364);
    assert_eq!(cv.added_extent(), 144);
    assert_eq!(cv.bgra[((230 * 304 + 20) * 4) as usize], 255);
}

#[test]
fn stitches_horizontal_scroll_accurately() {
    let doc = sparse_white_settings_doc(480, 180);
    let crop = |x0: u32| -> Vec<u8> {
        let mut out = vec![255u8; 200 * 180 * 4];
        for r in 0..180u32 {
            let (so, doff) = (((r * 480 + x0) * 4) as usize, (r * 200 * 4) as usize);
            out[doff..doff + 200 * 4].copy_from_slice(&doc[so..so + 200 * 4]);
        }
        out
    };
    let mut ch = StitchCanvas::new(ScrollAxis::Horizontal, 200, 180, crop(0));
    assert_eq!(ch.push_frame(&crop(64), 200, 180), StitchOutcome::Appended { delta_px: 64 });
    assert_eq!(ch.push_frame(&crop(128), 200, 180), StitchOutcome::Appended { delta_px: 64 });
    assert_eq!(ch.width, 328);
    assert_eq!(ch.added_extent(), 128);
}

#[test]
fn stitches_sparse_white_document_with_wide_margins_and_paragraph_gaps() {
    let (w, total_h, vh) = (320u32, 900u32, 300u32);
    let mut doc = vec![255u8; (w * total_h * 4) as usize];
    for idx in 0..24u32 {
        let y = 80 + idx * 28 + if idx >= 10 { 36 } else { 0 };
        if y + 2 >= total_h - 80 { break; }
        let bar_w = 60 + ((idx * 53) % 140);
        for dy in 0..2 {
            for x in 48..(48 + bar_w) {
                if (x + idx * 5) % 4 != 0 {
                    let o = (((y + dy) * w + x) * 4) as usize;
                    doc[o] = 64; doc[o + 1] = 68; doc[o + 2] = 76;
                }
            }
        }
    }
    let mut cv = StitchCanvas::new(ScrollAxis::Vertical, w, vh, crop_doc(&doc, w, 0, vh));
    assert_eq!(cv.push_frame(&crop_doc(&doc, w, 90, vh), w, vh), StitchOutcome::Appended { delta_px: 90 });
    assert_eq!(cv.act_y0, 0);
    assert_eq!(cv.act_y1, vh);
    assert_eq!(cv.push_frame(&crop_doc(&doc, w, 180, vh), w, vh), StitchOutcome::Appended { delta_px: 90 });
    assert_eq!(cv.height, 480);
}

#[test]
fn stitches_large_jump_and_repetitive_lines_accurately() {
    let (w, total_h, vh) = (280u32, 800u32, 240u32);
    let mut doc = vec![252u8; (w * total_h * 4) as usize];
    for row_idx in 0..32u32 {
        let y = 12 + row_idx * 22;
        if y + 3 >= total_h { break; }
        let bar_w = 50 + ((row_idx * 41) % 150);
        for dy in 0..2 {
            for x in 20..(20 + bar_w) {
                if (x * 3 + row_idx) % 4 != 0 {
                    let o = (((y + dy) * w + x) * 4) as usize;
                    doc[o] = 55; doc[o + 1] = 60; doc[o + 2] = 70;
                }
            }
        }
    }
    let mut cv = StitchCanvas::new(ScrollAxis::Vertical, w, vh, crop_doc(&doc, w, 0, vh));
    assert_eq!(cv.push_frame(&crop_doc(&doc, w, 156, vh), w, vh), StitchOutcome::Appended { delta_px: 156 });
    assert_eq!(cv.height, 396);
}

#[test]
fn ignores_static_frame_and_handles_cursor_blink_noise() {
    let (w, vh) = (280u32, 260u32);
    let doc = sparse_white_settings_doc(w, 600);
    let f0 = crop_doc(&doc, w, 0, vh);
    let mut f0_caret = f0.clone();
    for y in 40..64u32 {
        let o = ((y * w + 100) * 4) as usize;
        f0_caret[o] = 20; f0_caret[o + 1] = 20; f0_caret[o + 2] = 20;
    }
    let mut cv = StitchCanvas::new(ScrollAxis::Vertical, w, vh, f0.clone());
    assert_eq!(cv.push_frame(&f0, w, vh), StitchOutcome::Unchanged);
    assert_eq!(cv.push_frame(&f0_caret, w, vh), StitchOutcome::Unchanged);

    let mut f1_caret = crop_doc(&doc, w, 84, vh);
    for y in 70..92u32 {
        let o = ((y * w + 110) * 4) as usize;
        f1_caret[o] = 20; f1_caret[o + 1] = 20; f1_caret[o + 2] = 20;
    }
    assert_eq!(cv.push_frame(&f1_caret, w, vh), StitchOutcome::Appended { delta_px: 84 });
}

#[test]
fn stitches_horizontal_table_with_frozen_left_column_and_large_jump() {
    let doc = sparse_white_settings_doc(640, 200);
    let (vw, vh, frozen) = (260u32, 200u32, 56u32);
    let compose = |sx: u32| -> Vec<u8> {
        let mut out = vec![255u8; (vw * vh * 4) as usize];
        for y in 0..vh {
            for x in 0..frozen {
                let o = ((y * vw + x) * 4) as usize;
                let bar = (y % 24 < 3) && x > 8 && x < frozen - 10;
                let c = if bar { 72 } else { 244 };
                out[o] = c; out[o + 1] = c; out[o + 2] = c;
            }
            for x in frozen..vw {
                let (so, doff) = (((y * 640 + sx + (x - frozen)) * 4) as usize, ((y * vw + x) * 4) as usize);
                out[doff..doff + 4].copy_from_slice(&doc[so..so + 4]);
            }
        }
        out
    };
    let mut ch = StitchCanvas::new(ScrollAxis::Horizontal, vw, vh, compose(0));
    // 65% jump across scrollable width (~132px out of 204px)
    assert_eq!(ch.push_frame(&compose(132), vw, vh), StitchOutcome::Appended { delta_px: 132 });
    assert_eq!(ch.act_x0, frozen);
    assert_eq!(ch.width, vw + 132);
}

#[test]
fn undo_last_restores_vertical_and_horizontal_canvas_cleanly() {
    let doc = sparse_white_settings_doc(280, 600);
    let f0 = crop_doc(&doc, 280, 0, 240);
    let f1 = crop_doc(&doc, 280, 80, 240);
    let mut cv = StitchCanvas::new(ScrollAxis::Vertical, 280, 240, f0.clone());
    assert!(!cv.can_undo());
    assert_eq!(cv.push_frame(&f1, 280, 240), StitchOutcome::Appended { delta_px: 80 });
    assert!(cv.can_undo());
    assert!(cv.undo_last());
    assert!(!cv.can_undo());
    assert_eq!((cv.width, cv.height, cv.frames), (280, 240, 1));
    assert_eq!(cv.bgra, f0);
    assert_eq!(cv.added_extent(), 0);

    let hdoc = sparse_white_settings_doc(500, 160);
    let hcrop = |x0: u32| -> Vec<u8> {
        let mut out = vec![255u8; 200 * 160 * 4];
        for r in 0..160u32 {
            let (so, doff) = (((r * 500 + x0) * 4) as usize, (r * 200 * 4) as usize);
            out[doff..doff + 200 * 4].copy_from_slice(&hdoc[so..so + 200 * 4]);
        }
        out
    };
    let hf0 = hcrop(0);
    let mut ch = StitchCanvas::new(ScrollAxis::Horizontal, 200, 160, hf0.clone());
    assert_eq!(ch.push_frame(&hcrop(64), 200, 160), StitchOutcome::Appended { delta_px: 64 });
    assert!(ch.undo_last());
    assert_eq!((ch.width, ch.height, ch.frames), (200, 160, 1));
    assert_eq!(ch.bgra, hf0);
    assert_eq!(ch.added_extent(), 0);
}

fn fill_box(buf: &mut [u8], w: u32, x0: u32, y0: u32, x1: u32, y1: u32, c: u8) {
    for y in y0..y1 {
        for x in x0..x1 {
            let o = ((y * w + x) * 4) as usize;
            buf[o] = c; buf[o + 1] = c; buf[o + 2] = c;
        }
    }
}

#[test]
fn stitches_sparse_white_web_page_with_tall_sticky_header_and_material_shadow() {
    let (w, vh, hdr_h) = (800u32, 520u32, 160u32);
    let doc_h = 1100u32;
    let mut doc = vec![255u8; (w * doc_h * 4) as usize];
    for card_idx in 0..8u32 {
        let cy0 = card_idx * 124 + 16;
        let cy1 = cy0 + 104;
        fill_box(&mut doc, w, 200, cy0, 600, cy0 + 1, 224);
        fill_box(&mut doc, w, 200, cy1 - 1, 600, cy1, 224);
        let bar_w = 110 + ((card_idx * 37) % 140);
        fill_box(&mut doc, w, 224, cy0 + 22, 224 + bar_w, cy0 + 30, 56);
        fill_box(&mut doc, w, 224, cy0 + 48, 224 + ((card_idx * 53 + 70) % 180), cy0 + 54, 130);
    }
    let compose = |sy: u32, with_shadow: bool| -> Vec<u8> {
        let mut out = vec![255u8; (w * vh * 4) as usize];
        for r in hdr_h..vh {
            let sr = r - hdr_h + sy;
            out[((r * w) * 4) as usize..(((r + 1) * w) * 4) as usize]
                .copy_from_slice(&doc[((sr * w) * 4) as usize..(((sr + 1) * w) * 4) as usize]);
        }
        fill_box(&mut out, w, 0, 0, w, 40, 48); // browser bar
        fill_box(&mut out, w, 16, 62, 140, 88, 66); // far-left brand logo
        fill_box(&mut out, w, 660, 62, 780, 88, 120); // far-right alert badge
        fill_box(&mut out, w, 300, 128, 520, 138, 37); // sticky tabs underline
        if with_shadow {
            for r in hdr_h..(hdr_h + 8) {
                fill_box(&mut out, w, 0, r, w, r + 1, 236);
            }
        }
        fill_box(&mut out, w, 756, 476, 784, 504, 195); // floating help widget
        out
    };

    let mut cv = StitchCanvas::new(ScrollAxis::Vertical, w, vh, compose(0, false));
    assert_eq!(cv.push_frame(&compose(110, true), w, vh), StitchOutcome::Appended { delta_px: 110 });
    assert_eq!(cv.act_y0, hdr_h);
    assert_eq!(cv.push_frame(&compose(230, true), w, vh), StitchOutcome::Appended { delta_px: 120 });
    assert_eq!((cv.frames, cv.height), (3, vh + 230));
}

#[test]
fn stitches_delayed_sticky_sub_header_and_ignores_transient_hover_noise() {
    let (w, vh, base_hdr) = (600u32, 460u32, 70u32);
    let doc = sparse_white_settings_doc(w, 1000);
    let compose = |sy: u32, hdr_h: u32, hover: bool| -> Vec<u8> {
        let mut out = vec![255u8; (w * vh * 4) as usize];
        for r in base_hdr..vh {
            let sr = r - base_hdr + sy;
            out[((r * w) * 4) as usize..(((r + 1) * w) * 4) as usize]
                .copy_from_slice(&doc[((sr * w) * 4) as usize..(((sr + 1) * w) * 4) as usize]);
        }
        fill_box(&mut out, w, 14, 18, 180, 42, 60);
        if hdr_h > base_hdr { fill_box(&mut out, w, 160, base_hdr, 440, hdr_h, 90); }
        if hover { fill_box(&mut out, w, 40, 10, 120, 12, 160); }
        out
    };
    let mut cv = StitchCanvas::new(ScrollAxis::Vertical, w, vh, compose(0, base_hdr, false));
    assert_eq!(cv.push_frame(&compose(80, base_hdr, false), w, vh), StitchOutcome::Appended { delta_px: 80 });
    assert_eq!(cv.push_frame(&compose(176, 140, true), w, vh), StitchOutcome::Appended { delta_px: 96 });
    assert_eq!(cv.push_frame(&compose(280, 140, false), w, vh), StitchOutcome::Appended { delta_px: 104 });
    assert!(cv.act_y0 >= base_hdr);
    assert_eq!(cv.height, vh + 280);
}

#[test]
fn golden_five_step_undo_and_horizontal_panorama_determinism() {
    let doc = sparse_white_settings_doc(320, 900);
    let mut cv = StitchCanvas::new(ScrollAxis::Vertical, 320, 220, crop_doc(&doc, 320, 0, 220));
    for step in 1..=6u32 {
        assert_eq!(cv.push_frame(&crop_doc(&doc, 320, step * 72, 220), 320, 220), StitchOutcome::Appended { delta_px: 72 });
    }
    assert_eq!((cv.frames, cv.height), (7, 220 + 6 * 72));
    for _ in 0..5 { assert!(cv.undo_last()); }
    assert!(!cv.can_undo());
    assert_eq!((cv.frames, cv.height), (2, 292));
}

#[test]
fn smooth_scroll_final_pixels_never_round_up_to_four() {
    let (w, h) = (280, 240);
    let doc = sparse_white_settings_doc(w, 540);
    let mut canvas = StitchCanvas::new(ScrollAxis::Vertical, w, h, crop_doc(&doc, w, 0, h));
    let mut offset = 0;
    for delta in [71, 3, 84, 1, 92, 2] {
        offset += delta;
        assert_eq!(canvas.push_frame(&crop_doc(&doc, w, offset, h), w, h),
            StitchOutcome::Appended { delta_px: delta });
    }
    assert!(canvas.bgra == crop_doc(&doc, w, 0, h + offset));
}

#[test]
fn later_scroll_refreshes_lazy_pixels_and_undo_restores_the_placeholder() {
    let (w, h) = (320, 300);
    let doc = sparse_white_settings_doc(w, 620);
    let mut canvas = StitchCanvas::new(ScrollAxis::Vertical, w, h, crop_doc(&doc, w, 0, h));
    let mut pending = crop_doc(&doc, w, 96, h);
    fill_box(&mut pending, w, 45, h - 31, 99, h - 8, 203);
    assert_eq!(canvas.push_frame(&pending, w, h), StitchOutcome::Appended { delta_px: 96 });
    let first = canvas.bgra.clone();
    let loaded = crop_doc(&doc, w, 178, h);
    assert_eq!(canvas.push_frame(&loaded, w, h), StitchOutcome::Appended { delta_px: 82 });
    assert!(canvas.bgra == crop_doc(&doc, w, 0, h + 178));
    assert!(canvas.undo_last());
    assert!(canvas.bgra == first);
    assert!(canvas.prev_frame_slice() == pending);
    assert_eq!(canvas.push_frame(&loaded, w, h), StitchOutcome::Appended { delta_px: 82 });
    assert!(canvas.bgra == crop_doc(&doc, w, 0, h + 178));
}

#[test]
fn moving_hover_between_stacked_cards_cannot_append_a_duplicate() {
    let (w, h) = (320, 480);
    let cards = |hover: u32| {
        let mut page = vec![255; (w * h * 4) as usize];
        for n in 0..8 {
            let y = n * 60;
            if n == hover { fill_box(&mut page, w, 10, y, w, y + 60, 217); }
            fill_box(&mut page, w, 0, y, 10, y + 60, (n * 29) as u8);
            fill_box(&mut page, w, 34, y+12, 180, y+48, 255);
            fill_box(&mut page, w, 42, y+17, 140+n*4, y+23, 40);
            fill_box(&mut page, w, 42, y+32, 102+n*2, y+38, 80);
            fill_box(&mut page, w, 202, y+18, 266, y+42, (n * 29) as u8);
        }
        page
    };
    let mut canvas = StitchCanvas::new(ScrollAxis::Vertical, w, h, cards(2));
    assert_eq!(canvas.push_frame(&cards(3), w, h), StitchOutcome::Unchanged);
    assert_eq!((canvas.act_y0, canvas.act_y1), (0, h));
    assert!(canvas.bgra == cards(2));
    assert!(!canvas.can_undo());
}

#[test]
fn highlighted_repeated_cards_use_the_text_shift_instead_of_skipping_rows() {
    let (w, h) = (360, 480);
    let cards = |offset: u32| {
        let mut page = vec![255u8; (w * h * 4) as usize];
        let hover = (210 + offset) / 80;
        for row in 0..h {
            let (n, y) = ((row + offset) / 80, (row + offset) % 80);
            for x in 0..w {
                let c = if x < 6 || (230..299).contains(&x) && (23..56).contains(&y) {
                    ((n * 71 + 43) % 256) as u8
                } else if (19..206).contains(&x) && (13..67).contains(&y) {
                    if (x + y + n * 3) % 13 < 3 && y % 16 < 10 && x < 162 + n * 4 { 20 } else { 255 }
                } else if n == hover { 222 } else { 255 };
                let i = ((row * w + x) * 4) as usize;
                page[i..i + 3].fill(c);
            }
        }
        page
    };
    for delta_px in [42, 120, 180] {
        let mut canvas = StitchCanvas::new(ScrollAxis::Vertical, w, h, cards(0));
        let frame = cards(delta_px);
        assert_eq!(canvas.push_frame(&frame, w, h), StitchOutcome::Appended { delta_px });
        assert_eq!(canvas.height, h + delta_px);
        assert!(canvas.bgra[(w*h*4) as usize..] == frame[(w*(h-delta_px)*4) as usize..]);
    }
}
