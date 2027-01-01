//! Strictly bounded SQLite WAL + RAM ring-buffer storage for Clipboard Center.

use crate::db_io::{
    entry_matches_query, load_recent_rows, make_files_preview, make_preview_line,
    open_clipboard_db, prune_sqlite_locked, query_sqlite_filtered, sanitize_source, truncate_utf8,
};
use crate::db_stats::{
    compute_category_counts, list_source_apps as list_source_apps_facet,
    list_tags as list_tags_facet, ClipCategoryCounts,
};
use crate::filter::{classify_text_subtype, ClipboardSubtype, ParsedClipQuery};
use chrono::Local;
use rusqlite::{params, Connection};
use serde::{Deserialize, Serialize};
use std::collections::VecDeque;
use std::path::PathBuf;
use std::sync::{Mutex, RwLock};

pub const MAX_RAM_ITEMS: usize = 64;
pub const MAX_ITEM_BYTES: usize = 64 * 1024;
pub const MAX_DISK_IMAGES: usize = 50;

fn run_sql_retry<F: FnMut() -> rusqlite::Result<usize>>(mut op: F) {
    if let Err(e) = op() {
        std::thread::sleep(std::time::Duration::from_millis(50));
        if let Err(e2) = op() { eprintln!("official-clipboard sqlite write failed: {e} / {e2}"); }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum ClipboardPayload {
    Text {
        text: String,
        char_count: usize,
        subtype: ClipboardSubtype,
    },
    Image {
        path: String,
        width: u32,
        height: u32,
    },
    Files {
        paths: Vec<String>,
    },
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ClipboardEntry {
    pub key: String,
    pub payload: ClipboardPayload,
    pub preview_line: String,
    pub captured_at_unix: i64,
    pub pinned: bool,
    pub tag: String,
    pub note: String,
    pub source_app: String,
}

impl ClipboardEntry {
    pub fn subtype(&self) -> ClipboardSubtype {
        match &self.payload {
            ClipboardPayload::Text { subtype, .. } => *subtype,
            ClipboardPayload::Image { .. } => ClipboardSubtype::Image,
            ClipboardPayload::Files { .. } => ClipboardSubtype::Files,
        }
    }
}

pub struct ClipboardStore {
    pub history: RwLock<VecDeque<ClipboardEntry>>,
    pub db: Option<Mutex<Connection>>,
    pub max_persisted: usize,
}

impl ClipboardStore {
    pub fn open(db_path: Option<PathBuf>, max_persisted: usize) -> Self {
        let mut initial = VecDeque::with_capacity(32);
        let db = db_path.and_then(|path| open_clipboard_db(&path, &mut initial).map(Mutex::new));
        if db.is_some() && !crate::config::tomoyo_data_dir().join("pinned_clips.json").exists() {
            crate::db_stats::export_pinned_clips_mirror(db.as_ref());
        }
        Self {
            history: RwLock::new(initial),
            db,
            max_persisted: max_persisted.clamp(50, 2000),
        }
    }

    pub fn push_text_with_source(&self, raw: String, source_app: &str) {
        if raw.trim().is_empty() {
            return;
        }
        let truncated = truncate_utf8(&raw, MAX_ITEM_BYTES);
        let char_count = truncated.chars().count();
        let subtype = classify_text_subtype(&truncated);
        let preview_line = make_preview_line(&truncated);
        let now = Local::now().timestamp();
        let src = sanitize_source(source_app);

        self.insert_ram_entry(ClipboardEntry {
            key: truncated.clone(),
            payload: ClipboardPayload::Text {
                text: truncated.clone(),
                char_count,
                subtype,
            },
            preview_line,
            captured_at_unix: now,
            pinned: false,
            tag: String::new(),
            note: String::new(),
            source_app: src.clone(),
        });

        if let Some(db_lock) = &self.db
            && let Ok(conn) = db_lock.lock()
        {
            run_sql_retry(|| conn.execute(
                "INSERT INTO clipboard_history (text, captured_at, pinned, kind, subtype, source_app)
                 VALUES (?1, ?2, 0, 'text', ?3, ?4)
                 ON CONFLICT(text) DO UPDATE SET
                   captured_at = excluded.captured_at,
                   subtype = excluded.subtype,
                   source_app = CASE WHEN excluded.source_app != '' THEN excluded.source_app ELSE clipboard_history.source_app END",
                params![truncated, now, subtype.as_str(), src],
            ));
            prune_sqlite_locked(&conn, self.max_persisted, false);
        }
    }

    pub fn push_and_pin_text(&self, raw: String, source_app: &str) -> bool {
        if raw.trim().is_empty() {
            return false;
        }
        let key = truncate_utf8(&raw, MAX_ITEM_BYTES);
        self.push_text_with_source(key.clone(), source_app);
        if let Ok(mut guard) = self.history.write()
            && let Some(item) = guard.iter_mut().find(|e| e.key == key)
        {
            item.pinned = true;
        }
        if let Some(db_lock) = &self.db
            && let Ok(conn) = db_lock.lock()
        {
            let _ = conn.execute("UPDATE clipboard_history SET pinned = 1 WHERE text = ?1", params![key]);
        }
        true
    }

    pub fn push_image_with_source(
        &self,
        path: String,
        width: u32,
        height: u32,
        digest_key: String,
        source_app: &str,
    ) {
        let key = format!("img:{digest_key}");
        let preview_line = format!("[图片] {width}×{height} PNG");
        let now = Local::now().timestamp();
        let src = sanitize_source(source_app);

        self.insert_ram_entry(ClipboardEntry {
            key: key.clone(),
            payload: ClipboardPayload::Image { path: path.clone(), width, height },
            preview_line,
            captured_at_unix: now,
            pinned: false,
            tag: String::new(),
            note: String::new(),
            source_app: src.clone(),
        });

        if let Some(db_lock) = &self.db
            && let Ok(conn) = db_lock.lock()
        {
            run_sql_retry(|| conn.execute(
                "INSERT INTO clipboard_history (text, captured_at, pinned, kind, subtype, image_path, img_w, img_h, source_app)
                 VALUES (?1, ?2, 0, 'image', 'image', ?3, ?4, ?5, ?6)
                 ON CONFLICT(text) DO UPDATE SET
                   captured_at = excluded.captured_at,
                   image_path = excluded.image_path,
                   source_app = CASE WHEN excluded.source_app != '' THEN excluded.source_app ELSE clipboard_history.source_app END",
                params![key, now, path, width as i64, height as i64, src],
            ));
            prune_sqlite_locked(&conn, self.max_persisted, true);
        }
    }

    pub fn push_files_with_source(&self, mut paths: Vec<String>, source_app: &str) {
        paths.retain(|p| !p.trim().is_empty());
        paths.truncate(32);
        if paths.is_empty() {
            return;
        }
        let key = format!("files:{}", paths.join("\n"));
        let preview_line = make_files_preview(&paths);
        let paths_json = serde_json::to_string(&paths).unwrap_or_else(|_| "[]".into());
        let now = Local::now().timestamp();
        let src = sanitize_source(source_app);

        self.insert_ram_entry(ClipboardEntry {
            key: key.clone(),
            payload: ClipboardPayload::Files { paths },
            preview_line,
            captured_at_unix: now,
            pinned: false,
            tag: String::new(),
            note: String::new(),
            source_app: src.clone(),
        });

        if let Some(db_lock) = &self.db
            && let Ok(conn) = db_lock.lock()
        {
            run_sql_retry(|| conn.execute(
                "INSERT INTO clipboard_history (text, captured_at, pinned, kind, subtype, file_paths, source_app)
                 VALUES (?1, ?2, 0, 'files', 'files', ?3, ?4)
                 ON CONFLICT(text) DO UPDATE SET captured_at = excluded.captured_at, file_paths = excluded.file_paths,
                   source_app = CASE WHEN excluded.source_app != '' THEN excluded.source_app ELSE clipboard_history.source_app END",
                params![key, now, paths_json, src],
            ));
            prune_sqlite_locked(&conn, self.max_persisted, false);
        }
    }

    pub fn list_tags(&self) -> Vec<(String, usize)> {
        list_tags_facet(self.db.as_ref(), &self.history)
    }

    pub fn list_source_apps(&self) -> Vec<(String, usize)> {
        list_source_apps_facet(self.db.as_ref(), &self.history)
    }

    pub fn category_counts(&self) -> ClipCategoryCounts {
        compute_category_counts(self.db.as_ref(), &self.history)
    }

    pub fn reload_from_db(&self) {
        let Some(db_lock) = &self.db else { return };
        let Ok(conn) = db_lock.lock() else { return };
        let mut fresh = VecDeque::with_capacity(MAX_RAM_ITEMS);
        load_recent_rows(&conn, MAX_RAM_ITEMS, &mut fresh);
        if let Ok(mut guard) = self.history.write() {
            *guard = fresh;
        }
    }

    pub fn query_filtered(&self, q: &ParsedClipQuery, cap: usize) -> Vec<ClipboardEntry> {
        let cap = cap.clamp(1, 2000);
        let is_unfiltered = !q.pinned_only && q.subtype.is_none() && q.time_range.is_none()
            && q.source_app.is_none() && q.tag.is_none() && q.tokens.is_empty();
        if is_unfiltered && let Ok(guard) = self.history.read()
            && (cap <= guard.len() || guard.len() < MAX_RAM_ITEMS)
        {
            return guard.iter().take(cap).cloned().collect();
        }
        if let Some(db_lock) = &self.db
            && let Ok(conn) = db_lock.lock()
            && let Some(db_items) = query_sqlite_filtered(&conn, q, cap)
        {
            return db_items;
        }
        let Ok(guard) = self.history.read() else { return Vec::new() };
        let mut v: Vec<ClipboardEntry> = guard.iter().filter(|e| entry_matches_query(e, q)).cloned().collect();
        v.sort_by(|a, b| b.pinned.cmp(&a.pinned).then_with(|| b.captured_at_unix.cmp(&a.captured_at_unix)));
        v.truncate(cap);
        v
    }

    fn insert_ram_entry(&self, mut entry: ClipboardEntry) {
        if let Ok(mut guard) = self.history.write() {
            if let Some(pos) = guard.iter().position(|e| e.key == entry.key) {
                entry.pinned = guard[pos].pinned;
                if entry.tag.is_empty() { entry.tag = guard[pos].tag.clone(); }
                if entry.note.is_empty() { entry.note = guard[pos].note.clone(); }
                guard.remove(pos);
            }
            guard.push_front(entry);
            while guard.len() > MAX_RAM_ITEMS {
                if let Some(pos) = guard.iter().rposition(|e| !e.pinned) {
                    guard.remove(pos);
                } else {
                    guard.pop_back();
                }
            }
        }
    }
}
