//! Zero-subprocess bounded Git repository scanner reading `.git/HEAD` & `.git/config`.

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

const MAX_REPOS: usize = 200;
const SKIP_DIRS: &[&str] = &[
    ".git",
    "node_modules",
    "target",
    ".cache",
    ".venv",
    "venv",
    "dist",
    "build",
    ".cargo",
    ".rustup",
    ".local",
    "__pycache__",
];

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RepoEntry {
    pub name: String,
    pub path: PathBuf,
    pub branch: String,
    pub origin_https: Option<String>,
    pub modified_secs: u64,
}

pub fn default_scan_dirs() -> Vec<PathBuf> {
    let mut bases = Vec::new();
    if let Some(home) = std::env::var_os("HOME").or_else(|| std::env::var_os("USERPROFILE")) {
        let h = PathBuf::from(home);
        for sub in ["Projects", "projects", "Code", "code", "dev", "src", "workspace", "git"] {
            let p = h.join(sub);
            if p.is_dir() && !bases.contains(&p) {
                bases.push(p);
            }
        }
    }
    bases
}

pub fn resolve_git_dir(repo: &Path) -> Option<PathBuf> {
    let dot_git = repo.join(".git");
    if dot_git.is_dir() {
        return Some(dot_git);
    }
    if dot_git.is_file()
        && let Ok(raw) = std::fs::read_to_string(&dot_git)
        && let Some(rel) = raw.lines().next().and_then(|l| l.trim().strip_prefix("gitdir:"))
    {
        let target = PathBuf::from(rel.trim());
        let resolved = if target.is_absolute() {
            target
        } else {
            repo.join(target)
        };
        if resolved.is_dir() {
            return Some(resolved);
        }
    }
    None
}

pub fn read_git_head(git_dir: &Path) -> String {
    let Ok(raw) = std::fs::read_to_string(git_dir.join("HEAD")) else {
        return "unknown".into();
    };
    let head = raw.trim();
    if let Some(r) = head.strip_prefix("ref:") {
        let r = r.trim();
        return r
            .strip_prefix("refs/heads/")
            .or_else(|| r.strip_prefix("refs/tags/"))
            .unwrap_or(r)
            .to_string();
    }
    if head.len() >= 7 && head.chars().all(|c| c.is_ascii_hexdigit()) {
        return format!("detached:{}", &head[..7]);
    }
    if head.is_empty() {
        "unknown".into()
    } else {
        head.chars().take(16).collect()
    }
}

pub fn normalize_remote_https(url: &str) -> Option<String> {
    let u = url.trim().trim_end_matches('/').trim_end_matches(".git");
    if u.is_empty() {
        return None;
    }
    if u.starts_with("https://") || u.starts_with("http://") {
        return Some(u.to_string());
    }
    if let Some(rest) = u.strip_prefix("ssh://") {
        let no_user = rest.split_once('@').map(|(_, r)| r).unwrap_or(rest);
        let host_path = no_user.split_once('/').map(|(hp, p)| {
            let host = hp.split(':').next().unwrap_or(hp);
            format!("{host}/{p}")
        });
        return host_path.map(|s| format!("https://{s}"));
    }
    if let Some((left, path)) = u.split_once(':')
        && !left.contains('/')
    {
        let host = left.split_once('@').map(|(_, h)| h).unwrap_or(left);
        return Some(format!("https://{host}/{}", path.trim_start_matches('/')));
    }
    None
}

pub fn read_origin_https(git_dir: &Path) -> Option<String> {
    let raw = std::fs::read_to_string(git_dir.join("config")).ok()?;
    let mut in_origin = false;
    for line in raw.lines() {
        let tr = line.trim();
        if tr.starts_with('[') {
            in_origin = tr.eq_ignore_ascii_case("[remote \"origin\"]");
            continue;
        }
        if in_origin
            && let Some((k, v)) = tr.split_once('=')
            && k.trim().eq_ignore_ascii_case("url")
        {
            return normalize_remote_https(v);
        }
    }
    None
}

