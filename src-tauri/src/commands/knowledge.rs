//! Tauri commands for the local knowledge base.
//!
//! Fetch/extract runs on the client (desktop + Android) because the server's
//! `reqwest` has no TLS feature. The downloaded original is written to
//! `<app_data_dir>/knowledge/<id>.md` and its path is never synced.

use crate::business;
use crate::db::Database;
use crate::models::*;
use regex::Regex;
use tauri::State;

/// 知识库 hub：笔记 + 收藏链接 + 挂载文件 的混合列表（按 updated_at 倒序）。
#[tauri::command]
pub fn hub_list(db: State<Database>, input: HubListInput) -> Result<Vec<HubItem>, String> {
    let conn = db.conn.lock().map_err(|e| e.to_string())?;
    business::knowledge::hub(
        &conn,
        &input.user_id,
        input.query.as_deref(),
        input.kind.as_deref(),
        input.limit.unwrap_or(50),
        input.offset.unwrap_or(0),
    )
    .map_err(|e| e.to_string())
}

#[tauri::command]
pub fn list_knowledge(
    db: State<Database>,
    input: ListKnowledgeInput,
) -> Result<(Vec<Knowledge>, bool), String> {
    let conn = db.conn.lock().map_err(|e| e.to_string())?;
    business::knowledge::list(
        &conn,
        &input.user_id,
        input.cursor.as_deref(),
        input.query.as_deref(),
    )
    .map_err(|e| e.to_string())
}

#[tauri::command]
pub fn get_knowledge(
    db: State<Database>,
    input: GetKnowledgeInput,
) -> Result<Option<Knowledge>, String> {
    let conn = db.conn.lock().map_err(|e| e.to_string())?;
    business::knowledge::get(&conn, &input.user_id, &input.id).map_err(|e| e.to_string())
}

#[tauri::command]
pub fn create_knowledge(
    db: State<Database>,
    input: CreateKnowledgeInput,
) -> Result<Knowledge, String> {
    let conn = db.conn.lock().map_err(|e| e.to_string())?;
    business::knowledge::create(&conn, &input).map_err(|e| e.to_string())
}

#[tauri::command]
pub fn update_knowledge(
    db: State<Database>,
    input: UpdateKnowledgeInput,
) -> Result<Option<Knowledge>, String> {
    let conn = db.conn.lock().map_err(|e| e.to_string())?;
    business::knowledge::update(&conn, &input.user_id, &input.id, &input).map_err(|e| e.to_string())
}

#[tauri::command]
pub fn delete_knowledge(db: State<Database>, input: DeleteKnowledgeInput) -> Result<bool, String> {
    let conn = db.conn.lock().map_err(|e| e.to_string())?;
    business::knowledge::delete(&conn, &input.user_id, &input.id).map_err(|e| e.to_string())
}

#[tauri::command]
pub fn read_knowledge_file(
    db: State<Database>,
    input: GetKnowledgeInput,
) -> Result<Option<String>, String> {
    let conn = db.conn.lock().map_err(|e| e.to_string())?;
    business::knowledge::read_text_file(&conn, &input.user_id, &input.id)
}

fn decode_entities(input: &str) -> String {
    let mut out = input.replace("&nbsp;", " ").replace("&amp;", "&");
    out = out
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&#39;", "'")
        .replace("&mdash;", "—")
        .replace("&hellip;", "…");
    // Numeric entities (&123; / &#x1F600;).
    let re = Regex::new(r"&#(x[0-9a-fA-F]+|[0-9]+);").unwrap();
    out = re
        .replace_all(&out, |caps: &regex::Captures| {
            let raw = &caps[1];
            let code = if let Some(hex) = raw.strip_prefix('x') {
                u32::from_str_radix(hex, 16).ok()
            } else {
                raw.parse::<u32>().ok()
            };
            code.and_then(char::from_u32)
                .map(|c| c.to_string())
                .unwrap_or_else(|| caps[0].to_string())
        })
        .to_string();
    out
}

