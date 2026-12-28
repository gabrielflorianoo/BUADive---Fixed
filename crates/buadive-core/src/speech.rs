//! What a spoken Portuguese sentence asks for, part by part, while it is still being said.
//! Also BUA Dive's own names, "stop everything", "close yourself" and requests that destroy something.
use crate::portuguese::{fold, is_fragment, Words, JOINERS, NEXT_STEP};

/// Orders that need the model or the screen, beyond those in [`NEXT_STEP`].
const ORDERS: &[&str] = &[
    "desenha", "desenhe", "pinta", "pinte", "colore", "colora", "responde", "responda", "diz", "diga", "fala", "fale", "calcula", "calcule",
    "conte", "some", "organiza", "organize", "limpa", "limpe", "move", "mova", "renomeia", "renomeie", "instala", "instale", "desinstala",
    "desinstale", "configura", "configure", "liga", "ligue", "desliga", "desligue", "marque", "agenda", "agende", "lembra", "lembre", "verifica",
    "verifique", "confere", "confira", "analisa", "analise", "compara", "compare", "corrige", "corrija", "melhora", "melhore", "muda", "mude",
    "troca", "troque", "adiciona", "adicione", "remove", "remova", "tira", "tire", "insere", "insira", "reescreve", "reescreva", "preenche",
    "preencha", "gira", "gire", "arrasta", "arraste", "joga", "jogue", "testa", "teste", "executa", "execute", "roda", "rode", "compartilha",
    "compartilhe", "encerra", "encerre", "informa", "informe", "descobre", "descubra", "acha", "ache", "encontra", "encontre", "olha", "olhe",
    "ouve", "ouca", "assiste", "assista", "monta", "monte", "gera", "gere", "anota", "anote", "liste", "avisa", "avise", "pergunta", "pergunte",
    "chama", "chame", "publica", "publique", "posta", "poste", "deleta", "delete", "para", "pare", "vai", "va", "ponha", "poe", "bote", "bota",
    "pule", "pula", "aprende", "aprenda", "resolve", "resolva", "termina", "termine", "continua", "continue", "centraliza", "centralize",
    "copia", "copie", "junta", "junte", "separa", "separe", "escolhe", "escolha", "deixa", "deixe", "usa", "use", "foca", "foque", "mostra", "mostre",
];
const QUESTIONS: &[&str] = &[
    "qual", "quais", "quem", "quando", "onde", "como", "quanto", "quantos", "quanta", "quantas", "cade", "sera", "sabe", "por que", "porque",
    "o que", "que horas", "que dia", "voce sabe", "voce consegue", "tem como", "me diz", "me diga", "me fala", "me fale", "me mostra", "me mostre",
    "me explica", "me explique", "me ajuda", "me ajude", "me lembra", "me lembre", "me conta", "me conte", "me avisa", "me avise", "me manda",
    "me mande", "me informa", "me informe", "me da", "me de", "quero que", "eu quero", "eu queria", "queria que", "preciso que", "eu preciso", "gostaria",
];
/// Verbs whose names also are nouns count only at the start of a part, never after "e".
const NOUNS_TOO: &[&str] = &["para", "liga", "agenda", "teste", "some", "roda", "posta", "junta", "copia", "acha", "use", "conta", "marca", "deixa"];

const CLOSE: &[&str] = &["feche", "fecha", "encerre", "encerra", "finalize", "finaliza", "sai", "saia", "mata", "mate", "desliga", "desligue"];
const ERASE: &[&str] = &["apague", "apaga", "delete", "deleta", "exclua", "exclui", "remova", "remove", "limpe", "limpa", "tire", "tira", "esvazie", "esvazia"];
const BUY: &[&str] = &["compre", "compra", "pague", "paga", "finalize", "finaliza", "assine", "assina", "encomende", "encomenda", "pede", "peca"];
const SEND: &[&str] = &[
    "mande", "manda", "envie", "envia", "poste", "posta", "publique", "publica", "responda", "responde", "comente", "comenta", "compartilhe",
    "compartilha", "avise", "avisa", "fale", "fala", "diga", "diz", "chame", "chama", "pergunte", "pergunta",
];

