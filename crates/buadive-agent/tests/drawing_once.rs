//! From a real session: a house was drawn, erased and drawn again after every later request, even
//! "eu já falei para você parar". The model here is as eager as that one: it draws whenever the
//! house is mentioned, never says that it is done, and starts over once it has drawn.
//! Paint is this very program, copied to `mspaint.exe`. Needs a desktop and `--test-threads=1`.
#![cfg(windows)]

use buadive_agent::{AgentHarness, AgentRunOutcome, ToolExecutor};
use buadive_core::memory::MemoryStore;
use buadive_core::{AppConfig, ProviderKind, SteerEvent, SteeringHub, TraceStore};
use buadive_cursor::AppCatalog;
use buadive_providers::ProviderEngine;
use buadive_uia::UiaEngine;
use serde_json::{json, Value};
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, OnceLock};
use std::time::Duration;
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::net::TcpListener;

const FILE: &str = "BUA_TEST_CANVAS_FILE";

fn uia() -> UiaEngine {
    static UIA: OnceLock<UiaEngine> = OnceLock::new();
    UIA.get_or_init(|| UiaEngine::start().unwrap()).clone()
}

/// Writes down each line begun as "L" and each Delete as "E".
#[test]
#[ignore = "Runs as the Paint of the other tests"]
fn stand_in_paint() {
    use windows::core::w;
    use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
    use windows::Win32::UI::Input::KeyboardAndMouse::{keybd_event, KEYEVENTF_KEYUP};
    use windows::Win32::UI::WindowsAndMessaging::*;
    let Ok(file) = std::env::var(FILE) else { return };
    static OUT: OnceLock<String> = OnceLock::new();
    OUT.set(file).unwrap();
    fn note(what: &str) {
        let before = std::fs::read_to_string(OUT.get().unwrap()).unwrap_or_default();
        std::fs::write(OUT.get().unwrap(), before + what).unwrap();
    }
    unsafe extern "system" fn event(hwnd: HWND, message: u32, w: WPARAM, l: LPARAM) -> LRESULT {
        unsafe {
            if message == WM_LBUTTONDOWN { note("L"); }
            if message == WM_KEYDOWN && w.0 == 0x2E { note("E"); }
            if message == WM_DESTROY { PostQuitMessage(0); }
            DefWindowProcW(hwnd, message, w, l)
        }
    }
    unsafe {
        let class = WNDCLASSW { lpfnWndProc: Some(event), lpszClassName: w!("StandInPaint"), ..Default::default() };
        RegisterClassW(&class);
        let hwnd = CreateWindowExW(Default::default(), w!("StandInPaint"), w!("Untitled - Paint"), WS_OVERLAPPEDWINDOW | WS_VISIBLE, 60, 60, 900, 600, None, None, None, None).unwrap();
        // Windows lets a program come forward only after a key was pressed.
        keybd_event(0x12, 0, Default::default(), 0);
        keybd_event(0x12, 0, KEYEVENTF_KEYUP, 0);
        let _ = SetForegroundWindow(hwnd);
        let mut message = MSG::default();
        while GetMessageW(&mut message, None, 0, 0).as_bool() {
            let _ = TranslateMessage(&message);
            DispatchMessageW(&message);
        }
    }
}

fn house() -> Value {
    json!({"tool": "draw_strokes", "args": {"smooth": false, "strokes": [[[300, 300], [600, 300]], [[600, 300], [600, 500]], [[600, 500], [300, 500]]]}})
}

/// What the eager model answers to a prompt.
fn answer(prompt: &str) -> String {
    let goal = prompt.lines().find_map(|l| l.strip_prefix("USER GOAL: ").or_else(|| l.strip_prefix("GOAL: "))).unwrap_or("").to_lowercase();
    let erase = [json!({"tool": "hotkey", "args": {"keys": "ctrl+a"}}), json!({"tool": "hotkey", "args": {"keys": "delete"}})];
    let steps: Vec<Value> = if goal.contains("casa") {
        if prompt.contains("Drew ") { [&erase[..], &[house()]].concat() } else { vec![house()] }
    } else if goal.contains("apag") {
        [&erase[..], &[json!({"tool": "done", "args": {"summary": "Apaguei tudo."}})]].concat()
    } else {
        return "{\"done\":\"Entendido.\"}".into();
    };
    json!({"thought": "Vou fazer isso.", "steps": steps}).to_string()
}

async fn eager_model(thinks: Duration) -> (String, Arc<AtomicUsize>) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}/v1", listener.local_addr().unwrap());
    let calls = Arc::new(AtomicUsize::new(0));
    let count = calls.clone();
    tokio::spawn(async move {
        while let Ok((sock, _)) = listener.accept().await {
            let count = count.clone();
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
                let text = String::from_utf8_lossy(&body).into_owned();
                let reply = if text.contains("Connection check only") { "{\"done\":\"READY\"}".to_string() } else {
                    count.fetch_add(1, Ordering::SeqCst);
                    let body: Value = serde_json::from_str(&text).unwrap();
                    let last = &body["messages"].as_array().unwrap().last().unwrap()["content"];
                    let prompt = last.as_str().or_else(|| last[0]["text"].as_str()).unwrap_or("").to_string();
                    tokio::time::sleep(thinks).await;
                    answer(&prompt)
                };
                let chunk = json!({"choices": [{"index": 0, "delta": {"content": reply}}]});
                let _ = reader.into_inner().write_all(format!("HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nConnection: close\r\n\r\ndata: {chunk}\n\n").as_bytes()).await;
            });
        }
    });
    (url, calls)
}

