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
    "id, user_id, title, url, summary, tags, source, site_name, created_at, updated_at, deleted_at, supersedes_id, superseded_at";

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
         AND ($2::text IS NULL OR updated_at < $2 \
              OR (updated_at = $2 AND id > $3)) \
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
    // Correction chain: this entry may replace an older one.
    let supersedes_id = body
        .get("supersedes_id")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty());
    let id = uuid::Uuid::new_v4().to_string();
    let now = now_str();
    let sql = format!(
        "INSERT INTO knowledge (id, user_id, title, url, summary, tags, source, site_name, created_at, updated_at, supersedes_id) \
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $9, $10)"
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
        .bind(supersedes_id)
        .execute(&*pool)
        .await
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, format!("insert: {e}")))?;

    if let Some(old_id) = supersedes_id {
        if old_id != id {
            sqlx::query(
                "UPDATE knowledge SET superseded_at = $3, updated_at = $3 \
                 WHERE id = $1 AND user_id = $2 AND deleted_at IS NULL",
            )
            .bind(old_id)
            .bind(&user_id)
            .bind(&now)
            .execute(&*pool)
            .await
            .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, format!("supersede: {e}")))?;
        }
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
                 supersedes_id = COALESCE($9, supersedes_id), \
                 updated_at = $8 \
               WHERE id = $1 AND user_id = $2 AND deleted_at IS NULL";
    let new_supersedes = body
        .get("supersedes_id")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty());
    let result = sqlx::query(sql)
        .bind(&id)
        .bind(&user_id)
        .bind(body.get("title").and_then(Value::as_str))
        .bind(body.get("url").and_then(Value::as_str))
        .bind(body.get("summary").and_then(Value::as_str))
        .bind(&tags)
        .bind(body.get("site_name").and_then(Value::as_str))
        .bind(&now)
        .bind(new_supersedes)
        .execute(&*pool)
        .await
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, format!("update: {e}")))?;
    if result.rows_affected() == 0 {
        return Err((StatusCode::NOT_FOUND, "knowledge not found".to_string()));
    }
    if let Some(old_id) = new_supersedes {
        if old_id != id {
            sqlx::query(
                "UPDATE knowledge SET superseded_at = $3, updated_at = $3 \
                 WHERE id = $1 AND user_id = $2 AND deleted_at IS NULL",
            )
            .bind(old_id)
            .bind(&user_id)
            .bind(&now)
            .execute(&*pool)
            .await
            .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, format!("supersede: {e}")))?;
        }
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

// ── 知识库 hub：web 端只有「笔记 + 收藏链接」（挂载文件是桌面本地的）──────────

