//! Native clipboard image (`CF_DIB`/GTK Pixbuf), file drop list (`CF_HDROP`/`text/uri-list`),
//! and previous-window paste handoff helpers for WebView workbenches.

#[cfg(windows)]
use std::sync::atomic::{AtomicIsize, Ordering};

#[cfg(windows)]
static PREV_FOREGROUND_HWND: AtomicIsize = AtomicIsize::new(0);

#[cfg(windows)]
pub fn record_prev_foreground_hwnd() {
    use windows::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, GetWindowThreadProcessId};
    let fg = unsafe { GetForegroundWindow() };
    if fg.is_invalid() {
        return;
    }
    let mut pid = 0u32;
    unsafe { GetWindowThreadProcessId(fg, Some(&mut pid)); }
    if pid != std::process::id() {
        PREV_FOREGROUND_HWND.store(fg.0 as isize, Ordering::Release);
    }
}

#[cfg(windows)]
fn open_clipboard_retry(attempts: usize) -> bool {
    use windows::Win32::System::DataExchange::OpenClipboard;
    for i in 0..attempts {
        if unsafe { OpenClipboard(None) }.is_ok() {
            return true;
        }
        if i + 1 < attempts {
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
    }
    false
}

#[cfg(windows)]
pub fn set_clipboard_image_from_png(path_str: &str) -> bool {
    use windows::Win32::Foundation::HANDLE;
    use windows::Win32::Graphics::Gdi::{BITMAPINFOHEADER, BI_RGB};
    use windows::Win32::System::DataExchange::{CloseClipboard, EmptyClipboard, SetClipboardData};
    use windows::Win32::System::Memory::{GlobalAlloc, GlobalLock, GlobalUnlock, GMEM_MOVEABLE};
    use windows::Win32::System::Ole::CF_DIB;

    let Ok(file) = std::fs::File::open(path_str) else {
        crate::bridge_os::set_clipboard_text(path_str);
        return false;
    };
    let mut dec = png::Decoder::new(std::io::BufReader::new(file));
    dec.set_transformations(png::Transformations::EXPAND | png::Transformations::STRIP_16);
    let Ok(mut reader) = dec.read_info() else {
        crate::bridge_os::set_clipboard_text(path_str);
        return false;
    };
    let (w, h) = (reader.info().width, reader.info().height);
    if w == 0 || h == 0 || (w as u64) * (h as u64) > 36_000_000 {
        crate::bridge_os::set_clipboard_text(path_str);
        return false;
    }
    let Some(buf_size) = reader.output_buffer_size() else {
        crate::bridge_os::set_clipboard_text(path_str);
        return false;
    };
    let mut raw = vec![0u8; buf_size];
    let Ok(info) = reader.next_frame(&mut raw) else {
        crate::bridge_os::set_clipboard_text(path_str);
        return false;
    };
    let ch = match info.color_type {
        png::ColorType::Rgba => 4,
        png::ColorType::Rgb => 3,
        png::ColorType::GrayscaleAlpha => 2,
        png::ColorType::Grayscale => 1,
        _ => {
            crate::bridge_os::set_clipboard_text(path_str);
            return false;
        }
    };
    let row_bytes = (w as usize) * 4;
    let mut bgra = vec![0u8; row_bytes * (h as usize)];
    for y in 0..h as usize {
        let src_row = &raw[y * (w as usize) * ch..];
        let dst_row = &mut bgra[(h as usize - 1 - y) * row_bytes..][..row_bytes];
        for x in 0..w as usize {
            let (r, g, b, a) = match ch {
                4 => (src_row[x * 4], src_row[x * 4 + 1], src_row[x * 4 + 2], src_row[x * 4 + 3]),
                3 => (src_row[x * 3], src_row[x * 3 + 1], src_row[x * 3 + 2], 255),
                2 => (src_row[x * 2], src_row[x * 2], src_row[x * 2], src_row[x * 2 + 1]),
                _ => (src_row[x], src_row[x], src_row[x], 255),
            };
            let o = x * 4;
            dst_row[o] = b;
            dst_row[o + 1] = g;
            dst_row[o + 2] = r;
            dst_row[o + 3] = a;
        }
    }

    let hdr = BITMAPINFOHEADER {
        biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
        biWidth: w as i32,
        biHeight: h as i32,
        biPlanes: 1,
        biBitCount: 32,
        biCompression: BI_RGB.0,
        biSizeImage: bgra.len() as u32,
        ..Default::default()
    };
    let hdr_size = std::mem::size_of::<BITMAPINFOHEADER>();
    unsafe {
        if !open_clipboard_retry(4) {
            return false;
        }
        let mut ok = false;
        let _ = EmptyClipboard();
        if let Ok(hmem) = GlobalAlloc(GMEM_MOVEABLE, hdr_size + bgra.len()) {
            let ptr = GlobalLock(hmem) as *mut u8;
            if !ptr.is_null() {
                std::ptr::copy_nonoverlapping(&hdr as *const _ as *const u8, ptr, hdr_size);
                std::ptr::copy_nonoverlapping(bgra.as_ptr(), ptr.add(hdr_size), bgra.len());
                let _ = GlobalUnlock(hmem);
                ok = SetClipboardData(CF_DIB.0 as u32, Some(HANDLE(hmem.0))).is_ok();
            }
        }
        let _ = CloseClipboard();
        ok
    }
}

#[cfg(windows)]
pub fn set_clipboard_files(paths: &[String]) -> bool {
    use windows::Win32::Foundation::HANDLE;
    use windows::Win32::System::DataExchange::{CloseClipboard, EmptyClipboard, SetClipboardData};
    use windows::Win32::System::Memory::{GlobalAlloc, GlobalLock, GlobalUnlock, GMEM_MOVEABLE};
    use windows::Win32::System::Ole::CF_HDROP;

    if paths.is_empty() {
        return false;
    }
    let mut wide: Vec<u16> = Vec::new();
    for p in paths {
        let trimmed = p.trim();
        if trimmed.is_empty() {
            continue;
        }
        wide.extend(trimmed.encode_utf16());
        wide.push(0);
    }
    if wide.is_empty() {
        return false;
    }
    wide.push(0);

    let mut dropfiles = [0u8; 20];
    dropfiles[0..4].copy_from_slice(&20u32.to_le_bytes());
    dropfiles[16..20].copy_from_slice(&1u32.to_le_bytes()); // fWide = TRUE
    let total_bytes = dropfiles.len() + wide.len() * 2;
    unsafe {
        if !open_clipboard_retry(4) {
            return false;
        }
        let mut ok = false;
        let _ = EmptyClipboard();
        if let Ok(hmem) = GlobalAlloc(GMEM_MOVEABLE, total_bytes) {
            let ptr = GlobalLock(hmem) as *mut u8;
            if !ptr.is_null() {
                std::ptr::copy_nonoverlapping(dropfiles.as_ptr(), ptr, dropfiles.len());
                std::ptr::copy_nonoverlapping(wide.as_ptr().cast::<u8>(), ptr.add(dropfiles.len()), wide.len() * 2);
                let _ = GlobalUnlock(hmem);
                ok = SetClipboardData(CF_HDROP.0 as u32, Some(HANDLE(hmem.0))).is_ok();
            }
        }
        let _ = CloseClipboard();
        ok
    }
}

#[cfg(windows)]
pub fn paste_into_previous_window_sync() {
    use std::ffi::c_void;
    use std::time::Duration;
    use windows::Win32::Foundation::HWND;
    use windows::Win32::UI::Input::KeyboardAndMouse::{
        SendInput, INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT, KEYEVENTF_KEYUP, VIRTUAL_KEY,
        VK_CONTROL,
    };
    use windows::Win32::UI::WindowsAndMessaging::{IsWindow, SetForegroundWindow};

    let prev = PREV_FOREGROUND_HWND.load(Ordering::Acquire);
    if prev == 0 {
        return;
    }
    let prev_hwnd = HWND(prev as *mut c_void);
    std::thread::sleep(Duration::from_millis(55));
    unsafe {
        if IsWindow(Some(prev_hwnd)).as_bool() {
            let _ = SetForegroundWindow(prev_hwnd);
        }
    }
    std::thread::sleep(Duration::from_millis(35));
    let make_key = |vk: VIRTUAL_KEY, up: bool| INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT {
                wVk: vk,
                dwFlags: if up { KEYEVENTF_KEYUP } else { Default::default() },
                ..Default::default()
            },
        },
    };
    let inputs = [
        make_key(VK_CONTROL, false),
        make_key(VIRTUAL_KEY(b'V' as u16), false),
        make_key(VIRTUAL_KEY(b'V' as u16), true),
        make_key(VK_CONTROL, true),
    ];
    unsafe {
        let _ = SendInput(&inputs, std::mem::size_of::<INPUT>() as i32);
    }
    std::thread::sleep(Duration::from_millis(25));
}

