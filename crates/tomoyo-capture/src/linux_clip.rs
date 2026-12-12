//! Wayland-persistent Linux clipboard handoff via running `tomoyo` IPC socket or GTK/`wl-copy`.

use std::io::Write;
use std::os::unix::net::UnixStream;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

unsafe extern "C" {
    fn tomoyo_cap_clip_set_bgra(bgra: *const u8, w: i32, h: i32) -> i32;
    fn tomoyo_cap_clip_set_text(txt: *const std::ffi::c_char);
    fn tomoyo_cap_clip_get_image_bgra(ow: *mut u32, oh: *mut u32, olen: *mut usize) -> *mut u8;
    fn tomoyo_cap_free(p: *mut std::ffi::c_void);
}

fn runtime_dir() -> PathBuf {
    std::env::var_os("XDG_RUNTIME_DIR")
        .map(PathBuf::from)
        .filter(|p| p.is_dir())
        .unwrap_or_else(std::env::temp_dir)
}

fn encode_bgra_png_fast(width: u32, height: u32, bgra: &[u8]) -> Result<Vec<u8>, String> {
    if width == 0 || height == 0 || u64::from(width) * u64::from(height) != (bgra.len() / 4) as u64 || !bgra.len().is_multiple_of(4) {
        return Err("截图尺寸不匹配".into());
    }
    let mut out = Vec::new();
    let mut enc = png::Encoder::new(&mut out, width, height);
    enc.set_color(png::ColorType::Rgba);
    enc.set_depth(png::BitDepth::Eight);
    enc.set_compression(png::Compression::Fast);
    let mut w = enc.write_header().map_err(|e| format!("png header: {e}"))?;
    let mut rgba = Vec::with_capacity((width as usize) * (height as usize) * 4);
    for px in bgra.as_chunks::<4>().0 {
        rgba.extend_from_slice(&[px[2], px[1], px[0], 255]);
    }
    w.write_image_data(&rgba).map_err(|e| format!("png data: {e}"))?;
    drop(w);
    Ok(out)
}

pub fn save_and_copy_dialog(save_dir: &str, width: u32, height: u32, bgra: &[u8]) {
    if let Some(dest) = crate::save_dialog::prompt_save_image_path(save_dir) {
        if let Err(e) = crate::export::save_bgra_by_path(&dest, width, height, bgra) {
            let _ = Command::new("notify-send").args(["Tomoyo 保存失败", &e]).spawn();
        }
        copy_or_notify(width, height, bgra);
    }
}

pub fn copy_or_notify(w: u32, h: u32, bgra: &[u8]) {
    if let Err(e) = copy_bgra_to_clipboard(w, h, bgra) {
        let _ = Command::new("notify-send").args(["Tomoyo 复制失败", &e]).spawn();
    }
}

fn handoff_image(dir: &std::path::Path, png: &[u8], timeout: Duration) -> bool {
    let sock = dir.join("tomoyo-ipc.sock");
    let Ok(mut stream) = UnixStream::connect(sock) else { return false; };
    let tmp = dir.join(format!("tomoyo-cap-{}.png", std::process::id()));
    let msg = format!("clip_img:{}\n", tmp.display());
    let sent = std::fs::write(&tmp, png).is_ok() && stream.write_all(msg.as_bytes()).is_ok();
    drop(stream);
    if sent {
        let deadline = Instant::now() + timeout;
        while Instant::now() < deadline {
            // Only a successful clipboard write is acknowledged by removal.
            if matches!(tmp.try_exists(), Ok(false)) { return true; }
            std::thread::sleep(Duration::from_millis(8));
        }
    }
    let _ = std::fs::remove_file(tmp);
    false
}

pub fn copy_bgra_to_clipboard(width: u32, height: u32, bgra: &[u8]) -> Result<(), String> {
    let png_bytes = encode_bgra_png_fast(width, height, bgra)?;
    if handoff_image(&runtime_dir(), &png_bytes, Duration::from_millis(2500)) { return Ok(()); }
    if let Ok(mut child) = Command::new("wl-copy")
        .args(["--type", "image/png"])
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
    {
        let sent = child.stdin.take().is_some_and(|mut stdin| stdin.write_all(&png_bytes).is_ok());
        if child.wait().is_ok_and(|s| s.success()) && sent {
            return Ok(());
        }
    }

    let ok = unsafe { tomoyo_cap_clip_set_bgra(bgra.as_ptr(), width as i32, height as i32) };
    if ok != 0 {
        Ok(())
    } else {
        Err("写入 Linux 剪贴板图片失败".into())
    }
}

