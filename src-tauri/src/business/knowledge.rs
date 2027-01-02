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
    "id, user_id, title, url, summary, tags, source, site_name, file_path, created_at, updated_at, deleted_at, supersedes_id, superseded_at";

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
        supersedes_id: row.get(12).ok(),
        superseded_at: row.get(13).ok(),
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
         (id, user_id, title, url, summary, tags, source, site_name, created_at, updated_at, supersedes_id) \
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?9, ?10)",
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
            input.supersedes_id,
        ],
    )?;
    // Correction chain: the entry we just created replaces an older one.
    if let Some(old_id) = input.supersedes_id.as_deref() {
        if !old_id.is_empty() && old_id != id {
            conn.execute(
                "UPDATE Knowledge SET superseded_at = ?3, updated_at = ?3 \
                 WHERE id = ?1 AND user_id = ?2 AND deleted_at IS NULL",
                params![old_id, input.user_id, now],
            )?;
        }
    }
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
            supersedes_id = COALESCE(?9, supersedes_id), \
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
            input.supersedes_id,
        ],
    )?;
    if changed == 0 {
        return Ok(None);
    }
    if let Some(old_id) = input.supersedes_id.as_deref() {
        if !old_id.is_empty() && old_id != id {
            conn.execute(
                "UPDATE Knowledge SET superseded_at = ?3, updated_at = ?3 \
                 WHERE id = ?1 AND user_id = ?2 AND deleted_at IS NULL",
                params![old_id, user_id, now],
            )?;
        }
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

/// 知识库 hub：把「手写笔记」+「收藏链接」（+ 桌面的「挂载文件」）合成一个列表。
///
/// `query` 为空：按 `updated_at` 倒序返回最近条目。
/// `query` 非空：两路检索 —— LIKE（子串，命中两字等短词）+ FTS5 trigram
/// （3 字以上，长词更准），两路用 RRF 融合（见 `business::hybrid`）。
pub fn hub(
    conn: &Connection,
    user_id: &str,
    query: Option<&str>,
    kind: Option<&str>,
    limit: i64,
    offset: i64,
) -> rusqlite::Result<Vec<HubItem>> {
    let q = query.map(str::trim).filter(|s| !s.is_empty());
    let kind = kind.map(str::trim).filter(|k| matches!(*k, "note" | "link" | "file"));
    let limit = limit.clamp(1, 500) as usize;
    let offset = offset.max(0) as usize;

    // 1. 笔记（取最近 200 条，过滤在内存里做，方便与 FTS 的词序差异对齐）
    let notes: Vec<(String, String, String, String, Option<String>, Option<String>)> = {
        let mut stmt = conn.prepare(
            "SELECT id, title, substr(body, 1, 400), updated_at, supersedes_id, superseded_at \
             FROM \"Note\" WHERE user_id = ?1 AND deleted_at IS NULL AND archived_at IS NULL \
             ORDER BY updated_at DESC LIMIT 200",
        )?;
        let rows = stmt
            .query_map(params![user_id], |r| {
                Ok((
                    r.get(0)?,
                    r.get(1)?,
                    r.get(2)?,
                    r.get(3)?,
                    r.get::<_, Option<String>>(4).ok().flatten(),
                    r.get::<_, Option<String>>(5).ok().flatten(),
                ))
            })?
            .filter_map(|r| r.ok())
            .collect();
        rows
    };

    // 2. 收藏链接
    let links: Vec<(
        String,
        String,
        String,
        String,
        String,
        Option<String>,
        String,
        Option<String>,
        Option<String>,
    )> = {
        let mut stmt = conn.prepare(
            "SELECT id, title, url, summary, tags, site_name, updated_at, supersedes_id, superseded_at \
             FROM Knowledge WHERE user_id = ?1 AND deleted_at IS NULL \
             ORDER BY updated_at DESC LIMIT 200",
        )?;
        let rows = stmt
            .query_map(params![user_id], |r| {
                Ok((
                    r.get(0)?,
                    r.get(1)?,
                    r.get(2)?,
                    r.get(3)?,
                    r.get(4)?,
                    r.get::<_, Option<String>>(5).ok().flatten(),
                    r.get(6)?,
                    r.get::<_, Option<String>>(7).ok().flatten(),
                    r.get::<_, Option<String>>(8).ok().flatten(),
                ))
            })?
            .filter_map(|r| r.ok())
            .collect();
        rows
    };

    // 3. 挂载文件（桌面专属；表可能还没建）
    //
    // 只取元数据，不读 content_cache —— 挂载库动辄几千个文件，之前这里把每篇
    // 正文都拉进内存（再小写化做匹配），打开知识库时要读几十 MB，这就是
    // 「打开文件会卡」的来源。正文匹配放到下面按需走 SQL LIKE / FTS 臂。
    let _ = crate::business::mounted_files::ensure_tables(conn);
    let files = crate::business::mounted_files::list_indexed(conn, user_id).unwrap_or_default();

    let mut all: Vec<HubItem> = Vec::new();
    let mut note_text: Vec<(String, String)> = Vec::new();
    let mut link_text: Vec<(String, String)> = Vec::new();

    for (id, title, body, updated_at, supersedes_id, superseded_at) in notes {
        let title = if title.trim().is_empty() {
            "(untitled)".to_string()
        } else {
            title
        };
        note_text.push((id.clone(), format!("{title} {body}").to_lowercase()));
        all.push(HubItem {
            kind: "note".to_string(),
            id,
            title,
            snippet: collapse_ws(&body, 160),
            url: None,
            tags: Vec::new(),
            subtitle: None,
            updated_at,
            superseded_at,
            supersedes_id,
        });
    }
    for (id, title, url, summary, tags, site_name, updated_at, supersedes_id, superseded_at) in links {
        link_text.push((
            id.clone(),
            format!("{title} {url} {summary} {tags}").to_lowercase(),
        ));
        all.push(HubItem {
            kind: "link".to_string(),
            id,
            title,
            snippet: collapse_ws(&summary, 160),
            url: Some(url),
            tags: parse_tags(&tags),
            subtitle: site_name,
            updated_at,
            superseded_at,
            supersedes_id,
        });
    }
    for f in files {
        let updated_at = chrono::DateTime::<chrono::Utc>::from_timestamp_millis(f.mtime_ms)
            .map(|d| d.format("%Y-%m-%dT%H:%M:%S%.3fZ").to_string())
            .unwrap_or_default();
        all.push(HubItem {
            kind: "file".to_string(),
            id: f.path.clone(),
            title: f.title.clone(),
            // 正文不预读；只有搜索命中时才值得看摘要。
            snippet: String::new(),
            url: None,
            tags: parse_tags(&f.tags),
            subtitle: Some(crate::business::mounted_files::relative_link_key(&f)),
            updated_at,
            superseded_at: None,
            supersedes_id: None,
        });
    }

    // 分类 tab（只看笔记 / 只看链接 / 只看文件）：先把全集裁到这一类，
    // 后面的融合与分页都只在这类里算。
    if let Some(k) = kind {
        all.retain(|it| it.kind == k);
    }

    if let Some(q) = q {
        let needle = q.to_lowercase();
        let like_notes: Vec<String> = note_text
            .iter()
            .filter(|(_, t)| t.contains(&needle))
            .map(|(id, _)| id.clone())
            .collect();
        let like_links: Vec<String> = link_text
            .iter()
            .filter(|(_, t)| t.contains(&needle))
            .map(|(id, _)| id.clone())
            .collect();
        // SQL LIKE over title/tags/content_cache — no content loaded into Rust.
        let like_files: Vec<String> =
            crate::business::mounted_files::search_indexed(conn, user_id, q)
                .unwrap_or_default()
                .into_iter()
                .map(|f| f.path)
                .collect();

        // FTS5 trigram arm (3+ chars only; unavailable on exotic SQLite builds)
        let mut fts_notes: Vec<String> = Vec::new();
        let mut fts_links: Vec<String> = Vec::new();
        let mut fts_files: Vec<String> = Vec::new();
        if crate::business::fts::ensure_index(conn) {
            if let Some(expr) = crate::business::fts::match_expression(q) {
                fts_notes = crate::business::fts::resolve_ids(
                    conn,
                    crate::business::fts::NOTE_INDEX,
                    &crate::business::fts::search_ids(
                        conn,
                        crate::business::fts::NOTE_INDEX,
                        user_id,
                        &expr,
                        200,
                    ),
                );
                fts_links = crate::business::fts::resolve_ids(
                    conn,
                    crate::business::fts::KNOWLEDGE_INDEX,
                    &crate::business::fts::search_ids(
                        conn,
                        crate::business::fts::KNOWLEDGE_INDEX,
                        user_id,
                        &expr,
                        200,
                    ),
                );
                fts_files = crate::business::fts::resolve_ids(
                    conn,
                    crate::business::fts::MOUNTED_INDEX,
                    &crate::business::fts::search_ids(
                        conn,
                        crate::business::fts::MOUNTED_INDEX,
                        user_id,
                        &expr,
                        200,
                    ),
                );
            }
        }

        // RRF fusion with source-trust weights: 手写笔记 > 本地文件 > 收藏链接
        let fused = crate::business::hybrid::fuse_weighted(
            &[
                (&like_notes, 1.0),
                (&fts_notes, 1.4),
                (&like_links, 0.85),
                (&fts_links, 1.35),
                (&like_files, 1.0),
                (&fts_files, 1.4),
            ],
            crate::business::hybrid::RRF_K,
        );
        let mut by_id: std::collections::HashMap<String, HubItem> =
            all.into_iter().map(|it| (it.id.clone(), it)).collect();
        let mut out = Vec::new();
        for id in fused {
            if let Some(it) = by_id.remove(&id) {
                out.push(it);
            }
        }
        return Ok(out.into_iter().skip(offset).take(limit).collect());
    }

    all.sort_by(|a, b| b.updated_at.cmp(&a.updated_at));
    Ok(all.into_iter().skip(offset).take(limit).collect())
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
                created_at TEXT NOT NULL, updated_at TEXT NOT NULL, deleted_at TEXT,
                supersedes_id TEXT, superseded_at TEXT);",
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
                created_at TEXT NOT NULL, updated_at TEXT NOT NULL, deleted_at TEXT,
                supersedes_id TEXT, superseded_at TEXT);
             CREATE TABLE Note (
                id TEXT PRIMARY KEY, user_id TEXT NOT NULL, title TEXT NOT NULL,
                body TEXT NOT NULL DEFAULT '', archived_at TEXT, created_at TEXT NOT NULL,
                updated_at TEXT NOT NULL, deleted_at TEXT, supersedes_id TEXT, superseded_at TEXT);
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

        let all = hub(&conn, "u", None, None, 200, 0).unwrap();
        assert_eq!(all.len(), 3, "note + link + file");
        let kinds: Vec<&str> = all.iter().map(|i| i.kind.as_str()).collect();
        assert!(kinds.contains(&"note") && kinds.contains(&"link") && kinds.contains(&"file"));

        let rust = hub(&conn, "u", Some("rust"), None, 200, 0).unwrap();
        assert_eq!(rust.len(), 3, "query should match title/body/summary/content: {rust:?}");
        let only_note = hub(&conn, "u", Some("所有权"), None, 200, 0).unwrap();
        assert_eq!(only_note.len(), 1);
        assert_eq!(only_note[0].kind, "note");
    }

    #[test]
    fn hub_paginates_and_filters_by_kind() {
        let conn = db();
        for i in 1..=3 {
            conn.execute(
                "INSERT INTO Note (id, user_id, title, body, created_at, updated_at) \
                 VALUES (?1, 'u', ?2, 'body', '2026-01-01T00:00:00.000Z', ?3)",
                rusqlite::params![
                    format!("n{i}"),
                    format!("note {i}"),
                    format!("2026-01-0{i}T00:00:00.000Z")
                ],
            )
            .unwrap();
        }
        conn.execute(
            "INSERT INTO Knowledge (id, user_id, title, url, summary, tags, created_at, updated_at) \
             VALUES ('k1', 'u', 'link', 'https://e.example', '', '[]', '2026-01-05T00:00:00.000Z', '2026-01-05T00:00:00.000Z')",
            [],
        )
        .unwrap();

        // Page 1: newest first (link, then note 3, note 2, note 1) — 2 per page.
        let page1 = hub(&conn, "u", None, None, 2, 0).unwrap();
        assert_eq!(page1.len(), 2);
        assert_eq!(page1[0].id, "k1");
        assert_eq!(page1[1].id, "n3");

        let page2 = hub(&conn, "u", None, None, 2, 2).unwrap();
        assert_eq!(page2.len(), 2);
        assert_eq!(page2[0].id, "n2");
        assert_eq!(page2[1].id, "n1");

        let page3 = hub(&conn, "u", None, None, 2, 4).unwrap();
        assert!(page3.is_empty());

        // kind filter: notes only / links only / files only.
        let notes_only = hub(&conn, "u", None, Some("note"), 50, 0).unwrap();
        assert_eq!(notes_only.len(), 3);
        assert!(notes_only.iter().all(|i| i.kind == "note"));

        let links_only = hub(&conn, "u", None, Some("link"), 50, 0).unwrap();
        assert_eq!(links_only.len(), 1);
        assert!(files_only_empty(&hub(&conn, "u", None, Some("file"), 50, 0).unwrap()));
    }

    fn files_only_empty(items: &[HubItem]) -> bool {
        items.iter().all(|i| i.kind == "file")
    }
}

