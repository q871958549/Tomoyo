//! Lossless foreground selection & file-list context probe for Tomoyo Super Panel.
//!
//! Snapshots active clipboard formats (`CF_UNICODETEXT`, `CF_HDROP`, `CF_DIB`), suppresses
//! Tomoyo's own clipboard history listener, injects clean `Ctrl+C` while the target app still
//! owns focus, classifies the captured text/files, and restores the original clipboard cleanly.

use crate::actions::{open_clipboard_owned, read_clipboard_files_or_text_once};
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;
use windows::Win32::Foundation::{GlobalFree, HANDLE, HGLOBAL, POINT};
use windows::Win32::System::DataExchange::{
    CloseClipboard, EmptyClipboard, EnumClipboardFormats, GetClipboardData,
    GetClipboardFormatNameW, GetClipboardSequenceNumber, SetClipboardData,
};
use windows::Win32::System::Memory::{GlobalAlloc, GlobalLock, GlobalSize, GlobalUnlock, GMEM_MOVEABLE};
use windows::Win32::System::Ole::{CF_DIB, CF_HDROP, CF_UNICODETEXT};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, MapVirtualKeyW, SendInput, INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT,
    KEYEVENTF_KEYUP, MAPVK_VK_TO_VSC, VIRTUAL_KEY, VK_LCONTROL, VK_LMENU, VK_LSHIFT, VK_LWIN,
    VK_RMENU, VK_RSHIFT, VK_RWIN,
};

pub use crate::context_card::{classify_text_kind, normalize_url, TextKind};

const MAX_SNAPSHOT_BYTES: usize = 24 * 1024 * 1024;
const MAX_SELECTED_CHARS: usize = 4000;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SuperContext {
    Text { raw: String, kind: TextKind },
    Files { paths: Vec<String>, all_images: bool },
    Empty,
}

impl SuperContext {
    pub fn selected_text(&self) -> Option<&str> {
        match self {
            Self::Text { raw, .. } => Some(raw.as_str()),
            _ => None,
        }
    }
}

fn is_safe_hglobal_clipboard_format(fmt: u32) -> bool {
    // Exclude GDI handle formats (`CF_BITMAP`, `CF_METAFILEPICT`, `CF_PALETTE`, `CF_ENHMETAFILE`),
    // owner/DSP display handles (`0x80..=0x8F`), and private GDI/object handle ranges (`0x0200..=0x03FF`).
    if matches!(fmt, 2..=6 | 9..=12 | 14)
        || (0x80..=0x8F).contains(&fmt)
        || (0x0200..=0x03FF).contains(&fmt)
    {
        return false;
    }
    if fmt < 0xC000 {
        return true;
    }
    let mut name_buf = [0u16; 128];
    let n = unsafe { GetClipboardFormatNameW(fmt, &mut name_buf) };
    if n <= 0 {
        return true;
    }
    let name = String::from_utf16_lossy(&name_buf[..n as usize]);
    !matches!(
        name.as_str(),
        "Ole Private Data" | "DataObject" | "Object Descriptor" | "Link Source Descriptor" | "Embed Source"
    )
}

fn format_priority(fmt: u32) -> u8 {
    if fmt == CF_UNICODETEXT.0 as u32 || fmt == CF_HDROP.0 as u32 {
        return 0;
    }
    if fmt == 17 /* CF_DIBV5 */ || fmt == CF_DIB.0 as u32 {
        return 1;
    }
    if fmt >= 0xC000 {
        let mut name_buf = [0u16; 64];
        let n = unsafe { GetClipboardFormatNameW(fmt, &mut name_buf) };
        if n > 0 {
            let name = String::from_utf16_lossy(&name_buf[..n as usize]);
            if matches!(name.as_str(), "HTML Format" | "Rich Text Format" | "PNG") {
                return 2;
            }
        }
    }
    3
}

struct ClipboardBackup {
    captured_ok: bool,
    entries: Vec<(u32, Vec<u8>)>,
}

