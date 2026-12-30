//! What the model is told about the screen. A page has hundreds of elements and the model reads
//! about a hundred. They used to be the first hundred in the order of the page, and a menu that
//! has just opened usually comes last in it, so the model clicked "More actions" and never saw
//! "Cancel run". Here everything on the screen is weighed: what is new, what the request talks
//! about, what can be pressed. Only arithmetic on the list, so it is the same everywhere.
use crate::types::{holds, same_letters, truncate_str, Rect, UiNode, UiSnapshot};
use buadive_core::portuguese::fold;
use std::collections::HashMap;

/// How many elements are listed.
const LISTED: usize = 100;
/// Static text among them, unless the request talks about it.
const TEXTS: usize = 34;
/// Below this it only takes the model's time: the extensions of a browser, the names of areas.
const WORTH: i32 = 6;
/// So close, it is the same place.
const NEAR: i32 = 14;

/// What was on the screen at one moment, to tell later what is new.
#[derive(Debug, Clone, Default)]
pub struct Seen {
    hwnd: isize,
    places: HashMap<String, Vec<(i32, i32)>>,
}

fn key(node: &UiNode) -> String {
    format!("{}|{}", node.role, node.name.trim())
}

fn tells(node: &UiNode) -> bool {
    !node.name.trim().is_empty() && !matches!(node.role.as_str(), "win" | "pane" | "doc")
}

impl Seen {
    pub fn of(snap: &UiSnapshot) -> Self {
        let mut places: HashMap<String, Vec<(i32, i32)>> = HashMap::new();
        for node in snap.nodes.iter().filter(|n| tells(n)) {
            places.entry(key(node)).or_default().push(node.center());
        }
        Self { hwnd: snap.window.hwnd, places }
    }
}

/// What came since, such as the entries of a menu. Nothing if it is another window or page,
/// because then all of it is new.
pub fn fresh<'a>(snap: &'a UiSnapshot, before: &Seen) -> Vec<&'a UiNode> {
    if before.hwnd != snap.window.hwnd || before.places.is_empty() {
        return Vec::new();
    }
    let mut count: HashMap<String, usize> = HashMap::new();
    for node in snap.nodes.iter().filter(|n| tells(n)) {
        *count.entry(key(node)).or_default() += 1;
    }
    let all: Vec<&UiNode> = snap.nodes.iter().filter(|n| tells(n)).collect();
    let new: Vec<&UiNode> = all.iter().copied().filter(|n| {
        let k = key(n);
        before.places.get(&k).is_none_or(|old| {
            let (x, y) = n.center();
            // One more "Close" than before, in a place where none was.
            count[&k] > old.len() && !old.iter().any(|(ox, oy)| (ox - x).abs() <= NEAR && (oy - y).abs() <= NEAR)
        })
    }).collect();
    if new.len() > 24 && new.len() * 10 > all.len() * 6 { Vec::new() } else { new }
}

/// Whether the request is about something that the list names: "cancele o run 31", with a row
/// "Run 31". A picture would tell the model nothing about it, and reading one takes it 0.4 s.
pub fn names_what_is_asked(snap: &UiSnapshot, request: &str) -> bool {
    /// What is done, and what kind of thing it is done to. Neither tells which one is meant.
    const PLAIN: &[&str] = &[
        "abr", "fech", "cliq", "clic", "aper", "seleci", "escolh", "marq", "cancel", "volt", "entr", "acess", "coloq", "coloc", "troq", "troc", "mud", "ative", "ativ", "desativ", "pule", "pula", "paus", "toq", "toca",
        "aba", "botao", "link", "janela", "pagina", "site", "item", "linha", "opcao", "menu", "conversa", "chat", "programa", "aplicativo", "app", "favor", "jarvis", "dive", "agora", "quero", "queria", "pode", "voce",
        "open", "close", "click", "press", "select", "choose", "switch", "please", "tab", "button", "page", "window",
    ];
    let words: Vec<String> = fold(&request.to_lowercase()).split(|c: char| !c.is_alphanumeric())
        .filter(|w| w.chars().count() >= 3 || w.chars().any(|c| c.is_ascii_digit())).filter(|w| !SMALL.contains(w) && !PLAIN.iter().any(|p| w.starts_with(p))).map(str::to_owned).collect();
    let names = |n: &UiNode| {
        let has: Vec<String> = fold(&n.name.to_lowercase()).split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).map(str::to_owned).collect();
        words.iter().all(|w| has.contains(w))
    };
    (1..=5).contains(&words.len()) && snap.nodes.iter().any(|n| tells(n) && n.name.chars().count() <= 120 && names(n))
}

