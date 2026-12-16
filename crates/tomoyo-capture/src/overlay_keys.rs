//! Keyboard shortcuts, selected-annotation micro-nudge, and undo/redo HUD feedback.

#![cfg(windows)]

use crate::annotate::ToolKind;
use crate::export::copy_text_to_clipboard;
use crate::overlay::{DragMode, OverlayState};
use crate::overlay_draw::ToolbarCmd;
use tomoyo_core::CaptureToolHotkeys;
use windows::Win32::Foundation::HWND;
use windows::Win32::Graphics::Gdi::InvalidateRect;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetKeyState, VK_BACK, VK_CONTROL, VK_DELETE, VK_DOWN, VK_ESCAPE, VK_LEFT, VK_MENU, VK_RETURN,
    VK_RIGHT, VK_SHIFT, VK_SPACE, VK_TAB, VK_UP,
};

#[inline]
pub(crate) fn nudge_delta(vk: u16, shift: bool) -> Option<(i32, i32)> {
    let step = if shift { 8 } else { 1 };
    if vk == VK_LEFT.0 {
        Some((-step, 0))
    } else if vk == VK_RIGHT.0 {
        Some((step, 0))
    } else if vk == VK_UP.0 {
        Some((0, -step))
    } else if vk == VK_DOWN.0 {
        Some((0, step))
    } else {
        None
    }
}

