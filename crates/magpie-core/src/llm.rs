use std::time::Instant;

use futures_util::StreamExt;
use magpie_contracts::domain::LlmProviderRecord;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LlmMessage {
    pub role: String,
    pub content: String,
}

#[derive(Debug, Clone, Default)]
pub struct LlmStreamDelta {
    pub content: String,
    pub reasoning: String,
}

#[derive(Debug, Clone, Default)]
pub struct LlmCompletionResult {
    pub content: String,
    pub reasoning: Option<String>,
    pub model: String,
    pub tokens_in: Option<u64>,
    pub tokens_out: Option<u64>,
    pub latency_ms: f64,
    pub ttft_ms: Option<f64>,
}

#[derive(Debug, Clone)]
pub struct ResolvedLlmProvider {
    pub record: LlmProviderRecord,
    pub api_key: String,
}

fn build_http_client() -> Result<reqwest::Client, String> {
    reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(180))
        .build()
        .map_err(|e| format!("build http client failed: {e}"))
}

fn openai_endpoint(base_url: &str, path: &str) -> String {
    let trimmed = base_url.trim().trim_end_matches('/');
    if trimmed.ends_with("/v1") || trimmed.ends_with("/v1/") {
        format!("{trimmed}{path}")
    } else if trimmed.contains("/chat/completions") && path == "/chat/completions" {
        trimmed.to_string()
    } else {
        format!("{trimmed}/v1{path}")
    }
}

fn anthropic_endpoint(base_url: &str) -> String {
    let trimmed = base_url.trim().trim_end_matches('/');
    if trimmed.ends_with("/v1/messages") {
        trimmed.to_string()
    } else if trimmed.ends_with("/v1") {
        format!("{trimmed}/messages")
    } else {
        format!("{trimmed}/v1/messages")
    }
}

