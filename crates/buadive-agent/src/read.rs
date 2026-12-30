//! Reads a page as text, also the part below the edge of the window. For a question about a page
//! the model used to scroll, get a picture, think, and scroll again: five questions and twenty
//! seconds in a real session. All of the text is there at once, and only what has to do with the
//! request is passed on.
use buadive_core::portuguese::fold;
use buadive_core::speech;
use std::collections::HashMap;

/// What goes with a question by itself, and what the model gets when it asks for the page.
pub(crate) const ALONG: usize = 2200;
pub(crate) const ASKED: usize = 6000;
/// For a summary: about 6000 tokens, a page of ten minutes of reading.
pub(crate) const WHOLE: usize = 24_000;

/// "Resume essa página", "do que se trata esse texto", "traduz a página": all of it counts.
pub(crate) fn wants_whole(request: &str) -> bool {
    let words = words(request);
    let is = |all: &[&str]| words.iter().any(|w| all.iter().any(|a| w.starts_with(a)));
    let line = words.join(" ");
    let about_page = is(&["pagina", "site", "texto", "artigo", "materia", "noticia", "conteudo", "aqui", "isso", "isto", "post", "materia", "page", "article", "text", "this"]);
    is(&["resum", "sumari", "summar", "tldr", "sintese", "sintetiz"]) || line.contains("pontos principais") || line.contains("se trata") || line.contains("do que fala") || line.contains("sobre o que e")
        || about_page && (is(&["traduz", "translat", "analis", "critic", "corrig", "revis"]) || is(&["explic", "explain"]) && !line.contains("parte") && !line.contains("trecho"))
}

/// All of the text, one piece a line, without the rows of links around it.
pub(crate) fn without_menus(texts: &[String]) -> String {
    let all = chunks(texts);
    let says: Vec<&String> = all.iter().filter(|c| c.matches(" | ").count() * 25 <= c.chars().count()).collect();
    if says.len() * 4 >= all.len() { says.iter().map(|c| c.as_str()).collect::<Vec<_>>().join("\n") } else { all.join("\n") }
}

/// All of the page without its menus, and evenly less of everything if that is still too much.
pub(crate) fn whole(texts: &[String], most: usize) -> String {
    let all = chunks(texts);
    let size = |all: &[String]| all.iter().map(|c| c.chars().count() + 1).sum::<usize>();
    if size(&all) <= most { return all.join("\n"); }
    let says: Vec<String> = all.iter().filter(|c| c.matches(" | ").count() * 25 <= c.chars().count()).cloned().collect();
    let all = if says.len() * 4 >= all.len() { says } else { all };
    if size(&all) <= most { return all.join("\n"); }
    let step = size(&all) as f64 / most as f64;
    let (mut out, mut due) = (String::new(), 0.0);
    let mut skipped = false;
    for (i, chunk) in all.iter().enumerate() {
        // The beginning tells what it is about and stays whole.
        if i >= 12 && (i as f64) < due { skipped = true; continue; }
        due = due.max(i as f64) + if i < 12 { 0.0 } else { step };
        if out.len() + chunk.len() > most * 5 / 4 || out.chars().count() + chunk.chars().count() > most { break; }
        if skipped { out += "[…] "; skipped = false; }
        out += chunk;
        out.push('\n');
    }
    out
}

