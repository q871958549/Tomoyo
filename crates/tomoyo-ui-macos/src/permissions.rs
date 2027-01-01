//! macOS Accessibility, Screen Recording & Input Monitoring TCC permission guidance.

#[cfg(target_os = "macos")]
unsafe extern "C" {
    fn tomoyo_macos_ax_trusted(prompt: std::ffi::c_int) -> std::ffi::c_int;
    fn tomoyo_macos_screen_capture_trusted() -> std::ffi::c_int;
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MacPermissionKind {
    Accessibility,
    ScreenRecording,
    InputMonitoring,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MacPermissionEntry {
    pub kind: MacPermissionKind,
    pub granted: bool,
    pub settings_url: &'static str,
    pub title_zh: &'static str,
    pub title_en: &'static str,
    pub reason_zh: &'static str,
    pub reason_en: &'static str,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MacPermissionReport {
    pub entries: Vec<MacPermissionEntry>,
}

impl MacPermissionReport {
    pub fn all_granted(&self) -> bool {
        self.entries.iter().all(|e| e.granted)
    }

    pub fn missing_kinds(&self) -> Vec<MacPermissionKind> {
        self.entries.iter().filter(|e| !e.granted).map(|e| e.kind).collect()
    }
}

pub const fn settings_deep_link(kind: MacPermissionKind) -> &'static str {
    match kind {
        MacPermissionKind::Accessibility => {
            "x-apple.systempreferences:com.apple.preference.security?Privacy_Accessibility"
        }
        MacPermissionKind::ScreenRecording => {
            "x-apple.systempreferences:com.apple.preference.security?Privacy_ScreenCapture"
        }
        MacPermissionKind::InputMonitoring => {
            "x-apple.systempreferences:com.apple.preference.security?Privacy_ListenEvent"
        }
    }
}

/// Probes macOS TCC authorization status (`prompt_accessibility` optionally opens System Settings prompt).
pub fn probe_macos_permissions(prompt_accessibility: bool) -> MacPermissionReport {
    #[cfg(target_os = "macos")]
    let (ax_ok, scr_ok) = unsafe {
        (
            tomoyo_macos_ax_trusted(i32::from(prompt_accessibility)) == 1,
            tomoyo_macos_screen_capture_trusted() == 1,
        )
    };
    #[cfg(not(target_os = "macos"))]
    let (ax_ok, scr_ok) = {
        let _ = prompt_accessibility;
        (false, false)
    };

    MacPermissionReport {
        entries: vec![
            MacPermissionEntry {
                kind: MacPermissionKind::Accessibility,
                granted: ax_ok,
                settings_url: settings_deep_link(MacPermissionKind::Accessibility),
                title_zh: "辅助功能 (Accessibility)",
                title_en: "Accessibility",
                reason_zh: "用于全局快捷键直贴、前景窗口定位与超级面板上下文读取",
                reason_en: "Required for auto-paste, active window layout, and Super Panel context.",
            },
            MacPermissionEntry {
                kind: MacPermissionKind::ScreenRecording,
                granted: scr_ok,
                settings_url: settings_deep_link(MacPermissionKind::ScreenRecording),
                title_zh: "屏幕录制 (Screen Recording)",
                title_en: "Screen Recording",
                reason_zh: "用于区域截图、桌面贴图与长截图窗口捕获",
                reason_en: "Required for region capture, pin windows, and scroll stitching.",
            },
            MacPermissionEntry {
                kind: MacPermissionKind::InputMonitoring,
                granted: ax_ok,
                settings_url: settings_deep_link(MacPermissionKind::InputMonitoring),
                title_zh: "输入监控 (Input Monitoring)",
                title_en: "Input Monitoring",
                reason_zh: "用于 Carbon 热键冲突回退与无修饰键触发判定",
                reason_en: "Used for global hotkey conflict recovery across secure spaces.",
            },
        ],
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MacPermissionRemediation {
    pub kind: MacPermissionKind,
    pub settings_url: &'static str,
    pub title_zh: &'static str,
    pub title_en: &'static str,
    pub steps_zh: &'static [&'static str],
    pub steps_en: &'static [&'static str],
    pub tcc_reset_hint: &'static str,
}

pub fn build_remediation_plan(report: &MacPermissionReport) -> Vec<MacPermissionRemediation> {
    report
        .entries
        .iter()
        .filter(|e| !e.granted)
        .map(|e| {
            let (steps_zh, steps_en, reset): (&[&str], &[&str], &str) = match e.kind {
                MacPermissionKind::Accessibility => (
                    &["打开系统设置 → 隐私与安全性 → 辅助功能", "勾选 Tomoyo.app 后重新唤起"],
                    &["Open System Settings → Privacy & Security → Accessibility", "Enable Tomoyo.app and retry"],
                    "tccutil reset Accessibility dev.tomoyo.launcher",
                ),
                MacPermissionKind::ScreenRecording => (
                    &["打开系统设置 → 隐私与安全性 → 屏幕录制", "勾选 Tomoyo.app 并重启应用以生效"],
                    &["Open System Settings → Privacy & Security → Screen Recording", "Enable Tomoyo.app and relaunch"],
                    "tccutil reset ScreenCapture dev.tomoyo.launcher",
                ),
                MacPermissionKind::InputMonitoring => (
                    &["打开系统设置 → 隐私与安全性 → 输入监控", "勾选 Tomoyo.app 以启用热键冲突恢复"],
                    &["Open System Settings → Privacy & Security → Input Monitoring", "Enable Tomoyo.app for hotkey recovery"],
                    "tccutil reset ListenEvent dev.tomoyo.launcher",
                ),
            };
            MacPermissionRemediation {
                kind: e.kind,
                settings_url: e.settings_url,
                title_zh: e.title_zh,
                title_en: e.title_en,
                steps_zh,
                steps_en,
                tcc_reset_hint: reset,
            }
        })
        .collect()
}

#[cfg(target_os = "macos")]
pub fn open_permission_settings(kind: MacPermissionKind) -> Result<(), String> {
    std::process::Command::new("open")
        .arg(settings_deep_link(kind))
        .spawn()
        .map(|_| ())
        .map_err(|e| format!("open settings deep link failed: {e}"))
}

#[cfg(not(target_os = "macos"))]
pub fn open_permission_settings(kind: MacPermissionKind) -> Result<(), String> {
    Err(format!("open_permission_settings({}) requires macOS", settings_deep_link(kind)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn permission_links_and_report_helpers_are_complete() {
        assert!(settings_deep_link(MacPermissionKind::Accessibility).contains("Privacy_Accessibility"));
        assert!(settings_deep_link(MacPermissionKind::ScreenRecording).contains("Privacy_ScreenCapture"));
        assert!(settings_deep_link(MacPermissionKind::InputMonitoring).contains("Privacy_ListenEvent"));

        let rep = probe_macos_permissions(false);
        assert_eq!(rep.entries.len(), 3);
        let plan = build_remediation_plan(&rep);
        #[cfg(not(target_os = "macos"))]
        {
            assert!(!rep.all_granted());
            assert_eq!(rep.missing_kinds().len(), 3);
            assert_eq!(plan.len(), 3);
            assert!(plan.iter().all(|p| p.tcc_reset_hint.starts_with("tccutil reset ")));
        }
        assert!(rep.entries.iter().all(|e| !e.title_zh.is_empty() && !e.reason_en.is_empty()));
    }
}
