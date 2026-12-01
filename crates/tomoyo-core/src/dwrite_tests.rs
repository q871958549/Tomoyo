use super::*;

#[test]
fn dwrite_natural_symmetric_renders_subpixel_cleartype_highlights_and_alpha_mask() {
    let f = create_dwrite_font("Microsoft YaHei UI", 16.0, 500).expect("dwrite factory & font");
    let (w, h) = (260i32, 48i32);
    let mut buf = vec![0xFFu8; (w * h * 4) as usize];
    draw_text_highlighted(
        &mut buf, w, h, &f, (20, 24, 32), (37, 99, 235), "Tomoyo 高清字体 123", &[(0, 6)],
        RECT { left: 8, top: 4, right: 252, bottom: 44 },
    );
    let non_white = buf.as_chunks::<4>().0.iter().filter(|p| p[0] < 250 || p[1] < 250 || p[2] < 250).count();
    let subpixel_edges = buf.as_chunks::<4>().0.iter().filter(|p| p[0] != p[1] || p[1] != p[2]).count();
    assert!(non_white >= 120, "expected >=120 painted text pixels, got {non_white}");
    assert!(subpixel_edges >= 40, "expected >=40 ClearType RGB subpixel edge pixels, got {subpixel_edges}");

    let (mw, mh, mask) = rasterize_alpha_mask(&f, "Tomoyo 标注\n第二行", 22).expect("alpha mask");
    assert!(mw >= 60 && mh >= 44 && mask.iter().any(|&a| a > 128));
    assert!(measure_text(&f, "Hello ", 1000.0, false).0 > measure_text(&f, "Hello", 1000.0, false).0);

    for _ in 0..50 {
        let mut b2 = vec![0x18u8; 160 * 32 * 4];
        draw_text(&mut b2, 160, 32, &f, (245, 247, 250), "Soak 循环", RECT { left: 4, top: 2, right: 156, bottom: 30 }, DWriteAlign::Center);
    }
    trim_dwrite_scratch();
}
