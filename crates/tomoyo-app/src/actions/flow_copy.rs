//! Protect an intervening clipboard change while a background flow is running.
//! Only compare sequence numbers. Never retain a second copy of user data.
#[cfg(target_os = "linux")]
use std::sync::atomic::{AtomicU32, Ordering};

#[cfg(target_os = "linux")]
static REVISION: AtomicU32 = AtomicU32::new(1);

#[cfg(target_os = "linux")]
pub(crate) fn changed() {
    REVISION.fetch_add(1, Ordering::Relaxed);
}

#[cfg(target_os = "linux")]
pub(crate) fn revision() -> u32 { REVISION.load(Ordering::Relaxed) }

#[cfg(windows)]
pub(crate) fn revision() -> u32 {
    unsafe { windows::Win32::System::DataExchange::GetClipboardSequenceNumber() }
}

pub(super) fn unchanged(expected: Option<u32>) -> bool {
    expected.is_none_or(|n| n != 0 && n == revision())
}

/// None indicates a conflict. Only an explicit user action can copy the
/// completed result. Never auto-paste or run a success toast on this path.
pub(crate) fn commit(text: &str, expected: Option<u32>) -> Option<bool> {
    #[cfg(windows)]
    let result = super::clipboard_win::set_guarded(text, expected);
    #[cfg(target_os = "linux")]
    let result = unchanged(expected).then(|| super::set_clipboard_text(text));
    if result.is_none() { offer_copy(text); }
    result
}

#[cfg(target_os = "linux")]
fn offer_copy(text: &str) {
    unsafe extern "C" {
        fn tomoyo_linux_offer_result(text: *const std::ffi::c_char);
    }
    if let Ok(text) = std::ffi::CString::new(text) {
        unsafe { tomoyo_linux_offer_result(text.as_ptr()); }
    }
}

#[cfg(windows)]
fn offer_copy(text: &str) {
    use windows::Win32::UI::WindowsAndMessaging::{IDYES, MB_DEFBUTTON2, MB_YESNO, MessageBoxW};
    use windows::core::w;
    let result = text.to_owned();
    let _ = std::thread::Builder::new().name("tomoyo-flow-result".into()).spawn(move || {
        let yes = unsafe {
            MessageBoxW(None, w!("处理期间剪贴板有更新。要用工作流结果替换最新内容吗？不会自动粘贴。"),
                w!("Tomoyo · 工作流结果"), MB_YESNO | MB_DEFBUTTON2)
        };
        if yes == IDYES && !super::set_clipboard_text(&result) {
            unsafe {
                MessageBoxW(None, w!("剪贴板写入失败"), w!("Tomoyo"), Default::default());
            }
        }
    });
}

#[cfg(all(test, target_os = "linux"))]
mod tests {
    use super::*;

    #[test]
    fn intervening_owner_change_blocks_background_copy() {
        let before = revision();
        assert!(unchanged(Some(before)));
        changed();
        assert!(!unchanged(Some(before)));
        assert!(!unchanged(Some(0)));
        assert!(unchanged(None));
    }
}
