//! Context menu, wheel/scroll handlers & reset actions for Windows Pin windows.

#![cfg(windows)]

use crate::export::{handoff_to_ocr_or_translate, save_bgra_by_path};
use crate::pin_view;
use crate::pin_window::PinState;
use crate::save_dialog::prompt_save_image_path;
use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::{HWND, POINT};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetKeyState, VIRTUAL_KEY, VK_CONTROL, VK_DOWN, VK_END, VK_HOME, VK_LEFT, VK_MENU, VK_NEXT,
    VK_PRIOR, VK_RIGHT, VK_SHIFT, VK_UP,
};
use windows::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CreatePopupMenu, DestroyMenu, GetCursorPos, SetForegroundWindow,
    SetWindowPos, TrackPopupMenu, HWND_NOTOPMOST, HWND_TOPMOST, MF_CHECKED, MF_GRAYED,
    MF_SEPARATOR, MF_STRING, MF_UNCHECKED, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, TPM_LEFTALIGN,
    TPM_RETURNCMD,
};

const CMD_COPY: u32 = 1;
const CMD_SAVE: u32 = 2;
const CMD_OCR_WIN: u32 = 3;
const CMD_TRANSLATE: u32 = 4;
const CMD_TOPMOST: u32 = 5;
const CMD_RESET: u32 = 6;
const CMD_CLOSE: u32 = 7;
const CMD_COPY_IMG: u32 = 8;
const CMD_CLICK_THROUGH: u32 = 9;
const CMD_COPY_VIEW: u32 = 10;
const CMD_COPY_COLOR: u32 = 11;
const CMD_SILENT_OCR: u32 = 12;
const CMD_LIVE_OCR: u32 = 13;
const CMD_FIT: u32 = 14;
const CMD_MINI: u32 = 15;
const CMD_FILTER: u32 = 16;
const CMD_GRID: u32 = 17;
const CMD_OP_DOWN: u32 = 18;
const CMD_OP_UP: u32 = 19;
const CMD_ZOOM_100: u32 = 20;
const CMD_REOPEN_LAST: u32 = 21;

fn key_down(vk: VIRTUAL_KEY) -> bool {
    unsafe { (GetKeyState(vk.0 as i32) as u16 & 0x8000) != 0 }
}

