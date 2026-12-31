#[cfg(not(target_os = "linux"))]
use super::is_noisy_shortcut;
#[cfg(not(target_os = "linux"))]
use super::scanner_win::{
    collect_dir_roots, resolve_lnk_target_info, ComApartmentGuard, ScanRoot,
};
#[cfg(not(target_os = "linux"))]
use std::collections::HashSet;
use std::path::PathBuf;
#[cfg(not(target_os = "linux"))]
use std::path::Path;
use tomoyo_core::AppsConfig;

#[derive(Debug, Clone)]
pub(super) struct ScannedApp {
    pub id: String,
    pub name: String,
    pub path: String,
    pub launch_args: Option<String>,
    pub subtitle: String,
    pub is_uwp: bool,
    pub is_folder: bool,
    pub is_file: bool,
    pub alias_text: Option<String>,
}

pub(super) fn app_watch_paths(apps_cfg: &AppsConfig) -> Vec<PathBuf> {
    #[cfg(target_os = "linux")]
    {
        super::linux::linux_app_watch_paths(apps_cfg)
    }
    #[cfg(not(target_os = "linux"))]
    {
        let mut dirs: Vec<PathBuf> = collect_dir_roots(apps_cfg)
            .into_iter()
            .map(|r| r.path)
            .filter(|p| p.is_dir())
            .collect();
        for raw in &apps_cfg.extra_dirs {
            let trimmed = raw.trim();
            if !trimmed.is_empty() {
                let pb = PathBuf::from(trimmed);
                if pb.is_dir() && !dirs.iter().any(|d| d == &pb) {
                    dirs.push(pb);
                }
            }
        }
        dirs
    }
}

#[cfg(not(target_os = "linux"))]
pub(super) fn scan_dir_roots(
    apps_cfg: &AppsConfig,
    seen: &mut HashSet<String>,
    seen_targets: &mut HashSet<String>,
    out: &mut Vec<ScannedApp>,
) {
    let _com = ComApartmentGuard::init();
    let roots = collect_dir_roots(apps_cfg);
    let mut visited_dirs: HashSet<String> = HashSet::new();
    for root in roots {
        scan_dir_recursive(&root, &root.path, 0, &mut visited_dirs, seen, seen_targets, out);
    }
}

#[cfg(not(target_os = "linux"))]
fn scan_dir_recursive(
    cfg: &ScanRoot,
    dir: &Path,
    depth: usize,
    visited_dirs: &mut HashSet<String>,
    seen: &mut HashSet<String>,
    seen_targets: &mut HashSet<String>,
    out: &mut Vec<ScannedApp>,
) {
    if depth > cfg.max_depth || out.len() >= 2500 {
        return;
    }
    let dir_key = dir.to_string_lossy().to_lowercase();
    if !visited_dirs.insert(dir_key) {
        return;
    }

    let Ok(rd) = std::fs::read_dir(dir) else {
        return;
    };

    for entry in rd.flatten() {
        let path = entry.path();
        if path.is_dir() {
            let Some(dir_name) = path.file_name().and_then(|n| n.to_str()) else {
                continue;
            };
            let dir_lower = dir_name.to_ascii_lowercase();
            if dir_name.starts_with('.') || dir_name.starts_with('$') || is_skipped_subdir(&dir_lower) {
                continue;
            }
            if cfg.include_top_folders && depth == 0 {
                let full = path.to_string_lossy().into_owned();
                let dedup = format!("dir:{}", full.to_lowercase());
                if seen.insert(dedup) {
                    out.push(ScannedApp {
                        id: format!("dir:{}", full.to_lowercase()),
                        name: dir_name.to_string(),
                        path: full,
                        launch_args: None,
                        subtitle: format!("{} · 文件夹", cfg.label_prefix),
                        is_uwp: false,
                        is_folder: true,
                        is_file: false,
                        alias_text: None,
                    });
                }
            }
            scan_dir_recursive(cfg, &path, depth + 1, visited_dirs, seen, seen_targets, out);
            continue;
        }

        let Some(ext) = path.extension().and_then(|e| e.to_str()) else {
            continue;
        };
        let is_lnk = ext.eq_ignore_ascii_case("lnk");
        let is_exe = ext.eq_ignore_ascii_case("exe");
        let is_appref = ext.eq_ignore_ascii_case("appref-ms");
        let is_script = matches!(
            ext.to_ascii_lowercase().as_str(),
            "bat" | "cmd" | "ps1" | "msc" | "url"
        );
        if !(is_lnk || is_appref || (cfg.allow_exe && is_exe) || (cfg.allow_scripts && is_script)) {
            continue;
        }

        let Some(stem) = path.file_stem().and_then(|s| s.to_str()) else {
            continue;
        };
        let lower_name = stem.to_lowercase();
        if (cfg.filter_noise && is_noisy_shortcut(&lower_name))
            || (is_exe && is_noisy_portable_exe(&lower_name))
        {
            continue;
        }
        if !seen.insert(lower_name.clone()) {
            continue;
        }

        let (alias_text, target_lower) = if is_lnk {
            resolve_lnk_target_info(&path, &lower_name)
        } else {
            (None, is_exe.then(|| path.to_string_lossy().to_lowercase()))
        };
        if let Some(t) = target_lower {
            seen_targets.insert(t);
        }

        let full = path.to_string_lossy().into_owned();
        let subtitle = path
            .parent()
            .and_then(|p| p.file_name())
            .map(|f| format!("{} · {}", cfg.label_prefix, f.to_string_lossy()))
            .unwrap_or_else(|| cfg.label_prefix.to_string());

        out.push(ScannedApp {
            id: format!("app:{}", full.to_lowercase()),
            name: stem.to_string(),
            path: full,
            launch_args: None,
            subtitle,
            is_uwp: false,
            is_folder: false,
            is_file: false,
            alias_text,
        });
    }
}

#[cfg(not(target_os = "linux"))]
fn is_skipped_subdir(lower_name: &str) -> bool {
    matches!(
        lower_name,
        "node_modules"
            | ".git"
            | ".hg"
            | ".svn"
            | "__pycache__"
            | "cache"
            | "temp"
            | "tmp"
            | "logs"
            | "_uninstalled"
            | "locales"
            | "resources"
            | "vcredist"
            | "redist"
    )
}

#[cfg(not(target_os = "linux"))]
fn is_noisy_portable_exe(lower: &str) -> bool {
    const PREFIXES: [&str; 10] = [
        "unins",
        "setup",
        "install",
        "update",
        "crash",
        "vc_redist",
        "elevate",
        "helper",
        "reporter",
        "webview2",
    ];
    PREFIXES.iter().any(|p| lower.starts_with(p)) || lower.ends_with("_helper")
}

