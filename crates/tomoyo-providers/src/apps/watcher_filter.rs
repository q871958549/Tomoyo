//! Noise filtering and trailing-debounce constants for app directory watchers.

#[cfg_attr(not(any(windows, target_os = "linux")), allow(dead_code))]
pub(super) const DEBOUNCE_QUIET_MS: u64 = 3500;
#[cfg_attr(not(any(windows, target_os = "linux")), allow(dead_code))]
pub(super) const DEBOUNCE_MAX_WAIT_MS: u64 = 12_000;

const NOISY_DIRS: &[&str] = &[
    "node_modules",
    "__pycache__",
    "cache",
    "caches",
    "code cache",
    "gpucache",
    "temp",
    "tmp",
    "logs",
    "log",
    "crashpad",
    "target",
    "$recycle.bin",
];

const NOISY_EXACT_FILES: &[&str] = &[
    "desktop.ini",
    "thumbs.db",
    ".ds_store",
    "iconcache.db",
    "ntuser.dat",
    "ntuser.ini",
];

const NOISY_EXTS: &[&str] = &[
    "tmp",
    "temp",
    "log",
    "crdownload",
    "part",
    "opdownload",
    "partial",
    "download",
    "lock",
    "lck",
    "bak",
    "swp",
    "swo",
    "etl",
    "dmp",
    "wal",
    "shm",
    "journal",
    "db-wal",
    "db-shm",
    "db-journal",
    "pending",
];

/// Returns `true` if a watcher-reported relative path belongs to known temp/log/cache noise
/// that should never trigger an app index rebuild.
#[cfg_attr(not(any(windows, target_os = "linux")), allow(dead_code))]
pub(super) fn is_noise_rel_path(rel: &str) -> bool {
    let norm = rel.trim().replace('\\', "/").to_ascii_lowercase();
    if norm.is_empty() {
        return false;
    }
    let parts: Vec<&str> = norm
        .split('/')
        .filter(|s| !s.is_empty() && *s != "." && *s != "..")
        .collect();
    if parts.is_empty() {
        return false;
    }
    for seg in &parts {
        if seg.starts_with('.') || NOISY_DIRS.contains(seg) {
            return true;
        }
    }
    let file = parts[parts.len() - 1];
    if NOISY_EXACT_FILES.contains(&file) || file.starts_with("~$") || file.starts_with(".~") {
        return true;
    }
    if let Some((_, ext)) = file.rsplit_once('.')
        && NOISY_EXTS.contains(&ext)
    {
        return true;
    }
    false
}

/// Parses raw Linux `inotify_event` structs from a buffer and returns `true` if any event is
/// relevant (non-noise filename, unnamed directory-level event, or `IN_Q_OVERFLOW`).
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
pub(super) fn parse_inotify_has_relevant(buf: &[u8]) -> bool {
    const IN_Q_OVERFLOW: u32 = 0x0000_4000;
    let mut off = 0usize;
    while off + 16 <= buf.len() {
        let mask = u32::from_ne_bytes([buf[off + 4], buf[off + 5], buf[off + 6], buf[off + 7]]);
        let len = u32::from_ne_bytes([buf[off + 12], buf[off + 13], buf[off + 14], buf[off + 15]])
            as usize;
        if (mask & IN_Q_OVERFLOW) != 0 {
            return true;
        }
        let end = off + 16 + len;
        if end > buf.len() || len == 0 {
            return true;
        }
        let name_bytes = &buf[off + 16..end];
        let nul = name_bytes
            .iter()
            .position(|&b| b == 0)
            .unwrap_or(name_bytes.len());
        let name = String::from_utf8_lossy(&name_bytes[..nul]);
        if !is_noise_rel_path(&name) {
            return true;
        }
        off = end;
    }
    false
}

#[cfg(test)]
mod tests {
    use super::{is_noise_rel_path, parse_inotify_has_relevant};

    fn make_inotify_event(mask: u32, name: &[u8]) -> Vec<u8> {
        let padded_len = (name.len() + 1).next_multiple_of(4).max(4);
        let mut out = vec![0u8; 16 + padded_len];
        out[4..8].copy_from_slice(&mask.to_ne_bytes());
        out[12..16].copy_from_slice(&(padded_len as u32).to_ne_bytes());
        out[16..16 + name.len()].copy_from_slice(name);
        out
    }

    #[test]
    fn filters_temp_logs_and_keeps_real_apps() {
        assert!(!is_noise_rel_path(""));
        assert!(!is_noise_rel_path("Tools\\Visual Studio Code.lnk"));
        assert!(!is_noise_rel_path("firefox.desktop"));
        assert!(is_noise_rel_path("desktop.ini"));
        assert!(is_noise_rel_path("Sub\\Thumbs.db"));
        assert!(is_noise_rel_path("installer.crdownload"));
        assert!(is_noise_rel_path("update.tmp"));
        assert!(is_noise_rel_path("run.log"));
        assert!(is_noise_rel_path("~$Report.docx"));
        assert!(is_noise_rel_path("clipboard.db-wal"));
        assert!(is_noise_rel_path(".git\\index"));
        assert!(is_noise_rel_path("App\\node_modules\\pkg\\index.js"));
        assert!(is_noise_rel_path("sub\\temp\\setup.exe"));
    }

    #[test]
    fn inotify_parser_respects_noise_and_overflow() {
        let noise = make_inotify_event(0x0000_0100, b"download.crdownload");
        assert!(!parse_inotify_has_relevant(&noise));

        let mut mixed = noise;
        mixed.extend(make_inotify_event(0x0000_0100, b"obsidian.desktop"));
        assert!(parse_inotify_has_relevant(&mixed));

        let mut overflow = vec![0u8; 16];
        overflow[4..8].copy_from_slice(&0x0000_4000u32.to_ne_bytes());
        assert!(parse_inotify_has_relevant(&overflow));
    }
}
