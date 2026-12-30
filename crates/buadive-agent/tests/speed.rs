//! How long a request takes, and what it does not wait for. The scripted model answers after 0.3
//! seconds. A real one needs two, so every question and every look less counts for more than here.
//! Needs a desktop and `--test-threads=1`.
#![cfg(windows)]

mod desk;

use desk::{desk_on, plan, step, uia};
use serde_json::json;
use std::sync::atomic::Ordering;
use std::time::Duration;

/// A button is named in the other language, and one that does nothing is left to the model.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "Opens Edge"]
async fn a_named_button_needs_no_model() {
    let desk = desk_on("late", "reflex", |_, _| json!({"done": "Esse botão não faz nada."}).to_string()).await;
    let first = desk.ask("Clica em configurações", None).await;
    assert!(first.success, "{}", first.summary);
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert_eq!((desk.hit().as_str(), desk.asked.lock().unwrap().len()), ("settings", 0));
    let second = desk.ask("Abra o seu perfil", Some(&first)).await;
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert_eq!((desk.hit().as_str(), desk.asked.lock().unwrap().len()), ("profile", 0));
    assert!(first.total_ms < 1500 && second.total_ms < 1500, "{} {}", first.total_ms, second.total_ms);
    let third = desk.ask("Clique em does nothing", Some(&second)).await;
    let asked = desk.asked.lock().unwrap();
    assert!(asked.len() == 1 && (asked[0].contains("did not change at all") || asked[0].contains("Only the button itself")), "{} {}", asked.len(), third.summary);
}

/// Closing something by its name, a window to one side and the time: the words and what is open
/// already say what to do, and Windows says whether it was done.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "Opens Edge and Notepad"]
async fn what_is_clear_needs_no_model() {
    let desk = desk_on("late", "clear", |_, _| json!({"done": "Não sei fazer isso."}).to_string()).await;
    let counted = || (desk.asked.lock().unwrap().len(), desk.looks.load(Ordering::SeqCst));
    let open = |part: &'static str| async move { uia().list_windows().await.unwrap_or_default().into_iter().find(|w| w.title.contains(part)) };
    async fn within<T>(what: &str, mut test: impl AsyncFnMut() -> Option<T>) -> T {
        for _ in 0..150 {
            if let Some(t) = test().await { return t; }
            tokio::time::sleep(Duration::from_millis(200)).await;
        }
        panic!("{what}");
    }
    let time = desk.ask("Que horas são?", None).await;
    assert!(time.success && time.summary.contains('h') && counted() == (0, 0), "{}", time.summary);

    let mut notepad = std::process::Command::new("notepad").spawn().unwrap();
    within("Notepad did not open", || open("Notepad")).await;
    let _ = buadive_cursor::manage_window_hwnd(desk.hwnd, buadive_cursor::WindowAction::Focus);
    tokio::time::sleep(Duration::from_millis(600)).await;
    let closed = desk.ask("Feche o bloco de notas", None).await;
    let left = open("Notepad").await;
    let _ = notepad.kill();
    assert!(closed.success && left.is_none() && counted() == (0, 0), "{} {left:?} {:?}", closed.summary, counted());

    // With something written in it, Notepad asks about saving. That question is answered as asked.
    let mut notepad = std::process::Command::new("notepad").spawn().unwrap();
    let w = within("Notepad did not open again", || open("Notepad")).await;
    let _ = buadive_cursor::manage_window_hwnd(w.hwnd, buadive_cursor::WindowAction::Focus);
    tokio::time::sleep(Duration::from_millis(700)).await;
    buadive_cursor::type_unicode_text("nothing to keep").unwrap();
    tokio::time::sleep(Duration::from_millis(500)).await;
    let closed = desk.ask("Feche o bloco de notas sem salvar", None).await;
    let left = open("Notepad").await;
    let _ = notepad.kill();
    assert!(closed.success && left.is_none() && counted() == (0, 0), "{} {left:?} {:?}", closed.summary, counted());

    // A browser with two pages, the second one shown.
    let page = |name: &str| {
        let file = desk.dir.join(format!("{}.html", name.replace(' ', "-")));
        std::fs::write(&file, format!("<!doctype html><title>{name}</title><h1>{name}</h1><button>One</button>")).unwrap();
        format!("file:///{}", file.display().to_string().replace('\\', "/"))
    };
    std::process::Command::new(desk::edge()).args([&format!("--user-data-dir={}", desk.dir.join("edge").display()), "--new-window", &page("Cake recipes"), &page("Weather today")]).spawn().unwrap();
    let browser = within("the two pages did not open", async || open("Cake recipes").await.or(open("Weather today").await)).await;
    let _ = buadive_cursor::manage_window_hwnd(browser.hwnd, buadive_cursor::WindowAction::Focus);
    let names = || async { uia().snapshot_window(browser.hwnd, 90).await.map(|s| s.nodes.iter().filter(|n| n.role == "tab").map(|n| n.name.clone()).collect::<Vec<_>>()).unwrap_or_default() };
    let both = within("the tabs are not in the list", async || {
        let all = names().await;
        let both = ["Cake", "Weather"].iter().all(|n| all.iter().any(|t| t.contains(n)));
        if !both { eprintln!("  tabs so far: {all:?} in {:?}", browser.title); }
        both.then_some(all)
    }).await;
    tokio::time::sleep(Duration::from_millis(800)).await;
    let hidden = if buadive_cursor::window_title(browser.hwnd).contains("Cake") { ("Feche a aba do Weather today", "Weather", "Cake") } else { ("Feche a aba do Cake recipes", "Cake", "Weather") };
    let tab = desk.ask(hidden.0, None).await;
    tokio::time::sleep(Duration::from_millis(400)).await;
    let left = names().await;
    assert!(tab.success && left.iter().all(|t| !t.contains(hidden.1)) && left.iter().any(|t| t.contains(hidden.2)), "{both:?} -> {left:?}, {}", tab.summary);
    assert_eq!(counted(), (0, 0));

    let side = desk.ask(if hidden.2 == "Cake" { "Coloca o Cake recipes na esquerda" } else { "Coloca o Weather today na esquerda" }, None).await;
    tokio::time::sleep(Duration::from_millis(400)).await;
    let now = uia().list_windows().await.unwrap().into_iter().find(|w| w.hwnd == browser.hwnd).unwrap();
    eprintln!("[MEASURED] on the left: {:?} from {:?}, {}", now.rect, browser.rect, side.summary);
    let _ = buadive_cursor::manage_window_hwnd(browser.hwnd, buadive_cursor::WindowAction::Close);
    assert!(counted() == (0, 0) && now.rect.left < 30 && now.rect != browser.rect);
    eprintln!("[MEASURED] volume: {:?}", tokio::task::spawn_blocking(|| buadive_cursor::volume::set(30)).await.unwrap());
}

