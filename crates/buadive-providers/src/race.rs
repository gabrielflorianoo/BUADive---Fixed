//! Which model answers first. In a real session more than half of the time went into waiting for
//! the first word of the model, and how long that takes differs much more between models than
//! anything the program itself can save.
use crate::byok::WarmByokClient;
use crate::types::{TurnDelta, TurnRequest};
use buadive_core::{ByokConfig, ProviderKind, ReasoningEffort};
use std::time::{Duration, Instant};
use tokio::sync::mpsc;

/// How one model did with a small request.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Speed {
    pub model: String,
    /// Milliseconds until the first word and until the whole answer.
    pub first: u64,
    pub whole: u64,
    /// It chose the right button in the right form.
    pub right: bool,
    pub failed: Option<String>,
}

/// A page of a shop as the model sees it on every turn, and one clear request.
const QUESTION: &str = r#"GOAL: Clica no botão que mostra as configurações da conta
WIN: "Minha conta - Loja Exemplo - Brave" (brave.exe) [0,0..1366,728]
OPEN: ["Minha conta - Loja Exemplo (brave)", "Downloads (explorer)"]
UI (16 nodes, 11 interactive):
e1 win "Minha conta - Loja Exemplo - Brave" @(683,364)
e2 btn "Back" @(24,60) [inv]
e3 btn "Reload" @(96,60) [inv]
e4 edit "Address and search bar" ="loja.example.com/conta" @(600,60) [val]
e5 doc "Minha conta - Loja Exemplo" @(683,408)
e6 link "Início" @(80,130) [inv]
e7 link "Pedidos" @(180,130) [inv]
e8 text "Olá! Sua última compra chega amanhã." @(300,200)
e9 btn "Rastrear pedido" @(200,260) [inv]
e10 btn "Preferências da conta" @(420,260) [inv,exp]
e11 btn "Sair" @(620,260) [inv]
e12 text "Pedido 1042 · Fone de ouvido · R$ 189,90" @(300,330)
e13 btn "Comprar de novo" @(560,330) [inv]
e14 text "Pedido 998 · Cabo USB · R$ 24,90" @(300,380)
e15 btn "Comprar de novo" @(560,380) [inv]
e16 link "Ajuda" @(80,700) [inv]
Reply with the plan now."#;