fn wide_z(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

impl PinState {
    pub(crate) fn reset_all(&mut self, hwnd: HWND) {
        if self.click_through {
            self.set_click_through(hwnd, false);
        }
        self.opacity_pct = 100;
        self.apply_opacity(hwnd);
        self.apply_zoom(hwnd, 1.0, None);
    }

    pub(crate) fn show_context_menu(&mut self, hwnd: HWND) {
        unsafe {
            let Ok(menu) = CreatePopupMenu() else { return };
            let has_sel = self.ocr.has_selection();
            if has_sel {
                let _ = AppendMenuW(menu, MF_STRING, CMD_COPY as usize, w!("复制选中文本 (Ctrl+C)"));
                let _ = AppendMenuW(menu, MF_STRING, CMD_COPY_IMG as usize, w!("复制原图 (PNG+位图)"));
            } else if self.source_text.is_some() {
                let _ = AppendMenuW(menu, MF_STRING, CMD_COPY as usize, w!("复制原始文本 (Ctrl+C)"));
                let _ = AppendMenuW(menu, MF_STRING, CMD_COPY_IMG as usize, w!("复制为图片"));
            } else {
                let _ = AppendMenuW(menu, MF_STRING, CMD_COPY as usize, w!("复制原图 (PNG+位图)  Ctrl+C"));
                let _ = AppendMenuW(menu, MF_STRING, CMD_COPY_VIEW as usize, w!("复制当前视野/缩放图  Ctrl+Shift+C"));
            }
            let _ = AppendMenuW(menu, MF_STRING, CMD_COPY_COLOR as usize, w!("复制色值 (C / Shift+C 切格式)"));
            let _ = AppendMenuW(menu, MF_STRING, CMD_SAVE as usize, w!("另存为图片 (Ctrl+S)"));
            let _ = AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null());
            let live_flag = if self.ocr.active { MF_STRING | MF_CHECKED } else { MF_STRING | MF_UNCHECKED };
            let _ = AppendMenuW(menu, live_flag, CMD_LIVE_OCR as usize, w!("划选文字模式 (T)"));
            if self.source_text.is_none() {
                let _ = AppendMenuW(menu, MF_STRING, CMD_SILENT_OCR as usize, w!("静默识别并复制文字 (Shift+O)"));
                let _ = AppendMenuW(menu, MF_STRING, CMD_OCR_WIN as usize, w!("OCR 识图审校窗 (O)"));
            }
            let _ = AppendMenuW(
                menu, MF_STRING, CMD_TRANSLATE as usize,
                if has_sel { w!("翻译选中文本 (L)") } else if self.source_text.is_some() { w!("翻译原文 (L)") } else { w!("截图翻译 (L)") },
            );
            let _ = AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null());
            let _ = AppendMenuW(menu, MF_STRING, CMD_ZOOM_100 as usize, w!("100% 原始尺寸 (1 / 0)"));
            let _ = AppendMenuW(menu, MF_STRING, CMD_FIT as usize, w!("适配屏幕 (Shift+0)"));
            let mini_flag = if self.mini_thumb.is_some() { MF_STRING | MF_CHECKED } else { MF_STRING | MF_UNCHECKED };
            let _ = AppendMenuW(menu, mini_flag, CMD_MINI as usize, w!("迷你缩略图 (M)"));
            let filt_lbl = wide_z(&format!("渲染模式: {} (P)", self.filter_mode.label()));
            let _ = AppendMenuW(menu, MF_STRING, CMD_FILTER as usize, PCWSTR(filt_lbl.as_ptr()));
            let grid_flag = if self.show_pixel_grid { MF_STRING | MF_CHECKED } else { MF_STRING | MF_UNCHECKED };
            let _ = AppendMenuW(menu, grid_flag, CMD_GRID as usize, w!("高倍显示像素网格 (>=400%)"));
            let op_down = wide_z(&format!("降低透明度 -15% (当前 {}%)", self.opacity_pct));
            let _ = AppendMenuW(menu, MF_STRING, CMD_OP_DOWN as usize, PCWSTR(op_down.as_ptr()));
            let _ = AppendMenuW(menu, MF_STRING, CMD_OP_UP as usize, w!("提高透明度 +15%"));
            let _ = AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null());
            let ghost_flag = if self.click_through { MF_STRING | MF_CHECKED } else { MF_STRING | MF_UNCHECKED };
            let _ = AppendMenuW(menu, ghost_flag, CMD_CLICK_THROUGH as usize, w!("鼠标穿透 (按住 Alt 恢复)  Alt+X"));
            let top_flag = if self.topmost { MF_STRING | MF_CHECKED } else { MF_STRING | MF_UNCHECKED };
            let _ = AppendMenuW(menu, top_flag, CMD_TOPMOST as usize, w!("窗口置顶 (Topmost)"));
            let _ = AppendMenuW(menu, MF_STRING, CMD_RESET as usize, w!("重置 100% 与不透明度 (R)"));
            let _ = AppendMenuW(menu, MF_STRING | MF_GRAYED, 0, w!("Alt+拖局部复制 · 空格/中键拖漫游 · +/- 缩放"));
            let _ = AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null());
            let reopen_flag = if crate::pin_history::has_closed_pins() { MF_STRING } else { MF_STRING | MF_GRAYED };
            let _ = AppendMenuW(menu, reopen_flag, CMD_REOPEN_LAST as usize, w!("↺ 恢复刚关闭的贴图\tCtrl+Shift+Z"));
            let _ = AppendMenuW(menu, MF_STRING, CMD_CLOSE as usize, w!("关闭贴图 (双击 / 中键 / Esc)"));

            let mut pt = POINT::default();
            let _ = GetCursorPos(&mut pt);
            let _ = SetForegroundWindow(hwnd);
            let cmd = TrackPopupMenu(menu, TPM_LEFTALIGN | TPM_RETURNCMD, pt.x, pt.y, Some(0), hwnd, None).0 as u32;
            let _ = DestroyMenu(menu);

            match cmd {
                CMD_COPY => self.copy_primary(hwnd),
                CMD_COPY_IMG => self.copy_full_image(hwnd),
                CMD_COPY_VIEW => self.copy_current_view(hwnd),
                CMD_COPY_COLOR => self.copy_color_at_cursor(hwnd, false),
                CMD_SAVE => self.save_image_interactive(hwnd),
                CMD_LIVE_OCR => self.toggle_live_ocr(hwnd),
                CMD_SILENT_OCR => self.start_silent_ocr(hwnd),
                CMD_OCR_WIN => { let _ = handoff_to_ocr_or_translate(self.img_w, self.img_h, &self.bgra, false); }
                CMD_TRANSLATE => self.start_async_translate(hwnd),
                CMD_ZOOM_100 => self.apply_zoom(hwnd, 1.0, None),
                CMD_FIT => self.fit_to_screen(hwnd),
                CMD_MINI => self.toggle_mini_thumb(hwnd),
                CMD_FILTER => { self.filter_mode = self.filter_mode.next(); self.show_toast(hwnd, format!("渲染: {}", self.filter_mode.label())); }
                CMD_GRID => { self.show_pixel_grid = !self.show_pixel_grid; self.show_toast(hwnd, if self.show_pixel_grid { "像素网格已开" } else { "像素网格已关" }); }
                CMD_OP_DOWN => { self.opacity_pct = self.opacity_pct.saturating_sub(15).max(20); self.apply_opacity(hwnd); self.show_toast(hwnd, format!("透明度 {}%", self.opacity_pct)); }
                CMD_OP_UP => { self.opacity_pct = self.opacity_pct.saturating_add(15).min(100); self.apply_opacity(hwnd); self.show_toast(hwnd, format!("透明度 {}%", self.opacity_pct)); }
                CMD_CLICK_THROUGH => self.set_click_through(hwnd, !self.click_through),
                CMD_TOPMOST => {
                    self.topmost = !self.topmost;
                    let after = if self.topmost { HWND_TOPMOST } else { HWND_NOTOPMOST };
                    let _ = SetWindowPos(hwnd, Some(after), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
                }
                CMD_RESET => self.reset_all(hwnd),
                CMD_REOPEN_LAST => self.reopen_last_pin(hwnd),
                CMD_CLOSE => self.close_pin(hwnd),
                _ => {}
            }
        }
    }

    pub(crate) fn save_image_interactive(&mut self, hwnd: HWND) {
        let top = |z| unsafe { let _ = SetWindowPos(hwnd, Some(z), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE); };
        if self.topmost { top(HWND_NOTOPMOST); }
        let res = prompt_save_image_path(Some(hwnd), &self.save_dir)
            .map(|path| save_bgra_by_path(&path, self.img_w, self.img_h, &self.bgra));
        if self.topmost { top(HWND_TOPMOST); }
        match res {
            Some(Ok(())) => { self.trigger_copy_flash(hwnd); self.show_toast(hwnd, "✓ 已保存图片"); }
            Some(Err(e)) => self.show_toast(hwnd, format!("保存失败: {e}")),
            None => {}
        }
    }

    pub(crate) fn scroll_by(&mut self, hwnd: HWND, dx: f32, dy: f32) {
        let (nx, ny) = pin_view::clamp_view_f32(self.img_w, self.img_h, self.scale, self.win_w, self.win_h, self.view_x + dx, self.view_y + dy);
        if (nx - self.view_x).abs() > 0.2 || (ny - self.view_y).abs() > 0.2 {
            (self.view_x, self.view_y) = (nx, ny);
            self.schedule_hq_refine(hwnd);
            self.request_present(hwnd, true);
        }
    }

    pub(crate) fn on_wheel(&mut self, hwnd: HWND, delta: i16, ev_cursor: POINT) {
        if key_down(VK_MENU) {
            let next = if delta > 0 { self.opacity_pct.saturating_add(10).min(100) } else { self.opacity_pct.saturating_sub(10).max(20) };
            if next != self.opacity_pct {
                self.opacity_pct = next;
                self.apply_opacity(hwnd);
            }
            self.show_toast_throttled(hwnd, format!("透明度 {}%", self.opacity_pct));
            return;
        }
        let (can_x, can_y) = pin_view::can_scroll(self.img_w, self.img_h, self.scale, self.win_w, self.win_h);
        let shift = key_down(VK_SHIFT);
        let scroll_mode = (shift && (can_x || can_y))
            || pin_view::should_wheel_scroll(key_down(VK_CONTROL), self.is_long_initial, can_x, can_y);
        if !scroll_mode {
            self.apply_zoom(hwnd, pin_view::zoom_step(self.scale, delta), Some(ev_cursor));
            return;
        }
        let notches = ((delta as f32).abs() / 120.0).clamp(0.2, 3.0);
        let step = ((132.0 / self.scale.max(0.05)) * notches).max(1.0);
        let sign = if delta > 0 { -1.0 } else { 1.0 };
        if can_y && !(shift && can_x) {
            self.scroll_by(hwnd, 0.0, sign * step);
        } else {
            self.scroll_by(hwnd, sign * step, 0.0);
        }
    }

    pub(crate) fn on_scroll_key(&mut self, hwnd: HWND, vk: u16) -> bool {
        let (can_x, can_y) = pin_view::can_scroll(self.img_w, self.img_h, self.scale, self.win_w, self.win_h);
        if !can_x && !can_y { return false; }
        let page = (self.win_h as f32 / self.scale.max(0.05)).max(1.0);
        let line = (48.0 / self.scale.max(0.05)).max(1.0);
        let (dx, dy) = match vk {
            v if v == VK_PRIOR.0 => (0.0, -page),
            v if v == VK_NEXT.0 => (0.0, page),
            v if v == VK_HOME.0 => (-1e9, -1e9),
            v if v == VK_END.0 => (1e9, 1e9),
            v if v == VK_UP.0 => (0.0, -line),
            v if v == VK_DOWN.0 => (0.0, line),
            v if v == VK_LEFT.0 => (-line, 0.0),
            v if v == VK_RIGHT.0 => (line, 0.0),
            _ => return false,
        };
        self.scroll_by(hwnd, dx, dy);
        true
    }
}
