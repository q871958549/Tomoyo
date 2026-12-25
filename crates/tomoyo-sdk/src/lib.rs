//! Ergonomic Rust SDK for authoring out-of-process STDIO JSON-RPC 2.0 plugins for
//! **Tomoyo Launcher** (`github.com/q871958549/Tomoyo`).
//!
//! Plugins run on demand, stay isolated (Linux process groups + `PR_SET_PDEATHSIG` /
//! Windows Job Objects), and exit after idle timeout for 0 MB idle memory overhead.
//! Supports Protocol v3 (`PROTOCOL_VERSION = 3`), including declarative hotkeys,
//! events ([`TomoyoPlugin::on_event`]), typed settings, encrypted secrets, and Hybrid
//! WebView-to-backend RPC ([`TomoyoPlugin::call`]).
//!
//! Example:
//! ```no_run
//! use tomoyo_sdk::{TomoyoPlugin, PluginMeta, QueryContext, ResultItem, ExecuteRequest, ExecuteResponse};
//!
//! struct MyPlugin;
//! impl TomoyoPlugin for MyPlugin {
//!     fn meta(&self) -> PluginMeta { PluginMeta::new("My Plugin", "0.1.0") }
//!     fn query(&self, _ctx: &QueryContext) -> Vec<ResultItem> { vec![] }
//! }
//! fn main() { tomoyo_sdk::run(MyPlugin); }
//! ```

#![warn(missing_docs)]

pub use tomoyo_protocol::*;

use std::io::{self, BufRead, Write};

/// Plugin identity metadata returned during `tomoyo/handshake`.
#[derive(Debug, Clone)]
pub struct PluginMeta {
    /// Human-readable plugin name displayed by the host.
    pub name: String,
    /// Semantic version string (e.g. `"0.1.0"`).
    pub version: String,
}

impl PluginMeta {
    /// Constructs a [`PluginMeta`] value from `name` and `version`.
    pub fn new(name: impl Into<String>, version: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            version: version.into(),
        }
    }
}

/// Trait implemented by out-of-process STDIO JSON-RPC 2.0 plugins for Tomoyo Launcher.
pub trait TomoyoPlugin {
    /// Returns plugin metadata echoed in the `tomoyo/handshake` response.
    fn meta(&self) -> PluginMeta;
    /// Handles a `tomoyo/query` request and returns ranked launcher result items.
    fn query(&self, ctx: &QueryContext) -> Vec<ResultItem>;
    /// Handles a `tomoyo/execute` action invocation (no-op by default).
    fn execute(&self, _req: &ExecuteRequest) -> ExecuteResponse {
        ExecuteResponse::default()
    }
    /// Protocol v2 optional event hook (`tomoyo/event`, e.g. clipboard or plugin hotkey).
    fn on_event(&self, _ev: &PluginEventPayload) -> ExecuteResponse {
        ExecuteResponse::default()
    }
    /// Protocol v3 optional Hybrid RPC handler (`tomoyo/call` invoked by `window.tomoyo.callPlugin`).
    fn call(&self, req: &PluginCallRequest) -> Result<serde_json::Value, String> {
        Err(format!("unsupported plugin RPC method `{}`", req.method))
    }
}

/// Runs the newline-delimited JSON-RPC 2.0 stdio event loop for a Tomoyo plugin.
pub fn run<P: TomoyoPlugin>(plugin: P) {
    let stdin = io::stdin();
    let stdout = io::stdout();
    let out = io::BufWriter::new(stdout.lock());
    run_with_io(plugin, stdin.lock(), out);
}

/// Runs the JSON-RPC 2.0 plugin loop against caller-supplied `BufRead` / `Write` streams.
pub fn run_with_io<P: TomoyoPlugin, R: BufRead, W: Write>(plugin: P, reader: R, mut out: W) {
    let meta = plugin.meta();

    for line in reader.lines() {
        let Ok(line) = line else { break };
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let req: JsonRpcRequest = match serde_json::from_str(trimmed) {
            Ok(r) => r,
            Err(e) => {
                let resp = JsonRpcResponse::err(0, -32700, format!("parse error: {e}"));
                let _ = write_response(&mut out, &resp);
                continue;
            }
        };

        let mut should_exit = false;
        let resp = match req.method.as_str() {
            METHOD_HANDSHAKE => {
                let res = HandshakeResult {
                    protocol_version: PROTOCOL_VERSION,
                    name: meta.name.clone(),
                    version: meta.version.clone(),
                };
                JsonRpcResponse::ok(req.id, serde_json::to_value(res).unwrap())
            }
            METHOD_QUERY => match serde_json::from_value::<QueryContext>(req.params) {
                Ok(ctx) => {
                    let items = plugin.query(&ctx);
                    JsonRpcResponse::ok(
                        req.id,
                        serde_json::to_value(QueryResponse { items }).unwrap(),
                    )
                }
                Err(e) => JsonRpcResponse::err(req.id, -32602, format!("invalid query params: {e}")),
            },
            METHOD_EXECUTE => match serde_json::from_value::<ExecuteRequest>(req.params) {
                Ok(exec_req) => {
                    let res = plugin.execute(&exec_req);
                    JsonRpcResponse::ok(req.id, serde_json::to_value(res).unwrap())
                }
                Err(e) => {
                    JsonRpcResponse::err(req.id, -32602, format!("invalid execute params: {e}"))
                }
            },
            METHOD_EVENT => match serde_json::from_value::<PluginEventPayload>(req.params) {
                Ok(ev) => {
                    let res = plugin.on_event(&ev);
                    JsonRpcResponse::ok(req.id, serde_json::to_value(res).unwrap())
                }
                Err(e) => JsonRpcResponse::err(req.id, -32602, format!("invalid event params: {e}")),
            },
            METHOD_CALL => match serde_json::from_value::<PluginCallRequest>(req.params) {
                Ok(call_req) => match plugin.call(&call_req) {
                    Ok(val) => JsonRpcResponse::ok(req.id, val),
                    Err(msg) => JsonRpcResponse::err(req.id, -32000, msg),
                },
                Err(e) => JsonRpcResponse::err(req.id, -32602, format!("invalid call params: {e}")),
            },
            METHOD_SHUTDOWN => {
                should_exit = true;
                JsonRpcResponse::ok(req.id, serde_json::json!({ "ok": true }))
            }
            other => JsonRpcResponse::err(req.id, -32601, format!("unknown method: {other}")),
        };

        if write_response(&mut out, &resp).is_err() || should_exit {
            break;
        }
    }
}

