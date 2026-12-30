//! What the agent did lately and where on the screen, so that "change what you wrote", "delete
//! that one" or "what did you do?" have an exact answer. Kept in memory for a few hours, never on disk.
use buadive_cursor::{window_origin, ScreenPrint};
use buadive_uia::UiSnapshot;
use serde_json::Value;
use std::collections::VecDeque;
use std::time::{Duration, Instant};

type Area = (i32, i32, i32, i32);

const KEEP: Duration = Duration::from_secs(3 * 3600);
const MAX_ENTRIES: usize = 80;
const TEXT_CHARS: usize = 300;
/// Entries shown to the model: things it made, and smaller steps such as clicks.
const SHOWN: (usize, usize) = (10, 5);

#[derive(Debug, Clone)]
struct Entry {
    id: u64,
    at: Instant,
    /// Something new or changed, unlike a click or a switch of window.
    made: bool,
    window: isize,
    title: String,
    what: String,
    request: String,
    /// Where the screen changed, from the window's top left corner.
    area: Option<Area>,
}

#[derive(Default)]
pub(crate) struct Ledger {
    entries: VecDeque<Entry>,
    request: String,
    clipboard: Option<String>,
    /// Keys that take back the newest step, and when it was done.
    undo: Option<(Instant, &'static str)>,
    last_id: u64,
    /// The window as it was before the newest entry, until its effect has shown.
    unplaced: Option<(u64, ScreenPrint)>,
}

pub(crate) struct Done<'a> {
    pub tool: &'a str,
    pub args: &'a Value,
    pub snap: Option<&'a UiSnapshot>,
    pub summary: &'a str,
    pub output: &'a str,
}

/// Actions whose effect on the screen is worth locating.
pub(crate) fn makes_something(tool: &str, args: &Value) -> bool {
    match tool {
        "type_text" | "draw_strokes" | "fill_drawing" | "drag" | "drag_drop" => true,
        "clipboard_write" | "clipboard_copy_files" => args["paste"] == true,
        "hotkey" | "press" | "press_key" | "keypress" | "key" => matches!(keys(args).as_str(), "ctrl+v" | "ctrl+z" | "ctrl+y" | "delete" | "ctrl+x"),
        _ => false,
    }
}

fn keys(args: &Value) -> String {
    args["keys"].as_str().or_else(|| args["key"].as_str()).unwrap_or("").replace(' ', "").to_ascii_lowercase()
}

fn cut(text: &str, limit: usize) -> String {
    let line = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if line.chars().count() <= limit { line } else { line.chars().take(limit).collect::<String>() + "…" }
}

impl Ledger {
    pub(crate) fn set_request(&mut self, request: &str) {
        self.request = cut(request, 90);
    }

    /// The request itself asks for waiting, so a wait is not to be cut short.
    pub(crate) fn asks_to_wait(&self) -> bool {
        let request = self.request.to_lowercase();
        ["espera", "espere", "aguarda", "aguarde", "wait"].iter().any(|w| request.contains(w))
    }

