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
    "localiza", "localize", "silencia", "silencie", "esconde", "esconda", "restaura", "restaure", "bloqueia", "bloqueie", "desbloqueia", "desbloqueie", "reinicia", "reinicie",
    "cancela", "cancele", "ativa", "ative", "desativa", "desative", "habilita", "habilite", "desabilita", "desabilite", "reduz", "reduza", "inscreve", "inscreva",
    "arruma", "arrume", "conserta", "conserte", "ajeita", "ajeite", "ajusta", "ordena", "ordene", "filtra", "filtre", "converte", "converta", "edita", "edite", "duplica", "duplique",
    "desfixa", "desfixe", "reproduz", "reproduza", "repete", "repita", "despausa", "despause", "muta", "mute", "desmuta", "desmute", "imprime", "imprima", "reabre", "reabra",
    "recarrega", "recarregue", "confirma", "confirme", "recusa", "recuse", "rejeita", "rejeite", "aprova", "aprove", "desmarca", "desmarque", "expande", "expanda", "recolhe", "recolha",
    "amplia", "amplie", "destaca", "circula", "circule", "multiplica", "multiplique", "agrupa", "agrupe", "exporta", "exporte", "anexa", "anexe", "encaminha", "encaminhe",
    "arquiva", "arquive", "sincroniza", "sincronize", "conecta", "conecte", "desconecta", "desconecte", "cadastra", "cadastre", "investiga", "investigue", "examina", "examine",
    "avalia", "avalie", "revisa", "revise", "formata", "formate", "transcreve", "transcreva", "sublinha", "sublinhe", "alinha", "alinhe", "finaliza", "finalize", "conclui", "conclua",
    "compila", "compile", "recompila", "recompile", "mescla", "mescle", "dispara", "dispare", "reenvia", "reenvie", "desfaz", "desfaca", "refaz", "refaca", "puxa", "puxe", "toque",
    "aplica", "aplique", "carrega", "carregue", "consulta", "consulte", "extrai", "extraia", "identifica", "identifique", "substitui", "substitua", "troque", "envia", "avanca", "avance",
];
/// Also adjectives or names of things: "uma senha forte e segura". An order only as the first word
/// of what was said, never a reason to cut a sentence in two.
const ORDERS_FIRST: &[&str] = &[
    "grava", "grave", "completa", "complete", "aceita", "aceite", "fixa", "fixe", "favorita", "favorite", "solta", "solte", "segura", "segure", "reserva", "reserve", "ajuste", "destaque",
    "marca", "programa", "programe", "soma", "corta", "corte", "clona", "clone", "registra", "registre", "vira", "vire", "segue", "siga", "tenta", "tente", "divide", "divida", "importa",
    "importe", "combina", "combine", "cita", "cite", "loga", "logue", "atende", "atenda", "desenvolve", "desenvolva", "sai", "saia", "pega", "pegue", 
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
const START: &[&str] = &[
    "rode", "rodar", "roda", "execute", "executa", "executar", "inicie", "inicia", "iniciar", "comece", "comeca", "comecar", "dispare", "dispara",
    "disparar", "compile", "compila", "compilar", "recompile", "mescle", "mescla", "mesclar",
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
    let word = |i: usize| words.plain.get(i).map(String::as_str).unwrap_or_default();
    // "E aí", "em seguida".
    let joins = |i: usize| JOINERS.contains(&word(i)) || word(i) == "em" && word(i + 1) == "seguida" || word(i) == "seguida" && i > 0 && word(i - 1) == "em";
    // "E aí você entra no servidor".
    let you = |i: usize| matches!(word(i), "voce" | "tu" | "ce");
    for i in 1..spoken.len() {
        if i < skip_to {
            continue;
        }
        let before = spoken[i - 1];
        let rest = slice(i, words.plain.len());
        let sentence = before.ends_with(['.', '?', '!', '…']);
        let start = if joins(i) {
            let mut next = i;
            while joins(next) { next += 1; }
            // Words to be written are not orders: "escreve que eu saí e você entra depois".
            let told = (starts[starts.len() - 1]..i).any(|k| matches!(word(k), "dizendo" | "falando" | "escreve" | "escreva" | "digita" | "digite" | "manda" | "mande" | "envia" | "envie"));
            if !told && you(next) { next += 1; }
            let follows = next < words.plain.len() && {
                let after = slice(next, words.plain.len());
                order(&after) && !NOUNS_TOO.contains(&after.plain[0].as_str()) || question(&after) && (sentence || after.plain[0] == "me")
            };
            // "Depois eu te conto" after a full stop is a sentence of its own.
            follows.then_some(next).or((sentence && !is_fragment(&rest.spoken())).then_some(i))
        } else {
            // Live speech has no commas: "abre o Discord entra no servidor". Only verbs that hardly
            // follow a name, and never after a word that ties them to what came before.
            let so_far = slice(starts[starts.len() - 1], i);
            let bare = matches!(word(i), "entra" | "procura" | "pesquisa" | "clica" | "escreve" | "digita" | "desenha" | "abre" | "fecha" | "pinta") && i >= 3 && order(&so_far)
                && !matches!(word(i - 1), "o" | "a" | "os" | "as" | "um" | "uma" | "de" | "do" | "da" | "no" | "na" | "em" | "que" | "para" | "pra" | "nao" | "se" | "quando" | "me" | "eu" | "voce" | "ele" | "ela" | "onde" | "como" | "quem" | "minha" | "meu" | "essa" | "esse" | "nova")
                && !(starts[starts.len() - 1]..i).any(|k| matches!(word(k), "dizendo" | "falando" | "escreve" | "escreva" | "digita" | "digite" | "manda" | "mande" | "que" | "quando" | "se" | "como" | "onde" | "quem"));
            (sentence && !is_fragment(&rest.spoken()) || before.ends_with(',') && (order(&rest) || question(&rest)) || bare).then_some(i)
        };
        // "Quando terminar, abre a pasta" is one part: the order waits for the condition.
        let current = slice(starts[starts.len() - 1], i).spoken();
        let start = start.filter(|_| before.ends_with(['.', '?', '!', '…']) || crate::portuguese::condition_at(&current).is_none());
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
        while to > from + 1 && (joins(to - 1) || you(to - 1) && to >= 2 && joins(to - 2)) {
            to -= 1;
        }
        let part = slice(from, to);
        if part.is_filler() {
            continue;
        }
        let said = spoken[from..to].join(" ").trim_end_matches(',').to_string();
        out.push(Part { asks: asks_as(&part, &said), text: said });
    }
    out
}

/// Parts of an unfinished sentence that can no longer change, because the next one began.
pub fn settled_parts(partial: &str) -> Vec<Part> {
    let mut all = parts(partial);
    // "... e depois": the user moved on, so the last part is complete too.
    if !(moves_on(partial) && all.last().is_some_and(|p| p.asks && p.text.split_whitespace().count() >= 2)) {
        all.pop();
    }
    all
}

/// Puts parts back together, with a comma wherever the next one begins.
pub fn join_parts<'a>(parts: impl IntoIterator<Item = &'a str>) -> String {
    parts.into_iter().map(|p| p.trim().trim_end_matches(['.', ','])).filter(|p| !p.is_empty()).collect::<Vec<_>>().join(", ")
}

fn order(words: &Words) -> bool {
    let words = words.clone().trimmed();
    // "Primeiro abre o Discord".
    let skip = usize::from(words.plain.first().is_some_and(|w| w == "primeiro") && words.plain.len() > 1);
    let word = |i: usize| words.plain.get(i + skip).map(String::as_str).unwrap_or_default();
    let first = word(0);
    // "Me abre o Steam", "me manda": the "me" comes first.
    if first == "me" && (NEXT_STEP.contains(&word(1)) && !matches!(word(1), "me" | "depois" | "ve" | "entre") || ORDERS.contains(&word(1))) {
        return true;
    }
    // "Me" before a verb: "me mostra".
    (NEXT_STEP.contains(&first) && !matches!(first, "me" | "depois" | "ve" | "entre")) || ORDERS.contains(&first)
        || first == "entre" && matches!(word(1), "no" | "na" | "em")
}

fn question(words: &Words) -> bool {
    let words = words.clone().trimmed();
    QUESTIONS.iter().any(|q| words.starts(q).is_some())
}

fn asks(text: &str) -> bool {
    asks_as(&Words::new(text), text)
}

/// Whether one part is an order or a question. A whole command that needs no verb, such as "tela
/// cheia" or "volume 50", is one too.
/// Ends in words that only lead to the next request.
fn moves_on(text: &str) -> bool {
    let said: Vec<String> = text.split_whitespace().map(|w| fold(&w.to_lowercase()).trim_matches(|c: char| !c.is_alphanumeric()).to_owned()).filter(|w| !w.is_empty()).collect();
    let said = said.join(" ");
    [" e depois", " e ai", " e em seguida", " e entao", " depois disso", " feito isso"].iter().any(|end| said.ends_with(end))
}

