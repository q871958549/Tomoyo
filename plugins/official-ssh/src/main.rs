//! Official Tomoyo STDIO Plugin: Isolated Read-Only `~/.ssh/config` Launcher (`dev.tomoyo.ssh`).

mod ssh_config;

use serde_json::{json, Value};
use ssh_config::{default_ssh_config_path, is_safe_ssh_alias, parse_ssh_config_file, SshHostEntry};
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use tomoyo_sdk::{
    ActionKind, ActionSpec, ExecuteRequest, ExecuteResponse, IconSpec, PluginMeta, PreviewSpec,
    QueryContext, ResultCategory, ResultItem, TomoyoPlugin,
};

const PID: &str = "dev.tomoyo.ssh";

struct SshPlugin;

fn resolve_config_path(settings: &BTreeMap<String, Value>) -> PathBuf {
    settings
        .get("config_path")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(default_ssh_config_path)
}

fn command_exists(bin: &str) -> bool {
    let path_var = std::env::var_os("PATH").unwrap_or_default();
    for dir in std::env::split_paths(&path_var) {
        if dir.join(bin).is_file() {
            return true;
        }
        #[cfg(windows)]
        if dir.join(format!("{bin}.exe")).is_file() {
            return true;
        }
    }
    false
}

fn launch_ssh_terminal(alias: &str, preferred_term: &str) -> Result<String, String> {
    if !is_safe_ssh_alias(alias) {
        return Err("拒绝非法 SSH 主机别名（禁止前导 `-` 或特殊字符）".into());
    }
    #[cfg(windows)]
    {
        if preferred_term == "wt" || (preferred_term == "auto" && command_exists("wt")) {
            Command::new("cmd")
                .args(["/C", "start", "", "wt", "ssh", "--", alias])
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .spawn()
                .map_err(|e| format!("启动终端失败: {e}"))?;
            return Ok("Windows Terminal".into());
        }
        Command::new("cmd")
            .args(["/C", "start", "", "ssh", "--", alias])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|e| format!("启动 SSH 终端失败: {e}"))?;
        return Ok("cmd".into());
    }
    #[cfg(not(windows))]
    {
        let cands: Vec<&str> = if preferred_term == "auto" {
            vec!["konsole", "kitty", "alacritty", "wezterm", "gnome-terminal", "xterm"]
        } else {
            vec![preferred_term]
        };
        for term in cands {
            if !command_exists(term) {
                continue;
            }
            let mut cmd = Command::new(term);
            match term {
                "gnome-terminal" | "wezterm" => {
                    let sub = if term == "wezterm" { vec!["start", "--", "ssh", "--", alias] } else { vec!["--", "ssh", "--", alias] };
                    cmd.args(sub);
                }
                _ => {
                    cmd.args(["-e", "ssh", "--", alias]);
                }
            }
            cmd.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
            cmd.spawn().map_err(|e| format!("启动 `{term}` 失败: {e}"))?;
            return Ok(term.into());
        }
        Err("未找到可用终端程序（可在设置中心指定 terminal_cmd）".into())
    }
}

fn score_host(h: &SshHostEntry, terms: &[String]) -> Option<i64> {
    if terms.is_empty() {
        return Some(9_200);
    }
    let hay = format!("{} {} {} {} {}", h.alias, h.hostname, h.user, h.proxy_jump, h.comment)
        .to_ascii_lowercase();
    if !terms.iter().all(|t| hay.contains(t)) {
        return None;
    }
    let low = h.alias.to_ascii_lowercase();
    let joined = terms.join(" ");
    Some(if low == joined {
        9_900
    } else if low.starts_with(&joined) {
        9_700
    } else {
        9_350
    })
}

impl TomoyoPlugin for SshPlugin {
    fn meta(&self) -> PluginMeta {
        PluginMeta::new("SSH 主机配置速连", env!("CARGO_PKG_VERSION"))
    }

