//! Long-screenshot adaptive Light/Dark HUD painting, DWM rounded window chrome,
//! direction-hinted hollow frame WndProc, dual-protocol wheel & BitBlt capture.

#![cfg(windows)]

use crate::annotate::AnnotColor;
use crate::screen::ScreenRect;
use crate::stitch::{ScrollAxis, StitchCanvas};
use std::ffi::c_void;
use std::io::Write;
use std::sync::atomic::{AtomicBool, AtomicIsize, Ordering};
use tomoyo_core::dwrite::{draw_text, DWriteAlign, DWriteFont};
use windows::Win32::Foundation::{COLORREF, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Dwm::{
    DwmSetWindowAttribute, DWMWA_BORDER_COLOR, DWMWA_USE_IMMERSIVE_DARK_MODE,
    DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_ROUND,
};
use windows::Win32::Graphics::Gdi::{
    BeginPaint, BitBlt, CreateCompatibleDC, CreateDIBSection, CreateSolidBrush, DeleteDC,
    DeleteObject, EndPaint, FillRect, GetDC, ReleaseDC, SelectObject, BITMAPINFO, BITMAPINFOHEADER,
    BI_RGB, CAPTUREBLT, DIB_RGB_COLORS, PAINTSTRUCT, SRCCOPY,
};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, SendInput, INPUT, INPUT_0, INPUT_KEYBOARD, INPUT_MOUSE, KEYBDINPUT,
    KEYEVENTF_KEYUP, MOUSEEVENTF_HWHEEL, MOUSEEVENTF_MOVE, MOUSEEVENTF_WHEEL, MOUSEINPUT,
    VK_CONTROL, VK_DOWN, VK_ESCAPE, VK_RETURN, VK_RIGHT, VK_SHIFT, VK_SPACE,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CallNextHookEx, DefWindowProcW, GetClientRect, GetCursorPos, GetWindowLongPtrW, PostMessageW,
    SetCursorPos, SetWindowsHookExW, UnhookWindowsHookEx, WindowFromPoint, GWLP_USERDATA,
    HC_ACTION, HHOOK, KBDLLHOOKSTRUCT, LLKHF_INJECTED, WH_KEYBOARD_LL, WM_APP, WM_KEYDOWN,
    WM_MOUSEHWHEEL, WM_MOUSEWHEEL, WM_PAINT, WM_SYSKEYDOWN,
};

pub(crate) const HUD_W: i32 = 486;
pub(crate) const HUD_H: i32 = 74;
pub(crate) const WM_APP_SCROLL_CMD: u32 = WM_APP + 73;

#[repr(usize)]
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum HudCmd { ToggleAxis = 0, ToggleAuto = 1, Undo = 2, Save = 3, Pin = 4, Copy = 5, Cancel = 6 }

impl HudCmd {
    pub fn from_usize(v: usize) -> Option<Self> {
        Some(match v {
            0 => Self::ToggleAxis, 1 => Self::ToggleAuto, 2 => Self::Undo, 3 => Self::Save,
            4 => Self::Pin, 5 => Self::Copy, 6 => Self::Cancel, _ => return None,
        })
    }
}

#[derive(Clone, Copy)]
pub(crate) struct HudBtn {
    pub cmd: HudCmd, pub rect: ScreenRect, pub label: &'static str, pub accent: bool, pub active: bool, pub enabled: bool,
}

pub(crate) fn build_hud_buttons(axis: ScrollAxis, auto_scroll: bool, can_undo: bool) -> Vec<HudBtn> {
    let axis_lbl = if axis == ScrollAxis::Vertical { "纵向" } else { "横向" };
    let auto_lbl = if auto_scroll { "暂停自动" } else { "自动滚动" };
    let y = 36;
    vec![
        HudBtn { cmd: HudCmd::ToggleAxis, rect: ScreenRect { x: 10, y, w: 56, h: 28 }, label: axis_lbl, accent: false, active: true, enabled: true },
        HudBtn { cmd: HudCmd::ToggleAuto, rect: ScreenRect { x: 72, y, w: 72, h: 28 }, label: auto_lbl, accent: false, active: auto_scroll, enabled: true },
        HudBtn { cmd: HudCmd::Undo, rect: ScreenRect { x: 150, y, w: 50, h: 28 }, label: "撤销", accent: false, active: false, enabled: can_undo },
        HudBtn { cmd: HudCmd::Save, rect: ScreenRect { x: 206, y, w: 50, h: 28 }, label: "保存", accent: false, active: false, enabled: true },
        HudBtn { cmd: HudCmd::Pin, rect: ScreenRect { x: 262, y, w: 50, h: 28 }, label: "贴图", accent: false, active: false, enabled: true },
        HudBtn { cmd: HudCmd::Copy, rect: ScreenRect { x: 320, y, w: 114, h: 28 }, label: "复制完成", accent: true, active: false, enabled: true },
        HudBtn { cmd: HudCmd::Cancel, rect: ScreenRect { x: 440, y, w: 36, h: 28 }, label: "✕", accent: false, active: false, enabled: true },
    ]
}

