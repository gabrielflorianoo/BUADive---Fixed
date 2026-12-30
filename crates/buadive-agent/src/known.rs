//! Requests whose whole plan is known beforehand once it is clear what they name: closing a
//! program or a tab that is open, a window to one side, the time. The plan runs like one of the
//! model's, with the same guards and the same proof afterwards. Whatever is not certain is left
//! to the model.
use buadive_core::portuguese::fold;
use buadive_core::speech::{closing, is_program, parts, Closed};
use buadive_uia::{is_browser_process, is_self_window, UiSnapshot, WindowInfo};
use serde_json::{json, Value};

fn words(text: &str) -> Vec<String> {
    fold(&text.to_lowercase()).split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).map(str::to_owned).collect()
}

fn write(steps: Vec<Value>, summary: &str) -> String {
    let mut steps = steps;
    steps.push(json!({"tool": "done", "args": {"summary": summary}}));
    json!({ "steps": steps }).to_string()
}

fn step(tool: &str, args: Value) -> Value {
    json!({"tool": tool, "args": args})
}

/// The whole request begins with closing: "e feche…", "pode fechar…".
fn speaks_of_closing(ask: &str) -> bool {
    words(ask).iter().find(|w| !matches!(w.as_str(), "e" | "pode" | "jarvis" | "agora" | "voce" | "por" | "favor"))
        .is_some_and(|w| matches!(w.as_str(), "feche" | "fecha" | "fechar" | "encerre" | "encerra" | "close"))
}

/// Whether it is worth asking Windows what is open.
pub(crate) fn may_know(ask: &str) -> bool {
    if speaks_of_closing(ask) && unsaved(ask).is_some() { return true; }
    closing(ask).is_some_and(|c| c.only && c.what == Closed::Named && c.at_most == Some(1)) || side(ask).is_some()
}

/// "Coloca o Discord na esquerda": the side, and the words that name the window.
fn side(ask: &str) -> Option<(&'static str, Vec<String>)> {
    let all = words(ask);
    let all: Vec<&str> = all.iter().map(String::as_str).filter(|w| !matches!(*w, "por" | "favor" | "agora" | "jarvis")).collect();
    let [verb, rest @ ..] = all.as_slice() else { return None };
    if !matches!(*verb, "coloca" | "coloque" | "bota" | "bote" | "poe" | "ponha" | "joga" | "jogue" | "encaixa" | "encaixe" | "deixa" | "deixe" | "move" | "mova") || rest.len() > 8 {
        return None;
    }
    let (way, rest) = match rest {
        [rest @ .., "na" | "a" | "pra", "esquerda"] => ("win+left", rest),
        [rest @ .., "na" | "a" | "pra", "direita"] => ("win+right", rest),
        [rest @ .., "lado", "esquerdo"] => ("win+left", rest),
        [rest @ .., "lado", "direito"] => ("win+right", rest),
        _ => return None,
    };
    let name: Vec<String> = rest.iter().filter(|w| !matches!(**w, "o" | "a" | "os" | "as" | "janela" | "tela" | "do" | "da" | "para" | "pra" | "pro" | "no" | "na")).map(|w| w.to_string()).collect();
    // The bar and the text of BUA Dive itself have their own command.
    (!name.is_empty() && !name.iter().any(|w| w.starts_with("barr") || matches!(w.as_str(), "abinha" | "texto" | "resposta" | "respostas" | "balao" | "caixa" | "caixinha"))).then_some((way, name))
}

