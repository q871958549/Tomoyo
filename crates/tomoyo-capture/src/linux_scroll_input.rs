//! PipeWire (`ScreenCast` + `RemoteDesktop`) & X11 (`XTest` + `XGetImage`) source/input adapter.

use crate::linux_portal::{SourceError, Stream, load_matching_token, target_monitor};
use crate::linux_record::resolve_portal_crop;
use crate::linux_scroll::ScrollRequest;
use crate::linux_scroll_session::normalize_frame_bgra;
use crate::screen::ScreenRect;
use crate::stitch::ScrollAxis;
use std::ffi::{CString, c_char, c_int, c_void};
use std::os::fd::IntoRawFd;
use std::path::PathBuf;
use tomoyo_core::logs_dir;

unsafe extern "C" {
    fn tomoyo_cap_portal_close_session();
    fn tomoyo_cap_portal_rd_close();
    fn tomoyo_cap_scroll_reselect(interruption: *const c_char) -> c_int;
    fn tomoyo_cap_rd_scroll_wheel(x: f64, y: f64, horiz: c_int, steps: c_int, shift_mode: c_int) -> c_int;
    fn tomoyo_cap_rd_scroll_key(horiz: c_int) -> c_int;
    fn tomoyo_cap_x11_cursor_pos(ox: *mut c_int, oy: *mut c_int) -> c_int;
    fn tomoyo_cap_x11_scroll_wheel(x: c_int, y: c_int, horiz: c_int, steps: c_int, shift_mode: c_int) -> c_int;
    fn tomoyo_cap_x11_scroll_key(horiz: c_int) -> c_int;
    fn tomoyo_pw_scroll_start(pw_fd: c_int, node_id: u32, cx: c_int, cy: c_int, cw: c_int, ch: c_int, sw: c_int, sh: c_int) -> *mut c_void;
    fn tomoyo_pw_rec_wait_first(h: *mut c_void, timeout_ms: c_int, ow: *mut c_int, oh: *mut c_int, is_rgb0: *mut c_int) -> c_int;
    fn tomoyo_pw_rec_wait_next(h: *mut c_void, last_seq: u64, timeout_ms: c_int, dst: *mut u8, dst_len: usize, out_seq: *mut u64) -> c_int;
    fn tomoyo_pw_rec_copy_latest(h: *mut c_void, dst: *mut u8, dst_len: usize) -> c_int;
    fn tomoyo_pw_rec_error(h: *mut c_void) -> *const c_char;
    fn tomoyo_pw_rec_stop(h: *mut c_void);
    fn tomoyo_cap_x11_grab(ow: *mut c_int, oh: *mut c_int, olen: *mut usize) -> *mut u8;
    fn tomoyo_cap_free(p: *mut c_void);
}

pub(crate) fn log_scroll_event(msg: &str) {
    if cfg!(test) { return; }
    let _ = std::fs::create_dir_all(logs_dir());
    if let Ok(mut f) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(logs_dir().join("capture_scroll.log"))
    {
        use std::io::Write;
        // Reuse the local clock used for screenshot filenames (YYYYMMDD_HHMMSS).
        let stamp = crate::export::local_timestamp_compact(false);
        let time = stamp.get(9..15).filter(|s| s.is_ascii()).unwrap_or("000000");
        let _ = writeln!(f, "[{}:{}:{}] {msg}", &time[..2], &time[2..4], &time[4..]);
    }
}

pub(crate) struct CaptureSource {
    pub has_wayland: bool,
    pub pw: *mut c_void,
    pub rd_active: bool,
    pub is_rgb0: bool,
    pub crop: ScreenRect,
    pub border: ScreenRect,
    pub fw: u32,
    pub fh: u32,
}

unsafe impl Send for CaptureSource {}

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum FrameStatus { Fresh, Quiet, Disconnected }

impl CaptureSource {
    pub fn close(&mut self) {
        // Portal handles live in C globals. A second Drop after replacing
        // this source must never close the newly opened session.
        if self.pw.is_null() { return; }
        unsafe {
            tomoyo_pw_rec_stop(std::mem::replace(&mut self.pw, std::ptr::null_mut()));
            close_portal(self.rd_active);
        }
        self.rd_active = false;
    }

