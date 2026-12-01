//! Background worker for zero-UAC per-user font installation and live hot-reload notification.

use crate::bridge_os::notify_parent_mode;

fn build_progress_event(preset_id: &str, percent: u8, stage: &str, message: &str) -> String {
    serde_json::json!({
        "event": "font_install_progress",
        "preset_id": preset_id,
        "percent": percent,
        "stage": stage,
        "message": message,
    })
    .to_string()
}

fn finish_font_install(preset_id: &str, res: Result<tomoyo_core::FontInstallOutcome, String>, parent_hwnd: Option<isize>) -> String {
    match res {
        Ok(outcome) => {
            if let Some(h) = parent_hwnd {
                notify_parent_mode(h, 8);
            }
            let system_fonts = tomoyo_core::list_system_font_families();
            serde_json::json!({
                "event": "font_install_result",
                "preset_id": outcome.preset_id,
                "ok": true,
                "family": outcome.family,
                "message": format!("已安装「{}」", outcome.family),
                "system_fonts": system_fonts,
            })
            .to_string()
        }
        Err(e) => serde_json::json!({
            "event": "font_install_result",
            "preset_id": preset_id,
            "ok": false,
            "family": "",
            "message": e,
            "system_fonts": tomoyo_core::list_system_font_families(),
        })
        .to_string(),
    }
}

#[cfg(windows)]
pub fn spawn_win_font_worker(
    preset_id: String,
    parent_hwnd: Option<isize>,
    tx: std::sync::mpsc::Sender<String>,
    hwnd_raw: usize,
    notify_msg: u32,
) {
    use std::ffi::c_void;
    use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
    use windows::Win32::UI::WindowsAndMessaging::PostMessageW;

    let push = move |evt: String| {
        if tx.send(evt).is_ok() {
            unsafe {
                let _ = PostMessageW(
                    Some(HWND(hwnd_raw as *mut c_void)),
                    notify_msg,
                    WPARAM(0),
                    LPARAM(0),
                );
            }
        }
    };

    let _ = std::thread::Builder::new()
        .name("tomoyo-font-install".into())
        .spawn(move || {
            let mut last_pct: i16 = -1;
            let mut last_stage = String::new();
            let res = tomoyo_core::install_font_preset(&preset_id, |pct, stage, msg| {
                if pct as i16 == last_pct && stage == last_stage {
                    return;
                }
                last_pct = pct as i16;
                last_stage = stage.to_string();
                push(build_progress_event(&preset_id, pct, stage, msg));
            });
            push(finish_font_install(&preset_id, res, parent_hwnd));
        });
}

#[cfg(target_os = "linux")]
pub fn spawn_linux_font_worker(preset_id: String, ch: std::sync::Arc<crate::linux_workers::HostChannel>) {
    let _ = std::thread::Builder::new()
        .name("tomoyo-font-install".into())
        .spawn(move || {
            let mut last_pct: i16 = -1;
            let mut last_stage = String::new();
            let res = tomoyo_core::install_font_preset(&preset_id, |pct, stage, msg| {
                if pct as i16 == last_pct && stage == last_stage {
                    return;
                }
                last_pct = pct as i16;
                last_stage = stage.to_string();
                ch.push(build_progress_event(&preset_id, pct, stage, msg));
            });
            ch.push(finish_font_install(&preset_id, res, ch.notify_hwnd));
        });
}
