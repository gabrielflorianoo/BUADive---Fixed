//! What makes a request take fewer looks from the model: how much it thinks, what the program
//! checks by itself between two steps, and which steps may start while the reply is being written.

use buadive_core::config::{may_skip_thinking, AppConfig, ProviderKind, ReasoningEffort};
use buadive_core::portuguese::fold;
use buadive_core::speech;
use buadive_providers::PlannedStep;
use buadive_uia::{UiNode, UiSnapshot};
use serde_json::{json, Value};
use std::sync::Mutex;
use std::time::Duration;

/// How long a button may take to show up after a page or program was opened, and on a screen that stays.
const OPENING: Duration = Duration::from_millis(5000);
const STAYING: Duration = Duration::from_millis(3000);

// ---- Thinking ----

/// Whether the level can change between two questions of one conversation. The command line
/// programs would have to start again for that.
fn adjusts(provider: &ProviderKind) -> bool {
    matches!(provider, ProviderKind::Codex) || provider.is_byok()
}

/// A plain order for one thing, with nothing to weigh, write or work out.
pub(crate) fn is_simple(request: &str) -> bool {
    const WEIGH: &[&str] = &[
        "melhor", "melhores", "pior", "compare", "compara", "comparar", "escolha", "escolhe", "escolher", "decida", "analise", "analisa", "resuma", "resume",
        "resumo", "explique", "explica", "porque", "por", "como", "qual", "quais", "quanto", "quantos", "quantas", "escreva", "escreve", "crie", "cria", "faca",
        "faz", "monte", "monta", "organize", "organiza", "desenhe", "desenha", "pinte", "pinta", "planeje", "calcule", "calcula", "corrija", "corrige", "traduza",
        "traduz", "responda", "responde", "todos", "todas", "cada", "ate", "menos", "mais", "exceto", "sem", "se", "quando", "barato", "nao", "resolva", "resolve",
        "best", "compare", "choose", "why", "how", "which", "write", "create", "make", "draw", "summarize", "explain", "all", "every", "each", "until", "except",
        "without", "if", "when", "cheapest", "not", "fix", "solve", "plan", "organize", "translate", "reply",
    ];
    let words: Vec<String> = request.to_lowercase().split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty())
        .map(fold).collect();
    (1..=14).contains(&words.len()) && speech::parts(request).len() <= 1
        // "Por favor" is no reason to think.
        && !words.iter().enumerate().any(|(i, w)| WEIGH.contains(&w.as_str()) && !(w == "por" && words.get(i + 1).is_some_and(|n| matches!(n.as_str(), "favor" | "gentileza"))))
}

/// Models that refused another level than the user's.
static KEPT: Mutex<Vec<String>> = Mutex::new(Vec::new());

pub(crate) fn keep_level(model: &str) {
    KEPT.lock().unwrap_or_else(|e| e.into_inner()).push(model.to_string());
}

pub(crate) fn refuses_level(error: &str) -> bool {
    let error = error.to_ascii_lowercase();
    error.contains("effort") || error.contains("reasoning") || error.contains("thinking")
}

/// The level for the next question. `trouble`: something did not go as planned since the last one.
pub(crate) fn effort(cfg: &AppConfig, request: &str, trouble: bool) -> ReasoningEffort {
    use ReasoningEffort::*;
    let chosen = cfg.reasoning_effort;
    if !cfg.match_thinking || !adjusts(&cfg.provider) || KEPT.lock().unwrap_or_else(|e| e.into_inner()).contains(&cfg.model) {
        return chosen;
    }
    if trouble {
        let more = [Off, Low, Medium, High].into_iter().skip_while(|e| *e != chosen).skip(1).collect::<Vec<_>>();
        // Some models only turn it on or off, so the next level that makes a difference counts.
        let settled = |e| if cfg.provider == ProviderKind::OpenCodeGo { buadive_providers::opencode_go::settle(&cfg.model, e) } else { e };
        return more.into_iter().find(|e| settled(*e) != settled(chosen)).unwrap_or(chosen);
    }
    if is_simple(request) {
        return if may_skip_thinking(&cfg.provider, &cfg.model) { Off } else { Low };
    }
    chosen
}

// ---- Checks between steps ----

