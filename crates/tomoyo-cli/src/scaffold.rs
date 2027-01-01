//! Protocol v3 project scaffolding (`python`, `rust`, `wasm`, `webview`) and
//! Zero-Compile Single-File Script Commands (`tomoyo-cli script new` / `script check`).

use crate::{flag_val, scaffold_templates as tpl};
use std::collections::HashMap;
use std::io::{BufRead, BufReader, Read};
use std::path::{Component, Path, PathBuf};

const TOMOYO_DTS: &str = include_str!("../../../docs/tomoyo.d.ts");

#[derive(Debug, Clone)]
pub struct VerifiedScript {
    pub path: PathBuf,
    pub title: String,
    pub keyword: String,
    pub mode: String,
    pub arg_hint: Option<String>,
}

pub(crate) fn cmd_new(args: &[String]) -> i32 {
    let Some(name) = args.first().filter(|s| !s.starts_with('-')) else {
        eprintln!("Usage: tomoyo-cli new <name> [--lang rust|wasm|python|webview] [--dir <path>] [--sdk-dir <path>]");
        return 1;
    };
    let lang = flag_val(args, "--lang").unwrap_or("python");
    let root = flag_val(args, "--dir").map(PathBuf::from).unwrap_or_else(|| PathBuf::from("plugins"));
    let sdk_dir = flag_val(args, "--sdk-dir").map(PathBuf::from);
    let slug = slugify(name);
    let target_dir = root.join(&slug);
    if target_dir.exists() {
        eprintln!("Error: target directory already exists: {}", target_dir.display());
        return 1;
    }
    if let Err(e) = std::fs::create_dir_all(&target_dir) {
        eprintln!("Failed to create directory: {e}");
        return 1;
    }
    let result = match lang {
        "python" => scaffold_python(&target_dir, name, &slug),
        "rust" => scaffold_rust(&target_dir, name, &slug, sdk_dir.as_deref()),
        "wasm" => scaffold_wasm(&target_dir, name, &slug, sdk_dir.as_deref()),
        "webview" => scaffold_webview(&target_dir, name, &slug),
        other => {
            eprintln!("Unsupported --lang `{other}`. Choose: rust, wasm, python, webview");
            return 1;
        }
    };
    match result {
        Ok(()) => {
            println!("Created {lang} plugin `{name}` at {}", target_dir.display());
            println!("Next: run `tomoyo-cli verify {}`", target_dir.display());
            0
        }
        Err(e) => {
            eprintln!("Scaffold failed: {e}");
            1
        }
    }
}

pub(crate) fn cmd_script(args: &[String]) -> i32 {
    match args.first().map(String::as_str) {
        Some("new") => {
            let sub = &args[1..];
            let Some(name) = sub.first().filter(|s| !s.starts_with('-')) else {
                eprintln!("Usage: tomoyo-cli script new <name> [--lang sh|py|ps1] [--dir <dir>]");
                return 1;
            };
            let default_lang = if cfg!(windows) { "ps1" } else { "sh" };
            let lang = flag_val(sub, "--lang").unwrap_or(default_lang);
            let dir = flag_val(sub, "--dir")
                .map(PathBuf::from)
                .unwrap_or_else(|| tomoyo_core::data_dir().join("scripts"));
            match scaffold_script_command(&dir, name, lang) {
                Ok(out_path) => {
                    println!("[CREATED] Script command `{name}` -> {}", out_path.display());
                    println!("Next: run `tomoyo-cli script check --dir {}`", dir.display());
                    0
                }
                Err(e) => {
                    eprintln!("Error: {e}");
                    1
                }
            }
        }
        Some("check") => {
            let sub = &args[1..];
            let dir = flag_val(sub, "--dir")
                .or_else(|| sub.first().filter(|s| !s.starts_with('-')).map(String::as_str))
                .map(PathBuf::from)
                .unwrap_or_else(|| tomoyo_core::data_dir().join("scripts"));
            match check_script_dir(&dir) {
                Ok(found) => {
                    for s in &found {
                        let fname = s.path.file_name().and_then(|n| n.to_str()).unwrap_or("?");
                        let arg_col = s.arg_hint.as_deref().unwrap_or("-");
                        println!(
                            "  [OK] {:<26} keyword={:<14} mode={:<7} arg={:<10} title={:?}",
                            fname,
                            format!("{:?}", s.keyword),
                            s.mode,
                            arg_col,
                            s.title
                        );
                    }
                    println!("[OK] Verified {} script command(s) in {}", found.len(), dir.display());
                    0
                }
                Err(errors) => {
                    for err in &errors {
                        eprintln!("  [FAIL] {err}");
                    }
                    eprintln!("[FAILED] {} validation error(s) in {}", errors.len(), dir.display());
                    1
                }
            }
        }
        _ => {
            eprintln!("Usage:\n  tomoyo-cli script new <name> [--lang sh|py|ps1] [--dir <dir>]\n  tomoyo-cli script check [--dir <dir>]");
            1
        }
    }
}

