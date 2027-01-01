//! Local knowledge base — collected links and their downloaded original text.
//!
//! Rows live in the normal LWW sync; the archived `.md` file is desktop-only
//! and keyed by the row id (`<app_data_dir>/knowledge/<id>.md`).

use crate::install_id::app_data_dir;
use crate::models::*;
use rusqlite::{params, Connection, OptionalExtension};
use std::path::PathBuf;
use uuid::Uuid;

const SELECT_COLS: &str =
    "id, user_id, title, url, summary, tags, source, site_name, file_path, created_at, updated_at, deleted_at";

fn now_str() -> String {
    chrono::Utc::now()
        .format("%Y-%m-%dT%H:%M:%S%.3fZ")
        .to_string()
}

/// Directory holding downloaded originals. Created on demand; `None` when the
/// app data directory has not been resolved yet (early startup).
pub fn knowledge_dir() -> Option<PathBuf> {
    let dir = app_data_dir()?.join("knowledge");
    std::fs::create_dir_all(&dir).ok()?;
    Some(dir)
}

pub fn file_path_for(id: &str) -> Option<PathBuf> {
    Some(knowledge_dir()?.join(format!("{id}.md")))
}

pub fn row_to_knowledge(row: &rusqlite::Row<'_>) -> rusqlite::Result<Knowledge> {
    Ok(Knowledge {
        id: row.get(0)?,
        user_id: row.get(1)?,
        title: row.get(2)?,
        url: row.get(3)?,
        summary: row.get(4)?,
        tags: row.get(5)?,
        source: row.get(6)?,
        site_name: row.get(7).ok(),
        file_path: row.get(8).ok(),
        created_at: row.get(9)?,
        updated_at: row.get(10)?,
        deleted_at: row.get(11).ok(),
    })
}

/// Save downloaded original text. Returns the absolute path stored on the row.
pub fn save_text_file(id: &str, text: &str) -> Result<String, String> {
    let path = file_path_for(id).ok_or_else(|| "无法确定应用数据目录".to_string())?;
    std::fs::write(&path, text).map_err(|e| format!("保存原文失败: {e}"))?;
    Ok(path.to_string_lossy().to_string())
}

pub fn read_text_file(conn: &Connection, user_id: &str, id: &str) -> Result<Option<String>, String> {
    let row = get(conn, user_id, id).map_err(|e| e.to_string())?;
    let Some(path) = row.and_then(|k| k.file_path) else {
        return Ok(None);
    };
    let bytes = std::fs::read(&path).map_err(|e| format!("读取原文失败: {e}"))?;
    Ok(Some(String::from_utf8_lossy(&bytes).to_string()))
}

fn tags_json(tags: &[String]) -> String {
    serde_json::to_string(tags).unwrap_or_else(|_| "[]".to_string())
}

/// Search the archived `.md` files for a case-insensitive needle.
fn search_files(needle: &str) -> Vec<String> {
    let mut hits = Vec::new();
    let needle_lower = needle.to_lowercase();
    let Some(dir) = knowledge_dir() else {
        return hits;
    };
    let Ok(entries) = std::fs::read_dir(dir) else {
        return hits;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.extension().and_then(|e| e.to_str()) != Some("md") {
            continue;
        }
        // Bound the read: one corrupted multi-GB file must not stall search.
        let Ok(bytes) = std::fs::read(&path) else { continue };
        let head = &bytes[..bytes.len().min(2 * 1024 * 1024)];
        if String::from_utf8_lossy(head).to_lowercase().contains(&needle_lower) {
            if let Some(id) = path.file_stem().and_then(|s| s.to_str()) {
                hits.push(id.to_string());
            }
        }
    }
    hits
}