    pub fn wait_next_frame(&self, last_seq: &mut u64, scratch: &mut Vec<u8>) -> FrameStatus {
        if self.has_wayland {
            if self.pw.is_null() { return FrameStatus::Disconnected; }
            scratch.resize((self.fw as usize) * (self.fh as usize) * 4, 255);
            let mut nseq = *last_seq;
            let rc = unsafe {
                tomoyo_pw_rec_wait_next(self.pw, *last_seq, 45, scratch.as_mut_ptr(), scratch.len(), &mut nseq)
            };
            if rc > 0 {
                *last_seq = nseq;
                normalize_frame_bgra(scratch, self.is_rgb0);
                FrameStatus::Fresh
            } else if rc == 0 { FrameStatus::Quiet } else { FrameStatus::Disconnected }
        } else {
            std::thread::sleep(std::time::Duration::from_millis(42));
            if grab_x11_crop(self.crop, scratch) == Some((self.fw, self.fh)) {
                FrameStatus::Fresh
            } else { FrameStatus::Disconnected }
        }
    }
}

impl Drop for CaptureSource {
    fn drop(&mut self) { self.close(); }
}

fn token_path(remote: bool) -> PathBuf {
    logs_dir().join(if remote { "remotedesktop_token" } else { "screencast_token" })
}

fn saved_source(req: &ScrollRequest, remote: bool) -> String {
    load_matching_token(&token_path(remote), req.snap_w, req.snap_h, &req.monitors)
}

fn close_portal(remote: bool) {
    unsafe {
        if remote { tomoyo_cap_portal_rd_close(); }
        else { tomoyo_cap_portal_close_session(); }
    }
}

pub(crate) fn grab_x11_crop(r: ScreenRect, dst: &mut Vec<u8>) -> Option<(u32, u32)> {
    let (mut sw, mut sh, mut slen) = (0 as c_int, 0 as c_int, 0usize);
    let ptr = unsafe { tomoyo_cap_x11_grab(&mut sw, &mut sh, &mut slen) };
    if ptr.is_null() || sw <= 0 || sh <= 0 { return None; }
    let src = unsafe { std::slice::from_raw_parts(ptr, slen) };
    let cr = r.clamp_to(sw, sh);
    if !cr.is_valid() { unsafe { tomoyo_cap_free(ptr.cast()); } return None; }
    let (cw, ch) = (cr.w as usize, cr.h as usize);
    dst.resize(cw * ch * 4, 255);
    for y in 0..ch {
        let s_off = ((cr.y as usize + y) * sw as usize + cr.x as usize) * 4;
        dst[y * cw * 4..(y + 1) * cw * 4].copy_from_slice(&src[s_off..s_off + cw * 4]);
    }
    unsafe { tomoyo_cap_free(ptr.cast()); }
    Some((cr.w as u32, cr.h as u32))
}

impl ScrollRequest {
    // Use the exact unmarked selection only once. The HUD may trim the
    // bottom, and PipeWire rounds odd dimensions down to an even extent.
    // Never reinterpret a rescaled stream or reuse the snapshot on reconnect.
    fn take_frozen(&mut self, w: u32, h: u32) -> Option<Vec<u8>> {
        let (sw, sh, mut pixels) = self.frozen.take()?;
        let fits = |full: u32, actual: u32| actual == full || actual == full & !1;
        if sw != self.rect.w as u32 || h > sh || !fits(sw, w) || !fits(self.rect.h as u32, h) {
            return None;
        }
        let (stride, row) = (sw as usize * 4, w as usize * 4);
        if stride != row {
            for y in 1..h as usize {
                pixels.copy_within(y * stride..y * stride + row, y * row);
            }
        }
        pixels.truncate(row * h as usize);
        Some(pixels)
    }
}