/// The list tells enough about the window to go by it alone.
pub fn is_rich(snap: &UiSnapshot) -> bool {
    !is_mute(snap) && snap.nodes.iter().filter(|n| tells(n)).count() >= 12
}

/// A web page with nothing on it yet: no text and nothing to press. A game or a picture has a
/// canvas or an image there.
pub fn is_blank(snap: &UiSnapshot) -> bool {
    page(snap).is_some_and(|p| !snap.nodes.iter().any(|n| {
        let (x, y) = n.center();
        n.role != "tab" && !matches!(n.role.as_str(), "win" | "pane" | "doc") && p.contains_point(x, y) && n.rect.area() > 0
    }))
}

/// The window shows something of which the list knows nothing: a game, a drawing, a page that is
/// one picture. What the browser itself has around the page does not count.
pub fn is_mute(snap: &UiSnapshot) -> bool {
    // A page has an address. The text area of an editor is a "doc" as well.
    let page = snap.nodes.iter().filter(|n| n.role == "doc" && n.value.as_deref().is_some_and(|v| v.contains("://"))).max_by_key(|n| n.rect.area());
    snap.is_sparse || page.is_some_and(|p| snap.nodes.iter().filter(|n| {
        let (x, y) = n.center();
        tells(n) && n.role != "tab" && p.rect.contains_point(x, y)
    }).count() < 3)
}

/// What matters now.
#[derive(Default)]
pub struct Focus<'a> {
    pub request: &'a str,
    pub before: Option<&'a Seen>,
    pub clicked: Option<(i32, i32)>,
    /// What an element is known to open, by its id.
    pub opens: HashMap<String, Vec<String>>,
}

const SMALL: &[&str] = &[
    "que", "com", "para", "por", "favor", "uma", "uns", "das", "dos", "nas", "nos", "mais", "isso", "esse", "essa", "este", "esta", "aqui", "agora", "voce", "pode", "quero",
    "clique", "clica", "abra", "abre", "feche", "fecha", "the", "and", "for", "this", "that", "please", "you", "click", "open",
];

fn words(text: &str) -> Vec<String> {
    fold(&text.to_lowercase()).split(|c: char| !c.is_alphanumeric()).filter(|w| w.chars().count() >= 3 && !SMALL.contains(w)).map(str::to_owned).collect()
}

/// "Cancele" and "Cancel", "configurações" and "configurar": the same beginning is enough.
fn alike(a: &str, b: &str) -> bool {
    let same = a.chars().zip(b.chars()).take_while(|(a, b)| a == b).count();
    let shorter = a.chars().count().min(b.chars().count());
    a == b || same >= 4 && same * 10 >= shorter * 8 || same >= 5
}

/// The part of a browser that shows the page. The rest is the browser's own buttons.
pub fn page(snap: &UiSnapshot) -> Option<Rect> {
    if !crate::is_browser_process(&snap.window.process_name) {
        return None;
    }
    snap.nodes.iter().filter(|n| n.role == "doc").map(|n| n.rect).max_by_key(Rect::area)
}

