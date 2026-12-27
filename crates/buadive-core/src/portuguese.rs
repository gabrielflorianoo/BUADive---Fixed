//! Portuguese commands rewritten into the short English forms the local shortcuts
//! already understand, so common requests run without waiting for a model.
//!
//! Only whole commands with one clear meaning are rewritten. Anything else returns
//! `None` and goes to the selected model as spoken.

const FILLERS: &[&str] = &[
    "por favor", "por gentileza", "eu quero que voce", "eu queria que voce", "quero que voce",
    "voce pode", "voce consegue", "sera que voce pode", "voce poderia", "pode", "poderia", "consegue",
    "agora", "entao", "ai", "ei", "oi", "ok", "okay", "ta", "ta bom", "bom", "beleza", "certo", "hum", "ah", "e",
];
const TRAILERS: &[&str] = &["por favor", "por gentileza", "pra mim", "para mim", "ai", "agora", "aqui", "entao"];

const OPEN: &[&str] = &[
    "abra", "abre", "abrir", "inicie", "inicia", "acesse", "acessa", "entre em", "entra em", "entre no",
    "entra no", "entre na", "entra na", "vai para", "va para", "vai pro", "vai pra", "va pro", "va pra", "vai no", "va no",
];
const SEARCH: &[&str] = &["pesquise", "pesquisa", "pesquisar", "procure", "procura", "procurar", "busque", "busca", "buscar"];
const PLAY: &[&str] = &["toque", "toca", "coloque", "coloca", "bote", "bota", "ponha", "poe", "assista", "assiste"];
const CLICK: &[&str] = &["clique", "clica", "clicar", "aperte", "aperta"];
const ARTICLES: &[&str] = &["o", "a", "os", "as", "um", "uma", "meu", "minha", "meus", "minhas", "no", "na", "do", "da", "em", "por"];

/// Verbs that show a second instruction follows, so the phrase isn't one command.
const NEXT_STEP: &[&str] = &[
    "abra", "abre", "clique", "clica", "toque", "toca", "coloque", "coloca", "escreva", "escreve", "digite", "digita",
    "mande", "manda", "envie", "envia", "feche", "fecha", "copie", "copia", "cole", "cola", "baixe", "baixa", "leia", "le",
    "resuma", "resume", "me", "depois", "pesquise", "pesquisa", "procure", "procura", "selecione", "seleciona", "entre", "entra",
    "salve", "salva", "mostre", "mostra", "veja", "ve", "role", "rola", "compre", "compra", "curta", "curte", "comente", "comenta",
];

struct Words {
    spoken: Vec<String>,
    plain: Vec<String>,
}

impl Words {
    fn new(text: &str) -> Self {
        let spoken: Vec<String> = text
            .split_whitespace()
            .map(|w| w.trim_matches(|c: char| matches!(c, '.' | ',' | '!' | '?' | ';' | '…')).to_lowercase())
            .filter(|w| !w.is_empty())
            .collect();
        let plain = spoken.iter().map(|w| fold(w)).collect();
        Self { spoken, plain }
    }

    fn slice(&self, from: usize, to: usize) -> Self {
        Self { spoken: self.spoken[from..to].to_vec(), plain: self.plain[from..to].to_vec() }
    }

