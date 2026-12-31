//! Keeps a misheard sentence from destroying something. While the user still speaks, closing,
//! deleting and buying wait for the end, unless the words leave no doubt. After the end, the
//! request must still ask for it and name the window.
use buadive_core::speech::{asks_for, closes_without_doubt, closing, names_window, Closed, Risk};
use buadive_uia::{UiNode, WindowInfo};
use serde_json::Value;
use std::sync::Mutex;
use std::time::{Duration, Instant};

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Verdict {
    Go,
    /// Not before the sentence ends.
    Wait,
    /// Ask the user first, with the reason for the model.
    Ask(String),
}

/// The last question and the request it was about, so that "sim, pode" is enough.
static ASKED: Mutex<Option<(Risk, Instant, String)>> = Mutex::new(None);

fn keys(args: &Value) -> String {
    args["keys"].as_str().or_else(|| args["key"].as_str()).unwrap_or("").replace(' ', "").to_ascii_lowercase()
}

/// What an action would destroy or give away. The flag tells that it closes a whole window.
fn risk(tool: &str, args: &Value, front: Option<&WindowInfo>) -> Option<(Risk, bool)> {
    let is = |process: &str| front.is_some_and(|w| w.process_name.to_ascii_lowercase().starts_with(process));
    match tool {
        "window_control" if args["action"].as_str().is_some_and(|a| a.eq_ignore_ascii_case("close")) => Some((Risk::Close, true)),
        "hotkey" | "press" | "press_key" | "keypress" | "key" => match keys(args).as_str() {
            "alt+f4" | "ctrl+q" | "ctrl+shift+w" => Some((Risk::Close, true)),
            "ctrl+w" | "ctrl+f4" => Some((Risk::Close, false)),
            "shift+delete" => Some((Risk::Erase, true)),
            "delete" if is("explorer") => Some((Risk::Erase, true)),
            "ctrl+enter" => Some((Risk::Send, false)),
            _ => None,
        },
        "click" => {
            let name = args["name"].as_str().unwrap_or("").trim().to_lowercase();
            let begins = |list: &[&str]| list.iter().any(|w| name == *w || name.starts_with(&format!("{w} ")));
            if begins(&["don't save", "não salvar", "nao salvar", "discard", "descartar", "não guardar"]) {
                Some((Risk::Close, true))
            } else if begins(&["delete", "excluir", "apagar", "remover", "remove", "esvaziar", "empty recycle", "deletar"]) {
                Some((Risk::Erase, true))
            } else if begins(&["buy", "comprar", "pagar", "pay", "place order", "submit order", "finalizar compra", "fechar pedido", "assinar"]) {
                Some((Risk::Buy, true))
            } else if begins(&["send", "enviar", "post", "publicar", "postar", "publish", "comentar", "comment"]) {
                Some((Risk::Send, false))
            } else if begins(&["run workflow", "run job", "run all jobs", "re-run", "rerun", "merge pull request", "confirm merge", "deploy", "redeploy"]) {
                Some((Risk::Start, true))
            } else {
                None
            }
        }
        "type_text" if args["press_enter"] == true => {
            let text = args["text"].as_str().unwrap_or("").trim().to_lowercase();
            let shell = ["windowsterminal", "cmd", "powershell", "pwsh"].iter().any(|p| is(p));
            let name = args["name"].as_str().unwrap_or("").to_lowercase();
            if shell && ["rm ", "del ", "rmdir ", "rd ", "format ", "remove-item", "erase ", "diskpart"].iter().any(|c| text.starts_with(c) || text.contains(&format!("&& {c}"))) {
                Some((Risk::Erase, true))
            } else {
                ["message", "mensagem", "comment", "comentário", "reply", "responder", "conversar"].iter().any(|w| name.contains(w)).then_some((Risk::Send, false))
            }
        }
        _ => None,
    }
}

/// Whether a button of this name destroys, sends, buys or starts something.
pub(crate) fn is_risky(name: &str) -> bool {
    risk("click", &serde_json::json!({"name": name}), None).is_some() || buadive_core::portuguese::is_risky_button(name)
}

/// How many tabs an action closes. A click on "Close" counts only when closing was asked for,
/// because the same word also dismisses notices.
pub(crate) fn tabs_closed(tool: &str, args: &Value, asked: bool) -> usize {
    match tool {
        // The executor ignores "times" for this key.
        "hotkey" | "press" | "press_key" | "keypress" | "key" if matches!(keys(args).as_str(), "ctrl+w" | "ctrl+f4") => 1,
        "click" if asked && clicks_close(args) => 1,
        _ => 0,
    }
}

