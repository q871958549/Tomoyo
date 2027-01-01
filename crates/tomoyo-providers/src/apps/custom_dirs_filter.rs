//! Noise-filtering predicates for custom directory and Start Menu scanning.

use std::path::Path;

pub(super) fn file_ext_lower(path: &str) -> String {
    Path::new(path)
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_ascii_lowercase()
}

pub(super) fn is_noisy_dir(lower: &str) -> bool {
    matches!(
        lower,
        "node_modules"
            | ".git"
            | ".hg"
            | ".svn"
            | "__pycache__"
            | ".venv"
            | "venv"
            | "target"
            | ".next"
            | ".nuxt"
            | "dist"
            | "build"
            | "obj"
            | ".idea"
            | ".vscode"
            | ".cache"
            | "cache"
            | "temp"
            | "tmp"
            | "logs"
            | "$recycle.bin"
            | "system volume information"
            | "_uninstalled"
            | "locales"
            | "vcredist"
            | "redist"
    )
}

pub(super) fn is_noisy_file_ext(ext: &str) -> bool {
    matches!(
        ext,
        "dll" | "pdb" | "obj" | "o" | "lib" | "a" | "pyc" | "pyo" | "class" | "tmp" | "bak"
            | "log" | "lock" | "dat" | "pak" | "dmp" | "etl" | "idx" | "pack" | "map" | "ilk"
            | "exp" | "tlog" | "pch" | "suo" | "user" | "sys" | "mui" | "cat"
    )
}

pub(super) fn is_noisy_helper_exe(lower: &str) -> bool {
    const PREFIXES: [&str; 10] = [
        "unins", "setup", "install", "update", "crash", "vc_redist", "elevate", "helper",
        "reporter", "webview2",
    ];
    PREFIXES.iter().any(|p| lower.starts_with(p)) || lower.ends_with("_helper")
}

/// Word-boundary aware Start Menu noise filter: skips app uninstallers/docs/website links
/// without falsely dropping real utilities like `HiBit Uninstaller`, `Geek Uninstaller`,
/// `HelpDesk`, or `License Manager`.
pub(crate) fn is_noisy_shortcut(lower: &str) -> bool {
    let s = lower.trim();
    if s.contains("卸载") || s.contains("访问主页") || s.contains("release notes") || s.contains("readme") {
        return true;
    }
    let words: Vec<&str> = s
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .collect();
    if words.iter().any(|&w| matches!(w, "uninstall" | "documentation")) {
        return true;
    }
    matches!(
        words.last().copied(),
        Some("help" | "manual" | "manuals" | "documentation" | "website" | "license")
    )
}

#[cfg(test)]
mod tests {
    use super::super::scan_custom_extra_dirs;
    use super::*;
    use std::collections::HashSet;
    use std::fs;
    use tomoyo_core::AppsConfig;

    #[test]
    fn noise_filter_keeps_real_uninstaller_apps_and_drops_uninstall_links() {
        assert!(!is_noisy_shortcut("hibit uninstaller"));
        assert!(!is_noisy_shortcut("geek uninstaller"));
        assert!(!is_noisy_shortcut("revo uninstaller pro"));
        assert!(!is_noisy_shortcut("bcuninstaller"));
        assert!(!is_noisy_shortcut("helpdesk client"));
        assert!(!is_noisy_shortcut("license manager"));

        assert!(is_noisy_shortcut("uninstall node.js"));
        assert!(is_noisy_shortcut("xyplorer uninstall"));
        assert!(is_noisy_shortcut("卸载hibit uninstaller"));
        assert!(is_noisy_shortcut("卸载微信"));
        assert!(is_noisy_shortcut("7-zip help"));
        assert!(is_noisy_shortcut("git release notes"));
        assert!(is_noisy_shortcut("node.js documentation"));
    }

    #[test]
    fn bfs_scans_deep_nested_files_up_to_depth_ten_and_skips_noise_dirs() {
        let base = std::env::temp_dir().join(format!("tomoyo_deep_scan_{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        let deep = base.join("a").join("b").join("c").join("d").join("e").join("f").join("g");
        fs::create_dir_all(&deep).unwrap();
        let target_md = deep.join("禾晗IT运维手册.md");
        fs::write(&target_md, "# 运维手册").unwrap();
        fs::write(deep.join("ignored.dll"), b"bin").unwrap();

        let nm = base.join("node_modules").join("pkg");
        fs::create_dir_all(&nm).unwrap();
        fs::write(nm.join("noise.md"), "# noise").unwrap();

        let cfg = AppsConfig {
            extra_dirs: vec![base.to_string_lossy().into_owned()],
            auto_detect_desktop_organizers: false,
            extra_scan_depth: 10,
        };
        let mut seen = HashSet::new();
        let mut out = Vec::new();
        scan_custom_extra_dirs(&cfg, &mut seen, &mut out);

        assert!(out.iter().any(|e| e.name == "禾晗IT运维手册.md" && e.is_file));
        assert!(!out.iter().any(|e| e.name == "ignored.dll"));
        assert!(!out.iter().any(|e| e.name == "noise.md"));
        let _ = fs::remove_dir_all(&base);
    }
}
