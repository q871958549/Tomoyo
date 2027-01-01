//! Shared `@tomoyo.*` single-file Script Command metadata parser & filename guard.
//!
//! Used symmetrically by `tomoyo-providers` (runtime scanner), `tomoyo-cli` (`script check`),
//! and `tomoyo-webview-host` (Settings Center visual Script Manager).

use std::io::{BufRead, BufReader, Read};
use std::path::{Path, PathBuf};

pub const MAX_SCRIPT_FILES: usize = 64;
pub const MAX_SCRIPT_HEADER_LINES: usize = 30;
const MAX_HEADER_BYTES: u64 = 8 * 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ScriptMode {
    Inline,
    Exec,
}

impl ScriptMode {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Inline => "inline",
            Self::Exec => "exec",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ScriptExt {
    Sh,
    Py,
    Ps1,
    Bat,
    Cmd,
}

impl ScriptExt {
    pub fn from_path(path: &Path) -> Option<Self> {
        Self::from_ext_str(path.extension()?.to_str()?)
    }

    pub fn from_ext_str(ext: &str) -> Option<Self> {
        match ext.to_ascii_lowercase().as_str() {
            "sh" => Some(Self::Sh),
            "py" => Some(Self::Py),
            "ps1" => Some(Self::Ps1),
            "bat" => Some(Self::Bat),
            "cmd" => Some(Self::Cmd),
            _ => None,
        }
    }

    pub fn badge(self) -> &'static str {
        match self {
            Self::Sh => "SH",
            Self::Py => "PY",
            Self::Ps1 => "PS1",
            Self::Bat | Self::Cmd => "BAT",
        }
    }
}

pub const MAX_SUPER_PANEL_SCRIPTS: usize = 4;

#[derive(Debug, Clone)]
pub struct ScriptMeta {
    pub path: PathBuf,
    pub ext: ScriptExt,
    pub title: String,
    pub keyword: String,
    pub description: String,
    pub mode: ScriptMode,
    pub arg_hint: Option<String>,
    pub super_panel: bool,
}

/// Returns true for hidden, backup, editor-temp, or explicitly disabled script filenames.
pub fn is_ignored_script_filename(name: &str) -> bool {
    name.starts_with(['.', '~'])
        || name.ends_with('~')
        || [".tmp", ".swp", ".bak", ".disabled"]
            .iter()
            .any(|s| name.ends_with(s))
}

/// Parses `@tomoyo.*` header directives from up to 30 comment lines.
pub fn parse_script_headers(
    lines: &[&str],
    path: &Path,
    ext: ScriptExt,
) -> Result<ScriptMeta, String> {
    let (mut title, mut keyword, mut arg_hint) = (None, None, None);
    let mut description = String::new();
    let mut mode = ScriptMode::Inline;
    let mut super_panel = false;
    for raw in lines.iter().take(MAX_SCRIPT_HEADER_LINES) {
        let Some(tag_rest) = strip_comment_tag(raw) else {
            continue;
        };
        let (k, v) = tag_rest
            .split_once(char::is_whitespace)
            .map_or((tag_rest.trim_end_matches(':'), ""), |(k, v)| {
                (k.trim_end_matches(':'), v.trim())
            });
        match k {
            "title" if !v.is_empty() => title = Some(v.to_string()),
            "keyword" if !v.is_empty() => {
                if v.contains(char::is_whitespace) || v.starts_with([':', '@']) {
                    return Err(format!(
                        "invalid `@tomoyo.keyword {v}` (must be single token without `:`/`@`)"
                    ));
                }
                keyword = Some(v.to_ascii_lowercase());
            }
            "description" => description = v.to_string(),
            "mode" if !v.is_empty() => {
                mode = match v.to_ascii_lowercase().as_str() {
                    "inline" => ScriptMode::Inline,
                    "exec" => ScriptMode::Exec,
                    other => {
                        return Err(format!(
                            "unsupported `@tomoyo.mode {other}` (use inline|exec)"
                        ));
                    }
                };
            }
            "arg" if !v.is_empty() => arg_hint = Some(v.to_string()),
            "super_panel" if !v.is_empty() => {
                super_panel = match v.to_ascii_lowercase().as_str() {
                    "true" | "1" | "yes" => true,
                    "false" | "0" | "no" => false,
                    other => {
                        return Err(format!(
                            "invalid `@tomoyo.super_panel {other}` (use true|false)"
                        ));
                    }
                };
            }
            _ => {}
        }
    }
    Ok(ScriptMeta {
        path: path.to_path_buf(),
        ext,
        title: title.ok_or_else(|| "missing required `@tomoyo.title`".to_string())?,
        keyword: keyword.ok_or_else(|| "missing required `@tomoyo.keyword`".to_string())?,
        description,
        mode,
        arg_hint,
        super_panel,
    })
}