/// Says nothing that another element does not say: the row around a link of the same name, the
/// text on a button, a separator.
fn redundant(node: &UiNode, nodes: &[UiNode]) -> bool {
    let name = node.name.trim();
    match node.role.as_str() {
        // The header names the window already.
        "win" | "pane" => true,
        _ if node.has_focus => false,
        "custom" => node.actions.is_empty() && node.value.is_none() || name == "Separator",
        "item" | "text" | "group" => nodes.iter().any(|n| {
            let (x, y) = if node.role == "text" { node.center() } else { n.center() };
            let holder = if node.role == "text" { n } else { node };
            n.id != node.id && holder.rect.contains_point(x, y) && n.role != node.role
                && matches!(n.role.as_str(), "btn" | "link" | "tab" | "menu" | "chk" | "rad" | "edit" | "combo" | "item")
                && (n.name.trim() == name || node.role == "text" && n.name.contains(name))
        }),
        _ => false,
    }
}

/// What tells one "Close" from the others: the row or tab that holds it, else its neighbor.
pub fn context(node: &UiNode, nodes: &[UiNode]) -> Option<String> {
    let name = node.name.trim();
    let (x, y) = node.center();
    let twin = |n: &UiNode| n.name.trim() == name;
    let speaks = |n: &&UiNode| n.id != node.id && !twin(n) && n.name.trim().chars().count() >= 3;
    let holder = nodes.iter().filter(speaks)
        .filter(|n| matches!(n.role.as_str(), "item" | "tab" | "group" | "list" | "tree" | "custom" | "menu") && n.rect.contains_point(x, y) && n.rect.area() > node.rect.area())
        .filter(|h| nodes.iter().filter(|n| twin(n) && n.is_interactive() && { let (x, y) = n.center(); h.rect.contains_point(x, y) }).count() == 1)
        .min_by_key(|n| n.rect.area());
    let beside = || nodes.iter().filter(speaks)
        .filter(|n| matches!(n.role.as_str(), "text" | "link" | "item" | "edit" | "img") && (n.center().1 - y).abs() <= (node.rect.height() / 2).max(NEAR))
        // What a row is about stands at its left.
        .min_by_key(|n| { let dx = n.center().0 - x; if dx <= 0 { -dx } else { 2_000 + dx } });
    let above = || nodes.iter().filter(speaks)
        .filter(|n| matches!(n.role.as_str(), "text" | "link") && (1..=80).contains(&(y - n.center().1)) && n.rect.left <= node.rect.right && n.rect.right >= node.rect.left)
        .min_by_key(|n| y - n.center().1);
    holder.or_else(beside).or_else(above).map(|n| truncate_str(&n.name, 44))
}

/// The one of several elements of this name that belongs to `of`, a row, a tab or a neighbor.
pub fn which<'a>(snap: &'a UiSnapshot, name: &str, of: &str) -> Option<&'a UiNode> {
    let (name, of) = (same_letters(name), same_letters(of));
    // "Run 2" is not "Run 20". A long name is cut in the list, so its end may be missing.
    let fits = |c: &str| {
        let whole = same_letters(c);
        if whole == of { return Some(0); }
        (holds(&whole, &of).is_some() || !whole.is_empty() && (holds(&of, &whole).is_some() || c.ends_with('…') && of.contains(&whole))).then_some(1)
    };
    let mut hits: Vec<(i32, &UiNode)> = snap.nodes.iter().filter(|n| n.is_interactive() && same_letters(&n.name) == name)
        .filter_map(|n| Some((fits(&context(n, &snap.nodes)?)?, n))).collect();
    hits.sort_by_key(|(off, _)| *off);
    match hits[..] {
        [(_, only)] => Some(only),
        [(a, first), (b, _), ..] if a < b => Some(first),
        _ => None,
    }
}

