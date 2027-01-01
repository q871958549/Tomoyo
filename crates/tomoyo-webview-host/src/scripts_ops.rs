//! Settings Center visual manager for zero-daemon single-file Script Commands.
//!
//! Manages `<data_dir>/scripts/`:
//! - Lists active scripts (`*.{sh,py,ps1,bat,cmd}`) and disabled scripts (`*.disabled`)
//! - Installs curated official script presets with zero external dependencies
//! - Toggles enable/disable by renaming `<name>` <-> `<name>.disabled`
//! - Creates starter scripts & deletes scripts with strict basename traversal guards

use serde::Serialize;
use serde_json::json;
use std::collections::HashSet;
use std::path::{Component, Path, PathBuf};
use tomoyo_core::{parse_script_file_checked, ScriptExt, MAX_SCRIPT_FILES};

const DISABLED_SUFFIX: &str = ".disabled";

#[derive(Debug, Clone, Serialize)]
pub struct ScriptCommandRow {
    pub file_name: String,
    pub path: String,
    pub title: String,
    pub keyword: String,
    pub description: String,
    pub mode: String,
    pub badge: String,
    pub arg_hint: Option<String>,
    pub super_panel: bool,
    pub enabled: bool,
    pub valid: bool,
    pub error: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct ScriptPresetInfo {
    pub id: &'static str,
    pub file_name: &'static str,
    pub keyword: &'static str,
    pub badge: &'static str,
    pub mode: &'static str,
    pub zh_title: &'static str,
    pub en_title: &'static str,
    pub zh_desc: &'static str,
    pub en_desc: &'static str,
    pub installed: bool,
}

#[path = "scripts_presets.rs"]
mod presets;

use presets::PRESETS;

pub fn scripts_dir() -> PathBuf {
    tomoyo_core::data_dir().join("scripts")
}

pub fn list_script_commands() -> Vec<ScriptCommandRow> {
    list_script_commands_at(&scripts_dir())
}

pub fn list_script_presets() -> Vec<ScriptPresetInfo> {
    list_script_presets_at(&scripts_dir())
}

pub fn list_script_presets_at(dir: &Path) -> Vec<ScriptPresetInfo> {
    let os = std::env::consts::OS;
    PRESETS
        .iter()
        .filter(|p| p.platforms.contains(&os))
        .map(|p| {
            let active = dir.join(p.file_name).is_file();
            let disabled = dir.join(format!("{}{DISABLED_SUFFIX}", p.file_name)).is_file();
            ScriptPresetInfo {
                id: p.id,
                file_name: p.file_name,
                keyword: p.keyword,
                badge: p.badge,
                mode: p.mode,
                zh_title: p.zh_title,
                en_title: p.en_title,
                zh_desc: p.zh_desc,
                en_desc: p.en_desc,
                installed: active || disabled,
            }
        })
        .collect()
}

pub fn list_script_commands_at(dir: &Path) -> Vec<ScriptCommandRow> {
    let Ok(rd) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut active_names = HashSet::new();
    let mut candidates: Vec<(String, String, bool, ScriptExt, PathBuf)> = Vec::new();
    for ent in rd.flatten() {
        let name_os = ent.file_name();
        let Some(fname) = name_os.to_str() else { continue };
        if fname.starts_with(['.', '~'])
            || fname.ends_with('~')
            || [".tmp", ".swp", ".bak"].iter().any(|s| fname.ends_with(s))
        {
            continue;
        }
        let path = ent.path();
        if !path.is_file() {
            continue;
        }
        let (active_name, enabled) = match fname.strip_suffix(DISABLED_SUFFIX) {
            Some(base) => (base.to_string(), false),
            None => (fname.to_string(), true),
        };
        let Some(ext) = ScriptExt::from_path(Path::new(&active_name)) else {
            continue;
        };
        if enabled {
            active_names.insert(active_name.clone());
        }
        candidates.push((active_name, fname.to_string(), enabled, ext, path));
    }
    candidates.retain(|(active, _, enabled, _, _)| *enabled || !active_names.contains(active));
    candidates.sort_by(|a, b| a.0.cmp(&b.0));
    candidates.truncate(MAX_SCRIPT_FILES);

    candidates
        .into_iter()
        .map(|(active_name, disk_name, enabled, ext, path)| {
            match parse_script_file_checked(&path, ext) {
                Ok(meta) => ScriptCommandRow {
                    file_name: disk_name,
                    path: path.to_string_lossy().into_owned(),
                    title: meta.title,
                    keyword: meta.keyword,
                    description: meta.description,
                    mode: meta.mode.as_str().to_string(),
                    badge: meta.ext.badge().to_string(),
                    arg_hint: meta.arg_hint,
                    super_panel: meta.super_panel,
                    enabled,
                    valid: true,
                    error: String::new(),
                },
                Err(err) => ScriptCommandRow {
                    file_name: disk_name,
                    path: path.to_string_lossy().into_owned(),
                    title: active_name,
                    keyword: String::new(),
                    description: String::new(),
                    mode: "inline".into(),
                    badge: ext.badge().to_string(),
                    arg_hint: None,
                    super_panel: false,
                    enabled,
                    valid: false,
                    error: err,
                },
            }
        })
        .collect()
}

fn validate_script_basename(raw: &str) -> Result<(String, String), String> {
    if raw.is_empty() || raw.contains(['/', '\\', '\0']) {
        return Err("无效的脚本文件名".into());
    }
    let mut comps = Path::new(raw).components();
    if !matches!(comps.next(), Some(Component::Normal(_))) || comps.next().is_some() {
        return Err("拒绝越界脚本路径".into());
    }
    let active = raw.strip_suffix(DISABLED_SUFFIX).unwrap_or(raw);
    if ScriptExt::from_path(Path::new(active)).is_none() {
        return Err("仅支持 .sh / .py / .ps1 / .bat / .cmd 脚本".into());
    }
    Ok((raw.to_string(), active.to_string()))
}

fn set_exec_if_unix(path: &Path, ext: &str) {
    #[cfg(unix)]
    if matches!(ext, "sh" | "py") {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o755));
    }
    #[cfg(not(unix))]
    let _ = (path, ext);
}