pub(crate) fn clicks_close(args: &Value) -> bool {
    let name = args["name"].as_str().unwrap_or("").trim().to_lowercase();
    matches!(name.as_str(), "close" | "fechar" | "close tab" | "fechar aba" | "fechar guia")
}

/// The X in the corner of the window. In a browser it closes every tab, and it has the same name
/// as the X of a tab and of a notice.
pub(crate) fn is_window_x(node: &UiNode, window: &WindowInfo) -> bool {
    let (x, y) = node.center();
    matches!(node.name.trim().to_lowercase().as_str(), "close" | "fechar")
        && (window.rect.right - 100..=window.rect.right).contains(&x) && (window.rect.top - 10..=window.rect.top + 60).contains(&y)
}

/// "Pode fechar de novo, e você já tinha aberto duas": the page in front, and the rest is talk.
pub(crate) fn closes_what_is_in_front(said: &str) -> bool {
    asks_for(said, Risk::Close) && [said, said.split(',').next().unwrap_or(said)].iter().any(|s| closing(s).is_some_and(|c| c.what != Closed::Named))
}

/// Whether the sentence went on to take a part of it back: "feche o Paint. Não, deixa aberto."
pub(crate) fn taken_back(whole: &str, part: &str) -> bool {
    let count = |text: &str| buadive_core::portuguese::fold(&text.to_lowercase()).split(|c: char| !c.is_alphanumeric())
        .filter(|w| matches!(*w, "nao" | "deixa" | "deixe" | "espera" | "espere" | "pera" | "cancela" | "cancele" | "esquece" | "para" | "pare" | "not" | "wait" | "no" | "stop" | "cancel")).count();
    count(whole) > count(part)
}

/// `said` is what the user asked: the part being done, or the whole request once `ended`.
pub(crate) fn check(tool: &str, args: &Value, said: &str, ended: bool, front: Option<&WindowInfo>) -> Verdict {
    let Some((risk, whole)) = risk(tool, args, front) else { return Verdict::Go };
    if risk == Risk::Close && whole && tool != "click" && front.is_some_and(|w| buadive_uia::is_browser_process(&w.process_name))
        && closing(said).is_some_and(|c| c.what == Closed::Page)
    {
        return Verdict::Ask("[NOT DONE] That closes the whole browser with every tab. The user asked for one page only. Press ctrl+w once instead.".into());
    }
    let asked = asks_for(said, risk);
    let named = || {
        let title = args["title"].as_str().unwrap_or("");
        // The window to close need not be the one in front, and may be given by its program.
        front.is_some_and(|w| names_window(said, &format!("{} {title}", w.title), &w.process_name)) || (front.is_none() || !title.is_empty()) && names_window(said, title, title)
    };
    if !ended {
        // Sending waits for the end: "não, o outro" may still come.
        return match risk {
            Risk::Close if whole && closes_without_doubt(said) && (tool != "window_control" || named()) => Verdict::Go,
            _ => Verdict::Wait,
        };
    }
    let fine = match risk {
        // Sending keeps its own checks.
        Risk::Send => true,
        Risk::Close if !whole => asked || asks_for(said, Risk::Erase),
        Risk::Close => asked && (tool == "click" || named()),
        Risk::Erase | Risk::Buy => asked,
        // "Clique em Run workflow" names the button. "Clique em a work flow" does not.
        Risk::Start => asked || said.to_lowercase().contains(&args["name"].as_str().unwrap_or("").trim().to_lowercase()),
    };
    if fine || confirmed(said, risk) {
        return Verdict::Go;
    }
    *ASKED.lock().unwrap_or_else(|e| e.into_inner()) = Some((risk, Instant::now(), said.to_string()));
    let what = front.map_or(String::new(), |w| format!(" (\"{}\")", w.title));
    Verdict::Ask(format!(
        "[NOT DONE] {tool}{what} would {} and the request \"{said}\" does not clearly ask for that. It may be a mishearing. Do nothing destructive. Reply with done and one short question in the user's language, naming the exact window or item.",
        match risk {
            Risk::Close => "close something",
            Risk::Erase => "delete something",
            Risk::Buy => "spend money",
            Risk::Send => "send something",
            Risk::Start => "start something that runs on the site",
        }
    ))
}

