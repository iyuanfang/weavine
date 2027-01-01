//! FTS5 keyword arm for hybrid retrieval.
//!
//! Why this exists: the plain `LIKE '%q%'` arm is exact-substring only, and
//! PostgreSQL's default parser treats a whole Chinese sentence as ONE token
//! (no word boundaries), so `tsvector`/`tsquery` are useless for CJK. SQLite's
//! FTS5 **trigram** tokenizer is character-based, so it does work for Chinese —
//! but only for needles of 3 characters or more.
//!
//! Everything here is best-effort: if the bundled SQLite lacks FTS5 trigram
//! (or the tables cannot be created), `ensure_index` returns `false` and the
//! retrieval layer simply runs with the LIKE arm only.

use rusqlite::{Connection, OptionalExtension};

/// (fts table, create SQL, backing table, backing columns, user-scope SQL)
struct FtsSpec {
    name: &'static str,
    create_sql: &'static str,
    match_cols: &'static str,
    /// Join back to the real table for the `user_id`/`deleted_at` filters.
    base_table: &'static str,
    filter: &'static str,
}

const SPECS: &[FtsSpec] = &[
    FtsSpec {
        name: "NoteFts",
        create_sql: "CREATE VIRTUAL TABLE IF NOT EXISTS NoteFts USING fts5(\
            title, body, content='Note', content_rowid='rowid', tokenize='trigram')",
        match_cols: "title, body",
        base_table: "Note",
        filter: "user_id = ?2 AND deleted_at IS NULL AND archived_at IS NULL",
    },
    FtsSpec {
        name: "KnowledgeFts",
        create_sql: "CREATE VIRTUAL TABLE IF NOT EXISTS KnowledgeFts USING fts5(\
            title, url, summary, tags, content='Knowledge', content_rowid='rowid', tokenize='trigram')",
        match_cols: "title, url, summary, tags",
        base_table: "Knowledge",
        filter: "user_id = ?2 AND deleted_at IS NULL",
    },
    FtsSpec {
        name: "MountedFileIndexFts",
        create_sql: "CREATE VIRTUAL TABLE IF NOT EXISTS MountedFileIndexFts USING fts5(\
            title, tags, content_cache, content='MountedFileIndex', content_rowid='rowid', tokenize='trigram')",
        match_cols: "title, tags, content_cache",
        base_table: "MountedFileIndex",
        filter: "user_id = ?2 AND missing = 0",
    },
];

const TRIGGERS: &[&str] = &[
    "CREATE TRIGGER IF NOT EXISTS NoteFts_ai AFTER INSERT ON \"Note\" BEGIN \
       INSERT INTO NoteFts(rowid, title, body) VALUES (new.rowid, new.title, new.body); END",
    "CREATE TRIGGER IF NOT EXISTS NoteFts_ad AFTER DELETE ON \"Note\" BEGIN \
       INSERT INTO NoteFts(NoteFts, rowid, title, body) VALUES ('delete', old.rowid, old.title, old.body); END",
    "CREATE TRIGGER IF NOT EXISTS NoteFts_au AFTER UPDATE ON \"Note\" BEGIN \
       INSERT INTO NoteFts(NoteFts, rowid, title, body) VALUES ('delete', old.rowid, old.title, old.body); \
       INSERT INTO NoteFts(rowid, title, body) VALUES (new.rowid, new.title, new.body); END",
    "CREATE TRIGGER IF NOT EXISTS KnowledgeFts_ai AFTER INSERT ON \"Knowledge\" BEGIN \
       INSERT INTO KnowledgeFts(rowid, title, url, summary, tags) \
       VALUES (new.rowid, new.title, new.url, new.summary, new.tags); END",
    "CREATE TRIGGER IF NOT EXISTS KnowledgeFts_ad AFTER DELETE ON \"Knowledge\" BEGIN \
       INSERT INTO KnowledgeFts(KnowledgeFts, rowid, title, url, summary, tags) \
       VALUES ('delete', old.rowid, old.title, old.url, old.summary, old.tags); END",
    "CREATE TRIGGER IF NOT EXISTS KnowledgeFts_au AFTER UPDATE ON \"Knowledge\" BEGIN \
       INSERT INTO KnowledgeFts(KnowledgeFts, rowid, title, url, summary, tags) \
       VALUES ('delete', old.rowid, old.title, old.url, old.summary, old.tags); \
       INSERT INTO KnowledgeFts(rowid, title, url, summary, tags) \
       VALUES (new.rowid, new.title, new.url, new.summary, new.tags); END",
    "CREATE TRIGGER IF NOT EXISTS MountedFileIndexFts_ai AFTER INSERT ON \"MountedFileIndex\" BEGIN \
       INSERT INTO MountedFileIndexFts(rowid, title, tags, content_cache) \
       VALUES (new.rowid, new.title, new.tags, new.content_cache); END",
    "CREATE TRIGGER IF NOT EXISTS MountedFileIndexFts_ad AFTER DELETE ON \"MountedFileIndex\" BEGIN \
       INSERT INTO MountedFileIndexFts(MountedFileIndexFts, rowid, title, tags, content_cache) \
       VALUES ('delete', old.rowid, old.title, old.tags, old.content_cache); END",
    "CREATE TRIGGER IF NOT EXISTS MountedFileIndexFts_au AFTER UPDATE ON \"MountedFileIndex\" BEGIN \
       INSERT INTO MountedFileIndexFts(MountedFileIndexFts, rowid, title, tags, content_cache) \
       VALUES ('delete', old.rowid, old.title, old.tags, old.content_cache); \
       INSERT INTO MountedFileIndexFts(rowid, title, tags, content_cache) \
       VALUES (new.rowid, new.title, new.tags, new.content_cache); END",
];

