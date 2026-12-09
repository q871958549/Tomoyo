//! Cross-platform, zero-resident-memory startup item enumerator and reversible toggle.

use std::collections::HashSet;
use std::path::Path;
use tomoyo_core::Lang;

#[cfg_attr(not(any(windows, test)), allow(dead_code))]
const UNIX_EPOCH_IN_FILETIME_TICKS: u64 = 116_444_736_000_000_000;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StartupSource {
    #[cfg_attr(not(windows), allow(dead_code))]
    HkcuRun,
    #[cfg_attr(not(windows), allow(dead_code))]
    HkcuRunOnce,
    #[cfg_attr(not(windows), allow(dead_code))]
    HklmRun,
    #[cfg_attr(not(windows), allow(dead_code))]
    HklmRun32,
    #[cfg_attr(not(windows), allow(dead_code))]
    UserStartupFolder,
    #[cfg_attr(not(windows), allow(dead_code))]
    CommonStartupFolder,
    #[cfg_attr(not(windows), allow(dead_code))]
    TomoyoTask,
    #[cfg_attr(not(any(target_os = "linux", test)), allow(dead_code))]
    LinuxUserAutostart,
    #[cfg_attr(not(any(target_os = "linux", test)), allow(dead_code))]
    LinuxSystemAutostart,
}

