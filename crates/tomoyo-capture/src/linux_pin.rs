//! Native Linux Pin-to-Desktop window & PangoCairo clipboard sticky/color card rasterizer.

#[path = "linux_pin_payload.rs"]
mod payload;

pub use payload::{
    active_monitor_metrics, read_latest_clipboard_for_pin, render_text_or_color_pin_card,
};
#[cfg(test)]
use payload::compute_pin_logical_size;
pub(crate) use payload::clamp_pin_pos;

use crate::linux_pin_actions::{CacheKey, DragState};
use crate::pin_ocr_select::{OcrWordBox, PinOcrOverlay};
use crate::pin_resample::{ColorCopyFormat, PixelFilterMode};
use crate::pin_view::{self, MiniThumbState};
use crate::region_prefs::{register_pin_pid, PinPidGuard};
use crate::screen::ScreenRect;
use std::ffi::{c_char, c_int, c_void};
use std::sync::mpsc::Receiver;
use std::time::Instant;
use tomoyo_core::CaptureRuntimePrefs;

unsafe extern "C" {
    fn tomoyo_cap_win_run(
        w: c_int, h: c_int, fullscreen: c_int, x: c_int, y: c_int, ctx: *mut c_void,
        on_draw: unsafe extern "C" fn(*mut c_void, *mut c_void, c_int, c_int),
        on_key: unsafe extern "C" fn(*mut c_void, u32, u32) -> c_int,
        on_mouse: unsafe extern "C" fn(*mut c_void, c_int, c_int, c_int, c_int, c_int) -> c_int,
    ) -> *mut c_void;
    pub(crate) fn tomoyo_cap_win_resize_top(w: c_int, h: c_int);
    pub(crate) fn tomoyo_cap_win_move_resize_top(x: c_int, y: c_int, w: c_int, h: c_int);
    pub(crate) fn tomoyo_cap_win_get_pos(ox: *mut c_int, oy: *mut c_int) -> c_int;
    pub(crate) fn tomoyo_cap_win_set_custom_drag(enabled: c_int);
    pub(crate) fn tomoyo_cap_win_begin_drag(btn: c_int, rx: c_int, ry: c_int);
    pub(crate) fn tomoyo_cap_win_redraw();
    pub(crate) fn tomoyo_cap_win_quit();
    pub(crate) fn tomoyo_cap_schedule_redraw(ms: c_int);
    pub(crate) fn tomoyo_cap_set_cursor(kind: c_int);
    pub(crate) fn tomoyo_cap_cairo_blit_bgra(cr: *mut c_void, bgra: *const u8, w: c_int, h: c_int, dw: c_int, dh: c_int);
    pub(crate) fn tomoyo_cap_cairo_draw_toast(cr: *mut c_void, text: *const c_char, win_w: c_int, win_h: c_int);
    pub(crate) fn tomoyo_cap_pin_set_opacity(opacity: f64);
    pub(crate) fn tomoyo_cap_pin_set_click_through(enabled: c_int);
    fn tomoyo_cap_pin_register_sigusr1();
    fn tomoyo_cap_pin_set_title(title: *const c_char);
    pub(crate) fn tomoyo_cap_pin_popup_menu(
        has_text: c_int, opacity: f64, click_through: c_int, ocr_active: c_int,
        mini_thumb: c_int, show_grid: c_int, has_closed_pin: c_int, filter_lbl: *const c_char,
        cb: unsafe extern "C" fn(*mut c_void, c_int), ctx: *mut c_void,
    );
}

