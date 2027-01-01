//! Opt-in Windows `WH_KEYBOARD_LL` snippet suffix expander inside isolated `--input-assist`.
//! Skips `LLKHF_INJECTED`, modifier combos, fullscreen games, and `hotkey_excluded_apps`.

use super::is_parent_alive;
use std::cell::RefCell;
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};
use tomoyo_core::{
    expand_snippet_template, load_or_init_snippets_at, snippets_file_path, SnippetSuffixMatcher,
    TomoyoConfig,
};
use windows::Win32::Foundation::{LPARAM, LRESULT, WPARAM};
use windows::Win32::System::Threading::GetCurrentThreadId;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetKeyState, SendInput, ToUnicode, INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT, KEYEVENTF_KEYUP,
    KEYEVENTF_UNICODE, VK_BACK, VK_CONTROL, VK_ESCAPE, VK_LEFT, VK_LMENU, VK_LWIN, VK_MENU,
    VK_RETURN, VK_RIGHT, VK_RMENU, VK_RWIN, VK_SHIFT, VK_DOWN, VK_UP,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CallNextHookEx, DispatchMessageW, PeekMessageW, PostThreadMessageW, SetWindowsHookExW,
    TranslateMessage, UnhookWindowsHookEx, KBDLLHOOKSTRUCT, LLKHF_INJECTED, MSG, PM_REMOVE,
    WH_KEYBOARD_LL, WM_APP, WM_KEYDOWN, WM_SYSKEYDOWN,
};

const WM_APP_EXPAND: u32 = WM_APP + 77;

static MAIN_TID: OnceLock<u32> = OnceLock::new();
static PENDING_EXPAND: OnceLock<Mutex<Option<(usize, String)>>> = OnceLock::new();
static EXCLUDED_APPS: OnceLock<Vec<String>> = OnceLock::new();
static SUSPEND_FS: OnceLock<bool> = OnceLock::new();

thread_local! {
    static MATCHER: RefCell<Option<SnippetSuffixMatcher>> = const { RefCell::new(None) };
}

unsafe extern "system" fn kb_hook_proc(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if code >= 0 && matches!(wparam.0 as u32, WM_KEYDOWN | WM_SYSKEYDOWN) {
        let kb = unsafe { &*(lparam.0 as *const KBDLLHOOKSTRUCT) };
        if (kb.flags.0 & LLKHF_INJECTED.0) == 0 {
            handle_vk(kb.vkCode as u16, kb.scanCode);
        }
    }
    unsafe { CallNextHookEx(None, code, wparam, lparam) }
}

fn key_down(vk: u16) -> bool {
    unsafe { (GetKeyState(vk as i32) as u16 & 0x8000) != 0 }
}

fn handle_vk(vk: u16, scan: u32) {
    if key_down(VK_CONTROL.0) || key_down(VK_MENU.0) || key_down(VK_LMENU.0) || key_down(VK_RMENU.0) || key_down(VK_LWIN.0) || key_down(VK_RWIN.0) {
        MATCHER.with(|c| { if let Some(m) = c.borrow_mut().as_mut() { m.reset(); } });
        return;
    }
    let ch_opt = if vk == VK_BACK.0 {
        MATCHER.with(|c| { if let Some(m) = c.borrow_mut().as_mut() { m.pop_backspace(); } });
        return;
    } else if matches!(vk, x if x == VK_RETURN.0 || x == VK_ESCAPE.0 || x == VK_LEFT.0 || x == VK_RIGHT.0 || x == VK_UP.0 || x == VK_DOWN.0) {
        MATCHER.with(|c| { if let Some(m) = c.borrow_mut().as_mut() { m.reset(); } });
        return;
    } else {
        let mut ks = [0u8; 256];
        if key_down(VK_SHIFT.0) {
            ks[VK_SHIFT.0 as usize] = 0x80;
        }
        let mut out = [0u16; 4];
        let n = unsafe { ToUnicode(vk as u32, scan, Some(&ks), &mut out, 0) };
        if n == 1 { char::from_u32(out[0] as u32) } else { None }
    };
    let Some(ch) = ch_opt else { return };
    if *SUSPEND_FS.get().unwrap_or(&true) {
        let excl = EXCLUDED_APPS.get().map(Vec::as_slice).unwrap_or(&[]);
        if crate::super_panel::should_avoid_super_panel(windows::Win32::Foundation::HWND::default(), excl) {
            MATCHER.with(|c| { if let Some(m) = c.borrow_mut().as_mut() { m.reset(); } });
            return;
        }
    }
    let hit = MATCHER.with(|c| c.borrow_mut().as_mut().and_then(|m| m.push_char(ch)));
    if let Some(m) = hit {
        if let Some(slot) = PENDING_EXPAND.get() && let Ok(mut g) = slot.lock() {
            *g = Some((m.erase_chars, m.template));
        }
        if let Some(&tid) = MAIN_TID.get() {
            unsafe { let _ = PostThreadMessageW(tid, WM_APP_EXPAND, WPARAM(0), LPARAM(0)); }
        }
    }
}

