//! What happens while the user is still talking, with a scripted model that needs 1.2 s per answer
//! and the parts of the sentence arriving when a voice would finish them. All tests open Notepad,
//! so they need a desktop and `--test-threads=1`.
#![cfg(windows)]

use buadive_agent::{AgentHarness, AgentRunOutcome, ToolExecutor};
use buadive_core::memory::MemoryStore;
use buadive_core::{AppConfig, ProviderKind, SteerEvent, SteeringHub, TraceStore};
use buadive_cursor::AppCatalog;
use buadive_providers::ProviderEngine;
use buadive_uia::UiaEngine;
use serde_json::json;
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::net::{TcpListener, TcpStream};

const THINKS: Duration = Duration::from_millis(1200);
const SECOND_AI: &str = "You prepare the parts of a request";

fn uia() -> UiaEngine {
    static UIA: OnceLock<UiaEngine> = OnceLock::new();
    UIA.get_or_init(|| UiaEngine::start().unwrap()).clone()
}

/// Every request that arrived: when, by whom, and its text.
type Asked = Arc<Mutex<Vec<(Instant, bool, String)>>>;

/// `main` answers the acting model in order. `second` answers the one that plans ahead.
async fn server<const N: usize>(main: [&'static str; N], second: &'static str) -> (String, Asked) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}/v1", listener.local_addr().unwrap());
    let asked: Asked = Default::default();
    let log = asked.clone();
    tokio::spawn(async move {
        while let Ok((sock, _)) = listener.accept().await {
            let log = log.clone();
            tokio::spawn(async move {
                let mut reader = BufReader::new(sock);
                let text = read(&mut reader).await;
                let ahead = text.contains(SECOND_AI);
                let reply = if text.contains("Connection check only") {
                    "{\"done\":\"READY\"}"
                } else {
                    let turn = {
                        let mut log = log.lock().unwrap();
                        let turn = log.iter().filter(|(_, a, _)| *a == ahead).count();
                        log.push((Instant::now(), ahead, text));
                        turn
                    };
                    tokio::time::sleep(THINKS).await;
                    if ahead { second } else { main.get(turn).copied().unwrap_or("{\"done\":\"Fim do roteiro.\"}") }
                };
                let chunk = json!({"id": "x", "object": "chat.completion.chunk", "choices": [{"index": 0, "delta": {"content": reply}, "finish_reason": null}]});
                let answer = format!("HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nConnection: close\r\n\r\ndata: {chunk}\n\n");
                let _ = reader.into_inner().write_all(answer.as_bytes()).await;
            });
        }
    });
    (url, asked)
}

async fn read(stream: &mut BufReader<TcpStream>) -> String {
    let mut length = 0;
    loop {
        let mut line = String::new();
        if stream.read_line(&mut line).await.unwrap() == 0 || line.trim().is_empty() {
            break;
        }
        if let Some(v) = line.to_ascii_lowercase().strip_prefix("content-length:") {
            length = v.trim().parse().unwrap_or(0);
        }
    }
    let mut body = vec![0u8; length];
    stream.read_exact(&mut body).await.unwrap();
    String::from_utf8_lossy(&body).into_owned()
}

struct Desk {
    harness: AgentHarness,
    hub: SteeringHub,
    traces: TraceStore,
    cfg: AppConfig,
    notepad: std::process::Child,
    memory: std::path::PathBuf,
}

impl Drop for Desk {
    fn drop(&mut self) {
        let _ = self.notepad.kill();
        let _ = std::fs::remove_dir_all(&self.memory);
    }
}

