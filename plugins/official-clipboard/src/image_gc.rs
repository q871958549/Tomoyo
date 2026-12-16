//! Total disk byte-budget LRU eviction & orphan PNG sweeping for `clipboard-images/`,
//! plus clipboard WebView JSON entry serialization helpers.

use crate::store::{ClipboardEntry, ClipboardPayload, ClipboardStore};
use base64::Engine;
use rusqlite::{params, Connection};
use serde_json::{json, Value};
use std::collections::HashSet;
use std::path::Path;
use std::time::{Duration, SystemTime};

pub(crate) const MAX_DISK_IMAGE_BYTES: u64 = 48 * 1024 * 1024;
const MAX_LIST_INLINE_IMAGE_BYTES: usize = 512 * 1024;
pub(crate) const MAX_LIST_TOTAL_INLINE_BYTES: usize = 6 * 1024 * 1024;
const MAX_FULL_IMAGE_BYTES: usize = 12 * 1024 * 1024;

pub(crate) fn entry_to_json_budgeted(e: ClipboardEntry, remaining_inline: &mut usize) -> Value {
    let subtype = e.subtype().as_str().to_string();
    let (kind, text, image_url, image_path, image_bytes, width, height, files) = match e.payload {
        ClipboardPayload::Text { text, .. } => ("text", text, None, None, 0usize, 0, 0, Vec::new()),
        ClipboardPayload::Image { path, width, height } => {
            let sz = std::fs::metadata(&path).map(|m| m.len() as usize).unwrap_or(0);
            let url = if sz > 0 && sz <= MAX_LIST_INLINE_IMAGE_BYTES && *remaining_inline >= sz {
                encode_image_data_uri(Path::new(&path), MAX_LIST_INLINE_IMAGE_BYTES).inspect(|_| {
                    *remaining_inline = remaining_inline.saturating_sub(sz);
                })
            } else {
                None
            };
            ("image", String::new(), url, Some(path), sz, width, height, Vec::new())
        }
        ClipboardPayload::Files { paths } => ("files", paths.join("\n"), None, None, 0, 0, 0, paths),
    };
    json!({
        "key": e.key,
        "kind": kind,
        "subtype": subtype,
        "preview": e.preview_line,
        "text": text,
        "image_url": image_url,
        "image_path": image_path,
        "image_bytes": image_bytes,
        "width": width,
        "height": height,
        "files": files,
        "ts": e.captured_at_unix,
        "pinned": e.pinned,
        "tag": e.tag,
        "note": e.note,
        "source_app": e.source_app,
    })
}

pub(crate) fn load_image_data_uri_for_store(store: &ClipboardStore, key: &str) -> Option<String> {
    let path = store.image_path_for_key(key)?;
    encode_image_data_uri(Path::new(&path), MAX_FULL_IMAGE_BYTES)
}

fn encode_image_data_uri(path: &Path, max_bytes: usize) -> Option<String> {
    let meta = std::fs::metadata(path).ok()?;
    if meta.len() == 0 || meta.len() as usize > max_bytes {
        return None;
    }
    let bytes = std::fs::read(path).ok()?;
    let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("png").to_ascii_lowercase();
    let mime = match ext.as_str() {
        "jpg" | "jpeg" => "image/jpeg",
        "webp" => "image/webp",
        "gif" => "image/gif",
        _ => "image/png",
    };
    let b64 = base64::engine::general_purpose::STANDARD.encode(bytes);
    Some(format!("data:{mime};base64,{b64}"))
}