pub fn install_script_preset_at(dir: &Path, preset_id: &str) -> Result<String, String> {
    let preset = PRESETS
        .iter()
        .find(|p| p.id == preset_id)
        .ok_or_else(|| format!("未找到精选脚本 `{preset_id}`"))?;
    std::fs::create_dir_all(dir).map_err(|e| format!("创建脚本目录失败: {e}"))?;
    let active = dir.join(preset.file_name);
    let disabled = dir.join(format!("{}{DISABLED_SUFFIX}", preset.file_name));
    std::fs::write(&active, preset.body).map_err(|e| format!("写入脚本失败: {e}"))?;
    let _ = std::fs::remove_file(&disabled);
    let ext = Path::new(preset.file_name)
        .extension()
        .and_then(|s| s.to_str())
        .unwrap_or("");
    set_exec_if_unix(&active, ext);
    Ok(format!("已启用「{}」（触发词：{}）", preset.zh_title, preset.keyword))
}

pub fn toggle_script_command_at(dir: &Path, file_name: &str, enabled: bool) -> Result<String, String> {
    let (disk, active_name) = validate_script_basename(file_name)?;
    let disabled_name = format!("{active_name}{DISABLED_SUFFIX}");
    let (src_name, dst_name) = if enabled {
        (disabled_name.as_str(), active_name.as_str())
    } else {
        (active_name.as_str(), disabled_name.as_str())
    };
    let src = dir.join(src_name);
    let dst = dir.join(dst_name);
    if !src.is_file() {
        let alt = dir.join(&disk);
        if alt.is_file() && alt == dst {
            return Ok(if enabled { "脚本已处于启用状态".into() } else { "脚本已处于停用状态".into() });
        }
        return Err(format!("脚本文件不存在: {src_name}"));
    }
    std::fs::rename(&src, &dst).map_err(|e| format!("切换状态失败: {e}"))?;
    Ok(if enabled {
        format!("已启用脚本 {active_name}")
    } else {
        format!("已停用脚本 {active_name}")
    })
}

