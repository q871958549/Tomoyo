//! Non-blocking background worker thread for COM-STA `ShellExecuteExW` app/file/URL launches.

use super::launch_ctrl::{ActiveLaunch, LaunchEvent, LaunchPhase, MAX_ACTIVE_LAUNCHES};
use super::launch_probe::{
    format_in_flight_toast, shell_execute_ex, snapshot_visible_top_windows, wait_until_app_ready,
    ComStaGuard,
};
use super::{AppShell, TIMER_LAUNCH_HIDE, WM_APP_LAUNCH_DONE};
use std::collections::{HashSet, VecDeque};
use std::ffi::c_void;
use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::Instant;
use tomoyo_core::Lang;
use tomoyo_protocol::{ActionKind, ResultItem};
use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::Graphics::Gdi::{InvalidateRect, UpdateWindow};
use windows::Win32::UI::WindowsAndMessaging::{
    AllowSetForegroundWindow, GetForegroundWindow, KillTimer, PostMessageW, ASFW_ANY,
};

enum LaunchSpec {
    Shell {
        verb_admin: bool,
        target: String,
        args: Option<String>,
        workdir: Option<String>,
    },
    Terminal {
        dir: String,
    },
}

impl AppShell {
    /// Starts an async shell launch whose lifecycle persists across launcher hide/re-open cycles
    /// until the target application's window actually appears (or safety timeout elapses).
    pub(super) fn try_start_async_launch(&mut self, kind: &ActionKind, item: &ResultItem) -> bool {
        let (spec, is_admin, track_ready) = match kind {
            ActionKind::LaunchPath { path, args, working_dir } => (
                LaunchSpec::Shell { verb_admin: false, target: path.clone(), args: args.clone(), workdir: working_dir.clone() },
                false,
                true,
            ),
            ActionKind::LaunchAsAdmin { path, args, working_dir } => (
                LaunchSpec::Shell { verb_admin: true, target: path.clone(), args: args.clone(), workdir: working_dir.clone() },
                true,
                true,
            ),
            ActionKind::OpenUrl { url } => (
                LaunchSpec::Shell { verb_admin: false, target: url.clone(), args: None, workdir: None },
                false,
                false,
            ),
            ActionKind::RevealInExplorer { path } => {
                let (target, arg) = tomoyo_core::resolve_reveal_file_command(path);
                (LaunchSpec::Shell { verb_admin: false, target, args: Some(arg), workdir: None }, false, false)
            }
            ActionKind::OpenTerminalAt { dir } => (LaunchSpec::Terminal { dir: dir.clone() }, false, false),
            _ => return false,
        };

        self.prune_finished_launches();
        // Persistent duplicate-launch guard: survives hide/re-open while the app is still starting!
        if let Some(active) = self.active_launches.iter().find(|l| l.item_id == item.id && l.is_in_flight()) {
            let secs = active.started_at.elapsed().as_secs();
            let msg = match self.lang {
                Lang::Zh => format!("⏳「{}」仍在启动中（{secs}s），请稍候…", active.title),
                Lang::En => format!("⏳ \"{}\" is still launching ({secs}s)…", active.title),
            };
            self.toast = Some(msg);
            self.arm_launch_tick_if_needed();
            self.invalidate();
            return true;
        }

        unsafe { let _ = KillTimer(Some(self.hwnd), TIMER_LAUNCH_HIDE); }
        self.action_menu_open = false;
        self.inter.drag_origin = None;
        if is_admin {
            super::set_async_modal_overlay(true);
        }
        self.next_launch_id = self.next_launch_id.wrapping_add(1);
        let launch_id = self.next_launch_id;
        self.active_launches.retain(|l| l.item_id != item.id);
        if self.active_launches.len() >= MAX_ACTIVE_LAUNCHES {
            self.active_launches.remove(0);
        }
        self.active_launches.push(ActiveLaunch {
            launch_id,
            item_id: item.id.clone(),
            title: item.title.clone(),
            item_snapshot: item.clone(),
            is_admin,
            started_at: Instant::now(),
            phase: LaunchPhase::Spawning,
        });

        self.toast = Some(format_in_flight_toast(
            self.lang, &item.title, is_admin, 0, self.in_flight_count(),
        ));
        self.arm_launch_tick_if_needed();
        unsafe {
            let _ = InvalidateRect(Some(self.hwnd), None, false);
            let _ = UpdateWindow(self.hwnd);
        }

        let queue = Arc::clone(&self.pending_launch_events);
        let hwnd_raw = self.hwnd.0 as usize;
        let id_owned = item.id.clone();
        let title_owned = item.title.clone();
        let lang = self.lang;
        let _ = std::thread::Builder::new()
            .name("tomoyo-launch".into())
            .spawn(move || {
                let _com = ComStaGuard::init();
                let fg_before = unsafe { GetForegroundWindow().0 as isize };
                let wins_before = if track_ready { snapshot_visible_top_windows() } else { HashSet::new() };
                unsafe { let _ = AllowSetForegroundWindow(ASFW_ANY); }
                let result = match spec {
                    LaunchSpec::Shell { verb_admin, target, args, workdir } => {
                        shell_execute_ex(verb_admin, &target, args.as_deref(), workdir.as_deref(), lang)
                    }
                    LaunchSpec::Terminal { dir } => {
                        let target_dir = if Path::new(&dir).is_dir() { dir.as_str() } else { "." };
                        let wt_arg = format!("-d \"{target_dir}\"");
                        shell_execute_ex(false, "wt.exe", Some(&wt_arg), Some(target_dir), lang)
                            .or_else(|_| shell_execute_ex(false, "powershell.exe", None, Some(target_dir), lang))
                    }
                };
                match result {
                    Ok(proc_guard) => {
                        push_launch_event(&queue, hwnd_raw, LaunchEvent::Spawned { launch_id, is_admin, track_ready });
                        if track_ready {
                            wait_until_app_ready(proc_guard, fg_before, hwnd_raw as isize, &wins_before);
                            push_launch_event(&queue, hwnd_raw, LaunchEvent::Ready { launch_id, title: title_owned });
                        }
                    }
                    Err(error) => {
                        push_launch_event(&queue, hwnd_raw, LaunchEvent::Failed {
                            launch_id, item_id: id_owned, title: title_owned, is_admin, error,
                        });
                    }
                }
            });
        true
    }
}

fn push_launch_event(queue: &Arc<Mutex<VecDeque<LaunchEvent>>>, hwnd_raw: usize, ev: LaunchEvent) {
    if let Ok(mut q) = queue.lock() {
        q.push_back(ev);
    }
    unsafe {
        let _ = PostMessageW(Some(HWND(hwnd_raw as *mut c_void)), WM_APP_LAUNCH_DONE, WPARAM(0), LPARAM(0));
    }
}
