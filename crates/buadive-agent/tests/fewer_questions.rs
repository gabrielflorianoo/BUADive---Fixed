//! One plan should do a whole request. The program here shows its next button only a moment after
//! the last one was pressed, like a page that loads. The model answers as fast as a real one and
//! always plans everything that is left. Needs a desktop and `--test-threads=1`.
#![cfg(windows)]

use buadive_agent::{AgentHarness, AgentRunOutcome, ToolExecutor};
use buadive_core::memory::MemoryStore;
use buadive_core::{AppConfig, ProviderKind, SteerEvent, SteeringHub, TraceStore};
use buadive_cursor::AppCatalog;
use buadive_providers::ProviderEngine;
use buadive_uia::{UiaEngine, UiaEventWatcher};
use serde_json::{json, Value};
use std::path::PathBuf;
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::net::TcpListener;

/// Pressing one shows the next, after so many ms.
const BUTTONS: [(&str, u64); 4] = [("Entrar", 0), ("Pedidos", 900), ("Pendentes", 700), ("Exportar", 700)];
const FILE: &str = "BUA_TEST_PRESSED_FILE";
const STOPS_AT: &str = "BUA_TEST_STOPS_AT";
/// How long each button takes to show up instead, for a program that loads slowly.
const SLOW: &str = "BUA_TEST_SLOW_MS";

fn uia() -> UiaEngine {
    static UIA: OnceLock<UiaEngine> = OnceLock::new();
    UIA.get_or_init(|| UiaEngine::start().unwrap()).clone()
}

