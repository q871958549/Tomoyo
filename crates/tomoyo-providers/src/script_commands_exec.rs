//! Injection-safe subprocess runner, bounded timeout guard, and TSV stdout parser for Script Commands.

use super::{default_scripts_dir, ScriptExt, ScriptMeta, ScriptMode};
use std::io::Read;
use std::path::Path;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};
use tomoyo_core::Lang;
use tomoyo_protocol::{ActionKind, ActionSpec, ResultItem};

const MAX_STDOUT_BYTES: u64 = 64 * 1024;

#[cfg(windows)]
fn is_usable_executable(path: &Path) -> bool {
    std::fs::metadata(path).is_ok_and(|meta| {
        meta.is_file()
            && meta.len() > 0
            && !path
                .to_string_lossy()
                .to_ascii_lowercase()
                .contains(r"\microsoft\windowsapps\")
    })
}

#[cfg(not(windows))]
fn is_usable_executable(path: &Path) -> bool {
    path.is_file()
}

pub(crate) fn find_program(candidates: &[&str]) -> Option<String> {
    let path_var = std::env::var_os("PATH").unwrap_or_default();
    for &cand in candidates {
        let cp = Path::new(cand);
        if cp.is_absolute() && is_usable_executable(cp) {
            return Some(cand.to_string());
        }
        for dir in std::env::split_paths(&path_var) {
            let direct = dir.join(cand);
            if is_usable_executable(&direct) {
                return Some(direct.to_string_lossy().into_owned());
            }
            #[cfg(windows)]
            {
                let with_exe = dir.join(format!("{cand}.exe"));
                if is_usable_executable(&with_exe) {
                    return Some(with_exe.to_string_lossy().into_owned());
                }
            }
        }
    }
    None
}

fn build_script_command(path: &Path, ext: ScriptExt, user_arg: &str, clip: &str) -> Command {
    let mut cmd = match ext {
        ScriptExt::Sh => {
            #[cfg(windows)]
            let bin = find_program(&[r"C:\Program Files\Git\bin\bash.exe", "bash"])
                .unwrap_or_else(|| "bash".into());
            #[cfg(not(windows))]
            let bin = find_program(&["bash", "sh"]).unwrap_or_else(|| "bash".into());
            let mut c = Command::new(bin);
            c.arg(path).arg(user_arg);
            c
        }
        ScriptExt::Py => {
            #[cfg(windows)]
            let bin = find_program(&["python", "python3", "py"]).unwrap_or_else(|| "python".into());
            #[cfg(not(windows))]
            let bin = find_program(&["python3", "python"]).unwrap_or_else(|| "python3".into());
            let mut c = Command::new(bin);
            c.env("PYTHONIOENCODING", "utf-8").env("PYTHONUTF8", "1");
            c.arg("-u").arg(path).arg(user_arg);
            c
        }
        ScriptExt::Ps1 => {
            let bin = find_program(&["pwsh", "powershell"]).unwrap_or_else(|| "pwsh".into());
            let mut c = Command::new(bin);
            c.args(["-NoProfile", "-NonInteractive", "-ExecutionPolicy", "Bypass", "-File"])
                .arg(path)
                .arg(user_arg);
            c
        }
        ScriptExt::Bat | ScriptExt::Cmd => {
            let mut c = Command::new(path);
            c.arg(user_arg);
            c
        }
    };
    if let Some(parent) = path.parent().filter(|p| p.is_dir()) {
        cmd.current_dir(parent);
    }
    let bounded_clip: String = clip.chars().take(8_192).collect();
    cmd.env("TOMOYO_ARG", user_arg)
        .env("TOMOYO_CLIPBOARD", bounded_clip)
        .stdin(Stdio::null());
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        cmd.process_group(0);
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000);
    }
    cmd
}

/// Spawns an `exec`-mode script asynchronously after validating it resides in `<data_dir>/scripts/`.
pub fn spawn_script_async(raw_path: &Path, user_arg: &str) -> Result<(), String> {
    spawn_script_async_in_dir(raw_path, &default_scripts_dir(), user_arg)
}

