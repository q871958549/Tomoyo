//! Zero-UAC per-user open-source screen font downloader and live OS hot-installer.
//! Installs curated SIL OFL CJK fonts (`LXGW WenKai Screen`, `LXGW WenKai Mono Screen`, `Noto Sans SC`)
//! into `%LOCALAPPDATA%\Microsoft\Windows\Fonts` (or `~/.local/share/fonts/tomoyo` on Linux).

use serde::Serialize;
use std::io::Read;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Copy)]
pub struct FontDownloadSpec {
    pub preset_id: &'static str,
    pub file_name: &'static str,
    pub family: &'static str,
    pub reg_value_name: &'static str,
    pub min_bytes: u64,
    pub max_bytes: u64,
    pub urls: &'static [&'static str],
}

#[derive(Debug, Clone, Serialize)]
pub struct FontInstallOutcome {
    pub preset_id: String,
    pub family: String,
    pub file_path: String,
}

const FONT_SPECS: &[FontDownloadSpec] = &[
    FontDownloadSpec {
        preset_id: "wenkai",
        file_name: "LXGWWenKaiScreen.ttf",
        family: "LXGW WenKai Screen",
        reg_value_name: "LXGW WenKai Screen (TrueType)",
        min_bytes: 15_000_000,
        max_bytes: 40_000_000,
        urls: &[
            "https://ghfast.top/https://github.com/lxgw/LxgwWenKai-Screen/releases/download/v1.530/LXGWWenKaiScreen.ttf",
            "https://gh-proxy.com/https://github.com/lxgw/LxgwWenKai-Screen/releases/download/v1.530/LXGWWenKaiScreen.ttf",
            "https://github.com/lxgw/LxgwWenKai-Screen/releases/download/v1.530/LXGWWenKaiScreen.ttf",
        ],
    },
    FontDownloadSpec {
        preset_id: "geek",
        file_name: "LXGWWenKaiMonoScreen.ttf",
        family: "LXGW WenKai Mono Screen",
        reg_value_name: "LXGW WenKai Mono Screen (TrueType)",
        min_bytes: 15_000_000,
        max_bytes: 40_000_000,
        urls: &[
            "https://ghfast.top/https://github.com/lxgw/LxgwWenKai-Screen/releases/download/v1.530/LXGWWenKaiMonoScreen.ttf",
            "https://gh-proxy.com/https://github.com/lxgw/LxgwWenKai-Screen/releases/download/v1.530/LXGWWenKaiMonoScreen.ttf",
            "https://github.com/lxgw/LxgwWenKai-Screen/releases/download/v1.530/LXGWWenKaiMonoScreen.ttf",
        ],
    },
    FontDownloadSpec {
        preset_id: "modern",
        file_name: "NotoSansSC-VF.ttf",
        family: "Noto Sans SC",
        reg_value_name: "Noto Sans SC (TrueType)",
        min_bytes: 10_000_000,
        max_bytes: 30_000_000,
        urls: &[
            "https://ghfast.top/https://raw.githubusercontent.com/notofonts/noto-cjk/main/Sans/Variable/TTF/Subset/NotoSansSC-VF.ttf",
            "https://gh-proxy.com/https://raw.githubusercontent.com/notofonts/noto-cjk/main/Sans/Variable/TTF/Subset/NotoSansSC-VF.ttf",
            "https://raw.githubusercontent.com/notofonts/noto-cjk/main/Sans/Variable/TTF/Subset/NotoSansSC-VF.ttf",
        ],
    },
];

pub fn lookup_font_download_spec(preset_id: &str) -> Option<&'static FontDownloadSpec> {
    FONT_SPECS.iter().find(|s| s.preset_id.eq_ignore_ascii_case(preset_id.trim()))
}

pub fn is_valid_sfnt_magic(header: &[u8]) -> bool {
    header.len() >= 4
        && matches!(
            &header[..4],
            [0x00, 0x01, 0x00, 0x00] | b"OTTO" | b"true" | b"ttcf"
        )
}

pub fn per_user_fonts_dir() -> Result<PathBuf, String> {
    #[cfg(windows)]
    {
        let local = std::env::var_os("LOCALAPPDATA")
            .ok_or_else(|| "缺少 LOCALAPPDATA 环境变量".to_string())?;
        Ok(PathBuf::from(local).join("Microsoft").join("Windows").join("Fonts"))
    }
    #[cfg(not(windows))]
    {
        if let Some(xdg) = std::env::var_os("XDG_DATA_HOME").filter(|v| !v.is_empty()) {
            return Ok(PathBuf::from(xdg).join("fonts").join("tomoyo"));
        }
        let home = std::env::var_os("HOME").ok_or_else(|| "Missing HOME env".to_string())?;
        Ok(PathBuf::from(home).join(".local").join("share").join("fonts").join("tomoyo"))
    }
}

