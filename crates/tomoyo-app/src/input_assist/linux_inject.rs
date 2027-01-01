//! Wayland-aware clipboard, daemon avoidance query & native keystroke injection helpers.

use std::io::{BufRead, BufReader, Write};
use std::os::unix::net::UnixStream;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::time::Duration;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum WaylandInjectBackend {
    Wtype,
    Ydotool,
    XTestFallback,
}

pub(super) fn detect_inject_backend(
    wayland: bool,
    has_wtype: bool,
    has_ydotool_ready: bool,
) -> WaylandInjectBackend {
    if !wayland {
        return WaylandInjectBackend::XTestFallback;
    }
    if has_wtype {
        WaylandInjectBackend::Wtype
    } else if has_ydotool_ready {
        WaylandInjectBackend::Ydotool
    } else {
        WaylandInjectBackend::XTestFallback
    }
}

fn find_in_path(bin: &str) -> bool {
    std::env::var_os("PATH")
        .map(|p| std::env::split_paths(&p).any(|d| d.join(bin).is_file()))
        .unwrap_or(false)
}

fn ydotool_socket_ready() -> bool {
    if let Some(p) = std::env::var_os("YDOTOOL_SOCKET").map(PathBuf::from)
        && std::fs::metadata(&p).is_ok()
    {
        return true;
    }
    if let Some(rt) = std::env::var_os("XDG_RUNTIME_DIR").map(PathBuf::from)
        && std::fs::metadata(rt.join(".ydotool_socket")).is_ok()
    {
        return true;
    }
    std::fs::metadata("/tmp/.ydotool_socket").is_ok()
}

pub(super) fn is_wayland_session() -> bool {
    std::env::var_os("WAYLAND_DISPLAY").is_some_and(|v| !v.is_empty())
}

pub(super) fn probe_inject_backend() -> WaylandInjectBackend {
    detect_inject_backend(
        is_wayland_session(),
        find_in_path("wtype"),
        find_in_path("ydotool") && ydotool_socket_ready(),
    )
}

pub(super) fn ipc_socket_path() -> PathBuf {
    std::env::var_os("XDG_RUNTIME_DIR")
        .map(PathBuf::from)
        .filter(|p| p.is_dir())
        .unwrap_or_else(std::env::temp_dir)
        .join("tomoyo-ipc.sock")
}

pub(super) fn send_ipc_line(line: &str) {
    if let Ok(mut stream) = UnixStream::connect(ipc_socket_path()) {
        let _ = stream.write_all(line.as_bytes());
        let _ = stream.write_all(b"\n");
    }
}

pub(super) fn query_daemon_avoid(for_super_panel: bool) -> bool {
    let Ok(mut stream) = UnixStream::connect(ipc_socket_path()) else {
        return false;
    };
    let _ = stream.set_read_timeout(Some(Duration::from_millis(60)));
    let _ = stream.set_write_timeout(Some(Duration::from_millis(60)));
    let msg = if for_super_panel { b"query_avoid:sp\n".as_slice() } else { b"query_avoid\n".as_slice() };
    if stream.write_all(msg).is_err() {
        return false;
    }
    let mut line = String::new();
    let mut reader = BufReader::new(stream);
    reader.read_line(&mut line).is_ok() && line.trim() == "1"
}

fn run_clip_read(bin: &str, args: &[&str]) -> Option<String> {
    let out = Command::new(bin).args(args).stdout(Stdio::piped()).stderr(Stdio::null()).output().ok()?;
    out.status.success().then(|| String::from_utf8_lossy(&out.stdout).into_owned())
}

fn run_clip_write(bin: &str, args: &[&str], text: &str) -> bool {
    let Ok(mut ch) = Command::new(bin).args(args).stdin(Stdio::piped()).stdout(Stdio::null()).stderr(Stdio::null()).spawn() else {
        return false;
    };
    if let Some(mut stdin) = ch.stdin.take() {
        let _ = stdin.write_all(text.as_bytes());
    }
    ch.wait().is_ok_and(|s| s.success())
}

pub(super) fn read_clip_quick() -> String {
    if is_wayland_session()
        && let Some(s) = run_clip_read("wl-paste", &["--no-newline"])
    {
        return s;
    }
    run_clip_read("xclip", &["-o", "-selection", "clipboard"]).unwrap_or_default()
}

pub(super) fn write_clip_quick(text: &str) -> bool {
    if is_wayland_session() && run_clip_write("wl-copy", &[], text) {
        return true;
    }
    run_clip_write("xclip", &["-i", "-selection", "clipboard"], text)
}

pub(super) fn try_wayland_native_expand(backend: WaylandInjectBackend, erase_chars: usize) -> bool {
    match backend {
        WaylandInjectBackend::Wtype => {
            let mut args: Vec<String> = Vec::with_capacity(erase_chars * 2 + 5);
            for _ in 0..erase_chars {
                args.push("-k".into());
                args.push("BackSpace".into());
            }
            args.extend(["-M", "ctrl", "-k", "v", "-m", "ctrl"].into_iter().map(String::from));
            Command::new("wtype")
                .args(&args)
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .status()
                .is_ok_and(|s| s.success())
        }
        WaylandInjectBackend::Ydotool => {
            // Linux evdev keycodes: KEY_BACKSPACE=14, KEY_LEFTCTRL=29, KEY_V=47.
            let mut args: Vec<String> = vec!["key".into()];
            for _ in 0..erase_chars {
                args.push("14:1".into());
                args.push("14:0".into());
            }
            args.extend(["29:1", "47:1", "47:0", "29:0"].into_iter().map(String::from));
            Command::new("ydotool")
                .args(&args)
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .status()
                .is_ok_and(|s| s.success())
        }
        WaylandInjectBackend::XTestFallback => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn picks_expected_wayland_inject_backend() {
        assert_eq!(detect_inject_backend(false, true, true), WaylandInjectBackend::XTestFallback);
        assert_eq!(detect_inject_backend(true, true, true), WaylandInjectBackend::Wtype);
        assert_eq!(detect_inject_backend(true, false, true), WaylandInjectBackend::Ydotool);
        assert_eq!(detect_inject_backend(true, false, false), WaylandInjectBackend::XTestFallback);
    }
}