/// What a step says must show up after it: `"expect":"Inbox|Caixa de entrada"`.
pub(crate) fn expected(args: &Value) -> Option<String> {
    args["expect"].as_str().map(str::trim).filter(|e| !e.is_empty()).map(str::to_owned)
}

fn plain(text: &str) -> String {
    fold(&text.to_lowercase()).split_whitespace().collect::<Vec<_>>().join(" ")
}

pub(crate) fn shows(snap: &UiSnapshot, expect: &str) -> bool {
    expect.split('|').map(plain).filter(|e| !e.is_empty()).any(|e| {
        plain(&snap.window.title).contains(&e)
            || snap.nodes.iter().any(|n| plain(&n.name).contains(&e) || n.value.as_deref().is_some_and(|v| plain(v).contains(&e)))
    })
}

/// Whether what a step promised came with it: it is there now, was not before, and is more than the
/// words that were typed. The program sees that at once, and a look by the second AI takes two
/// to three seconds.
pub(crate) fn appeared(before: &UiSnapshot, now: &UiSnapshot, expect: &str, typed: &str) -> bool {
    let typed = plain(typed);
    let named = |s: &UiSnapshot, e: &str| s.nodes.iter().any(|n| !matches!(n.role.as_str(), "edit" | "combo" | "doc" | "win" | "pane" | "tab") && plain(&n.name).contains(e));
    expect.split('|').map(plain).filter(|e| e.chars().count() >= 3).any(|e| {
        let title = |s: &UiSnapshot| plain(&s.window.title).contains(&e);
        title(now) && !title(before) || !typed.contains(&e) && named(now, &e) && !named(before, &e)
    })
}

/// A place that the model saw in a picture, `"at":[across,down]` in thousandths of it, becomes
/// the x and y of the screen. Models that answer without thinking got this sum wrong.
pub(crate) fn aim_at(args: &mut Value, sight: Option<[i32; 4]>) {
    let Some([left, top, width, height]) = sight else { return };
    let Some([across, down]) = args.get("at").and_then(|at| at.as_array()).and_then(|at| <&[Value; 2]>::try_from(at.as_slice()).ok()) else { return };
    let (Some(across), Some(down)) = (across.as_f64(), down.as_f64()) else { return };
    if !(0.0..=1000.0).contains(&across) || !(0.0..=1000.0).contains(&down) {
        return;
    }
    let on = |start: i32, size: i32, at: f64| start + (at / 1000.0 * f64::from(size - 1)).round() as i32;
    let (x, y) = (on(left, width, across), on(top, height, down));
    args["x"] = json!(x);
    args["y"] = json!(y);
    if let Some(map) = args.as_object_mut() {
        map.remove("at");
    }
}

/// The name of an element that this step needs and that only the screen can give.
pub(crate) fn aims_at(step: &PlannedStep) -> Option<&str> {
    let by_place = step.args["x"].is_i64() && step.args["y"].is_i64();
    if !matches!(step.tool.as_str(), "click" | "type_text" | "select" | "toggle" | "expand") || by_place || step.args["id"].is_string() {
        return None;
    }
    step.args["name"].as_str().map(str::trim).filter(|n| !n.is_empty())
}

/// Models also write "Don't save|Não salvar" as a name. The one that is on the screen counts.
pub(crate) fn pick_name(snap: &UiSnapshot, name: &str) -> Option<String> {
    let mut names = name.split('|').map(str::trim).filter(|n| !n.is_empty());
    name.contains('|').then(|| names.find(|n| exact(snap, n).is_some() || snap.find_node(None, Some(n)).is_some()))?.map(str::to_owned)
}

/// The element with exactly this name. While a page loads, "Search" must not land on the
/// address bar, whose name only contains the word.
fn exact<'a>(snap: &'a UiSnapshot, name: &str) -> Option<&'a UiNode> {
    let name = plain(name);
    snap.nodes.iter().find(|n| n.is_interactive() && plain(&n.name) == name)
}

