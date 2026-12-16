//! Official Tomoyo STDIO Plugin: Isolated Local Git Repository Switcher (`dev.tomoyo.projects`).

mod scanner;

use scanner::{default_scan_dirs, discover_repos, RepoEntry};
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use tomoyo_sdk::{
    ActionKind, ActionSpec, ExecuteRequest, ExecuteResponse, IconSpec, PluginMeta, PreviewSpec,
    QueryContext, ResultCategory, ResultItem, TomoyoPlugin,
};

const PID: &str = "dev.tomoyo.projects";

struct ProjectsPlugin;

fn parse_scan_dirs(settings: &BTreeMap<String, Value>) -> Vec<PathBuf> {
    let custom: Vec<PathBuf> = settings
        .get("scan_dirs")
        .and_then(Value::as_str)
        .unwrap_or("")
        .split([',', ';'])
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(PathBuf::from)
        .filter(|p| p.is_dir())
        .collect();
    if custom.is_empty() {
        default_scan_dirs()
    } else {
        custom
    }
}

fn setting_str(settings: &BTreeMap<String, Value>, key: &str, default: &str) -> String {
    settings
        .get(key)
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(default)
        .to_string()
}

fn spawn_detached(mut cmd: Command) -> Result<(), String> {
    cmd.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
    cmd.spawn().map(|_| ()).map_err(|e| format!("启动进程失败: {e}"))
}

fn command_exists(bin: &str) -> bool {
    let path_var = std::env::var_os("PATH").unwrap_or_default();
    for dir in std::env::split_paths(&path_var) {
        let p = dir.join(bin);
        if p.is_file() {
            return true;
        }
        #[cfg(windows)]
        for ext in [".exe", ".cmd", ".bat"] {
            if dir.join(format!("{bin}{ext}")).is_file() {
                return true;
            }
        }
    }
    false
}

fn launch_terminal_in(dir: &Path, preferred: &str, run_cmd: Option<&str>) -> Result<String, String> {
    #[cfg(windows)]
    {
        let cands: Vec<&str> = match preferred {
            "auto" => vec!["wt", "pwsh", "powershell", "cmd"],
            other => vec![other, "wt", "pwsh", "powershell", "cmd"],
        };
        for term in cands {
            if term == "cmd" {
                let mut cmd = Command::new("cmd");
                if let Some(rc) = run_cmd {
                    cmd.args(["/C", "start", "", "cmd", "/K", rc]);
                } else {
                    cmd.args(["/C", "start", "", "cmd", "/K"]);
                }
                cmd.current_dir(dir);
                spawn_detached(cmd)?;
                return Ok("cmd".into());
            }
            if !command_exists(term) {
                continue;
            }
            let mut cmd = Command::new("cmd");
            match term {
                "wt" => {
                    cmd.args(["/C", "start", "", "wt", "-d"]).arg(dir);
                    if let Some(rc) = run_cmd {
                        cmd.args(["cmd", "/K", rc]);
                    }
                    if spawn_detached(cmd).is_ok() {
                        return Ok("Windows Terminal".into());
                    }
                }
                "pwsh" | "powershell" => {
                    cmd.args(["/C", "start", "", term, "-NoExit"]);
                    if let Some(rc) = run_cmd {
                        cmd.args(["-Command", rc]);
                    }
                    cmd.current_dir(dir);
                    if spawn_detached(cmd).is_ok() {
                        return Ok(term.into());
                    }
                }
                _ => {
                    cmd.args(["/C", "start", "", term]);
                    if let Some(rc) = run_cmd {
                        cmd.arg(rc);
                    }
                    cmd.current_dir(dir);
                    if spawn_detached(cmd).is_ok() {
                        return Ok(term.into());
                    }
                }
            }
        }
        Err("未找到可用的系统终端".into())
    }
    #[cfg(not(windows))]
    {
        let cands: Vec<&str> = if preferred == "auto" {
            vec!["konsole", "kitty", "alacritty", "wezterm", "gnome-terminal", "xterm"]
        } else {
            vec![preferred]
        };
        for term in cands {
            if !command_exists(term) {
                continue;
            }
            let mut cmd = Command::new(term);
            match term {
                "konsole" => {
                    cmd.arg("--workdir").arg(dir);
                    if let Some(rc) = run_cmd {
                        cmd.args(["-e", rc]).arg(dir);
                    }
                }
                "kitty" | "alacritty" => {
                    cmd.arg("--working-directory").arg(dir);
                    if let Some(rc) = run_cmd {
                        cmd.args(["-e", rc]).arg(dir);
                    }
                }
                "wezterm" => {
                    cmd.args(["start", "--cwd"]).arg(dir);
                    if let Some(rc) = run_cmd {
                        cmd.args(["--", rc]).arg(dir);
                    }
                }
                "gnome-terminal" => {
                    cmd.arg("--working-directory").arg(dir);
                    if let Some(rc) = run_cmd {
                        cmd.args(["--", rc]).arg(dir);
                    }
                }
                _ => {
                    cmd.current_dir(dir);
                    if let Some(rc) = run_cmd {
                        cmd.args(["-e", rc]).arg(dir);
                    }
                }
            }
            spawn_detached(cmd)?;
            return Ok(term.into());
        }
        Err("未找到可用终端程序（可在设置中心指定 terminal_cmd）".into())
    }
}

