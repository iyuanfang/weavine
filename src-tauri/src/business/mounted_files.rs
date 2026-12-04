//! Mounted external folders — index .md files IN PLACE.
//!
//! 设计原则（用户明确要求）：文件不动位置，织遇只建索引。
//!   - 文件是唯一事实源：织遇绝不移动/改名/重写用户文件
//!   - DB 只存索引：路径、标题、标签、mtime、正文缓存（供搜索，标记为 cache）
//!   - 桌面专属：挂载的文件不进同步（它们本来就在用户自己的磁盘上）
//!   - 安全：读取文件内容必须校验路径位于某个已挂载文件夹之内（防路径穿越）

use crate::models::*;
use rusqlite::Connection;
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

pub fn ensure_tables(conn: &Connection) -> rusqlite::Result<()> {
    conn.execute_batch(
        r#"
        CREATE TABLE IF NOT EXISTS "MountedFolder" (
            "path" TEXT PRIMARY KEY,
            "user_id" TEXT NOT NULL,
            "added_at" TEXT NOT NULL,
            "last_scan_at" TEXT
        );
        CREATE TABLE IF NOT EXISTS "MountedFileIndex" (
            "path" TEXT PRIMARY KEY,
            "user_id" TEXT NOT NULL,
            "folder_path" TEXT NOT NULL REFERENCES "MountedFolder"("path") ON DELETE CASCADE,
            "title" TEXT NOT NULL,
            "tags" TEXT NOT NULL DEFAULT '[]',
            "mtime_ms" INTEGER NOT NULL,
            "size_bytes" INTEGER NOT NULL,
            "content_cache" TEXT NOT NULL DEFAULT '',
            "indexed_at" TEXT NOT NULL,
            "missing" INTEGER NOT NULL DEFAULT 0
        );
        CREATE INDEX IF NOT EXISTS "MountedFileIndex_user_idx"
            ON "MountedFileIndex"("user_id");
        "#,
    )
}

fn now_str() -> String {
    chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Millis, true)
}

/// 挂载的文件夹列表（含每个文件夹下已索引的文件数）。
pub fn list_folders(conn: &Connection, user_id: &str) -> rusqlite::Result<Vec<MountedFolderInfo>> {
    let mut stmt = conn.prepare(
        "SELECT f.path, f.added_at, f.last_scan_at, \
         (SELECT COUNT(*) FROM MountedFileIndex i \
           WHERE i.folder_path = f.path AND i.missing = 0) \
         FROM MountedFolder f WHERE f.user_id = ?1 ORDER BY f.added_at ASC",
    )?;
    let rows = stmt.query_map(rusqlite::params![user_id], |row| {
        Ok(MountedFolderInfo {
            path: row.get(0)?,
            added_at: row.get(1)?,
            last_scan_at: row.get(2)?,
            file_count: row.get(3)?,
        })
    })?;
    rows.collect()
}

pub fn is_mounted(conn: &Connection, path: &Path) -> rusqlite::Result<bool> {
    let canon = std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    let canon_str = canon.to_string_lossy().to_string();
    let mut stmt = conn
        .prepare("SELECT COUNT(*) FROM MountedFolder WHERE path = ?1 OR path = ?2")?;
    Ok(stmt.query_row(rusqlite::params![path.to_string_lossy(), canon_str], |r| {
        r.get::<_, i64>(0)
    })? > 0)
}

/// 挂载文件夹：登记 + 立即全量扫描。
pub fn mount_folder(
    conn: &Connection,
    user_id: &str,
    path: &Path,
) -> Result<usize, String> {
    if !path.is_dir() {
        return Err("路径不是文件夹".into());
    }
    let path_str = path.to_string_lossy().to_string();
    ensure_tables(conn).map_err(|e| e.to_string())?;
    conn.execute(
        "INSERT OR IGNORE INTO MountedFolder (path, user_id, added_at) VALUES (?1, ?2, ?3)",
        rusqlite::params![path_str, user_id, now_str()],
    )
    .map_err(|e| e.to_string())?;
    scan_folder(conn, user_id, path)
}

/// 卸载文件夹：删除挂载记录与索引（磁盘文件零触碰）。
pub fn unmount_folder(conn: &Connection, user_id: &str, path: &str) -> Result<usize, String> {
    ensure_tables(conn).map_err(|e| e.to_string())?;
    let n = conn
        .execute(
            "DELETE FROM MountedFolder WHERE path = ?1 AND user_id = ?2",
            rusqlite::params![path, user_id],
        )
        .map_err(|e| e.to_string())?;
    // CASCADE covers folder row; index rows reference folder_path — also purge.
    conn.execute(
        "DELETE FROM MountedFileIndex WHERE folder_path = ?1 AND user_id = ?2",
        rusqlite::params![path, user_id],
    )
    .map_err(|e| e.to_string())?;
    Ok(n)
}

