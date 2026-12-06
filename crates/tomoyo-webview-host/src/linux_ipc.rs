//! Linux GTK/WebKitGTK single-instance Unix domain socket IPC & JS evaluation bridge.

use crate::linux_workers::{tomoyo_wv_eval_js, HostChannel};
use std::ffi::{c_void, CString};
use std::io::{BufRead, BufReader, Write};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::PathBuf;
use std::sync::atomic::Ordering;
use std::sync::Arc;
use tomoyo_core::TomoyoConfig;

pub fn eval_dispatch_json(wv: *mut c_void, json: &str) {
    if wv.is_null() {
        return;
    }
    if let Some(q_json) = json.strip_prefix("__TOMOYO_REACTIVATE__:") {
        let script = format!("window.tomoyo && window.tomoyo.__reactivate && window.tomoyo.__reactivate({q_json});");
        if let Ok(cs) = CString::new(script) {
            unsafe { tomoyo_wv_eval_js(wv, cs.as_ptr()); }
        }
        return;
    }
    if let Some(r_json) = json.strip_prefix("__TOMOYO_NAVIGATE_ROUTE__:") {
        let script = format!("window.__TOMOYO_NAVIGATE_ROUTE__ && window.__TOMOYO_NAVIGATE_ROUTE__({r_json});");
        if let Ok(cs) = CString::new(script) {
            unsafe { tomoyo_wv_eval_js(wv, cs.as_ptr()); }
        }
        return;
    }
    let quoted = serde_json::to_string(json).unwrap_or_else(|_| "\"{}\"".into());
    let script = format!("window.__tomoyoDispatchHostEvent && window.__tomoyoDispatchHostEvent({quoted});");
    if let Ok(cs) = CString::new(script) {
        unsafe { tomoyo_wv_eval_js(wv, cs.as_ptr()); }
    }
}

pub struct SocketGuard(pub Option<PathBuf>);
impl Drop for SocketGuard {
    fn drop(&mut self) {
        if let Some(p) = &self.0 {
            let _ = std::fs::remove_file(p);
        }
    }
}

pub fn try_acquire_instance(
    mode_tag: &str,
    plugin_query: Option<&str>,
    settings_route: Option<&str>,
    ch: &Arc<HostChannel>,
) -> Result<SocketGuard, ()> {
    unsafe extern "C" {
        fn getuid() -> u32;
    }
    let dir = std::env::var_os("XDG_RUNTIME_DIR")
        .map(PathBuf::from)
        .filter(|p| p.is_dir())
        .unwrap_or_else(std::env::temp_dir);
    let path = dir.join(format!("tomoyo-wv-{}-{mode_tag}.sock", unsafe { getuid() }));
    if let Ok(mut stream) = UnixStream::connect(&path) {
        if let Some(q) = plugin_query {
            let jq = serde_json::to_string(q).unwrap_or_else(|_| "\"\"".into());
            let _ = stream.write_all(format!("activate_plugin:{jq}\n").as_bytes());
        } else if let Some(r) = settings_route.map(str::trim).filter(|s| !s.is_empty()) {
            let jr = serde_json::to_string(r).unwrap_or_else(|_| "\"\"".into());
            let _ = stream.write_all(format!("navigate_route:{jr}\n").as_bytes());
        } else {
            let _ = stream.write_all(b"activate\n");
        }
        return Err(());
    }
    let _ = std::fs::remove_file(&path);
    let Ok(listener) = UnixListener::bind(&path) else {
        return Ok(SocketGuard(None));
    };
    let c = Arc::clone(ch);
    let _ = std::thread::Builder::new().name("tomoyo-wv-ipc".into()).spawn(move || {
        for conn in listener.incoming() {
            if !c.alive.load(Ordering::SeqCst) {
                break;
            }
            if let Ok(stream) = conn {
                let mut cmd = String::new();
                let _ = BufReader::new(stream).read_line(&mut cmd);
                let t = TomoyoConfig::load_or_create().theme;
                let mode = if t.eq_ignore_ascii_case("light") { 0 } else if t.eq_ignore_ascii_case("midnight") { 2 } else { 1 };
                c.desired_theme.store(mode, Ordering::SeqCst);
                let trimmed = cmd.trim();
                if let Some(q_json) = trimmed.strip_prefix("activate_plugin:") {
                    c.push(format!("__TOMOYO_REACTIVATE__:{q_json}"));
                } else if let Some(r_json) = trimmed.strip_prefix("navigate_route:") {
                    c.push(format!("__TOMOYO_NAVIGATE_ROUTE__:{r_json}"));
                }
                c.request_present();
            }
        }
    });
    Ok(SocketGuard(Some(path)))
}