/// Whether the window that was to go to one side is there, if the request is about that.
/// `area` gives the part of the monitor that a window can fill.
pub(crate) fn placed(ask: &str, windows: &[WindowInfo], area: impl Fn(isize) -> Option<(i32, i32, i32, i32)>) -> Option<bool> {
    if parts(ask).iter().filter(|p| p.asks).count() > 1 { return None; }
    let (keys, name) = side(ask)?;
    // Windows may offer the other windows for the free half meanwhile, and that offer is in front.
    let w = windows.iter().find(|w| !is_self_window(w) && (is_program(&name.join(" "), &w.process_name) || titled(&w.title, &name)))?;
    let (left, _, right, _) = area(w.hwnd)?;
    // A window has a border that can't be seen, and the user may have chosen a third instead of a half.
    let near = |a: i32, b: i32| (a - b).abs() <= 16;
    let half = (30..=70).contains(&(w.rect.width() * 100 / (right - left).max(1)));
    Some(half && if keys == "win+left" { near(w.rect.left, left) } else { near(w.rect.right, right) })
}

/// What "feche o bloco de notas" names, without the words around it.
fn closed_name(ask: &str) -> Option<Vec<String>> {
    const AROUND: &[&str] = &[
        "feche", "fecha", "fechar", "encerre", "encerra", "encerrar", "close", "o", "a", "os", "as", "the", "aba", "guia", "tab", "do", "da", "de", "dos", "das", "of", "por", "favor", "please", "pra", "mim", "pode", "e", "tambem", "agora",
        "programa", "aplicativo", "app", "janela", "site", "pagina", "voce", "jarvis", "la", "ai", "jogo", "aberto", "aberta", "esta", "que",
    ];
    // "Sem salvar", "mais uma", "a outra" need somebody who looks at what is there.
    const LOOK: &[&str] = &[
        "salvar", "salve", "salva", "nao", "sem", "outra", "outro", "mais", "primeira", "segunda", "terceira", "ultima", "primeiro", "segundo", "ultimo", "todas", "todos", "tudo", "menos", "exceto", "e", "ou", "depois", "quando", "se", "cima", "baixo", "lado",
        "aviso", "anuncio", "popup", "pop", "menu", "caixa", "dialogo", "mensagem", "pasta", "arquivo", "chat", "conversa", "navegador", "browser",
        // Every tab would go with them, and their names are also in the title of each page.
        "google", "chrome", "brave", "edge", "firefox", "opera", "vivaldi", "arc", "conta", "x", "botao",
    ];
    let all = words(ask);
    // "E feche também o Notepad": only the "e" at the start joins nothing.
    let all = if all.first().is_some_and(|w| w == "e") { &all[1..] } else { &all[..] };
    if all.iter().any(|w| LOOK.contains(&w.as_str())) { return None; }
    let name: Vec<String> = all.iter().filter(|w| !AROUND.contains(&w.as_str())).cloned().collect();
    (1..=4).contains(&name.len()).then_some(name)
}

/// "Feche o Bloco de Notas e não salve": what is closed, if nothing of it is to be kept.
fn unsaved(ask: &str) -> Option<Vec<String>> {
    const NOT: &[&str] = &["sem salvar", "e nao salve", "e nao salva", "nao salve", "nao salva", "nao precisa salvar", "nao quero salvar", "nao e para salvar", "nao e pra salvar", "sem salvar nada", "without saving", "and dont save"];
    let all = words(ask).join(" ");
    let mut rest = all.clone();
    let mut not: Vec<&&str> = NOT.iter().collect();
    not.sort_by_key(|n| std::cmp::Reverse(n.len()));
    for n in not { rest = rest.replace(*n, " "); }
    (rest != all).then(|| closed_name(&rest)).flatten()
}

