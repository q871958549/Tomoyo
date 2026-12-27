//! Compact screenshot overlay toolbar visibility, dual-OCR tooltip, hit-testing,
//! and folded-tool hotkey auto-expansion shared across Windows and Linux.

use crate::annotate::ToolKind;
use crate::overlay_toolbar::{ToolbarCmd, ToolbarLayout, ToolbarStyleState};
use tomoyo_core::CaptureToolHotkeys;

pub enum CompactSlot {
    Btn {
        cmd: ToolbarCmd,
        tooltip: String,
        width: i32,
        active: bool,
        accent: bool,
        danger: bool,
    },
    Sep,
}

fn tip_with_key(label: &str, key: &str) -> String {
    if key.is_empty() {
        label.to_owned()
    } else {
        format!("{label} ({key})")
    }
}

/// Formats the OCR button tooltip surfacing both preview (`O`) and direct text copy (`Shift+C`).
pub fn format_ocr_tooltip(hk: &CaptureToolHotkeys) -> String {
    match (hk.ocr.is_empty(), hk.ocr_copy.is_empty()) {
        (false, false) => format!("识字预览 ({}) · 直接复制文字 ({})", hk.ocr, hk.ocr_copy),
        (false, true) => format!("识字预览 ({}) · 直接复制文字", hk.ocr),
        (true, false) => format!("识字预览 · 直接复制文字 ({})", hk.ocr_copy),
        (true, true) => "识字预览 · 直接复制文字".to_owned(),
    }
}

pub fn format_more_tooltip(expanded: bool) -> &'static str {
    if expanded {
        "收起更多工具 · 右键固定一项"
    } else {
        "更多工具 · 展开后右键固定一项"
    }
}

/// Names are stable across platforms and independent of enum order or language.
const FAVORITES: [(ToolbarCmd, &str); 5] = [
    (ToolbarCmd::Tool(ToolKind::Ellipse), "ellipse"),
    (ToolbarCmd::Tool(ToolKind::Highlighter), "highlighter"),
    (ToolbarCmd::Tool(ToolKind::StepNumber), "step"),
    (ToolbarCmd::Record, "record"),
    (ToolbarCmd::Translate, "translate"),
];

fn favorite_path() -> std::path::PathBuf { tomoyo_core::data_dir().join("capture-favorite") }

pub fn load_favorite() -> Option<ToolbarCmd> {
    let value = std::fs::read_to_string(favorite_path()).ok()?;
    parse_favorite(&value)
}

fn parse_favorite(value: &str) -> Option<ToolbarCmd> {
    FAVORITES.iter().find(|(_, key)| *key == value.trim()).map(|&(cmd, _)| cmd)
}

/// Consume right-click on toolbar controls before it can discard the selection.
pub fn pin_at(layout: &ToolbarLayout, (x, y): (i32, i32), favorite: &mut Option<ToolbarCmd>) -> Option<&'static str> {
    let cmd = hit_test_toolbar(layout, x, y)?;
    Some(toggle_favorite(&favorite_path(), favorite, cmd))
}

fn toggle_favorite(path: &std::path::Path, favorite: &mut Option<ToolbarCmd>, cmd: ToolbarCmd) -> &'static str {
    let Some((_, name)) = FAVORITES.iter().find(|&&(c, _)| c == cmd) else { return "仅更多可固定"; };
    let next = (*favorite != Some(cmd)).then_some(cmd);
    let value = if next.is_some() { *name } else { "" };
    if path.parent().is_some_and(|dir| std::fs::create_dir_all(dir).is_err()) || std::fs::write(path, value).is_err() {
        return "保存失败";
    }
    *favorite = next;
    if next.is_some() { "已固定" } else { "已取消固定" }
}

pub fn is_folded_cmd(cmd: ToolbarCmd) -> bool {
    FAVORITES.iter().any(|&(c, _)| c == cmd)
}

fn is_folded_state_active(st: &ToolbarStyleState) -> bool {
    let cmd = if st.allow_record && st.record_open { ToolbarCmd::Record } else { ToolbarCmd::Tool(st.active_tool) };
    is_folded_cmd(cmd) && st.favorite != Some(cmd)
}

