//! Workbench operations with explicit, request-scoped completion. No clipboard
//! text is returned to JavaScript just to detect an intervening user copy.
use crate::bridge::HostAction;
use serde_json::json;

pub(crate) fn reply(id: &str, status: &str, revision: Option<u32>) -> HostAction {
    let reply_json = (!id.is_empty()).then(|| json!({
        "event": "result_action_done", "req_id": id, "status": status, "revision": revision,
    }).to_string());
    HostAction { reply_json, ..Default::default() }
}

pub(crate) fn guard(id: &str) -> HostAction {
    let stamp = revision().filter(|s| *s != 0);
    reply(id, if stamp.is_some() { "ready" } else { "unavailable" }, stamp)
}

#[cfg(windows)]
fn revision() -> Option<u32> {
    Some(unsafe { windows::Win32::System::DataExchange::GetClipboardSequenceNumber() })
}

#[cfg(target_os = "linux")]
fn revision() -> Option<u32> {
    unsafe extern "C" { fn tomoyo_wv_clipboard_revision() -> u32; }
    Some(unsafe { tomoyo_wv_clipboard_revision() })
}

#[cfg(not(any(windows, target_os = "linux")))]
fn revision() -> Option<u32> { None }

fn can_copy(guard: Option<u32>, actual: impl FnOnce() -> Option<u32>) -> bool {
    guard.is_none_or(|expected| expected != 0 && actual() == Some(expected))
}

pub(crate) fn copy(text: &str, expected: Option<u32>) -> &'static str {
    if text.is_empty() || text.contains('\0') { return "failed"; }
    if !can_copy(expected, revision) { return "changed"; }
    write_text(text, expected)
}

#[cfg(windows)]
fn write_text(text: &str, expected: Option<u32>) -> &'static str {
    use windows::Win32::Foundation::{GlobalFree, HANDLE};
    use windows::Win32::System::DataExchange::{CloseClipboard, EmptyClipboard, OpenClipboard, SetClipboardData};
    use windows::Win32::System::Memory::{GlobalAlloc, GlobalLock, GlobalUnlock, GMEM_MOVEABLE};
    use windows::Win32::System::Ole::CF_UNICODETEXT;
    use windows::Win32::UI::Input::KeyboardAndMouse::GetActiveWindow;
    let wide: Vec<u16> = text.encode_utf16().chain([0]).collect();
    unsafe {
        // Prepare the payload before touching the current clipboard contents.
        let Ok(mem) = GlobalAlloc(GMEM_MOVEABLE, wide.len() * 2) else { return "failed"; };
        let ptr = GlobalLock(mem) as *mut u16;
        if ptr.is_null() { let _ = GlobalFree(Some(mem)); return "failed"; }
        std::ptr::copy_nonoverlapping(wide.as_ptr(), ptr, wide.len());
        let _ = GlobalUnlock(mem);
        let owner = GetActiveWindow();
        let status = if owner.is_invalid() || OpenClipboard(Some(owner)).is_err() {
            "failed"
        } else {
            let result = if !can_copy(expected, revision) {
                "changed"
            } else if EmptyClipboard().is_ok()
                && SetClipboardData(CF_UNICODETEXT.0 as u32, Some(HANDLE(mem.0))).is_ok() {
                "copied"
            } else { "failed" };
            let _ = CloseClipboard();
            result
        };
        if status != "copied" { let _ = GlobalFree(Some(mem)); }
        status
    }
}

#[cfg(target_os = "linux")]
fn write_text(text: &str, _expected: Option<u32>) -> &'static str {
    unsafe extern "C" { fn tomoyo_wv_set_clipboard(text: *const std::ffi::c_char) -> i32; }
    if let Ok(cs) = std::ffi::CString::new(text)
        && unsafe { tomoyo_wv_set_clipboard(cs.as_ptr()) } != 0 { "copied" } else { "failed" }
}

#[cfg(not(any(windows, target_os = "linux")))]
fn write_text(_text: &str, _expected: Option<u32>) -> &'static str { "failed" }

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn guarded_copy_rejects_unknown_or_changed_clipboards() {
        assert!(can_copy(None, || panic!("manual copy needs no guard")));
        assert!(can_copy(Some(42), || Some(42)));
        assert!(!can_copy(Some(42), || Some(43)));
        assert!(!can_copy(Some(42), || None));
        assert!(!can_copy(Some(0), || Some(0)));
        assert_eq!(copy("bad\0text", None), "failed");
        assert!(reply("", "copied", None).reply_json.is_none());
    }
}