/// "Escreve bom dia pessoal", while a field is ready to be written in: these very words. "Escreve
/// um poema", "escreve para o João" and "digita a senha" only tell what the words are to be.
fn to_write(ask: &str, front: &UiSnapshot) -> Option<String> {
    /// The text begins like this only if it is described.
    const TOLD: &[&str] = &[
        "um", "uma", "uns", "umas", "o", "a", "os", "as", "isso", "isto", "esse", "essa", "este", "esta", "aquilo", "aquele", "aquela", "algo", "algum", "alguma", "mais", "de", "do", "da", "outro", "outra", "meu", "minha", "meus", "minhas",
        "seu", "sua", "tudo", "sobre", "para", "pra", "pro", "por", "que", "como", "com", "em", "e", "novamente", "tambem", "ate", "so", "somente", "apenas", "agora", "ai", "la", "me", "lhe", "in", "the", "my",
    ];
    /// With one of these it needs to be made up, or belongs in another place.
    const ELSEWHERE: &[&str] = &[
        "sobre", "dizendo", "falando", "explicando", "pedindo", "agradecendo", "contando", "convidando", "no", "na", "nos", "nas", "campo", "barra", "aqui", "ali", "embaixo", "abaixo", "acima", "enter", "poema", "codigo", "email", "mail",
        "mensagem", "texto", "carta", "historia", "resumo", "redacao", "lista", "funcao", "script", "comentario", "legenda", "titulo", "musica", "letra", "roteiro", "artigo", "post", "descricao", "receita", "convite", "nome", "nomes", "senha",
        "endereco", "data", "numero", "telefone", "assinatura", "traducao", "frase", "frases", "palavras", "linhas", "paragrafo", "paragrafos", "ideias", "perguntas", "portugues", "ingles", "espanhol", "maiusculo", "maiuscula", "negrito",
    ];
    let field = front.nodes.iter().find(|n| n.has_focus && (matches!(n.role.as_str(), "edit" | "combo") || n.role == "doc" && !is_browser_process(&front.window.process_name)))?;
    let mut said = ask.split_whitespace().skip_while(|w| matches!(words(w).concat().as_str(), "" | "jarvis" | "agora" | "pode" | "e" | "por" | "favor"));
    if !matches!(words(said.next()?).concat().as_str(), "escreve" | "escreva" | "escrever" | "digita" | "digite" | "digitar") { return None; }
    let text = said.collect::<Vec<_>>().join(" ");
    let plain = words(&text);
    if plain.is_empty() || plain.len() > 25 || TOLD.contains(&plain[0].as_str()) || plain.iter().any(|w| ELSEWHERE.contains(&w.as_str())) { return None; }
    // The full stop is the recognizer's.
    let text = text.strip_suffix('.').filter(|t| !t.ends_with('.')).unwrap_or(&text).trim_matches(['"', '“', '”', '\'']).to_string();
    let about = fold(&field.name.to_lowercase());
    let searches = ["search", "pesquis", "busc", "address", "endere", "url"].iter().any(|w| about.contains(w));
    let mut letters = text.chars();
    match letters.next() {
        Some(first) if plain.len() > 1 && !searches => Some(first.to_uppercase().chain(letters).collect()),
        _ => Some(text),
    }
}

/// Whether the window in front shows the page that a step is for.
pub(crate) fn shows_page(title: &str, page: &str) -> bool {
    titled(title, &words(page))
}

/// All the words, in a row, as whole words of the title.
fn titled(title: &str, name: &[String]) -> bool {
    !name.is_empty() && words(title).windows(name.len()).any(|w| w == name)
}

