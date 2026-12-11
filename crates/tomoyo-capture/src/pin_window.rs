//! Native borderless topmost Pin-to-Desktop (`贴图`) window with wheel zoom, layered opacity,
//! zero-trap Alt-hold click-through mode, right-click actions, and strictly zero GDI leaks.

#![cfg(windows)]

use crate::export::{copy_bgra_to_clipboard, copy_text_to_clipboard, handoff_to_ocr_or_translate};
use crate::pin_clipboard::{
    clamp_pin_origin, compute_pin_zoom_origin, handoff_text_to_translator, virtual_desktop_rect,
};
use crate::pin_view;
use tomoyo_core::TomoyoConfig;
use windows::core::w;
use windows::Win32::Foundation::{COLORREF, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::{GetMonitorInfoW, InvalidateRect, MonitorFromPoint, MONITORINFO, MONITOR_DEFAULTTONEAREST};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, GetKeyState, ReleaseCapture, SetCapture, VK_CONTROL, VK_ESCAPE, VK_MENU,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, GetCursorPos, GetMessageW,
    GetSystemMetrics, GetWindowLongPtrW, GetWindowRect, KillTimer, LoadCursorW, PostQuitMessage,
    RegisterClassW, SetLayeredWindowAttributes, SetTimer, SetWindowLongPtrW, SetWindowPos,
    ShowWindow, CS_DBLCLKS, GWL_EXSTYLE, GWLP_USERDATA, IDC_SIZEALL, LWA_ALPHA, MSG, SM_CXSCREEN,
    SM_CYSCREEN, SWP_FRAMECHANGED, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SWP_NOZORDER, SW_HIDE,
    SW_SHOW, SW_SHOWNOACTIVATE, WM_CAPTURECHANGED, WM_CHAR, WM_DESTROY, WM_ERASEBKGND,
    WM_IME_COMPOSITION, WM_IME_SETCONTEXT, WM_IME_STARTCOMPOSITION, WM_KEYDOWN, WM_LBUTTONDBLCLK,
    WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MBUTTONUP, WM_MOUSEMOVE, WM_MOUSEWHEEL, WM_NCLBUTTONDBLCLK,
    WM_NCMBUTTONUP, WM_NCRBUTTONUP, WM_PAINT, WM_RBUTTONUP, WM_SYSKEYDOWN, WM_TIMER, WNDCLASSW,
    WS_EX_LAYERED, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_EX_TRANSPARENT, WS_POPUP,
};

const TIMER_GHOST_PEEK: usize = 801;

#[derive(Default)]
struct DragState {
    active: bool,
    moved: bool,
    start_cursor: POINT,
    start_x: i32,
    start_y: i32,
}

pub(crate) struct PinState {
    pub(crate) img_w: u32,
    pub(crate) img_h: u32,
    pub(crate) bgra: Vec<u8>,
    pub(crate) source_text: Option<String>,
    pub(crate) scale: f32,
    /// Top-left source pixel shown by the viewport (long pins scroll instead of squashing).
    pub(crate) view_x: i32,
    pub(crate) view_y: i32,
    pub(crate) opacity_pct: u8,
    pub(crate) topmost: bool,
    pub(crate) click_through: bool,
    pub(crate) ghost_alt_paused: bool,
    pub(crate) pre_ghost_opacity: u8,
    pub(crate) toggle_msg: u32,
    pub(crate) hidden_by_boss: bool,
    pub(crate) save_dir: String,
    drag: DragState,
}

impl PinState {
    pub(crate) fn apply_opacity(&self, hwnd: HWND) {
        let alpha = ((self.opacity_pct as u16 * 255) / 100).clamp(50, 255) as u8;
        unsafe {
            let _ = SetLayeredWindowAttributes(hwnd, COLORREF(0), alpha, LWA_ALPHA);
        }
    }