fn dir_modified_secs(repo: &Path, git_dir: &Path) -> u64 {
    let head = git_dir.join("HEAD");
    std::fs::metadata(&head)
        .or_else(|_| std::fs::metadata(repo))
        .and_then(|m| m.modified())
        .ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

pub fn discover_repos(scan_dirs: &[PathBuf], max_depth: usize) -> Vec<RepoEntry> {
    let cap_depth = max_depth.clamp(1, 4);
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for root in scan_dirs {
        if out.len() >= MAX_REPOS {
            break;
        }
        walk_dir(root, 0, cap_depth, &mut seen, &mut out);
    }
    out.sort_by(|a, b| b.modified_secs.cmp(&a.modified_secs).then_with(|| a.name.cmp(&b.name)));
    out
}

fn walk_dir(
    cur: &Path,
    depth: usize,
    max_depth: usize,
    seen: &mut HashSet<PathBuf>,
    out: &mut Vec<RepoEntry>,
) {
    if out.len() >= MAX_REPOS || depth > max_depth || !cur.is_dir() {
        return;
    }
    if let Some(git_dir) = resolve_git_dir(cur) {
        let canon = std::fs::canonicalize(cur).unwrap_or_else(|_| cur.to_path_buf());
        if seen.insert(canon.clone()) {
            let name = canon
                .file_name()
                .and_then(|s| s.to_str())
                .unwrap_or("repo")
                .to_string();
            out.push(RepoEntry {
                name,
                path: canon,
                branch: read_git_head(&git_dir),
                origin_https: read_origin_https(&git_dir),
                modified_secs: dir_modified_secs(cur, &git_dir),
            });
        }
        return;
    }
    if depth == max_depth {
        return;
    }
    let Ok(rd) = std::fs::read_dir(cur) else {
        return;
    };
    for ent in rd.flatten() {
        if out.len() >= MAX_REPOS {
            break;
        }
        let path = ent.path();
        if !path.is_dir() {
            continue;
        }
        let name = ent.file_name();
        let name_s = name.to_string_lossy();
        if name_s.starts_with('.') || SKIP_DIRS.iter().any(|&s| s.eq_ignore_ascii_case(&name_s)) {
            continue;
        }
        walk_dir(&path, depth + 1, max_depth, seen, out);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_branch_detached_head_and_ssh_origin_url() {
        assert_eq!(
            normalize_remote_https("git@github.com:q871958549/Tomoyo.git").as_deref(),
            Some("https://github.com/q871958549/Tomoyo")
        );
        assert_eq!(
            normalize_remote_https("ssh://git@gitlab.com:2222/team/app.git").as_deref(),
            Some("https://gitlab.com/team/app")
        );
        let dir = std::env::temp_dir().join(format!("tomoyo_proj_head_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("HEAD"), "ref: refs/heads/feat/wave3\n").unwrap();
        assert_eq!(read_git_head(&dir), "feat/wave3");
        std::fs::write(dir.join("HEAD"), "a1b2c3d4e5f67890\n").unwrap();
        assert_eq!(read_git_head(&dir), "detached:a1b2c3d");
        std::fs::write(dir.join("config"), "[remote \"origin\"]\n\turl = git@github.com:a/b.git\n").unwrap();
        assert_eq!(read_origin_https(&dir).as_deref(), Some("https://github.com/a/b"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn discovers_repos_with_bounded_depth_and_skips_vendor_dirs() {
        let dir = std::env::temp_dir().join(format!("tomoyo_proj_scan_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("alpha/.git")).unwrap();
        std::fs::write(dir.join("alpha/.git/HEAD"), "ref: refs/heads/main\n").unwrap();
        std::fs::create_dir_all(dir.join("node_modules/ignored/.git")).unwrap();
        std::fs::write(dir.join("node_modules/ignored/.git/HEAD"), "ref: refs/heads/main\n").unwrap();

        let repos = discover_repos(std::slice::from_ref(&dir), 3);
        assert_eq!(repos.len(), 1);
        assert_eq!(repos[0].name, "alpha");
        assert_eq!(repos[0].branch, "main");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