/// One thing that the sentence asks for or tells, in the user's own words.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Part {
    pub text: String,
    /// An order or a question, unlike a story being told.
    pub asks: bool,
}

/// Splits "Qual é a minha música favorita? Ontem eu fui…" or "abra o Paint e desenhe uma flor e
/// pinte ela" into parts. "Bem grande", "no meio" and "não salve" stay with what they describe.
pub fn parts(text: &str) -> Vec<Part> {
    let spoken: Vec<&str> = text.split_whitespace().filter(|w| w.chars().any(char::is_alphanumeric)).collect();
    let words = Words::new(&spoken.join(" "));
    if words.plain.len() != spoken.len() {
        return vec![Part { text: text.trim().into(), asks: asks(text) }];
    }
    let slice = |from: usize, to: usize| words.slice(from, to);
    let mut starts = vec![0];
    let mut skip_to = 0;
    for i in 1..spoken.len() {
        if i < skip_to {
            continue;
        }
        let before = spoken[i - 1];
        let rest = slice(i, words.plain.len());
        let sentence = before.ends_with(['.', '?', '!', '…']);
        let start = if JOINERS.contains(&words.plain[i].as_str()) {
            let next = i + words.plain[i..].iter().take_while(|w| JOINERS.contains(&w.as_str())).count();
            let follows = next < words.plain.len() && {
                let after = slice(next, words.plain.len());
                order(&after) && !NOUNS_TOO.contains(&after.plain[0].as_str()) || question(&after) && (sentence || after.plain[0] == "me")
            };
            // "Depois eu te conto" after a full stop is a sentence of its own.
            follows.then_some(next).or((sentence && !is_fragment(&rest.spoken())).then_some(i))
        } else {
            (sentence && !is_fragment(&rest.spoken()) || before.ends_with(',') && (order(&rest) || question(&rest))).then_some(i)
        };
        // What came before must say something: "Jarvis, abra" is one part.
        if let Some(start) = start.filter(|_| !slice(starts[starts.len() - 1], i).is_filler()) {
            starts.push(start);
            skip_to = start + 1;
        }
    }
    let mut out = Vec::new();
    for (n, &from) in starts.iter().enumerate() {
        // The joiner between two parts belongs to neither.
        let mut to = starts.get(n + 1).copied().unwrap_or(spoken.len());
        while to > from + 1 && JOINERS.contains(&words.plain[to - 1].as_str()) {
            to -= 1;
        }
        let part = slice(from, to);
        if part.is_filler() {
            continue;
        }
        let said = spoken[from..to].join(" ").trim_end_matches(',').to_string();
        out.push(Part { asks: order(&part) || question(&part) || said.ends_with('?'), text: said });
    }
    out
}

/// Parts of an unfinished sentence that can no longer change, because the next one began.
pub fn settled_parts(partial: &str) -> Vec<Part> {
    let mut all = parts(partial);
    all.pop();
    all
}

/// Puts parts back together, with a comma wherever the next one begins.
pub fn join_parts<'a>(parts: impl IntoIterator<Item = &'a str>) -> String {
    parts.into_iter().map(|p| p.trim().trim_end_matches(['.', ','])).filter(|p| !p.is_empty()).collect::<Vec<_>>().join(", ")
}

fn order(words: &Words) -> bool {
    let words = words.clone().trimmed();
    let word = |i: usize| words.plain.get(i).map(String::as_str).unwrap_or_default();
    let first = word(0);
    // "Me" before a verb: "me mostra".
    (NEXT_STEP.contains(&first) && !matches!(first, "me" | "depois" | "ve" | "entre")) || ORDERS.contains(&first)
        || first == "entre" && matches!(word(1), "no" | "na" | "em")
}

fn question(words: &Words) -> bool {
    let words = words.clone().trimmed();
    QUESTIONS.iter().any(|q| words.starts(q).is_some())
}

fn asks(text: &str) -> bool {
    let words = Words::new(text);
    order(&words) || question(&words) || text.trim_end().ends_with('?')
}

