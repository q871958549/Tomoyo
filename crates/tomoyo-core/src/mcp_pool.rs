//! Short-lived idle-reaped STDIO MCP warm session pool (`60 s` default TTL, `0 MB` idle).
//!
//! Keeps up to 4 initialized MCP JSON-RPC 2.0 child processes warm during rapid tool bursts
//! so back-to-back calls skip cold-start overhead (`~15 ms`), then automatically kills them
//! and exits the reaper thread as soon as the pool empties.

use crate::mcp_client::McpServerDef;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::io::{BufRead, BufReader, Write};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::mpsc::{self, RecvTimeoutError};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

pub const DEFAULT_MCP_IDLE_TTL: Duration = Duration::from_secs(60);
const MAX_WARM_SESSIONS: usize = 4;

struct WarmSession {
    child: Child,
    stdin: ChildStdin,
    rx: mpsc::Receiver<String>,
    next_id: u64,
    last_used: Instant,
    expires_at: Instant,
}

impl WarmSession {
    fn is_dead(&mut self) -> bool {
        self.child.try_wait().ok().flatten().is_some()
    }

    fn kill_and_wait(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

impl Drop for WarmSession {
    fn drop(&mut self) {
        self.kill_and_wait();
    }
}

#[derive(Default)]
struct PoolState {
    sessions: HashMap<String, WarmSession>,
    reaper_running: bool,
}

static MCP_POOL: OnceLock<Mutex<PoolState>> = OnceLock::new();

fn pool() -> &'static Mutex<PoolState> {
    MCP_POOL.get_or_init(|| Mutex::new(PoolState::default()))
}

fn server_key(srv: &McpServerDef) -> String {
    format!(
        "{}\0{}\0{:?}\0{:?}",
        srv.name.trim().to_ascii_lowercase(),
        srv.command.trim(),
        srv.args,
        srv.env
    )
}

fn reap_expired_locked(state: &mut PoolState, now: Instant) -> Vec<WarmSession> {
    let mut dropped = Vec::new();
    let stale_keys: Vec<String> = state
        .sessions
        .iter_mut()
        .filter_map(|(k, s)| (now >= s.expires_at || s.is_dead()).then(|| k.clone()))
        .collect();
    for k in stale_keys {
        if let Some(s) = state.sessions.remove(&k) {
            dropped.push(s);
        }
    }
    dropped
}

fn read_rpc_reply(
    rx: &mpsc::Receiver<String>,
    expected_id: u64,
    deadline: Instant,
    method: &str,
) -> Result<Value, String> {
    while Instant::now() < deadline {
        let rem = deadline.saturating_duration_since(Instant::now());
        let line = match rx.recv_timeout(rem) {
            Ok(l) => l,
            Err(RecvTimeoutError::Disconnected) => {
                return Err(format!("MCP `{method}` 连接已断开"));
            }
            Err(RecvTimeoutError::Timeout) => {
                return Err(format!("MCP `{method}` 响应超时"));
            }
        };
        let Ok(v) = serde_json::from_str::<Value>(&line) else {
            continue;
        };
        if v.get("id").and_then(Value::as_u64) != Some(expected_id) {
            continue;
        }
        if let Some(err) = v.get("error") {
            let msg = err
                .get("message")
                .and_then(Value::as_str)
                .unwrap_or("MCP error");
            return Err(msg.into());
        }
        return Ok(v.get("result").cloned().unwrap_or(Value::Null));
    }
    Err(format!("MCP `{method}` 超时"))
}

fn spawn_initialized_session(srv: &McpServerDef, timeout: Duration) -> Result<WarmSession, String> {
    let mut cmd = Command::new(srv.command.trim());
    cmd.args(&srv.args)
        .envs(&srv.env)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000);
    }
    let mut child = cmd
        .spawn()
        .map_err(|e| format!("启动 MCP `{}` 失败: {e}", srv.name))?;
    let stdin = child.stdin.take().ok_or("MCP stdin 不可用")?;
    let stdout = child.stdout.take().ok_or("MCP stdout 不可用")?;
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        for line in BufReader::new(stdout).lines().map_while(Result::ok) {
            if !line.trim().is_empty() && tx.send(line).is_err() {
                break;
            }
        }
    });
    let now = Instant::now();
    let mut session = WarmSession {
        child,
        stdin,
        rx,
        next_id: 2,
        last_used: now,
        expires_at: now + DEFAULT_MCP_IDLE_TTL,
    };
    let deadline = now + timeout;
    let init_req = json!({
        "jsonrpc": "2.0", "id": 1, "method": "initialize",
        "params": {
            "protocolVersion": "2024-11-05",
            "capabilities": {},
            "clientInfo": { "name": "tomoyo", "version": env!("CARGO_PKG_VERSION") }
        }
    });
    writeln!(session.stdin, "{init_req}").map_err(|e| format!("写入 initialize 失败: {e}"))?;
    let _ = session.stdin.flush();
    let _ = read_rpc_reply(&session.rx, 1, deadline, "initialize")?;
    let note = json!({ "jsonrpc": "2.0", "method": "notifications/initialized" });
    let _ = writeln!(session.stdin, "{note}");
    let _ = session.stdin.flush();
    Ok(session)
}

fn send_session_rpc(
    session: &mut WarmSession,
    method: &str,
    params: &Value,
    timeout: Duration,
) -> Result<Value, String> {
    let id = session.next_id;
    session.next_id = session.next_id.saturating_add(1).max(2);
    let req = json!({ "jsonrpc": "2.0", "id": id, "method": method, "params": params });
    writeln!(session.stdin, "{req}").map_err(|e| format!("写入 {method} 失败: {e}"))?;
    session.stdin.flush().map_err(|e| format!("刷新 {method} 失败: {e}"))?;
    read_rpc_reply(&session.rx, id, Instant::now() + timeout, method)
}

