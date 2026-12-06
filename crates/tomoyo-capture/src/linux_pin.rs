//! Native Linux Pin-to-Desktop window & PangoCairo clipboard sticky/color card rasterizer.

use crate::export::{
    copy_bgra_to_clipboard, copy_text_to_clipboard, handoff_text_to_translator,
    handoff_to_ocr_or_translate, load_png_as_bgra, read_clipboard_image_bgra, save_bgra_by_path,
};
use crate::region_prefs::{register_pin_pid, PinPidGuard};
use crate::save_dialog::prompt_save_image_path;
use std::ffi::{c_char, c_int, c_void, CStr, CString};
use std::path::{Path, PathBuf};
use tomoyo_core::TomoyoConfig;

unsafe extern "C" {
    fn tomoyo_cap_free(p: *mut c_void);
    fn tomoyo_cap_clip_get_text() -> *mut c_char;
    fn tomoyo_cap_clip_get_uris() -> *mut c_char;
    fn tomoyo_cap_render_text_card(
        text: *const c_char, meta: *const c_char, swatch_rgb: c_int,
        bg: u32, fg: u32, muted: u32, border: u32, scale: f64,
        ow: *mut c_int, oh: *mut c_int, olen: *mut usize,
    ) -> *mut u8;
    fn tomoyo_cap_win_run(
        w: c_int, h: c_int, fullscreen: c_int, x: c_int, y: c_int, ctx: *mut c_void,
        on_draw: unsafe extern "C" fn(*mut c_void, *mut c_void, c_int, c_int),
        on_key: unsafe extern "C" fn(*mut c_void, u32, u32) -> c_int,
        on_mouse: unsafe extern "C" fn(*mut c_void, c_int, c_int, c_int, c_int, c_int) -> c_int,
    ) -> *mut c_void;
    fn tomoyo_cap_win_resize_top(w: c_int, h: c_int);
    fn tomoyo_cap_win_redraw();
    fn tomoyo_cap_win_quit();
    fn tomoyo_cap_cairo_blit_bgra(cr: *mut c_void, bgra: *const u8, w: c_int, h: c_int, dw: c_int, dh: c_int);
    fn tomoyo_cap_active_monitor_info(ox: *mut c_int, oy: *mut c_int, ow: *mut c_int, oh: *mut c_int, oscale: *mut c_int) -> c_int;
    fn tomoyo_cap_pin_set_opacity(opacity: f64);
    fn tomoyo_cap_pin_set_click_through(enabled: c_int);
    fn tomoyo_cap_pin_register_sigusr1();
    fn tomoyo_cap_pin_set_title(title: *const c_char);
    fn tomoyo_cap_pin_popup_menu(
        has_text: c_int, opacity: f64, click_through: c_int,
        cb: unsafe extern "C" fn(*mut c_void, c_int), ctx: *mut c_void,
    );
}

pub fn active_monitor_metrics() -> (i32, i32, i32, i32, f32) {
    let (mut x, mut y, mut w, mut h, mut sf) = (0, 0, 1920, 1080, 1);
    if unsafe { tomoyo_cap_active_monitor_info(&mut x, &mut y, &mut w, &mut h, &mut sf) != 0 } {
        return (x, y, w.max(320), h.max(240), (sf as f32).clamp(1.0, 3.0));
    }
    (0, 0, 1920, 1080, 1.0)
}

pub(crate) fn compute_pin_logical_size(phys_w: u32, phys_h: u32, scale: f32, work_w: i32, work_h: i32) -> (i32, i32) {
    let sc = scale.clamp(1.0, 3.0);
    let mut lw = (phys_w as f32 / sc).round().max(48.0);
    let mut lh = (phys_h as f32 / sc).round().max(32.0);
    let max_w = (work_w as f32 * 0.85).max(320.0);
    let max_h = (work_h as f32 * 0.85).max(240.0);
    let fit = (max_w / lw).min(max_h / lh);
    if fit < 1.0 {
        lw = (lw * fit).round().max(48.0);
        lh = (lh * fit).round().max(32.0);
    }
    (lw as i32, lh as i32)
}

