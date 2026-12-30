//! A crowded page in a real Edge and a scripted model that has not seen the menu yet: from a real
//! session in which "cancele o que você acabou de fazer" took ten questions. The menu was at the
//! end of the page and never got into the list, and its entry had another name than expected.
//! Needs a desktop and `--test-threads=1`.
#![cfg(windows)]

use buadive_agent::{AgentHarness, AgentRunOutcome, ToolExecutor};
use buadive_core::memory::MemoryStore;
use buadive_core::{AppConfig, ProviderKind, SteerEvent, SteeringHub, TraceStore};
use buadive_cursor::{AppCatalog, WindowAction};
use buadive_providers::ProviderEngine;
use buadive_uia::UiaEngine;
use serde_json::{json, Value};
use std::path::PathBuf;
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::net::TcpListener;

fn uia() -> UiaEngine {
    static UIA: OnceLock<UiaEngine> = OnceLock::new();
    UIA.get_or_init(|| UiaEngine::start().unwrap()).clone()
}

type Script = fn(usize, &str) -> String;

/// Answers the acting model by the number of the question, and says yes to every check. `slow`: the
/// answer arrives in pieces, as from a real model, so its first step runs before the last one is known.
async fn model(script: Script, slow: bool) -> (String, Arc<Mutex<Vec<String>>>) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}/v1", listener.local_addr().unwrap());
    let asked: Arc<Mutex<Vec<String>>> = Default::default();
    let log = asked.clone();
    tokio::spawn(async move {
        while let Ok((sock, _)) = listener.accept().await {
            let log = log.clone();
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
                    json!({"now": "The page.", "done": "yes", "missing": ""}).to_string()
                } else if prompt.contains("Connection check only") { "{\"done\":\"READY\"}".into() } else {
                    let n = { let mut log = log.lock().unwrap(); log.push(prompt.clone()); log.len() - 1 };
                    tokio::time::sleep(Duration::from_millis(300)).await;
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
    (url, asked)
}

struct Desk {
    harness: AgentHarness,
    hub: SteeringHub,
    traces: TraceStore,
    cfg: AppConfig,
    hwnd: isize,
    dir: PathBuf,
    asked: Arc<Mutex<Vec<String>>>,
}

impl Drop for Desk {
    fn drop(&mut self) {
        let _ = buadive_cursor::manage_window_hwnd(self.hwnd, WindowAction::Close);
        std::thread::sleep(Duration::from_millis(800));
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

async fn desk(name: &str, script: Script) -> Desk {
    desk_on("menus", name, script).await
}

async fn desk_on(page: &str, name: &str, script: Script) -> Desk {
    let edge = [r"C:\Program Files (x86)\Microsoft\Edge\Application\msedge.exe", r"C:\Program Files\Microsoft\Edge\Application\msedge.exe"]
        .into_iter().find(|p| std::path::Path::new(p).exists()).expect("Edge is not installed");
    let dir = std::env::temp_dir().join(format!("bua-menus-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let (page, query) = page.split_once('?').map_or((page, String::new()), |(p, q)| (p, format!("?{q}")));
    let file = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join(format!("tests/pages/{page}.html"));
    std::process::Command::new(edge)
        .args([&format!("--app=file:///{}{query}", file.display().to_string().replace('\\', "/")), &format!("--user-data-dir={}", dir.join("edge").display())])
        .args(["--no-first-run", "--no-default-browser-check", "--disable-sync", "--force-renderer-accessibility", "--window-position=0,0", "--window-size=1000,720"])
        .spawn().unwrap();
    let (url, asked) = model(script, name.starts_with("slow")).await;
    let mut executor = ToolExecutor::new(uia(), None, AppCatalog::default());
    executor.memory = MemoryStore::in_dir(dir.join("memory"));
    let (hub, traces) = (SteeringHub::new(), TraceStore::new());
    let harness = AgentHarness::new(ProviderEngine::new(), executor, traces.clone(), hub.clone());
    let mut cfg = AppConfig::default();
    (cfg.provider, cfg.model) = (ProviderKind::OpenAiByok, "scripted".into());
    (cfg.byok.openai_base_url, cfg.byok.openai_api_key) = (url, "test-key".into());
    (cfg.animate_cursor, cfg.network_health_monitoring, cfg.screen_watcher, cfg.think_ahead, cfg.reply_bubble) = (false, false, true, false, false);
    for _ in 0..150 {
        tokio::time::sleep(Duration::from_millis(200)).await;
        if let Some(w) = uia().list_windows().await.unwrap_or_default().into_iter().find(|w| w.process_name.eq_ignore_ascii_case("msedge.exe") && w.title.starts_with("HIT 0")) {
            let _ = buadive_cursor::manage_window_hwnd(w.hwnd, WindowAction::Focus);
            tokio::time::sleep(Duration::from_millis(1800)).await;
            return Desk { harness, hub, traces, cfg, hwnd: w.hwnd, dir, asked };
        }
    }
    panic!("the page did not open");
}

impl Desk {
    /// What the page says was pressed last.
    fn hit(&self) -> String {
        buadive_cursor::window_title(self.hwnd).split_whitespace().nth(2).unwrap_or("").to_string()
    }

    async fn ask(&self, text: &str, before: Option<&AgentRunOutcome>) -> AgentRunOutcome {
        let ev = SteerEvent::voice_final(text, text.split_whitespace().count()).in_session(9);
        let out = self.harness.run_with_events(ev, self.cfg.clone(), None, before, &mut self.hub.subscribe()).await.unwrap();
        for e in self.traces.get_run(&out.run_id).unwrap().events {
            eprintln!("  {} | {} {:?}", e.title, e.content.lines().next().unwrap_or("").chars().take(150).collect::<String>(), e.duration_ms);
        }
        eprintln!("[MEASURED] \"{text}\": {} questions so far, {} ms, pressed {}", self.asked.lock().unwrap().len(), out.total_ms, self.hit());
        out
    }
}

fn step(tool: &str, args: Value) -> Value {
    json!({"tool": tool, "args": args})
}

fn plan(steps: &[Value]) -> String {
    json!({ "steps": steps }).to_string()
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "Opens Edge"]
async fn a_menu_is_planned_before_it_is_seen_and_known_the_next_time() {
    let desk = desk("plan", |n, prompt| match n {
        // It guesses the label, and the button loses its first click.
        0 => plan(&[step("click", json!({"name": "More actions for run 20"})), step("click", json!({"name": "Cancel workflow"})), step("done", json!({"summary": "Cancelei o run 20."}))]),
        // The next time it is told what the button opens.
        _ if prompt.contains("opens: \"View workflow file\", \"Cancel run\"") => plan(&[step("click", json!({"name": "More actions for run 30"})), step("click", json!({"name": "Cancel run"})), step("done", json!({"summary": "Cancelei o run 30."}))]),
        _ => json!({"done": "Nobody told me."}).to_string(),
    }).await;
    let first = desk.ask("Cancele o run 20", None).await;
    assert!(first.success, "{}", first.summary);
    assert_eq!((desk.hit().as_str(), desk.asked.lock().unwrap().len()), ("cancel20", 1), "one question for all of it");
    let second = desk.ask("Agora cancele o run 30", Some(&first)).await;
    assert!(second.success, "{}", second.summary);
    assert_eq!((desk.hit().as_str(), desk.asked.lock().unwrap().len()), ("cancel30", 2));
}

/// What was done once is done again without the model, also for another run, and by the row if
/// several buttons have the same name.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "Opens Edge"]
async fn the_way_to_a_menu_is_learned_and_used_for_another_run() {
    let desk = desk("way", |n, _| match n {
        0 => plan(&[step("click", json!({"name": "More actions for run 31"})), step("click", json!({"name": "Cancel run"})), step("done", json!({"summary": "Cancelei o run 31."}))]),
        _ => json!({"done": "Nobody should have asked."}).to_string(),
    }).await;
    let first = desk.ask("Cancele o run 31", None).await;
    let second = desk.ask("Cancele o run 25, por favor", Some(&first)).await;
    assert!(second.success && second.summary.contains("25"), "{}", second.summary);
    assert_eq!((desk.hit().as_str(), desk.asked.lock().unwrap().len()), ("cancel25", 1));
    let kept = std::fs::metadata(desk.dir.join("memory/recipes.json")).map_or(0, |m| m.len());
    eprintln!("[MEASURED] the way takes {kept} bytes");
    assert!((1..600).contains(&kept));
}

/// A place without a name is found again by its look, after the page was moved.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "Opens Edge"]
async fn a_place_without_a_name_is_found_again_to_the_pixel() {
    let desk = desk_on("tiles", "tiles", |n, _| match n {
        0 => plan(&[step("click", json!({"x": PLACE.lock().unwrap().0, "y": PLACE.lock().unwrap().1})), step("done", json!({"summary": "Cliquei no castelo."}))]),
        _ => json!({"done": "Nobody should have asked."}).to_string(),
    }).await;
    // The tiles are drawn on a canvas, so the list of elements knows nothing of them.
    let snap = uia().snapshot_window(desk.hwnd, 90).await.unwrap();
    let page = snap.nodes.iter().find(|n| n.role == "doc").expect("no page").rect;
    *PLACE.lock().unwrap() = (page.left + 40 + 3 * 60 + 41, page.top + 40 + 2 * 60 + 17);
    let first = desk.ask("clica no castelo amarelo", None).await;
    let hit = desk.hit();
    assert!(hit.starts_with("tile3-2"), "{hit}");
    // The canvas moves by 137 and 58 pixels when the key is pressed.
    buadive_cursor::send_hotkey("m").unwrap();
    tokio::time::sleep(Duration::from_millis(700)).await;
    desk.ask("clica no castelo amarelo", Some(&first)).await;
    assert_eq!((desk.hit(), desk.asked.lock().unwrap().len()), (hit, 1), "the same tile and the same pixel in it");
}

static PLACE: Mutex<(i32, i32)> = Mutex::new((0, 0));

/// The answer stands far below the edge of the window. The model gets it with the question.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "Opens Edge"]
async fn a_long_page_is_read_without_scrolling() {
    let desk = desk_on("article", "article", |_, prompt| match prompt.split("[PAGE TEXT").nth(1) {
        Some(text) if text.contains("42 metres deep") => json!({"done": "O porto tem 42 metros."}).to_string(),
        _ => json!({"done": "Não sei."}).to_string(),
    }).await;
    let out = desk.ask("Qual a profundidade do harbour de Vila Serena?", None).await;
    assert!(out.summary.contains("42"), "{}", out.summary);
    assert_eq!(desk.asked.lock().unwrap().len(), 1);
}

/// Text that is only in a picture: it can be clicked by name, and small print is read exactly.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "Opens Edge"]
async fn words_in_a_picture_can_be_read_and_clicked() {
    if !buadive_cursor::ocr::available() {
        eprintln!("[SKIPPED] this Windows has no text reader");
        return;
    }
    let desk = desk_on("poster", "poster", |n, prompt| match n {
        0 => plan(&[step("click", json!({"name": "Load Game"})), step("done", json!({"summary": "Carreguei."}))]),
        _ => json!({"done": if prompt.contains("7d07c8d1") { "paineis-solares-7d07c8d1.example.app" } else { "Não consigo ler." }}).to_string(),
    }).await;
    let begun = std::time::Instant::now();
    let lines = buadive_cursor::ocr::read_window();
    eprintln!("[MEASURED] read {} lines in the picture in {:?}: {:?}", lines.len(), begun.elapsed(), lines.iter().map(|l| l.text()).collect::<Vec<_>>());
    let first = desk.ask("clique em carregar jogo", None).await;
    assert_eq!((desk.hit().as_str(), desk.asked.lock().unwrap().len()), ("load", 1));
    let out = desk.ask("Nessa imagem, qual é o endereço?", Some(&first)).await;
    assert!(out.summary.contains("7d07c8d1"), "{}", out.summary);
}

/// A row that does nothing: its title is clicked, and the model is only asked to look.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "Opens Edge"]
async fn a_row_that_does_nothing_is_opened_by_its_title() {
    for name in ["row", "slow-row"] {
        let desk = desk(name, |n, _| match n {
            0 => plan(&[step("click", json!({"name": "Run 28 of the app"}))]),
            _ => json!({"done": "Abri o run 28."}).to_string(),
        }).await;
        let out = desk.ask("Abra o run 28", None).await;
        assert!(out.success, "{}", out.summary);
        assert_eq!((desk.hit().as_str(), desk.asked.lock().unwrap().len()), ("title28", 2), "{name}");
    }
}

/// Every row has the same button. The row is told with it, whether the answer comes at once or in
/// pieces, and the learned way goes to the right row too. A run that is not there is never guessed.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "Opens Edge"]
async fn the_button_of_the_right_row_is_pressed() {
    for name in ["of", "slow-of"] {
        let desk = desk_on("menus?same", name, |n, _| match n {
            0 => plan(&[step("click", json!({"name": "More actions", "of": "Run 22"})), step("click", json!({"name": "Cancel run"})), step("done", json!({"summary": "Cancelei o run 22."}))]),
            1 => plan(&[step("click", json!({"name": "More actions", "of": "Run 3"})), step("click", json!({"name": "Cancel run"})), step("done", json!({"summary": "Cancelei o run 3."}))]),
            _ => json!({"done": "Não achei o run 3."}).to_string(),
        }).await;
        let first = desk.ask("Cancele o run 22", None).await;
        assert_eq!((desk.hit().as_str(), desk.asked.lock().unwrap().len()), ("cancel22", 1), "{name}");
        let second = desk.ask("Cancele o run 26", Some(&first)).await;
        assert_eq!((desk.hit().as_str(), desk.asked.lock().unwrap().len()), ("cancel26", 1), "{name}: from memory");
        // Runs 30 and 31 are there, 3 is not.
        desk.ask("Cancele o run 3", Some(&second)).await;
        assert_eq!(desk.hit(), "cancel26", "{name}: no other run was cancelled");
    }
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "Opens Edge"]
async fn what_deletes_is_never_guessed() {
    let desk = desk("delete", |n, _| match n {
        0 => plan(&[step("click", json!({"name": "More actions for run 29"})), step("click", json!({"name": "Delete branch"})), step("done", json!({"summary": "Apaguei."}))]),
        _ => json!({"done": "Não achei essa opção."}).to_string(),
    }).await;
    desk.ask("Apague a branch do run 29", None).await;
    assert_eq!(desk.hit(), "ready", "nothing was pressed in the menu");
    let asked = desk.asked.lock().unwrap();
    assert!(asked.len() == 2 && asked[1].contains("did not show up"), "{}", asked.len());
    // What has just opened comes first in the list, although it is last on the page.
    let new = asked[1].split("NEW SINCE YOUR LAST LOOK:").nth(1).and_then(|r| r.split("ALSO ON THE SCREEN").next()).unwrap_or_default().to_string();
    assert!(new.contains("Cancel run") && new.contains("Delete workflow run") && !new.contains("Workflow number"), "{}", asked[1]);
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "Opens Edge"]
async fn the_list_is_shorter_and_has_what_matters() {
    let desk = desk("list", |_, _| json!({"done": "ok"}).to_string()).await;
    let begun = std::time::Instant::now();
    let snap = uia().snapshot_window(desk.hwnd, 90).await.unwrap();
    let took = begun.elapsed();
    let _ = std::fs::create_dir_all("../../target/click-shots");
    let said = buadive_uia::view::describe(&snap, &buadive_uia::view::Focus { request: "Cancele o run 9", ..Default::default() });
    let old = snap.to_compact_prompt(104);
    let _ = std::fs::write("../../target/click-shots/list-new.txt", &said);
    let _ = std::fs::write("../../target/click-shots/list-old.txt", &old);
    eprintln!("[MEASURED] {} elements read in {took:?}. The list has {} letters, the first 104 elements had {}", snap.nodes.len(), said.len(), old.len());
    assert!(!old.contains("More actions for run 9\""), "the page is not crowded enough to show it");
    assert!(said.contains("More actions for run 9\""), "{said}");
    assert!(said.len() < old.len(), "{} {}", said.len(), old.len());
}
