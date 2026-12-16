//! Cascading Level-1 / Level-2 Win32 popup controller with try-in-place persistence.

use super::cascade_wndproc::popup_wndproc;
use super::panel::{
    apply_panel_dwm, create_panel_window, place_child_on_monitor, place_on_monitor, PanelState,
};
use super::{MenuStepOutcome, PopupEntry};
use crate::renderer::{FontPack, ThemePalette};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::OnceLock;
use windows::core::w;
use windows::Win32::Foundation::{HWND, LPARAM, POINT, WPARAM};
use windows::Win32::Graphics::Gdi::InvalidateRect;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::WindowsAndMessaging::{
    DestroyWindow, GetCursorPos, GetMessageW, IsWindow, KillTimer, LoadCursorW, PostMessageW,
    PostQuitMessage, RegisterClassW, SetForegroundWindow, SetWindowLongPtrW, SetWindowPos,
    ShowWindow, TranslateMessage, GWLP_USERDATA, HWND_TOPMOST, IDC_ARROW, MSG, SWP_NOACTIVATE,
    SWP_NOMOVE, SWP_NOSIZE, SW_SHOW, SW_SHOWNOACTIVATE, WM_NULL, WNDCLASSW,
};

pub(super) const SUBMENU_SWITCH_TIMER: usize = 701;

static SUPPRESS_DEACTIVATE_DEPTH: AtomicUsize = AtomicUsize::new(0);
struct SuppressDeactivateGuard;
impl Drop for SuppressDeactivateGuard {
    fn drop(&mut self) { SUPPRESS_DEACTIVATE_DEPTH.fetch_sub(1, Ordering::SeqCst); }
}
fn enter_suppress_deactivate() -> SuppressDeactivateGuard {
    SUPPRESS_DEACTIVATE_DEPTH.fetch_add(1, Ordering::SeqCst);
    SuppressDeactivateGuard
}
pub(super) fn is_deactivate_suppressed() -> bool { SUPPRESS_DEACTIVATE_DEPTH.load(Ordering::SeqCst) > 0 }

pub(super) struct MenuSession<'a> {
    pub pal: ThemePalette,
    pub scale: f32,
    pub fonts: FontPack,
    pub owner: Option<HWND>,
    pub lvl1: PanelState,
    pub lvl2: Option<PanelState>,
    pub pending_sub_idx: Option<usize>,
    pub external_deactivate: AtomicBool,
    pub closed: AtomicBool,
    pub on_command: &'a mut dyn FnMut(u32) -> MenuStepOutcome,
}

static MENU_CLASS_OK: OnceLock<bool> = OnceLock::new();

pub(super) fn run_session(
    style: super::PopupMenuStyle<'_>,
    entries: Vec<PopupEntry>,
    on_command: &mut dyn FnMut(u32) -> MenuStepOutcome,
) -> bool {
    if entries.is_empty() {
        return false;
    }
    let scale = style.dpi_scale.max(1.0);
    ensure_popup_class();

    let mut pt = POINT::default();
    unsafe { let _ = GetCursorPos(&mut pt); }

    let fonts = FontPack::create(
        scale,
        style.font_regular,
        style.font_medium,
        &tomoyo_core::TypographyConfig::default(),
    );
    let pal = style.pal;
    let owner = style.owner;
    let align_bottom = style.align_bottom;
    let sess = Box::new(MenuSession {
        pal,
        scale,
        fonts,
        owner,
        lvl1: PanelState::from_entries(entries, false),
        lvl2: None,
        pending_sub_idx: None,
        external_deactivate: AtomicBool::new(false),
        closed: AtomicBool::new(false),
        on_command,
    });

    let w_px = (sess.lvl1.w_dip * scale).round() as i32;
    let h_px = (sess.lvl1.h_dip * scale).round() as i32;
    let (x, y) = place_on_monitor(pt, w_px, h_px, align_bottom);
    let sess_ptr = Box::into_raw(sess);
    let Some(hwnd1) = create_panel_window(x, y, w_px, h_px, pal.is_dark, owner, sess_ptr as isize) else {
        unsafe { drop(Box::from_raw(sess_ptr)); }
        return false;
    };
    unsafe { (*sess_ptr).lvl1.hwnd = hwnd1; }

    unsafe {
        let _ = ShowWindow(hwnd1, SW_SHOW);
        let _ = SetForegroundWindow(hwnd1);

        let mut msg = MSG::default();
        loop {
            if (*sess_ptr).closed.load(Ordering::SeqCst) {
                break;
            }
            let ret = GetMessageW(&mut msg, None, 0, 0);
            if ret.0 <= 0 {
                if ret.0 == 0 {
                    PostQuitMessage(msg.wParam.0 as i32);
                }
                break;
            }
            let _ = TranslateMessage(&msg);
            windows::Win32::UI::WindowsAndMessaging::DispatchMessageW(&msg);
        }

        let _guard = enter_suppress_deactivate();
        close_child_panel(&mut *sess_ptr);
        let ext = (*sess_ptr).external_deactivate.load(Ordering::SeqCst);
        if !ext
            && let Some(own) = (*sess_ptr).owner
            && IsWindow(Some(own)).as_bool()
        {
            let _ = SetForegroundWindow(own);
        }
        SetWindowLongPtrW(hwnd1, GWLP_USERDATA, 0);
        let _ = DestroyWindow(hwnd1);
        drop(Box::from_raw(sess_ptr));
        ext
    }
}

