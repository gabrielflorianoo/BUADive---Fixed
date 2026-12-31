//! Portuguese commands rewritten into the short English forms the local shortcuts
//! already understand, so common requests run without waiting for a model.
//!
//! Only whole commands with one clear meaning are rewritten. Anything else returns
//! `None` and goes to the selected model as spoken.

pub(crate) const FILLERS: &[&str] = &[
    "por favor", "por gentileza", "eu quero que voce", "eu queria que voce", "quero que voce", "gostaria que voce", "eu gostaria que voce",
    "preciso que voce", "eu preciso que voce", "da pra voce", "da para voce", "da pra", "da para", "tem como voce", "tem como",
    "voce pode", "voce consegue", "sera que voce pode", "voce poderia", "pode", "poderia", "consegue",
    "jarvis", "bua dive", "agora", "entao", "ai", "ei", "olha so", "escuta", "oi", "ok", "okay", "ta", "ta bom", "bom", "beleza", "certo", "hum", "ah", "e",
];
/// "Quero abrir o YouTube": an order only with the infinitive behind it.
const WISHES: &[&str] = &["eu quero", "quero", "eu queria", "queria", "gostaria de", "eu gostaria de", "preciso", "eu preciso", "vamos", "bora"];
const TRAILERS: &[&str] = &["por favor", "por gentileza", "pra mim", "para mim", "ai", "agora", "aqui", "entao"];

/// "colar" and "cola" are the same order. Infinitives become the form listed below.
const INFINITIVES: &[(&str, &str)] = &[
    ("abrir", "abre"), ("iniciar", "inicia"), ("acessar", "acessa"), ("entrar", "entra"), ("ir", "vai"),
    ("pesquisar", "pesquisa"), ("procurar", "procura"), ("buscar", "busca"), ("tocar", "toca"), ("colocar", "coloca"),
    ("botar", "bota"), ("clicar", "clica"), ("apertar", "aperta"), ("rolar", "rola"), ("descer", "desce"), ("subir", "sobe"),
    ("voltar", "volta"), ("fechar", "fecha"), ("atualizar", "atualiza"), ("recarregar", "recarrega"), ("copiar", "copia"),
    ("colar", "cola"), ("recortar", "recorta"), ("selecionar", "seleciona"), ("salvar", "salva"), ("desfazer", "desfaz"),
    ("refazer", "refaz"), ("aumentar", "aumenta"), ("diminuir", "diminui"), ("abaixar", "abaixa"), ("pausar", "pausa"),
    ("continuar", "continua"), ("pular", "pula"), ("passar", "passa"), ("tirar", "tira"), ("sair", "sai"), ("mutar", "muta"),
    ("minimizar", "minimiza"), ("maximizar", "maximiza"), ("dar", "da"), ("digitar", "digita"), ("escrever", "escreve"),
    ("mandar", "manda"), ("enviar", "envia"), ("ler", "le"), ("ver", "ve"), ("mostrar", "mostra"), ("resumir", "resume"),
    ("baixar", "baixa"), ("comprar", "compra"), ("curtir", "curte"), ("comentar", "comenta"), ("apagar", "apaga"),
    ("excluir", "exclui"), ("focar", "foca"), ("desenhar", "desenha"), ("pintar", "pinta"), ("colorir", "colore"), ("responder", "responde"),
    ("dizer", "diz"), ("falar", "fala"), ("calcular", "calcula"), ("somar", "some"), ("contar", "conte"), ("organizar", "organiza"), ("limpar", "limpa"),
    ("mover", "move"), ("renomear", "renomeia"), ("instalar", "instala"), ("desinstalar", "desinstala"), ("configurar", "configura"), ("ligar", "liga"),
    ("desligar", "desliga"), ("marcar", "marque"), ("agendar", "agende"), ("lembrar", "lembra"), ("verificar", "verifica"), ("conferir", "confere"),
    ("analisar", "analisa"), ("comparar", "compara"), ("corrigir", "corrige"), ("melhorar", "melhora"), ("mudar", "muda"), ("trocar", "troca"),
    ("adicionar", "adiciona"), ("remover", "remove"), ("inserir", "insere"), ("preencher", "preenche"), ("girar", "gira"), ("arrastar", "arrasta"),
    ("jogar", "joga"), ("testar", "testa"), ("executar", "executa"), ("rodar", "roda"), ("compartilhar", "compartilha"), ("encerrar", "encerra"),
    ("informar", "informa"), ("descobrir", "descobre"), ("achar", "acha"), ("encontrar", "encontra"), ("olhar", "olha"), ("ouvir", "ouve"),
    ("assistir", "assiste"), ("montar", "monta"), ("gerar", "gera"), ("anotar", "anota"), ("listar", "liste"), ("avisar", "avisa"),
    ("perguntar", "pergunta"), ("chamar", "chama"), ("publicar", "publica"), ("postar", "posta"), ("deletar", "deleta"), ("terminar", "termina"),
    ("finalizar", "finaliza"), ("pagar", "paga"), ("escolher", "escolhe"), ("reescrever", "reescreve"), ("criar", "cria"), ("fazer", "faz"), ("explicar", "explica"), ("traduzir", "traduz"),
];

const OPEN: &[&str] = &[
    "abra", "abre", "inicie", "inicia", "acesse", "acessa", "entre em", "entra em", "entre no",
    "entra no", "entre na", "entra na", "entre la no", "entra la no", "entre la na", "entra la na", "vai la no", "va la no", "vai la na", "va la na",
    "vai por o", "vai por a", "vai na", "va na", "vai em", "va em", "vai ate", "va ate", "vai para", "va para", "vai pro", "vai pra", "va pro", "va pra", "vai no", "va no",
];
const SEARCH: &[&str] = &["pesquise", "pesquisa", "procure", "procura", "busque", "busca"];
const PLAY: &[&str] = &["toque", "toca", "coloque", "coloca", "bote", "bota", "ponha", "poe", "assista", "assiste"];
const CLICK: &[&str] = &["clique", "clica", "aperte", "aperta"];
const SELECT: &[&str] = &["clique", "clica", "aperte", "aperta", "selecione", "seleciona", "foque", "foca", "mude para", "muda para"];
/// "este", "nesse": they only point at what is named next.
const POINTERS: &[&str] = &[
    "este", "esta", "esse", "essa", "aquele", "aquela", "neste", "nesta", "nesse", "nessa", "naquele", "naquela", "desse", "dessa", "deste",
    "desta", "ao", "pro", "pra",
];
/// "Mostra o Discord", "troca para o YouTube". "Muda para" is in [`SELECT`] too, for browsers.
const SHOW: &[&str] = &[
    "mostre", "mostra", "me mostra", "me mostre", "troque para", "troca para", "troca pro", "troca pra", "mude para", "muda para", "muda pro", "muda pra",
    "alterne para", "alterna para", "passa para", "passe para",
];
/// "Volta à página do X", but not "volta a fita".
const BACK_AT: &[&str] = &["volta a", "volte a", "volta ao", "volte ao", "volta no", "volte no", "volta na", "volte na"];
const PROGRAMS: &[&str] = &["navegador", "browser", "aplicativo", "app", "programa", "janela"];
const PAGES: &[&str] = &["site", "pagina", "aba", "guia"];
const BROWSERS: &[&str] = &[
    "brave", "google chrome", "chrome", "microsoft edge", "edge", "firefox", "mozilla firefox", "opera", "opera gx", "vivaldi",
];
/// Sites that open by name but have no search page in [`SITES`].
const WEB_NAMES: &[&str] = &[
    "whatsapp", "gmail", "instagram", "netflix", "twitch", "chatgpt", "claude", "gemini", "facebook", "tiktok", "pinterest", "twitter",
    "linkedin", "notion", "figma", "google drive", "google maps", "google docs", "g1", "uol", "x",
];
/// Programs that people switch to by name.
const APPS: &[&str] = &["discord", "notepad", "spotify", "telegram", "steam", "minecraft", "roblox studio", "blender", "paint", "word", "excel", "powerpoint", "obs", "calculadora", "bloco de notas", "vscode", "vs code"];
/// "que já está aberto", also while it is still being said.
const STATE: &[&str] = &[
    "que", "ja", "esta", "esse", "e", "ta", "estava", "em", "aberto", "aberta", "ai", "aqui", "la", "eu", "deixei", "abri", "tenho", "embaixo", "minimizado",
    "minimizada", "no", "na", "computador", "tela", "agora", "mesmo",
];
const ARTICLES: &[&str] = &["o", "a", "os", "as", "um", "uma", "meu", "minha", "meus", "minhas", "no", "na", "do", "da", "em", "por"];

/// Verbs that show a second instruction follows, so the phrase isn't one command.
pub(crate) const NEXT_STEP: &[&str] = &[
    "abra", "abre", "clique", "clica", "toque", "toca", "coloque", "coloca", "escreva", "escreve", "digite", "digita",
    "mande", "manda", "envie", "envia", "feche", "fecha", "copie", "copia", "cole", "cola", "baixe", "baixa", "leia", "le",
    "resuma", "resume", "me", "depois", "pesquise", "pesquisa", "procure", "procura", "selecione", "seleciona", "entre", "entra",
    "salve", "salva", "mostre", "mostra", "veja", "ve", "role", "rola", "compre", "compra", "curta", "curte", "comente", "comenta",
    "apague", "apaga", "exclua", "exclui", "crie", "cria", "faca", "faz", "explique", "explica", "traduza", "traduz",
    "desca", "desce", "suba", "sobe", "volte", "volta", "recorte", "recorta", "minimize", "minimiza", "maximize", "maximiza",
    "acesse", "acessa", "vai", "va", "inicie", "inicia", "aumente", "aumenta", "diminua", "diminui", "abaixe", "abaixa", "pause", "pausa", "aperte", "aperta", "atualize", "atualiza", "bote", "bota",
];

pub(crate) const JOINERS: &[&str] = &["e", "depois", "entao", "ai", "dai", "ja", "tambem"];

const BARE_VERBS: &[&str] = &[
    "pesquise", "pesquisa", "procure", "busque", "clique", "clica", "escreva", "digite", "digita", "mande", "abra", "abre", "selecione", "entra", "acesse", "acessa",
];
const REQUIREMENTS: &[&str] = &[
    "precisa ser", "precisa ter", "precisa estar", "tem que", "tem de", "deve ser", "deve ter", "que seja", "que sejam", "que tenha",
    "que custe", "que custem", "nao quero", "nao pode", "nao precisa", "eu quero", "eu nao quero", "so quero", "quero que", "no maximo", "no minimo",
    "de preferencia", "ordena", "ordene", "filtra", "filtre", "exceto", "sem ser",
];

/// Conditions only before an amount: "até 5 mil", but not "de São Paulo até o Rio".
const LIMITS: &[&str] = &["ate", "abaixo de", "acima de", "menos de", "mais de", "a partir de"];
const AMOUNTS: &[&str] = &[
    "r$", "$", "us$", "um", "dois", "duas", "tres", "quatro", "cinco", "seis", "sete", "oito", "nove", "dez", "quinze", "vinte", "trinta",
    "quarenta", "cinquenta", "sessenta", "setenta", "oitenta", "noventa", "cem", "cento", "duzentos", "trezentos", "quatrocentos",
    "quinhentos", "seiscentos", "setecentos", "oitocentos", "novecentos", "mil",
];

#[derive(Clone)]
pub(crate) struct Words {
    pub(crate) spoken: Vec<String>,
    pub(crate) plain: Vec<String>,
}

