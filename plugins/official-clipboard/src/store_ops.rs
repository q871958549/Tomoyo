//! Mutation, backup/restore, image-lookup operations, and WAL-truncate shutdown for `ClipboardStore`.

use crate::db_io::{import_records_locked, prune_sqlite_locked, sanitize_note, sanitize_tag, truncate_utf8, BackupRecord};
use crate::db_stats::export_pinned_clips_mirror;
use crate::filter::{classify_text_subtype, ParsedClipQuery};
use crate::store::{ClipboardPayload, ClipboardStore, MAX_ITEM_BYTES};
use rusqlite::params;

impl ClipboardStore {
    pub fn toggle_pin(&self, id_key: &str) -> bool {
        let mut new_pinned = false;
        if let Ok(mut guard) = self.history.write()
            && let Some(item) = guard.iter_mut().find(|e| e.key == id_key)
        {
            item.pinned = !item.pinned;
            new_pinned = item.pinned;
        }
        if let Some(db_lock) = &self.db
            && let Ok(conn) = db_lock.lock()
            && let Ok(cur) = conn.query_row(
                "SELECT pinned FROM clipboard_history WHERE text = ?1",
                params![id_key],
                |r| r.get::<_, i64>(0),
            )
        {
            let target = if cur == 0 { 1i64 } else { 0i64 };
            new_pinned = target != 0;
            let _ = conn.execute(
                "UPDATE clipboard_history SET pinned = ?1 WHERE text = ?2",
                params![target, id_key],
            );
        }
        export_pinned_clips_mirror(self.db.as_ref());
        new_pinned
    }

    pub fn delete_item(&self, id_key: &str) -> bool {
        let mut deleted = false;
        if let Ok(mut guard) = self.history.write()
            && let Some(pos) = guard.iter().position(|e| e.key == id_key)
            && let Some(removed) = guard.remove(pos)
        {
            deleted = true;
            if let ClipboardPayload::Image { path, .. } = removed.payload {
                let _ = std::fs::remove_file(path);
            }
        }
        if let Some(db_lock) = &self.db
            && let Ok(conn) = db_lock.lock()
        {
            if let Ok(Some(img_path)) = conn.query_row(
                "SELECT image_path FROM clipboard_history WHERE text = ?1 AND kind = 'image'",
                params![id_key],
                |r| r.get::<_, Option<String>>(0),
            ) {
                let _ = std::fs::remove_file(img_path);
            }
            if let Ok(n) = conn.execute("DELETE FROM clipboard_history WHERE text = ?1", params![id_key]) {
                deleted = deleted || n > 0;
            }
        }
        if deleted {
            export_pinned_clips_mirror(self.db.as_ref());
        }
        deleted
    }

    pub fn clear_unpinned(&self) -> usize {
        if let Ok(mut guard) = self.history.write() {
            guard.retain(|e| e.pinned);
        }
        let Some(db_lock) = &self.db else { return 0 };
        let Ok(conn) = db_lock.lock() else { return 0 };
        if let Ok(mut stmt) = conn.prepare(
            "SELECT image_path FROM clipboard_history WHERE pinned = 0 AND kind = 'image' AND image_path IS NOT NULL",
        ) && let Ok(rows) = stmt.query_map([], |r| r.get::<_, Option<String>>(0))
        {
            for path in rows.flatten().flatten() {
                let _ = std::fs::remove_file(path);
            }
        }
        conn.execute("DELETE FROM clipboard_history WHERE pinned = 0", []).unwrap_or(0)
    }

