use std::sync::Arc;

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum Tier {
    #[default]
    Default,
    Full,
}

impl Tier {
    pub fn from_env() -> Self {
        match std::env::var("WEAVINE_MCP_TIER").as_deref() {
            Ok("full") | Ok("FULL") | Ok("tier2") => Tier::Full,
            _ => Tier::Default,
        }
    }

    pub fn is_full(&self) -> bool {
        matches!(self, Tier::Full)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum Transport {
    #[default]
    Stdio,
    Http,
}

impl Transport {
    pub fn from_env() -> Self {
        match std::env::var("WEAVINE_MCP_TRANSPORT").as_deref() {
            Ok("http") | Ok("HTTP") | Ok("sse") | Ok("streamable-http") | Ok("streamable_http") => {
                Transport::Http
            }
            _ => Transport::Stdio,
        }
    }
}

/// Resolve the desktop SQLite file: explicit `WEAVINE_LOCAL_DB`, else the
/// default `dirs::data_dir()/com.weavine.desktop/dev.db` when the mounted-index
/// table exists (i.e. desktop v1.9.1+ has initialized it). Matches
/// `src-tauri/src/db.rs::get_db_path()` on desktop.
fn local_db_from_env() -> Option<String> {
    if let Ok(p) = std::env::var("WEAVINE_LOCAL_DB") {
        let p = p.trim();
        if !p.is_empty() {
            return Some(p.to_string());
        }
    }
    let default = dirs::data_dir()?
        .join("com.weavine.desktop")
        .join("dev.db");
    if !default.is_file() {
        return None;
    }
    let conn = rusqlite::Connection::open_with_flags(
        &default,
        rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY,
    )
    .ok()?;
    let has_table: Option<i64> = conn
        .query_row(
            "SELECT 1 FROM sqlite_master WHERE type='table' AND name='MountedFolder'",
            [],
            |r| r.get(0),
        )
        .ok();
    has_table.map(|_| default.to_string_lossy().to_string())
}

#[derive(Debug, Clone)]
pub struct Config {
    pub base_url: String,
    pub tier: Tier,
    pub transport: Transport,
    pub http_bind: String,
    pub api_key: Option<String>,
    pub local_db: Option<String>,
}

impl Config {
    pub fn from_env() -> anyhow::Result<Self> {
        let base_url = std::env::var("WEAVINE_MCP_BASE_URL")
            .unwrap_or_else(|_| "http://127.0.0.1:3000".to_string());
        let tier = Tier::from_env();
        let transport = Transport::from_env();
        let http_bind = std::env::var("WEAVINE_MCP_HTTP_BIND")
            .unwrap_or_else(|_| "127.0.0.1:3001".to_string());
        let api_key = std::env::var("WEAVINE_MCP_API_KEY")
            .or_else(|_| std::env::var("WV_MCP_KEY"))
            .ok();
        let local_db = local_db_from_env();
        Ok(Config {
            base_url: base_url.trim_end_matches('/').to_string(),
            tier,
            transport,
            http_bind,
            api_key,
            local_db,
        })
    }
}

pub type SharedConfig = Arc<Config>;