/// "Quero saber o preço do dólar" asks as much as "qual é o preço do dólar".
fn wants_to(words: &Words) -> bool {
    let words = words.clone().trimmed();
    let said = words.plain();
    let said = said.strip_prefix("eu ").unwrap_or(&said);
    ["quero saber", "quero ver", "quero ouvir", "queria saber", "queria ver", "queria ouvir", "gostaria de saber", "gostaria de ver", "preciso saber", "preciso ver"]
        .iter().any(|start| said.strip_prefix(start).is_some_and(|rest| rest.starts_with(' ')))
}

fn asks_as(words: &Words, said: &str) -> bool {
    wants_to(words) || order(words) || question(words) || said.trim_end().ends_with('?')
        || words.clone().trimmed().plain.first().is_some_and(|w| ORDERS_FIRST.contains(&w.as_str()))
        || crate::portuguese::canonical(said).is_some()
}

/// Something told in Portuguese that asks for nothing, such as what happened yesterday.
pub fn is_story(text: &str) -> bool {
    const COMMON: &[&str] = &["eu", "que", "um", "uma", "na", "no", "da", "do", "minha", "meu", "ela", "ele", "foi", "fui", "era", "estava", "muito", "mas", "com", "para", "e"];
    let words = Words::new(text);
    words.plain.len() >= 6 && words.plain.iter().filter(|w| COMMON.contains(&w.as_str())).count() >= 2
        && parts(text).iter().all(|p| !p.asks) && !crate::portuguese::is_unfinished(text) && !is_stop_all(text)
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
    const DIVE: &[&str] = &["buadive", "boadive", "buadaive", "boadaive", "bwadive", "buadivi", "boadivi", "buadaivi", "boadaivi", "boadorve", "buadai", "boadai", "oodive", "oadive", "uodive", "odive"];
    if JARVIS.contains(&compact) {
        return Some(NICKNAME);
    }
    let near = compact.starts_with('b') && (6..=9).contains(&compact.len()) && (distance(compact, "buadive") <= 1 || distance(compact, "boadive") <= 1 || distance(compact, "boadaive") <= 1);
    // "Boa Dor ve", "Boa Doctor ve": the start and the end are always there.
    let framed = ["boad", "buad", "bwad", "boud"].iter().any(|s| compact.starts_with(s)) && ["ve", "vi", "ive"].iter().any(|e| compact.ends_with(e)) && compact.len() <= 12;
    (DIVE.contains(&compact) || near || framed).then_some("BUA Dive")
}

/// "Feche o pente": Paint, as the recognizers write it after a verb that opens or closes.
fn paint_heard(words: &[&str], i: usize) -> bool {
    const HEARD: &[&str] = &["pente", "peinte", "peint", "penti", "painte", "paint", "pythe", "pinte", "paynt"];
    const VERBS: &[&str] = &["abra", "abre", "abrir", "feche", "fecha", "fechar", "minimize", "minimiza", "reabra", "reabre", "mais"];
    let word = |i: usize| fold(&words[i].to_lowercase()).trim_matches(|c: char| !c.is_alphanumeric()).to_owned();
    i >= 2 && HEARD.contains(&word(i).as_str()) && word(i - 1) == "o" && VERBS.contains(&word(i - 2).as_str())
}

/// "Qual é melhor para três de?": 3D, as the recognizers write it. "De" at the end of a sentence
/// looks like one that is not finished, and the program then waited for the rest. "As três de" is.
fn dimensions(words: &[&str], i: usize) -> Option<&'static str> {
    let word = |i: usize| fold(&words[i].to_lowercase()).trim_matches(|c: char| !c.is_alphanumeric()).to_owned();
    let next = words.get(i + 1)?;
    // "Objetos três de e jogos" is about 3D, "modelos três de dezembro" is not.
    const THINGS: &[&str] = &["objeto", "objetos", "modelo", "modelos", "modelagem", "impressao", "impressora", "jogo", "jogos", "animacao", "animacoes", "cena", "cenas", "arte", "desenho", "desenhos", "imagem", "imagens", "em"];
    const MONTHS: &[&str] = &["janeiro", "fevereiro", "marco", "abril", "maio", "junho", "julho", "agosto", "setembro", "outubro", "novembro", "dezembro", "cada"];
    let thing = i > 0 && THINGS.contains(&word(i - 1).as_str()) && words.get(i + 2).is_some_and(|w| { let w = fold(&w.to_lowercase()); !MONTHS.contains(&w.trim_matches(|c: char| !c.is_alphanumeric())) && !w.starts_with(|c: char| c.is_ascii_digit()) });
    let ends = thing || i + 2 == words.len() || next.ends_with(['.', '?', '!', ',']);
    let counted = i > 0 && matches!(word(i - 1).as_str(), "as" | "os" | "essas" | "esses" | "estas" | "estes" | "das" | "dos" | "nas" | "nos" | "outras" | "outros" | "ultimas" | "ultimos" | "umas" | "uns");
    if !ends || counted || !matches!(word(i + 1).as_str(), "de" | "d") || words[i].ends_with(['.', '?', '!', ',']) {
        return None;
    }
    match word(i).as_str() {
        "tres" | "3" => Some("3D"),
        "dois" | "2" => Some("2D"),
        _ => None,
    }
}

/// Names and abbreviations that the Portuguese recognizer writes by their sound. Each was seen in
/// recordings: "u érre éle" becomes "rl" or "rreel", "dráiver" becomes "Doctor ver".
fn heard_as(compact: &str, count: usize, before: &str) -> Option<&'static str> {
    let after = |list: &[&str]| list.contains(&before);
    const HERS: &[&str] = &["a", "essa", "esta", "da", "na", "uma", "aquela", "outra", "minha", "sua", "de"];
    const HIS: &[&str] = &["o", "um", "esse", "este", "do", "no", "meu", "outro", "novo", "seu", "de"];
    Some(match (count, compact) {
        (1, "rreel" | "rrel" | "urreel" | "urrel" | "uerrel" | "urrele" | "uerrele") => "URL",
        (1, "rl") | (2, "orl" | "url") if after(HERS) => "URL",
        (1, "pd" | "pdef" | "pedef" | "pedefe" | "pedeefe") => "PDF",
        (1, "gp" | "gepeu" | "gpeu") if after(HERS) => "GPU",
        (1, "cp" | "cepeu" | "cpeu") if after(HERS) => "CPU",
        (1, "mode" | "modi") if after(HIS) => "mod",
        (1, "cloud" | "claud" | "clod" | "claudi") if after(&["o", "no", "do", "pelo", "ao"]) => "Claude",
        // "Feche a sa aba", "colhe a página para baixo".
        (2, "asa" | "esa") => "essa",
        (3, "colheapagina" | "rolheapagina" | "holeapagina") => "role a página",
        (2, "doctorver" | "drver" | "draiver") => "driver",
        (2, "vescode" | "viscode" | "vecode" | "vessecode" | "vscode") | (1, "vescode" | "viscode") | (3, "vscode" | "veescode") => "VS Code",
        (1 | 2, "depsique" | "dipsique" | "dipsiqu" | "depsiqu" | "dipsic" | "dipsik" | "deepsic" | "deepsique" | "deepseek" | "dipesique" | "depsic" | "dipsick") => "DeepSeek",
        (1..=3, "chatgpt" | "chetgpt" | "chattgpt" | "chetdepet" | "chatdepet" | "chetgepet" | "chatgepet" | "chatgepete" | "chetgepete" | "chatdepete" | "chetdepete" | "chatjpt" | "chatgept" | "chatgpet" | "chetedepet" | "chetegepet" | "chetegepete" | "chetedepete") => "ChatGPT",
        (1, "dowloa" | "daunloa" | "dounlodi" | "daunlodi" | "dounloud") => "download",
        (1, "pas" | "pauz") if before.is_empty() => "pausa",
        (3, "contraoce") if after(&["aperta", "aperte", "pressiona"]) => "Ctrl C",
        (1, "tim") if after(&["abre", "abra", "abrir", "inicia", "inicie"]) => "Steam",
        (1, "istim" | "stim" | "estim") => "Steam",
        (1, "controux" | "controu") => "Ctrl",
        (2, "wifi" | "uaifai") | (1, "uaifai") => "Wi-Fi",
        // English names of buttons and tabs, as a Portuguese ear writes them: "clique no leitest".
        (1, "leitest" | "leiteste" | "leitist" | "leitiste" | "leitisti") if after(&["no", "em", "o"]) => "Latest",
        (1, "trendim" | "trendin" | "trendi") if after(&["no", "em", "o"]) => "Trending",
        (1, "setins" | "setings" | "setins") if after(&["no", "em", "o", "nas", "as"]) => "Settings",
        (1, "sabscraibe" | "sabiscraibe" | "subscraibe" | "sabescraibe") if after(&["no", "em", "o"]) => "Subscribe",
        (1, "relises" | "rilises" | "ririses") if after(&["no", "em", "o", "nos", "nas", "os", "as"]) => "Releases",
        _ => return None,
    })
}

