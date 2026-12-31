//! Remembers how requests were done, so that the same request runs again at once, without the
//! model, and a similar one starts from the steps that worked. "Cancele o run 31" also teaches
//! "cancele o run 45": what differs between the two requests is changed in the steps too.
//!
//! Kept on disk with the other memory, as words and not as pictures. A step without a name, such
//! as a tile of a game, is kept as a tiny look of that place, see [`buadive_cursor::spot`].
use buadive_core::speech;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

const MAX_RECIPES: usize = 400;
/// All of it together, in bytes.
const MAX_FILE: usize = 256 * 1024;
const MAX_STEPS: usize = 20;
const MAX_TEXT: usize = 300;

/// Tools that mean the same on any screen: no numbers of elements, no positions.
const ANYWHERE: &[&str] = &[
    "open_url", "open_app", "open_path", "switch_tab", "window_control", "focus_window", "hotkey", "scroll", "type_text", "click",
    "repeat", "clipboard_write", "fill_drawing", "wait", "move_notch", "move_reply", "set_volume", "media", "set_brightness",
];

#[derive(Debug, Clone, Serialize, Deserialize)]
struct Recipe {
    request: String,
    /// The program in front, unless the first step brings the right one.
    app: String,
    steps: Vec<(String, Value)>,
    summary: String,
    /// The steps alone lead to the result, so the model is not needed.
    exact: bool,
    worked: u32,
}

#[derive(Clone, Default)]
pub(crate) struct Recipes {
    file: Option<PathBuf>,
    list: Arc<Mutex<Option<Vec<Recipe>>>>,
}

/// What was done for the current request, in a form that can run again.
#[derive(Debug, Default)]
pub(crate) struct Trail {
    steps: Vec<(String, Value)>,
    app: String,
    /// Some step only made sense on that screen.
    bound: bool,
}

/// True for steps that need no look at the screen first and destroy nothing.
pub(crate) fn blind(tool: &str, args: &Value) -> bool {
    let look = args["look"].is_string();
    let placed = ["id", "x", "y", "at", "from_x", "from_id", "one_of", "pick", "watch_id", "strokes"].iter().any(|k| !args[*k].is_null());
    let named = tool != "click" || look || args["name"].as_str().is_some_and(|n| !n.trim().is_empty());
    // A repeat is as blind as what it repeats.
    let inside = tool != "repeat" || args["steps"].as_array().is_some_and(|all| all.iter().all(|s| {
        let tool = s["tool"].as_str().unwrap_or("");
        tool != "repeat" && blind(tool, &s["args"])
    }));
    ANYWHERE.contains(&tool) && !placed && named && inside && crate::guard::check(tool, args, "", false, None) == crate::guard::Verdict::Go
}

/// Words that point at something on the screen or in the conversation.
fn points(words: &[String]) -> bool {
    words.iter().any(|w| {
        matches!(w.as_str(), "isso" | "isto" | "esse" | "essa" | "este" | "esta" | "aquele" | "aquela" | "ele" | "ela" | "eles" | "elas" | "ali" | "aqui" | "la"
            | "dele" | "dela" | "nele" | "nela" | "desse" | "dessa" | "nesse" | "nessa" | "outro" | "outra" | "novo" | "mais" | "ultimo" | "ultima" | "anterior"
            | "primeiro" | "primeira" | "segundo" | "segunda" | "proximo" | "proxima" | "seguinte" | "nova" | "novas" | "novos" | "ultimos" | "ultimas" | "outros" | "outras" | "terceiro" | "terceira" | "quarto" | "quarta" | "quinto" | "quinta" | "recente" | "algum" | "alguma" | "qualquer" | "this" | "that" | "it" | "hoje" | "agora" | "ontem" | "amanha" | "sim" | "nao")
    })
}

fn bare(c: char) -> char {
    match c.to_lowercase().next().unwrap_or(c) { 'á' | 'à' | 'â' | 'ã' => 'a', 'é' | 'ê' => 'e', 'í' => 'i', 'ó' | 'ô' | 'õ' => 'o', 'ú' | 'ü' => 'u', 'ç' => 'c', c => c }
}