pub(crate) struct PinState {
    pub w: u32,
    pub h: u32,
    pub win_w: i32,
    pub win_h: i32,
    pub bgra: Vec<u8>,
    pub scale: f32,
    pub view_x: f32,
    pub view_y: f32,
    pub is_long_initial: bool,
    pub mini_thumb: Option<MiniThumbState>,
    pub opacity: f64,
    pub opacity_applied: bool,
    pub click_through: bool,
    pub filter_mode: PixelFilterMode,
    pub show_pixel_grid: bool,
    pub color_fmt: ColorCopyFormat,
    pub save_dir: String,
    pub source_text: Option<String>,
    pub space_held: bool,
    pub shift_held: bool,
    pub hover_pt: Option<(i32, i32)>,
    pub crop_rect: Option<ScreenRect>,
    pub toast_text: String,
    pub toast_until: Option<Instant>,
    pub copy_flash_until: Option<Instant>,
    pub hq_refine_at: Option<Instant>,
    pub poll_scheduled: bool,
    pub ocr: PinOcrOverlay,
    pub ocr_hovered: Option<usize>,
    pub ocr_silent_load: bool,
    pub ocr_rx: Option<Receiver<Result<serde_json::Value, String>>>,
    pub silent_ocr_rx: Option<Receiver<Result<usize, String>>>,
    pub cache_key: Option<CacheKey>,
    pub cache_base: Vec<u8>,
    pub cache_frame: Vec<u8>,
    pub drag: DragState,
    pub last_click_at: Option<Instant>,
    pub last_click_pt: (i32, i32),
    pub click_streak: u8,
    pub saved_on_close: bool,
    _pid_guard: PinPidGuard,
}

pub(crate) unsafe extern "C" fn on_pin_menu_cmd(ctx: *mut c_void, cmd: c_int) {
    let st = unsafe { &mut *(ctx as *mut PinState) };
    st.exec_menu_cmd(cmd);
}

unsafe extern "C" fn on_pin_draw(ctx: *mut c_void, cr: *mut c_void, dw: c_int, dh: c_int) {
    let st = unsafe { &mut *(ctx as *mut PinState) };
    st.poll_and_draw(cr, dw, dh);
}

unsafe extern "C" fn on_pin_key(ctx: *mut c_void, kv: u32, state: u32) -> c_int {
    let st = unsafe { &mut *(ctx as *mut PinState) };
    let released = (state & (1u32 << 30)) != 0;
    let shift = (state & (1 << 0)) != 0;
    let ctrl = (state & (1 << 2)) != 0;
    let alt = (state & (1 << 3)) != 0;
    if kv == 0xFFE1 || kv == 0xFFE2 {
        st.shift_held = !released;
        if st.drag.mode == crate::linux_pin_actions::DragMode::None {
            if let Some((px, py)) = st.hover_pt {
                st.update_hover_at(px, py, st.shift_held, true);
            } else {
                if released && !st.ocr.active && !st.ocr.has_selection() { st.ocr_hovered = None; }
                unsafe { tomoyo_cap_win_redraw(); }
            }
        }
        return 0;
    }
    if kv == 0x0020 {
        st.space_held = !released;
        if !st.ocr.active && st.mini_thumb.is_none() {
            unsafe { tomoyo_cap_set_cursor(if st.space_held { 1 } else { 2 }); }
        }
        return 0;
    }
    if released { return 0; }
    match kv {
        0xFF1B => {
            if st.crop_rect.take().is_some() { unsafe { tomoyo_cap_win_redraw(); } }
            else if st.ocr.has_selection() { st.ocr.clear_selection(); unsafe { tomoyo_cap_win_redraw(); } }
            else if st.ocr.active { st.ocr.active = false; st.ocr_hovered = None; st.show_toast("已切回拖动模式"); }
            else { st.save_closed_snapshot(); return 1; }
        }
        0x007A | 0x005A if ctrl && shift => st.exec_menu_cmd(21),
        0x0078 | 0x0058 if alt => st.toggle_click_through(),
        0x0063 | 0x0043 if ctrl && shift => st.copy_current_view(),
        0x0063 | 0x0043 if ctrl => st.copy_primary(),
        0x0061 | 0x0041 if ctrl && !st.ocr.boxes.is_empty() => { st.ocr.select_all(); st.show_toast("已全选文字"); }
        0x0073 | 0x0053 if ctrl => st.exec_menu_cmd(2),
        0x006F | 0x004F if !ctrl && shift => st.start_silent_ocr(),
        0x006F | 0x004F if !ctrl => st.exec_menu_cmd(3),
        0x0074 | 0x0054 if !ctrl => st.toggle_live_ocr(),
        0x006C | 0x004C if !ctrl => st.start_async_translate(),
        0x0063 | 0x0043 if !ctrl => st.copy_color(shift),
        0x0070 | 0x0050 if !ctrl => st.exec_menu_cmd(16),
        0x006D | 0x004D if !ctrl => st.toggle_mini_thumb(),
        0x0072 | 0x0052 if !ctrl => st.exec_menu_cmd(5),
        0x002B | 0x003D | 0xFFAB => st.apply_zoom(pin_view::zoom_keyboard_step(st.scale, true), None),
        0x002D | 0xFFAD => st.apply_zoom(pin_view::zoom_keyboard_step(st.scale, false), None),
        0x0031 | 0xFFB1 => st.apply_zoom(1.0, None),
        0x0029 => st.fit_to_screen(),
        0x0030 | 0xFFB0 if shift => st.fit_to_screen(),
        0x0030 | 0xFFB0 => st.apply_zoom(1.0, None),
        0xFF50..=0xFF57 => {
            let page = (st.win_h as f32 / st.scale.max(0.05)).max(1.0);
            let line = (48.0 / st.scale.max(0.05)).max(1.0);
            let (dx, dy) = match kv {
                0xFF55 => (0.0, -page), 0xFF56 => (0.0, page),
                0xFF50 => (-1e9, -1e9), 0xFF57 => (1e9, 1e9),
                0xFF52 => (0.0, -line), 0xFF54 => (0.0, line), 0xFF51 => (-line, 0.0), _ => (line, 0.0),
            };
            let (nx, ny) = pin_view::clamp_view_f32(st.w, st.h, st.scale, st.win_w, st.win_h, st.view_x + dx, st.view_y + dy);
            if (nx - st.view_x).abs() > 0.2 || (ny - st.view_y).abs() > 0.2 {
                (st.view_x, st.view_y) = (nx, ny);
                st.schedule_hq_refine();
                unsafe { tomoyo_cap_win_redraw(); }
            }
        }
        _ => {}
    }
    0
}