/// Enforces `max_bytes` across **unpinned** clipboard image files (always keeps newest unpinned item).
pub(crate) fn enforce_image_byte_budget(conn: &Connection, max_bytes: u64) -> usize {
    let Ok(mut stmt) = conn.prepare(
        "SELECT id, image_path FROM clipboard_history
         WHERE kind = 'image' AND pinned = 0 ORDER BY captured_at ASC, id ASC",
    ) else {
        return 0;
    };
    let rows: Vec<(i64, String, u64)> = stmt
        .query_map([], |r| {
            let id: i64 = r.get(0)?;
            let path: String = r.get::<_, Option<String>>(1)?.unwrap_or_default();
            let sz = std::fs::metadata(&path).map(|m| m.len()).unwrap_or(0);
            Ok((id, path, sz))
        })
        .ok()
        .map(|it| it.flatten().collect())
        .unwrap_or_default();

    let mut total_bytes: u64 = rows.iter().map(|(_, _, sz)| *sz).sum();
    if total_bytes <= max_bytes || rows.len() <= 1 {
        return 0;
    }

    let mut evicted = 0usize;
    let evictable = rows.len() - 1;
    for (id, path, sz) in rows.into_iter().take(evictable) {
        if total_bytes <= max_bytes {
            break;
        }
        let _ = std::fs::remove_file(&path);
        let _ = conn.execute("DELETE FROM clipboard_history WHERE id = ?1", params![id]);
        total_bytes = total_bytes.saturating_sub(sz);
        evicted += 1;
    }
    evicted
}

