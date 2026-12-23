//! Local mounted-file index tools — direct access to the desktop SQLite
//! (`weavine.db`) through `weavine_lib::business::mounted_files`.
//!
//! Files are never moved or rewritten by these tools: they only query the
//! index (or refresh it via `mounted_rescan`). `mounted_read` reuses the
//! business layer's mounted-folder containment check to prevent path traversal.

use rusqlite::{Connection, OpenFlags, OptionalExtension};
use serde::Deserialize;
use weavine_lib::business::mounted_files as mf;

use crate::error::{McpError, McpResult};

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct MountedSearchInput {
    /// Substring matched against title, tags and cached body (case-insensitive).
    pub query: String,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct MountedReadInput {
    /// Absolute path returned by `mounted_search`; must be inside a mounted folder.
    pub path: String,
}

fn open_local_db(path: &str, write: bool) -> McpResult<Connection> {
    if !std::path::Path::new(path).is_file() {
        return Err(McpError::BadInput(format!("local db not found: {path}")));
    }
    let flags = if write {
        OpenFlags::SQLITE_OPEN_READ_WRITE
    } else {
        OpenFlags::SQLITE_OPEN_READ_ONLY
    };
    Connection::open_with_flags(path, flags)
        .map_err(|e| McpError::Internal(format!("open local db: {e}")))
}

/// Desktop DB is single-user; pick the user that owns the mounted folders.
fn local_user_id(conn: &Connection) -> McpResult<String> {
    let uid: Option<String> = conn
        .query_row("SELECT user_id FROM \"MountedFolder\" LIMIT 1", [], |r| r.get(0))
        .optional()
        .map_err(|e| {
            McpError::BadInput(format!(
                "mounted index not initialized; mount a folder in Weavine desktop first ({e})"
            ))
        })?;
    uid.ok_or_else(|| {
        McpError::BadInput(
            "no mounted folders found; mount a folder in Weavine desktop first".into(),
        )
    })
}

pub fn list_folders(local_db: &str) -> McpResult<serde_json::Value> {
    let conn = open_local_db(local_db, false)?;
    let uid = local_user_id(&conn)?;
    let folders = mf::list_folders(&conn, &uid).map_err(|e| McpError::Internal(e.to_string()))?;
    serde_json::to_value(folders).map_err(|e| McpError::Serde(e.to_string()))
}

pub fn search(local_db: &str, input: MountedSearchInput) -> McpResult<serde_json::Value> {
    let conn = open_local_db(local_db, false)?;
    let uid = local_user_id(&conn)?;
    let files = mf::search_indexed(&conn, &uid, &input.query)
        .map_err(|e| McpError::Internal(e.to_string()))?;
    serde_json::to_value(files).map_err(|e| McpError::Serde(e.to_string()))
}

pub fn read(local_db: &str, input: MountedReadInput) -> McpResult<serde_json::Value> {
    let conn = open_local_db(local_db, false)?;
    let uid = local_user_id(&conn)?;
    let content = mf::read_indexed(&conn, &uid, &input.path).map_err(McpError::BadInput)?;
    Ok(serde_json::json!({ "path": input.path, "content": content }))
}

pub fn rescan(local_db: &str) -> McpResult<serde_json::Value> {
    let conn = open_local_db(local_db, true)?;
    let uid = local_user_id(&conn)?;
    let indexed = mf::rescan_all(&conn, &uid).map_err(McpError::Internal)?;
    Ok(serde_json::json!({ "indexed": indexed }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU64, Ordering};

    static SEQ: AtomicU64 = AtomicU64::new(0);

    struct Fixture {
        dir: std::path::PathBuf,
        db_path: String,
        notes_dir: std::path::PathBuf,
    }

    impl Fixture {
        fn new() -> Self {
            let n = SEQ.fetch_add(1, Ordering::Relaxed);
            let dir = std::env::temp_dir().join(format!(
                "weavine-mcp-mounted-{}-{}",
                std::process::id(),
                n
            ));
            let notes_dir = dir.join("notes");
            std::fs::create_dir_all(&notes_dir).unwrap();
            std::fs::write(
                notes_dir.join("hello.md"),
                "---\ntitle: 你好世界\ntags: [财税, 报税]\n---\n\n正文包含发票内容。\n",
            )
            .unwrap();

            let db_path = dir.join("weavine.db");
            let conn = Connection::open(&db_path).unwrap();
            mf::ensure_tables(&conn).unwrap();
            mf::mount_folder(&conn, "local-user", &notes_dir).unwrap();
            drop(conn);

            Fixture {
                dir,
                db_path: db_path.to_string_lossy().to_string(),
                notes_dir,
            }
        }

        fn search(&self, query: &str) -> McpResult<serde_json::Value> {
            search(&self.db_path, MountedSearchInput { query: query.into() })
        }

        fn read(&self, path: &str) -> McpResult<serde_json::Value> {
            read(&self.db_path, MountedReadInput { path: path.into() })
        }
    }

    impl Drop for Fixture {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.dir);
        }
    }

    #[test]
    fn list_search_read_roundtrip() {
        let fx = Fixture::new();
        let folders = list_folders(&fx.db_path).unwrap();
        assert_eq!(folders[0]["file_count"], 1);

        let hits = fx.search("发票").unwrap();
        assert_eq!(hits.as_array().unwrap().len(), 1);
        let path = hits[0]["path"].as_str().unwrap().to_string();

        let body = fx.read(&path).unwrap();
        assert!(body["content"]
            .as_str()
            .unwrap()
            .contains("正文包含发票内容"));
    }

    #[test]
    fn search_matches_frontmatter_tag() {
        let fx = Fixture::new();
        let hits = fx.search("财税").unwrap();
        assert_eq!(hits.as_array().unwrap().len(), 1);
        assert_eq!(hits[0]["title"], "你好世界");
    }

    #[test]
    fn read_outside_mounted_folder_is_rejected() {
        let fx = Fixture::new();
        let secret = fx.dir.join("secret.md");
        std::fs::write(&secret, "top secret").unwrap();
        let err = fx
            .read(&secret.to_string_lossy())
            .expect_err("path outside mounted folder must fail");
        assert!(err.message().contains("不在已挂载的文件夹内"));
    }

    #[test]
    fn rescan_picks_up_new_file() {
        let fx = Fixture::new();
        assert_eq!(fx.search("增量").unwrap().as_array().unwrap().len(), 0);
        std::fs::write(fx.notes_dir.join("new.md"), "# 增量笔记\n").unwrap();
        let out = rescan(&fx.db_path).unwrap();
        assert_eq!(out["indexed"], 1);
        assert_eq!(fx.search("增量").unwrap().as_array().unwrap().len(), 1);
    }
}