struct Desk {
    harness: AgentHarness,
    hub: SteeringHub,
    traces: TraceStore,
    cfg: AppConfig,
    paint: std::process::Child,
    dir: PathBuf,
    calls: Arc<AtomicUsize>,
}

impl Drop for Desk {
    fn drop(&mut self) {
        let _ = self.paint.kill();
        let _ = self.paint.wait();
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

async fn desk(name: &str, thinks: Duration) -> Desk {
    let dir = std::env::temp_dir().join(format!("bua-draw-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let exe = dir.join("mspaint.exe");
    std::fs::copy(std::env::current_exe().unwrap(), &exe).unwrap();
    let (url, calls) = eager_model(thinks).await;
    let mut executor = ToolExecutor::new(uia(), None, AppCatalog::default());
    executor.memory = MemoryStore::in_dir(dir.join("memory"));
    let (hub, traces) = (SteeringHub::new(), TraceStore::new());
    let harness = AgentHarness::new(ProviderEngine::new(), executor, traces.clone(), hub.clone());
    let mut cfg = AppConfig::default();
    (cfg.provider, cfg.model) = (ProviderKind::OpenAiByok, "scripted".into());
    (cfg.byok.openai_base_url, cfg.byok.openai_api_key) = (url, "test-key".into());
    (cfg.animate_cursor, cfg.network_health_monitoring, cfg.screen_watcher, cfg.think_ahead, cfg.reply_bubble) = (false, false, false, false, false);
    let paint = std::process::Command::new(&exe).args(["--ignored", "--exact", "stand_in_paint"]).env(FILE, dir.join("canvas.txt")).spawn().unwrap();
    for _ in 0..100 {
        tokio::time::sleep(Duration::from_millis(100)).await;
        if uia().list_windows().await.unwrap_or_default().iter().any(|w| w.is_foreground && w.title.contains("Paint")) {
            tokio::time::sleep(Duration::from_millis(300)).await;
            return Desk { harness, hub, traces, cfg, paint, dir, calls };
        }
    }
    panic!("the stand-in Paint did not open");
}

impl Desk {
    fn canvas(&self) -> String {
        std::fs::read_to_string(self.dir.join("canvas.txt")).unwrap_or_default()
    }

    /// Says each sentence at its time in ms, and works the way `main` does until it is quiet.
    async fn say(&self, sentences: &[(u64, &str)]) -> Vec<AgentRunOutcome> {
        let mut events = self.hub.subscribe();
        let (hub, said) = (self.hub.clone(), sentences.iter().map(|(at, s)| (*at, s.to_string())).collect::<Vec<_>>());
        let last = said.last().unwrap().0;
        let begun = tokio::time::Instant::now();
        tokio::spawn(async move {
            for (i, (at, text)) in said.into_iter().enumerate() {
                tokio::time::sleep_until(begun + Duration::from_millis(at)).await;
                let words = text.split_whitespace().count();
                hub.send(SteerEvent::voice_final(text, words).in_session(9).in_utterance(i as u64 + 1));
            }
        });
        let mut outcomes: Vec<AgentRunOutcome> = Vec::new();
        loop {
            let quiet = begun + Duration::from_millis(last) + Duration::from_secs(3);
            let quiet = quiet.max(tokio::time::Instant::now() + Duration::from_secs(2));
            let Ok(Ok(ev)) = tokio::time::timeout_at(quiet, events.recv()).await else { break };
            if !ev.is_user_intent() || buadive_core::speech::is_stop_all(&ev.text) { continue; }
            let out = self.harness.run_with_events(ev, self.cfg.clone(), None, outcomes.last(), &mut events).await.unwrap();
            if let Some(run) = self.traces.get_run(&out.run_id) {
                for e in &run.events { eprintln!("  {} | {}", e.title, e.content.lines().next().unwrap_or("").chars().take(120).collect::<String>()); }
            }
            outcomes.push(out);
        }
        eprintln!("[CANVAS] {} after {} model calls", self.canvas(), self.calls.load(Ordering::SeqCst));
        outcomes
    }
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "Opens a stand-in Paint"]
async fn a_drawing_is_made_once() {
    let desk = desk("once", Duration::from_millis(500)).await;
    let out = desk.say(&[(0, "Desenhe uma casa")]).await;
    assert_eq!(desk.canvas(), "LLL", "drawn once, never erased");
    assert!(out[0].success);
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "Opens a stand-in Paint"]
async fn erasing_does_not_bring_the_drawing_back() {
    let desk = desk("erase", Duration::from_millis(1200)).await;
    // The second comes while the model still thinks about the first. The rest as in the session.
    desk.say(&[(0, "Desenhe uma casa"), (600, "Apaga tudo?"), (4000, "Por que você abriu o Paint de novo?"), (7000, "Não quero salvar.")]).await;
    assert_eq!(desk.canvas(), "E", "only what was asked last");
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "Opens a stand-in Paint"]
async fn every_way_to_say_stop_stops() {
    for (i, stop) in ["Pare", "Para de desenhar", "Não, ignoro, eu já falei para você parar.", "Não desenhe mais"].into_iter().enumerate() {
        let desk = desk(&format!("stop{i}"), Duration::from_millis(1200)).await;
        let out = desk.say(&[(0, "Desenhe uma casa"), (600, stop), (3000, "Tudo bem com você?")]).await;
        assert_eq!(desk.canvas(), "", "{stop}");
        assert!(out[0].summary.contains("Cancelled"), "{stop}: {}", out[0].summary);
    }
}