fn weight(node: &UiNode, asked: &[String], new: bool, chrome: bool, clicked: Option<(i32, i32)>) -> i32 {
    let mut w = match node.role.as_str() {
        "edit" | "combo" => 50,
        "menu" => 45,
        "btn" | "chk" | "rad" | "tab" | "slider" => 40,
        "doc" => 60,
        "link" => 34,
        "item" => 30,
        "list" | "tree" => 16,
        "text" => 20,
        "img" => 12,
        _ => 3,
    };
    if !asked.is_empty() && words(&node.name).iter().any(|n| asked.iter().any(|a| alike(a, n))) {
        w += 60;
    }
    if new { w += 70; }
    if node.has_focus { w += 40; }
    if !node.is_enabled { w -= 20; }
    if chrome {
        // The address and the way back are needed often, the extensions hardly ever.
        w -= if matches!(node.role.as_str(), "edit" | "tab") || matches!(node.name.as_str(), "Back" | "Voltar" | "New Tab" | "Nova guia" | "Close" | "Fechar") { 5 } else { 38 };
    }
    if clicked.is_some_and(|(x, y)| (node.center().0 - x).abs() <= 180 && (node.center().1 - y).abs() <= 180) { w += 12; }
    w
}

/// The names that matter most for a request, without the browser's own buttons.
pub fn names<'a>(snap: &'a UiSnapshot, request: &str, most: usize) -> Vec<&'a str> {
    let (asked, page) = (words(request), page(snap));
    let mut ranked: Vec<(i32, usize)> = snap.nodes.iter().enumerate()
        .filter(|(_, n)| !n.name.trim().is_empty() && matches!(n.role.as_str(), "btn" | "tab" | "edit" | "menu" | "link" | "combo" | "item"))
        .filter(|(_, n)| page.is_none_or(|p| { let (x, y) = n.center(); p.contains_point(x, y) }))
        .map(|(i, n)| (-weight(n, &asked, false, false, None), i)).collect();
    ranked.sort_unstable();
    let mut out: Vec<&str> = Vec::new();
    for (_, i) in ranked {
        let name = snap.nodes[i].name.trim();
        if !out.contains(&name) { out.push(name); }
        if out.len() == most { break; }
    }
    out
}

fn line(node: &UiNode, holder: Option<String>, opens: Option<&Vec<String>>, chrome: bool) -> String {
    let limit = if matches!(node.role.as_str(), "text" | "item" | "link" | "edit") { 120 } else { 64 };
    let mut out = format!("{} {} ", node.id, node.role);
    if !node.name.is_empty() {
        out += &format!("\"{}\"", truncate_str(&node.name, limit));
    } else if !node.automation_id.is_empty() {
        out += &format!("#{}", truncate_str(&node.automation_id, 36));
    } else {
        out += "\"\"";
    }
    if let Some(holder) = holder { out += &format!(" of \"{holder}\""); }
    // The address behind every link is long and hardly ever used.
    if let Some(value) = node.value.as_ref().filter(|v| !v.is_empty() && **v != node.name && node.role != "link") {
        out += &format!(" val=\"{}\"", truncate_str(value, if chrome || node.role == "doc" { 90 } else { 64 }));
    }
    if let Some(state) = &node.state { out += &format!(" ({state})"); }
    if node.has_focus { out += " *FOCUS*"; }
    let (x, y) = node.center();
    out += &format!(" @({x},{y})");
    if let Some(opens) = opens {
        out += &format!(" opens: {}", opens.iter().take(7).map(|n| format!("\"{}\"", truncate_str(n, 32))).collect::<Vec<_>>().join(", "));
    }
    out.push('\n');
    out
}

