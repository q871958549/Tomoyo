//! Frameless Fluent SDF + ClearType modal quick-add/edit dialog matching Tomoyo's launcher UI.

use super::bootstrap::read_edit_text;
use super::filter_dialog_ui::{
    format_rule_preview, hit_test_dlg, toggle_expr_token, DlgGfx, DlgHit, DlgRenderParams,
    COND_CHIPS, HEADER_H_DIP, PRESETS,
};
use super::suppress_edit_change;
use crate::renderer::Rgb;
use std::ffi::c_void;
use tomoyo_core::{Lang, TypographyConfig};
use windows::core::PCWSTR;
use windows::Win32::Foundation::{COLORREF, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::{
    BeginPaint, DrawTextW, EndPaint, GetDC, InvalidateRect, ReleaseDC, ScreenToClient,
    SelectObject, SetBkColor, SetBkMode, SetTextColor, DT_END_ELLIPSIS, DT_LEFT, DT_NOPREFIX,
    DT_SINGLELINE, DT_VCENTER, HBRUSH, HDC, HFONT, PAINTSTRUCT, TRANSPARENT,
};
use windows::Win32::UI::Controls::WM_MOUSELEAVE;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    SetFocus, TrackMouseEvent, TME_LEAVE, TRACKMOUSEEVENT,
};
use windows::Win32::UI::Shell::DefSubclassProc;
use windows::Win32::UI::WindowsAndMessaging::{
    DefWindowProcW, GetClientRect, GetCursorPos, GetWindowLongPtrW, GetWindowTextLengthW,
    LoadCursorW, SetCursor, SetWindowTextW, GWLP_USERDATA, HTCAPTION, HTCLIENT, IDC_HAND,
    WM_ACTIVATE, WM_CLOSE, WM_COMMAND, WM_CTLCOLOREDIT, WM_ERASEBKGND, WM_KILLFOCUS,
    WM_LBUTTONUP, WM_MOUSEMOVE, WM_NCHITTEST, WM_PAINT, WM_SETCURSOR, WM_SETFOCUS,
};

pub(super) const ID_EDITS: [usize; 3] = [201, 202, 203];
const EN_SETFOCUS_CODE: u32 = 0x0100;
const EN_KILLFOCUS_CODE: u32 = 0x0200;
const EN_CHANGE_CODE: u32 = 0x0300;

