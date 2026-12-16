//! Modal custom filter-tag creation & edit window creation, message loop, and persistence.

use super::bootstrap::apply_dwm_attributes;
use super::filter_dialog::{
    blend_rgb, dlg_edit_subclass_proc, filter_dlg_proc, parse_extensions, try_submit, DlgState,
    ID_EDITS,
};
use super::filter_dialog_ui::{format_rule_preview, DlgGfx, DLG_H_DIP, DLG_W_DIP, FIELD_RECTS};
use super::{AppShell, EM_SETCUEBANNER};
use std::ffi::c_void;
use tomoyo_core::{CustomFilterTab, Lang};
use tomoyo_protocol::SearchFilter;
use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::{HWND, LPARAM, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::{
    CreateFontW, CreateSolidBrush, DeleteObject, InvalidateRect, CLEARTYPE_QUALITY,
    CLIP_DEFAULT_PRECIS, DEFAULT_CHARSET, DEFAULT_PITCH, FF_DONTCARE, FW_NORMAL, HFONT,
    OUT_DEFAULT_PRECIS,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Input::KeyboardAndMouse::SetFocus;
use windows::Win32::UI::Shell::{RemoveWindowSubclass, SetWindowSubclass};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DestroyWindow, DispatchMessageW, GetMessageW, GetWindowRect,
    IsDialogMessageW, LoadCursorW, RegisterClassW, SendMessageW, SetForegroundWindow,
    SetWindowLongPtrW, SetWindowPos, ShowWindow, TranslateMessage, ES_AUTOHSCROLL, ES_LEFT,
    GWLP_USERDATA, HMENU, HWND_TOP, IDC_ARROW, MSG, SW_SHOW, WINDOW_STYLE, WM_LBUTTONDOWN,
    WM_KEYDOWN, WM_MBUTTONDOWN, WM_NCLBUTTONDOWN, WM_NCRBUTTONDOWN, WM_RBUTTONDOWN, WM_SETFONT,
    WNDCLASSW, WS_CHILD, WS_CLIPCHILDREN, WS_POPUP, WS_TABSTOP, WS_VISIBLE,
};

fn create_dlg_font(scale: f32, dip_h: f32, face: &str) -> HFONT {
    let h = -(dip_h * scale).round() as i32;
    let fw: Vec<u16> = face.encode_utf16().chain(std::iter::once(0)).collect();
    unsafe {
        CreateFontW(
            h, 0, 0, 0, FW_NORMAL.0 as i32, 0, 0, 0, DEFAULT_CHARSET, OUT_DEFAULT_PRECIS,
            CLIP_DEFAULT_PRECIS, CLEARTYPE_QUALITY, (DEFAULT_PITCH.0 | FF_DONTCARE.0) as u32,
            PCWSTR(fw.as_ptr()),
        )
    }
}

impl AppShell {
    pub(super) fn open_custom_filter_dialog(&mut self, edit_idx: Option<usize>) {
        let _modal = super::enter_modal_overlay();
        let existing = edit_idx.and_then(|i| self.config.read().ok().and_then(|c| c.custom_filters.get(i).cloned()));
        let pal = self.theme;
        let lang = self.lang;
        let scale = self.dpi_scale.max(1.0);
        let (dw, dh) = ((DLG_W_DIP * scale).round() as i32, (DLG_H_DIP * scale).round() as i32);

        let mut pr = RECT::default();
        unsafe { let _ = GetWindowRect(self.hwnd, &mut pr); }
        let dx = pr.left + ((pr.right - pr.left) - dw) / 2;
        let dy = pr.top + ((pr.bottom - pr.top) - dh).max(16) / 2;

        let cls = w!("TomoyoFluentFilterDlg");
        let hinst = unsafe { GetModuleHandleW(None).unwrap() };
        unsafe {
            let wc = WNDCLASSW { lpfnWndProc: Some(filter_dlg_proc), hInstance: hinst.into(), hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(), lpszClassName: cls, ..Default::default() };
            let _ = RegisterClassW(&wc);
        }
        let Ok(dlg) = (unsafe { CreateWindowExW(Default::default(), cls, w!("Tomoyo Tag"), WS_POPUP | WS_CLIPCHILDREN, dx, dy, dw, dh, Some(self.hwnd), None, Some(hinst.into()), None) }) else {
            return;
        };
        apply_dwm_attributes(dlg, pal.is_dark);

        let gfx = DlgGfx::new();
        let face = gfx.edit_font_face(&self.typography, self.font_regular, self.font_medium);
        let edit_font = create_dlg_font(scale, 13.0, &face);
        let cue_font = create_dlg_font(scale, 12.0, &face);
        let bg_brush = unsafe { CreateSolidBrush(pal.bg.to_colorref()) };
        let initial_vals = [
            existing.as_ref().map(|t| t.label.clone()).unwrap_or_default(),
            existing.as_ref().map(|t| t.extensions.join(", ")).unwrap_or_default(),
            existing.as_ref().map(|t| t.everything_expr.clone()).unwrap_or_default(),
        ];
        let cues = if lang == Lang::Zh {
            ["如：代码、视频、合同", "如：rs, ts, py（逗号或空格分隔）", "留空按扩展名筛选，或点选下方条件"]
        } else {
            ["e.g. Code, Videos, Contracts", "e.g. rs, ts, py (comma/space separated)", "Optional — or click chips below"]
        };

        let mut edits = [HWND::default(); 3];
        for i in 0..3 {
            let (x0, y0, x1, y1) = FIELD_RECTS[i];
            let vw: Vec<u16> = initial_vals[i].encode_utf16().chain(std::iter::once(0)).collect();
            let cw: Vec<u16> = cues[i].encode_utf16().chain(std::iter::once(0)).collect();
            let ed = unsafe {
                CreateWindowExW(
                    Default::default(), w!("EDIT"), PCWSTR(vw.as_ptr()),
                    WS_CHILD | WS_VISIBLE | WS_TABSTOP | WINDOW_STYLE((ES_LEFT | ES_AUTOHSCROLL) as u32),
                    ((x0 + 12.0) * scale).round() as i32, ((y0 + 8.0) * scale).round() as i32,
                    ((x1 - x0 - 24.0) * scale).round() as i32, ((y1 - y0 - 16.0) * scale).round() as i32,
                    Some(dlg), Some(HMENU(ID_EDITS[i] as *mut c_void)), Some(hinst.into()), None,
                ).unwrap_or_default()
            };
            unsafe {
                SendMessageW(ed, WM_SETFONT, Some(WPARAM(edit_font.0 as usize)), Some(LPARAM(0)));
                SendMessageW(ed, EM_SETCUEBANNER, Some(WPARAM(1)), Some(LPARAM(cw.as_ptr() as isize)));
            }
            edits[i] = ed;
        }

        let init_exts = parse_extensions(&initial_vals[1]);
        let init_expr = initial_vals[2].trim().to_string();
        let init_preview = format_rule_preview(&init_exts, &init_expr, lang);
        let mut st = Box::new(DlgState {
            owner_hwnd: self.hwnd, pal, lang, typo: self.typography.clone(), font_regular: self.font_regular, font_medium: self.font_medium,
            is_edit: existing.is_some(), scale, gfx, bg_brush, cue_font,
            bg_ref: pal.bg.to_colorref(), fg_ref: pal.text_primary.to_colorref(),
            cue_ref: blend_rgb(pal.text_muted, pal.bg, 0.42).to_colorref(),
            cues, edits, focused: Some(0), hovered: None, mouse_tracked: false,
            live_exts: init_exts, live_expr: init_expr, live_preview: init_preview,
            error: None, closed_by_deactivate: false, saved: false, done: false,
            out_label: String::new(), out_exts: Vec::new(), out_expr: String::new(),
        });
        let st_ptr = &mut *st as *mut DlgState;
        unsafe {
            for (i, &ed) in edits.iter().enumerate() { let _ = SetWindowSubclass(ed, Some(dlg_edit_subclass_proc), i + 1, st_ptr as usize); }
            SetWindowLongPtrW(dlg, GWLP_USERDATA, st_ptr as isize);
            let _ = ShowWindow(dlg, SW_SHOW);
            let _ = SetWindowPos(dlg, Some(HWND_TOP), dx, dy, dw, dh, Default::default());
            let _ = SetForegroundWindow(dlg);
            let _ = SetFocus(Some(edits[0]));
            let mut msg = MSG::default();
            while !(*st_ptr).done && GetMessageW(&mut msg, None, 0, 0).into() {
                if matches!(msg.message, WM_LBUTTONDOWN | WM_RBUTTONDOWN | WM_MBUTTONDOWN | WM_NCLBUTTONDOWN | WM_NCRBUTTONDOWN)
                    && msg.hwnd != dlg && !(*st_ptr).edits.contains(&msg.hwnd)
                {
                    (*st_ptr).done = true;
                    continue;
                }
                if msg.message == WM_KEYDOWN {
                    let vk = msg.wParam.0 as u32;
                    if vk == 0x1B { (*st_ptr).done = true; continue; }
                    if vk == 0x0D { try_submit(&mut *st_ptr); let _ = InvalidateRect(Some(dlg), None, false); continue; }
                }
                if !IsDialogMessageW(dlg, &msg).as_bool() { let _ = TranslateMessage(&msg); DispatchMessageW(&msg); }
            }
            for (i, &ed) in edits.iter().enumerate() { let _ = RemoveWindowSubclass(ed, Some(dlg_edit_subclass_proc), i + 1); }
            SetWindowLongPtrW(dlg, GWLP_USERDATA, 0);
            let _ = DestroyWindow(dlg);
            let _ = DeleteObject(bg_brush.into());
            let _ = DeleteObject(edit_font.into());
            let _ = DeleteObject(cue_font.into());
        }

        if st.saved {
            let new_idx = self.config.write().ok().map(|mut cfg| {
                if let Some(i) = edit_idx && let Some(tab) = cfg.custom_filters.get_mut(i) {
                    tab.label = st.out_label.clone();
                    tab.extensions = st.out_exts.clone();
                    tab.everything_expr = st.out_expr.clone();
                    tab.enabled = true;
                    let _ = cfg.sanitize();
                    let _ = cfg.save();
                    i
                } else {
                    let idx = cfg.custom_filters.len();
                    let slug = format!("custom_{}", std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis() % 100000).unwrap_or(idx as u128));
                    let tag_hint = st.out_exts.first().cloned().unwrap_or_else(|| slug.clone());
                    cfg.custom_filters.push(CustomFilterTab {
                        id: slug, label: st.out_label.clone(), tag: format!("@{tag_hint}"),
                        extensions: st.out_exts.clone(), everything_expr: st.out_expr.clone(), enabled: true,
                    });
                    let _ = cfg.sanitize();
                    let _ = cfg.save();
                    cfg.custom_filters.len().saturating_sub(1)
                }
            });
            if let Some(idx) = new_idx {
                self.active_filter = SearchFilter::Custom(idx as u8);
                self.dispatch_query();
                self.resize_to_fit_results();
                self.invalidate();
                self.show_toast(&format!("{}: {}", self.lang.pick("已保存标签", "Saved tag"), st.out_label));
            }
        }
        if !st.closed_by_deactivate {
            unsafe { let _ = SetForegroundWindow(self.hwnd); let _ = SetFocus(Some(self.edit_hwnd)); }
        }
    }
}