/// Slice out the balanced `<div id="js_content">…</div>` element. Without
/// balancing, the page footer and related-article list would be swept into the
/// archived original. Falls back to the whole document on other sites.
fn js_content_region(html: &str) -> &str {
    let Some(id_pos) = html
        .find("id=\"js_content\"")
        .or_else(|| html.find("id='js_content'"))
    else {
        return html;
    };
    let Some(open) = html[..id_pos].rfind("<div") else {
        return html;
    };
    let Ok(re) = Regex::new(r"(?i)<div\b[^>]*>|</div\s*>") else {
        return html;
    };
    let mut depth = 0i32;
    for m in re.find_iter(&html[open..]) {
        let token = m.as_str();
        if token.starts_with("</") {
            depth -= 1;
            if depth == 0 {
                return &html[open..open + m.end()];
            }
        } else {
            depth += 1;
        }
    }
    &html[open..]
}

/// Extract readable article text from an HTML page.
///
/// WeChat 公众号 stores the article body in `#js_content`; we prefer that
/// region but fall back to the whole document for other sites. No scraper
/// dependency: regex is already part of the desktop crate.
fn html_to_text(html: &str) -> String {
    let region = js_content_region(html);
    let strip = |pattern: &str, text: &str| -> String {
        Regex::new(pattern)
            .map(|re| re.replace_all(text, " ").to_string())
            .unwrap_or_else(|_| text.to_string())
    };
    let mut text = strip(r"(?is)<script[^>]*>.*?</script>", region);
    text = strip(r"(?is)<style[^>]*>.*?</style>", &text);
    text = strip(r"(?s)<!--.*?-->", &text);
    let breaks = Regex::new(r"(?i)<br\s*/?>|</(?:p|div|section|li|h[1-6])>").unwrap();
    text = breaks.replace_all(&text, "\n").to_string();
    text = strip(r"(?s)<[^>]*>", &text);
    text = decode_entities(&text);
    text.lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .collect::<Vec<_>>()
        .join("\n")
}

fn site_name_from_url(url: &str) -> Option<String> {
    let rest = url.split("://").nth(1).unwrap_or(url);
    let host = rest.split('/').next().unwrap_or(rest);
    let host = host.split('@').last().unwrap_or(host);
    if host.is_empty() {
        None
    } else {
        Some(host.to_string())
    }
}

fn extract_title(html: &str) -> Option<String> {
    let patterns = [
        r#"(?is)<meta[^>]+property=["']og:title["'][^>]+content=["']([^"']+)["']"#,
        r#"(?is)<meta[^>]+content=["']([^"']+)["'][^>]+property=["']og:title["']"#,
        r"(?is)<title[^>]*>\s*([^<]+?)\s*</title>",
    ];
    for pattern in patterns {
        if let Ok(re) = Regex::new(pattern) {
            if let Some(caps) = re.captures(html) {
                let title = decode_entities(caps[1].trim());
                if !title.is_empty() {
                    return Some(title);
                }
            }
        }
    }
    None
}

async fn fetch_article(url: &str) -> Result<FetchedKnowledge, String> {
    if !(url.starts_with("https://") || url.starts_with("http://")) {
        return Err("链接必须以 http:// 或 https:// 开头".to_string());
    }
    let client = reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(20))
        .build()
        .map_err(|e| e.to_string())?;
    let response = client
        .get(url)
        .header(
            "User-Agent",
            "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/124.0 Safari/537.36",
        )
        .send()
        .await
        .map_err(|e| format!("抓取失败: {e}"))?;
    if !response.status().is_success() {
        return Err(format!("抓取失败: HTTP {}", response.status()));
    }
    let bytes = response
        .bytes()
        .await
        .map_err(|e| format!("读取失败: {e}"))?;
    let html = String::from_utf8_lossy(&bytes[..bytes.len().min(4 * 1024 * 1024)]);
    let text = html_to_text(&html);
    if text.is_empty() {
        return Err("页面没有可提取的正文".to_string());
    }
    let summary = text.chars().take(160).collect::<String>();
    Ok(FetchedKnowledge {
        title: extract_title(&html).unwrap_or_else(|| url.to_string()),
        summary,
        site_name: site_name_from_url(url),
        text,
    })
}