/// The words that matter, and where each stands in the text.
fn placed_words(text: &str) -> Vec<(String, usize, usize)> {
    const SMALL: &[&str] = &["o", "a", "os", "as", "um", "uma", "de", "do", "da", "no", "na", "em", "e", "por", "favor", "pra", "para", "mim", "jarvis", "voce", "pode", "bua", "dive"];
    let (mut out, mut word, mut from) = (Vec::new(), String::new(), 0);
    for (i, c) in text.char_indices().chain([(text.len(), ' ')]) {
        if c.is_alphanumeric() {
            if word.is_empty() { from = i; }
            word.push(bare(c));
        } else if !word.is_empty() {
            let done = std::mem::take(&mut word);
            if !SMALL.contains(&done.as_str()) { out.push((done, from, i)); }
        }
    }
    out
}

fn plain(text: &str) -> Vec<String> {
    placed_words(text).into_iter().map(|(w, ..)| w).collect()
}

/// `text` with every `old` as `new`, in words, in an address or in a file name. `None` if it is not there.
fn swapped(text: &str, old: &str, new: &str) -> Option<String> {
    let encoded = |t: &str| t.split_whitespace().map(|w| w.bytes().map(|b| if b.is_ascii_alphanumeric() { (b as char).to_string() } else { format!("%{b:02X}") }).collect::<String>()).collect::<Vec<_>>();
    let words = |t: &str| t.split_whitespace().map(str::to_owned).collect::<Vec<_>>();
    let address = text.contains("://");
    let all: Vec<char> = text.chars().collect();
    let folded: Vec<char> = all.iter().map(|c| bare(*c)).collect();
    let mut wants: Vec<(Vec<char>, &str)> = Vec::new();
    for gap in [" ", "+", "%20", "-", "_"] {
        for w in [words(old), encoded(old)] {
            let want: Vec<char> = w.join(gap).chars().map(bare).collect();
            if !want.is_empty() && !wants.iter().any(|(known, _)| *known == want) { wants.push((want, gap)); }
        }
    }
    let (mut out, mut at, mut found) = (String::new(), 0, false);
    while at < all.len() {
        let hit = wants.iter().find_map(|(want, gap)| {
            let end = at + want.len();
            if end > all.len() || folded[at] != want[0] || folded[at..end] != want[..] {
                return None;
            }
            let before = at == 0 || !all[at - 1].is_alphanumeric() || address && at >= 3 && all[at - 3] == '%';
            (before && all.get(end).is_none_or(|c| !c.is_alphanumeric())).then_some((end, *gap))
        });
        match hit {
            Some((end, gap)) => {
                // A single word does not show how the address joins several.
                let gap = if gap != " " || !address { gap } else if text.contains("%20") { "%20" } else if text.contains("?") { "+" } else { "-" };
                out += &if address { encoded(new) } else { words(new) }.join(gap);
                (at, found) = (end, true);
            }
            None => { out.push(all[at]); at += 1; }
        }
    }
    found.then_some(out)
}

/// What stands in the other request in place of what stood in the first: "31" and "45", "tênis"
/// and "guarda-chuva preto". `None` if they are not the same request with another thing in it.
fn difference(old: &str, new: &str) -> Option<(String, String)> {
    let (a, b) = (placed_words(old), placed_words(new));
    let start = a.iter().zip(&b).take_while(|(x, y)| x.0 == y.0).count();
    let end = a[start..].iter().rev().zip(b[start..].iter().rev()).take_while(|(x, y)| x.0 == y.0).count();
    let (x, y) = (&a[start..a.len() - end], &b[start..b.len() - end]);
    // The verb comes first and has to be the same.
    if start == 0 || x.is_empty() || y.is_empty() || x.len() > 5 || y.len() > 8 {
        return None;
    }
    let part = |text: &str, w: &[(String, usize, usize)]| text[w[0].1..w[w.len() - 1].2].to_string();
    let names = |w: &[(String, usize, usize)]| !points(&w.iter().map(|w| w.0.clone()).collect::<Vec<_>>());
    (names(x) && names(y)).then(|| (part(old, x), part(new, y)))
}