pub(crate) fn apply_scroll_dwm(hwnd: HWND, is_dark: bool) {
    unsafe {
        let dark: i32 = if is_dark { 1 } else { 0 };
        let _ = DwmSetWindowAttribute(hwnd, DWMWA_USE_IMMERSIVE_DARK_MODE, &dark as *const _ as *const c_void, std::mem::size_of::<i32>() as u32);
        let round = DWMWCP_ROUND;
        let _ = DwmSetWindowAttribute(hwnd, DWMWA_WINDOW_CORNER_PREFERENCE, &round as *const _ as *const c_void, std::mem::size_of_val(&round) as u32);
        let border = if is_dark { COLORREF(0x0046_3832) } else { COLORREF(0x00E9_DED8) };
        let _ = DwmSetWindowAttribute(hwnd, DWMWA_BORDER_COLOR, &border as *const _ as *const c_void, std::mem::size_of::<COLORREF>() as u32);
    }
}

pub(crate) struct ThemePalette {
    pub bg: AnnotColor,
    pub border: AnnotColor,
    pub text: (u8, u8, u8),
    pub muted: (u8, u8, u8),
    pub accent: AnnotColor,
}

pub(crate) fn theme_palette(is_light: bool) -> ThemePalette {
    if is_light {
        ThemePalette { bg: AnnotColor(250, 251, 253), border: AnnotColor(216, 222, 233), text: (24, 32, 48), muted: (100, 116, 139), accent: AnnotColor(37, 99, 235) }
    } else {
        ThemePalette { bg: AnnotColor(25, 28, 36), border: AnnotColor(50, 56, 70), text: (241, 245, 249), muted: (148, 163, 184), accent: AnnotColor(96, 165, 250) }
    }
}

pub(crate) fn pill_colors(is_light: bool) -> AnnotColor {
    if is_light { AnnotColor(241, 245, 249) } else { AnnotColor(40, 46, 62) }
}

pub(crate) fn surface_colors(dst: &mut [u8], stride: i32, w: i32, h: i32, bg: AnnotColor, border: AnnotColor) {
    for y in 0..h {
        let row = (y as usize) * (stride as usize) * 4;
        for x in 0..w {
            let o = row + (x as usize) * 4;
            let c = if x == 0 || y == 0 || x + 1 == w || y + 1 == h { border } else { bg };
            dst[o] = c.2; dst[o + 1] = c.1; dst[o + 2] = c.0; dst[o + 3] = 255;
        }
    }
}

pub(crate) unsafe extern "system" fn frame_wndproc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    if msg == WM_PAINT {
        let horiz = unsafe { GetWindowLongPtrW(hwnd, GWLP_USERDATA) } == 1;
        let mut ps = PAINTSTRUCT::default();
        let hdc = unsafe { BeginPaint(hwnd, &mut ps) };
        let mut rc = RECT::default();
        unsafe {
            let _ = GetClientRect(hwnd, &mut rc);
            let key_br = CreateSolidBrush(COLORREF(0x00FF_00FF));
            let base_br = CreateSolidBrush(COLORREF(0x00EC_8E3B));
            let dir_br = CreateSolidBrush(COLORREF(0x00FA_A560));
            FillRect(hdc, &rc, base_br);
            let inner = RECT { left: rc.left + 2, top: rc.top + 2, right: rc.right - 2, bottom: rc.bottom - 2 };
            FillRect(hdc, &inner, key_br);
            let bar = if horiz {
                RECT { left: rc.right - 3, top: rc.top + 8, right: rc.right, bottom: rc.bottom - 8 }
            } else {
                RECT { left: rc.left + 8, top: rc.bottom - 3, right: rc.right - 8, bottom: rc.bottom }
            };
            FillRect(hdc, &bar, dir_br);
            let _ = DeleteObject(key_br.into());
            let _ = DeleteObject(base_br.into());
            let _ = DeleteObject(dir_br.into());
            let _ = EndPaint(hwnd, &ps);
        }
        return LRESULT(0);
    }
    unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
}

