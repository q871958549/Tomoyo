//! Pure-CPU DirectWrite sticky-card & CSS color-swatch renderer for pinned clipboard text.
//! Zero GDI / USER handle usage, physical linear-light LUT anti-aliased text.

#![cfg(windows)]

use crate::pin_clipboard::PinPayload;
use std::sync::OnceLock;
use tomoyo_core::dwrite::{create_dwrite_font, draw_multiline, draw_text, measure_text, DWriteAlign};
use tomoyo_core::{resolve_installed_gdi_face, TomoyoConfig};
use windows::Win32::Foundation::RECT;

pub(crate) fn resolve_ui_font_face() -> &'static str {
    static UI_FACE: OnceLock<String> = OnceLock::new();
    UI_FACE
        .get_or_init(|| {
            let cfg = TomoyoConfig::load_or_create();
            if !cfg.typography.font_family.trim().is_empty()
                && let Some(face) = resolve_installed_gdi_face(&cfg.typography.font_family)
            {
                return face;
            }
            "Microsoft YaHei UI".to_string()
        })
        .as_str()
}

#[derive(Clone, Copy)]
struct CardPalette {
    bg: (u8, u8, u8),
    fg: (u8, u8, u8),
    muted: (u8, u8, u8),
    accent: (u8, u8, u8),
    border: (u8, u8, u8),
}

impl CardPalette {
    fn from_theme(theme: &str) -> Self {
        match theme.to_ascii_lowercase().as_str() {
            "dark" => Self {
                bg: (0x1B, 0x1D, 0x24),
                fg: (0xF4, 0xF4, 0xF5),
                muted: (0x9C, 0xA3, 0xAF),
                accent: (0x60, 0xA5, 0xFA),
                border: (0x33, 0x38, 0x46),
            },
            "midnight" => Self {
                bg: (0x11, 0x16, 0x26),
                fg: (0xF1, 0xF5, 0xF9),
                muted: (0x94, 0xA3, 0xB8),
                accent: (0x81, 0x8C, 0xF8),
                border: (0x29, 0x35, 0x4F),
            },
            _ => Self {
                bg: (0xFF, 0xFF, 0xFF),
                fg: (0x18, 0x18, 0x1B),
                muted: (0x71, 0x71, 0x7A),
                accent: (0x25, 0x63, 0xEB),
                border: (0xE4, 0xE4, 0xE7),
            },
        }
    }
}

pub fn parse_color_literal(raw: &str) -> Option<(u8, u8, u8)> {
    let s = raw.trim();
    if let Some(hex) = s.strip_prefix('#') {
        if hex.len() == 6 && hex.bytes().all(|b| b.is_ascii_hexdigit()) {
            let r = u8::from_str_radix(&hex[0..2], 16).ok()?;
            let g = u8::from_str_radix(&hex[2..4], 16).ok()?;
            let b = u8::from_str_radix(&hex[4..6], 16).ok()?;
            return Some((r, g, b));
        }
        if hex.len() == 3 && hex.bytes().all(|b| b.is_ascii_hexdigit()) {
            let d = |i: usize| u8::from_str_radix(&hex[i..i + 1], 16).ok().map(|v| v * 17);
            return Some((d(0)?, d(1)?, d(2)?));
        }
    }
    let low = s.to_ascii_lowercase();
    if let Some(inner) = low.strip_prefix("rgb(").and_then(|v| v.strip_suffix(')')) {
        let nums: Vec<u8> = inner
            .split(',')
            .filter_map(|p| p.trim().parse::<u8>().ok())
            .collect();
        if nums.len() == 3 {
            return Some((nums[0], nums[1], nums[2]));
        }
    }
    None
}

