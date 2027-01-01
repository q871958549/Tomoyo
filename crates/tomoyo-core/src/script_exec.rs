//! Shared injection-safe script command builder, resolver, and bounded transform runner.

use crate::script_meta::{is_ignored_script_filename, parse_script_file_checked, ScriptExt, ScriptMeta, MAX_SCRIPT_FILES};
use std::io::Read;
use std::path::Path;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

const MAX_STDOUT_BYTES: u64 = 64 * 1024;
const MAX_STDERR_BYTES: u64 = 4 * 1024;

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

pub fn find_script_program(candidates: &[&str]) -> Option<String> {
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

pub fn build_script_command(path: &Path, ext: ScriptExt, user_arg: &str, clip: &str) -> Command {
    let mut cmd = match ext {
        ScriptExt::Sh => {
            #[cfg(windows)]
            let bin = find_script_program(&[r"C:\Program Files\Git\bin\bash.exe", "bash"])
                .unwrap_or_else(|| "bash".into());
            #[cfg(not(windows))]
            let bin = find_script_program(&["bash", "sh"]).unwrap_or_else(|| "bash".into());
            let mut c = Command::new(bin);
            c.arg(path).arg(user_arg);
            c
        }
        ScriptExt::Py => {
            #[cfg(windows)]
            let bin = find_script_program(&["python", "python3", "py"]).unwrap_or_else(|| "python".into());
            #[cfg(not(windows))]
            let bin = find_script_program(&["python3", "python"]).unwrap_or_else(|| "python3".into());
            let mut c = Command::new(bin);
            c.env("PYTHONIOENCODING", "utf-8").env("PYTHONUTF8", "1");
            c.arg("-u").arg(path).arg(user_arg);
            c
        }
        ScriptExt::Ps1 => {
            let bin = find_script_program(&["pwsh", "powershell"]).unwrap_or_else(|| "pwsh".into());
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

/// Resolves a `<keyword|filename|stem> [optional arg]` spec strictly inside `dir`.
pub fn resolve_script_by_spec_in(dir: &Path, spec: &str) -> Result<(ScriptMeta, Option<String>), String> {
    let trimmed = spec.trim();
    if trimmed.is_empty() {
        return Err("missing script keyword or filename".into());
    }
    let (target, opt_arg) = match trimmed.split_once(char::is_whitespace) {
        Some((t, rest)) => (t.trim(), Some(rest.trim().to_string()).filter(|s| !s.is_empty())),
        None => (trimmed, None),
    };
    if target.is_empty() || target.contains(['/', '\\', '\0']) || target.contains("..") {
        return Err(format!("invalid script target `{target}`"));
    }
    let canon_dir = std::fs::canonicalize(dir).map_err(|e| format!("scripts dir unavailable: {e}"))?;
    let rd = std::fs::read_dir(&canon_dir).map_err(|e| format!("cannot read scripts dir: {e}"))?;
    let mut entries: Vec<_> = rd.flatten().collect();
    entries.sort_by_key(|e| e.file_name());
    entries.truncate(MAX_SCRIPT_FILES);

    for ent in entries {
        let name_os = ent.file_name();
        let Some(fname) = name_os.to_str() else { continue };
        if is_ignored_script_filename(fname) {
            continue;
        }
        let path = ent.path();
        let Some(ext) = ScriptExt::from_path(&path) else { continue };
        let Ok(canon_path) = std::fs::canonicalize(&path) else { continue };
        if canon_path.parent() != Some(canon_dir.as_path()) || !canon_path.is_file() {
            continue;
        }
        let Ok(meta) = parse_script_file_checked(&canon_path, ext) else { continue };
        let stem = canon_path.file_stem().and_then(|s| s.to_str()).unwrap_or("");
        if meta.keyword.eq_ignore_ascii_case(target)
            || fname.eq_ignore_ascii_case(target)
            || stem.eq_ignore_ascii_case(target)
        {
            return Ok((meta, opt_arg));
        }
    }
    Err(format!("script `{target}` not found"))
}

/// Runs a trusted script command under `dir` with timeout and extracts TSV/plain text output.
pub fn run_script_text_transform_in(
    dir: &Path,
    spec: &str,
    current_text: &str,
    clipboard: &str,
    timeout: Duration,
) -> Result<String, String> {
    let (meta, opt_arg) = resolve_script_by_spec_in(dir, spec)?;
    let arg = opt_arg.as_deref().unwrap_or(current_text);
    let mut cmd = build_script_command(&meta.path, meta.ext, arg, clipboard);
    let mut child = cmd
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("failed to launch `{}`: {e}", meta.keyword))?;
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
            let _ = e.take(MAX_STDERR_BYTES).read_to_end(&mut b);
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
                    unsafe extern "C" { fn kill(pid: i32, sig: i32) -> i32; }
                    if child.id() > 0 {
                        unsafe { let _ = kill(-(child.id() as i32), 9); }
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
        return Err(format!("script `{}` timed out ({}ms)", meta.keyword, timeout.as_millis()));
    };
    let raw_out = String::from_utf8_lossy(&stdout);
    let extracted = extract_script_output(&raw_out);
    if !extracted.is_empty() {
        return Ok(extracted);
    }
    if !st.success() {
        let msg = String::from_utf8_lossy(&stderr)
            .lines()
            .next()
            .unwrap_or("non-zero exit")
            .trim()
            .to_string();
        return Err(format!("script `{}` failed ({st}): {msg}", meta.keyword));
    }
    Ok(String::new())
}

pub fn extract_script_output(raw: &str) -> String {
    if raw.contains('\t') {
        let rows: Vec<String> = raw
            .lines()
            .filter_map(|line| {
                let mut cols = line.trim_matches(['\r', '\n']).splitn(3, '\t');
                let c0 = cols.next().unwrap_or("").trim();
                if c0.is_empty() { return None; }
                let _c1 = cols.next();
                let c2 = cols.next().map(str::trim).filter(|s| !s.is_empty());
                Some(c2.unwrap_or(c0).to_string())
            })
            .collect();
        if !rows.is_empty() {
            return rows.join("\n");
        }
    }
    raw.trim_end_matches(['\r', '\n']).to_string()
}