pub(super) struct DlgState {
    pub(super) owner_hwnd: HWND,
    pub(super) pal: crate::renderer::ThemePalette,
    pub(super) lang: Lang,
    pub(super) typo: TypographyConfig,
    pub(super) font_regular: &'static str,
    pub(super) font_medium: &'static str,
    pub(super) is_edit: bool,
    pub(super) scale: f32,
    pub(super) gfx: DlgGfx,
    pub(super) bg_brush: HBRUSH,
    pub(super) cue_font: HFONT,
    pub(super) bg_ref: COLORREF,
    pub(super) fg_ref: COLORREF,
    pub(super) cue_ref: COLORREF,
    pub(super) cues: [&'static str; 3],
    pub(super) edits: [HWND; 3],
    pub(super) focused: Option<u8>,
    pub(super) hovered: Option<DlgHit>,
    pub(super) mouse_tracked: bool,
    pub(super) live_exts: Vec<String>,
    pub(super) live_expr: String,
    pub(super) live_preview: String,
    pub(super) error: Option<String>,
    pub(super) closed_by_deactivate: bool,
    pub(super) saved: bool,
    pub(super) done: bool,
    pub(super) out_label: String,
    pub(super) out_exts: Vec<String>,
    pub(super) out_expr: String,
}

pub(super) fn blend_rgb(a: Rgb, b: Rgb, t: f32) -> Rgb {
    let mix = |x: u8, y: u8| ((x as f32) * (1.0 - t) + (y as f32) * t).round() as u8;
    Rgb(mix(a.0, b.0), mix(a.1, b.1), mix(a.2, b.2))
}

pub(super) fn parse_extensions(raw: &str) -> Vec<String> {
    let mut out = Vec::new();
    for part in raw.split([',', ';', ' ', '\t', '，', '；']) {
        let ext = part.trim().trim_start_matches('.').to_ascii_lowercase();
        if !ext.is_empty() && !out.contains(&ext) {
            out.push(ext);
        }
    }
    out
}

fn refresh_live_preview(st: &mut DlgState) {
    st.live_exts = parse_extensions(&read_edit_text(st.edits[1]));
    st.live_expr = read_edit_text(st.edits[2]).trim().to_string();
    st.live_preview = format_rule_preview(&st.live_exts, &st.live_expr, st.lang);
}

fn set_edit_str(hwnd: HWND, text: &str) {
    let wide: Vec<u16> = text.encode_utf16().chain(std::iter::once(0)).collect();
    let _sup = suppress_edit_change();
    unsafe {
        let _ = SetWindowTextW(hwnd, PCWSTR(wide.as_ptr()));
        let _ = InvalidateRect(Some(hwnd), None, true);
    }
}

pub(super) fn try_submit(st: &mut DlgState) {
    let name = read_edit_text(st.edits[0]).trim().to_string();
    let exts = parse_extensions(&read_edit_text(st.edits[1]));
    let expr = read_edit_text(st.edits[2]).trim().to_string();
    if name.is_empty() {
        st.error = Some(st.lang.pick("请输入标签名称", "Please enter a tag name").into());
        unsafe { let _ = SetFocus(Some(st.edits[0])); }
        return;
    }
    if exts.is_empty() && expr.is_empty() {
        st.error = Some(st.lang.pick("请填写扩展名或点选上方筛选条件", "Add extensions or pick a condition chip").into());
        unsafe { let _ = SetFocus(Some(st.edits[1])); }
        return;
    }
    (st.out_label, st.out_exts, st.out_expr, st.saved, st.done) = (name, exts, expr, true, true);
}

pub(super) unsafe extern "system" fn dlg_edit_subclass_proc(
    hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM, uid_subclass: usize, ref_data: usize,
) -> LRESULT {
    let res = unsafe { DefSubclassProc(hwnd, msg, wparam, lparam) };
    let st_ptr = ref_data as *const DlgState;
    if st_ptr.is_null() { return res; }
    let idx = uid_subclass.saturating_sub(1);
    if matches!(msg, WM_SETFOCUS | WM_KILLFOCUS) && unsafe { GetWindowTextLengthW(hwnd) } == 0 {
        unsafe { let _ = InvalidateRect(Some(hwnd), None, true); }
    } else if msg == WM_PAINT && unsafe { GetWindowTextLengthW(hwnd) } == 0 && idx < 3 {
        let st = unsafe { &*st_ptr };
        let mut rc = RECT::default();
        unsafe { let _ = GetClientRect(hwnd, &mut rc); }
        rc.left += 2;
        let mut wide: Vec<u16> = st.cues[idx].encode_utf16().collect();
        let dc = unsafe { GetDC(Some(hwnd)) };
        if !dc.0.is_null() {
            unsafe {
                let old = SelectObject(dc, st.cue_font.into());
                let _ = SetBkMode(dc, TRANSPARENT);
                let _ = SetTextColor(dc, st.cue_ref);
                let _ = DrawTextW(dc, &mut wide, &mut rc, DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS | DT_NOPREFIX);
                let _ = SelectObject(dc, old);
                let _ = ReleaseDC(Some(hwnd), dc);
            }
        }
    }
    res
}

pub(super) unsafe extern "system" fn filter_dlg_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    let ptr = unsafe { GetWindowLongPtrW(hwnd, GWLP_USERDATA) } as *mut DlgState;
    if ptr.is_null() {
        return unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) };
    }
    let st = unsafe { &mut *ptr };
    match msg {
        WM_ERASEBKGND => LRESULT(1),
        WM_ACTIVATE => {
            if (wparam.0 & 0xFFFF) == 0 {
                let next = HWND(lparam.0 as *mut c_void);
                if next != hwnd && !st.edits.contains(&next) {
                    st.closed_by_deactivate = next != st.owner_hwnd;
                    st.done = true;
                }
            }
            LRESULT(0)
        }
        WM_PAINT => {
            let mut ps = PAINTSTRUCT::default();
            let hdc = unsafe { BeginPaint(hwnd, &mut ps) };
            let mut rc = RECT::default();
            unsafe { let _ = GetClientRect(hwnd, &mut rc); }
            let has_rule = !st.live_exts.is_empty() || !st.live_expr.is_empty();
            st.gfx.paint(hdc, rc.right - rc.left, rc.bottom - rc.top, &DlgRenderParams {
                pal: st.pal, lang: st.lang, typo: &st.typo,
                font_regular: st.font_regular, font_medium: st.font_medium,
                is_edit: st.is_edit, scale: st.scale,
                focused: st.focused, hovered: st.hovered, has_rule,
                live_expr: &st.live_expr, preview: &st.live_preview,
                error: st.error.as_deref(),
            });
            unsafe { let _ = EndPaint(hwnd, &ps); }
            LRESULT(0)
        }
        WM_NCHITTEST => {
            let mut pt = POINT { x: (lparam.0 & 0xFFFF) as i16 as i32, y: ((lparam.0 >> 16) & 0xFFFF) as i16 as i32 };
            unsafe { let _ = ScreenToClient(hwnd, &mut pt); }
            if (pt.y as f32 / st.scale) <= HEADER_H_DIP && hit_test_dlg(pt.x as f32 / st.scale, pt.y as f32 / st.scale).is_none() {
                LRESULT(HTCAPTION as isize)
            } else { LRESULT(HTCLIENT as isize) }
        }
        WM_SETCURSOR => {
            if (lparam.0 & 0xFFFF) as u32 == HTCLIENT {
                let mut pt = POINT::default();
                unsafe { let _ = GetCursorPos(&mut pt); let _ = ScreenToClient(hwnd, &mut pt); }
                if hit_test_dlg(pt.x as f32 / st.scale, pt.y as f32 / st.scale).is_some()
                    && let Ok(cur) = unsafe { LoadCursorW(None, IDC_HAND) } {
                    unsafe { SetCursor(Some(cur)); }
                    return LRESULT(1);
                }
            }
            unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
        }
        WM_MOUSEMOVE => {
            if !st.mouse_tracked {
                st.mouse_tracked = true;
                let mut tme = TRACKMOUSEEVENT { cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: hwnd, dwHoverTime: 0 };
                unsafe { let _ = TrackMouseEvent(&mut tme); }
            }
            let (x, y) = ((lparam.0 & 0xFFFF) as i16 as f32, ((lparam.0 >> 16) & 0xFFFF) as i16 as f32);
            let next = hit_test_dlg(x / st.scale, y / st.scale);
            if next != st.hovered { st.hovered = next; unsafe { let _ = InvalidateRect(Some(hwnd), None, false); } }
            LRESULT(0)
        }
        WM_MOUSELEAVE => {
            st.mouse_tracked = false;
            if st.hovered.take().is_some() { unsafe { let _ = InvalidateRect(Some(hwnd), None, false); } }
            LRESULT(0)
        }
        WM_LBUTTONUP => {
            let (x, y) = ((lparam.0 & 0xFFFF) as i16 as f32, ((lparam.0 >> 16) & 0xFFFF) as i16 as f32);
            match hit_test_dlg(x / st.scale, y / st.scale) {
                Some(DlgHit::Close | DlgHit::Cancel) => st.done = true,
                Some(DlgHit::Save) => { try_submit(st); unsafe { let _ = InvalidateRect(Some(hwnd), None, false); } }
                Some(DlgHit::Preset(idx)) => {
                    let (lz, le, exts) = PRESETS[idx];
                    set_edit_str(st.edits[0], if st.lang == Lang::Zh { lz } else { le });
                    set_edit_str(st.edits[1], exts);
                    st.error = None;
                    refresh_live_preview(st);
                    unsafe { let _ = SetFocus(Some(st.edits[1])); let _ = InvalidateRect(Some(hwnd), None, false); }
                }
                Some(DlgHit::CondChip(idx)) => {
                    let next = toggle_expr_token(&read_edit_text(st.edits[2]), COND_CHIPS[idx].2);
                    set_edit_str(st.edits[2], &next);
                    st.error = None;
                    refresh_live_preview(st);
                    unsafe { let _ = SetFocus(Some(st.edits[2])); let _ = InvalidateRect(Some(hwnd), None, false); }
                }
                None => {}
            }
            LRESULT(0)
        }
        WM_CTLCOLOREDIT => {
            let dc = HDC(wparam.0 as *mut c_void);
            unsafe { let _ = SetBkColor(dc, st.bg_ref); let _ = SetTextColor(dc, st.fg_ref); }
            LRESULT(st.bg_brush.0 as isize)
        }
        WM_COMMAND => {
            let (id, code) = (wparam.0 & 0xFFFF, ((wparam.0 >> 16) & 0xFFFF) as u32);
            if let Some(fi) = ID_EDITS.iter().position(|&eid| eid == id) {
                if code == EN_SETFOCUS_CODE { st.focused = Some(fi as u8); }
                else if code == EN_KILLFOCUS_CODE && st.focused == Some(fi as u8) { st.focused = None; }
                else if code == EN_CHANGE_CODE { st.error = None; refresh_live_preview(st); }
                else { return LRESULT(0); }
                unsafe { let _ = InvalidateRect(Some(hwnd), None, false); }
            }
            LRESULT(0)
        }
        WM_CLOSE => { st.done = true; LRESULT(0) }
        _ => unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) },
    }
}