fn ensure_reaper_running(state: &mut PoolState) {
    if state.reaper_running {
        return;
    }
    state.reaper_running = true;
    let spawned = std::thread::Builder::new()
        .name("tomoyo-mcp-reaper".into())
        .spawn(|| loop {
            let sleep_dur = {
                let Ok(mut st) = pool().lock() else { return; };
                let now = Instant::now();
                let expired = reap_expired_locked(&mut st, now);
                let next_wake = st
                    .sessions
                    .values()
                    .map(|s| s.expires_at.saturating_duration_since(now))
                    .min();
                let empty = st.sessions.is_empty();
                if empty {
                    st.reaper_running = false;
                }
                drop(st);
                drop(expired);
                if empty {
                    return;
                }
                let rem = next_wake.unwrap_or(Duration::from_secs(2));
                rem.clamp(Duration::from_millis(25), Duration::from_secs(2))
            };
            std::thread::sleep(sleep_dur);
        });
    if spawned.is_err() {
        state.reaper_running = false;
    }
}

/// Executes an MCP JSON-RPC call reusing an initialized warm session for up to `idle_ttl`.
pub fn call_mcp_warm_with_ttl(
    srv: &McpServerDef,
    method: &str,
    params: Value,
    timeout: Duration,
    idle_ttl: Duration,
) -> Result<Value, String> {
    let key = server_key(srv);
    let cached = {
        let Ok(mut st) = pool().lock() else {
            return Err("MCP 会话池锁异常".into());
        };
        let expired = reap_expired_locked(&mut st, Instant::now());
        let picked = st.sessions.remove(&key);
        drop(st);
        drop(expired);
        picked
    };

    let (mut session, reused) = match cached {
        Some(mut s) => {
            if !s.is_dead() {
                (s, true)
            } else {
                drop(s);
                (spawn_initialized_session(srv, timeout)?, false)
            }
        }
        None => (spawn_initialized_session(srv, timeout)?, false),
    };

    let res = match send_session_rpc(&mut session, method, &params, timeout) {
        Ok(v) => Ok(v),
        Err(_first_err) if reused => {
            drop(session);
            session = spawn_initialized_session(srv, timeout)?;
            send_session_rpc(&mut session, method, &params, timeout)
        }
        Err(e) => Err(e),
    };

    match res {
        Ok(val) => {
            if !idle_ttl.is_zero() {
                let mut evicted = None;
                if let Ok(mut st) = pool().lock() {
                    let now = Instant::now();
                    session.last_used = now;
                    session.expires_at = now + idle_ttl;
                    if st.sessions.len() >= MAX_WARM_SESSIONS
                        && let Some(oldest_k) = st
                            .sessions
                            .iter()
                            .min_by_key(|(_, s)| s.last_used)
                            .map(|(k, _)| k.clone())
                    {
                        evicted = st.sessions.remove(&oldest_k);
                    }
                    st.sessions.insert(key, session);
                    ensure_reaper_running(&mut st);
                }
                drop(evicted);
            }
            Ok(val)
        }
        Err(e) => {
            drop(session);
            Err(e)
        }
    }
}

pub fn call_mcp_warm(
    srv: &McpServerDef,
    method: &str,
    params: Value,
    timeout: Duration,
) -> Result<Value, String> {
    call_mcp_warm_with_ttl(srv, method, params, timeout, DEFAULT_MCP_IDLE_TTL)
}

pub fn shutdown_mcp_warm_pool() {
    let drained: Vec<WarmSession> = if let Ok(mut st) = pool().lock() {
        st.sessions.drain().map(|(_, s)| s).collect()
    } else {
        Vec::new()
    };
    drop(drained);
}

pub fn mcp_warm_pool_active_count() -> usize {
    pool().lock().map(|st| st.sessions.len()).unwrap_or(0)
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use std::collections::BTreeMap;

    #[test]
    fn reuses_warm_child_pid_and_reaps_after_idle_ttl() {
        let script = r#"while IFS= read -r line; do
  case "$line" in
    *'"id":1'*) printf '{"jsonrpc":"2.0","id":1,"result":{"protocolVersion":"2024-11-05"}}\n' ;;
    *'"notifications/initialized"'*) ;;
    *) id=$(printf '%s' "$line" | sed -n 's/.*"id":\([0-9]*\).*/\1/p'); printf '{"jsonrpc":"2.0","id":%s,"result":{"pid":%s}}\n' "$id" "$$" ;;
  esac
done"#;
        let srv = McpServerDef {
            name: "warm_pid_test".into(),
            command: "sh".into(),
            args: vec!["-c".into(), script.into()],
            env: BTreeMap::new(),
            enabled: true,
        };
        let ttl = Duration::from_millis(160);
        let r1 = call_mcp_warm_with_ttl(&srv, "tools/list", json!({}), Duration::from_secs(3), ttl).unwrap();
        let pid1 = r1["pid"].as_u64().unwrap();
        assert!(mcp_warm_pool_active_count() >= 1);

        let r2 = call_mcp_warm_with_ttl(&srv, "tools/list", json!({}), Duration::from_secs(3), ttl).unwrap();
        let pid2 = r2["pid"].as_u64().unwrap();
        assert_eq!(pid1, pid2, "expected consecutive call to reuse warm child process");

        std::thread::sleep(Duration::from_millis(420));
        assert_eq!(mcp_warm_pool_active_count(), 0, "expected idle reaper to terminate warm child");
    }
}
