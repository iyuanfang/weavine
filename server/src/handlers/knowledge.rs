use axum::{
    extract::{Query, State},
    http::{HeaderMap, StatusCode},
    Json,
};
use serde::Deserialize;
use serde_json::Value;
use sqlx::PgPool;
use std::sync::Arc;

use super::auth::{client_ip, extract_auth, extract_auth_with_device};
use super::now_str;
use crate::extract;
use crate::llm;
use weavine_lib::models::Knowledge;

const COLS: &str =
    "id, user_id, title, url, summary, tags, source, site_name, created_at, updated_at, deleted_at";

#[derive(Deserialize)]
pub struct ListQuery {
    pub limit: Option<i64>,
    pub cursor: Option<String>,
    pub query: Option<String>,
}

fn parse_cursor(cursor: &str) -> Option<(String, String)> {
    let mut parts = cursor.splitn(2, ',');
    let updated_at = parts.next()?.to_string();
    let id = parts.next()?;
    if updated_at.is_empty() || id.is_empty() {
        return None;
    }
    Some((updated_at, id.to_string()))
}

fn tags_json(tags: &[String]) -> String {
    serde_json::to_string(tags).unwrap_or_else(|_| "[]".to_string())
}

pub async fn list(
    headers: HeaderMap,
    State(pool): State<Arc<PgPool>>,
    Query(q): Query<ListQuery>,
) -> Result<Json<Value>, (StatusCode, String)> {
    let user_id = extract_auth(&headers, pool.as_ref()).await?;
    let limit = q.limit.unwrap_or(30).clamp(1, 200) + 1;
    let search = q.query.filter(|s| !s.trim().is_empty());
    let sql = format!(
        "SELECT {COLS} FROM knowledge \
         WHERE user_id = $1 AND deleted_at IS NULL \
         AND ($5::text IS NULL OR title ILIKE $5 OR url ILIKE $5 \
              OR summary ILIKE $5 OR tags ILIKE $5) \
         AND ($2::text IS NULL OR updated_at < $2::timestamptz \
              OR (updated_at = $2::timestamptz AND id > $3)) \
         ORDER BY updated_at DESC, id ASC LIMIT $4"
    );
    let like = search.map(|s| format!("%{s}%"));
    let cursor = q.cursor.as_deref().and_then(parse_cursor);
    let rows = sqlx::query_as::<_, Knowledge>(&sql)
        .bind(&user_id)
        .bind(cursor.as_ref().map(|c| &c.0))
        .bind(cursor.as_ref().map(|c| &c.1))
        .bind(limit)
        .bind(&like)
        .fetch_all(&*pool)
        .await
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, format!("query: {e}")))?;
    let has_more = rows.len() >= limit as usize;
    let items: Vec<Knowledge> = rows.into_iter().take(limit as usize - 1).collect();
    let last = items
        .last()
        .map(|k| format!("{},{}", k.updated_at, k.id));
    Ok(Json(serde_json::json!({
        "items": items,
        "cursor": last,
        "has_more": has_more,
    })))
}

pub async fn get(
    headers: HeaderMap,
    State(pool): State<Arc<PgPool>>,
    axum::extract::Path(id): axum::extract::Path<String>,
) -> Result<Json<Knowledge>, (StatusCode, String)> {
    let user_id = extract_auth(&headers, pool.as_ref()).await?;
    let sql = format!(
        "SELECT {COLS} FROM knowledge WHERE id = $1 AND user_id = $2 AND deleted_at IS NULL"
    );
    let item = sqlx::query_as::<_, Knowledge>(&sql)
        .bind(&id)
        .bind(&user_id)
        .fetch_optional(&*pool)
        .await
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, format!("query: {e}")))?
        .ok_or((StatusCode::NOT_FOUND, "knowledge not found".to_string()))?;
    Ok(Json(item))
}