#[cfg(test)]
mod supersede_tests {
    use super::*;

    fn db() -> Connection {
        let conn = Connection::open_in_memory().unwrap();
        conn.execute_batch(
            "CREATE TABLE Knowledge (
                id TEXT PRIMARY KEY, user_id TEXT NOT NULL, title TEXT NOT NULL,
                url TEXT NOT NULL, summary TEXT NOT NULL DEFAULT '', tags TEXT NOT NULL DEFAULT '[]',
                source TEXT NOT NULL DEFAULT 'manual', site_name TEXT, file_path TEXT,
                created_at TEXT NOT NULL, updated_at TEXT NOT NULL, deleted_at TEXT,
                supersedes_id TEXT, superseded_at TEXT);",
        )
        .unwrap();
        conn
    }

    #[test]
    fn create_with_supersedes_id_marks_old_entry_superseded() {
        let conn = db();
        let old = create(
            &conn,
            &CreateKnowledgeInput {
                user_id: "u".into(),
                title: "旧结论".into(),
                url: "https://example.com/price".into(),
                ..Default::default()
            },
        )
        .unwrap();
        let new = create(
            &conn,
            &CreateKnowledgeInput {
                user_id: "u".into(),
                title: "新结论".into(),
                url: "https://example.com/price".into(),
                supersedes_id: Some(old.id.clone()),
                ..Default::default()
            },
        )
        .unwrap();
        let old_after = get(&conn, "u", &old.id).unwrap().unwrap();
        assert!(old_after.superseded_at.is_some(), "old entry must be marked outdated");
        assert_eq!(new.supersedes_id.as_deref(), Some(old.id.as_str()));

        // Self-supersede must be ignored, not loop.
        let self_ref = create(
            &conn,
            &CreateKnowledgeInput {
                user_id: "u".into(),
                title: "自引用".into(),
                url: "https://example.com/x".into(),
                supersedes_id: Some("self".into()),
                ..Default::default()
            },
        )
        .unwrap();
        assert_eq!(self_ref.supersedes_id.as_deref(), Some("self"));
    }
}