impl Words {
    pub(crate) fn new(text: &str) -> Self {
        // How recognizers write names said with a Brazilian accent.
        let heard = |w: String| match fold(&w).as_str() {
            "ibei" | "ibay" | "ibey" | "ebei" | "ebey" | "ib" | "ibe" => "ebay".to_owned(),
            "xopi" | "shopi" | "xope" | "shoppe" => "shopee".to_owned(),
            "iutube" | "iutubi" | "youtub" => "youtube".to_owned(),
            // The precise model drops letters while the sentence is still being said.
            "abri" | "abrire" | "abrr" => "abrir".to_owned(),
            "cicar" | "clicr" => "clicar".to_owned(),
            "cic" | "clic" => "clica".to_owned(),
            "entrr" => "entrar".to_owned(),
            "est" | "ese" | "ness" | "nese" | "nes" | "ess" => "esse".to_owned(),
            "navegado" | "navegadore" => "navegador".to_owned(),
            "poder" | "podia" => "pode".to_owned(),
            "wikpedia" | "wikipidia" | "uiquipedia" => "wikipedia".to_owned(),
            "uatsap" | "uotsap" | "zap" | "zapzap" | "whats" => "whatsapp".to_owned(),
            _ => w,
        };
        let spoken: Vec<String> = text
            .split_whitespace()
            .map(|w| w.trim_matches(|c: char| matches!(c, '.' | ',' | '!' | '?' | ';' | '…')).to_lowercase())
            .filter(|w| !w.is_empty())
            .map(heard)
            .collect();
        let plain: Vec<String> = spoken
            .iter()
            .map(|w| {
                let w = fold(w);
                INFINITIVES.iter().find(|(verb, _)| *verb == w).map_or(w, |(_, base)| (*base).to_owned())
            })
            .collect();
        let mut words = Self { spoken, plain };
        // The fast recognizer has no "Brave" and writes what sounds like it.
        for i in 1..words.plain.len() {
            if words.plain[i - 1] == "navegador" && matches!(words.plain[i].as_str(), "grave" | "breve" | "bravo" | "greve" | "brava") {
                words.spoken[i] = "brave".into();
                words.plain[i] = "brave".into();
            }
        }
        words
    }

    /// Where this instruction ends and the next one starts: "… e cola", "… pesquise por",
    /// "… precisa ser até".
    fn next_instruction(&self) -> Option<(usize, usize)> {
        let word = |i: usize| self.plain.get(i).map(String::as_str).unwrap_or_default();
        let searching = self.after(SEARCH).is_some();
        (1..self.plain.len()).find_map(|i| {
            if JOINERS.contains(&word(i)) {
                let next = i + self.plain[i..].iter().take_while(|w| JOINERS.contains(&w.as_str())).count();
                if NEXT_STEP.contains(&word(next)) || self.requirement_at(next) {
                    return Some((i, next));
                }
            }
            // Live text has no commas. These verbs hardly ever follow a name by accident.
            let verb = i >= 2 && BARE_VERBS.contains(&word(i)) && !ARTICLES.contains(&word(i - 1)) && word(i - 1) != "de";
            // "Você poderia abrir": the polite start is no instruction of its own.
            (verb && !self.slice(0, i).is_filler() || searching && i >= 2 && self.requirement_at(i)).then_some((i, i))
        })
    }

    /// "precisa ser", "até 5 mil", "não quero": a condition, not more words to search.
    fn requirement_at(&self, i: usize) -> bool {
        let Some(rest) = self.plain.get(i..) else { return false };
        let begins = |phrase: &&&str| {
            let words: Vec<_> = phrase.split(' ').collect();
            rest.len() >= words.len() && rest.iter().zip(&words).all(|(a, b)| a == b)
        };
        REQUIREMENTS.iter().any(|r| begins(&r)) || LIMITS.iter().find(begins).is_some_and(|limit| {
            rest.get(limit.split(' ').count())
                .is_some_and(|n| n.starts_with(|c: char| c.is_ascii_digit()) || AMOUNTS.contains(&n.as_str()))
        })
    }

    pub(crate) fn slice(&self, from: usize, to: usize) -> Self {
        Self { spoken: self.spoken[from..to].to_vec(), plain: self.plain[from..to].to_vec() }
    }

    pub(crate) fn starts(&self, phrase: &str) -> Option<usize> {
        let phrase: Vec<_> = phrase.split(' ').collect();
        (self.plain.len() >= phrase.len() && self.plain.iter().zip(&phrase).all(|(a, b)| a == b))
            .then_some(phrase.len())
    }

    fn ends(&self, phrase: &str) -> Option<usize> {
        let n = phrase.split(' ').count();
        let start = self.plain.len().checked_sub(n)?;
        (self.plain[start..].join(" ") == phrase).then_some(start)
    }

    /// Longest matching phrase, returned as what comes after it.
    fn after(&self, phrases: &[&str]) -> Option<Self> {
        phrases.iter().filter_map(|p| self.starts(p)).max().map(|n| self.slice(n, self.plain.len()))
    }

    fn without_articles(mut self) -> Self {
        while self.plain.len() > 1 && ARTICLES.contains(&self.plain[0].as_str()) {
            self = self.slice(1, self.plain.len());
        }
        self
    }

    fn without_pointers(mut self) -> Self {
        while self.plain.len() > 1 && (ARTICLES.contains(&self.plain[0].as_str()) || POINTERS.contains(&self.plain[0].as_str())) {
            self = self.slice(1, self.plain.len());
        }
        self
    }

    /// "Abre de novo o X", "abre o X de novo".
    fn without_again(mut self) -> Self {
        const AGAIN: &[&str] = &["de novo", "novamente", "outra vez"];
        if let Some(rest) = self.after(AGAIN).filter(|r| !r.plain.is_empty()) {
            self = rest;
        }
        match AGAIN.iter().filter_map(|p| self.ends(p)).min().filter(|n| *n > 0) {
            Some(n) => self.slice(0, n),
            None => self,
        }
    }

    /// Leaves out "que já está aberto" and what was said of it so far.
    fn without_state(self) -> Self {
        let end = (1..self.plain.len()).find(|&i| {
            let rest = &self.plain[i..];
            let begins = match rest[0].as_str() {
                "aberto" | "aberta" | "ja" | "que" => true,
                "em" => rest.get(1).is_some_and(|w| w.starts_with("abert")),
                _ => false,
            };
            begins && rest.iter().all(|w| STATE.contains(&w.as_str()))
        });
        let end = end.unwrap_or(self.plain.len());
        self.slice(0, end)
    }

    /// Reduces "este navegador Brave que já está aberto" to "brave" and "o site da Wikipédia" to
    /// "wikipedia". Also tells whether the words said that it is a program.
    fn named_thing(self) -> (Self, bool) {
        let mut thing = self.without_state().without_pointers();
        let mut program = false;
        while thing.plain.len() > 1 && PROGRAMS.contains(&thing.plain[0].as_str()) {
            let name = thing.slice(1, thing.plain.len());
            let named = name.after(&["chamado", "chamada"]).unwrap_or(name).without_pointers();
            // "navegador da web" and "navegador de internet" name no program.
            if matches!(named.plain().as_str(), "web" | "internet") {
                return (thing.slice(0, 1), true);
            }
            program = true;
            thing = named;
        }
        if thing.plain.len() > 1 && PAGES.contains(&thing.plain[0].as_str()) {
            let name = thing.slice(1, thing.plain.len()).without_pointers();
            if site(&name.plain()).is_some() || WEB_NAMES.contains(&name.plain().as_str()) {
                thing = name;
            }
        }
        (thing, program)
    }

    pub(crate) fn trimmed(mut self) -> Self {
        loop {
            let before = self.plain.len();
            // Keep at least one word: "agora" alone is not a filler for nothing.
            if let Some(n) = FILLERS.iter().filter_map(|p| self.starts(p)).max().filter(|n| *n < before) {
                self = self.slice(n, before);
            }
            if let Some(n) = WISHES.iter().filter_map(|p| self.starts(p)).max().filter(|n| self.spoken.get(*n).is_some_and(|w| INFINITIVES.iter().any(|(verb, _)| *verb == fold(w)))) {
                self = self.slice(n, self.plain.len());
            }
            let len = self.plain.len();
            if let Some(n) = TRAILERS.iter().filter_map(|p| self.ends(p)).min().filter(|n| *n > 0) {
                self = self.slice(0, n);
            }
            if self.plain.len() == before && len == before {
                return self;
            }
        }
    }

    pub(crate) fn is_filler(&self) -> bool {
        self.plain.is_empty() || FILLERS.iter().filter_map(|p| self.starts(p)).any(|n| self.slice(n, self.plain.len()).is_filler())
    }

    pub(crate) fn plain(&self) -> String {
        self.plain.join(" ")
    }

    pub(crate) fn spoken(&self) -> String {
        self.spoken.join(" ")
    }

    fn has_next_step(&self) -> bool {
        self.plain.windows(2).any(|w| matches!(w[0].as_str(), "e" | "depois" | "entao") && NEXT_STEP.contains(&w[1].as_str()))
    }
}

/// "Abrir", "fechar": the form that also stands on buttons. Expects a folded word.
pub(crate) fn is_infinitive(word: &str) -> bool {
    INFINITIVES.iter().any(|(verb, _)| *verb == word)
}

/// "Página" as "pagina". Expects lower case.
pub fn fold(word: &str) -> String {
    word.chars()
        .map(|c| match c {
            'á' | 'à' | 'â' | 'ã' => 'a',
            'é' | 'ê' => 'e',
            'í' => 'i',
            'ó' | 'ô' | 'õ' => 'o',
            'ú' | 'ü' => 'u',
            'ç' => 'c',
            c => c,
        })
        .collect()
}

/// The English form of one complete Portuguese command.
fn raises(verb: &str) -> bool { matches!(verb, "aumenta" | "aumente" | "sobe" | "suba") }

fn lowers(verb: &str) -> bool { matches!(verb, "diminui" | "diminua" | "abaixa" | "abaixe" | "reduz" | "reduza" | "baixa") }

