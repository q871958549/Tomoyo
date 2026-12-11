//! Context menu & interactive action handlers (Save-As, OCR, Translate, Click-Through) for Pin windows.

#![cfg(windows)]

use crate::export::{
    copy_bgra_to_clipboard, copy_text_to_clipboard, handoff_to_ocr_or_translate, save_bgra_by_path,
};
use crate::pin_clipboard::handoff_text_to_translator;
use crate::pin_view;
use crate::pin_window::PinState;
use crate::save_dialog::prompt_save_image_path;
use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::{COLORREF, HWND, POINT, RECT};
use windows::Win32::Graphics::Gdi::{
    BeginPaint, CreateSolidBrush, DeleteObject, EndPaint, FrameRect, InvalidateRect,
    SetStretchBltMode, StretchDIBits, BITMAPINFO, BITMAPINFOHEADER, BI_RGB, DIB_RGB_COLORS,
    HALFTONE, PAINTSTRUCT, SRCCOPY,
};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetKeyState, VIRTUAL_KEY, VK_CONTROL, VK_DOWN, VK_END, VK_HOME, VK_LEFT, VK_MENU, VK_NEXT,
    VK_PRIOR, VK_RIGHT, VK_SHIFT, VK_UP,
};
use windows::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CreatePopupMenu, DestroyMenu, DestroyWindow, GetClientRect, GetCursorPos,
    SetForegroundWindow, SetWindowPos, TrackPopupMenu, HWND_NOTOPMOST, HWND_TOPMOST, MF_CHECKED,
    MF_GRAYED, MF_SEPARATOR, MF_STRING, MF_UNCHECKED, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE,
    TPM_LEFTALIGN, TPM_RETURNCMD,
};

const CMD_COPY: u32 = 1;
const CMD_COPY_IMG: u32 = 8;
const CMD_SAVE: u32 = 2;
const CMD_OCR: u32 = 3;
const CMD_TRANSLATE: u32 = 4;
const CMD_TOPMOST: u32 = 5;
const CMD_RESET: u32 = 6;
const CMD_CLOSE: u32 = 7;
const CMD_CLICK_THROUGH: u32 = 9;