pub fn render_text_or_color_pin_card(text: &str, theme: &str, dpi_scale: f32) -> Option<PinPayload> {
    let scale = dpi_scale.clamp(1.0, 3.0);
    let clean = text.replace("\r\n", "\n").replace('\r', "\n");
    let trimmed = clean.trim();
    if trimmed.is_empty() {
        return None;
    }
    let pal = CardPalette::from_theme(theme);

    if let Some(rgb) = parse_color_literal(trimmed) {
        return render_color_card(trimmed, rgb, pal, scale);
    }

    let truncated: String = trimmed.chars().take(2400).collect();
    let display = if trimmed.chars().count() > 2400 {
        format!("{truncated}\n…（已截断显示，Ctrl+C 仍复制完整原文）")
    } else {
        truncated
    };
    let looks_code = display.contains('{')
        || display.contains("fn ")
        || display.contains("=>")
        || display.contains("::")
        || display.contains("http://")
        || display.contains("https://");
    let ui_face = resolve_ui_font_face();
    let face = if looks_code { "Cascadia Mono" } else { ui_face };
    let pad_x = (16.0 * scale).round() as i32;
    let pad_top = (14.0 * scale).round() as i32;
    let foot_h = (26.0 * scale).round() as i32;
    let max_text_w = (560.0 * scale).round() as i32;
    let min_card_w = (240.0 * scale).round() as i32;
    let max_text_h = (520.0 * scale).round() as i32;

    let body_font = create_dwrite_font(face, 14.0 * scale, 400)?;
    let foot_font = create_dwrite_font(ui_face, 11.0 * scale, 400)?;
    let (mw, mh) = measure_text(&body_font, &display, max_text_w as f32, true);
    let text_w = (mw.ceil() as i32 + 4).clamp(min_card_w - pad_x * 2, max_text_w);
    let text_h = (mh.ceil() as i32 + 4).clamp((22.0 * scale).round() as i32, max_text_h);
    let w = (text_w + pad_x * 2).max(min_card_w);
    let h = pad_top + text_h + (12.0 * scale).round() as i32 + foot_h;

    let line_cnt = trimmed.lines().count().max(1);
    let char_cnt = trimmed.chars().count();
    let foot_txt = format!("{line_cnt} 行 · {char_cnt} 字 · 拖动移窗 · Shift/T 选字 · 双击关闭");
    let body_rect = RECT { left: pad_x, top: pad_top, right: w - pad_x, bottom: pad_top + text_h };

    let mut bgra = vec![0u8; (w as usize) * (h as usize) * 4];
    fill_card_chrome(&mut bgra, w, h, pal, (3.0 * scale).round() as i32, foot_h);
    draw_multiline(&mut bgra, w, h, &body_font, pal.fg, &display, body_rect);
    let text_boxes = tomoyo_core::dwrite::layout_multiline_boxes(&body_font, &display, body_rect)
        .into_iter()
        .enumerate()
        .map(|(li, lb)| crate::pin_ocr_select::OcrWordBox {
            x0: lb.x0, y0: lb.y0, x1: lb.x1, y1: lb.y1, text: lb.text, line_idx: li, char_xs: lb.char_xs,
        })
        .collect();
    draw_text(
        &mut bgra, w, h, &foot_font, pal.muted, &foot_txt,
        RECT { left: pad_x, top: h - foot_h + (1.0 * scale).round() as i32, right: w - pad_x, bottom: h },
        DWriteAlign::Left,
    );

    Some(PinPayload { width: w as u32, height: h as u32, bgra, source_text: Some(text.to_string()), text_boxes })
}

