//! Decentralized SHA-256 verified In-App Plugin Store operations (fetch, install, uninstall).

use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

/// Loads plugin registry entries via scalable catalog index (page 1 default).
pub fn fetch_store_catalog_json(sources: &[String]) -> String {
    crate::store_index::query_store_page_json(&crate::store_index::StoreQuery {
        sources: sources.to_vec(),
        page: 1,
        page_size: 24,
        ..Default::default()
    })
}

fn validate_plugin_target(plugins_root: &Path, plugin_id: &str) -> Result<PathBuf, String> {
    let id = plugin_id.trim();
    if id.is_empty() || id.contains("..") || id.contains(['/', '\\']) {
        return Err("无效的插件 ID".into());
    }
    Ok(plugins_root.join(id.replace('.', "-")))
}

fn read_dir_manifest(dir: &Path) -> Result<tomoyo_protocol::PluginManifest, String> {
    let raw = std::fs::read_to_string(dir.join("tomoyo-plugin.toml"))
        .map_err(|e| format!("读取 tomoyo-plugin.toml 失败: {e}"))?;
    toml::from_str(&raw).map_err(|e| format!("解析 tomoyo-plugin.toml 失败: {e}"))
}

fn copy_stdio_sibling_binary(src_dir: &Path, dst_dir: &Path) {
    let Ok(manifest) = read_dir_manifest(src_dir) else { return };
    let tomoyo_protocol::RuntimeConfig::StdioJsonrpc { command, .. } = manifest.runtime else { return };
    let Some(name) = Path::new(&command).file_name().and_then(|s| s.to_str()) else { return };
    if name.eq_ignore_ascii_case("python") || name.eq_ignore_ascii_case("python3") {
        return;
    }
    let bin = if cfg!(windows) && !name.to_ascii_lowercase().ends_with(".exe") {
        format!("{name}.exe")
    } else {
        name.to_string()
    };
    if dst_dir.join(&bin).is_file() {
        return;
    }
    if let Ok(exe) = std::env::current_exe()
        && let Some(exe_dir) = exe.parent()
    {
        for dir in [Some(exe_dir), exe_dir.parent().filter(|_| exe_dir.file_name().is_some_and(|n| n.eq_ignore_ascii_case("deps")))].into_iter().flatten() {
            let cand = dir.join(&bin);
            if cand.is_file() {
                let _ = std::fs::copy(cand, dst_dir.join(&bin));
                break;
            }
        }
    }
}

pub(crate) fn candidate_offline_package_zip(plugin_id: &str, source: &str) -> Option<PathBuf> {
    let mut rels = Vec::new();
    let src = source.trim();
    if !src.is_empty() && src.to_ascii_lowercase().ends_with(".zip") {
        rels.push(src.to_string());
    }
    let pid = plugin_id.trim();
    if !pid.is_empty() {
        rels.push(format!("registry/packages/{}.zip", pid.replace('.', "-")));
    }
    if !src.is_empty()
        && let Some(folder) = src.trim_end_matches(['/', '\\']).rsplit(['/', '\\']).next()
        && !folder.is_empty()
    {
        rels.push(format!("registry/packages/{folder}.zip"));
    }
    rels.into_iter()
        .flat_map(|r| candidate_local_paths(&r))
        .find(|p| p.is_file())
}

pub(crate) fn probe_source_availability(plugin_id: &str, source: &str) -> (&'static str, bool) {
    let src = source.trim();
    if src.starts_with("https://") || src.starts_with("http://") {
        return ("remote_zip", true);
    }
    if candidate_offline_package_zip(plugin_id, src).is_some() {
        return ("local_zip", true);
    }
    if !src.is_empty()
        && candidate_local_paths(src)
            .into_iter()
            .any(|p| p.join("tomoyo-plugin.toml").is_file())
    {
        return ("local_dir", true);
    }
    ("unavailable", false)
}

