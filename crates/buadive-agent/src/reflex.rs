//! "Clica em configurações", with a button "Settings" on the screen, needs no model. The model
//! takes two to three seconds to say which button that is, and here it takes less than one
//! thousandth. Only a single certain hit counts. Everything else is still a question for the model.
use buadive_core::portuguese::fold;
use buadive_uia::{UiNode, UiSnapshot};

/// What buttons are called in Portuguese and in English. Programs mix both, and people say either.
const WORDS: &[(&str, &str)] = &[
    ("abrir", "open"), ("acao", "action"), ("aceitar", "accept agree"), ("adicionar", "add"), ("ajuda", "help"), ("ajuste", "setting adjustment"), ("alterar", "change edit"),
    ("amigo", "friend"), ("anexar", "attach"), ("anexo", "attachment"), ("anterior", "previous back"), ("aparencia", "appearance"), ("aplicar", "apply"), ("aplicativo", "app application"),
    ("arquivar", "archive"), ("arquivo", "file"), ("assistir", "watch"), ("ativar", "enable activate"), ("atividade", "activity"), ("atualizar", "refresh update reload"), ("atualizacao", "update"),
    ("avancar", "next forward"), ("avancado", "advanced"), ("aviso", "notice warning"), ("baixar", "download"), ("biblioteca", "library"), ("buscar", "search find"), ("busca", "search"), ("cadastro", "register"),
    ("calendario", "calendar"), ("camera", "camera"), ("cancelar", "cancel"), ("canal", "channel"), ("carregar", "load upload"), ("carrinho", "cart"), ("categoria", "category"),
    ("chamada", "call"), ("codigo", "code"), ("colar", "paste"), ("comecar", "start begin"), ("comentario", "comment"), ("compartilhar", "share"), ("comunidade", "community"),
    ("concluir", "finish complete done"), ("concluido", "done completed"), ("conectar", "connect"), ("configuracao", "setting configuration preference option"), ("conta", "account"),
    ("contato", "contact"), ("continuar", "continue resume"), ("conversa", "chat conversation"), ("copiar", "copy"), ("cor", "color"), ("cortar", "cut crop"), ("criar", "create new"),
    ("curtir", "like"), ("curtida", "like"), ("curtido", "liked"), ("data", "date"), ("desativar", "disable"), ("descartar", "discard"), ("desconectar", "disconnect"), ("descricao", "description"),
    ("desfazer", "undo"), ("destaque", "highlight featured"), ("detalhe", "detail"), ("direita", "right"), ("documento", "document"), ("duplicar", "duplicate"), ("editar", "edit"), ("entrada", "inbox input"),
    ("entrar", "login signin join enter"), ("equipe", "team"), ("escolher", "choose select"), ("esconder", "hide"), ("espaco", "space"), ("esquerda", "left"), ("estatistica", "statistic stat"), ("executar", "run"),
    ("exibir", "view show"), ("explorar", "explore"), ("exportar", "export"), ("favorito", "favorite bookmark"), ("fechar", "close"), ("ferramenta", "tool"), ("filtrar", "filter"),
    ("filtro", "filter"), ("fluxo", "flow"), ("formatar", "format"), ("foto", "photo picture"), ("geral", "general"), ("gravar", "record"), ("gravacao", "recording"), ("grupo", "group"), ("historico", "history"), ("idioma", "language"),
    ("imagem", "image picture"), ("importar", "import"), ("imprimir", "print"), ("informacao", "information info"), ("iniciar", "start"), ("inicio", "home start"), ("inscrever", "subscribe"), ("inserir", "insert"),
    ("instalar", "install"), ("janela", "window"), ("jogar", "play"), ("jogador", "player"), ("jogo", "game"), ("lista", "list"), ("loja", "store shop"), ("mapa", "map"), ("membro", "member"), ("mensagem", "message"), ("mostrar", "show"),
    ("mover", "move"), ("mudar", "change switch"), ("musica", "music song"), ("nivel", "level"), ("nome", "name"), ("nota", "note"), ("noticia", "news"), ("notificacao", "notification"), ("novo", "new"), ("nova", "new"),
    ("opcao", "option"), ("ordenar", "sort"), ("pagina", "page"), ("painel", "dashboard panel"), ("parar", "stop"), ("pasta", "folder"), ("pausar", "pause"), ("pausa", "pause"), ("pendente", "pending"),
    ("perfil", "profile"), ("permitir", "allow"), ("permissao", "permission"), ("pesquisar", "search"), ("pesquisa", "search"), ("pessoa", "people person"), ("preferencia", "preference"), ("preco", "price"), ("privacidade", "privacy"), ("problema", "issue problem"),
    ("procurar", "search browse find"), ("produto", "product"), ("projeto", "project"), ("proximo", "next"), ("proxima", "next"), ("pular", "skip"), ("recarregar", "reload refresh"), ("recente", "recent"),
    ("recusar", "decline reject deny"), ("rede", "network"), ("refazer", "redo"), ("reiniciar", "restart reset"), ("relatorio", "report"), ("renomear", "rename"), ("repetir", "repeat retry"), ("repositorio", "repository repo"),
    ("responder", "reply answer"), ("resposta", "reply answer"), ("resultado", "result"), ("resumo", "summary overview"), ("sair", "logout signout exit leave quit"), ("salvar", "save"), ("salvo", "saved"), ("seguinte", "next following"), ("seguir", "follow"),
    ("seguranca", "security"), ("selecionar", "select"), ("servidor", "server"), ("silenciar", "mute"), ("sim", "yes"), ("sobre", "about"), ("som", "sound"), ("tarefa", "task"), ("tecla", "key"), ("tela", "screen"),
    ("tema", "theme"), ("tentar", "try"), ("texto", "text"), ("titulo", "title"), ("todo", "all"), ("toda", "all"), ("trabalho", "work job"), ("traduzir", "translate"), ("trocar", "switch change"), ("tudo", "all everything"), ("usuario", "user"), ("ver", "view see"), ("versao", "version"), ("video", "video"), ("visao", "view overview"), ("visualizar", "view preview"),
    ("voltar", "back return"), ("voz", "voice"), ("zoom", "zoom"),
];