/// With one of these, "não" forbids.
const FORBIDDING: &[&str] = &["mais", "ainda", "nunca", "nada", "nenhum", "nenhuma", "nem", "antes", "enquanto"];

/// What a "não" at the beginning of a sentence means. "Não, abre o YouTube" is an order after a "no",
/// and many people begin like that out of habit. "Não abre o YouTube" forbids it. Spoken, the two
/// differ only by a short pause, and the recognizer often leaves out the comma.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum No {
    /// No "não" in front, or one that is not about an order: "não, era a azul", "não ficou branco".
    Plain,
    /// This is what the user wants.
    Order(String),
    /// It is not to be done.
    Forbids,
    /// Either could be meant, and guessing wrong could lose something.
    Unclear(String),
}

/// `doing`: the request that is being worked on right now, if there is one. What nobody is about to
/// do needs not be forbidden, so without it a harmless "não abre o YouTube" is an order.
pub fn opening_no(text: &str, doing: Option<&str>) -> No {
    const BEFORE: &[&str] = &["jarvis", "ah", "eh", "e", "entao", "mas", "ei", "oh", "o", "ai", "ta", "bom", "olha", "opa", "hum", "bua", "dive", "cara", "mano"];
    // Between "não" and the verb these belong to a prohibition or to an answer: "não precisa abrir".
    const NOT_AN_ORDER: &[&str] = &[
        "precisa", "quero", "queria", "e", "era", "foi", "pode", "podia", "consegue", "tem", "tinha", "deu", "da", "esta", "ta", "sei", "vou", "vamos", "me", "se", "eu", "ele", "ela", "isso", "esse", "essa", "este", "esta",
        "salva", "salve", "para", "pare", "faz", "faca", "so", "mais", "ainda", "nada", "nunca", "agora", "muito", "tao",
    ];
    let all: Vec<(usize, &str)> = text.split_whitespace().map(|w| (w.as_ptr() as usize - text.as_ptr() as usize, w)).collect();
    let bare = |w: &str| fold(&w.to_lowercase()).chars().filter(|c| c.is_alphanumeric()).collect::<String>();
    let first = all.iter().position(|(_, w)| !BEFORE.contains(&bare(w).as_str())).unwrap_or(0);
    let count = all[first..].iter().take_while(|(_, w)| bare(w) == "nao").count();
    if count == 0 || first + count >= all.len() || text.trim_end().ends_with('?') {
        return No::Plain;
    }
    let rest = text[all[first + count].0..].trim();
    // The pause was heard, or written down.
    let apart = all[first + count - 1].1.ends_with([',', '.', '!', ';', ':', '…', '-']);
    let words = Words::new(rest);
    let verb = bare(all[first + count].1);
    let is_order = |words: &Words, said: &str| order(words) || words.clone().trimmed().plain.first().is_some_and(|w| ORDERS_FIRST.contains(&w.as_str())) || crate::portuguese::canonical(said).is_some();
    if !is_order(&words, rest) || denies(text) || matches!(verb.as_str(), "para" | "pare") || !apart && is_stop_all(text) {
        return No::Plain;
    }
    let order = || {
        let mut letters = rest.chars();
        letters.next().map(|c| c.to_uppercase().chain(letters).collect::<String>()).unwrap_or_default()
    };
    // "Não, não abre": the second one belongs to the verb.
    if !apart {
        if count > 1 { return No::Forbids; }
        // "Não salvar" is what a button says.
        if NOT_AN_ORDER.contains(&verb.as_str()) || crate::portuguese::is_infinitive(&verb) { return No::Plain; }
        if words.plain.iter().any(|w| FORBIDDING.contains(&w.as_str())) { return No::Forbids; }
        // "Não feche, minimize", "não faça o telhado, só as paredes": both halves need each other.
        let halves = rest.split_once(',').map(|(_, second)| Words::new(second));
        if halves.is_some_and(|second| is_order(&second, "") || second.plain.first().is_some_and(|w| matches!(w.as_str(), "so" | "apenas" | "somente" | "mas"))) { return No::Plain; }
        if doing.is_some_and(|doing| same_deed(&words, &Words::new(doing))) { return No::Forbids; }
        if [Risk::Close, Risk::Erase, Risk::Buy, Risk::Send, Risk::Start].into_iter().any(|r| asks_for(rest, r)) { return No::Unclear(order()); }
    }
    No::Order(order())
}

/// "Abre o Discord, não, abre o YouTube": the user took the first one back while speaking. `None` if
/// nothing was. The "não" needs its comma, as "fecha o Paint, não salva" takes nothing back.
pub fn taken_back_midway(text: &str) -> Option<String> {
    let no = |w: &str| matches!(fold(&w.to_lowercase()).trim_end_matches([',', '.', '!', ';', '…']), "nao" | "alias");
    let all = parts(text);
    let mut kept: Vec<String> = Vec::new();
    let mut dropped = false;
    for (i, part) in all.iter().enumerate() {
        let words: Vec<&str> = part.text.split_whitespace().collect();
        let ends = words.iter().rev().take_while(|w| no(w)).count();
        let what = words[..words.len() - ends].join(" ");
        let marked = ends > 0 && ends < words.len() && text.split_whitespace().any(|w| no(w) && w.len() > "não".len());
        if marked && order(&Words::new(&what)) && all.get(i + 1).is_some_and(|next| order(&Words::new(&next.text))) {
            dropped = true;
            continue;
        }
        // "Fecha o Discord. Não, fecha o Paint."
        if ends > 0 && ends == words.len() && all.get(i + 1).is_some_and(|next| order(&Words::new(&next.text))) && kept.last().is_some_and(|before| order(&Words::new(before))) {
            dropped = true;
            kept.pop();
            continue;
        }
        kept.push(part.text.clone());
    }
    dropped.then(|| join_parts(kept.iter().map(String::as_str)))
}

/// Whether both are about doing the same with the same thing: "abre o Discord" and "abra ele".
fn same_deed(said: &Words, doing: &Words) -> bool {
    const SMALL: &[&str] = &["o", "a", "os", "as", "de", "do", "da", "no", "na", "em", "um", "uma", "pra", "para", "por", "ele", "ela", "isso", "esse", "essa", "este", "esta", "aqui", "ai", "favor", "e"];
    let (said, doing) = (said.clone().trimmed().plain, doing.clone().trimmed().plain);
    let Some(verb) = said.first() else { return false };
    let root: String = verb.chars().take(verb.chars().count().saturating_sub(1).clamp(2, 4)).collect();
    let things: Vec<&String> = said[1..].iter().filter(|w| !SMALL.contains(&w.as_str())).collect();
    doing.iter().any(|w| w.starts_with(&root)) && (things.is_empty() || things.iter().any(|w| doing.contains(w)))
}

/// "Não abra", and then a pause to think: "o Discord" may still come, and it was "não, abra o
/// Discord". Only the end of the sentence tells whether everything is to stop.
pub fn no_may_go_on(partial: &str) -> bool {
    let words: Vec<String> = partial.split_whitespace().map(|w| fold(&w.to_lowercase()).chars().filter(|c| c.is_alphanumeric()).collect()).filter(|w: &String| !matches!(w.as_str(), "" | "jarvis" | "ah" | "mas")).collect();
    let nos = words.iter().take_while(|w| *w == "nao").count();
    nos > 0 && words.len() <= nos + 2 && order(&Words::new(&words[nos..].join(" "))) && !words.iter().any(|w| FORBIDDING.contains(&w.as_str()) || matches!(w.as_str(), "isso" | "isto" | "para" | "pare"))
}

/// What was heard, without a "não," that only begins the sentence. Without the comma it is left for
/// the agent, who knows what is going on.
pub fn without_opening_no(text: &str) -> String {
    let comma = text.split_whitespace().take(5).any(|w| fold(&w.to_lowercase()).starts_with("nao") && w.ends_with([',', '.', '!', ';', '…']));
    match opening_no(text, None) {
        No::Order(rest) if comma => rest,
        _ => text.to_string(),
    }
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
            let compact = fold(&compact);
            let before = i.checked_sub(1).map(|b| fold(&words[b].to_lowercase())).unwrap_or_default();
            own_name(&compact).or_else(|| heard_as(&compact, n, &before)).map(|name| (n, name))
        });
        match hit {
            Some((n, name)) => {
                let last = words[i + n - 1];
                let tail: String = last.chars().rev().take_while(|c| !c.is_alphanumeric()).collect::<Vec<_>>().into_iter().rev().collect();
                out.push(format!("{name}{tail}"));
                i += n;
            }
            None if paint_heard(&words, i) => {
                let tail: String = words[i].chars().skip_while(|c| c.is_alphanumeric()).collect();
                out.push(format!("Paint{tail}"));
                i += 1;
            }
            None if dimensions(&words, i).is_some() => {
                let tail: String = words[i + 1].chars().skip_while(|c| c.is_alphanumeric()).collect();
                out.push(format!("{}{tail}", dimensions(&words, i).unwrap_or_default()));
                i += 2;
            }
            None => {
                out.push(words[i].to_string());
                i += 1;
            }
        }
    }
    spell_ia(&mut out);
    out.join(" ")
}