fn launch_editor(dir: &Path, editor: &str, term: &str) -> Result<String, String> {
    if editor == "nvim" {
        return launch_terminal_in(dir, term, Some("nvim"));
    }
    if editor != "system" {
        let cands: Vec<&str> = if editor == "auto" {
            vec!["code", "cursor", "zed", "codium", "subl"]
        } else {
            vec![editor]
        };
        for bin in cands {
            if !command_exists(bin) {
                continue;
            }
            let mut cmd = Command::new(bin);
            cmd.arg(dir);
            spawn_detached(cmd)?;
            return Ok(bin.into());
        }
    }
    #[cfg(windows)]
    let opener = "explorer";
    #[cfg(target_os = "macos")]
    let opener = "open";
    #[cfg(all(not(windows), not(target_os = "macos")))]
    let opener = "xdg-open";
    let mut cmd = Command::new(opener);
    cmd.arg(dir);
    spawn_detached(cmd)?;
    Ok(opener.into())
}

fn score_repo(r: &RepoEntry, terms: &[String], branch_filter: Option<&str>) -> Option<i64> {
    if let Some(bf) = branch_filter && !r.branch.to_ascii_lowercase().contains(bf) {
        return None;
    }
    if terms.is_empty() {
        return Some(9_200);
    }
    let name_low = r.name.to_ascii_lowercase();
    let path_low = r.path.to_string_lossy().to_ascii_lowercase();
    let branch_low = r.branch.to_ascii_lowercase();
    if !terms.iter().all(|t| name_low.contains(t) || path_low.contains(t) || branch_low.contains(t)) {
        return None;
    }
    let joined = terms.join(" ");
    let base = if name_low == joined {
        9_900
    } else if name_low.starts_with(&joined) {
        9_700
    } else if name_low.contains(&joined) {
        9_500
    } else {
        9_250
    };
    Some(base)
}

impl TomoyoPlugin for ProjectsPlugin {
    fn meta(&self) -> PluginMeta {
        PluginMeta::new("本地 Git 仓库速跳", env!("CARGO_PKG_VERSION"))
    }

