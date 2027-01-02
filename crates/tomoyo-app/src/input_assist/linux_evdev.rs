//! Pure-Wayland X11-free input-assist backend reading `/dev/input/event*` (`evdev`).
//!
//! Activated only when `DISPLAY` is absent (no XWayland) and `WAYLAND_DISPLAY` is set.
//! Requires read access to `/dev/input/event*` (e.g. `input` group) and a native Wayland
//! injection tool (`wtype` or running `ydotool` daemon) for snippet expansion.

use super::is_parent_alive;
use super::linux_inject::{
    query_daemon_avoid, read_clip_quick, send_ipc_line, try_wayland_native_expand,
    write_clip_quick, WaylandInjectBackend,
};
use std::ffi::{c_char, c_int, c_void, CString};
use std::fs;
use std::time::{Duration, Instant};
use tomoyo_core::{
    expand_snippet_template, load_or_init_snippets_at, snippets_file_path, SnippetSuffixMatcher,
    TomoyoConfig,
};

const O_RDONLY: c_int = 0;
const O_NONBLOCK: c_int = 0x800;
const O_CLOEXEC: c_int = 0x80000;
const EV_KEY: u16 = 1;
const EV_REL: u16 = 2;
const REL_X: u16 = 0;
const REL_Y: u16 = 1;
const BTN_RIGHT: u16 = 0x111;
const BTN_MIDDLE: u16 = 0x112;
const KEY_ESC: u16 = 1;
const KEY_BACKSPACE: u16 = 14;
const KEY_ENTER: u16 = 28;
const KEY_LEFTCTRL: u16 = 29;
const KEY_RIGHTCTRL: u16 = 97;
const KEY_LEFTSHIFT: u16 = 42;
const KEY_RIGHTSHIFT: u16 = 54;
const KEY_LEFTALT: u16 = 56;
const KEY_RIGHTALT: u16 = 100;
const KEY_CAPSLOCK: u16 = 58;
const KEY_LEFTMETA: u16 = 125;
const KEY_RIGHTMETA: u16 = 126;
const MAX_DEVICES: usize = 24;

#[repr(C)]
#[derive(Clone, Copy)]
struct InputEvent {
    tv_sec: i64,
    tv_usec: i64,
    type_: u16,
    code: u16,
    value: i32,
}

unsafe extern "C" {
    fn open(path: *const c_char, oflag: c_int, ...) -> c_int;
    fn read(fd: c_int, buf: *mut c_void, count: usize) -> isize;
    fn close(fd: c_int) -> c_int;
}

struct EvdevSet(Vec<c_int>);
impl Drop for EvdevSet {
    fn drop(&mut self) {
        for fd in self.0.drain(..) {
            unsafe {
                let _ = close(fd);
            }
        }
    }
}

fn open_readable_evdev_fds() -> Vec<c_int> {
    let mut fds = Vec::new();
    let Ok(rd) = fs::read_dir("/dev/input") else {
        return fds;
    };
    for ent in rd.flatten() {
        let name = ent.file_name();
        let s = name.to_string_lossy();
        if !s.starts_with("event") {
            continue;
        }
        let Ok(cp) = CString::new(format!("/dev/input/{s}")) else {
            continue;
        };
        let fd = unsafe { open(cp.as_ptr(), O_RDONLY | O_NONBLOCK | O_CLOEXEC) };
        if fd >= 0 {
            fds.push(fd);
            if fds.len() >= MAX_DEVICES {
                break;
            }
        }
    }
    fds
}

#[cfg_attr(not(test), allow(dead_code))]
pub(super) fn evdev_keycode_to_ascii(code: u16, shift: bool) -> Option<char> {
    let pair = match code {
        2 => ('1', '!'), 3 => ('2', '@'), 4 => ('3', '#'), 5 => ('4', '$'), 6 => ('5', '%'),
        7 => ('6', '^'), 8 => ('7', '&'), 9 => ('8', '*'), 10 => ('9', '('), 11 => ('0', ')'),
        12 => ('-', '_'), 13 => ('=', '+'),
        16 => ('q', 'Q'), 17 => ('w', 'W'), 18 => ('e', 'E'), 19 => ('r', 'R'), 20 => ('t', 'T'),
        21 => ('y', 'Y'), 22 => ('u', 'U'), 23 => ('i', 'I'), 24 => ('o', 'O'), 25 => ('p', 'P'),
        26 => ('[', '{'), 27 => (']', '}'),
        30 => ('a', 'A'), 31 => ('s', 'S'), 32 => ('d', 'D'), 33 => ('f', 'F'), 34 => ('g', 'G'),
        35 => ('h', 'H'), 36 => ('j', 'J'), 37 => ('k', 'K'), 38 => ('l', 'L'),
        39 => (';', ':'), 40 => ('\'', '"'), 41 => ('`', '~'), 43 => ('\\', '|'),
        44 => ('z', 'Z'), 45 => ('x', 'X'), 46 => ('c', 'C'), 47 => ('v', 'V'), 48 => ('b', 'B'),
        49 => ('n', 'N'), 50 => ('m', 'M'),
        51 => (',', '<'), 52 => ('.', '>'), 53 => ('/', '?'), 57 => (' ', ' '),
        _ => return None,
    };
    Some(if shift { pair.1 } else { pair.0 })
}