impl ClipboardBackup {
    fn capture() -> Self {
        let mut entries = Vec::new();
        let captured_ok = unsafe {
            if !open_clipboard_owned(4) {
                return Self { captured_ok: false, entries };
            }
            let mut formats = Vec::new();
            let mut fmt = EnumClipboardFormats(0);
            while fmt != 0 && formats.len() < 32 {
                if is_safe_hglobal_clipboard_format(fmt) {
                    formats.push(fmt);
                }
                fmt = EnumClipboardFormats(fmt);
            }
            formats.sort_by_key(|&f| format_priority(f));
            let mut total_bytes = 0usize;
            for f in formats {
                if entries.len() >= 16 {
                    break;
                }
                if let Ok(handle) = GetClipboardData(f) {
                    let hmem = HGLOBAL(handle.0);
                    let len = GlobalSize(hmem);
                    if len > 0 && total_bytes.saturating_add(len) <= MAX_SNAPSHOT_BYTES {
                        let ptr = GlobalLock(hmem) as *const u8;
                        if !ptr.is_null() {
                            let bytes = std::slice::from_raw_parts(ptr, len).to_vec();
                            let _ = GlobalUnlock(hmem);
                            total_bytes += bytes.len();
                            entries.push((f, bytes));
                        }
                    }
                }
            }
            let _ = CloseClipboard();
            true
        };
        Self { captured_ok, entries }
    }

    fn restore(self) {
        if !self.captured_ok {
            return;
        }
        unsafe {
            if !open_clipboard_owned(4) {
                return;
            }
            let _ = EmptyClipboard();
            for (fmt, bytes) in self.entries {
                if let Ok(hmem) = GlobalAlloc(GMEM_MOVEABLE, bytes.len()) {
                    let ptr = GlobalLock(hmem) as *mut u8;
                    if !ptr.is_null() {
                        std::ptr::copy_nonoverlapping(bytes.as_ptr(), ptr, bytes.len());
                        let _ = GlobalUnlock(hmem);
                        if SetClipboardData(fmt, Some(HANDLE(hmem.0))).is_err() {
                            let _ = GlobalFree(Some(hmem));
                        }
                    } else {
                        let _ = GlobalFree(Some(hmem));
                    }
                }
            }
            let _ = CloseClipboard();
        }
    }
}

/// Waits until `GetClipboardSequenceNumber()` stops changing across a 30 ms quiet gap
/// so multi-step writers (OneCommander, Explorer, Excel, Word) finish `OleSetClipboard` /
/// `Preferred DropEffect` before Tomoyo touches `OpenClipboard`.
fn wait_clipboard_transaction_settle(mut last_seq: u32) {
    for _ in 0..3 {
        std::thread::sleep(Duration::from_millis(30));
        let cur = unsafe { GetClipboardSequenceNumber() };
        if cur == last_seq {
            break;
        }
        last_seq = cur;
    }
}