pub fn canonical(text: &str) -> Option<String> {
    let words = Words::new(text).trimmed();
    if words.plain.is_empty() || words.plain.len() > 24 {
        return None;
    }
    let plain = words.plain();
    if let Some(fixed) = shortcut(&plain) {
        return Some(fixed.into());
    }
    if crate::speech::closes_this_page(&words) {
        return Some("close tab".into());
    }
    if let Some(command) = with_number(&words) {
        return Some(command);
    }
    if let Some(command) = tabs(&words) {
        return Some(command);
    }
    if let Some(command) = move_bar(&plain) {
        return Some(command);
    }
    if let Some(command) = search(&words) {
        return Some(command);
    }
    // "Clica nesse navegador Brave" and "seleciona o Brave" bring the program to the front.
    if let Some(rest) = words.after(SELECT).map(Words::without_state).filter(|r| !r.has_next_step() && !r.plain.iter().any(|w| w == "e")) {
        let (thing, program) = rest.named_thing();
        let name = thing.plain();
        if BROWSERS.contains(&name.as_str()) || program && !PROGRAMS.contains(&name.as_str()) && thing.plain.len() <= 4 {
            return Some(format!("open {}", place(&name).map_or_else(|| thing.spoken(), str::to_owned)));
        }
        if matches!(name.as_str(), "navegador" | "browser") {
            return Some("open browser".into());
        }
    }
    // "Bota no YouTube", "põe a Netflix".
    if let Some(rest) = words.after(&["coloque", "coloca", "bote", "bota", "ponha", "poe", "assista", "assiste"]) {
        let name = rest.without_articles().plain();
        if name != "x" && (site(&name).is_some_and(|s| !matches!(s.names[0], "google")) || WEB_NAMES.contains(&name.as_str()) || matches!(name.as_str(), "spotify" | "discord")) {
            return Some(format!("open {}", place(&name).unwrap_or(&name)));
        }
    }
    if let Some(rest) = words.after(CLICK) {
        if rest.has_next_step() || rest.plain.iter().any(|w| w == "e") {
            return None;
        }
        let mut target = rest.without_articles();
        if let Some(n) = ["botao de", "botao do", "botao", "link", "aba", "icone do", "icone de", "icone"]
            .iter().filter_map(|p| target.starts(p)).max().filter(|n| *n < target.plain.len())
        {
            target = target.slice(n, target.plain.len()).without_articles();
        }
        // "clica" or "clica ali" says nothing about what to click.
        return (!matches!(target.plain().as_str(), "" | "ali" | "la" | "nele" | "nela" | "nisso" | "isso" | "em" | "no" | "na" | "esse" | "nesse" | "nessa"))
            .then(|| format!("click {}", target.spoken()));
    }
    for (phrases, english) in [
        (&["onde esta", "onde fica", "mostra onde esta", "mostre onde esta", "me mostra onde esta", "cade"][..], "where is "),
        (&["volta para", "volte para", "volta pro", "volta pra", "volte pro", "volte pra"][..], "go back to "),
        (BACK_AT, "go back to "),
        (SHOW, "go back to "),
    ] {
        if let Some(rest) = words.after(phrases) {
            let rest = rest.without_articles();
            if rest.plain.is_empty() || rest.has_next_step() {
                return None;
            }
            // "Volta para a página do X" names the X. "Mostra as notas" may mean anything, so
            // showing needs a name that is known.
            let (named, _) = if english == "go back to " { rest.clone().named_thing() } else { (rest.clone(), false) };
            let known = is_known(&named.plain());
            if !known && (phrases == SHOW || phrases == BACK_AT) {
                continue;
            }
            let rest = if known { named } else { rest };
            let name = place(&rest.plain()).map_or_else(|| rest.spoken(), str::to_owned);
            return Some(format!("{english}{name}"));
        }
    }
    // "Vai pro Discord" is often written "vai por Discord". "Vai por ali" is not a program.
    let rest = words.after(OPEN).or_else(|| words.after(&["vai por", "va por"]).filter(|r| is_known(&r.plain())))?.without_again().without_state();
    if rest.has_next_step() || rest.plain.iter().any(|w| w == "e") {
        return None;
    }
    let (target, _) = rest.named_thing();
    if target.plain.is_empty() || (target.plain.len() == 1 && ARTICLES.contains(&target.plain[0].as_str())) {
        return None;
    }
    Some(format!("open {}", place(&target.plain()).map_or_else(|| target.spoken(), str::to_owned)))
}

/// Splits "abre o eBay, pesquisa carros antigos, até 5 mil" into its instructions.
/// Every one stands alone: the second becomes "pesquisa carros antigos no ebay".
pub fn steps(text: &str) -> Vec<String> {
    split(text)
}

/// Like [`steps`], but opening a site only to search it is a single step.
pub fn direct_steps(text: &str) -> Vec<String> {
    let mut steps = steps(text);
    if steps.len() > 1 && opened_site(&steps[0]).is_some_and(|site| searched_site(&steps[1]) == Some(site)) {
        steps.remove(0);
    }
    steps
}

/// Steps of an unfinished sentence that can no longer change: the user already moved on.
pub fn settled_steps(partial: &str) -> Vec<String> {
    settled(partial, false)
}

/// Like [`settled_steps`]. With `started`, the first step already ran, so none is left out.
pub fn settled(partial: &str, started: bool) -> Vec<String> {
    let mut steps = split(partial);
    steps.pop();
    runnable(partial, steps, started)
}

/// Like [`settled`] once the user paused, so the last step counts too.
pub fn paused_steps(text: &str, started: bool) -> Vec<String> {
    runnable(text, split(text), started)
}

/// Orders that only change what is on view or how loud it is. Nothing is written, sent or
/// lost, so they run while the sentence goes on, without the model.
pub fn is_instant(text: &str) -> bool {
    canonical(text).is_some_and(|c| {
        c.starts_with("scroll ") || c.starts_with("go to tab ") || c.starts_with("volume to ") || c.starts_with("volume by ") || matches!(c.as_str(),
            "raise the volume a bit" | "lower the volume a bit" | "reset zoom" | "go back" | "go forward" | "refresh page" | "new tab" | "next tab" | "previous tab" | "reopen tab" | "zoom in" | "zoom out"
                | "raise the volume" | "lower the volume" | "next song" | "previous song" | "minimize window" | "maximize window" | "show desktop")
    })
}

fn is_volume(text: &str) -> bool {
    canonical(text).is_some_and(|c| c.contains("brightness") || c.starts_with("raise the volume") || c.starts_with("lower the volume") || c.starts_with("volume to ") || c.starts_with("volume by "))
}

/// Like [`is_instant`], for the words being said right now. "Desce" may become "desce o
/// volume", and "volta a página" or "minimiza a janela" may go on to name another one.
pub fn is_instant_now(text: &str) -> bool {
    Words::new(text).trimmed().plain.len() >= 2 && is_instant(text) && canonical(text).is_some_and(|c| {
        !matches!(c.as_str(), "go back" | "reopen tab" | "minimize window" | "maximize window" | "show desktop")
    }) && !is_volume(text)
}

fn runnable(partial: &str, mut steps: Vec<String>, started: bool) -> Vec<String> {
    // Keep only what may run mid-sentence: opening, searching a site and changing the view.
    let last = steps.len().saturating_sub(1);
    let local = steps.iter().enumerate()
        // "Abaixa o som" may go on with "do vídeo", which is another volume. The last words wait.
        .take_while(|(i, s)| is_instant(s) && !(*i == last && is_volume(s)) || canonical(s).is_some_and(|c| c.starts_with("open ") || c.starts_with("search ")))
        .count();
    steps.truncate(local);
    // Google and YouTube home pages are useless when a search comes next.
    if !started && steps.first().is_some_and(|s| matches!(opened_site(s), Some("google" | "youtube"))) {
        let all = split(partial);
        if all.get(1).is_some_and(|next| Words::new(next).after(SEARCH).is_some()) {
            steps.remove(0);
        }
    }
    steps
}

/// The name at the start of an unfinished sentence, when nobody extends it into another
/// one. Trust it only after the live text stays the same for a moment.
/// The site and words of a search, to be shown in the site's box while it is still being said.
pub fn search_so_far(part: &str) -> Option<(&'static str, String)> {
    let command = canonical(part)?;
    [("youtube", "search youtube for "), ("google", "search google for ")].into_iter()
        .find_map(|(site, start)| command.strip_prefix(start).map(|words| (site, words.to_string())))
}

pub fn named_app(partial: &str) -> Option<String> {
    const WHOLE_NAMES: &[&str] = &[
        "calculator", "notepad", "whatsapp", "spotify", "discord", "gmail", "github", "instagram", "netflix",
        "twitch", "chatgpt", "telegram", "facebook", "gerenciador de tarefas", "file explorer", "painel de controle",
        "brave", "google chrome", "firefox", "microsoft edge", "vivaldi", "tiktok", "pinterest", "linkedin", "reddit",
        "https://pt.wikipedia.org/", "https://www.ebay.com/", "https://www.mercadolivre.com.br/", "https://www.olx.com.br/", "https://shopee.com.br/",
    ];
    let command = Words::new(partial).spoken();
    canonical(&command)?.strip_prefix("open ").is_some_and(|t| WHOLE_NAMES.contains(&t)).then_some(command)
}

/// What the last part of an unfinished sentence opens, if it is a name that may still grow:
/// "YouTube" into "YouTube Music". Safe once more speech followed and the name stayed.
pub fn growing_name(partial: &str) -> Option<String> {
    let last = split(partial).pop()?;
    let command = canonical(&last)?;
    let name = command.strip_prefix("open ")?;
    (matches!(name, "youtube" | "google" | "chrome" | "browser" | "edge" | "opera") || name.starts_with("https://www.amazon") && !name.contains('?'))
        .then_some(last)
}

/// Every part of an unfinished sentence that may run now. `started` as in [`settled`].
pub fn ready_steps(partial: &str, started: bool) -> Vec<String> {
    let mut ready = settled(partial, started);
    let all = split(partial);
    if let Some(last) = all.last().filter(|_| ready.len() + 1 == all.len()).and_then(|s| named_app(s)) {
        ready.push(last);
    }
    ready
}

/// True when the words ask for something to be opened, clicked or searched, so listening
/// closely before the sentence ends can pay off.
pub fn may_act_early(partial: &str) -> bool {
    split(partial).iter().any(|step| {
        let words = Words::new(step).trimmed();
        words.after(OPEN).is_some() || words.after(SEARCH).is_some() || words.after(SELECT).is_some() || is_instant(step)
    })
}

/// Where a condition begins: "quando o download terminar, abre a pasta". What follows waits for it,
/// so none of it may run by itself.
pub fn condition_at(text: &str) -> Option<usize> {
    const BEFORE: &[&str] = &["jarvis", "bua", "dive", "ai", "ei", "entao", "mas", "por", "favor", "ah", "olha"];
    // "Se inscreve no canal" asks for something right away.
    const REFLEXIVE: &[&str] = &["inscreve", "inscreva", "cadastra", "cadastre", "loga", "logue", "registra", "registre", "conecta", "conecte", "junta", "junte"];
    let all: Vec<(usize, String, bool)> = text.split_whitespace()
        .map(|w| (w.as_ptr() as usize - text.as_ptr() as usize, fold(&w.to_lowercase()).chars().filter(|c| c.is_alphanumeric()).collect(), w.ends_with([',', ';', '.', '!', '?'])))
        .collect();
    let word = |i: usize| all.get(i).map_or("", |w| w.1.as_str());
    (0..all.len()).find(|&i| {
        let starts = i == 0 || all[i - 1].2 || JOINERS.contains(&word(i - 1)) || all[..i].iter().all(|w| BEFORE.contains(&w.1.as_str()));
        let condition = match word(i) {
            "quando" | "caso" => true,
            "se" => !REFLEXIVE.contains(&word(i + 1)),
            "assim" | "logo" => word(i + 1) == "que",
            "depois" => word(i + 1) == "que",
            _ => false,
        };
        starts && condition
    }).map(|i| all[i].0)
}

