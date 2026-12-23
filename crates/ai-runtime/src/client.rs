use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;
use tokio_util::sync::CancellationToken;
use vmm_core::error::{AegisError, AegisErrorCode, Result};

use crate::http_sse::{
    HttpParseEvent, HttpSseStreamParser, IncrementalHttpParser, SseEvent, encode_http_request,
};
use crate::privacy::{ParsedUrl, validate_inference_endpoint};
use crate::types::{AiBackendKind, DetectedEndpoint};

/// Default loopback OpenAI-compatible endpoints probed during auto-discovery.
pub const OLLAMA_DEFAULT_URL: &str = "http://localhost:11434/v1";
pub const LM_STUDIO_DEFAULT_URL: &str = "http://localhost:1234/v1";
pub const JAN_DEFAULT_URL: &str = "http://localhost:1337/v1";

/// Single OpenAI-format chat message.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ChatMessage {
    pub role: String,
    pub content: String,
}

/// Request parameters for `/chat/completions`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ChatCompletionRequest {
    pub model: String,
    pub messages: Vec<ChatMessage>,
    pub temperature: Option<f32>,
    pub max_tokens: Option<u32>,
    pub stream: bool,
}

/// Final aggregated response from a streaming chat completion.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ChatCompletionResult {
    pub content: String,
    pub finish_reason: Option<String>,
    pub cancelled: bool,
}

/// Pure-Rust OpenAI-compatible loopback HTTP/SSE client using [`IncrementalHttpParser`]
/// and [`HttpSseStreamParser`].
#[derive(Debug, Clone)]
pub struct LoopbackAiClient {
    probe_timeout: Duration,
    request_timeout: Duration,
}

impl Default for LoopbackAiClient {
    fn default() -> Self {
        Self {
            probe_timeout: Duration::from_millis(600),
            request_timeout: Duration::from_secs(120),
        }
    }
}

impl LoopbackAiClient {
    #[must_use]
    pub fn new(probe_timeout: Duration, request_timeout: Duration) -> Self {
        Self {
            probe_timeout,
            request_timeout,
        }
    }

    /// Discovers reachable local OpenAI-compatible endpoints concurrently.
    pub async fn discover_endpoints(
        &self,
        managed_llama_url: Option<&str>,
        custom_url: Option<&str>,
        api_key: Option<&str>,
        allow_remote: bool,
    ) -> Vec<DetectedEndpoint> {
        let mut results = Vec::new();
        let (ollama, lm_studio, jan) = tokio::join!(
            self.probe_endpoint(
                "ollama",
                AiBackendKind::Ollama,
                "Ollama (local)",
                OLLAMA_DEFAULT_URL,
                api_key,
                allow_remote,
            ),
            self.probe_endpoint(
                "lm-studio",
                AiBackendKind::LmStudio,
                "LM Studio (local)",
                LM_STUDIO_DEFAULT_URL,
                api_key,
                allow_remote,
            ),
            self.probe_endpoint(
                "jan",
                AiBackendKind::Jan,
                "Jan (local)",
                JAN_DEFAULT_URL,
                api_key,
                allow_remote,
            ),
        );
        results.push(ollama);
        results.push(lm_studio);
        results.push(jan);

        if let Some(url) = managed_llama_url
            && !url.trim().is_empty()
        {
            results.push(
                self.probe_endpoint(
                    "managed-llama-server",
                    AiBackendKind::ManagedLlamaServer,
                    "Managed llama-server",
                    url,
                    api_key,
                    allow_remote,
                )
                .await,
            );
        }

        if let Some(url) = custom_url
            && !url.trim().is_empty()
        {
            results.push(
                self.probe_endpoint(
                    "custom",
                    AiBackendKind::OpenAiCompatible,
                    "Custom OpenAI-Compatible",
                    url,
                    api_key,
                    allow_remote,
                )
                .await,
            );
        }
        results
    }

    /// Probes a single endpoint's `/models` route without failing the caller.
    pub async fn probe_endpoint(
        &self,
        id: &str,
        kind: AiBackendKind,
        label: &str,
        base_url: &str,
        api_key: Option<&str>,
        allow_remote: bool,
    ) -> DetectedEndpoint {
        let started = Instant::now();
        match tokio::time::timeout(
            self.probe_timeout,
            self.list_models(base_url, api_key, allow_remote),
        )
        .await
        {
            Ok(Ok(models)) => DetectedEndpoint {
                id: id.to_owned(),
                kind,
                label: label.to_owned(),
                url: base_url.to_owned(),
                reachable: true,
                models,
                latency_ms: Some(started.elapsed().as_millis() as u64),
            },
            _ => DetectedEndpoint {
                id: id.to_owned(),
                kind,
                label: label.to_owned(),
                url: base_url.to_owned(),
                reachable: false,
                models: Vec::new(),
                latency_ms: None,
            },
        }
    }