async fn desk(url: &str, name: &str) -> Desk {
    let memory = std::env::temp_dir().join(format!("bua-speaking-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&memory);
    let mut executor = ToolExecutor::new(uia(), None, AppCatalog::default());
    executor.memory = MemoryStore::in_dir(memory.clone());
    let (hub, traces) = (SteeringHub::new(), TraceStore::new());
    let harness = AgentHarness::new(ProviderEngine::new(), executor, traces.clone(), hub.clone());
    let mut cfg = AppConfig::default();
    (cfg.provider, cfg.model) = (ProviderKind::OpenAiByok, "scripted".into());
    (cfg.byok.openai_base_url, cfg.byok.openai_api_key) = (url.into(), "test-key".into());
    (cfg.animate_cursor, cfg.network_health_monitoring, cfg.screen_watcher) = (false, false, false);
    let notepad = std::process::Command::new("notepad").spawn().unwrap();
    for _ in 0..80 {
        tokio::time::sleep(Duration::from_millis(100)).await;
        if uia().list_windows().await.unwrap_or_default().iter().any(|w| w.is_foreground && w.title.contains("Notepad")) {
            tokio::time::sleep(Duration::from_millis(400)).await;
            return Desk { harness, hub, traces, cfg, notepad, memory };
        }
    }
    panic!("Notepad did not open");
}

impl Desk {
    /// Speaks: `parts` are complete at the given times, and the whole sentence at the last one.
    async fn hear(&self, utterance: u64, parts: &[(u64, &str)], end: (u64, &str), before: Option<&AgentRunOutcome>) -> (AgentRunOutcome, Instant, Instant) {
        let mut events = self.hub.subscribe();
        let begun = Instant::now();
        let mut said: Vec<(u64, SteerEvent)> = Vec::new();
        for i in 0..parts.len() {
            let so_far = buadive_core::speech::join_parts(parts[..=i].iter().map(|p| p.1));
            said.push((parts[i].0, SteerEvent::part(parts[i].1, so_far, i)));
        }
        said.push((end.0, SteerEvent::voice_final(end.1, end.1.split_whitespace().count())));
        let mut said = said.into_iter().map(|(at, ev)| (at, ev.in_session(9).in_utterance(utterance)));
        let (at, first) = said.next().unwrap();
        tokio::time::sleep(Duration::from_millis(at)).await;
        let (hub, rest): (SteeringHub, Vec<_>) = (self.hub.clone(), said.collect());
        tokio::spawn(async move {
            for (at, ev) in rest {
                tokio::time::sleep_until((begun + Duration::from_millis(at)).into()).await;
                hub.send(ev);
            }
        });
        let out = self.harness.run_with_events(first, self.cfg.clone(), None, before, &mut events).await.unwrap();
        for e in &self.traces.get_run(&out.run_id).unwrap().events {
            eprintln!("  {} | {} {:?}", e.title, e.content.lines().next().unwrap_or("").chars().take(150).collect::<String>(), e.duration_ms);
        }
        (out, begun + Duration::from_millis(end.0), Instant::now())
    }

    async fn text(&self) -> String {
        let windows = uia().list_windows().await.unwrap();
        if !windows.iter().any(|w| w.title.contains("Notepad")) {
            return "CLOSED".into();
        }
        for keys in ["ctrl+a", "ctrl+c"] {
            self.harness.executor.execute("hotkey", &json!({"keys": keys}), None, &self.cfg).await.unwrap();
            tokio::time::sleep(Duration::from_millis(200)).await;
        }
        let text = self.harness.executor.execute("clipboard_read", &json!({}), None, &self.cfg).await.unwrap().output;
        eprintln!("[NOTEPAD] {text}");
        text
    }
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "Opens Notepad"]
async fn a_question_is_answered_during_the_story_after_it() {
    let (url, asked) = server(["{\"done\":\"Voce ouve mais sertanejo.\"}", "{\"done\":\"Era a sua avo.\"}"], "{}").await;
    let desk = desk(&url, "question").await;
    let whole = "Qual e o meu estilo de musica favorito? Ontem eu fui na casa da minha avo. Ela fez um bolo.";
    let (out, spoke_until, ended) = desk.hear(1, &[(0, "Qual e o meu estilo de musica favorito?"), (2500, "Ontem eu fui na casa da minha avo.")], (4000, whole), None).await;
    assert!(out.success && out.summary.contains("sertanejo"), "{}", out.summary);
    let run = desk.traces.get_run(&out.run_id).unwrap();
    assert_eq!(run.metrics.model_calls, 1, "the story asks for nothing");
    let answered = asked.lock().unwrap()[0].0 + THINKS;
    assert!(answered + Duration::from_secs(1) < spoke_until, "the answer came only after the sentence");
    assert!(ended - spoke_until < Duration::from_millis(400));
    // The story is not lost.
    desk.hear(2, &[], (0, "Onde eu fui ontem afinal?"), Some(&out)).await;
    let last = asked.lock().unwrap().last().unwrap().2.clone();
    assert!(last.contains("casa da minha avo") && last.contains("Jarvis"), "{last}");
}

/// Turning the computer off needs a "sim", and a "para" within five seconds still stops it.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "Opens Notepad"]
async fn the_computer_goes_off_only_after_a_yes() {
    // Before anything else, so that no mistake here can turn the runner off.
    unsafe { std::env::set_var("BUADIVE_KEEP_ON", "1") };
    let (url, asked) = server([], "{}").await;
    let desk = desk(&url, "power").await;
    let told = |out: &AgentRunOutcome| desk.traces.get_run(&out.run_id).unwrap().events.iter().any(|e| e.content.contains("Windows was told"));
    let (asks, ..) = desk.hear(1, &[], (0, "Desliga o computador."), None).await;
    assert!(asks.summary.contains("Quer mesmo desligar") && !told(&asks), "{}", asks.summary);
    let (no, ..) = desk.hear(2, &[], (0, "Não."), Some(&asks)).await;
    assert!(!told(&no));
    let (asks, ..) = desk.hear(3, &[], (0, "Desliga o computador."), None).await;
    let hub = desk.hub.clone();
    tokio::spawn(async move { tokio::time::sleep(Duration::from_millis(2500)).await; hub.request_cancel(); });
    let begun = Instant::now();
    let (stopped, ..) = desk.hear(4, &[], (0, "Sim."), Some(&asks)).await;
    assert!(!told(&stopped) && begun.elapsed() < Duration::from_millis(4500), "{} {:?}", stopped.summary, begun.elapsed());
    let (asks, ..) = desk.hear(5, &[], (0, "Desliga o computador."), None).await;
    let models = asked.lock().unwrap().len();
    // The words come while they are said, and then once more as a whole.
    let mut events = desk.hub.subscribe();
    let (hub, sure) = (desk.hub.clone(), SteerEvent::voice_final("Sim.", 1).in_session(9).in_utterance(6));
    tokio::spawn(async move { tokio::time::sleep(Duration::from_millis(300)).await; hub.send(sure); });
    let early = SteerEvent::voice_partial("Sim", "Sim", 1).in_session(9).in_utterance(6);
    let yes = desk.harness.run_with_events(early, desk.cfg.clone(), None, Some(&asks), &mut events).await.unwrap();
    for e in &desk.traces.get_run(&yes.run_id).unwrap().events { eprintln!("  {} | {}", e.title, e.content.chars().take(150).collect::<String>()); }
    assert!(told(&yes) && yes.success, "{}", yes.summary);
    assert!(asked.lock().unwrap().len() <= models + 1, "the model has nothing to decide");
}

/// A command heard while the model gets ready for a long sentence runs at once, not at its end.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "Opens Notepad"]
async fn a_command_heard_while_the_model_thinks_runs_at_once() {
    let (url, _) = server(["{\"tool\":\"listen\",\"args\":{}}"], "{}").await;
    let desk = desk(&url, "early").await;
    let mut events = desk.hub.subscribe();
    let said = "Jarvis eu preciso que voce abra a pasta de documentos";
    let draft = SteerEvent::draft(said, said, 0).in_session(9).in_utterance(1);
    let hub = desk.hub.clone();
    tokio::spawn(async move {
        tokio::time::sleep(Duration::from_millis(400)).await;
        hub.send(SteerEvent::first_step("abre a pasta de documentos").in_session(9).in_utterance(1));
        tokio::time::sleep(Duration::from_millis(5600)).await;
        hub.send(SteerEvent::voice_final("Abre a pasta de documentos.", 5).in_session(9).in_utterance(1));
    });
    let begun = Instant::now();
    // The folder has to be there long before the sentence is over at 6 s.
    let watch = tokio::spawn(async move {
        while begun.elapsed() < Duration::from_millis(4000) {
            if uia().list_windows().await.unwrap_or_default().iter().any(|w| w.process_name.eq_ignore_ascii_case("explorer.exe") && w.title.contains("Documents")) { return Some(begun.elapsed()); }
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
        None
    });
    let out = desk.harness.run_with_events(draft, desk.cfg.clone(), None, None, &mut events).await.unwrap();
    for e in &desk.traces.get_run(&out.run_id).unwrap().events { eprintln!("  {} | {}", e.title, e.content.chars().take(120).collect::<String>()); }
    let seen = watch.await.unwrap();
    eprintln!("[MEASURED] a folder asked for while the model thinks: {seen:?}");
    assert!(seen.is_some(), "it waited for the end of the sentence: {}", out.summary);
    std::process::Command::new("powershell").args(["-NoProfile", "-Command", "(New-Object -ComObject Shell.Application).Windows() | ForEach-Object { $_.Quit() }"]).status().ok();
}

/// After a longer pause the story is a sentence of its own, and still interrupts nothing.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "Opens Notepad"]
async fn a_story_after_a_pause_does_not_interrupt() {
    let (url, asked) = server(["{\"done\":\"Voce ouve mais sertanejo.\"}"], "{}").await;
    let desk = desk(&url, "story").await;
    let hub = desk.hub.clone();
    tokio::spawn(async move {
        tokio::time::sleep(Duration::from_millis(500)).await;
        hub.send(SteerEvent::voice_final("Ontem eu fui na casa da minha avo e ela fez um bolo.", 12).in_session(9).in_utterance(8));
    });
    let (out, ..) = desk.hear(1, &[], (0, "Qual e o meu estilo de musica favorito?"), None).await;
    assert!(out.success && out.summary.contains("sertanejo") && out.total_ms < 1900, "{} {}", out.summary, out.total_ms);
    assert_eq!(asked.lock().unwrap().len(), 1);
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "Opens Notepad"]
async fn the_second_ai_has_the_next_part_ready() {
    let write = "{\"thought\":\"Escrevo\",\"steps\":[{\"tool\":\"type_text\",\"args\":{\"text\":\"primeira linha. \"}},{\"tool\":\"done\",\"args\":{\"summary\":\"Escrevi a primeira.\"}}]}";
    let plan = "{\"steps\":[{\"tool\":\"type_text\",\"args\":{\"text\":\"segunda linha.\"}},{\"tool\":\"done\",\"args\":{\"summary\":\"Escrevi a segunda.\"}}]}";
    let (url, asked) = server([write], plan).await;
    let desk = desk(&url, "ahead").await;
    let whole = "Escreva a primeira linha e depois escreva a segunda linha. Hoje foi um dia bem comprido para todos.";
    let (out, spoke_until, _) = desk.hear(1, &[(0, "Escreva a primeira linha"), (700, "escreva a segunda linha")], (4500, whole), None).await;
    let (main, second): (Vec<_>, Vec<_>) = asked.lock().unwrap().iter().cloned().partition(|a| !a.1);
    assert!(out.success, "{}", out.summary);
    assert_eq!((main.len(), second.len()), (1, 1), "the acting model must not think about the second part");
    assert!(second[0].0 < main[0].0 + THINKS, "it thinks while the first one is still busy");
    assert!(second[0].2.contains("escreva a segunda linha"));
    let text = desk.text().await;
    assert!(text.contains("primeira linha. segunda linha."), "{text}");
    assert!(spoke_until > second[0].0 + THINKS, "all of it during the sentence");
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "Opens Notepad"]
async fn closing_waits_for_the_end_of_the_sentence() {
    let close = "{\"tool\":\"window_control\",\"args\":{\"action\":\"close\",\"title\":\"Notepad\"}}";
    let (url, _) = server([close, close, "{\"done\":\"Fechei.\"}"], "{}").await;
    let desk = desk(&url, "close").await;
    let hub = desk.hub.clone();
    let watch = tokio::spawn(async move {
        let _ = hub;
        tokio::time::sleep(Duration::from_millis(3000)).await;
        uia().list_windows().await.unwrap().iter().any(|w| w.title.contains("Notepad"))
    });
    let whole = "Feche o bloco de notas, por favor. Ja terminei tudo por aqui.";
    let (out, ..) = desk.hear(1, &[(0, "Feche o bloco de notas, por favor.")], (3600, whole), None).await;
    assert!(watch.await.unwrap(), "closed while the user was still talking");
    assert!(out.success, "{}", out.summary);
    assert_eq!(desk.text().await, "CLOSED");
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "Opens Notepad"]
async fn a_misheard_name_closes_nothing_and_no_doubt_closes_at_once() {
    let close = "{\"tool\":\"window_control\",\"args\":{\"action\":\"close\",\"title\":\"Notepad\"}}";
    let (url, asked) = server([close, "{\"done\":\"Voce quer fechar o Bloco de Notas?\"}", close, "{\"done\":\"Fechei.\"}"], "{}").await;
    let desk = desk(&url, "misheard").await;
    let (out, ..) = desk.hear(1, &[], (0, "Voce pode fechar o Boa Tor de, por favor?"), None).await;
    assert!(out.summary.contains('?') && desk.text().await != "CLOSED", "{}", out.summary);
    let second = asked.lock().unwrap().iter().filter(|a| !a.1).nth(1).map(|a| a.2.clone());
    assert!(second.is_some_and(|text| text.contains("[NOT DONE]")));
    // "E não salve" leaves no doubt, so it happens during the sentence.
    let whole = "Feche o bloco de notas e nao salve. Depois eu te conto uma historia bem comprida.";
    let begun = Instant::now();
    let speaking = desk.hear(2, &[(0, "Feche o bloco de notas e nao salve.")], (4000, whole), None);
    let look = async {
        while begun.elapsed() < Duration::from_secs(4) {
            tokio::time::sleep(Duration::from_millis(100)).await;
            if !uia().list_windows().await.unwrap().iter().any(|w| w.title.contains("Notepad")) {
                return Some(begun.elapsed());
            }
        }
        None
    };
    let (_, closed) = tokio::join!(speaking, look);
    assert!(closed.is_some_and(|t| t < Duration::from_millis(3000)), "{closed:?}");
}

/// Text in a field is looked up in the field. The second AI needed two to three seconds for that.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "Opens Notepad"]
async fn what_was_written_is_confirmed_at_once() {
    let write = "{\"steps\":[{\"tool\":\"type_text\",\"args\":{\"text\":\"primeira linha\\nsegunda linha\"}},{\"tool\":\"done\",\"args\":{\"summary\":\"Escrevi.\"}}]}";
    let over = "{\"steps\":[{\"tool\":\"hotkey\",\"args\":{\"keys\":\"ctrl+a\"}},{\"tool\":\"hotkey\",\"args\":{\"keys\":\"delete\"}},{\"tool\":\"clipboard_write\",\"args\":{\"text\":\"uma comparação\",\"paste\":true}},{\"tool\":\"done\",\"args\":{\"summary\":\"Troquei.\"}}]}";
    let (url, _) = server([write, over], "{}").await;
    let mut desk = desk(&url, "confirmed").await;
    desk.cfg.screen_watcher = true;
    let mut before = None;
    for (n, ask) in ["Escreva duas linhas", "Apague tudo e coloque uma comparação"].into_iter().enumerate() {
        let (out, ..) = desk.hear(n as u64 + 1, &[], (0, ask), before.as_ref()).await;
        assert!(out.success, "{}", out.summary);
        let titles: Vec<String> = desk.traces.get_run(&out.run_id).unwrap().events.iter().map(|e| e.title.clone()).collect();
        assert!(titles.iter().any(|t| t == "Checked: it is there") && !titles.iter().any(|t| t.starts_with("Second AI saw")), "{titles:?}");
        eprintln!("[MEASURED] \"{ask}\": {} ms", out.total_ms);
        before = Some(out);
    }
    let text = desk.text().await;
    assert!(text.ends_with("uma comparação") && text.matches("comparação").count() == 1 && !text.contains("linha"), "{text}");
}

/// "Três de" is 3D, so nothing is missing at the end. It used to wait three seconds.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "Opens Notepad"]
async fn a_question_is_not_taken_for_an_unfinished_one() {
    let (url, asked) = server(["{\"done\":\"O Grok.\"}"], "{}").await;
    let desk = desk(&url, "whole-question").await;
    let begun = Instant::now();
    let (out, ..) = desk.hear(1, &[], (0, &buadive_core::speech::fix_names("Qual que é melhor para três de?")), None).await;
    assert!(out.success, "{}", out.summary);
    let first = asked.lock().unwrap()[0].0 - begun;
    eprintln!("[MEASURED] the model was asked after {} ms", first.as_millis());
    assert!(first < Duration::from_millis(1500), "{first:?}");
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "Opens Notepad"]
async fn the_second_time_needs_no_model() {
    let write = "{\"steps\":[{\"tool\":\"type_text\",\"args\":{\"text\":\"lista de compras\"}},{\"tool\":\"done\",\"args\":{\"summary\":\"Escrito.\"}}]}";
    let (url, asked) = server([write, "{\"done\":\"nada\"}"], "{}").await;
    let desk = desk(&url, "recipe").await;
    let ask = "Jarvis, escreva lista de compras no bloco de notas";
    let (first, ..) = desk.hear(1, &[], (0, ask), None).await;
    let begun = Instant::now();
    let (again, ..) = desk.hear(2, &[], (0, "Escreva lista de compras no bloco de notas, por favor."), None).await;
    let second = begun.elapsed();
    eprintln!("[MEMORY BENCH] first time with the model: {} ms, second time from memory: {} ms", first.total_ms, second.as_millis());
    assert!(first.success && again.success);
    assert_eq!(asked.lock().unwrap().len(), 1, "the model was asked again");
    assert_eq!(desk.text().await.matches("lista de compras").count(), 2);
    assert!(second < THINKS);
}