pub(crate) fn paint_hud_canvas(
    dib_bits: *mut u8,
    font: Option<&DWriteFont>,
    canvas: &StitchCanvas,
    status_hint: &str,
    auto_scroll: bool,
    btns: &[HudBtn],
    hovered: Option<HudCmd>,
) {
    let is_light = canvas.is_light_content();
    let pal = theme_palette(is_light);
    let dst = unsafe { std::slice::from_raw_parts_mut(dib_bits, (HUD_W * HUD_H * 4) as usize) };
    surface_colors(dst, HUD_W, HUD_W, HUD_H, pal.bg, pal.border);

    for b in btns {
        let hov = b.enabled && hovered == Some(b.cmd);
        let fill = if b.accent {
            if hov { AnnotColor(29, 78, 216) } else { AnnotColor(37, 99, 235) }
        } else if !b.enabled {
            if is_light { AnnotColor(244, 246, 250) } else { AnnotColor(31, 35, 45) }
        } else if b.active {
            if is_light { AnnotColor(224, 237, 255) } else { AnnotColor(35, 53, 84) }
        } else if hov {
            if is_light { AnnotColor(226, 232, 240) } else { AnnotColor(48, 55, 72) }
        } else if is_light {
            AnnotColor(238, 242, 247)
        } else {
            AnnotColor(36, 40, 52)
        };
        crate::overlay_icons::fill_rounded_rect_aa(dst, HUD_W, HUD_H, b.rect, 6.0, fill, 1.0);
        if b.active && !b.accent {
            crate::overlay_icons::stroke_rounded_rect_aa(dst, HUD_W, HUD_H, b.rect, 6.0, 1.0, pal.accent, if is_light { 0.85 } else { 0.75 });
        }
    }

    if let Some(font) = font {
        let axis_name = if canvas.axis == ScrollAxis::Vertical { "纵向" } else { "横向" };
        let metrics = format!("{axis_name} · {} 帧 · {}×{}", canvas.frames, canvas.width, canvas.height);
        draw_text(dst, HUD_W, HUD_H, font, pal.text, &metrics, RECT { left: 12, top: 8, right: 244, bottom: 28 }, DWriteAlign::Left);
        let st_col = if auto_scroll { (pal.accent.0, pal.accent.1, pal.accent.2) } else { pal.muted };
        draw_text(dst, HUD_W, HUD_H, font, st_col, status_hint, RECT { left: 246, top: 8, right: HUD_W - 12, bottom: 28 }, DWriteAlign::Right);
        for b in btns {
            let col = if b.accent { (255, 255, 255) }
            else if !b.enabled { pal.muted }
            else if b.active && is_light { (29, 78, 216) }
            else { pal.text };
            let rc = RECT { left: b.rect.x, top: b.rect.y, right: b.rect.right(), bottom: b.rect.bottom() };
            draw_text(dst, HUD_W, HUD_H, font, col, b.label, rc, DWriteAlign::Center);
        }
    }
}

pub(crate) fn cursor_pos() -> Option<(i32, i32)> {
    let mut pt = POINT::default();
    unsafe { GetCursorPos(&mut pt).ok().map(|()| (pt.x, pt.y)) }
}

pub(crate) fn pick_scroll_target(
    region: ScreenRect,
    attempt: u8,
    avoid_a: ScreenRect,
    avoid_b: Option<ScreenRect>,
) -> (i32, i32) {
    const ANCHORS: [(i32, i32, i32, i32); 5] = [
        (1, 2, 11, 20), (1, 2, 7, 10), (3, 5, 11, 20), (2, 5, 11, 20), (1, 2, 2, 5),
    ];
    let start = (attempt as usize) % ANCHORS.len();
    for step in 0..ANCHORS.len() {
        let (nx, dx, ny, dy) = ANCHORS[(start + step) % ANCHORS.len()];
        let x = (region.x + region.w * nx / dx).clamp(region.x + 8, (region.right() - 8).max(region.x + 8));
        let y = (region.y + region.h * ny / dy).clamp(region.y + 8, (region.bottom() - 8).max(region.y + 8));
        if !avoid_a.contains(x, y) && !avoid_b.is_some_and(|b| b.contains(x, y)) {
            return (x, y);
        }
    }
    (region.x + region.w / 2, region.y + region.h * 11 / 20)
}