/// "Sim, pode" right after the question.
fn confirmed(said: &str, risk: Risk) -> bool {
    let first = said.trim().to_lowercase();
    let yes = ["sim", "pode", "isso", "confirmo", "claro", "com certeza", "ok", "yes", "aham", "exato"].iter()
        .any(|w| first.strip_prefix(w).is_some_and(|r| r.is_empty() || r.starts_with([',', '.', ' ', '!'])));
    // "Isso, esse não precisava" agrees with something else.
    let short = first.split_whitespace().count() <= 6 && !first.split(|c: char| !c.is_alphanumeric()).any(|w| matches!(w, "não" | "nao" | "nunca" | "no" | "not"));
    let mut last = ASKED.lock().unwrap_or_else(|e| e.into_inner());
    // One yes is for one thing. A question raised while carrying it out needs an answer of its own.
    let hit = yes && short && last.as_ref().is_some_and(|(r, at, about)| *r == risk && about != said && at.elapsed() < Duration::from_secs(120));
    if hit {
        *last = None;
    }
    hit
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn window(title: &str, process: &str) -> WindowInfo {
        WindowInfo { title: title.into(), process_name: process.into(), ..Default::default() }
    }

    #[test]
    fn nothing_is_closed_by_a_misheard_or_unfinished_sentence() {
        let (close, notes, brave) = (json!({"action": "close"}), window("* Brasil - Bloco de notas", "notepad.exe"), window("Cão – Wikipédia - Brave", "brave.exe"));
        let ask = |said: &str, ended: bool, w: &WindowInfo| check("window_control", &close, said, ended, Some(w));
        // What happened: "Boa Dor ve" was taken for Brave.
        assert!(matches!(ask("Você pode fechar o Boa Dor ve, por favor?", true, &brave), Verdict::Ask(_)));
        assert_eq!(ask("Feche o Brave", true, &brave), Verdict::Go);
        // Still speaking: only a sentence without doubt closes.
        assert_eq!(ask("Feche o bloco de notas", false, &notes), Verdict::Wait);
        assert_eq!(ask("Feche o bloco de notas e não salve", false, &notes), Verdict::Go);
        assert_eq!(ask("Feche o bloco de notas e não salve", false, &brave), Verdict::Wait);
        // A story that mentions it.
        assert_eq!(ask("ontem eu quase fechei o bloco de notas sem salvar", false, &notes), Verdict::Wait);
        assert!(matches!(ask("Escreva no bloco de notas a história de ontem", true, &notes), Verdict::Ask(_)));
        assert_eq!(check("hotkey", &json!({"keys": "alt+f4"}), "abre o Discord", false, Some(&notes)), Verdict::Wait);
        assert_eq!(check("click", &json!({"name": "Não salvar"}), "Feche o bloco de notas e não salve", false, Some(&notes)), Verdict::Go);
    }

    #[test]
    fn a_tab_is_closed_only_if_asked_and_never_the_whole_browser_for_it() {
        let brave = window("WhatsApp - Brave", "brave.exe");
        let tab = |said: &str| check("hotkey", &json!({"keys": "ctrl+w"}), said, true, Some(&brave));
        assert_eq!(tab("Feche esse site."), Verdict::Go);
        for said in ["Você vê?", "Abra as duas últimas páginas que você fechou.", "Volta à página do X"] {
            assert!(matches!(tab(said), Verdict::Ask(_)), "{said}");
        }
        for (tool, args) in [("window_control", json!({"action": "close"})), ("hotkey", json!({"keys": "alt+f4"})), ("hotkey", json!({"keys": "ctrl+shift+w"}))] {
            assert!(matches!(check(tool, &args, "Feche esse site.", true, Some(&brave)), Verdict::Ask(r) if r.contains("whole browser")));
        }
        assert_eq!(check("window_control", &json!({"action": "close"}), "Feche o navegador", true, Some(&brave)), Verdict::Go);
        assert_eq!(tabs_closed("hotkey", &json!({"keys": "Ctrl + W"}), false), 1);
        assert_eq!((tabs_closed("click", &json!({"name": "Close"}), true), tabs_closed("click", &json!({"name": "Close"}), false)), (1, 0));
    }

    #[test]
    fn the_x_of_the_browser_is_not_the_x_of_a_tab() {
        use buadive_uia::Rect;
        let at = |name: &str, x: i32, y: i32| UiNode { name: name.into(), rect: Rect { left: x - 10, top: y - 10, right: x + 10, bottom: y + 10 }, ..Default::default() };
        // Places from a real session, where the first of them closed the whole browser.
        let win = WindowInfo { rect: Rect { left: -8, top: -8, right: 1288, bottom: 768 }, ..window("404: NOT_FOUND - Brave", "brave.exe") };
        assert!(is_window_x(&at("Close", 1257, 20), &win));
        assert!(!is_window_x(&at("Close", 1018, 20), &win) && !is_window_x(&at("Close", 1240, 400), &win) && !is_window_x(&at("Minimize", 1165, 20), &win));
    }

    #[test]
    fn closing_again_is_asked_for_in_other_words_too() {
        let brave = window("404: NOT_FOUND - Brave", "brave.exe");
        for said in ["Pode fechar de novo, e você já tinha aberto duas.", "Pode fechar agora, aba.", "Feche a aba apenas."] {
            assert_eq!(check("hotkey", &json!({"keys": "ctrl+w"}), said, true, Some(&brave)), Verdict::Go, "{said}");
            assert!(closes_what_is_in_front(said), "{said}: {:?}", closing(said));
        }
        assert!(!closes_what_is_in_front("Feche o Discord") && !closes_what_is_in_front("Abra o Discord"));
    }

    #[test]
    fn what_was_taken_back_is_not_closed() {
        assert!(taken_back("Feche o Paint. Não, deixa aberto.", "Feche o Paint"));
        assert!(!taken_back("Feche a aba apenas.", "Feche a aba apenas."));
        assert!(!taken_back("Feche o bloco de notas e não salve. Ontem eu fui lá.", "Feche o bloco de notas e não salve"));
    }

    #[test]
    fn a_build_is_not_started_by_a_misheard_sentence() {
        let (run, page) = (json!({"name": "Run workflow"}), window("BUA Dive Windows x64 - Brave", "brave.exe"));
        let ask = |said: &str| check("click", &run, said, true, Some(&page));
        // From a real session: this started a build.
        assert!(matches!(ask("Clique em a Work flow."), Verdict::Ask(_)));
        for said in ["Clique em Run workflow", "Rode o workflow", "Pode compilar de novo?", "Quero que você execute essa ação"] {
            assert_eq!(ask(said), Verdict::Go, "{said}");
        }
    }

    #[test]
    fn a_yes_after_the_question_is_enough() {
        let (delete, w) = (json!({"name": "Excluir"}), window("Fotos", "explorer.exe"));
        assert!(matches!(check("click", &delete, "organize as fotos", true, Some(&w)), Verdict::Ask(_)));
        assert!(matches!(check("click", &delete, "não", true, Some(&w)), Verdict::Ask(_)));
        assert_eq!(check("click", &delete, "Sim, pode.", true, Some(&w)), Verdict::Go);
        assert!(matches!(check("click", &delete, "sim", true, Some(&w)), Verdict::Ask(_)), "each deletion needs its own answer");
        // The same "sim" can't delete the next one, however often the model tries.
        assert!(matches!(check("click", &delete, "sim", true, Some(&w)), Verdict::Ask(_)));
        // From a real session: this closed two more tabs.
        assert!(matches!(check("click", &delete, "Isso, esse não precisava abrir mais nenhum.", true, Some(&w)), Verdict::Ask(_)));
        assert_eq!(check("click", &delete, "exclua essa foto", true, Some(&w)), Verdict::Go);
        assert_eq!(check("click", &delete, "exclua essa foto", false, Some(&w)), Verdict::Wait);
    }

    #[test]
    fn ordinary_actions_and_clear_messages_never_wait() {
        let chat = window("Discord", "discord.exe");
        for (tool, args) in [("open_url", json!({"url": "https://x.com"})), ("click", json!({"name": "Fechar"})), ("hotkey", json!({"keys": "ctrl+c"})), ("type_text", json!({"text": "oi"}))] {
            assert_eq!(check(tool, &args, "qualquer coisa", false, Some(&chat)), Verdict::Go, "{tool}");
        }
        let send = json!({"text": "oi", "name": "Conversar com @amigo", "press_enter": true});
        assert_eq!(check("type_text", &send, "mande oi para o meu amigo", false, Some(&chat)), Verdict::Wait);
        assert_eq!(check("type_text", &send, "mande oi para o meu amigo", true, Some(&chat)), Verdict::Go);
        assert_eq!(check("type_text", &send, "ontem ele me contou uma coisa", false, Some(&chat)), Verdict::Wait);
        let shell = window("cmd", "cmd.exe");
        assert!(matches!(check("type_text", &json!({"text": "del /q *", "press_enter": true}), "liste os arquivos", true, Some(&shell)), Verdict::Ask(_)));
    }
}
