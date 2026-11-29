//! Strictly read-only `~/.ssh/config` parser (supports `Include` globs; never reads private key material).

use std::collections::HashSet;
use std::path::{Path, PathBuf};

const MAX_FILES: usize = 16;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SshHostEntry {
    pub alias: String,
    pub hostname: String,
    pub user: String,
    pub port: u16,
    pub proxy_jump: String,
    pub identity_file: String,
    pub comment: String,
    pub source_file: PathBuf,
}

pub fn default_ssh_config_path() -> PathBuf {
    let home = std::env::var_os("HOME")
        .or_else(|| std::env::var_os("USERPROFILE"))
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."));
    home.join(".ssh").join("config")
}

pub fn is_safe_ssh_alias(alias: &str) -> bool {
    !alias.is_empty()
        && !alias.starts_with('-')
        && alias.len() <= 128
        && alias
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '@' | '-'))
}

fn expand_tilde(raw: &str, base_dir: &Path) -> PathBuf {
    let t = raw.trim().trim_matches('"');
    if let Some(rest) = t.strip_prefix("~/").or_else(|| t.strip_prefix("~\\"))
        && let Some(h) = std::env::var_os("HOME").or_else(|| std::env::var_os("USERPROFILE"))
    {
        return PathBuf::from(h).join(rest);
    }
    let p = PathBuf::from(t);
    if p.is_absolute() {
        p
    } else {
        base_dir.join(p)
    }
}

fn expand_simple_glob(pat: &Path) -> Vec<PathBuf> {
    let s = pat.to_string_lossy();
    if !s.contains('*') {
        return if pat.is_file() { vec![pat.to_path_buf()] } else { Vec::new() };
    }
    let Some(parent) = pat.parent() else {
        return Vec::new();
    };
    let Some(file_pat) = pat.file_name().and_then(|n| n.to_str()) else {
        return Vec::new();
    };
    let Ok(rd) = std::fs::read_dir(parent) else {
        return Vec::new();
    };
    let (pre, suf) = file_pat.split_once('*').unwrap_or((file_pat, ""));
    let mut hits: Vec<PathBuf> = rd
        .flatten()
        .map(|e| e.path())
        .filter(|p| {
            p.is_file()
                && p.file_name()
                    .and_then(|n| n.to_str())
                    .is_some_and(|n| n.starts_with(pre) && n.ends_with(suf))
        })
        .collect();
    hits.sort();
    hits
}

fn split_kv(line: &str) -> Option<(&str, &str)> {
    let tr = line.trim();
    if let Some((k, v)) = tr.split_once('=') {
        return Some((k.trim(), v.trim()));
    }
    tr.split_once(char::is_whitespace).map(|(k, v)| (k.trim(), v.trim()))
}

fn push_blocks(
    aliases: &[String],
    proto: &SshHostEntry,
    seen: &mut HashSet<String>,
    out: &mut Vec<SshHostEntry>,
) {
    for alias in aliases {
        if alias.contains(['*', '?', '!']) || !is_safe_ssh_alias(alias) {
            continue;
        }
        if !seen.insert(alias.to_ascii_lowercase()) {
            continue;
        }
        let mut entry = proto.clone();
        entry.alias = alias.clone();
        if entry.hostname.is_empty() {
            entry.hostname = alias.clone();
        }
        out.push(entry);
    }
}

pub fn parse_ssh_config_file(path: &Path) -> Vec<SshHostEntry> {
    let mut seen_aliases = HashSet::new();
    let mut seen_files = HashSet::new();
    let mut out = Vec::new();
    parse_rec(path, 0, &mut seen_files, &mut seen_aliases, &mut out);
    out
}