    /// Calls `GET <base_url>/models` and extracts model IDs from OpenAI `data[].id`.
    pub async fn list_models(
        &self,
        base_url: &str,
        api_key: Option<&str>,
        allow_remote: bool,
    ) -> Result<Vec<String>> {
        let url = join_endpoint_path(base_url, "/models", allow_remote)?;
        ensure_plain_http(&url)?;
        let (status, body) = self
            .send_simple_request(&url, "GET", None, None, api_key)
            .await?;
        if !(200..300).contains(&status) {
            return Err(AegisError::new(
                AegisErrorCode::AI_UNREACHABLE,
                format!("Endpoint returned HTTP {status} for /models."),
                true,
                None,
            ));
        }
        let value: serde_json::Value = serde_json::from_slice(&body)?;
        let models = value
            .get("data")
            .and_then(serde_json::Value::as_array)
            .map(|items| {
                items
                    .iter()
                    .filter_map(|item| item.get("id").and_then(serde_json::Value::as_str))
                    .map(ToOwned::to_owned)
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default();
        Ok(models)
    }

    /// Streams `POST <base_url>/chat/completions`, invoking `on_delta` per token chunk.
    pub async fn chat_completions_stream<F>(
        &self,
        base_url: &str,
        api_key: Option<&str>,
        mut request: ChatCompletionRequest,
        allow_remote: bool,
        cancel: &CancellationToken,
        mut on_delta: F,
    ) -> Result<ChatCompletionResult>
    where
        F: FnMut(&str) + Send,
    {
        request.stream = true;
        let url = join_endpoint_path(base_url, "/chat/completions", allow_remote)?;
        ensure_plain_http(&url)?;
        let body = serde_json::to_vec(&request)?;
        let req_bytes = encode_http_request(
            "POST",
            &url.path_and_query,
            &url.host_header(),
            Some("application/json"),
            Some(&body),
            api_key,
        );

        let mut stream =
            tokio::time::timeout(self.request_timeout, TcpStream::connect(url.connect_addr()))
                .await
                .map_err(|_| {
                    AegisError::new(
                        AegisErrorCode::AI_UNREACHABLE,
                        "Timed out connecting to local AI endpoint.",
                        true,
                        None,
                    )
                })?
                .map_err(|err| {
                    AegisError::new(
                        AegisErrorCode::AI_UNREACHABLE,
                        format!("Failed to connect to AI endpoint '{}': {err}", url.origin()),
                        true,
                        None,
                    )
                })?;

        stream.write_all(&req_bytes).await.map_err(|err| {
            AegisError::new(
                AegisErrorCode::AI_UNREACHABLE,
                format!("Failed writing HTTP request: {err}"),
                true,
                None,
            )
        })?;

        let mut parser = HttpSseStreamParser::new();
        let mut buf = [0u8; 4096];
        let mut content = String::new();
        let mut finish_reason = None;

        loop {
            tokio::select! {
                () = cancel.cancelled() => {
                    return Ok(ChatCompletionResult {
                        content,
                        finish_reason,
                        cancelled: true,
                    });
                }
                read_res = tokio::time::timeout(self.request_timeout, stream.read(&mut buf)) => {
                    let n = read_res
                        .map_err(|_| AegisError::new(
                            AegisErrorCode::AI_UNREACHABLE,
                            "Timed out reading SSE stream from AI endpoint.",
                            true,
                            None,
                        ))?
                        .map_err(|err| AegisError::new(
                            AegisErrorCode::AI_UNREACHABLE,
                            format!("Error reading SSE stream: {err}"),
                            true,
                            None,
                        ))?;
                    if n == 0 {
                        for ev in parser.finish()? {
                            if let SseEvent::Delta { content: d, finish_reason: fr } = ev {
                                if !d.is_empty() {
                                    on_delta(&d);
                                    content.push_str(&d);
                                }
                                if fr.is_some() {
                                    finish_reason = fr;
                                }
                            }
                        }
                        break;
                    }
                    for ev in parser.feed(&buf[..n])? {
                        match ev {
                            SseEvent::Delta { content: d, finish_reason: fr } => {
                                if !d.is_empty() {
                                    on_delta(&d);
                                    content.push_str(&d);
                                }
                                if fr.is_some() {
                                    finish_reason = fr;
                                }
                            }
                            SseEvent::Done => {
                                return Ok(ChatCompletionResult {
                                    content,
                                    finish_reason,
                                    cancelled: false,
                                });
                            }
                        }
                    }
                    if parser.is_done() {
                        break;
                    }
                }
            }
        }

        Ok(ChatCompletionResult {
            content,
            finish_reason,
            cancelled: false,
        })
    }

    /// Sends Ollama's `/api/generate` with `keep_alive: 0` to release model RAM/VRAM immediately.
    pub async fn ollama_unload_model(
        &self,
        base_url: &str,
        model: &str,
        api_key: Option<&str>,
        allow_remote: bool,
    ) -> Result<()> {
        let parsed = validate_inference_endpoint(base_url, allow_remote)?;
        ensure_plain_http(&parsed)?;
        let root_path = parsed
            .path_and_query
            .trim_end_matches('/')
            .strip_suffix("/v1")
            .unwrap_or_else(|| parsed.path_and_query.trim_end_matches('/'));
        let target = ParsedUrl {
            scheme: parsed.scheme,
            host: parsed.host,
            port: parsed.port,
            path_and_query: format!("{}/api/generate", root_path.trim_end_matches('/')),
            is_ipv6: parsed.is_ipv6,
        };
        let payload = serde_json::json!({
            "model": model,
            "keep_alive": 0,
            "stream": false
        });
        let body = serde_json::to_vec(&payload)?;
        let (status, _) = self
            .send_simple_request(
                &target,
                "POST",
                Some("application/json"),
                Some(&body),
                api_key,
            )
            .await?;
        if !(200..300).contains(&status) {
            return Err(AegisError::new(
                AegisErrorCode::AI_UNREACHABLE,
                format!("Ollama /api/generate unload returned HTTP {status}."),
                true,
                None,
            ));
        }
        Ok(())
    }

    async fn send_simple_request(
        &self,
        url: &ParsedUrl,
        method: &str,
        content_type: Option<&str>,
        body: Option<&[u8]>,
        api_key: Option<&str>,
    ) -> Result<(u16, Vec<u8>)> {
        let req_bytes = encode_http_request(
            method,
            &url.path_and_query,
            &url.host_header(),
            content_type,
            body,
            api_key,
        );
        let mut stream =
            tokio::time::timeout(self.request_timeout, TcpStream::connect(url.connect_addr()))
                .await
                .map_err(|_| {
                    AegisError::new(
                        AegisErrorCode::AI_UNREACHABLE,
                        format!("Timed out connecting to '{}'.", url.origin()),
                        true,
                        None,
                    )
                })?
                .map_err(|err| {
                    AegisError::new(
                        AegisErrorCode::AI_UNREACHABLE,
                        format!("Failed connecting to '{}': {err}", url.origin()),
                        true,
                        None,
                    )
                })?;
        stream.write_all(&req_bytes).await.map_err(|err| {
            AegisError::new(
                AegisErrorCode::AI_UNREACHABLE,
                format!("Failed sending HTTP request: {err}"),
                true,
                None,
            )
        })?;

        let mut parser = IncrementalHttpParser::new(false);
        let mut buf = [0u8; 4096];
        let mut status = 0u16;
        let mut out_body = Vec::new();
        let mut done = false;

        while !done {
            let n = tokio::time::timeout(self.request_timeout, stream.read(&mut buf))
                .await
                .map_err(|_| {
                    AegisError::new(
                        AegisErrorCode::AI_UNREACHABLE,
                        "Timed out reading HTTP response.",
                        true,
                        None,
                    )
                })?
                .map_err(|err| {
                    AegisError::new(
                        AegisErrorCode::AI_UNREACHABLE,
                        format!("Error reading HTTP response: {err}"),
                        true,
                        None,
                    )
                })?;
            let events = if n == 0 {
                done = true;
                parser.finish()?
            } else {
                parser.feed(&buf[..n])?
            };
            for ev in events {
                match ev {
                    HttpParseEvent::Headers(meta) => status = meta.status_code,
                    HttpParseEvent::Body(chunk) => out_body.extend_from_slice(&chunk),
                    HttpParseEvent::Done => done = true,
                }
            }
        }
        Ok((status, out_body))
    }
}

fn join_endpoint_path(base_url: &str, suffix: &str, allow_remote: bool) -> Result<ParsedUrl> {
    let mut parsed = validate_inference_endpoint(base_url, allow_remote)?;
    let base_path = parsed.path_and_query.trim_end_matches('/');
    parsed.path_and_query = format!("{base_path}{suffix}");
    Ok(parsed)
}

fn ensure_plain_http(url: &ParsedUrl) -> Result<()> {
    if url.scheme != "http" {
        return Err(AegisError::new(
            AegisErrorCode::UNSUPPORTED_PLATFORM,
            "Direct TCP loopback client supports http:// endpoints only; HTTPS remote TLS requires an optional TLS backend.",
            true,
            Some(
                "Use a local http://127.0.0.1 or http://localhost OpenAI-compatible endpoint."
                    .to_owned(),
            ),
        ));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{Arc, Mutex};
    use tokio::net::TcpListener;

    #[tokio::test]
    async fn client_lists_models_streams_sse_and_sends_ollama_unload()
    -> std::result::Result<(), Box<dyn std::error::Error>> {
        let listener = TcpListener::bind("127.0.0.1:0").await?;
        let port = listener.local_addr()?.port();
        let captured = Arc::new(Mutex::new(Vec::<String>::new()));
        let captured_srv = Arc::clone(&captured);

        let srv = tokio::spawn(async move {
            for _ in 0..3 {
                let Ok((mut sock, _)) = listener.accept().await else {
                    break;
                };
                let mut req_buf = vec![0u8; 4096];
                let Ok(n) = sock.read(&mut req_buf).await else {
                    break;
                };
                let req = String::from_utf8_lossy(&req_buf[..n]).into_owned();
                if let Ok(mut guard) = captured_srv.lock() {
                    guard.push(req.clone());
                }
                let resp = if req.starts_with("GET /v1/models ") {
                    let body = r#"{"data":[{"id":"qwen2.5:3b"},{"id":"gemma3:1b"}]}"#;
                    format!(
                        "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{body}",
                        body.len()
                    )
                } else if req.starts_with("POST /v1/chat/completions ") {
                    let c1 = "data: {\"choices\":[{\"delta\":{\"content\":\"Hello \"}}]}\r\n\r\n";
                    let c2 = "data: {\"choices\":[{\"delta\":{\"content\":\"local!\"},\"finish_reason\":\"stop\"}]}\r\n\r\ndata: [DONE]\r\n\r\n";
                    format!(
                        "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nTransfer-Encoding: chunked\r\n\r\n{:x}\r\n{c1}\r\n{:x}\r\n{c2}\r\n0\r\n\r\n",
                        c1.len(),
                        c2.len()
                    )
                } else if req.starts_with("POST /api/generate ") {
                    let body = r#"{"done":true}"#;
                    format!(
                        "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{body}",
                        body.len()
                    )
                } else {
                    "HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\n\r\n".to_owned()
                };
                // Write in small chunks to exercise incremental TCP parsing.
                for chunk in resp.as_bytes().chunks(13) {
                    let _ = sock.write_all(chunk).await;
                }
            }
        });

        let client = LoopbackAiClient::default();
        let base_url = format!("http://127.0.0.1:{port}/v1");

        let models = client.list_models(&base_url, None, false).await?;
        assert_eq!(models, vec!["qwen2.5:3b", "gemma3:1b"]);

        let mut chunks = Vec::new();
        let cancel = CancellationToken::new();
        let result = client
            .chat_completions_stream(
                &base_url,
                Some("local-token"),
                ChatCompletionRequest {
                    model: "qwen2.5:3b".to_owned(),
                    messages: vec![ChatMessage {
                        role: "user".to_owned(),
                        content: "ping".to_owned(),
                    }],
                    temperature: Some(0.1),
                    max_tokens: Some(32),
                    stream: true,
                },
                false,
                &cancel,
                |delta| chunks.push(delta.to_owned()),
            )
            .await?;

        assert!(!result.cancelled);
        assert_eq!(result.content, "Hello local!");
        assert_eq!(result.finish_reason.as_deref(), Some("stop"));
        assert_eq!(chunks, vec!["Hello ", "local!"]);

        client
            .ollama_unload_model(&base_url, "qwen2.5:3b", None, false)
            .await?;

        srv.await?;
        let guard = captured.lock().map_err(|_| "mutex poisoned")?;
        assert!(guard.iter().any(|r| r.contains("\"keep_alive\":0")));
        Ok(())
    }

    #[tokio::test]
    async fn client_blocks_remote_url_by_default() {
        let client = LoopbackAiClient::default();
        let err = client
            .list_models("http://example.com/v1", None, false)
            .await;
        assert!(err.is_err());
    }
}
