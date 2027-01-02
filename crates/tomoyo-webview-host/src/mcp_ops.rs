//! Settings Center visual CRUD for `mcp.toml` and on-demand STDIO `tools/list` connectivity probe.

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::{BTreeMap, HashSet};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};
use tomoyo_core::{
    call_mcp_warm, data_dir, default_external_mcp_config_paths, discover_external_mcp_servers_from,
    shutdown_mcp_warm_pool, sync_root_dir, McpServerDef,
};

const PROBE_TIMEOUT_MS: u64 = 4_000;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct McpServerRow {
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

#[derive(Debug, Serialize, Deserialize, Default)]
struct McpDoc {
    #[serde(default)]
    servers: Vec<McpServerRow>,
}

pub fn mcp_file_path() -> PathBuf {
    sync_root_dir().join("mcp.toml")
}

pub fn load_mcp_servers_list() -> Vec<McpServerRow> {
    load_mcp_servers_at(&mcp_file_path())
}

fn load_mcp_servers_at(path: &Path) -> Vec<McpServerRow> {
    let Ok(raw) = std::fs::read_to_string(path) else {
        return Vec::new();
    };
    toml::from_str::<McpDoc>(&raw)
        .map(|d| d.servers)
        .unwrap_or_default()
}

fn save_mcp_servers_at(path: &Path, rows: &[McpServerRow]) -> Result<Vec<McpServerRow>, String> {
    let mut clean: Vec<McpServerRow> = rows
        .iter()
        .filter_map(|r| {
            let name = r.name.trim().to_string();
            let command = r.command.trim().to_string();
            if name.is_empty() || command.is_empty() {
                return None;
            }
            let args = r
                .args
                .iter()
                .map(|a| a.trim())
                .filter(|a| !a.is_empty())
                .map(str::to_string)
                .collect();
            let env = r
                .env
                .iter()
                .filter(|(k, _)| !k.trim().is_empty())
                .map(|(k, v)| (k.trim().to_string(), v.clone()))
                .collect();
            Some(McpServerRow {
                name,
                command,
                args,
                env,
                enabled: r.enabled,
            })
        })
        .take(64)
        .collect();
    let mut seen = HashSet::new();
    clean.retain(|r| seen.insert(r.name.to_ascii_lowercase()));

    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|e| format!("创建目录失败: {e}"))?;
    }
    let body = toml::to_string_pretty(&McpDoc {
        servers: clean.clone(),
    })
    .map_err(|e| format!("序列化 mcp.toml 失败: {e}"))?;
    let tmp = path.with_extension("toml.tmp");
    std::fs::write(&tmp, body).map_err(|e| format!("写入失败: {e}"))?;
    if std::fs::rename(&tmp, path).is_err() {
        std::fs::copy(&tmp, path).map_err(|e| format!("覆盖失败: {e}"))?;
        let _ = std::fs::remove_file(&tmp);
    }
    let _ = std::fs::remove_file(data_dir().join("cache").join("mcp_tools.json"));
    shutdown_mcp_warm_pool();
    Ok(clean)
}

pub(crate) fn discover_local_mcp_into(
    mcp_path: &Path,
    candidates: &[PathBuf],
) -> Result<(usize, Vec<McpServerRow>), String> {
    let mut current = load_mcp_servers_at(mcp_path);
    let mut seen: HashSet<String> = current.iter().map(|r| r.name.to_ascii_lowercase()).collect();
    let mut added = 0usize;
    for d in discover_external_mcp_servers_from(candidates) {
        if seen.insert(d.name.to_ascii_lowercase()) {
            current.push(McpServerRow {
                name: d.name,
                command: d.command,
                args: d.args,
                env: d.env,
                enabled: d.enabled,
            });
            added += 1;
        }
    }
    let final_rows = if added > 0 { save_mcp_servers_at(mcp_path, &current)? } else { current };
    Ok((added, final_rows))
}

pub fn discover_local_mcp_reply() -> (String, bool) {
    let candidates = default_external_mcp_config_paths();
    match discover_local_mcp_into(&mcp_file_path(), &candidates) {
        Ok((added, servers)) => {
            let msg = if added > 0 {
                format!("已自动发现并导入 {added} 个本地 STDIO MCP 服务")
            } else {
                "未发现新的本地 STDIO MCP 服务".into()
            };
            (
                json!({
                    "event": "mcp_discovered",
                    "ok": true,
                    "added": added,
                    "servers": servers,
                    "message": msg,
                })
                .to_string(),
                added > 0,
            )
        }
        Err(e) => (
            json!({ "event": "mcp_discovered", "ok": false, "added": 0, "message": e }).to_string(),
            false,
        ),
    }
}

