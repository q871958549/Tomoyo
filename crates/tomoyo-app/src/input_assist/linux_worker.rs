//! Opt-in Linux X11/XWayland input-assist worker:
//! - Mouse button-hold Super Panel trigger (`right_hold` / `middle_hold` / `middle_click`)
//! - Global snippet suffix expansion via `XQueryKeymap` + `XTestFakeKeyEvent`
//!
//! Exits cleanly if `DISPLAY` is unavailable (pure Wayland without XWayland).

use super::is_parent_alive;
use std::ffi::{c_char, c_int, c_uint, c_ulong, c_void};
use std::io::Write;
use std::os::unix::net::UnixStream;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};
use tomoyo_core::{
    expand_snippet_template, load_or_init_snippets_at, snippets_file_path, SnippetSuffixMatcher,
    TomoyoConfig,
};

const BUTTON2_MASK: c_uint = 1 << 9;
const BUTTON3_MASK: c_uint = 1 << 10;
const SHIFT_MASK: c_uint = 1 << 0;
const LOCK_MASK: c_uint = 1 << 1;
const CONTROL_MASK: c_uint = 1 << 2;
const MOD1_MASK: c_uint = 1 << 3;
const MOD4_MASK: c_uint = 1 << 6;
const XK_BACKSPACE: c_ulong = 0xFF08;
const XK_RETURN: c_ulong = 0xFF0D;
const XK_ESCAPE: c_ulong = 0xFF1B;
const XK_LEFT: c_ulong = 0xFF51;
const XK_UP: c_ulong = 0xFF52;
const XK_RIGHT: c_ulong = 0xFF53;
const XK_DOWN: c_ulong = 0xFF54;
const XK_CONTROL_L: c_ulong = 0xFFE3;
const XK_V: c_ulong = b'v' as c_ulong;

type XDisplay = c_void;
type XWindow = c_ulong;

unsafe extern "C" {
    fn XOpenDisplay(name: *const c_char) -> *mut XDisplay;
    fn XCloseDisplay(display: *mut XDisplay) -> c_int;
    fn XDefaultRootWindow(display: *mut XDisplay) -> XWindow;
    fn XQueryPointer(
        display: *mut XDisplay,
        w: XWindow,
        root_return: *mut XWindow,
        child_return: *mut XWindow,
        root_x_return: *mut c_int,
        root_y_return: *mut c_int,
        win_x_return: *mut c_int,
        win_y_return: *mut c_int,
        mask_return: *mut c_uint,
    ) -> c_int;
    fn XQueryKeymap(display: *mut XDisplay, keys_return: *mut c_char) -> c_int;
    fn XKeycodeToKeysym(display: *mut XDisplay, keycode: u8, index: c_int) -> c_ulong;
    fn XKeysymToKeycode(display: *mut XDisplay, keysym: c_ulong) -> u8;
    fn XTestFakeKeyEvent(display: *mut XDisplay, keycode: c_uint, is_press: c_int, delay: c_ulong) -> c_int;
    fn XFlush(display: *mut XDisplay) -> c_int;
}

fn ipc_socket_path() -> PathBuf {
    std::env::var_os("XDG_RUNTIME_DIR")
        .map(PathBuf::from)
        .filter(|p| p.is_dir())
        .unwrap_or_else(std::env::temp_dir)
        .join("tomoyo-ipc.sock")
}

fn send_ipc_line(line: &str) {
    if let Ok(mut stream) = UnixStream::connect(ipc_socket_path()) {
        let _ = stream.write_all(line.as_bytes());
        let _ = stream.write_all(b"\n");
    }
}

fn read_clip_quick() -> String {
    Command::new("xclip")
        .args(["-o", "-selection", "clipboard"])
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .output()
        .ok()
        .map(|o| String::from_utf8_lossy(&o.stdout).into_owned())
        .unwrap_or_default()
}

fn write_clip_quick(text: &str) -> bool {
    if let Ok(mut ch) = Command::new("xclip")
        .args(["-i", "-selection", "clipboard"])
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
    {
        if let Some(mut stdin) = ch.stdin.take() {
            let _ = stdin.write_all(text.as_bytes());
        }
        return ch.wait().is_ok_and(|s| s.success());
    }
    false
}

unsafe fn tap_key(dpy: *mut XDisplay, ks: c_ulong) {
    unsafe {
        let kc = XKeysymToKeycode(dpy, ks);
        if kc != 0 {
            let _ = XTestFakeKeyEvent(dpy, kc as c_uint, 1, 0);
            let _ = XTestFakeKeyEvent(dpy, kc as c_uint, 0, 0);
        }
    }
}

