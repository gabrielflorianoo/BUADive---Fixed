//! A crowded page in a real Edge and a scripted model that has not seen the menu yet: from a real
//! session in which "cancele o que você acabou de fazer" took ten questions. The menu was at the
//! end of the page and never got into the list, and its entry had another name than expected.
//! Needs a desktop and `--test-threads=1`.
#![cfg(windows)]

mod desk;

use desk::{desk, desk_on, plan, step, uia};
use serde_json::json;
use std::sync::Mutex;
use std::time::Duration;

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
    let first = desk.ask("quero voltar para a partida que eu salvei", None).await;
    assert_eq!((desk.hit().as_str(), desk.asked.lock().unwrap().len()), ("load", 1));
    let first = desk.ask("clique em carregar jogo", Some(&first)).await;
    assert_eq!((desk.hit().as_str(), desk.asked.lock().unwrap().len()), ("load", 1), "no model for a button that is named");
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
        // "Abra o run 28" would need no model at all, see `reflex.rs`.
        let out = desk.ask("Quero ver o run 28", None).await;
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
