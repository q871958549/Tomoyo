use crate::types::{ExecuteResponse, QueryContext, ResultItem};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeMap;

/// JSON-RPC method name for the initial protocol version handshake.
pub const METHOD_HANDSHAKE: &str = "tomoyo/handshake";
/// JSON-RPC method name for search/keyword queries.
pub const METHOD_QUERY: &str = "tomoyo/query";
/// JSON-RPC method name for invoking a plugin action.
pub const METHOD_EXECUTE: &str = "tomoyo/execute";
/// JSON-RPC method name for delivering subscribed host events.
pub const METHOD_EVENT: &str = "tomoyo/event";
/// JSON-RPC method name for Protocol v3 Hybrid WebView-to-backend RPC calls.
pub const METHOD_CALL: &str = "tomoyo/call";
/// JSON-RPC method name requesting graceful plugin termination.
pub const METHOD_SHUTDOWN: &str = "tomoyo/shutdown";

/// Newline-delimited JSON-RPC 2.0 request envelope sent by the host to a plugin.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct JsonRpcRequest {
    /// Protocol marker string (always `"2.0"`).
    pub jsonrpc: String,
    /// Correlation identifier echoed back in [`JsonRpcResponse::id`].
    pub id: u64,
    /// Method name (see the `METHOD_*` constants).
    pub method: String,
    /// Method-specific parameter object.
    #[serde(default)]
    pub params: Value,
}

impl JsonRpcRequest {
    /// Constructs a JSON-RPC 2.0 request envelope with `jsonrpc = "2.0"`.
    pub fn new(id: u64, method: impl Into<String>, params: Value) -> Self {
        Self {
            jsonrpc: "2.0".to_string(),
            id,
            method: method.into(),
            params,
        }
    }
}

/// Newline-delimited JSON-RPC 2.0 response envelope returned by a plugin.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct JsonRpcResponse {
    /// Protocol marker string (always `"2.0"`).
    pub jsonrpc: String,
    /// Correlation identifier matching [`JsonRpcRequest::id`].
    pub id: u64,
    /// Success payload (mutually exclusive with [`Self::error`]).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub result: Option<Value>,
    /// Error object on failure (mutually exclusive with [`Self::result`]).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<JsonRpcError>,
}

impl JsonRpcResponse {
    /// Constructs a successful JSON-RPC 2.0 response carrying `result`.
    pub fn ok(id: u64, result: Value) -> Self {
        Self {
            jsonrpc: "2.0".to_string(),
            id,
            result: Some(result),
            error: None,
        }
    }

    /// Constructs a failed JSON-RPC 2.0 response with numeric `code` and `message`.
    pub fn err(id: u64, code: i32, message: impl Into<String>) -> Self {
        Self {
            jsonrpc: "2.0".to_string(),
            id,
            result: None,
            error: Some(JsonRpcError {
                code,
                message: message.into(),
                data: None,
            }),
        }
    }
}

/// Standard JSON-RPC 2.0 error object.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct JsonRpcError {
    /// Numeric error code (e.g. `-32700` parse error, `-32601` method not found).
    pub code: i32,
    /// Concise human-readable error message.
    pub message: String,
    /// Optional structured error details.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub data: Option<Value>,
}

/// Parameters sent by the host during `tomoyo/handshake`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HandshakeParams {
    /// Host protocol version (currently [`crate::PROTOCOL_VERSION`], `3`).
    pub protocol_version: u32,
    /// Tomoyo Launcher host version string (e.g. `"4.0.1"`).
    pub host_version: String,
}

/// Result returned by a plugin responding to `tomoyo/handshake`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HandshakeResult {
    /// Wire protocol version spoken by the plugin (`3` for Protocol v3).
    pub protocol_version: u32,
    /// Plugin display name.
    pub name: String,
    /// Plugin semantic version string.
    pub version: String,
}

/// Response payload returned by `tomoyo/query`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct QueryResponse {
    /// Ranked list of result items to display in the launcher.
    pub items: Vec<ResultItem>,
}

/// Parameters passed to `tomoyo/execute` when the user invokes a plugin action.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct ExecuteRequest {
    /// Action identifier from [`crate::ActionKind::PluginExecute::action_id`].
    pub action_id: String,
    /// Identifier of the selected result item, if applicable.
    #[serde(default)]
    pub item_id: String,
    /// Arbitrary JSON action payload.
    #[serde(default)]
    pub payload: Value,
    /// Protocol v3: merged plugin settings injected by `PluginHost`.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub plugin_settings: BTreeMap<String, Value>,
    /// Protocol v3: decrypted secrets declared by this plugin (OS Keychain / DPAPI).
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub plugin_secrets: BTreeMap<String, String>,
}

impl ExecuteRequest {
    /// Creates an [`ExecuteRequest`] with empty settings and secrets maps.
    pub fn new(action_id: impl Into<String>, item_id: impl Into<String>, payload: Value) -> Self {
        Self {
            action_id: action_id.into(),
            item_id: item_id.into(),
            payload,
            plugin_settings: BTreeMap::new(),
            plugin_secrets: BTreeMap::new(),
        }
    }
}

/// Alias for [`QueryContext`] used as the `tomoyo/query` request payload.
pub type QueryRequest = QueryContext;
/// Alias for [`ExecuteResponse`] used as the `tomoyo/execute` response payload.
pub type ExecuteResult = ExecuteResponse;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roundtrip_rpc_request_response() {
        let req = JsonRpcRequest::new(1, METHOD_QUERY, serde_json::json!({"raw": "hi"}));
        let line = serde_json::to_string(&req).unwrap();
        let parsed: JsonRpcRequest = serde_json::from_str(&line).unwrap();
        assert_eq!(parsed.id, 1);
        assert_eq!(parsed.method, METHOD_QUERY);

        let resp = JsonRpcResponse::ok(1, serde_json::json!({"items": []}));
        let line = serde_json::to_string(&resp).unwrap();
        let parsed: JsonRpcResponse = serde_json::from_str(&line).unwrap();
        assert!(parsed.error.is_none());
        assert!(parsed.result.is_some());
    }
}