/// Reads the first 8 KiB / 30 lines of a script file and parses its `@tomoyo.*` headers.
pub fn parse_script_file_checked(path: &Path, ext: ScriptExt) -> Result<ScriptMeta, String> {
    let file = std::fs::File::open(path).map_err(|e| e.to_string())?;
    let mut reader = BufReader::new(file.take(MAX_HEADER_BYTES));
    let mut lines = Vec::with_capacity(MAX_SCRIPT_HEADER_LINES);
    let mut buf = String::new();
    while lines.len() < MAX_SCRIPT_HEADER_LINES
        && reader.read_line(&mut buf).map_err(|e| e.to_string())? > 0
    {
        lines.push(buf.trim_end_matches(['\r', '\n']).to_string());
        buf.clear();
    }
    let refs: Vec<&str> = lines.iter().map(String::as_str).collect();
    parse_script_headers(&refs, path, ext)
}

/// Atomically updates or inserts `@tomoyo.super_panel true|false` in the script header.
pub fn set_script_super_panel_flag(path: &Path, ext: ScriptExt, pin: bool) -> Result<(), String> {
    let raw = std::fs::read_to_string(path).map_err(|e| e.to_string())?;
    let eol = if raw.contains("\r\n") { "\r\n" } else { "\n" };
    let has_trailing = raw.ends_with('\n');
    let mut lines: Vec<String> = raw.lines().map(ToString::to_string).collect();
    let prefix = match ext {
        ScriptExt::Bat | ScriptExt::Cmd => "::",
        ScriptExt::Sh | ScriptExt::Py | ScriptExt::Ps1 => "#",
    };
    let val = if pin { "true" } else { "false" };
    let new_line = format!("{prefix} @tomoyo.super_panel {val}");
    let limit = lines.len().min(MAX_SCRIPT_HEADER_LINES);
    let mut found_idx = None;
    let mut kw_idx = None;
    for (i, ln) in lines.iter().take(limit).enumerate() {
        if let Some(rest) = strip_comment_tag(ln) {
            let k = rest.split_once(char::is_whitespace).map_or(rest.trim_end_matches(':'), |(k, _)| k.trim_end_matches(':'));
            if k == "super_panel" {
                found_idx = Some(i);
                break;
            }
            if k == "keyword" {
                kw_idx = Some(i);
            }
        }
    }
    if let Some(idx) = found_idx {
        lines[idx] = new_line;
    } else if let Some(idx) = kw_idx {
        lines.insert(idx + 1, new_line);
    } else {
        lines.insert(0, new_line);
    }
    let mut out = lines.join(eol);
    if has_trailing {
        out.push_str(eol);
    }
    let tmp = path.with_extension("tomoyo_sp_tmp");
    let orig_meta = std::fs::metadata(path).ok();
    std::fs::write(&tmp, out).map_err(|e| e.to_string())?;
    #[cfg(unix)]
    if let Some(m) = orig_meta {
        let _ = std::fs::set_permissions(&tmp, m.permissions());
    }
    let _ = orig_meta;
    std::fs::rename(&tmp, path).map_err(|e| {
        let _ = std::fs::remove_file(&tmp);
        e.to_string()
    })
}

/// Lists valid active scripts marked `@tomoyo.super_panel true` in `dir`, capped at 4.
pub fn list_super_panel_scripts_in(dir: &Path) -> Vec<ScriptMeta> {
    let Ok(rd) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut files: Vec<(PathBuf, ScriptExt)> = rd
        .flatten()
        .filter_map(|ent| {
            let name = ent.file_name();
            if is_ignored_script_filename(name.to_str()?) {
                return None;
            }
            let path = ent.path();
            let ext = ScriptExt::from_path(&path)?;
            path.is_file().then_some((path, ext))
        })
        .collect();
    files.sort_by(|a, b| a.0.file_name().cmp(&b.0.file_name()));
    files.truncate(MAX_SCRIPT_FILES);
    files
        .into_iter()
        .filter_map(|(path, ext)| parse_script_file_checked(&path, ext).ok())
        .filter(|m| m.super_panel)
        .take(MAX_SUPER_PANEL_SCRIPTS)
        .collect()
}

pub fn list_super_panel_scripts() -> Vec<ScriptMeta> {
    list_super_panel_scripts_in(&crate::data_dir().join("scripts"))
}

fn strip_comment_tag(line: &str) -> Option<&str> {
    let t = line.trim_start_matches('\u{feff}').trim();
    let body = if let Some(r) = t
        .strip_prefix('#')
        .or_else(|| t.strip_prefix("//"))
        .or_else(|| t.strip_prefix("::"))
    {
        r.trim_start()
    } else if t.len() >= 4 && t[..4].eq_ignore_ascii_case("rem ") {
        t[4..].trim_start()
    } else if t.len() >= 5 && t[..5].eq_ignore_ascii_case("@rem ") {
        t[5..].trim_start()
    } else {
        return None;
    };
    body.strip_prefix("@tomoyo.")
}