fn send_backspace_and_unicode(erase_chars: usize, text: &str) {
    let mut inputs = Vec::with_capacity(erase_chars * 2 + text.len() * 2);
    for _ in 0..erase_chars {
        inputs.push(INPUT { r#type: INPUT_KEYBOARD, Anonymous: INPUT_0 { ki: KEYBDINPUT { wVk: VK_BACK, ..Default::default() } } });
        inputs.push(INPUT { r#type: INPUT_KEYBOARD, Anonymous: INPUT_0 { ki: KEYBDINPUT { wVk: VK_BACK, dwFlags: KEYEVENTF_KEYUP, ..Default::default() } } });
    }
    for unit in text.encode_utf16() {
        inputs.push(INPUT { r#type: INPUT_KEYBOARD, Anonymous: INPUT_0 { ki: KEYBDINPUT { wScan: unit, dwFlags: KEYEVENTF_UNICODE, ..Default::default() } } });
        inputs.push(INPUT { r#type: INPUT_KEYBOARD, Anonymous: INPUT_0 { ki: KEYBDINPUT { wScan: unit, dwFlags: KEYEVENTF_UNICODE | KEYEVENTF_KEYUP, ..Default::default() } } });
    }
    if !inputs.is_empty() {
        unsafe { let _ = SendInput(&inputs, std::mem::size_of::<INPUT>() as i32); }
    }
}

pub(super) fn run(parent_pid: u32, cfg: &TomoyoConfig) -> i32 {
    if !cfg.input_assist.snippet_auto_expand {
        return 0;
    }
    let tid = unsafe { GetCurrentThreadId() };
    let _ = MAIN_TID.set(tid);
    let _ = PENDING_EXPAND.set(Mutex::new(None));
    let _ = EXCLUDED_APPS.set(cfg.hotkey_excluded_apps.clone());
    let _ = SUSPEND_FS.set(cfg.suspend_hotkeys_in_fullscreen);

    let entries = load_or_init_snippets_at(&snippets_file_path());
    MATCHER.with(|c| *c.borrow_mut() = Some(SnippetSuffixMatcher::new(&cfg.input_assist.trigger_prefix, entries)));

    let Ok(hook) = (unsafe { SetWindowsHookExW(WH_KEYBOARD_LL, Some(kb_hook_proc), None, 0) }) else {
        return 1;
    };
    let mut last_chk = Instant::now();
    let mut msg = MSG::default();
    loop {
        while unsafe { PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() } {
            if msg.message == WM_APP_EXPAND {
                let job = PENDING_EXPAND.get().and_then(|m| m.lock().ok().and_then(|mut g| g.take()));
                if let Some((erase, tpl)) = job {
                    let clip = crate::actions::read_clipboard_text().unwrap_or_default();
                    let rendered = expand_snippet_template(&tpl, &clip);
                    send_backspace_and_unicode(erase, &rendered);
                }
            } else {
                unsafe {
                    let _ = TranslateMessage(&msg);
                    DispatchMessageW(&msg);
                }
            }
        }
        if last_chk.elapsed() >= Duration::from_secs(2) {
            last_chk = Instant::now();
            if !is_parent_alive(parent_pid) {
                break;
            }
        }
        std::thread::sleep(Duration::from_millis(16));
    }
    unsafe { let _ = UnhookWindowsHookEx(hook); }
    0
}
