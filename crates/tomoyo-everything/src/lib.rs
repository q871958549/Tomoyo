//! Pure-Rust native `WM_COPYDATA` IPC client for **Voidtools Everything** (1.4 & 1.5a),
//! extracted from **Tomoyo Launcher** (`github.com/q871958549/Tomoyo`).
//!
//! Speaks `EVERYTHING_IPC_QUERY2W` directly with zero external DLL dependencies and
//! strict query timeouts (`EverythingQueryOptions::timeout_ms`), returning
//! `EverythingError::UnsupportedPlatform` cleanly on non-Windows targets.
//!
//! ```no_run
//! use tomoyo_everything::{detect_running, query, EverythingQueryOptions};
//!
//! if detect_running().is_some() {
//!     let resp = query("ext:rs Cargo.toml", &EverythingQueryOptions::default())?;
//!     for entry in resp.entries {
//!         println!("{} -> {}", entry.name, entry.full_path);
//!     }
//! }
//! # Ok::<(), tomoyo_everything::EverythingError>(())
//! ```

#![warn(missing_docs)]

use chrono::{DateTime, Local, TimeZone, Utc};
use thiserror::Error;

/// Native Win32 `WM_COPYDATA` transport (returns stub errors on non-Windows targets).
pub mod ipc;
/// Pure-Rust binary wire codec for `EVERYTHING_IPC_QUERY2W` and `EVERYTHING_IPC_LIST2`.
pub mod wire;

/// Errors returned when probing or querying Voidtools Everything over IPC.
#[derive(Debug, Error)]
pub enum EverythingError {
    /// Neither Everything 1.4 nor Everything 1.5a IPC notification window was found.
    #[error("Everything is not running (IPC window not found)")]
    NotRunning,
    /// The query exceeded [`EverythingQueryOptions::timeout_ms`] without a reply.
    #[error("Everything IPC query timed out after {0}ms")]
    Timeout(u32),
    /// Transport failure, access denial (UIPI), or malformed reply buffer.
    #[error("Everything IPC error: {0}")]
    Ipc(String),
    /// Returned on non-Windows operating systems where Everything IPC is unavailable.
    #[error("Everything is only supported on Windows")]
    UnsupportedPlatform,
}

/// Detected Voidtools Everything IPC server generation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EverythingVersion {
    /// Everything 1.4 stable (`EVERYTHING_TASKBAR_NOTIFICATION`).
    V14,
    /// Everything 1.5 alpha (`EVERYTHING_TASKBAR_NOTIFICATION_(1.5a)`).
    V15Alpha,
}

/// Result sort modes matching Voidtools Everything's `EVERYTHING_SORT_*` constants.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SortOrder {
    /// Sort by file or folder name ascending.
    NameAsc = 1,
    /// Sort by file or folder name descending.
    NameDesc = 2,
    /// Sort by parent directory path ascending.
    PathAsc = 3,
    /// Sort by parent directory path descending.
    PathDesc = 4,
    /// Sort by file size ascending.
    SizeAsc = 5,
    /// Sort by file size descending.
    SizeDesc = 6,
    /// Sort by last-modified timestamp ascending.
    DateModifiedAsc = 13,
    /// Sort by last-modified timestamp descending.
    DateModifiedDesc = 14,
    /// Sort by Everything run count descending.
    RunCountDesc = 20,
}

/// Options controlling an Everything `QUERY2W` search request.
#[derive(Debug, Clone)]
pub struct EverythingQueryOptions {
    /// Maximum number of entries returned in this page.
    pub max_results: u32,
    /// Zero-based starting offset into the matched result set.
    pub offset: u32,
    /// Enable case-sensitive matching.
    pub match_case: bool,
    /// Match whole words only.
    pub match_whole_word: bool,
    /// Match against the full path rather than only the filename.
    pub match_path: bool,
    /// Interpret the search string as a regular expression.
    pub regex: bool,
    /// Ordering applied by Everything before returning results.
    pub sort: SortOrder,
    /// Maximum wait duration for the IPC reply, in milliseconds.
    pub timeout_ms: u32,
    /// Include file sizes in the IPC reply (`false` cuts disk-stat overhead on global typing).
    pub include_size: bool,
    /// Include last-modified timestamps in the IPC reply for recency ranking.
    pub include_date_modified: bool,
}

