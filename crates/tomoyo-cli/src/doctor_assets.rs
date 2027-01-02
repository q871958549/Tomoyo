//! Plaintext asset schema validation, note/backup audits & `--repair-assets` backup recovery.

use serde::{Deserialize, Serialize};
use std::fs;
use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};
use tomoyo_core::{data_dir, default_workflows, sync_root_dir, TomoyoConfig, WorkflowDef};

#[derive(Debug, Deserialize)]
struct SnippetsSchemaDoc {
    #[serde(default)]
    snippets: Vec<SnippetSchemaItem>,
}

#[derive(Debug, Deserialize)]
#[allow(dead_code)]
struct SnippetSchemaItem {
    keyword: String,
    #[serde(default)]
    title: String,
    #[serde(default)]
    template: String,
}

#[derive(Debug, Deserialize, Serialize)]
struct FlowsSchemaDoc {
    #[serde(default)]
    flows: Vec<WorkflowDef>,
}

#[derive(Debug, Deserialize)]
struct McpSchemaDoc {
    #[serde(default)]
    servers: Vec<McpServerSchemaItem>,
}

#[derive(Debug, Deserialize)]
#[allow(dead_code)]
struct McpServerSchemaItem {
    name: String,
    command: String,
}

pub(crate) fn validate_toml_asset<T: serde::de::DeserializeOwned>(
    path: &Path,
    count_fn: impl FnOnce(&T) -> usize,
) -> Result<Option<usize>, String> {
    if !path.is_file() {
        return Ok(None);
    }
    let raw = fs::read_to_string(path).map_err(|e| format!("read error: {e}"))?;
    let parsed: T = toml::from_str(&raw).map_err(|e| format!("TOML schema error: {e}"))?;
    Ok(Some(count_fn(&parsed)))
}

fn unix_secs() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

fn backup_corrupt_file(path: &Path) -> Result<std::path::PathBuf, String> {
    let fname = path.file_name().and_then(|s| s.to_str()).unwrap_or("asset.toml");
    let bak = path.with_file_name(format!("{fname}.corrupt-{}.bak", unix_secs()));
    if fs::rename(path, &bak).is_err() {
        fs::copy(path, &bak).map_err(|e| format!("backup copy error: {e}"))?;
    }
    Ok(bak)
}

fn latest_valid_config_backup(data_root: &Path) -> Option<String> {
    let dir = data_root.join("backups");
    let mut entries: Vec<_> = fs::read_dir(&dir)
        .ok()?
        .flatten()
        .filter_map(|e| {
            let name = e.file_name().to_string_lossy().into_owned();
            (name.starts_with("config-") && name.ends_with(".toml")).then_some((name, e.path()))
        })
        .collect();
    entries.sort_by(|a, b| b.0.cmp(&a.0));
    for (_, p) in entries {
        if let Ok(raw) = fs::read_to_string(&p)
            && toml::from_str::<TomoyoConfig>(&raw).is_ok()
        {
            return Some(raw);
        }
    }
    None
}