    fn query(&self, ctx: &QueryContext) -> Vec<ResultItem> {
        let cfg_path = resolve_config_path(&ctx.plugin_settings);
        let hosts = parse_ssh_config_file(&cfg_path);
        let cfg_str = cfg_path.to_string_lossy().into_owned();
        if hosts.is_empty() {
            return vec![ResultItem {
                id: "ssh:empty".into(),
                provider_id: PID.into(),
                title: "未在 ~/.ssh/config 中发现可用 Host 条目".into(),
                subtitle: format!("配置路径：{cfg_str} · 回车打开配置文件"),
                category: ResultCategory::Plugin,
                score: 9_100,
                icon: IconSpec::Monogram("SSH".into()),
                badge: Some("CONFIG".into()),
                copy_text: Some(cfg_str.clone()),
                actions: vec![ActionSpec {
                    id: "open_cfg".into(),
                    label: "打开 SSH config".into(),
                    shortcut: Some("Enter".into()),
                    kind: ActionKind::LaunchPath { path: cfg_str, args: None, working_dir: None },
                }],
                preview: None,
            }];
        }

        let terms: Vec<String> = ctx.args.split_whitespace().map(|t| t.to_ascii_lowercase()).collect();
        let mut ranked: Vec<(i64, SshHostEntry)> = hosts
            .into_iter()
            .filter_map(|h| score_host(&h, &terms).map(|s| (s, h)))
            .collect();
        ranked.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.alias.cmp(&b.1.alias)));

        ranked
            .into_iter()
            .take(ctx.limit.clamp(1, 20))
            .enumerate()
            .map(|(i, (score, h))| {
                let target = if h.user.is_empty() {
                    h.hostname.clone()
                } else {
                    format!("{}@{}", h.user, h.hostname)
                };
                let port_tag = if h.port == 22 { String::new() } else { format!(":{}", h.port) };
                let jump_tag = if h.proxy_jump.is_empty() {
                    String::new()
                } else {
                    format!(" · via {}", h.proxy_jump)
                };
                let ssh_cmd = format!("ssh {}", h.alias);
                let mut rows = vec![
                    ("Alias".into(), h.alias.clone()),
                    ("Target".into(), format!("{target}{port_tag}")),
                    ("Source".into(), h.source_file.to_string_lossy().into_owned()),
                ];
                if !h.proxy_jump.is_empty() {
                    rows.push(("ProxyJump".into(), h.proxy_jump.clone()));
                }
                if !h.identity_file.is_empty() {
                    rows.push(("KeyPath".into(), h.identity_file.clone()));
                }
                ResultItem {
                    id: format!("ssh:{}", h.alias),
                    provider_id: PID.into(),
                    title: h.alias.clone(),
                    subtitle: format!("{target}{port_tag}{jump_tag}{}", if h.comment.is_empty() { String::new() } else { format!(" · {}", h.comment) }),
                    category: ResultCategory::Plugin,
                    score: score - i as i64,
                    icon: IconSpec::Monogram("SSH".into()),
                    badge: Some(if h.port == 22 { "SSH".into() } else { format!("SSH:{}", h.port) }),
                    copy_text: Some(ssh_cmd.clone()),
                    actions: vec![
                        ActionSpec {
                            id: "connect_ssh".into(), label: "在终端发起 SSH 连接".into(), shortcut: Some("Enter".into()),
                            kind: ActionKind::PluginExecute {
                                plugin_id: PID.into(), action_id: "connect_ssh".into(), payload: json!({ "alias": h.alias }),
                            },
                        },
                        ActionSpec {
                            id: "copy_cmd".into(), label: "复制 ssh 命令".into(), shortcut: Some("Ctrl+Enter".into()),
                            kind: ActionKind::CopyText { text: ssh_cmd, paste_immediately: false },
                        },
                        ActionSpec {
                            id: "copy_target".into(), label: "复制 user@host".into(), shortcut: Some("Shift+Enter".into()),
                            kind: ActionKind::CopyText { text: target, paste_immediately: false },
                        },
                        ActionSpec {
                            id: "open_cfg".into(), label: "编辑 ~/.ssh/config".into(), shortcut: Some("Alt+Enter".into()),
                            kind: ActionKind::LaunchPath { path: h.source_file.to_string_lossy().into_owned(), args: None, working_dir: None },
                        },
                    ],
                    preview: Some(PreviewSpec::RichCard {
                        title: h.alias,
                        subtitle: if h.comment.is_empty() { "只读解析 ~/.ssh/config".into() } else { h.comment },
                        badges: vec![format!("Port {}", h.port)],
                        rows,
                        body: "Enter 启动终端连接 · Ctrl+Enter 复制命令 · 绝不读取私钥内容".into(),
                    }),
                }
            })
            .collect()
    }

    fn execute(&self, req: &ExecuteRequest) -> ExecuteResponse {
        if req.action_id != "connect_ssh" {
            return ExecuteResponse::default();
        }
        let alias = req.payload.get("alias").and_then(Value::as_str).unwrap_or("");
        let term = req
            .plugin_settings
            .get("terminal_cmd")
            .and_then(Value::as_str)
            .unwrap_or("auto");
        match launch_ssh_terminal(alias, term) {
            Ok(t) => ExecuteResponse {
                hide_window: true,
                toast: Some(format!("正在使用 `{t}` 连接 {alias}...")),
                ..Default::default()
            },
            Err(e) => ExecuteResponse { hide_window: false, toast: Some(e), ..Default::default() },
        }
    }
}

fn main() {
    if std::env::args().any(|a| a == "--self-test") {
        let dir = std::env::temp_dir().join(format!("tomoyo_ssh_st_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let cfg = dir.join("config");
        std::fs::write(&cfg, "Host prod-api\n  HostName 10.1.2.3\n  User deploy\n  Port 2200\n").unwrap();
        let mut ctx = QueryContext::new("ssh prod", 1, 10);
        ctx.keyword = Some("ssh".into());
        ctx.args = "prod".into();
        ctx.plugin_settings.insert("config_path".into(), Value::String(cfg.display().to_string()));
        let hits = SshPlugin.query(&ctx);
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].title, "prod-api");
        assert!(is_safe_ssh_alias("prod-api") && !is_safe_ssh_alias("-oBad"));
        let _ = std::fs::remove_dir_all(&dir);
        println!("[OK] tomoyo-plugin-ssh v{} self-test passed (read-only ssh config + safe alias)", env!("CARGO_PKG_VERSION"));
        return;
    }
    tomoyo_sdk::run(SshPlugin);
}