fn split(text: &str) -> Vec<String> {
    if let Some(at) = condition_at(text) {
        let mut head: Vec<&str> = text[..at].split_whitespace().collect();
        while head.last().is_some_and(|w| JOINERS.contains(&fold(&w.to_lowercase()).trim_end_matches([',', ';', '.']))) {
            head.pop();
        }
        let mut out = split(&head.join(" "));
        out.push(text[at..].trim().to_string());
        return out;
    }
    // Commas from the final transcript separate instructions too. Live text has none.
    let mut out: Vec<String> = Vec::new();
    let mut site = None;
    for part in text.split([',', ';']) {
        let mut rest = Words::new(part);
        while !rest.plain.is_empty() {
            let joined = rest.plain.iter().take_while(|w| JOINERS.contains(&w.as_str())).count();
            if joined < rest.plain.len() {
                rest = rest.slice(joined, rest.plain.len());
            }
            let (end, next) = rest.next_instruction().unwrap_or((rest.plain.len(), rest.plain.len()));
            let step = rest.slice(0, end);
            rest = rest.slice(next, rest.plain.len());
            // "Jarvis," and "por favor" are no steps.
            // "Eu quero", before "abrir o Chrome".
            if step.is_filler() || step.plain.iter().all(|w| matches!(w.as_str(), "eu" | "quero" | "queria" | "preciso" | "voce" | "pode" | "que" | "gostaria" | "de")) {
                continue;
            }
            // "Abre o WhatsApp e o Twitter": one verb for both.
            let both = step.after(OPEN).and_then(|names| {
                let all: Vec<Words> = names.plain.iter().enumerate().filter(|(_, w)| *w == "e").map(|(i, _)| i).chain([names.plain.len()])
                    .scan(0, |from, to| { let part = names.slice(*from, to); *from = to + 1; Some(part) }).collect();
                (all.len() > 1 && all.iter().all(|n| is_known(&n.clone().named_thing().0.plain()))).then_some(all)
            });
            if let Some(all) = both {
                site = None;
                out.extend(all.iter().map(|n| format!("abre {}", n.spoken())));
                continue;
            }
            let mut spoken = step.spoken();
            if let (Some(name), true) = (site, step.after(SEARCH).is_some() && searched_site(&spoken).is_none()) {
                spoken = format!("{spoken} no {name}");
            }
            site = opened_site(&spoken).or_else(|| searched_site(&spoken)).or(site);
            out.push(spoken);
        }
    }
    out
}

struct Site {
    names: &'static [&'static str],
    home: &'static str,
    /// Results page, with `{}` for the words. Spaces become `+`, or `-` where noted.
    results: &'static str,
    dashes: bool,
}

const SITES: &[Site] = &[
    Site { names: &["youtube"], home: "youtube", results: "https://www.youtube.com/results?search_query={}", dashes: false },
    Site { names: &["google", "navegador", "chrome", "google chrome", "internet", "web"], home: "google", results: "https://www.google.com/search?q={}", dashes: false },
    Site { names: &["ebay", "e bay"], home: "https://www.ebay.com/", results: "https://www.ebay.com/sch/i.html?_nkw={}", dashes: false },
    Site { names: &["amazon"], home: "https://www.amazon.com.br/", results: "https://www.amazon.com.br/s?k={}", dashes: false },
    Site { names: &["mercado livre", "mercadolivre"], home: "https://www.mercadolivre.com.br/", results: "https://lista.mercadolivre.com.br/{}", dashes: true },
    Site { names: &["olx"], home: "https://www.olx.com.br/", results: "https://www.olx.com.br/brasil?q={}", dashes: false },
    Site { names: &["shopee"], home: "https://shopee.com.br/", results: "https://shopee.com.br/search?keyword={}", dashes: false },
    Site { names: &["github"], home: "github", results: "https://github.com/search?q={}", dashes: false },
    Site { names: &["wikipedia"], home: "https://pt.wikipedia.org/", results: "https://pt.wikipedia.org/w/index.php?search={}", dashes: false },
    Site { names: &["reddit"], home: "reddit", results: "https://www.reddit.com/search/?q={}", dashes: false },
];

fn site(name: &str) -> Option<&'static Site> {
    SITES.iter().find(|s| s.names.contains(&name))
}

fn opened_site(step: &str) -> Option<&'static str> {
    let target = Words::new(step).trimmed().after(OPEN)?.named_thing().0.plain();
    site(&target).map(|s| s.names[0])
}

fn searched_site(step: &str) -> Option<&'static str> {
    let words = Words::new(step).trimmed();
    words.after(SEARCH)?;
    SITES.iter().find(|s| s.names.iter().any(|n| {
        [format!("no {n}"), format!("na {n}"), format!("pelo {n}")].iter()
            .any(|p| words.ends(p).is_some() || words.after(SEARCH).is_some_and(|r| r.starts(p).is_some()))
    })).map(|s| s.names[0])
}

/// True when the last word needs another one after it: "não tire print da", "manda para o".
/// The speaker only paused to think.
pub fn is_unfinished(text: &str) -> bool {
    const OPEN_ENDED: &[&str] = &[
        "de", "do", "da", "dos", "das", "no", "na", "nos", "nas", "em", "com", "por", "pelo", "pela", "ao", "aos", "um", "uma", "uns",
        "umas", "o", "a", "os", "as", "meu", "minha", "seu", "sua", "que", "e", "ou", "mas", "pro", "pra", "sobre", "ate", "quando", "porque",
    ];
    // "Para para para" is a stop, not the start of "para o João".
    if crate::speech::is_stop_all(text) {
        return false;
    }
    let words = Words::new(text);
    let last = words.plain.last().map(String::as_str).unwrap_or_default();
    // "Para" alone means stop, so it counts only after a few words.
    words.plain.len() >= 2 && OPEN_ENDED.contains(&last) || words.plain.len() >= 3 && last == "para"
}

/// True for a piece without a verb that finishes or corrects what was said before: "do cachorro",
/// "a foto do discord".
pub fn is_fragment(text: &str) -> bool {
    let words = Words::new(text);
    let word = |i: usize| words.plain.get(i).map(String::as_str).unwrap_or_default();
    let starts = matches!(word(0), "nele" | "nela" | "neles" | "nelas" | "dele" | "dela" | "disso" | "nisso" | "do" | "da" | "dos" | "das" | "de" | "no" | "na" | "pro" | "pra")
        || word(0) == "para" && matches!(word(1), "o" | "a" | "os" | "as" | "meu" | "minha" | "ele" | "ela")
        || matches!(word(0), "o" | "a" | "os" | "as" | "um" | "uma") && word(1) != "que";
    starts && words.plain.len() <= 7 && !words.plain.iter().any(|w| NEXT_STEP.contains(&w.as_str()) && w != "me" && w != "le")
}

/// True when a phrase already is a whole command, so waiting for more speech is pointless.
pub fn is_complete_command(text: &str) -> bool {
    canonical(text).is_some_and(|c| {
        // Names and searches can keep growing ("procura gatos no YouTube ... fofos").
        !c.starts_with("where is ") && !c.starts_with("search ") && !c.starts_with("play ") && !c.contains('?')
    })
}

/// Buttons that send, publish, buy or erase. A shortcut must never press these.
pub fn is_risky_button(label: &str) -> bool {
    let label = Words::new(label);
    label.plain.first().is_some_and(|w| {
        ["envi", "mandar", "public", "post", "coment", "compr", "pag", "exclu", "apag", "delet", "remov", "finaliz", "transfer", "confirm"]
            .iter().any(|root| w.starts_with(root))
    })
}

pub(crate) fn is_known(name: &str) -> bool {
    site(name).is_some() || WEB_NAMES.contains(&name) || APPS.contains(&name) || BROWSERS.contains(&name)
}

/// "Vai para a segunda aba", "abra as duas últimas páginas que você fechou".
fn tabs(words: &Words) -> Option<String> {
    let is = |list: &[&str], w: &String| list.contains(&w.as_str());
    let number = |w: &String| match w.as_str() {
        "uma" | "1" | "primeira" => Some(1),
        "duas" | "2" | "segunda" => Some(2),
        "tres" | "3" | "terceira" => Some(3),
        "quatro" | "4" | "quarta" => Some(4),
        "cinco" | "5" | "quinta" => Some(5),
        "sexta" => Some(6),
        "setima" => Some(7),
        "oitava" => Some(8),
        _ => None,
    };
    const REOPEN: &[&str] = &["reabra", "reabre", "reabrir", "restaura", "restaure", "recupera", "recupere"];
    const PAGE: &[&str] = &["aba", "abas", "pagina", "paginas", "site", "sites", "guia", "guias"];
    // Every word has to be one of these, so "reabre a aba e escreve" is not taken.
    const REOPENING: &[&str] = &[
        "a", "as", "o", "os", "ultima", "ultimas", "ultimo", "ultimos", "que", "voce", "eu", "fechou", "fechei", "fechada", "fechadas", "fechado", "fechados",
        "foi", "foram", "acabou", "acabei", "de", "fecha", "novo", "novamente", "isso", "essa", "essas", "esse", "esses", "tinha", "agora", "pouco", "ha",
    ];
    let (first, rest) = words.plain.split_first()?;
    let reopens = is(REOPEN, first);
    let was_closed = rest.iter().any(|w| w.starts_with("fechou") || w.starts_with("fechei") || w.starts_with("fechad") || w == "fecha");
    if (reopens || is(&["abra", "abre"], first) && was_closed)
        && rest.iter().any(|w| is(PAGE, w))
        && rest.iter().all(|w| is(PAGE, w) || is(REOPENING, w) || number(w).is_some())
    {
        let said = rest.iter().find_map(number);
        // "Reabre as abas" does not say how many.
        let many = rest.iter().any(|w| matches!(w.as_str(), "abas" | "paginas" | "sites" | "guias"));
        return match said {
            Some(n) => Some(format!("reopen {n} tabs")),
            None if !many => Some("reopen 1 tabs".into()),
            None => None,
        };
    }
    let place = words.after(OPEN).or_else(|| words.after(SHOW))?.without_articles();
    match place.plain.as_slice() {
        [which, page] if is(&["aba", "guia"], page) => match which.as_str() {
            "ultima" => Some("go to last tab".into()),
            "uma" => None,
            _ => number(which).map(|n| format!("go to tab {n}")),
        },
        // "Vai para a aba três".
        [page, which] if is(&["aba", "guia"], page) => number(which).map(|n| format!("go to tab {n}")),
        _ => None,
    }
}

fn place(name: &str) -> Option<&'static str> {
    if let Some(site) = site(name).filter(|s| s.home.starts_with("https:")) {
        return Some(site.home);
    }
    Some(match name {
        "calculadora" => "calculator",
        "bloco de notas" => "notepad",
        "explorador de arquivos" | "explorador" | "gerenciador de arquivos" => "file explorer",
        "configuracoes" | "configuracoes do windows" | "configuracao" => "settings",
        "navegador" | "browser" | "internet" => "browser",
        "chrome" => "google chrome",
        "x" => "twitter",
        "edge" => "microsoft edge",
        "mozilla firefox" => "firefox",
        "vs code" | "vscode" | "visual studio code" => "visual studio code",
        "downloads" | "pasta de downloads" | "pasta downloads" => "downloads",
        "area de trabalho" | "pasta da area de trabalho" => "desktop",
        "documentos" | "pasta de documentos" | "pasta documentos" => "documents",
        "imagens" | "pasta de imagens" => "pictures",
        "pasta de videos" => "videos",
        "pasta de musicas" => "music",
        "agenda do google" | "google agenda" => "google calendar",
        "google planilhas" | "planilhas do google" => "google sheets",
        "google documentos" | "documentos do google" => "google docs",
        "google tradutor" | "tradutor" => "translate.google.com",
        "mapa" | "mapas" | "google mapas" => "google maps",
        "camera" | "webcam" => "camera",
        "painel de controle" => "control panel",
        "prompt de comando" | "prompt" | "cmd" => "command prompt",
        "ferramenta de captura" | "ferramenta de recorte" | "ferramenta de print" => "snipping tool",
        "lixeira" => "recycle bin",
        "loja" | "microsoft store" | "loja da microsoft" | "loja do windows" => "microsoft store",
        "relogio" | "alarme" | "alarmes" | "cronometro" | "temporizador" => "clock",
        "fotos" => "photos",
        "wifi" | "wi-fi" | "configuracoes de wifi" | "configuracoes de wi-fi" | "configuracoes do wifi" | "configuracoes do wi-fi" | "configuracoes de rede" => "wifi settings",
        "bluetooth" | "configuracoes de bluetooth" | "configuracoes do bluetooth" => "bluetooth settings",
        "configuracoes de som" | "configuracoes do som" | "configuracoes de audio" => "sound settings",
        "configuracoes de tela" | "configuracoes da tela" | "configuracoes de video" => "display settings",
        "configuracoes de bateria" | "configuracoes da bateria" | "economia de bateria" => "battery settings",
        "windows update" | "atualizacoes" | "atualizacoes do windows" => "windows update",
        "aplicativos instalados" | "programas instalados" | "lista de programas" => "installed apps",
        "configuracoes de impressora" | "impressoras" => "printer settings",
        "configuracoes de papel de parede" | "papel de parede" => "wallpaper settings",
        "central de notificacoes" | "notificacoes" | "central de acoes" => "notification center",
        "agenda" | "calendario" => "google calendar",
        _ => return None,
    })
}