/// "IA" is heard as "a A", "um a" or "i a": "eu conversando com um a" is about an AI, and as it
/// ends in an article it also looked like a sentence that was not finished.
fn spell_ia(words: &mut Vec<String>) {
    const BEFORE: &[&str] = &["a", "um", "uma", "da", "na", "pela", "essa", "esta", "minha", "sua", "nossa"];
    let mut i = 1;
    while i < words.len() {
        let bare = |w: &str| w.trim_end_matches(['.', ',', '!', '?']).to_string();
        let before = fold(&words[i - 1].to_lowercase());
        let word = bare(&words[i]).to_lowercase();
        let tail = words[i][bare(&words[i]).len()..].to_string();
        // Only a finished sentence: while it is being said, "um a" may still become "um abraço".
        let heard = word == "a" && !tail.is_empty() || word == "ia";
        let split = word == "i" && words.get(i + 1).is_some_and(|next| bare(next).eq_ignore_ascii_case("a"));
        if BEFORE.contains(&before.as_str()) && (heard || split) {
            if split {
                let next = words.remove(i + 1);
                words[i] = format!("IA{}", &next[bare(&next).len()..]);
            } else {
                words[i] = format!("IA{tail}");
            }
            if before == "um" {
                words[i - 1] = if words[i - 1].starts_with('U') { "Uma".into() } else { "uma".into() };
            }
        }
        i += 1;
    }
}

fn request(text: &str) -> Words {
    Words::new(&fix_names(text)).trimmed()
}

/// "Para tudo", "não, eu já falei para você parar", "para de desenhar, por favor": drop the task and
/// everything waiting. With another order in it, the sentence is a new request instead.
pub fn is_stop_all(text: &str) -> bool {
    if stops(text) {
        return true;
    }
    let (stopping, rest): (Vec<&str>, Vec<&str>) = text.split(['.', ',', ';', '!', '?']).map(str::trim).filter(|c| c.chars().any(char::is_alphanumeric))
        .partition(|c| stops(c) || tells_to_stop(c));
    !stopping.is_empty() && rest.iter().all(|c| parts(c).iter().all(|p| !p.asks))
}

/// The ways people say it once "pare" was not enough.
fn tells_to_stop(clause: &str) -> bool {
    const FILLING: &[&str] = &["jarvis", "bua", "dive", "nao", "ja", "por", "favor", "agora", "ei", "ai", "olha", "mas", "e", "tudo", "logo", "eu", "ta", "bom"];
    const STOP: &[&str] = &["para", "pare", "parar", "chega", "parou", "stop"];
    const TOLD: &[&str] = &["falei", "disse", "mandei", "pedi", "falando", "dizendo", "mandando", "pedindo", "quero", "queria", "pode", "poderia", "consegue", "era", "e", "favor", "preciso", "tem", "da", "precisa"];
    // What the agent does, as it is told not to.
    const DONT: &[&str] = &[
        "desenhe", "desenha", "desenhar", "abra", "abrir", "reabra", "reabrir", "faca", "fazer", "refaca", "refazer", "mexa", "mexer", "clique", "clicar", "pinte", "pintar",
        "escreva", "escrever", "digite", "digitar", "continue", "continua", "continuar", "repita", "repetir", "apague", "apagar", "mande", "mandar", "envie", "enviar", "role", "rolar",
    ];
    const ENOUGH: &[&str] = &[
        "esquece", "esqueca", "esquece isso", "esqueca isso", "deixa pra la", "deixa para la", "deixe pra la", "desiste", "desista", "ignora isso", "ignore isso",
        "larga isso", "fica quieto", "fique quieto", "nao precisa mais", "nao precisa", "nao e pra fazer nada", "nao e para fazer nada",
    ];
    // The words as said: the plain ones turn "parar" into something else.
    let said: Vec<String> = Words::new(&fix_names(clause)).spoken.iter().map(|w| fold(w)).collect();
    let start = said.iter().take_while(|w| matches!(w.as_str(), "jarvis" | "bua" | "dive" | "ja" | "mas" | "por" | "favor" | "ei" | "olha" | "eu")).count();
    let words: Vec<&str> = said[start.min(said.len())..].iter().map(String::as_str).collect();
    let line = words.join(" ");
    if words.is_empty() {
        return false;
    }
    // "Para, para, para", "para agora".
    if words.iter().any(|w| STOP.contains(w)) && words.iter().all(|w| STOP.contains(w) || FILLING.contains(w)) && words.len() <= 8 {
        return true;
    }
    if ENOUGH.contains(&line.as_str()) {
        return true;
    }
    // "Eu já falei para você parar", "é pra parar de desenhar", "eu quero que você pare".
    if let Some(at) = words.iter().rposition(|w| matches!(*w, "pare" | "parar" | "parasse" | "pares")) {
        let after = words[at + 1..].join(" ");
        let ends = matches!(after.as_str(), "" | "agora" | "ja" | "tudo" | "isso" | "com isso" | "com tudo" | "por favor" | "de uma vez" | "logo")
            || after.strip_prefix("de ").is_some_and(|d| is_stop_doing(&format!("pare de {d}")));
        if ends && words[..at].iter().any(|w| TOLD.contains(w)) {
            return true;
        }
    }
    // "Não desenhe mais", "não abra mais o Paint", "não é pra fazer isso", "não quero que você desenhe".
    if words[0] == "nao" {
        const LEAD: &[&str] = &["nao", "e", "pra", "para", "quero", "que", "voce", "precisa", "pode", "era"];
        let at = words.iter().take_while(|w| LEAD.contains(w)).count();
        if words.get(at).is_some_and(|w| DONT.contains(w)) {
            return matches!(words.get(at + 1).copied(), None | Some("mais" | "isso" | "nada" | "de" | "novamente" | "outra"));
        }
    }
    false
}

fn stops(text: &str) -> bool {
    let plain = request(text).plain();
    let plain = plain.trim_start_matches("jarvis ").trim_start_matches("bua dive ");
    let rest = ["para", "pare", "parar", "cancela", "cancele", "cancelar", "interrompe", "interrompa", "chega"].iter()
        .find_map(|v| plain.strip_prefix(v).filter(|r| r.is_empty() || r.starts_with(' ')));
    // "Para" alone also begins "para o João", so it needs what follows.
    rest.is_some_and(|r| {
        matches!(r.trim(), "tudo" | "com tudo" | "tudo isso" | "tudo que esta fazendo" | "tudo o que esta fazendo" | "o que esta fazendo" | "o que voce esta fazendo"
            | "tudo que voce esta fazendo" | "tudo o que voce esta fazendo" | "agora" | "de fazer isso" | "imediatamente" | "todas as tarefas" | "a tarefa"
            | "com isso" | "por ai" | "por aqui" | "disso" | "de uma vez")
            // This is only asked once the sentence is over, when "para" alone can't be "para o João".
            || r.is_empty()
    }) || matches!(plain, "stop everything" | "stop all" | "ja chega" | "basta" | "ja basta") || is_stop_doing(text)
}

/// "Pare de fechar as abas", "não feche mais nada": the user wants what is going on to end. Only
/// verbs for what the agent itself does count, so "para de tocar a música" still goes to the player.
pub fn is_stop_doing(text: &str) -> bool {
    const DOING: &[&str] = &[
        "fechar", "abrir", "reabrir", "fazer", "mexer", "clicar", "escrever", "digitar", "rolar", "descer", "subir", "pesquisar", "procurar",
        "desenhar", "pintar", "apagar", "excluir", "mandar", "enviar", "responder", "trocar", "mudar", "continuar", "insistir",
    ];
    const CLOSING: &[&str] = &["feche", "fecha", "fechar", "fechando", "fechasse"];
    // The words as said: the plain ones turn "fechar" into "fecha".
    let words = request(text);
    let said: Vec<String> = words.spoken.iter().map(|w| fold(w)).collect();
    let word = |i: usize| said.get(i).map(String::as_str).unwrap_or_default();
    let start = said.iter().take_while(|w| matches!(w.as_str(), "jarvis" | "bua" | "dive" | "ja" | "mas" | "por" | "favor")).count();
    if matches!(word(start), "para" | "pare" | "parar") && word(start + 1) == "de" {
        return DOING.contains(&word(start + 2)) || word(start + 2) == "ficar" && word(start + 3) == "fechando";
    }
    // "Não feche mais", "não é pra fechar as outras". Another order in it is a request of its own.
    // "Não fecha o Discord" may be "não, fecha o Discord", so that is left to [`opening_no`].
    let plainly = !CLOSING.contains(&word(start + 1)) || said.len() <= start + 2 || said.iter().any(|w| FORBIDDING.contains(&w.as_str()));
    word(start) == "nao" && plainly && said.iter().skip(start + 1).take(5).any(|w| CLOSING.contains(&w.as_str()))
        && parts(text).iter().skip(1).all(|p| !p.asks)
}

