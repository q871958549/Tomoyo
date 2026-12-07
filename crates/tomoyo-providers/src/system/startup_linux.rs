//! Linux XDG autostart directory enumerator and toggle (`~/.config/autostart`).

use super::{dedup_and_sort, parse_linux_desktop_autostart, StartupEntry, StartupSource};
use std::collections::HashSet;
use std::path::{Path, PathBuf};

pub fn resolve_user_startup_folder() -> String {
    std::env::var_os("XDG_CONFIG_HOME")
        .filter(|s| !s.is_empty())
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config")))
        .map(|b| b.join("autostart").to_string_lossy().into_owned())
        .unwrap_or_else(|| "~/.config/autostart".into())
}

pub fn resolve_common_startup_folder() -> String {
    "/etc/xdg/autostart".into()
}

pub fn enumerate_startup_entries() -> Vec<StartupEntry> {
    let mut seen_files = HashSet::new();
    let mut out = Vec::new();
    for (dir, src) in [
        (resolve_user_startup_folder(), StartupSource::LinuxUserAutostart),
        (resolve_common_startup_folder(), StartupSource::LinuxSystemAutostart),
    ] {
        let Ok(rd) = std::fs::read_dir(&dir) else { continue };
        for ent in rd.flatten() {
            let path = ent.path();
            if path.extension().and_then(|e| e.to_str()) != Some("desktop") {
                continue;
            }
            let fname = ent.file_name().to_string_lossy().into_owned();
            if !seen_files.insert(fname.to_lowercase()) {
                continue;
            }
            if let Ok(text) = std::fs::read_to_string(&path)
                && let Some(entry) =
                    parse_linux_desktop_autostart(&fname, &text, src, &path.to_string_lossy())
            {
                out.push(entry);
            }
        }
    }
    dedup_and_sort(&mut out);
    out
}

pub fn set_startup_item_enabled(_src: &str, name: &str, enable: bool) -> Result<(), String> {
    let user_dir = PathBuf::from(resolve_user_startup_folder());
    let _ = std::fs::create_dir_all(&user_dir);
    let dst = user_dir.join(name);
    let base = std::fs::read_to_string(&dst)
        .or_else(|_| std::fs::read_to_string(Path::new(&resolve_common_startup_folder()).join(name)))
        .unwrap_or_else(|_| format!("[Desktop Entry]\nType=Application\nName={name}\n"));
    let mut lines: Vec<String> = base
        .lines()
        .filter(|l| {
            let t = l.trim();
            !t.starts_with("X-GNOME-Autostart-enabled=") && !(enable && t.starts_with("Hidden="))
        })
        .map(ToString::to_string)
        .collect();
    lines.push(format!("X-GNOME-Autostart-enabled={enable}"));
    if enable {
        lines.push("Hidden=false".into());
    }
    std::fs::write(&dst, lines.join("\n") + "\n").map_err(|e| format!("写入失败: {e}"))
}