/// A long text is there at once instead of letter by letter, exactly as it was meant, and what the
/// user had copied is still on the clipboard afterwards.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "Opens Edge and Notepad"]
async fn a_long_text_is_written_at_once() {
    fn long() -> String { (1..=9).map(|i| format!("{i}. Atenção: coração, maçã e “aspas” — linha {i} com um pouco mais de texto para ficar comprida. 🙂\n")).collect::<String>() + "Fim." }
    let desk = desk_on("note", "note", |_, prompt| {
        // In the page the user's own text is pasted right behind it.
        if prompt.contains("Note") && !prompt.contains("Notepad") {
            plan(&[step("type_text", json!({"name": "Note", "text": long()})), step("hotkey", json!({"keys": "ctrl+v"})), step("done", json!({"summary": "Escrevi."}))])
        } else {
            plan(&[step("type_text", json!({"text": long()})), step("done", json!({"summary": "Escrevi."}))])
        }
    }).await;
    let took = |out: &buadive_agent::AgentRunOutcome| desk.traces.get_run(&out.run_id).unwrap().events.iter().rev().find(|e| e.title.starts_with("Typing")).and_then(|e| e.duration_ms).unwrap_or(9999);
    buadive_cursor::clipboard_write_text("copied before").unwrap();
    let out = desk.ask("Escreva o texto combinado na nota", None).await;
    let whole = long() + "copied before";
    let sum = whole.encode_utf16().fold(0u32, |s, c| (s * 31 + u32::from(c)) % 99_991);
    // The browser changes the title of its window a moment later.
    tokio::time::sleep(Duration::from_millis(900)).await;
    let title = desk.hit();
    eprintln!("[MEASURED] {} letters into a page in {} ms, {title}", long().encode_utf16().count(), took(&out));
    assert_eq!(title, format!("{}-{sum}", whole.encode_utf16().count()));
    assert!(took(&out) < 900, "letter by letter");
    assert!(buadive_cursor::clipboard_holds_text("copied before"), "the clipboard is as it was");

    let mut notepad = std::process::Command::new("notepad").spawn().unwrap();
    for _ in 0..100 {
        tokio::time::sleep(Duration::from_millis(200)).await;
        if uia().list_windows().await.unwrap_or_default().iter().any(|w| w.is_foreground && w.title.contains("Notepad")) { break; }
    }
    tokio::time::sleep(Duration::from_millis(600)).await;
    let out = desk.ask("Escreva aqui o texto combinado", Some(&out)).await;
    let there = uia().focused_text().await.unwrap_or_default().replace("\r\n", "\n").replace('\r', "\n");
    eprintln!("[MEASURED] into Notepad in {} ms, {}", took(&out), out.summary);
    let _ = notepad.kill();
    assert_eq!(there.trim_end(), long());
    tokio::time::sleep(Duration::from_millis(900)).await;
    assert!(buadive_cursor::clipboard_holds_text("copied before"));
}

