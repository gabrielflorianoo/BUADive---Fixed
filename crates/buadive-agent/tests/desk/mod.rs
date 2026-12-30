//! A page in a real Edge and a scripted model behind a local address. For the tests that use it.
#![allow(dead_code)]

use buadive_agent::{AgentHarness, AgentRunOutcome, ToolExecutor};
use buadive_core::memory::MemoryStore;
use buadive_core::{AppConfig, ProviderKind, SteerEvent, SteeringHub, TraceStore};
use buadive_cursor::{AppCatalog, WindowAction};
use buadive_providers::ProviderEngine;
use buadive_uia::UiaEngine;
use serde_json::{json, Value};
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::net::TcpListener;

pub fn uia() -> UiaEngine {
    static UIA: OnceLock<UiaEngine> = OnceLock::new();
    UIA.get_or_init(|| UiaEngine::start().unwrap()).clone()
}

pub type Script = fn(usize, &str) -> String;

/// Answers the acting model by the number of the question, and says yes to every check. `slow`: the
/// answer arrives in pieces, as from a real model, so its first step runs before the last one is known.
async fn model(script: Script, slow: bool, thinks: Duration) -> (String, Arc<Mutex<Vec<String>>>, Arc<AtomicUsize>) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}/v1", listener.local_addr().unwrap());
    let asked: Arc<Mutex<Vec<String>>> = Default::default();
    let looks: Arc<AtomicUsize> = Default::default();
    let (log, eyes) = (asked.clone(), looks.clone());
    tokio::spawn(async move {
        while let Ok((sock, _)) = listener.accept().await {
            let (log, eyes) = (log.clone(), eyes.clone());
            tokio::spawn(async move {
                let mut reader = BufReader::new(sock);
                let mut length = 0;
                loop {
                    let mut line = String::new();
                    if reader.read_line(&mut line).await.unwrap_or(0) == 0 || line.trim().is_empty() { break; }
                    if let Some(v) = line.to_ascii_lowercase().strip_prefix("content-length:") { length = v.trim().parse().unwrap_or(0); }
                }
                let mut body = vec![0u8; length];
                if reader.read_exact(&mut body).await.is_err() { return; }
                let body: Value = serde_json::from_slice(&body).unwrap();
                let messages = body["messages"].as_array().unwrap();
                let last = &messages.last().unwrap()["content"];
                let prompt = last.as_str().or_else(|| last[0]["text"].as_str()).unwrap_or("").to_string();
                let reply = if messages[0]["content"].as_str().is_some_and(|s| s.starts_with("You are the eyes")) {
                    eyes.fetch_add(1, Ordering::SeqCst);
                    json!({"now": "The page.", "done": "yes", "missing": ""}).to_string()
                } else if prompt.contains("Connection check only") { "{\"done\":\"READY\"}".into() } else {
                    let n = { let mut log = log.lock().unwrap(); log.push(prompt.clone()); log.len() - 1 };
                    tokio::time::sleep(thinks).await;
                    script(n, &prompt)
                };
                let mut sock = reader.into_inner();
                let _ = sock.write_all(b"HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nConnection: close\r\n\r\n").await;
                let letters: Vec<char> = reply.chars().collect();
                for piece in letters.chunks(if slow { 12 } else { letters.len().max(1) }) {
                    let chunk = json!({"choices": [{"index": 0, "delta": {"content": piece.iter().collect::<String>()}}]});
                    let _ = sock.write_all(format!("data: {chunk}\n\n").as_bytes()).await;
                    if slow { tokio::time::sleep(Duration::from_millis(45)).await; }
                }
            });
        }
    });
    (url, asked, looks)
}

pub struct Desk {
    pub harness: AgentHarness,
    pub hub: SteeringHub,
    pub traces: TraceStore,
    pub cfg: AppConfig,
    pub hwnd: isize,
    pub dir: PathBuf,
    pub looks: Arc<AtomicUsize>,
    pub asked: Arc<Mutex<Vec<String>>>,
}