/// Something told in Portuguese that asks for nothing, such as what happened yesterday.
pub fn is_story(text: &str) -> bool {
    const COMMON: &[&str] = &["eu", "que", "um", "uma", "na", "no", "da", "do", "minha", "meu", "ela", "ele", "foi", "fui", "era", "estava", "muito", "mas", "com", "para", "e"];
    let words = Words::new(text);
    words.plain.len() >= 6 && words.plain.iter().filter(|w| COMMON.contains(&w.as_str())).count() >= 2
        && parts(text).iter().all(|p| !p.asks) && !crate::portuguese::is_unfinished(text)
}

/// True when both say the same request. Live text loses letters and words, so it may differ a bit.
pub fn same_part(a: &str, b: &str) -> bool {
    let bare = |t: &str| -> Vec<String> { Words::new(t).trimmed().plain };
    let (a, b) = (bare(a), bare(b));
    let common = a.iter().filter(|w| b.iter().any(|o| o == *w || w.len() >= 3 && distance(o, w) <= 1)).count();
    !a.is_empty() && common * 10 >= a.len().max(b.len()) * 7
}

/// The nickname that the user gave, next to "BUA Dive".
pub const NICKNAME: &str = "Jarvis";

/// Ways in which the recognizers write the names.
fn own_name(compact: &str) -> Option<&'static str> {
    const JARVIS: &[&str] = &["jarvis", "jarves", "jarvi", "djarvis", "djarves", "jarviz", "jarvez", "harness", "harvis", "jarvs", "zarvis", "xarvis", "jarwis", "jarlhes", "jarles", "jarlis"];
    const DIVE: &[&str] = &["buadive", "boadive", "buadaive", "boadaive", "bwadive", "buadivi", "boadivi", "buadaivi", "boadaivi", "boadorve", "buadai", "boadai"];
    if JARVIS.contains(&compact) {
        return Some(NICKNAME);
    }
    let near = compact.starts_with('b') && (6..=9).contains(&compact.len()) && (distance(compact, "buadive") <= 1 || distance(compact, "boadive") <= 1 || distance(compact, "boadaive") <= 1);
    // "Boa Dor ve", "Boa Doctor ve": the start and the end are always there.
    let framed = ["boad", "buad", "bwad", "boud"].iter().any(|s| compact.starts_with(s)) && ["ve", "vi", "ive"].iter().any(|e| compact.ends_with(e)) && compact.len() <= 12;
    (DIVE.contains(&compact) || near || framed).then_some("BUA Dive")
}

/// Writes BUA Dive's names the way they are spelled: "Harness, feche o Boa Dor ve".
pub fn fix_names(text: &str) -> String {
    let words: Vec<&str> = text.split_whitespace().collect();
    let mut out: Vec<String> = Vec::with_capacity(words.len());
    let mut i = 0;
    while i < words.len() {
        let hit = (1..=3).rev().filter(|n| i + n <= words.len()).find_map(|n| {
            // A comma or a full stop inside means that these are not one name.
            if words[i..i + n - 1].iter().any(|w| w.ends_with([',', '.', '?', '!'])) {
                return None;
            }
            let compact: String = words[i..i + n].iter().flat_map(|w| w.chars()).filter(|c| c.is_alphanumeric()).collect::<String>().to_lowercase();
            own_name(&fold(&compact)).map(|name| (n, name))
        });
        match hit {
            Some((n, name)) => {
                let last = words[i + n - 1];
                let tail: String = last.chars().rev().take_while(|c| !c.is_alphanumeric()).collect::<Vec<_>>().into_iter().rev().collect();
                out.push(format!("{name}{tail}"));
                i += n;
            }
            None => {
                out.push(words[i].to_string());
                i += 1;
            }
        }
    }
    out.join(" ")
}

fn request(text: &str) -> Words {
    Words::new(&fix_names(text)).trimmed()
}