/// Create the FTS index + triggers if possible. Returns whether FTS is usable.
///
/// Never fails hard: a database without FTS (or without the trigram tokenizer)
/// simply keeps the LIKE arm.
pub fn ensure_index(conn: &Connection) -> bool {
    for (name, create_sql) in [("NoteFts", 0usize), ("KnowledgeFts", 1), ("MountedFileIndexFts", 2)] {
        let spec = &SPECS[create_sql];
        let existed: Option<String> = conn
            .query_row(
                "SELECT name FROM sqlite_master WHERE type='table' AND name=?1",
                rusqlite::params![name],
                |r| r.get(0),
            )
            .optional()
            .ok()
            .flatten();
        if existed.is_none() {
            if conn.execute(spec.create_sql, []).is_err() {
                return false;
            }
            // External-content table just created: backfill rows that were
            // written before the index existed.
            let _ = conn.execute(&format!("INSERT INTO {name}({name}) VALUES ('rebuild')"), []);
        }
    }
    for stmt in TRIGGERS {
        if conn.execute(stmt, []).is_err() {
            return false;
        }
    }
    true
}

/// Whether FTS indexes are present (cheap; no schema mutation).
pub fn fts_available(conn: &Connection) -> bool {
    conn.query_row(
        "SELECT COUNT(*) FROM sqlite_master WHERE type='table' AND name IN \
         ('NoteFts','KnowledgeFts','MountedFileIndexFts')",
        [],
        |r| r.get::<_, i64>(0),
    )
    .map(|n| n == 3)
    .unwrap_or(false)
}

/// Quote a user query for an FTS5 MATCH expression.
///
/// Trigram matching needs 3+ character needles; shorter ones raise a tokenizer
/// error, so the caller skips the FTS arm for them.
pub fn match_expression(query: &str) -> Option<String> {
    let cleaned = query
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    if cleaned.chars().count() < 3 {
        return None;
    }
    Some(format!("\"{}\"", cleaned.replace('"', "\"\"")))
}

/// Run the FTS arm for one index table → row ids of the backing table, best
/// ranked first (bm25; lower is better).
pub fn search_ids(conn: &Connection, spec_index: usize, user_id: &str, match_expr: &str, limit: i64) -> Vec<i64> {
    let spec = &SPECS[spec_index];
    let sql = format!(
        "SELECT f.rowid \
         FROM {} f JOIN \"{}\" b ON b.rowid = f.rowid \
         WHERE {} MATCH ?1 AND b.{} \
         ORDER BY bm25({}) LIMIT ?3",
        spec.name, spec.base_table, spec.name, spec.filter, spec.name
    );
    let mut stmt = match conn.prepare(&sql) {
        Ok(s) => s,
        Err(_) => return Vec::new(),
    };
    let rows = stmt
        .query_map(rusqlite::params![match_expr, user_id, limit], |r| r.get::<_, i64>(0))
        .map(|r| r.filter_map(Result::ok).collect())
        .unwrap_or_default();
    rows
}

