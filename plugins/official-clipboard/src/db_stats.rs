//! SQLite & RAM aggregate statistics, facet queries, and text normalization helpers.

use crate::filter::{ClipTimeRange, ClipboardSubtype};
use crate::store::{ClipboardEntry, ClipboardPayload};
use chrono::Local;
use rusqlite::{params, Connection};
use serde::Serialize;
use std::collections::{HashMap, VecDeque};
use std::path::Path;
use std::sync::{Mutex, RwLock};

#[derive(Debug, Clone, Default, Serialize)]
pub struct ClipCategoryCounts {
    pub all: usize,
    pub pinned: usize,
    pub text: usize,
    pub image: usize,
    pub link: usize,
    pub files: usize,
    pub code: usize,
    pub color: usize,
    pub today: usize,
}

pub(crate) fn compute_category_counts(
    db: Option<&Mutex<Connection>>,
    history: &RwLock<VecDeque<ClipboardEntry>>,
) -> ClipCategoryCounts {
    let today_since = ClipTimeRange::Today.since_unix(Local::now().timestamp());
    if let Some(db_lock) = db
        && let Ok(conn) = db_lock.lock()
        && let Ok(counts) = conn.query_row(
            "SELECT
                COUNT(*),
                COALESCE(SUM(CASE WHEN pinned != 0 THEN 1 ELSE 0 END), 0),
                COALESCE(SUM(CASE WHEN kind = 'text' THEN 1 ELSE 0 END), 0),
                COALESCE(SUM(CASE WHEN kind = 'image' THEN 1 ELSE 0 END), 0),
                COALESCE(SUM(CASE WHEN subtype = 'link' THEN 1 ELSE 0 END), 0),
                COALESCE(SUM(CASE WHEN kind = 'files' OR subtype = 'path' THEN 1 ELSE 0 END), 0),
                COALESCE(SUM(CASE WHEN subtype = 'code' THEN 1 ELSE 0 END), 0),
                COALESCE(SUM(CASE WHEN subtype = 'color' THEN 1 ELSE 0 END), 0),
                COALESCE(SUM(CASE WHEN captured_at >= ?1 THEN 1 ELSE 0 END), 0)
             FROM clipboard_history",
            params![today_since],
            |r| {
                Ok(ClipCategoryCounts {
                    all: r.get::<_, i64>(0).unwrap_or(0).max(0) as usize,
                    pinned: r.get::<_, i64>(1).unwrap_or(0).max(0) as usize,
                    text: r.get::<_, i64>(2).unwrap_or(0).max(0) as usize,
                    image: r.get::<_, i64>(3).unwrap_or(0).max(0) as usize,
                    link: r.get::<_, i64>(4).unwrap_or(0).max(0) as usize,
                    files: r.get::<_, i64>(5).unwrap_or(0).max(0) as usize,
                    code: r.get::<_, i64>(6).unwrap_or(0).max(0) as usize,
                    color: r.get::<_, i64>(7).unwrap_or(0).max(0) as usize,
                    today: r.get::<_, i64>(8).unwrap_or(0).max(0) as usize,
                })
            },
        )
    {
        return counts;
    }

    let mut out = ClipCategoryCounts::default();
    if let Ok(guard) = history.read() {
        for e in guard.iter() {
            out.all += 1;
            if e.pinned { out.pinned += 1; }
            if e.captured_at_unix >= today_since { out.today += 1; }
            if matches!(e.payload, ClipboardPayload::Text { .. }) { out.text += 1; }
            match e.subtype() {
                ClipboardSubtype::Image => out.image += 1,
                ClipboardSubtype::Link => out.link += 1,
                ClipboardSubtype::Files | ClipboardSubtype::Path => out.files += 1,
                ClipboardSubtype::Code => out.code += 1,
                ClipboardSubtype::Color => out.color += 1,
                ClipboardSubtype::Text => {}
            }
        }
    }
    out
}

pub(crate) fn list_tags(
    db: Option<&Mutex<Connection>>,
    history: &RwLock<VecDeque<ClipboardEntry>>,
) -> Vec<(String, usize)> {
    list_facet(
        db,
        history,
        "SELECT tag, COUNT(*) FROM clipboard_history WHERE tag != '' GROUP BY tag ORDER BY COUNT(*) DESC, tag ASC LIMIT 32",
        |e| &e.tag,
        32,
    )
}