/// Twenty buttons all over the page, in one plan, in the right order. OpenAI says that Skydive
/// clicks 300 times a minute at its fastest.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "Opens Edge"]
async fn twenty_clicks_in_a_row() {
    const ORDER: &str = "QCTAHMBSEKJDNRFPLGIO";
    let desk = desk_on("pad", "pad", |_, _| {
        let mut steps: Vec<_> = ORDER.chars().map(|k| step("click", json!({"name": format!("Key {k}")}))).collect();
        steps.push(step("done", json!({"summary": "Apertei todas."})));
        plan(&steps)
    }).await;
    let out = desk.ask("Aperta as teclas da senha que eu te passei", None).await;
    assert_eq!(desk.hit(), ORDER);
    let run = desk.traces.get_run(&out.run_id).unwrap();
    let clicks: Vec<u64> = run.events.iter().filter(|e| e.title.starts_with("Clicking")).filter_map(|e| e.duration_ms).collect();
    let times: Vec<_> = run.events.iter().filter(|e| e.title.starts_with("Clicking")).map(|e| e.timestamp).collect();
    let whole = (times[times.len() - 1] - times[0]).num_milliseconds() as f64 / (times.len() - 1) as f64;
    for e in run.events.iter().filter(|e| e.title.starts_with("Clicking") || e.title.starts_with("Tool")).take(8) {
        eprintln!("[STEP] {} {}", e.timestamp.format("%S%.3f"), e.title);
    }
    eprintln!("[MEASURED] {} clicks, {whole:.0} ms from one to the next, {:.0} a minute, the click itself {clicks:?} ms", clicks.len(), 60_000.0 / whole);
    assert!(whole < 400.0, "{whole}");
}

/// The page comes 0.7 seconds after the click. The question goes out before that, and again with
/// the new page. What the model promised came true, so the second AI is not asked.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "Opens Edge"]
async fn a_late_page_is_asked_about_again_and_a_kept_promise_needs_no_look() {
    let desk = desk_on("late", "real-late", |_, prompt| {
        if !prompt.contains("LAST RESULT") { return plan(&[step("click", json!({"name": "Open report"}))]); }
        if prompt.contains("Export as PDF") { return plan(&[step("click", json!({"name": "Export as PDF", "expect": "export"})), step("done", json!({"summary": "Exportei o relatório."}))]); }
        json!({"done": "O relatório não abriu."}).to_string()
    }).await;
    let out = desk.ask("Quero o relatório em PDF", None).await;
    assert!(out.success, "{}", out.summary);
    assert_eq!(desk.hit(), "export");
    assert_eq!(desk.looks.load(Ordering::SeqCst), 0, "the title says it");
    let asked = desk.asked.lock().unwrap();
    // Old screens are not in the conversation any more, and every question says what is now.
    assert!(asked.iter().all(|a| a.matches("[RIGHT NOW]").count() == 1));
    eprintln!("[MEASURED] {} questions for it", asked.len());
    assert_eq!(asked.len(), 3, "the one about the old page was given up");
}

