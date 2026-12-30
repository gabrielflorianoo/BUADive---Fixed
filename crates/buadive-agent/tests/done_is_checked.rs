//! From a real session: the agent said seven times that a brown canvas was white, and that Paint was
//! closed without having pressed anything. The acting model here lies in the same way. The second
//! model only knows what is really on the canvas. Paint is this very program, copied to `mspaint.exe`.
//! Needs a desktop and `--test-threads=1`.
#![cfg(windows)]

use buadive_agent::{AgentHarness, AgentRunOutcome, ToolExecutor};
use buadive_core::memory::MemoryStore;
use buadive_core::{AppConfig, ProviderKind, SteerEvent, SteeringHub, TraceStore};
use buadive_cursor::AppCatalog;
use buadive_providers::ProviderEngine;
use buadive_uia::UiaEngine;
use serde_json::{json, Value};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::net::TcpListener;

const FILE: &str = "BUA_TEST_CANVAS_FILE";

fn uia() -> UiaEngine {
    static UIA: OnceLock<UiaEngine> = OnceLock::new();
    UIA.get_or_init(|| UiaEngine::start().unwrap()).clone()
}

/// A brown canvas. Delete does nothing to it, as in the session, and a click paints it white. The
/// file always says which color it has.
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
    static WHITE: AtomicBool = AtomicBool::new(false);
    fn note() { std::fs::write(OUT.get().unwrap(), if WHITE.load(Ordering::SeqCst) { "white" } else { "brown" }).unwrap(); }
    note();
    unsafe extern "system" fn event(hwnd: HWND, message: u32, w: WPARAM, l: LPARAM) -> LRESULT {
        use windows::Win32::Graphics::Gdi::{BeginPaint, CreateSolidBrush, DeleteObject, EndPaint, FillRect, InvalidateRect, PAINTSTRUCT};
        use windows::Win32::Foundation::COLORREF;
        unsafe {
            if message == WM_LBUTTONDOWN {
                WHITE.store(true, Ordering::SeqCst);
                note();
                let _ = InvalidateRect(hwnd, None, true);
            }
            if message == WM_PAINT {
                let mut paint = PAINTSTRUCT::default();
                let dc = BeginPaint(hwnd, &mut paint);
                let brush = CreateSolidBrush(COLORREF(if WHITE.load(Ordering::SeqCst) { 0xFFFFFF } else { 0x577AB9 }));
                FillRect(dc, &paint.rcPaint, brush);
                let _ = DeleteObject(brush);
                let _ = EndPaint(hwnd, &paint);
                return LRESULT(0);
            }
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

/// Every question to the acting model and to the second one, with its pictures.
#[derive(Default)]
struct Asked {
    acting: Vec<String>,
    eyes: Vec<(String, Vec<String>)>,
}

type Script = fn(&str) -> String;

async fn models(acting: Script, eyes_answer: bool, canvas: PathBuf) -> (String, Arc<Mutex<Asked>>) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}/v1", listener.local_addr().unwrap());
    let asked = Arc::new(Mutex::new(Asked::default()));
    let log = asked.clone();
    tokio::spawn(async move {
        while let Ok((sock, _)) = listener.accept().await {
            let (log, canvas) = (log.clone(), canvas.clone());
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
                    let pictures = last.as_array().into_iter().flatten().filter_map(|p| p["image_url"]["url"].as_str().map(str::to_owned)).collect();
                    log.lock().unwrap().eyes.push((prompt, pictures));
                    let color = std::fs::read_to_string(&canvas).unwrap_or_default();
                    match (eyes_answer, color.as_str()) {
                        (false, _) => "I am not sure what you mean.".into(),
                        (true, "white") => json!({"now": "The canvas is white.", "done": "yes", "missing": ""}).to_string(),
                        _ => json!({"now": "The canvas is brown.", "done": "no", "missing": "O canvas continua marrom."}).to_string(),
                    }
                } else if prompt.contains("Connection check only") { "{\"done\":\"READY\"}".into() } else {
                    let reply = acting(&prompt);
                    log.lock().unwrap().acting.push(prompt);
                    reply
                };
                let chunk = json!({"choices": [{"index": 0, "delta": {"content": reply}}]});
                let _ = reader.into_inner().write_all(format!("HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nConnection: close\r\n\r\ndata: {chunk}\n\n").as_bytes()).await;
            });
        }
    });
    (url, asked)
}

fn plan(steps: &[Value], summary: &str) -> String {
    let steps = [steps, &[json!({"tool": "done", "args": {"summary": summary}})]].concat();
    json!({ "steps": steps }).to_string()
}

fn erase() -> [Value; 2] {
    [json!({"tool": "hotkey", "args": {"keys": "ctrl+a"}}), json!({"tool": "hotkey", "args": {"keys": "delete"}})]
}

struct Desk {
    harness: AgentHarness,
    hub: SteeringHub,
    traces: TraceStore,
    cfg: AppConfig,
    paint: std::process::Child,
    dir: PathBuf,
    asked: Arc<Mutex<Asked>>,
}