/// "Ele não fechou", "ainda está marrom", "não ficou branco", "tá preto": what was asked for before
/// did not happen. The sentence means nothing without that request.
pub fn denies(text: &str) -> bool {
    // Untrimmed, because "tá" is also a filler.
    let words = Words::new(&fix_names(text));
    let plain = words.plain();
    let plain = plain.trim_start_matches("jarvis ").trim_start_matches("mas ").trim_start_matches("ele ").trim_start_matches("ela ").trim_start_matches("voce ").trim_start_matches("isso ")
        .trim_start_matches("agora ").trim_start_matches("o paint ");
    const DID_NOT: &[&str] = &[
        "fechou", "abriu", "apagou", "pintou", "desenhou", "mudou", "trocou", "selecionou", "clicou", "escreveu", "digitou", "enviou", "mandou", "ficou", "fez", "foi", "saiu",
        "funcionou", "deu", "salvou", "adiantou", "aconteceu", "limpou", "esta", "ta", "minimizou", "copiou", "colou",
    ];
    let next = |lead: &str| plain.strip_prefix(lead).and_then(|r| r.split_whitespace().next());
    words.plain.len() <= 12 && !text.trim_end().ends_with('?') && (next("nao ").is_some_and(|w| DID_NOT.contains(&w))
        || ["ainda ta", "ainda esta", "ainda tali", "ainda nao", "continua ", "ta ", "esta "].iter().any(|s| plain.starts_with(s)) && words.plain.len() <= 6
        || plain.contains(" ainda ta") || plain.contains(" ainda esta") || plain.contains("didn't") || plain.starts_with("it is still "))
        && !["ta bom", "esta bom", "ta certo", "esta certo", "ta otimo", "ta ok", "ta legal", "ta perfeito", "ta bem", "esta otimo", "esta perfeito", "ta joia"].iter().any(|s| plain.starts_with(s))
        && !is_stop_all(text) && parts(text).iter().all(|p| !p.asks || denies_first(&p.text))
}

/// "Continua" also is an order, so it counts only with what goes on: "continua preto".
fn denies_first(part: &str) -> bool {
    let words = Words::new(part).trimmed();
    words.plain.first().is_some_and(|w| w == "continua") && words.plain.get(1).is_some_and(|w| !w.ends_with("ndo") && !matches!(w.as_str(), "o" | "a" | "com" | "de"))
}

/// "Tá bom?", "Taí a resposta.", "Gente pagar.": a few words that ask for nothing. In a real
/// session such a scrap of talk made the agent drop what it was doing. English orders are not
/// recognized by [`parts`], so they are listed here.
pub fn is_remark(text: &str) -> bool {
    const ENGLISH: &[&str] = &[
        "open", "close", "draw", "paint", "make", "play", "pause", "search", "find", "go", "click", "type", "write", "launch", "show", "start", "run", "send",
        "delete", "remove", "create", "add", "look", "read", "tell", "what", "where", "when", "who", "how", "why", "which", "can", "could", "is", "are", "do", "does",
        "move", "copy", "paste", "save", "undo", "redo", "scroll", "minimize", "maximize", "switch", "use", "change", "turn", "set", "give", "check", "stop", "cancel",
    ];
    const NODS: &[&str] = &[
        "ta bom", "ta", "ta certo", "certo", "correto", "beleza", "blz", "valeu", "obrigado", "obrigada", "legal", "show", "perfeito", "entendi", "ok", "okay", "uhum", "aham",
        "isso ai", "isso mesmo", "e isso", "ta ai", "tai", "que bom", "muito bom", "otimo", "boa",
    ];
    let words = Words::new(text).trimmed();
    let plain = words.plain();
    if NODS.contains(&plain.as_str()) {
        return true;
    }
    let first = words.plain.first().map(String::as_str).unwrap_or_default();
    // A correction: "não era esse", "tá errado".
    if words.plain.iter().any(|w| matches!(w.as_str(), "nao" | "errado" | "errada" | "no" | "not" | "wrong")) {
        return false;
    }
    // One word may be the name of what is wanted: "Spotify".
    (2..=4).contains(&words.plain.len()) && !ENGLISH.contains(&first) && !text.trim_end().ends_with('?')
        && parts(text).iter().all(|p| !p.asks) && !crate::portuguese::is_unfinished(text)
        && !is_stop_all(text) && !denies(text) && !asks_for(text, Risk::Close) && !words.plain.iter().any(|w| crate::portuguese::is_known(w) || ORDERS.contains(&w.as_str()) || NEXT_STEP.contains(&w.as_str()))
}

/// "Feche o navegador", "feche o Brave", "feche tudo": the whole browser and not only a page of it.
pub fn names_browser(text: &str, process: &str) -> bool {
    let words = Words::new(text);
    let process = process.to_lowercase();
    let process = process.trim_end_matches(".exe");
    let has = |list: &[&str]| words.plain.iter().any(|w| list.contains(&w.as_str()));
    !has(PAGE) && (has(&["navegador", "browser", "janela", "window", "tudo", "everything"]) || !process.is_empty() && has(&[process]) || process == "msedge" && has(&["edge"]))
}

/// How much a request asks to close.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Closing {
    /// `None` for "todas as abas" and other groups without a number.
    pub at_most: Option<usize>,
    /// Nothing else is asked for.
    pub only: bool,
    pub what: Closed,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Closed {
    /// "Essa aba", "o site": the page in front, never the whole browser.
    Page,
    /// "Isso", "mais uma": whatever is in front.
    This,
    /// Something with a name of its own.
    Named,
}

const PAGE: &[&str] = &["aba", "guia", "site", "pagina", "tab", "page"];

/// What is closed, without the words that only point at it. Empty when nothing is named.
fn closed_things(part: &Words) -> Vec<&str> {
    const POINTING: &[&str] = &[
        "o", "a", "um", "uma", "esse", "essa", "este", "esta", "isso", "isto", "outro", "outra", "mais", "tambem", "atual", "aberto", "aberta", "so",
        "agora", "aqui", "ai", "de", "novo", "novamente", "again", "apenas", "somente", "only", "just", "pode", "pra", "para", "mim", "por", "favor", "do", "no", "navegador", "ja", "the", "this", "that", "it", "current", "please", "too",
    ];
    // "Feche mais, aí pode deixar esse aberto": what stays open is not closed.
    part.plain.iter().skip(1).map(String::as_str).take_while(|w| !w.starts_with("deix")).filter(|w| !POINTING.contains(w)).collect()
}

/// "Feche esse site", "fecha a página": one page and nothing else, so no model is needed.
pub(crate) fn closes_this_page(words: &Words) -> bool {
    let things = closed_things(words);
    words.plain.first().is_some_and(|w| w == "fecha" || w == "feche") && things.len() == 1 && PAGE.contains(&things[0])
        && !words.plain.iter().any(|w| matches!(w.as_str(), "outro" | "outra" | "mais" | "nao"))
}

pub fn closing(text: &str) -> Option<Closing> {
    const GROUPS: &[&str] = &["abas", "guias", "sites", "paginas", "janelas", "todas", "todos", "tudo", "outras", "outros", "resto", "tabs", "all", "everything", "pages", "windows"];
    let all = parts(text);
    let (closes, others): (Vec<&Part>, Vec<&Part>) = all.iter().partition(|p| asks_for(&p.text, Risk::Close));
    let mut at_most = Some(0);
    let mut what = None;
    for part in &closes {
        let words = Words::new(&part.text).trimmed();
        let number = words.plain.iter().find_map(|w| match w.as_str() {
            "duas" | "dois" | "two" => Some(2),
            "tres" | "three" => Some(3),
            "quatro" => Some(4),
            "cinco" => Some(5),
            w => w.parse::<usize>().ok().filter(|n| (1..=50).contains(n)),
        });
        let group = words.plain.iter().any(|w| GROUPS.contains(&w.as_str()));
        // "O WhatsApp e o Twitter" are two, "e não salve" is not.
        let joined = words.plain.windows(2).filter(|w| (w[0] == "e" || w[0] == "and") && !matches!(w[1].as_str(), "nao" | "sem" | "pode" | "salva")).count();
        at_most = match (at_most, number, group) {
            (Some(n), Some(more), _) => Some(n + more),
            (Some(n), None, false) => Some(n + 1 + joined),
            _ => None,
        };
        let things = closed_things(&words);
        let this = if things.iter().all(|t| PAGE.contains(t)) && !things.is_empty() { Closed::Page } else if things.is_empty() { Closed::This } else { Closed::Named };
        what = Some(if what.is_none_or(|w| w == this) { this } else { Closed::Named });
    }
    // "Pode deixar esse aberto" asks for nothing to be done.
    let only = others.iter().all(|p| !p.asks || { let w = Words::new(&p.text).trimmed(); w.plain.iter().any(|w| w == "deixa" || w == "deixe") && w.plain.iter().any(|w| w.starts_with("abert")) });
    what.map(|what| Closing { at_most, only, what })
}