#[test]
#[ignore = "Runs as the program of the other tests"]
fn stand_in_program() {
    use windows::core::{w, PCWSTR};
    use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
    use windows::Win32::UI::WindowsAndMessaging::*;
    let Ok(file) = std::env::var(FILE) else { return };
    static OUT: OnceLock<String> = OnceLock::new();
    OUT.set(file).unwrap();
    fn button(parent: HWND, i: usize) {
        let name: Vec<u16> = format!("{}\0", BUTTONS[i].0).encode_utf16().collect();
        unsafe { let _ = CreateWindowExW(Default::default(), w!("BUTTON"), PCWSTR(name.as_ptr()), WS_CHILD | WS_VISIBLE, 40, 40 + 60 * i as i32, 200, 40, parent, HMENU((100 + i) as *mut _), None, None); }
    }
    unsafe extern "system" fn event(hwnd: HWND, message: u32, w: WPARAM, l: LPARAM) -> LRESULT {
        unsafe {
            if message == WM_COMMAND && (100..100 + BUTTONS.len()).contains(&(w.0 & 0xffff)) {
                let i = (w.0 & 0xffff) - 100;
                let before = std::fs::read_to_string(OUT.get().unwrap()).unwrap_or_default();
                std::fs::write(OUT.get().unwrap(), format!("{before}{}\n", BUTTONS[i].0)).unwrap();
                let stops = std::env::var(STOPS_AT).ok().and_then(|n| n.parse().ok()).unwrap_or(BUTTONS.len());
                if i + 1 < BUTTONS.len() && i + 1 < stops {
                    let after = std::env::var(SLOW).ok().and_then(|ms| ms.parse().ok()).unwrap_or(BUTTONS[i + 1].1 as u32);
                    SetTimer(hwnd, 200 + i + 1, after, None);
                }
                if i + 1 == BUTTONS.len() { let _ = SetWindowTextW(hwnd, w!("Exportado com sucesso")); }
            }
            if message == WM_TIMER {
                let _ = KillTimer(hwnd, w.0);
                button(hwnd, w.0 - 200);
            }
            if message == WM_DESTROY { PostQuitMessage(0); }
            DefWindowProcW(hwnd, message, w, l)
        }
    }
    unsafe {
        let class = WNDCLASSW { lpfnWndProc: Some(event), lpszClassName: w!("StandInProgram"), ..Default::default() };
        RegisterClassW(&class);
        let hwnd = CreateWindowExW(Default::default(), w!("StandInProgram"), w!("Loja de teste"), WS_OVERLAPPEDWINDOW | WS_VISIBLE, 60, 60, 900, 500, None, None, None, None).unwrap();
        button(hwnd, 0);
        // Windows lets a program come forward only after a key was pressed.
        use windows::Win32::UI::Input::KeyboardAndMouse::{keybd_event, KEYEVENTF_KEYUP};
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

struct Desk {
    harness: AgentHarness,
    hub: SteeringHub,
    traces: TraceStore,
    cfg: AppConfig,
    program: std::process::Child,
    _watcher: Option<UiaEventWatcher>,
    dir: PathBuf,
    /// Every request to the model.
    asked: Arc<Mutex<Vec<Value>>>,
}

impl Drop for Desk {
    fn drop(&mut self) {
        let _ = self.program.kill();
        let _ = self.program.wait();
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

/// The first word after 900 ms, then about 320 characters a second.
async fn model(plan: impl Fn(&[String], &str) -> String + Send + Sync + 'static, pressed: PathBuf) -> (String, Arc<Mutex<Vec<Value>>>) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}/v1", listener.local_addr().unwrap());
    let asked = Arc::new(Mutex::new(Vec::new()));
    let (log, plan) = (asked.clone(), Arc::new(plan));
    tokio::spawn(async move {
        while let Ok((sock, _)) = listener.accept().await {
            let (log, plan, pressed) = (log.clone(), plan.clone(), pressed.clone());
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
                let mut sock = reader.into_inner();
                let _ = sock.write_all(b"HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nConnection: close\r\n\r\n").await;
                let text = String::from_utf8_lossy(&body).into_owned();
                let reply = if text.contains("Connection check only") { "{\"done\":\"READY\"}".to_string() } else {
                    let body: Value = serde_json::from_str(&text).unwrap();
                    let prompt = body["messages"].as_array().unwrap().last().unwrap()["content"].to_string();
                    log.lock().unwrap().push(body);
                    tokio::time::sleep(Duration::from_millis(900)).await;
                    let done: Vec<String> = std::fs::read_to_string(pressed).unwrap_or_default().lines().map(str::to_owned).collect();
                    plan(&done, &prompt)
                };
                let letters: Vec<char> = reply.chars().collect();
                for piece in letters.chunks(8) {
                    let chunk = json!({"choices": [{"index": 0, "delta": {"content": piece.iter().collect::<String>()}}]});
                    if sock.write_all(format!("data: {chunk}\n\n").as_bytes()).await.is_err() { return; }
                    tokio::time::sleep(Duration::from_millis(25)).await;
                }
            });
        }
    });
    (url, asked)
}

/// Presses whatever is left, by name, all in one plan.
fn whole_plan(done: &[String], _: &str) -> String {
    let mut steps: Vec<Value> = BUTTONS.iter().skip(done.len()).map(|(b, _)| json!({"tool": "click", "args": {"name": b}})).collect();
    steps.push(json!({"tool": "done", "args": {"summary": "Exportei os pedidos pendentes."}}));
    json!({"thought": "Vou abrir os pedidos e exportar os pendentes.", "steps": steps}).to_string()
}

async fn desk(name: &str, stops_at: usize, plan: impl Fn(&[String], &str) -> String + Send + Sync + 'static) -> Desk {
    desk_slow(name, stops_at, None, plan).await
}

async fn desk_slow(name: &str, stops_at: usize, slow_ms: Option<u32>, plan: impl Fn(&[String], &str) -> String + Send + Sync + 'static) -> Desk {
    let dir = std::env::temp_dir().join(format!("bua-fewer-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let exe = dir.join("loja.exe");
    std::fs::copy(std::env::current_exe().unwrap(), &exe).unwrap();
    let pressed = dir.join("pressed.txt");
    let (url, asked) = model(plan, pressed.clone()).await;
    let mut executor = ToolExecutor::new(uia(), None, AppCatalog::default());
    executor.memory = MemoryStore::in_dir(dir.join("memory"));
    let (hub, traces) = (SteeringHub::new(), TraceStore::new());
    let mut cfg = AppConfig::default();
    // As in the app: a change on the screen reaches the harness by itself.
    let watcher = UiaEventWatcher::start(uia(), hub.clone(), cfg.dom_debounce_ms, tokio::runtime::Handle::current()).ok();
    if let Some(w) = &watcher { executor = executor.with_uia_signal(w.change_signal()); }
    let mut harness = AgentHarness::new(ProviderEngine::new(), executor, traces.clone(), hub.clone());
    if let Some(w) = &watcher { harness = harness.with_dom_watch_flag(w.active_flag()); }
    (cfg.provider, cfg.model) = (ProviderKind::OpenAiByok, "gpt-6-luna".into());
    (cfg.byok.openai_base_url, cfg.byok.openai_api_key) = (url, "test-key".into());
    (cfg.animate_cursor, cfg.network_health_monitoring, cfg.screen_watcher, cfg.think_ahead, cfg.reply_bubble) = (false, false, false, false, false);
    let mut command = std::process::Command::new(&exe);
    command.args(["--ignored", "--exact", "stand_in_program"]).env(FILE, &pressed).env(STOPS_AT, stops_at.to_string());
    if let Some(ms) = slow_ms {
        command.env(SLOW, ms.to_string());
    }
    let program = command.spawn().unwrap();
    for _ in 0..100 {
        tokio::time::sleep(Duration::from_millis(100)).await;
        if uia().list_windows().await.unwrap_or_default().iter().any(|w| w.is_foreground && w.title.contains("Loja")) {
            tokio::time::sleep(Duration::from_millis(300)).await;
            return Desk { harness, hub, traces, cfg, program, _watcher: watcher, dir, asked };
        }
    }
    panic!("the program did not open");
}

impl Desk {
    fn pressed(&self) -> Vec<String> {
        std::fs::read_to_string(self.dir.join("pressed.txt")).unwrap_or_default().lines().map(str::to_owned).collect()
    }

    async fn ask(&self, text: &str) -> (AgentRunOutcome, Duration) {
        let begun = Instant::now();
        let out = self.harness.run_with_events(SteerEvent::voice_final(text, text.split_whitespace().count()), self.cfg.clone(), None, None, &mut self.hub.subscribe()).await.unwrap();
        let took = begun.elapsed();
        if let Some(run) = self.traces.get_run(&out.run_id) {
            for e in &run.events {
                eprintln!("  {} | {}", e.title, e.content.lines().next().unwrap_or("").chars().take(140).collect::<String>());
            }
        }
        eprintln!("[MEASURED] \"{text}\": {} questions, {} ms, pressed {:?}, {}", self.asked.lock().unwrap().len(), took.as_millis(), self.pressed(), out.summary);
        (out, took)
    }
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "Opens a stand-in program"]
async fn one_plan_does_a_request_across_screens_that_load() {
    let desk = desk("whole", BUTTONS.len(), whole_plan).await;
    let (out, _) = desk.ask("Entra nos pedidos e exporta os pendentes").await;
    assert!(out.success);
    assert_eq!(desk.pressed(), BUTTONS.map(|b| b.0), "each once, in order");
    assert_eq!(desk.asked.lock().unwrap().len(), 1);
}

/// "Click Confirm" while the page is still loading: the program waits some seconds for it.
/// A choice on a screen that is not there yet costs a small question, not a whole turn.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "Opens a stand-in program"]
async fn a_pick_is_asked_on_its_own_once_the_list_is_there() {
    let desk = desk("pick", BUTTONS.len(), |_, prompt| {
        if prompt.contains("Condition:") {
            // The number of "Pedidos" in the list, or 0 while it has not arrived.
            return prompt.split("\\n").find_map(|l| l.strip_suffix(". Pedidos")).unwrap_or("0").to_string();
        }
        json!({"steps": [{"tool": "click", "args": {"name": "Entrar"}}, {"tool": "click", "args": {"pick": "o botão que abre os pedidos"}},
            {"tool": "click", "args": {"name": "Pendentes"}}, {"tool": "click", "args": {"name": "Exportar"}},
            {"tool": "done", "args": {"summary": "Exportei os pedidos pendentes."}}]}).to_string()
    }).await;
    let (out, _) = desk.ask("Entra nos pedidos e exporta os pendentes").await;
    assert!(out.success);
    assert_eq!(desk.pressed(), BUTTONS.map(|b| b.0), "each once, in order");
    let asked = desk.asked.lock().unwrap();
    assert!((2..=3).contains(&asked.len()), "one plan and one or two small questions, got {}", asked.len());
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "Opens a stand-in program"]
async fn a_repeat_runs_every_round_after_one_question() {
    let desk = desk("repeat", BUTTONS.len(), |_, _| {
        json!({"steps": [{"tool": "repeat", "args": {"items": BUTTONS.map(|b| b.0), "steps": [{"tool": "click", "args": {"name": "{item}"}}]}},
            {"tool": "done", "args": {"summary": "Exportei os pedidos pendentes."}}]}).to_string()
    }).await;
    let (out, _) = desk.ask("Entra nos pedidos e exporta os pendentes").await;
    assert!(out.success);
    assert_eq!(desk.pressed(), BUTTONS.map(|b| b.0), "each once, in order");
    assert_eq!(desk.asked.lock().unwrap().len(), 1);
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "Opens a stand-in program"]
async fn a_button_that_takes_seconds_is_waited_for() {
    let desk = desk_slow("slow", BUTTONS.len(), Some(2300), whole_plan).await;
    let (out, _) = desk.ask("Entra nos pedidos e exporta os pendentes").await;
    assert!(out.success);
    assert_eq!(desk.pressed(), BUTTONS.map(|b| b.0), "each once, in order");
    assert_eq!(desk.asked.lock().unwrap().len(), 1, "it waited instead of asking the model again");
}

/// The same with a model that looks after each step, to compare the time.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "Opens a stand-in program"]
async fn one_step_per_answer_takes_a_question_for_each() {
    let desk = desk("steps", BUTTONS.len(), |done, _| match BUTTONS.get(done.len()) {
        Some((button, _)) => json!({"thought": format!("Vou clicar em {button}."), "tool": "click", "args": {"name": button}}).to_string(),
        None => "{\"done\":\"Exportei os pedidos pendentes.\"}".into(),
    }).await;
    desk.ask("Entra nos pedidos e exporta os pendentes").await;
    assert_eq!(desk.pressed(), BUTTONS.map(|b| b.0));
    assert_eq!(desk.asked.lock().unwrap().len(), BUTTONS.len() + 1);
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "Opens a stand-in program"]
async fn what_never_shows_up_goes_back_to_the_model_with_more_thought() {
    // The third button never comes. Whoever only reads the plan would call it done.
    let desk = desk("missing", 2, |done, prompt| {
        if prompt.contains("did not show up") { "{\"done\":\"Não achei os pendentes nesta tela.\"}".into() } else { whole_plan(done, prompt) }
    }).await;
    let (out, _) = desk.ask("Entra nos pedidos e exporta os pendentes").await;
    assert_eq!(desk.pressed(), ["Entrar", "Pedidos"]);
    assert!(out.summary.contains("Não achei"), "{}", out.summary);
    let asked = desk.asked.lock().unwrap();
    assert_eq!(asked.len(), 2);
    assert_eq!((&asked[0]["reasoning_effort"], &asked[1]["reasoning_effort"]), (&json!("low"), &json!("medium")));
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "Opens a stand-in program"]
async fn a_promise_that_is_not_kept_is_not_called_done() {
    let desk = desk("promise", BUTTONS.len(), |done, _| match done.len() {
        0 => json!({"steps": [{"tool": "click", "args": {"name": "Entrar"}, "expect": "Exportado"}, {"tool": "done", "args": {"summary": "Exportei."}}]}).to_string(),
        _ => "{\"done\":\"Só entrei, ainda não exportei.\"}".into(),
    }).await;
    let (out, _) = desk.ask("Entra na loja e exporta").await;
    assert_eq!(desk.asked.lock().unwrap().len(), 2);
    assert!(out.summary.contains("ainda não"), "{}", out.summary);
}