impl StartupSource {
    pub fn code(self) -> &'static str {
        match self {
            Self::HkcuRun => "hkcu_run",
            Self::HkcuRunOnce => "hkcu_runonce",
            Self::HklmRun => "hklm_run",
            Self::HklmRun32 => "hklm_run32",
            Self::UserStartupFolder => "user_folder",
            Self::CommonStartupFolder => "common_folder",
            Self::TomoyoTask => "tomoyo_task",
            Self::LinuxUserAutostart => "linux_user",
            Self::LinuxSystemAutostart => "linux_system",
        }
    }

    pub fn label(self, lang: Lang) -> &'static str {
        let zh = lang == Lang::Zh;
        match self {
            Self::HkcuRun => if zh { "当前用户 Run" } else { "HKCU Run" },
            Self::HkcuRunOnce => if zh { "当前用户 RunOnce" } else { "HKCU RunOnce" },
            Self::HklmRun => if zh { "本机 Run (64位)" } else { "HKLM Run" },
            Self::HklmRun32 => if zh { "本机 Run (32位)" } else { "HKLM Run32" },
            Self::UserStartupFolder => if zh { "用户启动目录" } else { "User Startup Folder" },
            Self::CommonStartupFolder => if zh { "公共启动目录" } else { "Common Startup Folder" },
            Self::TomoyoTask => if zh { "计划任务" } else { "Task Scheduler" },
            Self::LinuxUserAutostart => if zh { "用户 Autostart" } else { "User Autostart" },
            Self::LinuxSystemAutostart => if zh { "系统 Autostart" } else { "System Autostart" },
        }
    }

    #[cfg_attr(not(any(windows, test)), allow(dead_code))]
    pub fn location(self) -> String {
        match self {
            Self::HkcuRun => r"HKCU\Software\Microsoft\Windows\CurrentVersion\Run".into(),
            Self::HkcuRunOnce => r"HKCU\Software\Microsoft\Windows\CurrentVersion\RunOnce".into(),
            Self::HklmRun => r"HKLM\Software\Microsoft\Windows\CurrentVersion\Run".into(),
            Self::HklmRun32 => r"HKLM\Software\WOW6432Node\Microsoft\Windows\CurrentVersion\Run".into(),
            Self::UserStartupFolder | Self::LinuxUserAutostart => resolve_user_startup_folder(),
            Self::CommonStartupFolder | Self::LinuxSystemAutostart => resolve_common_startup_folder(),
            Self::TomoyoTask => r"Task Scheduler\TomoyoAutostart".into(),
        }
    }

    pub fn scope_label(self, lang: Lang) -> &'static str {
        if matches!(self, Self::HkcuRun | Self::HkcuRunOnce | Self::UserStartupFolder | Self::LinuxUserAutostart) {
            lang.pick("当前用户", "Current User")
        } else {
            lang.pick("本机所有用户", "All Users / System")
        }
    }

    pub fn supports_toggle(self) -> bool {
        !matches!(self, Self::HkcuRunOnce | Self::TomoyoTask)
    }

    #[cfg_attr(not(any(windows, target_os = "linux")), allow(dead_code))]
    pub(crate) fn sort_tier(self) -> u8 {
        match self {
            Self::TomoyoTask => 0,
            Self::HkcuRun | Self::UserStartupFolder | Self::LinuxUserAutostart => 1,
            Self::HkcuRunOnce => 2,
            Self::HklmRun | Self::HklmRun32 | Self::CommonStartupFolder | Self::LinuxSystemAutostart => 3,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StartupStatus {
    Enabled,
    Disabled { since_utc_secs: Option<i64> },
}

#[derive(Debug, Clone)]
pub struct StartupEntry {
    pub name: String,
    pub command: String,
    pub exe_path: Option<String>,
    pub exe_exists: bool,
    pub source: StartupSource,
    pub status: StartupStatus,
    pub location: String,
    pub is_tomoyo: bool,
}

impl StartupEntry {
    pub fn is_enabled(&self) -> bool {
        matches!(self.status, StartupStatus::Enabled)
    }

    pub fn toggle_key(&self) -> &str {
        if matches!(
            self.source,
            StartupSource::UserStartupFolder
                | StartupSource::CommonStartupFolder
                | StartupSource::LinuxUserAutostart
                | StartupSource::LinuxSystemAutostart
        ) {
            Path::new(&self.location)
                .file_name()
                .and_then(|s| s.to_str())
                .filter(|s| !s.is_empty())
                .unwrap_or(&self.name)
        } else {
            &self.name
        }
    }
}

#[cfg_attr(not(any(windows, test)), allow(dead_code))]
pub fn decode_startup_approved(bytes: &[u8]) -> StartupStatus {
    if bytes.is_empty() || (bytes[0] & 1) == 0 {
        return StartupStatus::Enabled;
    }
    let since_utc_secs = if bytes.len() >= 12 {
        let mut raw = [0u8; 8];
        raw.copy_from_slice(&bytes[4..12]);
        let ft = u64::from_le_bytes(raw);
        (ft >= UNIX_EPOCH_IN_FILETIME_TICKS)
            .then(|| ((ft - UNIX_EPOCH_IN_FILETIME_TICKS) / 10_000_000) as i64)
    } else {
        None
    };
    StartupStatus::Disabled { since_utc_secs }
}

#[cfg_attr(not(any(windows, test)), allow(dead_code))]
pub fn encode_startup_approved(enable: bool, unix_secs: u64) -> [u8; 12] {
    let mut buf = [0u8; 12];
    if enable {
        buf[0] = 0x02;
    } else {
        buf[0] = 0x03;
        let ft = unix_secs
            .saturating_add(11_644_473_600)
            .saturating_mul(10_000_000);
        buf[4..12].copy_from_slice(&ft.to_le_bytes());
    }
    buf
}

fn expand_env_vars(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    let chars: Vec<char> = raw.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        if chars[i] == '%'
            && let Some(end_rel) = chars[i + 1..].iter().position(|&c| c == '%')
            && end_rel > 0
        {
            let var: String = chars[i + 1..i + 1 + end_rel].iter().collect();
            let resolved = std::env::var(&var).ok().or_else(|| {
                std::env::vars()
                    .find(|(k, _)| k.eq_ignore_ascii_case(&var))
                    .map(|(_, v)| v)
            });
            if let Some(val) = resolved {
                out.push_str(&val);
                i += end_rel + 2;
                continue;
            }
        }
        out.push(chars[i]);
        i += 1;
    }
    out
}

pub fn extract_exe_path(raw_cmd: &str) -> Option<String> {
    let expanded = expand_env_vars(raw_cmd.trim());
    let trimmed = expanded.trim();
    if trimmed.is_empty() {
        return None;
    }
    if let Some(rest) = trimmed.strip_prefix('"') {
        let end = rest.find('"').unwrap_or(rest.len());
        let candidate = rest[..end].trim();
        return (!candidate.is_empty()).then(|| candidate.to_string());
    }
    let lower = trimmed.to_ascii_lowercase();
    for ext in [".exe", ".lnk", ".bat", ".cmd", ".vbs", ".ps1", ".msc"] {
        let mut search_from = 0;
        while let Some(pos) = lower[search_from..].find(ext) {
            let abs_end = search_from + pos + ext.len();
            let next_ok = lower[abs_end..]
                .chars()
                .next()
                .is_none_or(|c| c.is_whitespace());
            if next_ok {
                let cand = trimmed[..abs_end].trim();
                if !cand.is_empty() {
                    return Some(cand.to_string());
                }
            }
            search_from = abs_end;
        }
    }
    trimmed.split_whitespace().next().map(ToString::to_string)
}

#[cfg_attr(not(any(target_os = "linux", test)), allow(dead_code))]
pub fn parse_linux_desktop_autostart(
    filename: &str,
    content: &str,
    source: StartupSource,
    full_path: &str,
) -> Option<StartupEntry> {
    let (mut in_main, mut name, mut exec) = (false, None, None);
    let (mut hidden, mut gnome_enabled) = (false, true);
    for raw_line in content.lines() {
        let line = raw_line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        if line.starts_with('[') {
            in_main = line.eq_ignore_ascii_case("[Desktop Entry]");
            continue;
        }
        if !in_main {
            continue;
        }
        let Some((k, v)) = line.split_once('=') else { continue };
        let (key, val) = (k.trim(), v.trim());
        match key {
            "Name" if name.is_none() && !val.is_empty() => name = Some(val.to_string()),
            "Exec" if exec.is_none() && !val.is_empty() => exec = Some(val.to_string()),
            "Hidden" => hidden = val.eq_ignore_ascii_case("true"),
            "X-GNOME-Autostart-enabled" => gnome_enabled = !val.eq_ignore_ascii_case("false"),
            _ => {}
        }
    }
    let stem = filename.strip_suffix(".desktop").unwrap_or(filename);
    let display_name = name.unwrap_or_else(|| stem.to_string());
    let command = exec.unwrap_or_else(|| full_path.to_string());
    if display_name.is_empty() || command.is_empty() {
        return None;
    }
    let exe_path = extract_exe_path(&command);
    let exe_exists = exe_path
        .as_deref()
        .is_some_and(|p| Path::new(p).exists() || command_exists_basic(p));
    let is_tomoyo = display_name.to_ascii_lowercase().contains("tomoyo")
        || filename.to_ascii_lowercase().contains("tomoyo");
    Some(StartupEntry {
        name: display_name,
        command,
        exe_path,
        exe_exists,
        source,
        status: if hidden || !gnome_enabled {
            StartupStatus::Disabled { since_utc_secs: None }
        } else {
            StartupStatus::Enabled
        },
        location: full_path.to_string(),
        is_tomoyo,
    })
}

fn command_exists_basic(bin: &str) -> bool {
    if Path::new(bin).is_file() {
        return true;
    }
    !bin.contains(['\\', '/'])
        && std::env::var_os("PATH").is_some_and(|paths| {
            std::env::split_paths(&paths).any(|dir| {
                dir.join(bin).is_file() || (cfg!(windows) && dir.join(format!("{bin}.exe")).is_file())
            })
        })
}

#[cfg_attr(not(windows), allow(dead_code))]
pub(crate) fn entry_exists_check(exe_path: Option<&str>, fallback_path: Option<&str>) -> bool {
    exe_path.is_some_and(|p| Path::new(p).is_file() || command_exists_basic(p))
        || fallback_path.is_some_and(|p| Path::new(p).is_file())
}

#[cfg_attr(not(any(windows, target_os = "linux")), allow(dead_code))]
pub(crate) fn dedup_and_sort(entries: &mut Vec<StartupEntry>) {
    let mut seen = HashSet::new();
    entries.retain(|e| seen.insert((e.source.code(), e.toggle_key().to_lowercase())));
    entries.sort_by(|a, b| {
        b.is_enabled()
            .cmp(&a.is_enabled())
            .then_with(|| a.source.sort_tier().cmp(&b.source.sort_tier()))
            .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
    });
}

#[cfg(windows)]
#[path = "startup_win.rs"]
mod platform;

#[cfg(target_os = "linux")]
#[path = "startup_linux.rs"]
mod platform;

#[cfg(not(any(windows, target_os = "linux")))]
mod platform {
    use super::*;
    pub fn resolve_user_startup_folder() -> String { String::new() }
    pub fn resolve_common_startup_folder() -> String { String::new() }
    pub fn enumerate_startup_entries() -> Vec<StartupEntry> { Vec::new() }
    pub fn set_startup_item_enabled(_s: &str, _n: &str, _e: bool) -> Result<(), String> {
        Err("Startup item toggle not supported on this OS".into())
    }
}

pub use platform::{
    enumerate_startup_entries, resolve_common_startup_folder, resolve_user_startup_folder,
    set_startup_item_enabled,
};
