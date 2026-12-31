//! Native borderless topmost Pin-to-Desktop (`贴图`) window lifecycle, atomic layered zoom,
//! mini-thumb fold, subpixel viewport & timers.

#![cfg(windows)]

use crate::pin_card::resolve_ui_font_face;
use crate::pin_clipboard::{clamp_pin_origin, compute_pin_zoom_origin, virtual_desktop_rect};
use crate::pin_input::pin_wndproc;
use crate::pin_ocr_select::{OcrWordBox, PinOcrOverlay};
use crate::pin_render::{PinRenderCache, PIN_SHADOW_PAD};
use crate::pin_resample::{ColorCopyFormat, PixelFilterMode};
use crate::pin_view::{self, MiniThumbState, ResizeEdge};
use crate::screen::ScreenRect;
use std::sync::mpsc::Receiver;
use std::time::Instant;
use tomoyo_core::dwrite::{create_dwrite_font, DWriteFont};
use tomoyo_core::TomoyoConfig;
use windows::core::{w, BOOL};
use windows::Win32::Foundation::{HWND, LPARAM, POINT, RECT};
use windows::Win32::Graphics::Gdi::{GetMonitorInfoW, MonitorFromPoint, MONITORINFO, MONITOR_DEFAULTTONEAREST};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DispatchMessageW, EnumWindows, GetClassNameW, GetCursorPos, GetMessageW,
    GetSystemMetrics, GetWindowLongPtrW, GetWindowRect, IsWindowVisible, KillTimer, LoadCursorW,
    RegisterClassW, SetTimer, SetWindowLongPtrW, SetWindowPos, ShowWindow, GWL_EXSTYLE,
    GWLP_USERDATA, IDC_SIZEALL, MSG, SM_CXSCREEN, SM_CYSCREEN, SWP_FRAMECHANGED, SWP_NOACTIVATE,
    SWP_NOMOVE, SWP_NOSIZE, SWP_NOZORDER, SW_SHOW, WNDCLASSW, WS_EX_LAYERED, WS_EX_TOOLWINDOW,
    WS_EX_TOPMOST, WS_EX_TRANSPARENT, WS_POPUP,
};

pub(crate) const TIMER_GHOST_PEEK: usize = 801;
pub(crate) const TIMER_PIN_UI: usize = 802;
pub(crate) const TIMER_FRAME_FLUSH: usize = 803;

#[derive(Default, Clone, Copy, PartialEq, Eq)]
pub(crate) enum DragMode {
    #[default]
    None,
    MoveWindow,
    PanView,
    ResizeEdge(ResizeEdge),
    CropSelect,
    OcrSelect,
    PendingClose,
}

#[derive(Default)]
pub(crate) struct DragState {
    pub mode: DragMode,
    pub moved: bool,
    pub start_cursor: POINT,
    pub start_client: POINT,
    pub start_win: RECT,
    pub start_view: (f32, f32),
}

pub(crate) struct PinState {
    pub(crate) img_w: u32,
    pub(crate) img_h: u32,
    pub(crate) bgra: Vec<u8>,
    pub(crate) source_text: Option<String>,
    pub(crate) win_x: i32,
    pub(crate) win_y: i32,
    pub(crate) win_w: i32,
    pub(crate) win_h: i32,
    pub(crate) scale: f32,
    pub(crate) view_x: f32,
    pub(crate) view_y: f32,
    pub(crate) is_long_initial: bool,
    pub(crate) mini_thumb: Option<MiniThumbState>,
    pub(crate) opacity_pct: u8,
    pub(crate) topmost: bool,
    pub(crate) click_through: bool,
    pub(crate) ghost_alt_paused: bool,
    pub(crate) pre_ghost_opacity: u8,
    pub(crate) toggle_msg: u32,
    pub(crate) hidden_by_boss: bool,
    pub(crate) save_dir: String,
    pub(crate) filter_mode: PixelFilterMode,
    pub(crate) show_pixel_grid: bool,
    pub(crate) color_fmt: ColorCopyFormat,
    pub(crate) font: Option<DWriteFont>,
    pub(crate) render_cache: PinRenderCache,
    pub(crate) toast_text: String,
    pub(crate) toast_until: Option<Instant>,
    pub(crate) copy_flash_until: Option<Instant>,
    pub(crate) hq_refine_at: Option<Instant>,
    pub(crate) last_present_at: Option<Instant>,
    pub(crate) present_dirty: bool,
    pub(crate) present_dirty_fast: bool,
    pub(crate) hover_pt: Option<(i32, i32)>,
    pub(crate) pill_hovered: Option<u8>,
    pub(crate) ocr: PinOcrOverlay,
    pub(crate) ocr_hovered: Option<usize>,
    pub(crate) ocr_silent_load: bool,
    pub(crate) ocr_rx: Option<Receiver<Result<serde_json::Value, String>>>,
    pub(crate) silent_ocr_rx: Option<Receiver<Result<usize, String>>>,
    pub(crate) crop_rect: Option<ScreenRect>,
    pub(crate) ui_timer_on: bool,
    pub(crate) drag: DragState,
    pub(crate) saved_on_close: bool,
    pub(crate) last_click_at: Option<Instant>,
    pub(crate) last_click_pt: POINT,
    pub(crate) click_streak: u8,
}