pub fn list(
    conn: &Connection,
    user_id: &str,
    cursor: Option<&str>,
    query: Option<&str>,
) -> rusqlite::Result<(Vec<Knowledge>, bool)> {
    let limit: i64 = 31;
    let base = format!(
        "SELECT {SELECT_COLS} FROM Knowledge WHERE user_id = ?1 AND deleted_at IS NULL"
    );
    let mut rows: Vec<Knowledge> = Vec::new();

    if let Some(q) = query.filter(|q| !q.trim().is_empty()) {
        // Search is intentionally un-paginated: a knowledge base is small
        // enough, and it must merge SQL hits with full-text hits from the
        // downloaded files.
        let like = format!("%{}%", q.replace('\\', "\\\\").replace('%', "\\%").replace('_', "\\_"));
        let sql = format!(
            "{base} AND (title LIKE ?2 ESCAPE '\\' OR url LIKE ?2 ESCAPE '\\' \
             OR summary LIKE ?2 ESCAPE '\\' OR tags LIKE ?2 ESCAPE '\\') \
             ORDER BY updated_at DESC LIMIT ?3"
        );
        let mut stmt = conn.prepare(&sql)?;
        let found = stmt
            .query_map(params![user_id, like, limit], row_to_knowledge)?
            .filter_map(|r| r.ok());
        let mut seen = std::collections::HashSet::new();
        for item in found {
            seen.insert(item.id.clone());
            rows.push(item);
        }
        for id in search_files(q) {
            if seen.contains(&id) {
                continue;
            }
            if let Some(item) = get(conn, user_id, &id)? {
                seen.insert(id);
                rows.push(item);
            }
        }
        rows.sort_by(|a, b| b.updated_at.cmp(&a.updated_at));
        rows.truncate((limit - 1) as usize);
        return Ok((rows, false));
    }

    let sql = match cursor.and_then(|c| c.split_once(',')) {
        Some((_at, _id)) => format!(
            "{base} AND (updated_at < ?2 OR (updated_at = ?2 AND id > ?3)) \
             ORDER BY updated_at DESC, id ASC LIMIT ?4"
        ),
        None => format!("{base} ORDER BY updated_at DESC, id ASC LIMIT ?2"),
    };
    let found: Vec<Knowledge> = match cursor.and_then(|c| c.split_once(',')) {
        Some((at, id)) => conn
            .prepare(&sql)?
            .query_map(params![user_id, at, id, limit], row_to_knowledge)?
            .filter_map(|r| r.ok())
            .collect(),
        None => conn
            .prepare(&sql)?
            .query_map(params![user_id, limit], row_to_knowledge)?
            .filter_map(|r| r.ok())
            .collect(),
    };
    let has_more = found.len() >= limit as usize;
    Ok((found.into_iter().take((limit - 1) as usize).collect(), has_more))
}

pub fn get(
    conn: &Connection,
    user_id: &str,
    id: &str,
) -> rusqlite::Result<Option<Knowledge>> {
    let sql = format!("SELECT {SELECT_COLS} FROM Knowledge WHERE id = ?1 AND user_id = ?2 AND deleted_at IS NULL");
    conn.prepare(&sql)?
        .query_row(params![id, user_id], row_to_knowledge)
        .optional()
}

pub fn create(
    conn: &Connection,
    input: &CreateKnowledgeInput,
) -> rusqlite::Result<Knowledge> {
    let id = Uuid::new_v4().to_string();
    let now = now_str();
    let tags = tags_json(&input.tags);
    conn.execute(
        "INSERT INTO Knowledge \
         (id, user_id, title, url, summary, tags, source, site_name, created_at, updated_at) \
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?9)",
        params![
            id,
            input.user_id,
            input.title,
            input.url,
            input.summary,
            tags,
            input.source,
            input.site_name,
            now,
        ],
    )?;
    if input.save_file {
        if let Some(text) = &input.text {
            if let Ok(path) = save_text_file(&id, text) {
                conn.execute(
                    "UPDATE Knowledge SET file_path = ?2 WHERE id = ?1",
                    params![id, path],
                )?;
            }
        }
    }
    get(conn, &input.user_id, &id)?.ok_or(rusqlite::Error::QueryReturnedNoRows)
}

pub fn update(
    conn: &Connection,
    user_id: &str,
    id: &str,
    input: &UpdateKnowledgeInput,
) -> rusqlite::Result<Option<Knowledge>> {
    let now = now_str();
    let tags = input.tags.as_ref().map(|t| tags_json(t));
    let changed = conn.execute(
        "UPDATE Knowledge SET \
            title = COALESCE(?3, title), \
            url = COALESCE(?4, url), \
            summary = COALESCE(?5, summary), \
            tags = COALESCE(?6, tags), \
            site_name = COALESCE(?7, site_name), \
            updated_at = ?8 \
         WHERE id = ?1 AND user_id = ?2 AND deleted_at IS NULL",
        params![
            id,
            user_id,
            input.title,
            input.url,
            input.summary,
            tags,
            input.site_name,
            now,
        ],
    )?;
    if changed == 0 {
        return Ok(None);
    }
    get(conn, user_id, id)
}