/// 增量扫描单个文件夹：mtime 变化才重读；消失的文件标记 missing。
pub fn scan_folder(
    conn: &Connection,
    user_id: &str,
    path: &Path,
) -> Result<usize, String> {
    let folder_str = path.to_string_lossy().to_string();
    let mut found: Vec<(String, i64, i64, String, String, String)> = Vec::new(); // path, mtime_ms, size, title, tags_json, content
    collect_md_files(path, 0, &mut found)?;

    let now = now_str();
    let mut indexed = 0usize;

    for (file_path, mtime_ms, size, title, tags_json, content) in &found {
        let prev: Option<i64> = conn
            .query_row(
                "SELECT mtime_ms FROM MountedFileIndex WHERE path = ?1 AND user_id = ?2",
                rusqlite::params![file_path, user_id],
                |r| r.get(0),
            )
            .optional()
            .map_err(|e| e.to_string())?;
        let unchanged = prev.as_ref().is_some_and(|m| *m == *mtime_ms);
        if unchanged {
            // Still touch indexed_at/missing so a re-marked-missing file revives.
            conn.execute(
                "UPDATE MountedFileIndex SET missing = 0, indexed_at = ?2 \
                 WHERE path = ?1 AND user_id = ?3",
                rusqlite::params![file_path, now, user_id],
            )
            .map_err(|e| e.to_string())?;
            continue;
        }
        conn.execute(
            "INSERT INTO MountedFileIndex (path, user_id, folder_path, title, tags, \
             mtime_ms, size_bytes, content_cache, indexed_at, missing) \
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, 0) \
             ON CONFLICT (path) DO UPDATE SET \
               title = excluded.title, tags = excluded.tags, mtime_ms = excluded.mtime_ms, \
               size_bytes = excluded.size_bytes, content_cache = excluded.content_cache, \
               indexed_at = excluded.indexed_at, missing = 0, folder_path = excluded.folder_path",
            rusqlite::params![
                file_path,
                user_id,
                folder_str,
                title,
                tags_json,
                mtime_ms,
                size,
                content,
                now
            ],
        )
        .map_err(|e| e.to_string())?;
        indexed += 1;
    }

    // 扫描后仍列出但磁盘上不存在的 → 标记 missing（索引保留，文件没了）。
    let mut stmt = conn
        .prepare("SELECT path FROM MountedFileIndex WHERE folder_path = ?1 AND missing = 0")
        .map_err(|e| e.to_string())?;
    let known: Vec<String> = stmt
        .query_map(rusqlite::params![folder_str], |r| r.get(0))
        .map_err(|e| e.to_string())?
        .filter_map(Result::ok)
        .collect();
    drop(stmt);
    for p in known {
        if !Path::new(&p).is_file() {
            conn.execute(
                "UPDATE MountedFileIndex SET missing = 1 WHERE path = ?1 AND user_id = ?2",
                rusqlite::params![p, user_id],
            )
            .map_err(|e| e.to_string())?;
        }
    }

    conn.execute(
        "UPDATE MountedFolder SET last_scan_at = ?2 WHERE path = ?1",
        rusqlite::params![folder_str, now],
    )
    .map_err(|e| e.to_string())?;
    Ok(indexed)
}

pub fn rescan_all(conn: &Connection, user_id: &str) -> Result<usize, String> {
    let folders = list_folders(conn, user_id).map_err(|e| e.to_string())?;
    let mut total = 0usize;
    for f in folders {
        let p = PathBuf::from(&f.path);
        if p.is_dir() {
            total += scan_folder(conn, user_id, &p)?;
        }
    }
    Ok(total)
}

/// 全文搜索（标题 + 标签 + 正文缓存）。missing=1 的不参与。
pub fn search_indexed(
    conn: &Connection,
    user_id: &str,
    query: &str,
) -> rusqlite::Result<Vec<IndexedFile>> {
    let like = format!("%{}%", query.trim());
    let mut stmt = conn.prepare(
        "SELECT path, folder_path, title, tags, mtime_ms, size_bytes, missing \
         FROM MountedFileIndex \
         WHERE user_id = ?1 AND missing = 0 \
         AND (?2 = '%%' OR title LIKE ?2 OR tags LIKE ?2 OR content_cache LIKE ?2) \
         ORDER BY mtime_ms DESC LIMIT 200",
    )?;
    let rows = stmt.query_map(rusqlite::params![user_id, like], |row| {
        Ok(IndexedFile {
            path: row.get(0)?,
            folder_path: row.get(1)?,
            title: row.get(2)?,
            tags: row.get(3)?,
            mtime_ms: row.get(4)?,
            size_bytes: row.get(5)?,
            missing: row.get::<_, i64>(6)? != 0,
        })
    })?;
    rows.collect()
}