fn write_response<W: Write>(out: &mut W, resp: &JsonRpcResponse) -> io::Result<()> {
    let json = serde_json::to_string(resp).unwrap_or_else(|_| "{}".to_string());
    out.write_all(json.as_bytes())?;
    out.write_all(b"\n")?;
    out.flush()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    struct EchoPlugin;
    impl TomoyoPlugin for EchoPlugin {
        fn meta(&self) -> PluginMeta {
            PluginMeta::new("Echo", "1.2.3")
        }
        fn query(&self, ctx: &QueryContext) -> Vec<ResultItem> {
            vec![ResultItem {
                id: format!("id:{}", ctx.trimmed),
                provider_id: "test".into(),
                title: ctx.trimmed.clone(),
                subtitle: String::new(),
                category: ResultCategory::Plugin,
                score: 100,
                icon: IconSpec::Monogram("E".into()),
                badge: None,
                copy_text: None,
                actions: vec![],
                preview: None,
            }]
        }
        fn execute(&self, req: &ExecuteRequest) -> ExecuteResponse {
            ExecuteResponse { toast: Some(format!("exec:{}", req.action_id)), ..Default::default() }
        }
        fn on_event(&self, ev: &PluginEventPayload) -> ExecuteResponse {
            ExecuteResponse { toast: Some(format!("ev:{:?}", ev.event)), ..Default::default() }
        }
        fn call(&self, req: &PluginCallRequest) -> Result<serde_json::Value, String> {
            if req.method == "ping" { Ok(serde_json::json!({ "pong": req.params })) }
            else { Err(format!("no method {}", req.method)) }
        }
    }

    #[test]
    fn jsonrpc_roundtrip_covers_all_methods_errors_and_shutdown() {
        let reqs = [
            serde_json::json!({"jsonrpc":"2.0","id":1,"method":METHOD_HANDSHAKE,"params":{}}).to_string(),
            serde_json::json!({"jsonrpc":"2.0","id":2,"method":METHOD_QUERY,"params":QueryContext::new("hi", 1, 5)}).to_string(),
            serde_json::json!({"jsonrpc":"2.0","id":3,"method":METHOD_QUERY,"params":"bad"}).to_string(),
            serde_json::json!({"jsonrpc":"2.0","id":4,"method":METHOD_EXECUTE,"params":{"action_id":"act","payload":{}}}).to_string(),
            serde_json::json!({"jsonrpc":"2.0","id":5,"method":METHOD_EVENT,"params":{"event":"clipboard_text","data":{}}}).to_string(),
            serde_json::json!({"jsonrpc":"2.0","id":6,"method":METHOD_CALL,"params":{"method":"ping","params":42}}).to_string(),
            serde_json::json!({"jsonrpc":"2.0","id":7,"method":METHOD_CALL,"params":{"method":"boom","params":{}}}).to_string(),
            "{not json".to_string(),
            serde_json::json!({"jsonrpc":"2.0","id":8,"method":"unknown/x","params":{}}).to_string(),
            serde_json::json!({"jsonrpc":"2.0","id":9,"method":METHOD_SHUTDOWN,"params":{}}).to_string(),
            serde_json::json!({"jsonrpc":"2.0","id":10,"method":METHOD_HANDSHAKE,"params":{}}).to_string(),
        ];
        let input = format!("{}\n\n", reqs.join("\n"));
        let mut out = Vec::new();
        run_with_io(EchoPlugin, Cursor::new(input.as_bytes()), &mut out);
        let resps: Vec<serde_json::Value> = String::from_utf8(out).unwrap().lines().map(|l| serde_json::from_str(l).unwrap()).collect();
        assert_eq!(resps.len(), 10, "line after shutdown must not run");
        assert_eq!(resps[0]["result"]["name"], "Echo");
        assert_eq!(resps[1]["result"]["items"][0]["id"], "id:hi");
        assert_eq!(resps[2]["error"]["code"], -32602);
        assert_eq!(resps[3]["result"]["toast"], "exec:act");
        assert_eq!(resps[4]["result"]["toast"], "ev:ClipboardText");
        assert_eq!(resps[5]["result"]["pong"], 42);
        assert_eq!(resps[6]["error"]["code"], -32000);
        assert_eq!(resps[7]["error"]["code"], -32700);
        assert_eq!(resps[8]["error"]["code"], -32601);
        assert_eq!(resps[9]["id"], 9);
    }
}