pub(super) fn run_pure_wayland(
    parent_pid: u32,
    cfg: &TomoyoConfig,
    backend: WaylandInjectBackend,
) -> i32 {
    let fds = EvdevSet(open_readable_evdev_fds());
    if fds.0.is_empty() {
        return 0;
    }
    let watch_mouse = cfg.input_assist.linux_mouse_super_panel && cfg.super_panel.enabled;
    let watch_snip =
        cfg.input_assist.snippet_auto_expand && backend != WaylandInjectBackend::XTestFallback;
    if !watch_mouse && !watch_snip {
        return 0;
    }
    let hold_dur = Duration::from_millis(cfg.super_panel.hold_ms.clamp(180, 800) as u64);
    let mode = cfg.super_panel.trigger_mode.as_str();
    let target_btn = if mode == "right_hold" { BTN_RIGHT } else { BTN_MIDDLE };
    let instant_click = mode == "middle_click";

    let mut matcher = watch_snip.then(|| {
        let entries = load_or_init_snippets_at(&snippets_file_path());
        SnippetSuffixMatcher::new(&cfg.input_assist.trigger_prefix, entries)
    });

    let (mut shift, mut caps, mut ctrl, mut alt, mut meta) = (false, false, false, false, false);
    let (mut armed, mut dx_acc, mut dy_acc) = (None::<(Instant, bool)>, 0i32, 0i32);
    let mut last_parent_chk = Instant::now();
    let mut ev_buf = [InputEvent { tv_sec: 0, tv_usec: 0, type_: 0, code: 0, value: 0 }; 16];
    let ev_sz = std::mem::size_of::<InputEvent>();

    loop {
        if last_parent_chk.elapsed() >= Duration::from_secs(2) {
            last_parent_chk = Instant::now();
            if !is_parent_alive(parent_pid) {
                break;
            }
        }
        for &fd in &fds.0 {
            loop {
                let n = unsafe { read(fd, ev_buf.as_mut_ptr().cast(), ev_sz * ev_buf.len()) };
                if n < ev_sz as isize {
                    break;
                }
                let cnt = (n as usize) / ev_sz;
                for ev in &ev_buf[..cnt] {
                    if ev.type_ == EV_REL && armed.is_some() {
                        if ev.code == REL_X { dx_acc = dx_acc.saturating_add(ev.value); }
                        if ev.code == REL_Y { dy_acc = dy_acc.saturating_add(ev.value); }
                        if (dx_acc.abs() > 8 || dy_acc.abs() > 8)
                            && let Some((t0, _)) = armed
                        {
                            armed = Some((t0, true));
                        }
                        continue;
                    }
                    if ev.type_ != EV_KEY {
                        continue;
                    }
                    if watch_mouse && ev.code == target_btn {
                        if ev.value == 1 {
                            dx_acc = 0;
                            dy_acc = 0;
                            if instant_click {
                                if !query_daemon_avoid(true) { send_ipc_line("super_panel"); }
                                armed = Some((Instant::now(), true));
                            } else {
                                armed = Some((Instant::now(), false));
                            }
                        } else if ev.value == 0 {
                            armed = None;
                        }
                        continue;
                    }
                    let pressed = ev.value != 0;
                    match ev.code {
                        KEY_LEFTSHIFT | KEY_RIGHTSHIFT => { shift = pressed; continue; }
                        KEY_LEFTCTRL | KEY_RIGHTCTRL => { ctrl = pressed; continue; }
                        KEY_LEFTALT | KEY_RIGHTALT => { alt = pressed; continue; }
                        KEY_LEFTMETA | KEY_RIGHTMETA => { meta = pressed; continue; }
                        KEY_CAPSLOCK if ev.value == 1 => { caps = !caps; continue; }
                        _ => {}
                    }
                    if ev.value != 1 {
                        continue;
                    }
                    if let Some(m) = matcher.as_mut() {
                        if ctrl || alt || meta {
                            m.reset();
                            continue;
                        }
                        if ev.code == KEY_BACKSPACE {
                            m.pop_backspace();
                        } else if ev.code == KEY_ENTER || ev.code == KEY_ESC || (103..=108).contains(&ev.code) {
                            m.reset();
                        } else if let Some(ch) = evdev_keycode_to_ascii(ev.code, shift ^ (caps && (16..=50).contains(&ev.code)))
                            && let Some(hit) = m.push_char(ch)
                        {
                            if query_daemon_avoid(false) { m.reset(); continue; }
                            let prev = read_clip_quick();
                            let rendered = expand_snippet_template(&hit.template, &prev);
                            if write_clip_quick(&rendered) && try_wayland_native_expand(backend, hit.erase_chars) {
                                std::thread::sleep(Duration::from_millis(120));
                                if prev != rendered { let _ = write_clip_quick(&prev); }
                            }
                        }
                    }
                }
            }
        }
        if watch_mouse
            && let Some((t0, fired)) = armed
            && !fired
            && t0.elapsed() >= hold_dur
        {
            if !query_daemon_avoid(true) { send_ipc_line("super_panel"); }
            armed = Some((t0, true));
        }
        std::thread::sleep(Duration::from_millis(16));
    }
    0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn maps_evdev_keycodes_to_ascii_with_shift() {
        assert_eq!(evdev_keycode_to_ascii(39, false), Some(';'));
        assert_eq!(evdev_keycode_to_ascii(39, true), Some(':'));
        assert_eq!(evdev_keycode_to_ascii(30, false), Some('a'));
        assert_eq!(evdev_keycode_to_ascii(30, true), Some('A'));
        assert_eq!(evdev_keycode_to_ascii(12, true), Some('_'));
        assert_eq!(evdev_keycode_to_ascii(2, true), Some('!'));
        assert_eq!(evdev_keycode_to_ascii(57, false), Some(' '));
        assert_eq!(evdev_keycode_to_ascii(999, false), None);
    }
}