impl PinState {
    pub(crate) fn show_context_menu(&mut self, hwnd: HWND) {
        unsafe {
            let Ok(menu) = CreatePopupMenu() else { return };
            if self.source_text.is_some() {
                let _ = AppendMenuW(menu, MF_STRING, CMD_COPY as usize, w!("复制原始文本 (Ctrl+C)"));
                let _ = AppendMenuW(menu, MF_STRING, CMD_COPY_IMG as usize, w!("复制为图片"));
            } else {
                let _ = AppendMenuW(menu, MF_STRING, CMD_COPY as usize, w!("复制图片 (Ctrl+C)"));
            }
            let _ = AppendMenuW(menu, MF_STRING, CMD_SAVE as usize, w!("另存为图片 (Ctrl+S)"));
            let _ = AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null());
            if self.source_text.is_none() {
                let _ = AppendMenuW(menu, MF_STRING, CMD_OCR as usize, w!("OCR 识图取字 (O)"));
            }
            let _ = AppendMenuW(
                menu,
                MF_STRING,
                CMD_TRANSLATE as usize,
                if self.source_text.is_some() { w!("翻译原文 (L)") } else { w!("截图翻译 (L)") },
            );
            let _ = AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null());
            let ghost_flag = if self.click_through { MF_STRING | MF_CHECKED } else { MF_STRING | MF_UNCHECKED };
            let _ = AppendMenuW(menu, ghost_flag, CMD_CLICK_THROUGH as usize, w!("鼠标穿透 (按住 Alt 可恢复操作)  Alt+X"));
            let top_flag = if self.topmost { MF_STRING | MF_CHECKED } else { MF_STRING | MF_UNCHECKED };
            let _ = AppendMenuW(menu, top_flag, CMD_TOPMOST as usize, w!("窗口置顶 (Topmost)"));
            let _ = AppendMenuW(menu, MF_STRING, CMD_RESET as usize, w!("重置 100% 尺寸与不透明度"));
            let _ = AppendMenuW(menu, MF_STRING | MF_GRAYED, 0, w!("滚轮滚动 · Ctrl 缩放 · Alt 透明 · PgUp/PgDn"));
            let _ = AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null());
            let _ = AppendMenuW(menu, MF_STRING, CMD_CLOSE as usize, w!("关闭贴图 (双击 / 中键 / Esc)"));

            let mut pt = POINT::default();
            let _ = GetCursorPos(&mut pt);
            let _ = SetForegroundWindow(hwnd);
            let cmd = TrackPopupMenu(menu, TPM_LEFTALIGN | TPM_RETURNCMD, pt.x, pt.y, Some(0), hwnd, None).0 as u32;
            let _ = DestroyMenu(menu);

            match cmd {
                CMD_COPY => {
                    if let Some(txt) = &self.source_text {
                        copy_text_to_clipboard(txt);
                    } else {
                        let _ = copy_bgra_to_clipboard(self.img_w, self.img_h, &self.bgra);
                    }
                }
                CMD_COPY_IMG => { let _ = copy_bgra_to_clipboard(self.img_w, self.img_h, &self.bgra); }
                CMD_SAVE => self.save_image_interactive(hwnd),
                CMD_OCR => { let _ = handoff_to_ocr_or_translate(self.img_w, self.img_h, &self.bgra, false); }
                CMD_TRANSLATE => {
                    if let Some(txt) = &self.source_text {
                        handoff_text_to_translator(txt);
                    } else {
                        let _ = handoff_to_ocr_or_translate(self.img_w, self.img_h, &self.bgra, true);
                    }
                }
                CMD_CLICK_THROUGH => self.set_click_through(hwnd, !self.click_through),
                CMD_TOPMOST => {
                    self.topmost = !self.topmost;
                    let after = if self.topmost { HWND_TOPMOST } else { HWND_NOTOPMOST };
                    let _ = SetWindowPos(hwnd, Some(after), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
                }
                CMD_RESET => {
                    if self.click_through {
                        self.set_click_through(hwnd, false);
                    }
                    self.opacity_pct = 100;
                    self.apply_opacity(hwnd);
                    self.apply_zoom(hwnd, 1.0, None);
                }
                CMD_CLOSE => { let _ = DestroyWindow(hwnd); }
                _ => {}
            }
        }
    }

    pub(crate) fn save_image_interactive(&self, hwnd: HWND) {
        let top = |z| unsafe { let _ = SetWindowPos(hwnd, Some(z), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE); };
        if self.topmost { top(HWND_NOTOPMOST); }
        if let Some(path) = prompt_save_image_path(Some(hwnd), &self.save_dir) {
            let _ = save_bgra_by_path(&path, self.img_w, self.img_h, &self.bgra);
        }
        if self.topmost { top(HWND_TOPMOST); }
    }

    pub(crate) fn paint(&self, hwnd: HWND) {
        let mut ps = PAINTSTRUCT::default();
        let hdc = unsafe { BeginPaint(hwnd, &mut ps) };
        let mut rc = RECT::default();
        unsafe { let _ = GetClientRect(hwnd, &mut rc); }
        let cw = (rc.right - rc.left).max(1);
        let ch = (rc.bottom - rc.top).max(1);
        let bmi = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: self.img_w as i32,
                biHeight: -(self.img_h as i32),
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };
        // Master-pixel contract: crop the source instead of stretching a long pin into the window.
        let (sx, sy, sw, sh) =
            pin_view::visible_source(self.img_w, self.img_h, self.scale, self.view_x, self.view_y, cw, ch);
        unsafe {
            let _ = SetStretchBltMode(hdc, HALFTONE);
            StretchDIBits(
                hdc, 0, 0, cw, ch, sx, sy, sw, sh,
                Some(self.bgra.as_ptr() as *const std::ffi::c_void), &bmi, DIB_RGB_COLORS, SRCCOPY,
            );
            let outer_brush = CreateSolidBrush(COLORREF(0x003B_291E));
            let _ = FrameRect(hdc, &rc, outer_brush);
            let _ = DeleteObject(outer_brush.into());
            if cw > 4 && ch > 4 {
                let inner = RECT { left: 1, top: 1, right: cw - 1, bottom: ch - 1 };
                let border_col = if self.click_through { 0x00F6_5C8B } else { 0x00F6_823B };
                let accent_brush = CreateSolidBrush(COLORREF(border_col));
                let _ = FrameRect(hdc, &inner, accent_brush);
                let _ = DeleteObject(accent_brush.into());
            }
            let _ = EndPaint(hwnd, &ps);
        }
    }
}

