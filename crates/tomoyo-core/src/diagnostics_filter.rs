//! Lightweight `RUST_LOG` max-level resolver without `regex-automata` / `env-filter` bloat.

use tracing::level_filters::LevelFilter;

/// Parses a `RUST_LOG` directive string into a global `LevelFilter`.
///
/// Accepts bare levels (`"debug"`) or comma-separated directives (`"info,tomoyo_app=trace"`),
/// returning the most verbose valid level found (defaulting to `LevelFilter::INFO`).
pub fn parse_rust_log_level(raw: &str) -> LevelFilter {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return LevelFilter::INFO;
    }
    let mut best: Option<LevelFilter> = None;
    for part in trimmed.split(',') {
        let token = part
            .trim()
            .rsplit_once('=')
            .map_or(part.trim(), |(_, lvl)| lvl.trim());
        let parsed = match token.to_ascii_lowercase().as_str() {
            "off" => Some(LevelFilter::OFF),
            "error" => Some(LevelFilter::ERROR),
            "warn" | "warning" => Some(LevelFilter::WARN),
            "info" => Some(LevelFilter::INFO),
            "debug" => Some(LevelFilter::DEBUG),
            "trace" => Some(LevelFilter::TRACE),
            _ => None,
        };
        if let Some(lvl) = parsed {
            best = Some(match best {
                None => lvl,
                Some(prev) if lvl > prev => lvl,
                Some(prev) => prev,
            });
        }
    }
    best.unwrap_or(LevelFilter::INFO)
}

/// Resolves the process log verbosity from the `RUST_LOG` environment variable.
pub fn resolve_rust_log_level() -> LevelFilter {
    match std::env::var("RUST_LOG") {
        Ok(val) => parse_rust_log_level(&val),
        Err(_) => LevelFilter::INFO,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_rust_log_directives_without_env_filter() {
        assert_eq!(parse_rust_log_level(""), LevelFilter::INFO);
        assert_eq!(parse_rust_log_level("debug"), LevelFilter::DEBUG);
        assert_eq!(parse_rust_log_level("off"), LevelFilter::OFF);
        assert_eq!(parse_rust_log_level("warn"), LevelFilter::WARN);
        assert_eq!(
            parse_rust_log_level("info,tomoyo_app=trace"),
            LevelFilter::TRACE
        );
        assert_eq!(parse_rust_log_level("unknown=bogus"), LevelFilter::INFO);
    }
}
