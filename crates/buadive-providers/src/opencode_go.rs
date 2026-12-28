//! OpenCode Go over plain HTTP. The OpenCode CLI needs SSE4.2, which older processors lack.
//!
//! Go refuses every message without a session ID, although it lists its models without one,
//! and asks each program to name itself.
use anyhow::{anyhow, Result};
use buadive_core::{ByokConfig, ReasoningEffort};
use serde_json::{json, Value};
use std::time::{Duration, Instant};

pub const BASE: &str = "https://opencode.ai/inference/go/openai/v1";
pub const USER_AGENT: &str = concat!("buadive/", env!("CARGO_PKG_VERSION"));

pub(crate) fn key(byok: &ByokConfig) -> Result<&str> {
    let key = byok.opencode_go_api_key.trim();
    (!key.is_empty()).then_some(key).ok_or_else(|| anyhow!("OpenCode Go API key is empty. Set it in Settings."))
}

/// Adds what Go requires. `session` stays the same for a whole conversation.
pub(crate) fn identify(request: reqwest::RequestBuilder, session: &str) -> reqwest::RequestBuilder {
    request.header(reqwest::header::USER_AGENT, USER_AGENT).header("x-opencode-session", session)
}

/// The free contributor models and a few others read text only.
pub fn sees_pictures(model: &str) -> bool {
    let m = model.trim().to_ascii_lowercase();
    !(m.starts_with("beam-") || m.starts_with("iceman-") || m == "deepseek-v4-pro" || m == "glm-5.3" || m == "glm-5.3-fast")
}

/// The effort levels of a model, from low to extra high, in Go's own words. Models that are not
/// listed decide for themselves, because an unknown level would make Go refuse the message.
fn levels(model: &str) -> Option<[&'static str; 4]> {
    let m = model.trim().to_ascii_lowercase();
    let is = |names: &[&str]| names.iter().any(|n| m.starts_with(n));
    if is(&["hy4"]) {
        Some(["none", "high", "high", "high"])
    } else if is(&["deepseek-v4.1", "glm-5.", "kimi-k3.1", "kimi-k3.2"]) {
        Some(["low", "high", "high", "max"])
    } else if is(&["muse-ember", "beam-", "gpt-5.6", "gpt-6"]) {
        Some(["low", "medium", "high", "xhigh"])
    } else {
        None
    }
}

pub(crate) fn effort(model: &str, effort: ReasoningEffort) -> Option<&'static str> {
    let at = match effort {
        ReasoningEffort::Low => 0,
        ReasoningEffort::Medium => 1,
        ReasoningEffort::High => 2,
        ReasoningEffort::XHigh => 3,
    };
    levels(model).map(|l| l[at])
}

/// What Settings offers for a model: only levels that differ from each other.
pub fn efforts(model: &str) -> Vec<String> {
    let Some([low, medium, high, xhigh]) = levels(model) else { return Vec::new() };
    [("low", true), ("medium", medium != low && medium != high), ("high", true), ("xhigh", xhigh != high)]
        .into_iter().filter(|(_, differs)| *differs).map(|(name, _)| name.to_string()).collect()
}

/// Turns a refusal into an error that keeps the reason given by the server, which
/// `error_for_status` drops.
pub(crate) async fn accepted(resp: reqwest::Response) -> Result<reqwest::Response> {
    let status = resp.status();
    if status.is_success() {
        return Ok(resp);
    }
    let body = resp.text().await.unwrap_or_default();
    let kind = if status.is_server_error() { "server" } else { "client" };
    Err(anyhow!("HTTP status {kind} error ({status}): {}", reason(&body)))
}

pub(crate) fn reason(body: &str) -> String {
    let json: Value = serde_json::from_str(body).unwrap_or(Value::Null);
    let said = ["/error/message", "/message", "/error"].iter().find_map(|p| json.pointer(p)?.as_str());
    let text = said.unwrap_or(if body.trim_start().starts_with(['<', '{']) { "no reason given" } else { body });
    text.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(220).collect()
}

/// Sends a real message. The list of models answers even when messages are refused.
pub(crate) async fn test(http: &reqwest::Client, base: &str, key: &str, model: &str) -> Result<String> {
    let started = Instant::now();
    let model = model.trim();
    anyhow::ensure!(!model.is_empty(), "Choose a model first");
    let session = buadive_core::Uuid::new_v4().to_string();
    let request = http.post(format!("{base}/chat/completions")).bearer_auth(key).timeout(Duration::from_secs(30)).json(&json!({
        "model": model, "max_tokens": 64, "messages": [{ "role": "user", "content": "Reply with OK." }]
    }));
    accepted(identify(request, &session).send().await?).await?;
    Ok(format!("Connected · {}ms ({model} answered)", started.elapsed().as_millis()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_model_gets_only_what_it_accepts() {
        assert_eq!(effort("deepseek-v4.1-flash", ReasoningEffort::Low), Some("low"));
        assert_eq!(effort("deepseek-v4.1-flash", ReasoningEffort::XHigh), Some("max"));
        assert_eq!(effort("hy4-flash", ReasoningEffort::Low), Some("none"));
        assert_eq!(effort("muse-ember-1.1", ReasoningEffort::Medium), Some("medium"));
        for silent in ["mimo-v2.6-flash", "iceman-contributor-free", "something-new"] {
            assert_eq!(effort(silent, ReasoningEffort::Low), None, "{silent}");
            assert!(efforts(silent).is_empty());
        }
        assert_eq!(efforts("deepseek-v4.1-flash"), ["low", "high", "xhigh"]);
        assert_eq!(efforts("hy4-flash"), ["low", "high"]);
        assert_eq!(efforts("muse-ember-1.1"), ["low", "medium", "high", "xhigh"]);
        assert!(sees_pictures("mimo-v2.6-flash") && sees_pictures("hy4-flash"));
        assert!(!sees_pictures("beam-contributor") && !sees_pictures("iceman-contributor-free"));
    }

    #[test]
    fn the_reason_of_a_refusal_is_readable() {
        let body = r#"{"type":"error","error":{"type":"MissingSessionID","message":"Request is missing x-opencode-session"}}"#;
        assert_eq!(reason(body), "Request is missing x-opencode-session");
        assert_eq!(reason("<html>Bad gateway</html>"), "no reason given");
        assert_eq!(reason("plain words"), "plain words");
    }
}