fn key_down(vk: VIRTUAL_KEY) -> bool {
    unsafe { (GetKeyState(vk.0 as i32) as u16 & 0x8000) != 0 }
}

impl PinState {
    fn client_size(&self, hwnd: HWND) -> (i32, i32) {
        let mut rc = RECT::default();
        unsafe { let _ = GetClientRect(hwnd, &mut rc); }
        ((rc.right - rc.left).max(1), (rc.bottom - rc.top).max(1))
    }

    /// Scrolls the viewport by a source-pixel delta, clamped to the image bounds.
    pub(crate) fn scroll_by(&mut self, hwnd: HWND, dx: i32, dy: i32) {
        let (cw, ch) = self.client_size(hwnd);
        let (nx, ny) = pin_view::clamp_view(
            self.img_w, self.img_h, self.scale, cw, ch, self.view_x + dx, self.view_y + dy,
        );
        if (nx, ny) != (self.view_x, self.view_y) {
            self.view_x = nx;
            self.view_y = ny;
            unsafe { let _ = InvalidateRect(Some(hwnd), None, false); }
        }
    }

    /// Wheel scrolls a long pin; Ctrl zooms (the platform convention) and Alt dims.
    pub(crate) fn on_wheel(&mut self, hwnd: HWND, delta: i16) {
        if key_down(VK_MENU) {
            let next = if delta > 0 {
                self.opacity_pct.saturating_add(10).min(100)
            } else {
                self.opacity_pct.saturating_sub(10).max(20)
            };
            if next != self.opacity_pct {
                self.opacity_pct = next;
                self.apply_opacity(hwnd);
            }
            return;
        }
        let (cw, ch) = self.client_size(hwnd);
        let (can_x, can_y) = pin_view::can_scroll(self.img_w, self.img_h, self.scale, cw, ch);
        if key_down(VK_CONTROL) || (!can_x && !can_y) {
            let mut cur = POINT::default();
            unsafe { let _ = GetCursorPos(&mut cur); }
            self.apply_zoom(hwnd, pin_view::zoom_step(self.scale, delta), Some(cur));
            return;
        }
        // Sub-notch (precision wheel) deltas scroll proportionally instead of one full page step.
        let notches = ((delta as f32).abs() / 120.0).clamp(0.2, 3.0);
        let step = ((132.0 / self.scale.max(0.05)) * notches).round() as i32;
        let step = step.max(1);
        let sign = if delta > 0 { -1 } else { 1 };
        if can_y && !(key_down(VK_SHIFT) && can_x) {
            self.scroll_by(hwnd, 0, sign * step);
        } else {
            self.scroll_by(hwnd, sign * step, 0);
        }
    }

    /// Page/arrow keys scroll a long pin; returns false for any other key.
    pub(crate) fn on_scroll_key(&mut self, hwnd: HWND, vk: u16) -> bool {
        let (cw, ch) = self.client_size(hwnd);
        let (can_x, can_y) = pin_view::can_scroll(self.img_w, self.img_h, self.scale, cw, ch);
        if !can_x && !can_y {
            return false;
        }
        let page = ((ch as f32 / self.scale.max(0.05)).round() as i32).max(1);
        let line = ((48.0 / self.scale.max(0.05)).round() as i32).max(1);
        let (dx, dy) = match vk {
            v if v == VK_PRIOR.0 => (0, -page),
            v if v == VK_NEXT.0 => (0, page),
            v if v == VK_HOME.0 => (-i32::MAX / 4, -i32::MAX / 4),
            v if v == VK_END.0 => (i32::MAX / 4, i32::MAX / 4),
            v if v == VK_UP.0 => (0, -line),
            v if v == VK_DOWN.0 => (0, line),
            v if v == VK_LEFT.0 => (-line, 0),
            v if v == VK_RIGHT.0 => (line, 0),
            _ => return false,
        };
        self.scroll_by(hwnd, dx, dy);
        true
    }
}