/// Removes unreferenced `img_*.png` / `capture_*.png` orphans in `images_dir` older than `min_age_secs`.
pub(crate) fn sweep_orphan_images(conn: &Connection, images_dir: &Path, min_age_secs: u64) -> usize {
    if !images_dir.is_dir() {
        return 0;
    }
    let mut tracked: HashSet<String> = HashSet::new();
    if let Ok(mut stmt) = conn.prepare("SELECT image_path FROM clipboard_history WHERE kind = 'image'")
        && let Ok(rows) = stmt.query_map([], |r| r.get::<_, Option<String>>(0))
    {
        for raw in rows.flatten().flatten() {
            tracked.insert(raw.clone());
            if let Some(name) = Path::new(&raw).file_name().and_then(|n| n.to_str()) {
                tracked.insert(name.to_string());
            }
        }
    }

    let cutoff = SystemTime::now().checked_sub(Duration::from_secs(min_age_secs));
    let Ok(entries) = std::fs::read_dir(images_dir) else {
        return 0;
    };
    let mut removed = 0usize;
    for ent in entries.flatten() {
        let path = ent.path();
        let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
            continue;
        };
        if !(name.ends_with(".png") && (name.starts_with("img_") || name.starts_with("capture_"))) {
            continue;
        }
        let full = path.to_string_lossy().into_owned();
        if tracked.contains(&full) || tracked.contains(name) {
            continue;
        }
        if let Some(limit) = cutoff
            && let Ok(meta) = ent.metadata()
            && let Ok(mtime) = meta.modified()
            && mtime > limit
        {
            continue;
        }
        if std::fs::remove_file(&path).is_ok() {
            removed += 1;
        }
    }
    removed
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn enforces_byte_budget_keeping_pinned_and_sweeping_orphans() {
        let dir = std::env::temp_dir().join(format!("tomoyo-clip-gc-{}", std::process::id()));
        let img_dir = dir.join("clipboard-images");
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&img_dir).unwrap();

        let p_pinned = img_dir.join("img_pinned.png");
        let p_old = img_dir.join("img_old.png");
        let p_new = img_dir.join("img_new.png");
        let p_orphan = img_dir.join("img_orphan.png");
        std::fs::write(&p_pinned, vec![1u8; 60]).unwrap();
        std::fs::write(&p_old, vec![2u8; 60]).unwrap();
        std::fs::write(&p_new, vec![3u8; 60]).unwrap();
        std::fs::write(&p_orphan, vec![4u8; 60]).unwrap();

        let conn = Connection::open_in_memory().unwrap();
        conn.execute_batch(
            "CREATE TABLE clipboard_history (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                text TEXT NOT NULL,
                captured_at INTEGER NOT NULL,
                pinned INTEGER NOT NULL DEFAULT 0,
                kind TEXT NOT NULL DEFAULT 'text',
                image_path TEXT
            );",
        )
        .unwrap();
        conn.execute(
            "INSERT INTO clipboard_history (text, captured_at, pinned, kind, image_path) VALUES ('k1', 100, 1, 'image', ?1)",
            params![p_pinned.to_string_lossy().as_ref()],
        ).unwrap();
        conn.execute(
            "INSERT INTO clipboard_history (text, captured_at, pinned, kind, image_path) VALUES ('k2', 200, 0, 'image', ?1)",
            params![p_old.to_string_lossy().as_ref()],
        ).unwrap();
        conn.execute(
            "INSERT INTO clipboard_history (text, captured_at, pinned, kind, image_path) VALUES ('k3', 300, 0, 'image', ?1)",
            params![p_new.to_string_lossy().as_ref()],
        ).unwrap();

        let evicted = enforce_image_byte_budget(&conn, 100);
        assert_eq!(evicted, 1);
        assert!(p_pinned.is_file());
        assert!(!p_old.is_file());
        assert!(p_new.is_file());
        // Even if budget is 10 bytes, the single newest unpinned image is preserved.
        assert_eq!(enforce_image_byte_budget(&conn, 10), 0);
        assert!(p_new.is_file());

        let orphans = sweep_orphan_images(&conn, &img_dir, 0);
        assert_eq!(orphans, 1);
        assert!(!p_orphan.is_file());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn fifty_five_pinned_images_do_not_evict_newest_unpinned_or_oom_inline() {
        let dir = std::env::temp_dir().join(format!("tomoyo-clip-pin55-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let conn = Connection::open_in_memory().unwrap();
        conn.execute_batch(
            "CREATE TABLE clipboard_history (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                text TEXT NOT NULL UNIQUE,
                captured_at INTEGER NOT NULL,
                pinned INTEGER NOT NULL DEFAULT 0,
                kind TEXT NOT NULL DEFAULT 'image',
                image_path TEXT,
                img_w INTEGER NOT NULL DEFAULT 0,
                img_h INTEGER NOT NULL DEFAULT 0,
                subtype TEXT NOT NULL DEFAULT 'image',
                tag TEXT NOT NULL DEFAULT '',
                note TEXT NOT NULL DEFAULT '',
                source_app TEXT NOT NULL DEFAULT '',
                file_paths TEXT
            );",
        ).unwrap();
        for i in 0..55 {
            let p = dir.join(format!("img_p{i}.png"));
            std::fs::write(&p, b"png").unwrap();
            conn.execute(
                "INSERT INTO clipboard_history (text, captured_at, pinned, kind, image_path) VALUES (?1, ?2, 1, 'image', ?3)",
                params![format!("img:p{i}"), 100 + i as i64, p.to_string_lossy().as_ref()],
            ).unwrap();
        }
        let p_new = dir.join("img_unpinned.png");
        std::fs::write(&p_new, b"png").unwrap();
        conn.execute(
            "INSERT INTO clipboard_history (text, captured_at, pinned, kind, image_path) VALUES ('img:new', 999, 0, 'image', ?1)",
            params![p_new.to_string_lossy().as_ref()],
        ).unwrap();

        crate::db_io::prune_sqlite_locked(&conn, 500, true);
        let cnt: i64 = conn.query_row("SELECT COUNT(*) FROM clipboard_history WHERE text = 'img:new'", [], |r| r.get(0)).unwrap();
        assert_eq!(cnt, 1, "newest unpinned image must survive despite 55 pinned images");
        assert!(p_new.is_file());

        let mut remaining = 2usize;
        let big_entry = ClipboardEntry {
            key: "img:big".into(),
            payload: ClipboardPayload::Image { path: p_new.to_string_lossy().into_owned(), width: 10, height: 10 },
            preview_line: "[图片]".into(),
            captured_at_unix: 999,
            pinned: false,
            tag: String::new(),
            note: String::new(),
            source_app: String::new(),
        };
        let v = entry_to_json_budgeted(big_entry, &mut remaining);
        assert!(v["image_url"].is_null(), "exceeding remaining inline byte budget omits inline base64");
        assert_eq!(v["image_bytes"], 3);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
