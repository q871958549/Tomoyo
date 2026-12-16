//! Zero-bloat HTTPS GET/POST & streaming download helper built directly on Windows native `WinHTTP`.
//!
//! Uses the OS certificate store & automatic system proxy, follows HTTPS redirects,
//! reads response headers (`ETag`, `Location`, `Content-Length`, `WINHTTP_OPTION_URL`),
//! and enforces strict timeouts + size caps without pulling reqwest/hyper/tokio.

mod download;
#[cfg(target_os = "linux")]
mod linux;
#[cfg(windows)]
mod win;

pub use download::{http_download_to_file, http_download_to_file_with_progress};
#[cfg(target_os = "linux")]
pub use linux::{
    http_get, http_get_detailed, http_get_with_headers, http_head_redirect, http_post_bytes,
};
#[cfg(windows)]
use win::open_http_stream;
#[cfg(windows)]
pub use win::{
    http_get, http_get_detailed, http_get_with_headers, http_head_redirect, http_post_bytes,
};

#[derive(Debug, Clone)]
pub struct HttpResponse {
    pub status_code: u16,
    pub body: Vec<u8>,
}

impl HttpResponse {
    pub fn text_lossy(&self) -> String {
        String::from_utf8_lossy(&self.body).into_owned()
    }
}

#[derive(Debug, Clone)]
pub struct HttpDetailedResponse {
    pub status_code: u16,
    pub body: Vec<u8>,
    pub final_url: String,
    pub etag: Option<String>,
    pub location: Option<String>,
    pub content_length: Option<u64>,
}

impl HttpDetailedResponse {
    pub fn text_lossy(&self) -> String {
        String::from_utf8_lossy(&self.body).into_owned()
    }
}

#[cfg(all(not(windows), not(target_os = "linux")))]
pub fn http_get(_url: &str, _timeout_ms: u32, _max_bytes: usize) -> Result<HttpResponse, String> {
    Err("HTTP client is only implemented for Windows and Linux".into())
}

#[cfg(all(not(windows), not(target_os = "linux")))]
pub fn http_get_with_headers(
    _url: &str,
    _headers: &[(&str, &str)],
    _timeout_ms: u32,
    _max_bytes: usize,
) -> Result<HttpResponse, String> {
    Err("HTTP client is only implemented for Windows and Linux".into())
}

#[cfg(all(not(windows), not(target_os = "linux")))]
pub fn http_get_detailed(
    _url: &str,
    _headers: &[(&str, &str)],
    _timeout_ms: u32,
    _max_bytes: usize,
) -> Result<HttpDetailedResponse, String> {
    Err("HTTP client is only implemented for Windows and Linux".into())
}

#[cfg(all(not(windows), not(target_os = "linux")))]
pub fn http_head_redirect(_url: &str, _timeout_ms: u32) -> Result<HttpDetailedResponse, String> {
    Err("HTTP client is only implemented for Windows and Linux".into())
}

#[cfg(all(not(windows), not(target_os = "linux")))]
pub fn http_post_bytes(
    _url: &str,
    _headers: &[(&str, &str)],
    _body: &[u8],
    _timeout_ms: u32,
    _max_bytes: usize,
) -> Result<HttpResponse, String> {
    Err("HTTP client is only implemented for Windows and Linux".into())
}
