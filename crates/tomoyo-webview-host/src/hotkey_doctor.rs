//! Pure-user-mode Windows Global Hotkey Governance Engine ("Hotkey Doctor").
//!
//! 1. Audits Tomoyo's enabled hotkeys + 22 high-frequency shortcuts via side-effect-free
//!    Win32 `RegisterHotKey` + immediate `UnregisterHotKey` probing.
//! 2. Static Attribution: cross-references running processes, local config files (high confidence),
//!    and curated default-hotkey signatures (`hotkey_signatures.rs`).
//! 3. 3-Stage Differential "Catch-in-the-Act" Probe:
//!    - Stage 1: 300ms idle baseline CPU calibration (eliminates continuous renderers like Wallpaper Engine).
//!    - Stage 2: Active chord injection monitoring Foreground HWND, new visible windows & clipboard sequence.
//!    - Stage 3: Baseline-subtracted CPU spike + post-quiet verification to eliminate random timer noise.

#![cfg(windows)]

use crate::bridge_os::notify_parent_mode;
use crate::hotkey_signatures::{guess_suspects, scan_known_local_configs, ProcInfo};
use serde::Serialize;
use std::collections::{HashMap, HashSet};
use tomoyo_core::{parse_hotkey, TomoyoConfig};
use windows::core::PWSTR;
use windows::Win32::Foundation::CloseHandle;
use windows::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W, TH32CS_SNAPPROCESS,
};
use windows::Win32::System::Threading::{
    OpenProcess, QueryFullProcessImageNameW, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION,
};
use windows::Win32::UI::Input::KeyboardAndMouse::{RegisterHotKey, UnregisterHotKey, HOT_KEY_MODIFIERS};

pub use crate::hotkey_probe::probe_hotkey_owner_live;

