use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::api;
use crate::error::{McpError, McpResult};
use crate::server::WeavineMcpServer;

/// The "knowledge hub" starter surface: search across notes + collected links
/// (+ mounted local files), read one item, write a note, or supersede an
/// outdated item with a correction.
///
/// Mirrors the pattern GBrain documents (search / query / get / put / correct)
/// rather than exposing every CRUD endpoint — a small surface keeps the token
/// budget per turn bounded.

#[derive(Debug, Serialize, Deserialize, JsonSchema, Default)]
#[schemars(description = "Search the personal knowledge base (notes, collected links, mounted files). Omit `query` to list the most recently updated items.")]
pub struct KnowledgeSearchInput {
    #[schemars(description = "Keyword or phrase. Chinese needs 3+ chars for trigram search; shorter needles still match as substrings. Omit to list recent items.")]
    #[serde(default)]
    pub query: Option<String>,
}

#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[schemars(description = "Read one knowledge-base item in full, with its source metadata for citation.")]
pub struct KnowledgeReadInput {
    #[schemars(description = "Item kind: \"note\" (written note), \"link\" (collected URL entry) or \"file\" (mounted local .md, desktop only).")]
    pub kind: String,
    #[schemars(description = "The `id` from a knowledge_search result: note UUID, knowledge UUID, or absolute path for kind=file.")]
    pub id: String,
}

#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[schemars(description = "Write a new note into the knowledge base. Pass `supersedes_id` to mark an older note as outdated and link the correction.")]
pub struct KnowledgeWriteInput {
    #[schemars(description = "Note title.")]
    pub title: String,
    #[schemars(description = "Note body (markdown).")]
    pub body: String,
    #[schemars(description = "Optional: id of the older note this one replaces. The old note gets `superseded_at` set.")]
    #[serde(default)]
    pub supersedes_id: Option<String>,
}

#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[schemars(description = "Supersede an outdated knowledge item with a corrected version. kind=note creates a new note; kind=link creates a new collected-link entry. The old item keeps existing but is marked outdated.")]
pub struct KnowledgeCorrectInput {
    #[schemars(description = "Kind of the outdated item: \"note\" or \"link\".")]
    pub kind: String,
    #[schemars(description = "Id of the outdated item (the `id` from knowledge_search).")]
    pub id: String,
    #[schemars(description = "New title.")]
    #[serde(default)]
    pub title: Option<String>,
    #[schemars(description = "Corrected body (note kind).")]
    #[serde(default)]
    pub body: Option<String>,
    #[schemars(description = "Corrected URL (link kind).")]
    #[serde(default)]
    pub url: Option<String>,
    #[schemars(description = "Corrected summary (link kind).")]
    #[serde(default)]
    pub summary: Option<String>,
    #[serde(default)]
    pub tags: Option<Vec<String>>,
}

impl WeavineMcpServer {
    /// Search across the whole knowledge base: cloud notes + collected links
    /// (via `/api/hub`) **and** the locally mounted files when a local index is
    /// configured. One tool, one result list — an agent should not have to know
    /// that some knowledge lives on the server and some on this machine.
    #[tracing::instrument(skip_all, fields(tool = stringify!(knowledge_search)))]
    pub async fn knowledge_search(
        &self,
        input: KnowledgeSearchInput,
        local_db: Option<&str>,
    ) -> McpResult<serde_json::Value> {
        let mut pairs: Vec<(&str, String)> = Vec::new();
        if let Some(q) = input.query.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
            pairs.push(("query", q.to_string()));
        }
        let refs: Vec<(&str, &str)> = pairs.iter().map(|(k, v)| (*k, v.as_str())).collect();
        let cloud = self.client.get("/api/hub", &refs, api!()).await?;

        let mut items: Vec<serde_json::Value> = match cloud {
            serde_json::Value::Array(a) => a,
            other => vec![other],
        };

        if let Some(db) = local_db {
            let query = input.query.clone().unwrap_or_default();
            if let Ok(local) = crate::tools::mounted_files::search(
                db,
                crate::tools::mounted_files::MountedSearchInput { query },
            ) {
                if let Some(files) = local.as_array() {
                    for f in files {
                        let path = f.get("path").and_then(|v| v.as_str()).unwrap_or("");
                        let title = f.get("title").and_then(|v| v.as_str()).unwrap_or("");
                        let mtime = f.get("mtime_ms").and_then(|v| v.as_i64()).unwrap_or(0);
                        let updated_at = chrono::DateTime::<chrono::Utc>::from_timestamp_millis(mtime)
                            .map(|d| d.format("%Y-%m-%dT%H:%M:%S%.3fZ").to_string())
                            .unwrap_or_default();
                        items.push(serde_json::json!({
                            "kind": "file",
                            "id": path,
                            "title": title,
                            "snippet": "",
                            "url": null,
                            "tags": f.get("tags").cloned().unwrap_or(serde_json::json!("[]")),
                            "subtitle": path,
                            "updated_at": updated_at,
                        }));
                    }
                }
            }
        }

        Ok(serde_json::Value::Array(items))
    }

    #[tracing::instrument(skip_all, fields(tool = stringify!(knowledge_read)))]
    pub async fn knowledge_read(
        &self,
        input: KnowledgeReadInput,
        local_db: Option<&str>,
    ) -> McpResult<serde_json::Value> {
        match input.kind.as_str() {
            "note" => self.client.get(&format!("/api/notes/{}", input.id), &[], api!()).await,
            "link" => self.client.get(&format!("/api/knowledge/{}", input.id), &[], api!()).await,
            "file" => {
                let db = local_db.ok_or_else(|| {
                    McpError::BadInput(
                        "kind=file requires the desktop local index (WEAVINE_LOCAL_DB)".into(),
                    )
                })?;
                crate::tools::mounted_files::read(
                    db,
                    crate::tools::mounted_files::MountedReadInput { path: input.id },
                )
            }
            other => Err(McpError::BadInput(format!(
                "unknown kind '{other}': use note | link | file"
            ))),
        }
    }

    #[tracing::instrument(skip_all, fields(tool = stringify!(knowledge_write)))]
    pub async fn knowledge_write(&self, input: KnowledgeWriteInput) -> McpResult<serde_json::Value> {
        let body = serde_json::json!({
            "title": input.title,
            "body": input.body,
            "supersedes_id": input.supersedes_id,
        });
        self.client.post("/api/notes", &body, api!()).await
    }

    #[tracing::instrument(skip_all, fields(tool = stringify!(knowledge_correct)))]
    pub async fn knowledge_correct(&self, input: KnowledgeCorrectInput) -> McpResult<serde_json::Value> {
        match input.kind.as_str() {
            "note" => {
                let body = serde_json::json!({
                    "title": input.title.unwrap_or_else(|| "(corrected)".to_string()),
                    "body": input.body.unwrap_or_default(),
                    "supersedes_id": input.id,
                });
                self.client.post("/api/notes", &body, api!()).await
            }
            "link" => {
                let body = serde_json::json!({
                    "title": input.title.unwrap_or_else(|| "(corrected)".to_string()),
                    "url": input.url.unwrap_or_default(),
                    "summary": input.summary.unwrap_or_default(),
                    "tags": input.tags.unwrap_or_default(),
                    "supersedes_id": input.id,
                });
                self.client.post("/api/knowledge", &body, api!()).await
            }
            other => Err(McpError::BadInput(format!(
                "unknown kind '{other}': use note | link"
            ))),
        }
    }
}