/// Whether the next step can follow at once, without looking at the screen in between: this one
/// presses a plain button or fills a field, and the target of the next is another thing that is
/// there already. Where it is by then is asked before it is clicked in any case.
pub(crate) fn runs_on(snap: &UiSnapshot, now: &PlannedStep, next: &PlannedStep) -> bool {
    let acts = |s: &PlannedStep| matches!(s.tool.as_str(), "click" | "toggle" | "select" | "type_text") && s.args["press_enter"] != true
        && ["one_of", "of", "right", "double", "x", "at", "look", "if_there"].iter().all(|k| s.args[*k].is_null() || s.args[*k] == false);
    let target = |s: &PlannedStep| match s.args["id"].as_str() {
        Some(id) => snap.nodes.iter().find(|n| n.id == id),
        None => {
            let name = plain(s.args["name"].as_str()?);
            let mut same = snap.nodes.iter().filter(|n| n.is_interactive() && plain(&n.name) == name);
            same.next().filter(|_| same.next().is_none())
        }
    };
    if !acts(now) || !acts(next) || expected(&now.args).is_some() {
        return false;
    }
    let (Some(a), Some(b)) = (target(now), target(next)) else { return false };
    // A link, a tab or a menu shows something else, and the next step is meant for that.
    let stays = matches!(a.role.as_str(), "btn" | "chk" | "rad" | "edit" | "slider") && !a.actions.contains(&buadive_uia::UiAction::Expand);
    let harmless = |n: &UiNode| !crate::guard::is_risky(&n.name) && !crate::guard::clicks_close(&json!({"name": n.name}));
    stays && a.id != b.id && plain(&a.name) != plain(&b.name) && b.is_enabled && harmless(a) && harmless(b)
}

/// How long to wait on this computer for what takes `usual` on a quick one. An old one needs three
/// times as long to read a window, and just as long to open a menu. Pressing the button again
/// because nothing seemed to happen would close the menu that was about to open.
pub(crate) fn unhurried(usual: Duration, read: Option<&UiSnapshot>) -> Duration {
    /// Reading a full page takes this long on the computers that the times were measured on.
    const QUICK: f64 = 110.0;
    usual.mul_f64((read.map_or(0, |s| s.captured_ms) as f64 / QUICK).clamp(1.0, 3.0))
}

/// Whether the next step is for something that this one still has to bring up, like the entry of a
/// menu. Then there is nothing to look at before that is there, and it is waited for in any case.
pub(crate) fn brings_up(snap: &UiSnapshot, now: &PlannedStep, next: &PlannedStep) -> bool {
    matches!(now.tool.as_str(), "click" | "expand" | "select" | "hotkey") && now.args["one_of"].is_null() && next.args["one_of"].is_null() && next.args["if_there"] != true
        && aims_at(next).is_some_and(|name| !is_there(snap, name, false))
}

/// Whether the element is there. `sure`: a similar name is not enough yet.
pub(crate) fn is_there(snap: &UiSnapshot, name: &str, sure: bool) -> bool {
    name.split('|').map(str::trim).filter(|n| !n.is_empty()).any(|n| if sure { exact(snap, n).is_some() } else { snap.find_node(None, Some(n)).is_some() })
}

pub(crate) fn patience(opened: bool) -> Duration {
    if opened { OPENING } else { STAYING }
}

/// Long enough for a button that is only late, if one with nearly the same name is there already.
pub(crate) const ALIKE_AFTER: Duration = Duration::from_millis(1000);

/// "Cancel run", when "Cancel workflow" was looked for.
pub(crate) fn alike<'a>(snap: &'a UiSnapshot, name: &str) -> Option<&'a str> {
    let first = |name: &str| plain(name).split(|c: char| !c.is_alphanumeric()).find(|w| !w.is_empty()).map(str::to_owned).filter(|w| w.len() >= 4);
    let wanted: Vec<String> = name.split('|').filter_map(first).collect();
    snap.nodes.iter().filter(|n| n.is_interactive() && n.name.chars().count() <= 40)
        .find(|n| first(&n.name).is_some_and(|f| wanted.contains(&f))).map(|n| n.name.trim())
}

/// So long something with nearly the name that was looked for has to be there before it is taken.
/// A menu comes at once with all its entries.
pub(crate) const MEANT_HOLDS: Duration = Duration::from_millis(140);
/// How long before a button that should have opened something is pressed in another way.
pub(crate) const OPENS_WITHIN: Duration = Duration::from_millis(600);