unsafe fn expand_via_xtest(dpy: *mut XDisplay, erase_chars: usize, expanded: &str) {
    let prev = read_clip_quick();
    if !write_clip_quick(expanded) {
        return;
    }
    unsafe {
        for _ in 0..erase_chars {
            tap_key(dpy, XK_BACKSPACE);
        }
        let ctrl = XKeysymToKeycode(dpy, XK_CONTROL_L);
        let v = XKeysymToKeycode(dpy, XK_V);
        if ctrl != 0 && v != 0 {
            let _ = XTestFakeKeyEvent(dpy, ctrl as c_uint, 1, 0);
            let _ = XTestFakeKeyEvent(dpy, v as c_uint, 1, 0);
            let _ = XTestFakeKeyEvent(dpy, v as c_uint, 0, 0);
            let _ = XTestFakeKeyEvent(dpy, ctrl as c_uint, 0, 0);
        }
        let _ = XFlush(dpy);
    }
    std::thread::sleep(Duration::from_millis(120));
    if prev != expanded {
        let _ = write_clip_quick(&prev);
    }
}

pub(super) fn run(parent_pid: u32, cfg: &TomoyoConfig) -> i32 {
    let dpy = unsafe { XOpenDisplay(std::ptr::null()) };
    if dpy.is_null() {
        return 0;
    }
    let root = unsafe { XDefaultRootWindow(dpy) };
    let watch_mouse = cfg.input_assist.linux_mouse_super_panel && cfg.super_panel.enabled;
    let watch_snip = cfg.input_assist.snippet_auto_expand;
    let hold_dur = Duration::from_millis(cfg.super_panel.hold_ms.clamp(180, 800) as u64);
    let mode = cfg.super_panel.trigger_mode.as_str();
    let target_btn_mask = if mode == "right_hold" { BUTTON3_MASK } else { BUTTON2_MASK };
    let instant_click = mode == "middle_click";

    let mut matcher = watch_snip.then(|| {
        let entries = load_or_init_snippets_at(&snippets_file_path());
        SnippetSuffixMatcher::new(&cfg.input_assist.trigger_prefix, entries)
    });

    let mut prev_keys = [0u8; 32];
    if watch_snip {
        unsafe { let _ = XQueryKeymap(dpy, prev_keys.as_mut_ptr().cast()); }
    }
    let mut last_parent_chk = Instant::now();
    let mut armed: Option<(Instant, c_int, c_int, bool)> = None;

    loop {
        if last_parent_chk.elapsed() >= Duration::from_secs(2) {
            last_parent_chk = Instant::now();
            if !is_parent_alive(parent_pid) {
                break;
            }
        }
        let (mut root_ret, mut child_ret) = (0 as XWindow, 0 as XWindow);
        let (mut rx, mut ry, mut wx, mut wy) = (0, 0, 0, 0);
        let mut mask = 0u32;
        unsafe {
            let _ = XQueryPointer(dpy, root, &mut root_ret, &mut child_ret, &mut rx, &mut ry, &mut wx, &mut wy, &mut mask);
        }

        if watch_mouse {
            if (mask & target_btn_mask) != 0 {
                match armed {
                    None => {
                        if instant_click {
                            send_ipc_line("super_panel");
                            armed = Some((Instant::now(), rx, ry, true));
                        } else {
                            armed = Some((Instant::now(), rx, ry, false));
                        }
                    }
                    Some((t0, ax, ay, fired)) if !fired => {
                        if (rx - ax).abs() > 8 || (ry - ay).abs() > 8 {
                            armed = Some((t0, ax, ay, true));
                        } else if t0.elapsed() >= hold_dur {
                            send_ipc_line("super_panel");
                            armed = Some((t0, ax, ay, true));
                        }
                    }
                    _ => {}
                }
            } else {
                armed = None;
            }
        }

        if let Some(m) = matcher.as_mut() {
            let mut cur_keys = [0u8; 32];
            unsafe { let _ = XQueryKeymap(dpy, cur_keys.as_mut_ptr().cast()); }
            let mod_blocked = (mask & (CONTROL_MASK | MOD1_MASK | MOD4_MASK)) != 0;
            let shifted = (mask & (SHIFT_MASK | LOCK_MASK)) != 0;
            for byte_idx in 0..32 {
                let newly_down = cur_keys[byte_idx] & !prev_keys[byte_idx];
                if newly_down == 0 {
                    continue;
                }
                for bit in 0..8 {
                    if (newly_down & (1 << bit)) == 0 {
                        continue;
                    }
                    if mod_blocked {
                        m.reset();
                        continue;
                    }
                    let kc = (byte_idx * 8 + bit) as u8;
                    let ks = unsafe { XKeycodeToKeysym(dpy, kc, i32::from(shifted)) };
                    if ks == XK_BACKSPACE {
                        m.pop_backspace();
                    } else if matches!(ks, XK_RETURN | XK_ESCAPE | XK_LEFT | XK_UP | XK_RIGHT | XK_DOWN) {
                        m.reset();
                    } else if (0x20..=0x7E).contains(&ks) {
                        let ch = (ks as u8) as char;
                        if let Some(hit) = m.push_char(ch) {
                            let clip = read_clip_quick();
                            let rendered = expand_snippet_template(&hit.template, &clip);
                            unsafe { expand_via_xtest(dpy, hit.erase_chars, &rendered); }
                        }
                    }
                }
            }
            prev_keys = cur_keys;
        }

        std::thread::sleep(Duration::from_millis(16));
    }
    unsafe { let _ = XCloseDisplay(dpy); }
    0
}