#[derive(Deserialize)]
pub struct HubQuery {
    pub query: Option<String>,
    /// 只取某一类："note" | "link" | "file"（web 端没有 file）；None = 全部。
    pub kind: Option<String>,
    pub limit: Option<i64>,
    pub offset: Option<i64>,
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

pub async fn hub(
    headers: HeaderMap,
    State(pool): State<Arc<PgPool>>,
    Query(q): Query<HubQuery>,
) -> Result<Json<Vec<weavine_lib::models::HubItem>>, (StatusCode, String)> {
    let user_id = extract_auth(&headers, pool.as_ref()).await?;
    let query = q.query.map(|s| s.trim().to_string()).filter(|s| !s.is_empty());
    let like = query.as_ref().map(|s| format!("%{s}%"));
    let kind = q
        .kind
        .map(|s| s.trim().to_string())
        .filter(|k| matches!(k.as_str(), "note" | "link" | "file"));
    let limit = q.limit.unwrap_or(200).clamp(1, 500) as usize;
    let offset = q.offset.unwrap_or(0).max(0) as usize;

    // Two arms, fused with RRF (same shape as the desktop hub):
    //   A. ILIKE substring match — catches short Chinese needles (2 chars).
    //   B. pg_trgm similarity — catches near-misses ("知识管理" → "知识的整理"),
    //      which substring matching misses. The extension is best-effort; if it
    //      is missing the arm is skipped and A alone answers.
    let trigram_available = sqlx::query_scalar::<_, i64>(
        "SELECT COUNT(*) FROM pg_extension WHERE extname = 'pg_trgm'",
    )
    .fetch_one(&*pool)
    .await
    .map(|n| n > 0)
    .unwrap_or(false);

    let note_ids_fuzzy: Vec<String> = if trigram_available && query.is_some() {
        sqlx::query_scalar::<_, String>(
            "SELECT id FROM note WHERE user_id = $1 AND deleted_at IS NULL AND archived_at IS NULL \
             AND (similarity(title, $2) > 0.15 OR similarity(body, $2) > 0.15) \
             ORDER BY GREATEST(similarity(title, $2), similarity(body, $2)) DESC LIMIT 200",
        )
        .bind(&user_id)
        .bind(query.as_ref().unwrap())
        .fetch_all(&*pool)
        .await
        .unwrap_or_default()
    } else {
        Vec::new()
    };

    let link_ids_fuzzy: Vec<String> = if trigram_available && query.is_some() {
        sqlx::query_scalar::<_, String>(
            "SELECT id FROM knowledge WHERE user_id = $1 AND deleted_at IS NULL \
             AND (similarity(title, $2) > 0.15 OR similarity(url, $2) > 0.15 \
                  OR similarity(summary, $2) > 0.15) \
             ORDER BY GREATEST(similarity(title, $2), similarity(url, $2), similarity(summary, $2)) DESC LIMIT 200",
        )
        .bind(&user_id)
        .bind(query.as_ref().unwrap())
        .fetch_all(&*pool)
        .await
        .unwrap_or_default()
    } else {
        Vec::new()
    };

    let note_rows: Vec<(String, String, String, String, Option<String>, Option<String>)> =
        sqlx::query_as(
            "SELECT id, title, substr(body, 1, 400) AS body, updated_at, superseded_at, supersedes_id \
             FROM note WHERE user_id = $1 AND deleted_at IS NULL AND archived_at IS NULL \
               AND ($2::text IS NULL OR title ILIKE $2 OR body ILIKE $2) \
               AND ($3::text IS NULL OR $3 = 'note') \
             ORDER BY updated_at DESC LIMIT 200",
        )
        .bind(&user_id)
        .bind(&like)
        .bind(&kind)
        .fetch_all(&*pool)
        .await
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, format!("notes: {e}")))?;

    let link_rows: Vec<(
        String,
        String,
        String,
        String,
        String,
        Option<String>,
        String,
        Option<String>,
        Option<String>,
    )> = sqlx::query_as(
        "SELECT id, title, url, summary, tags, site_name, updated_at, superseded_at, supersedes_id \
         FROM knowledge WHERE user_id = $1 AND deleted_at IS NULL \
           AND ($2::text IS NULL OR title ILIKE $2 OR url ILIKE $2 \
                OR summary ILIKE $2 OR tags ILIKE $2) \
           AND ($3::text IS NULL OR $3 = 'link') \
         ORDER BY updated_at DESC LIMIT 200",
    )
    .bind(&user_id)
    .bind(&like)
    .bind(&kind)
    .fetch_all(&*pool)
    .await
    .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, format!("knowledge: {e}")))?;

    use weavine_lib::models::HubItem;
    let mut items: Vec<HubItem> = Vec::new();
    let mut note_by_id: std::collections::HashMap<String, usize> = Default::default();
    let mut note_order: Vec<String> = Vec::new();
    for (id, title, body, updated_at, superseded_at, supersedes_id) in note_rows {
        let title = if title.trim().is_empty() { "(untitled)".to_string() } else { title };
        note_by_id.insert(id.clone(), items.len());
        note_order.push(id.clone());
        items.push(HubItem {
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
    let mut link_by_id: std::collections::HashMap<String, usize> = Default::default();
    let mut link_order: Vec<String> = Vec::new();
    for (id, title, url, summary, tags, site_name, updated_at, superseded_at, supersedes_id) in link_rows {
        link_by_id.insert(id.clone(), items.len());
        link_order.push(id.clone());
        items.push(HubItem {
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

    // Trigram arm can surface rows the ILIKE arm missed → fetch them so the
    // fused result is complete.
    if query.is_some() && trigram_available {
        let missing_notes: Vec<String> = note_ids_fuzzy
            .iter()
            .filter(|id| !note_by_id.contains_key(*id))
            .cloned()
            .collect();
        if !missing_notes.is_empty() {
            let extra: Vec<(String, String, String, String, Option<String>, Option<String>)> =
                sqlx::query_as(
                    "SELECT id, title, substr(body, 1, 400) AS body, updated_at, superseded_at, supersedes_id \
                     FROM note WHERE user_id = $1 AND deleted_at IS NULL AND archived_at IS NULL \
                       AND id = ANY($2)",
                )
                .bind(&user_id)
                .bind(&missing_notes)
                .fetch_all(&*pool)
                .await
                .unwrap_or_default();
            for (id, title, body, updated_at, superseded_at, supersedes_id) in extra {
                let title = if title.trim().is_empty() { "(untitled)".to_string() } else { title };
                note_by_id.insert(id.clone(), items.len());
                items.push(HubItem {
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
        }
        let missing_links: Vec<String> = link_ids_fuzzy
            .iter()
            .filter(|id| !link_by_id.contains_key(*id))
            .cloned()
            .collect();
        if !missing_links.is_empty() {
            let extra: Vec<(
                String,
                String,
                String,
                String,
                String,
                Option<String>,
                String,
                Option<String>,
                Option<String>,
            )> = sqlx::query_as(
                "SELECT id, title, url, summary, tags, site_name, updated_at, superseded_at, supersedes_id \
                 FROM knowledge WHERE user_id = $1 AND deleted_at IS NULL AND id = ANY($2)",
            )
            .bind(&user_id)
            .bind(&missing_links)
            .fetch_all(&*pool)
            .await
            .unwrap_or_default();
            for (id, title, url, summary, tags, site_name, updated_at, superseded_at, supersedes_id) in
                extra
            {
                link_by_id.insert(id.clone(), items.len());
                items.push(HubItem {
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
        }
    }

    if query.is_some() {
        // RRF fusion: ILIKE arm (1.0) + trigram arm (1.35). Source-trust
        // weights mirror the desktop hub (notes > links).
        let fuzzy_notes: Vec<String> = note_ids_fuzzy
            .iter()
            .filter(|id| note_by_id.contains_key(*id))
            .cloned()
            .collect();
        let fuzzy_links: Vec<String> = link_ids_fuzzy
            .iter()
            .filter(|id| link_by_id.contains_key(*id))
            .cloned()
            .collect();
        let fused_notes = weavine_lib::business::hybrid::fuse_weighted(
            &[(&note_order, 1.0), (&fuzzy_notes, 1.35)],
            weavine_lib::business::hybrid::RRF_K,
        );
        let fused_links = weavine_lib::business::hybrid::fuse_weighted(
            &[(&link_order, 0.85), (&fuzzy_links, 1.2)],
            weavine_lib::business::hybrid::RRF_K,
        );
        let mut ordered: Vec<HubItem> = Vec::new();
        let mut used = std::collections::HashSet::new();
        // Merge the two fused lists by recency of their best-ranked hit.
        let mut all: Vec<(String, bool)> = Vec::new();
        for id in fused_notes {
            all.push((id, true));
        }
        for id in fused_links {
            all.push((id, false));
        }
        for (id, is_note) in all {
            let idx = if is_note {
                note_by_id.get(&id)
            } else {
                link_by_id.get(&id)
            };
            if let Some(i) = idx {
                if used.insert(*i) {
                    ordered.push(items[*i].clone());
                }
            }
        }
        // Anything the fusion did not rank (e.g. no query match arms) keeps its
        // recency order at the tail.
        for (i, item) in items.iter().enumerate() {
            if used.insert(i) {
                ordered.push(item.clone());
            }
        }
        return Ok(Json(ordered.into_iter().skip(offset).take(limit).collect()));
    }

    items.sort_by(|a, b| b.updated_at.cmp(&a.updated_at));
    Ok(Json(items.into_iter().skip(offset).take(limit).collect()))
}