fn ensure_popup_class() {
    MENU_CLASS_OK.get_or_init(|| unsafe {
        let Ok(hinst) = GetModuleHandleW(None) else { return false };
        let wc = WNDCLASSW {
            lpfnWndProc: Some(popup_wndproc),
            hInstance: hinst.into(),
            hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
            lpszClassName: w!("TomoyoThemedPopupMenu"),
            ..Default::default()
        };
        RegisterClassW(&wc) != 0
    });
}

pub(super) fn close_child_panel(sess: &mut MenuSession<'_>) {
    sess.lvl1.active_sub_idx = None;
    sess.pending_sub_idx = None;
    unsafe {
        let _ = KillTimer(Some(sess.lvl1.hwnd), SUBMENU_SWITCH_TIMER);
    }
    if let Some(child) = sess.lvl2.take() {
        let _guard = enter_suppress_deactivate();
        unsafe {
            SetWindowLongPtrW(child.hwnd, GWLP_USERDATA, 0);
            if IsWindow(Some(child.hwnd)).as_bool() {
                let _ = DestroyWindow(child.hwnd);
            }
        }
    }
}

pub(super) fn open_child_submenu(sess: &mut MenuSession<'_>, idx: usize) {
    let Some(PopupEntry::Submenu { children, .. }) = sess.lvl1.entries.get(idx) else {
        close_child_panel(sess);
        return;
    };
    if children.is_empty() {
        close_child_panel(sess);
        return;
    }
    let children_clone = children.clone();
    if sess.lvl1.active_sub_idx == Some(idx)
        && let Some(child) = sess.lvl2.as_mut()
    {
        child.update_entries(children_clone, sess.scale);
        unsafe { let _ = InvalidateRect(Some(child.hwnd), None, false); }
        return;
    }

    close_child_panel(sess);
    let mut panel = PanelState::from_entries(children_clone, true);
    let cw = (panel.w_dip * sess.scale).round() as i32;
    let ch = (panel.h_dip * sess.scale).round() as i32;
    let row_y0_px = (sess.lvl1.metrics[idx].y0 * sess.scale).round() as i32;
    let (cx, cy) = place_child_on_monitor(sess.lvl1.hwnd, row_y0_px, cw, ch, sess.scale);
    let sess_ptr = sess as *mut MenuSession<'_> as isize;
    let Some(hwnd2) = create_panel_window(cx, cy, cw, ch, sess.pal.is_dark, Some(sess.lvl1.hwnd), sess_ptr) else {
        return;
    };
    panel.hwnd = hwnd2;
    sess.lvl1.active_sub_idx = Some(idx);
    sess.lvl2 = Some(panel);
    unsafe {
        let _ = SetWindowPos(hwnd2, Some(HWND_TOPMOST), cx, cy, cw, ch, SWP_NOACTIVATE);
        let _ = ShowWindow(hwnd2, SW_SHOWNOACTIVATE);
        let _ = InvalidateRect(Some(sess.lvl1.hwnd), None, false);
    }
}

pub(super) fn invoke_command(sess: &mut MenuSession<'_>, cmd_id: u32) {
    let _guard = enter_suppress_deactivate();
    let outcome = (sess.on_command)(cmd_id);
    match outcome {
        MenuStepOutcome::Close => close_session(sess),
        MenuStepOutcome::StayOpen { entries, pal } => {
            let theme_changed = sess.pal.is_dark != pal.is_dark
                || sess.pal.pop_bg.0 != pal.pop_bg.0
                || sess.pal.pop_bg.2 != pal.pop_bg.2;
            sess.pal = pal;
            if theme_changed {
                apply_panel_dwm(sess.lvl1.hwnd, pal.is_dark);
                if let Some(c) = &sess.lvl2 {
                    apply_panel_dwm(c.hwnd, pal.is_dark);
                }
            }
            let active_sub = sess.lvl1.active_sub_idx;
            sess.lvl1.update_entries(entries, sess.scale);
            if let Some(sub_idx) = active_sub {
                if let Some(PopupEntry::Submenu { children, .. }) = sess.lvl1.entries.get(sub_idx).cloned() {
                    if let Some(child) = sess.lvl2.as_mut() {
                        child.update_entries(children, sess.scale);
                        unsafe { let _ = InvalidateRect(Some(child.hwnd), None, false); }
                    }
                } else {
                    close_child_panel(sess);
                }
            }
            unsafe {
                let _ = SetWindowPos(sess.lvl1.hwnd, Some(HWND_TOPMOST), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
                if let Some(c) = &sess.lvl2 {
                    let _ = SetWindowPos(c.hwnd, Some(HWND_TOPMOST), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
                }
                let _ = SetForegroundWindow(sess.lvl1.hwnd);
                let _ = InvalidateRect(Some(sess.lvl1.hwnd), None, false);
            }
        }
    }
}

pub(super) fn close_session(sess: &mut MenuSession<'_>) {
    sess.closed.store(true, Ordering::SeqCst);
    unsafe { let _ = PostMessageW(Some(sess.lvl1.hwnd), WM_NULL, WPARAM(0), LPARAM(0)); }
}