pub fn delete(conn: &Connection, user_id: &str, id: &str) -> rusqlite::Result<bool> {
    let now = now_str();
    Ok(conn.execute(
        "UPDATE Knowledge SET deleted_at = ?3, updated_at = ?3 \
         WHERE id = ?1 AND user_id = ?2 AND deleted_at IS NULL",
        params![id, user_id, now],
    )? > 0)
}

// ── 知识库 hub：笔记 + 收藏链接 + 挂载文件 的统一视图 ─────────────────────

fn like_pattern(query: &str) -> String {
    format!(
        "%{}%",
        query
            .replace('\\', "\\\\")
            .replace('%', "\\%")
            .replace('_', "\\_")
    )
}

fn collapse_ws(s: &str, max: usize) -> String {
    let collapsed: String = s.split_whitespace().collect::<Vec<_>>().join(" ");
    let mut out: String = collapsed.chars().take(max).collect();
    if collapsed.chars().count() > max {
        out.push('…');
    }
    out
}

fn parse_tags(raw: &str) -> Vec<String> {
    serde_json::from_str::<Vec<String>>(raw).unwrap_or_default()
}

/// 知识库 hub：把「手写笔记」+「收藏链接」（+ 桌面的「挂载文件」）合成一个列表，
/// 按 `updated_at` 倒序。`query` 为空时返回最近条目；否则做全文匹配
/// （笔记：标题/正文；链接：标题/URL/摘要/标签；文件：标题/标签/正文）。
pub fn hub(
    conn: &Connection,
    user_id: &str,
    query: Option<&str>,
) -> rusqlite::Result<Vec<HubItem>> {
    let q = query.map(str::trim).filter(|s| !s.is_empty());
    let pattern = q.map(like_pattern);
    let mut items: Vec<HubItem> = Vec::new();

    // 1. 笔记
    {
        let sql = if pattern.is_some() {
            "SELECT id, title, substr(body, 1, 400), updated_at FROM \"Note\" \
             WHERE user_id = ?1 AND deleted_at IS NULL AND archived_at IS NULL \
               AND (title LIKE ?2 ESCAPE '\\' OR body LIKE ?2 ESCAPE '\\') \
             ORDER BY updated_at DESC LIMIT 200"
        } else {
            "SELECT id, title, substr(body, 1, 400), updated_at FROM \"Note\" \
             WHERE user_id = ?1 AND deleted_at IS NULL AND archived_at IS NULL \
             ORDER BY updated_at DESC LIMIT 200"
        };
        let rows: Vec<(String, String, String, String)> = if let Some(p) = &pattern {
            let mut stmt = conn.prepare(sql)?;
            let r = stmt
                .query_map(params![user_id, p], |r| {
                    Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?))
                })?
                .filter_map(|r| r.ok())
                .collect();
            r
        } else {
            let mut stmt = conn.prepare(sql)?;
            let r = stmt
                .query_map(params![user_id], |r| {
                    Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?))
                })?
                .filter_map(|r| r.ok())
                .collect();
            r
        };
        for (id, title, body, updated_at) in rows {
            let title = if title.trim().is_empty() {
                "(untitled)".to_string()
            } else {
                title
            };
            items.push(HubItem {
                kind: "note".to_string(),
                id,
                title,
                snippet: collapse_ws(&body, 160),
                url: None,
                tags: Vec::new(),
                subtitle: None,
                updated_at,
            });
        }
    }

    // 2. 收藏链接
    {
        let sql = if pattern.is_some() {
            "SELECT id, title, url, summary, tags, site_name, updated_at FROM Knowledge \
             WHERE user_id = ?1 AND deleted_at IS NULL \
               AND (title LIKE ?2 ESCAPE '\\' OR url LIKE ?2 ESCAPE '\\' \
                    OR summary LIKE ?2 ESCAPE '\\' OR tags LIKE ?2 ESCAPE '\\') \
             ORDER BY updated_at DESC LIMIT 200"
        } else {
            "SELECT id, title, url, summary, tags, site_name, updated_at FROM Knowledge \
             WHERE user_id = ?1 AND deleted_at IS NULL \
             ORDER BY updated_at DESC LIMIT 200"
        };
        let rows: Vec<(String, String, String, String, String, Option<String>, String)> =
            if let Some(p) = &pattern {
                let mut stmt = conn.prepare(sql)?;
                let r = stmt
                    .query_map(params![user_id, p], |r| {
                        Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5).ok(), r.get(6)?))
                    })?
                    .filter_map(|r| r.ok())
                    .collect();
                r
            } else {
                let mut stmt = conn.prepare(sql)?;
                let r = stmt
                    .query_map(params![user_id], |r| {
                        Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5).ok(), r.get(6)?))
                    })?
                    .filter_map(|r| r.ok())
                    .collect();
                r
            };
        for (id, title, url, summary, tags, site_name, updated_at) in rows {
            items.push(HubItem {
                kind: "link".to_string(),
                id,
                title,
                snippet: collapse_ws(&summary, 160),
                url: Some(url),
                tags: parse_tags(&tags),
                subtitle: site_name,
                updated_at,
            });
        }
    }

    // 3. 挂载文件（桌面专属；表可能还没建）
    {
        let _ = crate::business::mounted_files::ensure_tables(conn);
        let files = crate::business::mounted_files::list_indexed_with_content(conn, user_id)
            .unwrap_or_default();
        let needle = q.map(|s| s.to_lowercase());
        for (f, content) in files {
            if let Some(n) = &needle {
                let hit = f.title.to_lowercase().contains(n)
                    || f.tags.to_lowercase().contains(n)
                    || content.to_lowercase().contains(n);
                if !hit {
                    continue;
                }
            }
            let updated_at = chrono::DateTime::<chrono::Utc>::from_timestamp_millis(f.mtime_ms)
                .map(|d| d.format("%Y-%m-%dT%H:%M:%S%.3fZ").to_string())
                .unwrap_or_default();
            items.push(HubItem {
                kind: "file".to_string(),
                id: f.path.clone(),
                title: f.title.clone(),
                snippet: collapse_ws(&content, 160),
                url: None,
                tags: parse_tags(&f.tags),
                subtitle: Some(crate::business::mounted_files::relative_link_key(&f)),
                updated_at,
            });
        }
    }

    items.sort_by(|a, b| b.updated_at.cmp(&a.updated_at));
    items.truncate(200);
    Ok(items)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn db() -> Connection {
        let conn = Connection::open_in_memory().unwrap();
        conn.execute_batch(
            "CREATE TABLE Knowledge (
                id TEXT PRIMARY KEY, user_id TEXT NOT NULL, title TEXT NOT NULL,
                url TEXT NOT NULL, summary TEXT NOT NULL DEFAULT '', tags TEXT NOT NULL DEFAULT '[]',
                source TEXT NOT NULL DEFAULT 'manual', site_name TEXT, file_path TEXT,
                created_at TEXT NOT NULL, updated_at TEXT NOT NULL, deleted_at TEXT);",
        )
        .unwrap();
        conn
    }

    #[test]
    fn create_update_delete_round_trip() {
        let conn = db();
        let created = create(
            &conn,
            &CreateKnowledgeInput {
                user_id: "u".into(),
                title: "文章".into(),
                url: "https://example.com/a".into(),
                tags: vec!["AI".into(), "阅读".into()],
                ..Default::default()
            },
        )
        .unwrap();
        assert_eq!(created.tags, r#"["AI","阅读"]"#);
        let updated = update(
            &conn,
            "u",
            &created.id,
            &UpdateKnowledgeInput {
                user_id: "u".into(),
                id: created.id.clone(),
                title: Some("新标题".into()),
                tags: Some(vec!["改动".into()]),
                ..Default::default()
            },
        )
        .unwrap()
        .unwrap();
        assert_eq!(updated.title, "新标题");
        assert_eq!(updated.tags, r#"["改动"]"#);
        assert!(delete(&conn, "u", &created.id).unwrap());
        assert!(get(&conn, "u", &created.id).unwrap().is_none());
    }

    #[test]
    fn search_matches_title_and_tags() {
        let conn = db();
        create(
            &conn,
            &CreateKnowledgeInput {
                user_id: "u".into(),
                title: "深度文章".into(),
                url: "https://example.com/a".into(),
                tags: vec!["AI".into()],
                ..Default::default()
            },
        )
        .unwrap();
        let (by_title, _) = list(&conn, "u", None, Some("深度")).unwrap();
        assert_eq!(by_title.len(), 1);
        let (by_tag, _) = list(&conn, "u", None, Some("AI")).unwrap();
        assert_eq!(by_tag.len(), 1);
        let (none, _) = list(&conn, "u", None, Some("不存在")).unwrap();
        assert!(none.is_empty());
    }
}

#[cfg(test)]
mod hub_tests {
    use super::*;

    fn db() -> Connection {
        let conn = Connection::open_in_memory().unwrap();
        conn.execute_batch(
            "CREATE TABLE Knowledge (
                id TEXT PRIMARY KEY, user_id TEXT NOT NULL, title TEXT NOT NULL,
                url TEXT NOT NULL, summary TEXT NOT NULL DEFAULT '', tags TEXT NOT NULL DEFAULT '[]',
                source TEXT NOT NULL DEFAULT 'manual', site_name TEXT, file_path TEXT,
                created_at TEXT NOT NULL, updated_at TEXT NOT NULL, deleted_at TEXT);
             CREATE TABLE Note (
                id TEXT PRIMARY KEY, user_id TEXT NOT NULL, title TEXT NOT NULL,
                body TEXT NOT NULL DEFAULT '', archived_at TEXT, created_at TEXT NOT NULL,
                updated_at TEXT NOT NULL, deleted_at TEXT);
             CREATE TABLE MountedFolder (
                path TEXT PRIMARY KEY, user_id TEXT NOT NULL, added_at TEXT NOT NULL, last_scan_at TEXT);
             CREATE TABLE MountedFileIndex (
                path TEXT PRIMARY KEY, user_id TEXT NOT NULL, folder_path TEXT NOT NULL,
                title TEXT NOT NULL, tags TEXT NOT NULL DEFAULT '[]', mtime_ms INTEGER NOT NULL,
                size_bytes INTEGER NOT NULL, content_cache TEXT NOT NULL DEFAULT '',
                indexed_at TEXT NOT NULL, missing INTEGER NOT NULL DEFAULT 0);",
        )
        .unwrap();
        conn
    }

    #[test]
    fn hub_merges_notes_links_and_files_and_filters_by_query() {
        let conn = db();
        conn.execute(
            "INSERT INTO Note (id, user_id, title, body, created_at, updated_at) \
             VALUES ('n1', 'u', '手写笔记', '关于 Rust 的所有权', '2026-01-01T00:00:00.000Z', '2026-01-03T00:00:00.000Z')",
            [],
        ).unwrap();
        conn.execute(
            "INSERT INTO Knowledge (id, user_id, title, url, summary, tags, created_at, updated_at) \
             VALUES ('k1', 'u', '收藏文章', 'https://example.com/a', 'Rust 入门', '[\"Rust\"]', '2026-01-01T00:00:00.000Z', '2026-01-02T00:00:00.000Z')",
            [],
        ).unwrap();
        conn.execute(
            "INSERT INTO MountedFileIndex (path, user_id, folder_path, title, tags, mtime_ms, size_bytes, content_cache, indexed_at) \
             VALUES ('C:/vault/rust.md', 'u', 'C:/vault', 'Rust 备忘', '[]', 1767312000000, 10, '本地 Rust 文件', '2026-01-01T00:00:00.000Z')",
            [],
        ).unwrap();

        let all = hub(&conn, "u", None).unwrap();
        assert_eq!(all.len(), 3, "note + link + file");
        let kinds: Vec<&str> = all.iter().map(|i| i.kind.as_str()).collect();
        assert!(kinds.contains(&"note") && kinds.contains(&"link") && kinds.contains(&"file"));

        let rust = hub(&conn, "u", Some("rust")).unwrap();
        assert_eq!(rust.len(), 3, "query should match title/body/summary/content: {rust:?}");
        let only_note = hub(&conn, "u", Some("所有权")).unwrap();
        assert_eq!(only_note.len(), 1);
        assert_eq!(only_note[0].kind, "note");
    }
}