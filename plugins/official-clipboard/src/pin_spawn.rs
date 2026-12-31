//! Detached `tomoyo-capture` Pin-to-Desktop launcher for historical clipboard items.

use std::path::{Path, PathBuf};
use std::process::Command;

fn locate_capture_bin() -> Result<PathBuf, String> {
    let bin_name = if cfg!(windows) { "tomoyo-capture.exe" } else { "tomoyo-capture" };
    if let Ok(exe) = std::env::current_exe()
        && let Some(dir) = exe.parent()
    {
        let sib = dir.join(bin_name);
        if sib.is_file() {
            return Ok(sib);
        }
        if let Some(p) = dir.parent() {
            let up = p.join(bin_name);
            if up.is_file() {
                return Ok(up);
            }
        }
    }
    if let Ok(path_var) = std::env::var("PATH") {
        for d in std::env::split_paths(&path_var) {
            let cand = d.join(bin_name);
            if cand.is_file() {
                return Ok(cand);
            }
        }
    }
    Err(format!("未找到 {bin_name}"))
}

fn spawn_detached(exe: &Path, args: &[String]) -> std::io::Result<std::process::Child> {
    let build_cmd = || {
        let mut cmd = Command::new(exe);
        cmd.args(args);
        cmd
    };
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        let mut cmd = build_cmd();
        cmd.creation_flags(0x0100_0000 | 0x0000_0200);
        cmd.spawn().or_else(|_| build_cmd().spawn())
    }
    #[cfg(target_os = "linux")]
    {
        use std::os::unix::process::CommandExt;
        let mut cmd = build_cmd();
        unsafe {
            cmd.pre_exec(|| { unsafe extern "C" { fn setsid() -> i32; } let _ = setsid(); Ok(()) });
        }
        cmd.spawn()
    }
    #[cfg(all(not(windows), not(target_os = "linux")))]
    {
        build_cmd().spawn()
    }
}

pub fn spawn_capture_pin(kind: &str, text: &str, path: &str) -> Result<(), String> {
    let exe = locate_capture_bin()?;
    let args = if kind == "image" && !path.trim().is_empty() && Path::new(path).is_file() {
        vec!["--pin".to_string(), path.to_string()]
    } else {
        let clean: String = text.trim().chars().take(4000).collect();
        if clean.is_empty() {
            return Err("没有可贴图的内容".into());
        }
        vec!["--pin-text".to_string(), clean]
    };
    let _ = spawn_detached(&exe, &args).map_err(|e| format!("启动贴图失败: {e}"))?;
    Ok(())
}
