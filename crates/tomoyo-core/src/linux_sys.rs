//! Safe Rust wrappers around Linux C shims (`libcurl`, `fontconfig`, `gdk-pixbuf`, `libsecret`, `GDBus`).

#[path = "linux_sys_desktop.rs"]
mod desktop;

pub use desktop::*;

use std::ffi::{c_char, c_int, c_void, CStr, CString};

type BytesCb = unsafe extern "C" fn(*mut c_void, *const u8, usize) -> usize;
type ProgCb = unsafe extern "C" fn(*mut c_void, u64, u64) -> c_int;
type StrCb = unsafe extern "C" fn(*mut c_void, *const c_char, usize);

unsafe extern "C" {
    fn tomoyo_curl_perform(
        method: *const c_char,
        url: *const c_char,
        headers_nl: *const c_char,
        post_body: *const u8,
        post_len: usize,
        timeout_ms: u32,
        follow_redirects: c_int,
        nobody: c_int,
        body_cb: BytesCb,
        hdr_cb: BytesCb,
        prog_cb: Option<ProgCb>,
        ctx: *mut c_void,
        out_status: *mut u16,
        final_url_cb: Option<StrCb>,
        err_buf: *mut c_char,
        err_buf_len: usize,
    ) -> c_int;
}

pub struct CurlReqOutcome {
    pub status_code: u16,
    pub body: Vec<u8>,
    pub final_url: String,
    pub etag: Option<String>,
    pub location: Option<String>,
    pub content_length: Option<u64>,
}

type ChunkSink<'a> = &'a mut dyn FnMut(&[u8]) -> Result<(), String>;
type ProgressSink<'a> = &'a mut dyn FnMut(u64, Option<u64>);

struct CaptureCtx<'a> {
    body: Option<&'a mut Vec<u8>>,
    max_bytes: usize,
    sink: Option<ChunkSink<'a>>,
    prog: Option<ProgressSink<'a>>,
    last_emit: u64,
    write_err: Option<String>,
    final_url: String,
    etag: Option<String>,
    location: Option<String>,
    content_length: Option<u64>,
}

