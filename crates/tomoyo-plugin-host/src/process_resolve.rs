//! Executable command resolution for STDIO plugin binaries and Python runtime lookup.

use std::path::Path;

/// Resolves relative plugin binaries and falls back cleanly to sibling executables
/// (e.g. Cargo `target/debug` / `target/release`) during local development.
/// Always checks `.is_file()` so sibling directories (like `%LOCALAPPDATA%\Programs\Python`)
/// are never mistaken for executable binaries!
pub(crate) fn resolve_command(plugin_dir: &Path, command: &str) -> String {
    let candidate = plugin_dir.join(command);
    if candidate.is_file() {
        return candidate.to_string_lossy().into_owned();
    }
    #[cfg(windows)]
    {
        let with_exe = plugin_dir.join(format!("{command}.exe"));
        if with_exe.is_file() {
            return with_exe.to_string_lossy().into_owned();
        }
    }

    // Check alongside current executable (makes workspace dev & installed plugins work immediately!).
    if let Ok(exe) = std::env::current_exe()
        && let Some(exe_dir) = exe.parent() {
            let clean_name = Path::new(command)
                .file_name()
                .map(|s| s.to_string_lossy().into_owned())
                .unwrap_or_else(|| command.to_string());
            let sib = exe_dir.join(&clean_name);
            if sib.is_file() {
                return sib.to_string_lossy().into_owned();
            }
            #[cfg(windows)]
            {
                let sib_exe = exe_dir.join(format!("{clean_name}.exe"));
                if sib_exe.is_file() {
                    return sib_exe.to_string_lossy().into_owned();
                }
                // Only check parent dir when running inside Cargo's `target/.../deps` test folder.
                let is_deps_dir = exe_dir
                    .file_name()
                    .is_some_and(|n| n.eq_ignore_ascii_case("deps"));
                if is_deps_dir
                    && let Some(parent_dir) = exe_dir.parent() {
                        let parent_sib = parent_dir.join(&clean_name);
                        if parent_sib.is_file() {
                            return parent_sib.to_string_lossy().into_owned();
                        }
                        let parent_sib_exe = parent_dir.join(format!("{clean_name}.exe"));
                        if parent_sib_exe.is_file() {
                            return parent_sib_exe.to_string_lossy().into_owned();
                        }
                    }
            }
        }

    // On Windows, avoid the Microsoft Store `WindowsApps\python.exe` stub when `python` / `python3` is requested.
    #[cfg(windows)]
    if (command.eq_ignore_ascii_case("python") || command.eq_ignore_ascii_case("python3"))
        && let Some(real_py) = find_real_windows_python() {
            return real_py;
        }

    command.to_string()
}

#[cfg(windows)]
fn find_real_windows_python() -> Option<String> {
    if let Ok(path_var) = std::env::var("PATH") {
        for dir in std::env::split_paths(&path_var) {
            let candidate = dir.join("python.exe");
            let s = candidate.to_string_lossy();
            if candidate.is_file() && !s.to_lowercase().contains("windowsapps") {
                return Some(s.into_owned());
            }
        }
    }
    let py_launcher = Path::new(r"C:\Windows\py.exe");
    if py_launcher.is_file() {
        return Some(py_launcher.to_string_lossy().into_owned());
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolve_command_never_picks_directory() {
        let tmp = std::env::temp_dir().join(format!("tomoyo_rescmd_{}", std::process::id()));
        let sub_dir = tmp.join("python");
        let _ = std::fs::create_dir_all(&sub_dir);
        let resolved = resolve_command(&tmp, "python");
        assert!(
            !Path::new(&resolved).is_dir(),
            "resolve_command must never return a directory: {resolved}"
        );
        let _ = std::fs::remove_dir_all(&tmp);
    }
}