fn open_pipewire_source(req: &mut ScrollRequest, remote: bool, mut restore: String) -> Result<(CaptureSource, Vec<u8>), SourceError> {
    let target = target_monitor(req.rect, req.snap_w, req.snap_h);
    let path = token_path(remote);
    loop {
        let (fd, stream, token) = match Stream::request(remote, false, &restore, req.snap_w, req.snap_h) {
            Ok(parts) => parts,
            Err(e) => {
                log_scroll_event(e.message());
                e.offer_retry(|message| {
                    let title = CString::new(message).unwrap_or_default();
                    unsafe { tomoyo_cap_scroll_reselect(title.as_ptr()) != 0 }
                })?;
                // A failed request may already have consumed its one-shot token.
                restore.clear();
                continue;
            }
        };
        let (sw, sh) = (stream.bounds.w, stream.bounds.h);
        let (crop, border, _) = resolve_portal_crop(req.rect, req.snap_w, req.snap_h, sw, sh, &req.monitors);
        if !stream.matches_monitor(target, &req.monitors) || border.is_none() {
            drop(fd);
            close_portal(remote);
            log_scroll_event("rejected mismatched scroll source before preview");
            if !restore.is_empty() {
                let _ = std::fs::remove_file(&path);
                restore.clear();
            }
            // A virtual source can be restored silently. Keep the selection
            // and re-open the chooser only when the user explicitly retries.
            if unsafe { tomoyo_cap_scroll_reselect(std::ptr::null()) } == 0 {
                return Err(SourceError::Cancelled);
            }
            continue;
        }
        let pw = unsafe {
            tomoyo_pw_scroll_start(fd.into_raw_fd(), stream.node, crop.x, crop.y, crop.w, crop.h, sw, sh)
        };
        if pw.is_null() {
            close_portal(remote);
            return Err(SourceError::Failed("PipeWire 长截图流初始化失败".into()));
        }
        let mut src = CaptureSource {
            has_wayland: true, pw, rd_active: remote, is_rgb0: false, crop, border: req.rect,
            fw: 0, fh: 0,
        };
        let first = src.first_frame(req).map_err(SourceError::Failed)?;
        // Do not persist a rejected source or a stream with no usable frames.
        if let Some(t) = token {
            let _ = std::fs::write(&path, format!("v2:{sw}x{sh}:{t}"));
        } else if !restore.is_empty() {
            let _ = std::fs::remove_file(&path);
        }
        return Ok((src, first));
    }
}

impl CaptureSource {
    fn first_frame(&mut self, req: &mut ScrollRequest) -> Result<Vec<u8>, String> {
        let (mut aw, mut ah, mut rgb0) = (0, 0, 0);
        if unsafe { tomoyo_pw_rec_wait_first(self.pw, 5000, &mut aw, &mut ah, &mut rgb0) } == 0 || aw < 32 || ah < 32 {
            let ep = unsafe { tomoyo_pw_rec_error(self.pw) };
            let msg = if ep.is_null() { "未收到桌面画面帧".into() } else { unsafe { std::ffi::CStr::from_ptr(ep) }.to_string_lossy().into_owned() };
            log_scroll_event(&msg);
            return Err(msg);
        }
        self.fw = aw as u32;
        self.fh = ah as u32;
        self.is_rgb0 = rgb0 != 0;
        if let Some(frozen) = req.take_frozen(self.fw, self.fh) {
            return Ok(frozen);
        }
        let mut first = vec![255u8; (aw as usize) * (ah as usize) * 4];
        if unsafe { tomoyo_pw_rec_copy_latest(self.pw, first.as_mut_ptr(), first.len()) } == 0 {
            return Err("读取首帧画面失败".into());
        }
        normalize_frame_bgra(&mut first, self.is_rgb0);
        Ok(first)
    }
}

pub(crate) fn reopen_rd_or_screencast(req: &mut ScrollRequest) -> Result<(CaptureSource, Vec<u8>, Option<String>), SourceError> {
    let tok = saved_source(req, true);
    let restored = !tok.is_empty();
    match open_pipewire_source(req, true, tok) {
        Ok((src, first)) => Ok((src, first, None)),
        Err(SourceError::Failed(e)) => {
            log_scroll_event(&format!("upgrade_to_remote_desktop failed: {e}"));
            if restored { let _ = std::fs::remove_file(token_path(true)); }
            let (src, first) = open_pipewire_source(req, false, saved_source(req, false))?;
            Ok((src, first, Some(e)))
        }
        Err(e) => Err(e),
    }
}