pub(crate) fn clamp_pin_pos(sx: i32, sy: i32, size: (i32, i32), work: (i32, i32, i32, i32)) -> (i32, i32) {
    if sx <= -30_000 || sy <= -30_000 {
        return (sx, sy);
    }
    let ((lw, lh), (mx, my, mw, mh)) = (size, work);
    let keep = 44.min(lw).min(lh);
    let min_x = mx - lw + keep;
    let max_x = (mx + mw - keep).max(min_x);
    let min_y = my - lh + keep;
    let max_y = (my + mh - keep).max(min_y);
    (sx.clamp(min_x, max_x), sy.clamp(min_y, max_y))
}

pub struct PinPayload {
    pub width: u32,
    pub height: u32,
    pub bgra: Vec<u8>,
    pub source_text: Option<String>,
}

pub fn parse_color_literal(raw: &str) -> Option<(u8, u8, u8)> {
    let s = raw.trim();
    if let Some(hex) = s.strip_prefix('#') {
        if hex.len() == 6 && hex.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Some((
                u8::from_str_radix(&hex[0..2], 16).ok()?,
                u8::from_str_radix(&hex[2..4], 16).ok()?,
                u8::from_str_radix(&hex[4..6], 16).ok()?,
            ));
        }
        if hex.len() == 3 && hex.bytes().all(|b| b.is_ascii_hexdigit()) {
            let d = |i: usize| u8::from_str_radix(&hex[i..i + 1], 16).ok().map(|v| v * 17);
            return Some((d(0)?, d(1)?, d(2)?));
        }
    }
    let low = s.to_ascii_lowercase();
    if let Some(inner) = low.strip_prefix("rgb(").and_then(|v| v.strip_suffix(')')) {
        let nums: Vec<u8> = inner.split(',').filter_map(|p| p.trim().parse().ok()).collect();
        if nums.len() == 3 {
            return Some((nums[0], nums[1], nums[2]));
        }
    }
    None
}

pub fn render_text_or_color_pin_card(text: &str, theme: &str, dpi_scale: f32) -> Option<PinPayload> {
    let clean = text.replace("\r\n", "\n").replace('\r', "\n");
    let trimmed = clean.trim();
    if trimmed.is_empty() {
        return None;
    }
    let (bg, fg, muted, border) = match theme.to_ascii_lowercase().as_str() {
        "dark" => (0x1B1D24u32, 0xF4F4F5u32, 0x9CA3AFu32, 0x333846u32),
        "midnight" => (0x111626u32, 0xF1F5F9u32, 0x94A3B8u32, 0x29354Fu32),
        _ => (0xFFFFFFu32, 0x18181Bu32, 0x71717Au32, 0xE4E4E7u32),
    };
    let scale = dpi_scale.clamp(1.0, 3.0) as f64;
    let swatch_rgb = parse_color_literal(trimmed)
        .map(|(r, g, b)| ((r as i32) << 16) | ((g as i32) << 8) | (b as i32))
        .unwrap_or(-1);
    let meta = if let Some((r, g, b)) = parse_color_literal(trimmed) {
        format!("rgb({r}, {g}, {b})")
    } else {
        format!("{} 字 · Ctrl+C 复制 · 右键菜单", trimmed.chars().count())
    };
    let c_text = CString::new(trimmed).ok()?;
    let c_meta = CString::new(meta).ok()?;
    let (mut ow, mut oh, mut olen) = (0i32, 0i32, 0usize);
    let ptr = unsafe {
        tomoyo_cap_render_text_card(
            c_text.as_ptr(), c_meta.as_ptr(), swatch_rgb,
            bg, fg, muted, border, scale, &mut ow, &mut oh, &mut olen,
        )
    };
    if ptr.is_null() || ow <= 0 || oh <= 0 || olen == 0 {
        return None;
    }
    let bgra = unsafe { std::slice::from_raw_parts(ptr, olen) }.to_vec();
    unsafe { tomoyo_cap_free(ptr.cast()); }
    Some(PinPayload { width: ow as u32, height: oh as u32, bgra, source_text: Some(clean) })
}