    pub(crate) fn apply_zoom(&mut self, hwnd: HWND, new_scale: f32, cursor: Option<POINT>) {
        let old_scale = self.scale;
        let mut rc = RECT::default();
        unsafe { let _ = GetWindowRect(hwnd, &mut rc); }
        let center = POINT {
            x: rc.left + (rc.right - rc.left) / 2,
            y: rc.top + (rc.bottom - rc.top) / 2,
        };
        let work = work_rect_for(center);
        let (nw, nh) = pin_view::zoom_window(
            self.img_w,
            self.img_h,
            new_scale,
            ((work.right - work.left) as f32 * 0.82) as i32,
            ((work.bottom - work.top) as f32 * 0.82) as i32,
        );
        let (nx, ny) = compute_pin_zoom_origin(rc, nw, nh, cursor, virtual_desktop_rect());
        let inside = cursor.filter(|pt| pt.x >= rc.left && pt.x <= rc.right && pt.y >= rc.top && pt.y <= rc.bottom);
        let (vx, vy) = match inside {
            Some(pt) => pin_view::anchored_view(
                (self.img_w, self.img_h),
                (self.view_x, self.view_y),
                (old_scale, new_scale),
                (pt.x - nx, pt.y - ny),
                (nw, nh),
            ),
            None => (0, 0),
        };
        self.scale = new_scale;
        self.view_x = vx;
        self.view_y = vy;
        // Capped pins keep their frame, so skip the redundant window move and just repaint.
        let same_frame = nw == rc.right - rc.left && nh == rc.bottom - rc.top;
        unsafe {
            if !same_frame || nx != rc.left || ny != rc.top {
                let _ = SetWindowPos(hwnd, None, nx, ny, nw, nh, SWP_NOZORDER | SWP_NOACTIVATE);
            }
            let _ = InvalidateRect(Some(hwnd), None, false);
        }
    }

    pub(crate) fn set_click_through(&mut self, hwnd: HWND, enable: bool) {
        if enable == self.click_through {
            return;
        }
        self.click_through = enable;
        self.ghost_alt_paused = false;
        if enable {
            self.pre_ghost_opacity = self.opacity_pct;
            if self.opacity_pct > 80 {
                self.opacity_pct = 75;
                self.apply_opacity(hwnd);
            }
            set_transparent_ex_style(hwnd, true);
            unsafe { let _ = SetTimer(Some(hwnd), TIMER_GHOST_PEEK, 120, None); }
        } else {
            unsafe { let _ = KillTimer(Some(hwnd), TIMER_GHOST_PEEK); }
            set_transparent_ex_style(hwnd, false);
            self.opacity_pct = self.pre_ghost_opacity;
            self.apply_opacity(hwnd);
        }
        unsafe { let _ = InvalidateRect(Some(hwnd), None, false); }
    }
}

