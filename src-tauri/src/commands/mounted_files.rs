//! 挂载外部文件夹索引（桌面专属）— 文件不动位置，织遇只建索引。
//! 见 business/mounted_files.rs 头注释与 docs/design/ 挂载索引设计。

use crate::business;
use crate::db::Database;
use crate::models::*;
use tauri::State;

#[derive(serde::Deserialize)]
pub struct MountFolderInput {
    pub user_id: String,
    pub path: String,
}

#[tauri::command]
pub fn mount_folder(db: State<Database>, input: MountFolderInput) -> Result<usize, String> {
    let conn = db.conn.lock().map_err(|e| e.to_string())?;
    business::mounted_files::mount_folder(&conn, &input.user_id, std::path::Path::new(&input.path))
}

#[derive(serde::Deserialize)]
pub struct UnmountFolderInput {
    pub user_id: String,
    pub path: String,
}

#[tauri::command]
pub fn unmount_folder(db: State<Database>, input: UnmountFolderInput) -> Result<usize, String> {
    let conn = db.conn.lock().map_err(|e| e.to_string())?;
    business::mounted_files::unmount_folder(&conn, &input.user_id, &input.path)
}

// `user_id` is a snake_case JS arg key (`{ user_id }`); Tauri 2 defaults to
// camelCase (`userId`) unless `rename_all = "snake_case"` is declared — see
// AGENTS.md "Tauri command naming". Without this the desktop build fails at
// runtime with `invalid args userId ... missing required key userId`.
#[tauri::command(rename_all = "snake_case")]
pub fn list_mounted_folders(
    db: State<Database>,
    user_id: String,
) -> Result<Vec<MountedFolderInfo>, String> {
    let conn = db.conn.lock().map_err(|e| e.to_string())?;
    business::mounted_files::list_folders(&conn, &user_id).map_err(|e| e.to_string())
}

#[tauri::command(rename_all = "snake_case")]
pub fn rescan_mounted_folders(db: State<Database>, user_id: String) -> Result<usize, String> {
    let conn = db.conn.lock().map_err(|e| e.to_string())?;
    business::mounted_files::rescan_all(&conn, &user_id)
}

#[derive(serde::Deserialize)]
pub struct SearchIndexedInput {
    pub user_id: String,
    pub query: String,
    #[serde(default)]
    pub limit: Option<i64>,
    #[serde(default)]
    pub offset: Option<i64>,
}

#[tauri::command]
pub fn search_indexed_files(
    db: State<Database>,
    input: SearchIndexedInput,
) -> Result<Vec<IndexedFile>, String> {
    let conn = db.conn.lock().map_err(|e| e.to_string())?;
    business::mounted_files::search_indexed_page(
        &conn,
        &input.user_id,
        &input.query,
        input.limit.unwrap_or(200),
        input.offset.unwrap_or(0),
    )
    .map_err(|e| e.to_string())
}

/// 把 `[[file:标题]]` / `[[路径/带斜杠]]` 解析成具体的挂载文件。
#[tauri::command]
pub fn resolve_mounted_link(
    db: State<Database>,
    input: ResolveMountedLinkInput,
) -> Result<Option<IndexedFile>, String> {
    let conn = db.conn.lock().map_err(|e| e.to_string())?;
    business::mounted_files::resolve_link(&conn, &input.user_id, &input.text)
}

/// 反向链接：哪些笔记引用了这个挂载文件。
#[tauri::command]
pub fn mounted_file_backlinks(
    db: State<Database>,
    input: MountedFileBacklinksInput,
) -> Result<Vec<NoteBacklink>, String> {
    let conn = db.conn.lock().map_err(|e| e.to_string())?;
    business::mounted_files::backlinks(&conn, &input.user_id, &input.path)
}

#[derive(serde::Deserialize)]
pub struct ReadIndexedInput {
    pub user_id: String,
    pub path: String,
}

#[tauri::command]
pub fn read_indexed_file(db: State<Database>, input: ReadIndexedInput) -> Result<String, String> {
    let conn = db.conn.lock().map_err(|e| e.to_string())?;
    business::mounted_files::read_indexed(&conn, &input.user_id, &input.path)
}
