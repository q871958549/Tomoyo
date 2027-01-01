//! macOS native screenshot (`screencapture`) & floating `NSPanel` Desktop Pin adapter.

use crate::permissions::{
    build_remediation_plan, probe_macos_permissions, MacPermissionKind, MacPermissionRemediation,
};
use std::path::{Path, PathBuf};

#[cfg(target_os = "macos")]
unsafe extern "C" {
    fn tomoyo_macos_pin_open_image(
        image_path_utf8: *const std::ffi::c_char,
        x: std::ffi::c_int,
        y: std::ffi::c_int,
        w: std::ffi::c_int,
        h: std::ffi::c_int,
        opacity: f64,
    ) -> *mut std::ffi::c_void;
    fn tomoyo_macos_pin_set_frame_opacity(
        pin_ptr: *mut std::ffi::c_void,
        x: std::ffi::c_int,
        y: std::ffi::c_int,
        w: std::ffi::c_int,
        h: std::ffi::c_int,
        opacity: f64,
    );
    fn tomoyo_macos_pin_close(pin_ptr: *mut std::ffi::c_void);
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MacCaptureMode {
    RegionToClipboard,
    RegionToFile(PathBuf),
    WindowToFile(PathBuf),
    FullScreenToFile(PathBuf),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MacCaptureOutcome {
    Captured { saved_path: Option<PathBuf>, to_clipboard: bool },
    Cancelled,
    PermissionRequired(MacPermissionRemediation),
}

pub fn build_screencapture_args(mode: &MacCaptureMode) -> Vec<String> {
    match mode {
        MacCaptureMode::RegionToClipboard => vec!["-i".into(), "-c".into(), "-x".into()],
        MacCaptureMode::RegionToFile(p) => {
            vec!["-i".into(), "-x".into(), p.to_string_lossy().into_owned()]
        }
        MacCaptureMode::WindowToFile(p) => {
            vec!["-i".into(), "-W".into(), "-x".into(), p.to_string_lossy().into_owned()]
        }
        MacCaptureMode::FullScreenToFile(p) => {
            vec!["-x".into(), p.to_string_lossy().into_owned()]
        }
    }
}

pub struct MacCaptureAdapter;

impl MacCaptureAdapter {
    pub fn capture(mode: &MacCaptureMode) -> Result<MacCaptureOutcome, String> {
        let rep = probe_macos_permissions(false);
        if let Some(rem) = build_remediation_plan(&rep)
            .into_iter()
            .find(|r| r.kind == MacPermissionKind::ScreenRecording)
        {
            return Ok(MacCaptureOutcome::PermissionRequired(rem));
        }
        #[cfg(target_os = "macos")]
        {
            let args = build_screencapture_args(mode);
            let status = std::process::Command::new("screencapture")
                .args(&args)
                .status()
                .map_err(|e| format!("screencapture failed: {e}"))?;
            if !status.success() {
                return Ok(MacCaptureOutcome::Cancelled);
            }
            let (saved_path, to_clipboard) = match mode {
                MacCaptureMode::RegionToClipboard => (None, true),
                MacCaptureMode::RegionToFile(p)
                | MacCaptureMode::WindowToFile(p)
                | MacCaptureMode::FullScreenToFile(p) => {
                    if !p.is_file() {
                        return Ok(MacCaptureOutcome::Cancelled);
                    }
                    (Some(p.clone()), false)
                }
            };
            Ok(MacCaptureOutcome::Captured { saved_path, to_clipboard })
        }
        #[cfg(not(target_os = "macos"))]
        {
            let _ = mode;
            Err("MacCaptureAdapter::capture requires macOS".into())
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct MacPinState {
    pub base_w: i32,
    pub base_h: i32,
    pub x: i32,
    pub y: i32,
    pub scale: f64,
    pub opacity: f64,
}

impl MacPinState {
    pub fn new(base_w: i32, base_h: i32, x: i32, y: i32, opacity: f64) -> Self {
        Self {
            base_w: base_w.max(32),
            base_h: base_h.max(32),
            x,
            y,
            scale: 1.0,
            opacity: opacity.clamp(0.20, 1.0),
        }
    }

    pub fn set_scale(&mut self, scale: f64) {
        self.scale = scale.clamp(0.25, 4.0);
    }

    pub fn set_opacity(&mut self, opacity: f64) {
        self.opacity = opacity.clamp(0.20, 1.0);
    }

    pub fn frame_rect(&self) -> (i32, i32, i32, i32) {
        let w = ((self.base_w as f64) * self.scale).round().max(32.0) as i32;
        let h = ((self.base_h as f64) * self.scale).round().max(32.0) as i32;
        (self.x, self.y, w, h)
    }
}

pub struct MacPinWindow {
    raw: *mut std::ffi::c_void,
    pub state: MacPinState,
}

impl MacPinWindow {
    pub fn open_image(path: &Path, state: MacPinState) -> Result<Self, String> {
        #[cfg(target_os = "macos")]
        {
            let c_path = std::ffi::CString::new(path.to_string_lossy().as_bytes())
                .map_err(|_| "invalid pin image path")?;
            let (x, y, w, h) = state.frame_rect();
            let raw = unsafe { tomoyo_macos_pin_open_image(c_path.as_ptr(), x, y, w, h, state.opacity) };
            if raw.is_null() {
                return Err("failed to open floating NSPanel pin window".into());
            }
            Ok(Self { raw, state })
        }
        #[cfg(not(target_os = "macos"))]
        {
            let _ = (path, state);
            Err("MacPinWindow::open_image requires macOS".into())
        }
    }

    pub fn apply_state(&mut self) {
        #[cfg(target_os = "macos")]
        if !self.raw.is_null() {
            let (x, y, w, h) = self.state.frame_rect();
            unsafe { tomoyo_macos_pin_set_frame_opacity(self.raw, x, y, w, h, self.state.opacity); }
        }
    }
}

impl Drop for MacPinWindow {
    fn drop(&mut self) {
        #[cfg(target_os = "macos")]
        if !self.raw.is_null() {
            unsafe { tomoyo_macos_pin_close(self.raw); }
            self.raw = std::ptr::null_mut();
        }
        #[cfg(not(target_os = "macos"))]
        {
            let _ = self.raw;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn screencapture_args_and_pin_bounds_are_deterministic() {
        assert_eq!(
            build_screencapture_args(&MacCaptureMode::RegionToClipboard),
            vec!["-i", "-c", "-x"]
        );
        assert_eq!(
            build_screencapture_args(&MacCaptureMode::WindowToFile(PathBuf::from("/tmp/w.png"))),
            vec!["-i", "-W", "-x", "/tmp/w.png"]
        );
        let mut st = MacPinState::new(400, 200, 80, 90, 2.5);
        assert!((st.opacity - 1.0).abs() < f64::EPSILON);
        st.set_opacity(0.01);
        assert!((st.opacity - 0.20).abs() < f64::EPSILON);
        st.set_scale(1.5);
        assert_eq!(st.frame_rect(), (80, 90, 600, 300));
        st.set_scale(10.0);
        assert_eq!(st.frame_rect(), (80, 90, 1600, 800));
        #[cfg(not(target_os = "macos"))]
        assert!(matches!(
            MacCaptureAdapter::capture(&MacCaptureMode::RegionToClipboard),
            Ok(MacCaptureOutcome::PermissionRequired(_))
        ));
    }
}