impl PinState {
    pub(crate) fn ensure_ui_timer(&mut self, hwnd: HWND) {
        if !self.ui_timer_on {
            self.ui_timer_on = true;
            unsafe { let _ = SetTimer(Some(hwnd), TIMER_PIN_UI, 60, None); }
        }
    }

    pub(crate) fn stop_ui_timer_if_idle(&mut self, hwnd: HWND) {
        let busy = self.toast_until.is_some() || self.copy_flash_until.is_some()
            || self.hq_refine_at.is_some() || self.ocr_rx.is_some() || self.silent_ocr_rx.is_some();
        if !busy && self.ui_timer_on {
            self.ui_timer_on = false;
            unsafe { let _ = KillTimer(Some(hwnd), TIMER_PIN_UI); }
        }
    }

    pub(crate) fn apply_opacity(&self, hwnd: HWND) {
        self.apply_opacity_layered(hwnd);
    }

    pub(crate) fn apply_zoom(&mut self, hwnd: HWND, new_scale: f32, cursor: Option<POINT>) {
        if self.mini_thumb.is_some() { self.toggle_mini_thumb(hwnd); }
        let old_scale = self.scale;
        let rc = RECT { left: self.win_x, top: self.win_y, right: self.win_x + self.win_w, bottom: self.win_y + self.win_h };
        let center = POINT { x: rc.left + self.win_w / 2, y: rc.top + self.win_h / 2 };
        let work = work_rect_for(center);
        let (nw, nh) = pin_view::zoom_window(
            self.img_w, self.img_h, new_scale,
            ((work.right - work.left) as f32 * pin_view::FIT_RATIO) as i32,
            ((work.bottom - work.top) as f32 * pin_view::FIT_RATIO) as i32,
        );
        let (nx, ny) = compute_pin_zoom_origin(rc, nw, nh, cursor, virtual_desktop_rect());
        let (old_off, new_off) = match cursor.filter(|pt| pt.x >= rc.left && pt.x <= rc.right && pt.y >= rc.top && pt.y <= rc.bottom) {
            Some(pt) => (((pt.x - rc.left) as f32, (pt.y - rc.top) as f32), ((pt.x - nx) as f32, (pt.y - ny) as f32)),
            None => ((self.win_w as f32 * 0.5, self.win_h as f32 * 0.5), (nw as f32 * 0.5, nh as f32 * 0.5)),
        };
        let (vx, vy) = pin_view::anchored_view_f32(
            (self.img_w, self.img_h), (self.view_x, self.view_y), (old_scale, new_scale), old_off, new_off, (nw, nh),
        );
        (self.scale, self.view_x, self.view_y) = (new_scale, vx, vy);
        (self.win_x, self.win_y, self.win_w, self.win_h) = (nx, ny, nw, nh);
        self.schedule_hq_refine(hwnd);
        self.show_toast_throttled(hwnd, format!("{}%", (new_scale * 100.0).round() as i32));
    }

    pub(crate) fn fit_to_screen(&mut self, hwnd: HWND) {
        self.mini_thumb = None;
        let work = work_rect_for(POINT { x: self.win_x + self.win_w / 2, y: self.win_y + self.win_h / 2 });
        let (s, nw, nh) = pin_view::fit_pin(self.img_w, self.img_h, work.right - work.left, work.bottom - work.top);
        let (nx, ny) = clamp_pin_origin(self.win_x, self.win_y, nw, nh, virtual_desktop_rect());
        (self.scale, self.view_x, self.view_y) = (s, 0.0, 0.0);
        (self.win_x, self.win_y, self.win_w, self.win_h) = (nx, ny, nw, nh);
        self.schedule_hq_refine(hwnd);
        self.show_toast(hwnd, format!("适配 {}%", (s * 100.0).round() as i32));
    }