#[cfg(target_os = "linux")]
pub fn set_clipboard_image_from_png(path_str: &str) -> bool {
    unsafe extern "C" {
        fn tomoyo_wv_set_clipboard_image(path: *const std::ffi::c_char);
    }
    if std::path::Path::new(path_str).is_file()
        && let Ok(cs) = std::ffi::CString::new(path_str)
    {
        unsafe { tomoyo_wv_set_clipboard_image(cs.as_ptr()); }
        return true;
    }
    crate::bridge_os::set_clipboard_text(path_str);
    false
}

#[cfg(target_os = "linux")]
pub fn set_clipboard_files(paths: &[String]) -> bool {
    use std::io::Write;
    use std::process::{Command, Stdio};
    let uris: Vec<String> = paths
        .iter()
        .map(|s| s.trim())
        .filter(|s| !s.is_empty())
        .map(|p| {
            let mut out = String::from("file://");
            for b in p.as_bytes() {
                if matches!(*b, b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'/' | b'~') {
                    out.push(*b as char);
                } else {
                    out.push_str(&format!("%{:02X}", b));
                }
            }
            out
        })
        .collect();
    if uris.is_empty() {
        return false;
    }
    let payload = format!("{}\r\n", uris.join("\r\n"));
    let mut copied = false;
    for (bin, args) in [
        ("wl-copy", &["-t", "text/uri-list"][..]),
        ("xclip", &["-selection", "clipboard", "-t", "text/uri-list"][..]),
    ] {
        if let Ok(mut child) = Command::new(bin).args(args).stdin(Stdio::piped()).spawn() {
            if let Some(mut stdin) = child.stdin.take() {
                let _ = stdin.write_all(payload.as_bytes());
            }
            if child.wait().is_ok_and(|s| s.success()) {
                copied = true;
                break;
            }
        }
    }
    if !copied {
        crate::bridge_os::set_clipboard_text(&paths.join("\n"));
    }
    copied
}

#[cfg(target_os = "linux")]
pub fn paste_into_previous_window_sync() {
    std::thread::sleep(std::time::Duration::from_millis(85));
    let _ = std::process::Command::new("wtype")
        .args(["-M", "ctrl", "v", "-m", "ctrl"])
        .status()
        .or_else(|_| std::process::Command::new("xdotool").args(["key", "--clearmodifiers", "ctrl+v"]).status());
}

#[cfg(all(not(windows), not(target_os = "linux")))]
pub fn set_clipboard_image_from_png(path_str: &str) -> bool {
    crate::bridge_os::set_clipboard_text(path_str);
    false
}

#[cfg(all(not(windows), not(target_os = "linux")))]
pub fn set_clipboard_files(paths: &[String]) -> bool {
    crate::bridge_os::set_clipboard_text(&paths.join("\n"));
    false
}

#[cfg(all(not(windows), not(target_os = "linux")))]
pub fn paste_into_previous_window_sync() {}