/// Applies `More` toggle or auto-expands when a folded tool/action is invoked.
/// Returns `true` if `cmd` was `ToolbarCmd::More` itself.
pub fn apply_compact_cmd(expanded: &mut bool, cmd: ToolbarCmd, favorite: Option<ToolbarCmd>) -> bool {
    if cmd == ToolbarCmd::More {
        *expanded = !*expanded;
        return true;
    }
    if is_folded_cmd(cmd) && Some(cmd) != favorite {
        *expanded = true;
    }
    false
}

pub fn hit_test_toolbar(layout: &ToolbarLayout, x: i32, y: i32) -> Option<ToolbarCmd> {
    layout.hits.iter().find(|h| h.rect.contains(x, y)).map(|h| h.cmd)
}

pub fn resolve_tool_hotkey(
    hk: &CaptureToolHotkeys,
    vk: u8,
    ctrl: bool,
    alt: bool,
    shift: bool,
) -> Option<ToolbarCmd> {
    let plain = !ctrl && !alt && !shift;
    if CaptureToolHotkeys::matches_combo(&hk.ocr_copy, vk, ctrl, alt, shift) {
        Some(ToolbarCmd::OcrCopy)
    } else if CaptureToolHotkeys::matches_combo(&hk.ocr, vk, ctrl, alt, shift) {
        Some(ToolbarCmd::Ocr)
    } else if CaptureToolHotkeys::matches_combo(&hk.translate, vk, ctrl, alt, shift) {
        Some(ToolbarCmd::Translate)
    } else if CaptureToolHotkeys::matches_combo(&hk.pin, vk, ctrl, alt, shift) {
        Some(ToolbarCmd::Pin)
    } else if CaptureToolHotkeys::matches_combo(&hk.scroll, vk, ctrl, alt, shift) {
        Some(ToolbarCmd::ScrollLong)
    } else if CaptureToolHotkeys::matches_combo(&hk.record, vk, ctrl, alt, shift) {
        Some(ToolbarCmd::Record)
    } else if CaptureToolHotkeys::matches_combo(&hk.rect, vk, ctrl, alt, shift) || (plain && vk == b'1') {
        Some(ToolbarCmd::Tool(ToolKind::Rect))
    } else if CaptureToolHotkeys::matches_combo(&hk.ellipse, vk, ctrl, alt, shift) || (plain && vk == b'2') {
        Some(ToolbarCmd::Tool(ToolKind::Ellipse))
    } else if CaptureToolHotkeys::matches_combo(&hk.arrow, vk, ctrl, alt, shift) || (plain && vk == b'3') {
        Some(ToolbarCmd::Tool(ToolKind::Arrow))
    } else if CaptureToolHotkeys::matches_combo(&hk.pen, vk, ctrl, alt, shift) || (plain && vk == b'4') {
        Some(ToolbarCmd::Tool(ToolKind::Pen))
    } else if CaptureToolHotkeys::matches_combo(&hk.highlighter, vk, ctrl, alt, shift) {
        Some(ToolbarCmd::Tool(ToolKind::Highlighter))
    } else if CaptureToolHotkeys::matches_combo(&hk.mosaic, vk, ctrl, alt, shift) || (plain && vk == b'5') {
        Some(ToolbarCmd::Tool(ToolKind::Mosaic))
    } else if CaptureToolHotkeys::matches_combo(&hk.step, vk, ctrl, alt, shift) || (plain && vk == b'6') {
        Some(ToolbarCmd::Tool(ToolKind::StepNumber))
    } else if CaptureToolHotkeys::matches_combo(&hk.text, vk, ctrl, alt, shift) {
        Some(ToolbarCmd::Tool(ToolKind::Text))
    } else {
        None
    }
}

fn btn(cmd: ToolbarCmd, tooltip: String, width: i32, active: bool, accent: bool, danger: bool) -> CompactSlot {
    CompactSlot::Btn { cmd, tooltip, width, active, accent, danger }
}