fn slugify(raw: &str) -> String {
    let mut stem = raw.trim();
    for suf in [".sh", ".py", ".ps1", ".bat", ".cmd"] {
        if let Some(s) = stem.strip_suffix(suf) {
            stem = s;
            break;
        }
    }
    let mut out = String::new();
    for ch in stem.chars() {
        if ch.is_ascii_alphanumeric() {
            out.push(ch.to_ascii_lowercase());
        } else if !out.ends_with('-') && !out.is_empty() {
            out.push('-');
        }
    }
    let clean = out.trim_matches('-').to_string();
    if clean.is_empty() { "my-script".into() } else { clean }
}

pub fn scaffold_script_command(dir: &Path, name: &str, lang: &str) -> Result<PathBuf, String> {
    let slug = slugify(name);
    let (ext, body) = match lang.to_ascii_lowercase().as_str() {
        "sh" | "bash" => ("sh", tpl::script_sh_template(name.trim(), &slug)),
        "py" | "python" => ("py", tpl::script_py_template(name.trim(), &slug)),
        "ps1" | "pwsh" | "powershell" => ("ps1", tpl::script_ps1_template(name.trim(), &slug)),
        other => return Err(format!("unsupported `--lang {other}` (choose: sh, py, ps1)")),
    };
    std::fs::create_dir_all(dir).map_err(|e| format!("failed to create {}: {e}", dir.display()))?;
    let target = dir.join(format!("{slug}.{ext}"));
    if target.exists() {
        return Err(format!("script file already exists: {}", target.display()));
    }
    std::fs::write(&target, body).map_err(|e| format!("failed to write {}: {e}", target.display()))?;
    #[cfg(unix)]
    if matches!(ext, "sh" | "py") {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(&target, std::fs::Permissions::from_mode(0o755));
    }
    Ok(target)
}

pub fn check_script_dir(dir: &Path) -> Result<Vec<VerifiedScript>, Vec<String>> {
    if !dir.exists() {
        return Ok(Vec::new());
    }
    let rd = std::fs::read_dir(dir).map_err(|e| vec![format!("cannot read {}: {e}", dir.display())])?;
    let mut paths: Vec<PathBuf> = rd
        .flatten()
        .filter_map(|ent| {
            let name = ent.file_name();
            let s = name.to_str()?;
            if s.starts_with(['.', '~']) || s.ends_with('~') || [".tmp", ".swp", ".bak"].iter().any(|x| s.ends_with(x)) {
                return None;
            }
            let p = ent.path();
            let ext = p.extension()?.to_str()?.to_ascii_lowercase();
            (matches!(ext.as_str(), "sh" | "py" | "ps1" | "bat" | "cmd") && p.is_file()).then_some(p)
        })
        .collect();
    paths.sort_by(|a, b| a.file_name().cmp(&b.file_name()));

    let mut verified = Vec::new();
    let mut errors = Vec::new();
    let mut seen_kw: HashMap<String, String> = HashMap::new();
    if paths.len() > 64 {
        errors.push(format!("found {} script files in {} (runtime limit is 64)", paths.len(), dir.display()));
    }
    for path in paths {
        let fname = path.file_name().and_then(|n| n.to_str()).unwrap_or("?").to_string();
        match validate_script_file(&path) {
            Ok(item) => {
                if let Some(prev) = seen_kw.insert(item.keyword.clone(), fname.clone()) {
                    errors.push(format!("{fname}: duplicate `@tomoyo.keyword {}` (already used by {prev})", item.keyword));
                } else {
                    verified.push(item);
                }
            }
            Err(reason) => errors.push(format!("{fname}: {reason}")),
        }
    }
    if errors.is_empty() { Ok(verified) } else { Err(errors) }
}

