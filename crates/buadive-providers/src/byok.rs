use crate::twice::{first_of_two, Waits};
use crate::types::{TurnDelta, TurnRequest, TurnResponse};
use anyhow::{anyhow, Result};
use buadive_core::{ByokConfig, ProviderKind, ReasoningEffort};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::sync::Arc;
use std::time::{Duration, Instant};
use tokio::sync::{mpsc, Mutex, Notify};

/// Questions are kept without their screens, so a long conversation stays short.
pub const MAX_BYOK_HISTORY_TURNS: usize = 24;

#[derive(Debug, Clone, Default)]
struct ByokSession {
    /// Names this conversation to OpenCode Go. A new conversation gets a new one.
    id: String,
    model: String,
    system_prompt: String,
    /// Multi-turn `(user_text, assistant_text)` history (prior images omitted to keep payloads fast
    /// while preserving full step memory and prompt prefix KV-cache!).
    turns: Vec<(String, String)>,
}

/// Persistent HTTP/2 keep-alive BYOK client with multi-turn session history, Anthropic prompt
/// caching, live SSE streaming, effort forwarding, and instant cancellation across OpenAI,
/// Anthropic, and Gemini REST APIs.
pub struct WarmByokClient {
    http: reqwest::Client,
    /// When the connection to the model was last used or opened.
    used: std::sync::Mutex<Option<Instant>>,
    sessions: Arc<Mutex<HashMap<ProviderKind, ByokSession>>>,
    cancel_notify: Arc<Notify>,
    waits: Waits,
    /// Whether a question goes out again if its answer is late. Not when models are compared.
    pub(crate) asks_twice: bool,
}

impl Default for WarmByokClient {
    fn default() -> Self {
        Self::new()
    }
}

impl WarmByokClient {
    pub fn new() -> Self {
        let http = reqwest::Client::builder()
            // One connection for everything, kept open between two requests of the user. Opening one
            // costs three round trips, and without HTTP/2 every interrupted answer closed it.
            .pool_idle_timeout(Duration::from_secs(600))
            .http2_keep_alive_interval(Duration::from_secs(20))
            .http2_keep_alive_timeout(Duration::from_secs(5))
            .http2_keep_alive_while_idle(true)
            .pool_max_idle_per_host(4)
            .tcp_keepalive(Duration::from_secs(30))
            .connect_timeout(Duration::from_secs(10))
            .timeout(Duration::from_secs(60))
            .build()
            .unwrap_or_else(|_| reqwest::Client::new());
        Self {
            http,
            used: std::sync::Mutex::new(None),
            sessions: Arc::new(Mutex::new(HashMap::new())),
            cancel_notify: Arc::new(Notify::new()),
            waits: Waits::default(),
            asks_twice: true,
        }
    }

    /// Opens the connection while the user is still speaking, if it may have been closed since.
    pub async fn open_connection(&self, kind: &ProviderKind, byok: &ByokConfig) {
        let base = match kind {
            ProviderKind::OpenCodeGo => crate::opencode_go::BASE,
            ProviderKind::OpenAiByok if byok.openai_base_url.trim().is_empty() => "https://api.openai.com/v1",
            ProviderKind::OpenAiByok => byok.openai_base_url.trim(),
            ProviderKind::AnthropicByok if byok.anthropic_base_url.trim().is_empty() => "https://api.anthropic.com",
            ProviderKind::AnthropicByok => byok.anthropic_base_url.trim(),
            _ => return,
        };
        {
            let mut used = self.used.lock().unwrap_or_else(|e| e.into_inner());
            // A server on this computer needs no time to connect.
            if used.is_some_and(|at| at.elapsed() < Duration::from_secs(45)) || !base.starts_with("https://") {
                return;
            }
            *used = Some(Instant::now());
        }
        // Whatever it answers, the connection is there now. Nothing about the user is sent.
        let _ = self.http.head(base).header(reqwest::header::USER_AGENT, crate::opencode_go::USER_AGENT).timeout(Duration::from_secs(5)).send().await;
    }

    pub fn cancel_inflight(&self) {
        self.cancel_notify.notify_waiters();
    }

    pub async fn reset_session(&self, kind: &ProviderKind) {
        self.sessions.lock().await.remove(kind);
    }

    /// Runs a stateless, lock-free sidecar prompt over the existing HTTP/2 pool (used for
    /// background pre-compaction without touching the active session's history or cancel signal).
    pub async fn run_sidecar_prompt(
        &self,
        kind: &ProviderKind,
        byok: &ByokConfig,
        model: &str,
        effort: ReasoningEffort,
        system_prompt: &str,
        prompt: &str,
    ) -> Result<String> {
        let req = TurnRequest {
            system_prompt: system_prompt.to_string(),
            prompt: prompt.to_string(),
            images: Vec::new(),
            model: model.to_string(),
            effort,
            new_session: true,
        };
        let empty: Vec<(String, String)> = Vec::new();
        let (raw_text, _) = match kind {
            ProviderKind::OpenAiByok => self.send_openai(byok, &new_id(), &req, &empty, None).await?,
            ProviderKind::AnthropicByok => self.send_anthropic(byok, &req, &empty, None).await?,
            ProviderKind::GeminiByok => self.send_gemini(byok, &req, &empty, None).await?,
            ProviderKind::OpenCodeGo => self.send_openai_to(crate::opencode_go::BASE, crate::opencode_go::key(byok)?, &new_id(), &req, &empty, None).await?,
            _ => return Err(anyhow!("not a BYOK provider")),
        };
        Ok(raw_text.trim().to_string())
    }