pub async fn create(
    headers: HeaderMap,
    State(pool): State<Arc<PgPool>>,
    Json(body): Json<Value>,
) -> Result<Json<Knowledge>, (StatusCode, String)> {
    let (user_id, _device_id) = extract_auth_with_device(&headers, pool.as_ref()).await?;
    let title = body
        .get("title")
        .and_then(Value::as_str)
        .ok_or((StatusCode::BAD_REQUEST, "缺少 title".to_string()))?;
    let url = body
        .get("url")
        .and_then(Value::as_str)
        .ok_or((StatusCode::BAD_REQUEST, "缺少 url".to_string()))?;
    let summary = body
        .get("summary")
        .and_then(Value::as_str)
        .unwrap_or("");
    let tags: Vec<String> = body
        .get("tags")
        .and_then(Value::as_array)
        .map(|a| {
            a.iter()
                .filter_map(Value::as_str)
                .map(str::to_string)
                .collect()
        })
        .unwrap_or_default();
    let source = body
        .get("source")
        .and_then(Value::as_str)
        .filter(|s| ["manual", "wechat", "share"].contains(s))
        .unwrap_or("manual");
    let site_name = body.get("site_name").and_then(Value::as_str);
    let id = uuid::Uuid::new_v4().to_string();
    let now = now_str();
    let sql = format!(
        "INSERT INTO knowledge (id, user_id, title, url, summary, tags, source, site_name, created_at, updated_at) \
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $9)"
    );
    sqlx::query(&sql)
        .bind(&id)
        .bind(&user_id)
        .bind(title)
        .bind(url)
        .bind(summary)
        .bind(tags_json(&tags))
        .bind(source)
        .bind(site_name)
        .bind(&now)
        .execute(&*pool)
        .await
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, format!("insert: {e}")))?;
    let sql = format!("SELECT {COLS} FROM knowledge WHERE id = $1 AND user_id = $2");
    let item = sqlx::query_as::<_, Knowledge>(&sql)
        .bind(&id)
        .bind(&user_id)
        .fetch_one(&*pool)
        .await
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, format!("query: {e}")))?;
    Ok(Json(item))
}

pub async fn update(
    headers: HeaderMap,
    State(pool): State<Arc<PgPool>>,
    axum::extract::Path(id): axum::extract::Path<String>,
    Json(body): Json<Value>,
) -> Result<Json<Knowledge>, (StatusCode, String)> {
    let user_id = extract_auth(&headers, pool.as_ref()).await?;
    let now = now_str();
    let tags = body
        .get("tags")
        .and_then(Value::as_array)
        .map(|a| {
            tags_json(
                &a.iter()
                    .filter_map(Value::as_str)
                    .map(str::to_string)
                    .collect::<Vec<_>>(),
            )
        });
    let sql = "UPDATE knowledge SET \
                 title = COALESCE($3, title), \
                 url = COALESCE($4, url), \
                 summary = COALESCE($5, summary), \
                 tags = COALESCE($6, tags), \
                 site_name = COALESCE($7, site_name), \
                 updated_at = $8 \
               WHERE id = $1 AND user_id = $2 AND deleted_at IS NULL";
    let result = sqlx::query(sql)
        .bind(&id)
        .bind(&user_id)
        .bind(body.get("title").and_then(Value::as_str))
        .bind(body.get("url").and_then(Value::as_str))
        .bind(body.get("summary").and_then(Value::as_str))
        .bind(&tags)
        .bind(body.get("site_name").and_then(Value::as_str))
        .bind(&now)
        .execute(&*pool)
        .await
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, format!("update: {e}")))?;
    if result.rows_affected() == 0 {
        return Err((StatusCode::NOT_FOUND, "knowledge not found".to_string()));
    }
    let sql = format!("SELECT {COLS} FROM knowledge WHERE id = $1 AND user_id = $2");
    let item = sqlx::query_as::<_, Knowledge>(&sql)
        .bind(&id)
        .bind(&user_id)
        .fetch_one(&*pool)
        .await
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, format!("query: {e}")))?;
    Ok(Json(item))
}

pub async fn delete(
    headers: HeaderMap,
    State(pool): State<Arc<PgPool>>,
    axum::extract::Path(id): axum::extract::Path<String>,
) -> Result<StatusCode, (StatusCode, String)> {
    let user_id = extract_auth(&headers, pool.as_ref()).await?;
    let now = now_str();
    let result = sqlx::query(
        "UPDATE knowledge SET deleted_at = $3, updated_at = $3 \
         WHERE id = $1 AND user_id = $2 AND deleted_at IS NULL",
    )
    .bind(&id)
    .bind(&user_id)
    .bind(&now)
    .execute(&*pool)
    .await
    .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, format!("delete: {e}")))?;
    if result.rows_affected() == 0 {
        return Err((StatusCode::NOT_FOUND, "knowledge not found".to_string()));
    }
    Ok(StatusCode::NO_CONTENT)
}

