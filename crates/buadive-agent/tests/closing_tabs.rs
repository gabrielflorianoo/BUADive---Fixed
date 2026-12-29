//! From a real session: "Feche esse site" closed every tab, reopened ones too, and nothing said
//! afterwards stopped it. The model here is as eager as that one: it answers everything with Ctrl+W.
//! The browser is this very program, copied to `brave.exe`. Needs a desktop and `--test-threads=1`.
#![cfg(windows)]

use buadive_agent::{AgentHarness, AgentRunOutcome, ToolExecutor};
use buadive_core::memory::MemoryStore;
use buadive_core::{AppConfig, ProviderKind, SteerEvent, SteeringHub, TraceStore};
use buadive_cursor::AppCatalog;
use buadive_providers::ProviderEngine;
use buadive_uia::UiaEngine;
use serde_json::json;
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::net::TcpListener;

const CTRL_W: &str = "{\"tool\":\"hotkey\",\"args\":{\"keys\":\"ctrl+w\"}}";
const TABS: [&str; 6] = ["Mod do PvZ", "Discord", "WhatsApp", "PM no X", "Artificial Analysis", "Preco do Grok"];
const TABS_FILE: &str = "BUA_TEST_TABS_FILE";

fn uia() -> UiaEngine {
    static UIA: OnceLock<UiaEngine> = OnceLock::new();
    UIA.get_or_init(|| UiaEngine::start().unwrap()).clone()
}

/// A window named after its last tab. Ctrl+W closes that tab, and each change is written down.
#[test]
#[ignore = "Runs as the browser of the other tests"]
fn stand_in_browser() {
    use windows::core::w;
    use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
    use windows::Win32::UI::Input::KeyboardAndMouse::GetKeyState;
    use windows::Win32::UI::WindowsAndMessaging::*;
    static OPEN: Mutex<Vec<&'static str>> = Mutex::new(Vec::new());
    let Ok(file) = std::env::var(TABS_FILE) else { return };
    static FILE: OnceLock<String> = OnceLock::new();
    FILE.set(file).unwrap();
    fn show(hwnd: HWND) {
        let open = OPEN.lock().unwrap();
        std::fs::write(FILE.get().unwrap(), open.join("\n")).unwrap();
        let title: Vec<u16> = format!("{} - Brave\0", open.last().unwrap_or(&"Vazio")).encode_utf16().collect();
        unsafe { let _ = SetWindowTextW(hwnd, windows::core::PCWSTR(title.as_ptr())); }
    }
    unsafe extern "system" fn event(hwnd: HWND, message: u32, w: WPARAM, l: LPARAM) -> LRESULT {
        unsafe {
            if message == WM_KEYDOWN && w.0 == usize::from(b'W') && GetKeyState(0x11) < 0 {
                OPEN.lock().unwrap().pop();
                show(hwnd);
            }
            // Ctrl+Shift+T brings back the last one that was closed.
            if message == WM_KEYDOWN && w.0 == usize::from(b'T') && GetKeyState(0x11) < 0 && GetKeyState(0x10) < 0 {
                let mut open = OPEN.lock().unwrap();
                if let Some(next) = TABS.get(open.len()) { open.push(next); }
                drop(open);
                show(hwnd);
            }
            if message == WM_DESTROY {
                OPEN.lock().unwrap().clear();
                std::fs::write(FILE.get().unwrap(), "WINDOW CLOSED").unwrap();
                PostQuitMessage(0);
            }
            DefWindowProcW(hwnd, message, w, l)
        }
    }
    OPEN.lock().unwrap().extend(TABS);
    unsafe {
        let class = WNDCLASSW { lpfnWndProc: Some(event), lpszClassName: w!("StandInBrowser"), ..Default::default() };
        RegisterClassW(&class);
        let hwnd = CreateWindowExW(Default::default(), w!("StandInBrowser"), w!("Brave"), WS_OVERLAPPEDWINDOW | WS_VISIBLE, 60, 60, 900, 500, None, None, None, None).unwrap();
        show(hwnd);
        let _ = SetForegroundWindow(hwnd);
        let mut message = MSG::default();
        while GetMessageW(&mut message, None, 0, 0).as_bool() {
            let _ = TranslateMessage(&message);
            DispatchMessageW(&message);
        }
    }
}

struct Desk {
    harness: AgentHarness,
    hub: SteeringHub,
    traces: TraceStore,
    cfg: AppConfig,
    browser: std::process::Child,
    dir: PathBuf,
    calls: Arc<AtomicUsize>,
}

