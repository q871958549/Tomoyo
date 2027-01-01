//! High-level macOS launcher session & WebView lifecycle coordinator (`Tomoyo.app`).

use crate::{
    probe_macos_permissions, MacCaptureAdapter, MacCaptureMode, MacCaptureOutcome, MacOsBackend,
    MacPermissionEntry, MacPinState, MacPinWindow, MacRenderFrame, MacThemePalette,
    MacWebViewHost,
};
use std::ffi::c_void;
use std::path::Path;
use tomoyo_core::{TomoyoConfig, PLUGIN_CAPTURE};
use tomoyo_protocol::{ActionKind, ResultItem};
use tomoyo_ui_shared::PlatformBackend;

pub struct MacLauncherApp {
    pub config: TomoyoConfig,
    pub backend: MacOsBackend,
    pub palette: MacThemePalette,
}

impl MacLauncherApp {
    pub fn new(config: TomoyoConfig) -> Self {
        let palette = MacThemePalette::from_name(&config.theme);
        Self {
            config,
            backend: MacOsBackend::new(),
            palette,
        }
    }

    pub fn build_frame_for_query(
        &self,
        items: &[ResultItem],
        query: &str,
        selected_idx: usize,
        width: i32,
        backing_scale: i32,
    ) -> MacRenderFrame {
        MacRenderFrame::from_search_items(items, query, selected_idx, self.palette, width, backing_scale)
    }

    pub fn permission_summary(&self, prompt_accessibility: bool) -> (bool, Vec<MacPermissionEntry>) {
        let report = probe_macos_permissions(prompt_accessibility);
        (report.all_granted(), report.entries)
    }

    pub fn render_launch_agent_for_bundle(&self, app_bundle_path: &str) -> String {
        let trimmed = app_bundle_path.trim_end_matches('/');
        let exe = if trimmed.ends_with(".app") {
            format!("{trimmed}/Contents/MacOS/tomoyo")
        } else {
            trimmed.to_string()
        };
        MacOsBackend::render_launch_agent_plist(&exe, "dev.tomoyo.launcher")
    }

    pub fn open_settings_html(
        &self,
        title: &str,
        html: &str,
        on_msg: unsafe extern "C" fn(*mut c_void, *const std::ffi::c_char),
        ctx: *mut c_void,
    ) -> Result<MacWebViewHost, String> {
        MacWebViewHost::open_html(title, 960, 670, html, on_msg, ctx)
    }

    /// Executes common shell/capture actions with TCC permission guidance.
    pub fn execute_action(&self, kind: &ActionKind) -> Result<Option<String>, String> {
        match kind {
            ActionKind::CopyText { text, .. } => {
                self.backend.copy_text(text)?;
                Ok(Some("Copied text".into()))
            }
            ActionKind::OpenUrl { url } => {
                self.backend.open_target(url)?;
                Ok(None)
            }
            ActionKind::LaunchPath { path, .. } => {
                self.backend.open_target(path)?;
                Ok(None)
            }
            ActionKind::RevealInExplorer { path } => {
                self.backend.reveal_in_finder(path)?;
                Ok(None)
            }
            ActionKind::OpenTerminalAt { dir } => {
                #[cfg(target_os = "macos")]
                {
                    let target = dir.trim();
                    if target.is_empty() || !Path::new(target).is_dir() {
                        return Err("terminal directory does not exist".into());
                    }
                    std::process::Command::new("open")
                        .args(["-a", "Terminal", target])
                        .spawn()
                        .map(|_| None)
                        .map_err(|e| format!("open Terminal failed: {e}"))
                }
                #[cfg(not(target_os = "macos"))]
                {
                    let _ = dir;
                    Err("OpenTerminalAt requires macOS".into())
                }
            }
            ActionKind::PluginExecute { plugin_id, action_id, payload: _ }
                if plugin_id == PLUGIN_CAPTURE && action_id == "run_region" =>
            {
                match MacCaptureAdapter::capture(&MacCaptureMode::RegionToClipboard)? {
                    MacCaptureOutcome::Captured { .. } => Ok(Some("Captured to clipboard".into())),
                    MacCaptureOutcome::Cancelled => Ok(None),
                    MacCaptureOutcome::PermissionRequired(rem) => {
                        Ok(Some(format!("Permission required: {}", rem.title_en)))
                    }
                }
            }
            ActionKind::PluginExecute { plugin_id, action_id, payload }
                if plugin_id == PLUGIN_CAPTURE && action_id == "pin_image" =>
            {
                let path = payload
                    .get("path")
                    .and_then(|v| v.as_str())
                    .ok_or_else(|| "missing image path".to_string())?;
                let _win = MacPinWindow::open_image(
                    Path::new(path),
                    MacPinState::new(360, 240, 120, 120, 1.0),
                )?;
                Ok(Some("Pinned image".into()))
            }
            _ => Err("action not handled by macOS shell adapter".into()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tomoyo_protocol::{IconSpec, ResultCategory};

    #[cfg(not(target_os = "macos"))]
    unsafe extern "C" fn noop_msg(_ctx: *mut c_void, _msg: *const std::ffi::c_char) {}

    #[test]
    fn launcher_app_builds_frames_launch_agent_and_permission_summary() {
        let cfg = TomoyoConfig { theme: "dark".into(), ..Default::default() };
        let app = MacLauncherApp::new(cfg);
        let item = ResultItem {
            id: "notes".into(),
            provider_id: "macos".into(),
            title: "Notes".into(),
            subtitle: "/System/Applications/Notes.app".into(),
            category: ResultCategory::App,
            score: 100,
            icon: IconSpec::default(),
            badge: None,
            copy_text: None,
            actions: Vec::new(),
            preview: None,
        };
        let frame = app.build_frame_for_query(&[item], "not", 0, 720, 2);
        assert_eq!(frame.rows.len(), 1);
        assert_eq!(frame.rows[0].title, "Notes");

        let plist = app.render_launch_agent_for_bundle("/Applications/Tomoyo.app");
        assert!(plist.contains("/Applications/Tomoyo.app/Contents/MacOS/tomoyo"));
        assert!(plist.contains("dev.tomoyo.launcher"));

        let (_ok, entries) = app.permission_summary(false);
        assert_eq!(entries.len(), 3);

        #[cfg(not(target_os = "macos"))]
        {
            assert!(app.open_settings_html("Settings", "<html/>", noop_msg, std::ptr::null_mut()).is_err());
            let cap_act = ActionKind::PluginExecute {
                plugin_id: PLUGIN_CAPTURE.into(),
                action_id: "run_region".into(),
                payload: Default::default(),
            };
            let msg = app.execute_action(&cap_act).unwrap().unwrap();
            assert!(msg.contains("Screen Recording"));
            assert!(app.execute_action(&ActionKind::OpenTerminalAt { dir: "/tmp".into() }).is_err());
        }
    }
}
