//! One stream description for ScreenCast and RemoteDesktop. The portal's
//! position is in compositor coordinates, not in screenshot pixels.
use crate::screen::ScreenRect;
use std::ffi::{CStr, CString, c_char, c_int, c_void};
use std::os::fd::{FromRawFd, OwnedFd};
use std::path::Path;

unsafe extern "C" {
    fn tomoyo_cap_portal_start(
        remote: c_int, cursor: c_int, restore: *const c_char, stream: *mut Stream,
        token: *mut *mut c_char, error: *mut *mut c_char,
    ) -> c_int;
    fn tomoyo_cap_free(p: *mut c_void);
    fn tomoyo_cap_find_monitor_for_rect(
        x: c_int, y: c_int, w: c_int, h: c_int, sw: c_int, sh: c_int,
        geometry: *mut ScreenRect, sx: *mut f64, sy: *mut f64,
    ) -> *mut c_void;
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum SourceError {
    Cancelled,
    Incomplete,
    TimedOut,
    Failed(String),
}

impl SourceError {
    fn from_portal(status: c_int, detail: Option<String>) -> Self {
        match status {
            -2 => Self::Cancelled,
            -3 => Self::Incomplete,
            -4 => Self::TimedOut,
            _ => Self::Failed(detail.unwrap_or_else(|| "屏幕共享失败".into())),
        }
    }

    pub fn message(&self) -> &str {
        match self {
            Self::Cancelled => "已取消共享授权",
            Self::Incomplete => "系统未完成屏幕共享",
            Self::TimedOut => "等待屏幕共享超时",
            Self::Failed(message) => message,
        }
    }

    pub fn offer_retry(self, ask: impl FnOnce(&str) -> bool) -> Result<(), Self> {
        match self {
            Self::Incomplete | Self::TimedOut => {
                if ask(self.message()) { Ok(()) } else { Err(Self::Cancelled) }
            }
            _ => Err(self),
        }
    }
}

#[repr(C)]
pub(crate) struct Stream {
    pub node: u32,
    kind: u32,
    pub bounds: ScreenRect,
}

impl Stream {
    pub fn request(
        remote: bool, cursor: bool, restore: &str, w: i32, h: i32,
    ) -> Result<(OwnedFd, Self, Option<String>), SourceError> {
        let restore = CString::new(restore).unwrap_or_default();
        let mut stream = Self {
            node: 0,
            kind: 0,
            bounds: ScreenRect { x: i32::MIN, y: i32::MIN, w, h },
        };
        let (mut token, mut error) = (std::ptr::null_mut(), std::ptr::null_mut());
        let fd = unsafe {
            tomoyo_cap_portal_start(
                remote.into(), cursor.into(), restore.as_ptr(), &mut stream, &mut token, &mut error,
            )
        };
        let token = take_cstr(token).filter(|s| !s.is_empty());
        let error = take_cstr(error);
        if fd < 0 {
            return Err(SourceError::from_portal(fd, error));
        }
        // OpenPipeWireRemote returns an owned descriptor. A rejected source
        // must release it before the user selects a different display.
        Ok((unsafe { OwnedFd::from_raw_fd(fd) }, stream, token))
    }

    pub fn matches_monitor(&self, target: ScreenRect, monitors: &[ScreenRect]) -> bool {
        // A newly created virtual output (4) may have exactly the requested
        // size and no position. Older portals may omit either property.
        if !matches!(self.kind, 0 | 1) || self.bounds.w < 16 || self.bounds.h < 16 {
            return false;
        }
        if self.bounds.x != i32::MIN {
            return (self.bounds.x, self.bounds.y) == (target.x, target.y);
        }
        // Without a position, equal-sized displays are indistinguishable.
        monitors.len() <= 1 || monitors.iter().filter(|m| {
            m.w.abs_diff(self.bounds.w) <= 4 && m.h.abs_diff(self.bounds.h) <= 4
        }).count() == 1
    }
}

/// Query before the chooser can change the desktop layout by adding a screen.
pub(crate) fn target_monitor(rect: ScreenRect, sw: i32, sh: i32) -> ScreenRect {
    let mut target = ScreenRect::default();
    unsafe {
        tomoyo_cap_find_monitor_for_rect(
            rect.x, rect.y, rect.w, rect.h, sw, sh, &mut target, std::ptr::null_mut(), std::ptr::null_mut(),
        );
    }
    target
}

fn take_cstr(p: *mut c_char) -> Option<String> {
    if p.is_null() { return None; }
    let s = unsafe { CStr::from_ptr(p) }.to_string_lossy().into_owned();
    unsafe { tomoyo_cap_free(p.cast()); }
    Some(s)
}

pub(crate) fn load_matching_token(path: &Path, sw: i32, sh: i32, monitors: &[ScreenRect]) -> String {
    let raw = std::fs::read_to_string(path).unwrap_or_default();
    let Some(rest) = raw.trim().strip_prefix("v2:") else { return String::new(); };
    let Some((dims, tok)) = rest.split_once(':') else { return String::new(); };
    let Some((ws, hs)) = dims.split_once('x') else { return String::new(); };
    let (Ok(tw), Ok(th)) = (ws.parse::<i32>(), hs.parse::<i32>()) else { return String::new(); };
    let matches = |w: i32, h: i32| tw.abs_diff(w) <= 4 && th.abs_diff(h) <= 4;
    if matches(sw, sh) || monitors.iter().any(|m| matches(m.w, m.h)) {
        tok.to_owned()
    } else {
        String::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const PRIMARY: ScreenRect = ScreenRect { x: 0, y: 0, w: 2560, h: 1440 };
    const SECOND: ScreenRect = ScreenRect { x: 2560, ..PRIMARY };
    const UNPLACED: ScreenRect = ScreenRect { x: i32::MIN, y: i32::MIN, ..PRIMARY };

    fn source(kind: u32, bounds: ScreenRect) -> Stream {
        Stream { node: 105, kind, bounds }
    }

    #[test]
    fn incomplete_and_timed_out_requests_require_an_explicit_retry() {
        for (status, expected) in [(-3, SourceError::Incomplete), (-4, SourceError::TimedOut)] {
            let error = || SourceError::from_portal(status, None);
            assert_eq!(error(), expected);
            assert_eq!(error().offer_retry(|_| false), Err(SourceError::Cancelled));
            assert!(error().offer_retry(|message| message == expected.message()).is_ok());
        }
    }

    #[test]
    fn explicit_cancel_and_capture_errors_never_open_another_picker() {
        for (status, expected) in [(-2, SourceError::Cancelled), (-1, SourceError::Failed("detail".into()))] {
            let error = SourceError::from_portal(status, Some("detail".into()));
            assert_eq!(error.offer_retry(|_| panic!("unexpected retry")), Err(expected));
        }
    }

    #[test]
    fn virtual_output_with_identical_resolution_is_not_the_selected_desktop() {
        for bounds in [UNPLACED, PRIMARY, SECOND] {
            assert!(!source(4, bounds).matches_monitor(PRIMARY, &[PRIMARY]));
        }
        assert!(!source(2, PRIMARY).matches_monitor(PRIMARY, &[PRIMARY]));
        assert!(source(1, PRIMARY).matches_monitor(PRIMARY, &[PRIMARY]));
    }

    #[test]
    fn twins_require_a_matching_compositor_origin() {
        let screens = [PRIMARY, SECOND];
        assert!(!source(1, UNPLACED).matches_monitor(PRIMARY, &screens));
        assert!(!source(1, SECOND).matches_monitor(PRIMARY, &screens));
        assert!(!source(1, PRIMARY).matches_monitor(SECOND, &screens));
        assert!(source(1, SECOND).matches_monitor(SECOND, &screens));
    }

    #[test]
    fn original_screen_is_valid_even_without_optional_portal_properties() {
        assert!(source(0, UNPLACED).matches_monitor(PRIMARY, &[PRIMARY]));
        assert!(!source(0, ScreenRect { w: 0, ..UNPLACED }).matches_monitor(PRIMARY, &[PRIMARY]));
    }
}