fn verify_font_file(path: &Path, min_bytes: u64) -> Result<(), String> {
    let meta = std::fs::metadata(path).map_err(|e| format!("读取下载字体失败: {e}"))?;
    if meta.len() < min_bytes {
        return Err(format!("字体文件体积异常 ({} B < {min_bytes} B)", meta.len()));
    }
    let mut f = std::fs::File::open(path).map_err(|e| format!("打开字体失败: {e}"))?;
    let mut hdr = [0u8; 4];
    f.read_exact(&mut hdr).map_err(|e| format!("读取字体头失败: {e}"))?;
    if !is_valid_sfnt_magic(&hdr) {
        return Err("下载内容非有效 TrueType / OpenType 字体文件".into());
    }
    Ok(())
}

/// Downloads, validates, registers for the current user (zero UAC), and broadcasts hot font change.
pub fn install_font_preset<F>(preset_id: &str, mut on_progress: F) -> Result<FontInstallOutcome, String>
where
    F: FnMut(u8, &str, &str),
{
    let spec = lookup_font_download_spec(preset_id)
        .ok_or_else(|| format!("字体方案「{preset_id}」无需或不支持自动下载"))?;
    let dir = per_user_fonts_dir()?;
    std::fs::create_dir_all(&dir).map_err(|e| format!("创建用户字体目录失败: {e}"))?;

    let final_path = dir.join(spec.file_name);
    if verify_font_file(&final_path, spec.min_bytes).is_ok() {
        on_progress(96, "registering", &format!("检测到已下载文件，正在直接注册「{}」…", spec.family));
        register_per_user_font(&final_path, spec.reg_value_name)?;
        crate::fonts::invalidate_installed_fonts_cache();
        #[cfg(windows)]
        crate::dwrite::refresh_system_font_collection();
        on_progress(100, "done", &format!("已安装并启用「{}」", spec.family));
        return Ok(FontInstallOutcome {
            preset_id: spec.preset_id.to_string(),
            family: spec.family.to_string(),
            file_path: final_path.to_string_lossy().into_owned(),
        });
    }
    let tmp_path = dir.join(format!("{}.tmp", spec.file_name));
    let _ = std::fs::remove_file(&tmp_path);

    let mut errs = Vec::new();
    let mut downloaded_ok = false;
    let total_mirrors = spec.urls.len();
    for (idx, &url) in spec.urls.iter().enumerate() {
        on_progress(1, "connecting", &format!("正在连接镜像源 ({}/{total_mirrors})…", idx + 1));
        let res = crate::http::http_download_to_file_with_progress(
            url,
            &tmp_path,
            120_000,
            spec.max_bytes,
            |dl, total| {
                let pct = total
                    .filter(|&t| t > 0)
                    .map(|t| ((dl.saturating_mul(94)) / t).clamp(2, 95) as u8)
                    .unwrap_or(15);
                let mb = dl as f64 / (1024.0 * 1024.0);
                let msg = match total {
                    Some(t) if t > 0 => format!("正在下载 {} ({:.1} / {:.1} MB)…", spec.family, mb, t as f64 / (1024.0 * 1024.0)),
                    _ => format!("正在下载 {} ({:.1} MB)…", spec.family, mb),
                };
                on_progress(pct, "downloading", &msg);
            },
        );
        match res.and_then(|_| verify_font_file(&tmp_path, spec.min_bytes)) {
            Ok(()) => {
                downloaded_ok = true;
                break;
            }
            Err(e) => {
                let _ = std::fs::remove_file(&tmp_path);
                errs.push(e);
            }
        }
    }
    if !downloaded_ok {
        return Err(errs.into_iter().next().unwrap_or_else(|| "全部下载源均失败".into()));
    }

    on_progress(96, "registering", &format!("正在免重启注册「{}」…", spec.family));
    if let Err(rename_err) = std::fs::rename(&tmp_path, &final_path) {
        if let Err(copy_err) = std::fs::copy(&tmp_path, &final_path) {
            let _ = std::fs::remove_file(&tmp_path);
            return Err(format!("落盘字体失败: {rename_err}; {copy_err}"));
        }
        let _ = std::fs::remove_file(&tmp_path);
    }

    register_per_user_font(&final_path, spec.reg_value_name)?;
    crate::fonts::invalidate_installed_fonts_cache();
    #[cfg(windows)]
    crate::dwrite::refresh_system_font_collection();

    on_progress(100, "done", &format!("已安装并启用「{}」", spec.family));
    Ok(FontInstallOutcome {
        preset_id: spec.preset_id.to_string(),
        family: spec.family.to_string(),
        file_path: final_path.to_string_lossy().into_owned(),
    })
}