fn search(words: &Words) -> Option<String> {
    // "abre o youtube e procura X" is one search, not two steps.
    if let Some(rest) = words.after(OPEN) {
        let rest = rest.without_articles();
        for s in SITES {
            let Some(tail) = rest.after(s.names) else { continue };
            let tail = tail.after(&["e", "e depois", "depois"]).and_then(|t| t.after(SEARCH));
            if let Some(query) = tail.and_then(query) {
                return Some(results(s, &query));
            }
        }
        return None;
    }
    // "Joga no Google como fazer pão".
    if let Some(query) = words.after(&["joga no google", "jogue no google", "joga na internet", "bota no google", "coloca no google", "da um google em", "da uma pesquisada em", "da uma pesquisada sobre"]).and_then(query) {
        return Some(results(site("google")?, &query));
    }
    let playing = words.after(PLAY).is_some();
    let rest = words.after(SEARCH).or_else(|| words.after(PLAY))?;
    for s in SITES {
        let places: Vec<String> = s.names.iter().flat_map(|n| [format!("no {n}"), format!("na {n}"), format!("pelo {n}")]).collect();
        let places: Vec<&str> = places.iter().map(String::as_str).collect();
        let text = rest.after(&places)
            .or_else(|| places.iter().filter_map(|p| rest.ends(p)).min().map(|n| rest.slice(0, n)));
        if let Some(query) = text.and_then(query) {
            return match (playing, s.names[0]) {
                (true, "youtube") => Some(format!("play {query} on youtube")),
                (true, _) => None,
                _ => Some(results(s, &query)),
            };
        }
    }
    None
}

fn results(site: &Site, query: &str) -> String {
    if matches!(site.names[0], "youtube" | "google") {
        return format!("search {} for {query}", site.names[0]);
    }
    let mut text = String::new();
    for b in query.bytes() {
        match b {
            b'a'..=b'z' | b'0'..=b'9' | b'.' | b'_' | b'-' => text.push(b as char),
            b' ' => text.push(if site.dashes { '-' } else { '+' }),
            b => text.push_str(&format!("%{b:02X}")),
        }
    }
    format!("open {}", site.results.replace("{}", &text))
}

fn query(words: Words) -> Option<String> {
    let skip = words.after(&["por", "sobre", "o video de", "um video de", "um video sobre", "o video", "a musica", "uma musica de", "um video do", "um video da"]);
    let words = skip.unwrap_or(words);
    // "Pesquisa esse nome no Google": somebody has to see which name.
    if words.plain.first().is_some_and(|w| matches!(w.as_str(), "esse" | "essa" | "este" | "esta" | "aquele" | "aquela" | "aquilo" | "isto" | "disso" | "desse" | "dessa")) {
        return None;
    }
    (!words.plain.is_empty() && !words.has_next_step() && !(1..words.plain.len()).any(|i| words.requirement_at(i)) && !matches!(words.plain().as_str(), "isso" | "algo" | "um video" | "uma musica" | "musica" | "video"))
        .then(|| words.spoken())
}

