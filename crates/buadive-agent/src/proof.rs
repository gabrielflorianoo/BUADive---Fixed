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

/// What is known about one request while it is carried out.
#[derive(Default)]
pub(crate) struct Proof {
    pub before: Option<Before>,
    /// What was really done for it, and whether any of it can be seen.
    pub did: Vec<String>,
    visible: bool,
    pub misses: usize,
    /// Said while the check ran.
    pub heard: Vec<buadive_core::SteerEvent>,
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
        if !matches!(tool, "done" | "wait" | "inspect" | "screenshot" | "list_windows" | "list_apps") {
            let args: String = args.to_string().chars().take(110).collect();
            self.did.push(format!("{tool} {args}"));
        }
    }

    /// Whether the words need proof. Answers, questions and small talk do not.
    pub(crate) fn is_needed(&self, request: &str, claim: &str) -> bool {
        if claim.trim_end().ends_with('?') {
            return false;
        }
        self.visible || self.did.is_empty() && claims(claim) && (speech::denies(request) || speech::parts(request).iter().any(|p| p.asks && !p.text.trim_end().ends_with('?')))
    }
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
    let named: Vec<&WindowInfo> = before.iter().filter(|w| !buadive_uia::is_self_window(w) && !buadive_uia::is_browser_process(&w.process_name)
        && by_name(request, w)).collect();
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
    said.iter().any(|s| title.split(|c: char| !c.is_alphanumeric()).any(|t| t == *s) || program.trim_end_matches(".exe") == *s)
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
        assert_eq!(from_windows("Feche o Paint e abra o Word", &before, &[other]), None, "Word still needs a look");
    }
}
