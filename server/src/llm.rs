//! Minimal LLM client for article summarization (OpenAI-compatible chat
//! completion wire format).
//!
//! Configuration (env, all optional):
//!   WEAVINE_LLM_URL   — full chat-completion endpoint URL. Defaults to
//!                       MiniMax's chatcompletion_v2 (the provider this
//!                       deployment uses); any OpenAI-compatible URL works.
//!   WEAVINE_LLM_API_KEY — Bearer key. When unset/empty, `summarize()`
//!                       returns Ok(None) and callers degrade gracefully
//!                       (the feature ships without AI until a key is set).
//!   WEAVINE_LLM_MODEL — model id. Defaults to MiniMax-M3.1-Flash-Preview.
//!
//! Cost note: summarization sends at most ~8k chars of article text; at
//! flash-tier pricing that is fractions of a cent per article.

use serde::Deserialize;
use std::time::Duration;

const DEFAULT_URL: &str = "https://api.minimaxi.com/v1/text/chatcompletion_v2";
const DEFAULT_MODEL: &str = "MiniMax-M3.1-Flash-Preview";
const MAX_ARTICLE_CHARS: usize = 8_000;
const TIMEOUT_SECS: u64 = 30;

fn llm_url() -> String {
    std::env::var("WEAVINE_LLM_URL").unwrap_or_else(|_| DEFAULT_URL.to_string())
}

fn llm_key() -> Option<String> {
    std::env::var("WEAVINE_LLM_API_KEY")
        .ok()
        .map(|k| k.trim().to_string())
        .filter(|k| !k.is_empty())
}

fn llm_model() -> String {
    std::env::var("WEAVINE_LLM_MODEL").unwrap_or_else(|_| DEFAULT_MODEL.to_string())
}

#[derive(Deserialize)]
struct ChatResponse {
    choices: Vec<ChatChoice>,
}

#[derive(Deserialize)]
struct ChatChoice {
    message: ChatMessage,
}

#[derive(Deserialize)]
struct ChatMessage {
    content: Option<String>,
}

/// Summarize an article for the knowledge base. Returns Ok(None) when no LLM
/// key is configured (feature degrades, collection never blocks on AI).
pub async fn summarize_article(title: &str, text: &str) -> Result<Option<String>, String> {
    let Some(key) = llm_key() else {
        return Ok(None);
    };
    let mut body_text: String = text.chars().take(MAX_ARTICLE_CHARS).collect();
    if text.chars().count() > MAX_ARTICLE_CHARS {
        body_text.push_str("…（截断）");
    }
    let prompt = format!(
        "你是一个知识库助手。请为下面这篇文章生成中文摘要，格式：\n\
         一、三句话以内说明这篇文章讲什么、为什么值得存。\n\
         二、最多三条要点，每条一行，以「· 」开头。\n\
         不要输出标题，不要客套话。\n\n标题：{title}\n\n正文：\n{body_text}"
    );
    let payload = serde_json::json!({
        "model": llm_model(),
        "messages": [
            { "role": "user", "content": prompt }
        ],
        "temperature": 0.3,
    });
    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(TIMEOUT_SECS))
        .build()
        .map_err(|e| format!("llm client: {e}"))?;
    let resp = client
        .post(llm_url())
        .header("Authorization", format!("Bearer {key}"))
        .header("Content-Type", "application/json")
        .json(&payload)
        .send()
        .await
        .map_err(|e| format!("llm request: {e}"))?;
    if !resp.status().is_success() {
        let status = resp.status();
        let body = resp.text().await.unwrap_or_default();
        let head: String = body.chars().take(200).collect();
        return Err(format!("llm HTTP {status}: {head}"));
    }
    let parsed: ChatResponse = resp
        .json()
        .await
        .map_err(|e| format!("llm decode: {e}"))?;
    let content = parsed
        .choices
        .first()
        .and_then(|c| c.message.content.clone())
        .unwrap_or_default();
    let trimmed = content.trim().to_string();
    if trimmed.is_empty() {
        Ok(None)
    } else {
        Ok(Some(trimmed))
    }
}