    pub(crate) fn toggle_mini_thumb(&mut self, hwnd: HWND) {
        if let Some(prev) = self.mini_thumb.take() {
            let work = work_rect_for(POINT { x: self.win_x, y: self.win_y });
            let (nw, nh) = pin_view::zoom_window(
                self.img_w, self.img_h, prev.scale,
                ((work.right - work.left) as f32 * pin_view::FIT_RATIO) as i32,
                ((work.bottom - work.top) as f32 * pin_view::FIT_RATIO) as i32,
            );
            let (nx, ny) = clamp_pin_origin(self.win_x, self.win_y, nw, nh, virtual_desktop_rect());
            (self.scale, self.view_x, self.view_y) = (prev.scale, prev.view_x as f32, prev.view_y as f32);
            (self.win_x, self.win_y, self.win_w, self.win_h) = (nx, ny, nw, nh);
            self.schedule_hq_refine(hwnd);
            self.show_toast(hwnd, format!("已还原 {}%", (prev.scale * 100.0).round() as i32));
        } else {
            let (tw, th) = pin_view::mini_thumb_size(self.img_w, self.img_h);
            self.mini_thumb = Some(MiniThumbState {
                scale: self.scale, view_x: self.view_x.round() as i32, view_y: self.view_y.round() as i32,
            });
            (self.win_w, self.win_h) = (tw, th);
            self.present_layered(hwnd, false);
        }
    }

    pub(crate) fn set_click_through(&mut self, hwnd: HWND, enable: bool) {
        if enable == self.click_through { return; }
        self.click_through = enable;
        self.ghost_alt_paused = false;
        if enable {
            self.pre_ghost_opacity = self.opacity_pct;
            if self.opacity_pct > 80 { self.opacity_pct = 75; }
            set_transparent_ex_style(hwnd, true);
            unsafe { let _ = SetTimer(Some(hwnd), TIMER_GHOST_PEEK, 120, None); }
            self.show_toast(hwnd, "鼠标穿透 · 按住 Alt 恢复操作");
        } else {
            unsafe { let _ = KillTimer(Some(hwnd), TIMER_GHOST_PEEK); }
            set_transparent_ex_style(hwnd, false);
            self.opacity_pct = self.pre_ghost_opacity;
            self.show_toast(hwnd, "已取消鼠标穿透");
        }
    }
}

pub(crate) fn work_rect_for(anchor: POINT) -> RECT {
    let mut mi = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
    unsafe {
        if GetMonitorInfoW(MonitorFromPoint(anchor, MONITOR_DEFAULTTONEAREST), &mut mi).as_bool() {
            mi.rcWork
        } else {
            RECT { left: 0, top: 0, right: GetSystemMetrics(SM_CXSCREEN).max(640), bottom: GetSystemMetrics(SM_CYSCREEN).max(480) }
        }
    }
}

pub(crate) fn set_transparent_ex_style(hwnd: HWND, transparent: bool) {
    unsafe {
        let cur = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
        let flag = WS_EX_TRANSPARENT.0 as isize;
        let next = if transparent { cur | flag } else { cur & !flag };
        if next != cur {
            SetWindowLongPtrW(hwnd, GWL_EXSTYLE, next);
            let _ = SetWindowPos(hwnd, None, 0, 0, 0, 0, SWP_FRAMECHANGED | SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE);
        }
    }
}

pub fn run_pin_window(width: u32, height: u32, bgra: Vec<u8>, screen_x: i32, screen_y: i32) -> Result<(), String> {
    run_pin_window_with_boxes(width, height, bgra, screen_x, screen_y, None, Vec::new())
}

pub fn run_pin_window_with_boxes(
    width: u32, height: u32, bgra: Vec<u8>, screen_x: i32, screen_y: i32,
    source_text: Option<String>, text_boxes: Vec<OcrWordBox>,
) -> Result<(), String> {
    run_pin_window_inner(width, height, bgra, screen_x, screen_y, source_text, text_boxes, None)
}