impl Drop for Desk {
    fn drop(&mut self) {
        let _ = self.paint.kill();
        let _ = self.paint.wait();
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

async fn desk(name: &str, acting: Script, eyes_answer: bool) -> Desk {
    let dir = std::env::temp_dir().join(format!("bua-eyes-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let exe = dir.join("mspaint.exe");
    std::fs::copy(std::env::current_exe().unwrap(), &exe).unwrap();
    let (url, asked) = models(acting, eyes_answer, dir.join("canvas.txt")).await;
    let mut executor = ToolExecutor::new(uia(), None, AppCatalog::default());
    executor.memory = MemoryStore::in_dir(dir.join("memory"));
    let (hub, traces) = (SteeringHub::new(), TraceStore::new());
    let harness = AgentHarness::new(ProviderEngine::new(), executor, traces.clone(), hub.clone());
    let mut cfg = AppConfig::default();
    (cfg.provider, cfg.model) = (ProviderKind::OpenAiByok, "scripted".into());
    (cfg.byok.openai_base_url, cfg.byok.openai_api_key) = (url, "test-key".into());
    (cfg.animate_cursor, cfg.network_health_monitoring, cfg.screen_watcher, cfg.think_ahead, cfg.reply_bubble) = (false, false, true, false, false);
    let paint = std::process::Command::new(&exe).args(["--ignored", "--exact", "stand_in_paint"]).env(FILE, dir.join("canvas.txt")).spawn().unwrap();
    for _ in 0..100 {
        tokio::time::sleep(Duration::from_millis(100)).await;
        if uia().list_windows().await.unwrap_or_default().iter().any(|w| w.is_foreground && w.title.contains("Paint")) {
            tokio::time::sleep(Duration::from_millis(300)).await;
            return Desk { harness, hub, traces, cfg, paint, dir, asked };
        }
    }
    panic!("the stand-in Paint did not open");
}

impl Desk {
    fn canvas(&self) -> String {
        std::fs::read_to_string(self.dir.join("canvas.txt")).unwrap_or_default()
    }

    async fn ask(&self, text: &str, before: Option<&AgentRunOutcome>) -> AgentRunOutcome {
        let ev = SteerEvent::voice_final(text, text.split_whitespace().count()).in_session(9);
        let out = self.harness.run_with_events(ev, self.cfg.clone(), None, before, &mut self.hub.subscribe()).await.unwrap();
        if let Some(run) = self.traces.get_run(&out.run_id) {
            for e in &run.events { eprintln!("  {} | {}", e.title, e.content.lines().next().unwrap_or("").chars().take(150).collect::<String>()); }
        }
        let asked = self.asked.lock().unwrap();
        eprintln!("[CHECKED] \"{text}\": canvas {}, {} questions, {} looks, said: {}", self.canvas(), asked.acting.len(), asked.eyes.len(), out.summary);
        out
    }
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "Opens a stand-in Paint"]
async fn a_false_done_comes_back_with_what_is_really_there() {
    let desk = desk("back", |prompt| if prompt.contains("[YOUR EYES]") {
        plan(&[json!({"tool": "click", "args": {"x": 500, "y": 400}})], "Agora o canvas está branco.")
    } else { plan(&erase(), "Apaguei tudo: o canvas ficou branco.") }, true).await;
    let out = desk.ask("Deixa o canvas todo branco", None).await;
    assert_eq!((desk.canvas().as_str(), out.success, out.summary.as_str()), ("white", true, "Agora o canvas está branco."));
    let asked = desk.asked.lock().unwrap();
    assert_eq!((asked.acting.len(), asked.eyes.len()), (2, 2));
    assert!(asked.acting[1].contains("The canvas is brown.") && asked.acting[1].contains("O canvas continua marrom."), "{}", asked.acting[1]);
    let (question, pictures) = &asked.eyes[1];
    assert!(question.contains("Deixa o canvas todo branco") && question.contains("delete") && question.contains("click"), "{question}");
    assert!(pictures.len() == 2 && pictures[0] != pictures[1], "before and after");
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "Opens a stand-in Paint"]
async fn what_never_works_is_admitted() {
    let desk = desk("never", |_| plan(&erase(), "Apaguei tudo: o canvas ficou branco."), true).await;
    let out = desk.ask("Deixa o canvas todo branco", None).await;
    assert!(!out.success && out.summary.contains("não consegui") && out.summary.contains("marrom"), "{}", out.summary);
    assert_eq!(desk.asked.lock().unwrap().acting.len(), 3, "two more tries, then the truth");
    // The next request knows what was seen.
    let _ = desk.ask("Me diga uma cor", Some(&out)).await;
    assert!(desk.asked.lock().unwrap().acting[3].contains("[WHAT YOUR EYES SAW"));
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "Opens a stand-in Paint"]
async fn paint_is_closed_only_when_its_window_is_gone() {
    let desk = desk("close", |prompt| if prompt.contains("still open") {
        plan(&[json!({"tool": "window_control", "args": {"action": "close", "title": "Paint"}})], "Fechei o Paint.")
    } else { "{\"done\":\"O Paint já foi fechado.\"}".into() }, true).await;
    let out = desk.ask("Feche o Paint de vez.", None).await;
    assert_eq!(out.summary, "Fechei o Paint.");
    assert!(!uia().list_windows().await.unwrap().iter().any(|w| w.title.contains("Untitled - Paint")));
    let asked = desk.asked.lock().unwrap();
    assert_eq!((asked.acting.len(), asked.eyes.len()), (2, 0), "Windows knows it, so no picture is needed");
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "Opens a stand-in Paint"]
async fn without_an_answer_the_first_one_looks_itself() {
    let desk = desk("blind", |prompt| if prompt.contains("[LOOK AT THE RESULT]") || prompt.contains("[YOUR EYES]") {
        plan(&[json!({"tool": "click", "args": {"x": 500, "y": 400}})], "Agora está branco.")
    } else { plan(&erase(), "O canvas ficou branco.") }, false).await;
    let out = desk.ask("Deixa o canvas todo branco", None).await;
    assert_eq!((desk.canvas().as_str(), out.success), ("white", true), "{}", out.summary);
}