pub(crate) fn list_source_apps(
    db: Option<&Mutex<Connection>>,
    history: &RwLock<VecDeque<ClipboardEntry>>,
) -> Vec<(String, usize)> {
    list_facet(
        db,
        history,
        "SELECT source_app, COUNT(*) FROM clipboard_history WHERE source_app != '' GROUP BY source_app ORDER BY COUNT(*) DESC, source_app ASC LIMIT 24",
        |e| &e.source_app,
        24,
    )
}

fn list_facet(
    db: Option<&Mutex<Connection>>,
    history: &RwLock<VecDeque<ClipboardEntry>>,
    sql: &str,
    field: impl Fn(&ClipboardEntry) -> &str,
    cap: usize,
) -> Vec<(String, usize)> {
    if let Some(db_lock) = db
        && let Ok(conn) = db_lock.lock()
        && let Ok(mut stmt) = conn.prepare(sql)
        && let Ok(rows) = stmt.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)? as usize)))
    {
        return rows.flatten().collect();
    }
    let mut map: HashMap<String, usize> = HashMap::new();
    if let Ok(g) = history.read() {
        for val in g.iter().map(field).filter(|s| !s.is_empty()) {
            *map.entry(val.to_string()).or_insert(0) += 1;
        }
    }
    let mut v: Vec<_> = map.into_iter().collect();
    v.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    v.truncate(cap);
    v
}

pub fn sanitize_tag(s: &str) -> String {
    s.trim().trim_start_matches('#').chars().filter(|c| !c.is_control() && !c.is_whitespace()).take(24).collect()
}

pub fn sanitize_note(s: &str) -> String {
    s.trim().chars().filter(|c| !c.is_control()).take(160).collect()
}

pub(crate) fn sanitize_source(s: &str) -> String {
    s.trim().chars().filter(|c| !c.is_control()).take(48).collect()
}

pub(crate) fn make_files_preview(paths: &[String]) -> String {
    let first = paths.first().and_then(|p| Path::new(p).file_name()).map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    if paths.len() <= 1 { format!("[文件] {first}") } else { format!("[{} 个文件] {first} 等", paths.len()) }
}

pub(crate) fn truncate_utf8(s: &str, max_bytes: usize) -> String {
    if s.len() <= max_bytes { return s.to_string(); }
    let mut end = max_bytes;
    while end > 0 && !s.is_char_boundary(end) { end -= 1; }
    s[..end].to_string()
}

pub(crate) fn make_preview_line(s: &str) -> String {
    let single: String = s.chars().map(|c| if matches!(c, '\r' | '\n' | '\t') { ' ' } else { c }).take(110).collect();
    let trimmed = single.trim();
    if s.chars().count() > 110 { format!("{trimmed}...") } else { trimmed.to_string() }
}

pub(crate) fn export_pinned_clips_mirror(db: Option<&Mutex<Connection>>) {
    #[derive(Serialize)]
    struct MirrorItem { text: String, tag: String, note: String, source_app: String, captured_at_unix: i64, pinned: bool }
    let Some(db_lock) = db else { return };
    let Ok(conn) = db_lock.lock() else { return };
    let Ok(mut stmt) = conn.prepare(
        "SELECT text, tag, note, source_app, captured_at, pinned FROM clipboard_history \
         WHERE (pinned != 0 OR tag != '') AND kind = 'text' ORDER BY pinned DESC, captured_at DESC LIMIT 64",
    ) else { return };
    let rows: Vec<MirrorItem> = stmt.query_map([], |r| Ok(MirrorItem {
        text: r.get::<_, String>(0)?, tag: r.get::<_, String>(1)?,
        note: r.get::<_, String>(2)?, source_app: r.get::<_, String>(3)?,
        captured_at_unix: r.get::<_, i64>(4)?, pinned: r.get::<_, i64>(5)? != 0,
    })).map(|it| it.flatten().collect()).unwrap_or_default();
    let dst = crate::config::tomoyo_data_dir().join("pinned_clips.json");
    if let Some(p) = dst.parent() { let _ = std::fs::create_dir_all(p); }
    let tmp = dst.with_extension("json.tmp");
    if let Ok(json) = serde_json::to_string(&rows) && std::fs::write(&tmp, json).is_ok() {
        let _ = std::fs::rename(&tmp, &dst);
    }
}
