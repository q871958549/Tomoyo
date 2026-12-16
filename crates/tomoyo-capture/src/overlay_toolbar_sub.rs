//! Contextual recording and annotation sub-bar geometry for `tomoyo-capture`.

use crate::annotate::{ToolKind, COLOR_PRESETS};
use crate::overlay_toolbar::{ToolbarCmd, ToolbarHit, ToolbarStyleState};
use crate::screen::ScreenRect;

pub(crate) fn build_record_sub_bar(
    bar_x: i32,
    sub_y: i32,
    sub_h: i32,
    screen_w: i32,
    st: &ToolbarStyleState,
    dividers: &mut Vec<(i32, i32, i32)>,
    hits: &mut Vec<ToolbarHit>,
) -> ScreenRect {
    let fmt_items = [
        (ToolbarCmd::RecFormat(false), "MP4", 38, !st.rec_is_gif, false),
        (ToolbarCmd::RecFormat(true), "GIF", 36, st.rec_is_gif, false),
    ];
    let all_fps = [
        (ToolbarCmd::RecFps(15), "15fps", 42, st.rec_fps == 15, false),
        (ToolbarCmd::RecFps(30), "30fps", 42, st.rec_fps == 30, false),
        (ToolbarCmd::RecFps(60), "60fps", 42, st.rec_fps == 60, false),
    ];
    let fps_items = if st.rec_is_gif { &all_fps[..2] } else { &all_fps[..] };
    let audio_items: &[(ToolbarCmd, &str, i32, bool, bool)] = if st.rec_is_gif {
        &[]
    } else {
        &[
            (ToolbarCmd::RecAudio(0), "静音", 36, st.rec_audio == 0, false),
            (ToolbarCmd::RecAudio(1), "系统声", 44, st.rec_audio == 1, false),
            (ToolbarCmd::RecAudio(2), "麦", 26, st.rec_audio == 2, false),
            (ToolbarCmd::RecAudio(3), "双音", 36, st.rec_audio == 3, false),
        ]
    };
    let tail_items = [
        (ToolbarCmd::RecCursor, "光标", 38, st.rec_cursor, false),
        (ToolbarCmd::RecStart, "● 开始录制", 84, false, true),
    ];
    type PillSpec<'a> = (ToolbarCmd, &'a str, i32, bool, bool);
    let groups: [&[PillSpec<'_>]; 4] = [&fmt_items, fps_items, audio_items, &tail_items];
    let mut rec_w = 12;
    let mut non_empty = 0;
    for g in groups {
        if g.is_empty() { continue; }
        if non_empty > 0 { rec_w += 9; }
        non_empty += 1;
        for (_, _, w, _, _) in g { rec_w += *w + 3; }
    }
    let sub_x = bar_x.clamp(8, (screen_w - rec_w - 8).max(8));
    let mut sx = sub_x + 7;
    let mut placed_groups = 0;
    for g in groups {
        if g.is_empty() { continue; }
        if placed_groups > 0 {
            dividers.push((sx + 2, sub_y + 9, sub_y + sub_h - 9));
            sx += 8;
        }
        placed_groups += 1;
        for &(cmd, lbl, w, act, danger) in g {
            hits.push(ToolbarHit {
                cmd, rect: ScreenRect { x: sx, y: sub_y + 5, w, h: 24 }, tooltip: String::new(),
                pill_text: lbl, active: act, accent: false, danger, swatch: None, thickness_dot: None,
            });
            sx += w + 3;
        }
    }
    ScreenRect { x: sub_x, y: sub_y, w: (sx - sub_x + 5).max(80), h: sub_h }
}

pub(crate) fn build_annot_sub_bar(
    bar_x: i32,
    sub_y: i32,
    sub_h: i32,
    screen_w: i32,
    st: &ToolbarStyleState,
    dividers: &mut Vec<(i32, i32, i32)>,
    hits: &mut Vec<ToolbarHit>,
) -> ScreenRect {
    let style_pills: Vec<(ToolbarCmd, &'static str, bool)> = match st.active_tool {
        ToolKind::Rect | ToolKind::Ellipse => vec![(ToolbarCmd::ShapeFilled(!st.shape_filled), "填充", st.shape_filled)],
        ToolKind::Mosaic => vec![
            (ToolbarCmd::MosaicBlur(false), "马赛克", !st.mosaic_blur),
            (ToolbarCmd::MosaicBlur(true), "模糊", st.mosaic_blur),
        ],
        ToolKind::Text => vec![(ToolbarCmd::TextBold(!st.text_bold), "加粗", st.text_bold)],
        _ => Vec::new(),
    };
    let style_w: i32 = if style_pills.is_empty() { 0 } else { style_pills.len() as i32 * 44 + 9 };
    let sub_w = 12 + 3 * 26 + style_w + 9 + COLOR_PRESETS.len() as i32 * 24 + 4;
    let sub_x = bar_x.clamp(8, (screen_w - sub_w - 8).max(8));
    let mut sx = sub_x + 8;

    let is_text = st.active_tool == ToolKind::Text;
    let size_dots = if is_text {
        [
            (2, "小字 16px · 滚轮可无级调节", st.text_size <= 18),
            (4, "中字 22px · 滚轮可无级调节", (19..=27).contains(&st.text_size)),
            (8, "大字 32px · 滚轮可无级调节", st.text_size >= 28),
        ]
    } else {
        [
            (2, "细 · 滚轮可无级调节", (st.active_thickness - 2).abs() <= 1),
            (4, "中 · 滚轮可无级调节", (st.active_thickness - 4).abs() <= 1),
            (8, "粗 · 滚轮可无级调节", (st.active_thickness - 8).abs() <= 1),
        ]
    };
    for (t, tip, active) in size_dots {
        hits.push(ToolbarHit {
            cmd: ToolbarCmd::Thickness(t),
            rect: ScreenRect { x: sx, y: sub_y + 4, w: 24, h: 26 },
            tooltip: tip.into(),
            pill_text: "",
            active,
            accent: false, danger: false, swatch: None, thickness_dot: Some(t),
        });
        sx += 26;
    }
    if !style_pills.is_empty() {
        dividers.push((sx + 3, sub_y + 9, sub_y + sub_h - 9));
        sx += 9;
        for (cmd, lbl, act) in style_pills {
            hits.push(ToolbarHit {
                cmd, rect: ScreenRect { x: sx, y: sub_y + 5, w: 42, h: 24 },
                tooltip: String::new(), pill_text: lbl, active: act,
                accent: false, danger: false, swatch: None, thickness_dot: None,
            });
            sx += 44;
        }
    }
    dividers.push((sx + 3, sub_y + 9, sub_y + sub_h - 9));
    sx += 9;
    for (i, &col) in COLOR_PRESETS.iter().enumerate() {
        hits.push(ToolbarHit {
            cmd: ToolbarCmd::Color(i),
            rect: ScreenRect { x: sx, y: sub_y + 5, w: 22, h: 24 },
            tooltip: String::new(), pill_text: "", active: st.active_color == i,
            accent: false, danger: false, swatch: Some(col), thickness_dot: None,
        });
        sx += 24;
    }
    ScreenRect { x: sub_x, y: sub_y, w: sub_w, h: sub_h }
}