/// 读取文件内容 —— 必须位于某个已挂载文件夹之内（防路径穿越读任意文件）。
pub fn read_indexed(conn: &Connection, user_id: &str, path: &str) -> Result<String, String> {
    let target = PathBuf::from(path);
    let canon_target = std::fs::canonicalize(&target)
        .map_err(|_| "文件不存在".to_string())?;
    let mut stmt = conn
        .prepare("SELECT path FROM MountedFolder WHERE user_id = ?1")
        .map_err(|e| e.to_string())?;
    let folders: Vec<String> = stmt
        .query_map(rusqlite::params![user_id], |r| r.get(0))
        .map_err(|e| e.to_string())?
        .filter_map(Result::ok)
        .collect();
    let allowed = folders.iter().any(|f| {
        let canon_folder = std::fs::canonicalize(f).unwrap_or_else(|_| PathBuf::from(f));
        canon_target.starts_with(&canon_folder)
    });
    if !allowed {
        return Err("路径不在已挂载的文件夹内".into());
    }
    std::fs::read_to_string(&canon_target).map_err(|e| format!("读取失败: {e}"))
}

// ── 内部 ────────────────────────────────────────────────────────────────

fn collect_md_files(
    dir: &Path,
    depth: usize,
    out: &mut Vec<(String, i64, i64, String, String, String)>,
) -> Result<(), String> {
    if depth > 10 {
        return Ok(());
    }
    let entries = std::fs::read_dir(dir).map_err(|e| format!("读取 {}: {e}", dir.display()))?;
    for entry in entries.flatten() {
        let p = entry.path();
        if p.is_dir() {
            // 跳过隐藏目录与常见噪音目录
            let name = p
                .file_name()
                .map(|n| n.to_string_lossy().to_string())
                .unwrap_or_default();
            if name.starts_with('.') || name == "node_modules" {
                continue;
            }
            collect_md_files(&p, depth + 1, out)?;
        } else if p
            .extension()
            .map(|e| e.to_string_lossy().eq_ignore_ascii_case("md"))
            .unwrap_or(false)
        {
            let meta = match entry.metadata() {
                Ok(m) => m,
                Err(_) => continue,
            };
            let mtime_ms = meta
                .modified()
                .ok()
                .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
                .map(|d| d.as_millis() as i64)
                .unwrap_or(0);
            let size = meta.len() as i64;
            let content = std::fs::read_to_string(&p).unwrap_or_default();
            let (title, tags_json) = extract_meta(&p, &content);
            out.push((
                p.to_string_lossy().to_string(),
                mtime_ms,
                size,
                title,
                tags_json,
                content,
            ));
        }
    }
    Ok(())
}

/// 最小 frontmatter 解析：`---` 块内的 title: / tags:（行内 [a, b] 或逗号列表）。
/// 无 frontmatter 时回退到首个 `# 标题`，再回退到文件名。
fn extract_meta(path: &Path, content: &str) -> (String, String) {
    let mut title = String::new();
    let mut tags: Vec<String> = Vec::new();
    let mut in_fm = false;
    let mut fm_done = false;
    for raw in content.lines().take(40) {
        let line = raw.trim();
        if line == "---" {
            if in_fm {
                fm_done = true;
                break;
            }
            if !fm_done && content.trim_start().starts_with("---") {
                in_fm = true;
                continue;
            }
        }
        if in_fm {
            if let Some(v) = line.strip_prefix("title:") {
                title = v.trim().trim_matches('"').trim_matches('\'').to_string();
            } else if let Some(v) = line.strip_prefix("tags:") {
                let v = v.trim();
                let inner = v
                    .trim_start_matches('[')
                    .trim_end_matches(']');
                for t in inner.split(',') {
                    let t = t.trim().trim_matches('"').trim_matches('\'');
                    if !t.is_empty() {
                        tags.push(t.to_string());
                    }
                }
            }
        }
    }
    if title.is_empty() {
        for line in content.lines() {
            let t = line.trim();
            if let Some(h) = t.strip_prefix("# ") {
                title = h.trim().to_string();
                break;
            }
        }
    }
    if title.is_empty() {
        title = path
            .file_stem()
            .map(|s| s.to_string_lossy().to_string())
            .unwrap_or_else(|| "未命名".to_string());
    }
    // 标签 json
    let tags_json = if tags.is_empty() {
        "[]".to_string()
    } else {
        serde_json::to_string(&tags).unwrap_or_else(|_| "[]".to_string())
    };
    (title, tags_json)
}

use rusqlite::OptionalExtension;