/// Work area of the monitor under `anchor` (falls back to the primary screen metrics).
fn work_rect_for(anchor: POINT) -> RECT {
    let mut mi = MONITORINFO {
        cbSize: std::mem::size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    unsafe {
        if GetMonitorInfoW(MonitorFromPoint(anchor, MONITOR_DEFAULTTONEAREST), &mut mi).as_bool() {
            mi.rcWork
        } else {
            RECT {
                left: 0,
                top: 0,
                right: GetSystemMetrics(SM_CXSCREEN).max(640),
                bottom: GetSystemMetrics(SM_CYSCREEN).max(480),
            }
        }
    }
}

fn set_transparent_ex_style(hwnd: HWND, transparent: bool) {
    unsafe {
        let cur = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
        let flag = WS_EX_TRANSPARENT.0 as isize;
        let next = if transparent { cur | flag } else { cur & !flag };
        if next != cur {
            SetWindowLongPtrW(hwnd, GWL_EXSTYLE, next);
            let _ = SetWindowPos(
                hwnd,
                None,
                0,
                0,
                0,
                0,
                SWP_FRAMECHANGED | SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE,
            );
        }
    }
}

pub fn run_pin_window(width: u32, height: u32, bgra: Vec<u8>, screen_x: i32, screen_y: i32) -> Result<(), String> {
    run_pin_window_with_text(width, height, bgra, screen_x, screen_y, None)
}

pub fn run_pin_window_with_text(
    width: u32,
    height: u32,
    bgra: Vec<u8>,
    screen_x: i32,
    screen_y: i32,
    source_text: Option<String>,
) -> Result<(), String> {
    let cfg = TomoyoConfig::load_or_create();
    unsafe {
        let hinst = GetModuleHandleW(None).map_err(|e| format!("{e}"))?;
        let cls = w!("TomoyoPinWindowClass");
        let wc = WNDCLASSW {
            style: CS_DBLCLKS,
            lpfnWndProc: Some(pin_wndproc),
            hInstance: hinst.into(),
            hCursor: LoadCursorW(None, IDC_SIZEALL).unwrap_or_default(),
            lpszClassName: cls,
            ..Default::default()
        };
        let _ = RegisterClassW(&wc);

        let mut cur = POINT::default();
        let _ = GetCursorPos(&mut cur);
        let anchor = if screen_x == i32::MIN { cur } else { POINT { x: screen_x, y: screen_y } };
        let work = work_rect_for(anchor);
        let sw = (work.right - work.left).max(640) as f32;
        let sh = (work.bottom - work.top).max(480) as f32;
        let (init_scale, init_w, init_h) = pin_view::fit_pin(width, height, sw as i32, sh as i32);
        let raw_x = if screen_x == i32::MIN { cur.x - init_w / 2 } else { screen_x };
        let raw_y = if screen_y == i32::MIN { cur.y - init_h / 2 } else { screen_y };
        let px = raw_x.clamp(work.left + 16, (work.right - init_w - 16).max(work.left + 16));
        let py = raw_y.clamp(work.top + 16, (work.bottom - init_h - 16).max(work.top + 16));

        let cap = cfg.capture.with_plugin_overrides(cfg.plugin_settings.get(tomoyo_core::PLUGIN_CAPTURE));
        let init_op = cap.pin_opacity.clamp(30, 100);
        let mut st = Box::new(PinState {
            img_w: width,
            img_h: height,
            bgra,
            source_text,
            scale: init_scale,
            view_x: 0,
            view_y: 0,
            opacity_pct: init_op,
            topmost: true,
            click_through: false,
            ghost_alt_paused: false,
            pre_ghost_opacity: init_op,
            toggle_msg: crate::region_prefs::toggle_all_pins_msg(),
            hidden_by_boss: false,
            save_dir: cap.save_dir,
            drag: DragState::default(),
        });

        let hwnd = CreateWindowExW(
            WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_LAYERED,
            cls,
            w!("Tomoyo Pin"),
            WS_POPUP,
            px,
            py,
            init_w,
            init_h,
            None,
            None,
            Some(hinst.into()),
            None,
        )
        .map_err(|e| format!("CreateWindowExW pin failed: {e}"))?;

        SetWindowLongPtrW(hwnd, GWLP_USERDATA, &mut *st as *mut PinState as isize);
        crate::overlay_ime::disable_ime_for_window(hwnd);
        st.apply_opacity(hwnd);
        let _ = ShowWindow(hwnd, SW_SHOW);
        let _ = InvalidateRect(Some(hwnd), None, false);

        let mut msg = MSG::default();
        while GetMessageW(&mut msg, None, 0, 0).into() {
            DispatchMessageW(&msg);
        }
    }
    Ok(())
}

unsafe extern "system" fn pin_wndproc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    let ptr = unsafe { GetWindowLongPtrW(hwnd, GWLP_USERDATA) } as *mut PinState;
    if ptr.is_null() {
        return unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) };
    }
    let st = unsafe { &mut *ptr };

    if st.toggle_msg != 0 && msg == st.toggle_msg {
        if st.click_through && !st.hidden_by_boss {
            st.set_click_through(hwnd, false);
        } else {
            st.hidden_by_boss = !st.hidden_by_boss;
            unsafe { let _ = ShowWindow(hwnd, if st.hidden_by_boss { SW_HIDE } else { SW_SHOWNOACTIVATE }); }
        }
        return LRESULT(0);
    }

    match msg {
        WM_ERASEBKGND => LRESULT(1),
        WM_TIMER if wparam.0 == TIMER_GHOST_PEEK => {
            if st.click_through {
                let alt_down = unsafe { (GetAsyncKeyState(VK_MENU.0 as i32) as u16 & 0x8000) != 0 };
                if alt_down && !st.ghost_alt_paused {
                    st.ghost_alt_paused = true;
                    set_transparent_ex_style(hwnd, false);
                } else if !alt_down && st.ghost_alt_paused {
                    st.ghost_alt_paused = false;
                    set_transparent_ex_style(hwnd, true);
                }
            }
            LRESULT(0)
        }
        WM_LBUTTONDOWN => {
            let mut pt = POINT::default();
            let mut rc = RECT::default();
            unsafe {
                let _ = GetCursorPos(&mut pt);
                let _ = GetWindowRect(hwnd, &mut rc);
                SetCapture(hwnd);
            }
            st.drag = DragState { active: true, moved: false, start_cursor: pt, start_x: rc.left, start_y: rc.top };
            LRESULT(0)
        }
        WM_MOUSEMOVE => {
            if st.drag.active {
                let mut pt = POINT::default();
                let mut rc = RECT::default();
                unsafe {
                    let _ = GetCursorPos(&mut pt);
                    let _ = GetWindowRect(hwnd, &mut rc);
                }
                let dx = pt.x - st.drag.start_cursor.x;
                let dy = pt.y - st.drag.start_cursor.y;
                if st.drag.moved || dx.abs() >= 2 || dy.abs() >= 2 {
                    st.drag.moved = true;
                    let (nx, ny) = clamp_pin_origin(
                        st.drag.start_x + dx,
                        st.drag.start_y + dy,
                        (rc.right - rc.left).max(1),
                        (rc.bottom - rc.top).max(1),
                        virtual_desktop_rect(),
                    );
                    unsafe {
                        let _ = SetWindowPos(hwnd, None, nx, ny, 0, 0, SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE);
                    }
                }
            }
            LRESULT(0)
        }
        WM_LBUTTONUP | WM_CAPTURECHANGED => {
            if st.drag.active {
                st.drag.active = false;
                if msg == WM_LBUTTONUP {
                    unsafe { let _ = ReleaseCapture(); }
                }
            }
            LRESULT(0)
        }
        WM_PAINT => {
            st.paint(hwnd);
            LRESULT(0)
        }
        WM_MOUSEWHEEL => {
            st.on_wheel(hwnd, ((wparam.0 >> 16) & 0xFFFF) as i16);
            LRESULT(0)
        }
        WM_LBUTTONDBLCLK | WM_NCLBUTTONDBLCLK | WM_MBUTTONUP | WM_NCMBUTTONUP => {
            unsafe { let _ = DestroyWindow(hwnd); }
            LRESULT(0)
        }
        WM_RBUTTONUP | WM_NCRBUTTONUP => {
            st.show_context_menu(hwnd);
            LRESULT(0)
        }
        WM_IME_SETCONTEXT | WM_IME_STARTCOMPOSITION | WM_IME_COMPOSITION | WM_CHAR => LRESULT(0),
        WM_SYSKEYDOWN => {
            let vk = crate::overlay_ime::resolve_physical_vk(hwnd, wparam.0 as u16, lparam);
            if vk == b'X' as u16 {
                st.set_click_through(hwnd, !st.click_through);
                LRESULT(0)
            } else {
                unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
            }
        }
        WM_KEYDOWN => {
            let vk = crate::overlay_ime::resolve_physical_vk(hwnd, wparam.0 as u16, lparam);
            let ctrl = unsafe { (GetKeyState(VK_CONTROL.0 as i32) as u16 & 0x8000) != 0 };
            if vk == VK_ESCAPE.0 {
                unsafe { let _ = DestroyWindow(hwnd); }
            } else if ctrl && vk == b'C' as u16 {
                if let Some(txt) = &st.source_text { copy_text_to_clipboard(txt); } else { let _ = copy_bgra_to_clipboard(st.img_w, st.img_h, &st.bgra); }
            } else if ctrl && vk == b'S' as u16 {
                st.save_image_interactive(hwnd);
            } else if vk == b'O' as u16 {
                let _ = handoff_to_ocr_or_translate(st.img_w, st.img_h, &st.bgra, false);
            } else if vk == b'L' as u16 {
                if let Some(txt) = &st.source_text { handoff_text_to_translator(txt); } else { let _ = handoff_to_ocr_or_translate(st.img_w, st.img_h, &st.bgra, true); }
            } else {
                let _ = st.on_scroll_key(hwnd, vk);
            }
            LRESULT(0)
        }
        WM_DESTROY => {
            unsafe {
                let _ = KillTimer(Some(hwnd), TIMER_GHOST_PEEK);
                PostQuitMessage(0);
            }
            LRESULT(0)
        }
        _ => unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) },
    }
}
