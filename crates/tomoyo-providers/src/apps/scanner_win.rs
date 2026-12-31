//! Windows directory root enumeration, `.lnk` raw target resolution & COM apartment guard.

use super::organizers::detect_desktop_organizer_dirs;
use std::path::{Path, PathBuf};
use tomoyo_core::AppsConfig;

pub(super) struct ScanRoot {
    pub(super) path: PathBuf,
    pub(super) max_depth: usize,
    pub(super) allow_exe: bool,
    pub(super) allow_scripts: bool,
    pub(super) include_top_folders: bool,
    pub(super) filter_noise: bool,
    pub(super) label_prefix: &'static str,
}

pub(super) fn collect_dir_roots(apps_cfg: &AppsConfig) -> Vec<ScanRoot> {
    let mut roots: Vec<ScanRoot> = Vec::new();

    if let Some(desktop) = known_desktop_dir() {
        roots.push(ScanRoot {
            path: desktop, max_depth: 3, allow_exe: true, allow_scripts: true,
            include_top_folders: true, filter_noise: false, label_prefix: "桌面",
        });
    }
    if let Ok(userprofile) = std::env::var("USERPROFILE") {
        let fallback_desk = PathBuf::from(&userprofile).join("Desktop");
        if !roots.iter().any(|r| r.path == fallback_desk) {
            roots.push(ScanRoot {
                path: fallback_desk, max_depth: 3, allow_exe: true, allow_scripts: true,
                include_top_folders: true, filter_noise: false, label_prefix: "桌面",
            });
        }
    }
    if let Ok(public_dir) = std::env::var("PUBLIC") {
        roots.push(ScanRoot {
            path: PathBuf::from(public_dir).join("Desktop"), max_depth: 3, allow_exe: true,
            allow_scripts: true, include_top_folders: true, filter_noise: false, label_prefix: "公共桌面",
        });
    }

    if apps_cfg.auto_detect_desktop_organizers {
        for org_dir in detect_desktop_organizer_dirs() {
            roots.push(ScanRoot {
                path: org_dir, max_depth: 3, allow_exe: true, allow_scripts: true,
                include_top_folders: true, filter_noise: false, label_prefix: "桌面整理",
            });
        }
    }

    if let Ok(appdata) = std::env::var("APPDATA") {
        roots.push(ScanRoot {
            path: PathBuf::from(appdata).join("Microsoft").join("Windows").join("Start Menu"),
            max_depth: 5, allow_exe: true, allow_scripts: false,
            include_top_folders: false, filter_noise: true, label_prefix: "应用",
        });
    }
    if let Ok(progdata) = std::env::var("ProgramData") {
        roots.push(ScanRoot {
            path: PathBuf::from(progdata).join("Microsoft").join("Windows").join("Start Menu"),
            max_depth: 5, allow_exe: true, allow_scripts: false,
            include_top_folders: false, filter_noise: true, label_prefix: "应用",
        });
    }

    roots
}

/// Reads the `.lnk` target path header (`SLGP_RAWPATH`, zero disk/network resolve)
/// and returns `(alias_stem, lowercased_full_target_path)`.
#[cfg(windows)]
pub(super) fn resolve_lnk_target_info(lnk_path: &Path, shortcut_lower: &str) -> (Option<String>, Option<String>) {
    use windows::core::{Interface, PCWSTR};
    use windows::Win32::System::Com::{CoCreateInstance, IPersistFile, CLSCTX_INPROC_SERVER, STGM};
    use windows::Win32::UI::Shell::{IShellLinkW, ShellLink, SLGP_RAWPATH};

    let wide: Vec<u16> = lnk_path
        .to_string_lossy()
        .encode_utf16()
        .chain(std::iter::once(0))
        .collect();

    unsafe {
        let Ok(link): windows::core::Result<IShellLinkW> =
            CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER)
        else {
            return (None, None);
        };
        let Ok(persist): windows::core::Result<IPersistFile> = link.cast() else {
            return (None, None);
        };
        if persist.Load(PCWSTR(wide.as_ptr()), STGM(0)).is_err() {
            return (None, None);
        }

        let mut target_buf = [0u16; 260];
        if link
            .GetPath(&mut target_buf, std::ptr::null_mut(), SLGP_RAWPATH.0 as u32)
            .is_err()
        {
            return (None, None);
        }
        let len = target_buf.iter().position(|&c| c == 0).unwrap_or(target_buf.len());
        let target_str = String::from_utf16_lossy(&target_buf[..len]).trim().to_string();
        if target_str.is_empty() {
            return (None, None);
        }
        let stem = Path::new(&target_str)
            .file_stem()
            .and_then(|s| s.to_str())
            .map(str::trim)
            .unwrap_or("");
        let alias = if stem.is_empty() || stem.to_lowercase() == shortcut_lower {
            None
        } else {
            Some(stem.to_string())
        };
        (alias, Some(target_str.to_lowercase()))
    }
}

#[cfg(all(not(windows), not(target_os = "linux")))]
pub(super) fn resolve_lnk_target_info(_lnk_path: &Path, _shortcut_lower: &str) -> (Option<String>, Option<String>) {
    (None, None)
}

#[cfg(windows)]
fn known_desktop_dir() -> Option<PathBuf> {
    use windows::Win32::System::Com::CoTaskMemFree;
    use windows::Win32::UI::Shell::{FOLDERID_Desktop, SHGetKnownFolderPath, KF_FLAG_DEFAULT};

    unsafe {
        let pwstr = SHGetKnownFolderPath(&FOLDERID_Desktop, KF_FLAG_DEFAULT, None).ok()?;
        let s = pwstr.to_string().ok();
        CoTaskMemFree(Some(pwstr.0 as *const std::ffi::c_void));
        s.map(PathBuf::from).filter(|p| p.is_dir())
    }
}

#[cfg(all(not(windows), not(target_os = "linux")))]
fn known_desktop_dir() -> Option<PathBuf> {
    None
}

#[cfg(windows)]
pub(super) struct ComApartmentGuard(bool);

#[cfg(windows)]
impl ComApartmentGuard {
    pub(super) fn init() -> Self {
        use windows::Win32::System::Com::{CoInitializeEx, COINIT_APARTMENTTHREADED};
        let hr = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
        Self(hr.is_ok())
    }
}

#[cfg(windows)]
impl Drop for ComApartmentGuard {
    fn drop(&mut self) {
        if self.0 {
            unsafe {
                windows::Win32::System::Com::CoUninitialize();
            }
        }
    }
}

#[cfg(all(not(windows), not(target_os = "linux")))]
pub(super) struct ComApartmentGuard;
#[cfg(all(not(windows), not(target_os = "linux")))]
impl ComApartmentGuard {
    pub(super) fn init() -> Self {
        Self
    }
}