impl Drop for Desk {
    fn drop(&mut self) {
        let _ = self.browser.kill();
        let _ = self.browser.wait();
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

/// A model that takes `thinks` for each answer and always gives the same one.
async fn eager_model(answer: &'static str, thinks: Duration) -> (String, Arc<AtomicUsize>) {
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
                let reply = if String::from_utf8_lossy(&body).contains("Connection check only") { "{\"done\":\"READY\"}" } else {
                    count.fetch_add(1, Ordering::SeqCst);
                    tokio::time::sleep(thinks).await;
                    answer
                };
                let chunk = json!({"choices": [{"index": 0, "delta": {"content": reply}}]});
                let _ = reader.into_inner().write_all(format!("HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nConnection: close\r\n\r\ndata: {chunk}\n\n").as_bytes()).await;
            });
        }
    });
    (url, calls)
}

async fn desk(name: &str, answer: &'static str, thinks: Duration) -> Desk {
    let dir = std::env::temp_dir().join(format!("bua-tabs-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let exe = dir.join("brave.exe");
    std::fs::copy(std::env::current_exe().unwrap(), &exe).unwrap();
    let (url, calls) = eager_model(answer, thinks).await;
    let mut executor = ToolExecutor::new(uia(), None, AppCatalog::default());
    executor.memory = MemoryStore::in_dir(dir.join("memory"));
    let (hub, traces) = (SteeringHub::new(), TraceStore::new());
    let harness = AgentHarness::new(ProviderEngine::new(), executor, traces.clone(), hub.clone());
    let mut cfg = AppConfig::default();
    (cfg.provider, cfg.model) = (ProviderKind::OpenAiByok, "scripted".into());
    (cfg.byok.openai_base_url, cfg.byok.openai_api_key) = (url, "test-key".into());
    (cfg.animate_cursor, cfg.network_health_monitoring, cfg.screen_watcher, cfg.think_ahead, cfg.reply_bubble) = (false, false, false, false, false);
    let browser = std::process::Command::new(&exe).args(["--ignored", "--exact", "stand_in_browser"]).env(TABS_FILE, dir.join("tabs.txt")).spawn().unwrap();
    for _ in 0..100 {
        tokio::time::sleep(Duration::from_millis(100)).await;
        if uia().list_windows().await.unwrap_or_default().iter().any(|w| w.is_foreground && w.title.contains("Preco do Grok")) {
            tokio::time::sleep(Duration::from_millis(300)).await;
            return Desk { harness, hub, traces, cfg, browser, dir, calls };
        }
    }
    panic!("the browser did not open");
}

impl Desk {
    fn tabs(&self) -> Vec<String> {
        std::fs::read_to_string(self.dir.join("tabs.txt")).unwrap().lines().map(str::to_owned).collect()
    }

    /// Says each sentence at its time in ms, and lets the app work the way `main` does until it
    /// has been quiet for two seconds.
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
            let quiet = begun + Duration::from_millis(last) + Duration::from_secs(2);
            let quiet = quiet.max(tokio::time::Instant::now() + Duration::from_secs(1));
            let Ok(Ok(ev)) = tokio::time::timeout_at(quiet, events.recv()).await else { break };
            if !ev.is_user_intent() || buadive_core::speech::is_stop_all(&ev.text) { continue; }
            let out = self.harness.run_with_events(ev, self.cfg.clone(), None, outcomes.last(), &mut events).await.unwrap();
            outcomes.push(out);
        }
        if let Some(run) = outcomes.last().and_then(|o| self.traces.get_run(&o.run_id)) {
            for e in &run.events {
                eprintln!("  {} | {}", e.title, e.content.lines().next().unwrap_or("").chars().take(140).collect::<String>());
            }
        }
        eprintln!("[TABS] {:?} after {} model calls", self.tabs(), self.calls.load(Ordering::SeqCst));
        outcomes
    }
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "Opens a stand-in browser"]
async fn two_requests_close_two_tabs_and_nothing_said_later_closes_more() {
    let desk = desk("session", CTRL_W, Duration::from_millis(900)).await;
    // The sentences of the session, as they were transcribed.
    let out = desk.say(&[
        (0, "Feche esse site."),
        (2500, "Feche o site"),
        (5000, "Você vê?"),
        (8500, "Isso, esse não precisava abrir mais nenhum."),
    ]).await;
    assert_eq!(desk.tabs(), TABS[..4], "only the two tabs asked for");
    assert!(out[0].success && out[0].summary.contains("Preco do Grok"), "{}", out[0].summary);
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "Opens a stand-in browser"]
async fn requests_that_overlap_each_close_one_tab() {
    // Nothing here is a shortcut, so the slow model does all of it.
    let desk = desk("overlap", CTRL_W, Duration::from_millis(1500)).await;
    desk.say(&[(0, "Fecha isso"), (700, "Fecha isso também?")]).await;
    assert_eq!(desk.tabs(), TABS[..4]);
    assert_eq!(desk.calls.load(Ordering::SeqCst), 2, "one look for each request, none to go on");
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "Opens a stand-in browser"]
async fn repeating_a_shortcut_at_once_loses_nothing() {
    let desk = desk("fast", CTRL_W, Duration::from_millis(900)).await;
    desk.say(&[(0, "Feche esse site."), (150, "Feche o site"), (300, "Feche o site")]).await;
    assert_eq!(desk.tabs(), TABS[..3]);
    assert_eq!(desk.calls.load(Ordering::SeqCst), 0, "no model is needed");
}

