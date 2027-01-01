use super::*;

#[test]
fn partial_char_drag_word_line_tsv_and_pill_work() {
    let val = serde_json::json!({
        "text": "订单 PL-202612230001 金额\nColA ColB",
        "boxes": [
            { "x0": 0, "y0": 10, "x1": 230, "y1": 30, "text": "订单 PL-202612230001 金额", "line_idx": 0 },
            { "x0": 10, "y0": 50, "x1": 60, "y1": 70, "text": "ColA", "line_idx": 1 },
            { "x0": 120, "y0": 50, "x1": 170, "y1": 70, "text": "ColB", "line_idx": 1 }
        ]
    });
    let mut ov = parse_ocr_boxes_json(&val);
    assert!(!ov.active, "OCR boxes load silently in drag-first mode");
    assert_eq!(ov.boxes[0].char_xs.len(), "订单 PL-202612230001 金额".chars().count());

    assert!(ov.select_word_at(85, 20));
    assert_eq!(ov.extract_selected_text(), Some(("PL-202612230001".into(), false)));
    assert!(ov.action_pill_rects(300, 120, 1.0, 0.0, 0.0).is_some());

    ov.clear_selection();
    let (lx, _) = ov.char_px_bounds(0, 0);
    let (_, rx) = ov.char_px_bounds(0, 1);
    ov.begin_drag(lx as i32 + 1, 20);
    ov.update_drag(rx as i32 - 1, 20);
    assert_eq!(ov.extract_selected_text(), Some(("订单".into(), false)));

    assert!(ov.select_line_at(20, 60));
    assert_eq!(ov.extract_selected_text(), Some(("ColA\tColB".into(), true)));

    ov.clear_selection();
    ov.begin_drag(0, 40);
    ov.update_drag(180, 80);
    assert_eq!(ov.extract_selected_text(), Some(("ColA\tColB".into(), true)));
    let mut buf = vec![0u8; 200 * 100 * 4];
    paint_ocr_overlay_f32(&mut buf, 200, 100, 1.0, 0.0, 0.0, &ov, None);
    assert!(buf.iter().any(|&v| v != 0), "marquee rect must paint even when !overlay.active");
    ov.end_drag();
}

#[test]
fn spike_expansion_midpoint_pick_gutter_guard_and_pill_avoidance() {
    let spike_json = serde_json::json!({
        "text": "缩放与拖拽防抖\n单字级原位选字\n已修复",
        "boxes": [
            {
                "x0": 19, "y0": 66, "x1": 125, "y1": 86, "text": "缩放与拖拽防抖", "line_idx": 0,
                "cx": [[0.091,0.121],[0.212,0.242],[0.333,0.364],[0.455,0.485],[0.576,0.606],[0.727,0.758],[0.848,0.879]]
            },
            { "x0": 19, "y0": 92, "x1": 125, "y1": 112, "text": "单字级原位选字", "line_idx": 1 },
            {
                "x0": 185, "y0": 66, "x1": 258, "y1": 86, "text": "已修复", "line_idx": 0,
                "cx": [[0.429,0.476],[0.619,0.667],[0.762,0.810]]
            }
        ]
    });
    let mut ov = parse_ocr_boxes_json(&spike_json);
    let (gl, gr) = ov.glyph_px_bounds(0);
    assert!(gl < 26.0 && gr > 114.0, "spike fallback expands glyphs: {gl}..{gr}");
    // Right half of char 0 stays on char 0 via midpoint picking
    let (c0l, c0r) = ov.char_px_bounds(0, 0);
    assert_eq!(ov.char_at_x(0, (c0l + (c0r - c0l) * 0.85) as i32), 0);
    // Leading checkbox icon before "已修复" must not be hit
    assert_eq!(ov.hit_box_at(192, 76), None);
    // Dragging into wide gutter between col 1 (x1=125) and col 2 (x0~212) stays on col 1
    ov.begin_drag(30, 76);
    ov.update_drag(168, 76);
    assert_eq!(ov.extract_selected_text(), Some(("缩放与拖拽防抖".into(), false)));
    ov.end_drag();
    // Pill avoids crowded row 2 directly below row 1
    let (pill, _, _) = ov.action_pill_rects(320, 180, 1.0, 0.0, 0.0).unwrap();
    let row2 = ScreenRect { x: 19, y: 92, w: 106, h: 20 };
    let overlap = (pill.right().min(row2.right()) - pill.x.max(row2.x)).max(0) * (pill.bottom().min(row2.bottom()) - pill.y.max(row2.y)).max(0);
    assert_eq!(overlap, 0, "pill should avoid row 2: {pill:?}");
}