fn validate_script_file(path: &Path) -> Result<VerifiedScript, String> {
    let mut reader = BufReader::new(std::fs::File::open(path).map_err(|e| e.to_string())?.take(8 * 1024));
    let (mut title, mut keyword, mut arg_hint) = (None, None, None);
    let mut mode = "inline".to_string();
    let mut buf = String::new();
    for _ in 0..30 {
        buf.clear();
        if reader.read_line(&mut buf).map_err(|e| e.to_string())? == 0 {
            break;
        }
        let t = buf.trim_start_matches('\u{feff}').trim();
        let body = if let Some(r) = t.strip_prefix('#').or_else(|| t.strip_prefix("//")).or_else(|| t.strip_prefix("::")) {
            r.trim_start()
        } else if t.len() >= 4 && t[..4].eq_ignore_ascii_case("rem ") {
            t[4..].trim_start()
        } else if t.len() >= 5 && t[..5].eq_ignore_ascii_case("@rem ") {
            t[5..].trim_start()
        } else {
            continue;
        };
        let Some(tag_rest) = body.strip_prefix("@tomoyo.") else { continue };
        let (k, v) = tag_rest
            .split_once(char::is_whitespace)
            .map_or((tag_rest.trim_end_matches(':'), ""), |(k, v)| (k.trim_end_matches(':'), v.trim()));
        match k {
            "title" if !v.is_empty() => title = Some(v.to_string()),
            "keyword" if !v.is_empty() => {
                if v.contains(char::is_whitespace) || v.starts_with([':', '@']) {
                    return Err(format!("invalid `@tomoyo.keyword {v}` (must be single token without `:`/`@`)"));
                }
                keyword = Some(v.to_ascii_lowercase());
            }
            "mode" if !v.is_empty() => {
                let m = v.to_ascii_lowercase();
                if !matches!(m.as_str(), "inline" | "exec") {
                    return Err(format!("invalid `@tomoyo.mode {v}` (expected `inline` or `exec`)"));
                }
                mode = m;
            }
            "arg" if !v.is_empty() => arg_hint = Some(v.to_string()),
            _ => {}
        }
    }
    Ok(VerifiedScript {
        path: path.to_path_buf(),
        title: title.ok_or_else(|| "missing required `@tomoyo.title` in first 30 lines".to_string())?,
        keyword: keyword.ok_or_else(|| "missing required `@tomoyo.keyword` in first 30 lines".to_string())?,
        mode,
        arg_hint,
    })
}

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
        if matches!(c, Component::Normal(_)) { parts.push("..".to_string()); }
    }
    for c in &t_comps[common..] {
        if let Component::Normal(s) = c { parts.push(s.to_string_lossy().into_owned()); }
    }
    Some(if parts.is_empty() { ".".into() } else { parts.join("/") })
}

pub(crate) fn resolve_sdk_dep(target_dir: &Path, crate_name: &str, sdk_override: Option<&Path>) -> String {
    let abs_target = std::fs::canonicalize(target_dir).unwrap_or_else(|_| {
        std::env::current_dir().map(|c| c.join(target_dir)).unwrap_or_else(|_| target_dir.to_path_buf())
    });
    if let Some(root) = sdk_override {
        let abs_root = std::fs::canonicalize(root).unwrap_or_else(|_| root.to_path_buf());
        let crate_dir = abs_root.join(crate_name);
        let rel = relative_path(&abs_target, &crate_dir).unwrap_or_else(|| crate_dir.to_string_lossy().replace('\\', "/"));
        return format!("{crate_name} = {{ path = \"{rel}\" }}");
    }
    let mut cur = Some(abs_target.as_path());
    while let Some(anc) = cur {
        let candidate = anc.join("crates").join(crate_name);
        if candidate.join("Cargo.toml").is_file() {
            let rel = relative_path(&abs_target, &candidate).unwrap_or_else(|| candidate.to_string_lossy().replace('\\', "/"));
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
    let cargo = format!("[package]\nname = \"tomoyo-plugin-{slug}\"\nversion = \"0.1.0\"\nedition = \"2024\"\n\n[dependencies]\n{sdk_dep}\n");
    std::fs::create_dir_all(dir.join("src"))?;
    std::fs::write(dir.join("tomoyo-plugin.toml"), tpl::rust_manifest(name, slug))?;
    std::fs::write(dir.join("Cargo.toml"), cargo)?;
    std::fs::write(dir.join("src/main.rs"), tpl::rust_main(name, slug))?;
    crate::scaffold_readme::write_plugin_readme(dir, name, slug, "rust")
}

pub fn scaffold_wasm(dir: &Path, name: &str, slug: &str, sdk_dir: Option<&Path>) -> std::io::Result<()> {
    let sdk_dep = resolve_sdk_dep(dir, "tomoyo-wasm-sdk", sdk_dir);
    let cargo = format!("[package]\nname = \"tomoyo-wasm-{slug}\"\nversion = \"0.1.0\"\nedition = \"2024\"\n\n[lib]\ncrate-type = [\"cdylib\"]\n\n[dependencies]\n{sdk_dep}\nserde_json = \"1.0\"\n");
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