/// Captures the foreground window's active text or file selection without disturbing the
/// user's clipboard contents or triggering Tomoyo's clipboard history plugin.
///
/// Strategy (fastest & least intrusive first):
/// 1. **Zero-clipboard Win32 UI Automation** (`IUIAutomationTextPattern2`/`TextPattern`) —
///    reads highlighted text directly in `< 3 ms` with zero `Ctrl+C` and zero clipboard touch.
/// 2. **Terminal SIGINT guard** — if UIA found no selection in an interactive terminal,
///    returns `Empty` instead of injecting `Ctrl+C` (which would interrupt running jobs).
/// 3. **Lossless clipboard fallback** — snapshots clipboard, sends clean `Ctrl+C`, waits for
///    multi-step writers (`OleSetClipboard`) to settle, reads files/text, and restores cleanly.
pub fn probe_foreground_selection(
    anchor: Option<POINT>,
    suppress_flag: &Arc<AtomicBool>,
) -> SuperContext {
    if let Some((raw, method)) = super::uia_probe::try_read_uia_selection_at(anchor, MAX_SELECTED_CHARS) {
        let kind = classify_text_kind(&raw);
        tracing::info!(
            method,
            chars = raw.chars().count(),
            kind = kind.as_str(),
            "Super Panel probed selection"
        );
        suppress_flag.store(false, Ordering::Release);
        return SuperContext::Text { raw, kind };
    }

    if super::uia_probe::is_terminal_target_window(anchor) {
        tracing::info!(
            method = "terminal_skip",
            "Super Panel probed selection"
        );
        suppress_flag.store(false, Ordering::Release);
        return SuperContext::Empty;
    }

    suppress_flag.store(true, Ordering::Release);
    let backup = ClipboardBackup::capture();
    let seq_before = unsafe { GetClipboardSequenceNumber() };

    send_ctrl_c_cleanly();

    let mut changed = false;
    let mut ctx = SuperContext::Empty;
    for _ in 0..16 {
        std::thread::sleep(Duration::from_millis(15));
        let cur_seq = unsafe { GetClipboardSequenceNumber() };
        if cur_seq != seq_before {
            changed = true;
            wait_clipboard_transaction_settle(cur_seq);
            let (files_opt, txt_opt) = read_clipboard_files_or_text_once();
            if let Some(files) = files_opt {
                let all_images = !files.is_empty() && files.iter().all(|p| is_image_path(p));
                ctx = SuperContext::Files { paths: files, all_images };
            } else if let Some(txt) = txt_opt {
                let trimmed: String = txt.trim().chars().take(MAX_SELECTED_CHARS).collect();
                if !trimmed.is_empty() {
                    let kind = classify_text_kind(&trimmed);
                    ctx = SuperContext::Text { raw: trimmed, kind };
                }
            }
            break;
        }
    }

    if changed {
        std::thread::sleep(Duration::from_millis(25));
        backup.restore();
    }
    tracing::info!(
        method = "ctrl_c",
        changed,
        captured = match &ctx {
            SuperContext::Text { kind, .. } => kind.as_str(),
            SuperContext::Files { .. } => "files",
            SuperContext::Empty => "empty",
        },
        "Super Panel probed selection"
    );
    // Keep suppress armed strictly longer than clipboard listener's 120 ms debounce window.
    std::thread::sleep(Duration::from_millis(160));
    suppress_flag.store(false, Ordering::Release);
    ctx
}

pub(crate) fn send_ctrl_c_cleanly() {
    let make = |vk: VIRTUAL_KEY, up: bool| INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT {
                wVk: vk,
                wScan: unsafe { MapVirtualKeyW(vk.0 as u32, MAPVK_VK_TO_VSC) as u16 },
                dwFlags: if up { KEYEVENTF_KEYUP } else { Default::default() },
                ..Default::default()
            },
        },
    };
    let send_one = |vk: VIRTUAL_KEY, up: bool| unsafe {
        let inp = [make(vk, up)];
        let _ = SendInput(&inp, std::mem::size_of::<INPUT>() as i32);
    };

    // Release ONLY modifier keys that are physically held (avoids phantom Alt menu activation).
    let mods = [VK_LMENU, VK_RMENU, VK_LSHIFT, VK_RSHIFT, VK_LWIN, VK_RWIN];
    let mut released_any = false;
    for vk in mods {
        let is_down = unsafe { (GetAsyncKeyState(vk.0 as i32) as u16 & 0x8000) != 0 };
        if is_down {
            send_one(vk, true);
            released_any = true;
        }
    }
    if released_any {
        std::thread::sleep(Duration::from_millis(10));
    }

    let c_vk = VIRTUAL_KEY(b'C' as u16);
    send_one(VK_LCONTROL, false);
    std::thread::sleep(Duration::from_millis(12));
    send_one(c_vk, false);
    std::thread::sleep(Duration::from_millis(10));
    send_one(c_vk, true);
    std::thread::sleep(Duration::from_millis(8));
    send_one(VK_LCONTROL, true);
}

pub fn is_image_path(path: &str) -> bool {
    let ext = Path::new(path)
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    matches!(ext.as_str(), "png" | "jpg" | "jpeg" | "webp" | "bmp" | "gif" | "ico")
}