fn shortcut(plain: &str) -> Option<&'static str> {
    // "role a página para baixo", "desce um pouco", "sobe mais"...
    let scroll = ["role", "rola", "desca", "desce", "suba", "sobe"].iter()
        .find_map(|v| plain.strip_prefix(v).filter(|r| r.is_empty() || r.starts_with(' ')).map(|r| (*v, r)));
    if let Some((verb, rest)) = scroll {
        let mut rest = rest.trim().to_owned();
        for page in [" da pagina", " do site", " desta pagina", " dessa pagina"] {
            if let Some(short) = rest.strip_suffix(page) { rest = short.to_owned(); }
        }
        for noise in ["a pagina", "a tela", "essa pagina", "esta pagina", "para baixo", "pra baixo", "para cima", "pra cima"] {
            rest = rest.replace(noise, " ");
        }
        let amount = rest.split_whitespace().collect::<Vec<_>>().join(" ");
        let up = verb.starts_with("su") || verb.starts_with("so") || plain.ends_with("cima") || plain.contains("cima ");
        let named = up || verb.starts_with("des") || plain.contains("baixo");
        if !named {
            return None;
        }
        return Some(match (up, amount.as_str()) {
            (false, "" | "mais") => "scroll down",
            (false, "um pouco" | "um pouquinho" | "mais um pouco") => "scroll down a bit",
            (false, "tudo" | "bastante" | "muito" | "ate o final" | "ate o fim" | "ate embaixo" | "ate la embaixo" | "pro final" | "para o final" | "pro fim" | "para o fim") => "scroll to bottom",
            (true, "" | "mais") => "scroll up",
            (true, "um pouco" | "um pouquinho" | "mais um pouco") => "scroll up a bit",
            (true, "tudo" | "bastante" | "muito" | "ate o topo" | "ate o comeco" | "ate o inicio" | "pro topo" | "para o topo" | "ao topo" | "pro comeco" | "para o comeco" | "pro inicio" | "para o inicio") => "scroll to top",
            _ => return None,
        });
    }
    // "Tem mais para baixo", "continua descendo".
    if let Some(way) = ["", "vai ", "va ", "vai mais ", "va mais ", "mais ", "tem mais ", "um pouco mais ", "mais um pouco ", "continua ", "continue "]
        .iter().find_map(|p| plain.strip_prefix(p).filter(|w| matches!(*w, "para baixo" | "pra baixo" | "descendo" | "para cima" | "pra cima" | "subindo")))
    {
        return Some(if way.ends_with("baixo") || way == "descendo" { "scroll down" } else { "scroll up" });
    }
    // Without "da página" it is the page that a site calls "Início".
    if let Some("volta para o inicio" | "volta pro inicio" | "vai para o inicio" | "vai pro inicio" | "volta para o comeco" | "volta pro comeco" | "vai para o comeco" | "vai pro comeco" | "volta ao inicio" | "volta ao topo") = plain.strip_suffix(" da pagina") {
        return Some("scroll to top");
    }
    let plain = plain.strip_suffix(" da pagina").unwrap_or(plain);
    // "Pausa o vídeo do YouTube". The recognizer also leaves out articles: "pause vídeo YouTube".
    let plain = [" do youtube", " no youtube", " youtube", " do spotify", " no spotify"].iter().find_map(|s| plain.strip_suffix(s))
        .filter(|p| ["pausa", "pause", "para a ", "para o ", "pare a ", "pare o ", "da pause", "de pause", "continua", "despausa", "da play", "de play", "pula", "pule", "proxim", "muta", "desmuta"].iter().any(|v| p.starts_with(v))).unwrap_or(plain);
    Some(match plain {
        "minimiza tudo" | "minimize tudo" | "minimiza todas as janelas" | "minimize todas as janelas" | "mostra a area de trabalho"
        | "mostre a area de trabalho" | "vai para a area de trabalho" => "show desktop",
        "vai para o topo" | "volta para o topo" | "volta pro topo" | "vai pro topo" => "scroll to top",
        "vai para o final" | "vai pro final" | "vai para o fim" | "vai pro fim" => "scroll to bottom",
        "volta" | "volte" | "volta a pagina" | "volta uma pagina" | "volta para a pagina anterior"
        | "volte para a pagina anterior" | "pagina anterior" => "go back",
        "avanca a pagina" | "avanca uma pagina" | "proxima pagina" | "avanca" | "vai para frente" | "vai pra frente" => "go forward",
        "restaura a janela" | "restaure a janela" | "restaura essa janela" | "restaura" => "restore window",
        "troca de janela" | "troque de janela" | "muda de janela" | "mude de janela" | "vai para a outra janela" | "vai pra outra janela" | "volta para a outra janela"
        | "volta pra outra janela" | "outra janela" => "switch window",
        "coloca a janela na direita" | "coloca a janela para a direita" | "bota a janela na direita" | "joga a janela para a direita" | "joga a janela pra direita" | "janela na direita"
        | "encaixa a janela na direita" | "coloca essa janela na direita" => "snap window right",
        "coloca a janela na esquerda" | "coloca a janela para a esquerda" | "bota a janela na esquerda" | "joga a janela para a esquerda" | "joga a janela pra esquerda" | "janela na esquerda"
        | "encaixa a janela na esquerda" | "coloca essa janela na esquerda" => "snap window left",
        "zoom normal" | "zoom padrao" | "volta o zoom" | "volta o zoom ao normal" | "zoom em cem" | "zoom em 100" | "reseta o zoom" | "tamanho normal" => "reset zoom",
        "imprime" | "imprima" | "imprime a pagina" | "imprime essa pagina" | "imprime isso" => "print page",
        "abre o gerenciador de tarefas" | "abra o gerenciador de tarefas" | "gerenciador de tarefas" => "open task manager",
        "abre uma aba anonima" | "abra uma aba anonima" | "nova aba anonima" | "aba anonima" | "abre uma janela anonima" | "abra uma janela anonima" | "nova janela anonima"
        | "abre uma guia anonima" | "abra uma guia anonima" | "nova guia anonima" | "guia anonima" | "abre o modo anonimo" | "abra o modo anonimo" => "open incognito",
        "aumenta um pouco o volume" | "aumenta um pouco o som" | "aumenta o volume um pouco" | "aumenta o som um pouco" | "um pouco mais alto" | "aumenta so um pouco" => "raise the volume a bit",
        "diminui um pouco o volume" | "diminui um pouco o som" | "abaixa um pouco o volume" | "abaixa um pouco o som" | "diminui o volume um pouco" | "abaixa o volume um pouco"
        | "abaixa o som um pouco" | "um pouco mais baixo" => "lower the volume a bit",
        "ativa a legenda" | "ative a legenda" | "liga a legenda" | "ligue a legenda" | "coloca legenda" | "coloca a legenda" | "bota legenda" | "bota a legenda" | "ativa as legendas" => "subtitles on",
        "tira a legenda" | "tire a legenda" | "desliga a legenda" | "desative a legenda" | "desativa a legenda" | "tira as legendas" | "sem legenda" => "subtitles off",
        "pula o anuncio" | "pule o anuncio" | "pula esse anuncio" | "pula a propaganda" | "pule a propaganda" | "pula a intro" | "pula a introducao" | "pule a introducao" | "pula a abertura" => "skip this part",
        "que horas sao" | "que horas sao agora" | "me fala as horas" | "me diz as horas" | "qual e a hora" | "qual a hora" => "what time is it",
        "que dia e hoje" | "qual e a data de hoje" | "qual a data de hoje" | "que data e hoje" | "hoje e que dia" => "what day is it",
        "atualiza a pagina" | "atualize a pagina" | "recarrega a pagina" | "recarregue a pagina"
        | "atualiza essa pagina" | "atualiza" | "recarrega" => "refresh page",
        "fecha a aba" | "feche a aba" | "fecha essa aba" | "feche essa aba" | "fecha esta aba" | "feche esta aba"
        | "fecha a aba atual" | "feche a aba atual" => "close tab",
        "nova guia" | "abre uma nova guia" | "abra uma nova guia" | "abre uma guia nova" | "abre outra guia" | "abre uma aba" | "nova aba" | "abre uma nova aba" | "abra uma nova aba" | "abre uma aba nova" | "abra uma aba nova"
        | "abre outra aba" | "abra outra aba" => "new tab",
        "proxima aba" | "vai para a proxima aba" | "va para a proxima aba" | "vai pra proxima aba" | "passa para a proxima aba" | "passa pra proxima aba" | "muda para a proxima aba" | "muda pra proxima aba"
        | "proxima guia" | "troca de aba" | "muda de aba" | "troca a aba" | "muda a aba" => "next tab",
        "passa para a aba anterior" | "passa pra aba anterior" | "muda para a aba anterior" | "vai pra aba anterior" | "volta uma aba" | "volta a aba" | "guia anterior" | "aba anterior" | "volta para a aba anterior" | "volte para a aba anterior" | "vai para a aba anterior"
        | "volta pra aba anterior" => "previous tab",
        "reabre a aba" | "reabra a aba" | "reabre a ultima aba" | "abre a aba que eu fechei"
        | "abre a ultima aba fechada" => "reopen tab",
        "desfaz" | "desfaca" | "desfaz isso" | "desfazer" | "desfaz ai" | "volta atras" | "desfaz o que voce fez" | "desfaz o que fez" => "undo",
        "refaz" | "refaca" | "refaz isso" => "redo",
        "copia" | "copie" | "copia isso" | "copie isso" | "copia esse texto" | "copie esse texto" => "copy",
        "cola" | "cole" | "cola isso" | "cole isso" | "cola la" | "cole la" | "cola nele" | "cole nele"
        | "cola o codigo" | "cole o codigo" | "cola o texto" | "cole o texto" | "cola o link" | "cole o link"
        | "cola o conteudo" | "cole o conteudo" | "cola o que eu copiei" | "cole o que eu copiei"
        | "cola o que esta copiado" | "cole o que esta copiado" => "paste",
        "recorta" | "recorte" | "recorta isso" | "recorte isso" => "cut",
        "seleciona tudo" | "selecione tudo" => "select all",
        "salva" | "salve" | "salva isso" | "salva o arquivo" | "salve o arquivo" => "save",
        "aumenta o zoom" | "aumente o zoom" | "da zoom" | "mais zoom" => "zoom in",
        "diminui o zoom" | "diminua o zoom" | "tira o zoom" | "menos zoom" => "zoom out",
        "aperta enter" | "aperte enter" | "da enter" | "de enter" | "da um enter" | "de um enter" | "aperta o enter" | "enter" => "press enter",
        "aperta esc" | "aperte esc" | "aperta escape" | "aperta o esc" | "da esc" | "da um esc" => "press escape",
        "tira um print dessa janela" | "tire um print dessa janela" | "tira um print desta janela" | "tira um print da janela" | "tire um print da janela" | "print da janela" | "tira print da janela" => "copy a picture of the window",
        "da f5" | "da um f5" => "refresh page",
        "bloqueia a tela" | "bloqueie a tela" | "bloqueia o computador" | "bloqueie o computador" | "bloqueia o pc" | "bloqueia o notebook" | "trava a tela" | "trava o computador" => "lock the computer",
        // "Iniciar" is read as the verb.
        "abre o menu inicia" | "abra o menu inicia" | "abre o inicia" | "menu inicia" | "aperta o botao do windows" | "aperta a tecla windows" | "aperta a tecla do windows" | "aperta o windows" => "open start menu",
        "copia tudo" | "copie tudo" | "seleciona e copia tudo" | "copia o texto todo" | "copia todo o texto" => "copy all",
        "que musica e essa" | "que musica e esta" | "que musica esta tocando" | "que musica ta tocando" | "qual e essa musica" | "qual e a musica" | "qual o nome dessa musica" | "qual e o nome dessa musica"
        | "qual o nome da musica" | "o que esta tocando" | "o que ta tocando" => "what is playing",
        "aumenta o volume" | "aumente o volume" | "aumenta o som" | "aumente o som" | "mais alto"
        | "aumenta o volume do computador" | "aumente o volume do computador" => "raise the volume",
        "diminui o volume" | "diminua o volume" | "abaixa o volume" | "abaixe o volume" | "abaixa o som" | "abaixe o som"
        | "diminui o som" | "mais baixo" | "diminui o volume do computador" | "diminua o volume do computador" => "lower the volume",
        "proxima musica" | "pula a musica" | "pule a musica" | "pula essa musica" | "passa a musica" => "next song",
        "musica anterior" | "volta a musica" | "volte a musica" => "previous song",
        "minimiza" | "minimize" | "minimiza a janela" | "minimize a janela" | "minimiza essa janela"
        | "minimize essa janela" => "minimize window",
        "maximiza" | "maximize" | "maximiza a janela" | "maximize a janela" | "maximiza essa janela"
        | "maximize essa janela" => "maximize window",
        "tira um print" | "tire um print" | "tira print" | "tira um print da tela" | "tire um print da tela" | "tira print da tela" | "tira um print disso" | "tira um print dessa tela"
        | "tira uma captura de tela" | "tire uma captura de tela" | "tira uma foto da tela" | "tire uma foto da tela" | "da um print" | "da um print na tela" | "print da tela" => "take a screenshot",
        "pausa" | "pause" | "pausa isso" | "da pause" | "de pause" | "da um pause" | "coloca no pause" | "bota no pause" => "pause it",
        "pausa video" | "pause video" | "pausa o video" | "pause o video" | "pausa esse video" | "pausa este video" | "para o video" | "pare o video" | "para esse video" | "da pause no video"
        | "pausa o filme" | "pausa a serie" | "pausa o episodio" => "pause video",
        "pausa musica" | "pause musica" | "pausa a musica" | "pause a musica" | "pausa essa musica" | "para a musica" | "pare a musica" | "para essa musica" | "pare essa musica" | "da pause na musica" => "pause music",
        "da play" | "de play" | "despausa" | "tira do pause" | "da o play" | "aperta o play" | "aperta play" => "play it",
        "continua o video" | "continue o video" | "volta o video" | "despausa o video" | "da play no video" | "continua o filme" | "continua o episodio" => "play video",
        "continua a musica" | "continue a musica" | "despausa a musica" | "da play na musica" | "volta a tocar" | "volta a tocar a musica" => "play music",
        "muta" | "mute" | "tira o som" | "tire o som" | "muta o video" | "silencia" | "silencie" | "silencia o video" | "deixa no mudo" | "coloca no mudo" | "bota no mudo" | "poe no mudo" | "mudo" | "corta o som" | "desliga o som" => "mute",
        "desmuta" | "desmute" | "volta o som" | "liga o som" | "tira do mudo" | "tire do mudo" | "volta com o som" | "ativa o som" => "unmute",
        "tela cheia" | "coloca em tela cheia" | "coloque em tela cheia" | "bota em tela cheia" => "fullscreen",
        "sai da tela cheia" | "saia da tela cheia" | "tira da tela cheia" => "exit fullscreen",
        "proximo video" | "pula o video" | "pule o video" | "passa o video" => "next video",
        _ => return None,
    })
}

/// A number up to 100, in digits or in words: "50", "cinquenta e cinco", "50%".
fn number(words: &[String]) -> Option<u32> {
    const ONES: &[&str] = &["zero", "um", "dois", "tres", "quatro", "cinco", "seis", "sete", "oito", "nove", "dez", "onze", "doze", "treze", "quatorze", "quinze", "dezesseis", "dezessete", "dezoito", "dezenove"];
    const TENS: &[&str] = &["vinte", "trinta", "quarenta", "cinquenta", "sessenta", "setenta", "oitenta", "noventa"];
    let words: Vec<&str> = words.iter().map(|w| w.trim_end_matches('%')).filter(|w| !w.is_empty() && !matches!(*w, "por" | "cento")).collect();
    let one = |w: &str| ONES.iter().position(|o| *o == w).map(|n| n as u32);
    let ten = |w: &str| TENS.iter().position(|t| *t == w).map(|n| 20 + 10 * n as u32);
    let n = match words[..] {
        [w] => w.parse().ok().or_else(|| one(w)).or_else(|| ten(w)).or_else(|| match w { "cem" | "maximo" | "total" => Some(100), "metade" => Some(50), "minimo" => Some(0), _ => None })?,
        [t, "e", o] => ten(t)? + one(o).filter(|n| (1..=9).contains(n))?,
        _ => return None,
    };
    (n <= 100).then_some(n)
}