pub fn install_plugin_from_source(
    plugin_id: &str,
    source: &str,
    expected_sha256: &str,
) -> Result<(String, String), String> {
    install_plugin_into(&tomoyo_core::data_dir().join("plugins"), plugin_id, source, expected_sha256)
}

pub(crate) fn install_plugin_into(
    plugins_root: &Path,
    plugin_id: &str,
    source: &str,
    expected_sha256: &str,
) -> Result<(String, String), String> {
    let (pid, src, sha) = (plugin_id.trim(), source.trim(), expected_sha256.trim());

    if src.starts_with("https://") || src.starts_with("http://") {
        return if pid.is_empty() {
            let (id, dest, _) =
                tomoyo_core::download_and_install_remote_zip_auto_id(src, sha, true, plugins_root)?;
            Ok((id, dest.to_string_lossy().into_owned()))
        } else {
            let target_dir = validate_plugin_target(plugins_root, pid)?;
            tomoyo_core::download_and_install_remote_zip(src, sha, true, &target_dir)?;
            Ok((pid.to_string(), target_dir.to_string_lossy().into_owned()))
        };
    }

    let explicit_zip = Path::new(src);
    if !src.is_empty() && explicit_zip.is_file() && src.to_ascii_lowercase().ends_with(".zip") {
        let sidecar = if sha.is_empty() {
            std::fs::read_to_string(explicit_zip.with_extension("zip.sha256"))
                .ok()
                .and_then(|s| s.split_whitespace().next().map(ToString::to_string))
                .unwrap_or_default()
        } else {
            sha.to_string()
        };
        let (id, dest, _) = tomoyo_core::install_zip_auto_id(explicit_zip, &sidecar, plugins_root)?;
        if !pid.is_empty() && !id.eq_ignore_ascii_case(pid) {
            let _ = std::fs::remove_dir_all(&dest);
            return Err(format!("ZIP 包插件 ID 不匹配：期望 `{pid}`，实际 `{id}`"));
        }
        return Ok((id, dest.to_string_lossy().into_owned()));
    }

    if !src.is_empty()
        && let Some(src_dir) = candidate_local_paths(src)
            .into_iter()
            .find(|p| p.join("tomoyo-plugin.toml").is_file())
    {
        let resolved_id = if pid.is_empty() { read_dir_manifest(&src_dir)?.id } else { pid.to_string() };
        let target_dir = validate_plugin_target(plugins_root, &resolved_id)?;
        let actual_sha = compute_plugin_sha256(&src_dir).map_err(|e| format!("SHA-256 计算失败: {e}"))?;
        if !sha.is_empty() && !sha.eq_ignore_ascii_case(&actual_sha) {
            return Err(format!(
                "安全阻断：SHA-256 不匹配！期望 {}，实际 {}",
                &sha[..sha.len().min(12)],
                &actual_sha[..12]
            ));
        }
        copy_plugin_files(&src_dir, &target_dir).map_err(|e| format!("复制文件失败: {e}"))?;
        copy_stdio_sibling_binary(&src_dir, &target_dir);
        return Ok((resolved_id, target_dir.to_string_lossy().into_owned()));
    }

    if let Some(zip_path) = candidate_offline_package_zip(pid, src) {
        let sidecar = std::fs::read_to_string(zip_path.with_extension("zip.sha256"))
            .ok()
            .and_then(|s| s.split_whitespace().next().map(ToString::to_string))
            .unwrap_or_default();
        let (id, dest, _) = tomoyo_core::install_zip_auto_id(&zip_path, &sidecar, plugins_root)?;
        if !pid.is_empty() && !id.eq_ignore_ascii_case(pid) {
            let _ = std::fs::remove_dir_all(&dest);
            return Err(format!("离线包插件 ID 不匹配：期望 `{pid}`，实际 `{id}`"));
        }
        return Ok((id, dest.to_string_lossy().into_owned()));
    }

    Err(format!(
        "未找到插件离线包或源码目录 `{src}`（可在市场顶部点击「导入 .zip」或「URL 安装」手动安装）"
    ))
}

