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
    assert_eq!(cv.push_frame(&f1, 304, 220), StitchOutcome::Appended { delta_px: 72 });
    assert_eq!(cv.push_frame(&f2, 304, 220), StitchOutcome::Appended { delta_px: 72 });
    assert_eq!(cv.push_frame(&f2, 304, 220), StitchOutcome::Unchanged);
    assert_eq!(cv.height, 364);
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
}

#[test]
fn stitches_sparse_white_document_with_wide_margins_and_paragraph_gaps() {
    let (w, total_h, vh) = (320u32, 900u32, 300u32);
    let mut doc = vec![255u8; (w * total_h * 4) as usize];
    // Wide 80px blank top/bottom margins + paragraph breaks in a 98%-white document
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
    // 65% viewport scroll jump (156px out of 240px)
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
