//! Zero-clipboard Win32 UI Automation selection reader & terminal SIGINT guard.
//!
//! Reads active text selections directly from the focused accessibility element via
//! `IUIAutomationTextPattern` / `IUIAutomationTextPattern2` without touching the OS clipboard
//! or injecting synthetic `Ctrl+C`. Also protects interactive shells from accidental `SIGINT`.

use windows::Win32::Foundation::{HWND, POINT, RPC_E_CHANGED_MODE};
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CoUninitialize, CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED,
};
use windows::Win32::UI::Accessibility::{
    CUIAutomation, IUIAutomation, IUIAutomationElement, IUIAutomationTextPattern,
    IUIAutomationTextPattern2, IUIAutomationTextRangeArray, IUIAutomationTreeWalker,
    UIA_TextPattern2Id, UIA_TextPatternId,
};
use windows::Win32::UI::WindowsAndMessaging::{
    GetAncestor, GetForegroundWindow, GetWindowThreadProcessId, WindowFromPoint, GA_ROOT,
};

const MAX_UIA_RANGES: i32 = 4;
const MAX_UIA_ANCESTORS: usize = 8;

/// Attempts to capture an active text selection at `anchor` (via `ElementFromPoint`) or on
/// the focused UIA element, walking up to 8 ancestors for `TextPattern2` / `TextPattern`.
/// Returns `(selected_text, probe_method)` where `probe_method` is `"uia_point"` or `"uia_focus"`.
pub fn try_read_uia_selection_at(
    anchor: Option<POINT>,
    max_chars: usize,
) -> Option<(String, &'static str)> {
    if max_chars == 0 {
        return None;
    }
    unsafe {
        let hr = CoInitializeEx(None, COINIT_MULTITHREADED);
        let should_uninit = hr.is_ok();
        if hr.is_err() && hr != RPC_E_CHANGED_MODE {
            tracing::debug!(?hr, "UIA COM initialization failed; falling back to clipboard probe");
            return None;
        }
        let result = read_uia_selection_inner(anchor, max_chars);
        if should_uninit {
            CoUninitialize();
        }
        result
    }
}

/// Attempts to capture the focused window's active text selection purely through Windows
/// UI Automation (`TextPattern2` → `TextPattern`) with **zero** clipboard access and
/// **zero** synthetic keyboard input.
pub fn try_read_focused_uia_selection(max_chars: usize) -> Option<String> {
    try_read_uia_selection_at(None, max_chars).map(|(text, _)| text)
}

unsafe fn read_uia_selection_inner(
    anchor: Option<POINT>,
    max_chars: usize,
) -> Option<(String, &'static str)> {
    let uia: IUIAutomation =
        unsafe { CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER).ok()? };
    let walker = unsafe { uia.ControlViewWalker().ok() };

    if let Some(pt) = anchor
        && let Ok(under) = unsafe { uia.ElementFromPoint(pt) }
        && let Some(text) = unsafe { read_selection_with_ancestors(walker.as_ref(), under, max_chars) }
    {
        return Some((text, "uia_point"));
    }

    if let Ok(focused) = unsafe { uia.GetFocusedElement() }
        && let Some(text) =
            unsafe { read_selection_with_ancestors(walker.as_ref(), focused, max_chars) }
    {
        return Some((text, "uia_focus"));
    }

    None
}

unsafe fn read_selection_with_ancestors(
    walker: Option<&IUIAutomationTreeWalker>,
    start: IUIAutomationElement,
    max_chars: usize,
) -> Option<String> {
    let mut current = start;
    for depth in 0..=MAX_UIA_ANCESTORS {
        if let Some(ranges) = unsafe { get_element_selection_ranges(&current) }
            && let Some(text) = unsafe { extract_text_from_ranges(&ranges, max_chars) }
        {
            return Some(text);
        }
        if depth == MAX_UIA_ANCESTORS {
            break;
        }
        let Some(w) = walker else {
            break;
        };
        let Ok(parent) = (unsafe { w.GetParentElement(&current) }) else {
            break;
        };
        current = parent;
    }
    None
}

unsafe fn get_element_selection_ranges(
    el: &IUIAutomationElement,
) -> Option<IUIAutomationTextRangeArray> {
    unsafe {
        el.GetCurrentPatternAs::<IUIAutomationTextPattern2>(UIA_TextPattern2Id)
            .ok()
            .and_then(|p| p.GetSelection().ok())
            .or_else(|| {
                el.GetCurrentPatternAs::<IUIAutomationTextPattern>(UIA_TextPatternId)
                    .ok()
                    .and_then(|p| p.GetSelection().ok())
            })
    }
}