    pub async fn send_turn(
        &self,
        kind: &ProviderKind,
        byok: &ByokConfig,
        req: &TurnRequest,
        delta_tx: Option<mpsc::UnboundedSender<TurnDelta>>,
    ) -> Result<TurnResponse> {
        let started = Instant::now();
        *self.used.lock().unwrap_or_else(|e| e.into_inner()) = Some(started);
        let (history, session) = {
            let mut guard = self.sessions.lock().await;
            let entry = guard.entry(kind.clone()).or_default();
            if req.new_session
                || entry.model != req.model
                || entry.system_prompt != req.system_prompt
            {
                entry.model = req.model.clone();
                entry.system_prompt = req.system_prompt.clone();
                entry.turns.clear();
                entry.id = new_id();
            }
            (entry.turns.clone(), entry.id.clone())
        };

        let (session, history) = (&session, &history);
        let ask = |tx: mpsc::UnboundedSender<TurnDelta>, again: bool| async move {
            // Under another name it may be answered by another server than the one that is stuck.
            let session = if again { &new_id() } else { session };
            let tx = Some(&tx);
            match kind {
                ProviderKind::OpenAiByok => self.send_openai(byok, session, req, history, tx).await,
                ProviderKind::OpenCodeGo => {
                    self.send_openai_to(crate::opencode_go::BASE, crate::opencode_go::key(byok)?, session, req, history, tx).await
                }
                ProviderKind::AnthropicByok => self.send_anthropic(byok, req, history, tx).await,
                ProviderKind::GeminiByok => self.send_gemini(byok, req, history, tx).await,
                _ => Err(anyhow!("not a BYOK provider")),
            }
        };
        let quick = matches!(req.effort, ReasoningEffort::Off | ReasoningEffort::Low);
        let late = if self.asks_twice { self.waits.late(&req.model, quick) } else { Duration::from_secs(600) };

        let cancel = self.cancel_notify.notified();
        let (answer, wait) = tokio::select! {
            biased;
            _ = cancel => return Err(anyhow!("BYOK request cancelled")),
            res = first_of_two(ask, delta_tx.as_ref(), late) => res,
        };
        let (raw_text, thoughts) = answer?;
        self.waits.add(&req.model, wait);

        // Persist compact multi-turn record for KV-cache & action memory on subsequent steps
        if !raw_text.trim().is_empty() {
            let mut guard = self.sessions.lock().await;
            let entry = guard.entry(kind.clone()).or_default();
            entry.turns.push((crate::types::remembered(&req.prompt, req.images.len()), raw_text.clone()));
            if entry.turns.len() > MAX_BYOK_HISTORY_TURNS {
                let drop_n = entry.turns.len() - MAX_BYOK_HISTORY_TURNS;
                entry.turns.drain(0..drop_n);
            }
        }

        Ok(TurnResponse {
            raw_text,
            thoughts,
            elapsed_ms: started.elapsed().as_millis() as u64,
        })
    }

    async fn send_openai(
        &self,
        byok: &ByokConfig,
        session: &str,
        req: &TurnRequest,
        history: &[(String, String)],
        delta_tx: Option<&mpsc::UnboundedSender<TurnDelta>>,
    ) -> Result<(String, String)> {
        let key = byok.openai_api_key.trim();
        if key.is_empty() {
            return Err(anyhow!("OpenAI API key is empty — set it in Settings"));
        }
        let base = if byok.openai_base_url.trim().is_empty() {
            "https://api.openai.com/v1"
        } else {
            byok.openai_base_url.trim_end_matches('/')
        };
        self.send_openai_to(base, key, session, req, history, delta_tx).await
    }

    /// OpenAI's format at any address. OpenCode Go is told apart by its address, so a setup
    /// made under OpenAI works too.
    async fn send_openai_to(
        &self,
        base: &str,
        key: &str,
        session: &str,
        req: &TurnRequest,
        history: &[(String, String)],
        delta_tx: Option<&mpsc::UnboundedSender<TurnDelta>>,
    ) -> Result<(String, String)> {
        self.send_chat(base, key, buadive_core::config::is_opencode_url(base).then_some(session), req, history, delta_tx).await
    }