/// Resolve FTS row ids back to the domain ids (notes/knowledge) or paths
/// (mounted files), preserving the FTS rank order.
pub fn resolve_ids(conn: &Connection, spec_index: usize, rowids: &[i64]) -> Vec<String> {
    let spec = &SPECS[spec_index];
    let id_col = match spec_index {
        2 => "path",
        _ => "id",
    };
    let mut out = Vec::new();
    for rowid in rowids {
        let found: Option<String> = conn
            .query_row(
                &format!("SELECT {} FROM \"{}\" WHERE rowid = ?1", id_col, spec.base_table),
                rusqlite::params![rowid],
                |r| r.get(0),
            )
            .optional()
            .ok()
            .flatten();
        if let Some(id) = found {
            out.push(id);
        }
    }
    out
}

/// Index spec indices, named for callers.
pub const NOTE_INDEX: usize = 0;
pub const KNOWLEDGE_INDEX: usize = 1;
pub const MOUNTED_INDEX: usize = 2;

/// Expose the match column list for tests/diagnostics.
pub fn match_cols(spec_index: usize) -> &'static str {
    SPECS[spec_index].match_cols
}

#[cfg(test)]
mod tests {
    use super::*;

    fn db() -> Connection {
        let conn = Connection::open_in_memory().unwrap();
        conn.execute_batch(
            "CREATE TABLE Note (
                id TEXT PRIMARY KEY, user_id TEXT NOT NULL, title TEXT NOT NULL,
                body TEXT NOT NULL DEFAULT '', archived_at TEXT, created_at TEXT NOT NULL,
                updated_at TEXT NOT NULL, deleted_at TEXT, supersedes_id TEXT, superseded_at TEXT);
             CREATE TABLE Knowledge (
                id TEXT PRIMARY KEY, user_id TEXT NOT NULL, title TEXT NOT NULL,
                url TEXT NOT NULL, summary TEXT NOT NULL DEFAULT '', tags TEXT NOT NULL DEFAULT '[]',
                source TEXT NOT NULL DEFAULT 'manual', site_name TEXT, file_path TEXT,
                created_at TEXT NOT NULL, updated_at TEXT NOT NULL, deleted_at TEXT,
                supersedes_id TEXT, superseded_at TEXT);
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
    fn trigram_fts_matches_chinese_needles_of_three_or_more() {
        let conn = db();
        assert!(ensure_index(&conn), "bundled sqlite must have FTS5 trigram");
        conn.execute(
            "INSERT INTO Note (id, user_id, title, body, created_at, updated_at) \
             VALUES ('n1', 'u', '读书笔记', '关于知识管理的实践与思考', '2026-01-01', '2026-01-01')",
            [],
        )
        .unwrap();
        let expr = match_expression("知识管理").unwrap();
        let ids = search_ids(&conn, NOTE_INDEX, "u", &expr, 10);
        assert_eq!(ids.len(), 1);
        let resolved = resolve_ids(&conn, NOTE_INDEX, &ids);
        assert_eq!(resolved, vec!["n1".to_string()]);

        // 2-char needles are below the trigram floor → LIKE arm handles them.
        assert!(match_expression("知识").is_none());
    }

    #[test]
    fn fts_index_tracks_updates_and_deletes() {
        let conn = db();
        assert!(ensure_index(&conn));
        conn.execute(
            "INSERT INTO Knowledge (id, user_id, title, url, summary, created_at, updated_at) \
             VALUES ('k1', 'u', 'AI agent 记忆机制', 'https://e.example/a', '关于记忆更新', '2026-01-01', '2026-01-01')",
            [],
        )
        .unwrap();
        let expr = match_expression("记忆机制").unwrap();
        assert_eq!(resolve_ids(&conn, KNOWLEDGE_INDEX, &search_ids(&conn, KNOWLEDGE_INDEX, "u", &expr, 10)), vec!["k1"]);
        conn.execute("UPDATE Knowledge SET title='无关标题' WHERE id='k1'", []).unwrap();
        assert!(search_ids(&conn, KNOWLEDGE_INDEX, "u", &match_expression("记忆机制").unwrap(), 10).is_empty());
        conn.execute("DELETE FROM Knowledge WHERE id='k1'", []).unwrap();
    }

    #[test]
    fn fts_scopes_by_user() {
        let conn = db();
        assert!(ensure_index(&conn));
        conn.execute(
            "INSERT INTO Note (id, user_id, title, body, created_at, updated_at) \
             VALUES ('other', 'other-user', '秘密笔记', '这段内容只属于别人', '2026-01-01', '2026-01-01')",
            [],
        )
        .unwrap();
        let expr = match_expression("秘密笔记").unwrap();
        assert!(search_ids(&conn, NOTE_INDEX, "u", &expr, 10).is_empty());
    }
}