pub fn save_mcp_servers_reply(rows: &[McpServerRow]) -> (String, bool) {
    match save_mcp_servers_at(&mcp_file_path(), rows) {
        Ok(clean) => (
            json!({
                "event": "mcp_servers_saved",
                "ok": true,
                "servers": clean,
                "message": format!("已保存 {} 个 MCP 服务并刷新工具缓存", clean.len()),
            })
            .to_string(),
            true,
        ),
        Err(e) => (
            json!({
                "event": "mcp_servers_saved",
                "ok": false,
                "message": e,
            })
            .to_string(),
            false,
        ),
    }
}

fn probe_tools_once(row: &McpServerRow) -> Result<Vec<Value>, String> {
    let cmd_s = row.command.trim();
    if cmd_s.is_empty() {
        return Err("MCP 启动命令不能为空".into());
    }
    let def = McpServerDef {
        name: row.name.trim().to_string(),
        command: cmd_s.to_string(),
        args: row.args.clone(),
        env: row.env.clone(),
        enabled: row.enabled,
    };
    let res = call_mcp_warm(&def, "tools/list", json!({}), Duration::from_millis(PROBE_TIMEOUT_MS))?;
    let tools = res
        .get("tools")
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .take(32)
                .filter_map(|t| {
                    let name = t.get("name")?.as_str()?;
                    let desc = t.get("description").and_then(Value::as_str).unwrap_or("");
                    Some(json!({ "name": name, "description": desc }))
                })
                .collect()
        })
        .unwrap_or_default();
    Ok(tools)
}

pub fn probe_mcp_server_reply(row: &McpServerRow) -> String {
    let started = Instant::now();
    let name = row.name.trim();
    match probe_tools_once(row) {
        Ok(tools) => json!({
            "event": "mcp_probe_result",
            "ok": true,
            "name": name,
            "elapsed_ms": started.elapsed().as_millis() as u64,
            "tools": tools,
            "message": format!("握手成功 · 发现 {} 个工具", tools.len()),
        })
        .to_string(),
        Err(err) => json!({
            "event": "mcp_probe_result",
            "ok": false,
            "name": name,
            "elapsed_ms": started.elapsed().as_millis() as u64,
            "tools": [],
            "message": err,
        })
        .to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn save_and_reload_mcp_toml_roundtrip() {
        let p = std::env::temp_dir().join(format!("tomoyo_mcp_test_{}.toml", std::process::id()));
        let _ = std::fs::remove_file(&p);
        let rows = vec![
            McpServerRow {
                name: "fs".into(),
                command: "npx".into(),
                args: vec!["-y".into(), "server-filesystem".into()],
                env: BTreeMap::from([("MODE".into(), "ro".into())]),
                enabled: true,
            },
            McpServerRow {
                name: "FS".into(),
                command: "dup".into(),
                args: vec![],
                env: BTreeMap::new(),
                enabled: false,
            },
        ];
        let saved = save_mcp_servers_at(&p, &rows).unwrap();
        assert_eq!(saved.len(), 1);
        let loaded = load_mcp_servers_at(&p);
        assert_eq!(loaded, saved);
        let _ = std::fs::remove_file(&p);
    }

    #[test]
    fn probe_nonexistent_command_returns_structured_error() {
        let row = McpServerRow {
            name: "missing".into(),
            command: "tomoyo_nonexistent_mcp_cmd_12345".into(),
            args: vec![],
            env: BTreeMap::new(),
            enabled: true,
        };
        let v: Value = serde_json::from_str(&probe_mcp_server_reply(&row)).unwrap();
        assert_eq!(v["event"], "mcp_probe_result");
        assert_eq!(v["ok"], false);
        assert_eq!(v["name"], "missing");
    }

    #[test]
    fn discover_local_mcp_merges_without_duplicates() {
        let dir = std::env::temp_dir().join(format!("tomoyo_mcp_merge_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let mcp_p = dir.join("mcp.toml");
        let ext_p = dir.join("cursor.json");
        std::fs::write(&ext_p, r#"{"mcpServers":{"fs":{"command":"npx","args":["fs"]},"git":{"command":"uvx","args":["mcp-git"]}}}"#).unwrap();
        save_mcp_servers_at(&mcp_p, &[McpServerRow { name: "FS".into(), command: "existing".into(), args: vec![], env: BTreeMap::new(), enabled: true }]).unwrap();
        let (added, rows) = discover_local_mcp_into(&mcp_p, &[ext_p]).unwrap();
        assert_eq!(added, 1);
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0].command, "existing");
        assert_eq!(rows[1].name, "git");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