fn is_right(reply: &str) -> bool {
    let reply: String = reply.chars().filter(|c| !c.is_whitespace()).collect();
    reply.contains(r#""tool":"click""#) && (reply.contains(r#""e10""#) || reply.contains("Preferênciasdaconta")) && !reply.contains(r#""e11""#)
}

/// Models worth comparing: those that see pictures and whose name promises speed, and the ones in use.
pub fn candidates(kind: &ProviderKind, all: &[String], in_use: &[&str]) -> Vec<String> {
    const QUICK: &[&str] = &["flash", "fast", "mini", "luna", "nano", "ember", "lite", "air", "turbo", "haiku", "spark", "instant"];
    let mut list: Vec<String> = in_use.iter().map(|m| m.trim().to_string()).filter(|m| !m.is_empty()).collect();
    list.extend(all.iter().filter(|m| {
        let low = m.to_ascii_lowercase();
        QUICK.iter().any(|q| low.contains(q)) && (*kind != ProviderKind::OpenCodeGo || crate::opencode_go::sees_pictures(m))
    }).cloned());
    let mut seen = std::collections::HashSet::new();
    list.retain(|m| seen.insert(m.to_ascii_lowercase()));
    list.truncate(8);
    list
}

/// Asks each model the same question once, one after the other so that they don't slow each other
/// down. `each` gets every result as soon as it is there.
pub async fn compare(kind: &ProviderKind, byok: &ByokConfig, models: &[String], effort: ReasoningEffort, system: &str, each: impl Fn(Speed)) {
    let mut client = WarmByokClient::new();
    client.asks_twice = false;
    client.open_connection(kind, byok).await;
    for model in models {
        let req = TurnRequest { system_prompt: system.to_string(), prompt: QUESTION.to_string(), images: Vec::new(), model: model.clone(), effort, new_session: true };
        let (tx, mut rx) = mpsc::unbounded_channel();
        let begun = Instant::now();
        let first = tokio::spawn(async move {
            while let Some(delta) = rx.recv().await {
                if matches!(&delta, TurnDelta::Text(t) if !t.trim().is_empty()) { return Some(begun.elapsed().as_millis() as u64); }
            }
            None
        });
        let answer = tokio::time::timeout(Duration::from_secs(20), client.send_turn(kind, byok, &req, Some(tx))).await;
        let whole = begun.elapsed().as_millis() as u64;
        let first = first.await.ok().flatten().unwrap_or(whole);
        each(match answer {
            Ok(Ok(reply)) => Speed { model: model.clone(), first, whole, right: is_right(&reply.raw_text), failed: None },
            Ok(Err(e)) => Speed { model: model.clone(), first, whole, right: false, failed: Some(format!("{e:#}").chars().take(120).collect()) },
            Err(_) => Speed { model: model.clone(), first: whole, whole, right: false, failed: Some("no answer in 20 seconds".into()) },
        });
    }
}

/// The best one first: right answers before wrong ones, then by the time to the whole answer.
pub fn rank(list: &mut [Speed]) {
    list.sort_by_key(|s| (s.failed.is_some(), !s.right, s.whole));
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    #[test]
    fn only_quick_models_that_see_are_compared() {
        let all: Vec<String> = ["glm-5.3", "glm-5.3-fast", "deepseek-v4.1-flash", "hy4-flash", "kimi-k3.2", "beam-flash", "mimo-v2.6-flash", "gpt-6-luna"].map(String::from).to_vec();
        assert_eq!(candidates(&ProviderKind::OpenCodeGo, &all, &["deepseek-v4.1-flash", "muse-ember-1.1", ""]),
            ["deepseek-v4.1-flash", "muse-ember-1.1", "hy4-flash", "mimo-v2.6-flash", "gpt-6-luna"]);
    }

    #[test]
    fn the_right_button_counts() {
        assert!(is_right(r#"{"steps":[{"tool":"click","args":{"id":"e10"}}]}"#));
        assert!(is_right(r#"{"steps": [{"tool": "click", "args": {"name": "Preferências da conta"}}]}"#));
        assert!(!is_right(r#"{"done":"Não achei."}"#) && !is_right(r#"{"steps":[{"tool":"click","args":{"id":"e9"}}]}"#));
    }

    #[tokio::test]
    async fn the_quickest_right_answer_comes_first() {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}/v1", listener.local_addr().unwrap());
        tokio::spawn(async move {
            while let Ok((mut sock, _)) = listener.accept().await {
                tokio::spawn(async move {
                    let mut got = Vec::new();
                    let mut buf = [0u8; 65_536];
                    while !String::from_utf8_lossy(&got).contains("Reply with the plan now") {
                        let n = sock.read(&mut buf).await.unwrap_or(0);
                        if n == 0 { return; }
                        got.extend_from_slice(&buf[..n]);
                    }
                    let got = String::from_utf8_lossy(&got).to_string();
                    let (wait, id) = if got.contains("slow-mini") { (260, "e10") } else if got.contains("wrong-mini") { (5, "e11") } else { (90, "e10") };
                    tokio::time::sleep(Duration::from_millis(wait)).await;
                    let chunk = serde_json::json!({"choices": [{"index": 0, "delta": {"content": format!("{{\"steps\":[{{\"tool\":\"click\",\"args\":{{\"id\":\"{id}\"}}}}]}}")}}]});
                    let _ = sock.write_all(format!("HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nConnection: close\r\n\r\ndata: {chunk}\n\ndata: [DONE]\n\n").as_bytes()).await;
                });
            }
        });
        let byok = ByokConfig { openai_api_key: "k".into(), openai_base_url: url, ..Default::default() };
        let found = std::sync::Mutex::new(Vec::new());
        let models: Vec<String> = ["slow-mini", "wrong-mini", "quick-mini"].map(String::from).to_vec();
        compare(&ProviderKind::OpenAiByok, &byok, &models, ReasoningEffort::Off, "You control a PC.", |s| found.lock().unwrap().push(s)).await;
        let mut found = found.into_inner().unwrap();
        rank(&mut found);
        assert_eq!(found.iter().map(|s| s.model.as_str()).collect::<Vec<_>>(), ["quick-mini", "slow-mini", "wrong-mini"], "{found:?}");
        assert!(found[0].right && found[0].first >= 90 && found[1].first >= 260 && !found[2].right, "{found:?}");
    }
}