/// "Volume em 50", "avança 10 segundos", "aperta F5".
fn with_number(words: &Words) -> Option<String> {
    let plain = &words.plain;
    let is = |i: usize, list: &[&str]| plain.get(i).is_some_and(|w| list.contains(&w.as_str()));
    // [coloca] [o] volume [do computador] em|no|para|na 50 [por cento]
    let from = usize::from(is(0, &["coloca", "coloque", "bota", "bote", "deixa", "deixe", "poe", "ponha", "aumenta", "aumente", "diminui", "diminua", "abaixa", "abaixe", "sobe", "suba", "muda", "mude"]));
    let from = from + usize::from(is(from, &["o"]));
    if is(from, &["volume", "som"]) {
        let mut at = from + 1;
        if is(at, &["do"]) && is(at + 1, &["computador", "windows", "pc"]) { at += 2; }
        // "Aumenta o volume 10" may mean by ten, and "o volume do vídeo" is another one.
        // "Volume 50" can't mean anything else.
        if from == 0 && at == 1 && plain.len() > 1 && plain.len() < 5 {
            if let Some(n) = number(&plain[1..]) { return Some(format!("volume to {n}")); }
        }
        if is(at, &["em", "no", "na", "para", "pra", "pro", "a", "ate"]) {
            // "Aumenta o volume em 10" is by ten. "Em 40" is more likely where it should be.
            let step = is(at, &["em"]) && from > 0 && plain.first().is_some_and(|v| raises(v) || lowers(v));
            return number(&plain[at + 1..]).map(|n| match n.to_string().parse::<u32>() {
                Ok(small) if step && small <= 30 => format!("volume by {}{small}", if raises(&plain[0]) { "" } else { "-" }),
                _ => format!("volume to {n}"),
            });
        }
        return None;
    }
    // [coloca] [o] brilho [da tela] em 50 [por cento], "aumenta um pouco o brilho"
    if let Some(at) = plain.iter().position(|w| w == "brilho") {
        let mut after = &plain[at + 1..];
        for screen in [&["da", "tela"][..], &["do", "monitor"], &["do", "notebook"], &["do", "computador"]] {
            if after.len() >= 2 && after[0] == screen[0] && after[1] == screen[1] { after = &after[2..]; }
        }
        let before: Vec<&str> = plain[..at].iter().map(String::as_str).filter(|w| *w != "o").collect();
        let little = |rest: &[&str]| rest == ["um", "pouco"] || rest == ["um", "pouquinho"];
        let tail: Vec<&str> = after.iter().map(String::as_str).collect();
        let sets = before.is_empty() || matches!(before[..], ["coloca" | "coloque" | "bota" | "bote" | "deixa" | "deixe" | "poe" | "ponha" | "muda" | "mude" | "aumenta" | "aumente" | "diminui" | "diminua" | "abaixa" | "abaixe" | "sobe" | "reduz" | "reduza"]);
        if sets && matches!(tail.first(), Some(&("em" | "no" | "na" | "para" | "pra" | "pro" | "a" | "ate"))) {
            let verb = before.first().copied().unwrap_or_default();
            let step = tail.first() == Some(&"em") && (raises(verb) || lowers(verb));
            return number(&after[1..]).map(|n| match n.to_string().parse::<u32>() {
                Ok(small) if step && small <= 30 => format!("brightness by {}{small}", if raises(verb) { "" } else { "-" }),
                _ => format!("brightness to {n}"),
            });
        }
        if before.is_empty() && !tail.is_empty() { return number(after).map(|n| format!("brightness to {n}")); }
        let (verb, rest) = before.split_first()?;
        let way = match *verb {
            "aumenta" | "aumente" | "sobe" | "suba" => "raise",
            "diminui" | "diminua" | "abaixa" | "abaixe" | "reduz" | "reduza" | "baixa" => "lower",
            _ => return None,
        };
        let bit = little(rest) || little(&tail);
        return (rest.is_empty() && tail.is_empty() || bit && (rest.is_empty() || tail.is_empty())).then(|| format!("{way} the brightness{}", if bit { " a bit" } else { "" }));
    }
    if let (true, Some(last)) = (is(0, &["avanca", "avance", "pula", "pule", "volta", "volte", "retrocede", "adianta"]), plain.last().filter(|w| w.starts_with("segundo"))) {
        let end = plain.len() - usize::from(!last.is_empty());
        let from = 1 + 2 * usize::from(is(1, &["o"]) && is(2, &["video"]));
        let n = number(plain.get(from..end)?).filter(|n| (1..=90).contains(n))?;
        return Some(format!("{} {n} seconds", if is(0, &["volta", "volte", "retrocede"]) { "rewind" } else { "forward" }));
    }
    if is(0, &["aperta", "aperte", "pressiona", "pressione"]) {
        let from = 1 + usize::from(is(1, &["o", "a", "na", "no"]));
        let from = from + usize::from(is(from, &["tecla", "botao"]));
        let key = match plain.get(from..)?.join(" ").as_str() {
            // "Aperta Ctrl C", as it is heard: "controu c", "control C".
            c if c.strip_prefix("ctrl ").or_else(|| c.strip_prefix("cont").and_then(|r| r.split_once(' ')).map(|(_, k)| k)).is_some_and(|k| k.len() == 1) => match c.chars().last()? {
                'c' => return Some("copy".into()),
                'v' => return Some("paste".into()),
                'x' => return Some("cut".into()),
                'z' => return Some("undo".into()),
                'y' => return Some("redo".into()),
                'a' => return Some("select all".into()),
                's' => return Some("save".into()),
                't' => return Some("new tab".into()),
                _ => return None,
            },
            "espaco" | "barra de espaco" => "space".into(),
            "tab" => "tab".into(),
            "seta para baixo" | "seta pra baixo" => "down".into(),
            "seta para cima" | "seta pra cima" => "up".into(),
            "seta para a direita" | "seta pra direita" | "seta direita" => "right".into(),
            "seta para a esquerda" | "seta pra esquerda" | "seta esquerda" => "left".into(),
            // F4 alone is harmless, Alt+F4 is never made of it.
            f if f.strip_prefix('f').and_then(|n| n.parse::<u8>().ok()).is_some_and(|n| (1..=12).contains(&n)) => f.to_owned(),
            _ => return None,
        };
        return Some(format!("press {key}"));
    }
    None
}

