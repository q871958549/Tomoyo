//! PipeWire (`ScreenCast` + `RemoteDesktop`) & X11 (`XTest` + `XGetImage`) source/input adapter.

use crate::linux_record::{load_matching_token, resolve_portal_crop, take_cstr};
use crate::linux_scroll::ScrollRequest;
use crate::linux_scroll_session::normalize_frame_bgra;
use crate::screen::ScreenRect;
use crate::stitch::ScrollAxis;
use std::ffi::{c_char, c_int, c_void, CString};
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use tomoyo_core::logs_dir;

static NEXT_GEN: AtomicU64 = AtomicU64::new(1);

unsafe extern "C" {
    fn tomoyo_cap_portal_screencast(cursor_mode: c_int, restore_tok: *const c_char, out_node: *mut u32, out_w: *mut c_int, out_h: *mut c_int, out_tok: *mut *mut c_char, out_err: *mut *mut c_char) -> c_int;
    fn tomoyo_cap_portal_close_session();
    fn tomoyo_cap_portal_remotedesktop_start(restore_tok: *const c_char, out_node: *mut u32, out_w: *mut c_int, out_h: *mut c_int, out_devices: *mut u32, out_tok: *mut *mut c_char, out_err: *mut *mut c_char) -> c_int;
    fn tomoyo_cap_portal_rd_close();
    fn tomoyo_cap_rd_scroll_wheel(x: f64, y: f64, horiz: c_int, steps: c_int, shift_mode: c_int) -> c_int;
    fn tomoyo_cap_rd_scroll_key(horiz: c_int) -> c_int;
    fn tomoyo_cap_x11_cursor_pos(ox: *mut c_int, oy: *mut c_int) -> c_int;
    fn tomoyo_cap_x11_scroll_wheel(x: c_int, y: c_int, horiz: c_int, steps: c_int, shift_mode: c_int) -> c_int;
    fn tomoyo_cap_x11_scroll_key(horiz: c_int) -> c_int;
    fn tomoyo_pw_rec_start(pw_fd: c_int, node_id: u32, cx: c_int, cy: c_int, cw: c_int, ch: c_int, fps: c_int) -> *mut c_void;
    fn tomoyo_pw_rec_wait_first(h: *mut c_void, timeout_ms: c_int, ow: *mut c_int, oh: *mut c_int, is_rgb0: *mut c_int) -> c_int;
    fn tomoyo_pw_rec_wait_next(h: *mut c_void, last_seq: u64, timeout_ms: c_int, dst: *mut u8, dst_len: usize, out_seq: *mut u64) -> c_int;
    fn tomoyo_pw_rec_copy_latest(h: *mut c_void, dst: *mut u8, dst_len: usize) -> c_int;
    fn tomoyo_pw_rec_error(h: *mut c_void) -> *const c_char;
    fn tomoyo_pw_rec_stop(h: *mut c_void);
    fn tomoyo_cap_x11_grab(ow: *mut c_int, oh: *mut c_int, olen: *mut usize) -> *mut u8;
    fn tomoyo_cap_free(p: *mut c_void);
}

pub(crate) fn log_scroll_event(msg: &str) {
    let _ = std::fs::create_dir_all(logs_dir());
    if let Ok(mut f) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(logs_dir().join("capture_scroll.log"))
    {
        use std::io::Write;
        let ts = chrono::Local::now().format("%H:%M:%S");
        let _ = writeln!(f, "[{ts}] {msg}");
    }
}

pub(crate) struct CaptureSource {
    pub session_gen: u64,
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

impl CaptureSource {
    pub fn close(&mut self) {
        if !self.pw.is_null() {
            unsafe { tomoyo_pw_rec_stop(self.pw); }
            self.pw = std::ptr::null_mut();
        }
        unsafe {
            tomoyo_cap_portal_rd_close();
            tomoyo_cap_portal_close_session();
        }
        self.rd_active = false;
    }