    pub fn update_item(
        &self,
        id_key: &str,
        new_text: Option<String>,
        tag: &str,
        note: &str,
    ) -> Result<String, String> {
        let clean_tag = sanitize_tag(tag);
        let clean_note = sanitize_note(note);
        let next_key = match new_text {
            Some(t) if !id_key.starts_with("img:") && !id_key.starts_with("files:") => {
                if t.trim().is_empty() {
                    return Err("文本内容不能为空".into());
                }
                truncate_utf8(&t, MAX_ITEM_BYTES)
            }
            _ => id_key.to_string(),
        };

        if let Some(db_lock) = &self.db {
            let conn = db_lock.lock().map_err(|_| "数据库锁定失败".to_string())?;
            if next_key != id_key {
                let sub = classify_text_subtype(&next_key);
                let _ = conn.execute(
                    "DELETE FROM clipboard_history WHERE text = ?1 AND text != ?2",
                    params![next_key, id_key],
                );
                conn.execute(
                    "UPDATE clipboard_history SET text = ?1, subtype = ?2, tag = ?3, note = ?4 WHERE text = ?5",
                    params![next_key, sub.as_str(), clean_tag, clean_note, id_key],
                )
                .map_err(|e| format!("更新剪贴板记录失败: {e}"))?;
            } else {
                conn.execute(
                    "UPDATE clipboard_history SET tag = ?1, note = ?2 WHERE text = ?3",
                    params![clean_tag, clean_note, id_key],
                )
                .map_err(|e| format!("更新标签/备注失败: {e}"))?;
            }
        }
        self.reload_from_db();
        export_pinned_clips_mirror(self.db.as_ref());
        Ok(next_key)
    }

    pub fn export_json(&self) -> String {
        let entries = self.query_filtered(&ParsedClipQuery::default(), self.max_persisted.clamp(50, 2000));
        let recs: Vec<BackupRecord> = entries
            .into_iter()
            .filter_map(|e| match e.payload {
                ClipboardPayload::Text { text, .. } => Some(BackupRecord {
                    kind: "text".into(),
                    text,
                    captured_at: e.captured_at_unix,
                    pinned: e.pinned,
                    tag: e.tag,
                    note: e.note,
                    source_app: e.source_app,
                }),
                _ => None,
            })
            .collect();
        serde_json::to_string_pretty(&recs).unwrap_or_else(|_| "[]".into())
    }

    pub fn import_json(&self, raw: &str) -> Result<usize, String> {
        let imported = if let Some(db_lock) = &self.db {
            let conn = db_lock.lock().map_err(|_| "数据库锁定失败".to_string())?;
            let n = import_records_locked(&conn, raw)?;
            prune_sqlite_locked(&conn, self.max_persisted, false);
            n
        } else {
            0
        };
        self.reload_from_db();
        export_pinned_clips_mirror(self.db.as_ref());
        Ok(imported)
    }

    pub fn image_path_for_key(&self, key: &str) -> Option<String> {
        if let Some(db_lock) = &self.db
            && let Ok(conn) = db_lock.lock()
            && let Ok(p) = conn.query_row(
                "SELECT image_path FROM clipboard_history WHERE text = ?1 AND kind = 'image'",
                params![key],
                |r| r.get::<_, Option<String>>(0),
            )
            && p.is_some()
        {
            return p;
        }
        self.history.read().ok()?.iter().find_map(|e| match &e.payload {
            ClipboardPayload::Image { path, .. } if e.key == key => Some(path.clone()),
            _ => None,
        })
    }
}

impl Drop for ClipboardStore {
    fn drop(&mut self) {
        if let Some(db_lock) = &self.db
            && let Ok(conn) = db_lock.lock()
        {
            let _ = conn.execute_batch("PRAGMA wal_checkpoint(TRUNCATE);");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dropping_store_truncates_wal_file() {
        let tmp = std::env::temp_dir().join(format!("tomoyo_clip_wal_drop_{}.db", std::process::id()));
        let wal = tmp.with_extension("db-wal");
        let shm = tmp.with_extension("db-shm");
        let _ = std::fs::remove_file(&tmp);
        let _ = std::fs::remove_file(&wal);
        let _ = std::fs::remove_file(&shm);

        {
            let store = ClipboardStore::open(Some(tmp.clone()), 1000);
            for i in 0..8 {
                store.push_text_with_source(format!("wal checkpoint entry {i}"), "test");
            }
        }

        let wal_len = std::fs::metadata(&wal).map(|m| m.len()).unwrap_or(0);
        assert_eq!(wal_len, 0, "clipboard WAL should be truncated on store drop");

        let _ = std::fs::remove_file(&tmp);
        let _ = std::fs::remove_file(&wal);
        let _ = std::fs::remove_file(&shm);
    }
}
