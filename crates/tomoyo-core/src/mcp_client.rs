//! Zero-resident on-demand STDIO MCP (Model Context Protocol) JSON-RPC 2.0 client.
//!
//! Reads `<sync_root>/mcp.toml`, caches discovered tool lists in `<data_dir>/cache/mcp_tools.json`,
//! and spawns each MCP server strictly per probe/call with immediate teardown (`0 MB` idle RAM).

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, UNIX_EPOCH};

const MAX_SERVERS: usize = 32;
const MAX_TOOLS_PER_SERVER: usize = 32;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct McpServerDef {
    pub name: String,
    pub command: String,
    #[serde(default)]
    pub args: Vec<String>,
    #[serde(default)]
    pub env: BTreeMap<String, String>,
    #[serde(default = "default_true")]
    pub enabled: bool,
}

fn default_true() -> bool {
    true
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
struct McpConfigDoc {
    #[serde(default)]
    servers: Vec<McpServerDef>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct McpToolSummary {
    pub server: String,
    pub name: String,
    #[serde(default)]
    pub description: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
struct McpToolsCache {
    mtime_secs: u64,
    file_len: u64,
    tools: Vec<McpToolSummary>,
}

pub fn mcp_config_path() -> PathBuf {
    crate::sync_root_dir().join("mcp.toml")
}

pub fn mcp_tools_cache_path() -> PathBuf {
    crate::data_dir().join("cache").join("mcp_tools.json")
}

pub fn load_enabled_mcp_servers_at(path: &Path) -> Vec<McpServerDef> {
    let Ok(raw) = fs::read_to_string(path) else {
        return Vec::new();
    };
    toml::from_str::<McpConfigDoc>(&raw)
        .map(|d| {
            d.servers
                .into_iter()
                .filter(|s| s.enabled && !s.name.trim().is_empty() && !s.command.trim().is_empty())
                .take(MAX_SERVERS)
                .collect()
        })
        .unwrap_or_default()
}

fn config_sig(path: &Path) -> (u64, u64) {
    let Ok(m) = fs::metadata(path) else {
        return (0, 0);
    };
    let secs = m
        .modified()
        .ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map_or(0, |d| d.as_secs());
    (secs, m.len())
}

fn run_stdio_rpc(
    srv: &McpServerDef,
    method: &str,
    params: Value,
    timeout: Duration,
) -> Result<Value, String> {
    crate::mcp_pool::call_mcp_warm(srv, method, params, timeout)
}

/// Returns candidate JSON MCP config files from popular local AI desktop editors.
pub fn default_external_mcp_config_paths() -> Vec<PathBuf> {
    let mut out = Vec::new();
    let home = std::env::var("HOME")
        .or_else(|_| std::env::var("USERPROFILE"))
        .ok()
        .filter(|s| !s.trim().is_empty())
        .map(PathBuf::from);
    if let Some(h) = home {
        for rel in [
            ".cursor/mcp.json",
            ".codeium/windsurf/mcp_config.json",
            ".gemini/antigravity/mcp_config.json",
            ".claude.json",
            ".config/Claude/claude_desktop_config.json",
        ] {
            out.push(h.join(rel));
        }
    }
    if let Ok(appdata) = std::env::var("APPDATA")
        && !appdata.trim().is_empty()
    {
        out.push(PathBuf::from(appdata.trim()).join("Claude/claude_desktop_config.json"));
    }
    out
}

/// Discovers STDIO MCP server definitions from external JSON configs (`mcpServers` / `servers`).
pub fn discover_external_mcp_servers_from(paths: &[PathBuf]) -> Vec<McpServerDef> {
    let mut out = Vec::new();
    let mut seen = std::collections::HashSet::new();
    for path in paths {
        let Ok(raw) = fs::read_to_string(path) else { continue; };
        let Ok(doc) = serde_json::from_str::<Value>(&raw) else { continue; };
        let Some(map) = doc
            .get("mcpServers")
            .or_else(|| doc.get("servers"))
            .and_then(Value::as_object)
        else {
            continue;
        };
        for (name, obj) in map {
            let clean_name = name.trim();
            if clean_name.is_empty() || !seen.insert(clean_name.to_ascii_lowercase()) {
                continue;
            }
            let Some(command) = obj
                .get("command")
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
            else {
                continue;
            };
            let args = obj
                .get("args")
                .and_then(Value::as_array)
                .map(|arr| {
                    arr.iter()
                        .filter_map(Value::as_str)
                        .map(str::to_string)
                        .collect()
                })
                .unwrap_or_default();
            let env = obj
                .get("env")
                .and_then(Value::as_object)
                .map(|m| {
                    m.iter()
                        .filter_map(|(k, v)| v.as_str().map(|s| (k.clone(), s.to_string())))
                        .collect()
                })
                .unwrap_or_default();
            let enabled = obj.get("disabled").and_then(Value::as_bool) != Some(true);
            out.push(McpServerDef {
                name: clean_name.to_string(),
                command: command.to_string(),
                args,
                env,
                enabled,
            });
            if out.len() >= MAX_SERVERS {
                return out;
            }
        }
    }
    out
}

/// Loads cached MCP tools; probes enabled servers on demand if cache is stale and `probe_if_stale` is true.
pub fn load_cached_mcp_tools(probe_if_stale: bool) -> Vec<McpToolSummary> {
    let cfg_path = mcp_config_path();
    let cache_path = mcp_tools_cache_path();
    let (secs, len) = config_sig(&cfg_path);
    if len == 0 {
        return Vec::new();
    }
    if let Ok(raw) = fs::read_to_string(&cache_path)
        && let Ok(c) = serde_json::from_str::<McpToolsCache>(&raw)
        && c.mtime_secs == secs
        && c.file_len == len
    {
        return c.tools;
    }
    if !probe_if_stale {
        return Vec::new();
    }
    let mut tools = Vec::new();
    for srv in load_enabled_mcp_servers_at(&cfg_path) {
        let Ok(res) = run_stdio_rpc(&srv, "tools/list", json!({}), Duration::from_millis(2_500)) else {
            continue;
        };
        if let Some(arr) = res.get("tools").and_then(Value::as_array) {
            for t in arr.iter().take(MAX_TOOLS_PER_SERVER) {
                if let Some(name) = t.get("name").and_then(Value::as_str) {
                    let desc = t
                        .get("description")
                        .and_then(Value::as_str)
                        .unwrap_or("")
                        .chars()
                        .take(160)
                        .collect();
                    tools.push(McpToolSummary {
                        server: srv.name.clone(),
                        name: name.to_string(),
                        description: desc,
                    });
                }
            }
        }
    }
    if let Some(p) = cache_path.parent() {
        let _ = fs::create_dir_all(p);
    }
    let cache = McpToolsCache { mtime_secs: secs, file_len: len, tools: tools.clone() };
    if let Ok(body) = serde_json::to_string(&cache) {
        let _ = fs::write(&cache_path, body);
    }
    tools
}

/// Calls a single MCP tool via ephemeral STDIO JSON-RPC 2.0 and extracts plain text output.
pub fn call_mcp_tool_stdio_at(
    mcp_path: &Path,
    server_name: &str,
    tool_name: &str,
    arguments: Value,
    timeout: Duration,
) -> Result<String, String> {
    let servers = load_enabled_mcp_servers_at(mcp_path);
    let srv = servers
        .iter()
        .find(|s| s.name.eq_ignore_ascii_case(server_name))
        .ok_or_else(|| format!("未找到已启用的 MCP 服务: `{server_name}`"))?;
    let res = run_stdio_rpc(
        srv,
        "tools/call",
        json!({ "name": tool_name, "arguments": arguments }),
        timeout,
    )?;
    extract_mcp_tool_text(&res)
}

fn extract_mcp_tool_text(res: &Value) -> Result<String, String> {
    let is_err = res.get("isError").and_then(Value::as_bool) == Some(true);
    let text = if let Some(arr) = res.get("content").and_then(Value::as_array) {
        let parts: Vec<String> = arr
            .iter()
            .filter_map(|item| {
                item.get("text")
                    .and_then(Value::as_str)
                    .map(String::from)
                    .or_else(|| serde_json::to_string(item).ok())
            })
            .collect();
        parts.join("\n")
    } else {
        serde_json::to_string_pretty(res).unwrap_or_default()
    };
    if is_err { Err(text) } else { Ok(text) }
}

/// Parses `<server>/<tool> [json_args]` or `<server>:<tool> [json_args]`.
pub fn parse_mcp_flow_spec(spec: &str) -> Result<(String, String, Option<String>), String> {
    let trimmed = spec.trim();
    if trimmed.is_empty() {
        return Err("MCP 步骤格式应为: server/tool {\"key\": \"val\"}".into());
    }
    let (head, rest) = match trimmed.find(char::is_whitespace) {
        Some(idx) => (&trimmed[..idx], Some(trimmed[idx..].trim().to_string()).filter(|s| !s.is_empty())),
        None => (trimmed, None),
    };
    let (srv, tool) = head
        .split_once('/')
        .or_else(|| head.split_once(':'))
        .ok_or_else(|| format!("无效的 MCP 目标 `{head}`，请使用 server/tool"))?;
    if srv.trim().is_empty() || tool.trim().is_empty() {
        return Err(format!("无效的 MCP 目标 `{head}`，服务名与工具名均不能为空"));
    }
    Ok((srv.trim().to_string(), tool.trim().to_string(), rest))
}

/// Evaluates an MCP flow step specification against `current_text`.
pub fn call_mcp_flow_spec_at(
    mcp_path: &Path,
    spec: &str,
    current_text: &str,
) -> Result<String, String> {
    let (srv, tool, raw_args) = parse_mcp_flow_spec(spec)?;
    let args = if let Some(raw) = raw_args {
        serde_json::from_str::<Value>(&raw).map_err(|e| format!("MCP JSON 参数解析失败: {e}"))?
    } else if current_text.trim().starts_with('{') {
        serde_json::from_str::<Value>(current_text.trim()).unwrap_or_else(|_| json!({ "query": current_text }))
    } else if !current_text.trim().is_empty() {
        json!({ "query": current_text })
    } else {
        json!({})
    };
    call_mcp_tool_stdio_at(mcp_path, &srv, &tool, args, Duration::from_secs(8))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_mcp_specs_and_extracts_tool_output() {
        let (s, t, r) = parse_mcp_flow_spec("timmy-ops/kb_search {\"query\": \"kde\"}").unwrap();
        assert_eq!((s.as_str(), t.as_str()), ("timmy-ops", "kb_search"));
        assert_eq!(r.as_deref(), Some("{\"query\": \"kde\"}"));

        let (s2, t2, r2) = parse_mcp_flow_spec("fs:list_dir").unwrap();
        assert_eq!((s2.as_str(), t2.as_str(), r2), ("fs", "list_dir", None));
        assert!(parse_mcp_flow_spec("missing_sep").is_err());

        let ok = extract_mcp_tool_text(&json!({ "content": [{ "type": "text", "text": "hello" }] })).unwrap();
        assert_eq!(ok, "hello");
        assert!(extract_mcp_tool_text(&json!({ "isError": true, "content": [{ "text": "boom" }] })).is_err());

        let tmp = std::env::temp_dir().join(format!("tomoyo_mcp_disc_{}.json", std::process::id()));
        fs::write(&tmp, r#"{"mcpServers":{"fs":{"command":"npx","args":["-y","fs"],"env":{"K":"V"}},"sse":{"url":"https://x"},"off":{"command":"uvx","disabled":true}}}"#).unwrap();
        let found = discover_external_mcp_servers_from(std::slice::from_ref(&tmp));
        assert_eq!(found.len(), 2);
        assert_eq!(found[0].name, "fs");
        assert!(found[0].enabled);
        assert_eq!(found[1].name, "off");
        assert!(!found[1].enabled);
        let _ = fs::remove_file(&tmp);
    }
}