/// Streams a chat completion from an OpenAI-compatible or Anthropic-compatible provider.
pub async fn stream_chat_completion<F>(
    provider: &ResolvedLlmProvider,
    model_override: Option<&str>,
    messages: &[LlmMessage],
    reasoning_effort: Option<&str>,
    mut on_delta: F,
) -> Result<LlmCompletionResult, String>
where
    F: FnMut(LlmStreamDelta),
{
    let model = model_override
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(provider.record.default_model.trim())
        .to_string();
    if model.is_empty() {
        return Err("no model configured for LLM provider".to_string());
    }
    if provider.record.base_url.trim().is_empty() {
        return Err("LLM provider baseUrl is empty".to_string());
    }

    let client = build_http_client()?;
    let started = Instant::now();
    let mut ttft_ms: Option<f64> = None;

    if provider.record.kind == "anthropic" {
        let mut system_parts = Vec::new();
        let mut chat_msgs = Vec::new();
        for m in messages {
            if m.role == "system" {
                system_parts.push(m.content.clone());
            } else {
                let role = if m.role == "assistant" { "assistant" } else { "user" };
                chat_msgs.push(json!({ "role": role, "content": m.content }));
            }
        }
        let mut body = json!({
            "model": model,
            "max_tokens": 4096,
            "stream": true,
            "messages": chat_msgs,
        });
        if !system_parts.is_empty() {
            body["system"] = Value::String(system_parts.join("\n\n"));
        }
        let body_bytes = serde_json::to_vec(&body).map_err(|e| e.to_string())?;
        let url = anthropic_endpoint(&provider.record.base_url);
        let mut req = client
            .post(&url)
            .header("content-type", "application/json")
            .header("anthropic-version", "2023-06-01");
        if !provider.api_key.is_empty() {
            req = req.header("x-api-key", provider.api_key.trim());
        }
        let resp = req
            .body(body_bytes)
            .send()
            .await
            .map_err(|e| format!("LLM request failed: {e}"))?;
        let status = resp.status();
        if !status.is_success() {
            let err_body = resp.text().await.unwrap_or_default();
            return Err(format!("LLM HTTP {status}: {}", truncate_err(&err_body)));
        }

        let content_type = resp
            .headers()
            .get(reqwest::header::CONTENT_TYPE)
            .and_then(|v| v.to_str().ok())
            .unwrap_or("")
            .to_ascii_lowercase();

        let mut content = String::new();
        let mut reasoning = String::new();
        let mut tokens_in: Option<u64> = None;
        let mut tokens_out: Option<u64> = None;

        if !content_type.contains("text/event-stream") {
            let txt = resp.text().await.map_err(|e| e.to_string())?;
            if let Ok(v) = serde_json::from_str::<Value>(&txt) {
                if let Some(arr) = v.get("content").and_then(|c| c.as_array()) {
                    for part in arr {
                        if let Some(t) = part.get("text").and_then(|x| x.as_str()) {
                            content.push_str(t);
                        } else if let Some(th) = part.get("thinking").and_then(|x| x.as_str()) {
                            reasoning.push_str(th);
                        }
                    }
                }
                tokens_in = v.pointer("/usage/input_tokens").and_then(|x| x.as_u64());
                tokens_out = v.pointer("/usage/output_tokens").and_then(|x| x.as_u64());
                if !content.is_empty() || !reasoning.is_empty() {
                    ttft_ms = Some(started.elapsed().as_secs_f64() * 1000.0);
                    on_delta(LlmStreamDelta {
                        content: content.clone(),
                        reasoning: reasoning.clone(),
                    });
                }
            }
        } else {
            let mut stream = resp.bytes_stream();
            let mut buf = String::new();
            while let Some(chunk_res) = stream.next().await {
                let chunk = chunk_res.map_err(|e| format!("stream read failed: {e}"))?;
                buf.push_str(&String::from_utf8_lossy(&chunk));
                while let Some(nl) = buf.find('\n') {
                    let line = buf[..nl].trim().to_string();
                    buf.drain(..=nl);
                    let Some(data) = line.strip_prefix("data:") else {
                        continue;
                    };
                    let data = data.trim();
                    if data.is_empty() || data == "[DONE]" {
                        continue;
                    }
                    let Ok(ev) = serde_json::from_str::<Value>(data) else {
                        continue;
                    };
                    if let Some(inp) = ev.pointer("/message/usage/input_tokens").and_then(|x| x.as_u64()) {
                        tokens_in = Some(inp);
                    }
                    if let Some(out) = ev.pointer("/usage/output_tokens").and_then(|x| x.as_u64()) {
                        tokens_out = Some(out);
                    }
                    let d_text = ev
                        .pointer("/delta/text")
                        .and_then(|x| x.as_str())
                        .unwrap_or("");
                    let d_think = ev
                        .pointer("/delta/thinking")
                        .and_then(|x| x.as_str())
                        .unwrap_or("");
                    if !d_text.is_empty() || !d_think.is_empty() {
                        if ttft_ms.is_none() {
                            ttft_ms = Some(started.elapsed().as_secs_f64() * 1000.0);
                        }
                        content.push_str(d_text);
                        reasoning.push_str(d_think);
                        on_delta(LlmStreamDelta {
                            content: d_text.to_string(),
                            reasoning: d_think.to_string(),
                        });
                    }
                }
            }
        }

        return Ok(LlmCompletionResult {
            content,
            reasoning: (!reasoning.is_empty()).then_some(reasoning),
            model,
            tokens_in,
            tokens_out,
            latency_ms: started.elapsed().as_secs_f64() * 1000.0,
            ttft_ms,
        });
    }

    // OpenAI compatible
    let mut body = json!({
        "model": model,
        "messages": messages,
        "stream": true,
        "stream_options": { "include_usage": true },
    });
    if let Some(eff) = reasoning_effort.map(str::trim).filter(|s| !s.is_empty()) {
        body["reasoning_effort"] = Value::String(eff.to_string());
    }
    let body_bytes = serde_json::to_vec(&body).map_err(|e| e.to_string())?;
    let url = openai_endpoint(&provider.record.base_url, "/chat/completions");
    let mut req = client.post(&url).header("content-type", "application/json");
    if !provider.api_key.is_empty() {
        req = req.header("authorization", format!("Bearer {}", provider.api_key.trim()));
    }
    let resp = req
        .body(body_bytes)
        .send()
        .await
        .map_err(|e| format!("LLM request failed: {e}"))?;
    let status = resp.status();
    if !status.is_success() {
        let err_body = resp.text().await.unwrap_or_default();
        return Err(format!("LLM HTTP {status}: {}", truncate_err(&err_body)));
    }

    let content_type = resp
        .headers()
        .get(reqwest::header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("")
        .to_ascii_lowercase();

    let mut content = String::new();
    let mut reasoning = String::new();
    let mut tokens_in: Option<u64> = None;
    let mut tokens_out: Option<u64> = None;

    if !content_type.contains("text/event-stream") {
        let txt = resp.text().await.map_err(|e| e.to_string())?;
        if let Ok(v) = serde_json::from_str::<Value>(&txt) {
            if let Some(msg) = v.pointer("/choices/0/message/content").and_then(|x| x.as_str()) {
                content.push_str(msg);
            }
            if let Some(rc) = v
                .pointer("/choices/0/message/reasoning_content")
                .and_then(|x| x.as_str())
            {
                reasoning.push_str(rc);
            }
            tokens_in = v.pointer("/usage/prompt_tokens").and_then(|x| x.as_u64());
            tokens_out = v.pointer("/usage/completion_tokens").and_then(|x| x.as_u64());
            if !content.is_empty() || !reasoning.is_empty() {
                ttft_ms = Some(started.elapsed().as_secs_f64() * 1000.0);
                on_delta(LlmStreamDelta {
                    content: content.clone(),
                    reasoning: reasoning.clone(),
                });
            }
        }
    } else {
        let mut stream = resp.bytes_stream();
        let mut buf = String::new();
        while let Some(chunk_res) = stream.next().await {
            let chunk = chunk_res.map_err(|e| format!("stream read failed: {e}"))?;
            buf.push_str(&String::from_utf8_lossy(&chunk));
            while let Some(nl) = buf.find('\n') {
                let line = buf[..nl].trim().to_string();
                buf.drain(..=nl);
                let Some(data) = line.strip_prefix("data:") else {
                    continue;
                };
                let data = data.trim();
                if data.is_empty() || data == "[DONE]" {
                    continue;
                }
                let Ok(ev) = serde_json::from_str::<Value>(data) else {
                    continue;
                };
                if let Some(inp) = ev.pointer("/usage/prompt_tokens").and_then(|x| x.as_u64()) {
                    tokens_in = Some(inp);
                }
                if let Some(out) = ev.pointer("/usage/completion_tokens").and_then(|x| x.as_u64()) {
                    tokens_out = Some(out);
                }
                let d_text = ev
                    .pointer("/choices/0/delta/content")
                    .and_then(|x| x.as_str())
                    .unwrap_or("");
                let d_reason = ev
                    .pointer("/choices/0/delta/reasoning_content")
                    .or_else(|| ev.pointer("/choices/0/delta/reasoning"))
                    .and_then(|x| x.as_str())
                    .unwrap_or("");
                if !d_text.is_empty() || !d_reason.is_empty() {
                    if ttft_ms.is_none() {
                        ttft_ms = Some(started.elapsed().as_secs_f64() * 1000.0);
                    }
                    content.push_str(d_text);
                    reasoning.push_str(d_reason);
                    on_delta(LlmStreamDelta {
                        content: d_text.to_string(),
                        reasoning: d_reason.to_string(),
                    });
                }
            }
        }
    }

    Ok(LlmCompletionResult {
        content,
        reasoning: (!reasoning.is_empty()).then_some(reasoning),
        model,
        tokens_in,
        tokens_out,
        latency_ms: started.elapsed().as_secs_f64() * 1000.0,
        ttft_ms,
    })
}

pub async fn complete_chat(
    provider: &ResolvedLlmProvider,
    model_override: Option<&str>,
    messages: &[LlmMessage],
    reasoning_effort: Option<&str>,
) -> Result<LlmCompletionResult, String> {
    stream_chat_completion(provider, model_override, messages, reasoning_effort, |_| {}).await
}

pub async fn test_provider_connection(provider: &ResolvedLlmProvider) -> Result<String, String> {
    let probe = vec![LlmMessage {
        role: "user".to_string(),
        content: "Reply with OK".to_string(),
    }];
    let res = complete_chat(provider, None, &probe, None).await?;
    Ok(format!(
        "Connected ({} · {:.0}ms · {} chars)",
        res.model,
        res.latency_ms,
        res.content.chars().count()
    ))
}

fn truncate_err(raw: &str) -> String {
    let trimmed = raw.trim();
    if trimmed.chars().count() <= 240 {
        trimmed.to_string()
    } else {
        format!("{}...", trimmed.chars().take(240).collect::<String>())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::routing::post;
    use axum::{Json, Router};
    use tokio::net::TcpListener;

    #[tokio::test]
    async fn streams_openai_sse_chunks_and_usage() {
        async fn mock_openai() -> impl axum::response::IntoResponse {
            let sse = concat!(
                "data: {\"choices\":[{\"delta\":{\"reasoning_content\":\"think \"}}]}\n\n",
                "data: {\"choices\":[{\"delta\":{\"content\":\"Hello \"}}]}\n\n",
                "data: {\"choices\":[{\"delta\":{\"content\":\"World\"}}],\"usage\":{\"prompt_tokens\":12,\"completion_tokens\":5}}\n\n",
                "data: [DONE]\n\n"
            );
            (
                [(axum::http::header::CONTENT_TYPE, "text/event-stream")],
                sse,
            )
        }

        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let app = Router::new().route("/v1/chat/completions", post(mock_openai));
        let srv = tokio::spawn(async move {
            let _ = axum::serve(listener, app).await;
        });

        let provider = ResolvedLlmProvider {
            record: LlmProviderRecord {
                id: "prov_test".to_string(),
                name: "Test OpenAI".to_string(),
                kind: "openai".to_string(),
                base_url: format!("http://{addr}"),
                default_model: "gpt-4.1".to_string(),
                models: vec!["gpt-4.1".to_string()],
                has_api_key: true,
                enabled: true,
                created_at: 0,
                updated_at: 0,
            },
            api_key: "sk-test".to_string(),
        };

        let mut chunks = Vec::new();
        let res = stream_chat_completion(
            &provider,
            None,
            &[LlmMessage {
                role: "user".to_string(),
                content: "hi".to_string(),
            }],
            Some("high"),
            |d| {
                if !d.content.is_empty() {
                    chunks.push(d.content);
                }
            },
        )
        .await
        .unwrap();

        assert_eq!(res.content, "Hello World");
        assert_eq!(res.reasoning.as_deref(), Some("think "));
        assert_eq!(res.tokens_in, Some(12));
        assert_eq!(res.tokens_out, Some(5));
        assert_eq!(chunks, vec!["Hello ", "World"]);
        srv.abort();
    }

    #[tokio::test]
    async fn streams_anthropic_sse_chunks_and_usage() {
        async fn mock_anthropic(Json(_body): Json<Value>) -> impl axum::response::IntoResponse {
            let sse = concat!(
                "data: {\"type\":\"message_start\",\"message\":{\"usage\":{\"input_tokens\":21}}}\n\n",
                "data: {\"type\":\"content_block_delta\",\"delta\":{\"type\":\"thinking_delta\",\"thinking\":\"step1\"}}\n\n",
                "data: {\"type\":\"content_block_delta\",\"delta\":{\"type\":\"text_delta\",\"text\":\"Hi \"}}\n\n",
                "data: {\"type\":\"content_block_delta\",\"delta\":{\"type\":\"text_delta\",\"text\":\"Claude\"}}\n\n",
                "data: {\"type\":\"message_delta\",\"usage\":{\"output_tokens\":9}}\n\n"
            );
            (
                [(axum::http::header::CONTENT_TYPE, "text/event-stream")],
                sse,
            )
        }

        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let app = Router::new().route("/v1/messages", post(mock_anthropic));
        let srv = tokio::spawn(async move {
            let _ = axum::serve(listener, app).await;
        });

        let provider = ResolvedLlmProvider {
            record: LlmProviderRecord {
                id: "prov_ant".to_string(),
                name: "Test Anthropic".to_string(),
                kind: "anthropic".to_string(),
                base_url: format!("http://{addr}"),
                default_model: "claude-sonnet-4-5".to_string(),
                models: vec!["claude-sonnet-4-5".to_string()],
                has_api_key: true,
                enabled: true,
                created_at: 0,
                updated_at: 0,
            },
            api_key: "sk-ant".to_string(),
        };

        let res = complete_chat(
            &provider,
            None,
            &[LlmMessage {
                role: "user".to_string(),
                content: "hi".to_string(),
            }],
            None,
        )
        .await
        .unwrap();

        assert_eq!(res.content, "Hi Claude");
        assert_eq!(res.reasoning.as_deref(), Some("step1"));
        assert_eq!(res.tokens_in, Some(21));
        assert_eq!(res.tokens_out, Some(9));
        srv.abort();
    }
}