pub fn spawn_script_async_in_dir(
    raw_path: &Path,
    allowed_dir: &Path,
    user_arg: &str,
) -> Result<(), String> {
    let canon_dir =
        std::fs::canonicalize(allowed_dir).map_err(|e| format!("scripts dir unavailable: {e}"))?;
    let canon_path =
        std::fs::canonicalize(raw_path).map_err(|e| format!("script not found: {e}"))?;
    if canon_path.parent() != Some(canon_dir.as_path()) || !canon_path.is_file() {
        return Err("refusing to execute script outside trusted scripts directory".into());
    }
    let ext = ScriptExt::from_path(&canon_path)
        .ok_or_else(|| "unsupported script extension".to_string())?;
    let mut cmd = build_script_command(&canon_path, ext, user_arg, "");
    let mut child = cmd
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| e.to_string())?;
    let _ = std::thread::Builder::new()
        .name("tomoyo-script-reap".into())
        .spawn(move || {
            let _ = child.wait();
        });
    Ok(())
}

pub(crate) fn run_inline_script(
    meta: &ScriptMeta,
    arg: &str,
    clip: &str,
    timeout: Duration,
    lang: Lang,
    limit: usize,
) -> Vec<ResultItem> {
    let mut cmd = build_script_command(&meta.path, meta.ext, arg, clip);
    let Ok(mut child) = cmd.stdout(Stdio::piped()).stderr(Stdio::piped()).spawn() else {
        return vec![diag_item(
            meta,
            format!("⚠ {}", lang.pick("脚本启动失败", "Failed to start script")),
            meta.path.to_string_lossy().into_owned(),
        )];
    };
    let out_h = child.stdout.take().map(|o| {
        std::thread::spawn(move || {
            let mut b = Vec::new();
            let _ = o.take(MAX_STDOUT_BYTES).read_to_end(&mut b);
            b
        })
    });
    let err_h = child.stderr.take().map(|e| {
        std::thread::spawn(move || {
            let mut b = Vec::new();
            let _ = e.take(4096).read_to_end(&mut b);
            b
        })
    });
    let start = Instant::now();
    let status = loop {
        match child.try_wait() {
            Ok(Some(st)) => break Some(st),
            Ok(None) if start.elapsed() >= timeout => {
                #[cfg(unix)]
                {
                    unsafe extern "C" {
                        fn kill(pid: i32, sig: i32) -> i32;
                    }
                    if child.id() > 0 {
                        unsafe {
                            let _ = kill(-(child.id() as i32), 9);
                        }
                    }
                }
                let _ = child.kill();
                let _ = child.wait();
                break None;
            }
            Ok(None) => std::thread::sleep(Duration::from_millis(12)),
            Err(_) => break None,
        }
    };
    let stdout = out_h.and_then(|h| h.join().ok()).unwrap_or_default();
    let stderr = err_h.and_then(|h| h.join().ok()).unwrap_or_default();
    let Some(st) = status else {
        return vec![diag_item(
            meta,
            format!(
                "⏱ {} ({}ms)",
                lang.pick("脚本执行超时", "Script timed out"),
                timeout.as_millis()
            ),
            meta.path.to_string_lossy().into_owned(),
        )];
    };
    let items = parse_inline_stdout(meta, &String::from_utf8_lossy(&stdout), lang, limit);
    if !items.is_empty() {
        return items;
    }
    if !st.success() {
        let msg = String::from_utf8_lossy(&stderr)
            .lines()
            .next()
            .unwrap_or("non-zero exit")
            .trim()
            .to_string();
        return vec![diag_item(meta, format!("⚠ {} ({st})", meta.title), msg)];
    }
    vec![diag_item(
        meta,
        meta.title.clone(),
        lang.pick("无输出行", "No output lines").into(),
    )]
}

