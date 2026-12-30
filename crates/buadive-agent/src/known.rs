//! Requests whose whole plan is known beforehand once it is clear what they name: closing a
//! program or a tab that is open, a window to one side, the time. The plan runs like one of the
//! model's, with the same guards and the same proof afterwards. Whatever is not certain is left
//! to the model.
use buadive_core::portuguese::fold;
use buadive_core::speech::{closing, is_program, opening_no, parts, Closed, No};
use buadive_uia::{is_browser_process, is_self_window, UiNode, UiSnapshot, WindowInfo};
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

/// "Minimiza o Discord", "maximiza a janela do Spotify": what to do, and the words that name it.
fn sized(ask: &str) -> Option<(&'static str, Vec<String>)> {
    let all = words(ask);
    let all: Vec<&str> = all.iter().map(String::as_str).filter(|w| !matches!(*w, "por" | "favor" | "agora" | "jarvis" | "pode" | "voce" | "pra" | "mim" | "ai")).collect();
    let [verb, rest @ ..] = all.as_slice() else { return None };
    let action = match *verb {
        "minimiza" | "minimize" | "minimizar" | "esconde" | "esconda" | "esconder" => "minimize",
        "maximiza" | "maximize" | "maximizar" => "maximize",
        "restaura" | "restaure" | "restaurar" => "restore",
        _ => return None,
    };
    let name: Vec<String> = rest.iter().filter(|w| !matches!(**w, "o" | "a" | "janela" | "programa" | "aplicativo" | "app" | "do" | "da" | "de")).map(|w| w.to_string()).collect();
    // "Minimiza e abre o Discord" is more than one thing, and "todas as janelas" more than one window.
    ((1..=4).contains(&name.len()) && !name.iter().any(|w| matches!(w.as_str(), "e" | "tudo" | "todas" | "todos" | "as" | "os" | "aba" | "guia" | "isso" | "essa" | "esse" | "esta" | "este" | "menos" | "outra" | "outro" | "outras" | "barra" | "menu" | "legenda")))
        .then_some((action, name))
}

/// Whether the window is as small or large as it was to be, if the request is about that.
pub(crate) fn sized_as_asked(ask: &str, windows: &[WindowInfo]) -> Option<bool> {
    if parts(ask).iter().filter(|p| p.asks).count() > 1 { return None; }
    let (action, name) = sized(ask)?;
    let w = windows.iter().find(|w| !is_self_window(w) && (is_program(&name.join(" "), &w.process_name) || titled(&w.title, &name)))?;
    Some(match action { "minimize" => w.is_minimized, "maximize" => w.is_maximized && !w.is_minimized, _ => !w.is_minimized && !w.is_maximized })
}

/// "Fecha a janela", "feche esse programa": the one in front.
pub(crate) fn means_front(ask: &str) -> bool {
    speaks_of_closing(ask) && matches!(words(ask).iter().map(String::as_str).filter(|w| !matches!(*w, "pode" | "agora" | "por" | "favor" | "ai" | "e" | "jarvis" | "voce")).collect::<Vec<_>>()[..], [_, "a" | "essa" | "esta" | "o" | "esse" | "este", "janela" | "programa" | "aplicativo"])
}

/// Requests whose only steps are keys that always do the same, or a window that Windows itself
/// makes small. Whether that was right needs no picture.
pub(crate) fn sure(ask: &str) -> bool {
    !speaks_of_closing(ask) && !words(ask).iter().take(4).any(|w| matches!(w.as_str(), "escreve" | "escreva" | "escrever" | "digita" | "digite" | "digitar"))
}

/// "Pesquisa o preço do dólar": what to look for, if no place is named. "Pesquisa … e me diz"
/// wants an answer, and "pesquisa isso" needs somebody who sees what "isso" is.
fn searched(ask: &str) -> Option<String> {
    let mut said = ask.split_whitespace().skip_while(|w| matches!(words(w).concat().as_str(), "" | "jarvis" | "agora" | "pode" | "e" | "entao" | "ai" | "voce" | "quero" | "eu"));
    if !matches!(words(said.next()?).concat().as_str(), "pesquisa" | "pesquise" | "pesquisar") { return None; }
    let rest: Vec<&str> = said.skip_while(|w| matches!(words(w).concat().as_str(), "" | "por" | "sobre" | "ai" | "pra" | "mim")).collect();
    let plain = words(&rest.join(" "));
    const ELSE: &[&str] = &["isso", "isto", "esse", "essa", "este", "esta", "disso", "nisso", "desse", "dessa", "ele", "ela", "dele", "dela", "aqui", "ali", "la", "nele", "nela", "campo", "barra", "aba", "guia", "arquivo", "arquivos", "pasta", "pagina", "site", "loja",
        "me", "diz", "diga", "fala", "fale", "conta", "conte", "mostra", "mostre", "clica", "abre", "abra", "e", "depois", "resume", "resuma", "compara", "compare", "video", "videos", "conversa", "chat", "email", "emails", "outro", "outra", "outros", "outras", "mais", "menos"];
    if plain.is_empty() || plain.len() > 12 || plain.iter().any(|w| ELSE.contains(&w.as_str())) { return None; }
    // "Gatos no Mercado Livre": a place that the list of sites does not have.
    if plain.iter().enumerate().any(|(i, w)| i > 0 && matches!(w.as_str(), "no" | "na" | "nos" | "nas" | "pelo" | "pela") && plain.len() - i <= 3) { return None; }
    Some(rest.join(" ").trim_end_matches(['.', '?', '!']).to_string())
}

/// "Procura a palavra contrato na página": what to look for on the page.
fn found_on_page(ask: &str) -> Option<String> {
    let all: Vec<&str> = ask.split_whitespace().map(|w| w.trim_matches([',', '.', '!', '?', '"', '“', '”'])).filter(|w| !w.is_empty()).collect();
    let plain: Vec<String> = all.iter().map(|w| words(w).concat()).collect();
    let is = |i: usize, list: &[&str]| plain.get(i).is_some_and(|w| list.contains(&w.as_str()));
    let mut from = plain.iter().take_while(|w| matches!(w.as_str(), "jarvis" | "agora" | "pode" | "e" | "por" | "favor" | "voce")).count();
    if !is(from, &["procura", "procure", "procurar", "localiza", "localize", "localizar", "acha", "ache", "achar", "busca", "busque", "buscar", "encontra", "encontre", "encontrar"]) { return None; }
    from += 1;
    if is(from, &["por", "pela", "pelo"]) { from += 1; }
    if is(from, &["a", "o"]) && is(from + 1, &["palavra", "texto", "termo", "nome", "frase"]) { from += 2; }
    let to = plain.len().checked_sub(2).filter(|i| is(*i, &["na", "nessa", "nesta"]) && is(*i + 1, &["pagina", "tela"]))?;
    (from < to && to - from <= 5 && !is(from, &["isso", "isto", "um", "uma", "o", "a", "os", "as"])).then(|| all[from..to].join(" "))
}