/// Two words that are one idea, as they are written in the table.
const PAIRS: &[(&str, &str)] = &[
    ("sign in", "signin"), ("log in", "login"), ("sign out", "signout"), ("log out", "logout"), ("sign up", "register"), ("turn on", "enable"), ("turn off", "disable"), ("tela cheia", "fullscreen"), ("full screen", "fullscreen"),
    ("iniciar sessao", "login"), ("fazer login", "login"), ("encerrar sessao", "logout"), ("fluxo de trabalho", "workflow"), ("fluxos de trabalho", "workflow"), ("go back", "back"), ("work flow", "workflow"), ("set up", "setup"), ("e mail", "email"),
];

/// They say nothing about which button is meant.
const SMALL: &[&str] = &[
    "o", "a", "os", "as", "um", "uma", "de", "do", "da", "dos", "das", "no", "na", "em", "para", "pra", "pro", "ao", "e", "que", "esse", "essa", "este", "esta", "ali", "aqui", "la", "meu", "minha", "seu", "sua",
    "the", "an", "of", "to", "for", "in", "on", "your", "my", "this", "that", "and",
];

/// What kind of thing it is, if that was said: "a aba", "o link".
const KINDS: &[(&str, &[&str])] = &[
    ("botao", &["btn", "menu", "chk", "combo", "link"]), ("button", &["btn", "menu", "chk", "combo", "link"]), ("aba", &["tab"]), ("guia", &["tab"]), ("tab", &["tab"]), ("link", &["link"]),
    ("icone", &["btn", "link", "item", "img", "menu"]), ("caixa", &["chk", "edit"]), ("opcao", &["menu", "rad", "item", "btn", "link", "chk", "tab"]),
];

fn stem(word: &str) -> String {
    for (end, to) in [("coes", "cao"), ("soes", "sao"), ("oes", "ao"), ("aes", "ao"), ("ais", "al"), ("eis", "el"), ("ies", "y"), ("ches", "ch"), ("shes", "sh"), ("res", "r")] {
        if let Some(head) = word.strip_suffix(end).filter(|h| h.len() >= 2) {
            // "Features" keeps its e, "servidores" does not.
            if end == "res" && !head.ends_with(['o', 'e', 'a']) { break; }
            return format!("{head}{to}");
        }
    }
    match word.strip_suffix('s') {
        Some(head) if word.len() > 3 && !head.ends_with(['s', 'u', 'i']) => head.to_string(),
        _ => word.to_string(),
    }
}