impl Default for EverythingQueryOptions {
    fn default() -> Self {
        Self {
            max_results: 30,
            offset: 0,
            match_case: false,
            match_whole_word: false,
            match_path: false,
            regex: false,
            sort: SortOrder::DateModifiedDesc,
            timeout_ms: 450,
            include_size: true,
            include_date_modified: true,
        }
    }
}

/// Single file, folder, or drive entry decoded from an `EVERYTHING_IPC_LIST2` reply.
#[derive(Debug, Clone)]
pub struct EverythingEntry {
    /// Base file or folder name.
    pub name: String,
    /// Parent directory path without the trailing filename.
    pub path: String,
    /// Combined full path including `name`.
    pub full_path: String,
    /// `true` if the entry represents a folder or drive.
    pub is_folder: bool,
    /// `true` if the entry represents a volume root drive.
    pub is_drive: bool,
    /// File size in bytes (`None` for folders or omitted fields).
    pub size: Option<u64>,
    /// Raw Windows `FILETIME` (100ns ticks since 1601-01-01 UTC), if returned.
    pub date_modified_filetime: Option<u64>,
    /// Raw Win32 file attributes bitmask, if requested and returned.
    pub attributes: Option<u32>,
}

impl EverythingEntry {
    /// Formats file size in human-readable units (e.g. `14.2 KB`, `3.1 MB`).
    pub fn formatted_size(&self) -> Option<String> {
        let bytes = self.size?;
        Some(format_bytes(bytes))
    }

    /// Converts Windows FILETIME (100ns ticks since 1601-01-01 UTC) to local datetime.
    pub fn modified_local(&self) -> Option<DateTime<Local>> {
        let ft = self.date_modified_filetime?;
        filetime_to_local(ft)
    }
}

/// Decoded response returned by [`query`].
#[derive(Debug, Clone)]
pub struct EverythingResponse {
    /// Count of folder/drive entries present in [`Self::entries`].
    pub total_folders: u32,
    /// Count of non-folder file entries present in [`Self::entries`].
    pub total_files: u32,
    /// Total matched items reported by Everything before pagination.
    pub total_items: u32,
    /// Returned page of decoded entries.
    pub entries: Vec<EverythingEntry>,
}

/// Checks whether an Everything 1.4 or 1.5a IPC instance is currently reachable.
pub fn detect_running() -> Option<EverythingVersion> {
    ipc::detect_running()
}

/// Executes a query against the running Everything instance.
pub fn query(
    search: &str,
    opts: &EverythingQueryOptions,
) -> Result<EverythingResponse, EverythingError> {
    ipc::query(search, opts)
}

/// Formats a byte count using binary IEC thresholds (`B`, `KB`, `MB`, `GB`, `TB`).
pub fn format_bytes(bytes: u64) -> String {
    const UNITS: [&str; 5] = ["B", "KB", "MB", "GB", "TB"];
    let mut val = bytes as f64;
    let mut idx = 0;
    while val >= 1024.0 && idx < UNITS.len() - 1 {
        val /= 1024.0;
        idx += 1;
    }
    if idx == 0 {
        format!("{bytes} B")
    } else if val >= 100.0 {
        format!("{val:.0} {}", UNITS[idx])
    } else {
        format!("{val:.1} {}", UNITS[idx])
    }
}

/// Converts a Windows `FILETIME` (100ns ticks since 1601-01-01 UTC) into local time.
pub fn filetime_to_local(ft: u64) -> Option<DateTime<Local>> {
    // Difference between 1601-01-01 and 1970-01-01 in 100ns ticks.
    const WINDOWS_TO_UNIX_EPOCH_TICKS: u64 = 116_444_736_000_000_000;
    if ft < WINDOWS_TO_UNIX_EPOCH_TICKS || ft == u64::MAX {
        return None;
    }
    let unix_ticks = ft - WINDOWS_TO_UNIX_EPOCH_TICKS;
    let secs = (unix_ticks / 10_000_000) as i64;
    let nanos = ((unix_ticks % 10_000_000) * 100) as u32;
    let utc = Utc.timestamp_opt(secs, nanos).single()?;
    Some(utc.with_timezone(&Local))
}