/// Every text in the arguments of a step, however deep. A remembered look is not text.
fn texts(value: &Value) -> Vec<&str> {
    match value {
        Value::String(text) => vec![text],
        Value::Array(all) => all.iter().flat_map(texts).collect(),
        Value::Object(map) => map.iter().filter(|(k, _)| *k != "look" && *k != "tool").flat_map(|(_, v)| texts(v)).collect(),
        _ => Vec::new(),
    }
}

fn swap_all(value: &mut Value, old: &str, new: &str) -> bool {
    match value {
        Value::String(text) => match swapped(text, old, new) {
            Some(to) => { *text = to; true }
            None => false,
        },
        Value::Array(all) => all.iter_mut().fold(false, |found, v| swap_all(v, old, new) | found),
        Value::Object(map) => map.iter_mut().filter(|(k, _)| *k != "look" && *k != "tool").fold(false, |found, (_, v)| swap_all(v, old, new) | found),
        // "Baixa 5" and then "baixa 10": the number of rounds.
        Value::Number(n) => match (old.parse::<u64>(), new.parse::<u64>()) {
            (Ok(old), Ok(new)) if n.as_u64() == Some(old) => { *value = json!(new); true }
            _ => false,
        },
        _ => false,
    }
}

/// Whom a message goes to and what is deleted or bought is thought about every time.
fn delicate(request: &str) -> bool {
    use speech::Risk::*;
    [Send, Erase, Buy, Close, Start].iter().any(|r| speech::asks_for(request, *r))
}

impl Recipe {
    /// The steps for a request that differs in one thing. That thing has to be in the steps.
    /// Not for a [`delicate`] request.
    fn adapted(&self, request: &str) -> Option<(Vec<(String, Value)>, String)> {
        let (old, new) = difference(&self.request, request).filter(|_| self.exact)?;
        // Most requests of the same kind fail here, before the costly questions.
        if !self.steps.iter().any(|(_, args)| swap_all(&mut args.clone(), &old, &new)) {
            return None;
        }
        let asked = |t: &str| speech::parts(t).iter().filter(|p| p.asks).count();
        if asked(&self.request) != asked(request) {
            return None;
        }
        let mut found = false;
        let steps = self.steps.iter().map(|(tool, args)| {
            let mut args = args.clone();
            found |= swap_all(&mut args, &old, &new);
            (tool.clone(), args)
        }).collect();
        let summary = swapped(&self.summary, &old, &new).unwrap_or_else(|| "Feito.".into());
        found.then_some((steps, summary))
    }
}

/// A plan from memory.
pub(crate) struct Again {
    pub plan: String,
    /// Made from another request, which stays right even if this one fails.
    pub adapted: bool,
}

/// Share of the words that both requests have.
fn likeness(a: &[String], b: &[String]) -> f32 {
    let common = a.iter().filter(|w| b.contains(w)).count() as f32;
    common / a.len().max(b.len()).max(1) as f32
}

impl Trail {
    /// The place of a click without a name, as it looked before the click.
    pub(crate) fn add_place(&mut self, args: &Value, spot: Option<&buadive_cursor::spot::Spot>, app: &str) {
        let mut args = args.clone();
        if let (Some(all), Some(spot)) = (args.as_object_mut(), spot) {
            for key in ["x", "y", "id"] { all.remove(key); }
            all.insert("look".into(), json!(spot.look));
            all.insert("across".into(), json!(spot.across));
            all.insert("down".into(), json!(spot.down));
        }
        self.add("click", &args, None, app);
    }

    /// `name` is the text of the element that an id stood for.
    pub(crate) fn add(&mut self, tool: &str, args: &Value, name: Option<&str>, app: &str) {
        if matches!(tool, "done" | "inspect" | "screenshot" | "list_windows" | "list_apps" | "memory_search" | "memory_read" | "read_page" | "listen") {
            return;
        }
        if self.steps.is_empty() {
            self.app = app.to_ascii_lowercase();
        }
        let mut args = args.clone();
        if let (Some(all), Some(name)) = (args.as_object_mut(), name.filter(|n| !n.trim().is_empty())) {
            if all.remove("id").is_some() {
                all.insert("name".into(), json!(name));
            }
        }
        self.bound |= !blind(tool, &args);
        self.steps.push((tool.to_string(), args));
    }

