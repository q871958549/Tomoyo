//! Thin adapter forwarding `tomoyo-app` renderer calls to `tomoyo_core::dwrite`.

use super::theme::Rgb;
pub use tomoyo_core::dwrite::{create_dwrite_font, DWriteFont};
use tomoyo_core::dwrite::{self, DWriteAlign};
use windows::Win32::Foundation::RECT;
use windows::Win32::Graphics::Gdi::{DRAW_TEXT_FORMAT, DT_CENTER, DT_RIGHT};

#[allow(clippy::too_many_arguments)]
pub fn draw_text_dwrite(
    buf: &mut [u8],
    w: i32,
    h: i32,
    font: &DWriteFont,
    color: Rgb,
    text: &str,
    rect: RECT,
    align: DRAW_TEXT_FORMAT,
) {
    let dw_align = if (align.0 & DT_CENTER.0) == DT_CENTER.0 {
        DWriteAlign::Center
    } else if (align.0 & DT_RIGHT.0) == DT_RIGHT.0 {
        DWriteAlign::Right
    } else {
        DWriteAlign::Left
    };
    dwrite::draw_text(buf, w, h, font, (color.0, color.1, color.2), text, rect, dw_align);
}

#[allow(clippy::too_many_arguments)]
pub fn draw_text_highlighted_dwrite(
    buf: &mut [u8],
    w: i32,
    h: i32,
    font: &DWriteFont,
    base_color: Rgb,
    hl_color: Rgb,
    text: &str,
    spans: &[(usize, usize)],
    rect: RECT,
) {
    dwrite::draw_text_highlighted(
        buf,
        w,
        h,
        font,
        (base_color.0, base_color.1, base_color.2),
        (hl_color.0, hl_color.1, hl_color.2),
        text,
        spans,
        rect,
    );
}

pub fn draw_multiline_dwrite(
    buf: &mut [u8],
    w: i32,
    h: i32,
    font: &DWriteFont,
    color: Rgb,
    text: &str,
    rect: RECT,
) {
    dwrite::draw_multiline(buf, w, h, font, (color.0, color.1, color.2), text, rect);
}