/// From a real session: the model clicked "Close", which was the X of the whole browser.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "Opens a stand-in browser"]
async fn the_x_of_the_browser_closes_one_tab_only() {
    let desk = desk("x", "{\"steps\":[{\"tool\":\"click\",\"args\":{\"name\":\"Close\"}},{\"tool\":\"done\",\"args\":{\"summary\":\"Fechei.\"}}]}", Duration::from_millis(600)).await;
    desk.say(&[(0, "Pode fechar de novo, e você já tinha aberto duas.")]).await;
    let left = desk.tabs();
    assert!(left == TABS[..5] || left == TABS[..4], "{left:?}");
    // "Feche o navegador" means all of it.
    let whole = self::desk("whole", "{\"steps\":[{\"tool\":\"click\",\"args\":{\"name\":\"Close\"}},{\"tool\":\"done\",\"args\":{\"summary\":\"Fechei.\"}}]}", Duration::from_millis(600)).await;
    whole.say(&[(0, "Feche o navegador inteiro, pode ser?")]).await;
    assert_eq!(whole.tabs(), ["WINDOW CLOSED"]);
}

/// Took three questions and eight seconds in that session.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "Opens a stand-in browser"]
async fn closed_tabs_come_back_without_the_model() {
    let desk = desk("reopen", CTRL_W, Duration::from_millis(900)).await;
    desk.say(&[(0, "Feche esse site."), (400, "Feche o site"), (800, "Feche o site"), (2000, "Abra as duas últimas páginas que você fechou.")]).await;
    assert_eq!(desk.tabs(), TABS[..5]);
    assert_eq!(desk.calls.load(Ordering::SeqCst), 0);
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "Opens a stand-in browser"]
async fn a_close_left_behind_never_comes_back() {
    let desk = desk("left", CTRL_W, Duration::from_millis(1500)).await;
    desk.say(&[(0, "Fecha isso"), (600, "Você vê?")]).await;
    assert_eq!(desk.tabs(), TABS, "the user moved on before it happened");
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "Opens a stand-in browser"]
async fn stop_closing_stops_closing() {
    let desk = desk("stop", CTRL_W, Duration::from_millis(700)).await;
    // The second tab is about to close when the user says it.
    let out = desk.say(&[(0, "Feche todas as abas"), (1350, "Pare de fechar as abas")]).await;
    assert_eq!(desk.tabs(), TABS[..5]);
    assert!(out[0].summary.contains("Cancelled"), "{}", out[0].summary);
}

/// "Feche esse site" with another program in front, as when it is typed into BUA Dive itself.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "Opens a stand-in browser and Notepad"]
async fn a_site_is_closed_in_the_browser_even_from_another_window() {
    let mut desk = desk("other", CTRL_W, Duration::from_millis(300)).await;
    let mut notepad = std::process::Command::new("notepad").spawn().unwrap();
    for _ in 0..60 {
        tokio::time::sleep(Duration::from_millis(100)).await;
        if uia().list_windows().await.unwrap_or_default().iter().any(|w| w.is_foreground && w.title.contains("Notepad")) { break; }
    }
    let out = desk.say(&[(300, "Feche esse site.")]).await;
    assert_eq!(desk.tabs(), TABS[..5]);
    assert!(out[0].summary.contains("Preco do Grok"), "{}", out[0].summary);
    // Without a browser it says so instead of claiming to have closed something.
    let _ = desk.browser.kill();
    let _ = desk.browser.wait();
    tokio::time::sleep(Duration::from_millis(500)).await;
    let out = desk.say(&[(0, "Feche esse site.")]).await;
    let _ = notepad.kill();
    assert!(!out[0].success && out[0].summary.contains("no open browser"), "{}", out[0].summary);
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "Opens a stand-in browser"]
async fn one_page_never_means_the_whole_browser() {
    let desk = desk("window", "{\"tool\":\"window_control\",\"args\":{\"action\":\"close\",\"title\":\"Brave\"}}", Duration::from_millis(300)).await;
    // "Outro" keeps it from being a shortcut.
    desk.say(&[(0, "Feche mais um site")]).await;
    assert_eq!(desk.tabs(), TABS);
}