    pub(crate) fn failed(&mut self) {
        self.bound = true;
    }

    /// Where the trail stands now.
    pub(crate) fn mark(&self) -> (usize, bool) {
        (self.steps.len(), self.bound)
    }

    /// A plan with a repeat worked: what was recorded round by round becomes the plan itself.
    pub(crate) fn repeated<'a>(&mut self, mark: (usize, bool), plan: impl Iterator<Item = (&'a str, &'a Value)>, app: &str) {
        self.steps.truncate(mark.0);
        self.bound = mark.1;
        for (tool, args) in plan {
            self.add(tool, args, None, app);
        }
    }

    /// The plan depended on what was open, and is worked out anew each time. Repeated blindly,
    /// "feche o bloco de notas" would close the first of two.
    pub(crate) fn only_now(&mut self) {
        self.bound = true;
    }
}

impl Recipes {
    pub(crate) fn in_dir(root: &std::path::Path) -> Self {
        Self { file: Some(root.join("recipes.json")), list: Default::default() }
    }

    fn with<T>(&self, body: impl FnOnce(&mut Vec<Recipe>) -> T) -> T {
        let mut list = self.list.lock().unwrap_or_else(|e| e.into_inner());
        body(list.get_or_insert_with(|| {
            self.file.as_ref().and_then(|f| std::fs::read(f).ok()).and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
        }))
    }

    fn save(&self) {
        let Some(file) = &self.file else { return };
        let Ok(text) = self.with(|l| serde_json::to_vec(l)) else { return };
        let fresh = file.with_extension("json.new");
        if std::fs::write(&fresh, text).is_ok() {
            let _ = std::fs::rename(&fresh, file);
        }
    }

    /// Call after a request succeeded.
    pub(crate) fn learn(&self, request: &str, trail: Trail, summary: &str) {
        let words = plain(request);
        let private = ["senha", "password", "token", "cartao", "cpf"].iter().any(|w| words.iter().any(|x| x == w));
        let too_long = trail.steps.iter().any(|(_, a)| a["text"].as_str().is_some_and(|t| t.chars().count() > MAX_TEXT));
        if words.len() < 2 || trail.steps.is_empty() || trail.steps.len() > MAX_STEPS || private || too_long {
            return;
        }
        // Text that the model made up must be new each time. Text from the request is the same.
        let said = request.to_lowercase();
        let unsaid = |t: &str| !t.contains("{n}") && !t.contains("{item}") && !said.contains(&t.trim().to_lowercase());
        let made_up = trail.steps.iter().any(|(tool, a)| a["text"].as_str().is_some_and(unsaid) || tool == "repeat" && (
            texts(&a["items"]).into_iter().any(unsaid)
                || a["steps"].as_array().is_some_and(|all| all.iter().any(|s| s["args"]["text"].as_str().is_some_and(unsaid)))));
        // "Qual…?" has another answer each time.
        let asks = request.contains('?') || speech::parts(request).iter().any(|p| plain(&p.text).first().is_some_and(|w| matches!(w.as_str(), "qual" | "quais" | "quem" | "quando" | "onde" | "como" | "quanto" | "que")))
            // "Veja minha cota": the answer of last time is not the answer of today.
            || words.iter().any(|w| matches!(w.as_str(), "veja" | "ve" | "verifique" | "verifica" | "confira" | "confere" | "descubra" | "check"));
        let exact = !trail.bound && !made_up && !asks && !points(&words);
        self.with(|list| {
            // Known already from the same request about something else.
            let simple = exact && !delicate(request);
            if let Some(at) = list.iter().position(|r| simple && r.app == trail.app && r.adapted(request).is_some_and(|(steps, _)| steps == trail.steps)) {
                // The last one is the one that a complaint is about.
                let mut known = list.remove(at);
                known.worked += 1;
                list.push(known);
                return;
            }
            let worked = list.iter().position(|r| plain(&r.request) == words).map_or(0, |i| list.remove(i).worked);
            list.push(Recipe { request: request.trim().into(), app: trail.app, steps: trail.steps, summary: summary.chars().take(200).collect(), exact, worked: worked + 1 });
            let size = |list: &[Recipe]| serde_json::to_vec(list).map_or(0, |b| b.len());
            while list.len() > MAX_RECIPES || list.len() > 1 && size(list) > MAX_FILE {
                let weakest = (0..list.len() - 1).min_by_key(|&i| (list[i].worked, i)).unwrap_or(0);
                list.remove(weakest);
            }
        });
        self.save();
    }

