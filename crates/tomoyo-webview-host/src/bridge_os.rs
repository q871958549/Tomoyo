//! Native Win32 bridge helpers (parent reload notification, ShellExecuteW, Unicode clipboard write).

#[cfg(windows)]
pub const WM_APP_CONFIG_SAVED: u32 = 0x8000 + 20;

#[cfg(windows)]
pub fn notify_parent_mode(raw_hwnd: isize, mode: usize) {
    use std::ffi::c_void;
    use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
    use windows::Win32::UI::WindowsAndMessaging::PostMessageW;

    if raw_hwnd != 0 {
        unsafe {
            let _ = PostMessageW(
                Some(HWND(raw_hwnd as *mut c_void)),
                WM_APP_CONFIG_SAVED,
                WPARAM(mode),
                LPARAM(0),
            );
        }
    }
}

#[cfg(target_os = "linux")]
pub fn notify_parent_mode(raw_hwnd: isize, mode: usize) {
    use std::io::Write;
    use std::os::unix::net::UnixStream;
    let sock = std::env::var_os("XDG_RUNTIME_DIR")
        .map(std::path::PathBuf::from)
        .filter(|p| p.is_dir())
        .unwrap_or_else(std::env::temp_dir)
        .join("tomoyo-ipc.sock");
    if let Ok(mut s) = UnixStream::connect(&sock)
        && s.write_all(format!("reload:{mode}\n").as_bytes()).is_ok()
    {
        return;
    }
    if raw_hwnd > 0 && matches!(mode, 0 | 1) {
        unsafe extern "C" {
            fn kill(pid: i32, sig: i32) -> i32;
        }
        const SIGUSR1: i32 = 10;
        unsafe { let _ = kill(raw_hwnd as i32, SIGUSR1); }
    }
}

#[cfg(not(any(windows, target_os = "linux")))]
pub fn notify_parent_mode(_raw_hwnd: isize, _mode: usize) {}

#[cfg(windows)]
pub fn shell_open(target: &str) {
    use windows::core::{w, PCWSTR};
    use windows::Win32::UI::Shell::ShellExecuteW;
    use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;

    if std::path::Path::new(target).is_dir()
        && let Some((fm_exe, fm_arg)) = tomoyo_core::resolve_open_folder_command(target)
    {
        let exe_w: Vec<u16> = fm_exe.encode_utf16().chain(std::iter::once(0)).collect();
        let arg_w: Vec<u16> = fm_arg.encode_utf16().chain(std::iter::once(0)).collect();
        unsafe {
            let _ = ShellExecuteW(
                None,
                w!("open"),
                PCWSTR(exe_w.as_ptr()),
                PCWSTR(arg_w.as_ptr()),
                PCWSTR::null(),
                SW_SHOWNORMAL,
            );
        }
        return;
    }

    let wide: Vec<u16> = target.encode_utf16().chain(std::iter::once(0)).collect();
    unsafe {
        let _ = ShellExecuteW(
            None,
            w!("open"),
            PCWSTR(wide.as_ptr()),
            PCWSTR::null(),
            PCWSTR::null(),
            SW_SHOWNORMAL,
        );
    }
}

#[cfg(target_os = "linux")]
pub fn shell_open(target: &str) {
    let _ = tomoyo_core::linux_launch::spawn_isolated(
        "xdg-open",
        &[target.to_string()],
        None,
        Some("xdg-open"),
    );
}

#[cfg(not(any(windows, target_os = "linux")))]
pub fn shell_open(_target: &str) {}

pub fn set_clipboard_text(text: &str) {
    let _ = crate::result_actions::copy(text, None);
}

pub fn spawn_settings_center(target: &str, notify_hwnd: Option<isize>) {
    #[cfg(windows)]
    if crate::single_instance::try_focus_existing_settings(target) {
        return;
    }
    let Ok(exe) = std::env::current_exe() else { return };
    let cfg = tomoyo_core::TomoyoConfig::load_or_create();
    let mut cmd = std::process::Command::new(exe);
    cmd.args(["--settings", "--theme", &cfg.theme, "--query", target]);
    if cfg.theme.eq_ignore_ascii_case("light") {
        cmd.arg("--light");
    }
    if let Some(hwnd) = notify_hwnd {
        cmd.args(["--notify-hwnd", &hwnd.to_string()]);
    }
    let _ = cmd.spawn();
}