    fn query(&self, ctx: &QueryContext) -> Vec<ResultItem> {
        let roots = parse_scan_dirs(&ctx.plugin_settings);
        let depth = ctx.plugin_settings.get("max_depth").and_then(Value::as_u64).unwrap_or(3) as usize;
        let repos = discover_repos(&roots, depth);
        let mut branch_filter: Option<String> = None;
        let mut terms = Vec::new();
        for tok in ctx.args.split_whitespace() {
            if let Some(b) = tok.strip_prefix('@') && !b.is_empty() {
                branch_filter = Some(b.to_ascii_lowercase());
            } else {
                terms.push(tok.to_ascii_lowercase());
            }
        }
        let mut ranked: Vec<(i64, RepoEntry)> = repos
            .into_iter()
            .filter_map(|r| score_repo(&r, &terms, branch_filter.as_deref()).map(|s| (s, r)))
            .collect();
        ranked.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| b.1.modified_secs.cmp(&a.1.modified_secs)));

        ranked
            .into_iter()
            .take(ctx.limit.clamp(1, 20))
            .enumerate()
            .map(|(i, (score, repo))| {
                let p_str = repo.path.to_string_lossy().into_owned();
                let mut actions = vec![
                    ActionSpec {
                        id: "open_editor".into(), label: "在编辑器中打开仓库".into(), shortcut: Some("Enter".into()),
                        kind: ActionKind::PluginExecute {
                            plugin_id: PID.into(), action_id: "open_editor".into(), payload: json!({ "path": p_str }),
                        },
                    },
                    ActionSpec {
                        id: "open_terminal".into(), label: "在终端中打开目录".into(), shortcut: Some("Ctrl+Enter".into()),
                        kind: ActionKind::PluginExecute {
                            plugin_id: PID.into(), action_id: "open_terminal".into(), payload: json!({ "path": p_str }),
                        },
                    },
                    ActionSpec {
                        id: "reveal_dir".into(), label: "打开所在文件夹".into(), shortcut: Some("Shift+Enter".into()),
                        kind: ActionKind::LaunchPath { path: p_str.clone(), args: None, working_dir: None },
                    },
                ];
                if let Some(url) = &repo.origin_https {
                    actions.push(ActionSpec {
                        id: "open_remote".into(), label: "打开远程仓库网页".into(), shortcut: Some("Alt+Enter".into()),
                        kind: ActionKind::OpenUrl { url: url.clone() },
                    });
                } else {
                    actions.push(ActionSpec {
                        id: "copy_path".into(), label: "复制仓库路径".into(), shortcut: Some("Alt+Enter".into()),
                        kind: ActionKind::CopyText { text: p_str.clone(), paste_immediately: false },
                    });
                }
                let mut rows = vec![("路径".into(), p_str.clone()), ("分支".into(), repo.branch.clone())];
                if let Some(u) = &repo.origin_https {
                    rows.push(("Remote".into(), u.clone()));
                }
                ResultItem {
                    id: format!("proj:{}", repo.path.display()),
                    provider_id: PID.into(),
                    title: repo.name.clone(),
                    subtitle: format!("[{}] {} · Enter 编辑器 / Ctrl+Enter 终端", repo.branch, p_str),
                    category: ResultCategory::Plugin,
                    score: score - i as i64,
                    icon: IconSpec::Monogram("GIT".into()),
                    badge: Some(repo.branch.clone()),
                    copy_text: Some(p_str),
                    actions,
                    preview: Some(PreviewSpec::RichCard {
                        title: repo.name,
                        subtitle: repo.origin_https.unwrap_or_else(|| "本地 Git 仓库".into()),
                        badges: vec![repo.branch],
                        rows,
                        body: "快捷键：Enter 用配置编辑器打开 · Ctrl+Enter 在仓库目录启动终端 · Shift+Enter 打开目录".into(),
                    }),
                }
            })
            .collect()
    }

    fn execute(&self, req: &ExecuteRequest) -> ExecuteResponse {
        let p_str = req.payload.get("path").and_then(Value::as_str).unwrap_or("");
        let path = Path::new(p_str);
        if !path.is_dir() {
            return ExecuteResponse { hide_window: false, toast: Some("仓库目录不存在".into()), ..Default::default() };
        }
        let editor = setting_str(&req.plugin_settings, "editor_cmd", "auto");
        let term = setting_str(&req.plugin_settings, "terminal_cmd", "auto");
        let res = match req.action_id.as_str() {
            "open_editor" => launch_editor(path, &editor, &term).map(|bin| format!("已在 `{bin}` 打开 {}", path.display())),
            "open_terminal" => launch_terminal_in(path, &term, None).map(|bin| format!("已在 `{bin}` 打开终端")),
            _ => return ExecuteResponse::default(),
        };
        match res {
            Ok(msg) => ExecuteResponse { hide_window: true, toast: Some(msg), ..Default::default() },
            Err(err) => ExecuteResponse { hide_window: false, toast: Some(err), ..Default::default() },
        }
    }
}

fn main() {
    if std::env::args().any(|a| a == "--self-test") {
        let dir = std::env::temp_dir().join(format!("tomoyo_proj_st_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("demo-repo/.git")).unwrap();
        std::fs::write(dir.join("demo-repo/.git/HEAD"), "ref: refs/heads/main\n").unwrap();
        let mut ctx = QueryContext::new("proj demo @main", 1, 10);
        ctx.keyword = Some("proj".into());
        ctx.args = "demo @main".into();
        ctx.plugin_settings.insert("scan_dirs".into(), Value::String(dir.display().to_string()));
        let hits = ProjectsPlugin.query(&ctx);
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].title, "demo-repo");
        assert_eq!(hits[0].badge.as_deref(), Some("main"));
        let _ = std::fs::remove_dir_all(&dir);
        println!("[OK] tomoyo-plugin-projects v{} self-test passed (zero-subprocess Git scanner)", env!("CARGO_PKG_VERSION"));
        return;
    }
    tomoyo_sdk::run(ProjectsPlugin);
}
