//! Protocol v3 + TypeScript-typed project scaffolding (`python`, `rust`, `wasm`, `webview`).

use crate::scaffold_templates as tpl;
use std::path::{Component, Path};

const TOMOYO_DTS: &str = include_str!("../../../docs/tomoyo.d.ts");

fn relative_path(from: &Path, to: &Path) -> Option<String> {
    let f_comps: Vec<_> = from.components().collect();
    let t_comps: Vec<_> = to.components().collect();
    let mut common = 0usize;
    while common < f_comps.len() && common < t_comps.len() && f_comps[common] == t_comps[common] {
        common += 1;
    }
    if common == 0 && matches!(f_comps.first(), Some(Component::Prefix(_))) {
        return None;
    }
    let mut parts = Vec::new();
    for c in &f_comps[common..] {
        if matches!(c, Component::Normal(_)) {
            parts.push("..".to_string());
        }
    }
    for c in &t_comps[common..] {
        if let Component::Normal(s) = c {
            parts.push(s.to_string_lossy().into_owned());
        }
    }
    Some(if parts.is_empty() { ".".into() } else { parts.join("/") })
}

pub(crate) fn resolve_sdk_dep(target_dir: &Path, crate_name: &str, sdk_override: Option<&Path>) -> String {
    let abs_target = std::fs::canonicalize(target_dir).unwrap_or_else(|_| {
        std::env::current_dir()
            .map(|c| c.join(target_dir))
            .unwrap_or_else(|_| target_dir.to_path_buf())
    });

    if let Some(root) = sdk_override {
        let abs_root = std::fs::canonicalize(root).unwrap_or_else(|_| root.to_path_buf());
        let crate_dir = abs_root.join(crate_name);
        let rel = relative_path(&abs_target, &crate_dir)
            .unwrap_or_else(|| crate_dir.to_string_lossy().replace('\\', "/"));
        return format!("{crate_name} = {{ path = \"{rel}\" }}");
    }

    let mut cur = Some(abs_target.as_path());
    while let Some(anc) = cur {
        let candidate = anc.join("crates").join(crate_name);
        if candidate.join("Cargo.toml").is_file() {
            let rel = relative_path(&abs_target, &candidate)
                .unwrap_or_else(|| candidate.to_string_lossy().replace('\\', "/"));
            return format!("{crate_name} = {{ path = \"{rel}\" }}");
        }
        cur = anc.parent();
    }

    format!("{crate_name} = {{ git = \"https://github.com/q871958549/Tomoyo\", branch = \"main\" }}")
}

pub fn scaffold_python(dir: &Path, name: &str, slug: &str) -> std::io::Result<()> {
    std::fs::write(dir.join("tomoyo-plugin.toml"), tpl::python_manifest(name, slug))?;
    std::fs::write(dir.join("main.py"), tpl::python_main(name, slug))?;
    crate::scaffold_readme::write_plugin_readme(dir, name, slug, "python")
}

pub fn scaffold_rust(dir: &Path, name: &str, slug: &str, sdk_dir: Option<&Path>) -> std::io::Result<()> {
    let sdk_dep = resolve_sdk_dep(dir, "tomoyo-sdk", sdk_dir);
    let cargo = format!(
        "[package]\nname = \"tomoyo-plugin-{slug}\"\nversion = \"0.1.0\"\nedition = \"2024\"\n\n[dependencies]\n{sdk_dep}\n"
    );
    std::fs::create_dir_all(dir.join("src"))?;
    std::fs::write(dir.join("tomoyo-plugin.toml"), tpl::rust_manifest(name, slug))?;
    std::fs::write(dir.join("Cargo.toml"), cargo)?;
    std::fs::write(dir.join("src/main.rs"), tpl::rust_main(name, slug))?;
    crate::scaffold_readme::write_plugin_readme(dir, name, slug, "rust")
}

pub fn scaffold_wasm(dir: &Path, name: &str, slug: &str, sdk_dir: Option<&Path>) -> std::io::Result<()> {
    let sdk_dep = resolve_sdk_dep(dir, "tomoyo-wasm-sdk", sdk_dir);
    let cargo = format!(
        "[package]\nname = \"tomoyo-wasm-{slug}\"\nversion = \"0.1.0\"\nedition = \"2024\"\n\n[lib]\ncrate-type = [\"cdylib\"]\n\n[dependencies]\n{sdk_dep}\nserde_json = \"1.0\"\n"
    );
    std::fs::create_dir_all(dir.join("src"))?;
    std::fs::write(dir.join("tomoyo-plugin.toml"), tpl::wasm_manifest(name, slug))?;
    std::fs::write(dir.join("Cargo.toml"), cargo)?;
    std::fs::write(dir.join("src/lib.rs"), tpl::wasm_lib(name, slug))?;
    crate::scaffold_readme::write_plugin_readme(dir, name, slug, "wasm")
}

pub fn scaffold_webview(dir: &Path, name: &str, slug: &str) -> std::io::Result<()> {
    std::fs::write(dir.join("tomoyo-plugin.toml"), tpl::webview_manifest(name, slug))?;
    std::fs::write(dir.join("index.html"), tpl::webview_html(name))?;
    std::fs::write(dir.join("tomoyo.d.ts"), TOMOYO_DTS)?;
    crate::scaffold_readme::write_plugin_readme(dir, name, slug, "webview")
}

#[cfg(test)]
#[path = "scaffold_tests.rs"]
mod tests;