/// Which of the texts is the place that the words mean: the heading "Preços" rather than the link
/// with the same name in the menu. `None` if the page does not say anything like it.
pub(crate) fn place(texts: &[String], what: &str) -> Option<usize> {
    let asked = { let t = topic(what); if t.is_empty() { words(what) } else { t } };
    if asked.is_empty() { return None; }
    let split: Vec<Vec<String>> = texts.iter().map(|t| words(t)).collect();
    let has = |i: usize, w: &str| split[i].iter().any(|c| alike(c, w));
    let rare: Vec<f32> = asked.iter().map(|w| {
        let with = (0..split.len()).filter(|i| has(*i, w)).count();
        if with == 0 { 0.0 } else { (1.0 + split.len() as f32 / with as f32).ln() }
    }).collect();
    // More than half of what was asked for has to be there: "projetos irmãos" is not any
    // "projetos". Then somebody has to read it who knows other words for the same.
    let known = rare.iter().filter(|r| **r > 0.0).count();
    if known * 2 <= asked.len() { return None; }
    let exact = words(what).join(" ");
    let near = |i: usize, w: &str| (i.saturating_sub(1)..(i + 4).min(split.len())).any(|j| j != i && has(j, w));
    let score = |i: usize| -> f32 {
        let own: f32 = asked.iter().zip(&rare).map(|(w, r)| if has(i, w) { *r } else if near(i, w) { r * 0.4 } else { 0.0 }).sum();
        if !asked.iter().any(|w| has(i, w)) { return 0.0; }
        // A heading is short and says just this. Something to read follows it, unlike in a menu.
        let heading = if split[i].len() <= asked.len() + 3 { 1.3 } else { 1.0 };
        let follows = if (i..(i + 3).min(texts.len())).any(|j| texts[j].chars().count() >= 80) { 1.4 } else { 1.0 };
        let in_menu = i >= 2 && texts[i - 2..i].iter().all(|t| t.chars().count() < 25);
        let follows = if in_menu { follows * 0.8 } else { follows };
        let whole = if split[i].join(" ").contains(&exact) { 1.3 } else { 1.0 };
        own * heading * follows * whole
    };
    let best = (0..texts.len()).map(|i| (i, score(i))).fold((0, 0.0), |a, b| if b.1 > a.1 { b } else { a });
    (best.1 > 0.0).then_some(best.0)
}

/// The request is about what a page says, unlike "abra o Discord".
pub(crate) fn wants_reading(request: &str) -> bool {
    const ABOUT: &[&str] = &[
        "qual", "quais", "quem", "quanto", "quanta", "quando", "onde", "como", "porque", "pesquis", "procur", "compar", "resum", "expli", "leia", "ler", "descub", "veja", "verifi", "confir",
        "what", "which", "who", "how", "when", "where", "why", "compare", "summar", "explain", "read", "find", "search", "check",
    ];
    let words: Vec<String> = words(request);
    request.contains('?') || words.iter().any(|w| ABOUT.iter().any(|a| w.starts_with(a))) || fold(&request.to_lowercase()).contains("por que")
        || speech::parts(request).iter().any(|p| p.asks && fold(&p.text.to_lowercase()).starts_with("o que"))
}

/// The request is about something that is only in a picture, as far as its words tell.
pub(crate) fn about_a_picture(request: &str) -> bool {
    words(request).iter().any(|w| ["imagem", "imagen", "foto", "print", "screenshot", "captura", "figura", "desenho", "image", "picture", "photo", "meme", "qr", "legenda"].iter().any(|p| w.starts_with(p)))
}

/// The answer depends on how the screen looks: a color, an icon, a place on it, a game, or the
/// question what is there. For everything else the list of elements says it better, and a picture
/// takes the model 0.4 seconds to read, as measured in a real session of 66 questions.
pub(crate) fn needs_eyes(request: &str) -> bool {
    const LOOKS: &[&str] = &[
        "vermelh", "azul", "azuis", "verde", "amarel", "laranja", "rox", "marrom", "cinza", "branc", "preto", "preta", "colorid", "icone", "desenh", "pint", "grafic", "mapa", "layout", "alinh", "emoji", "figur",
        "seta", "circul", "quadrad", "enxerg", "parec", "embaixo", "abaixo", "acima", "canto", "direit", "esquerd", "lado", "meio", "primeir", "segund", "terceir", "ultim", "jog", "xadrez", "miniatur", "thumb", "capa", "rosto",
        "red", "blue", "green", "yellow", "orange", "purple", "white", "black", "icon", "color", "look", "see", "above", "below", "corner", "left", "right", "first", "second", "last", "game", "chess", "map", "chart",
    ];
    // "Vê", "olha", "tela": the request is about what can be seen.
    const SEEN: &[&str] = &["ve", "viu", "ver", "veja", "vendo", "olha", "olhe", "olhar", "tela", "cor", "cores", "screen", "isso", "isto", "esse", "essa", "este", "esta", "aquele", "aquela", "ali", "aqui", "this", "that"];
    about_a_picture(request) || words(request).iter().any(|w| LOOKS.iter().any(|p| w.starts_with(p)) || SEEN.contains(&w.as_str()))
}

