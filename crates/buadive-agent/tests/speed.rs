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

fn long() -> String { (1..=9).map(|i| format!("{i}. Atenção: coração, maçã e “aspas” — linha {i} com um pouco mais de texto para ficar comprida. 🙂\n")).collect::<String>() + "Fim." }

/// How the page writes down a text: its length and a sum over its letters.
fn noted(text: &str) -> String {
    format!("{}-{}", text.encode_utf16().count(), text.encode_utf16().fold(0u32, |s, c| (s * 31 + u32::from(c)) % 99_991))
}

/// A program that is busy while the text is pasted does it later. The text is there once anyway,
/// and what the user had copied is not pasted instead.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "Opens Edge"]
async fn a_busy_page_gets_a_long_text_only_once() {
    let desk = desk_on("note?slow", "busy", |_, _| plan(&[step("type_text", json!({"name": "Note", "text": long()})), step("done", json!({"summary": "Escrevi."}))])).await;
    buadive_cursor::clipboard_write_text("copied before").unwrap();
    let out = desk.ask("Escreva o texto combinado na nota", None).await;
    tokio::time::sleep(Duration::from_millis(1500)).await;
    let title = desk.hit();
    eprintln!("[MEASURED] a busy page: {title} after {} ms", out.total_ms);
    assert_eq!(title, noted(&long()));
    assert!(buadive_cursor::clipboard_holds_text("copied before"), "the clipboard is as it was");
}