/// The words that matter, without accents and plurals.
fn words(text: &str) -> Vec<String> {
    let text = fold(&text.to_lowercase());
    let mut plain = format!(" {} ", text.split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).collect::<Vec<_>>().join(" "));
    for (two, one) in PAIRS {
        plain = plain.replace(&format!(" {two} "), &format!(" {one} "));
    }
    let all: Vec<String> = plain.split_whitespace().map(stem).collect();
    let kept: Vec<String> = all.iter().filter(|w| !SMALL.contains(&w.as_str())).cloned().collect();
    // "A" may be all that a button is called.
    if kept.is_empty() { all } else { kept }
}

fn means(portuguese: &str, english: &str) -> bool {
    WORDS.iter().any(|(p, e)| *p == portuguese && e.split(' ').any(|e| e == english))
}

/// The same words, each in either language, in any order.
fn translated(said: &[String], name: &[String]) -> bool {
    let mut left: Vec<&String> = name.iter().collect();
    said.len() == name.len() && said.iter().all(|s| {
        left.iter().position(|n| *n == s || means(s, n) || means(n, s)).map(|at| { left.remove(at); }).is_some()
    })
}

/// Letters that have to change to turn one word into the other.
fn distance(a: &str, b: &str) -> usize {
    let b: Vec<char> = b.chars().collect();
    let mut row: Vec<usize> = (0..=b.len()).collect();
    for (i, x) in a.chars().enumerate() {
        let mut corner = row[0];
        row[0] = i + 1;
        for (j, y) in b.iter().enumerate() {
            let next = (corner + usize::from(x != *y)).min(row[j] + 1).min(row[j + 1] + 1);
            corner = std::mem::replace(&mut row[j + 1], next);
        }
    }
    row[b.len()]
}

/// How well a name fits, 0 being the best: the same words, the same in the other language, a
/// part of a longer name, the same but for a letter or two that was misheard.
fn level(said: &[String], name: &str) -> Option<u8> {
    let name = words(name);
    if name.is_empty() || said.is_empty() {
        return None;
    }
    let (one, other) = (said.concat(), name.concat());
    if one == other {
        return Some(0);
    }
    if translated(said, &name) {
        return Some(1);
    }
    if one.chars().count() >= 3 && name.len() > said.len() && name.windows(said.len()).any(|w| w == said) {
        return Some(2);
    }
    // Numbers are never misheard by one: 20 is not 21.
    let numbers = |w: &str| w.chars().filter(char::is_ascii_digit).collect::<String>();
    let long = one.chars().count().min(other.chars().count());
    (long >= 6 && numbers(&one) == numbers(&other) && one.chars().next() == other.chars().next() && distance(&one, &other) <= long / 7 + 1 - usize::from(long < 7)).then_some(3)
}

/// The one thing on the screen that these words name, and how well.
pub(crate) fn find<'a>(snap: &'a UiSnapshot, said: &str) -> Option<(&'a UiNode, u8)> {
    let mut want = words(said);
    let mut kinds: Option<&[&str]> = None;
    if want.len() > 1 {
        if let Some((_, roles)) = KINDS.iter().find(|(word, _)| *word == want[0]) {
            kinds = Some(roles);
            want.remove(0);
        }
    }
    let page = buadive_uia::view::page(snap);
    let mut hits: Vec<(u8, bool, &UiNode)> = snap.nodes.iter()
        .filter(|n| n.is_interactive() && n.is_enabled && !n.rect.is_empty() && !matches!(n.role.as_str(), "doc" | "win" | "pane") && kinds.is_none_or(|k| k.contains(&n.role.as_str())))
        .filter_map(|n| {
            let (x, y) = n.center();
            Some((level(&want, &n.name)?, page.is_some_and(|p| !p.contains_point(x, y)), n))
        }).collect();
    let best = hits.iter().map(|h| (h.0, h.1)).min()?;
    hits.retain(|h| (h.0, h.1) == best);
    // A link inside a row of the same name is one thing.
    let mut one = hits[0].2;
    for (_, _, n) in &hits[1..] {
        let ((x, y), (a, b)) = (n.center(), one.center());
        if !one.rect.contains_point(x, y) && !n.rect.contains_point(a, b) {
            return None;
        }
        if buadive_uia::aim::takes_clicks(n) && (!buadive_uia::aim::takes_clicks(one) || n.rect.area() < one.rect.area()) { one = n; }
    }
    Some((one, best.0))
}

