//! Opt-in isolated `--input-assist` helper supervisor & dispatcher.
//! Zero hooks, threads, or child processes exist unless explicitly enabled in `config.toml`.

#[cfg(target_os = "linux")]
mod linux_worker;
#[cfg(windows)]
mod win_worker;

use std::process::{Child, Command, Stdio};
use std::time::SystemTime;
use tomoyo_core::{snippets_file_path, TomoyoConfig};

#[derive(Default)]
pub struct InputAssistSupervisor {
    child: Option<Child>,
    fingerprint: String,
}

impl InputAssistSupervisor {
    pub fn sync(&mut self, cfg: &TomoyoConfig) {
        let active = cfg
            .input_assist
            .is_active(cfg!(target_os = "linux"), cfg.super_panel.enabled);
        if !active {
            self.shutdown();
            return;
        }
        let mtime = std::fs::metadata(snippets_file_path())
            .and_then(|m| m.modified())
            .ok()
            .and_then(|t| t.duration_since(SystemTime::UNIX_EPOCH).ok())
            .map_or(0, |d| d.as_secs());
        let fp = format!(
            "{}|{}|{}|{}|{}|{}|{}|{}",
            cfg.input_assist.snippet_auto_expand,
            cfg.input_assist.trigger_prefix,
            cfg.input_assist.linux_mouse_super_panel,
            cfg.super_panel.enabled,
            cfg.super_panel.trigger_mode,
            cfg.super_panel.hold_ms,
            cfg.suspend_hotkeys_in_fullscreen,
            mtime
        );
        if let Some(ch) = self.child.as_mut()
            && let Ok(None) = ch.try_wait()
            && self.fingerprint == fp
        {
            return;
        }
        self.shutdown();
        let Ok(exe) = std::env::current_exe() else {
            return;
        };
        let pid = std::process::id().to_string();
        let mut cmd = Command::new(exe);
        cmd.args(["--input-assist", "--parent-pid", &pid])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            cmd.creation_flags(0x0800_0000);
        }
        match cmd.spawn() {
            Ok(child) => {
                tracing::info!(pid = child.id(), "Spawned opt-in input-assist helper");
                self.child = Some(child);
                self.fingerprint = fp;
            }
            Err(e) => {
                tracing::warn!(error = %e, "Failed to spawn opt-in input-assist helper");
            }
        }
    }

    pub fn shutdown(&mut self) {
        if let Some(mut ch) = self.child.take() {
            let _ = ch.kill();
            let _ = ch.wait();
        }
        self.fingerprint.clear();
    }
}

impl Drop for InputAssistSupervisor {
    fn drop(&mut self) {
        self.shutdown();
    }
}

pub fn run_worker(parent_pid: u32) -> i32 {
    let cfg = TomoyoConfig::load_or_create();
    if !cfg
        .input_assist
        .is_active(cfg!(target_os = "linux"), cfg.super_panel.enabled)
    {
        return 0;
    }
    #[cfg(target_os = "linux")]
    {
        linux_worker::run(parent_pid, &cfg)
    }
    #[cfg(windows)]
    {
        win_worker::run(parent_pid, &cfg)
    }
    #[cfg(not(any(target_os = "linux", windows)))]
    {
        let _ = parent_pid;
        0
    }
}

#[cfg(unix)]
pub(super) fn is_parent_alive(parent_pid: u32) -> bool {
    if parent_pid == 0 {
        return true;
    }
    unsafe extern "C" {
        fn kill(pid: i32, sig: i32) -> i32;
    }
    unsafe { kill(parent_pid as i32, 0) == 0 }
}

#[cfg(windows)]
pub(super) fn is_parent_alive(parent_pid: u32) -> bool {
    if parent_pid == 0 {
        return true;
    }
    use windows::Win32::Foundation::{CloseHandle, STILL_ACTIVE};
    use windows::Win32::System::Threading::{
        GetExitCodeProcess, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION,
    };
    unsafe {
        let Ok(h) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, parent_pid) else {
            return false;
        };
        let mut code = 0u32;
        let ok = GetExitCodeProcess(h, &mut code).is_ok() && code == STILL_ACTIVE.0 as u32;
        let _ = CloseHandle(h);
        ok
    }
}