pub(crate) fn plan(whole: &str, windows: &[WindowInfo], front: Option<&UiSnapshot>) -> Option<String> {
    // "Feche o bloco de notas, por favor. Já terminei tudo por aqui." asks for one thing.
    let asked: Vec<_> = parts(whole).into_iter().filter(|p| p.asks).collect();
    let ask = match &asked[..] {
        [one] if !crate::guard::taken_back(whole, &one.text) => one.text.as_str(),
        _ => whole,
    };
    let mine: Vec<&WindowInfo> = windows.iter().filter(|w| !is_self_window(w) && !w.title.trim().is_empty()).collect();
    let only = |test: &dyn Fn(&WindowInfo) -> bool| {
        let mut all = mine.iter().filter(|w| test(w));
        all.next().copied().filter(|_| all.next().is_none())
    };
    // The browser by its program is fine for moving it, never for closing it.
    // Apps from the store share one host program, so there the title has to be the name.
    let program = |name: &[String]| only(&|w| is_program(&name.join(" "), &w.process_name))
        .or_else(|| only(&|w| w.process_name.eq_ignore_ascii_case("ApplicationFrameHost.exe") && (words(&w.title) == *name || is_program(&name.join(" "), &w.title))));
    // The executor looks for this in the titles and program names, in this order of windows.
    let called = |w: &WindowInfo| {
        let by = |q: &str| mine.iter().find(|o| o.title.to_ascii_lowercase().contains(q) || o.process_name.to_ascii_lowercase().contains(q)).is_some_and(|o| o.hwnd == w.hwnd);
        let (program, title) = (w.process_name.to_ascii_lowercase(), w.title.to_ascii_lowercase());
        // The host of all apps from the store says nothing, and neither does the one of all folders.
        let both = if matches!(program.as_str(), "applicationframehost.exe" | "explorer.exe") { [title, program] } else { [program, title] };
        both.into_iter().find(|q| by(q))
    };
    if let Some(text) = front.filter(|_| asked.len() == 1).and_then(|s| to_write(ask, s)) {
        return Some(write(vec![step("type_text", json!({"text": text}))], "Escrevi."));
    }
    if let Some((keys, name)) = side(ask) {
        let w = program(&name).or_else(|| only(&|w| titled(&w.title, &name)))?;
        let mut steps = vec![step("hotkey", json!({"keys": keys}))];
        if !w.is_foreground { steps.insert(0, step("window_control", json!({"action": "focus", "title": called(w)?}))); }
        return Some(write(steps, "Pronto."));
    }
    if let Some(w) = unsaved(ask).filter(|_| speaks_of_closing(ask)).and_then(|name| program(&name)).filter(|w| !is_browser_process(&w.process_name)) {
        return Some(write(vec![
            step("window_control", json!({"action": "close", "title": called(w)?})),
            step("click", json!({"name": "Don't save|Não salvar|Don’t save", "if_there": true, "in": w.process_name})),
        ], &format!("Fechei {} sem salvar.", said(ask, &unsaved(ask)?))));
    }
    // "Fecha a janela": the one in front, unless it is the browser, where it may mean the tab.
    if speaks_of_closing(ask) && matches!(words(ask).iter().map(String::as_str).filter(|w| !matches!(*w, "pode" | "agora" | "por" | "favor" | "ai" | "e")).collect::<Vec<_>>()[..], [_, "a" | "essa" | "esta" | "o" | "esse" | "este", "janela" | "programa" | "aplicativo"]) {
        let w = mine.iter().find(|w| w.is_foreground).filter(|w| !is_browser_process(&w.process_name) && w.title != "Program Manager")?;
        return Some(write(vec![step("window_control", json!({"action": "close", "title": called(w)?}))], "Fechei a janela."));
    }
    if asked.len() != 1 || !may_know(ask) {
        return None;
    }
    let name = closed_name(ask)?;
    let wants_tab = words(ask).iter().any(|w| matches!(w.as_str(), "aba" | "guia" | "tab" | "site" | "pagina"));
    if !wants_tab {
        if let Some(w) = program(&name).filter(|w| !is_browser_process(&w.process_name)) {
            return Some(write(vec![step("window_control", json!({"action": "close", "title": called(w)?}))], &format!("Fechei {}.", said(ask, &name))));
        }
    }
    // A tab of the browser in front. The list has every tab, not only the one that is shown.
    let snap = front.filter(|s| is_browser_process(&s.window.process_name));
    // The key closes whatever is in front, so the page has to be there first.
    let close = step("hotkey", json!({"keys": "ctrl+w", "in_title": name.join(" ")}));
    let done = format!("Fechei {}.", said(ask, &name));
    if let Some(s) = snap {
        let tabs: Vec<&buadive_uia::UiNode> = s.nodes.iter().filter(|n| n.role == "tab" && !n.name.trim().is_empty() && n.rect.top < s.window.rect.top + 60).collect();
        let hits: Vec<&&buadive_uia::UiNode> = tabs.iter().filter(|n| titled(&n.name, &name)).collect();
        return match hits[..] {
            // Shown already.
            [tab] if tab.state.as_deref().is_some_and(|s| s.split(',').any(|s| s == "selected")) => Some(write(vec![close], &done)),
            [tab] => Some(write(vec![step("click", json!({"id": tab.id, "name": tab.name})), close], &done)),
            _ => None,
        };
    }
    let w = only(&|w| is_browser_process(&w.process_name) && titled(&w.title, &name))?;
    Some(write(vec![step("window_control", json!({"action": "focus", "title": called(w)?})), close], &done))
}

