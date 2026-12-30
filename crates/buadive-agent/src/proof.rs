//! "Done" counts only once somebody looked. The acting model writes what it did together with its
//! plan, before any of it runs, so its words are a forecast. In a real session it said that a
//! brown canvas was white seven times, and that Paint was closed without having pressed anything.
//!
//! What Windows itself can answer (is that window gone?) is asked there. For everything else the
//! second model compares a picture from before with one from after. See [`crate::eye`].

use crate::eye::Look;
use buadive_core::portuguese::fold;
use buadive_core::speech::{self, Risk};
use buadive_cursor::{window_title, ScreenPrint, ScreenshotResult};
use buadive_uia::WindowInfo;
use serde_json::Value;

/// So often the acting model gets another try. After that the user hears that it did not work.
pub(crate) const TRIES: usize = 2;

/// The screen when the request came.
pub(crate) struct Before {
    pub title: String,
    pub print: Option<ScreenPrint>,
    pub shot: Option<ScreenshotResult>,
    pub windows: Vec<WindowInfo>,
}

/// What a step leaves behind that Windows itself can confirm, without a picture and a second model.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Act {
    Typed(String),
    SelectedAll,
    Emptied,
    /// The title of the page that was in front.
    Closed(String),
    Click,
    /// Moves around and changes nothing.
    Quiet,
    Other,
}

fn act(tool: &str, args: &Value, last: Option<&Act>) -> Vec<Act> {
    let keys = args["keys"].as_str().or_else(|| args["key"].as_str()).unwrap_or("").replace(' ', "").to_ascii_lowercase();
    match tool {
        "type_text" if args["press_enter"] == true => vec![Act::Other],
        "type_text" => {
            let text = args["text"].as_str().unwrap_or("");
            let replaces = args["clear"] == true || last == Some(&Act::SelectedAll);
            let mut acts = if replaces { vec![Act::Emptied] } else { Vec::new() };
            if !text.is_empty() { acts.push(Act::Typed(text.into())); }
            acts
        }
        "clipboard_write" if args["paste"] == true => {
            let mut acts = if last == Some(&Act::SelectedAll) { vec![Act::Emptied] } else { Vec::new() };
            acts.push(Act::Typed(args["text"].as_str().unwrap_or("").into()));
            acts
        }
        "click" => vec![Act::Click],
        "hotkey" | "press" | "press_key" | "keypress" | "key" => vec![match keys.as_str() {
            "ctrl+a" => Act::SelectedAll,
            "delete" | "backspace" if last == Some(&Act::SelectedAll) => Act::Emptied,
            "ctrl+w" | "ctrl+f4" => Act::Closed(String::new()),
            "ctrl+end" | "ctrl+home" | "end" | "home" => Act::Quiet,
            _ => Act::Other,
        }],
        "open_app" | "switch_tab" | "open_url" | "wait" | "watch_dom" | "inspect" | "screenshot" | "snippet" | "scroll" | "scroll_to" | "recall" | "read_page" | "listen" | "set_volume" | "media" | "set_brightness" | "lock_screen" | "remind" | "power" | "done" => vec![Act::Quiet],
        _ => vec![Act::Other],
    }
}

/// Whether the request names this page: "feche a aba do Gmail" and "Caixa de entrada - Gmail".
fn names(request: &str, page: &str) -> bool {
    let words = |text: &str| -> Vec<String> { fold(&text.to_lowercase()).split(|c: char| !c.is_alphanumeric()).filter(|w| w.len() >= 4).map(str::to_owned).collect() };
    let page = words(page);
    words(request).iter().any(|w| !matches!(w.as_str(), "feche" | "fecha" | "fechar" | "site" | "pagina" | "guia" | "favor" | "close" | "page" | "essa" | "esse") && page.contains(w))
}

