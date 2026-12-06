//! Plaintext asset schema validation & Linux multi-compositor readiness probes (`tomoyo-cli doctor`).

use serde::Deserialize;
use std::path::Path;
use tomoyo_core::{sync_root_dir, TomoyoConfig, WorkflowDef};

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

#[derive(Debug, Deserialize)]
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
    let raw = std::fs::read_to_string(path).map_err(|e| format!("read error: {e}"))?;
    let parsed: T = toml::from_str(&raw).map_err(|e| format!("TOML schema error: {e}"))?;
    Ok(Some(count_fn(&parsed)))
}

pub(crate) fn probe_plaintext_asset_schemas(warnings: &mut usize) {
    let root = sync_root_dir();
    println!("\n--- Plaintext Digital Asset Schemas ({}) ---", root.display());

    match validate_toml_asset::<TomoyoConfig>(&TomoyoConfig::config_path(), |c| c.custom_filters.len()) {
        Ok(Some(n)) => println!("  [OK]   config.toml (valid TomoyoConfig · {n} custom filter(s))"),
        Ok(None) => println!("  [INFO] config.toml not initialized yet (created on first launch)"),
        Err(e) => {
            *warnings += 1;
            println!("  [WARN] config.toml: {e}");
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
}

#[cfg(target_os = "linux")]
pub(crate) fn probe_linux_compositor_stack() {
    let wayland = std::env::var_os("WAYLAND_DISPLAY").is_some()
        || std::env::var("XDG_SESSION_TYPE").is_ok_and(|v| v.eq_ignore_ascii_case("wayland"));
    let hypr = std::env::var("HYPRLAND_INSTANCE_SIGNATURE").ok().filter(|s| !s.is_empty());
    let sway = std::env::var("SWAYSOCK").ok().filter(|s| !s.is_empty());
    let desk = std::env::var("XDG_CURRENT_DESKTOP").unwrap_or_default();
    let comp = if !wayland {
        "X11"
    } else if hypr.is_some() {
        "Hyprland"
    } else if sway.is_some() {
        "Sway"
    } else if desk.to_ascii_lowercase().contains("kde") {
        "KDE Plasma Wayland"
    } else if desk.to_ascii_lowercase().contains("gnome") {
        "GNOME Wayland"
    } else {
        "Wayland (other)"
    };
    println!("\n--- Linux Multi-Compositor Readiness ---");
    println!("  [OK]   Detected desktop/compositor: {comp}");
    let has_tool = |bin: &str| {
        std::env::var_os("PATH")
            .map(|p| std::env::split_paths(&p).any(|d| d.join(bin).is_file()))
            .unwrap_or(false)
    };
    let tools = ["wl-copy", "wl-paste", "hyprctl", "swaymsg", "kdotool"];
    let ready: Vec<&str> = tools.into_iter().filter(|b| has_tool(b)).collect();
    println!(
        "  [INFO] Available compositor helpers: {}",
        if ready.is_empty() { "builtin GTK/GDK/Portal only".into() } else { ready.join(", ") }
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::profile_cli::{collect_profile_bundle, diff_profile_bundles, ProfilePluginRef};

    #[test]
    fn validates_portable_toml_schemas_and_rejects_corrupt_files() {
        let tmp = std::env::temp_dir().join(format!("tomoyo_doc_assets_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp);
        std::fs::create_dir_all(&tmp).unwrap();

        let snip = tmp.join("snippets.toml");
        std::fs::write(&snip, "[[snippets]]\nkeyword = \"sig\"\ntemplate = \"-- {{date}}\"\n").unwrap();
        assert_eq!(validate_toml_asset::<SnippetsSchemaDoc>(&snip, |d| d.snippets.len()), Ok(Some(1)));

        let bad = tmp.join("broken_mcp.toml");
        std::fs::write(&bad, "[[servers]]\nmissing_close = [").unwrap();
        assert!(validate_toml_asset::<McpSchemaDoc>(&bad, |d| d.servers.len()).is_err());

        let flows_p = tmp.join("flows.toml");
        std::fs::write(
            &flows_p,
            "[[flows]]\nid=\"a\"\nname=\"Quick\"\npin_to_super_panel=true\nsteps=[{kind=\"if_contains\",value=\"ok\"},{kind=\"copy_text\"}]\n",
        )
        .unwrap();
        assert_eq!(validate_toml_asset::<FlowsSchemaDoc>(&flows_p, |d| d.flows.len()), Ok(Some(1)));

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

        let _ = std::fs::remove_dir_all(&tmp);
    }
}