    pub fn wait_next_frame(&self, last_seq: &mut u64, scratch: &mut Vec<u8>) -> bool {
        if self.has_wayland {
            if self.pw.is_null() {
                std::thread::sleep(std::time::Duration::from_millis(40));
                return false;
            }
            scratch.resize((self.fw as usize) * (self.fh as usize) * 4, 255);
            let mut nseq = *last_seq;
            let rc = unsafe {
                tomoyo_pw_rec_wait_next(self.pw, *last_seq, 45, scratch.as_mut_ptr(), scratch.len(), &mut nseq)
            };
            if rc > 0 {
                *last_seq = nseq;
                normalize_frame_bgra(scratch, self.is_rgb0);
                return true;
            }
            false
        } else {
            std::thread::sleep(std::time::Duration::from_millis(42));
            grab_x11_crop(self.crop, scratch) == Some((self.fw, self.fh))
        }
    }
}

impl Drop for CaptureSource {
    fn drop(&mut self) { self.close(); }
}

pub(crate) fn rd_token_path() -> PathBuf {
    logs_dir().join("remotedesktop_token")
}

pub(crate) fn load_rd_token(sw: i32, sh: i32, monitors: &[ScreenRect]) -> String {
    let raw = std::fs::read_to_string(rd_token_path()).unwrap_or_default();
    let Some(rest) = raw.trim().strip_prefix("v2:") else { return String::new(); };
    let Some((dims, tok)) = rest.split_once(':') else { return String::new(); };
    let Some((ws, hs)) = dims.split_once('x') else { return String::new(); };
    let (Ok(tw), Ok(th)) = (ws.parse::<i32>(), hs.parse::<i32>()) else { return String::new(); };
    let ok_size = ((tw - sw).abs() <= 4 && (th - sh).abs() <= 4)
        || monitors.iter().any(|m| (m.w - tw).abs() <= 4 && (m.h - th).abs() <= 4);
    if ok_size && !tok.is_empty() { tok.to_string() } else { String::new() }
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

pub(crate) fn open_pipewire_source(req: &ScrollRequest, prefer_rd: bool, rd_tok_str: &str) -> Result<(CaptureSource, Vec<u8>), String> {
    let (mut node, mut sw, mut sh, mut devs) = (0u32, req.snap_w, req.snap_h, 0u32);
    let (mut new_tok, mut err_p) = (std::ptr::null_mut(), std::ptr::null_mut());
    let (fd, rd_ok) = if prefer_rd {
        let c_tok = CString::new(rd_tok_str).unwrap_or_default();
        let f = unsafe { tomoyo_cap_portal_remotedesktop_start(if rd_tok_str.is_empty() { std::ptr::null() } else { c_tok.as_ptr() }, &mut node, &mut sw, &mut sh, &mut devs, &mut new_tok, &mut err_p) };
        let nt = take_cstr(new_tok).filter(|s| !s.is_empty());
        if f >= 0 && node != 0 {
            if (devs & 2) == 0 {
                unsafe { tomoyo_cap_portal_rd_close(); }
                log_scroll_event("RemoteDesktop started without pointer device bit");
                return Err("未授予指针控制权限".into());
            }
            let _ = take_cstr(err_p);
            let _ = std::fs::create_dir_all(logs_dir());
            if let Some(t) = nt { let _ = std::fs::write(rd_token_path(), format!("v2:{sw}x{sh}:{t}")); }
            (f, true)
        } else {
            let err = take_cstr(err_p).unwrap_or_else(|| "RemoteDesktop 启动失败".into());
            log_scroll_event(&format!("RemoteDesktop start failed: {err}"));
            return Err(err);
        }
    } else {
        let sc_tok = load_matching_token(req.snap_w, req.snap_h, &req.monitors);
        let c_tok = CString::new(sc_tok.as_str()).unwrap_or_default();
        let f = unsafe { tomoyo_cap_portal_screencast(0, if sc_tok.is_empty() { std::ptr::null() } else { c_tok.as_ptr() }, &mut node, &mut sw, &mut sh, &mut new_tok, &mut err_p) };
        let nt = take_cstr(new_tok).filter(|s| !s.is_empty());
        if f < 0 || node == 0 {
            let err = take_cstr(err_p).unwrap_or_else(|| "Wayland ScreenCast 启动失败".into());
            log_scroll_event(&format!("ScreenCast start failed: {err}"));
            return Err(err);
        }
        let _ = take_cstr(err_p);
        let (_, _, save_sc) = resolve_portal_crop(req.rect, req.snap_w, req.snap_h, sw.max(16), sh.max(16), &req.monitors);
        let _ = std::fs::create_dir_all(logs_dir());
        if save_sc && let Some(t) = nt { let _ = std::fs::write(logs_dir().join("screencast_token"), format!("v2:{sw}x{sh}:{t}")); }
        (f, false)
    };
    let (sw, sh) = (sw.max(16), sh.max(16));
    let (crop, br_opt, _) = resolve_portal_crop(req.rect, req.snap_w, req.snap_h, sw, sh, &req.monitors);
    let pw = unsafe { tomoyo_pw_rec_start(fd, node, crop.x, crop.y, crop.w, crop.h, 30) };
    if pw.is_null() {
        unsafe { if rd_ok { tomoyo_cap_portal_rd_close(); } else { tomoyo_cap_portal_close_session(); } }
        return Err("PipeWire 长截图流初始化失败".into());
    }
    let (mut aw, mut ah, mut rgb0) = (0 as c_int, 0 as c_int, 0 as c_int);
    if unsafe { tomoyo_pw_rec_wait_first(pw, 5000, &mut aw, &mut ah, &mut rgb0) } == 0 || aw < 32 || ah < 32 {
        let ep = unsafe { tomoyo_pw_rec_error(pw) };
        let msg = if ep.is_null() { "未收到桌面画面帧".into() } else { unsafe { std::ffi::CStr::from_ptr(ep) }.to_string_lossy().into_owned() };
        unsafe { tomoyo_pw_rec_stop(pw); if rd_ok { tomoyo_cap_portal_rd_close(); } else { tomoyo_cap_portal_close_session(); } }
        log_scroll_event(&format!("PipeWire wait_first failed: {msg}"));
        return Err(msg);
    }
    let mut first = vec![255u8; (aw as usize) * (ah as usize) * 4];
    if unsafe { tomoyo_pw_rec_copy_latest(pw, first.as_mut_ptr(), first.len()) } == 0 {
        unsafe { tomoyo_pw_rec_stop(pw); if rd_ok { tomoyo_cap_portal_rd_close(); } else { tomoyo_cap_portal_close_session(); } }
        return Err("读取首帧画面失败".into());
    }
    normalize_frame_bgra(&mut first, rgb0 != 0);
    let session_gen = NEXT_GEN.fetch_add(1, Ordering::Relaxed);
    Ok((CaptureSource { session_gen, has_wayland: true, pw, rd_active: rd_ok, is_rgb0: rgb0 != 0, crop, border: br_opt.unwrap_or(crop), fw: aw as u32, fh: ah as u32 }, first))
}

pub(crate) struct ReopenOutcome {
    pub rd_ok: bool,
    pub dims: Option<(u32, u32)>,
    pub first: Option<Vec<u8>>,
    pub rd_err: Option<String>,
    pub err: Option<String>,
}

pub(crate) fn reopen_rd_or_screencast(src: &mut CaptureSource, req: &ScrollRequest) -> ReopenOutcome {
    src.close();
    let mut tok = load_rd_token(req.snap_w, req.snap_h, &req.monitors);
    let mut rd_err: Option<String> = None;
    let res = open_pipewire_source(req, true, &tok).or_else(|e| {
        log_scroll_event(&format!("upgrade_to_remote_desktop failed: {e}"));
        rd_err = Some(e);
        if !tok.is_empty() { let _ = std::fs::remove_file(rd_token_path()); tok.clear(); }
        open_pipewire_source(req, false, "")
    });
    match res {
        Ok((ns, first)) => {
            let (rd_ok, dims) = (ns.rd_active, (ns.fw, ns.fh));
            *src = ns;
            ReopenOutcome { rd_ok, dims: Some(dims), first: Some(first), rd_err, err: None }
        }
        Err(e) => ReopenOutcome { rd_ok: false, dims: None, first: None, rd_err, err: Some(e) },
    }
}

pub(crate) fn open_initial_source(req: &ScrollRequest) -> Result<(CaptureSource, Vec<u8>), String> {
    if std::env::var_os("WAYLAND_DISPLAY").is_some_and(|v| !v.is_empty()) {
        let tok = load_rd_token(req.snap_w, req.snap_h, &req.monitors);
        if !tok.is_empty() {
            return open_pipewire_source(req, true, &tok).or_else(|e| {
                log_scroll_event(&format!("initial rd token fallback to screencast: {e}"));
                let _ = std::fs::remove_file(rd_token_path());
                open_pipewire_source(req, false, "")
            });
        }
        open_pipewire_source(req, false, "")
    } else {
        let cr = req.rect.clamp_to(req.snap_w, req.snap_h);
        let mut first = Vec::new();
        let (fw, fh) = grab_x11_crop(cr, &mut first).ok_or_else(|| "X11 长截图抓帧失败".to_string())?;
        let session_gen = NEXT_GEN.fetch_add(1, Ordering::Relaxed);
        Ok((CaptureSource { session_gen, has_wayland: false, pw: std::ptr::null_mut(), rd_active: true, is_rgb0: false, crop: cr, border: cr, fw, fh }, first))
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
) {
    use crate::linux_scroll_session::AutoAction;
    match act {
        AutoAction::ScrollWheel { x, y, axis, steps, shift_mode } => {
            let horiz = i32::from(axis == ScrollAxis::Horizontal);
            let rx = ((x - mon_reg.x) as f64 / mon_reg.w.max(1) as f64).clamp(0.05, 0.95);
            let ry = ((y - mon_reg.y) as f64 / mon_reg.h.max(1) as f64).clamp(0.05, 0.95);
            let tx = crop.x as f64 + rx * crop.w as f64;
            let ty = crop.y as f64 + ry * crop.h as f64;
            if has_wl && rd_ok {
                unsafe { tomoyo_cap_rd_scroll_wheel(tx, ty, horiz, steps, i32::from(shift_mode)); }
            } else if !has_wl {
                unsafe { tomoyo_cap_x11_scroll_wheel(tx as i32, ty as i32, horiz, steps, i32::from(shift_mode)); }
            }
        }
        AutoAction::ScrollKey { axis } => {
            let horiz = i32::from(axis == ScrollAxis::Horizontal);
            if has_wl && rd_ok { unsafe { tomoyo_cap_rd_scroll_key(horiz); } }
            else if !has_wl { unsafe { tomoyo_cap_x11_scroll_key(horiz); } }
        }
        AutoAction::Stop(_) | AutoAction::None => {}
    }
}