    /// The whole plan for a request that was done the same way before, as the model would write it.
    /// `there` tells whether an element of that name is on the screen now.
    pub(crate) fn replay(&self, request: &str, app: &str, there: impl Fn(&str) -> bool) -> Option<Again> {
        let words = plain(request);
        let fits = |app_then: &str, (tool, args): &(String, Value)| {
            matches!(tool.as_str(), "open_url" | "open_app" | "open_path" | "switch_tab" | "focus_window" | "window_control")
                || app_then == app.to_ascii_lowercase() && args["name"].as_str().is_none_or(&there)
        };
        let write = |steps: &[(String, Value)], summary: &str| {
            let mut steps: Vec<Value> = steps.iter().map(|(tool, args)| json!({"tool": tool, "args": args})).collect();
            steps.push(json!({"tool": "done", "args": {"summary": summary}}));
            json!({"steps": steps}).to_string()
        };
        self.with(|list| {
            // Also for what was kept before these words counted.
            if points(&words) { return None; }
            if let Some(r) = list.iter().rev().find(|r| r.exact && plain(&r.request) == words) {
                return fits(&r.app, &r.steps[0]).then(|| Again { plan: write(&r.steps, &r.summary), adapted: false });
            }
            if delicate(request) { return None; }
            list.iter().rev().find_map(|r| {
                let (steps, summary) = r.adapted(request).filter(|(steps, _)| fits(&r.app, &steps[0]))?;
                Some(Again { plan: write(&steps, &summary), adapted: true })
            })
        })
    }

    /// Steps that worked for the most similar requests, for the prompt.
    pub(crate) fn hint(&self, request: &str) -> Option<String> {
        let words = plain(request);
        let mut close: Vec<(f32, String)> = self.with(|list| {
            list.iter().filter_map(|r| {
                let score = likeness(&words, &plain(&r.request));
                (score >= 0.5).then(|| {
                    let steps: Vec<String> = r.steps.iter().take(6).map(|(t, a)| {
                        if a["look"].is_string() { return format!("{t} on a place without a name"); }
                        let args: String = a.to_string().chars().take(if t == "repeat" { 500 } else { 140 }).collect();
                        format!("{t} {args}")
                    }).collect();
                    (score, format!("- \"{}\": {}", r.request, steps.join(" → ")))
                })
            }).collect()
        });
        close.sort_by(|a, b| b.0.total_cmp(&a.0));
        close.truncate(2);
        (!close.is_empty()).then(|| format!(
            "[THIS WORKED BEFORE for similar requests. Reuse the way, not old positions or ids]:\n{}\n",
            close.into_iter().map(|(_, l)| l).collect::<Vec<_>>().join("\n")
        ))
    }

    /// The user was not happy, or a repeated plan failed.
    pub(crate) fn forget(&self, request: Option<&str>) {
        let words = request.map(plain);
        let gone = self.with(|list| {
            let at = match &words {
                Some(words) => list.iter().position(|r| plain(&r.request) == *words),
                None => list.len().checked_sub(1),
            };
            at.map(|i| list.remove(i)).is_some()
        });
        if gone {
            self.save();
        }
    }
}