/// "Para tudo", "pare o que está fazendo": drop the task and everything waiting.
pub fn is_stop_all(text: &str) -> bool {
    let plain = request(text).plain();
    let plain = plain.trim_start_matches("jarvis ").trim_start_matches("bua dive ");
    let rest = ["para", "pare", "parar", "cancela", "cancele", "cancelar", "interrompe", "interrompa", "chega"].iter()
        .find_map(|v| plain.strip_prefix(v).filter(|r| r.is_empty() || r.starts_with(' ')));
    // "Para" alone also begins "para o João", so it needs what follows.
    rest.is_some_and(|r| {
        matches!(r.trim(), "tudo" | "com tudo" | "tudo isso" | "tudo que esta fazendo" | "tudo o que esta fazendo" | "o que esta fazendo" | "o que voce esta fazendo"
            | "tudo que voce esta fazendo" | "tudo o que voce esta fazendo" | "agora" | "de fazer isso" | "imediatamente" | "todas as tarefas" | "a tarefa")
            || r.is_empty() && !plain.starts_with("para") || plain == "pare" || plain == "parar"
    }) || matches!(plain, "stop everything" | "stop all")
}

/// "Feche o BUA Dive", "Jarvis, pode se fechar": the user wants this program to end.
pub fn is_quit(text: &str) -> bool {
    let words = request(text);
    let plain = words.plain();
    let rest = plain.trim_start_matches("jarvis ").trim_start_matches("bua dive ").trim_start_matches("pode ");
    let named = |t: &str| matches!(t.trim(), "bua dive" | "jarvis" | "o bua dive" | "o jarvis" | "do bua dive" | "do jarvis" | "programa bua dive" | "o programa bua dive"
        | "o aplicativo bua dive" | "aplicativo bua dive" | "o app bua dive" | "voce mesmo" | "voce" | "a si mesmo" | "a si mesma" | "voce mesma" | "seu proprio programa" | "o seu programa");
    let verb = CLOSE.iter().chain(&["fechar", "encerrar", "quit", "close", "exit"]).find_map(|v| rest.strip_prefix(v)?.strip_prefix(' '));
    verb.is_some_and(named) || ["se feche", "se fecha", "se fechar", "feche se", "feche-se", "se encerre", "se desligue", "se desliga"].contains(&rest)
}

/// What a request clearly asks to destroy or give away.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Risk {
    Close,
    Erase,
    Buy,
    Send,
}

/// True when the request itself says so, with its verb. A story that mentions it does not count.
pub fn asks_for(text: &str, risk: Risk) -> bool {
    let (verbs, english): (&[&str], &[&str]) = match risk {
        Risk::Close => (CLOSE, &["close", "quit", "exit", "kill", "end"]),
        Risk::Erase => (ERASE, &["delete", "remove", "erase", "clear", "trash"]),
        Risk::Buy => (BUY, &["buy", "purchase", "pay", "order", "checkout", "subscribe"]),
        Risk::Send => (SEND, &["send", "post", "publish", "reply", "message", "tell", "share", "comment"]),
    };
    parts(text).iter().any(|p| {
        let words = Words::new(&p.text).trimmed();
        let first = words.plain.first().map(String::as_str).unwrap_or_default();
        // "Me feche isso", "quero que feche".
        let second = words.plain.iter().take(5).any(|w| verbs.contains(&w.as_str())) && p.asks;
        verbs.contains(&first) || english.contains(&first) || second
    })
}

/// "Feche o Bloco de Notas e não salve" leaves no doubt, so it needs no end of the sentence.
pub fn closes_without_doubt(part: &str) -> bool {
    let words = Words::new(part).trimmed();
    let plain = words.plain();
    let closes = words.plain.first().is_some_and(|w| CLOSE.contains(&w.as_str()));
    closes && ["nao salv", "sem salv", "nao precisa salv", "nao quero salv", "pode salv", "e salv"].iter().any(|s| plain.contains(s))
}