/// The name as the user said it, with its article, capitals and accents.
fn said(ask: &str, name: &[String]) -> String {
    let all: Vec<&str> = ask.split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).collect();
    let folded: Vec<String> = all.iter().map(|w| fold(&w.to_lowercase())).collect();
    let from = folded.iter().position(|w| *w == name[0]);
    let to = folded.iter().rposition(|w| w == name.last().unwrap_or(&name[0]));
    let from = from.map(|a| if a > 0 && matches!(folded[a - 1].as_str(), "o" | "a" | "os" | "as") { a - 1 } else { a });
    from.zip(to).filter(|(a, b)| a <= b).map_or_else(|| name.join(" "), |(a, b)| all[a..=b].join(" "))
}

/// Answers that the computer has at hand: the time and the day.
pub(crate) fn answer(ask: &str, now: chrono::DateTime<chrono::Local>) -> Option<String> {
    use chrono::{Datelike, Timelike};
    let say = match buadive_core::portuguese::canonical(ask)?.as_str() {
        "what time is it" => match (now.hour(), now.minute()) {
            (h, 0) => format!("{} {h}h em ponto.", if h == 1 { "É" } else { "São" }),
            (h, m) => format!("{} {h}h{m:02}.", if h <= 1 { "É" } else { "São" }),
        },
        "what day is it" => {
            const DAYS: [&str; 7] = ["segunda-feira", "terça-feira", "quarta-feira", "quinta-feira", "sexta-feira", "sábado", "domingo"];
            const MONTHS: [&str; 12] = ["janeiro", "fevereiro", "março", "abril", "maio", "junho", "julho", "agosto", "setembro", "outubro", "novembro", "dezembro"];
            format!("Hoje é {}, {} de {} de {}.", DAYS[now.weekday().num_days_from_monday() as usize], now.day(), MONTHS[now.month0() as usize], now.year())
        }
        _ => return None,
    };
    Some(write(vec![], &say))
}

#[cfg(test)]
mod tests {
    use super::*;
    use buadive_uia::{Rect, UiNode};

    fn window(hwnd: isize, title: &str, process: &str) -> WindowInfo {
        WindowInfo { hwnd, title: title.into(), process_name: process.into(), rect: Rect { left: 0, top: 0, right: 1000, bottom: 700 }, ..Default::default() }
    }

    fn open() -> Vec<WindowInfo> {
        vec![window(1, "Lofi hip hop - YouTube - Brave", "brave.exe"), window(2, "notas.txt - Notepad", "Notepad.exe"), window(3, "Geral | Discord", "Discord.exe")]
    }

    fn browser(tabs: &[(&str, bool)]) -> UiSnapshot {
        let mut s = UiSnapshot { window: open()[0].clone(), ..Default::default() };
        for (i, (name, shown)) in tabs.iter().enumerate() {
            s.nodes.push(UiNode { id: format!("t{i}"), role: "tab".into(), name: name.to_string(), rect: Rect { left: 10, top: 5, right: 100, bottom: 35 }, is_enabled: true,
                state: shown.then(|| "selected".into()), ..Default::default() });
        }
        s
    }

