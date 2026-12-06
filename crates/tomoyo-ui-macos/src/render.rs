//! CoreGraphics / CoreText panel frame contract and on-demand ephemeral `WKWebView` host.

use crate::bridge::MacNativePanel;
use std::ffi::c_void;
use tomoyo_protocol::ResultItem;

#[cfg(target_os = "macos")]
#[repr(C)]
struct TomoyoMacRowFfi {
    title: *const std::ffi::c_char,
    subtitle: *const std::ffi::c_char,
    badge: *const std::ffi::c_char,
    selected: std::ffi::c_int,
}

#[cfg(target_os = "macos")]
unsafe extern "C" {
    fn tomoyo_macos_render_panel(
        panel: *mut c_void,
        w: std::ffi::c_int,
        h: std::ffi::c_int,
        scale: std::ffi::c_int,
        bg_rgb: u32,
        fg_rgb: u32,
        muted_rgb: u32,
        accent_rgb: u32,
        query: *const std::ffi::c_char,
        rows: *const TomoyoMacRowFfi,
        row_count: usize,
    ) -> std::ffi::c_int;
    fn tomoyo_macos_webview_open_html(
        title: *const std::ffi::c_char,
        w: std::ffi::c_int,
        h: std::ffi::c_int,
        html: *const std::ffi::c_char,
        cb: unsafe extern "C" fn(*mut c_void, *const std::ffi::c_char),
        ctx: *mut c_void,
    ) -> *mut c_void;
    fn tomoyo_macos_webview_eval_js(wv: *mut c_void, js: *const std::ffi::c_char) -> std::ffi::c_int;
    fn tomoyo_macos_webview_close(wv: *mut c_void);
}

pub const MAC_MAX_VISIBLE_ROWS: usize = 10;
pub const MAC_SEARCH_BAR_HEIGHT: i32 = 62;
pub const MAC_ROW_HEIGHT: i32 = 52;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MacThemePalette {
    pub bg_rgb: u32,
    pub fg_rgb: u32,
    pub muted_rgb: u32,
    pub accent_rgb: u32,
}