// ── URL fetch + extract + AI summarize (剪藏 API) ────────────────────────
//
// One call does the whole collection pipeline:
//   POST /api/knowledge/extract  { url, create?, tags?, source? }
//   → fetches the page (公众号 #js_content special-cased), extracts title /
//     site_name / readable text, asks the LLM for a summary (skipped
//     gracefully when WEAVINE_LLM_API_KEY is unset), and — when `create` is
//     true — inserts the knowledge row in the same call so a one-line curl
//     can clip an article with no UI in the loop.
//
// Rate-limited per IP through the shared limiter (fetches egress to the
// internet; a leaked key must not become an open proxy).

#[derive(Deserialize)]
pub struct ExtractReq {
    pub url: String,
    #[serde(default)]
    pub create: bool,
    #[serde(default)]
    pub tags: Vec<String>,
    #[serde(default)]
    pub source: Option<String>,
}

pub async fn extract(
    headers: HeaderMap,
    State(pool): State<Arc<PgPool>>,
    Json(body): Json<ExtractReq>,
) -> Result<Json<Value>, (StatusCode, String)> {
    let ip = client_ip(&headers, None);
    if !super::auth::ocr_voice_rate_limit().check(
        "knowledge_extract",
        "ip",
        &ip,
        20,
        std::time::Duration::from_secs(60),
    ) {
        return Err((StatusCode::TOO_MANY_REQUESTS, "收藏请求过于频繁，请稍后再试".into()));
    }
    let user_id = if body.create {
        Some(extract_auth(&headers, pool.as_ref()).await?)
    } else {
        // create=false is still authed (the endpoint egresses to the internet;
        // anonymous open proxies are how servers get abused).
        Some(extract_auth(&headers, pool.as_ref()).await?)
    };

    let extracted = extract::fetch_article(&body.url)
        .await
        .map_err(|e| (StatusCode::BAD_GATEWAY, e))?;
    let summary = llm::summarize_article(&extracted.title, &extracted.text)
        .await
        .unwrap_or_else(|e| {
            eprintln!("[knowledge-extract] llm summarize failed: {e}");
            None
        });

    let source = body
        .source
        .clone()
        .unwrap_or_else(|| {
            if body.url.contains("mp.weixin.qq.com") {
                "wechat".to_string()
            } else {
                "manual".to_string()
            }
        });

    let mut knowledge: Option<Knowledge> = None;
    if body.create {
        let Some(user_id) = user_id else { unreachable!() };
        let id = uuid::Uuid::new_v4().to_string();
        let now = now_str();
        let tags = tags_json(&body.tags);
        let sql = format!(
            "INSERT INTO knowledge (id, user_id, title, url, summary, tags, source, site_name, created_at, updated_at) \
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $9)"
        );
        let insert = sqlx::query(&sql)
            .bind(&id)
            .bind(&user_id)
            .bind(&extracted.title)
            .bind(&body.url)
            .bind(summary.as_deref().unwrap_or(""))
            .bind(&tags)
            .bind(&source)
            .bind(&extracted.site_name)
            .bind(&now)
            .execute(&*pool)
            .await;
        insert.map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, format!("insert: {e}")))?;
        let sql = format!("SELECT {COLS} FROM knowledge WHERE id = $1 AND user_id = $2");
        let item = sqlx::query_as::<_, Knowledge>(&sql)
            .bind(&id)
            .bind(&user_id)
            .fetch_one(&*pool)
            .await
            .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, format!("query: {e}")))?;
        knowledge = Some(item);
    }

    Ok(Json(serde_json::json!({
        "title": extracted.title,
        "site_name": extracted.site_name,
        "text": extracted.text,
        "summary": summary,
        "summarized": summary.is_some(),
        "knowledge": knowledge,
    })))
}