    #[test]
    fn a_named_program_is_closed() {
        for ask in ["Feche o bloco de notas", "E feche também o Notepad.", "fecha o notepad por favor", "Feche o bloco de notas, por favor. Já terminei tudo por aqui.", "Pode fechar o bloco de notas?"] {
            let p = plan(ask, &open(), None).unwrap_or_else(|| panic!("{ask}"));
            assert!(p.contains(r#""action":"close""#) && p.contains("notepad.exe"), "{ask}: {p}");
        }
        assert!(plan("Fecha o Discord", &open(), None).unwrap().contains("Fechei o Discord."));
        for ask in ["Fecha o bloco de notas sem salvar", "Feche o Bloco de Notas e não salve.", "Pode fechar o notepad, não precisa salvar"] {
            let p = plan(ask, &open(), None).unwrap_or_else(|| panic!("{ask}"));
            assert!(p.contains("if_there") && p.contains("sem salvar."), "{ask}: {p}");
        }
        let mut front = open();
        front[1].is_foreground = true;
        assert!(plan("Fecha a janela", &front, None).unwrap().contains("notepad.exe"));
        front[1].is_foreground = false;
        front[0].is_foreground = true;
        assert_eq!(plan("Fecha essa janela", &front, None), None);
        let mut store = open();
        store.push(window(5, "Calculadora", "ApplicationFrameHost.exe"));
        store.push(window(6, "Configurações", "ApplicationFrameHost.exe"));
        assert!(plan("Feche a calculadora", &store, None).unwrap().contains("calculadora"));
        assert!(plan("Fecha as configurações", &store, None).unwrap().contains("configurações"));
        // The same on a Windows in English.
        store.truncate(3);
        store.extend([window(5, "Calculator", "ApplicationFrameHost.exe"), window(6, "Settings", "ApplicationFrameHost.exe")]);
        assert!(plan("Feche a calculadora", &store, None).unwrap().contains("calculator"));
        assert!(plan("Fecha as configurações", &store, None).unwrap().contains("settings"));
        // Two of them, not open, the browser, or something to look at first.
        let mut two = open();
        two.push(window(4, "outro.txt - Notepad", "Notepad.exe"));
        assert_eq!(plan("Feche o bloco de notas", &two, None), None);
        for ask in ["Feche o Spotify", "Feche o Google", "Feche o Brave", "Feche o Edge", "Feche o navegador", "Feche o Brave sem salvar", "Não feche o Notepad sem salvar", "Fecha o Notepad sem salvar e abre o Discord", "Fecha o Notepad e salva", "Feche o Notepad. Não, deixa aberto.", "Feche o Notepad. Espera.", "Fecha tudo", "Não feche o Notepad", "Fecha o Notepad e abre o Discord",
            "Fecha o aviso", "Pode fechar de novo", "Feche a outra aba", "Feche a conversa do Discord", "Abre o Notepad"] {
            assert_eq!(plan(ask, &open(), None), None, "{ask}");
        }
    }

    #[test]
    fn the_words_themselves_are_written_where_the_text_cursor_is() {
        let with = |role: &str, name: &str, focus: bool, process: &str| UiSnapshot {
            window: window(1, "x", process), nodes: vec![UiNode { id: "e1".into(), role: role.into(), name: name.into(), has_focus: focus, is_enabled: true, ..Default::default() }], ..Default::default()
        };
        let note = with("edit", "Text editor", true, "notepad.exe");
        for (ask, text) in [("Escreve bom dia pessoal", "Bom dia pessoal"), ("Jarvis, escreva olá, tudo bem com você?", "Olá, tudo bem com você?"), ("Digita obrigado.", "obrigado"), ("Pode digitar até logo pessoal.", ""), ("digite 1234", "1234")] {
            let p = plan(ask, &open(), Some(&note));
            if text.is_empty() { assert_eq!(p, None, "{ask}"); continue; }
            let p: Value = serde_json::from_str(&p.unwrap_or_else(|| panic!("{ask}"))).unwrap();
            assert_eq!((p["steps"][0]["tool"].as_str(), p["steps"][0]["args"]["text"].as_str()), (Some("type_text"), Some(text)), "{ask}");
        }
        assert!(plan("escreve gatos fofos", &open(), Some(&with("edit", "Address and search bar", true, "msedge.exe"))).unwrap().contains(r#""text":"gatos fofos""#));
        for ask in ["Escreve um poema", "escreve sobre cachorros", "escreve bom dia no WhatsApp", "digita a minha senha", "Escreve oi e manda para o João", "escreve isso de novo", "Escreve código em Python", "Não escreve nada", "Escreve", "escreve parabéns para ele em inglês", "Escreve oi e aperta enter"] {
            assert_eq!(plan(ask, &open(), Some(&note)), None, "{ask}");
        }
        for front in [with("edit", "Text editor", false, "notepad.exe"), with("doc", "Page", true, "msedge.exe"), with("btn", "Save", true, "notepad.exe")] {
            assert_eq!(plan("Escreve bom dia pessoal", &open(), Some(&front)), None);
        }
    }

    #[test]
    fn a_named_tab_is_closed() {
        let s = browser(&[("Lofi hip hop - YouTube", true), ("Caixa de entrada - Gmail", false), ("Runs · BUADive", false), ("Runs · Outro", false)]);
        let p = plan("Feche a aba do YouTube", &open(), Some(&s)).unwrap();
        assert!(!p.contains("click") && p.contains("ctrl+w"), "{p}");
        let p = plan("Fecha o Gmail", &open(), Some(&s)).unwrap();
        assert!(p.contains(r#""id":"t1""#) && p.contains("ctrl+w") && p.contains(r#""in_title":"gmail""#), "{p}");
        assert!(shows_page("Caixa de entrada - Gmail - Brave", "gmail") && !shows_page("Lofi hip hop - YouTube - Brave", "gmail") && !shows_page("X", ""));
        // Two fit, none fits.
        assert_eq!(plan("Feche a aba do Runs", &open(), Some(&s)), None);
        assert_eq!(plan("Feche a aba do Twitter", &open(), Some(&s)), None);
        // From another program: the browser comes forward first.
        let p = plan("Feche o YouTube", &open(), None).unwrap();
        assert!(p.contains("focus") && p.contains("brave.exe") && p.contains("ctrl+w"), "{p}");
    }

    #[test]
    fn a_window_goes_to_one_side() {
        let p = plan("Coloca o Discord na esquerda", &open(), None).unwrap();
        assert!(p.contains("discord.exe") && p.contains("win+left"), "{p}");
        assert!(plan("Joga o bloco de notas para a direita", &open(), None).unwrap().contains("win+right"));
        assert!(plan("bota o navegador do lado direito", &open(), None).unwrap().contains("brave.exe"));
        let mut front = open();
        front[2].is_foreground = true;
        assert!(!plan("Coloca o Discord na esquerda", &front, None).unwrap().contains("focus"));
        let area = |_| Some((0, 0, 1000, 700));
        let mut now = open();
        assert_eq!(placed("Coloca o Discord na esquerda", &now, area), Some(false), "it fills the screen");
        now[2].rect = Rect { left: -7, top: 0, right: 507, bottom: 707 };
        assert_eq!((placed("Coloca o Discord na esquerda", &now, area), placed("Coloca o Discord na direita", &now, area)), (Some(true), Some(false)));
        assert_eq!(placed("Fecha o Discord", &now, area), None);
        for ask in ["Coloca o Spotify na esquerda", "Coloca a barra na esquerda", "Coloca o texto na direita", "Coloca na esquerda", "Clica no botão da esquerda"] {
            assert_eq!(plan(ask, &open(), None), None, "{ask}");
        }
    }

    #[test]
    fn the_clock_answers() {
        use chrono::TimeZone;
        let at = chrono::Local.with_ymd_and_hms(2026, 12, 30, 14, 5, 0).unwrap();
        assert!(answer("Que horas são?", at).unwrap().contains("São 14h05."));
        assert!(answer("que dia é hoje", at).unwrap().contains("Hoje é quarta-feira, 30 de dezembro de 2026."));
        assert_eq!(answer("Que horas o jogo começa?", at), None);
    }
}