/// "Não era isso", "desfaz": the last way of doing it was wrong.
pub(crate) fn is_complaint(text: &str) -> bool {
    let text = text.trim().to_lowercase();
    ["não era isso", "não foi isso", "não é isso", "tá errado", "está errado", "ficou errado", "errado", "desfaz", "desfaça", "não funcionou", "não deu certo", "that's wrong", "undo"]
        .iter().any(|s| text.starts_with(s))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn trail(steps: &[(&str, Value)]) -> Trail {
        let mut t = Trail::default();
        for (tool, args) in steps {
            t.add(tool, args, None, "brave.exe");
        }
        t
    }

    #[test]
    fn the_same_request_runs_again_without_the_model() {
        let dir = std::env::temp_dir().join(format!("bua-recipes-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let recipes = Recipes::in_dir(&dir);
        recipes.learn("Abre meus vídeos curtidos no YouTube", trail(&[("open_url", json!({"url": "https://www.youtube.com/playlist?list=LL"}))]), "Aberto.");
        // Another start of the program reads them from the disk.
        let again = Recipes::in_dir(&dir);
        let plan = again.replay("Jarvis, abre os meus vídeos curtidos no YouTube, por favor.", "notepad.exe", |_| true).unwrap().plan;
        assert!(plan.contains("list=LL") && plan.contains("\"done\""), "{plan}");
        assert!(again.replay("abre meus vídeos no YouTube", "brave.exe", |_| true).is_none());
        assert!(again.hint("abre meus vídeos salvos no YouTube").unwrap().contains("list=LL"));
        assert!(again.hint("que horas são").is_none());
        again.forget(Some("abre meus vídeos curtidos no youtube"));
        assert!(Recipes::in_dir(&dir).replay("Abre meus vídeos curtidos no YouTube", "", |_| true).is_none());
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn the_same_request_about_something_else_needs_no_model_either() {
        let recipes = Recipes::default();
        let plan = |ask: &str, app: &str| recipes.replay(ask, app, |_| true).filter(|a| a.adapted).map(|a| a.plan);
        // On the page of a build, by names.
        let menu = [("click", json!({"name": "More actions for workflow run 31"})), ("click", json!({"name": "Cancel run"}))];
        recipes.learn("Cancele o run 31", trail(&menu), "Cancelei o run 31.");
        let again = plan("Agora cancele o run 45, por favor", "brave.exe");
        assert!(again.is_none(), "\"agora\" says that something came before");
        let again = plan("Cancele o run 45, por favor.", "brave.exe").unwrap();
        assert!(again.contains("workflow run 45") && again.contains("Cancel run") && again.contains("Cancelei o run 45."), "{again}");
        assert!(plan("Cancele o run 45", "notepad.exe").is_none());
        assert!(recipes.replay("Cancele o run 45", "brave.exe", |_| false).is_none(), "there is no such button here");
        // A search, by address. One word becomes three.
        recipes.learn("pesquisa tênis no mercado livre", trail(&[("open_url", json!({"url": "https://lista.mercadolivre.com.br/tenis"}))]), "Pesquisei tênis.");
        let again = plan("pesquisa guarda-chuva preto grande no mercado livre", "x").unwrap();
        assert!(again.contains("mercadolivre.com.br/guarda%2Dchuva-preto-grande") && again.contains("Pesquisei guarda-chuva preto grande."), "{again}");
        recipes.learn("procura gatos fofos no google", trail(&[("open_url", json!({"url": "https://www.google.com/search?q=gatos+fofos"}))]), "ok");
        assert!(plan("procura cães bravos no google", "x").unwrap().contains("q=c%C3%A3es+bravos"));
        // Another number of the same thing takes no more room.
        let before = recipes.with(|l| l.len());
        recipes.learn("Cancele o run 58", trail(&[("click", json!({"name": "More actions for workflow run 58"})), menu[1].clone()]), "ok");
        assert_eq!(recipes.with(|l| l.len()), before);
    }

    #[test]
    fn what_could_do_harm_is_never_adapted() {
        let recipes = Recipes::default();
        let adapted = |ask: &str| recipes.replay(ask, "brave.exe", |_| true).is_some_and(|a| a.adapted);
        recipes.learn("mande oi para o João no WhatsApp", trail(&[("click", json!({"name": "João"})), ("type_text", json!({"text": "oi"}))]), "ok");
        assert!(!adapted("mande oi para o Pedro no WhatsApp"));
        recipes.learn("mostra o vídeo do gato", trail(&[("open_url", json!({"url": "https://youtu.be/abc123"}))]), "ok");
        assert!(!adapted("mostra o vídeo do cachorro"), "the address does not say gato");
        recipes.learn("abre a pasta fotos", trail(&[("open_path", json!({"path": "C:/fotos"}))]), "ok");
        assert!(adapted("abre a pasta músicas") && !adapted("abre a pasta músicas e toca a primeira") && !adapted("fecha a pasta fotos"));
    }

    #[test]
    fn a_place_without_a_name_is_kept_by_its_look() {
        let (recipes, mut t) = (Recipes::default(), Trail::default());
        let spot = buadive_cursor::spot::Spot { across: 0.5, down: 0.25, look: "abcd".into() };
        t.add_place(&json!({"x": 640, "y": 200}), Some(&spot), "game.exe");
        recipes.learn("clica no castelo azul", t, "ok");
        let plan = recipes.replay("clica no castelo azul", "game.exe", |_| true).unwrap().plan;
        assert!(plan.contains("\"look\":\"abcd\"") && plan.contains("0.25") && !plan.contains("640"), "{plan}");
        assert!(recipes.hint("clica no castelo verde").is_some_and(|h| h.contains("without a name") && !h.contains("abcd")));
        let mut t = Trail::default();
        t.add_place(&json!({"x": 640, "y": 200}), None, "game.exe");
        recipes.learn("clica no castelo preto", t, "ok");
        assert!(recipes.replay("clica no castelo preto", "game.exe", |_| true).is_none(), "nothing to find it by");
    }

    #[test]
    fn only_plans_that_mean_the_same_again_are_repeated() {
        let recipes = Recipes::default();
        let url = ("open_url", json!({"url": "https://x.com/a"}));
        for (request, steps) in [
            ("abre isso no navegador", vec![url.clone()]),
            ("qual a previsão do tempo?", vec![url.clone()]),
            ("clica no botão azul", vec![("click", json!({"x": 10, "y": 20}))]),
            ("escreve um poema no word", vec![("type_text", json!({"text": "Rosas são vermelhas"}))]),
            ("fecha o paint rápido", vec![("window_control", json!({"action": "close"}))]),
        ] {
            recipes.learn(request, trail(&steps), "ok");
            assert!(recipes.replay(request, "brave.exe", |_| true).is_none(), "{request}");
        }
        // Steps inside a program count only while it is in front, and names replace ids.
        let mut t = Trail::default();
        t.add("click", &json!({"id": "e5"}), Some("Playlists"), "Spotify.exe");
        recipes.learn("mostra minhas playlists", t, "ok");
        assert!(recipes.replay("mostra minhas playlists", "notepad.exe", |_| true).is_none());
        assert!(recipes.replay("mostra minhas playlists", "spotify.exe", |n| n == "Playlists").unwrap().plan.contains("\"name\":\"Playlists\""));
        recipes.learn("minha senha do banco", trail(&[url]), "ok");
        assert!(recipes.hint("minha senha do banco").is_none());
        assert!(is_complaint("Não era isso que eu pedi") && !is_complaint("não salve"));
        for i in 0..MAX_RECIPES + 50 {
            recipes.learn(&format!("abre o site numero{i} teste{i}"), trail(&[("open_url", json!({"url": "https://a.b"}))]), "ok");
        }
        assert_eq!(recipes.with(|l| l.len()), MAX_RECIPES);
    }

    #[test]
    fn a_repeat_is_remembered_and_runs_again_for_another_number() {
        let (recipes, mut trail) = (Recipes::default(), Trail::default());
        let plan = json!({"times": 5, "steps": [{"tool": "hotkey", "args": {"keys": "pagedown"}}]});
        trail.only_now();
        trail.repeated((0, false), [("repeat", &plan)].into_iter(), "brave.exe");
        recipes.learn("desce a lista 5 vezes", trail, "Desci 5 vezes.");
        let again = recipes.replay("desce a lista 8 vezes", "brave.exe", |_| true).expect("adapted");
        assert!(again.adapted && again.plan.contains("\"times\":8"), "{}", again.plan);
        assert!(recipes.replay("desce a lista 5 vezes", "brave.exe", |_| true).is_some_and(|a| !a.adapted));
    }
}