/// A long text is there at once instead of letter by letter, exactly as it was meant, and what the
/// user had copied is still on the clipboard afterwards.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "Opens Edge and Notepad"]
async fn a_long_text_is_written_at_once() {
    let desk = desk_on("note", "note", |_, prompt| {
        // In the page the user's own text is pasted right behind it.
        if !prompt.contains("Escreva aqui") {
            plan(&[step("type_text", json!({"name": "Note", "text": long()})), step("hotkey", json!({"keys": "ctrl+v"})), step("done", json!({"summary": "Escrevi."}))])
        } else {
            plan(&[step("type_text", json!({"text": long()})), step("done", json!({"summary": "Escrevi."}))])
        }
    }).await;
    let took = |out: &buadive_agent::AgentRunOutcome| desk.traces.get_run(&out.run_id).unwrap().events.iter().rev().find(|e| e.title.starts_with("Typing")).and_then(|e| e.duration_ms).unwrap_or(9999);
    buadive_cursor::clipboard_write_text("copied before").unwrap();
    let out = desk.ask("Escreva o texto combinado na nota", None).await;
    // The browser changes the title of its window a moment later.
    tokio::time::sleep(Duration::from_millis(900)).await;
    let title = desk.hit();
    eprintln!("[MEASURED] {} letters into a page in {} ms, {title}", long().encode_utf16().count(), took(&out));
    assert_eq!(title, noted(&(long() + "copied before")));
    // A busy computer needs up to two seconds for the paste. Only after that it is letter by letter,
    // which takes 2.3 more.
    assert!(took(&out) < 3_500, "letter by letter");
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

/// A film plays on the page, so the screen never comes to rest. What moves all the time is known
/// soon, and nothing waits for it. The second AI is asked once and not again for every new picture.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "Opens Edge"]
async fn a_film_on_the_page_holds_nothing_up() {
    let desk = desk_on("video", "film", |n, _| if n % 2 == 0 { plan(&[step("click", json!({"name": if n == 0 { "Save" } else { "Share" }}))]) } else { json!({"done": "Fiz isso."}).to_string() }).await;
    let first = desk.ask("Quero guardar isto para depois", None).await;
    assert!(first.success, "{}", first.summary);
    assert_eq!((desk.hit().as_str(), desk.asked.lock().unwrap().len(), desk.looks.load(Ordering::SeqCst)), ("save", 2, 1));
    let second = desk.ask("Quero mandar isto para um amigo", Some(&first)).await;
    assert_eq!((desk.hit().as_str(), desk.asked.lock().unwrap().len(), desk.looks.load(Ordering::SeqCst)), ("share", 4, 2));
    eprintln!("[MEASURED] beside a film: {} ms, then {} ms", first.total_ms, second.total_ms);
    assert!(first.total_ms < 5_500 && second.total_ms < 5_500, "{} {}", first.total_ms, second.total_ms);
}

/// "Vai na parte que fala de …": the page scrolls there by itself, without the model, without a key
/// and without looking for it screen by screen. A summary gets all of the page with one question.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "Opens Edge"]
async fn a_passage_far_down_is_shown_at_once_and_a_summary_has_it_all() {
    let desk = desk_on("article", "passage", |_, prompt| {
        if prompt.contains("profundidade do cais") {
            return plan(&[step("scroll_to", json!({"text": if prompt.contains("42 metres deep") { "The harbour of Vila Serena" } else { "nothing" }})), step("done", json!({"summary": "Aqui está."}))]);
        }
        let all = ["Paragraph 0 is", "Paragraph 70 is", "Paragraph 139 is", "42 metres deep"].iter().all(|t| prompt.contains(t));
        json!({"done": if all { "É tudo sobre jardins e trens." } else { "Falta uma parte da página." }}).to_string()
    }).await;
    let shown = || async {
        let snap = uia().snapshot_window(desk.hwnd, 160).await.unwrap();
        snap.nodes.iter().find(|n| n.name.contains("harbour of Vila Serena")).map(|n| (n.rect, snap.window.rect))
    };
    assert!(shown().await.is_none_or(|(r, w)| r.top > w.bottom), "it is below the edge at first");
    let out = desk.ask("Vai na parte que fala do harbour de Vila Serena", None).await;
    let place = shown().await;
    assert!(out.success && place.is_some_and(|(r, w)| r.top > w.top + 30 && r.bottom < w.bottom), "{} {place:?}", out.summary);
    assert_eq!(desk.asked.lock().unwrap().len(), 0);
    let summary = desk.ask("Resume essa página pra mim", Some(&out)).await;
    assert_eq!((summary.summary.as_str(), desk.asked.lock().unwrap().len()), ("É tudo sobre jardins e trens.", 1));
    // The page says it in another language. The model gets all of it, and names the passage.
    let _ = buadive_cursor::send_hotkey("ctrl+home");
    tokio::time::sleep(Duration::from_millis(700)).await;
    let other = desk.ask("Vai na parte que fala da profundidade do cais", Some(&summary)).await;
    let place = shown().await;
    assert!(place.is_some_and(|(r, w)| r.top > w.top + 30 && r.bottom < w.bottom), "{} {place:?}", other.summary);
    eprintln!("[MEASURED] a passage far down: {} ms, a summary: {} ms, in other words: {} ms", out.total_ms, summary.total_ms, other.total_ms);
    assert!(out.total_ms < 2_500, "{}", out.total_ms);
}

/// More than fits into one question: the second AI reads all parts at the same time, and the acting
/// model gets notes on every one of them. And what a page loads only near its end is found too.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "Opens Edge"]
async fn a_very_long_page_is_read_in_parts_and_late_comments_are_found() {
    let desk = desk_on("article?long", "long", |_, prompt| {
        if prompt.starts_with("REQUEST:") {
            let last = prompt.split("Paragraph ").last().and_then(|p| p.split(' ').next()).unwrap_or("?").to_string();
            return format!("Read up to number {last}.");
        }
        let notes = prompt.split("[PAGE TEXT").nth(1).unwrap_or("");
        json!({"done": if notes.contains("Read up to number 1199.") && notes.contains("[Part 1 of") { format!("Li {} partes.", notes.matches("Read up to number").count()) } else { "Falta uma parte.".into() }}).to_string()
    }).await;
    let out = desk.ask("Faz um resumo dessa página", None).await;
    let questions = desk.asked.lock().unwrap().len();
    eprintln!("[MEASURED] a page of 1200 paragraphs: {} ms, {questions} questions, {}", out.total_ms, out.summary);
    assert!(out.summary.starts_with("Li ") && questions >= 5, "{}", out.summary);
    let run = desk.traces.get_run(&out.run_id).unwrap();
    assert!(run.events.iter().any(|e| e.title.starts_with("Read ") && e.title.contains("parts of a long page")));
    drop(desk);

    let desk = desk_on("article?late", "late-comments", |_, _| json!({"done": "Não achei."}).to_string()).await;
    let out = desk.ask("Vai na parte que fala da ferry para Ponta Clara", None).await;
    let snap = uia().snapshot_window(desk.hwnd, 160).await.unwrap();
    let place = snap.nodes.iter().find(|n| n.name.contains("ferry to Ponta Clara")).map(|n| n.rect);
    eprintln!("[MEASURED] a comment that was not loaded yet: {} ms, {place:?}", out.total_ms);
    assert!(out.success && place.is_some_and(|r| r.top > snap.window.rect.top + 30 && r.bottom <= snap.window.rect.bottom), "{} {place:?}", out.summary);
    assert_eq!(desk.asked.lock().unwrap().len(), 0);
}

/// Set without the model, told at its time, and taken back by a word.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "Opens Edge"]
async fn a_reminder_comes_at_its_time() {
    let desk = desk_on("note", "remind", |_, _| json!({"done": "Não sei."}).to_string()).await;
    let set = desk.ask("Me avisa em 4 segundos pra beber água", None).await;
    assert!(set.success && set.summary.contains("Beber água"), "{}", set.summary);
    assert_eq!(buadive_agent::reminders_to_come(), 1);
    tokio::time::sleep(Duration::from_millis(5500)).await;
    assert_eq!(buadive_agent::reminders_to_come(), 0);
    desk.ask("Coloca um timer de 20 minutos", None).await;
    assert_eq!(buadive_agent::reminders_to_come(), 1);
    let off = desk.ask("Cancela o timer", None).await;
    assert_eq!((buadive_agent::reminders_to_come(), desk.asked.lock().unwrap().len()), (0, 0), "{}", off.summary);
    // Never turned off without a yes, which nobody says here.
    let asks = desk.ask("Desliga o computador", None).await;
    assert_eq!(asks.summary, "Quer mesmo desligar o computador agora?");
}

/// Music in a window that is not in front. Windows knows who plays, so nothing is read or asked, and
/// "pausa" said twice does not start it again.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "Opens Edge and Notepad"]
async fn music_behind_another_window_is_paused_at_once() {
    let desk = desk_on("music", "music", |_, _| json!({"done": "Não sei."}).to_string()).await;
    let becomes = |wanted: &'static str| { let hwnd = desk.hwnd; async move {
        for _ in 0..60 {
            if buadive_cursor::window_title(hwnd).contains(wanted) { return true; }
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
        false
    } };
    assert!(becomes("playing").await, "{}", buadive_cursor::window_title(desk.hwnd));
    let mut notepad = std::process::Command::new("notepad").spawn().unwrap();
    tokio::time::sleep(Duration::from_millis(2500)).await;
    let front = buadive_cursor::front_app_window();
    assert_ne!(front, Some(desk.hwnd));
    let song = desk.ask("Que música é essa?", None).await;
    assert!(song.summary.contains("Canção de Teste") && song.summary.contains("Banda da Nuvem"), "{}", song.summary);
    let first = desk.ask("Pausa a música", None).await;
    assert!(first.success && becomes("paused").await, "{}", first.summary);
    let again = desk.ask("Pausa", None).await;
    tokio::time::sleep(Duration::from_millis(500)).await;
    assert!(again.success && buadive_cursor::window_title(desk.hwnd).contains("paused"), "{}", again.summary);
    let on = desk.ask("Continua a música", None).await;
    assert!(on.success && becomes("playing").await, "{}", on.summary);
    eprintln!("[MEASURED] music behind Notepad: paused in {} ms, again {} ms, goes on in {} ms", first.total_ms, again.total_ms, on.total_ms);
    assert_eq!(desk.asked.lock().unwrap().len(), 0);
    assert_eq!(buadive_cursor::front_app_window(), front, "Notepad stays in front");
    let _ = notepad.kill();
    assert!(first.total_ms < 900, "{}", first.total_ms);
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