impl MacThemePalette {
    pub fn from_name(theme: &str) -> Self {
        match theme.trim().to_ascii_lowercase().as_str() {
            "light" => Self {
                bg_rgb: 0xF8F9FC,
                fg_rgb: 0x18181B,
                muted_rgb: 0x71717A,
                accent_rgb: 0x5B5BD6,
            },
            "midnight" => Self {
                bg_rgb: 0x0F172A,
                fg_rgb: 0xF1F5F9,
                muted_rgb: 0x94A3B8,
                accent_rgb: 0x60A5FA,
            },
            _ => Self {
                bg_rgb: 0x16161C,
                fg_rgb: 0xF4F4F5,
                muted_rgb: 0x8E8E9E,
                accent_rgb: 0x7C6AF7,
            },
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MacRenderRow {
    pub title: String,
    pub subtitle: String,
    pub badge: String,
    pub selected: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MacRenderFrame {
    pub query: String,
    pub rows: Vec<MacRenderRow>,
    pub palette: MacThemePalette,
    pub width: i32,
    pub height: i32,
    pub backing_scale: i32,
}

impl MacRenderFrame {
    pub fn from_search_items(
        items: &[ResultItem],
        query: &str,
        selected_idx: usize,
        palette: MacThemePalette,
        width: i32,
        backing_scale: i32,
    ) -> Self {
        let rows: Vec<MacRenderRow> = items
            .iter()
            .take(MAC_MAX_VISIBLE_ROWS)
            .enumerate()
            .map(|(idx, item)| MacRenderRow {
                title: item.title.clone(),
                subtitle: item.subtitle.clone(),
                badge: item
                    .badge
                    .clone()
                    .unwrap_or_else(|| item.category.short_label().to_string()),
                selected: idx == selected_idx,
            })
            .collect();
        let height = MAC_SEARCH_BAR_HEIGHT + (rows.len() as i32) * MAC_ROW_HEIGHT + if rows.is_empty() { 4 } else { 12 };
        Self {
            query: query.to_string(),
            rows,
            palette,
            width: width.clamp(480, 1280),
            height,
            backing_scale: backing_scale.clamp(1, 3),
        }
    }
}

/// Ephemeral on-demand WKWebView host (zero resident WebKit RAM when closed).
pub struct MacWebViewHost {
    #[cfg(target_os = "macos")]
    raw: *mut c_void,
}

impl MacWebViewHost {
    pub fn open_html(
        title: &str,
        width: i32,
        height: i32,
        html: &str,
        #[cfg_attr(not(target_os = "macos"), allow(unused_variables))]
        on_msg: unsafe extern "C" fn(*mut c_void, *const std::ffi::c_char),
        #[cfg_attr(not(target_os = "macos"), allow(unused_variables))]
        ctx: *mut c_void,
    ) -> Result<Self, String> {
        #[cfg(target_os = "macos")]
        {
            use std::ffi::CString;
            let ct = CString::new(title).map_err(|_| "invalid webview title".to_string())?;
            let ch = CString::new(html).map_err(|_| "invalid webview HTML".to_string())?;
            let raw = unsafe { tomoyo_macos_webview_open_html(ct.as_ptr(), width, height, ch.as_ptr(), on_msg, ctx) };
            if raw.is_null() {
                return Err("failed to create macOS WKWebView".into());
            }
            Ok(Self { raw })
        }
        #[cfg(not(target_os = "macos"))]
        {
            let _ = (title, width, height, html);
            Err("MacWebViewHost requires macOS WebKit runtime".into())
        }
    }

    pub fn eval_js(&self, js: &str) -> Result<(), String> {
        #[cfg(target_os = "macos")]
        {
            use std::ffi::CString;
            let cs = CString::new(js).map_err(|_| "invalid JS payload".to_string())?;
            if unsafe { tomoyo_macos_webview_eval_js(self.raw, cs.as_ptr()) } == 1 {
                Ok(())
            } else {
                Err("WKWebView evaluateJavaScript failed".into())
            }
        }
        #[cfg(not(target_os = "macos"))]
        {
            let _ = js;
            Err("MacWebViewHost requires macOS WebKit runtime".into())
        }
    }

    pub fn close(self) {}
}

#[cfg(target_os = "macos")]
impl Drop for MacWebViewHost {
    fn drop(&mut self) {
        if !self.raw.is_null() {
            unsafe { tomoyo_macos_webview_close(self.raw) };
            self.raw = std::ptr::null_mut();
        }
    }
}

/// High-level macOS launcher shell pairing `MacNativePanel` and ephemeral `MacWebViewHost`.
pub struct MacNativeShell {
    pub panel: MacNativePanel,
    pub webview: Option<MacWebViewHost>,
}

impl MacNativeShell {
    pub fn render_frame(&self, frame: &MacRenderFrame) -> Result<(), String> {
        #[cfg(target_os = "macos")]
        {
            use std::ffi::CString;
            let cq = CString::new(frame.query.as_str()).unwrap_or_default();
            let c_strs: Vec<(CString, CString, CString)> = frame
                .rows
                .iter()
                .map(|r| {
                    (
                        CString::new(r.title.as_str()).unwrap_or_default(),
                        CString::new(r.subtitle.as_str()).unwrap_or_default(),
                        CString::new(r.badge.as_str()).unwrap_or_default(),
                    )
                })
                .collect();
            let ffi_rows: Vec<TomoyoMacRowFfi> = c_strs
                .iter()
                .zip(frame.rows.iter())
                .map(|((t, s, b), r)| TomoyoMacRowFfi {
                    title: t.as_ptr(),
                    subtitle: s.as_ptr(),
                    badge: b.as_ptr(),
                    selected: i32::from(r.selected),
                })
                .collect();
            let ok = unsafe {
                tomoyo_macos_render_panel(
                    self.panel.raw_ptr(),
                    frame.width,
                    frame.height,
                    frame.backing_scale,
                    frame.palette.bg_rgb,
                    frame.palette.fg_rgb,
                    frame.palette.muted_rgb,
                    frame.palette.accent_rgb,
                    cq.as_ptr(),
                    ffi_rows.as_ptr(),
                    ffi_rows.len(),
                )
            };
            (ok == 1).then_some(()).ok_or_else(|| "tomoyo_macos_render_panel failed".into())
        }
        #[cfg(not(target_os = "macos"))]
        {
            let _ = (&self.panel, frame);
            Err("MacNativeShell rendering requires macOS CoreGraphics/CoreText runtime".into())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tomoyo_protocol::{IconSpec, ResultCategory};

    #[cfg(not(target_os = "macos"))]
    unsafe extern "C" fn noop_wv(_ctx: *mut c_void, _msg: *const std::ffi::c_char) {}

    fn sample_item(idx: usize) -> ResultItem {
        ResultItem {
            id: format!("id-{idx}"),
            provider_id: "test".into(),
            title: format!("Item {idx}"),
            subtitle: format!("/Applications/Item{idx}.app"),
            category: ResultCategory::App,
            score: 100,
            icon: IconSpec::default(),
            badge: (idx == 0).then(|| "PIN".into()),
            copy_text: None,
            actions: Vec::new(),
            preview: None,
        }
    }

    #[test]
    fn frame_caps_rows_computes_height_and_selects_row() {
        let items: Vec<ResultItem> = (0..15).map(sample_item).collect();
        let frame = MacRenderFrame::from_search_items(
            &items,
            "term",
            2,
            MacThemePalette::from_name("midnight"),
            760,
            2,
        );
        assert_eq!(frame.rows.len(), MAC_MAX_VISIBLE_ROWS);
        assert_eq!(frame.height, MAC_SEARCH_BAR_HEIGHT + 10 * MAC_ROW_HEIGHT + 12);
        assert!(!frame.rows[0].selected && frame.rows[2].selected);
        assert_eq!(frame.rows[0].badge, "PIN");
        assert_eq!(frame.rows[1].badge, "APP");
    }

    #[cfg(not(target_os = "macos"))]
    #[test]
    fn non_macos_webview_host_fails_gracefully() {
        assert!(MacWebViewHost::open_html("Settings", 800, 600, "<h1>Hi</h1>", noop_wv, std::ptr::null_mut()).is_err());
    }
}