pub fn delete_script_command_at(dir: &Path, file_name: &str) -> Result<String, String> {
    let (_, active_name) = validate_script_basename(file_name)?;
    let active = dir.join(&active_name);
    let disabled = dir.join(format!("{active_name}{DISABLED_SUFFIX}"));
    let mut removed = false;
    for p in [&active, &disabled] {
        if p.is_file() {
            std::fs::remove_file(p).map_err(|e| format!("删除脚本失败: {e}"))?;
            removed = true;
        }
    }
    if !removed {
        return Err(format!("脚本不存在: {active_name}"));
    }
    Ok(format!("已移除脚本 {active_name}"))
}

fn slugify(raw: &str) -> String {
    let mut out = String::new();
    for ch in raw.trim().chars() {
        if ch.is_ascii_alphanumeric() {
            out.push(ch.to_ascii_lowercase());
        } else if !out.ends_with('-') && !out.is_empty() {
            out.push('-');
        }
    }
    let clean = out.trim_matches('-').to_string();
    if clean.is_empty() { "my-script".into() } else { clean }
}

pub fn create_script_command_at(dir: &Path, name: &str, lang: &str) -> Result<String, String> {
    let title = name.trim();
    if title.is_empty() {
        return Err("请输入脚本名称".into());
    }
    let slug = slugify(title);
    let kw = slug.replace('-', "");
    let (ext, body) = match lang.to_ascii_lowercase().as_str() {
        "sh" | "bash" => (
            "sh",
            format!(
                "#!/usr/bin/env bash\n# @tomoyo.title {title}\n# @tomoyo.keyword {kw}\n# @tomoyo.description Custom script command\n# @tomoyo.mode inline\nprintf 'Hello from {title}\\tEdit to customize output\\t{kw}\\n'\n"
            ),
        ),
        "py" | "python" => (
            "py",
            format!(
                "#!/usr/bin/env python3\n# @tomoyo.title {title}\n# @tomoyo.keyword {kw}\n# @tomoyo.description Custom script command\n# @tomoyo.mode inline\nprint(\"Hello from {title}\\tEdit to customize output\\t{kw}\")\n"
            ),
        ),
        "ps1" | "pwsh" | "powershell" => (
            "ps1",
            format!(
                "# @tomoyo.title {title}\r\n# @tomoyo.keyword {kw}\r\n# @tomoyo.description Custom script command\r\n# @tomoyo.mode inline\r\nWrite-Output \"Hello from {title}`tEdit to customize output`t{kw}\"\r\n"
            ),
        ),
        other => return Err(format!("不支持的脚本语言: {other}")),
    };
    std::fs::create_dir_all(dir).map_err(|e| format!("创建目录失败: {e}"))?;
    let target = dir.join(format!("{slug}.{ext}"));
    if target.exists() {
        return Err(format!("脚本 {slug}.{ext} 已存在"));
    }
    std::fs::write(&target, body).map_err(|e| format!("写入脚本失败: {e}"))?;
    set_exec_if_unix(&target, ext);
    Ok(format!("已创建 {slug}.{ext}（触发词：{kw}）"))
}

pub fn toggle_script_super_panel(file_name: &str, pin: bool) -> Result<String, String> {
    toggle_script_super_panel_at(&scripts_dir(), file_name, pin)
}

pub fn toggle_script_super_panel_at(dir: &Path, file_name: &str, pin: bool) -> Result<String, String> {
    let (disk, active_name) = validate_script_basename(file_name)?;
    let target = dir.join(&disk);
    if !target.is_file() {
        return Err(format!("脚本文件不存在: {disk}"));
    }
    let ext = ScriptExt::from_path(Path::new(&active_name))
        .ok_or_else(|| "不支持的脚本扩展名".to_string())?;
    tomoyo_core::set_script_super_panel_flag(&target, ext, pin)?;
    Ok(if pin {
        format!("已将 {active_name} 固定到超级面板")
    } else {
        format!("已从超级面板取消固定 {active_name}")
    })
}

pub fn scripts_updated_reply(dir: &Path, res: Result<String, String>) -> (String, bool) {
    let (ok, msg) = match res {
        Ok(m) => (true, m),
        Err(e) => (false, e),
    };
    let reply = json!({
        "event": "scripts_updated",
        "ok": ok,
        "scripts": list_script_commands_at(dir),
        "presets": list_script_presets_at(dir),
        "scripts_dir": dir.to_string_lossy(),
        "message": msg,
    })
    .to_string();
    (reply, ok)
}

#[cfg(test)]
#[path = "scripts_ops_tests.rs"]
mod tests;