impl Drop for Desk {
    fn drop(&mut self) {
        let _ = buadive_cursor::manage_window_hwnd(self.hwnd, WindowAction::Close);
        std::thread::sleep(Duration::from_millis(800));
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

pub async fn desk(name: &str, script: Script) -> Desk {
    desk_on("menus", name, script).await
}

#[allow(dead_code)]
pub fn edge() -> &'static str {
    [r"C:\Program Files (x86)\Microsoft\Edge\Application\msedge.exe", r"C:\Program Files\Microsoft\Edge\Application\msedge.exe"]
        .into_iter().find(|p| std::path::Path::new(p).exists()).expect("Edge is not installed")
}

pub async fn desk_on(page: &str, name: &str, script: Script) -> Desk {
    let edge = edge();
    let dir = std::env::temp_dir().join(format!("bua-menus-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let (page, query) = page.split_once('?').map_or((page, String::new()), |(p, q)| (p, format!("?{q}")));
    let file = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join(format!("tests/pages/{page}.html"));
    let start = || std::process::Command::new(edge)
        .args([&format!("--app=file:///{}{query}", file.display().to_string().replace('\\', "/")), &format!("--user-data-dir={}", dir.join("edge").display())])
        .args(["--no-first-run", "--no-default-browser-check", "--disable-sync", "--force-renderer-accessibility", "--window-position=0,0", "--window-size=1000,720"])
        .args(if page == "music" { &["--autoplay-policy=no-user-gesture-required"][..] } else { &[] })
        .spawn().unwrap();
    start();
    let (url, asked, looks) = model(script, name.starts_with("slow"), Duration::from_millis(if name.starts_with("real") { 1500 } else { 300 })).await;
    let (hub, traces) = (SteeringHub::new(), TraceStore::new());
    // The drawn cursor is on by default, and it once held up every wait for the screen.
    let cursor = buadive_cursor::CursorAnimator::start(hub.clone(), false).unwrap();
    let mut executor = ToolExecutor::new(uia(), Some(cursor), AppCatalog::default());
    executor.memory = MemoryStore::in_dir(dir.join("memory"));
    let harness = AgentHarness::new(ProviderEngine::new(), executor, traces.clone(), hub.clone());
    let mut cfg = AppConfig::default();
    (cfg.provider, cfg.model) = (ProviderKind::OpenAiByok, "scripted".into());
    (cfg.byok.openai_base_url, cfg.byok.openai_api_key) = (url, "test-key".into());
    (cfg.animate_cursor, cfg.network_health_monitoring, cfg.screen_watcher, cfg.think_ahead, cfg.reply_bubble) = (true, false, true, false, false);
    for i in 0..300 {
        tokio::time::sleep(Duration::from_millis(200)).await;
        // The first start on a cold machine sometimes comes to nothing.
        if i == 120 { start(); }
        if let Some(w) = uia().list_windows().await.unwrap_or_default().into_iter().find(|w| w.process_name.eq_ignore_ascii_case("msedge.exe") && w.title.starts_with("HIT 0")) {
            let _ = buadive_cursor::manage_window_hwnd(w.hwnd, WindowAction::Focus);
            tokio::time::sleep(Duration::from_millis(1000)).await;
            // The first start of the browser keeps the whole computer busy for a while.
            let mut ready = 0;
            for _ in 0..40 {
                let begun = std::time::Instant::now();
                let there = uia().snapshot_window(w.hwnd, 90).await.is_ok_and(|s| s.nodes.iter().any(|n| n.role == "doc"));
                ready = if there && begun.elapsed() < Duration::from_millis(350) { ready + 1 } else { 0 };
                if ready == 3 { break; }
                tokio::time::sleep(Duration::from_millis(250)).await;
            }
            // An old computer: so many threads that never rest.
            static BUSY: std::sync::Once = std::sync::Once::new();
            BUSY.call_once(|| for _ in 0..std::env::var("BUA_TEST_BUSY").ok().and_then(|n| n.parse().ok()).unwrap_or(0) {
                std::thread::spawn(|| loop { std::hint::black_box((0..1_000_000u64).fold(0, |a, b| a ^ b)); });
            });
            return Desk { harness, hub, traces, cfg, hwnd: w.hwnd, dir, looks, asked };
        }
    }
    panic!("the page did not open");
}

impl Desk {
    /// What the page says was pressed last.
    pub fn hit(&self) -> String {
        buadive_cursor::window_title(self.hwnd).split_whitespace().nth(2).unwrap_or("").to_string()
    }

    pub async fn ask(&self, text: &str, before: Option<&AgentRunOutcome>) -> AgentRunOutcome {
        let ev = SteerEvent::voice_final(text, text.split_whitespace().count()).in_session(9);
        let out = self.harness.run_with_events(ev, self.cfg.clone(), None, before, &mut self.hub.subscribe()).await.unwrap();
        let events = self.traces.get_run(&out.run_id).unwrap().events;
        let from = events.first().map(|e| e.timestamp);
        for e in events {
            eprintln!("  {:5} {} | {} {:?}", from.map_or(0, |f| (e.timestamp - f).num_milliseconds()), e.title, e.content.lines().next().unwrap_or("").chars().take(230).collect::<String>(), e.duration_ms);
        }
        eprintln!("[MEASURED] \"{text}\": {} questions and {} looks so far, {} ms, pressed {}", self.asked.lock().unwrap().len(), self.looks.load(Ordering::SeqCst), out.total_ms, self.hit());
        out
    }
}

pub fn step(tool: &str, args: Value) -> Value {
    json!({"tool": tool, "args": args})
}

pub fn plan(steps: &[Value]) -> String {
    json!({ "steps": steps }).to_string()
}