/// The one line of a picture that has these words and no others.
pub(crate) fn in_picture(lines: &[buadive_cursor::ocr::Line], said: &str) -> Option<(String, (i32, i32))> {
    let want = words(said);
    let hits: Vec<(u8, &buadive_cursor::ocr::Line)> = lines.iter().filter_map(|l| Some((level(&want, &l.text()).filter(|l| *l < 2)?, l))).collect();
    let best = hits.iter().map(|h| h.0).min()?;
    let mut top = hits.iter().filter(|h| h.0 == best);
    let first = top.next()?;
    top.next().is_none().then(|| (first.1.text(), first.1.center()))
}

/// What a request to open or choose something names: "abra o run 28", "entra em configurações".
/// `None` if there is more to it.
pub(crate) fn named(request: &str) -> Option<String> {
    const VERBS: &[&str] = &[
        "abra", "abre", "abrir", "entre", "entra", "entrar", "va", "vai", "acesse", "acessa", "acessar", "selecione", "seleciona", "selecionar", "escolha", "escolhe", "escolher", "open", "select", "choose",
    ];
    let parts = buadive_core::speech::parts(request);
    let [part] = &parts[..] else { return None };
    let all: Vec<&str> = part.text.split_whitespace().map(|w| w.trim_matches(|c: char| !c.is_alphanumeric())).filter(|w| !w.is_empty()).collect();
    let verb = all.iter().position(|w| VERBS.contains(&fold(&w.to_lowercase()).as_str()))?;
    // "Jarvis, por favor, abra …" is fine, "quando terminar abra …" is not.
    let polite = |w: &&str| matches!(fold(&w.to_lowercase()).as_str(), "jarvis" | "dive" | "bua" | "por" | "favor" | "ai" | "agora" | "entao" | "ok" | "please" | "pode" | "voce");
    let mut rest: Vec<&str> = all[verb + 1..].to_vec();
    while rest.last().is_some_and(polite) { rest.pop(); }
    (all[..verb].iter().all(polite) && (1..=6).contains(&rest.len()) && !rest.iter().any(|w| matches!(fold(&w.to_lowercase()).as_str(), "e" | "mais" | "outra" | "outro" | "nova" | "novo" | "ultimo" | "ultima" | "primeiro" | "primeira" | "segundo" | "segunda")))
        .then(|| rest.join(" "))
}

/// The way to open what was named, if it is on the screen: the title of a row on a page, a double
/// click on a file.
pub(crate) fn opens(snap: &UiSnapshot, request: &str) -> Option<serde_json::Value> {
    let said = named(request)?;
    let (node, level) = find(snap, &said)?;
    let sure = level < 2 || level == 2 && words(&said).len() >= 2;
    if !sure || matches!(node.role.as_str(), "edit" | "chk") {
        return None;
    }
    if node.role == "item" {
        if !buadive_uia::is_browser_process(&snap.window.process_name) {
            return Some(serde_json::json!({"id": node.id, "name": node.name, "double": true}));
        }
        if let Some(title) = buadive_uia::aim::title_link(node, &snap.nodes) {
            return Some(serde_json::json!({"id": title.id, "name": title.name}));
        }
    }
    Some(serde_json::json!({"id": node.id, "name": node.name}))
}

#[cfg(test)]
mod tests {
    use super::*;
    use buadive_uia::{Rect, UiAction};

    fn node(id: usize, role: &str, name: &str) -> UiNode {
        let top = id as i32 * 30;
        UiNode { id: format!("e{id}"), role: role.into(), name: name.into(), is_enabled: true, rect: Rect { left: 10, top, right: 200, bottom: top + 24 },
            actions: vec![UiAction::Invoke], ..Default::default() }
    }

    fn screen(all: &[(&str, &str)]) -> UiSnapshot {
        UiSnapshot { nodes: all.iter().enumerate().map(|(i, (r, n))| node(i + 1, r, n)).collect(), ..Default::default() }
    }