pub fn run_restored_pin_window(snap: crate::pin_history::RestoredPin) -> Result<(), String> {
    let boxes = snap.meta.text_boxes.iter().cloned().map(OcrWordBox::from).collect();
    run_pin_window_inner(
        snap.meta.width, snap.meta.height, snap.bgra,
        snap.meta.win_x, snap.meta.win_y, snap.meta.source_text.clone(), boxes, Some(snap.meta),
    )
}

#[allow(clippy::too_many_arguments)]
fn run_pin_window_inner(
    width: u32, height: u32, bgra: Vec<u8>, screen_x: i32, screen_y: i32,
    source_text: Option<String>, text_boxes: Vec<OcrWordBox>,
    restore: Option<crate::pin_history::ClosedPinMeta>,
) -> Result<(), String> {
    let cfg = TomoyoConfig::load_or_create();
    unsafe {
        let hinst = GetModuleHandleW(None).map_err(|e| format!("{e}"))?;
        let cls = w!("TomoyoPinWindowClass");
        let _ = RegisterClassW(&WNDCLASSW {
            style: Default::default(), lpfnWndProc: Some(pin_wndproc), hInstance: hinst.into(),
            hCursor: LoadCursorW(None, IDC_SIZEALL).unwrap_or_default(), lpszClassName: cls, ..Default::default()
        });
        let mut cur = POINT::default();
        let _ = GetCursorPos(&mut cur);
        let cap = cfg.capture.with_plugin_overrides(cfg.plugin_settings.get(tomoyo_core::PLUGIN_CAPTURE));
        let existing = collect_existing_pin_origins();
        let (px, py, init_w, init_h, init_scale, view_x, view_y, is_long_initial, init_op, topmost) = if let Some(ref m) = restore {
            let (rw, rh) = (m.win_w.max(48), m.win_h.max(32));
            let work = work_rect_for(POINT { x: m.win_x + rw / 2, y: m.win_y + rh / 2 });
            let (nx, ny) = clamp_pin_origin(m.win_x, m.win_y, rw, rh, virtual_desktop_rect());
            let (nx, ny) = cascade_pin_origin(nx, ny, rw, rh, work, &existing);
            let (vx, vy) = pin_view::clamp_view_f32(width, height, m.scale.clamp(0.05, 8.0), rw, rh, m.view_x, m.view_y);
            (nx, ny, rw, rh, m.scale.clamp(0.05, 8.0), vx, vy, m.is_long_initial, m.opacity_pct.clamp(20, 100), m.topmost)
        } else {
            let work = work_rect_for(if screen_x == i32::MIN { cur } else { POINT { x: screen_x, y: screen_y } });
            let (s, w, h) = pin_view::fit_pin(width, height, (work.right - work.left).max(640), (work.bottom - work.top).max(480));
            let (can_x, can_y) = pin_view::can_scroll(width, height, s, w, h);
            let base_x = (if screen_x == i32::MIN { cur.x - w / 2 } else { screen_x }).clamp(work.left + 16, (work.right - w - 16).max(work.left + 16));
            let base_y = (if screen_y == i32::MIN { cur.y - h / 2 } else { screen_y }).clamp(work.top + 16, (work.bottom - h - 16).max(work.top + 16));
            let (x, y) = if screen_x == i32::MIN || screen_y == i32::MIN {
                cascade_pin_origin(base_x, base_y, w, h, work, &existing)
            } else { (base_x, base_y) };
            (x, y, w, h, s, 0.0, 0.0, can_x || can_y, cap.pin_opacity.clamp(30, 100), true)
        };
        let ocr = if !text_boxes.is_empty() {
            PinOcrOverlay::from_boxes(text_boxes, source_text.clone().unwrap_or_default())
        } else { PinOcrOverlay::default() };
        let mut st = Box::new(PinState {
            img_w: width, img_h: height, bgra, source_text, win_x: px, win_y: py, win_w: init_w, win_h: init_h,
            scale: init_scale, view_x, view_y, is_long_initial, mini_thumb: None,
            opacity_pct: init_op, topmost, click_through: false, ghost_alt_paused: false,
            pre_ghost_opacity: init_op, toggle_msg: crate::region_prefs::toggle_all_pins_msg(),
            hidden_by_boss: false, save_dir: cap.save_dir, filter_mode: PixelFilterMode::Auto,
            show_pixel_grid: true, color_fmt: ColorCopyFormat::Hex,
            font: create_dwrite_font(resolve_ui_font_face(), 12.0, 400), render_cache: PinRenderCache::default(),
            toast_text: String::new(), toast_until: None, copy_flash_until: None, hq_refine_at: None,
            last_present_at: None, present_dirty: false, present_dirty_fast: false,
            hover_pt: None, pill_hovered: None, ocr, ocr_hovered: None, ocr_silent_load: false,
            ocr_rx: None, silent_ocr_rx: None, crop_rect: None, ui_timer_on: false, drag: DragState::default(),
            saved_on_close: false, last_click_at: None, last_click_pt: POINT::default(), click_streak: 0,
        });
        let ex_style = WS_EX_TOOLWINDOW | WS_EX_LAYERED | if topmost { WS_EX_TOPMOST } else { Default::default() };
        let hwnd = CreateWindowExW(
            ex_style, cls, w!("Tomoyo Pin"), WS_POPUP,
            px - PIN_SHADOW_PAD, py - PIN_SHADOW_PAD, init_w + PIN_SHADOW_PAD * 2, init_h + PIN_SHADOW_PAD * 2,
            None, None, Some(hinst.into()), None,
        ).map_err(|e| format!("CreateWindowExW pin failed: {e}"))?;
        SetWindowLongPtrW(hwnd, GWLP_USERDATA, &mut *st as *mut PinState as isize);
        crate::overlay_ime::disable_ime_for_window(hwnd);
        st.present_layered(hwnd, false);
        let _ = ShowWindow(hwnd, SW_SHOW);
        st.start_auto_bg_ocr(hwnd);
        let mut msg = MSG::default();
        while GetMessageW(&mut msg, None, 0, 0).into() { DispatchMessageW(&msg); }
    }
    Ok(())
}