pub fn uninstall_user_plugin(plugin_id: &str) -> Result<(), String> {
    uninstall_plugin_in(&tomoyo_core::data_dir().join("plugins"), plugin_id)
}

pub(crate) fn uninstall_plugin_in(plugins_root: &Path, plugin_id: &str) -> Result<(), String> {
    let target_dir = validate_plugin_target(plugins_root, plugin_id)?;
    if !target_dir.is_dir() {
        return Err("该插件属于随包内置示例插件，无法从用户目录卸载".into());
    }
    std::fs::remove_dir_all(&target_dir).map_err(|e| format!("删除目录失败: {e}"))?;
    Ok(())
}

pub(crate) fn candidate_local_paths(rel: &str) -> Vec<PathBuf> {
    let mut out = vec![PathBuf::from(rel), tomoyo_core::data_dir().join(rel)];
    #[cfg(target_os = "linux")]
    {
        out.push(PathBuf::from("/usr/share/tomoyo").join(rel));
        out.push(PathBuf::from("/usr/local/share/tomoyo").join(rel));
    }
    if let Ok(exe) = std::env::current_exe() {
        let mut cur = exe.parent();
        for _ in 0..4 {
            if let Some(dir) = cur {
                out.push(dir.join(rel));
                cur = dir.parent();
            } else {
                break;
            }
        }
    }
    out
}

fn compute_plugin_sha256(dir: &Path) -> Result<String, std::io::Error> {
    let mut files = BTreeMap::<String, PathBuf>::new();
    collect_plugin_files(dir, dir, &mut files)?;
    let mut hasher = Sha256::new();
    for (rel, path) in files {
        hasher.update(rel.as_bytes());
        hasher.update(b"\0");
        let data = std::fs::read(&path)?;
        hasher.update((data.len() as u64).to_le_bytes());
        hasher.update(&data);
    }
    let digest = hasher.finalize();
    Ok(digest.iter().map(|b| format!("{b:02x}")).collect())
}

fn collect_plugin_files(
    root: &Path,
    cur: &Path,
    out: &mut BTreeMap<String, PathBuf>,
) -> Result<(), std::io::Error> {
    for ent in std::fs::read_dir(cur)? {
        let ent = ent?;
        let path = ent.path();
        let name = ent.file_name();
        let name_str = name.to_string_lossy();
        if matches!(
            name_str.as_ref(),
            "target" | "node_modules" | "__pycache__" | ".git" | "Cargo.lock"
        ) {
            continue;
        }
        if path.is_dir() {
            collect_plugin_files(root, &path, out)?;
        } else if path.is_file() {
            let rel = path
                .strip_prefix(root)
                .unwrap_or(&path)
                .to_string_lossy()
                .replace('\\', "/");
            out.insert(rel, path);
        }
    }
    Ok(())
}