/// "move a barra para a direita", "tira a barrinha da frente": BUA Dive's own bar.
fn move_bar(plain: &str) -> Option<String> {
    // "Escreve lá em cima": only the place, nothing to write.
    if let Some(spot) = ["escreve ", "escreva "].iter().find_map(|v| plain.strip_prefix(v)) {
        let spot = spot.trim_start_matches("suas respostas ").trim_start_matches("a resposta ").trim_start_matches("as respostas ");
        return match spot {
            "em cima" | "la em cima" | "na parte de cima" | "no topo" => Some("move your text to top".into()),
            "embaixo" | "em baixo" | "la embaixo" | "na parte de baixo" => Some("move your text to bottom".into()),
            _ => None,
        };
    }
    let rest = ["move", "mova", "mover", "coloca", "coloque", "bota", "bote", "poe", "tira", "tire", "leva", "leve", "arrasta", "arraste"]
        .iter()
        .find_map(|verb| plain.strip_prefix(verb)?.strip_prefix(' '))?;
    let text = ["o texto ", "seu texto ", "esse texto ", "a caixa de texto ", "essa caixa de texto ", "sua caixa de texto ", "a caixinha de texto ", "o balao ",
        "a legenda ", "a resposta ", "as respostas ", "suas respostas ", "a sua resposta "].iter().find_map(|w| rest.strip_prefix(w));
    let rest = ["a ", "sua ", "essa ", "esta "].iter().find_map(|w| rest.strip_prefix(w)).unwrap_or(rest);
    let rest = match text {
        Some(rest) => rest,
        None => ["barrinha", "abinha", "barra"].iter().find_map(|name| rest.strip_prefix(name))?.trim_start(),
    };
    let rest = ["do bua dive ", "do app ", "do aplicativo ", "de cima "]
        .iter()
        .find_map(|w| rest.strip_prefix(w))
        .unwrap_or(rest);
    let spot = match rest {
        "para a direita" | "pra direita" | "na direita" | "para o lado direito" | "pro lado direito" | "do lado direito" => "right",
        "para a esquerda" | "pra esquerda" | "na esquerda" | "para o lado esquerdo" | "pro lado esquerdo" | "do lado esquerdo" => "left",
        "para o canto direito" | "pro canto direito" | "no canto direito" => "top right",
        "para o canto esquerdo" | "pro canto esquerdo" | "no canto esquerdo" => "top left",
        "para o canto de baixo" | "no canto de baixo" | "no canto inferior direito" | "para o canto inferior direito" => "bottom right",
        "no canto inferior esquerdo" | "para o canto inferior esquerdo" => "bottom left",
        "para baixo" | "pra baixo" | "embaixo" | "em baixo" | "la embaixo" | "da frente" | "do caminho" | "dai" | "de cima" | "das abas" => "bottom",
        "para cima" | "pra cima" | "em cima" | "la em cima" | "para o meio" | "pro meio" | "no meio" | "para o centro" | "pro centro" => "top",
        _ => return None,
    };
    Some(format!("move your {} to {spot}", if text.is_some() { "text" } else { "bar" }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn common_commands_have_one_clear_meaning() {
        for (spoken, english) in [
            ("Abra a calculadora.", "open calculator"),
            ("Por favor, abre o bloco de notas pra mim", "open notepad"),
            ("Você pode abrir o YouTube?", "open youtube"),
            ("Abre o Google Chrome", "open google chrome"),
            ("Entra no GitHub.", "open github"),
            ("Abre a pasta de downloads", "open downloads"),
            ("Abra o gerenciador de tarefas", "open task manager"),
            ("Rola a página para baixo.", "scroll down"),
            ("Desce mais um pouco", "scroll down a bit"),
            ("Sobe até o topo", "scroll to top"),
            ("Fecha a aba atual", "close tab"),
            ("Feche esse site.", "close tab"),
            ("Feche o site", "close tab"),
            ("Você pode fechar essa página, por favor?", "close tab"),
            ("Fecha esse site também", "close tab"),
            ("Volta para a aba anterior", "previous tab"),
            ("Volta pro WhatsApp", "go back to whatsapp"),
            ("Aumenta o volume", "raise the volume"),
            ("Move a barra para a direita", "move your bar to right"),
            ("Tira essa abinha da frente", "move your bar to bottom"),
            ("Coloca a barrinha no canto esquerdo", "move your bar to top left"),
            ("Coloca o texto em cima", "move your text to top"),
            ("Jarvis, escreve lá em cima", "move your text to top"),
            ("Move a caixa de texto para a direita", "move your text to right"),
            ("Pausa o vídeo.", "pause video"),
            ("Pesquisa receita de pão no YouTube", "search youtube for receita de pão"),
            ("Pesquise no Google como instalar mods", "search google for como instalar mods"),
            ("Pesquisa tênis na Shopee", "open https://shopee.com.br/search?keyword=t%C3%AAnis"),
            ("Abre o YouTube e procura um vídeo de receita de bolo.", "search youtube for receita de bolo"),
            ("Abra o navegador e pesquise a previsão do tempo para amanhã.", "search google for a previsão do tempo para amanhã"),
            ("Toca Legião Urbana no YouTube", "play legião urbana on youtube"),
            ("Clica no botão Entrar", "click entrar"),
            ("Onde está o relatório?", "where is relatório"),
        ] {
            assert_eq!(canonical(spoken).as_deref(), Some(english), "{spoken}");
        }
    }

    /// Said in many ways, and each of them asked the model.
    #[test]
    fn the_same_request_in_other_words() {
        for (spoken, english) in [
            ("Quero abrir o YouTube", "open youtube"), ("Eu queria pesquisar gatos no YouTube", "search youtube for gatos"), ("Vamos abrir o Discord", "open discord"),
            ("Bota no YouTube", "open youtube"), ("Põe a Netflix aí", "open netflix"), ("Joga no Google como fazer pão", "search google for como fazer pão"),
            ("Sobe pro topo", "scroll to top"), ("Volta para o início da página", "scroll to top"), ("Desce até o final da página", "scroll to bottom"),
            ("Passa pra próxima aba", "next tab"), ("Abre uma guia anônima", "open incognito"), ("Dá um enter", "press enter"), ("Abre o menu iniciar", "open start menu"),
            ("Para a música", "pause music"), ("Para o vídeo do YouTube", "pause video"), ("Dá pause", "pause it"), ("Dá play", "play it"), ("Silencia", "mute"), ("Tira do mudo", "unmute"),
            ("Que música é essa?", "what is playing"), ("Copia tudo", "copy all"), ("Abre a lixeira", "open recycle bin"), ("Abre o painel de controle", "open control panel"),
        ] {
            assert_eq!(canonical(spoken).as_deref(), Some(english), "{spoken}");
        }
        // Close to these, and something else.
        for spoken in [
            "Quero um YouTube novo", "Não quero abrir o YouTube", "Bota no YouTube aquele vídeo do João", "Para a aula de amanhã", "Para o vídeo da festa ficar bom", "Volta para o início",
            "Copia tudo e cola no Word", "Que música é boa para dormir", "Põe a mesa", "Quero ver", "Bota o x", "Pesquisa esse nome no Google",
        ] {
            let got = canonical(spoken).unwrap_or_default();
            assert!(got.is_empty() || got == "go back to início", "{spoken}: {got}");
        }
    }

    /// Asked for in real sessions, and each took a look from the model.
    #[test]
    fn everyday_requests_need_no_model() {
        for (spoken, english) in [
            ("Vai para baixo.", "scroll down"), ("Tem mais para baixo.", "scroll down"), ("Para cima", "scroll up"), ("continua descendo", "scroll down"),
            ("Vai para o final da página", "scroll to bottom"), ("Volta à página do X", "go back to twitter"), ("Mostra o Discord", "go back to discord"),
            ("Troca para o YouTube", "go back to youtube"), ("Abre de novo o WhatsApp", "open whatsapp"), ("Abra o Twitter de novo", "open twitter"),
            ("Abra as duas últimas páginas que você fechou.", "reopen 2 tabs"), ("Reabre a aba que você fechou", "reopen 1 tabs"),
            ("Vai para a primeira aba", "go to tab 1"), ("Vai para a última aba", "go to last tab"), ("Minimiza tudo", "show desktop"),
        ] {
            assert_eq!(canonical(spoken).as_deref(), Some(english), "{spoken}");
        }
        for spoken in [
            "Reabre as abas que você fechou e escreve oi", "Reabre as abas", "Mostra as notas do João", "Muda para o modo escuro", "Mostra as mensagens do Discord",
            "Fecha as abas que você abriu", "Passa para o João", "Abre a página que fala de abas fechadas",
        ] {
            let got = canonical(spoken).unwrap_or_default();
            assert!(!got.starts_with("reopen") && !got.starts_with("go back to"), "{spoken}: {got}");
        }
        assert_eq!(steps("Abre o WhatsApp e o Twitter"), ["abre o whatsapp", "abre o twitter"]);
        assert_eq!(steps("Abre o Discord e o arquivo do João").len(), 1);
    }

    #[test]
    fn anything_unclear_goes_to_the_model() {
        for spoken in [
            "", "Abra", "Abra o", "Não abra o YouTube", "Clica ali", "Desce",
            "Manda uma mensagem para a minha mãe", "Copia esse texto e cola no Word",
            "Abre o YouTube e procura gatos e clica no primeiro", "Fecha todas as janelas",
            "Pesquisa um vídeo e manda para o João", "Escreve um e-mail para o meu chefe",
            "Role o dado", "Coloca uma música", "Salva o contato do João",
            "Pesquisa no Google preço do arroz e me manda", "Volta a fita", "Pausa para o café",
            "open youtube", "Go back",
        ] {
            let got = canonical(spoken);
            assert!(got.is_none() || spoken == "Desce" && got.as_deref() == Some("scroll down"), "{spoken}: {got:?}");
        }
    }

    #[test]
    fn splits_instructions_without_breaking_names_or_searches() {
        let cut = |s: &str| steps(s).join(" | ");
        assert_eq!(cut("Abrir bloco de notas e colar o código."), "abrir bloco de notas | colar o código");
        assert_eq!(cut("Abre o Discord, e depois manda oi para o João"), "abre o discord | manda oi para o joão");
        assert_eq!(cut("Seleciona tudo e copia e fecha a aba"), "seleciona tudo | copia | fecha a aba");
        assert_eq!(cut("Manda mensagem para o João e a Maria"), "manda mensagem para o joão e a maria");
        assert_eq!(direct_steps("Abre o YouTube e procura receita de pão"), ["procura receita de pão no youtube"]);
        assert_eq!(canonical("colar o código").as_deref(), Some("paste"));
        assert_eq!(canonical("Colar o código do João no site"), None);
    }

    /// Sentences that the user said, word by word, as the recognizers write them.
    #[test]
    fn a_natural_sentence_opens_things_while_it_is_spoken() {
        for text in [
            "Você poderia abrir este navegador Brave que já está aberto", "Você pode clicar nesse navegador Brave que já está em aberto",
            "seleciona o Brave", "Abre o Brave", "entra no navegador brave", "vai lá no navegador grave que já", "clique na janela do Brave",
            "abre o navegador Brave que", "Você poder abri est navegador brave que já est aberto", "Você poder abrir este navegador brave já está aberto",
            "Você pode cic nesse navegador brave que já está e aberto",
        ] {
            assert_eq!(canonical(text).as_deref(), Some("open brave"), "{text}");
        }
        for text in ["entrar no site da Wikipédia", "vai na Wikipedia", "entra no site Wikipedia", "acessa a página da Wikipédia", "abre a wikipedia que está aberta"] {
            assert_eq!(canonical(text).as_deref(), Some("open https://pt.wikipedia.org/"), "{text}");
        }
        assert_eq!(canonical("entra no site do YouTube").as_deref(), Some("open youtube"));
        assert_eq!(canonical("abre o navegador que já está aberto").as_deref(), Some("open browser"));
        assert_eq!(canonical("clica no aplicativo do Discord").as_deref(), Some("open discord"));
        // Still ordinary clicks, and pages that only the model can find.
        assert_eq!(canonical("clica no botão Entrar").as_deref(), Some("click entrar"));
        assert_eq!(canonical("abre o site da prefeitura").as_deref(), Some("open site da prefeitura"));
        assert_ne!(canonical("seleciona a pasta azul").as_deref(), Some("open pasta azul"));

        let first = "você poderia abrir este navegador brave";
        let both = "você poderia abrir este navegador brave que já está aberto e entrar no site da wikipedia";
        assert!(ready_steps("você poderia abrir este navegador", false).is_empty());
        assert_eq!(steps("clicar nesse navegador que já está em aberto entrar no site da wikipedia").len(), 2);
        assert_eq!(steps("mostra os preços entre cinco e dez reais").len(), 1);
        assert_eq!(ready_steps(first, false), [first]);
        assert_eq!(ready_steps(&format!("{first} que já está"), false).len(), 1);
        assert_eq!(ready_steps(&both.replace(" wikipedia", ""), false).len(), 1);
        assert_eq!(ready_steps(both, false).len(), 2);
        assert_eq!(steps(both).len(), 2);
        // "YouTube" may become "YouTube Music", and a search after it needs no home page.
        assert!(ready_steps("abre o youtube", false).is_empty());
        assert_eq!(growing_name("abre o brave e entra no youtube").as_deref(), Some("entra no youtube"));
        assert_eq!(growing_name("entra no youtube music"), None);
        assert_eq!(ready_steps("Jarvis, abra a Wikipédia", false), ["abra a wikipédia"]);
        assert_eq!(steps("Abra a calculadora, por favor"), ["abra a calculadora"]);
        let search = "abre o youtube e procura receita de bolo e clica no primeiro";
        assert_eq!(ready_steps(search, false), ["procura receita de bolo no youtube"]);
        assert_eq!(ready_steps(search, true), ["abre o youtube", "procura receita de bolo no youtube"]);
        for text in ["não abre o brave", "o que você acha do brave", "escreve abre o brave", "manda mensagem e abre o brave", "abre a pasta brave"] {
            assert!(ready_steps(text, false).is_empty(), "{text}");
        }
        assert!(may_act_early(first) && !may_act_early("hoje eu fui na padaria com a minha mãe"));
    }

    #[test]
    fn requirements_stay_out_of_the_search() {
        let request = "Abra o eBay, pesquise por carros antigos, precisa ser até 5000 dólares, não quero carros da Ford.";
        assert_eq!(steps(request), [
            "abra o ebay", "pesquise por carros antigos no ebay", "precisa ser até 5000 dólares", "não quero carros da ford",
        ]);
        assert_eq!(direct_steps(request).len(), 3);
        assert_eq!(canonical("abra o ebay").as_deref(), Some("open https://www.ebay.com/"));
        assert_eq!(
            canonical("pesquise por carros antigos no ebay").as_deref(),
            Some("open https://www.ebay.com/sch/i.html?_nkw=carros+antigos"),
        );
        assert_eq!(
            canonical("procura cafeteira elétrica no mercado livre").as_deref(),
            Some("open https://lista.mercadolivre.com.br/cafeteira-el%C3%A9trica"),
        );
        // The same request as live text, without commas, growing word by word.
        let live = "abra o ebay pesquise por carros antigos precisa ser até cinco mil dólares não quero carros da ford";
        assert_eq!(settled_steps(live), ["abra o ebay", "pesquise por carros antigos no ebay"]);
        assert_eq!(settled_steps("abra o ebay pesquise"), ["abra o ebay"]);
        assert_eq!(settled_steps("abra o ebay pesquise por carros"), ["abra o ebay"]);
        assert!(settled_steps("abra o ebay").is_empty());
        assert_eq!(settled_steps("Abra Ib, pesquise por carros antigos, precisa ser até"), ["abra ebay", "pesquise por carros antigos no ebay"]);
        assert_eq!(steps("Pesquisa no Google a distância de São Paulo até o Rio").len(), 1);
        assert_eq!(steps("Pesquisa tênis no Mercado Livre até 200 reais").len(), 2);
    }

    #[test]
    fn opens_mid_sentence_only_when_the_name_is_settled() {
        assert_eq!(settled_steps("abrir bloco de notas e colar"), ["abrir bloco de notas"]);
        assert_eq!(settled_steps("Abre o Photoshop e cria um arquivo"), ["abre o photoshop"]);
        assert_eq!(settled_steps("abre o youtube e clica no primeiro"), ["abre o youtube"]);
        assert_eq!(settled_steps("abre o youtube e procura receita de bolo e clica no primeiro"), ["procura receita de bolo no youtube"]);
        assert_eq!(named_app("abrir bloco de notas").as_deref(), Some("abrir bloco de notas"));
        for wait in ["abrir bloco", "abre o photoshop", "abre o google", "abre o youtube e", "abre o youtube e procura",
            "abre o youtube e procura receita de", "não abre o bloco de notas e cola", "manda mensagem e abre o discord", "fecha a aba e abre outra", ""] {
            assert!(settled_steps(wait).is_empty(), "{wait}");
            assert_eq!(named_app(wait), None, "{wait}");
        }
    }

    #[test]
    fn early_dispatch_skips_phrases_that_may_continue() {
        assert!(is_complete_command("Abra a calculadora."));
        assert!(is_complete_command("Pausa o vídeo"));
        assert!(!is_complete_command("Pesquisa no Google como instalar"));
        assert!(!is_complete_command("Manda uma mensagem para a Ana"));
        assert!(!is_complete_command("Abre o YouTube e"));
    }

    #[test]
    fn buttons_that_send_or_erase_are_risky() {
        for label in ["Enviar", "Excluir conta", "Comprar agora", "Publicar", "Pagar", "Remover"] {
            assert!(is_risky_button(label), "{label}");
        }
        for label in ["Entrar", "Pesquisar", "Configurações", "Voltar", ""] {
            assert!(!is_risky_button(label), "{label}");
        }
    }

    #[test]
    fn a_pause_inside_a_sentence_is_noticed() {
        for text in ["Tire uma print só desse cachorro, não tire print da.", "manda para o", "envia isso pro meu", "pesquisa carros antigos e", "manda isso para"] {
            assert!(is_unfinished(text), "{text}");
        }
        for text in ["Para.", "Para", "abra a calculadora", "não quero essa", "manda pro meu amigo no Discord", "apague ela", ""] {
            assert!(!is_unfinished(text), "{text}");
        }
        for text in ["Do cachorro", "A foto do discord", "para o meu amigo", "no Discord"] {
            assert!(is_fragment(text), "{text}");
        }
        for text in ["Abre o Discord", "O que é isso", "para tudo", "Mande a foto", "a música toca alto"] {
            assert!(!is_fragment(text), "{text}");
        }
    }

    #[test]
    fn a_search_can_be_read_before_it_ends() {
        assert_eq!(super::search_so_far("pesquise gatos persas no youtube"), Some(("youtube", "gatos persas".into())));
        assert_eq!(super::search_so_far("abre o bloco de notas"), None);
    }
}