/// The model plans the click after a menu before it has seen the menu: "Cancel workflow", and the
/// entry says "Cancel run". If exactly one thing that has just appeared begins with the same verb,
/// it is meant. Never for what deletes, sends or buys: there the name has to be right.
pub(crate) fn meant(snap: &UiSnapshot, name: &str, before: &buadive_uia::view::Seen) -> Option<String> {
    let verb = |text: &str| plain(text).split(|c: char| !c.is_alphanumeric()).find(|w| !w.is_empty()).map(str::to_owned).filter(|w| w.len() >= 4);
    // "Cancelar" and "Cancel".
    let same = |a: &str, b: &str| {
        let common = a.chars().zip(b.chars()).take_while(|(a, b)| a == b).count();
        common >= 4 && common * 10 >= a.len().min(b.len()) * 9
    };
    let wanted: Vec<String> = name.split('|').filter_map(verb).collect();
    let mut hits: Vec<&str> = buadive_uia::view::fresh(snap, before).into_iter()
        .filter(|n| n.is_interactive() && n.is_enabled && n.name.chars().count() <= 40)
        .filter(|n| verb(&n.name).is_some_and(|v| wanted.iter().any(|w| same(w, &v)))).map(|n| n.name.trim()).collect();
    hits.dedup();
    match hits[..] {
        [one] if !crate::guard::is_risky(one) && !crate::guard::is_risky(name) => Some(one.to_string()),
        _ => None,
    }
}

/// A pause at the end of a plan. The program waits by itself until the screen has come to rest,
/// before it shows it to the model, so the pause only costs time.
pub(crate) fn drop_last_pause(steps: &mut Vec<PlannedStep>) {
    while steps.len() > 1 && steps.last().is_some_and(|s| {
        s.tool == "wait" && s.args.as_object().is_none_or(|a| a.keys().all(|k| k == "ms" || k == "expect" && a[k].is_null())) && s.args["ms"].as_u64().unwrap_or(0) <= 1500
    }) {
        steps.pop();
    }
}

pub(crate) fn opens(tool: &str) -> bool {
    matches!(tool, "open_url" | "open_app" | "open_path" | "switch_tab")
}

/// Whether the window in front fits what was just opened. Checked before saying that it is done.
pub(crate) fn landed(tool: &str, args: &Value, before: isize, front: isize, title: &str, process: &str) -> bool {
    if front == 0 {
        return false;
    }
    let (title, process) = (plain(title), process.to_ascii_lowercase());
    match tool {
        "open_url" => buadive_uia::is_browser_process(&process),
        "open_app" => {
            let app = plain(args["app"].as_str().unwrap_or(""));
            // Names differ between languages, so any other window counts too.
            front != before || !app.is_empty() && (title.contains(&app) || process.contains(&app) || app.contains(process.trim_end_matches(".exe")))
        }
        _ => true,
    }
}

// ---- Steps that start while the reply is being written ----

/// Draws again or takes away what is drawn.
pub(crate) fn redraws(step: &PlannedStep) -> bool {
    let keys = step.args["keys"].as_str().unwrap_or("").to_ascii_lowercase();
    let name = plain(step.args["name"].as_str().unwrap_or(""));
    match step.tool.as_str() {
        "draw_strokes" | "drag" => true,
        "hotkey" => matches!(keys.as_str(), "delete" | "backspace" | "ctrl+n" | "ctrl+z" | "ctrl+x"),
        "click" => matches!(name.as_str(), "eraser" | "borracha" | "undo" | "desfazer" | "reset the canvas" | "delete" | "excluir"),
        _ => false,
    }
}

pub(crate) fn is_tab_key(keys: &str) -> bool {
    let keys = keys.to_ascii_lowercase();
    keys == "ctrl+shift+t" || keys.strip_prefix("ctrl+").is_some_and(|k| matches!(k.as_bytes(), [b'1'..=b'9']))
}

/// Only brings up what a request will need. Allowed while the request is still being said.
pub(crate) fn may_prepare(tool: &str, args: &Value) -> bool {
    // A search or a filled address would use words that may still change.
    let plain = |key: &str| args[key].as_str().is_none_or(|a| !a.contains('?') && !a.to_ascii_lowercase().contains("/search"));
    match tool {
        // Looking only: it costs nothing to have read before the request ends.
        "open_app" | "switch_tab" | "list_apps" | "list_windows" | "focus_window" | "inspect" | "screenshot" | "read_page" => true,
        "open_url" | "open_path" => plain("url") && plain("path"),
        "window_control" => args["action"] == "focus",
        _ => false,
    }
}