fn copy_plugin_files(src: &Path, dst: &Path) -> Result<(), std::io::Error> {
    let mut files = BTreeMap::new();
    collect_plugin_files(src, src, &mut files)?;
    let parent = dst.parent().unwrap_or_else(|| Path::new("."));
    std::fs::create_dir_all(parent)?;
    let staging = parent.join(format!(
        ".{}.staging-{}",
        dst.file_name().and_then(|s| s.to_str()).unwrap_or("plugin"),
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&staging);
    std::fs::create_dir_all(&staging)?;
    for (rel, path) in files {
        let target = staging.join(&rel);
        if let Some(p) = target.parent() {
            std::fs::create_dir_all(p)?;
        }
        std::fs::copy(&path, &target)?;
    }
    if dst.exists() {
        let _ = std::fs::remove_dir_all(dst);
    }
    if std::fs::rename(&staging, dst).is_err() {
        std::fs::create_dir_all(dst)?;
        let mut staged = BTreeMap::new();
        collect_plugin_files(&staging, &staging, &mut staged)?;
        for (rel, path) in staged {
            let target = dst.join(&rel);
            if let Some(p) = target.parent() {
                std::fs::create_dir_all(p)?;
            }
            std::fs::copy(&path, &target)?;
        }
        let _ = std::fs::remove_dir_all(&staging);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn stored_zip(items: &[(&str, &[u8])]) -> Vec<u8> {
        let crc = |b: &[u8]| b.iter().fold(!0u32, |c, &x| (0..8).fold(c ^ x as u32, |v, _| (v >> 1) ^ (0xEDB88320 & (v & 1).wrapping_neg()))) ^ !0u32;
        let (mut out, mut cd) = (Vec::new(), Vec::new());
        for (name, data) in items {
            let (off, sum, nb) = (out.len() as u32, crc(data), name.as_bytes());
            out.extend_from_slice(&0x0403_4b50u32.to_le_bytes());
            out.extend_from_slice(&[20,0,0,0,0,0,0,0,0,0]);
            out.extend_from_slice(&sum.to_le_bytes());
            out.extend_from_slice(&(data.len() as u32).to_le_bytes());
            out.extend_from_slice(&(data.len() as u32).to_le_bytes());
            out.extend_from_slice(&(nb.len() as u16).to_le_bytes());
            out.extend_from_slice(&0u16.to_le_bytes());
            out.extend_from_slice(nb);
            out.extend_from_slice(data);
            cd.extend_from_slice(&0x0201_4b50u32.to_le_bytes());
            cd.extend_from_slice(&[20,0,20,0,0,0,0,0,0,0,0,0]);
            cd.extend_from_slice(&sum.to_le_bytes());
            cd.extend_from_slice(&(data.len() as u32).to_le_bytes());
            cd.extend_from_slice(&(data.len() as u32).to_le_bytes());
            cd.extend_from_slice(&(nb.len() as u16).to_le_bytes());
            cd.extend_from_slice(&[0u8; 12]);
            cd.extend_from_slice(&off.to_le_bytes());
            cd.extend_from_slice(nb);
        }
        let cd_off = out.len() as u32;
        out.extend_from_slice(&cd);
        out.extend_from_slice(&0x0605_4b50u32.to_le_bytes());
        out.extend_from_slice(&0u32.to_le_bytes());
        out.extend_from_slice(&(items.len() as u16).to_le_bytes());
        out.extend_from_slice(&(items.len() as u16).to_le_bytes());
        out.extend_from_slice(&(cd.len() as u32).to_le_bytes());
        out.extend_from_slice(&cd_off.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out
    }

    #[test]
    fn probes_availability_and_installs_zip_with_id_check() {
        assert_eq!(probe_source_availability("a.b", "https://x.test/p.zip"), ("remote_zip", true));
        assert_eq!(probe_source_availability("missing.id", "plugins/nope"), ("unavailable", false));
        let root = std::env::temp_dir().join(format!("tomoyo_store_zip_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let plugins_root = root.join("plugins");
        let zip_path = root.join("sample.zip");
        std::fs::create_dir_all(&plugins_root).unwrap();
        let manifest = b"id = \"dev.test.pack\"\nname = \"Pack\"\nversion = \"0.1.0\"\n[runtime]\nkind = \"webview\"\nentry = \"index.html\"\n[triggers]\nkeywords = [\"pk\"]\n";
        std::fs::write(&zip_path, stored_zip(&[("tomoyo-plugin.toml", manifest), ("index.html", b"<p>ok</p>")])).unwrap();
        let zp = zip_path.to_string_lossy().into_owned();
        assert!(install_plugin_into(&plugins_root, "wrong.id", &zp, "").unwrap_err().contains("不匹配"));
        let (id, dest) = install_plugin_into(&plugins_root, "", &zp, "").unwrap();
        assert_eq!(id, "dev.test.pack");
        assert!(Path::new(&dest).join("index.html").is_file());
        uninstall_plugin_in(&plugins_root, &id).unwrap();
        assert!(!Path::new(&dest).exists());
        let _ = std::fs::remove_dir_all(&root);
    }
}