pub fn build_main_toolbar_slots(st: &ToolbarStyleState, hk: &CaptureToolHotkeys) -> Vec<CompactSlot> {
    let mut slots = Vec::with_capacity(if st.expanded { 21 } else { 17 });
    let visible = |cmd| st.expanded || st.favorite == Some(cmd);
    slots.push(btn(ToolbarCmd::Tool(ToolKind::Rect), tip_with_key("矩形", &hk.rect), 30, st.active_tool == ToolKind::Rect, false, false));
    if visible(ToolbarCmd::Tool(ToolKind::Ellipse)) {
        slots.push(btn(ToolbarCmd::Tool(ToolKind::Ellipse), tip_with_key("椭圆", &hk.ellipse), 30, st.active_tool == ToolKind::Ellipse, false, false));
    }
    slots.push(btn(ToolbarCmd::Tool(ToolKind::Arrow), tip_with_key("箭头 · 拖中点自由弯折", &hk.arrow), 30, st.active_tool == ToolKind::Arrow, false, false));
    slots.push(btn(ToolbarCmd::Tool(ToolKind::Pen), tip_with_key("画笔", &hk.pen), 30, st.active_tool == ToolKind::Pen, false, false));
    if visible(ToolbarCmd::Tool(ToolKind::Highlighter)) {
        slots.push(btn(ToolbarCmd::Tool(ToolKind::Highlighter), tip_with_key("荧光笔", &hk.highlighter), 30, st.active_tool == ToolKind::Highlighter, false, false));
    }
    slots.push(btn(ToolbarCmd::Tool(ToolKind::Mosaic), tip_with_key("马赛克/模糊", &hk.mosaic), 30, st.active_tool == ToolKind::Mosaic, false, false));
    if visible(ToolbarCmd::Tool(ToolKind::StepNumber)) {
        slots.push(btn(ToolbarCmd::Tool(ToolKind::StepNumber), tip_with_key("序号", &hk.step), 30, st.active_tool == ToolKind::StepNumber, false, false));
    }
    slots.push(btn(ToolbarCmd::Tool(ToolKind::Text), tip_with_key("文字", &hk.text), 30, st.active_tool == ToolKind::Text, false, false));
    let more_active = st.expanded || is_folded_state_active(st);
    slots.push(btn(ToolbarCmd::More, format_more_tooltip(st.expanded).to_owned(), 30, more_active, false, false));

    slots.push(CompactSlot::Sep);
    slots.push(btn(ToolbarCmd::Undo, "撤销 (Ctrl+Z)".to_owned(), 30, false, false, false));
    slots.push(CompactSlot::Sep);

    slots.push(btn(ToolbarCmd::ScrollLong, tip_with_key("长截图 (纵/横)", &hk.scroll), 30, false, false, false));
    if visible(ToolbarCmd::Record) && st.allow_record {
        slots.push(btn(ToolbarCmd::Record, tip_with_key("屏幕录制 MP4/GIF", &hk.record), 30, st.record_open, false, false));
    }
    slots.push(btn(ToolbarCmd::Pin, tip_with_key("贴图", &hk.pin), 30, false, false, false));
    slots.push(btn(ToolbarCmd::Ocr, format_ocr_tooltip(hk), 30, false, false, false));
    if visible(ToolbarCmd::Translate) {
        slots.push(btn(ToolbarCmd::Translate, tip_with_key("截图翻译", &hk.translate), 30, false, false, false));
    }
    slots.push(btn(ToolbarCmd::Save, "保存 PNG (Ctrl+S)".to_owned(), 30, false, false, false));
    slots.push(CompactSlot::Sep);
    slots.push(btn(ToolbarCmd::Cancel, "取消 (Esc)".to_owned(), 30, false, false, true));
    slots.push(btn(ToolbarCmd::Copy, "复制图片 (Enter)".to_owned(), 38, false, true, false));
    for slot in &mut slots {
        if let CompactSlot::Btn { cmd, tooltip, .. } = slot && is_folded_cmd(*cmd) {
            tooltip.push_str(if Some(*cmd) == st.favorite { " · 右键取消固定" } else { " · 右键固定" });
        }
    }
    slots
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::overlay_toolbar::{build_toolbar_layout, tooltip_rect_for};
    use crate::screen::ScreenRect;

    #[test]
    fn compact_vs_expanded_toolbar_items_and_ocr_dual_hint() {
        let hk = CaptureToolHotkeys::default();
        let sel = ScreenRect { x: 200, y: 200, w: 640, h: 360 };
        let compact = build_toolbar_layout(sel, 1920, 1080, &ToolbarStyleState::default(), &hk);
        let compact_cmds: Vec<ToolbarCmd> = compact.hits.iter().map(|h| h.cmd).collect();
        assert_eq!(
            compact_cmds,
            vec![
                ToolbarCmd::Tool(ToolKind::Rect),
                ToolbarCmd::Tool(ToolKind::Arrow),
                ToolbarCmd::Tool(ToolKind::Pen),
                ToolbarCmd::Tool(ToolKind::Mosaic),
                ToolbarCmd::Tool(ToolKind::Text),
                ToolbarCmd::More,
                ToolbarCmd::Undo,
                ToolbarCmd::ScrollLong,
                ToolbarCmd::Pin,
                ToolbarCmd::Ocr,
                ToolbarCmd::Save,
                ToolbarCmd::Cancel,
                ToolbarCmd::Copy,
            ]
        );
        let ocr_btn = compact.hits.iter().find(|h| h.cmd == ToolbarCmd::Ocr).expect("ocr button");
        assert!(ocr_btn.tooltip.contains("识字预览 (O)"));
        assert!(ocr_btn.tooltip.contains("直接复制文字 (Shift+C)"));
        let ocr_tip_r = tooltip_rect_for(ocr_btn, 1920, 1080).expect("ocr tooltip rect");
        assert!(ocr_tip_r.w >= 250 && ocr_tip_r.right() <= 1920);

        let expanded_st = ToolbarStyleState { expanded: true, ..Default::default() };
        let full = build_toolbar_layout(sel, 1920, 1080, &expanded_st, &hk);
        let full_cmds: Vec<ToolbarCmd> = full.hits.iter().map(|h| h.cmd).collect();
        for folded in [
            ToolbarCmd::Tool(ToolKind::Ellipse),
            ToolbarCmd::Tool(ToolKind::Highlighter),
            ToolbarCmd::Tool(ToolKind::StepNumber),
            ToolbarCmd::Record,
            ToolbarCmd::Translate,
        ] {
            assert!(!compact_cmds.contains(&folded));
            assert!(full_cmds.contains(&folded));
        }
        let more_btn = full.hits.iter().find(|h| h.cmd == ToolbarCmd::More).expect("more button");
        assert!(more_btn.active);
    }

    #[test]
    fn hit_testing_and_folded_hotkey_auto_expand() {
        let mut hk = CaptureToolHotkeys::default();
        let sel = ScreenRect { x: 160, y: 120, w: 500, h: 320 };
        let lay = build_toolbar_layout(sel, 1920, 1080, &ToolbarStyleState::default(), &hk);

        for h in &lay.hits {
            let (cx, cy) = (h.rect.x + h.rect.w / 2, h.rect.y + h.rect.h / 2);
            assert_eq!(hit_test_toolbar(&lay, cx, cy), Some(h.cmd));
        }
        assert_eq!(hit_test_toolbar(&lay, 4, 4), None);

        let mut expanded = false;
        assert!(apply_compact_cmd(&mut expanded, ToolbarCmd::More, None));
        assert!(expanded);
        assert!(apply_compact_cmd(&mut expanded, ToolbarCmd::More, None));
        assert!(!expanded);

        // Primary hotkey stays compact
        let r_cmd = resolve_tool_hotkey(&hk, b'R', false, false, false).expect("rect");
        assert_eq!(r_cmd, ToolbarCmd::Tool(ToolKind::Rect));
        assert!(!apply_compact_cmd(&mut expanded, r_cmd, None));
        assert!(!expanded);

        // Every default folded shortcut + numeric alias + custom binding auto-expands
        for (vk, shift, expected) in [
            (b'E', false, ToolbarCmd::Tool(ToolKind::Ellipse)),
            (b'2', false, ToolbarCmd::Tool(ToolKind::Ellipse)),
            (b'H', false, ToolbarCmd::Tool(ToolKind::Highlighter)),
            (b'N', false, ToolbarCmd::Tool(ToolKind::StepNumber)),
            (b'6', false, ToolbarCmd::Tool(ToolKind::StepNumber)),
            (b'V', false, ToolbarCmd::Record),
            (b'T', false, ToolbarCmd::Translate),
        ] {
            let mut exp = false;
            let cmd = resolve_tool_hotkey(&hk, vk, false, false, shift).expect("folded shortcut");
            assert_eq!(cmd, expected);
            assert!(!apply_compact_cmd(&mut exp, cmd, None));
            assert!(exp, "key {} should auto-expand toolbar", vk as char);
        }

        // Shift+C triggers direct OCR copy without expanding
        assert_eq!(resolve_tool_hotkey(&hk, b'C', false, false, true), Some(ToolbarCmd::OcrCopy));

        // Custom user shortcut for folded tool also auto-expands
        hk.highlighter = "Alt+G".into();
        let mut exp_custom = false;
        let custom_cmd = resolve_tool_hotkey(&hk, b'G', false, true, false).expect("custom Alt+G");
        assert_eq!(custom_cmd, ToolbarCmd::Tool(ToolKind::Highlighter));
        apply_compact_cmd(&mut exp_custom, custom_cmd, None);
        assert!(exp_custom);
    }

    #[test]
    fn pinning_replaces_and_persists_only_one_folded_action() {
        let dir = std::env::temp_dir().join(format!("tomoyo-toolbar-test-{}", std::process::id()));
        std::fs::create_dir(&dir).expect("isolated toolbar state");
        let file = dir.join("favorite");
        let reload = || parse_favorite(&std::fs::read_to_string(&file).unwrap());
        let mut favorite = None;
        let sel = ScreenRect { x: 30, y: 80, w: 200, h: 100 };
        for (cmd, name) in FAVORITES {
            assert_eq!(parse_favorite(name), Some(cmd));
            assert_eq!(toggle_favorite(&file, &mut favorite, cmd), "已固定");
            assert_eq!(reload(), Some(cmd));
            let mut expanded = false;
            assert!(!apply_compact_cmd(&mut expanded, cmd, favorite));
            assert!(!expanded, "the pinned button must not expand or move the toolbar");
            for expanded in [false, true] {
                let st = ToolbarStyleState { expanded, favorite: reload(), ..Default::default() };
                let layout = build_toolbar_layout(sel, 1280, 720, &st, &CaptureToolHotkeys::default());
                let pinned: Vec<_> = layout.hits.iter().filter(|h| h.cmd == cmd).collect();
                assert_eq!(pinned.len(), 1);
                assert!(pinned[0].tooltip.contains("右键取消固定"));
                assert_eq!(layout.hits.iter().filter(|h| is_folded_cmd(h.cmd)).count(), if expanded { 5 } else { 1 });
            }
        }
        assert_eq!(toggle_favorite(&dir, &mut favorite, ToolbarCmd::Record), "保存失败");
        assert_eq!(favorite, reload());
        assert_eq!(toggle_favorite(&file, &mut favorite, ToolbarCmd::Translate), "已取消固定");
        assert_eq!(reload(), None);
        assert_eq!(parse_favorite("unsupported"), None);
        std::fs::remove_file(file).unwrap();
        std::fs::remove_dir(dir).unwrap();
    }

    #[test]
    fn narrow_rows_preserve_real_hit_targets_including_the_recording_options() {
        let sel = ScreenRect { x: 15, y: 50, w: 170, h: 280 };
        for width in [240, 320, 360, 480, 544, 800] {
            for st in [
                ToolbarStyleState { expanded: true, record_open: true, ..Default::default() },
                ToolbarStyleState { active_tool: ToolKind::Mosaic, favorite: Some(ToolbarCmd::Record), ..Default::default() },
                ToolbarStyleState { expanded: true, favorite: Some(ToolbarCmd::Translate), ..Default::default() },
            ] {
                let layout = build_toolbar_layout(sel, width, 400, &st, &CaptureToolHotkeys::default());
                for hit in &layout.hits {
                    let r = hit.rect;
                    assert!(r.x >= 8 && r.y >= 0 && r.right() <= width - 8 && r.bottom() <= 400, "{width} {hit:?}");
                    assert_eq!(hit_test_toolbar(&layout, r.x + r.w / 2, r.y + r.h / 2), Some(hit.cmd));
                }
                assert!(layout.hits.iter().any(|h| h.cmd == ToolbarCmd::Copy && h.tooltip.contains("复制图片")));
            }
        }
    }
}