    async fn send_chat(
        &self,
        base: &str,
        key: &str,
        go_session: Option<&str>,
        req: &TurnRequest,
        history: &[(String, String)],
        delta_tx: Option<&mpsc::UnboundedSender<TurnDelta>>,
    ) -> Result<(String, String)> {
        let blind = go_session.is_some() && !crate::opencode_go::sees_pictures(&req.model);

        let mut messages: Vec<Value> = Vec::with_capacity(history.len() * 2 + 2);
        if !req.system_prompt.is_empty() {
            messages.push(json!({ "role": "system", "content": req.system_prompt }));
        }
        for (u, a) in history {
            messages.push(json!({ "role": "user", "content": u }));
            messages.push(json!({ "role": "assistant", "content": a }));
        }
        if blind && !req.images.is_empty() {
            messages.push(json!({ "role": "user", "content": format!("{}\n[NO PICTURE]: this model only reads text, so the picture was left out. Go by the UI list and never guess coordinates.", req.prompt) }));
        } else if req.images.is_empty() {
            messages.push(json!({ "role": "user", "content": req.prompt }));
        } else {
            let mut user_parts = vec![json!({ "type": "text", "text": req.prompt })];
            for img in &req.images {
                let detail = if img.base64_data.len() <= 24_000 { "low" } else { "auto" };
                user_parts.push(json!({
                    "type": "image_url",
                    "image_url": {
                        "url": format!("data:{};base64,{}", img.mime_type, img.base64_data),
                        "detail": detail
                    }
                }));
            }
            messages.push(json!({ "role": "user", "content": user_parts }));
        }

        let mut body = json!({
            "model": req.model,
            "messages": messages,
            "stream": true
        });
        if go_session.is_some() {
            if let Some(effort) = crate::opencode_go::effort(&req.model, req.effort) {
                body["reasoning_effort"] = json!(effort);
            }
        } else if is_openai_reasoning_model(&req.model) {
            body["reasoning_effort"] = json!(req.effort.as_str());
        } else {
            body["temperature"] = json!(0.1);
        }

        let post = |body: &Value| {
            let request = self.http.post(format!("{}/chat/completions", base)).bearer_auth(key).json(body);
            match go_session {
                Some(session) => crate::opencode_go::identify(request, session),
                None => request,
            }
        };
        // Models that always think. Asking them for less again would cost a refusal every time.
        static ALWAYS_THINK: std::sync::Mutex<Vec<String>> = std::sync::Mutex::new(Vec::new());
        let known = || ALWAYS_THINK.lock().unwrap_or_else(|e| e.into_inner());
        if go_session.is_some() && body["reasoning_effort"] == "none" && known().contains(&req.model) {
            body.as_object_mut().map(|b| b.remove("reasoning_effort"));
        }
        let mut resp = post(&body).send().await?;
        // Models change what they accept. Thinking after all is better than no answer.
        if go_session.is_some() && resp.status() == reqwest::StatusCode::BAD_REQUEST && body["reasoning_effort"] == "none" {
            known().push(req.model.clone());
            body.as_object_mut().map(|b| b.remove("reasoning_effort"));
            resp = post(&body).send().await?;
        }
        let resp = crate::opencode_go::accepted(resp).await?;

        read_sse_or_json(resp, SseVendor::OpenAi, delta_tx).await
    }

    async fn send_anthropic(
        &self,
        byok: &ByokConfig,
        req: &TurnRequest,
        history: &[(String, String)],
        delta_tx: Option<&mpsc::UnboundedSender<TurnDelta>>,
    ) -> Result<(String, String)> {
        let key = byok.anthropic_api_key.trim();
        if key.is_empty() {
            return Err(anyhow!("Anthropic API key is empty — set it in Settings"));
        }
        let base = if byok.anthropic_base_url.trim().is_empty() {
            "https://api.anthropic.com"
        } else {
            byok.anthropic_base_url.trim_end_matches('/')
        };
        let endpoint = if base.ends_with("/v1") {
            format!("{}/messages", base)
        } else {
            format!("{}/v1/messages", base)
        };

        let mut messages: Vec<Value> = Vec::with_capacity(history.len() * 2 + 1);
        for (u, a) in history {
            messages.push(json!({ "role": "user", "content": u }));
            messages.push(json!({ "role": "assistant", "content": a }));
        }
        let mut content = Vec::with_capacity(req.images.len() + 1);
        for img in &req.images {
            content.push(json!({
                "type": "image",
                "source": {
                    "type": "base64",
                    "media_type": img.mime_type,
                    "data": img.base64_data
                }
            }));
        }
        content.push(json!({ "type": "text", "text": req.prompt }));
        messages.push(json!({ "role": "user", "content": content }));

        // Mark system prompt with Anthropic ephemeral prompt caching for ~90% TTFT/token savings!
        let mut body = json!({
            "model": req.model,
            "max_tokens": 4096,
            "stream": true,
            "messages": messages
        });
        if !req.system_prompt.is_empty() {
            body["system"] = json!([{
                "type": "text",
                "text": req.system_prompt,
                "cache_control": { "type": "ephemeral" }
            }]);
        }

        let resp = self
            .http
            .post(endpoint)
            .header("x-api-key", key)
            .header("anthropic-version", "2023-06-01")
            .json(&body)
            .send()
            .await?
            .error_for_status()?;

        read_sse_or_json(resp, SseVendor::Anthropic, delta_tx).await
    }