    /// The keys that take back the newest step, if ctrl+z would not. A tab that was just opened
    /// is closed again, and one that was closed comes back. Only once, and only for a while.
    pub(crate) fn undo_keys(&mut self, browser: bool, now: Instant) -> Option<&'static str> {
        let (at, keys) = self.undo.take()?;
        (browser && now.duration_since(at) < Duration::from_secs(600)).then_some(keys)
    }

    /// Returns the number of the new entry, if the action was worth one.
    pub(crate) fn add(&mut self, done: Done, window: isize, title: &str, area: Option<Area>, now: Instant) -> Option<u64> {
        let keys = keys(done.args);
        let is_key = matches!(done.tool, "hotkey" | "press" | "press_key" | "keypress" | "key");
        // Enter belongs to what was just written or pasted.
        if is_key && matches!(keys.as_str(), "enter" | "ctrl+enter") {
            if let Some(last) = self.entries.back_mut().filter(|e| e.made && e.window == window && now.duration_since(e.at) < Duration::from_secs(60)) {
                last.what.push_str(", then pressed Enter");
            }
            return None;
        }
        // What would take this step back. Only for steps that are sure to be undone that way.
        let back = match (is_key, keys.as_str()) {
            (true, "ctrl+t") => Some("ctrl+w"),
            (true, "ctrl+w") => Some("ctrl+shift+t"),
            (true, "alt+left") => Some("alt+right"),
            // "Opened URL" is a tab of its own; "Loaded" went into the tab that was there.
            _ if done.tool == "open_url" && done.output.starts_with("Opened URL") => Some("ctrl+w"),
            _ if done.tool == "open_url" && done.output.starts_with("Loaded ") => Some("alt+left"),
            _ => None,
        };
        self.undo = back.map(|keys| (now, keys));
        let (made, what) = self.describe(&done, is_key.then_some(keys.as_str()))?;
        // Scrolling five times in a row is one thing to remember, not five.
        if let Some(last) = self.entries.back_mut().filter(|e| done.tool == "scroll" && !e.made && e.window == window && e.what == what) {
            last.at = now;
            return None;
        }
        self.last_id += 1;
        self.entries.push_back(Entry { id: self.last_id, at: now, made, window, title: cut(title, 60), what, request: self.request.clone(), area });
        while self.entries.len() > MAX_ENTRIES || self.entries.front().is_some_and(|e| now.duration_since(e.at) > KEEP) {
            self.entries.pop_front();
        }
        Some(self.last_id)
    }

    pub(crate) fn place_later(&mut self, id: u64, before: ScreenPrint) {
        self.unplaced = Some((id, before));
    }

    /// Finds where the last change showed up. Call once it had time to appear, and always before
    /// the next action, so that two changes don't mix. With `only`, does nothing for another entry.
    pub(crate) fn place(&mut self, only: Option<u64>) {
        if only.is_some_and(|id| self.unplaced.as_ref().is_none_or(|(waiting, _)| *waiting != id)) {
            return;
        }
        let Some((id, before)) = self.unplaced.take() else { return };
        let Some(entry) = self.entries.iter_mut().rev().find(|e| e.id == id) else { return };
        entry.area = ScreenPrint::capture(entry.window)
            .and_then(|now| before.changed_area(&now))
            .zip(window_origin(entry.window))
            .map(|((l, t, r, b), (x, y))| (l - x, t - y, r - x, b - y));
    }

    fn describe(&mut self, done: &Done, keys: Option<&str>) -> Option<(bool, String)> {
        let args = done.args;
        let node = done.snap.and_then(|s| s.find_node(args["id"].as_str(), args["name"].as_str()));
        let name = node.map(|n| n.name.as_str()).or_else(|| args["name"].as_str()).map(|n| cut(n, 60)).filter(|n| !n.is_empty());
        let secret = name.as_deref().is_some_and(|n| ["password", "senha", "passcode", " pin"].iter().any(|w| n.to_lowercase().contains(w)));
        let into = name.as_ref().map_or(String::new(), |n| format!(" in \"{n}\""));
        let quoted = |text: &str| if secret { "(hidden)".to_string() } else { format!("\"{}\"", cut(text, TEXT_CHARS)) };
        Some(match done.tool {
            "type_text" => {
                let verb = if args["clear"] == true { "replaced the text" } else { "wrote" };
                let enter = if args["press_enter"] == true { " and pressed Enter" } else { "" };
                let joint = if args["clear"] == true { " with " } else { " " };
                let place = if args["clear"] == true { format!("{into}{joint}") } else { joint.to_string() };
                let after = if args["clear"] == true { String::new() } else { into };
                (true, format!("{verb}{place}{}{after}{enter}", quoted(args["text"].as_str().unwrap_or(""))))
            }
            "clipboard_write" => {
                let text = quoted(args["text"].as_str().unwrap_or(""));
                self.clipboard = Some(format!("the text {text}"));
                if args["paste"] != true { return None; }
                (true, format!("pasted the text {text}"))
            }
            "clipboard_copy_files" => {
                self.clipboard = Some(done.summary.to_string());
                if args["paste"] != true { return None; }
                (true, format!("pasted: {}", cut(done.output, 160)))
            }
            "snippet" | "screenshot" if done.output.contains("clipboard") => {
                let from = done.snap.map_or("", |s| s.window.title.as_str());
                self.clipboard = Some(format!("a picture ({}) copied from \"{}\"", done.summary, cut(from, 60)));
                return None;
            }
            "draw_strokes" => (true, format!("drew {} lines", done.summary.split_whitespace().find_map(|w| w.parse::<u32>().ok()).unwrap_or(1))),
            "fill_drawing" => (true, format!("painted {}: {}", args["color"].as_str().unwrap_or(""), cut(done.output.split(" The bucket").next().unwrap_or(""), 200))),
            "drag" | "drag_drop" => (true, cut(done.output, 160)),
            "click" | "toggle" | "select" | "expand" => (false, format!("{} \"{}\"", if done.tool == "click" { "clicked" } else { done.tool }, name?)),
            "open_app" | "open_url" | "open_path" | "switch_tab" | "window_control" | "focus_window" => (false, cut(done.output, 140)),
            "scroll" => (false, format!("scrolled {}", args["direction"].as_str().unwrap_or("the page"))),
            _ => match keys? {
                "ctrl+v" => (true, format!("pasted {}", self.clipboard.as_deref().unwrap_or("what was on the clipboard"))),
                "ctrl+c" => {
                    let from = done.snap.map_or("", |s| s.window.title.as_str());
                    self.clipboard = Some(format!("what was selected in \"{}\"", cut(from, 60)));
                    return None;
                }
                "ctrl+x" => {
                    self.clipboard = Some("what was cut".into());
                    (true, "cut the selection".into())
                }
                "ctrl+z" => (true, "undid the last change (ctrl+z)".into()),
                "ctrl+y" => (true, "redid a change (ctrl+y)".into()),
                "ctrl+s" => (true, "saved (ctrl+s)".into()),
                "delete" => (true, "deleted the selection".into()),
                "" => return None,
                other => (false, format!("pressed {other}")),
            },
        })
    }

    /// `origin` gives a window's current top left corner, or `None` if it is gone.
    pub(crate) fn prompt(&self, now: Instant, origin: impl Fn(isize) -> Option<(i32, i32)>) -> Option<String> {
        let (mut made, mut small) = SHOWN;
        let mut shown: Vec<&Entry> = self
            .entries
            .iter()
            .rev()
            .filter(|e| now.duration_since(e.at) <= KEEP)
            .filter(|e| {
                let left = if e.made { &mut made } else { &mut small };
                *left > 0 && { *left -= 1; true }
            })
            .collect();
        shown.reverse();
        if !shown.iter().any(|e| e.made) {
            return None;
        }
        let mut out = String::from("[WHAT YOU DID (newest last). \"That\", \"what you wrote\", \"the one you made\" mean these. Positions are on the screen now, if it did not scroll]:\n");
        let mut request = "";
        for e in shown {
            let minutes = now.duration_since(e.at).as_secs() / 60;
            let when = if minutes == 0 { "just now".to_string() } else { format!("{minutes} min ago") };
            let place = match (e.area, origin(e.window)) {
                (Some((l, t, r, b)), Some((x, y))) => format!(" [x={}..{}, y={}..{}]", l + x, r + x, t + y, b + y),
                (_, None) if e.window != 0 => " (that window is closed)".into(),
                _ => String::new(),
            };
            let asked = if e.request.is_empty() || e.request == request { String::new() } else { format!(" (asked: \"{}\")", e.request) };
            request = &e.request;
            out.push_str(&format!("- {when}, \"{}\": {}{place}{asked}\n", e.title, e.what));
        }
        Some(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use buadive_uia::{UiNode, WindowInfo};
    use serde_json::json;

    fn window(title: &str, fields: &[(&str, &str)]) -> UiSnapshot {
        UiSnapshot {
            window: WindowInfo { title: title.into(), ..Default::default() },
            nodes: fields.iter().map(|(id, name)| UiNode { id: (*id).into(), role: "edit".into(), name: (*name).into(), ..Default::default() }).collect(),
            ..Default::default()
        }
    }

    fn act(ledger: &mut Ledger, at: Instant, hwnd: isize, snap: &UiSnapshot, tool: &str, args: Value, summary: &str, output: &str, area: Option<Area>) {
        ledger.add(Done { tool, args: &args, snap: Some(snap), summary, output }, hwnd, &snap.window.title, area, at);
    }

    /// The user's session: a photo from Wikipedia to Discord and Paint, then a flower.
    #[test]
    fn it_knows_what_it_made_and_where() {
        let start = Instant::now();
        let after = |minutes: u64| start + Duration::from_secs(minutes * 60);
        let (wiki, discord, paint) = (window("Komondor – Wikipédia", &[]), window("Discord | @amigo", &[("e78", "Message @amigo")]), window("Untitled - Paint", &[]));
        let mut l = Ledger::default();
        l.set_request("Mande a foto do cachorro para o meu amigo");
        act(&mut l, after(0), 1, &wiki, "snippet", json!({"crop": "photo"}), "Snippet 256x270 (copied)", "Copied crisp PNG image to Windows clipboard", None);
        act(&mut l, after(0), 1, &discord, "hotkey", json!({"keys": "ctrl+v"}), "", "", Some((600, 500, 850, 700)));
        act(&mut l, after(0), 1, &discord, "hotkey", json!({"keys": "enter"}), "", "", None);
        l.set_request("Fale o nome do cachorro para ele");
        act(&mut l, after(1), 1, &discord, "type_text", json!({"id": "e78", "text": "É um Komondor.", "press_enter": true}), "", "Typed", Some((600, 690, 720, 710)));
        l.set_request("Desenhe uma flor");
        act(&mut l, after(5), 2, &paint, "draw_strokes", json!({}), "Drawing 9 stroke(s)", "Drew 9", Some((272, 276, 353, 425)));

        let text = l.prompt(after(6), |w| (w == 2).then_some((243, 68))).unwrap();
        let lines: Vec<&str> = text.lines().skip(1).collect();
        assert_eq!(lines.len(), 3, "{text}");
        assert!(lines[0].contains("pasted a picture (Snippet 256x270 (copied)) copied from \"Komondor – Wikipédia\", then pressed Enter"), "{text}");
        assert!(lines[0].contains("window is closed") && lines[0].contains("Mande a foto"), "{text}");
        assert!(lines[1].contains("5 min ago, \"Discord | @amigo\": wrote \"É um Komondor.\" in \"Message @amigo\" and pressed Enter"), "{text}");
        assert!(lines[2].contains("drew 9 lines [x=515..596, y=344..493] (asked: \"Desenhe uma flor\")"), "{text}");
        // The window moved, and the flower with it.
        assert!(l.prompt(after(6), |_| Some((0, 0))).unwrap().contains("[x=272..353, y=276..425]"));
        assert!(l.prompt(after(5 + 181), |_| None).is_none(), "forgotten after three hours");
    }

    #[test]
    fn passwords_stay_out_and_clicks_do_not_push_out_what_was_made() {
        let now = Instant::now();
        let page = window("Login", &[("e1", "Senha"), ("e2", "Nome"), ("e3", "Próxima")]);
        let mut l = Ledger::default();
        act(&mut l, now, 1, &page, "type_text", json!({"id": "e1", "text": "segredo123"}), "", "", None);
        act(&mut l, now, 1, &page, "type_text", json!({"id": "e2", "text": "Ana", "clear": true}), "", "", None);
        for _ in 0..30 {
            act(&mut l, now, 1, &page, "click", json!({"id": "e3"}), "", "", None);
        }
        let text = l.prompt(now, |_| Some((0, 0))).unwrap();
        assert!(!text.contains("segredo") && text.contains("(hidden)"), "{text}");
        assert!(text.contains("replaced the text in \"Nome\" with \"Ana\""), "{text}");
        assert_eq!(text.matches("clicked \"Próxima\"").count(), 5);
        for i in 0..500 {
            act(&mut l, now, 1, &page, "type_text", json!({"text": format!("linha {i}")}), "", "", None);
        }
        assert_eq!(l.entries.len(), MAX_ENTRIES);
    }

    #[test]
    fn undo_takes_back_the_newest_step_once() {
        let mut ledger = Ledger::default();
        let now = Instant::now();
        let args = serde_json::json!({});
        let done = |output| Done { tool: "open_url", args: &args, snap: None, summary: "", output };
        ledger.add(done("Opened URL https://a.com"), 1, "a", None, now);
        assert_eq!(ledger.undo_keys(true, now), Some("ctrl+w"));
        assert_eq!(ledger.undo_keys(true, now), None);
        ledger.add(done("Loaded https://a.com in the tab that was already open."), 1, "a", None, now);
        assert_eq!(ledger.undo_keys(true, now), Some("alt+left"));
        ledger.add(done("Opened URL https://a.com"), 1, "a", None, now);
        assert_eq!(ledger.undo_keys(false, now), None);
    }
}
