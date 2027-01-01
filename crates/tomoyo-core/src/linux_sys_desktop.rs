//! Linux desktop FFI helpers: Fontconfig, `gdk-pixbuf`, `libsecret`, and KDE D-Bus.

use std::ffi::{c_char, c_int, c_void, CStr, CString};
use std::path::Path;

type BytesCb = unsafe extern "C" fn(*mut c_void, *const u8, usize) -> usize;
type StrCb = unsafe extern "C" fn(*mut c_void, *const c_char, usize);
type WinCb = unsafe extern "C" fn(*mut c_void, *const c_char, *const c_char, *const c_char);

unsafe extern "C" {
    fn tomoyo_fc_add_font(path: *const c_char) -> c_int;
    fn tomoyo_fc_clear_fonts();
    fn tomoyo_fc_list_families(cb: StrCb, ctx: *mut c_void) -> c_int;
    fn tomoyo_decode_image_rgba(
        path: *const c_char,
        max_w: c_int,
        max_h: c_int,
        out_src_w: *mut u32,
        out_src_h: *mut u32,
        out_dst_w: *mut u32,
        out_dst_h: *mut u32,
        rgba_cb: BytesCb,
        ctx: *mut c_void,
    ) -> c_int;
    fn tomoyo_secret_store(key: *const c_char, val: *const c_char) -> c_int;
    fn tomoyo_secret_lookup(key: *const c_char, out_cb: StrCb, ctx: *mut c_void) -> c_int;
    fn tomoyo_secret_clear(key: *const c_char) -> c_int;
    fn tomoyo_dbus_krunner_windows(cb: WinCb, ctx: *mut c_void) -> c_int;
    fn tomoyo_dbus_krunner_run(match_id: *const c_char) -> c_int;
    fn tomoyo_dbus_reveal_file(file_uri: *const c_char) -> c_int;
    fn tomoyo_dbus_klipper_get(cb: StrCb, ctx: *mut c_void) -> c_int;
}

pub fn fc_add_font(path: &Path) -> bool {
    let Ok(c_path) = CString::new(path.to_string_lossy().as_bytes()) else { return false; };
    unsafe { tomoyo_fc_add_font(c_path.as_ptr()) != 0 }
}

pub fn fc_clear_fonts() {
    unsafe { tomoyo_fc_clear_fonts(); }
}

pub fn fc_list_font_families() -> Vec<String> {
    use std::collections::HashSet;
    struct Collect {
        seen: HashSet<String>,
        out: Vec<String>,
    }
    unsafe extern "C" fn on_fam(ctx: *mut c_void, s: *const c_char, len: usize) {
        if ctx.is_null() || s.is_null() || len == 0 {
            return;
        }
        let c = unsafe { &mut *(ctx as *mut Collect) };
        let raw = unsafe { std::slice::from_raw_parts(s.cast::<u8>(), len) };
        let name = String::from_utf8_lossy(raw).trim().to_string();
        if !name.is_empty() && !name.starts_with('@') && !name.starts_with('.') {
            let key = name.to_ascii_lowercase();
            if c.seen.insert(key) {
                c.out.push(name);
            }
        }
    }
    let mut col = Collect {
        seen: HashSet::new(),
        out: Vec::new(),
    };
    unsafe {
        tomoyo_fc_list_families(on_fam, (&mut col as *mut Collect).cast());
    }
    col.out
}

unsafe extern "C" fn collect_rgba_row(ctx: *mut c_void, data: *const u8, len: usize) -> usize {
    let buf = unsafe { &mut *(ctx as *mut Vec<u8>) };
    buf.extend_from_slice(unsafe { std::slice::from_raw_parts(data, len) });
    len
}

pub fn decode_image_rgba(path: &Path, max_w: u32, max_h: u32) -> Option<(u32, u32, u32, u32, Vec<u8>)> {
    let c_path = CString::new(path.to_string_lossy().as_bytes()).ok()?;
    let (mut sw, mut sh, mut dw, mut dh) = (0u32, 0u32, 0u32, 0u32);
    let mut rgba = Vec::new();
    let ok = unsafe {
        tomoyo_decode_image_rgba(
            c_path.as_ptr(),
            max_w as c_int,
            max_h as c_int,
            &mut sw,
            &mut sh,
            &mut dw,
            &mut dh,
            collect_rgba_row,
            (&mut rgba as *mut Vec<u8>).cast::<c_void>(),
        )
    };
    (ok != 0 && dw > 0 && dh > 0 && rgba.len() == (dw * dh * 4) as usize)
        .then_some((sw, sh, dw, dh, rgba))
}

unsafe extern "C" fn collect_str(ctx: *mut c_void, s: *const c_char, len: usize) {
    let out = unsafe { &mut *(ctx as *mut String) };
    let bytes = unsafe { std::slice::from_raw_parts(s as *const u8, len) };
    out.push_str(&String::from_utf8_lossy(bytes));
}

pub fn secret_store(key: &str, val: &str) -> bool {
    let (Ok(ck), Ok(cv)) = (CString::new(key), CString::new(val)) else { return false; };
    unsafe { tomoyo_secret_store(ck.as_ptr(), cv.as_ptr()) != 0 }
}

pub fn secret_lookup(key: &str) -> Option<String> {
    let ck = CString::new(key).ok()?;
    let mut out = String::new();
    let ok = unsafe {
        tomoyo_secret_lookup(ck.as_ptr(), collect_str, (&mut out as *mut String).cast::<c_void>())
    };
    (ok != 0 && !out.is_empty()).then_some(out)
}

pub fn secret_clear(key: &str) -> bool {
    let Ok(ck) = CString::new(key) else { return false; };
    unsafe { tomoyo_secret_clear(ck.as_ptr()) != 0 }
}

unsafe extern "C" fn collect_krunner_win(
    ctx: *mut c_void,
    id: *const c_char,
    title: *const c_char,
    app_id: *const c_char,
) {
    let out = unsafe { &mut *(ctx as *mut Vec<(String, String, String)>) };
    let sid = unsafe { CStr::from_ptr(id) }.to_string_lossy().into_owned();
    let stitle = unsafe { CStr::from_ptr(title) }.to_string_lossy().into_owned();
    let sapp = unsafe { CStr::from_ptr(app_id) }.to_string_lossy().into_owned();
    out.push((sid, stitle, sapp));
}

pub fn dbus_krunner_windows() -> Option<Vec<(String, String, String)>> {
    let mut out = Vec::new();
    let ok = unsafe {
        tomoyo_dbus_krunner_windows(
            collect_krunner_win,
            (&mut out as *mut Vec<(String, String, String)>).cast::<c_void>(),
        )
    };
    (ok != 0).then_some(out)
}

pub fn dbus_krunner_run(match_id: &str) -> bool {
    let Ok(cid) = CString::new(match_id) else { return false; };
    unsafe { tomoyo_dbus_krunner_run(cid.as_ptr()) != 0 }
}

pub fn dbus_reveal_file(path: &str) -> bool {
    let uri = if path.starts_with("file://") {
        path.to_string()
    } else {
        format!("file://{path}")
    };
    let Ok(curi) = CString::new(uri) else { return false; };
    unsafe { tomoyo_dbus_reveal_file(curi.as_ptr()) != 0 }
}

pub fn dbus_klipper_get() -> Option<String> {
    let mut out = String::new();
    let ok = unsafe {
        tomoyo_dbus_klipper_get(collect_str, (&mut out as *mut String).cast::<c_void>())
    };
    (ok != 0).then_some(out)
}
