//! Lock-free one-shot inline translation worker for Tomoyo Windows Super Panel.
//!
//! Delegates translation parsing and plugin execution to `crate::inline_trans_shared`.

use super::InlineTransState;
pub use crate::inline_trans_shared::parse_translate_json;
use crate::inline_trans_shared::run_plugin_quick_translate;
use std::ffi::c_void;
use std::sync::{Arc, Mutex};
use tomoyo_core::Lang;
use tomoyo_plugin_host::StdioOneShotSpec;
use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::UI::WindowsAndMessaging::PostMessageW;

pub struct TransOutcome {
    pub seq: u64,
    pub state: InlineTransState,
}

pub fn spawn_inline_translate(
    text: String,
    spec: StdioOneShotSpec,
    slot: Arc<Mutex<Option<TransOutcome>>>,
    hwnd: HWND,
    ready_msg: u32,
    seq: u64,
    lang: Lang,
) {
    let hwnd_raw = hwnd.0 as usize;
    let _ = std::thread::Builder::new()
        .name("tomoyo-sp-trans".into())
        .spawn(move || {
            let outcome = run_plugin_quick_translate(&spec, &text, lang);
            if let Ok(mut g) = slot.lock() {
                *g = Some(TransOutcome { seq, state: outcome });
            }
            unsafe {
                let _ = PostMessageW(
                    Some(HWND(hwnd_raw as *mut c_void)),
                    ready_msg,
                    WPARAM(0),
                    LPARAM(0),
                );
            }
        });
}