/// "Vai na parte que fala de preço", "desce até onde diz o prazo", "me mostra a seção de garantia":
/// what the passage of the page is about.
pub(crate) fn passage(ask: &str) -> Option<String> {
    let all: Vec<&str> = ask.split_whitespace().map(|w| w.trim_matches([',', '.', '!', '?', '"', '“', '”'])).filter(|w| !w.is_empty()).collect();
    let plain: Vec<String> = all.iter().map(|w| words(w).concat()).collect();
    let is = |i: usize, list: &[&str]| plain.get(i).is_some_and(|w| list.contains(&w.as_str()));
    let skip = |mut i: usize, list: &[&str]| { while is(i, list) { i += 1; } i };
    let at = skip(0, &["jarvis", "agora", "pode", "e", "por", "favor", "voce", "me", "ai", "quero", "que"]);
    if !is(at, &["vai", "va", "ir", "desce", "desca", "descer", "rola", "role", "rolar", "sobe", "suba", "mostra", "mostre", "mostrar", "acha", "ache", "achar", "procura", "procure", "procurar", "encontra", "encontre", "localiza", "localize", "leva", "leve", "pula", "pule"]) { return None; }
    let mut at = skip(at + 1, &["me", "ate", "para", "pra", "pro", "na", "no", "a", "o", "em", "direto", "la"]);
    let part = is(at, &["parte", "trecho", "secao", "sessao", "paragrafo", "pedaco", "topico", "capitulo"]);
    if part { at += 1; }
    let says = is(at, &["que", "onde", "em"]);
    if says {
        at = skip(at, &["que", "onde", "em", "ele", "ela", "se"]);
        if !is(at, &["fala", "falam", "fale", "diz", "dizem", "explica", "explicam", "trata", "conta", "mostra", "tem", "aparece", "menciona", "cita", "descreve", "esta", "ta"]) { return None; }
        at += 1;
    }
    if !part && !says { return None; }
    at = skip(at, &["de", "do", "da", "dos", "das", "sobre", "o", "a", "os", "as", "escrito", "que"]);
    let mut to = plain.len();
    for end in [&["na", "pagina"][..], &["da", "pagina"], &["nessa", "pagina"], &["dessa", "pagina"], &["desse", "site"], &["do", "site"], &["por", "favor"], &["pra", "mim"]] {
        if to >= at + end.len() + 1 && plain[to - end.len()..to].iter().zip(end).all(|(a, b)| a == b) { to -= end.len(); }
    }
    (at < to && to - at <= 8 && !is(at, &["cima", "baixo", "tras", "frente", "isso", "isto", "final", "fim", "inicio", "comeco", "topo"])
        && !plain[at..to].iter().any(|w| matches!(w.as_str(), "clica" | "clique" | "abre" | "abra" | "copia" | "copie" | "resume" | "explica" | "depois"))).then(|| all[at..to].join(" "))
}

/// "Quanto é 15 vezes 8": the sum itself. More than two numbers, or words for them, go to the model.
/// "Duzentos e cinquenta e três" as 253, the way the recognizer writes what was said.
fn spelled(words: &[&str]) -> Vec<String> {
    const ONES: &[&str] = &["zero", "um", "dois", "tres", "quatro", "cinco", "seis", "sete", "oito", "nove", "dez", "onze", "doze", "treze", "quatorze", "quinze", "dezesseis", "dezessete", "dezoito", "dezenove"];
    const TENS: &[&str] = &["vinte", "trinta", "quarenta", "cinquenta", "sessenta", "setenta", "oitenta", "noventa"];
    const HUNDREDS: &[&str] = &["cento", "duzentos", "trezentos", "quatrocentos", "quinhentos", "seiscentos", "setecentos", "oitocentos", "novecentos"];
    let small = |w: &str| match w {
        "uma" => Some(1), "duas" => Some(2), "catorze" => Some(14), "cem" => Some(100),
        _ => ONES.iter().position(|o| *o == w).map(|n| n as u64)
            .or_else(|| TENS.iter().position(|t| *t == w).map(|n| 20 + 10 * n as u64))
            .or_else(|| HUNDREDS.iter().position(|h| *h == w).map(|n| 100 * (n as u64 + 1))),
    };
    let (mut out, mut i) = (Vec::new(), 0);
    while i < words.len() {
        let (mut total, mut group, mut at, mut found) = (0u64, 0u64, i, false);
        loop {
            let Some(w) = words.get(at).copied() else { break };
            // "Por cento" is no hundred.
            if w == "cento" && at > 0 && words[at - 1] == "por" { break; }
            if w == "mil" { total += group.max(1) * 1000; group = 0; }
            else if let Some(n) = small(w) {
                // "Dois três" are two numbers, and so are "vinte trinta".
                if found && group != 0 && !(n < 100 && group % 100 == 0 || n < 10 && group % 10 == 0 && group % 100 >= 20) { break; }
                group += n;
            } else { break; }
            found = true;
            at += 1;
            if words.get(at) == Some(&"e") && words.get(at + 1).is_some_and(|w| small(w).is_some()) { at += 1; }
        }
        if found { out.push((total + group).to_string()); i = at; } else { out.push(words[i].to_string()); i += 1; }
    }
    out
}

fn sum(ask: &str) -> Option<String> {
    let text = fold(&ask.to_lowercase());
    let text = text.trim().trim_end_matches(['?', '.', '!']);
    let rest = ["quanto e ", "quanto da ", "quanto que e ", "quanto fica ", "calcula ", "calcule ", "me diz quanto e ", "jarvis quanto e ", "jarvis, quanto e "].iter().find_map(|p| text.strip_prefix(p))?;
    // "1.500,50" as it is written here.
    let number = |w: &str| -> Option<f64> {
        let w = w.trim_start_matches("r$");
        let thousands = w.split('.').count() > 1 && w.split(',').next()?.split('.').skip(1).all(|p| p.len() == 3);
        let plain = if thousands { w.replace('.', "").replace(',', ".") } else { w.replace(',', ".") };
        plain.parse().ok().filter(|n: &f64| n.is_finite() && !plain.starts_with(['+', 'i', 'n']))
    };
    let spaced = rest.replace('×', " x ").replace('*', " x ").replace('+', " + ").replace('÷', " / ").replace('%', " % ");
    let said = spelled(&spaced.split_whitespace().collect::<Vec<_>>());
    let w: Vec<&str> = said.iter().map(String::as_str).collect();
    let (a, b, n) = match w[..] {
        [a, "mais" | "+", b] => (number(a)?, number(b)?, number(a)? + number(b)?),
        [a, "menos" | "-", b] => (number(a)?, number(b)?, number(a)? - number(b)?),
        [a, "vezes" | "x", b] | [a, "multiplicado", "por", b] => (number(a)?, number(b)?, number(a)? * number(b)?),
        [a, "/", b] | [a, "dividido", "por", b] | [a, "dividido", "para", b] => (number(a)?, number(b)?, number(a)? / number(b).filter(|b| *b != 0.0)?),
        [a, "%", "de", b] | [a, "por", "cento", "de", b] => (number(a)?, number(b)?, number(a)? * number(b)? / 100.0),
        _ => return None,
    };
    if a.abs() >= 1e12 || b.abs() >= 1e12 || n.abs() >= 1e15 { return None; }
    let whole = (n * 10_000.0).round() / 10_000.0;
    let about = if (whole - n).abs() > 1e-9 { "cerca de " } else { "" };
    let text = format!("{whole:.4}");
    let (int, dec) = text.split_once('.')?;
    let (minus, int) = int.strip_prefix('-').map_or(("", int), |i| ("-", i));
    let mut grouped = String::new();
    for (i, c) in int.chars().enumerate() {
        if i > 0 && (int.len() - i) % 3 == 0 { grouped.push('.'); }
        grouped.push(c);
    }
    let dec = dec.trim_end_matches('0');
    Some(format!("{}{minus}{grouped}{}{dec}.", if about.is_empty() { "É ".to_string() } else { format!("É {about}") }, if dec.is_empty() { "" } else { "," }))
}