pub fn read_latest_clipboard_for_pin(theme: &str) -> Option<PinPayload> {
    if let Some((w, h, bgra)) = read_clipboard_image_bgra() {
        return Some(PinPayload { width: w, height: h, bgra, source_text: None });
    }
    let uris_raw = unsafe { tomoyo_cap_clip_get_uris() };
    if !uris_raw.is_null() {
        let s = unsafe { CStr::from_ptr(uris_raw) }.to_string_lossy().into_owned();
        unsafe { tomoyo_cap_free(uris_raw.cast()); }
        let paths: Vec<PathBuf> = s
            .lines().map(str::trim).filter(|l| !l.is_empty())
            .map(|l| PathBuf::from(l.strip_prefix("file://").unwrap_or(l)))
            .collect();
        for p in &paths {
            if matches!(
                p.extension().and_then(|e| e.to_str()).map(|s| s.to_ascii_lowercase()).as_deref(),
                Some("png" | "jpg" | "jpeg" | "bmp" | "webp")
            ) && Path::new(p).is_file()
                && let Ok((w, h, bgra)) = load_png_as_bgra(p)
            {
                return Some(PinPayload { width: w, height: h, bgra, source_text: None });
            }
        }
        let joined = paths.iter().map(|p| p.to_string_lossy()).collect::<Vec<_>>().join("\n");
        if !joined.trim().is_empty() {
            return render_text_or_color_pin_card(&joined, theme, active_monitor_metrics().4);
        }
    }
    let txt_raw = unsafe { tomoyo_cap_clip_get_text() };
    if !txt_raw.is_null() {
        let s = unsafe { CStr::from_ptr(txt_raw) }.to_string_lossy().into_owned();
        unsafe { tomoyo_cap_free(txt_raw.cast()); }
        return render_text_or_color_pin_card(&s, theme, active_monitor_metrics().4);
    }
    None
}

struct PinState {
    w: u32,
    h: u32,
    base_w: i32,
    base_h: i32,
    bgra: Vec<u8>,
    zoom: f32,
    opacity: f64,
    click_through: bool,
    save_dir: String,
    source_text: Option<String>,
    _pid_guard: PinPidGuard,
}

impl PinState {
    fn exec_menu_cmd(&mut self, cmd: c_int) {
        match cmd {
            1 => {
                if let Some(txt) = &self.source_text { copy_text_to_clipboard(txt); }
                else { let _ = copy_bgra_to_clipboard(self.w, self.h, &self.bgra); }
            }
            2 => {
                if let Some(dest) = prompt_save_image_path(&self.save_dir) {
                    let _ = save_bgra_by_path(&dest, self.w, self.h, &self.bgra);
                }
            }
            3 => { let _ = handoff_to_ocr_or_translate(self.w, self.h, &self.bgra, false); }
            4 => {
                if let Some(txt) = &self.source_text { handoff_text_to_translator(txt); }
                else { let _ = handoff_to_ocr_or_translate(self.w, self.h, &self.bgra, true); }
            }
            5 => {
                self.zoom = 1.0;
                unsafe { tomoyo_cap_win_resize_top(self.base_w, self.base_h); tomoyo_cap_win_redraw(); }
            }
            6 => {
                self.opacity = (self.opacity - 0.15).clamp(0.2, 1.0);
                unsafe { tomoyo_cap_pin_set_opacity(self.opacity); }
            }
            7 => {
                self.opacity = (self.opacity + 0.15).clamp(0.2, 1.0);
                unsafe { tomoyo_cap_pin_set_opacity(self.opacity); }
            }
            8 => self.toggle_click_through(),
            9 => unsafe { tomoyo_cap_win_quit(); },
            _ => {}
        }
    }

    fn toggle_click_through(&mut self) {
        self.click_through = !self.click_through;
        unsafe { tomoyo_cap_pin_set_click_through(c_int::from(self.click_through)); }
        if self.click_through {
            let _ = std::process::Command::new("notify-send")
                .args(["Tomoyo 贴图穿透", "已开启鼠标穿透，运行「隐藏/恢复所有贴图」可恢复交互"])
                .spawn();
        }
    }
}

unsafe extern "C" fn on_pin_menu_cmd(ctx: *mut c_void, cmd: c_int) {
    let st = unsafe { &mut *(ctx as *mut PinState) };
    st.exec_menu_cmd(cmd);
}