pub fn handle_key_down(st: &mut OverlayState, hwnd: HWND, vk: u16) {
    let ctrl = unsafe { (GetKeyState(VK_CONTROL.0 as i32) as u16 & 0x8000) != 0 };
    let alt = unsafe { (GetKeyState(VK_MENU.0 as i32) as u16 & 0x8000) != 0 };
    let shift = unsafe { (GetKeyState(VK_SHIFT.0 as i32) as u16 & 0x8000) != 0 };

    if vk == VK_ESCAPE.0 {
        st.execute_action(hwnd, ToolbarCmd::Cancel);
    } else if vk == VK_TAB.0 && st.sel.is_none() {
        let now_ms = st.now_ms();
        let tick = st.snap_motion.on_cycle_next(&mut st.snap_ctx, &st.snap, st.cursor.0, st.cursor.1, now_ms);
        st.apply_snap_tick(hwnd, tick);
    } else if !ctrl
        && !alt
        && st.text_editor.is_none()
        && st.drag == DragMode::None
        && let Some(idx) = st.stack.selected.filter(|&i| i < st.stack.items().len())
        && let Some((dx, dy)) = nudge_delta(vk, shift)
    {
        st.stack.save_undo_snapshot();
        st.stack.items_mut()[idx].translate(dx, dy);
        unsafe { let _ = InvalidateRect(Some(hwnd), None, false); }
    } else if (vk == VK_DELETE.0 || vk == VK_BACK.0) && st.stack.selected.is_some() {
        st.stack.delete_selected();
        unsafe { let _ = InvalidateRect(Some(hwnd), None, false); }
    } else if vk == VK_RETURN.0 {
        let cmd = if st.record_open { ToolbarCmd::RecStart } else { ToolbarCmd::Copy };
        st.execute_action(hwnd, cmd);
    } else if vk == VK_SPACE.0 && st.record_open && st.sel.is_some() {
        st.execute_action(hwnd, ToolbarCmd::RecStart);
    } else if ctrl && !shift && !alt && vk == b'C' as u16 && st.sel.is_some() {
        st.execute_action(hwnd, ToolbarCmd::Copy);
    } else if ctrl && !shift && !alt && vk == b'Z' as u16 {
        if st.stack.undo() {
            st.show_wheel_hud(hwnd, "已撤销".into());
        } else {
            unsafe { let _ = InvalidateRect(Some(hwnd), None, false); }
        }
    } else if ctrl && !alt && ((!shift && vk == b'Y' as u16) || (shift && vk == b'Z' as u16)) {
        if st.stack.redo() {
            st.show_wheel_hud(hwnd, "已重做".into());
        } else {
            unsafe { let _ = InvalidateRect(Some(hwnd), None, false); }
        }
    } else if ctrl && !shift && !alt && vk == b'S' as u16 {
        st.execute_action(hwnd, ToolbarCmd::Save);
    } else if vk == VK_SHIFT.0 && st.sel.is_none() {
        st.rgb_mode = !st.rgb_mode;
        unsafe { let _ = InvalidateRect(Some(hwnd), None, false); }
    } else if !ctrl && !alt && !shift && vk == b'C' as u16 && st.sel.is_none() {
        let (r, g, b) = st.snap.pixel_rgb(st.cursor.0, st.cursor.1);
        let txt = if st.rgb_mode {
            format!("rgb({r}, {g}, {b})")
        } else if st.hex_lower {
            format!("#{r:02x}{g:02x}{b:02x}")
        } else {
            format!("#{r:02X}{g:02X}{b:02X}")
        };
        copy_text_to_clipboard(&txt);
        st.execute_action(hwnd, ToolbarCmd::Cancel);
    } else if st.sel.is_some() {
        let b = vk as u8;
        let hk = &st.tool_hotkeys;
        let m = |spec: &str| CaptureToolHotkeys::matches_combo(spec, b, ctrl, alt, shift);
        let plain = !ctrl && !alt && !shift;
        let cmd = if m(&hk.ocr_copy) { Some(ToolbarCmd::OcrCopy) }
            else if m(&hk.ocr) { Some(ToolbarCmd::Ocr) }
            else if m(&hk.translate) { Some(ToolbarCmd::Translate) }
            else if m(&hk.pin) { Some(ToolbarCmd::Pin) }
            else if m(&hk.scroll) { Some(ToolbarCmd::ScrollLong) }
            else if m(&hk.record) { Some(ToolbarCmd::Record) }
            else if m(&hk.rect) || (plain && b == b'1') { Some(ToolbarCmd::Tool(ToolKind::Rect)) }
            else if m(&hk.ellipse) || (plain && b == b'2') { Some(ToolbarCmd::Tool(ToolKind::Ellipse)) }
            else if m(&hk.arrow) || (plain && b == b'3') { Some(ToolbarCmd::Tool(ToolKind::Arrow)) }
            else if m(&hk.pen) || (plain && b == b'4') { Some(ToolbarCmd::Tool(ToolKind::Pen)) }
            else if m(&hk.highlighter) { Some(ToolbarCmd::Tool(ToolKind::Highlighter)) }
            else if m(&hk.mosaic) || (plain && b == b'5') { Some(ToolbarCmd::Tool(ToolKind::Mosaic)) }
            else if m(&hk.step) || (plain && b == b'6') { Some(ToolbarCmd::Tool(ToolKind::StepNumber)) }
            else if m(&hk.text) { Some(ToolbarCmd::Tool(ToolKind::Text)) }
            else { None };
        if let Some(c) = cmd {
            st.execute_action(hwnd, c);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::annotate::{Annotation, AnnotationStack, COLOR_PRESETS};
    use crate::screen::ScreenRect;

    #[test]
    fn micro_nudge_deltas_and_translate_undo_work() {
        assert_eq!(nudge_delta(VK_LEFT.0, false), Some((-1, 0)));
        assert_eq!(nudge_delta(VK_RIGHT.0, true), Some((8, 0)));
        assert_eq!(nudge_delta(VK_UP.0, false), Some((0, -1)));
        assert_eq!(nudge_delta(VK_DOWN.0, true), Some((0, 8)));
        assert_eq!(nudge_delta(b'A' as u16, false), None);

        let mut stack = AnnotationStack::default();
        stack.push(Annotation::Rect {
            rect: ScreenRect { x: 20, y: 30, w: 40, h: 25 },
            color: COLOR_PRESETS[0],
            thickness: 2,
            filled: false,
        });
        stack.save_undo_snapshot();
        stack.items_mut()[0].translate(-1, 8);
        assert!(matches!(stack.items()[0], Annotation::Rect { rect, .. } if rect.x == 19 && rect.y == 38));
        assert!(stack.undo());
        assert!(matches!(stack.items()[0], Annotation::Rect { rect, .. } if rect.x == 20 && rect.y == 30));
        assert!(stack.redo());
        assert!(matches!(stack.items()[0], Annotation::Rect { rect, .. } if rect.x == 19 && rect.y == 38));
    }
}