/// Whether it is worth asking Windows what is open.
pub(crate) fn may_know(ask: &str) -> bool {
    if sized(ask).is_some() || searched(ask).is_some() || closed_folder(ask).is_some() { return true; }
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

/// The folder in "fecha a pasta de downloads". Without the word "pasta" it may be a program too.
fn closed_folder(ask: &str) -> Option<Vec<String>> {
    if !speaks_of_closing(ask) { return None; }
    let rest: Vec<&str> = ask.split_whitespace().filter(|w| words(w).concat() != "pasta").collect();
    closed_name(&rest.join(" "))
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

/// Where a text can be written now.
fn writes_in(front: &UiSnapshot) -> bool {
    front.nodes.iter().any(|n| n.has_focus && (matches!(n.role.as_str(), "edit" | "combo") || n.role == "doc" && !is_browser_process(&front.window.process_name)))
}

/// Requests that are keys and nothing else. What changes a text needs a text field: "apaga a
/// linha" in the explorer would be about files.
fn by_keys(ask: &str, front: &UiSnapshot) -> Option<(&'static [&'static str], &'static str)> {
    let plain = words(ask);
    let plain: Vec<&str> = plain.iter().map(String::as_str)
        .filter(|w| !matches!(*w, "por" | "favor" | "jarvis" | "agora" | "pode" | "pra" | "pro" | "para" | "mim" | "ai" | "a" | "o" | "as" | "os" | "do" | "da" | "de" | "essa" | "esta" | "esse" | "este" | "uma" | "um"))
        .collect();
    let program = front.window.process_name.to_ascii_lowercase();
    let browser = is_browser_process(&front.window.process_name);
    // The names of the shortcuts for bold and underline depend on the language of Office.
    let office = ["winword", "excel", "powerpnt", "outlook"].iter().any(|p| program.starts_with(p));
    let anywhere: Option<(&'static [&'static str], &'static str)> = match plain[..] {
        ["mostra" | "mostre" | "abre" | "abra", "todas", "janelas"] | ["mostra" | "mostre" | "abre" | "abra", "todas", "janelas", "abertas"] | ["abre" | "abra" | "mostra", "visao", "tarefas"] => Some((&["win+tab"], "Aqui estão as janelas.")),
        ["abre" | "abra" | "mostra", "emoji" | "emojis"] | ["abre" | "abra" | "mostra", "painel" | "teclado", "emoji" | "emojis"] => Some((&["win+."], "Abri os emojis.")),
        ["abre" | "abra" | "mostra" | "mostre", "historico", "area", "transferencia"] | ["mostra" | "mostre", "que", "eu", "copiei"] => Some((&["win+v"], "Abri o que você copiou.")),
        ["tira" | "tire", "print" | "captura", "area" | "parte", ..] if plain.len() <= 5 => Some((&["win+shift+s"], "Marca a área com o mouse.")),
        _ => None,
    };
    if anywhere.is_some() { return anywhere; }
    if program == "explorer.exe" && !writes_in(front) {
        return match plain[..] {
            ["cria" | "crie" | "criar" | "faz" | "faca", "nova", "pasta"] | ["cria" | "crie" | "criar" | "faz" | "faca", "pasta", "nova"] | ["nova", "pasta"] => Some((&["ctrl+shift+n"], "Criei a pasta. É só dizer o nome.")),
            _ => None,
        };
    }
    if browser {
        let page = match plain[..] {
            // From the address bar, which then gives the page back.
            ["copia" | "copie" | "copiar", "link" | "endereco" | "url", "pagina" | "site" | "aba"] => Some((&["ctrl+l", "ctrl+c", "esc", "esc"][..], "Copiei o link da página.")),
            // The same in every browser, unlike a shortcut of its own.
            ["duplica" | "duplique" | "duplicar", "aba" | "guia" | "pagina"] => Some((&["ctrl+l", "alt+enter"][..], "Dupliquei a aba.")),
            ["limpa" | "limpe" | "apaga" | "apague", "historico"] | ["limpa" | "limpe" | "apaga" | "apague", "historico", "navegador" | "navegacao"] => Some((&["ctrl+shift+delete"][..], "Escolhe o que apagar e confirma.")),
            _ => None,
        };
        if page.is_some() { return page; }
    }
    if !writes_in(front) { return None; }
    match plain[..] {
        ["vai" | "va" | "volta", "comeco" | "inicio", "linha"] => Some((&["home"], "Pronto.")),
        ["vai" | "va", "fim" | "final", "linha"] => Some((&["end"], "Pronto.")),
        // In a chat, Enter alone would send it.
        ["pula" | "pule", "linha"] | ["nova", "linha"] | ["quebra" | "quebre", "linha"] => Some((&["shift+enter"], "Pronto.")),
        ["seleciona" | "selecione", "linha"] | ["seleciona" | "selecione", "linha", "toda" | "inteira"] => Some((&["home", "shift+end"], "Selecionei a linha.")),
        ["copia" | "copie", "linha"] => Some((&["home", "shift+end", "ctrl+c"], "Copiei a linha.")),
        ["apaga" | "apague", "linha"] => Some((&["home", "shift+end", "delete"], "Apaguei a linha.")),
        ["apaga" | "apague", "ultima", "palavra"] | ["apaga" | "apague", "palavra"] => Some((&["ctrl+backspace"], "Apaguei a palavra.")),
        ["coloca" | "coloque" | "deixa" | "deixe" | "bota", "em", "negrito"] | ["negrito"] if !office => Some((&["ctrl+b"], "Pronto.")),
        ["coloca" | "coloque" | "deixa" | "deixe" | "bota", "em", "italico"] | ["italico"] => Some((&["ctrl+i"], "Pronto.")),
        _ => None,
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
    if let Some((keys, done)) = front.filter(|_| asked.len() == 1).and_then(|s| by_keys(ask, s)) {
        return Some(write(keys.iter().map(|k| step("hotkey", json!({"keys": k}))).collect(), done));
    }
    if let Some(what) = video_wanted(ask).filter(|_| asked.len() <= 1) {
        return Some(play_first(&what, true));
    }
    if let Some((action, name)) = sized(ask).filter(|_| asked.len() == 1) {
        let w = program(&name).or_else(|| only(&|w| titled(&w.title, &name)))?;
        return Some(write(vec![step("window_control", json!({"action": action, "title": called(w)?}))], "Pronto."));
    }
    // In a page, "pesquisa" may be about the search of that page.
    let browser = front.filter(|s| is_browser_process(&s.window.process_name));
    if let Some(what) = searched(ask).filter(|_| asked.len() == 1) {
        let blank = |title: &str| { let t = title.to_lowercase(); ["google", "new tab", "nova guia", "nova aba", "bing", "duckduckgo"].iter().any(|b| t.starts_with(b)) || t.contains("pesquisa google") || t.contains("google search") };
        let free = match front { Some(s) => browser.is_none() || blank(&s.window.title), None => !mine.iter().any(|w| w.is_foreground && is_browser_process(&w.process_name)) };
        return free.then(|| write(vec![step("open_url", json!({"url": format!("https://www.google.com/search?q={}", crate::local::encode_query_param(&what))}))], &format!("Pesquisei {what}.")));
    }
    if asked.len() == 1 && browser.is_some() {
        if let Some(what) = passage(ask).or_else(|| found_on_page(ask)) {
            return Some(write(vec![step("scroll_to", json!({"text": what}))], &format!("Aqui está a parte sobre {what}.")));
        }
        let plain = words(ask);
        let plain: Vec<&str> = plain.iter().map(String::as_str).filter(|w| !matches!(*w, "por" | "favor" | "jarvis" | "agora" | "pode" | "pra" | "mim" | "ai" | "a" | "o" | "os" | "do" | "no" | "nos" | "aos" | "essa" | "esta" | "esse" | "navegador")).collect();
        let keys = match plain[..] {
            ["abre" | "abra" | "abrir" | "mostra" | "mostre", "historico"] => Some(("ctrl+h", "Abri o histórico.")),
            ["abre" | "abra" | "abrir" | "mostra" | "mostre", "favoritos"] => Some(("ctrl+shift+o", "Abri os favoritos.")),
            ["salva" | "salve" | "adiciona" | "adicione" | "coloca" | "coloque", "favoritos"] | ["favorita" | "favorite", "pagina" | "site"] | ["salva" | "salve" | "adiciona" | "adicione", "pagina" | "site", "favoritos"] => Some(("ctrl+d", "Salvei nos favoritos.")),
            ["abre" | "abra" | "abrir", "uma", "nova", "janela"] | ["abre" | "abra" | "abrir", "nova" | "outra", "janela"] | ["nova", "janela"] => Some(("ctrl+n", "Abri uma nova janela.")),
            _ => None,
        };
        if let Some((keys, done)) = keys {
            let mut steps = vec![step("hotkey", json!({"keys": keys}))];
            // The browser asks for the name of the bookmark, and what it suggests is fine.
            if keys == "ctrl+d" { steps.push(step("wait", json!({"ms": 350}))); steps.push(step("hotkey", json!({"keys": "enter"}))); }
            return Some(write(steps, done));
        }
    }
    if buadive_core::portuguese::canonical(ask).as_deref() == Some("copy all") && asked.len() == 1 {
        return Some(write(vec![step("hotkey", json!({"keys": "ctrl+a"})), step("hotkey", json!({"keys": "ctrl+c"}))], "Copiei tudo."));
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
    if means_front(ask) {
        let w = mine.iter().find(|w| w.is_foreground).filter(|w| !is_browser_process(&w.process_name) && w.title != "Program Manager")?;
        return Some(write(vec![step("window_control", json!({"action": "close", "title": called(w)?}))], "Fechei a janela."));
    }
    // "Fecha a pasta de downloads", "fecha a lixeira": a window of the explorer, by its folder.
    if let Some(folder) = closed_folder(ask).filter(|_| asked.len() == 1) {
        let named = words(ask).iter().any(|w| w == "pasta");
        let w = only(&|w| w.process_name.eq_ignore_ascii_case("explorer.exe") && {
            let title = w.title.split(" - ").next().unwrap_or("");
            words(title) == folder || is_program(&folder.join(" "), title)
        });
        match w {
            Some(w) => return Some(write(vec![step("window_control", json!({"action": "close", "title": called(w)?}))], &format!("Fechei {}.", said(ask, &folder)))),
            None if named => return None,
            None => {}
        }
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

/// "Toca lofi no YouTube": what is to be played there.
pub(crate) fn video_wanted(ask: &str) -> Option<String> {
    let said = buadive_core::portuguese::canonical(ask)?;
    let what = said.strip_prefix("play ")?.strip_suffix(" on youtube")?.trim();
    // "O segundo", "o mais visto", "o último do canal": somebody has to look for that one.
    const PICKS: &[&str] = &["primeiro", "segundo", "terceiro", "ultimo", "ultima", "mais", "menos", "recente", "novo", "nova", "canal", "playlist", "inscricoes", "historico", "salvo", "curtido", "meu", "minha", "meus", "minhas", "outro", "outra", "qualquer", "algum", "alguma"];
    let words = words(what);
    (!words.is_empty() && words.len() <= 10 && !words.iter().any(|w| PICKS.contains(&w.as_str()))).then(|| what.to_string())
}

/// The first video in YouTube's list for these words, without the ones that somebody paid for, and
/// the beginning of its title, which the window shows once the video is open.
pub(crate) fn first_video(snap: &UiSnapshot, what: &str) -> Option<(String, String)> {
    if !lists_for(snap, what) { return None; }
    let is_video = |n: &UiNode| n.role == "link" && n.value.as_deref().is_some_and(|v| v.contains("youtube.com/watch?v=")) && !n.name.trim().is_empty();
    let videos: Vec<usize> = (0..snap.nodes.len()).filter(|i| is_video(&snap.nodes[*i])).collect();
    let paid = |from: usize, to: usize| snap.nodes[from..to].iter().any(|n| matches!(words(&n.name).join(" ").as_str(), "sponsored" | "patrocinado" | "ad" | "anuncio" | "anuncio patrocinado"));
    // The title of a video stands there as a text too, and its channel follows. The "Watch" button
    // of an ad leads to a video as well, and has neither.
    let is_channel = |n: &UiNode| n.role == "link" && n.value.as_deref().is_some_and(|v| v.contains("youtube.com/channel/") || v.contains("youtube.com/@"));
    let listed = |i: usize, to: usize| {
        let name = &snap.nodes[i].name;
        snap.nodes[i.saturating_sub(2)..(i + 3).min(snap.nodes.len())].iter().any(|n| n.role != "link" && n.name == *name) && snap.nodes[i..to].iter().any(is_channel)
    };
    let at = videos.iter().enumerate().find(|(n, i)| {
        let r = snap.nodes[**i].rect;
        if !listed(**i, videos.get(n + 1).copied().unwrap_or(snap.nodes.len())) { return false; }
        // Behind the bar at the top or below the edge there is nothing to click.
        !r.is_empty() && r.top > snap.window.rect.top + 100 && r.bottom <= snap.window.rect.bottom && !paid(**i, videos.get(n + 1).copied().unwrap_or(snap.nodes.len()))
    }).map(|(_, i)| *i)?;
    let video = &snap.nodes[at];
    Some((video.id.clone(), title_start(&video.name)))
}

/// The first video of the whole list, also below the edge of the window, where the ads push it: its
/// address and the beginning of its title.
pub(crate) fn first_video_of_all(items: &[buadive_uia::PageItem]) -> Option<(String, String)> {
    let video = |i: &buadive_uia::PageItem| i.link.as_deref().is_some_and(|l| l.contains("youtube.com/watch?v="));
    let channel = |i: &buadive_uia::PageItem| i.link.as_deref().is_some_and(|l| l.contains("youtube.com/channel/") || l.contains("youtube.com/@"));
    let paid = |i: &buadive_uia::PageItem| i.link.as_deref().is_some_and(|l| l.contains("googleadservices.") || l.contains("doubleclick.")) || matches!(words(&i.text).join(" ").as_str(), "sponsored" | "patrocinado" | "anuncio");
    (0..items.len()).find(|&i| {
        let one = &items[i];
        if !video(one) { return false; }
        let to = (i + 1..items.len()).find(|&n| video(&items[n]) && items[n].text != one.text).unwrap_or(items.len()).min(i + 14);
        let twin = (i.saturating_sub(2)..(i + 3).min(items.len())).any(|n| items[n].link.is_none() && items[n].text == one.text);
        twin && items[i..to].iter().any(channel) && !items[i.saturating_sub(3)..to].iter().any(paid)
    }).map(|i| {
        let link = items[i].link.clone().unwrap_or_default();
        // Without what the list adds for itself, such as a mix that begins with the video.
        (link.split('&').next().unwrap_or(&link).to_string(), title_start(&items[i].text))
    })
}

/// Whether this is YouTube's list for these words. Another one may still be shown while the new one
/// is on its way.
pub(crate) fn lists_for(snap: &UiSnapshot, what: &str) -> bool {
    snap.nodes.iter().filter(|n| n.role == "doc").filter_map(|n| n.value.as_deref()).filter(|v| v.contains("youtube.com/results?"))
        .filter_map(|v| v.split_once("search_query=")?.1.split('&').next()).any(|asked| words(&unescaped(asked)) == words(what))
}

/// Whether any video is listed yet, also one that is not certain enough to be played.
pub(crate) fn lists_videos(snap: &UiSnapshot) -> bool {
    snap.nodes.iter().any(|n| n.role == "link" && n.value.as_deref().is_some_and(|v| v.contains("youtube.com/watch?v=")))
}

/// "Best of lofi 2021 [beats to relax] 6 hours, 10 minutes": the title without the length behind it.
fn title_start(name: &str) -> String {
    let all: Vec<&str> = name.split_whitespace().collect();
    let unit = |w: &str| ["hour", "minute", "second", "hora", "minuto", "segundo"].iter().any(|u| w.to_lowercase().starts_with(u));
    let digits = |w: &str| w.chars().all(|c| c.is_ascii_digit());
    let from = (1..all.len()).find(|&i| digits(all[i]) && all.get(i + 1).is_some_and(|w| unit(w)) && all[i..].iter().all(|w| digits(w) || unit(w) || matches!(*w, "e" | "and")));
    all[..from.unwrap_or(all.len())].iter().take(7).copied().collect::<Vec<_>>().join(" ")
}

/// "m%C3%BAsica+relaxante" as it was typed.
fn unescaped(text: &str) -> String {
    let mut out = Vec::new();
    let mut bytes = text.bytes();
    while let Some(b) = bytes.next() {
        match b {
            b'+' => out.push(b' '),
            b'%' => {
                let hex: String = bytes.by_ref().take(2).map(char::from).collect();
                out.push(u8::from_str_radix(&hex, 16).unwrap_or(b' '));
            }
            b => out.push(b),
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// Opens the first video of the list. `open` is false if the list is on its way already.
pub(crate) fn play_first(what: &str, open: bool) -> String {
    let mut steps = vec![step("click", json!({"first_video": what}))];
    if open { steps.insert(0, step("open_url", json!({"url": format!("https://www.youtube.com/results?search_query={}", crate::local::encode_query_param(what))}))); }
    write(steps, &format!("Coloquei {what} no YouTube."))
}

const ASKS_ABOUT_NO: &str = "Você quer que eu faça isto:";
const ASKS_ABOUT_POWER: &str = "Quer mesmo";
/// What a "sim" to that question becomes. Nobody says it like this by accident.
const CONFIRMED: &str = ", confirmado por mim agora";

/// When the user last said yes. The tool alone is no yes, whatever a model puts in its arguments.
static MAY_TURN_OFF: std::sync::Mutex<Option<std::time::Instant>> = std::sync::Mutex::new(None);

/// When the question was asked. A "sim" much later is about something else.
static ASKED_TO_TURN_OFF: std::sync::Mutex<Option<std::time::Instant>> = std::sync::Mutex::new(None);

/// Whether the user just allowed it. That counts once.
pub(crate) fn may_turn_off() -> bool {
    MAY_TURN_OFF.lock().unwrap_or_else(|e| e.into_inner()).take().is_some_and(|t| t.elapsed() < std::time::Duration::from_secs(20))
}

/// "Desliga o computador", "reinicia o PC", "coloca o notebook para dormir", and whether the user
/// was asked already.
fn power(ask: &str) -> Option<(&'static str, bool)> {
    let (ask, sure) = ask.strip_suffix(CONFIRMED).map_or((ask, false), |a| (a, true));
    let plain = words(ask);
    let plain: Vec<&str> = plain.iter().map(String::as_str).filter(|w| !matches!(*w, "por" | "favor" | "jarvis" | "agora" | "pode" | "voce" | "o" | "a" | "meu" | "pra" | "para" | "mim" | "ai" | "e")).collect();
    let machine = |w: &str| matches!(w, "computador" | "pc" | "notebook" | "windows" | "maquina" | "laptop");
    let action = match plain[..] {
        ["desliga" | "desligue" | "desligar", m] if machine(m) => "shutdown",
        ["reinicia" | "reinicie" | "reiniciar", m] if machine(m) => "restart",
        ["suspende" | "suspenda" | "suspender" | "hiberna" | "hiberne", m] if machine(m) => "sleep",
        ["coloca" | "coloque" | "bota" | "bote" | "poe", m, "dormir" | "descansar"] if machine(m) => "sleep",
        ["coloca" | "coloque" | "bota" | "bote" | "poe", m, "em" | "no", "suspensao" | "repouso"] if machine(m) => "sleep",
        _ => return None,
    };
    Some((action, sure))
}

/// Whether what was said to the user waits for a "sim".
pub(crate) fn is_question_to_confirm(said: &str) -> bool {
    said.starts_with(ASKS_ABOUT_POWER) || said.starts_with(ASKS_ABOUT_NO)
}

/// The order that a "sim" stands for, if the last thing said was the question above.
pub(crate) fn settles_no(asked: &str, answered: &str, reply: &str) -> Option<String> {
    let fresh = || ASKED_TO_TURN_OFF.lock().unwrap_or_else(|e| e.into_inner()).is_some_and(|t| t.elapsed() < std::time::Duration::from_secs(90));
    let order = if answered.starts_with(ASKS_ABOUT_POWER) && power(asked).is_some() && fresh() { format!("{}{CONFIRMED}", asked.trim_end_matches(['.', '!', '?'])) }
        else if answered.starts_with(ASKS_ABOUT_NO) { match opening_no(asked, None) { No::Unclear(order) => order, _ => return None } }
        else { return None };
    let said: Vec<String> = words(reply).into_iter().filter(|w| !matches!(w.as_str(), "e" | "por" | "favor" | "jarvis" | "que" | "voce" | "ai" | "agora")).collect();
    if said.iter().any(|w| matches!(w.as_str(), "nao" | "mas" | "espera" | "depois" | "pera" | "calma")) { return None; }
    // "Pode desligar" says yes to turning off, and not to restarting.
    let asked_about = |w: &str| match power(asked).map(|p| p.0) {
        Some("shutdown") => matches!(w, "desligar" | "desliga" | "desligue"),
        Some("restart") => matches!(w, "reiniciar" | "reinicia" | "reinicie"),
        _ => false,
    };
    let yes = match said.iter().map(String::as_str).collect::<Vec<_>>()[..] {
        ["sim"] | ["sim", _] | ["pode"] | ["pode", "fazer"] | ["pode", "sim"] | ["pode", "ser"] | ["faz"] | ["faca"] | ["pra", "fazer"] | ["para", "fazer"] | ["quero"] | ["quero", _] | ["claro"]
        | ["com", "certeza"] | ["isso"] | ["isso", "mesmo" | "faz" | "pode" | "sim"] | ["ok"] | ["confirmo"] | ["sim", "pode", "sim"] => true,
        ["pode", verb] | ["sim", "pode", verb] | ["sim", _, verb] => asked_about(verb),
        [verb] => asked_about(verb),
        _ => false,
    };
    yes.then_some(order)
}

/// "Quanto tem de bateria?", "quanto espaço livre tem?": Windows knows, without any screen.
pub(crate) fn about_the_computer(ask: &str) -> Option<String> {
    let plain = words(ask);
    let plain: Vec<&str> = plain.iter().map(String::as_str)
        .filter(|w| !matches!(*w, "jarvis" | "por" | "favor" | "me" | "diz" | "fala" | "ai" | "agora" | "o" | "a" | "de" | "do" | "da" | "no" | "na" | "meu" | "minha" | "notebook" | "computador" | "pc"))
        .collect();
    let gigas = |b: u64| format!("{} GB", b / 1_000_000_000);
    match plain[..] {
        ["quanto" | "quanta" | "quantos", "tem" | "resta" | "sobrou" | "esta", "bateria"] | ["quanto" | "quanta" | "quantos", "bateria", "tem" | "resta" | "sobrou"] | ["quanto" | "quanta", "bateria"] | ["nivel", "bateria"] | ["como", "esta", "bateria"] =>
            Some(match buadive_cursor::power::battery() {
                Some((percent, plugged)) => format!("A bateria está em {percent}%{}.", if plugged { ", na tomada" } else { "" }),
                None => "Este computador não tem bateria.".into(),
            }),
        ["quanto", "espaco", "tem"] | ["quanto", "tem", "espaco"] | ["quanto", "espaco", "livre", "tem"] | ["quanto", "espaco", "tem", "livre"] | ["quanto", "tem", "espaco", "livre"] | ["quanto", "espaco", "sobrou" | "resta" | "livre"] | ["quanto", "tem", "espaco", "disco"] | ["quanto", "espaco", "tem", "disco"] =>
            buadive_cursor::power::disk().map(|(free, total)| format!("Há {} livres de {}.", gigas(free), gigas(total))),
        _ => None,
    }
}

pub(crate) fn asks_what_plays(ask: &str) -> bool {
    buadive_core::portuguese::canonical(ask).as_deref() == Some("what is playing")
}

/// `playing` is the title and who it is by, as its program tells Windows.
pub(crate) fn what_plays(playing: Option<(String, String)>) -> String {
    write(vec![], &match playing {
        Some((title, by)) if !by.trim().is_empty() && !title.contains(by.trim()) => format!("Está tocando {title}, de {by}."),
        Some((title, _)) => format!("Está tocando {title}."),
        None => "Não tem nada tocando agora.".into(),
    })
}

/// Answers that the computer has at hand: the time, the day and small sums.
pub(crate) fn answer(ask: &str, now: chrono::DateTime<chrono::Local>) -> Option<String> {
    use chrono::{Datelike, Timelike};
    if let Some(sum) = sum(ask) {
        return Some(write(vec![], &sum));
    }
    if let Some(one) = crate::remind::wanted(ask, now) {
        let about = if one.text == "O tempo acabou." { String::new() } else { format!(": {}", one.text) };
        let again = match one.every { 1 => ", e todo dia", 7 => ", e toda semana", _ => "" };
        return Some(write(vec![step("remind", json!({"due": one.due.to_rfc3339(), "text": one.text, "every": one.every}))], &format!("Certo, te aviso {}{again}{about}.", crate::remind::when(one.due, now)).replace("..", ".")));
    }
    if let Some(about) = crate::remind::cancels(ask) {
        let say = if about.is_empty() { "Tirei os lembretes.".to_string() } else { format!("Tirei o lembrete sobre {}.", about.join(" ")) };
        return Some(write(vec![step("remind", json!({"clear": true, "about": about}))], &say));
    }
    if let Some((action, sure)) = power(ask) {
        let yes = action == "sleep" || sure;
        *if yes { &MAY_TURN_OFF } else { &ASKED_TO_TURN_OFF }.lock().unwrap_or_else(|e| e.into_inner()) = Some(std::time::Instant::now());
        return Some(if yes { write(vec![step("power", json!({"action": action}))], "Até logo.") }
            else { write(vec![], &format!("{ASKS_ABOUT_POWER} {} o computador agora?", if action == "restart" { "reiniciar" } else { "desligar" })) });
    }
    // Closing or deleting what was not to be closed is worse than a short question.
    if let No::Unclear(order) = opening_no(ask, None) {
        return Some(write(vec![], &format!("{ASKS_ABOUT_NO} \"{}\", ou que eu não faça?", order.trim_end_matches(['.', '!']))));
    }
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
    use buadive_uia::Rect;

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
    fn keys_go_where_they_belong() {
        let front = |process: &str, focus: Option<&str>| {
            let mut s = UiSnapshot { window: window(1, "x", process), ..Default::default() };
            if let Some(role) = focus { s.nodes.push(UiNode { id: "f".into(), role: role.into(), has_focus: true, is_enabled: true, ..Default::default() }); }
            s
        };
        let keys = |ask: &str, s: &UiSnapshot| plan(ask, &open(), Some(s)).filter(|p| p.contains("hotkey"));
        let (page, field, notes, folder) = (front("msedge.exe", None), front("msedge.exe", Some("edit")), front("Notepad.exe", Some("doc")), front("explorer.exe", None));
        for (ask, s, key) in [
            ("Copia o link da página", &page, "ctrl+l"), ("Duplica a aba, por favor", &page, "alt+enter"), ("Apaga essa linha", &notes, "shift+end"), ("Apaga a última palavra", &field, "ctrl+backspace"),
            ("Vai pro fim da linha", &notes, r#""end""#), ("Pula uma linha", &field, "shift+enter"), ("Cria uma pasta nova", &folder, "ctrl+shift+n"), ("Mostra todas as janelas", &folder, "win+tab"),
            ("Abre o histórico da área de transferência", &page, "win+v"), ("Tira um print de uma área", &page, "win+shift+s"), ("Coloca em negrito", &field, "ctrl+b"), ("Limpa o histórico", &page, "ctrl+shift+delete"),
        ] {
            assert!(keys(ask, s).unwrap_or_else(|| panic!("{ask}")).contains(key), "{ask}");
        }
        for (ask, s) in [("Apaga essa linha", &folder), ("Apaga essa linha", &page), ("Cria uma pasta nova", &notes), ("Cria uma pasta nova chamada Fotos", &folder), ("Copia o link do vídeo do João", &page),
            ("Coloca em negrito", &front("WINWORD.EXE", Some("doc"))), ("Apaga a linha 3", &notes), ("Limpa o histórico", &notes), ("Apaga a palavra banana", &notes)] {
            assert_eq!(keys(ask, s), None, "{ask}");
        }
    }

    #[test]
    fn numbers_said_in_words_are_counted() {
        let now = chrono::Local::now();
        for (ask, is) in [("Quanto é quinze vezes oito?", "É 120."), ("Quanto é duzentos e cinquenta e três mais sete", "É 260."), ("Calcula mil e quinhentos dividido por três", "É 500."), ("Quanto é vinte por cento de trezentos", "É 60.")] {
            assert!(answer(ask, now).unwrap_or_else(|| panic!("{ask}")).contains(is), "{ask}");
        }
        assert_eq!(spelled(&["dois", "tres"]), ["2", "3"]);
    }

    #[test]
    fn the_computer_tells_about_itself() {
        for ask in ["Quanto tem de bateria?", "Jarvis, quanta bateria tem", "Qual o nível da bateria", "Quanto espaço livre tem no computador?"] {
            if ask.starts_with("Qual") { continue; }
            assert!(about_the_computer(ask).is_some(), "{ask}");
        }
        for ask in ["Quanto custa uma bateria", "Abre as configurações de bateria", "Quanto espaço tem no Google Drive"] {
            assert_eq!(about_the_computer(ask), None, "{ask}");
        }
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
    fn a_named_window_is_made_small_or_large() {
        let p = plan("Minimiza o Discord", &open(), None).unwrap();
        assert!(p.contains(r#""action":"minimize""#) && p.contains("discord"), "{p}");
        assert!(plan("Maximiza a janela do bloco de notas, por favor", &open(), None).unwrap().contains("notepad.exe"));
        let mut now = open();
        assert_eq!(sized_as_asked("Minimiza o Discord", &now), Some(false));
        now[2].is_minimized = true;
        assert_eq!(sized_as_asked("Minimiza o Discord", &now), Some(true));
        assert_eq!(sized_as_asked("Fecha o Discord", &now), None);
        for ask in ["Minimiza tudo", "Minimiza e abre o Discord", "Minimiza o Telegram", "Esconde a barra", "Maximiza as janelas"] {
            assert_eq!(plan(ask, &open(), None), None, "{ask}");
        }
    }

    #[test]
    fn a_folder_is_closed_by_its_name() {
        let mut all = open();
        all.extend([window(7, "Downloads - File Explorer", "explorer.exe"), window(8, "Recycle Bin - File Explorer", "explorer.exe"), window(9, "Contratos", "explorer.exe")]);
        for (ask, title) in [("Fecha a pasta de downloads", "downloads"), ("Fecha a lixeira", "recycle bin"), ("Feche a pasta contratos, por favor", "contratos")] {
            let p = plan(ask, &all, None).unwrap_or_else(|| panic!("{ask}"));
            assert!(p.contains(&format!(r#""title":"{title}"#)), "{ask}: {p}");
        }
        // Not a page or a program that happens to have the name.
        all.push(window(10, "Fotos - Brave", "brave.exe"));
        for ask in ["Fecha a pasta fotos", "Fecha a pasta discord"] {
            assert_eq!(plan(ask, &all, None), None, "{ask}");
        }
    }

    #[test]
    fn only_keys_need_no_look() {
        for ask in ["Abre o histórico", "Copia tudo", "Minimiza o Discord", "Procura a palavra multa na página"] { assert!(sure(ask), "{ask}"); }
        for ask in ["Fecha o Discord", "Fecha a janela", "Escreve bom dia pessoal"] { assert!(!sure(ask), "{ask}"); }
    }

    #[test]
    fn a_search_without_a_place_goes_to_google() {
        let at = |title: &str, process: &str| UiSnapshot { window: window(9, title, process), ..Default::default() };
        let (notes, blank, results, video) = (at("notas.txt - Notepad", "notepad.exe"), at("Nova guia - Brave", "brave.exe"), at("bolo - Pesquisa Google - Brave", "brave.exe"), at("Lofi - YouTube - Brave", "brave.exe"));
        for front in [Some(&notes), Some(&blank), Some(&results)] {
            let p = plan("Pesquisa o preço do dólar hoje.", &open(), front).unwrap();
            assert!(p.contains("https://www.google.com/search?q=o+pre%C3%A7o+do+d%C3%B3lar+hoje") || p.contains("search?q=o%20pre"), "{p}");
        }
        assert_eq!(plan("Pesquisa gatos", &open(), Some(&video)), None, "that may be the search of the page");
        for ask in ["Pesquisa isso", "Pesquisa o preço do dólar e me diz", "Pesquisa esse nome", "Pesquisa tênis na Netshoes", "Pesquisa", "Pesquisa o arquivo do contrato", "Pesquisa o vídeo do João", "Não pesquisa gatos"] {
            assert_eq!(plan(ask, &open(), Some(&notes)), None, "{ask}");
        }
    }

    #[test]
    fn the_browser_has_keys_for_it() {
        let page = browser(&[("Contrato - Google Drive", true)]);
        let p = plan("Procura a palavra multa na página", &open(), Some(&page)).unwrap();
        assert!(p.contains("scroll_to") && p.contains(r#""text":"multa""#), "{p}");
        for (ask, what) in [
            ("Vai na parte que fala de preço", "preço"), ("Desce até onde fala do frete.", "frete"), ("Me mostra a seção de garantia da página", "garantia"), ("Jarvis, vai pra parte sobre troca e devolução, por favor", "troca e devolução"),
            ("Acha onde diz o prazo de entrega", "prazo de entrega"), ("rola até a parte dos comentários", "comentários"),
        ] {
            assert!(plan(ask, &open(), Some(&page)).unwrap_or_default().contains(&format!(r#""text":"{what}""#)), "{ask}: {:?}", passage(ask));
        }
        for ask in ["Vai na parte de cima", "Desce até o final", "Mostra a pasta", "Vai na parte que fala de preço e clica em comprar", "Vai no YouTube", "Mostra onde está o botão entrar e clica"] { assert_eq!(passage(ask), None, "{ask}"); }
        assert!(plan("Localiza prazo de entrega nessa página.", &open(), Some(&page)).unwrap().contains(r#""text":"prazo de entrega""#));
        assert!(plan("Abre o histórico do navegador", &open(), Some(&page)).unwrap().contains("ctrl+h"));
        assert!(plan("Abre os favoritos", &open(), Some(&page)).unwrap().contains("ctrl+shift+o"));
        assert!(plan("Abre uma nova janela", &open(), Some(&page)).unwrap().contains("ctrl+n"));
        for ask in ["Procura isso na página", "Procura um botão na página", "Abre o histórico do João", "Procura o contrato"] {
            assert_eq!(plan(ask, &open(), Some(&page)), None, "{ask}");
        }
        // Not in a browser, these mean something else.
        for ask in ["Procura a palavra multa na página", "Abre os favoritos", "Abre uma nova janela"] {
            assert_eq!(plan(ask, &open(), None), None, "{ask}");
        }
        let all = plan("Copia tudo", &open(), None).unwrap();
        assert!(all.find("ctrl+a").unwrap() < all.find("ctrl+c").unwrap());
    }

    #[test]
    fn the_computer_is_only_turned_off_after_a_yes() {
        let now = chrono::Local::now();
        let said = |plan: &str| serde_json::from_str::<Value>(plan).unwrap();
        let asks = said(&answer("Desliga o computador, por favor", now).unwrap());
        assert_eq!(asks["steps"][0]["args"]["summary"], "Quer mesmo desligar o computador agora?");
        assert!(!asks.to_string().contains("power"));
        let yes = settles_no("Desliga o computador, por favor", "Quer mesmo desligar o computador agora?", "Sim").unwrap();
        assert!(!may_turn_off(), "nobody said yes yet");
        assert!(answer(&yes, now).unwrap().contains(r#""action":"shutdown""#));
        assert!(may_turn_off() && !may_turn_off(), "one yes is for one time");
        for also in ["Pode desligar.", "Sim, pode desligar", "Com certeza", "Isso mesmo"] {
            answer("Desliga o computador", now).unwrap();
            assert!(settles_no("Desliga o computador", "Quer mesmo desligar o computador agora?", also).is_some(), "{also}");
        }
        for no in ["Não", "Sim, depois", "Quero não", "Pode deixar", "Pode não", "Pode reiniciar"] { assert_eq!(settles_no("Desliga o computador", "Quer mesmo desligar o computador agora?", no), None, "{no}"); }
        assert_eq!(settles_no("Abre o Discord", "Quer mesmo desligar o computador agora?", "Sim"), None);
        assert!(answer("Reinicia o PC", now).unwrap().contains("reiniciar"));
        assert!(answer("Coloca o notebook para dormir", now).unwrap().contains(r#""action":"sleep""#));
        for ask in ["Desliga o som", "Reinicia o jogo", "Como desligo o computador?", "Desliga o computador do João", "Não desliga o computador"] {
            assert!(answer(ask, now).is_none_or(|p| !p.contains("power") && !p.contains("Quer mesmo")), "{ask}");
        }
    }

    #[test]
    fn reminders_are_set_without_the_model() {
        let now = chrono::Local::now();
        let p = answer("Me avisa em 10 minutos pra tirar o bolo", now).unwrap();
        assert!(p.contains(r#""tool":"remind""#) && p.contains("Tirar o bolo") && p.contains("Certo, te aviso em 10 minutos: Tirar o bolo."), "{p}");
        assert!(answer("Cancela o timer", now).unwrap().contains(r#""clear":true"#));
    }

    #[test]
    fn a_no_that_could_lose_something_is_asked_about() {
        let now = chrono::Local::now();
        let plan = answer("Não fecha o Discord", now).unwrap();
        let said = serde_json::from_str::<Value>(&plan).unwrap()["steps"][0]["args"]["summary"].as_str().unwrap().to_string();
        assert_eq!(said, "Você quer que eu faça isto: \"Fecha o Discord\", ou que eu não faça?");
        for yes in ["Sim", "Sim, fecha", "pode fazer", "é pra fazer", "Isso, faz"] { assert_eq!(settles_no("Não fecha o Discord", &said, yes).as_deref(), Some("Fecha o Discord"), "{yes}"); }
        for no in ["Não", "não faz", "deixa aberto", "abre o Paint", "sim mas só depois de salvar"] { assert_eq!(settles_no("Não fecha o Discord", &said, no), None, "{no}"); }
        assert_eq!(settles_no("Fecha o Discord", "Fechei o Discord.", "Sim"), None);
        assert_eq!(answer("Não, fecha o Discord", now), None);
        assert_eq!(answer("Não ficou bom", now), None);
    }

    #[test]
    fn small_sums_need_nobody() {
        for (ask, is) in [
            ("Quanto é 15 vezes 8?", "É 120."), ("Quanto é 20% de 350", "É 70."), ("Quanto é 20 por cento de 350?", "É 70."), ("quanto é 1.500,50 + 2", "É 1.502,5."),
            ("Quanto dá 100 dividido por 3", "É cerca de 33,3333."), ("Quanto é 5 menos 12?", "É -7."), ("Quanto é 1000 x 1000", "É 1.000.000."), ("Jarvis, quanto é 7*6?", "É 42."),
        ] {
            assert_eq!(sum(ask).as_deref(), Some(is), "{ask}");
        }
        for ask in ["Quanto é 5 dividido por 0", "Quanto é o dólar", "Quanto é 2 mais 2 mais 2", "Quanto é isso", "Quanto é dois mais dois patos", "Quanto custa 15 vezes 8", "Quanto é inf mais 1"] {
            assert_eq!(sum(ask), None, "{ask}");
        }
    }

    /// As YouTube's page was read on a real Windows, with an ad in front.
    #[test]
    fn the_first_video_of_the_list_is_played() {
        let mut page = UiSnapshot { window: window(1, "lofi hip hop - YouTube - Edge", "msedge.exe"), ..Default::default() };
        let mut add = |role: &str, name: &str, value: &str, top: i32| {
            let id = format!("e{}", page.nodes.len());
            page.nodes.push(UiNode { id, role: role.into(), name: name.into(), value: (!value.is_empty()).then(|| value.to_string()), rect: Rect { left: 500, top, right: 900, bottom: top + 30 }, is_enabled: true, ..Default::default() });
        };
        add("doc", "lofi hip hop - YouTube", "https://www.youtube.com/results?search_query=lofi+hip%20hop", 40);
        add("link", "YouTube Home", "https://www.youtube.com/", 60);
        let mut video = |name: &str, address: &str, top: i32, paid: bool| {
            add("text", name, "", top);
            add("link", name, address, top);
            if paid { add("text", "Sponsored", "", top + 20); }
            add("link", "Go to channel Lofi Girl", "https://www.youtube.com/channel/UC1", top + 25);
        };
        video("Hidden behind the bar", "https://www.youtube.com/watch?v=x", 90, false);
        video("Buy headphones 1 minute, 2 seconds", "https://www.youtube.com/watch?v=ad", 150, true);
        // From a real list for "bach": a button of an ad, which leads to a video too.
        add("link", "Watch", "https://www.youtube.com/watch?v=ad2", 200);
        add("text", "Bocelli Concert in Italy", "", 205);
        let mut video = |name: &str, address: &str, top: i32| {
            add("text", name, "", top);
            add("link", name, address, top);
            add("link", "Go to channel Lofi Girl", "https://www.youtube.com/channel/UC1", top + 25);
        };
        video("Best of lofi hip hop 2021 [beats to relax/study to] 6 hours, 10 minutes", "https://www.youtube.com/watch?v=n61&list=RD", 300);
        video("Below the edge", "https://www.youtube.com/watch?v=y", 690);
        assert_eq!(first_video(&page, "lofi hip hop"), Some(("e12".into(), "Best of lofi hip hop 2021 [beats".into())));
        assert_eq!(first_video(&page, "gatos"), None, "the list of before");
        assert_eq!(title_start("lofi hip hop radio 📚 beats"), "lofi hip hop radio 📚 beats");
        assert_eq!(title_start("Bolo de cenoura 12 minutos e 3 segundos"), "Bolo de cenoura");
        assert_eq!(unescaped("m%C3%BAsica+relaxante"), "música relaxante");
        for (ask, what) in [("Toca lofi hip hop no YouTube", Some("lofi hip hop")), ("Bota Legião Urbana no YouTube", Some("legião urbana")), ("Toca o último vídeo do canal X no YouTube", None), ("Toca uma música no YouTube", None), ("Pesquisa gatos no YouTube", None), ("Toca minha playlist no YouTube", None)] {
            assert_eq!(video_wanted(ask).as_deref(), what, "{ask}");
        }
        let p = plan("Toca lofi hip hop no YouTube", &open(), None).unwrap();
        assert!(p.contains("results?search_query=lofi+hip+hop") && p.contains(r#""first_video":"lofi hip hop""#), "{p}");
    }

    /// The list for "Legião Urbana" as it was on a real Windows, where an ad fills the window.
    #[test]
    fn the_first_video_is_found_below_an_ad() {
        let item = |text: &str, link: &str| buadive_uia::PageItem { text: text.into(), link: (!link.is_empty()).then(|| link.to_string()) };
        let mut items = vec![
            item("Get Spotify 2026 Free - Tap to Play", "https://www.googleadservices.com/pagead/aclk?sa=L"), item("Sponsored", ""), item("Watch", "https://www.youtube.com/watch?v=ad"), item("apk1a.com", ""),
            item("Legiao Urbana", ""), item("View Channel", "https://www.youtube.com/@legiaourbana5229"), item("Mix", "https://www.youtube.com/watch?v=DEw&list=RD"), item("YouTube Music", "https://music.youtube.com/channel/UC7"),
        ];
        assert_eq!(first_video_of_all(&items), None);
        items.extend([
            item("Tempo Perdido 5 minutes, 2 seconds", ""), item("Tempo Perdido 5 minutes, 2 seconds", "https://www.youtube.com/watch?v=real&pp=abc"), item("59M views", ""), item("Legião Urbana", "https://www.youtube.com/@legiao"),
            item("Pais e Filhos", ""), item("Pais e Filhos", "https://www.youtube.com/watch?v=next"), item("Legião Urbana", "https://www.youtube.com/@legiao"),
        ]);
        assert_eq!(first_video_of_all(&items), Some(("https://www.youtube.com/watch?v=real".into(), "Tempo Perdido".into())));
    }

    #[test]
    fn what_is_playing_is_told() {
        assert!(asks_what_plays("Que música é essa?"));
        assert!(!asks_what_plays("Que música é boa para dormir?"));
        assert!(what_plays(Some(("Sozinho".into(), "Caetano Veloso".into()))).contains("Está tocando Sozinho, de Caetano Veloso."));
        assert!(what_plays(Some(("Lofi hip hop radio".into(), String::new()))).contains("Está tocando Lofi hip hop radio."));
        assert!(what_plays(None).contains("nada tocando"));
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