unsafe fn extract_text_from_ranges(
    ranges: &IUIAutomationTextRangeArray,
    max_chars: usize,
) -> Option<String> {
    let count = unsafe { ranges.Length().ok()? }.clamp(0, MAX_UIA_RANGES);
    if count <= 0 {
        return None;
    }
    let mut parts: Vec<String> = Vec::with_capacity(count as usize);
    let mut remaining = max_chars;
    for i in 0..count {
        if remaining == 0 {
            break;
        }
        let Ok(range) = (unsafe { ranges.GetElement(i) }) else {
            continue;
        };
        let limit = remaining.min(i32::MAX as usize) as i32;
        let Ok(bstr) = (unsafe { range.GetText(limit) }) else {
            continue;
        };
        let raw = bstr.to_string();
        let trimmed = raw.trim();
        if !trimmed.is_empty() {
            let taken: String = trimmed.chars().take(remaining).collect();
            let used = taken.chars().count();
            remaining = remaining.saturating_sub(used);
            parts.push(taken);
        }
    }
    join_uia_ranges(&parts, max_chars)
}

fn join_uia_ranges(parts: &[String], max_chars: usize) -> Option<String> {
    if parts.is_empty() || max_chars == 0 {
        return None;
    }
    let joined: String = parts.join("\n").trim().chars().take(max_chars).collect();
    (!joined.is_empty()).then_some(joined)
}

/// Returns `true` when the active foreground window or the root window under `anchor`
/// belongs to a terminal or SSH client where sending a fallback `Ctrl+C` without an active
/// selection could emit `SIGINT` and terminate a running command.
pub fn is_terminal_target_window(anchor: Option<POINT>) -> bool {
    if is_terminal_hwnd(unsafe { GetForegroundWindow() }) {
        return true;
    }
    if let Some(pt) = anchor {
        let under = unsafe { WindowFromPoint(pt) };
        if !under.is_invalid() {
            let root = unsafe { GetAncestor(under, GA_ROOT) };
            let target = if !root.is_invalid() { root } else { under };
            if is_terminal_hwnd(target) {
                return true;
            }
        }
    }
    false
}

/// Returns `true` when the active foreground window belongs to a terminal or SSH client.
pub fn is_terminal_foreground_window() -> bool {
    is_terminal_target_window(None)
}

fn is_terminal_hwnd(hwnd: HWND) -> bool {
    if hwnd.is_invalid() {
        return false;
    }
    let mut pid = 0u32;
    unsafe {
        GetWindowThreadProcessId(hwnd, Some(&mut pid));
    }
    if pid == 0 {
        return false;
    }
    crate::window::hotkey_avoid::query_process_basename_lower(pid)
        .as_deref()
        .is_some_and(is_terminal_exe_name)
}

fn is_terminal_exe_name(exe_lower: &str) -> bool {
    matches!(
        exe_lower,
        "windowsterminal.exe"
            | "wt.exe"
            | "cmd.exe"
            | "pwsh.exe"
            | "powershell.exe"
            | "conhost.exe"
            | "wezterm-gui.exe"
            | "alacritty.exe"
            | "mintty.exe"
            | "kitty.exe"
            | "tabby.exe"
            | "hyper.exe"
            | "xshell.exe"
            | "securecrt.exe"
            | "mobaxterm.exe"
            | "putty.exe"
            | "finalshell.exe"
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn identifies_terminal_executables_and_joins_ranges() {
        assert!(is_terminal_exe_name("windowsterminal.exe"));
        assert!(is_terminal_exe_name("pwsh.exe"));
        assert!(is_terminal_exe_name("xshell.exe"));
        assert!(!is_terminal_exe_name("code.exe"));
        assert!(!is_terminal_exe_name("onecommander.exe"));

        assert_eq!(join_uia_ranges(&[], 100), None);
        assert_eq!(
            join_uia_ranges(&["hello".into(), "world".into()], 100).as_deref(),
            Some("hello\nworld")
        );
        assert_eq!(
            join_uia_ranges(&["abcdef".into()], 4).as_deref(),
            Some("abcd")
        );
    }
}
