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
    // 只收集路径 + mtime + 大小；正文在 mtime 变化时才读（见下）。
    let mut found: Vec<(String, i64, i64)> = Vec::new();
    collect_md_files(path, 0, &mut found)?;

    let now = now_str();
    let mut indexed = 0usize;

    for (file_path, mtime_ms, size) in &found {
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
        // mtime 变了才读正文 —— 之前每次扫描都把整个库读一遍，挂在几千篇的
        // 库上就是几十 MB 的重复 IO，自动重扫因此没法做。
        let content = std::fs::read_to_string(file_path).unwrap_or_default();
        let (title, tags_json) = extract_meta(Path::new(file_path), &content);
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
    search_indexed_page(conn, user_id, query, 200, 0)
}

/// 分页版搜索（文件库列表的「下拉加载更多」用）。`query` 为空 = 按 mtime 倒序列出。
pub fn search_indexed_page(
    conn: &Connection,
    user_id: &str,
    query: &str,
    limit: i64,
    offset: i64,
) -> rusqlite::Result<Vec<IndexedFile>> {
    let like = format!("%{}%", query.trim());
    let limit = limit.clamp(1, 500);
    let offset = offset.max(0);
    let mut stmt = conn.prepare(
        "SELECT path, folder_path, title, tags, mtime_ms, size_bytes, missing \
         FROM MountedFileIndex \
         WHERE user_id = ?1 AND missing = 0 \
         AND (?2 = '%%' OR title LIKE ?2 OR tags LIKE ?2 OR content_cache LIKE ?2) \
         ORDER BY mtime_ms DESC LIMIT ?3 OFFSET ?4",
    )?;
    let rows = stmt.query_map(rusqlite::params![user_id, like, limit, offset], |row| {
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

// ── 双向链接（笔记 ↔ 挂载文件）─────────────────────────────────────────────

/// 索引里所有可用的文件（missing 的不参与）。
pub(crate) fn list_indexed(conn: &Connection, user_id: &str) -> rusqlite::Result<Vec<IndexedFile>> {
    let mut stmt = conn.prepare(
        "SELECT path, folder_path, title, tags, mtime_ms, size_bytes, missing \
         FROM MountedFileIndex WHERE user_id = ?1 AND missing = 0 ORDER BY mtime_ms DESC",
    )?;
    let rows = stmt.query_map(rusqlite::params![user_id], |row| {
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

/// 索引文件 + 正文缓存 —— 全局图谱要解析文件正文里的 `[[...]]`。
pub(crate) fn list_indexed_with_content(
    conn: &Connection,
    user_id: &str,
) -> rusqlite::Result<Vec<(IndexedFile, String)>> {
    let mut stmt = conn.prepare(
        "SELECT path, folder_path, title, tags, mtime_ms, size_bytes, missing, content_cache \
         FROM MountedFileIndex WHERE user_id = ?1 AND missing = 0 ORDER BY mtime_ms DESC",
    )?;
    let rows = stmt.query_map(rusqlite::params![user_id], |row| {
        Ok((
            IndexedFile {
                path: row.get(0)?,
                folder_path: row.get(1)?,
                title: row.get(2)?,
                tags: row.get(3)?,
                mtime_ms: row.get(4)?,
                size_bytes: row.get(5)?,
                missing: row.get::<_, i64>(6)? != 0,
            },
            row.get::<_, String>(7)?,
        ))
    })?;
    rows.collect()
}

/// 归一化链接文本：统一分隔符、去 `.md` 扩展名、去前导 `./` 和 `/`。
pub(crate) fn normalize_link_text(text: &str) -> String {
    let mut t = text.trim().replace('\\', "/");
    while let Some(rest) = t.strip_prefix("./") {
        t = rest.to_string();
    }
    t = t.trim_start_matches('/').to_string();
    if t.to_lowercase().ends_with(".md") {
        t.truncate(t.len() - 3);
    }
    t
}

/// 文件相对其挂载文件夹的路径（不含扩展名），如 `技术/AI/某文章`。
pub(crate) fn relative_link_key(file: &IndexedFile) -> String {
    let mut rel = file
        .path
        .strip_prefix(&file.folder_path)
        .unwrap_or(&file.path)
        .replace('\\', "/");
    rel = rel.trim_start_matches('/').to_string();
    if rel.to_lowercase().ends_with(".md") {
        rel.truncate(rel.len() - 3);
    }
    rel
}

/// 把一个链接文本解析成挂载文件：先按「相对路径」精确匹配，再按标题匹配。
///
/// 链接写法有两种：
///   - `[[file:某文章]]` —— 按标题或路径
///   - `[[技术/AI/某文章]]` —— 带路径分隔符的裸链接（Obsidian 习惯）
pub fn resolve_link(
    conn: &Connection,
    user_id: &str,
    text: &str,
) -> Result<Option<IndexedFile>, String> {
    let key = normalize_link_text(text);
    if key.is_empty() {
        return Ok(None);
    }
    let files = list_indexed(conn, user_id).map_err(|e| e.to_string())?;
    if let Some(f) = files
        .iter()
        .find(|f| relative_link_key(f).eq_ignore_ascii_case(&key))
    {
        return Ok(Some(f.clone()));
    }
    Ok(files
        .iter()
        .find(|f| f.title.eq_ignore_ascii_case(&key))
        .cloned())
}

/// 从正文里抽出所有 `[[...]]` 的目标：(kind, text)。kind 只有 `file` 会被当成
/// 文件目标；其余（contact:/note:/裸标题）留给笔记自己的解析逻辑。
fn extract_link_targets(body: &str) -> Vec<(Option<String>, String)> {
    let mut out = Vec::new();
    let mut cursor = 0usize;
    while let Some(rel) = body[cursor..].find("[[") {
        let start = cursor + rel;
        let Some(end_rel) = body[start + 2..].find("]]") else {
            break;
        };
        let end = start + 2 + end_rel;
        let inner = body[start + 2..end].trim().to_string();
        cursor = end + 2;
        if inner.is_empty() {
            continue;
        }
        match inner.split_once(':') {
            Some((kind, rest)) if !rest.trim().is_empty() => {
                let k = kind.trim().to_lowercase();
                if k == "file" {
                    out.push((Some(k), rest.trim().to_string()));
                }
            }
            _ => out.push((None, inner)),
        }
    }
    out
}

/// 这条链接是否指向 `target` 这个文件。
fn link_targets_file(kind: Option<&str>, text: &str, target: &IndexedFile) -> bool {
    let key = normalize_link_text(text);
    if key.is_empty() {
        return false;
    }
    match kind {
        Some("file") => {
            relative_link_key(target).eq_ignore_ascii_case(&key)
                || target.title.eq_ignore_ascii_case(&key)
        }
        None => {
            // 裸链接只有带路径分隔符时才当作文件链接 —— 否则会和笔记标题撞车。
            if !(text.contains('/') || text.contains('\\')) {
                return false;
            }
            relative_link_key(target).eq_ignore_ascii_case(&key)
        }
        _ => false,
    }
}

/// 反向链接：哪些笔记通过 `[[...]]` 指向了这个挂载文件。
///
/// 挂载文件不进同步，所以这里的链接关系是**按需算出来的**，不入库 —— 服务器
/// 上不会看到你本地磁盘的路径，笔记改动后也不会留下过期的关系。
pub fn backlinks(
    conn: &Connection,
    user_id: &str,
    path: &str,
) -> Result<Vec<NoteBacklink>, String> {
    let files = list_indexed(conn, user_id).map_err(|e| e.to_string())?;
    let Some(target) = files.iter().find(|f| f.path == path) else {
        return Ok(Vec::new());
    };
    let target = target.clone();

    let mut stmt = conn
        .prepare(
            "SELECT id, title, body, updated_at FROM Note \
             WHERE user_id = ?1 AND deleted_at IS NULL",
        )
        .map_err(|e| e.to_string())?;
    let rows = stmt
        .query_map(rusqlite::params![user_id], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, String>(2)?,
                row.get::<_, String>(3)?,
            ))
        })
        .map_err(|e| e.to_string())?;

    let mut out: Vec<NoteBacklink> = Vec::new();
    for row in rows.flatten() {
        let (note_id, note_title, body, updated_at) = row;
        let mut hit: Option<String> = None;
        for line in body.lines() {
            if !line.contains("[[") {
                continue;
            }
            for (kind, text) in extract_link_targets(line) {
                if link_targets_file(kind.as_deref(), &text, &target) {
                    hit = Some(line.trim().to_string());
                    break;
                }
            }
            if hit.is_some() {
                break;
            }
        }
        if let Some(snippet) = hit {
            out.push(NoteBacklink {
                note_id,
                note_title,
                snippet,
                updated_at,
            });
        }
    }
    Ok(out)
}

// ── 内部 ────────────────────────────────────────────────────────────────

fn collect_md_files(
    dir: &Path,
    depth: usize,
    out: &mut Vec<(String, i64, i64)>,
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
            // 正文不在这读：调用方只在 mtime 变化时才需要它。
            out.push((p.to_string_lossy().to_string(), mtime_ms, size));
        }
    }
    Ok(())
}

/// 最小 frontmatter 解析：`---` 块内的 title: / tags:（行内 [a, b] 或逗号列表）。
/// 无 frontmatter 时回退到首个 `# 标题`，再回退到文件名。
fn extract_meta(path: &Path, content: &str) -> (String, String) {    let mut title = String::new();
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

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "weavine-mounted-{tag}-{}-{:?}",
            std::process::id(),
            std::thread::current().id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn db_with_notes() -> Connection {
        let conn = Connection::open_in_memory().unwrap();
        ensure_tables(&conn).unwrap();
        conn.execute_batch(
            "CREATE TABLE Note (
                id TEXT PRIMARY KEY, user_id TEXT NOT NULL, title TEXT NOT NULL,
                body TEXT NOT NULL DEFAULT '', archived_at TEXT, created_at TEXT NOT NULL,
                updated_at TEXT NOT NULL, imported_from TEXT, imported_at TEXT, deleted_at TEXT);",
        )
        .unwrap();
        conn
    }

    fn insert_note(conn: &Connection, id: &str, title: &str, body: &str) {
        conn.execute(
            "INSERT INTO Note (id, user_id, title, body, created_at, updated_at) \
             VALUES (?1, 'u', ?2, ?3, '2026-01-01T00:00:00.000Z', '2026-01-01T00:00:00.000Z')",
            rusqlite::params![id, title, body],
        )
        .unwrap();
    }

    #[test]
    fn resolves_link_by_relative_path_and_by_title() {
        let dir = temp_dir("resolve");
        std::fs::create_dir_all(dir.join("技术/AI")).unwrap();
        std::fs::write(dir.join("技术/AI/某文章.md"), "# 某文章\n\n正文\n").unwrap();
        let conn = db_with_notes();
        mount_folder(&conn, "u", &dir).unwrap();

        let by_path = resolve_link(&conn, "u", "技术/AI/某文章").unwrap();
        assert!(by_path.is_some(), "相对路径应能解析到文件");
        let by_title = resolve_link(&conn, "u", "某文章").unwrap();
        assert!(by_title.is_some(), "标题应能解析到文件");
        assert!(resolve_link(&conn, "u", "不存在").unwrap().is_none());
    }

    #[test]
    fn backlinks_cover_file_links_and_path_links_only() {
        let dir = temp_dir("backlinks");
        std::fs::create_dir_all(dir.join("技术/AI")).unwrap();
        std::fs::write(dir.join("技术/AI/某文章.md"), "# 某文章\n\n正文\n").unwrap();
        let conn = db_with_notes();
        mount_folder(&conn, "u", &dir).unwrap();
        let file = resolve_link(&conn, "u", "技术/AI/某文章").unwrap().unwrap();

        insert_note(&conn, "n1", "显式 file 链接", "见 [[file:某文章]] 了解更多");
        insert_note(&conn, "n2", "路径裸链接", "见 [[技术/AI/某文章]] 了解更多");
        insert_note(&conn, "n3", "普通笔记链接", "见 [[某文章]] 了解更多");
        insert_note(&conn, "n4", "别的文件", "见 [[file:其他文章]] 了解更多");

        let links = backlinks(&conn, "u", &file.path).unwrap();
        let ids: Vec<&str> = links.iter().map(|l| l.note_id.as_str()).collect();
        assert_eq!(ids.len(), 2, "只应命中两条指向该文件的链接: {ids:?}");
        assert!(ids.contains(&"n1"));
        assert!(ids.contains(&"n2"));
    }
}