/// Words only, so that line ends and spaces written another way by the program don't matter.
fn squeezed(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Whether the field has the text: its start and its end, in that order.
pub(crate) fn holds(field: &str, text: &str) -> bool {
    let (field, text) = (squeezed(field), squeezed(text));
    let letters: Vec<char> = text.chars().collect();
    let part = |from: usize, to: usize| letters[from..to].iter().collect::<String>();
    let n = letters.len().min(80);
    !letters.is_empty() && field.find(&part(0, n)).is_some_and(|at| field[at..].contains(&part(letters.len() - n, letters.len())))
}

/// What is known about one request while it is carried out.
#[derive(Default)]
pub(crate) struct Proof {
    pub before: Option<Before>,
    /// The steps were not the model's but the only ones that these words can mean, such as the key for
    /// the history of the browser. Nobody has to look whether that was what the user wanted.
    pub sure: bool,
    /// What was really done for it, and whether any of it can be seen.
    pub did: Vec<String>,
    acts: Vec<Act>,
    visible: bool,
    pub misses: usize,
    /// Said while the check ran.
    pub heard: Vec<buadive_core::SteerEvent>,
    /// What the last visible step promised, seen on the screen after it and not before.
    pub witness: Option<String>,
    /// The acting model was already asked to look for itself.
    pub looked_itself: bool,
}

impl Proof {
    pub(crate) fn add(&mut self, tool: &str, args: &Value) {
        let keys = args["keys"].as_str().unwrap_or("").to_ascii_lowercase();
        let shows = match tool {
            "click" | "type_text" | "toggle" | "select" | "drag" | "drag_drop" | "draw_strokes" | "fill_drawing" | "window_control" => true,
            "clipboard_write" | "clipboard_copy_files" => args["paste"] == true,
            // Nobody can see the volume or the clipboard.
            "hotkey" | "press" | "press_key" | "keypress" | "key" => !keys.starts_with("volume") && !keys.starts_with("media") && keys != "ctrl+c",
            _ => false,
        };
        self.visible |= shows;
        if shows { self.witness = None; }
        let acts = act(tool, args, self.acts.last());
        self.acts.extend(acts);
        if !matches!(tool, "done" | "wait" | "inspect" | "screenshot" | "list_windows" | "list_apps") {
            let args: String = args.to_string().chars().take(110).collect();
            self.did.push(format!("{tool} {args}"));
        }
    }

    /// The page that the last step closed.
    pub(crate) fn closed(&mut self, title: &str) {
        match self.acts.last_mut() {
            Some(last @ (Act::Closed(_) | Act::Click)) => *last = Act::Closed(title.into()),
            _ => {}
        }
    }

    /// What was promised came, so nobody has to look at a picture. Not after something went wrong,
    /// and not for what can't be undone.
    pub(crate) fn witnessed(&self, request: &str) -> Option<&str> {
        self.witness.as_deref().filter(|_| self.misses == 0 && !speech::denies(request) && !crate::recipes::is_complaint(request)
            && ![Risk::Close, Risk::Erase, Risk::Buy, Risk::Send, Risk::Start].into_iter().any(|r| speech::asks_for(request, r)))
    }

    /// Whether the facts could settle this request, so that looking them up is worth it.
    pub(crate) fn has_facts(&self, request: &str) -> bool {
        self.facts(request).is_some()
    }

    /// Whether what was done is all that was asked, and Windows confirms every bit of it: the text
    /// is in the field, the field is empty, the page is gone. Anything else needs eyes.
    pub(crate) fn confirmed(&self, request: &str, field: Option<&str>, front: &str) -> bool {
        let Some((text, closed)) = self.facts(request) else { return false };
        let written = match text {
            None => true,
            Some(texts) if texts.is_empty() => field.is_some_and(|f| f.trim().is_empty()),
            Some(texts) => field.is_some_and(|f| texts.iter().all(|t| holds(f, t))),
        };
        written && closed.is_none_or(|title| !front.is_empty() && title != front)
    }

    /// The texts that the field must hold now (none for an empty field), and the last page closed.
    #[allow(clippy::type_complexity)]
    fn facts(&self, request: &str) -> Option<(Option<Vec<&str>>, Option<&str>)> {
        const WRITE: &[&str] = &["escrev", "digit", "coloc", "coloq", "ponha", "bota", "bote", "refa", "reescrev", "traduz", "cole", "anot", "redij", "write", "type", "put", "paste", "translate", "rewrite"];
        const ERASE: &[&str] = &["apag", "limp", "delet", "remov", "erase", "clear"];
        const OPEN: &[&str] = &["abr", "vai", "volt", "open", "go"];
        const CLOSE: &[&str] = &["fech", "encerr", "close"];
        // More than the words themselves, or something that is done with them afterwards.
        const MORE: &[&str] = &[
            "salv", "envi", "mand", "clic", "cliq", "negrit", "italic", "sublinh", "fonte", "cor", "tamanh", "titul", "maiusc", "print", "foto", "imag", "save", "send", "click", "bold", "font",
        ];
        if speech::denies(request) || self.acts.contains(&Act::Other) {
            return None;
        }
        let begins = |text: &str, roots: &[&str]| fold(&text.to_lowercase()).split(|c: char| !c.is_alphanumeric()).any(|w| roots.iter().any(|r| w.starts_with(r)));
        let typed = self.acts.iter().rposition(|a| matches!(a, Act::Typed(_)));
        let emptied = self.acts.iter().rposition(|a| *a == Act::Emptied);
        let closed: Vec<&str> = self.acts.iter().filter_map(|a| match a { Act::Closed(t) => Some(t.as_str()), _ => None }).collect();
        // A click only counts as the way into the field that was written in, or to the tab that the
        // request names and that was closed next.
        let to_the_tab = |c: usize| matches!(self.acts.get(c + 1), Some(Act::Closed(page)) if names(request, page));
        if begins(request, MORE) || self.acts.iter().rposition(|a| *a == Act::Click).is_some_and(|c| typed.max(emptied).is_none_or(|t| t < c) && !to_the_tab(c)) || closed.contains(&"") {
            return None;
        }
        let asked: Vec<speech::Part> = speech::parts(request).into_iter().filter(|p| p.asks).collect();
        let answered = |p: &speech::Part| {
            // "Apague isso e coloque aquilo" may be one part with two verbs, and each needs its own proof.
            let (write, erase, close) = (begins(&p.text, WRITE), begins(&p.text, ERASE), begins(&p.text, CLOSE));
            (write || erase || close || begins(&p.text, OPEN)) && (!write || typed.is_some()) && (!erase || emptied.is_some())
                && (!close || speech::closing(request).and_then(|c| c.at_most).is_some_and(|n| n > 0 && closed.len() >= n))
        };
        if asked.is_empty() || !asked.iter().all(answered) || typed.is_none() && emptied.is_none() && closed.is_empty() {
            return None;
        }
        let texts = typed.max(emptied).map(|_| {
            self.acts[emptied.map_or(0, |e| e + 1)..].iter().filter_map(|a| match a { Act::Typed(t) => Some(t.as_str()), _ => None }).collect()
        });
        Some((texts, closed.last().copied()))
    }

    /// Whether the words need proof. Answers, questions and small talk do not.
    pub(crate) fn is_needed(&self, request: &str, claim: &str) -> bool {
        if claim.trim_end().ends_with('?') {
            return false;
        }
        self.visible || self.did.is_empty() && claims(claim) && (speech::denies(request) || speech::parts(request).iter().any(|p| p.asks && !p.text.trim_end().ends_with('?')))
    }
}

/// The answer itself tells that the result is not as asked.
pub(crate) fn admits(claim: &str) -> bool {
    const DEFECT: &[&str] = &[
        "continua flutuando", "esta flutuando", "ficou flutuando", "ficou faltando", "faltou", "ficou incompleto",
        "esta incompleto", "ficou torto", "ficou errado", "nao ficou como", "nao ficou certo",
    ];
    let words = fold(&claim.to_lowercase()).split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).collect::<Vec<_>>().join(" ");
    let words = format!(" {words} ");
    DEFECT.iter().any(|d| words.contains(&format!(" {d} ")))
}

