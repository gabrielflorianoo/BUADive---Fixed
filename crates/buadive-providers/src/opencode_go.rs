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

type Levels = &'static [(ReasoningEffort, &'static str)];

/// The effort levels of a model, lowest first, in Go's own words. Models that are not listed
/// decide for themselves, because an unknown level would make Go refuse the message.
fn levels(model: &str) -> Levels {
    use ReasoningEffort::*;
    let m = model.trim().to_ascii_lowercase();
    let is = |names: &[&str]| names.iter().any(|n| m.starts_with(n));
    if is(&["hy4", "mimo-v2.6"]) {
        &[(Off, "none"), (High, "high")]
    } else if is(&["deepseek-v4.1"]) {
        &[(Off, "none"), (Low, "low"), (High, "high"), (XHigh, "max")]
    } else if is(&["glm-5.", "kimi-k3.1", "kimi-k3.2"]) {
        &[(Low, "low"), (High, "high"), (XHigh, "max")]
    } else if is(&["muse-ember"]) {
        // It always thinks. This is the least it does.
        &[(Off, "minimal"), (Low, "low"), (Medium, "medium"), (High, "high"), (XHigh, "xhigh")]
    } else if is(&["gpt-5.6-luna", "gpt-6-luna"]) {
        &[(Off, "none"), (Low, "low"), (Medium, "medium"), (High, "high"), (XHigh, "xhigh")]
    } else if is(&["beam-"]) {
        &[(Low, "low"), (Medium, "medium"), (High, "high"), (XHigh, "xhigh")]
    } else {
        &[]
    }
}

/// The level that a model really gets: the one asked for, or else the next lower one it has.
pub fn settle(model: &str, wanted: ReasoningEffort) -> ReasoningEffort {
    let l = levels(model);
    let rank = |e: ReasoningEffort| ["none", "low", "medium", "high", "xhigh"].iter().position(|n| *n == e.as_str());
    l.iter().rev().find(|(e, _)| rank(*e) <= rank(wanted)).or(l.first()).map_or(wanted, |(e, _)| *e)
}

pub(crate) fn effort(model: &str, wanted: ReasoningEffort) -> Option<&'static str> {
    let settled = settle(model, wanted);
    levels(model).iter().find(|(e, _)| *e == settled).map(|(_, name)| *name)
}

/// What Settings offers for a model.
pub fn efforts(model: &str) -> Vec<String> {
    levels(model).iter().map(|(e, _)| e.as_str().to_string()).collect()
}

/// How Settings calls a level. Some models only think or don't, and Muse never stops entirely.
pub fn effort_label(model: &str, effort: ReasoningEffort) -> &'static str {
    match (effort, levels(model)) {
        (ReasoningEffort::Off, [(_, "minimal"), ..]) => "Minimal",
        (ReasoningEffort::High, [_, _]) => "Thinking",
        _ => effort.label(),
    }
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

/// Whether an answer cost thinking, as far as the server tells.
fn thought(answer: &Value) -> bool {
    let tokens = ["/usage/completion_tokens_details/reasoning_tokens", "/usage/reasoning_tokens"].iter().find_map(|p| answer.pointer(p)?.as_u64());
    let text = ["reasoning_content", "reasoning"].iter().any(|k| answer.pointer("/choices/0/message").and_then(|m| m[*k].as_str()).is_some_and(|t| !t.trim().is_empty()));
    text || tokens.unwrap_or(0) > 0
}

/// Sends a real message. The list of models answers even when messages are refused.
pub(crate) async fn test(http: &reqwest::Client, base: &str, key: &str, model: &str, wanted: ReasoningEffort) -> Result<String> {
    let started = Instant::now();
    let model = model.trim();
    anyhow::ensure!(!model.is_empty(), "Choose a model first");
    let session = buadive_core::Uuid::new_v4().to_string();
    let mut body = json!({
        "model": model, "max_tokens": 200, "messages": [{ "role": "user", "content": "Which is larger, 9.11 or 9.8? Reply with the number only." }]
    });
    if let Some(level) = effort(model, wanted) {
        body["reasoning_effort"] = json!(level);
    }
    let request = http.post(format!("{base}/chat/completions")).bearer_auth(key).timeout(Duration::from_secs(30)).json(&body);
    let answer: Value = accepted(identify(request, &session).send().await?).await?.json().await?;
    let how = if thought(&answer) { "thought first" } else { "answered without thinking" };
    Ok(format!("Connected · {}ms ({model} {how})", started.elapsed().as_millis()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_model_gets_only_what_it_accepts() {
        use ReasoningEffort::*;
        for (model, wanted, sent) in [
            ("mimo-v2.6-flash", Off, Some("none")), ("mimo-v2.6-flash", XHigh, Some("high")), ("mimo-v2.6-flash", Low, Some("none")),
            ("hy4-flash", Off, Some("none")), ("hy4-flash", High, Some("high")),
            ("deepseek-v4.1-flash", Off, Some("none")), ("deepseek-v4.1-flash", Low, Some("low")), ("deepseek-v4.1-flash", XHigh, Some("max")),
            ("gpt-6-luna", Off, Some("none")), ("muse-ember-1.1", Off, Some("minimal")), ("muse-ember-1.1", Medium, Some("medium")),
            // These always think.
            ("beam-contributor", Off, Some("low")), ("glm-5.3-flash", Off, Some("low")),
            ("iceman-contributor-free", Off, None), ("something-new", Low, None),
        ] {
            assert_eq!(effort(model, wanted), sent, "{model} {wanted:?}");
            // Settings shows the level that is sent.
            assert!(efforts(model).is_empty() || efforts(model).contains(&settle(model, wanted).as_str().to_string()), "{model} {wanted:?}");
        }
        assert_eq!(efforts("mimo-v2.6-flash"), ["none", "high"]);
        assert_eq!(efforts("deepseek-v4.1-flash"), ["none", "low", "high", "xhigh"]);
        assert_eq!((effort_label("mimo-v2.6-flash", Off), effort_label("mimo-v2.6-flash", High)), ("No thinking", "Thinking"));
        assert_eq!((effort_label("muse-ember-1.1", Off), effort_label("muse-ember-1.1", High)), ("Minimal", "High"));
        assert!(sees_pictures("mimo-v2.6-flash") && sees_pictures("hy4-flash"));
        assert!(!sees_pictures("beam-contributor") && !sees_pictures("iceman-contributor-free"));
    }

    #[test]
    fn the_test_notices_thinking() {
        assert!(thought(&json!({"usage": {"completion_tokens_details": {"reasoning_tokens": 50}}})));
        assert!(thought(&json!({"choices": [{"message": {"content": "9.8", "reasoning_content": "Compare."}}]})));
        assert!(!thought(&json!({"choices": [{"message": {"content": "9.8", "reasoning_content": ""}}], "usage": {"completion_tokens_details": {"reasoning_tokens": 0}}})));
    }

    #[test]
    fn the_reason_of_a_refusal_is_readable() {
        let body = r#"{"type":"error","error":{"type":"MissingSessionID","message":"Request is missing x-opencode-session"}}"#;
        assert_eq!(reason(body), "Request is missing x-opencode-session");
        assert_eq!(reason("<html>Bad gateway</html>"), "no reason given");
        assert_eq!(reason("plain words"), "plain words");
    }
}