pub fn copy_text_to_clipboard(text: &str) {
    let sock = runtime_dir().join("tomoyo-ipc.sock");
    if sock.exists()
        && let Ok(mut stream) = UnixStream::connect(&sock)
        && let Ok(js) = serde_json::to_string(text)
        && stream.write_all(format!("clip_txt:{js}\n").as_bytes()).is_ok()
    {
        return;
    }
    if let Ok(mut child) = Command::new("wl-copy")
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        && let Some(mut stdin) = child.stdin.take()
    {
        let _ = stdin.write_all(text.as_bytes());
        drop(stdin);
        if child.wait().is_ok_and(|s| s.success()) {
            return;
        }
    }
    if let Ok(cs) = std::ffi::CString::new(text) {
        unsafe { tomoyo_cap_clip_set_text(cs.as_ptr()); }
    }
}

pub fn read_clipboard_image_bgra() -> Option<(u32, u32, Vec<u8>)> {
    let (mut w, mut h, mut len) = (0u32, 0u32, 0usize);
    let ptr = unsafe { tomoyo_cap_clip_get_image_bgra(&mut w, &mut h, &mut len) };
    if ptr.is_null() || w == 0 || h == 0 || len == 0 {
        return None;
    }
    let bgra = unsafe { std::slice::from_raw_parts(ptr, len) }.to_vec();
    unsafe { tomoyo_cap_free(ptr.cast()); }
    Some((w, h, bgra))
}

pub fn copy_file_uri_to_clipboard(path: &std::path::Path) -> bool {
    let path_str = path.to_string_lossy();
    let sock = runtime_dir().join("tomoyo-ipc.sock");
    if sock.exists()
        && let Ok(mut stream) = UnixStream::connect(&sock)
        && stream.write_all(format!("clip_file:{path_str}\n").as_bytes()).is_ok()
    {
        return true;
    }
    let uri = format!("file://{path_str}\r\n");
    if let Ok(mut child) = Command::new("wl-copy")
        .args(["--type", "text/uri-list"])
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        && let Some(mut stdin) = child.stdin.take()
    {
        let _ = stdin.write_all(uri.as_bytes());
        drop(stdin);
        if child.wait().is_ok_and(|s| s.success()) {
            return true;
        }
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Read;
    use std::os::unix::net::UnixListener;

    #[test]
    fn only_an_acknowledged_image_counts_as_copied() {
        let dir = std::env::temp_dir().join(format!("tomoyo-clip-test-{}", std::process::id()));
        std::fs::create_dir(&dir).unwrap();
        let sock = UnixListener::bind(dir.join("tomoyo-ipc.sock")).unwrap();
        for accept in [true, false] {
            let png = encode_bgra_png_fast(1, 1, &[10, 20, 30, 255]).unwrap();
            let expected = png.clone();
            let listener = sock.try_clone().unwrap();
            let receiver = std::thread::spawn(move || {
                let (mut stream, _) = listener.accept().unwrap();
                let mut request = String::new();
                stream.read_to_string(&mut request).unwrap();
                let path = request.trim_end().strip_prefix("clip_img:").unwrap();
                assert_eq!(std::fs::read(path).unwrap(), expected);
                if accept { std::fs::remove_file(path).unwrap(); }
            });
            let timeout = if accept { 2000 } else { 250 };
            assert_eq!(handoff_image(&dir, &png, Duration::from_millis(timeout)), accept);
            receiver.join().unwrap();
            assert!(!dir.join(format!("tomoyo-cap-{}.png", std::process::id())).exists());
        }
        drop(sock);
        std::fs::remove_file(dir.join("tomoyo-ipc.sock")).unwrap();
        std::fs::remove_dir(dir).unwrap();
    }

    #[test]
    fn invalid_image_never_reaches_native_clipboard() {
        assert!(copy_bgra_to_clipboard(2, 1, &[255; 4]).is_err());
    }
}