#[derive(Debug, Clone, Serialize)]
pub struct SuspectProcess {
    pub process_name: String,
    pub pid: u32,
    pub exe_path: String,
    pub reason: String,
    pub confidence: &'static str,
    pub remediation: String,
    pub can_terminate: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct HotkeyAuditItem {
    pub spec: String,
    pub status: &'static str,
    pub tomoyo_slot: Option<String>,
    pub suspects: Vec<SuspectProcess>,
}

#[derive(Debug, Clone, Serialize)]
pub struct HotkeyAuditReport {
    pub items: Vec<HotkeyAuditItem>,
    pub recommended_free: HashMap<String, Vec<String>>,
    pub total_probed: usize,
    pub external_occupied: usize,
    pub conflicts: usize,
    pub overridden: usize,
}

#[derive(Debug, Clone, Serialize)]
pub struct LiveProbeResult {
    pub spec: String,
    pub found: bool,
    pub is_free: bool,
    pub confidence: &'static str,
    pub pid: u32,
    pub process_name: String,
    pub window_title: String,
    pub exe_path: String,
    pub detail: String,
}

const AUDIT_CANDIDATES: &[&str] = &[
    "F1", "F2", "F3", "F4", "PrintScreen",
    "Alt+Space", "Alt+A", "Alt+C", "Alt+Q", "Alt+S", "Alt+T", "Alt+V", "Alt+1", "Alt+2", "Alt+Z",
    "Ctrl+Alt+A", "Ctrl+Alt+V", "Ctrl+Shift+A", "Ctrl+Shift+S", "Ctrl+Shift+T", "Ctrl+Shift+V",
    "Ctrl+Shift+Space",
];

pub fn audit_system_hotkeys(parent_hwnd: Option<isize>) -> HotkeyAuditReport {
    let cfg = TomoyoConfig::load_or_create();
    let procs = snapshot_processes();
    let cfg_hits = scan_known_local_configs(&procs);

    let mut tomoyo_slots: Vec<(String, String)> = vec![
        ("main".into(), cfg.hotkey.trim().to_string()),
    ];
    let host = tomoyo_plugin_host::PluginHost::new(tomoyo_plugin_host::default_plugin_dirs());
    for hk in host.active_plugin_hotkeys(&cfg) {
        tomoyo_slots.push((hk.label, hk.spec));
    }
    host.shutdown_all();

    if let Some(p) = parent_hwnd {
        notify_parent_mode(p, 3);
        std::thread::sleep(std::time::Duration::from_millis(90));
    }

    let mut ordered = Vec::new();
    let mut seen = HashSet::new();
    for (_, s) in &tomoyo_slots {
        if !s.is_empty() && seen.insert(s.to_ascii_lowercase()) { ordered.push(s.clone()); }
    }
    for &c in AUDIT_CANDIDATES {
        if seen.insert(c.to_ascii_lowercase()) { ordered.push(c.to_string()); }
    }

    let mut items = Vec::with_capacity(ordered.len());
    let (mut external_occupied, mut conflicts, mut overridden) = (0usize, 0usize, 0usize);

    for (idx, spec) in ordered.into_iter().enumerate() {
        let slot = tomoyo_slots
            .iter()
            .find(|(_, s)| !s.is_empty() && s.eq_ignore_ascii_case(&spec))
            .map(|(k, _)| k.clone());
        let is_free = probe_register_free(&spec, 0x5400 + idx as i32);
        let (status, suspects) = if is_free {
            if slot.is_some() { ("tomoyo", Vec::new()) } else { ("free", Vec::new()) }
        } else {
            external_occupied += 1;
            let s = guess_suspects(&spec, &procs, &cfg_hits);
            if slot.is_some() {
                if cfg.override_conflict_hotkeys {
                    overridden += 1;
                    ("overridden", s)
                } else {
                    conflicts += 1;
                    ("conflict", s)
                }
            } else {
                ("occupied_external", s)
            }
        };
        items.push(HotkeyAuditItem { spec, status, tomoyo_slot: slot, suspects });
    }

    if let Some(p) = parent_hwnd {
        notify_parent_mode(p, 4);
    }

    let is_avail = |k: &str| items.iter().any(|it| it.spec.eq_ignore_ascii_case(k) && it.status == "free");
    let pick_free = |pool: &[&str]| -> Vec<String> {
        pool.iter().copied().filter(|k| is_avail(k)).take(4).map(ToString::to_string).collect()
    };
    let mut recommended_free = HashMap::new();
    recommended_free.insert("main".into(), pick_free(&["Alt+Space", "Ctrl+Shift+Space", "Alt+Q", "F2"]));
    recommended_free.insert("clipboard".into(), pick_free(&["Alt+V", "Ctrl+Shift+V", "Ctrl+Alt+V", "Alt+2", "F3"]));
    recommended_free.insert("translate".into(), pick_free(&["Ctrl+Shift+T", "Alt+T", "Alt+Q", "F4", "Alt+2"]));
    recommended_free.insert("capture".into(), pick_free(&["F1", "PrintScreen", "Alt+1", "Alt+S", "Ctrl+Shift+S", "Ctrl+Shift+A"]));
    recommended_free.insert("pin".into(), pick_free(&["F3", "F4", "Alt+3", "Alt+P", "Ctrl+Shift+P"]));
    recommended_free.insert("ocr".into(), pick_free(&["Alt+Shift+C", "Ctrl+Shift+O", "Alt+O", "F4", "Alt+2"]));
    recommended_free.insert("record".into(), pick_free(&["Alt+Shift+R", "Ctrl+Shift+R", "Alt+R", "F9", "F10"]));

    HotkeyAuditReport { total_probed: items.len(), external_occupied, conflicts, overridden, items, recommended_free }
}

pub(crate) fn probe_register_free(spec: &str, id: i32) -> bool {
    let Some(parsed) = parse_hotkey(spec) else { return false; };
    unsafe {
        let ok = RegisterHotKey(None, id, HOT_KEY_MODIFIERS(parsed.modifiers), parsed.vk).is_ok();
        if ok { let _ = UnregisterHotKey(None, id); }
        ok
    }
}

pub(crate) fn snapshot_processes() -> Vec<ProcInfo> {
    let mut out = Vec::new();
    let self_pid = std::process::id();
    unsafe {
        let Ok(snap) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else { return out; };
        let mut pe = PROCESSENTRY32W { dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
        if Process32FirstW(snap, &mut pe).is_ok() {
            loop {
                let pid = pe.th32ProcessID;
                let end = pe.szExeFile.iter().position(|&c| c == 0).unwrap_or(pe.szExeFile.len());
                let name = String::from_utf16_lossy(&pe.szExeFile[..end]);
                let lower = name.to_ascii_lowercase();
                if pid != self_pid && lower != "tomoyo.exe" && lower != "tomoyo-webview-host.exe" {
                    let exe_path = query_exe_path(pid).unwrap_or_default();
                    out.push(ProcInfo { pid, name, name_lower: lower, exe_path });
                }
                if Process32NextW(snap, &mut pe).is_err() { break; }
            }
        }
        let _ = CloseHandle(snap);
    }
    out
}

pub(crate) fn query_exe_path(pid: u32) -> Option<String> {
    unsafe {
        let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let mut buf = vec![0u16; 520];
        let mut len = buf.len() as u32;
        let ok = QueryFullProcessImageNameW(h, PROCESS_NAME_WIN32, PWSTR(buf.as_mut_ptr()), &mut len).is_ok();
        let _ = CloseHandle(h);
        if ok && len > 0 { Some(String::from_utf16_lossy(&buf[..len as usize])) } else { None }
    }
}

pub fn reveal_file_in_explorer(path: &str) {
    crate::hotkey_signatures::reveal_path_native(path);
}

pub fn terminate_conflict_process(pid: u32, process_name: &str) -> Result<String, String> {
    crate::hotkey_signatures::terminate_conflict_process_safe(pid, process_name)
}