/// Harmless enough to run before the rest of the reply is known. `label`: the name of its element.
pub(crate) fn may_start(step: &PlannedStep, label: Option<&str>) -> bool {
    let args = &step.args;
    if args["if_there"] == true { return false; }
    match step.tool.as_str() {
        "open_url" | "open_app" | "switch_tab" | "list_apps" => true,
        "click" | "select" | "expand" => {
            args.get("one_of").is_none() && args["right"] != true
                && label.is_some_and(|l| !l.trim().is_empty() && !buadive_core::portuguese::is_risky_button(l) && !crate::guard::clicks_close(&json!({"name": l}))
                    && !buadive_providers::is_consequential_step("click", &json!({"name": l})))
        }
        // Enter may send it, so that waits.
        "type_text" => label.is_some() && args["press_enter"] != true && args["text"].as_str().is_some_and(|t| t.chars().count() <= 400 && !t.contains('\n')),
        "scroll" => args.get("id").is_none(),
        "hotkey" => args["keys"].as_str().is_some_and(|k| matches!(k.to_ascii_lowercase().as_str(),
            "ctrl+l" | "ctrl+f" | "ctrl+k" | "ctrl+t" | "ctrl+tab" | "ctrl+shift+tab" | "tab" | "pagedown" | "pageup" | "home" | "end")),
        _ => false,
    }
}