/// What Windows read in the picture of the screen and nothing else on the list says, with places.
pub(crate) fn only_in_pictures(lines: &[buadive_cursor::ocr::Line], snap: &buadive_uia::UiSnapshot, most: usize) -> String {
    let known: Vec<String> = snap.nodes.iter().flat_map(|n| [Some(n.name.as_str()), n.value.as_deref()]).flatten()
        .map(|t| words(t).concat()).filter(|t| !t.is_empty()).collect();
    let mut out = String::new();
    for line in lines {
        let text = line.text();
        let bare = words(&text).concat();
        if bare.chars().count() < 2 || known.iter().any(|k| k.contains(&bare) || bare.chars().count() > 8 && k.chars().count() > 5 && bare.contains(k.as_str()) && k.len() * 10 >= bare.len() * 7) {
            continue;
        }
        let (x, y) = line.center();
        let row = format!("\"{}\" @({x},{y})\n", text.replace('"', "'"));
        if out.len() + row.len() > most { break; }
        out += &row;
    }
    out
}

fn words(text: &str) -> Vec<String> {
    fold(&text.to_lowercase()).split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).map(str::to_owned).collect()
}

/// The words that tell what a request is about.
fn topic(text: &str) -> Vec<String> {
    const SMALL: &[&str] = &[
        "que", "com", "para", "por", "favor", "uma", "uns", "dos", "das", "nos", "nas", "mais", "isso", "esse", "essa", "este", "esta", "aqui", "agora", "voce", "pode", "quero", "saber", "qual", "quais",
        "quanto", "quem", "como", "onde", "quando", "sobre", "pesquise", "pesquisa", "procure", "procura", "google", "melhor", "entre", "ele", "ela", "seu", "sua", "meu", "minha", "tem", "sao", "foi",
        "the", "and", "for", "this", "that", "please", "you", "what", "which", "who", "how", "where", "when", "with", "about", "from", "are", "was", "does", "search", "find", "brave", "chrome", "edge",
    ];
    let mut out: Vec<String> = Vec::new();
    for w in words(text) {
        let counts = w.chars().count() >= 3 || w.chars().any(|c| c.is_ascii_digit());
        if counts && !SMALL.contains(&w.as_str()) && !out.contains(&w) { out.push(w); }
    }
    out
}

/// "Preço" and "preços", "benchmark" and "benchmarks", but numbers only as they are.
fn alike(a: &str, b: &str) -> bool {
    if a == b { return true; }
    if a.chars().any(|c| c.is_ascii_digit()) || b.chars().any(|c| c.is_ascii_digit()) { return false; }
    let same = a.chars().zip(b.chars()).take_while(|(a, b)| a == b).count();
    let (short, long) = { let (x, y) = (a.chars().count(), b.chars().count()); (x.min(y), x.max(y)) };
    same >= 4 && same + 1 >= short && long <= same + 4
}

/// Short pieces that stand together on the page, put together until they say something.
fn chunks(texts: &[String]) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let (mut now, mut last) = (String::new(), "");
    for text in texts {
        let text = text.trim();
        // The text inside a link comes a second time, and a heading may too.
        if text.is_empty() || text == last || text.chars().count() >= 12 && now.ends_with(text) {
            continue;
        }
        last = text;
        let apart = now.ends_with(['.', '!', '?', ':', ',']) || now.is_empty();
        if !now.is_empty() { now += if apart { " " } else { " | " }; }
        now += text;
        let n = now.chars().count();
        if n >= 200 || n >= 90 && now.ends_with(['.', '!', '?']) {
            out.push(std::mem::take(&mut now));
        }
    }
    if !now.is_empty() { out.push(now); }
    out
}