/// Fetch a link and return the extracted article without saving anything.
#[tauri::command]
pub async fn fetch_knowledge(input: FetchKnowledgeInput) -> Result<FetchedKnowledge, String> {
    fetch_article(&input.url).await
}

/// Fetch the stored link again and write its original text to the local file.
#[tauri::command]
pub async fn download_knowledge(
    db: State<'_, Database>,
    input: GetKnowledgeInput,
) -> Result<Option<String>, String> {
    let url = {
        let conn = db.conn.lock().map_err(|e| e.to_string())?;
        business::knowledge::get(&conn, &input.user_id, &input.id)
            .map_err(|e| e.to_string())?
            .map(|k| k.url)
    };
    let Some(url) = url else {
        return Ok(None);
    };
    let article = fetch_article(&url).await?;
    let path = business::knowledge::save_text_file(&input.id, &article.text)?;
    let conn = db.conn.lock().map_err(|e| e.to_string())?;
    conn.execute(
        "UPDATE Knowledge SET file_path = ?2 WHERE id = ?1 AND user_id = ?3",
        rusqlite::params![input.id, path, input.user_id],
    )
    .map_err(|e| e.to_string())?;
    Ok(Some(path))
}

/// Read (and consume) the share-intent payload staged by Kotlin in
/// `<app_data_dir>/knowledge_share.json`. Returns `None` when there is none.
#[tauri::command]
pub fn take_knowledge_share() -> Result<Option<KnowledgeSharePayload>, String> {
    let Some(dir) = crate::install_id::app_data_dir() else {
        return Ok(None);
    };
    let path = dir.join("knowledge_share.json");
    let Ok(bytes) = std::fs::read(&path) else {
        return Ok(None);
    };
    let _ = std::fs::remove_file(&path);
    let parsed: Option<KnowledgeSharePayload> = serde_json::from_slice(&bytes).ok();
    Ok(parsed.filter(|p| p.url.starts_with("http://") || p.url.starts_with("https://")))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn html_to_text_extracts_wechat_body() {
        let html = r#"<html><head><title>标题</title><script>bad()</script></head>
            <body><div id="js_content"><h1>真正的标题</h1><p>第一段&nbsp;内容</p>
            <p>第二段<br/>续行</p></div><div>页脚</div></body></html>"#;
        let text = html_to_text(html);
        assert!(text.contains("真正的标题"), "{text}");
        assert!(text.contains("第一段 内容"), "{text}");
        assert!(text.contains("续行"), "{text}");
        assert!(!text.contains("bad()"), "{text}");
        assert!(!text.contains("页脚"), "{text}");
    }

    #[test]
    fn extract_title_falls_back_to_title_tag() {
        assert_eq!(extract_title("<title>我的文章</title>").as_deref(), Some("我的文章"));
    }

    #[test]
    fn site_name_from_url_parses_host() {
        assert_eq!(
            site_name_from_url("https://mp.weixin.qq.com/s/abc").as_deref(),
            Some("mp.weixin.qq.com")
        );
    }
}

/// 导出知识库为 md 树（电脑端文件形态）：
///
///   <dir>/index.md                         全部条目目录
///   <dir>/<来源或站点>/<标题>.md           正文（frontmatter + 摘要 + 链接 + 原文）
///
/// DB 是唯一主库——导出是单向快照，不做双向同步。文件名做非法字符清洗，
/// 同名冲突加序号后缀。返回写入的文件数。
#[derive(serde::Deserialize)]
pub struct ExportKnowledgeTreeInput {
    pub user_id: String,
    pub dir: String,
}