fn render_color_card(
    original: &str,
    rgb: (u8, u8, u8),
    pal: CardPalette,
    scale: f32,
) -> Option<PinPayload> {
    let w = (290.0 * scale).round() as i32;
    let h = (124.0 * scale).round() as i32;
    let swatch = (72.0 * scale).round() as i32;
    let pad = (16.0 * scale).round() as i32;
    let hex_str = format!("#{:02X}{:02X}{:02X}", rgb.0, rgb.1, rgb.2);
    let rgb_str = format!("RGB({}, {}, {})", rgb.0, rgb.1, rgb.2);
    let hint = "拖动移窗 · C 复制色值 · 双击关闭";
    let card_pal = CardPalette { accent: rgb, ..pal };

    let f_big = create_dwrite_font("Cascadia Mono", 19.0 * scale, 600)?;
    let f_sub = create_dwrite_font("Cascadia Mono", 12.5 * scale, 400)?;
    let f_hint = create_dwrite_font(resolve_ui_font_face(), 11.0 * scale, 400)?;

    let mut bgra = vec![0u8; (w as usize) * (h as usize) * 4];
    fill_card_chrome(&mut bgra, w, h, card_pal, (4.0 * scale).round() as i32, 0);

    for y in (pad + 4)..(pad + 4 + swatch).min(h - 2) {
        for x in pad..(pad + swatch).min(w - 2) {
            let o = ((y as usize) * (w as usize) + (x as usize)) * 4;
            bgra[o] = rgb.2;
            bgra[o + 1] = rgb.1;
            bgra[o + 2] = rgb.0;
            bgra[o + 3] = 255;
        }
    }

    let tx = pad + swatch + (14.0 * scale).round() as i32;
    let hex_rc = RECT { left: tx, top: pad + (6.0 * scale).round() as i32, right: w - pad, bottom: pad + (34.0 * scale).round() as i32 };
    let rgb_rc = RECT { left: tx, top: pad + (34.0 * scale).round() as i32, right: w - pad, bottom: pad + (58.0 * scale).round() as i32 };
    draw_text(&mut bgra, w, h, &f_big, pal.fg, &hex_str, hex_rc, DWriteAlign::Left);
    draw_text(&mut bgra, w, h, &f_sub, pal.muted, &rgb_str, rgb_rc, DWriteAlign::Left);
    draw_text(
        &mut bgra, w, h, &f_hint, pal.muted, hint,
        RECT { left: pad, top: h - (24.0 * scale).round() as i32, right: w - pad, bottom: h - (4.0 * scale).round() as i32 },
        DWriteAlign::Left,
    );

    let text_boxes = vec![
        crate::pin_ocr_select::OcrWordBox { x0: hex_rc.left, y0: hex_rc.top, x1: hex_rc.right, y1: hex_rc.bottom, text: hex_str, line_idx: 0, char_xs: Vec::new() },
        crate::pin_ocr_select::OcrWordBox { x0: rgb_rc.left, y0: rgb_rc.top, x1: rgb_rc.right, y1: rgb_rc.bottom, text: rgb_str, line_idx: 1, char_xs: Vec::new() },
    ];
    Some(PinPayload {
        width: w as u32,
        height: h as u32,
        bgra,
        source_text: Some(original.to_string()),
        text_boxes,
    })
}

fn fill_card_chrome(
    pixels: &mut [u8],
    w: i32,
    h: i32,
    pal: CardPalette,
    accent_bar_h: i32,
    foot_h: i32,
) {
    let sep_y = if foot_h > 0 { h - foot_h } else { -1 };
    for y in 0..h {
        for x in 0..w {
            let col = if y < accent_bar_h {
                pal.accent
            } else if x == 0 || x == w - 1 || y == h - 1 || y == sep_y {
                pal.border
            } else {
                pal.bg
            };
            let o = ((y as usize) * (w as usize) + (x as usize)) * 4;
            pixels[o] = col.2;
            pixels[o + 1] = col.1;
            pixels[o + 2] = col.0;
            pixels[o + 3] = 255;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_hex_and_rgb_color_literals() {
        assert_eq!(parse_color_literal("#2563eb"), Some((0x25, 0x63, 0xEB)));
        assert_eq!(parse_color_literal("#fff"), Some((255, 255, 255)));
        assert_eq!(parse_color_literal("rgb(16, 185, 129)"), Some((16, 185, 129)));
        assert_eq!(parse_color_literal("hello world"), None);
    }

    #[test]
    fn renders_text_and_color_pin_cards_cleanly() {
        let _gui_guard = crate::PROCESS_GUI_TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let txt = render_text_or_color_pin_card("Tomoyo F3 贴图\n支持中英文与代码", "light", 1.0)
            .unwrap();
        assert!(txt.width >= 240 && txt.height >= 60);
        assert_eq!(txt.bgra.len(), (txt.width as usize) * (txt.height as usize) * 4);
        assert_eq!(txt.source_text.as_deref(), Some("Tomoyo F3 贴图\n支持中英文与代码"));
        assert!(txt.bgra.as_chunks::<4>().0.iter().any(|p| p[0] < 0xF0 || p[1] < 0xF0 || p[2] < 0xF0));

        let col = render_text_or_color_pin_card("#2563EB", "dark", 1.0).unwrap();
        assert_eq!(col.width, 290);
        assert_eq!(col.height, 124);

        let before = tomoyo_core::current_process_stats();
        for _ in 0..10 {
            let _ = render_text_or_color_pin_card("反复渲染零泄露验证\nfn main() {}", "midnight", 1.25).unwrap();
            let _ = render_text_or_color_pin_card("rgb(37, 99, 235)", "light", 1.25).unwrap();
        }
        let after = tomoyo_core::current_process_stats();
        assert_eq!(after.gdi_objects, before.gdi_objects, "GDI leak across repeated pin cards");
        assert_eq!(after.user_objects, before.user_objects, "USER leak across repeated pin cards");
    }
}