pub fn parse_inline_stdout(
    meta: &ScriptMeta,
    stdout: &str,
    lang: Lang,
    limit: usize,
) -> Vec<ResultItem> {
    let path_str = meta.path.to_string_lossy().into_owned();
    let mut out = Vec::new();
    for (idx, raw) in stdout.lines().enumerate() {
        let mut cols = raw.trim_matches(['\r', '\n']).splitn(3, '\t');
        let c0 = cols.next().unwrap_or("").trim();
        if c0.is_empty() {
            continue;
        }
        let sub = cols
            .next()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(ToString::to_string)
            .unwrap_or_else(|| {
                format!("{} · {}", meta.title, lang.pick("Enter 复制", "Enter to copy"))
            });
        let copy_val = cols
            .next()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or(c0)
            .to_string();
        out.push(
            ResultItem::plugin(format!("script:{}:{idx}", meta.keyword), "builtin.scripts", c0, &sub)
                .with_score(9_900 - (idx as i64 * 10))
                .with_monogram(meta.ext.badge())
                .with_badge(meta.ext.badge())
                .with_copy(&copy_val)
                .with_action(ActionSpec::copy(&copy_val))
                .with_action(ActionSpec::copy_and_paste(&copy_val))
                .with_action(ActionSpec {
                    id: "reveal_script".into(),
                    label: lang.pick("显示脚本", "Reveal Script").into(),
                    shortcut: None,
                    kind: ActionKind::RevealInExplorer { path: path_str.clone() },
                })
                .with_text_preview(&meta.title, format!("{c0}\n{sub}\n\nCopy: {copy_val}")),
        );
        if out.len() >= limit.min(30) {
            break;
        }
    }
    out
}

fn diag_item(meta: &ScriptMeta, title: String, sub: String) -> ResultItem {
    ResultItem::plugin(format!("script:{}:diag", meta.keyword), "builtin.scripts", title, sub)
        .with_score(9_200)
        .with_monogram(meta.ext.badge())
        .with_badge(meta.ext.badge())
        .with_action(ActionSpec {
            id: "reveal_script".into(),
            label: "Reveal Script".into(),
            shortcut: Some("Enter".into()),
            kind: ActionKind::RevealInExplorer {
                path: meta.path.to_string_lossy().into_owned(),
            },
        })
}

pub(crate) fn build_catalog_item(
    meta: &ScriptMeta,
    score: i64,
    user_arg: &str,
    lang: Lang,
) -> ResultItem {
    let path_str = meta.path.to_string_lossy().into_owned();
    let sub = if !user_arg.is_empty() {
        format!(
            "⚡ \"{user_arg}\" · {}",
            if meta.description.is_empty() { &meta.keyword } else { &meta.description }
        )
    } else if !meta.description.is_empty() {
        format!("{} · {}", meta.keyword, meta.description)
    } else {
        format!("{} ({})", meta.keyword, meta.ext.badge())
    };
    let primary = match meta.mode {
        ScriptMode::Exec => ActionSpec::plugin_exec(
            "builtin.scripts",
            "exec_script",
            lang.pick("异步执行脚本", "Run Script"),
            serde_json::json!({ "path": path_str, "arg": user_arg }),
        ),
        ScriptMode::Inline => {
            let q = if meta.arg_hint.is_some() {
                format!("{} ", meta.keyword)
            } else {
                meta.keyword.clone()
            };
            ActionSpec {
                id: "fill_script_kw".into(),
                label: lang.pick("运行即时脚本", "Run Inline Script").into(),
                shortcut: Some("Enter".into()),
                kind: ActionKind::FillQuery { query: q },
            }
        }
    };
    ResultItem::plugin(format!("script-cmd:{}", meta.keyword), "builtin.scripts", &meta.title, sub)
        .with_score(score)
        .with_monogram(meta.ext.badge())
        .with_badge(if meta.mode == ScriptMode::Exec { "EXEC" } else { meta.ext.badge() })
        .with_copy(&meta.keyword)
        .with_action(primary)
        .with_action(ActionSpec {
            id: "reveal_script".into(),
            label: lang.pick("显示脚本", "Reveal Script").into(),
            shortcut: None,
            kind: ActionKind::RevealInExplorer {
                path: meta.path.to_string_lossy().into_owned(),
            },
        })
        .with_kv_preview(
            format!("Script · {}", meta.title),
            vec![
                ("Keyword".into(), meta.keyword.clone()),
                (
                    "Mode".into(),
                    if meta.mode == ScriptMode::Exec { "exec".into() } else { "inline".into() },
                ),
                ("Arg".into(), meta.arg_hint.clone().unwrap_or_else(|| "(none)".into())),
                ("File".into(), meta.path.to_string_lossy().into_owned()),
            ],
        )
}