/// The request asks for something that can't be taken back.
pub(crate) fn risky(request: &str) -> bool {
    [Risk::Close, Risk::Erase, Risk::Buy, Risk::Send, Risk::Start].into_iter().any(|r| speech::asks_for(request, r))
}

/// The answer tells numbers, and every one of them stands in this text as it is.
pub(crate) fn figures_are_on(claim: &str, page: &str) -> bool {
    let figures = |text: &str| text.split(|c: char| !c.is_ascii_digit()).filter(|n| n.len() >= 2).map(str::to_owned).collect::<Vec<_>>();
    let there = figures(page);
    let told = figures(claim);
    !told.is_empty() && told.iter().all(|n| there.contains(n))
}

/// "Fechei o Paint", "já está branco", "Closed it".
pub(crate) fn claims(text: &str) -> bool {
    const DID: &[&str] = &[
        "fechei", "abri", "apaguei", "pintei", "desenhei", "mudei", "troquei", "selecionei", "cliquei", "escrevi", "digitei", "enviei", "mandei", "copiei", "colei",
        "salvei", "removi", "desfiz", "refiz", "coloquei", "movi", "minimizei", "maximizei", "preenchi", "deixei", "ativei", "desativei", "pausei", "toquei", "baixei",
        "limpei", "adicionei", "criei", "fiz", "restaurei", "rolei", "atualizei", "fechado", "fechada", "aberto", "aberta", "pronto", "feito", "apagado", "ficou", "limpo",
        "closed", "opened", "deleted", "painted", "drew", "changed", "selected", "typed", "sent", "saved", "erased", "done", "cleared", "filled",
    ];
    let words: Vec<String> = fold(&text.to_lowercase()).split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).map(str::to_owned).collect();
    // "Não fechei" claims nothing.
    words.iter().enumerate().any(|(i, w)| DID.contains(&w.as_str()) && !words[i.saturating_sub(3)..i].iter().any(|b| matches!(b.as_str(), "nao" | "not" | "nada" | "didn")))
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Known {
    Yes,
    /// What is still there, for the acting model and for the user.
    No(String, String),
}