/// Whether the words name this window: its title, its program, or "essa janela".
pub fn names_window(text: &str, title: &str, process: &str) -> bool {
    const ANY: &[&str] = &[
        "janela", "janelas", "tudo", "isso", "isto", "essa", "esse", "esta", "este", "aplicativo", "app", "programa", "aba", "abas", "guia", "ele", "ela",
        "this", "it", "window", "tab", "all", "everything", "that",
    ];
    let words = Words::new(text);
    let process = process.to_lowercase();
    let process = process.trim_end_matches(".exe");
    let aliases: &[&str] = match process {
        "notepad" => &["bloco", "notas", "notepad"],
        "mspaint" => &["paint", "desenho"],
        "explorer" => &["explorador", "pasta", "pastas", "arquivos"],
        "calc" | "calculatorapp" => &["calculadora"],
        "brave" | "chrome" | "msedge" | "firefox" | "opera" | "vivaldi" | "dia" | "arc" => &["navegador", "browser", "internet"],
        "winword" => &["word", "documento"],
        "excel" => &["planilha"],
        "powerpnt" => &["powerpoint", "apresentacao"],
        "windowsterminal" | "cmd" | "powershell" => &["terminal", "prompt", "console"],
        _ => &[],
    };
    let title: Vec<String> = Words::new(title).plain.into_iter().filter(|w| w.chars().count() >= 3).collect();
    words.plain.iter().any(|w| {
        ANY.contains(&w.as_str()) || aliases.contains(&w.as_str())
            || w.chars().count() >= 4 && (process.contains(w.as_str()) || distance(w, process) <= 1 || title.iter().any(|t| t == w || distance(t, w) <= 1 && w.len() > 4))
            || w.chars().count() == 3 && (process == w || title.contains(w))
    })
}