/// The screen for the model: the window, then what is new, then what matters most, in the order
/// of the page.
pub fn describe(snap: &UiSnapshot, focus: &Focus) -> String {
    let asked = words(focus.request);
    let page = page(snap);
    let chrome = |n: &UiNode| page.is_some_and(|p| { let (x, y) = n.center(); n.role != "doc" && !p.contains_point(x, y) });
    let new: Vec<&str> = focus.before.map(|b| fresh(snap, b)).unwrap_or_default().iter().map(|n| n.id.as_str()).collect();
    let is_new = |n: &UiNode| new.contains(&n.id.as_str());
    let useful: Vec<&UiNode> = snap.nodes.iter().filter(|n| !redundant(n, &snap.nodes)).collect();

    let mut ranked: Vec<(i32, usize)> = useful.iter().enumerate().map(|(i, n)| (weight(n, &asked, is_new(n), chrome(n), focus.clicked), i)).collect();
    // The third "More actions" says less than the first, unless the request is about it.
    let mut times: HashMap<&str, i32> = HashMap::new();
    for (w, i) in &mut ranked {
        let seen = times.entry(useful[*i].name.trim()).or_default();
        *seen += 1;
        if !useful[*i].name.is_empty() && *seen > 3 { *w -= (3 * (*seen - 3)).min(24); }
    }
    ranked.sort_by_key(|(w, i)| (-w, *i));
    let mut texts = 0;
    let mut chosen: Vec<usize> = ranked.into_iter().filter(|(w, i)| {
        if *w < WORTH { return false; }
        let plain = useful[*i].role == "text" && *w < 60;
        texts += usize::from(plain);
        !plain || texts <= TEXTS
    }).take(LISTED).map(|(_, i)| i).collect();
    chosen.sort_unstable();

    let mut names: HashMap<&str, usize> = HashMap::new();
    for node in snap.nodes.iter().filter(|n| n.is_interactive() && !n.name.trim().is_empty() && !redundant(n, &snap.nodes)) {
        *names.entry(node.name.trim()).or_default() += 1;
    }
    let write = |n: &UiNode| {
        let holder = (n.is_interactive() && names.get(n.name.trim()).is_some_and(|c| *c > 1)).then(|| context(n, &snap.nodes)).flatten();
        line(n, holder, focus.opens.get(&n.id), chrome(n))
    };
    let mut out = snap.header();
    let (first, rest): (Vec<usize>, Vec<usize>) = chosen.iter().partition(|i| is_new(useful[**i]));
    if !first.is_empty() {
        out += "NEW SINCE YOUR LAST LOOK:\n";
        first.iter().for_each(|i| out += &write(useful[*i]));
        out += "ALSO ON THE SCREEN:\n";
    } else {
        out += "UI:\n";
    }
    rest.iter().for_each(|i| out += &write(useful[*i]));
    if useful.len() > chosen.len() {
        out += &format!("({} more on the screen are not listed. A click by exact name reaches them too.)\n", useful.len() - chosen.len());
    }
    if snap.is_sparse {
        out += "[Note: UIA tree is sparse on this window; rely on the picture.]\n";
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::types::{UiAction, WindowInfo};

    fn node(id: usize, role: &str, name: &str, x: i32, y: i32, w: i32, h: i32) -> UiNode {
        UiNode {
            id: format!("e{id}"), role: role.into(), name: name.into(), is_enabled: true,
            rect: Rect { left: x - w / 2, top: y - h / 2, right: x + w / 2, bottom: y + h / 2 },
            actions: if matches!(role, "btn" | "link" | "menu") { vec![UiAction::Invoke] } else { vec![] }, ..Default::default()
        }
    }

    #[test]
    fn a_named_row_needs_no_picture() {
        let snap = runs(false);
        for (request, named) in [
            ("Cancele o run 21", true), ("Abra o run 21, por favor", true), ("Clica em workflow 7", true), ("Cancele o run 99", false), ("Feche a aba", false),
            ("Qual run está vermelho?", false), ("Clica no botão azul", false), ("Abra o primeiro run", false),
        ] {
            assert_eq!(names_what_is_asked(&snap, request), named, "{request}");
        }
    }

    #[test]
    fn a_page_that_is_one_picture_is_mute() {
        let mut snap = runs(false);
        snap.nodes[0].value = Some("https://example.com/runs".into());
        assert!(!is_mute(&snap));
        // Only the browser's own buttons and the page are left.
        snap.nodes.truncate(23);
        assert!(is_mute(&snap));
        assert!(is_blank(&snap));
        assert!(!is_blank(&runs(false)));
        snap.nodes[0].value = Some("Dear all,".into());
        assert!(!is_mute(&snap), "an editor with text");
    }

    /// Like the list of workflow runs, with the menu at the end of the page as such menus are.
    fn runs(menu: bool) -> UiSnapshot {
        let mut nodes = vec![node(1, "doc", "Actions", 640, 440, 1280, 640)];
        for i in 0..22 { nodes.push(node(nodes.len() + 1, "btn", &format!("Extension {i}"), 900 + i * 10, 60, 20, 20)); }
        for i in 0..60 { nodes.push(node(nodes.len() + 1, "link", &format!("Workflow {i}"), 130, 130 + i * 10, 200, 9)); }
        for i in 0..25 {
            let y = 130 + i * 24;
            nodes.push(node(nodes.len() + 1, "item", &format!("Run {i} of the app"), 780, y, 900, 22));
            nodes.push(node(nodes.len() + 1, "link", "The app", 430, y, 200, 12));
            nodes.push(node(nodes.len() + 1, "btn", "More actions", 1214, y, 20, 20));
        }
        if menu {
            for (i, name) in ["Cancel run", "Delete workflow run"].iter().enumerate() { nodes.push(node(nodes.len() + 1, "menu", name, 1150, 160 + i as i32 * 26, 160, 24)); }
        }
        UiSnapshot { window: WindowInfo { hwnd: 7, title: "Actions - Brave".into(), process_name: "brave.exe".into(), rect: Rect { left: 0, top: 0, right: 1280, bottom: 768 }, ..Default::default() }, nodes, ..Default::default() }
    }

    #[test]
    fn a_menu_at_the_end_of_the_page_comes_first() {
        let (before, now) = (Seen::of(&runs(false)), runs(true));
        assert!(!now.nodes[..104].iter().any(|n| n.name == "Cancel run"), "the old list ended before it");
        let said = describe(&now, &Focus { request: "Cancele a execução", before: Some(&before), ..Default::default() });
        let place = |what: &str| said.find(what).unwrap_or(usize::MAX);
        assert!(place("Cancel run") < place("ALSO ON THE SCREEN") && place("Cancel run") < place("More actions"), "{said}");
        assert_eq!(fresh(&now, &before).len(), 2);
        assert!(said.contains("not listed") && !said.contains("Extension 5"), "{said}");
    }

    #[test]
    fn twins_are_told_apart_and_what_was_asked_for_is_listed() {
        let said = describe(&runs(false), &Focus { request: "abra o workflow 57", ..Default::default() });
        assert!(said.contains("btn \"More actions\" of \"Run 0 of the app\""), "{said}");
        assert!(said.contains("\"Workflow 57\""), "{said}");
        // Another page has nothing "new", because all of it is.
        let mut other = runs(true);
        other.nodes.iter_mut().for_each(|n| n.name = format!("other {}", n.name));
        assert!(fresh(&other, &Seen::of(&runs(false))).is_empty());
    }

    #[test]
    fn one_of_many_is_found_by_its_row() {
        let snap = runs(false);
        let button = which(&snap, "More actions", "Run 7 of the app").unwrap();
        assert_eq!(context(button, &snap.nodes).as_deref(), Some("Run 7 of the app"));
        assert!(which(&snap, "More actions", "Run 77").is_none() && which(&snap, "More actions", "of the app").is_none() && which(&snap, "More actions", "").is_none());
    }

    #[test]
    fn nothing_is_said_twice() {
        let mut snap = runs(false);
        snap.nodes = vec![node(1, "item", "Code", 47, 186, 60, 30), node(2, "link", "Code", 47, 183, 50, 20), node(3, "text", "Code", 47, 183, 30, 10), node(4, "custom", "Separator", 5, 5, 2, 20),
            node(5, "item", "Run 3", 300, 300, 400, 40), node(6, "text", "in progress", 300, 300, 80, 10)];
        let said = describe(&snap, &Focus::default());
        assert_eq!(said.matches("\"Code\"").count(), 1, "{said}");
        assert!(said.contains("link \"Code\"") && said.contains("Run 3") && said.contains("in progress") && !said.contains("Separator"));
    }
}
