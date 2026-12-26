//! Minimalist 16×16 pure-Rust anti-aliased toolbar icons for `tomoyo-capture`.

use crate::annotate::{AnnotColor, ToolKind};
use crate::overlay_draw::ToolbarCmd;
use crate::overlay_icons::{
    draw_aa_line, fill_circle_aa, fill_rounded_rect_aa, stroke_circle_aa, stroke_rounded_rect_aa,
};
use crate::screen::ScreenRect;

pub fn draw_toolbar_icon(
    dst: &mut [u8],
    w: i32,
    h: i32,
    cx: f32,
    cy: f32,
    cmd: ToolbarCmd,
    fg: AnnotColor,
) {
    let ln = |dst: &mut [u8], x0: f32, y0: f32, x1: f32, y1: f32, t: f32| {
        draw_aa_line(dst, w, h, cx + x0, cy + y0, cx + x1, cy + y1, t, fg, 1.0);
    };
    match cmd {
        ToolbarCmd::Tool(ToolKind::Rect) => {
            let r = ScreenRect { x: (cx - 6.0).round() as i32, y: (cy - 5.0).round() as i32, w: 12, h: 10 };
            stroke_rounded_rect_aa(dst, w, h, r, 2.0, 1.5, fg, 1.0);
        }
        ToolbarCmd::Tool(ToolKind::Ellipse) => {
            stroke_circle_aa(dst, w, h, cx, cy, 5.5, 1.5, fg, 1.0);
        }
        ToolbarCmd::Tool(ToolKind::Arrow) => {
            ln(dst, -5.0, 5.0, 5.0, -5.0, 1.6);
            ln(dst, 0.5, -5.0, 5.0, -5.0, 1.6);
            ln(dst, 5.0, -5.0, 5.0, -0.5, 1.6);
        }
        ToolbarCmd::Tool(ToolKind::Pen) => {
            ln(dst, -5.5, 5.5, -2.5, 4.5, 1.4);
            ln(dst, -2.5, 4.5, 4.8, -2.8, 1.6);
            ln(dst, 4.8, -2.8, 2.8, -4.8, 1.6);
            ln(dst, 2.8, -4.8, -4.5, 2.5, 1.6);
            ln(dst, -4.5, 2.5, -5.5, 5.5, 1.4);
        }
        ToolbarCmd::Tool(ToolKind::Highlighter) => {
            ln(dst, -4.5, 3.0, 2.5, -4.5, 3.0);
            ln(dst, -5.5, 5.2, 5.5, 5.2, 2.2);
        }
        ToolbarCmd::Tool(ToolKind::Text) => {
            ln(dst, -5.0, -4.8, 5.0, -4.8, 1.7);
            ln(dst, 0.0, -4.8, 0.0, 5.2, 1.7);
            ln(dst, -2.5, 5.2, 2.5, 5.2, 1.4);
        }
        ToolbarCmd::More => {
            for dx in [-4.5_f32, 0.0, 4.5] {
                fill_circle_aa(dst, w, h, cx + dx, cy, 1.5, fg, 1.0);
            }
        }
        ToolbarCmd::ScrollLong => {
            let r = ScreenRect { x: (cx - 5.0).round() as i32, y: (cy - 6.0).round() as i32, w: 10, h: 12 };
            stroke_rounded_rect_aa(dst, w, h, r, 2.0, 1.3, fg, 0.9);
            ln(dst, 0.0, -3.2, 0.0, 3.2, 1.4);
            ln(dst, -2.2, 1.2, 0.0, 3.5, 1.4);
            ln(dst, 2.2, 1.2, 0.0, 3.5, 1.4);
        }
        ToolbarCmd::Record => {
            let r = ScreenRect { x: (cx - 6.0).round() as i32, y: (cy - 4.5).round() as i32, w: 12, h: 9 };
            stroke_rounded_rect_aa(dst, w, h, r, 2.5, 1.4, fg, 0.96);
            fill_circle_aa(dst, w, h, cx, cy, 2.6, AnnotColor(0xEF, 0x44, 0x44), 1.0);
        }
        ToolbarCmd::Tool(ToolKind::Mosaic) => {
            for row in 0..3 {
                for col in 0..3 {
                    if (row + col) % 2 == 0 {
                        let r = ScreenRect {
                            x: (cx - 5.5).round() as i32 + col * 4,
                            y: (cy - 5.5).round() as i32 + row * 4,
                            w: 3,
                            h: 3,
                        };
                        fill_rounded_rect_aa(dst, w, h, r, 0.6, fg, 0.95);
                    }
                }
            }
        }
        ToolbarCmd::Tool(ToolKind::StepNumber) => {
            stroke_circle_aa(dst, w, h, cx, cy, 6.0, 1.4, fg, 1.0);
            ln(dst, -1.2, -2.2, 0.3, -3.2, 1.4);
            ln(dst, 0.3, -3.2, 0.3, 3.0, 1.4);
            ln(dst, -1.5, 3.0, 2.0, 3.0, 1.3);
        }
        ToolbarCmd::Undo => {
            ln(dst, -5.0, -1.5, -2.0, -4.5, 1.5);
            ln(dst, -5.0, -1.5, -2.0, 1.5, 1.5);
            ln(dst, -4.5, -1.5, 2.5, -1.5, 1.5);
            ln(dst, 2.5, -1.5, 5.0, 0.5, 1.5);
            ln(dst, 5.0, 0.5, 5.0, 2.5, 1.5);
            ln(dst, 5.0, 2.5, 2.5, 4.5, 1.5);
            ln(dst, 2.5, 4.5, -1.5, 4.5, 1.5);
        }
        ToolbarCmd::Pin => {
            ln(dst, -1.5, -5.5, 5.5, 1.5, 1.5);
            ln(dst, 1.0, -3.0, -2.0, 0.0, 1.5);
            ln(dst, 3.0, -1.0, 0.0, 2.0, 1.5);
            ln(dst, -3.5, -1.5, 1.5, 3.5, 1.5);
            ln(dst, -1.0, 1.0, -5.5, 5.5, 1.6);
        }
        ToolbarCmd::Ocr => {
            // 4 viewfinder corners + 2 text scan lines
            ln(dst, -6.0, -3.0, -6.0, -6.0, 1.5);
            ln(dst, -6.0, -6.0, -3.0, -6.0, 1.5);
            ln(dst, 3.0, -6.0, 6.0, -6.0, 1.5);
            ln(dst, 6.0, -6.0, 6.0, -3.0, 1.5);
            ln(dst, -6.0, 3.0, -6.0, 6.0, 1.5);
            ln(dst, -6.0, 6.0, -3.0, 6.0, 1.5);
            ln(dst, 3.0, 6.0, 6.0, 6.0, 1.5);
            ln(dst, 6.0, 6.0, 6.0, 3.0, 1.5);
            ln(dst, -3.0, -1.5, 3.0, -1.5, 1.4);
            ln(dst, -3.0, 1.8, 1.5, 1.8, 1.4);
        }
        ToolbarCmd::Translate => {
            // Minimalist "A" (left) + clean glyph bars (right)
            ln(dst, -6.0, 4.0, -3.2, -4.2, 1.45);
            ln(dst, -3.2, -4.2, -0.4, 4.0, 1.45);
            ln(dst, -5.0, 1.4, -1.4, 1.4, 1.3);
            ln(dst, 1.2, -3.5, 6.2, -3.5, 1.4);
            ln(dst, 3.7, -5.2, 3.7, -3.5, 1.4);
            ln(dst, 5.4, -3.3, 1.6, 4.2, 1.4);
            ln(dst, 2.0, -1.8, 6.0, 4.2, 1.4);
        }
        ToolbarCmd::Save => {
            ln(dst, 0.0, -5.5, 0.0, 2.0, 1.6);
            ln(dst, -3.2, -0.8, 0.0, 2.4, 1.6);
            ln(dst, 3.2, -0.8, 0.0, 2.4, 1.6);
            ln(dst, -5.5, 2.5, -5.5, 5.5, 1.5);
            ln(dst, -5.5, 5.5, 5.5, 5.5, 1.5);
            ln(dst, 5.5, 5.5, 5.5, 2.5, 1.5);
        }
        ToolbarCmd::Cancel => {
            ln(dst, -4.5, -4.5, 4.5, 4.5, 1.65);
            ln(dst, 4.5, -4.5, -4.5, 4.5, 1.65);
        }
        ToolbarCmd::Copy => {
            ln(dst, -5.0, 0.2, -1.4, 4.0, 2.0);
            ln(dst, -1.4, 4.0, 5.4, -3.8, 2.0);
        }
        ToolbarCmd::Tool(ToolKind::Select)
        | ToolbarCmd::OcrCopy
        | ToolbarCmd::Color(_)
        | ToolbarCmd::Thickness(_)
        | ToolbarCmd::ShapeFilled(_)
        | ToolbarCmd::MosaicBlur(_)
        | ToolbarCmd::TextBold(_)
        | ToolbarCmd::RecFormat(_)
        | ToolbarCmd::RecFps(_)
        | ToolbarCmd::RecAudio(_)
        | ToolbarCmd::RecCursor
        | ToolbarCmd::RecStart => {}
    }
}
