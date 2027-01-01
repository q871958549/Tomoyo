//! Win32 subclass proxy & UTF-16 line/column helpers for `InlineTextEditor`.

use super::{IME_COMPOSING, WM_APP_TEXT_CANCEL, WM_APP_TEXT_COMMIT, WM_APP_TEXT_SYNC};
use std::sync::atomic::Ordering;
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::Graphics::Gdi::{BeginPaint, EndPaint, PAINTSTRUCT};
use windows::Win32::UI::Input::KeyboardAndMouse::{GetKeyState, VK_CONTROL, VK_ESCAPE, VK_RETURN, VK_SHIFT};
use windows::Win32::UI::WindowsAndMessaging::{
    CallWindowProcW, GetParent, GetWindowLongPtrW, PostMessageW, SendMessageW, GWLP_USERDATA,
    HTTRANSPARENT, WM_CHAR, WM_CLEAR, WM_CONTEXTMENU, WM_CUT, WM_ERASEBKGND, WM_IME_COMPOSITION,
    WM_IME_ENDCOMPOSITION, WM_IME_STARTCOMPOSITION, WM_KEYDOWN, WM_KEYUP, WM_MOUSEWHEEL,
    WM_NCHITTEST, WM_NCPAINT, WM_PAINT, WM_PASTE, WM_PRINTCLIENT, WM_UNDO, WNDPROC,
};

const EM_SETSEL: u32 = 0x00B1;

pub(super) unsafe extern "system" fn proxy_edit_wndproc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match msg {
        WM_ERASEBKGND => return LRESULT(1),
        WM_NCPAINT | WM_PRINTCLIENT | WM_CONTEXTMENU => return LRESULT(0),
        WM_NCHITTEST => return LRESULT(HTTRANSPARENT as isize),
        WM_MOUSEWHEEL => {
            if let Ok(parent) = unsafe { GetParent(hwnd) } && !parent.is_invalid() {
                unsafe { let _ = PostMessageW(Some(parent), WM_MOUSEWHEEL, wparam, lparam); }
            }
            return LRESULT(0);
        }
        WM_PAINT => {
            let mut ps = PAINTSTRUCT::default();
            let _ = unsafe { BeginPaint(hwnd, &mut ps) };
            let _ = unsafe { EndPaint(hwnd, &ps) };
            return LRESULT(0);
        }
        WM_IME_STARTCOMPOSITION => IME_COMPOSING.store(true, Ordering::SeqCst),
        WM_IME_ENDCOMPOSITION => {
            IME_COMPOSING.store(false, Ordering::SeqCst);
            notify_parent(hwnd, WM_APP_TEXT_SYNC);
        }
        WM_KEYDOWN => {
            let vk = wparam.0 as u16;
            let ctrl = unsafe { (GetKeyState(VK_CONTROL.0 as i32) as u16 & 0x8000) != 0 };
            let shift = unsafe { (GetKeyState(VK_SHIFT.0 as i32) as u16 & 0x8000) != 0 };
            if ctrl && vk == b'A' as u16 {
                unsafe { SendMessageW(hwnd, EM_SETSEL, Some(WPARAM(0)), Some(LPARAM(-1))); }
                notify_parent(hwnd, WM_APP_TEXT_SYNC);
                return LRESULT(0);
            }
            if !IME_COMPOSING.load(Ordering::SeqCst) {
                if vk == VK_RETURN.0 && !shift {
                    notify_parent(hwnd, WM_APP_TEXT_COMMIT);
                    return LRESULT(0);
                }
                if vk == VK_ESCAPE.0 {
                    notify_parent(hwnd, WM_APP_TEXT_CANCEL);
                    return LRESULT(0);
                }
            }
        }
        _ => {}
    }

    let orig = unsafe { GetWindowLongPtrW(hwnd, GWLP_USERDATA) };
    let res = if orig != 0 {
        let f: WNDPROC = unsafe { std::mem::transmute(orig) };
        unsafe { CallWindowProcW(f, hwnd, msg, wparam, lparam) }
    } else {
        LRESULT(0)
    };
    if matches!(
        msg,
        WM_KEYDOWN | WM_KEYUP | WM_CHAR | WM_PASTE | WM_CUT | WM_CLEAR | WM_UNDO | WM_IME_COMPOSITION
    ) {
        notify_parent(hwnd, WM_APP_TEXT_SYNC);
    }
    res
}

fn notify_parent(hwnd: HWND, msg: u32) {
    if let Ok(parent) = unsafe { GetParent(hwnd) } && !parent.is_invalid() {
        unsafe { let _ = PostMessageW(Some(parent), msg, WPARAM(0), LPARAM(0)); }
    }
}

#[inline]
fn next_utf16_step(raw: &[u16], i: usize, limit: usize) -> (bool, usize) {
    let u = raw[i];
    if u == b'\r' as u16 {
        (true, if i + 1 < raw.len() && raw[i + 1] == b'\n' as u16 { 2 } else { 1 })
    } else if u == b'\n' as u16 {
        (true, 1)
    } else {
        (false, if (0xD800..=0xDBFF).contains(&u) && i + 1 < limit { 2 } else { 1 })
    }
}

pub(crate) fn utf16_offset_to_line_col(raw: &[u16], u16_pos: usize) -> (usize, usize) {
    let (limit, mut line, mut col, mut i) = (u16_pos.min(raw.len()), 0, 0, 0);
    while i < limit {
        let (is_nl, step) = next_utf16_step(raw, i, limit);
        if is_nl { line += 1; col = 0; } else { col += 1; }
        i += step;
    }
    (line, col)
}

pub(crate) fn line_col_to_utf16_offset(raw: &[u16], target_line: usize, target_col: usize) -> usize {
    let (mut line, mut col, mut i) = (0, 0, 0);
    while i < raw.len() {
        if line == target_line && col == target_col { return i; }
        let (is_nl, step) = next_utf16_step(raw, i, raw.len());
        if is_nl {
            if line == target_line { return i; }
            line += 1; col = 0;
        } else {
            col += 1;
        }
        i += step;
    }
    raw.len()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn utf16_line_col_roundtrips_cjk_multiline_and_emoji() {
        let sample: Vec<u16> = "你好Hi\r\n🚀测试".encode_utf16().collect();
        assert_eq!(utf16_offset_to_line_col(&sample, 0), (0, 0));
        assert_eq!(utf16_offset_to_line_col(&sample, 2), (0, 2));
        assert_eq!(utf16_offset_to_line_col(&sample, 6), (1, 0));
        assert_eq!(utf16_offset_to_line_col(&sample, 8), (1, 1));
        assert_eq!(line_col_to_utf16_offset(&sample, 1, 1), 8);
        assert_eq!(line_col_to_utf16_offset(&sample, 1, 3), sample.len());
    }
}