fn register_per_user_font(path: &Path, reg_value_name: &str) -> Result<(), String> {
    #[cfg(windows)]
    {
        use windows::core::{w, PCWSTR};
        use windows::Win32::Graphics::Gdi::AddFontResourceW;
        use windows::Win32::System::Registry::{
            RegCloseKey, RegCreateKeyExW, RegSetValueExW, HKEY, HKEY_CURRENT_USER, KEY_SET_VALUE,
            REG_OPTION_NON_VOLATILE, REG_SZ,
        };
        use windows::Win32::UI::WindowsAndMessaging::{
            SendMessageTimeoutW, HWND_BROADCAST, SMTO_ABORTIFHUNG, WM_FONTCHANGE,
        };

        let to_wide = |s: &str| -> Vec<u16> { s.encode_utf16().chain(std::iter::once(0)).collect() };
        let path_str = path.to_string_lossy();
        let path_w = to_wide(&path_str);
        let name_w = to_wide(reg_value_name);

        let mut hkey = HKEY::default();
        unsafe {
            RegCreateKeyExW(
                HKEY_CURRENT_USER,
                w!("Software\\Microsoft\\Windows NT\\CurrentVersion\\Fonts"),
                Some(0),
                None,
                REG_OPTION_NON_VOLATILE,
                KEY_SET_VALUE,
                None,
                &mut hkey,
                None,
            )
            .ok()
            .map_err(|e| format!("打开用户字体注册表失败: {e}"))?;

            let bytes = std::slice::from_raw_parts(path_w.as_ptr() as *const u8, path_w.len() * 2);
            let set_res = RegSetValueExW(hkey, PCWSTR(name_w.as_ptr()), Some(0), REG_SZ, Some(bytes))
                .ok()
                .map_err(|e| format!("写入用户字体注册表失败: {e}"));
            let _ = RegCloseKey(hkey);
            set_res?;

            let added = AddFontResourceW(PCWSTR(path_w.as_ptr()));
            if added <= 0 {
                return Err("AddFontResourceW 注册系统字体失败".into());
            }
            let _ = SendMessageTimeoutW(
                HWND_BROADCAST,
                WM_FONTCHANGE,
                windows::Win32::Foundation::WPARAM(0),
                windows::Win32::Foundation::LPARAM(0),
                SMTO_ABORTIFHUNG,
                1000,
                None,
            );
        }
        Ok(())
    }
    #[cfg(not(windows))]
    {
        let _ = (path, reg_value_name);
        let _ = std::process::Command::new("fc-cache").arg("-f").status();
        sync_user_installed_fonts();
        Ok(())
    }
}

/// Makes fonts in the per-user Tomoyo font dir visible to this already-running process at once.
/// Fontconfig loads its config only once per process, so a long-lived host would otherwise
/// keep reporting a freshly installed font as missing until restart.
pub fn sync_user_installed_fonts() {
    #[cfg(target_os = "linux")]
    {
        use std::collections::HashSet;
        use std::sync::Mutex;
        static ADDED: Mutex<Option<HashSet<PathBuf>>> = Mutex::new(None);
        if let Ok(dir) = per_user_fonts_dir()
            && let Ok(rd) = std::fs::read_dir(&dir)
            && let Ok(mut guard) = ADDED.lock()
        {
            let added = guard.get_or_insert_with(HashSet::new);
            for p in rd.flatten().map(|e| e.path()) {
                let is_font = p
                    .extension()
                    .and_then(|e| e.to_str())
                    .is_some_and(|e| matches!(e.to_ascii_lowercase().as_str(), "ttf" | "otf" | "ttc"));
                if is_font && !added.contains(&p) && crate::linux_sys::fc_add_font(&p) {
                    added.insert(p);
                }
            }
        }
    }
    crate::fonts::invalidate_installed_fonts_cache();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validates_font_specs_and_sfnt_magic() {
        assert_eq!(lookup_font_download_spec("wenkai").map(|s| s.family), Some("LXGW WenKai Screen"));
        assert_eq!(lookup_font_download_spec("geek").map(|s| s.family), Some("LXGW WenKai Mono Screen"));
        assert_eq!(lookup_font_download_spec("modern").map(|s| s.family), Some("Noto Sans SC"));
        assert!(lookup_font_download_spec("native").is_none());
        assert!(lookup_font_download_spec("unknown").is_none());

        assert!(is_valid_sfnt_magic(&[0x00, 0x01, 0x00, 0x00]));
        assert!(is_valid_sfnt_magic(b"OTTO"));
        assert!(is_valid_sfnt_magic(b"true"));
        assert!(is_valid_sfnt_magic(b"ttcf"));
        assert!(!is_valid_sfnt_magic(b"<!DO"));
        assert!(!is_valid_sfnt_magic(b"PK\x03"));
    }

    /// Regression: multilingual fonts list their localized name at fontconfig index 0
    /// (e.g. "霞鹜文楷 屏幕阅读版"); the Latin family used by presets must still be reported.
    #[cfg(target_os = "linux")]
    #[test]
    fn fontconfig_listing_includes_secondary_family_names() {
        let Ok(out) = std::process::Command::new("fc-list").args([":", "family"]).output() else {
            return;
        };
        let listed = crate::linux_sys::fc_list_font_families();
        let text = String::from_utf8_lossy(&out.stdout);
        for line in text.lines().filter(|l| l.contains(',')).take(20) {
            for name in line.split(',').map(str::trim).filter(|n| !n.is_empty()) {
                assert!(listed.iter().any(|f| f == name), "fontconfig family `{name}` missing from listing");
            }
        }
    }
}