    #[test]
    fn a_button_is_found_in_either_language_and_if_misheard() {
        let s = screen(&[("btn", "Settings"), ("link", "Workflows"), ("btn", "Load game"), ("tab", "Histórico"), ("btn", "Sign in"), ("btn", "Run workflow"), ("link", "Notificações"), ("btn", "Cancel run"), ("item", "Excalidraw")]);
        let hit = |said: &str| find(&s, said).map(|(n, _)| n.name.as_str());
        assert_eq!(hit("configurações"), Some("Settings"));
        assert_eq!(hit("o botão de configurações"), Some("Settings"));
        assert_eq!(hit("carregar jogo"), Some("Load game"));
        assert_eq!(hit("Load Game"), Some("Load game"));
        assert_eq!(hit("work flow"), Some("Workflows"));
        assert_eq!(hit("entrar"), Some("Sign in"));
        assert_eq!(hit("history"), Some("Histórico"));
        assert_eq!(hit("notificacao"), Some("Notificações"));
        assert_eq!(hit("a aba histórico"), Some("Histórico"));
        assert_eq!(hit("o botão histórico"), None, "it is a tab");
        assert_eq!(hit("Excalidrau"), Some("Excalidraw"));
        assert_eq!(hit("cancelar execução"), None, "not a word that is known");
        assert_eq!(hit("jogo novo"), None);
    }

    #[test]
    fn two_of_a_kind_and_other_numbers_are_left_to_the_model() {
        let s = screen(&[("btn", "Run 20 of the app"), ("btn", "Run 21 of the app"), ("btn", "Close"), ("btn", "Close"), ("link", "Version 1234567")]);
        assert_eq!(find(&s, "run 2").map(|(n, _)| n.name.clone()), None);
        assert_eq!(find(&s, "run").map(|(n, _)| n.name.clone()), None);
        assert_eq!(find(&s, "run 21").map(|(n, l)| (n.name.clone(), l)), Some(("Run 21 of the app".into(), 2)));
        assert_eq!(find(&s, "fechar").map(|(n, _)| n.name.clone()), None);
        assert_eq!(find(&s, "version 1234568").map(|(n, _)| n.name.clone()), None);
        // The link in a row of the same name is the same thing.
        let mut row = screen(&[("item", "Inbox"), ("link", "Inbox")]);
        row.nodes[0].rect = Rect { left: 0, top: 50, right: 400, bottom: 90 };
        assert_eq!(find(&row, "caixa de entrada").map(|(n, _)| n.id.clone()), None);
        assert_eq!(find(&row, "inbox").map(|(n, _)| n.id.clone()), Some("e2".into()));
    }

    #[test]
    fn opening_needs_one_plain_request() {
        assert_eq!(named("Abra o run 28").as_deref(), Some("o run 28"));
        assert_eq!(named("Jarvis, entra em configurações, por favor.").as_deref(), Some("em configurações"));
        assert_eq!(named("Abra o run 28 e cancele"), None);
        assert_eq!(named("Abra o primeiro resultado"), None);
        assert_eq!(named("Quando terminar abra o run 28"), None);
        assert_eq!(named("O que tem no run 28?"), None);
        let mut s = screen(&[("item", "Run 28 of the app"), ("link", "The app")]);
        s.nodes[0].rect = Rect { left: 0, top: 50, right: 900, bottom: 90 };
        s.window.process_name = "msedge.exe".into();
        assert_eq!(opens(&s, "Abra o run 28").unwrap()["id"], "e2", "the title of the row");
        s.window.process_name = "explorer.exe".into();
        assert_eq!(opens(&s, "Abra o run 28").unwrap()["double"], true);
        assert_eq!(opens(&s, "Abra o app").unwrap()["id"], "e2");
        assert_eq!(opens(&s, "Abra o run"), None, "one word of a longer name is a guess");
    }

    #[test]
    fn a_whole_screen_takes_no_time() {
        let many: Vec<(String, String)> = (0..800).map(|i| ("link".to_string(), format!("Some longer name of element number {i}"))).collect();
        let s = screen(&many.iter().map(|(r, n)| (r.as_str(), n.as_str())).collect::<Vec<_>>());
        let begun = std::time::Instant::now();
        for _ in 0..10 { assert!(find(&s, "configurações avançadas").is_none()); }
        eprintln!("[MEASURED] 800 names in {:?}", begun.elapsed() / 10);
        assert!(begun.elapsed().as_millis() < 3_000);
    }
}