/// Closing a program needs no picture: Windows knows whether its window is still there.
pub(crate) fn from_windows(request: &str, before: &[WindowInfo], now: &[WindowInfo]) -> Option<Known> {
    if !speech::asks_for(request, Risk::Close) {
        return None;
    }
    let mut named: Vec<&WindowInfo> = before.iter().filter(|w| !buadive_uia::is_self_window(w) && !buadive_uia::is_browser_process(&w.process_name)
        && by_name(request, w)).collect();
    // "Fecha essa janela": the one that was in front.
    if named.is_empty() && crate::known::means_front(request) {
        named.extend(before.iter().find(|w| w.is_foreground && !buadive_uia::is_self_window(w) && !buadive_uia::is_browser_process(&w.process_name)));
    }
    if named.is_empty() {
        return None;
    }
    if let Some(open) = named.iter().find(|w| now.iter().any(|n| n.hwnd == w.hwnd)) {
        let asking = now.iter().find(|n| n.is_foreground && n.hwnd != open.hwnd && n.process_name == open.process_name);
        return Some(match asking {
            Some(dialog) => Known::No(
                format!("The window \"{}\" is still open and shows the dialog \"{}\", which waits for an answer.", open.title, dialog.title),
                format!("\"{}\" continua aberto e está esperando uma resposta.", open.title)),
            None => Known::No(format!("The window \"{}\" is still open.", open.title), format!("\"{}\" continua aberto.", open.title)),
        });
    }
    // The rest of a longer request still needs eyes.
    (speech::parts(request).iter().filter(|p| p.asks).count() <= 1).then_some(Known::Yes)
}