/// The model for the next turn. The quick one does the work; once something went wrong, the
/// stronger one that the user chose takes over. Only with an API key, where the program keeps the
/// conversation itself and another model can go on with it.
pub fn model(cfg: &buadive_core::AppConfig, stuck: bool) -> String {
    cfg.help_models.get(&cfg.provider)
        .filter(|m| stuck && cfg.provider.is_byok() && !m.trim().is_empty())
        .unwrap_or(&cfg.model)
        .clone()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_clear_chain_runs_without_looking() {
        let node = |id: &str, role: &str, name: &str| UiNode { id: id.into(), role: role.into(), name: name.into(), is_enabled: true, actions: vec![buadive_uia::UiAction::Invoke], ..Default::default() };
        let mut snap = UiSnapshot { nodes: vec![node("e1", "btn", "7"), node("e2", "btn", "Plus"), node("e3", "link", "More"), node("e4", "btn", "Send"), node("e5", "btn", "OK"), node("e6", "btn", "OK"), node("e7", "btn", "Options")], ..Default::default() };
        snap.nodes[6].actions.push(buadive_uia::UiAction::Expand);
        let click = |key: &str, value: &str| step("click", json!({ key: value }));
        assert!(runs_on(&snap, &click("id", "e1"), &click("name", "plus")));
        assert!(!runs_on(&snap, &click("id", "e1"), &click("id", "e1")), "twice the same");
        assert!(!runs_on(&snap, &click("name", "More"), &click("name", "7")), "a link leads somewhere else");
        assert!(!runs_on(&snap, &click("name", "Options"), &click("name", "7")), "it opens something");
        assert!(!runs_on(&snap, &click("name", "7"), &click("name", "Send")), "look before that");
        assert!(!runs_on(&snap, &click("name", "7"), &click("name", "OK")), "two of them");
        assert!(!runs_on(&snap, &click("name", "7"), &click("name", "Minus")), "not there yet");
        assert!(!runs_on(&snap, &step("click", json!({"id": "e1", "expect": "7"})), &click("name", "Plus")), "it promised something");
    }

    #[test]
    fn the_entry_of_a_menu_is_waited_for_without_a_look_in_between() {
        let node = |id: &str, name: &str| UiNode { id: id.into(), role: "btn".into(), name: name.into(), is_enabled: true, ..Default::default() };
        let snap = UiSnapshot { nodes: vec![node("e1", "More actions"), node("e2", "Save")], ..Default::default() };
        let click = |name: &str| step("click", json!({ "name": name }));
        assert!(brings_up(&snap, &click("More actions"), &click("Rename")));
        assert!(brings_up(&snap, &step("hotkey", json!({"keys": "ctrl+p"})), &click("Print|Imprimir")));
        assert!(!brings_up(&snap, &click("More actions"), &click("Save")), "it is there already, and may change");
        assert!(!brings_up(&snap, &click("More actions"), &step("click", json!({"id": "e2"}))));
        assert!(!brings_up(&snap, &click("More actions"), &step("click", json!({"name": "Rename", "if_there": true}))));
        assert!(!brings_up(&snap, &step("open_url", json!({"url": "x"})), &click("Rename")), "opening has its own wait");
    }

    #[test]
    fn a_slow_computer_gets_more_time() {
        let read = |ms| UiSnapshot { captured_ms: ms, ..Default::default() };
        let half = Duration::from_millis(500);
        assert_eq!((unhurried(half, None), unhurried(half, Some(&read(60)))), (half, half));
        assert_eq!(unhurried(half, Some(&read(220))), half * 2);
        assert_eq!(unhurried(half, Some(&read(4_000))), half * 3, "one long reading says little");
    }

    #[test]
    fn a_promise_counts_only_if_it_came_with_the_step() {
        let screen = |title: &str, names: &[(&str, &str)]| {
            let mut s = UiSnapshot { nodes: names.iter().map(|(r, n)| UiNode { role: r.to_string(), name: n.to_string(), ..Default::default() }).collect(), ..Default::default() };
            s.window.title = title.into();
            s
        };
        let before = screen("Hydrogen - Search", &[("edit", "Search"), ("link", "Price"), ("tab", "Grok")]);
        let loading = screen("Hydrogen - Search", &[("edit", "Grok 4"), ("link", "Price"), ("tab", "Grok")]);
        let after = screen("Grok 4 - Search", &[("edit", "Grok 4"), ("link", "Grok 4 is out")]);
        assert!(!appeared(&before, &loading, "Grok", "Grok 4"), "only the typed words are there");
        assert!(!appeared(&before, &loading, "Price", ""), "it was there before");
        assert!(appeared(&before, &after, "Grok", "Grok 4"));
        assert!(appeared(&before, &after, "Nope|is out", ""));
        assert!(!appeared(&before, &after, "ok", ""), "too short to mean anything");
    }

    fn step(tool: &str, args: Value) -> PlannedStep {
        PlannedStep { tool: tool.into(), args }
    }

    #[test]
    fn an_entry_with_nearly_the_name_is_meant_but_not_to_delete() {
        use buadive_uia::view::Seen;
        let menu = |names: &[&str]| UiSnapshot { nodes: names.iter().map(|n| UiNode { role: "menu".into(), name: n.to_string(), is_enabled: true, ..Default::default() }).collect(), ..Default::default() };
        let before = Seen::of(&menu(&["More actions", "Cancel subscription"]));
        let now = menu(&["More actions", "Cancel subscription", "View file", "Cancel run", "Delete run"]);
        assert_eq!(meant(&now, "Cancel workflow", &before).as_deref(), Some("Cancel run"));
        assert_eq!(meant(&now, "Cancelar execução|Parar", &before).as_deref(), Some("Cancel run"));
        assert_eq!(meant(&now, "Delete branch", &before), None);
        assert_eq!(meant(&now, "Rename", &before), None);
        assert_eq!(meant(&menu(&["More actions", "Cancel run", "Cancel all"]), "Cancel workflow", &Seen::of(&menu(&["More actions"]))), None, "two fit");
    }

    #[test]
    fn a_draft_only_brings_things_up() {
        assert!(may_prepare("open_app", &json!({"app": "outlook"})) && may_prepare("open_url", &json!({"url": "https://mail.google.com/"})));
        assert!(may_prepare("window_control", &json!({"action": "focus", "title": "Outlook"})));
        for (tool, args) in [("type_text", json!({"text": "oi"})), ("click", json!({"name": "Novo"})), ("hotkey", json!({"keys": "ctrl+n"})),
            ("open_url", json!({"url": "https://www.google.com/search?q=tenis"})), ("window_control", json!({"action": "close"})), ("done", json!({}))] {
            assert!(!may_prepare(tool, &args), "{tool}");
        }
    }

    #[test]
    fn simple_orders_are_answered_at_once_and_trouble_gets_more_thought() {
        let mut cfg = AppConfig::default();
        (cfg.provider, cfg.model) = (ProviderKind::Codex, "gpt-6-luna".into());
        for request in ["Clica no primeiro vídeo", "Abre as configurações do Discord, por favor", "Curte esse vídeo", "Open the settings"] {
            assert_eq!(effort(&cfg, request, false), ReasoningEffort::Off, "{request}");
            assert_eq!(effort(&cfg, request, true), ReasoningEffort::Medium, "{request}");
        }
        for request in [
            "Qual desses é o melhor?", "Escreve um e-mail para o meu chefe", "Acha um notebook até 3 mil reais", "Clica em todos os itens da lista",
            "Abre o Discord e manda oi para o João e depois volta para o vídeo", "",
        ] {
            assert_eq!(effort(&cfg, request, false), ReasoningEffort::Low, "{request}");
        }
        // This one can't leave thinking out, and that one would have to start again.
        cfg.model = "gpt-6.3-astra".into();
        cfg.reasoning_effort = ReasoningEffort::High;
        assert_eq!(effort(&cfg, "Curte esse vídeo", false), ReasoningEffort::Low);
        assert_eq!(effort(&cfg, "Qual é o melhor?", true), ReasoningEffort::High);
        cfg.provider = ProviderKind::Claude;
        assert_eq!(effort(&cfg, "Curte esse vídeo", false), ReasoningEffort::High);
        (cfg.provider, cfg.match_thinking) = (ProviderKind::OpenCodeGo, false);
        assert_eq!(effort(&cfg, "Curte esse vídeo", true), ReasoningEffort::High);
        // MiMo only turns it on or off: "Low" is off there, and trouble turns it on.
        (cfg.match_thinking, cfg.reasoning_effort, cfg.model) = (true, ReasoningEffort::Low, "mimo-v2.6-flash".into());
        assert_eq!(effort(&cfg, "Qual é o melhor?", true), ReasoningEffort::High);
        cfg.model = "some-new-model".into();
        // Who chose no thinking keeps it until something goes wrong.
        (cfg.match_thinking, cfg.reasoning_effort) = (true, ReasoningEffort::Off);
        assert_eq!(effort(&cfg, "Qual é o melhor?", false), ReasoningEffort::Off);
        assert_eq!(effort(&cfg, "Qual é o melhor?", true), ReasoningEffort::Low);
    }

    #[test]
    fn a_model_that_refuses_a_level_is_not_asked_again() {
        let mut cfg = AppConfig::default();
        (cfg.provider, cfg.model) = (ProviderKind::OpenCodeGo, "stubborn-one".into());
        assert_eq!(effort(&cfg, "Curte esse vídeo", false), ReasoningEffort::Off);
        assert!(refuses_level("400: Unsupported value: 'none' for reasoning_effort") && !refuses_level("429 rate limit"));
        keep_level("stubborn-one");
        assert_eq!(effort(&cfg, "Curte esse vídeo", false), ReasoningEffort::Low);
    }

    #[test]
    fn a_loading_page_does_not_lend_its_address_bar() {
        let node = |id: &str, role: &str, name: &str| UiNode { id: id.into(), role: role.into(), name: name.into(), ..Default::default() };
        let mut snap = UiSnapshot { nodes: vec![node("e1", "edit", "Search or enter address")], ..Default::default() };
        snap.window.title = "Configurações".into();
        assert!(!is_there(&snap, "Search", true) && is_there(&snap, "Search", false));
        snap.nodes.push(node("e2", "edit", "Search"));
        assert_eq!(pick_name(&snap, "Pesquisar|Search").as_deref(), Some("Search"));
        assert!(is_there(&snap, "Pesquisar|Search", true) && pick_name(&snap, "Search").is_none() && pick_name(&snap, "Zeta|Yota").is_none());
        assert!(is_there(&snap, "search", true));
        assert!(shows(&snap, "Settings|configuracoes") && !shows(&snap, "Inbox") && !shows(&snap, " | "));
        assert_eq!(aims_at(&step("click", json!({"name": "Search"}))), Some("Search"));
        assert_eq!(aims_at(&step("click", json!({"name": "Search", "id": "e2"}))), None);
        assert_eq!(aims_at(&step("click", json!({"name": "Search", "x": 1, "y": 2}))), None);
    }

    #[test]
    fn only_what_is_harmless_starts_before_the_reply_ends() {
        for (tool, args, label) in [
            ("click", json!({"id": "e4"}), Some("Biblioteca")), ("type_text", json!({"id": "e4", "text": "gatos"}), Some("Pesquisar")),
            ("hotkey", json!({"keys": "Ctrl+L"}), None), ("scroll", json!({"direction": "down"}), None), ("open_app", json!({"app": "calc"}), None),
        ] {
            assert!(may_start(&step(tool, args.clone()), label), "{tool} {args}");
        }
        for (tool, args, label) in [
            ("click", json!({"id": "e4"}), Some("Enviar")), ("click", json!({"id": "e4"}), Some("Send")), ("click", json!({"id": "e4"}), Some("Fechar")),
            ("click", json!({"id": "e9"}), None), ("click", json!({"x": 1, "y": 2}), None), ("hotkey", json!({"keys": "enter"}), None),
            ("hotkey", json!({"keys": "ctrl+w"}), None), ("type_text", json!({"id": "e4", "text": "oi", "press_enter": true}), Some("Mensagem")),
            ("clipboard_write", json!({"text": "a"}), None), ("window_control", json!({"action": "close"}), None),
        ] {
            assert!(!may_start(&step(tool, args.clone()), label), "{tool} {args}");
        }
    }

    #[test]
    fn a_place_in_the_picture_becomes_a_place_on_the_screen() {
        // A maximized window on a 1280x800 screen.
        let sight = Some([-8, -8, 1296, 776]);
        let mut args = json!({"at": [0, 1000]});
        aim_at(&mut args, sight);
        assert_eq!(args, json!({"x": -8, "y": 767}));
        let mut args = json!({"at": [500, 500], "x": 3, "y": 4, "double": true});
        aim_at(&mut args, sight);
        assert_eq!(args, json!({"x": 640, "y": 380, "double": true}));
        for kept in [json!({"at": [1200, 5]}), json!({"at": [5]}), json!({"at": "there"}), json!({"x": 1, "y": 2}), json!({"name": "Novo"})] {
            let mut args = kept.clone();
            aim_at(&mut args, sight);
            assert_eq!(args, kept);
        }
        let mut args = json!({"at": [5, 5]});
        aim_at(&mut args, None);
        assert_eq!(args, json!({"at": [5, 5]}));
    }

    #[test]
    fn a_drawing_is_neither_erased_nor_made_again() {
        for (tool, args) in [("draw_strokes", json!({})), ("hotkey", json!({"keys": "Delete"})), ("hotkey", json!({"keys": "ctrl+n"})), ("click", json!({"name": "Eraser"}))] {
            assert!(redraws(&step(tool, args.clone())), "{tool} {args}");
        }
        // It may still be painted, copied, saved and sent.
        for (tool, args) in [("click", json!({"x": 1, "y": 2})), ("fill_drawing", json!({})), ("hotkey", json!({"keys": "ctrl+a"})), ("hotkey", json!({"keys": "ctrl+s"})), ("switch_tab", json!({}))] {
            assert!(!redraws(&step(tool, args.clone())), "{tool} {args}");
        }
    }

    #[test]
    fn a_program_that_did_not_open_is_noticed() {
        let app = json!({"app": "discord"});
        assert!(!landed("open_app", &app, 5, 5, "Vídeo - Brave", "brave.exe"));
        assert!(landed("open_app", &app, 5, 5, "#geral", "Discord.exe") && landed("open_app", &app, 5, 8, "Calculadora", "calc.exe"));
        assert!(!landed("open_url", &json!({"url": "https://a.b"}), 5, 8, "Calculadora", "calc.exe"));
        assert!(!landed("switch_tab", &json!({}), 5, 0, "", ""));
        assert!(is_tab_key("ctrl+3") && is_tab_key("Ctrl+Shift+T") && !is_tab_key("ctrl+0") && !is_tab_key("ctrl+w"));
    }

    #[test]
    fn the_stronger_model_only_takes_over_when_stuck_and_chosen() {
        use buadive_core::{AppConfig, ProviderKind};
        let mut cfg = AppConfig { provider: ProviderKind::OpenCodeGo, model: "quick".into(), ..AppConfig::default() };
        assert_eq!(super::model(&cfg, true), "quick");
        cfg.help_models.insert(ProviderKind::OpenCodeGo, "strong".into());
        assert_eq!(super::model(&cfg, false), "quick");
        assert_eq!(super::model(&cfg, true), "strong");
        cfg.provider = ProviderKind::Codex;
        assert_eq!(super::model(&cfg, true), "quick");
    }
}