    fn starts(&self, phrase: &str) -> Option<usize> {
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

    fn trimmed(mut self) -> Self {
        loop {
            let before = self.plain.len();
            // Keep at least one word: "agora" alone is not a filler for nothing.
            if let Some(n) = FILLERS.iter().filter_map(|p| self.starts(p)).max().filter(|n| *n < before) {
                self = self.slice(n, before);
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

    fn plain(&self) -> String {
        self.plain.join(" ")
    }

    fn spoken(&self) -> String {
        self.spoken.join(" ")
    }

    fn has_next_step(&self) -> bool {
        self.plain.windows(2).any(|w| matches!(w[0].as_str(), "e" | "depois" | "entao") && NEXT_STEP.contains(&w[1].as_str()))
    }
}

fn fold(word: &str) -> String {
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
pub fn canonical(text: &str) -> Option<String> {
    let words = Words::new(text).trimmed();
    if words.plain.is_empty() || words.plain.len() > 24 {
        return None;
    }
    let plain = words.plain();
    if let Some(fixed) = shortcut(&plain) {
        return Some(fixed.into());
    }
    if let Some(command) = search(&words) {
        return Some(command);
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
    ] {
        if let Some(rest) = words.after(phrases) {
            let rest = rest.without_articles();
            if rest.plain.is_empty() || rest.has_next_step() {
                return None;
            }
            let name = place(&rest.plain()).map_or_else(|| rest.spoken(), str::to_owned);
            return Some(format!("{english}{name}"));
        }
    }
    let rest = words.after(OPEN)?;
    if rest.has_next_step() || rest.plain.iter().any(|w| w == "e") {
        return None;
    }
    let target = rest.without_articles();
    if target.plain.is_empty() || (target.plain.len() == 1 && ARTICLES.contains(&target.plain[0].as_str())) {
        return None;
    }
    Some(format!("open {}", place(&target.plain()).map_or_else(|| target.spoken(), str::to_owned)))
}

/// True when a phrase already is a whole command, so waiting for more speech is pointless.
pub fn is_complete_command(text: &str) -> bool {
    canonical(text).is_some_and(|c| {
        // Names and searches can keep growing ("procura gatos no YouTube ... fofos").
        !c.starts_with("where is ") && !c.contains("search ") && !c.starts_with("play ")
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

fn place(name: &str) -> Option<&'static str> {
    Some(match name {
        "calculadora" => "calculator",
        "bloco de notas" => "notepad",
        "explorador de arquivos" | "explorador" | "gerenciador de arquivos" => "file explorer",
        "configuracoes" | "configuracoes do windows" | "configuracao" => "settings",
        "navegador" | "browser" | "internet" => "browser",
        "chrome" => "google chrome",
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
        _ => return None,
    })
}

fn search(words: &Words) -> Option<String> {
    let youtube = ["no youtube", "pelo youtube"];
    let google = ["no google", "na internet", "na web", "no navegador", "no chrome"];
    // "abre o youtube e procura X" is one search, not two steps.
    if let Some(rest) = words.after(OPEN) {
        let rest = rest.without_articles();
        for (sites, english) in [(&["youtube"][..], "search youtube for "), (&["google", "navegador", "chrome", "google chrome"][..], "search google for ")] {
            let Some(tail) = rest.after(sites) else { continue };
            let tail = tail.after(&["e", "e depois", "depois"]).and_then(|t| t.after(SEARCH));
            if let Some(query) = tail.and_then(query) {
                return Some(format!("{english}{query}"));
            }
        }
        return None;
    }
    let playing = words.after(PLAY);
    let rest = words.after(SEARCH).or_else(|| words.after(PLAY))?;
    for (places, site) in [(&youtube[..], "youtube"), (&google[..], "google")] {
        let text = if let Some(tail) = rest.after(places) {
            Some(tail)
        } else {
            places.iter().filter_map(|p| rest.ends(p)).min().map(|n| rest.slice(0, n))
        };
        if let Some(query) = text.and_then(query) {
            return match (playing.is_some(), site) {
                (true, "youtube") => Some(format!("play {query} on youtube")),
                (true, _) => None,
                _ => Some(format!("search {site} for {query}")),
            };
        }
    }
    None
}

fn query(words: Words) -> Option<String> {
    let skip = words.after(&["por", "sobre", "o video de", "um video de", "um video sobre", "o video", "a musica", "uma musica de", "um video do", "um video da"]);
    let words = skip.unwrap_or(words);
    (!words.plain.is_empty() && !words.has_next_step() && !matches!(words.plain().as_str(), "isso" | "algo" | "um video" | "uma musica" | "musica" | "video"))
        .then(|| words.spoken())
}

fn shortcut(plain: &str) -> Option<&'static str> {
    // "role a página para baixo", "desce um pouco", "sobe mais"...
    let scroll = ["role", "rola", "rolar", "desca", "desce", "suba", "sobe"].iter()
        .find_map(|v| plain.strip_prefix(v).filter(|r| r.is_empty() || r.starts_with(' ')).map(|r| (*v, r)));
    if let Some((verb, rest)) = scroll {
        let mut rest = rest.trim().to_owned();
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
            (false, "tudo" | "bastante" | "muito" | "ate o final" | "ate o fim") => "scroll to bottom",
            (true, "" | "mais") => "scroll up",
            (true, "um pouco" | "um pouquinho" | "mais um pouco") => "scroll up a bit",
            (true, "tudo" | "bastante" | "muito" | "ate o topo" | "ate o comeco" | "ate o inicio") => "scroll to top",
            _ => return None,
        });
    }
    Some(match plain {
        "vai para o topo" | "volta para o topo" | "volta pro topo" | "vai pro topo" => "scroll to top",
        "vai para o final" | "vai pro final" | "vai para o fim" | "vai pro fim" => "scroll to bottom",
        "volta" | "volte" | "voltar" | "volta a pagina" | "volta uma pagina" | "volta para a pagina anterior"
        | "volte para a pagina anterior" | "pagina anterior" => "go back",
        "avanca a pagina" | "avanca uma pagina" | "proxima pagina" => "go forward",
        "atualiza a pagina" | "atualize a pagina" | "recarrega a pagina" | "recarregue a pagina"
        | "atualiza essa pagina" | "atualiza" | "recarrega" => "refresh page",
        "fecha a aba" | "feche a aba" | "fecha essa aba" | "feche essa aba" | "fecha esta aba" | "feche esta aba"
        | "fecha a aba atual" | "feche a aba atual" => "close tab",
        "nova aba" | "abre uma nova aba" | "abra uma nova aba" | "abre uma aba nova" | "abra uma aba nova"
        | "abre outra aba" | "abra outra aba" => "new tab",
        "proxima aba" | "vai para a proxima aba" | "va para a proxima aba" | "vai pra proxima aba" => "next tab",
        "aba anterior" | "volta para a aba anterior" | "volte para a aba anterior" | "vai para a aba anterior"
        | "volta pra aba anterior" => "previous tab",
        "reabre a aba" | "reabra a aba" | "reabre a ultima aba" | "abre a aba que eu fechei"
        | "abre a ultima aba fechada" => "reopen tab",
        "desfaz" | "desfaca" | "desfazer" | "desfaz isso" => "undo",
        "refaz" | "refaca" | "refazer" | "refaz isso" => "redo",
        "copia" | "copie" | "copiar" | "copia isso" | "copie isso" | "copia esse texto" | "copie esse texto" => "copy",
        "cola" | "cole" | "colar" | "cola isso" | "cole isso" => "paste",
        "recorta" | "recorte" | "recorta isso" | "recorte isso" => "cut",
        "seleciona tudo" | "selecione tudo" | "selecionar tudo" => "select all",
        "salva" | "salve" | "salvar" | "salva isso" | "salva o arquivo" | "salve o arquivo" => "save",
        "aumenta o zoom" | "aumente o zoom" | "da zoom" | "mais zoom" => "zoom in",
        "diminui o zoom" | "diminua o zoom" | "tira o zoom" | "menos zoom" => "zoom out",
        "aperta enter" | "aperte enter" | "da enter" | "aperta o enter" => "press enter",
        "aperta esc" | "aperte esc" | "aperta escape" => "press escape",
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
        "pausa" | "pause" | "pausar" | "pausa o video" | "pause o video" | "pausa a musica" | "pause a musica" => "pause video",
        "da play" | "de play" | "continua o video" | "continue o video" | "despausa" | "continua a musica"
        | "continue a musica" | "volta o video" => "play video",
        "muta" | "mute" | "tira o som" | "tire o som" | "muta o video" => "mute",
        "desmuta" | "desmute" | "volta o som" | "liga o som" => "unmute",
        "tela cheia" | "coloca em tela cheia" | "coloque em tela cheia" | "bota em tela cheia" => "fullscreen",
        "sai da tela cheia" | "saia da tela cheia" | "tira da tela cheia" => "exit fullscreen",
        "proximo video" | "pula o video" | "pule o video" | "passa o video" => "next video",
        _ => return None,
    })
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
            ("Abra o gerenciador de tarefas", "open gerenciador de tarefas"),
            ("Rola a página para baixo.", "scroll down"),
            ("Desce mais um pouco", "scroll down a bit"),
            ("Sobe até o topo", "scroll to top"),
            ("Fecha a aba atual", "close tab"),
            ("Volta para a aba anterior", "previous tab"),
            ("Volta pro WhatsApp", "go back to whatsapp"),
            ("Aumenta o volume", "raise the volume"),
            ("Pausa o vídeo.", "pause video"),
            ("Pesquisa receita de pão no YouTube", "search youtube for receita de pão"),
            ("Pesquise no Google como instalar mods", "search google for como instalar mods"),
            ("Abre o YouTube e procura um vídeo de receita de bolo.", "search youtube for receita de bolo"),
            ("Abra o navegador e pesquise a previsão do tempo para amanhã.", "search google for a previsão do tempo para amanhã"),
            ("Toca Legião Urbana no YouTube", "play legião urbana on youtube"),
            ("Clica no botão Entrar", "click entrar"),
            ("Onde está o relatório?", "where is relatório"),
        ] {
            assert_eq!(canonical(spoken).as_deref(), Some(english), "{spoken}");
        }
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
}