unsafe extern "C" fn on_body_bytes(ctx: *mut c_void, data: *const u8, len: usize) -> usize {
    let st = unsafe { &mut *(ctx as *mut CaptureCtx<'_>) };
    let slice = unsafe { std::slice::from_raw_parts(data, len) };
    if let Some(sink) = st.sink.as_deref_mut() {
        if let Err(e) = sink(slice) {
            st.write_err = Some(e);
            return 0;
        }
        return len;
    }
    if let Some(buf) = st.body.as_deref_mut() {
        let rem = st.max_bytes.saturating_sub(buf.len());
        let take = len.min(rem);
        buf.extend_from_slice(&slice[..take]);
        return len;
    }
    len
}

unsafe extern "C" fn on_header_bytes(ctx: *mut c_void, data: *const u8, len: usize) -> usize {
    let st = unsafe { &mut *(ctx as *mut CaptureCtx<'_>) };
    let line = String::from_utf8_lossy(unsafe { std::slice::from_raw_parts(data, len) });
    if let Some((k, v)) = line.split_once(':') {
        let kl = k.trim().to_ascii_lowercase();
        let val = v.trim();
        match kl.as_str() {
            "etag" if !val.is_empty() => st.etag = Some(val.to_string()),
            "location" if !val.is_empty() => st.location = Some(val.to_string()),
            "content-length" => st.content_length = val.parse::<u64>().ok(),
            _ => {}
        }
    }
    len
}

unsafe extern "C" fn on_progress(ctx: *mut c_void, dl_now: u64, dl_total: u64) -> c_int {
    let st = unsafe { &mut *(ctx as *mut CaptureCtx<'_>) };
    if let Some(cb) = st.prog.as_deref_mut()
        && (dl_now == 0 || dl_now >= st.last_emit + 64 * 1024 || (dl_total > 0 && dl_now >= dl_total))
    {
        st.last_emit = dl_now;
        cb(dl_now, (dl_total > 0).then_some(dl_total));
    }
    0
}

unsafe extern "C" fn on_final_url(ctx: *mut c_void, s: *const c_char, len: usize) {
    let st = unsafe { &mut *(ctx as *mut CaptureCtx<'_>) };
    let bytes = unsafe { std::slice::from_raw_parts(s as *const u8, len) };
    st.final_url = String::from_utf8_lossy(bytes).into_owned();
}

#[allow(clippy::too_many_arguments)]
pub fn curl_request(
    method: &str,
    url: &str,
    headers: &[(&str, &str)],
    post_body: Option<&[u8]>,
    timeout_ms: u32,
    max_bytes: usize,
    follow_redirects: bool,
    nobody: bool,
) -> Result<CurlReqOutcome, String> {
    let mut body = Vec::new();
    let (status, final_url, etag, location, content_length) = {
        let mut ctx = CaptureCtx {
            body: Some(&mut body),
            max_bytes,
            sink: None,
            prog: None,
            last_emit: 0,
            write_err: None,
            final_url: url.to_string(),
            etag: None,
            location: None,
            content_length: None,
        };
        let status = run_curl_inner(
            method,
            url,
            headers,
            post_body,
            timeout_ms,
            follow_redirects,
            nobody,
            false,
            &mut ctx,
        )?;
        (status, ctx.final_url, ctx.etag, ctx.location, ctx.content_length)
    };
    Ok(CurlReqOutcome {
        status_code: status,
        body,
        final_url,
        etag,
        location,
        content_length,
    })
}

#[allow(clippy::too_many_arguments)]
pub fn curl_stream_download(
    url: &str,
    timeout_ms: u32,
    sink: &mut dyn FnMut(&[u8]) -> Result<(), String>,
    prog: &mut dyn FnMut(u64, Option<u64>),
) -> Result<(u16, Option<u64>), String> {
    let mut ctx = CaptureCtx {
        body: None,
        max_bytes: 0,
        sink: Some(sink),
        prog: Some(prog),
        last_emit: 0,
        write_err: None,
        final_url: url.to_string(),
        etag: None,
        location: None,
        content_length: None,
    };
    let status = run_curl_inner("GET", url, &[], None, timeout_ms, true, false, true, &mut ctx)?;
    if let Some(err) = ctx.write_err {
        return Err(err);
    }
    Ok((status, ctx.content_length))
}

#[allow(clippy::too_many_arguments)]
fn run_curl_inner(
    method: &str,
    url: &str,
    headers: &[(&str, &str)],
    post_body: Option<&[u8]>,
    timeout_ms: u32,
    follow_redirects: bool,
    nobody: bool,
    with_prog: bool,
    ctx: &mut CaptureCtx<'_>,
) -> Result<u16, String> {
    let c_method = CString::new(method).map_err(|_| "invalid HTTP method")?;
    let c_url = CString::new(url).map_err(|_| "invalid URL")?;
    let hdr_str: String = headers
        .iter()
        .map(|(k, v)| format!("{k}: {v}"))
        .collect::<Vec<_>>()
        .join("\n");
    let c_hdr = CString::new(hdr_str).map_err(|_| "invalid HTTP header")?;
    let mut status = 0u16;
    let mut err_buf = [0 as c_char; 256];
    let rc = unsafe {
        tomoyo_curl_perform(
            c_method.as_ptr(),
            c_url.as_ptr(),
            c_hdr.as_ptr(),
            post_body.map_or(std::ptr::null(), |b| b.as_ptr()),
            post_body.map_or(0, |b| b.len()),
            timeout_ms,
            c_int::from(follow_redirects),
            c_int::from(nobody),
            on_body_bytes,
            on_header_bytes,
            with_prog.then_some(on_progress as ProgCb),
            (ctx as *mut CaptureCtx<'_>).cast::<c_void>(),
            &mut status,
            Some(on_final_url),
            err_buf.as_mut_ptr(),
            err_buf.len(),
        )
    };
    if rc != 0 {
        let msg = unsafe { CStr::from_ptr(err_buf.as_ptr()) }
            .to_string_lossy()
            .into_owned();
        return Err(if msg.is_empty() { format!("libcurl error {rc}") } else { msg });
    }
    Ok(status)
}