/// "Feche o BUA Dive", "Jarvis, pode se fechar": the user wants this program to end.
pub fn is_quit(text: &str) -> bool {
    let words = request(text);
    let plain = words.plain();
    let rest = plain.trim_start_matches("jarvis ").trim_start_matches("bua dive ").trim_start_matches("pode ");
    let named = |t: &str| matches!(t.trim(), "bua" | "o bua" | "do bua" | "buadive" | "o buadive" | "bua drive" | "o bua drive" | "bua dive" | "jarvis" | "o bua dive" | "o jarvis" | "do bua dive" | "do jarvis" | "programa bua dive" | "o programa bua dive"
        | "o aplicativo bua dive" | "aplicativo bua dive" | "o app bua dive" | "voce mesmo" | "voce" | "a si mesmo" | "a si mesma" | "voce mesma" | "seu proprio programa" | "o seu programa");
    let verb = CLOSE.iter().chain(&["fechar", "encerrar", "quit", "close", "exit"]).find_map(|v| rest.strip_prefix(v)?.strip_prefix(' '));
    verb.is_some_and(named) || ["se feche", "se fecha", "se fechar", "feche se", "feche-se", "se encerre", "se desligue", "se desliga"].contains(&rest)
}

/// "Para de ouvir", "desativa o modo de voz": the microphone of this program goes off. A plain
/// "desliga o microfone" may mean the one of a call, so it needs the name or "voz".
pub fn is_voice_off(text: &str) -> bool {
    // The words as said: the plain ones turn "para" into something else.
    let said: Vec<String> = Words::new(&fix_names(text)).spoken.iter().map(|w| fold(w)).collect();
    let said = said.join(" ");
    let mut rest = said.as_str();
    for lead in ["jarvis ", "bua dive ", "bua ", "pode ", "por favor "] {
        rest = rest.strip_prefix(lead).unwrap_or(rest);
    }
    let rest = rest.trim_end_matches(" por favor").trim_end_matches(" agora");
    if ["para de ouvir", "pare de ouvir", "parar de ouvir", "para de me ouvir", "pare de me ouvir", "para de escutar", "pare de escutar", "para de me escutar", "pare de me escutar", "stop listening"].contains(&rest) {
        return true;
    }
    let Some((verb, what)) = rest.split_once(' ') else { return false };
    matches!(verb, "desliga" | "desligue" | "desligar" | "desativa" | "desative" | "desativar" | "para" | "pare" | "parar" | "encerra" | "encerre" | "encerrar" | "fecha" | "feche" | "sai" | "saia")
        && matches!(what.strip_prefix("o ").or_else(|| what.strip_prefix("do ")).unwrap_or(what),
            "modo de voz" | "modo voz" | "voz" | "microfone do bua" | "microfone do bua dive" | "microfone do jarvis" | "seu microfone")
}

/// What a request clearly asks to destroy or give away.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Risk {
    Close,
    Erase,
    Buy,
    Send,
    /// A build, a deployment, a merge: it runs on somebody's server once clicked.
    Start,
}