pub(crate) fn send_scroll_step(cx: i32, cy: i32, axis: ScrollAxis, wheel_delta: i32, horiz_shift_mode: bool) {
    unsafe {
        let _ = SetCursorPos(cx, cy);
        let mv = [INPUT { r#type: INPUT_MOUSE, Anonymous: INPUT_0 { mi: MOUSEINPUT { dwFlags: MOUSEEVENTF_MOVE, ..Default::default() } } }];
        SendInput(&mv, std::mem::size_of::<INPUT>() as i32);
        std::thread::sleep(std::time::Duration::from_millis(18));

        let ticks = (wheel_delta / 120).clamp(1, 3);
        let (flags, data) = match axis {
            ScrollAxis::Vertical => (MOUSEEVENTF_WHEEL, (-120i32) as u32),
            ScrollAxis::Horizontal if horiz_shift_mode => (MOUSEEVENTF_WHEEL, (-120i32) as u32),
            ScrollAxis::Horizontal => (MOUSEEVENTF_HWHEEL, 120u32),
        };
        if axis == ScrollAxis::Horizontal && horiz_shift_mode {
            let down = [INPUT { r#type: INPUT_KEYBOARD, Anonymous: INPUT_0 { ki: KEYBDINPUT { wVk: VK_SHIFT, ..Default::default() } } }];
            SendInput(&down, std::mem::size_of::<INPUT>() as i32);
        }
        for i in 0..ticks {
            let inp = [INPUT { r#type: INPUT_MOUSE, Anonymous: INPUT_0 { mi: MOUSEINPUT { mouseData: data, dwFlags: flags, ..Default::default() } } }];
            SendInput(&inp, std::mem::size_of::<INPUT>() as i32);
            if i + 1 < ticks { std::thread::sleep(std::time::Duration::from_millis(14)); }
        }
        if axis == ScrollAxis::Horizontal && horiz_shift_mode {
            std::thread::sleep(std::time::Duration::from_millis(8));
            let up = [INPUT { r#type: INPUT_KEYBOARD, Anonymous: INPUT_0 { ki: KEYBDINPUT { wVk: VK_SHIFT, dwFlags: KEYEVENTF_KEYUP, ..Default::default() } } }];
            SendInput(&up, std::mem::size_of::<INPUT>() as i32);
        }
    }
}

pub(crate) fn send_scroll_wm_wheel(cx: i32, cy: i32, axis: ScrollAxis, wheel_delta: i32) {
    unsafe {
        let target = WindowFromPoint(POINT { x: cx, y: cy });
        if target.is_invalid() { return; }
        let (msg, delta): (u32, i32) = match axis {
            ScrollAxis::Vertical => (WM_MOUSEWHEEL, -(wheel_delta.clamp(120, 360))),
            ScrollAxis::Horizontal => (WM_MOUSEHWHEEL, wheel_delta.clamp(120, 360)),
        };
        let wp = WPARAM(((delta << 16) as u32) as usize);
        let lp = LPARAM((((cy & 0xFFFF) << 16) | (cx & 0xFFFF)) as isize);
        let _ = PostMessageW(Some(target), msg, wp, lp);
    }
}

pub(crate) fn send_scroll_key_fallback(axis: ScrollAxis) {
    let vk = if axis == ScrollAxis::Vertical { VK_DOWN } else { VK_RIGHT };
    unsafe {
        for i in 0..4 {
            let seq = [
                INPUT { r#type: INPUT_KEYBOARD, Anonymous: INPUT_0 { ki: KEYBDINPUT { wVk: vk, ..Default::default() } } },
                INPUT { r#type: INPUT_KEYBOARD, Anonymous: INPUT_0 { ki: KEYBDINPUT { wVk: vk, dwFlags: KEYEVENTF_KEYUP, ..Default::default() } } },
            ];
            SendInput(&seq, std::mem::size_of::<INPUT>() as i32);
            if i < 3 { std::thread::sleep(std::time::Duration::from_millis(12)); }
        }
    }
}

pub(crate) fn init_scroll_log() {
    let p = tomoyo_core::logs_dir().join("capture_scroll.log");
    if let Some(par) = p.parent() { let _ = std::fs::create_dir_all(par); }
    let _ = std::fs::write(&p, b"--- tomoyo scroll capture 2.2 ---\n");
}

pub(crate) fn log_scroll_event(msg: &str) {
    let p = tomoyo_core::logs_dir().join("capture_scroll.log");
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(p) {
        let _ = writeln!(f, "{msg}");
    }
}

pub(crate) fn capture_region_bgra(x: i32, y: i32, w: i32, h: i32) -> Option<Vec<u8>> {
    if w <= 0 || h <= 0 { return None; }
    unsafe {
        let screen_dc = GetDC(None);
        if screen_dc.is_invalid() { return None; }
        let mem_dc = CreateCompatibleDC(Some(screen_dc));
        let bmi = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: w, biHeight: -h, biPlanes: 1, biBitCount: 32, biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut bits: *mut c_void = std::ptr::null_mut();
        let bmp = CreateDIBSection(Some(mem_dc), &bmi, DIB_RGB_COLORS, &mut bits, None, 0).ok()?;
        let old = SelectObject(mem_dc, bmp.into());
        let ok = BitBlt(mem_dc, 0, 0, w, h, Some(screen_dc), x, y, SRCCOPY | CAPTUREBLT).is_ok()
            || BitBlt(mem_dc, 0, 0, w, h, Some(screen_dc), x, y, SRCCOPY).is_ok();
        let out = if ok {
            let mut v = std::slice::from_raw_parts(bits as *const u8, (w as usize) * (h as usize) * 4).to_vec();
            for px in v.as_chunks_mut::<4>().0 { px[3] = 255; }
            Some(v)
        } else { None };
        let _ = SelectObject(mem_dc, old);
        let _ = DeleteObject(bmp.into());
        let _ = DeleteDC(mem_dc);
        let _ = ReleaseDC(None, screen_dc);
        out
    }
}

static HOOK_HUD_HWND: AtomicIsize = AtomicIsize::new(0);
static HOOK_PAUSED: AtomicBool = AtomicBool::new(false);
pub(crate) struct ScrollKeyHook(HHOOK);
impl Drop for ScrollKeyHook {
    fn drop(&mut self) { HOOK_HUD_HWND.store(0, Ordering::Release); unsafe { let _ = UnhookWindowsHookEx(self.0); } }
}
pub(crate) fn set_scroll_key_hook_paused(paused: bool) { HOOK_PAUSED.store(paused, Ordering::Release); }
pub(crate) fn install_scroll_key_hook(hud_hwnd: HWND) -> Option<ScrollKeyHook> {
    HOOK_PAUSED.store(false, Ordering::Release);
    HOOK_HUD_HWND.store(hud_hwnd.0 as isize, Ordering::Release);
    unsafe { SetWindowsHookExW(WH_KEYBOARD_LL, Some(scroll_ll_kbd_proc), None, 0) }
        .map(ScrollKeyHook)
        .map_err(|_| { HOOK_HUD_HWND.store(0, Ordering::Release); })
        .ok()
}
unsafe extern "system" fn scroll_ll_kbd_proc(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    let hud_raw = HOOK_HUD_HWND.load(Ordering::Acquire);
    let msg = wparam.0 as u32;
    if code == HC_ACTION as i32 && hud_raw != 0 && !HOOK_PAUSED.load(Ordering::Acquire) && (msg == WM_KEYDOWN || msg == WM_SYSKEYDOWN) {
        let kb = unsafe { &*(lparam.0 as *const KBDLLHOOKSTRUCT) };
        if (kb.flags.0 & LLKHF_INJECTED.0) == 0 {
            let ctrl = unsafe { GetAsyncKeyState(VK_CONTROL.0 as i32) < 0 };
            let cmd = match kb.vkCode as u16 {
                v if v == VK_ESCAPE.0 => Some(HudCmd::Cancel),
                v if v == VK_RETURN.0 => Some(HudCmd::Copy),
                v if v == VK_SPACE.0 => Some(HudCmd::ToggleAuto),
                v if ctrl && v == b'Z' as u16 => Some(HudCmd::Undo),
                v if ctrl && v == b'S' as u16 => Some(HudCmd::Save),
                _ => None,
            };
            if let Some(c) = cmd {
                let hwnd = HWND(hud_raw as *mut c_void);
                unsafe { let _ = PostMessageW(Some(hwnd), WM_APP_SCROLL_CMD, WPARAM(c as usize), LPARAM(0)); }
                return LRESULT(1);
            }
        }
    }
    unsafe { CallNextHookEx(None, code, wparam, lparam) }
}