    async fn send_gemini(
        &self,
        byok: &ByokConfig,
        req: &TurnRequest,
        history: &[(String, String)],
        delta_tx: Option<&mpsc::UnboundedSender<TurnDelta>>,
    ) -> Result<(String, String)> {
        let key = byok.gemini_api_key.trim();
        if key.is_empty() {
            return Err(anyhow!("Gemini API key is empty — set it in Settings"));
        }
        let base = if byok.gemini_base_url.trim().is_empty() {
            "https://generativelanguage.googleapis.com"
        } else {
            byok.gemini_base_url.trim_end_matches('/')
        };

        let mut contents: Vec<Value> = Vec::with_capacity(history.len() * 2 + 1);
        for (u, a) in history {
            contents.push(json!({ "role": "user", "parts": [{ "text": u }] }));
            contents.push(json!({ "role": "model", "parts": [{ "text": a }] }));
        }
        let mut parts = Vec::with_capacity(req.images.len() + 1);
        for img in &req.images {
            parts.push(json!({
                "inline_data": {
                    "mime_type": img.mime_type,
                    "data": img.base64_data
                }
            }));
        }
        parts.push(json!({ "text": req.prompt }));
        contents.push(json!({ "role": "user", "parts": parts }));

        let mut gen_cfg = json!({ "temperature": 0.1 });
        if let Some(budget) = gemini_thinking_budget(&req.model, req.effort) {
            gen_cfg["thinkingConfig"] = json!({ "thinkingBudget": budget });
        }

        let mut body = json!({
            "contents": contents,
            "generationConfig": gen_cfg
        });
        if !req.system_prompt.is_empty() {
            body["system_instruction"] = json!({ "parts": [{ "text": req.system_prompt }] });
        }

        let url = format!(
            "{}/v1beta/models/{}:streamGenerateContent?alt=sse&key={}",
            base, req.model, key
        );
        let resp = self
            .http
            .post(url)
            .json(&body)
            .send()
            .await?
            .error_for_status()?;

        read_sse_or_json(resp, SseVendor::Gemini, delta_tx).await
    }
}

#[derive(Clone, Copy)]
enum SseVendor {
    OpenAi,
    Anthropic,
    Gemini,
}