unsafe extern "C" fn on_pin_mouse(ctx: *mut c_void, kind: c_int, x: c_int, y: c_int, d: c_int, btn: c_int) -> c_int {
    let st = unsafe { &mut *(ctx as *mut PinState) };
    st.handle_mouse(kind, x, y, d, btn)
}

pub fn run_pin_window(width: u32, height: u32, bgra: Vec<u8>, sx: i32, sy: i32) {
    run_pin_window_with_boxes(width, height, bgra, sx, sy, None, Vec::new());
}

pub fn run_pin_window_with_boxes(
    width: u32, height: u32, bgra: Vec<u8>, sx: i32, sy: i32,
    source_text: Option<String>, text_boxes: Vec<OcrWordBox>,
) {
    run_pin_window_inner((width, height), bgra, (sx, sy), source_text, text_boxes, None);
}

pub fn run_restored_pin_window(snap: crate::pin_history::RestoredPin) {
    let boxes = snap.meta.text_boxes.iter().cloned().map(OcrWordBox::from).collect();
    run_pin_window_inner(
        (snap.meta.width, snap.meta.height), snap.bgra,
        (snap.meta.win_x, snap.meta.win_y), snap.meta.source_text.clone(), boxes, Some(snap.meta),
    );
}

fn run_pin_window_inner(
    (width, height): (u32, u32), bgra: Vec<u8>, (sx, sy): (i32, i32),
    source_text: Option<String>, text_boxes: Vec<OcrWordBox>,
    restore: Option<crate::pin_history::ClosedPinMeta>,
) {
    let cap = CaptureRuntimePrefs::load().capture;
    let (mx, my, mw, mh, _mscale) = active_monitor_metrics();
    let (init_scale, lw, lh, cx, cy, vx, vy, is_long_initial, init_op) = if let Some(ref m) = restore {
        let (rw, rh) = (m.win_w.max(48), m.win_h.max(32));
        let sc = m.scale.clamp(0.05, 8.0);
        let (cx, cy) = clamp_pin_pos(m.win_x, m.win_y, (rw, rh), (mx, my, mw, mh));
        let (vx, vy) = pin_view::clamp_view_f32(width, height, sc, rw, rh, m.view_x, m.view_y);
        (sc, rw, rh, cx, cy, vx, vy, m.is_long_initial, m.opacity_pct.clamp(20, 100) as f64 / 100.0)
    } else {
        let (sc, w, h) = pin_view::fit_pin(width, height, mw, mh);
        let (can_x, can_y) = pin_view::can_scroll(width, height, sc, w, h);
        let (cx, cy) = crate::linux_pin_wm::resolve_auto_pin_pos(sx, sy, (w, h), (mx, my, mw, mh));
        (sc, w, h, cx, cy, 0.0, 0.0, can_x || can_y, cap.pin_opacity.clamp(30, 100) as f64 / 100.0)
    };
    let ocr = if !text_boxes.is_empty() {
        PinOcrOverlay::from_boxes(text_boxes, source_text.clone().unwrap_or_default())
    } else if let Some(ref txt) = source_text {
        PinOcrOverlay::from_boxes(vec![OcrWordBox { x0: 12, y0: 12, x1: (width as i32 - 12).max(16), y1: (height as i32 - 28).max(20), text: txt.replace('\n', " "), line_idx: 0, char_xs: Vec::new() }], txt.clone())
    } else { PinOcrOverlay::default() };
    let mut state = Box::new(PinState {
        w: width, h: height, win_w: lw, win_h: lh, bgra, scale: init_scale, view_x: vx, view_y: vy,
        is_long_initial, mini_thumb: None, opacity: init_op, opacity_applied: false,
        click_through: false, filter_mode: PixelFilterMode::Auto, show_pixel_grid: true,
        color_fmt: ColorCopyFormat::Hex, save_dir: cap.save_dir, source_text, space_held: false, shift_held: false,
        hover_pt: None, crop_rect: None, toast_text: String::new(), toast_until: None,
        copy_flash_until: None, hq_refine_at: None, poll_scheduled: false, ocr, ocr_hovered: None,
        ocr_silent_load: false, ocr_rx: None, silent_ocr_rx: None, cache_key: None,
        cache_base: Vec::new(), cache_frame: Vec::new(), drag: DragState::default(),
        last_click_at: None, last_click_pt: (0, 0), click_streak: 0, saved_on_close: false, _pid_guard: register_pin_pid(),
    });
    state.start_auto_bg_ocr();
    let ptr = &mut *state as *mut PinState as *mut c_void;
    unsafe {
        tomoyo_cap_win_set_custom_drag(1);
        tomoyo_cap_pin_register_sigusr1();
        tomoyo_cap_pin_set_title(c"Tomoyo Pin".as_ptr());
        let rect = (cx >= -16_000 && cy >= -16_000).then_some((cx, cy, lw, lh));
        crate::linux_pin_wm::apply_pin_compositor_rules(rect);
        tomoyo_cap_win_run(lw, lh, 0, cx, cy, ptr, on_pin_draw, on_pin_key, on_pin_mouse);
        tomoyo_cap_win_set_custom_drag(0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scales_hidpi_pins_to_logical_dips_and_clamps_multimonitor_coords() {
        assert_eq!(compute_pin_logical_size(800, 400, 2.0, 1920, 1080), (400, 200));
        let (fw, fh) = compute_pin_logical_size(3840, 2160, 1.0, 1920, 1080);
        assert!(fw <= 1632 && fh <= 918 && (fw as f32 / fh as f32 - 16.0 / 9.0).abs() < 0.05);
        assert_eq!(clamp_pin_pos(-1920 + 50, -500, (300, 200), (-1920, 0, 1920, 1080)), (-1870, -156));
        assert_eq!(clamp_pin_pos(i32::MIN, i32::MIN, (300, 200), (0, 0, 1920, 1080)), (i32::MIN, i32::MIN));
    }
}