#[tauri::command]
pub fn export_knowledge_md_tree(
    db: State<Database>,
    input: ExportKnowledgeTreeInput,
) -> Result<usize, String> {
    use std::fmt::Write as _;

    let conn = db.conn.lock().map_err(|e| e.to_string())?;
    let rows: Vec<Knowledge> = {
        let mut stmt = conn
            .prepare(&format!(
                "SELECT id, user_id, title, url, summary, tags, source, site_name, file_path, created_at, updated_at, deleted_at FROM Knowledge \
                 WHERE user_id = ?1 AND deleted_at IS NULL ORDER BY updated_at DESC"
            ))
            .map_err(|e| e.to_string())?;
        let mapped = stmt
            .query_map(rusqlite::params![input.user_id], business::knowledge::row_to_knowledge)
            .map_err(|e| e.to_string())?;
        mapped.collect::<Result<Vec<_>, _>>().map_err(|e| e.to_string())?
    };
    let root = std::path::PathBuf::from(&input.dir);
    std::fs::create_dir_all(&root).map_err(|e| format!("创建目录失败: {e}"))?;

    // 业务层已有原文读取（<data>/knowledge/<id>.md）。
    let sanitize = |name: &str| -> String {
        let cleaned: String = name
            .chars()
            .map(|c| match c {
                '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|' => ' ',
                c if (c as u32) < 32 => ' ',
                c => c,
            })
            .collect();
        let trimmed = cleaned.trim();
        let mut s: String = trimmed.chars().take(60).collect();
        if s.trim().is_empty() {
            s = "未命名".to_string();
        }
        s
    };

    let mut written = 0usize;
    let mut index = String::new();
    index.push_str("# 知识库索引\n\n");
    index.push_str(&format!("共 {} 条 · 导出时间 {}\n\n", rows.len(), now_rfc3339()));

    for k in &rows {
        let folder = sanitize(
            k.site_name.as_deref().unwrap_or_else(|| k.source.as_str()),
        );
        let dir = root.join(&folder);
        std::fs::create_dir_all(&dir).map_err(|e| format!("创建目录失败: {e}"))?;

        let base_title = sanitize(&k.title);
        let mut file = dir.join(format!("{base_title}.md"));
        let mut n = 1usize;
        while file.exists() {
            n += 1;
            file = dir.join(format!("{base_title}-{n}.md"));
        }

        let original = business::knowledge::read_text_file(&conn, &input.user_id, &k.id)
            .unwrap_or(None)
            .unwrap_or_default();

        let mut md = String::new();
        let _ = writeln!(md, "---");
        let _ = writeln!(md, "id: {}", k.id);
        let _ = writeln!(md, "url: {}", k.url);
        let _ = writeln!(md, "source: {}", k.source);
        if let Some(site) = k.site_name.as_deref() {
            let _ = writeln!(md, "site: {site}");
        }
        let _ = writeln!(md, "created: {}", k.created_at);
        let _ = writeln!(md, "---");
        let _ = writeln!(md);
        let _ = writeln!(md, "# {}", k.title);
        let _ = writeln!(md);
        if !k.summary.is_empty() {
            let _ = writeln!(md, "## 摘要");
            let _ = writeln!(md);
            let _ = writeln!(md, "{}", k.summary);
            let _ = writeln!(md);
        }
        let _ = writeln!(md, "## 原文");
        let _ = writeln!(md);
        if original.is_empty() {
            let _ = writeln!(md, "（原文未存档，链接：{}）", k.url);
        } else {
            let _ = writeln!(md, "{original}");
        }

        std::fs::write(&file, md).map_err(|e| format!("写入失败: {e}"))?;
        written += 1;

        let rel = format!(
            "{}/{}",
            folder,
            file.file_name().map(|f| f.to_string_lossy().to_string()).unwrap_or_default()
        );
        let _ = writeln!(index, "- [{}]({})", k.title, rel);
    }

    std::fs::write(root.join("index.md"), index).map_err(|e| format!("写入索引失败: {e}"))?;
    Ok(written)
}

fn now_rfc3339() -> String {
    chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Secs, true)
}