pub(crate) fn repair_corrupt_toml_assets_in(sync_root: &Path, data_root: &Path) -> Vec<String> {
    let mut repaired = Vec::new();
    let cfg_path = sync_root.join("config.toml");
    if validate_toml_asset::<TomoyoConfig>(&cfg_path, |c| c.custom_filters.len()).is_err()
        && let Ok(bak) = backup_corrupt_file(&cfg_path)
    {
        let body = latest_valid_config_backup(data_root)
            .or_else(|| toml::to_string_pretty(&TomoyoConfig::default()).ok())
            .unwrap_or_default();
        if fs::write(&cfg_path, body).is_ok() {
            repaired.push(format!("config.toml (backup -> {})", bak.file_name().unwrap_or_default().to_string_lossy()));
        }
    }
    let snip_path = sync_root.join("snippets.toml");
    if validate_toml_asset::<SnippetsSchemaDoc>(&snip_path, |d| d.snippets.len()).is_err()
        && let Ok(bak) = backup_corrupt_file(&snip_path)
        && fs::write(&snip_path, "snippets = []\n").is_ok()
    {
        repaired.push(format!("snippets.toml (backup -> {})", bak.file_name().unwrap_or_default().to_string_lossy()));
    }
    let flows_path = sync_root.join("flows.toml");
    if validate_toml_asset::<FlowsSchemaDoc>(&flows_path, |d| d.flows.len()).is_err()
        && let Ok(bak) = backup_corrupt_file(&flows_path)
        && let Ok(body) = toml::to_string_pretty(&FlowsSchemaDoc { flows: default_workflows() })
        && fs::write(&flows_path, body).is_ok()
    {
        repaired.push(format!("flows.toml (backup -> {})", bak.file_name().unwrap_or_default().to_string_lossy()));
    }
    let mcp_path = sync_root.join("mcp.toml");
    if validate_toml_asset::<McpSchemaDoc>(&mcp_path, |d| d.servers.len()).is_err()
        && let Ok(bak) = backup_corrupt_file(&mcp_path)
        && fs::write(&mcp_path, "servers = []\n").is_ok()
    {
        repaired.push(format!("mcp.toml (backup -> {})", bak.file_name().unwrap_or_default().to_string_lossy()));
    }
    repaired
}

fn audit_markdown_notes_and_backups(sync_root: &Path, data_root: &Path, warnings: &mut usize) {
    let mut dirs = Vec::new();
    let sn = sync_root.join("notes");
    let dn = data_root.join("notes");
    if sn.is_dir() { dirs.push(sn); }
    if dn != sync_root.join("notes") && dn.is_dir() { dirs.push(dn); }
    let (mut valid_notes, mut open_todos, mut bad_notes) = (0usize, 0usize, 0usize);
    for d in dirs {
        if let Ok(rd) = fs::read_dir(&d) {
            for ent in rd.flatten() {
                let p = ent.path();
                if p.extension().and_then(|s| s.to_str()).is_none_or(|e| !e.eq_ignore_ascii_case("md")) {
                    continue;
                }
                match fs::read_to_string(&p) {
                    Ok(raw) => {
                        let norm = raw.replace("\r\n", "\n");
                        if let Some(rest) = norm.strip_prefix("---\n") && !rest.lines().any(|l| l.trim() == "---") {
                            bad_notes += 1;
                        } else {
                            let (_, open, _) = tomoyo_core::extract_note_wikilinks_and_todos(&tomoyo_core::strip_note_frontmatter_body(&norm));
                            open_todos += open;
                            valid_notes += 1;
                        }
                    }
                    Err(_) => bad_notes += 1,
                }
            }
        }
    }
    if bad_notes > 0 {
        *warnings += 1;
        println!("  [WARN] notes/*.md: {valid_notes} valid, {bad_notes} unreadable/unclosed frontmatter");
    } else {
        println!("  [OK]   notes/*.md ({valid_notes} valid note(s) · {open_todos} open todo(s))");
    }
    let snaps = fs::read_dir(data_root.join("backups"))
        .map(|rd| rd.flatten().filter(|e| e.file_name().to_string_lossy().ends_with(".toml")).count())
        .unwrap_or(0);
    println!("  [OK]   backups/config-*.toml ({snaps} rollback snapshot(s))");
}