fn parse_rec(
    path: &Path,
    depth: usize,
    seen_files: &mut HashSet<PathBuf>,
    seen_aliases: &mut HashSet<String>,
    out: &mut Vec<SshHostEntry>,
) {
    if depth > 2 || seen_files.len() >= MAX_FILES || !path.is_file() {
        return;
    }
    let canon = std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    if !seen_files.insert(canon.clone()) {
        return;
    }
    let Ok(raw) = std::fs::read_to_string(path) else {
        return;
    };
    let ssh_dir = default_ssh_config_path()
        .parent()
        .map(Path::to_path_buf)
        .unwrap_or_else(|| path.parent().unwrap_or(Path::new(".")).to_path_buf());
    let base_dir = path.parent().unwrap_or(&ssh_dir);

    let mut cur_aliases: Vec<String> = Vec::new();
    let mut cur = SshHostEntry {
        alias: String::new(),
        hostname: String::new(),
        user: String::new(),
        port: 22,
        proxy_jump: String::new(),
        identity_file: String::new(),
        comment: String::new(),
        source_file: canon,
    };
    let mut pending_comment = String::new();

    for raw_line in raw.lines() {
        let line = raw_line.trim();
        if line.is_empty() {
            pending_comment.clear();
            continue;
        }
        if let Some(c) = line.strip_prefix('#') {
            pending_comment = c.trim().chars().take(80).collect();
            continue;
        }
        let Some((k, v)) = split_kv(line) else {
            pending_comment.clear();
            continue;
        };
        let key_low = k.to_ascii_lowercase();
        let val = v.split('#').next().unwrap_or(v).trim();
        if key_low == "include" && cur_aliases.is_empty() {
            for pat in val.split_whitespace() {
                for inc in expand_simple_glob(&expand_tilde(pat, base_dir)) {
                    parse_rec(&inc, depth + 1, seen_files, seen_aliases, out);
                }
            }
            pending_comment.clear();
            continue;
        }
        if key_low == "host" {
            push_blocks(&cur_aliases, &cur, seen_aliases, out);
            cur_aliases = val.split_whitespace().map(str::to_string).collect();
            cur.hostname.clear();
            cur.user.clear();
            cur.port = 22;
            cur.proxy_jump.clear();
            cur.identity_file.clear();
            cur.comment = std::mem::take(&mut pending_comment);
            continue;
        }
        if key_low == "match" {
            push_blocks(&cur_aliases, &cur, seen_aliases, out);
            cur_aliases.clear();
            pending_comment.clear();
            continue;
        }
        pending_comment.clear();
        if cur_aliases.is_empty() {
            continue;
        }
        match key_low.as_str() {
            "hostname" => cur.hostname = val.to_string(),
            "user" => cur.user = val.to_string(),
            "port" => {
                if let Ok(p) = val.parse::<u16>() && p > 0 {
                    cur.port = p;
                }
            }
            "proxyjump" => cur.proxy_jump = val.to_string(),
            "identityfile" => cur.identity_file = val.to_string(),
            _ => {}
        }
    }
    push_blocks(&cur_aliases, &cur, seen_aliases, out);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_hosts_wildcards_comments_and_glob_includes() {
        let dir = std::env::temp_dir().join(format!("tomoyo_ssh_test_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("conf.d")).unwrap();
        std::fs::write(
            dir.join("conf.d/lab.conf"),
            "# GPU compute node\nHost gpu-box\n  HostName 10.0.0.88\n  User ml\n  Port 2222\n  ProxyJump bastion\n",
        )
        .unwrap();
        std::fs::write(
            dir.join("config"),
            "Include conf.d/*.conf\n\n# Production gateway\nHost prod prod-ro\n  HostName 192.168.10.2\n  User ops\n\nHost *\n  ServerAliveInterval 60\n",
        )
        .unwrap();

        let hosts = parse_ssh_config_file(&dir.join("config"));
        assert_eq!(hosts.len(), 3);
        assert_eq!(hosts[0].alias, "gpu-box");
        assert_eq!(hosts[0].port, 2222);
        assert_eq!(hosts[0].proxy_jump, "bastion");
        assert_eq!(hosts[0].comment, "GPU compute node");
        assert!(hosts.iter().any(|h| h.alias == "prod" && h.user == "ops"));
        assert!(hosts.iter().all(|h| h.alias != "*"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn rejects_unsafe_ssh_alias_option_injection() {
        assert!(is_safe_ssh_alias("prod-web_01.internal"));
        assert!(!is_safe_ssh_alias("-oProxyCommand=calc"));
        assert!(!is_safe_ssh_alias("bad;rm"));
    }
}