unsafe extern "C" fn on_pin_draw(ctx: *mut c_void, cr: *mut c_void, dw: c_int, dh: c_int) {
    let st = unsafe { &*(ctx as *const PinState) };
    unsafe { tomoyo_cap_cairo_blit_bgra(cr, st.bgra.as_ptr(), st.w as i32, st.h as i32, dw, dh); }
}

unsafe extern "C" fn on_pin_key(ctx: *mut c_void, kv: u32, state: u32) -> c_int {
    let st = unsafe { &mut *(ctx as *mut PinState) };
    let ctrl = (state & (1 << 2)) != 0;
    let alt = (state & (1 << 3)) != 0;
    if kv == 0xFF1B { return 1; }
    if alt && matches!(kv, 0x0078 | 0x0058) {
        st.toggle_click_through();
        return 0;
    }
    if ctrl && matches!(kv, 0x0063 | 0x0043) { st.exec_menu_cmd(1); return 0; }
    if ctrl && matches!(kv, 0x0073 | 0x0053) { st.exec_menu_cmd(2); return 0; }
    if matches!(kv, 0x006F | 0x004F) { st.exec_menu_cmd(3); }
    else if matches!(kv, 0x0074 | 0x0054) { st.exec_menu_cmd(4); }
    else if matches!(kv, 0x0072 | 0x0052) { st.exec_menu_cmd(5); }
    0
}

unsafe extern "C" fn on_pin_mouse(ctx: *mut c_void, kind: c_int, _x: c_int, _y: c_int, d: c_int, btn: c_int) -> c_int {
    let st = unsafe { &mut *(ctx as *mut PinState) };
    match kind {
        2 => 1,
        1 if btn == 2 => 1,
        1 if btn == 3 => {
            unsafe {
                tomoyo_cap_pin_popup_menu(
                    c_int::from(st.source_text.is_some()), st.opacity,
                    c_int::from(st.click_through), on_pin_menu_cmd, ctx,
                );
            }
            0
        }
        6 => {
            if (btn & (1 << 2)) != 0 {
                st.opacity = (st.opacity + if d > 0 { 0.08 } else { -0.08 }).clamp(0.2, 1.0);
                unsafe { tomoyo_cap_pin_set_opacity(st.opacity); }
            } else {
                st.zoom = (st.zoom + if d > 0 { 0.1 } else { -0.1 }).clamp(0.25, 4.0);
                let nw = ((st.base_w as f32 * st.zoom).round() as i32).max(40);
                let nh = ((st.base_h as f32 * st.zoom).round() as i32).max(32);
                unsafe { tomoyo_cap_win_resize_top(nw, nh); tomoyo_cap_win_redraw(); }
            }
            0
        }
        _ => 0,
    }
}

pub fn run_pin_window(width: u32, height: u32, bgra: Vec<u8>, sx: i32, sy: i32) {
    run_pin_window_with_text(width, height, bgra, sx, sy, None);
}

pub fn run_pin_window_with_text(width: u32, height: u32, bgra: Vec<u8>, sx: i32, sy: i32, source_text: Option<String>) {
    let cfg = TomoyoConfig::load_or_create();
    let cap = cfg.capture.with_plugin_overrides(cfg.plugin_settings.get(tomoyo_core::PLUGIN_CAPTURE));
    let (mx, my, mw, mh, mscale) = active_monitor_metrics();
    let (lw, lh) = compute_pin_logical_size(width, height, mscale, mw, mh);
    let (cx, cy) = clamp_pin_pos(sx, sy, (lw, lh), (mx, my, mw, mh));
    let mut state = Box::new(PinState {
        w: width,
        h: height,
        base_w: lw,
        base_h: lh,
        bgra,
        zoom: 1.0,
        opacity: 1.0,
        click_through: false,
        save_dir: cap.save_dir,
        source_text,
        _pid_guard: register_pin_pid(),
    });
    let ptr = &mut *state as *mut PinState as *mut c_void;
    unsafe {
        tomoyo_cap_pin_register_sigusr1();
        tomoyo_cap_pin_set_title(c"Tomoyo Pin".as_ptr());
        crate::linux_pin_wm::apply_pin_compositor_rules();
        tomoyo_cap_win_run(lw, lh, 0, cx, cy, ptr, on_pin_draw, on_pin_key, on_pin_mouse);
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