async fn read_sse_or_json(
    mut resp: reqwest::Response,
    vendor: SseVendor,
    delta_tx: Option<&mpsc::UnboundedSender<TurnDelta>>,
) -> Result<(String, String)> {
    let is_sse = resp
        .headers()
        .get(reqwest::header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .is_some_and(|ct| ct.to_ascii_lowercase().contains("text/event-stream"));

    if !is_sse {
        let body: Value = resp.json().await?;
        let text = extract_non_stream_text(&body, vendor);
        return Ok((text, String::new()));
    }

    let mut text = String::new();
    let mut thoughts = String::new();
    // Bytes, because "ã" may arrive in two pieces.
    let mut raw: Vec<u8> = Vec::new();

    while let Some(chunk) = resp.chunk().await? {
        raw.extend_from_slice(&chunk);
        while let Some(nl) = raw.iter().position(|b| *b == b'\n') {
            let line = String::from_utf8_lossy(&raw[..nl]).trim().to_string();
            raw.drain(..=nl);
            let Some(data) = line.strip_prefix("data:").map(str::trim) else {
                continue;
            };
            if data == "[DONE]" {
                // The answer is complete. Some servers keep the line open a while longer, and it is
                // read to its end elsewhere so that the connection can be used again.
                tokio::spawn(async move {
                    let _ = tokio::time::timeout(Duration::from_secs(5), async { while let Ok(Some(_)) = resp.chunk().await {} }).await;
                });
                return Ok((text, thoughts));
            }
            if data.is_empty() {
                continue;
            }
            let Ok(evt) = serde_json::from_str::<Value>(data) else {
                continue;
            };
            consume_sse_event(&evt, vendor, &mut text, &mut thoughts, delta_tx);
        }
    }

    // Drain any final line without trailing newline
    let rest = String::from_utf8_lossy(&raw).into_owned();
    if let Some(data) = rest.trim().strip_prefix("data:").map(str::trim) {
        if !data.is_empty() && data != "[DONE]" {
            if let Ok(evt) = serde_json::from_str::<Value>(data) {
                consume_sse_event(&evt, vendor, &mut text, &mut thoughts, delta_tx);
            }
        }
    }

    Ok((text, thoughts))
}

fn consume_sse_event(
    evt: &Value,
    vendor: SseVendor,
    text: &mut String,
    thoughts: &mut String,
    delta_tx: Option<&mpsc::UnboundedSender<TurnDelta>>,
) {
    match vendor {
        SseVendor::OpenAi => {
            // OpenAI's and DeepSeek's names for the same number.
            if let Some(tokens) = evt.pointer("/usage/prompt_tokens").and_then(Value::as_u64) {
                let known = ["/usage/prompt_tokens_details/cached_tokens", "/usage/prompt_cache_hit_tokens"].iter().find_map(|p| evt.pointer(p)?.as_u64()).unwrap_or(0);
                if let Some(tx) = delta_tx {
                    let _ = tx.send(TurnDelta::Read { tokens, known });
                }
            }
            if let Some(delta) = evt.pointer("/choices/0/delta") {
                if let Some(th) = delta
                    .get("reasoning_content")
                    .or_else(|| delta.get("reasoning"))
                    .and_then(|v| v.as_str())
                {
                    if !th.is_empty() {
                        thoughts.push_str(th);
                        if let Some(tx) = delta_tx {
                            let _ = tx.send(TurnDelta::Thought(th.to_string()));
                        }
                    }
                }
                if let Some(c) = delta.get("content").and_then(|v| v.as_str()) {
                    if !c.is_empty() {
                        text.push_str(c);
                        if let Some(tx) = delta_tx {
                            let _ = tx.send(TurnDelta::Text(c.to_string()));
                        }
                    }
                }
            }
        }
        SseVendor::Anthropic => {
            if evt.get("type").and_then(|v| v.as_str()) == Some("content_block_delta") {
                if let Some(delta) = evt.get("delta") {
                    let dtype = delta.get("type").and_then(|v| v.as_str()).unwrap_or("");
                    if dtype == "thinking_delta" {
                        if let Some(th) = delta.get("thinking").and_then(|v| v.as_str()) {
                            if !th.is_empty() {
                                thoughts.push_str(th);
                                if let Some(tx) = delta_tx {
                                    let _ = tx.send(TurnDelta::Thought(th.to_string()));
                                }
                            }
                        }
                    } else if dtype == "text_delta" {
                        if let Some(c) = delta.get("text").and_then(|v| v.as_str()) {
                            if !c.is_empty() {
                                text.push_str(c);
                                if let Some(tx) = delta_tx {
                                    let _ = tx.send(TurnDelta::Text(c.to_string()));
                                }
                            }
                        }
                    }
                }
            }
        }
        SseVendor::Gemini => {
            if let Some(parts) = evt
                .pointer("/candidates/0/content/parts")
                .and_then(|v| v.as_array())
            {
                for part in parts {
                    let Some(txt) = part.get("text").and_then(|v| v.as_str()) else {
                        continue;
                    };
                    if txt.is_empty() {
                        continue;
                    }
                    if part.get("thought").and_then(|v| v.as_bool()).unwrap_or(false) {
                        thoughts.push_str(txt);
                        if let Some(tx) = delta_tx {
                            let _ = tx.send(TurnDelta::Thought(txt.to_string()));
                        }
                    } else {
                        text.push_str(txt);
                        if let Some(tx) = delta_tx {
                            let _ = tx.send(TurnDelta::Text(txt.to_string()));
                        }
                    }
                }
            }
        }
    }
}

fn extract_non_stream_text(resp: &Value, vendor: SseVendor) -> String {
    match vendor {
        SseVendor::OpenAi => resp
            .pointer("/choices/0/message/content")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string(),
        SseVendor::Anthropic => resp
            .pointer("/content/0/text")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string(),
        SseVendor::Gemini => resp
            .pointer("/candidates/0/content/parts/0/text")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string(),
    }
}

fn new_id() -> String {
    buadive_core::Uuid::new_v4().to_string()
}

fn is_openai_reasoning_model(model: &str) -> bool {
    let m = model.trim().to_ascii_lowercase();
    m.starts_with("o1")
        || m.starts_with("o3")
        || m.starts_with("o4")
        || m.starts_with("gpt-5")
        || m.starts_with("gpt-6")
}

fn gemini_thinking_budget(model: &str, effort: ReasoningEffort) -> Option<u32> {
    let m = model.trim().to_ascii_lowercase();
    if !(m.contains("2.5") || m.contains("gemini-3") || m.contains("gemini-4")) {
        return None;
    }
    let is_flash = m.contains("flash") || m.contains("lite");
    Some(match effort {
        ReasoningEffort::Off | ReasoningEffort::Low => if is_flash { 0 } else { 256 },
        ReasoningEffort::Medium => 1024,
        ReasoningEffort::High => 4096,
        ReasoningEffort::XHigh => 8192,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::types::ChatImage;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;

    async fn spawn_mock_http(
        responses: Vec<(&'static str, String)>,
    ) -> (String, tokio::task::JoinHandle<Vec<String>>) {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let handle = tokio::spawn(async move {
            let mut captured = Vec::new();
            for (content_type, body) in responses {
                let (mut sock, _) = listener.accept().await.unwrap();
                let mut req_bytes = Vec::new();
                let mut tmp = [0u8; 4096];
                let mut content_len = 0usize;
                let mut header_end = None;
                loop {
                    let n = sock.read(&mut tmp).await.unwrap();
                    if n == 0 {
                        break;
                    }
                    req_bytes.extend_from_slice(&tmp[..n]);
                    if header_end.is_none() {
                        if let Some(pos) = req_bytes.windows(4).position(|w| w == b"\r\n\r\n") {
                            header_end = Some(pos + 4);
                            let hdr = String::from_utf8_lossy(&req_bytes[..pos]);
                            for line in hdr.lines() {
                                if let Some((k, v)) = line.split_once(':') {
                                    if k.eq_ignore_ascii_case("content-length") {
                                        content_len = v.trim().parse().unwrap_or(0);
                                    }
                                }
                            }
                        }
                    }
                    if let Some(he) = header_end {
                        if req_bytes.len() >= he + content_len {
                            break;
                        }
                    }
                }
                captured.push(String::from_utf8_lossy(&req_bytes).to_string());
                let resp = format!(
                    "HTTP/1.1 {}\r\nContent-Type: {content_type}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    if body.contains("\"type\":\"error\"") { "400 Bad Request" } else { "200 OK" },
                    body.len()
                );
                sock.write_all(resp.as_bytes()).await.unwrap();
                let _ = sock.shutdown().await;
            }
            captured
        });
        (format!("http://{}", addr), handle)
    }

    #[tokio::test]
    async fn openai_byok_streams_sse_and_preserves_multiturn_history() {
        let sse1 = "data: {\"choices\":[{\"delta\":{\"content\":\"{\\\"done\\\":\"}}]}\n\ndata: {\"choices\":[{\"delta\":{\"content\":\"\\\"step1\\\"}\"}}]}\n\ndata: [DONE]\n\n".to_string();
        let sse2 = "data: {\"choices\":[{\"delta\":{\"content\":\"{\\\"done\\\":\\\"step2\\\"}\"}}]}\n\ndata: [DONE]\n\n".to_string();
        let (base, srv) = spawn_mock_http(vec![
            ("text/event-stream", sse1),
            ("text/event-stream", sse2),
        ])
        .await;

        let client = WarmByokClient::new();
        let cfg = ByokConfig {
            openai_api_key: "sk-test".into(),
            openai_base_url: base,
            ..Default::default()
        };
        let r1 = client
            .send_turn(
                &ProviderKind::OpenAiByok,
                &cfg,
                &TurnRequest {
                    system_prompt: "SYS".into(),
                    prompt: "First turn".into(),
                    images: vec![],
                    model: "gpt-5.4-mini".into(),
                    effort: ReasoningEffort::Low,
                    new_session: true,
                },
                None,
            )
            .await
            .unwrap();
        assert_eq!(r1.raw_text, "{\"done\":\"step1\"}");

        let r2 = client
            .send_turn(
                &ProviderKind::OpenAiByok,
                &cfg,
                &TurnRequest {
                    system_prompt: "SYS".into(),
                    prompt: "Second turn".into(),
                    images: vec![],
                    model: "gpt-5.4-mini".into(),
                    effort: ReasoningEffort::Low,
                    new_session: false,
                },
                None,
            )
            .await
            .unwrap();
        assert_eq!(r2.raw_text, "{\"done\":\"step2\"}");

        let reqs = srv.await.unwrap();
        assert!(reqs[0].contains("\"reasoning_effort\":\"low\""));
        assert!(!reqs[0].contains("\"temperature\""));
        // Second turn MUST include Turn 1's user + assistant messages in history!
        assert!(reqs[1].contains("First turn"));
        assert!(reqs[1].contains("step1"));
        assert!(reqs[1].contains("Second turn"));
    }

    /// The first question hangs. The second one is answered, and only that stays in the conversation.
    #[tokio::test]
    async fn a_question_that_hangs_is_asked_again() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        let seen = Arc::new(std::sync::Mutex::new(Vec::<String>::new()));
        let log = Arc::clone(&seen);
        tokio::spawn(async move {
            for n in 0.. {
                let (mut sock, _) = listener.accept().await.unwrap();
                let log = Arc::clone(&log);
                tokio::spawn(async move {
                    let (mut asked, mut part) = (Vec::new(), [0u8; 4096]);
                    // The body ends the request.
                    while !asked.ends_with(b"}") {
                        let read = sock.read(&mut part).await.unwrap_or(0);
                        if read == 0 { break; }
                        asked.extend_from_slice(&part[..read]);
                    }
                    log.lock().unwrap().push(String::from_utf8_lossy(&asked).into_owned());
                    if n == 0 { tokio::time::sleep(Duration::from_secs(30)).await; }
                    let body = format!("data: {{\"choices\":[{{\"delta\":{{\"content\":\"answer {n}\"}}}}]}}\n\ndata: [DONE]\n\n");
                    let _ = sock.write_all(format!("HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len()).as_bytes()).await;
                });
            }
        });
        let client = WarmByokClient::new();
        for _ in 0..5 { client.waits.add("gpt-5.4-mini", Duration::from_millis(100)); }
        let cfg = ByokConfig { openai_api_key: "sk-test".into(), openai_base_url: base, ..Default::default() };
        let ask = |prompt: &str| TurnRequest { system_prompt: "SYS".into(), prompt: prompt.into(), images: vec![], model: "gpt-5.4-mini".into(), effort: ReasoningEffort::Low, new_session: false };
        let (tx, mut rx) = mpsc::unbounded_channel();
        let begun = Instant::now();
        let first = client.send_turn(&ProviderKind::OpenAiByok, &cfg, &ask("Question A"), Some(tx)).await.unwrap();
        assert_eq!(first.raw_text, "answer 1");
        assert!(begun.elapsed() < Duration::from_secs(4), "{:?}", begun.elapsed());
        assert!(matches!(rx.recv().await, Some(TurnDelta::Twice { second: true })));
        assert_eq!(client.send_turn(&ProviderKind::OpenAiByok, &cfg, &ask("Question B"), None).await.unwrap().raw_text, "answer 2");
        let seen = seen.lock().unwrap();
        assert_eq!((seen.len(), seen[2].matches("Question A").count(), seen[2].matches("answer 1").count()), (3, 1, 1), "{seen:#?}");
    }

    /// What the server has read already must come again letter for letter, or it reads it again.
    #[tokio::test]
    async fn the_next_question_starts_like_the_last_one_and_old_screens_are_gone() {
        let sse = || ("text/event-stream", "data: {\"choices\":[{\"delta\":{\"content\":\"{}\"}}]}\n\ndata: [DONE]\n\n".to_string());
        let (base, srv) = spawn_mock_http(vec![sse(), sse(), sse()]).await;
        let client = WarmByokClient::new();
        let cfg = ByokConfig { openai_api_key: "k".into(), openai_base_url: base, ..Default::default() };
        for n in 1..=3 {
            let ask = TurnRequest {
                system_prompt: "SYS".into(), prompt: format!("GOAL: number {n}.{}e1 btn \"Old button {n}\"", crate::types::RIGHT_NOW),
                images: vec![ChatImage { mime_type: "image/jpeg".into(), base64_data: "PICTURE".into() }],
                model: "m".into(), effort: ReasoningEffort::Low, new_session: n == 1,
            };
            client.send_turn(&ProviderKind::OpenAiByok, &cfg, &ask, None).await.unwrap();
        }
        // Every text of a request in the order in which the model reads it.
        let read = |r: &String| -> Vec<String> {
            let body: Value = serde_json::from_str(r.split_once("\r\n\r\n").unwrap().1).unwrap();
            body["messages"].as_array().unwrap().iter().map(|m| m["content"].as_str().or_else(|| m["content"][0]["text"].as_str()).unwrap().to_string()).collect()
        };
        let asked: Vec<Vec<String>> = srv.await.unwrap().iter().map(read).collect();
        assert_eq!(asked[2].len(), 6);
        for (before, now) in asked.iter().zip(&asked[1..]) {
            let last = before.len() - 1;
            assert_eq!(before[..last], now[..last], "nothing in the middle changed");
            let lasting = before[last].split(crate::types::RIGHT_NOW).next().unwrap();
            assert!(now[last].starts_with(lasting) && !now[last].contains("Old button"), "{}", now[last]);
        }
        assert!(asked[2][5].contains("Old button 3"));
    }

    #[tokio::test]
    async fn opencode_go_gets_a_steady_session_and_text_models_get_no_picture() {
        let sse = || ("text/event-stream", "data: {\"choices\":[{\"delta\":{\"content\":\"ok\"}}]}\n\ndata: [DONE]\n\n".to_string());
        let (base, srv) = spawn_mock_http(vec![sse(), sse(), sse()]).await;
        let client = WarmByokClient::new();
        let ask = |model: &str| TurnRequest {
            system_prompt: "SYS".into(),
            prompt: "Look".into(),
            images: vec![ChatImage { mime_type: "image/jpeg".into(), base64_data: "BASE64DATA".into() }],
            model: model.into(),
            effort: ReasoningEffort::Low,
            new_session: false,
        };
        for (model, session) in [("mimo-v2.6-flash", Some("abc-1")), ("beam-contributor", Some("abc-1")), ("scripted", None)] {
            assert_eq!(client.send_chat(&base, "oc-test", session, &ask(model), &[], None).await.unwrap().0, "ok");
        }
        let reqs = srv.await.unwrap();
        for r in &reqs[..2] {
            let head = r.to_ascii_lowercase();
            assert!(head.contains("x-opencode-session: abc-1") && head.contains("user-agent: buadive/") && head.contains("bearer oc-test"));
            assert!(!r.contains("temperature"));
        }
        assert!(reqs[0].contains("BASE64DATA") && reqs[0].contains("\"reasoning_effort\":\"none\""));
        assert!(!reqs[1].contains("BASE64DATA") && reqs[1].contains("NO PICTURE") && reqs[1].contains("\"reasoning_effort\":\"low\""));
        assert!(!reqs[2].to_ascii_lowercase().contains("x-opencode-session"), "nobody else gets it");
    }

    #[tokio::test]
    async fn an_answer_counts_once_it_is_complete_and_letters_may_arrive_in_pieces() {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        tokio::spawn(async move {
            use tokio::io::{AsyncReadExt, AsyncWriteExt};
            let (mut sock, _) = listener.accept().await.unwrap();
            let mut seen = [0u8; 8192];
            let _ = sock.read(&mut seen).await;
            let event = "data: {\"choices\":[{\"delta\":{\"content\":\"não\"}}]}\n\ndata: [DONE]\n\n".as_bytes();
            let half = event.iter().position(|b| *b >= 0x80).unwrap() + 1;
            let _ = sock.write_all(b"HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\n\r\n").await;
            for piece in [&event[..half], &event[half..]] {
                let _ = sock.write_all(piece).await;
                let _ = sock.flush().await;
                tokio::time::sleep(Duration::from_millis(60)).await;
            }
            // The server does not hang up.
            tokio::time::sleep(Duration::from_secs(4)).await;
        });
        let ask = TurnRequest { system_prompt: "S".into(), prompt: "p".into(), images: vec![], model: "m".into(), effort: ReasoningEffort::Low, new_session: true };
        let begun = Instant::now();
        assert_eq!(WarmByokClient::new().send_chat(&base, "k", None, &ask, &[], None).await.unwrap().0, "não");
        assert!(begun.elapsed() < Duration::from_secs(2), "{:?}", begun.elapsed());
    }

    #[test]
    fn what_the_server_still_knew_is_told() {
        let (tx, mut rx) = mpsc::unbounded_channel();
        for usage in [r#"{"prompt_tokens":9000,"prompt_tokens_details":{"cached_tokens":8192}}"#, r#"{"prompt_tokens":9000,"prompt_cache_hit_tokens":8192}"#, r#"{"prompt_tokens":9000}"#] {
            let evt = serde_json::from_str(&format!(r#"{{"choices":[],"usage":{usage}}}"#)).unwrap();
            consume_sse_event(&evt, SseVendor::OpenAi, &mut String::new(), &mut String::new(), Some(&tx));
        }
        let told: Vec<u64> = std::iter::from_fn(|| rx.try_recv().ok()).map(|d| match d { TurnDelta::Read { tokens: 9000, known } => known, d => panic!("{d:?}") }).collect();
        assert_eq!(told, [8192, 8192, 0]);
    }

    #[tokio::test]
    async fn a_model_that_must_think_still_answers() {
        let refusal = ("application/json", r#"{"type":"error","error":{"message":"thinking-only model"}}"#.to_string());
        let sse = ("text/event-stream", "data: {\"choices\":[{\"delta\":{\"content\":\"ok\"}}]}\n\n".to_string());
        let (base, srv) = spawn_mock_http(vec![refusal.clone(), sse, refusal]).await;
        let client = WarmByokClient::new();
        let ask = |effort| TurnRequest { system_prompt: "S".into(), prompt: "p".into(), images: vec![], model: "hy4-flash".into(), effort, new_session: true };
        assert_eq!(client.send_chat(&base, "k", Some("s"), &ask(ReasoningEffort::Off), &[], None).await.unwrap().0, "ok");
        // Any other refusal is reported, not repeated.
        let err = client.send_chat(&base, "k", Some("s"), &ask(ReasoningEffort::High), &[], None).await.unwrap_err();
        assert!(err.to_string().contains("thinking-only model"), "{err}");
        let reqs = srv.await.unwrap();
        assert!(reqs[0].contains("\"reasoning_effort\":\"none\"") && !reqs[1].contains("reasoning_effort"));
    }

    #[tokio::test]
    async fn a_conversation_keeps_its_id_and_the_next_one_gets_another() {
        let client = WarmByokClient::new();
        let ask = |new_session| TurnRequest { system_prompt: "S".into(), prompt: "p".into(), images: vec![], model: "m".into(), effort: ReasoningEffort::Low, new_session };
        let mut ids = Vec::new();
        for new_session in [true, false, true] {
            // Without a key nothing is sent, but the conversation is opened.
            let err = client.send_turn(&ProviderKind::OpenCodeGo, &ByokConfig::default(), &ask(new_session), None).await.unwrap_err();
            assert!(err.to_string().contains("OpenCode Go API key is empty"));
            ids.push(client.sessions.lock().await[&ProviderKind::OpenCodeGo].id.clone());
        }
        assert!(!ids[0].is_empty() && ids[0] == ids[1] && ids[1] != ids[2]);
    }

    #[tokio::test]
    async fn anthropic_byok_enables_ephemeral_prompt_caching_and_streams_thinking() {
        let sse = concat!(
            "event: content_block_delta\n",
            "data: {\"type\":\"content_block_delta\",\"delta\":{\"type\":\"thinking_delta\",\"thinking\":\"plan\"}}\n\n",
            "event: content_block_delta\n",
            "data: {\"type\":\"content_block_delta\",\"delta\":{\"type\":\"text_delta\",\"text\":\"{\\\"done\\\":\\\"ok\\\"}\"}}\n\n"
        )
        .to_string();
        let (base, srv) = spawn_mock_http(vec![("text/event-stream", sse)]).await;

        let client = WarmByokClient::new();
        let cfg = ByokConfig {
            anthropic_api_key: "sk-ant-test".into(),
            anthropic_base_url: base,
            ..Default::default()
        };
        let r = client
            .send_turn(
                &ProviderKind::AnthropicByok,
                &cfg,
                &TurnRequest {
                    system_prompt: "SYS_CACHED".into(),
                    prompt: "Check canvas".into(),
                    images: vec![ChatImage {
                        mime_type: "image/jpeg".into(),
                        base64_data: "XYZ".into(),
                    }],
                    model: "claude-sonnet-5-6".into(),
                    effort: ReasoningEffort::Low,
                    new_session: true,
                },
                None,
            )
            .await
            .unwrap();
        assert_eq!(r.thoughts, "plan");
        assert_eq!(r.raw_text, "{\"done\":\"ok\"}");

        let reqs = srv.await.unwrap();
        assert!(reqs[0].contains("\"cache_control\":{\"type\":\"ephemeral\"}"));
        assert!(reqs[0].contains("\"max_tokens\":4096"));
        assert!(reqs[0].contains("\"data\":\"XYZ\""));
    }

    #[tokio::test]
    async fn gemini_byok_streams_sse_thoughts_and_sets_low_thinking_budget() {
        let sse = concat!(
            "data: {\"candidates\":[{\"content\":{\"parts\":[{\"text\":\"fast\",\"thought\":true}]}}]}\n\n",
            "data: {\"candidates\":[{\"content\":{\"parts\":[{\"text\":\"{\\\"done\\\":\\\"gem\\\"}\"}]}}]}\n\n"
        )
        .to_string();
        let (base, srv) = spawn_mock_http(vec![("text/event-stream", sse)]).await;

        let client = WarmByokClient::new();
        let cfg = ByokConfig {
            gemini_api_key: "AIza-test".into(),
            gemini_base_url: base,
            ..Default::default()
        };
        let r = client
            .send_turn(
                &ProviderKind::GeminiByok,
                &cfg,
                &TurnRequest {
                    system_prompt: "SYS_GEM".into(),
                    prompt: "Go".into(),
                    images: vec![],
                    model: "gemini-2.5-flash".into(),
                    effort: ReasoningEffort::Low,
                    new_session: true,
                },
                None,
            )
            .await
            .unwrap();
        assert_eq!(r.thoughts, "fast");
        assert_eq!(r.raw_text, "{\"done\":\"gem\"}");

        let reqs = srv.await.unwrap();
        assert!(reqs[0].contains("streamGenerateContent?alt=sse"));
        assert!(reqs[0].contains("\"thinkingBudget\":0"));
    }
}