/// The title or the program is named, unlike "feche essa janela", which fits every window.
fn by_name(request: &str, w: &WindowInfo) -> bool {
    let request = fold(&request.to_lowercase());
    let said: Vec<&str> = request.split(|c: char| !c.is_alphanumeric()).filter(|w| w.len() >= 4 && !matches!(*w, "feche" | "fecha" | "fechar" | "janela" | "programa" | "favor" | "salvar" | "close" | "window" | "nao" | "esse" | "essa")).collect();
    let title = fold(&w.title.to_lowercase());
    let program = w.process_name.to_ascii_lowercase();
    // "Bloco de notas" is Notepad, whatever language Windows is in.
    // An app from the store and a folder go by their title: "Configurações", "Lixeira - Explorador".
    let by_title = matches!(program.as_str(), "applicationframehost.exe" | "explorer.exe") && speech::closes_program(&request, w.title.split(" - ").next().unwrap_or(""));
    by_title || speech::closes_program(&request, &w.process_name) || said.iter().any(|s| title.split(|c: char| !c.is_alphanumeric()).any(|t| t == *s) || program.trim_end_matches(".exe") == *s)
}

/// Whether both pictures of one window are the same.
pub(crate) fn looks_the_same(before: &Before, now: &ScreenPrint) -> Option<bool> {
    before.print.as_ref().filter(|p| p.hwnd == now.hwnd).map(|p| p.changed_tiles(now) & !crate::eye::under_bar(now) == 0)
}

/// For the second model: the facts beside the two pictures.
pub(crate) fn question(request: &str, claim: &str, proof: &Proof, now: isize, windows: &[WindowInfo], same: Option<bool>) -> String {
    let list = |all: &[WindowInfo]| all.iter().take(12).map(|w| format!("\"{}\"", w.title.chars().take(60).collect::<String>())).collect::<Vec<_>>().join(", ");
    let (title, before) = proof.before.as_ref().map_or(("unknown", String::new()), |b| (b.title.as_str(), list(&b.windows)));
    format!(
        "THE USER ASKED: {request}\nTHE AGENT CLAIMS: {}\nWHAT IT REALLY DID: {}\nWINDOW BEFORE: \"{title}\". Open then: {before}\nWINDOW NOW: \"{}\". Open now: {}\n{}",
        if claim.is_empty() { "that it is done" } else { claim },
        if proof.did.is_empty() { "nothing at all".into() } else { proof.did.iter().rev().take(14).rev().cloned().collect::<Vec<_>>().join("; ") },
        window_title(now), list(windows),
        match same { Some(true) => "Measured: both pictures are identical, nothing changed.\n", Some(false) => "Measured: the pictures differ.\n", None => "" },
    )
}