/// The parts of a page that have to do with a request, in the order of the page.
pub(crate) fn relevant(texts: &[String], request: &str, title: &str, most: usize) -> String {
    let all = chunks(texts);
    let cut = |t: &str| if t.chars().count() > 700 { t.chars().take(700).collect::<String>() + "…" } else { t.to_string() };
    if all.iter().map(|c| c.chars().count() + 3).sum::<usize>() <= most {
        return all.join("\n");
    }
    let asked = topic(request);
    // The title of a page of results has the words that were searched, often in better spelling.
    let searched: Vec<String> = topic(title).into_iter().filter(|w| !asked.contains(w)).collect();
    let split: Vec<Vec<String>> = all.iter().map(|c| words(c)).collect();
    let has = |chunk: &[String], w: &str| chunk.iter().any(|c| alike(c, w));
    let mut rare: HashMap<&str, f32> = HashMap::new();
    for w in asked.iter().chain(&searched) {
        let with = split.iter().filter(|c| has(c, w)).count();
        rare.insert(w, if with == 0 { 0.0 } else { (1.0 + all.len() as f32 / with as f32).ln() });
    }
    let number = ["quanto", "quanta", "preco", "nota", "indice", "index", "score", "valor", "how much", "how many", "price"].iter().any(|w| fold(&request.to_lowercase()).contains(w));
    let own: Vec<f32> = split.iter().zip(&all).map(|(chunk, text)| {
        let score: f32 = asked.iter().filter(|w| has(chunk, w)).map(|w| rare[w.as_str()]).sum::<f32>() + searched.iter().filter(|w| has(chunk, w)).map(|w| rare[w.as_str()] * 0.5).sum::<f32>();
        // A menu of links has the words too, but says nothing.
        let says = if text.chars().count() < 60 || text.matches(" | ").count() * 25 > text.chars().count() { 0.6 } else { 1.0 };
        score * says * if number && text.chars().any(|c| c.is_ascii_digit()) { 1.25 } else { 1.0 }
    }).collect();
    let mut order: Vec<usize> = if own.iter().all(|s| *s == 0.0) {
        // Another language, perhaps. Then the page from where its text begins.
        let begin = split.iter().position(|c| c.len() >= 14).unwrap_or(0);
        (begin..all.len()).collect()
    } else {
        // What stands beside a good place belongs to it.
        let near = |i: usize| own[i] + 0.35 * (i.checked_sub(1).map_or(0.0, |j| own[j]) + own.get(i + 1).copied().unwrap_or(0.0));
        let best = (0..all.len()).map(near).fold(0.0, f32::max);
        let mut order: Vec<usize> = (0..all.len()).filter(|i| near(*i) > best * 0.12).collect();
        order.sort_by(|a, b| near(*b).total_cmp(&near(*a)).then(a.cmp(b)));
        order
    };
    let (mut used, mut kept) = (0, Vec::new());
    for i in order.drain(..) {
        let n = all[i].chars().count().min(700) + 3;
        if used + n > most {
            if kept.is_empty() { kept.push(i); }
            break;
        }
        used += n;
        kept.push(i);
    }
    kept.sort_unstable();
    let mut out = String::new();
    for (n, i) in kept.iter().enumerate() {
        if n > 0 { out += if kept[n - 1] + 1 == *i { "\n" } else { "\n[…]\n" }; }
        out += &cut(&all[*i]);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn page() -> Vec<String> {
        let mut t: Vec<String> = ["Skip to main content", "Sign in", "Images", "Videos", "Shopping"].map(str::to_owned).to_vec();
        for i in 0..80 { t.push(format!("Result number {i} talks about cooking, gardens and the weather of the coming week in some detail.")); }
        t.push("BenchLeader".into());
        t.push("DeepSeek V4.1 Flash scores 64.8 and Grok 4.7 scores 63.5 in coding for Blender scripts.".into());
        t.push("For 3D scenes most users prefer Grok 4.7, because it sees the picture that it made.".into());
        for i in 0..80 { t.push(format!("Another line {i} that has nothing to do with it at all, only to make the page a long one.")); }
        t
    }

    #[test]
    fn the_place_that_is_meant_is_found() {
        let long = |t: &str| format!("{t} {}", "e isso segue por algumas linhas para que alguém tenha o que ler aqui".repeat(2));
        let texts: Vec<String> = [
            "Início", "Preços", "Contato", "Garantia", &long("Bem-vindo à nossa loja de bicicletas."), "Preços", &long("Cada bicicleta custa a partir de 900 reais."),
            "Garantia e devolução", &long("Você tem trinta dias para devolver."), &long("O frete para o interior de São Paulo é grátis."), "Fale com a gente",
        ].iter().map(|t| t.to_string()).collect();
        assert_eq!(place(&texts, "preço"), Some(5), "the heading and not the menu");
        assert_eq!(place(&texts, "garantia"), Some(7));
        assert_eq!(place(&texts, "frete para o interior"), Some(9));
        assert_eq!(place(&texts, "a devolução"), Some(7));
        assert_eq!(place(&texts, "garantia vitalícia"), None, "half of it is not it");
        assert_eq!(place(&texts, "parcelamento no cartão"), None);
        assert_eq!(place(&[], "preço"), None);
    }

    #[test]
    fn a_summary_gets_all_of_the_page() {
        for ask in ["Resume essa página", "Faz um resumo do site", "Do que se trata esse artigo?", "Quais são os pontos principais?", "Traduz esse texto", "Me explica essa página", "summarize this page"] { assert!(wants_whole(ask), "{ask}"); }
        for ask in ["Qual é o preço?", "Abre o Discord", "Explica a parte do frete dessa página", "Clica em entrar"] { assert!(!wants_whole(ask), "{ask}"); }
        let texts: Vec<String> = (0..400).map(|i| format!("Parágrafo número {i} conta alguma coisa que só ele conta, com mais algumas palavras para ficar longo o bastante e terminar aqui.")).collect();
        let all = whole(&texts, 100_000);
        assert!(all.contains("número 0 ") && all.contains("número 399 "));
        let less = whole(&texts, 10_000);
        assert!(less.chars().count() <= 10_000 && less.contains("número 0 ") && less.contains("número 5 "));
        let last = (0..400).rev().find(|i| less.contains(&format!("número {i} "))).unwrap();
        assert!(last > 340, "the end of the page counts too: {last}");
    }

    #[test]
    fn the_answer_far_down_the_page_is_passed_on() {
        let said = relevant(&page(), "Qual é melhor para 3D, o Grok 4.7 ou o DeepSeek?", "grok 4.7 vs deepseek blender - Google Search", 600);
        assert!(said.contains("3D scenes") && said.contains("64.8") && said.chars().count() <= 640 && !said.contains("number 50"), "{said}");
        assert!(said.find("64.8") < said.find("3D scenes"), "in the order of the page");
    }

    #[test]
    fn a_short_page_is_read_whole_and_another_language_from_its_beginning() {
        let short = ["Título".to_string(), "Só isto.".to_string(), "Só isto.".to_string()];
        assert_eq!(relevant(&short, "o que diz aqui?", "", 500), "Título | Só isto.");
        let said = relevant(&page(), "xadrez medieval", "", 400);
        assert!(said.starts_with("Skip to main content | Sign in") || said.starts_with("Result number"), "{said}");
    }

    #[test]
    fn a_picture_goes_along_if_the_looks_matter() {
        for ask in ["Clica no botão verde", "Abra o primeiro resultado", "O que você está vendo?", "Clica nesse ícone", "Fecha essa janela aí", "Qual a cor do carro?", "Pinta a flor", "Clica na foto dele", "Joga xadrez"] {
            assert!(needs_eyes(ask), "{ask}");
        }
        for ask in ["Cancele a execução 31", "Pesquisa notebook barato no Google", "Volta para o Discord", "Responde oi para o João", "Abra as configurações do repositório", "Feche a aba do YouTube", "Escreva um resumo no bloco de notas"] {
            assert!(!needs_eyes(ask), "{ask}");
        }
    }

    #[test]
    fn only_what_the_list_does_not_say_comes_from_the_picture() {
        use buadive_cursor::ocr::Line;
        let line = |t: &str, y: i32| Line { words: t.split(' ').enumerate().map(|(i, w)| (w.to_string(), (i as i32 * 60, y, i as i32 * 60 + 50, y + 20))).collect() };
        let node = |n: &str| buadive_uia::UiNode { role: "btn".into(), name: n.into(), ..Default::default() };
        let snap = buadive_uia::UiSnapshot { nodes: vec![node("Direct Messages"), node("Start Voice Call")], ..Default::default() };
        let said = only_in_pictures(&[line("Direct Messages", 0), line("my-site-7d07c8d1c.vercel.app", 50), line("Start Voice Cal", 90), line("|", 95), line("Reverb 40%", 120)], &snap, 500);
        assert_eq!(said, "\"my-site-7d07c8d1c.vercel.app\" @(25,60)\n\"Reverb 40%\" @(55,130)\n");
        assert!(about_a_picture("Nessa imagem tem o endereço do site") && !about_a_picture("Abra o Discord"));
    }

    #[test]
    fn only_questions_about_content_read_the_page() {
        for ask in ["Qual que é melhor para 3D?", "Pesquisa quanto é o index do Grok 4.7", "Compare com o DeepSeek", "Resuma essa página", "o que diz esse artigo", "Por que caiu?"] {
            assert!(wants_reading(ask), "{ask}");
        }
        for ask in ["Abra o Discord", "Feche a aba", "Cancele o run 31", "Coloca no Notepad", "Aumenta o volume"] {
            assert!(!wants_reading(ask), "{ask}");
        }
    }
}
