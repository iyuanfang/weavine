//! Server-side URL fetch + readable-text extraction for the knowledge base.
//!
//! Ported from the proven desktop implementation
//! (`src-tauri/src/commands/knowledge.rs::fetch_article` and friends) so the
//! web/wap path and the desktop path produce identical extractions — same
//! special-casing for 公众号 `#js_content`, same entity decoding, same
//! no-scraper-dependency regex approach (`regex` is already a server dep).

use std::time::Duration;

const MAX_HTML_BYTES: usize = 4 * 1024 * 1024;
const USER_AGENT: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/124.0 Safari/537.36";

pub struct Extracted {
    pub title: String,
    pub site_name: String,
    pub text: String,
}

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
    let Ok(re) = regex::Regex::new(r"(?i)<div\b[^>]*>|</div\s*>") else {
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

fn decode_entities(input: &str) -> String {
    let mut out = input.replace("&nbsp;", " ").replace("&amp;", "&");
    out = out
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&#39;", "'")
        .replace("&mdash;", "—");
    // Numeric entities (&#NNN; / &#xHH;): targeted pass.
    let mut cleaned = String::with_capacity(out.len());
    let mut rest = out.as_str();
    while let Some(pos) = rest.find("&#") {
        cleaned.push_str(&rest[..pos]);
        rest = &rest[pos..];
        let end = rest.find(';');
        match end.and_then(|e| {
            if e <= 8 {
                rest[2..e].parse::<u32>().ok()
            } else {
                None
            }
        }) {
            Some(cp) if (32..=0x10FFFF).contains(&cp) => {
                if let Some(ch) = char::from_u32(cp) {
                    cleaned.push(ch);
                }
                rest = &rest[rest.find(';').unwrap_or(0) + 1..];
            }
            _ => {
                cleaned.push_str("&#");
                rest = &rest[2..];
            }
        }
    }
    cleaned.push_str(rest);
    cleaned
}

/// Extract readable article text from an HTML page. 公众号 stores the body in
/// `#js_content`; prefer that region, fall back to the whole document.
pub fn html_to_text(html: &str) -> String {
    let region = js_content_region(html);
    let strip = |pattern: &str, text: &str| -> String {
        regex::Regex::new(pattern)
            .map(|re| re.replace_all(text, " ").to_string())
            .unwrap_or_else(|_| text.to_string())
    };
    let mut text = strip(r"(?is)<script[^>]*>.*?</script>", region);
    text = strip(r"(?is)<style[^>]*>.*?</style>", &text);
    text = strip(r"(?s)<!--.*?-->", &text);
    let breaks = regex::Regex::new(r"(?i)<br\s*/?>|</(?:p|div|section|li|h[1-6])>").unwrap();
    text = breaks.replace_all(&text, "\n").to_string();
    text = strip(r"(?s)<[^>]*>", &text);
    text = decode_entities(&text);
    text.lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .collect::<Vec<_>>()
        .join("\n")
}

pub fn site_name_from_url(url: &str) -> Option<String> {
    let rest = url.split("://").nth(1).unwrap_or(url);
    let host = rest.split('/').next().unwrap_or(rest);
    let host = host.split('@').last().unwrap_or(host);
    if host.is_empty() {
        None
    } else {
        Some(host.to_string())
    }
}

pub fn extract_title(html: &str) -> Option<String> {
    let patterns = [
        r#"(?is)<meta[^>]+property=["']og:title["'][^>]+content=["']([^"']+)["']"#,
        r#"(?is)<meta[^>]+content=["']([^"']+)["'][^>]+property=["']og:title["']"#,
        r#"(?is)<meta[^>]+name=["']description["'][^>]+content=["']([^"']{4,120})["']"#,
        r"(?is)<h1[^>]*>\s*([^<]{2,120})\s*</h1>",
        r"(?is)<title[^>]*>\s*([^<]+?)\s*</title>",
    ];
    for pattern in patterns {
        if let Ok(re) = regex::Regex::new(pattern) {
            if let Some(caps) = re.captures(html) {
                let title = decode_entities(caps[1].trim());
                let title = title
                    .replace(" - 微信公众平台", "")
                    .replace("_手机搜狐网", "")
                    .trim()
                    .to_string();
                if !title.is_empty() {
                    return Some(title);
                }
            }
        }
    }
    None
}

/// Fetch a URL and extract {title, site_name, text}. Enforces http(s), 20s
/// timeout and a 4MB read cap.
pub async fn fetch_article(url: &str) -> Result<Extracted, String> {
    if !(url.starts_with("https://") || url.starts_with("http://")) {
        return Err("链接必须以 http:// 或 https:// 开头".to_string());
    }
    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(20))
        .build()
        .map_err(|e| format!("client: {e}"))?;
    let response = client
        .get(url)
        .header("User-Agent", USER_AGENT)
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
    let html = String::from_utf8_lossy(&bytes[..bytes.len().min(MAX_HTML_BYTES)]).to_string();
    let text = html_to_text(&html);
    if text.is_empty() {
        return Err("页面没有可提取的正文".to_string());
    }
    Ok(Extracted {
        title: extract_title(&html).unwrap_or_else(|| url.to_string()),
        site_name: site_name_from_url(url).unwrap_or_default(),
        text,
    })
}