pub(crate) fn probe_plaintext_asset_schemas(warnings: &mut usize, repair: bool) {
    let root = sync_root_dir();
    let data_root = data_dir();
    println!("\n--- Plaintext Digital Asset Schemas ({}) ---", root.display());
    if repair {
        for r in repair_corrupt_toml_assets_in(&root, &data_root) {
            println!("  [FIX]  Repaired {r}");
        }
    }

    match validate_toml_asset::<TomoyoConfig>(&TomoyoConfig::config_path(), |c| c.custom_filters.len()) {
        Ok(Some(n)) => println!("  [OK]   config.toml (valid TomoyoConfig · {n} custom filter(s))"),
        Ok(None) => println!("  [INFO] config.toml not initialized yet (created on first launch)"),
        Err(e) => {
            *warnings += 1;
            println!("  [WARN] config.toml: {e} (run with --repair-assets to backup & reset)");
        }
    }
    match validate_toml_asset::<SnippetsSchemaDoc>(&root.join("snippets.toml"), |d| d.snippets.len()) {
        Ok(Some(n)) => println!("  [OK]   snippets.toml ({n} portable snippet(s))"),
        Ok(None) => println!("  [INFO] snippets.toml not created yet (optional)"),
        Err(e) => {
            *warnings += 1;
            println!("  [WARN] snippets.toml: {e}");
        }
    }
    match validate_toml_asset::<FlowsSchemaDoc>(&root.join("flows.toml"), |d| d.flows.len()) {
        Ok(Some(n)) => println!("  [OK]   flows.toml ({n} portable workflow(s))"),
        Ok(None) => println!("  [INFO] flows.toml not created yet (initialized on first query)"),
        Err(e) => {
            *warnings += 1;
            println!("  [WARN] flows.toml: {e}");
        }
    }
    match validate_toml_asset::<McpSchemaDoc>(&root.join("mcp.toml"), |d| d.servers.len()) {
        Ok(Some(n)) => println!("  [OK]   mcp.toml ({n} STDIO MCP server(s))"),
        Ok(None) => println!("  [INFO] mcp.toml not created yet (optional)"),
        Err(e) => {
            *warnings += 1;
            println!("  [WARN] mcp.toml: {e}");
        }
    }
    audit_markdown_notes_and_backups(&root, &data_root, warnings);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::profile_cli::{collect_profile_bundle, diff_profile_bundles, ProfilePluginRef};

    #[test]
    fn validates_and_repairs_corrupt_toml_assets_with_backup() {
        let tmp = std::env::temp_dir().join(format!("tomoyo_doc_assets_{}", std::process::id()));
        let _ = fs::remove_dir_all(&tmp);
        fs::create_dir_all(&tmp).unwrap();

        let snip = tmp.join("snippets.toml");
        fs::write(&snip, "[[snippets]]\nkeyword = \"sig\"\ntemplate = \"-- {{date}}\"\n").unwrap();
        assert_eq!(validate_toml_asset::<SnippetsSchemaDoc>(&snip, |d| d.snippets.len()), Ok(Some(1)));

        let bad_mcp = tmp.join("mcp.toml");
        fs::write(&bad_mcp, "[[servers]]\nmissing_close = [").unwrap();
        assert!(validate_toml_asset::<McpSchemaDoc>(&bad_mcp, |d| d.servers.len()).is_err());

        let bad_flows = tmp.join("flows.toml");
        fs::write(&bad_flows, "[[flows]]\nid = [invalid").unwrap();
        let fixed = repair_corrupt_toml_assets_in(&tmp, &tmp);
        assert_eq!(fixed.len(), 2);
        assert!(validate_toml_asset::<McpSchemaDoc>(&bad_mcp, |d| d.servers.len()).is_ok());
        assert!(validate_toml_asset::<FlowsSchemaDoc>(&bad_flows, |d| d.flows.len()).is_ok());
        let baks = fs::read_dir(&tmp)
            .unwrap()
            .flatten()
            .filter(|e| e.file_name().to_string_lossy().contains(".corrupt-"))
            .count();
        assert_eq!(baks, 2);

        let bundle = collect_profile_bundle(
            &tmp,
            &tmp,
            TomoyoConfig::default(),
            vec![ProfilePluginRef {
                id: "dev.tomoyo.ai".into(),
                version: "3.5.0".into(),
                runtime_badge: "STDIO".into(),
                enabled: true,
            }],
        );
        let json = serde_json::to_string(&bundle).unwrap();
        let reloaded: crate::profile_cli::TomoyoProfileBundle = serde_json::from_str(&json).unwrap();
        assert!(diff_profile_bundles(&bundle, &reloaded).is_empty());
        let _ = fs::remove_dir_all(&tmp);
    }
}