fn collect_existing_pin_origins() -> Vec<(i32, i32)> {
    unsafe extern "system" fn visit(hwnd: HWND, lparam: LPARAM) -> BOOL {
        unsafe {
            if !IsWindowVisible(hwnd).as_bool() { return BOOL(1); }
            let mut buf = [0u16; 32];
            let len = GetClassNameW(hwnd, &mut buf);
            if len > 0 && &buf[..len as usize] == "TomoyoPinWindowClass".encode_utf16().collect::<Vec<_>>().as_slice() {
                let mut rc = RECT::default();
                if GetWindowRect(hwnd, &mut rc).is_ok() {
                    (*(lparam.0 as *mut Vec<(i32, i32)>)).push((rc.left + PIN_SHADOW_PAD, rc.top + PIN_SHADOW_PAD));
                }
            }
            BOOL(1)
        }
    }
    let mut out = Vec::new();
    unsafe { let _ = EnumWindows(Some(visit), LPARAM(&mut out as *mut Vec<(i32, i32)> as isize)); }
    out
}

pub(crate) fn cascade_pin_origin(mut x: i32, mut y: i32, w: i32, h: i32, work: RECT, existing: &[(i32, i32)]) -> (i32, i32) {
    let (min_x, max_x) = (work.left + 16, (work.right - w - 16).max(work.left + 16));
    let (min_y, max_y) = (work.top + 16, (work.bottom - h - 16).max(work.top + 16));
    for step in 0..16 {
        if !existing.iter().any(|&(ox, oy)| (ox - x).abs() <= 14 && (oy - y).abs() <= 14) { break; }
        x += 28; y += 28;
        if x > max_x || y > max_y { x = (work.left + 24 + (step % 4) * 28).clamp(min_x, max_x); y = (work.top + 24 + (step % 4) * 28).clamp(min_y, max_y); }
    }
    (x.clamp(min_x, max_x), y.clamp(min_y, max_y))
}

#[cfg(test)]
mod cascade_tests {
    use super::*;
    #[test]
    fn cascades_overlapping_pins_inside_work_area() {
        let work = RECT { left: 0, top: 0, right: 1000, bottom: 800 };
        assert_eq!(cascade_pin_origin(100, 100, 200, 200, work, &[]), (100, 100));
        assert_eq!(cascade_pin_origin(100, 100, 200, 200, work, &[(100, 100)]), (128, 128));
        assert_eq!(cascade_pin_origin(100, 100, 200, 200, work, &[(100, 100), (130, 126)]), (156, 156));
    }
}