/// Edits between two short words.
fn distance(a: &str, b: &str) -> usize {
    let b: Vec<char> = b.chars().collect();
    let mut row: Vec<usize> = (0..=b.len()).collect();
    for (i, ca) in a.chars().enumerate() {
        let mut diagonal = std::mem::replace(&mut row[0], i + 1);
        for (j, cb) in b.iter().enumerate() {
            let change = diagonal + usize::from(ca != *cb);
            diagonal = row[j + 1];
            row[j + 1] = change.min(row[j] + 1).min(diagonal + 1);
        }
    }
    row[b.len()]
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cut(text: &str) -> Vec<(String, bool)> {
        parts(text).into_iter().map(|p| (p.text, p.asks)).collect()
    }

    fn texts(text: &str) -> Vec<String> {
        parts(text).into_iter().map(|p| p.text).collect()
    }

    #[test]
    fn any_request_is_split_where_the_next_one_begins() {
        assert_eq!(texts("Abra o Paint e desenhe uma flor e pinte ela."), ["Abra o Paint", "desenhe uma flor", "pinte ela."]);
        assert_eq!(texts("Jarvis, abra a Wikipédia e pesquise sobre cachorros"), ["Jarvis, abra a Wikipédia", "pesquise sobre cachorros"]);
        assert_eq!(texts("Desenhe uma flor bem grande, no meio da tela, com pétalas e folhas"), ["Desenhe uma flor bem grande, no meio da tela, com pétalas e folhas"]);
        assert_eq!(texts("Clica na aba do Chrome e depois pesquisa sobre gatos"), ["Clica na aba do Chrome", "pesquisa sobre gatos"]);
        assert_eq!(texts("Feche o bloco de notas e não salve e abre o Discord"), ["Feche o bloco de notas e não salve", "abre o Discord"]);
        assert_eq!(texts("Tire um print. Do cachorro."), ["Tire um print. Do cachorro."]);
        assert_eq!(texts("Liga a luz e a música para o João"), ["Liga a luz e a música para o João"]);
        assert_eq!(texts("Feche o Paint e não salve. Depois eu te conto uma história."), ["Feche o Paint e não salve.", "Depois eu te conto uma história."]);
        // A question, then a story: only the question asks for something.
        assert_eq!(cut("Qual é o meu estilo de música favorito? Ontem eu fui na casa da minha avó. Ela fez um bolo"), [
            ("Qual é o meu estilo de música favorito?".into(), true),
            ("Ontem eu fui na casa da minha avó.".into(), false),
            ("Ela fez um bolo".into(), false),
        ]);
        assert!(is_story("Ontem eu fui na casa da minha avó e ela fez um bolo") && !is_story("open notepad and type hello to my friend"));
        assert!(!is_story("escreva que eu fui na casa da minha avó") && !is_story("não, era a azul"));
        assert!(cut("Hoje eu quase fechei o bloco de notas sem querer").iter().all(|(_, asks)| !asks));
        assert_eq!(texts("pesquise sobre cachorros e me conte o que achou e"), ["pesquise sobre cachorros", "me conte o que achou"]);
        assert_eq!(settled_parts("abra o paint e desenhe uma flor e pinte").len(), 2);
        assert_eq!(settled_parts("abra o paint e desenhe uma flor").len(), 1);
        assert!(settled_parts("desenhe uma flor").is_empty());
        assert!(same_part("desenhe uma flo", "Desenhe uma flor.") && !same_part("desenhe uma flor", "desenhe um gato preto"));
        assert!(!same_part("desenhe uma flor", "desenhe uma flor vermelha bem grande no meio da tela"));
    }

    #[test]
    fn it_knows_its_own_names_however_they_are_heard() {
        assert_eq!(fix_names("Harness, abra o Paint"), "Jarvis, abra o Paint");
        assert_eq!(fix_names("Você pode fechar o Boa Dor ve, por favor?"), "Você pode fechar o BUA Dive, por favor?");
        assert_eq!(fix_names("O BuaDive"), "O BUA Dive");
        assert_eq!(fix_names("feche o boa daive"), "feche o BUA Dive");
        assert_eq!(fix_names("fechar o Boa Doctor ve, por favor"), "fechar o BUA Dive, por favor");
        for same in ["abre o Brave", "boa dose de café", "a boa de verdade", "boa noite", "boa tarde, abre o Discord", "ela é uma boa dica", "Boa ideia, vai"] {
            assert_eq!(fix_names(same), same);
        }
    }

    #[test]
    fn stop_and_quit_are_never_confused_with_other_requests() {
        for text in ["Para tudo", "Jarvis, pare tudo!", "Parar tudo", "pare o que você está fazendo", "Cancela tudo", "Pare.", "para tudo agora", "Cancele"] {
            assert!(is_stop_all(text), "{text}");
        }
        for text in ["Para", "para o João", "para de tocar a música", "cancela a assinatura", "pare o vídeo", "para tudo ficar bonito, pinte"] {
            assert!(!is_stop_all(text), "{text}");
        }
        for text in ["Feche o BUA Dive", "Você pode fechar o Boa Dor ve, por favor?", "fecha o Jarvis", "Harness, pode se fechar", "encerra o programa BUA Dive", "Jarvis, feche você mesmo", "sai do bua dive"] {
            assert!(is_quit(text), "{text}");
        }
        for text in ["feche o Brave", "feche o bloco de notas", "feche a página do BUA Dive no GitHub", "fecha tudo", "abra o BUA Dive"] {
            assert!(!is_quit(text), "{text}");
        }
    }

    #[test]
    fn destroying_something_needs_clear_words() {
        assert!(asks_for("Feche o bloco de notas", Risk::Close) && asks_for("você pode fechar essa janela?", Risk::Close));
        assert!(!asks_for("Hoje eu quase fechei a janela e a porta fecha sozinha", Risk::Close));
        assert!(!asks_for("Escreva a história do bloco de notas", Risk::Close));
        assert!(asks_for("Apague o último parágrafo", Risk::Erase) && !asks_for("Abre o Discord", Risk::Send));
        assert!(asks_for("mande oi para o João", Risk::Send));
        assert!(closes_without_doubt("Feche o bloco de notas e não salve") && closes_without_doubt("fecha o Paint sem salvar"));
        assert!(!closes_without_doubt("Feche o bloco de notas") && !closes_without_doubt("não salve o bloco de notas"));
        assert!(names_window("Feche o bloco de notas", "* Brasil - Bloco de notas", "notepad.exe"));
        assert!(names_window("feche o navegador", "Cão – Wikipédia - Brave", "brave.exe") && names_window("fecha o breve", "Cão - Brave", "brave.exe"));
        // What happened: "fechar o Boa Dor ve" closed Brave.
        assert!(!names_window("Você pode fechar o Boa Dor ve, por favor?", "Cão – Wikipédia, a enciclopédia livre - Brave", "brave.exe"));
        assert!(names_window("feche essa janela", "Qualquer", "x.exe"));
    }
}