/// What the acting model reads when its "done" was not true.
pub(crate) fn correction(claim: &str, look: &Look, tries_left: usize) -> String {
    format!(
        "[YOUR EYES] It is NOT done{}. What the screen really shows now: {} {}\nBelieve this and the picture, not your plan. Find out why it had no effect, then do only what is missing, in another way than before. Never repeat steps that worked. {}",
        if claim.is_empty() { String::new() } else { format!(", although you wrote \"{claim}\"") },
        look.now,
        if look.missing.is_empty() { String::new() } else { format!("Missing: {}", look.missing) },
        if tries_left == 0 { "This is the last try." } else { "Say done only for what the screen will show." },
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn window(hwnd: isize, title: &str, process: &str) -> WindowInfo {
        WindowInfo { hwnd, title: title.into(), process_name: process.into(), ..Default::default() }
    }

    #[test]
    fn what_windows_can_confirm_needs_no_second_look() {
        let done = |steps: &[(&str, Value)]| { let mut p = Proof::default(); for (t, a) in steps { p.add(t, a); } p };
        let keys = |k: &str| ("hotkey", json!({"keys": k}));
        // From a real session, each of these took two to three seconds more.
        let wrote = done(&[("type_text", json!({"text": "O que eu vi na tela:\n\n- Bloco de Notas"}))]);
        assert!(wrote.confirmed("Abra o bloco de notas e me escreva o que que você viu nessa tela agora.", Some("O que eu vi na tela:\r\n\r\n- Bloco de Notas"), "x"));
        assert!(!wrote.confirmed("Escreva o que você viu", Some("O que eu"), "x") && !wrote.confirmed("Escreva o que você viu", None, "x"));
        let erased = done(&[keys("ctrl+a"), keys("delete")]);
        assert!(erased.confirmed("Apaga tudo.", Some("\r\n"), "x") && !erased.confirmed("Apaga tudo.", Some("ainda aqui"), "x"));
        assert!(!erased.confirmed("Apaga tudo e escreva um poema", Some(""), "x"), "the poem is missing");
        // The paste that never arrived.
        let pasted = done(&[("snippet", json!({})), ("switch_tab", json!({"target": "Notepad"})), ("click", json!({"x": 562, "y": 248})), keys("ctrl+a"), keys("delete"),
            ("clipboard_write", json!({"text": "COMPARAÇÃO", "paste": true}))]);
        let ask = "Coloca no Notepad, apague o que tá no Notepad agora e coloque por cima a comparação entre os dois.";
        assert!(pasted.has_facts(ask) && !pasted.confirmed(ask, Some(""), "x") && pasted.confirmed(ask, Some("COMPARAÇÃO"), "x"));
        let mut named = done(&[("click", json!({"id": "e22", "name": "Weather today"})), keys("ctrl+w")]);
        named.closed("Weather today and 1 more page");
        assert!(named.confirmed("Feche a aba do Weather today", None, "Cake recipes"));
        assert!(!named.confirmed("Feche a aba do Weather today", None, "Weather today and 1 more page"), "still there");
        assert!(!named.confirmed("Feche a aba do Cake recipes", None, "Cake recipes"), "another one was closed");
        let mut tab = done(&[("switch_tab", json!({"target": "BenchLeader"})), keys("ctrl+w")]);
        let ask = "Perfeito, então feche a aba que você acabou de abrir.";
        assert!(!tab.has_facts(ask), "nobody said which page that was");
        tab.closed("BenchLeader");
        assert!(tab.confirmed(ask, None, "Google Search") && !tab.confirmed(ask, None, "BenchLeader") && !tab.confirmed("Feche as duas abas", None, "Google Search"));
    }

    #[test]
    fn whatever_else_was_asked_still_needs_eyes() {
        let mut p = Proof::default();
        p.add("type_text", &json!({"text": "oi"}));
        for ask in ["Escreva oi e salve na área de trabalho", "Mande oi para o João", "Escreva oi em negrito", "Clique em responder e escreva oi", "Qual é a capital da França?", "Você não escreveu"] {
            assert!(!p.confirmed(ask, Some("oi"), "x"), "{ask}");
        }
        p.add("hotkey", &json!({"keys": "ctrl+b"}));
        assert!(!p.confirmed("Escreva oi", Some("oi"), "x"));
        let mut search = Proof::default();
        search.add("type_text", &json!({"text": "gatos", "press_enter": true}));
        assert!(!search.has_facts("Escreva gatos na busca"), "the results count, not the words");
    }

    #[test]
    fn only_claims_about_the_screen_need_proof() {
        let nothing = Proof::default();
        // From the session: Paint was open, and nothing had been pressed.
        assert!(nothing.is_needed("Feche o Paint.", "O Paint já foi fechado."));
        assert!(nothing.is_needed("Ele não fechou.", "Fechei o Paint."));
        for (request, claim) in [
            ("Feche o pente", "Não encontrei nenhum pente. O que é?"), ("Beleza, obrigado.", "De nada! A pessoa foi apagada."), ("Que horas são?", "São 16h."),
            ("Abra o print, não, não abra.", "Certo, não abri o print."), ("Me diga uma cor", "Azul"),
        ] {
            assert!(!nothing.is_needed(request, claim), "{request} / {claim}");
        }
        let mut proof = Proof::default();
        proof.add("hotkey", &json!({"keys": "volume_up"}));
        proof.add("open_app", &json!({"app": "paint"}));
        assert!(!proof.is_needed("Aumenta o volume", "Aumentei."));
        proof.add("hotkey", &json!({"keys": "delete"}));
        assert!(proof.is_needed("Apaga tudo", "Apaguei tudo: o canvas ficou em branco.") && proof.did.len() == 3);
    }

    #[test]
    fn windows_knows_whether_a_program_was_closed() {
        let (paint, other) = (window(1, "Untitled - Paint", "mspaint.exe"), window(2, "Instaladores", "explorer.exe"));
        let before = [paint.clone(), other.clone()];
        assert!(matches!(from_windows("Feche o Paint.", &before, &before), Some(Known::No(why, _)) if why.contains("Untitled - Paint")));
        assert_eq!(from_windows("Feche o Paint.", &before, &[other.clone()]), Some(Known::Yes));
        // The question about saving belongs to Paint and keeps it open.
        let mut asks = window(3, "Paint", "mspaint.exe");
        asks.is_foreground = true;
        assert!(matches!(from_windows("Feche o Paint. Ele não fechou.", &before, &[paint, asks, other.clone()]), Some(Known::No(why, _)) if why.contains("dialog")));
        for request in ["Pinte a tela de branco", "Feche essa janela", "Feche o site"] {
            assert_eq!(from_windows(request, &before, &[other.clone()]), None, "{request}");
        }
        assert_eq!(from_windows("Feche o Paint e abra o Word", &before, &[other.clone()]), None, "Word still needs a look");
        let (mut settings, bin) = (window(3, "Settings", "ApplicationFrameHost.exe"), window(4, "Recycle Bin - File Explorer", "explorer.exe"));
        settings.is_foreground = true;
        let all = [settings.clone(), bin.clone(), other.clone()];
        assert_eq!(from_windows("Fecha as configurações", &all, &[bin.clone(), other.clone()]), Some(Known::Yes));
        assert_eq!(from_windows("Fecha a lixeira", &all, &[settings.clone(), other.clone()]), Some(Known::Yes));
        assert!(matches!(from_windows("Fecha a lixeira", &all, &[bin.clone(), other.clone()]), Some(Known::No(..))));
        // The window in front, while others of the same program stay open.
        assert_eq!(from_windows("Fecha essa janela", &all, &[bin.clone(), other.clone()]), Some(Known::Yes));
        assert!(matches!(from_windows("Fecha a janela", &all, &all), Some(Known::No(..))));
        // Known by its Portuguese name, and "tudo" is not about the other windows.
        let notepad = WindowInfo { hwnd: 9, title: "Untitled - Notepad".into(), process_name: "Notepad.exe".into(), ..Default::default() };
        let agent = WindowInfo { hwnd: 10, title: "hosted-compute-agent".into(), process_name: "WindowsTerminal.exe".into(), ..Default::default() };
        for ask in ["Feche o bloco de notas", "Feche o bloco de notas, por favor. Já terminei tudo por aqui.", "Fecha o bloco de notas sem salvar"] {
            assert_eq!(from_windows(ask, &[notepad.clone(), agent.clone()], &[agent.clone()]), Some(Known::Yes), "{ask}");
            assert!(matches!(from_windows(ask, &[notepad.clone(), agent.clone()], &[notepad.clone(), agent.clone()]), Some(Known::No(..))), "{ask}");
        }
    }
}

#[cfg(test)]
mod admitted {
    #[test]
    fn an_answer_that_names_a_defect_is_not_done() {
        assert!(super::admits("Desenho feito. A chaminé ainda está flutuando, sem contato com o telhado"));
        assert!(super::admits("Faltou a porta."));
        for fine in ["Desenho feito.", "O download ainda está em andamento.", "O Paint ainda não estava aberto, abri e desenhei.", "A mensagem foi enviada."] {
            assert!(!super::admits(fine), "{fine}");
        }
    }

    #[test]
    fn only_figures_that_are_on_the_page_count_as_read_there() {
        let page = "Go 15% used | Renews Jan 9, 2027 | On pace for 23%";
        assert!(super::figures_are_on("Sua cota está em 15%, previsão de 23% até 2027.", page));
        assert!(!super::figures_are_on("Sua cota está em 51%.", page));
        assert!(!super::figures_are_on("Não achei a cota.", page));
    }
}