/// Enumerates curated privacy/remote-desktop apps + currently running desktop processes
/// for Settings Center searchable comboboxes.
pub fn enumerate_running_app_exes() -> Vec<String> {
    let mut set = std::collections::BTreeSet::new();
    for preset in [
        "keepass.exe",
        "keepassxc.exe",
        "bitwarden.exe",
        "1password.exe",
        "enpass.exe",
        "lastpass.exe",
        "mstsc.exe",
        "todesk.exe",
        "anydesk.exe",
        "wechat.exe",
        "qq.exe",
        "chrome.exe",
        "msedge.exe",
        "firefox.exe",
        "code.exe",
    ] {
        set.insert(preset.to_string());
    }
    #[cfg(windows)]
    {
        use windows::Win32::Foundation::CloseHandle;
        use windows::Win32::System::Diagnostics::ToolHelp::{
            CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W,
            TH32CS_SNAPPROCESS,
        };
        unsafe {
            if let Ok(snap) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) {
                let mut pe = PROCESSENTRY32W {
                    dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32,
                    ..Default::default()
                };
                if Process32FirstW(snap, &mut pe).is_ok() {
                    loop {
                        let len = pe.szExeFile.iter().position(|&c| c == 0).unwrap_or(pe.szExeFile.len());
                        let name = String::from_utf16_lossy(&pe.szExeFile[..len]).to_ascii_lowercase();
                        if name.ends_with(".exe")
                            && !matches!(name.as_str(), "svchost.exe" | "conhost.exe" | "csrss.exe" | "smss.exe" | "services.exe" | "lsass.exe" | "dwm.exe" | "tomoyo.exe" | "tomoyo-webview-host.exe")
                        {
                            set.insert(name);
                        }
                        if Process32NextW(snap, &mut pe).is_err() {
                            break;
                        }
                    }
                }
                let _ = CloseHandle(snap);
            }
        }
    }
    #[cfg(target_os = "linux")]
    {
        for preset in [
            "keepassxc", "bitwarden", "1password", "enpass", "rustdesk", "remmina",
            "firefox", "chromium", "google-chrome", "code", "wechat", "qq",
        ] {
            set.insert(preset.to_string());
        }
        if let Ok(rd) = std::fs::read_dir("/proc") {
            for ent in rd.flatten() {
                let name = ent.file_name();
                if !name.to_string_lossy().bytes().all(|b| b.is_ascii_digit()) {
                    continue;
                }
                if let Ok(comm) = std::fs::read_to_string(ent.path().join("comm")) {
                    let c = comm.trim().to_ascii_lowercase();
                    if !c.is_empty() && !matches!(c.as_str(), "tomoyo" | "tomoyo-webview-host" | "systemd" | "kworker" | "dbus-daemon") {
                        set.insert(c);
                    }
                }
            }
        }
    }
    set.into_iter().take(120).collect()
}

pub fn open_wayland_shortcut_config_reply() -> String {
    #[cfg(target_os = "linux")]
    let mode = {
        use std::io::{BufRead, BufReader, Write};
        use std::os::unix::net::UnixStream;
        let sock = std::env::var_os("XDG_RUNTIME_DIR")
            .map(std::path::PathBuf::from)
            .filter(|p| p.is_dir())
            .unwrap_or_else(std::env::temp_dir)
            .join("tomoyo-ipc.sock");
        UnixStream::connect(&sock)
            .ok()
            .and_then(|mut s| {
                let _ = s.set_read_timeout(Some(std::time::Duration::from_millis(1800)));
                s.write_all(b"portal_configure\n").ok()?;
                let mut line = String::new();
                BufReader::new(s).read_line(&mut line).ok()?;
                Some(line.trim().to_string())
            })
            .unwrap_or_else(|| "unsupported".into())
    };
    #[cfg(not(target_os = "linux"))]
    let mode = "unsupported".to_string();
    let (ok, msg) = match mode.as_str() {
        "portal" => (true, "已拉起 Wayland GlobalShortcuts 系统快捷键配置面板"),
        "system_settings" => (true, "已打开桌面系统快捷键设置"),
        _ => (false, "当前环境不支持一键拉起，请在系统设置中手动配置快捷键"),
    };
    serde_json::json!({
        "event": "wayland_shortcut_config_opened",
        "ok": ok,
        "mode": mode,
        "message": msg,
    })
    .to_string()
}