/// What a browser tells about a page that is still loading. Only prints, to build on facts.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "Opens Edge"]
async fn what_loading_looks_like() {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}/page", listener.local_addr().unwrap());
    tokio::spawn(async move {
        while let Ok((mut sock, _)) = listener.accept().await {
            tokio::spawn(async move {
                let mut buf = [0u8; 2048];
                let n = sock.read(&mut buf).await.unwrap_or(0);
                let slow = String::from_utf8_lossy(&buf[..n]).contains("GET /slow");
                if slow { tokio::time::sleep(Duration::from_secs(5)).await; }
                let body = if slow { String::new() } else { "<!doctype html><title>Loading test</title><h1>First part</h1><button>One</button><script src='/slow.js'></script><h2>Last part</h2>".to_string() };
                let _ = sock.write_all(format!("HTTP/1.1 200 OK\r\nContent-Type: text/html\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len()).as_bytes()).await;
            });
        }
    });
    let edge = [r"C:\Program Files (x86)\Microsoft\Edge\Application\msedge.exe", r"C:\Program Files\Microsoft\Edge\Application\msedge.exe"]
        .into_iter().find(|p| std::path::Path::new(p).exists()).expect("Edge is not installed");
    let dir = std::env::temp_dir().join(format!("bua-loading-{}", std::process::id()));
    std::process::Command::new(edge).args([&format!("--user-data-dir={}", dir.display()), "--no-first-run", "--no-default-browser-check", "--disable-sync", "--force-renderer-accessibility", "--new-window", &url]).spawn().unwrap();
    let begun = std::time::Instant::now();
    let mut told = String::new();
    while begun.elapsed() < Duration::from_secs(14) {
        tokio::time::sleep(Duration::from_millis(250)).await;
        let Some(w) = uia().list_windows().await.unwrap_or_default().into_iter().find(|w| w.process_name.eq_ignore_ascii_case("msedge.exe")) else { continue };
        let Ok(snap) = uia().snapshot_window(w.hwnd, 90).await else { continue };
        let top = snap.nodes.iter().find(|n| n.role == "doc").map_or(i32::MAX, |d| d.rect.top);
        let bar: Vec<String> = snap.nodes.iter().filter(|n| n.role == "btn" && n.rect.top < top).map(|n| format!("{}[{}]", n.name, n.state.clone().unwrap_or_default())).collect();
        let tabs: Vec<&str> = snap.nodes.iter().filter(|n| n.role == "tab").map(|n| n.name.as_str()).collect();
        let docs: Vec<String> = snap.nodes.iter().filter(|n| n.role == "doc").map(|n| format!("{}|{:?}|{:?}", n.name, n.value, n.state)).collect();
        let now = format!("title {:?} tabs {tabs:?} docs {docs:?} bar {bar:?} page {}", w.title, snap.nodes.iter().filter(|n| n.rect.top >= top).count());
        if now != told { eprintln!("[LOADING] {} ms: {now}", begun.elapsed().as_millis()); told = now; }
    }
    for w in uia().list_windows().await.unwrap_or_default().into_iter().filter(|w| w.process_name.eq_ignore_ascii_case("msedge.exe")) {
        let _ = buadive_cursor::manage_window_hwnd(w.hwnd, buadive_cursor::WindowAction::Close);
    }
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "Lab"]
async fn lab_paste() {
    let desk = desk_on("note", "note", |_, _| json!({"done": "x"}).to_string()).await;
    let field = uia().snapshot_window(desk.hwnd, 90).await.unwrap().nodes.iter().find(|n| n.name == "Note" && n.role == "edit").cloned();
    println!("[LAB] field {field:?}");
    let (x, y) = field.unwrap().center();
    let _ = buadive_cursor::mouse_click(desk.hwnd, x, y, false, false);
    tokio::time::sleep(Duration::from_millis(400)).await;
    let say = |what: &'static str| { let desk = &desk; async move { let t = uia().focused_text().await; println!("[LAB] {what}: title {:?}, field {:?} letters, starts {:?}", buadive_cursor::window_title(desk.hwnd), t.as_ref().map(|t| t.chars().count()), t.map(|t| t.chars().take(30).collect::<String>())); } };
    say("clicked").await;
    buadive_cursor::clipboard_write_text("plain way ").unwrap();
    buadive_cursor::send_hotkey("ctrl+v").unwrap();
    for ms in [30, 100, 300, 600] { tokio::time::sleep(Duration::from_millis(ms)).await; say("written the plain way").await; }
    let lent = buadive_cursor::clipboard_lend_text("lent way ").unwrap();
    println!("[LAB] lent {lent}, holds {}", buadive_cursor::clipboard_holds_text("lent way "));
    buadive_cursor::send_hotkey("ctrl+v").unwrap();
    for ms in [30, 100, 300, 600] { tokio::time::sleep(Duration::from_millis(ms)).await; say("written the lent way").await; }
    for pace in [1u64, 2, 4] {
        buadive_cursor::send_hotkey("ctrl+a").unwrap();
        buadive_cursor::send_hotkey("backspace").unwrap();
        tokio::time::sleep(Duration::from_millis(300)).await;
        let begun = std::time::Instant::now();
        let text: String = (0..400).map(|i| char::from(b'a' + (i % 26) as u8)).collect();
        buadive_cursor::type_unicode_text(&text).unwrap();
        println!("[LAB] typed 400 letters in {:?} (round {pace})", begun.elapsed());
        tokio::time::sleep(Duration::from_millis(700)).await;
        say("typed").await;
    }
}
