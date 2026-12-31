//! Filtered SQLite clipboard queries with SQL pushdown and deferred image file checks.

use crate::db_io::{parse_db_row, row_to_entry, RawDbRow};
use crate::filter::{matches_clip_tokens, ClipboardSubtype, ParsedClipQuery};
use crate::store::{ClipboardEntry, ClipboardPayload};
use chrono::Local;
use rusqlite::{params_from_iter, types::Value as SqlVal, Connection};
use std::path::Path;

pub(crate) fn query_sqlite_filtered(
    conn: &Connection,
    q: &ParsedClipQuery,
    cap: usize,
) -> Option<Vec<ClipboardEntry>> {
    let mut clauses: Vec<String> = Vec::new();
    let mut bind: Vec<SqlVal> = Vec::new();
    if q.pinned_only {
        clauses.push("pinned = 1".into());
    }
    if let Some(st) = q.subtype {
        clauses.push(match st {
            ClipboardSubtype::Image => "kind = 'image'".into(),
            ClipboardSubtype::Files => "(kind = 'files' OR subtype = 'path')".into(),
            ClipboardSubtype::Link => "subtype = 'link'".into(),
            ClipboardSubtype::Color => "subtype = 'color'".into(),
            ClipboardSubtype::Code => "subtype = 'code'".into(),
            ClipboardSubtype::Path => "subtype = 'path'".into(),
            ClipboardSubtype::Text => "kind = 'text'".into(),
        });
    }
    let now = Local::now().timestamp();
    if let Some(tr) = q.time_range {
        clauses.push("captured_at >= ?".into());
        bind.push(SqlVal::Integer(tr.since_unix(now)));
    }
    if let Some(app) = &q.source_app {
        clauses.push("LOWER(source_app) LIKE ?".into());
        bind.push(SqlVal::Text(format!("%{}%", app.to_lowercase())));
    }
    if let Some(tag) = &q.tag {
        clauses.push("LOWER(tag) LIKE ?".into());
        bind.push(SqlVal::Text(format!("%{}%", tag.to_lowercase())));
    }
    let where_sql = if clauses.is_empty() {
        String::new()
    } else {
        format!("WHERE {}", clauses.join(" AND "))
    };
    let fetch_limit = if q.tokens.is_empty() { cap } else { 2000 };
    bind.push(SqlVal::Integer(fetch_limit as i64));
    let sql = format!(
        "SELECT text, captured_at, pinned, kind, image_path, img_w, img_h, subtype, tag, note, source_app, file_paths
         FROM clipboard_history {where_sql} ORDER BY pinned DESC, captured_at DESC LIMIT ?"
    );
    let mut stmt = conn.prepare(&sql).ok()?;
    let rows = stmt.query_map(params_from_iter(bind.iter()), parse_db_row).ok()?;
    let mut out = Vec::with_capacity(cap.min(64));
    for raw in rows.flatten() {
        if !raw_matches_query_precheck(&raw, q, now) {
            continue;
        }
        let img_path = if raw.3 == "image" { raw.4.clone() } else { None };
        let Some(entry) = row_to_entry_unchecked(raw) else { continue; };
        if !entry_matches_query_at(&entry, q, now) {
            continue;
        }
        if let Some(p) = img_path
            && !Path::new(&p).is_file()
        {
            continue;
        }
        out.push(entry);
        if out.len() >= cap {
            break;
        }
    }
    Some(out)
}

fn raw_matches_query_precheck(r: &RawDbRow, q: &ParsedClipQuery, now: i64) -> bool {
    if q.pinned_only && !r.2 { return false; }
    if let Some(tr) = q.time_range && r.1 < tr.since_unix(now) { return false; }
    if let Some(app) = &q.source_app && !r.10.to_lowercase().contains(app.as_str()) { return false; }
    if let Some(tag) = &q.tag && !r.8.to_lowercase().contains(tag.as_str()) { return false; }
    if !q.tokens.is_empty() && r.3 == "image" {
        let preview = format!("[图片] {}×{} PNG", r.5, r.6);
        let hay = format!("{} {} {} {} {}", r.0, preview, r.9, r.8, r.10).to_lowercase();
        let py_hay = format!("{preview} {} {}", r.9, r.8);
        return matches_clip_tokens(&hay, &py_hay, &q.tokens);
    }
    true
}

fn row_to_entry_unchecked(r: RawDbRow) -> Option<ClipboardEntry> {
    if r.3 == "image" {
        let p = r.4?;
        let preview_line = format!("[图片] {}×{} PNG", r.5, r.6);
        return Some(ClipboardEntry {
            key: r.0,
            payload: ClipboardPayload::Image { path: p, width: r.5, height: r.6 },
            preview_line,
            captured_at_unix: r.1,
            pinned: r.2,
            tag: r.8,
            note: r.9,
            source_app: r.10,
        });
    }
    row_to_entry(r)
}

pub(crate) fn entry_matches_query(e: &ClipboardEntry, q: &ParsedClipQuery) -> bool {
    let now = q.time_range.map_or(0, |_| Local::now().timestamp());
    entry_matches_query_at(e, q, now)
}

pub(crate) fn entry_matches_query_at(e: &ClipboardEntry, q: &ParsedClipQuery, now: i64) -> bool {
    if q.pinned_only && !e.pinned { return false; }
    if let Some(st) = q.subtype {
        let ok = match st {
            ClipboardSubtype::Files => matches!(e.subtype(), ClipboardSubtype::Files | ClipboardSubtype::Path),
            ClipboardSubtype::Text => matches!(e.payload, ClipboardPayload::Text { .. }),
            other => e.subtype() == other,
        };
        if !ok { return false; }
    }
    if let Some(tr) = q.time_range && e.captured_at_unix < tr.since_unix(now) { return false; }
    if let Some(app) = &q.source_app && !e.source_app.to_lowercase().contains(app.as_str()) { return false; }
    if let Some(tag) = &q.tag && !e.tag.to_lowercase().contains(tag.as_str()) { return false; }
    if q.tokens.is_empty() { return true; }
    let hay = format!("{} {} {} {} {}", e.key, e.preview_line, e.note, e.tag, e.source_app).to_lowercase();
    matches_clip_tokens(&hay, &format!("{} {} {}", e.preview_line, e.note, e.tag), &q.tokens)
}