pub(crate) fn open_initial_source(req: &mut ScrollRequest) -> Result<(CaptureSource, Vec<u8>), SourceError> {
    if std::env::var_os("WAYLAND_DISPLAY").is_some_and(|v| !v.is_empty()) {
        let tok = saved_source(req, true);
        if !tok.is_empty() {
            return open_pipewire_source(req, true, tok).or_else(|e| {
                let SourceError::Failed(e) = e else { return Err(e); };
                log_scroll_event(&format!("initial rd token fallback to screencast: {e}"));
                let _ = std::fs::remove_file(token_path(true));
                open_pipewire_source(req, false, saved_source(req, false))
            });
        }
        open_pipewire_source(req, false, saved_source(req, false))
    } else {
        let cr = req.rect.clamp_to(req.snap_w, req.snap_h);
        let (fw, fh) = (cr.w as u32, cr.h as u32);
        let first = if let Some(frozen) = req.take_frozen(fw, fh) {
            frozen
        } else {
            let mut live = Vec::new();
            grab_x11_crop(cr, &mut live).ok_or_else(|| SourceError::Failed("X11 长截图抓帧失败".into()))?;
            live
        };
        Ok((CaptureSource { has_wayland: false, pw: std::ptr::null_mut(), rd_active: true, is_rgb0: false, crop: cr, border: cr, fw, fh }, first))
    }
}

pub(crate) fn query_cursor_if_x11(has_wl: bool) -> Option<(i32, i32)> {
    if has_wl { return None; }
    let (mut cx, mut cy) = (0, 0);
    if unsafe { tomoyo_cap_x11_cursor_pos(&mut cx, &mut cy) } != 0 { Some((cx, cy)) } else { None }
}

pub(crate) fn emit_auto_action(
    has_wl: bool,
    rd_ok: bool,
    crop: ScreenRect,
    mon_reg: ScreenRect,
    act: crate::linux_scroll_session::AutoAction,
) -> bool {
    use crate::linux_scroll_session::AutoAction;
    match act {
        AutoAction::ScrollWheel { x, y, axis, steps, shift_mode } => {
            let horiz = i32::from(axis == ScrollAxis::Horizontal);
            let rx = ((x - mon_reg.x) as f64 / mon_reg.w.max(1) as f64).clamp(0.05, 0.95);
            let ry = ((y - mon_reg.y) as f64 / mon_reg.h.max(1) as f64).clamp(0.05, 0.95);
            let tx = crop.x as f64 + rx * crop.w as f64;
            let ty = crop.y as f64 + ry * crop.h as f64;
            if has_wl && rd_ok {
                unsafe { tomoyo_cap_rd_scroll_wheel(tx, ty, horiz, steps, i32::from(shift_mode)) != 0 }
            } else if !has_wl {
                unsafe { tomoyo_cap_x11_scroll_wheel(tx as i32, ty as i32, horiz, steps, i32::from(shift_mode)) != 0 }
            } else { false }
        }
        AutoAction::ScrollKey { axis } => {
            let horiz = i32::from(axis == ScrollAxis::Horizontal);
            if has_wl && rd_ok { unsafe { tomoyo_cap_rd_scroll_key(horiz) != 0 } }
            else if !has_wl { unsafe { tomoyo_cap_x11_scroll_key(horiz) != 0 } }
            else { false }
        }
        AutoAction::Stop(_) | AutoAction::None => true,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn request() -> ScrollRequest {
        ScrollRequest {
            rect: ScreenRect { x: 7, y: 2, w: 35, h: 33 },
            snap_w: 100, snap_h: 80, monitors: vec![], save_dir: String::new(),
            frozen: Some((35, 40, (0..35 * 40).flat_map(|i| [i as u8; 4]).collect())),
        }
    }

    #[test]
    fn clean_first_frame_trims_hud_and_odd_stride_only_once() {
        let mut req = request();
        let actual = req.take_frozen(34, 32).unwrap();
        let expected: Vec<u8> = (0..32).flat_map(|y| {
            (0..34).flat_map(move |x| [(35 * y + x) as u8; 4])
        }).collect();
        assert!(actual == expected);
        assert!(req.take_frozen(34, 32).is_none());
    }

    #[test]
    fn a_scaled_stream_never_reuses_the_unscaled_selection() {
        let mut req = request();
        assert!(req.take_frozen(70, 66).is_none());
        assert!(req.take_frozen(35, 33).is_none());
        assert!(request().take_frozen(34, 30).is_none());
    }
}