/// True when the request itself says so, with its verb. A story that mentions it does not count.
pub fn asks_for(text: &str, risk: Risk) -> bool {
    // "Pare de fechar as abas" has the verb too, and means the opposite.
    if risk == Risk::Close && is_stop_doing(text) {
        return false;
    }
    let (verbs, english): (&[&str], &[&str]) = match risk {
        Risk::Close => (CLOSE, &["close", "quit", "exit", "kill", "end"]),
        Risk::Erase => (ERASE, &["delete", "remove", "erase", "clear", "trash"]),
        Risk::Buy => (BUY, &["buy", "purchase", "pay", "order", "checkout", "subscribe"]),
        Risk::Send => (SEND, &["send", "post", "publish", "reply", "message", "tell", "share", "comment"]),
        Risk::Start => (START, &["run", "start", "execute", "trigger", "deploy", "merge", "rerun", "build"]),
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
    // A folder or an app from the store goes by its title: "Recycle Bin - File Explorer".
    let shown = title.split(" - ").next().unwrap_or("").trim().to_lowercase();
    let aliases = [also_called(process), also_called(&shown)].concat();
    let title: Vec<String> = Words::new(title).plain.into_iter().filter(|w| w.chars().count() >= 3).collect();
    words.plain.iter().any(|w| {
        ANY.contains(&w.as_str()) || aliases.contains(&w.as_str())
            || w.chars().count() >= 4 && (process.contains(w.as_str()) || distance(w, process) <= 1 || title.iter().any(|t| t == w || distance(t, w) <= 1 && w.len() > 4))
            || w.chars().count() == 3 && (process == w || title.contains(w))
    })
}

/// Whether every word names this program: "bloco de notas" is Notepad, "bloco de rascunho" is not.
pub fn is_program(name: &str, process: &str) -> bool {
    let process = process.to_lowercase();
    let process = process.trim_end_matches(".exe");
    let words = Words::new(name).plain;
    let words: Vec<&str> = words.iter().map(String::as_str).filter(|w| !matches!(*w, "de" | "do" | "da" | "o" | "a" | "os" | "as" | "microsoft")).collect();
    // "A pasta de documentos" is "documentos", and "a pasta" alone is the explorer.
    let words: Vec<&str> = if words.len() > 1 { words.into_iter().filter(|w| *w != "pasta").collect() } else { words };
    let joined = words.concat();
    !words.is_empty() && (words.iter().all(|w| also_called(process).contains(w)) || joined == process || joined.len() > 5 && distance(&joined, process) <= 1)
}

/// Whether the request is to close this program, by any of its names: "feche o bloco de notas, por
/// favor, já terminei tudo" is Notepad and nothing else that is open.
pub fn closes_program(request: &str, process: &str) -> bool {
    parts(request).iter().filter(|p| asks_for(&p.text, Risk::Close)).any(|p| {
        let words = Words::new(&p.text).trimmed();
        let things: Vec<&str> = closed_things(&words).into_iter().take_while(|w| !matches!(*w, "e" | "sem" | "nao" | "and" | "without")).collect();
        is_program(&things.join(" "), process)
    })
}

/// Other names of a program.
fn also_called(process: &str) -> &'static [&'static str] {
    match process {
        "notepad" => &["bloco", "notas", "notepad"],
        "mspaint" => &["paint", "desenho"],
        "explorer" => &["explorador", "pasta", "pastas", "arquivos"],
        "calc" | "win32calc" | "calculatorapp" | "calculator" => &["calculadora"],
        // Apps from the store go by their title.
        "settings" | "systemsettings" => &["configuracoes", "configuracao"],
        "photos" => &["fotos"],
        "camera" => &["camera"],
        "clock" | "alarms & clock" => &["relogio", "alarme", "alarmes"],
        "microsoft store" => &["loja", "store"],
        // Folders too.
        "recycle bin" => &["lixeira"],
        "control panel" => &["painel", "controle"],
        "documents" => &["documentos"],
        "pictures" => &["imagens", "fotos"],
        "desktop" => &["area", "trabalho"],
        "brave" | "chrome" | "msedge" | "firefox" | "opera" | "vivaldi" | "dia" | "arc" => &["navegador", "browser", "internet"],
        "winword" => &["word", "documento"],
        "excel" => &["planilha"],
        "powerpnt" => &["powerpoint", "apresentacao"],
        "windowsterminal" | "cmd" | "powershell" => &["terminal", "prompt", "console"],
        "taskmgr" => &["gerenciador", "tarefas"],
        "code" => &["vscode", "visual", "studio", "code"],
        _ => &[],
    }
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
    fn a_no_in_front_is_told_from_a_prohibition() {
        let order = |t: &str| No::Order(t.into());
        // With the pause it is always an order.
        for (text, is) in [
            ("Não, abre o YouTube", "Abre o YouTube"), ("Não, fecha essa aba.", "Fecha essa aba."), ("não. apaga isso", "Apaga isso"), ("Ah não, eu quero que você abra o Discord", "Eu quero que você abra o Discord"),
            ("Não, não, abre o outro", "Abre o outro"), ("Jarvis, não, próxima aba", "Próxima aba"), ("Não, feche a outra aba", "Feche a outra aba"), ("Não, manda pro João", "Manda pro João"),
        ] {
            assert_eq!(opening_no(text, None), order(is), "{text}");
            assert_eq!(opening_no(text, Some("abre o YouTube")), order(is), "{text}");
            assert_eq!(without_opening_no(text), is, "{text}");
        }
        // Without it, nobody was about to do that, and it does no harm.
        for (text, is) in [("Não abre o YouTube", "Abre o YouTube"), ("não pesquisa receita de bolo", "Pesquisa receita de bolo"), ("Não vai pra próxima aba", "Vai pra próxima aba"), ("Não abra o Discord", "Abra o Discord")] {
            assert_eq!(opening_no(text, None), order(is), "{text}");
            assert_eq!(opening_no(text, Some("escreve uma carta")), order(is), "{text}");
            assert_eq!(without_opening_no(text), text, "the agent decides");
        }
        // It is what is being done, or the words say so.
        assert_eq!(opening_no("Não abre o YouTube", Some("Abra o Discord e o YouTube")), No::Forbids);
        assert_eq!(opening_no("Não abre", Some("Abra o Discord")), No::Forbids);
        assert_eq!(opening_no("Não abre o Discord", Some("Abra o YouTube")), order("Abre o Discord"), "the other one");
        for text in ["Não abre mais o Discord", "Não fecha ainda", "Não abre nada", "Não, não abre o YouTube", "Não abre nenhuma aba"] {
            let is = opening_no(text, None);
            assert!(!matches!(is, No::Order(_) | No::Unclear(_)), "{text}: {is:?}");
        }
        // Too much would be lost by a wrong guess.
        for text in ["Não fecha o Discord", "Não apaga esse arquivo", "Não manda a mensagem", "Não compra o tênis"] {
            assert!(matches!(opening_no(text, None), No::Unclear(_)), "{text}: {:?}", opening_no(text, None));
        }
        for text in ["não abra", "não abra o", "Jarvis não fecha", "não não abre"] { assert!(no_may_go_on(text), "{text}"); }
        for text in ["não abra mais", "não faça isso", "não", "para tudo", "não abra o Discord agora", "não para"] { assert!(!no_may_go_on(text), "{text}"); }
        // No order at all.
        for text in ["Não", "Não, era a azul", "Não ficou branco", "Não salvar", "Não salve", "Não precisa abrir", "Não quero abrir o YouTube", "não, eu já falei para você parar", "Não faça isso", "Não feche, minimize",
            "Não faça o telhado, só as paredes", "Não abre por quê?", "Abre o YouTube", "Ele não fechou", "Não, para", "Não me manda isso", "Não era pra fechar"] {
            assert_eq!(opening_no(text, None), No::Plain, "{text}");
            assert_eq!(without_opening_no(text), text);
        }
    }

    #[test]
    fn what_was_taken_back_while_speaking_is_not_done() {
        for (text, is) in [
            ("Abre o Discord, não, abre o YouTube", "abre o YouTube"), ("Abre o bloco de notas e escreve oi, não, escreve tchau.", "Abre o bloco de notas, escreve tchau"),
            ("Fecha o Discord. Não, não, fecha o Paint.", "fecha o Paint"),
        ] {
            assert_eq!(taken_back_midway(text).map(|t| t.to_lowercase()), Some(is.to_lowercase()), "{text}");
        }
        for text in ["Feche o Paint e não salve", "Fecha o Paint, não salva", "Abre o Discord e o YouTube", "Não, abre o YouTube", "Abre o Discord, não feche nada", "Escreve sim, não, talvez"] {
            assert_eq!(taken_back_midway(text), None, "{text}");
        }
    }

    /// The agent begins during the sentence only for what counts as a request.
    #[test]
    fn whole_commands_and_common_verbs_are_requests() {
        for text in ["Cancele o run 31", "Localiza contrato nessa página", "Silencia o vídeo", "Tela cheia", "Volume 50", "Próxima música", "Grava a tela", "Aceita o convite", "Conecta no wifi", "Um pouco mais alto", "Revise esse texto"] {
            assert!(cut(text).iter().all(|(_, asks)| *asks), "{text}");
        }
        for text in ["Ontem cancelei a assinatura", "Uma senha forte e segura", "A tela ficou cheia de coisas", "Eu acho que ficou bom"] {
            assert_eq!(cut(text), [(text.to_string(), false)], "{text}");
        }
        assert_eq!(texts("Quero uma mesa bonita, completa e barata").len(), 1);
        assert_eq!(texts("Cancele o run 31 e arquive o projeto").len(), 2);
    }

    #[test]
    fn three_dimensions_are_not_an_unfinished_sentence() {
        use crate::portuguese::is_unfinished;
        // From a real session: each of these waited three seconds for the rest.
        for (said, meant) in [("Qual que é melhor para três de?", "Qual que é melhor para 3D?"), ("Não, somente para três de.", "Não, somente para 3D."),
            ("Três de objetos três de.", "Três de objetos 3D."), ("abra o jogo em dois de", "abra o jogo em 2D"),
            ("Compare os dois para objetos três de e jogos.", "Compare os dois para objetos 3D e jogos."), ("Refaça o desenho três de dezembro", "Refaça o desenho três de dezembro"),
            ("Copia essa o Rl e abre o site.", "Copia essa URL e abre o site."), ("Copia a rl do site", "Copia a URL do site"), ("copia essa rreel e abra", "copia essa URL e abra"),
            ("Abrir o Pd que eu baixei.", "Abrir o PDF que eu baixei."), ("Abre o ves code", "Abre o VS Code"), ("Abre o chet de Pet", "Abre o ChatGPT"), ("Abre o cloud", "Abre o Claude"),
            ("Pergunta para o de psique", "Pergunta para o DeepSeek"), ("Atualize o Doctor ver da Gp.", "Atualize o driver da GPU."), ("Desinstala o mode", "Desinstala o mod"), ("Feche o o Dive.", "Feche BUA Dive."),
            ("Ligue o Wi Fi.", "Ligue o Wi-Fi."), ("Ative o dark mode", "Ative o dark mode"), ("Mande para o meu chat de casa", "Mande para o meu chat de casa"), ("Use o Google Cloud", "Use o Google Cloud"), ("Abre tim", "Abre Steam"), ("Feche a sa aba e volte", "Feche essa aba e volte"), ("Colhe a página para baixo", "role a página para baixo"), ("Quebrou a asa do avião", "Quebrou a asa do avião"), ("Abre o site da tim", "Abre o site da tim"), ("Aperta controux C", "Aperta Ctrl C")] {
            assert_eq!(fix_names(said), meant);
            assert!(!is_unfinished(meant), "{meant}");
        }
        for same in ["Feche as três de", "Quero três de cada", "abra a pasta de"] {
            assert_eq!(fix_names(same), same);
        }
    }

    #[test]
    fn a_scrap_of_talk_is_a_remark_and_an_order_is_not() {
        for said in ["Gente pagar.", "Taí a resposta.", "Tá bom?", "Beleza.", "Correto?"] {
            assert!(is_remark(said), "{said}");
        }
        for said in ["Feche a aba.", "Abra o Discord", "Spotify", "open my file", "Quarenta e seis correto?", "Não era esse", "Qual o melhor?", "Pare", "Desenha uma flor",
            "Agora o Discord", "Coloca no Notepad", "Pode fechar"] {
            assert!(!is_remark(said), "{said}");
        }
        assert!(names_browser("Feche o Brave", "brave.exe") && names_browser("Feche o navegador", "brave.exe"));
        assert!(!names_browser("Feche a aba do navegador", "brave.exe") && !names_browser("Pode fechar de novo, e você já tinha aberto duas.", "brave.exe"));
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
        assert_eq!(fix_names("Feche o pente"), "Feche o Paint");
        assert_eq!(fix_names("Não abra mais o Pythe."), "Não abra mais o Paint.");
        for same in ["pegue o pente", "compre o pente azul", "abre o Paint", "abre o Brave", "boa dose de café", "a boa de verdade", "boa noite", "boa tarde, abre o Discord", "ela é uma boa dica", "Boa ideia, vai"] {
            assert_eq!(fix_names(same), same);
        }
    }

    #[test]
    fn stop_and_quit_are_never_confused_with_other_requests() {
        for text in ["Para tudo", "Jarvis, pare tudo!", "Parar tudo", "pare o que você está fazendo", "Cancela tudo", "Pare.", "para tudo agora", "Cancele",
            "Para.", "Para!", "Chega", "Já chega.", "Para com isso", "Pare de fechar as abas", "Para de fechar as abas.", "pare de fechar", "Jarvis, para de fechar os sites",
            "Não feche mais nenhuma aba", "Não é pra fechar as outras abas", "não precisa fechar mais nada", "Para de abrir aba",
            // Said to an agent that went on drawing.
            "Não, ignoro, eu já falei para você parar.", "Eu já falei pra parar!", "Para, para, para", "Para para para", "Não. Para. Eu quero que você pare.", "Pode parar",
            "Você pode parar, por favor?", "É pra parar de desenhar", "eu disse para parar de desenhar", "Para de desenhar!", "Não desenhe mais", "Não abra mais o Paint", "não abra mais o Pythe.",
            "Não faça isso", "Não faça mais nada", "não quero que você desenhe", "Esquece", "Deixa pra lá", "Não precisa mais", "Jarvis, eu pedi pra você parar", "Pare, por favor"] {
            assert!(is_stop_all(text) && !is_story(text), "{text}");
        }
        for text in ["para o João", "Não feche, minimize", "não, feche a outra aba", "Pare de seguir esse perfil", "Feche essa e não feche mais nada", "para fechar a conta, clique aqui", "para de tocar a música", "cancela a assinatura", "pare o vídeo", "para tudo ficar bonito, pinte",
            "Para, abre o Discord", "não quero parar o vídeo", "pode parar o vídeo", "eu quero parar de tocar essa música", "Não salvar", "Não quero salvar.", "Não abra o Paint, abra o Word",
            "Não faça o telhado, só as paredes", "eu falei para o João", "Você não apagou, apaga tudo.", "Por que você não parou?", "Desenha uma casa e não apague nada",
            "ele falou que ia parar na padaria", "não", "Não precisa do telhado", "escreve que não precisa mais"] {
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
    fn a_denial_points_at_the_request_before_it() {
        for text in ["Ele não fechou.", "Não ficou branco.", "Ainda está marrom.", "Tá preto", "Agora tá preto.", "Você não selecionou.", "A pessoa ainda está ali", "continua preto", "não funcionou"] {
            assert!(denies(text), "{text}");
        }
        for text in ["Feche o Paint", "Não salvar", "não quero salvar", "Pare", "Não desenhe mais", "continua o vídeo", "continue desfazendo", "Tá bom", "Você não apagou, apaga tudo.", "Por que não fechou?", "Beleza, obrigado."] {
            assert!(!denies(text), "{text}");
        }
    }

    #[test]
    fn each_request_closes_only_as_much_as_it_says() {
        let of = |t: &str| closing(t).map(|c| (c.at_most, c.only, c.what));
        // From the session in which every tab was closed.
        assert_eq!(of("Feche esse site."), Some((Some(1), true, Closed::Page)));
        assert_eq!(of("Feche o site"), Some((Some(1), true, Closed::Page)));
        assert_eq!(of("Fecha isso também?"), Some((Some(1), true, Closed::This)));
        assert_eq!(of("Feche mais, aí pode deixar esse aberto."), Some((Some(1), true, Closed::This)));
        for other in ["Abra as duas últimas páginas que você fechou.", "Isso, esse não precisava abrir mais nenhum.", "Você vê?", "Você fechou o WhatsApp o Twitter abra de novo.", "Volta à página do X", "Pare de fechar as abas", "Não feche mais nada"] {
            assert_eq!(of(other), None, "{other}");
        }
        assert_eq!(of("Feche a aba do YouTube"), Some((Some(1), true, Closed::Named)));
        assert_eq!(of("Feche mais duas abas").unwrap().0, Some(2));
        assert_eq!(of("Feche o WhatsApp e o Twitter"), Some((Some(2), true, Closed::Named)));
        assert_eq!(of("Feche o bloco de notas e não salve"), Some((Some(1), true, Closed::Named)));
        assert_eq!(of("Feche todas as abas do YouTube").unwrap().0, None);
        assert_eq!(of("Fecha as outras abas").unwrap().0, None);
        let (n, only, _) = of("Fecha essa aba e abre o Discord").unwrap();
        assert!(n == Some(1) && !only);
        assert_eq!(of("close this tab"), Some((Some(1), true, Closed::Page)));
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
        assert!(names_window("Fecha a lixeira", "Recycle Bin - File Explorer", "explorer.exe") && names_window("Fecha as configurações", "Settings", "ApplicationFrameHost.exe"));
        assert!(!names_window("Fecha a lixeira", "Downloads - File Explorer", "explorer.exe"));
    }
}

#[cfg(test)]
mod live_splitting {
    #[test]
    fn people_join_orders_in_many_ways() {
        let split = |t: &str| super::parts(t).into_iter().map(|p| p.text).collect::<Vec<_>>();
        assert_eq!(split("Jarvis eu preciso que você abra o Discord e aí você entra no servidor do trabalho"), ["Jarvis eu preciso que você abra o Discord", "entra no servidor do trabalho"]);
        assert_eq!(split("Abre o Discord em seguida abre o Paint"), ["Abre o Discord", "abre o Paint"]);
        assert_eq!(split("Abre o Discord daí abre o Paint").len(), 2);
        // What is to be written stays whole, and "pra você" keeps its "você".
        assert_eq!(split("Escreve que eu cheguei e você entra depois").len(), 1);
        assert_eq!(split("Manda isso pra você e abre o Paint"), ["Manda isso pra você", "abre o Paint"]);
        assert_eq!(split("abre o navegador brave entra no youtube procura receita de bolo"), ["abre o navegador brave", "entra no youtube", "procura receita de bolo"]);
        for one in ["abre a minha pesquisa", "escreve o João entra hoje", "abre o site onde se procura emprego", "me avisa quando o João entra no servidor", "abre o campo de pesquisa"] {
            assert_eq!(split(one).len(), 1, "{one}");
        }
    }
}

#[cfg(test)]
mod live_conditions {
    fn texts(t: &str) -> Vec<String> {
        super::parts(t).into_iter().map(|p| p.text).collect()
    }

    #[test]
    fn nothing_after_a_condition_runs_by_itself() {
        use crate::portuguese::{settled_steps, steps};
        for t in ["quando o download terminar abre a pasta", "quando o download terminar, abre a pasta", "se o discord estiver aberto, fecha o discord"] {
            assert_eq!(texts(t).len(), 1, "{t}: {:?}", texts(t));
            assert_eq!(steps(t).len(), 1, "{t}: {:?}", steps(t));
        }
        assert_eq!(steps("abre o youtube e quando o vídeo acabar fecha a aba"), ["abre o youtube", "quando o vídeo acabar fecha a aba"]);
        assert_eq!(settled_steps("quando o download terminar abre a pasta e"), Vec::<String>::new());
        assert_eq!(crate::portuguese::condition_at("entra no canal e se inscreve"), None);
    }

    #[test]
    fn orders_said_in_one_breath_are_apart() {
        assert_eq!(texts("abre o bloco de notas escreve bom dia"), ["abre o bloco de notas", "escreve bom dia"]);
        assert_eq!(texts("abre o paint desenha uma casa pinta de vermelho"), ["abre o paint", "desenha uma casa", "pinta de vermelho"]);
        assert_eq!(texts("pesquisa como desenha um gato").len(), 1);
        assert_eq!(texts("pesquisa quem pinta paredes").len(), 1);
        assert!(super::parts("me abre o steam por favor").iter().all(|p| p.asks));
        assert_eq!(crate::portuguese::steps("eu quero abrir o chrome e entrar no gmail"), ["abrir o chrome", "entrar no gmail"]);
    }
}

#[cfg(test)]
mod english_names {
    #[test]
    fn english_buttons_are_written_as_the_screen_has_them() {
        for (heard, is) in [("clique no leitest", "clique no Latest"), ("clica no setins.", "clica no Settings."), ("abre as relises", "abre as Releases"), ("tomei leiteste hoje", "tomei leiteste hoje")] {
            assert_eq!(super::fix_names(heard), is);
        }
    }
}

#[cfg(test)]
mod ai_heard {
    #[test]
    fn ia_is_not_taken_for_two_articles() {
        for (heard, is) in [
            ("Mande, eu conversando com a A.", "Mande, eu conversando com a IA."),
            ("eu conversando com um a.", "eu conversando com uma IA."),
            ("pergunta pra essa ia o que ela acha", "pergunta pra essa IA o que ela acha"),
            ("fala com a i a agora", "fala com a IA agora"),
            ("eu ia sair", "eu ia sair"),
            ("manda um a", "manda um a"),
            ("a opção a.", "a opção a."),
            ("um a um eles saíram", "um a um eles saíram"),
        ] {
            assert_eq!(super::fix_names(heard), is);
        }
        assert!(!crate::portuguese::is_unfinished(&super::fix_names("eu conversando com a A.")));
    }

    #[test]
    fn closing_and_going_deaf_are_understood() {
        for text in ["Fecha o BUA", "Jarvis, desliga o BUA Dive", "Fecha o programa BUA Dive."] {
            assert!(super::is_quit(text), "{text}");
        }
        for text in ["Para de ouvir", "BUA, pare de me escutar, por favor.", "Desativa o modo de voz", "Sai do modo voz"] {
            assert!(super::is_voice_off(text), "{text}");
        }
        for text in ["Desliga o microfone", "Fecha o bloco de notas", "Para de desenhar", "Para tudo"] {
            assert!(!super::is_voice_off(text) && !super::is_quit(text), "{text}");
        }
    }

    #[test]
    fn a_request_is_complete_when_the_user_moves_on() {
        for said in ["pesquise gatos persas no youtube e depois", "Abre o bloco de notas, e em seguida"] {
            assert_eq!(super::settled_parts(said).len(), 1, "{said}");
        }
        for said in ["pesquise gatos persas", "pesquise gatos e cachorros", "me lembra de ligar depois"] {
            assert!(super::settled_parts(said).is_empty(), "{said}");
        }
        assert!(super::parts("quero saber o preço do dólar hoje")[0].asks);
        assert!(!super::parts("quero vermelho")[0].asks);
        assert_eq!(super::taken_back_midway("abre o Discord aliás, abre o Spotify").map(|t| t.to_lowercase()).as_deref(), Some("abre o spotify"));
    }
}
