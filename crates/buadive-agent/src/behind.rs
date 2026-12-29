//! Remembers what is behind a button. Whoever opened "More actions" once knows that "Cancel run"
//! is in it, so the next time the model can plan the whole way in one reply instead of opening
//! the menu, waiting for a new picture and thinking again. It learns by itself from every menu
//! that opens, on any site and in any program, and forgets what turned out to be different.
use buadive_core::portuguese::fold;
use buadive_uia::view::{fresh, Seen};
use buadive_uia::{UiNode, UiSnapshot};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

const MOST: usize = 500;
/// More than this is a page and not a menu.
const ENTRIES: usize = 18;

#[derive(Debug, Clone, Serialize, Deserialize)]
struct Known {
    shows: Vec<String>,
    /// When it was seen last, counted in things learned.
    at: u64,
}

#[derive(Default, Serialize, Deserialize)]
struct Book {
    known: BTreeMap<String, Known>,
    count: u64,
}

#[derive(Clone, Default)]
pub(crate) struct Behind {
    file: Option<PathBuf>,
    book: Arc<Mutex<Option<Book>>>,
}

/// A button that was just pressed, and the screen before that.
#[derive(Debug, Clone)]
pub(crate) struct Pressed {
    key: String,
    address: String,
    pub before: Seen,
    pub node: UiNode,
}

/// "More actions for workflow run 31" and "… run 30" open the same menu.
fn general(name: &str) -> String {
    let mut out = String::new();
    for c in fold(&name.trim().to_lowercase()).chars() {
        if !c.is_ascii_digit() { out.push(c) } else if !out.ends_with('#') { out.push('#') }
    }
    out
}

fn address(snap: &UiSnapshot) -> String {
    snap.nodes.iter().find(|n| n.role == "doc").and_then(|n| n.value.clone()).filter(|v| v.contains("://")).unwrap_or_default()
}

/// The site or program that a button belongs to.
fn place(snap: &UiSnapshot) -> String {
    let address = address(snap);
    let host = address.split_once("://").and_then(|(_, rest)| rest.split(['/', '?', '#']).next()).unwrap_or_default().trim_start_matches("www.");
    // A page on this computer has no host.
    if host.is_empty() { snap.window.process_name.to_lowercase() } else { host.to_lowercase() }
}

fn key(snap: &UiSnapshot, node: &UiNode) -> Option<String> {
    let name = general(&node.name);
    (matches!(node.role.as_str(), "btn" | "menu" | "combo" | "tab") && (2..=70).contains(&name.chars().count())).then(|| format!("{}|{name}", place(snap)))
}

/// Labels of a program, and never something personal such as the name of a chat.
fn label(node: &UiNode) -> Option<String> {
    let name = node.name.trim();
    let digits = name.chars().filter(char::is_ascii_digit).count();
    (matches!(node.role.as_str(), "menu" | "btn" | "chk" | "rad" | "tab" | "combo" | "edit") && (2..=40).contains(&name.chars().count()) && digits < 4).then(|| name.to_string())
}

impl Pressed {
    pub(crate) fn new(snap: &UiSnapshot, node: &UiNode) -> Option<Self> {
        Some(Self { key: key(snap, node)?, address: address(snap), before: Seen::of(snap), node: node.clone() })
    }
}

impl Behind {
    pub(crate) fn in_dir(dir: &std::path::Path) -> Self {
        Self { file: Some(dir.join("behind-buttons.json")), ..Default::default() }
    }

    fn with<T>(&self, work: impl FnOnce(&mut Book) -> (T, bool)) -> T {
        let mut book = self.book.lock().unwrap_or_else(|e| e.into_inner());
        let book = book.get_or_insert_with(|| {
            self.file.as_ref().and_then(|f| std::fs::read_to_string(f).ok()).and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default()
        });
        let (out, changed) = work(book);
        if let Some(file) = self.file.as_ref().filter(|_| changed) {
            if let Ok(text) = serde_json::to_string(book) {
                let _ = file.parent().map(std::fs::create_dir_all);
                let _ = std::fs::write(file, text);
            }
        }
        out
    }

    /// Looks at the screen after a button was pressed. True once there is nothing more to wait
    /// for: a menu came and is known now, or another page did.
    pub(crate) fn learn(&self, opened: &Pressed, now: &UiSnapshot) -> bool {
        if address(now) != opened.address {
            return true;
        }
        let new = fresh(now, &opened.before);
        let mut shows: Vec<String> = Vec::new();
        for name in new.iter().filter_map(|n| label(n)) {
            if !shows.contains(&name) { shows.push(name); }
        }
        // Rows and texts that came along mean that the page changed.
        if shows.is_empty() || shows.len() > ENTRIES || new.iter().filter(|n| n.is_interactive()).count() > shows.len() * 2 + 1 {
            return false;
        }
        self.with(|book| {
            book.count += 1;
            let at = book.count;
            let same = book.known.get(&opened.key).is_some_and(|k| k.shows == shows);
            book.known.insert(opened.key.clone(), Known { shows, at });
            while book.known.len() > MOST {
                let Some(oldest) = book.known.iter().min_by_key(|(_, k)| k.at).map(|(k, _)| k.clone()) else { break };
                book.known.remove(&oldest);
            }
            ((), !same)
        });
        true
    }

    /// What the buttons on this screen open, by their numbers. Each kind of button once.
    pub(crate) fn on(&self, snap: &UiSnapshot) -> HashMap<String, Vec<String>> {
        self.with(|book| {
            let mut out = HashMap::new();
            if book.known.is_empty() { return (out, false); }
            let mut told: Vec<String> = Vec::new();
            for node in &snap.nodes {
                // An open menu shows its entries itself.
                if node.state.as_deref().is_some_and(|s| s.contains("expanded")) { continue; }
                let Some(key) = key(snap, node).filter(|k| !told.contains(k)) else { continue };
                if let Some(known) = book.known.get(&key) {
                    out.insert(node.id.clone(), known.shows.clone());
                    told.push(key);
                }
            }
            (out, false)
        })
    }

    /// It was not there this time.
    pub(crate) fn forget(&self, opened: &Pressed) {
        self.with(|book| ((), book.known.remove(&opened.key).is_some()));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use buadive_uia::{Rect, WindowInfo};

    fn page(names: &[(&str, &str)], address: &str) -> UiSnapshot {
        let mut nodes: Vec<UiNode> = names.iter().enumerate().map(|(i, (role, name))| UiNode {
            id: format!("e{}", i + 1), role: role.to_string(), name: name.to_string(), is_enabled: true,
            rect: Rect { left: 10, top: 30 * i as i32, right: 110, bottom: 30 * i as i32 + 20 }, ..Default::default()
        }).collect();
        nodes.push(UiNode { id: "e99".into(), role: "doc".into(), name: "Page".into(), value: Some(address.into()), ..Default::default() });
        UiSnapshot { window: WindowInfo { hwnd: 1, process_name: "brave.exe".into(), ..Default::default() }, nodes, ..Default::default() }
    }

    #[test]
    fn a_menu_opened_once_is_known_for_every_row() {
        let site = "https://github.com/me/app/actions";
        let row = [("link", "Run 31"), ("btn", "More actions for run 31"), ("btn", "More actions for run 30")];
        let before = page(&row, site);
        let after = page(&[row[0], row[1], row[2], ("menu", "Cancel run"), ("menu", "Delete run")], site);
        let dir = std::env::temp_dir().join(format!("bua-behind-{}", std::process::id()));
        let behind = Behind::in_dir(&dir);
        let opened = Pressed::new(&before, &before.nodes[1]).unwrap();
        assert!(!behind.learn(&opened, &before), "nothing came yet");
        assert!(behind.learn(&opened, &after));
        // Another day, another page of the same site, other numbers.
        let later = page(&[("btn", "More actions for run 58"), ("btn", "More actions for run 57")], "https://github.com/me/other/actions");
        let known = Behind::in_dir(&dir).on(&later);
        assert_eq!(known, HashMap::from([("e1".to_string(), vec!["Cancel run".to_string(), "Delete run".to_string()])]));
        assert!(Behind::in_dir(&dir).on(&page(&[("btn", "More actions for run 58")], "https://example.com/")).is_empty(), "another site");
        behind.forget(&opened);
        assert!(Behind::in_dir(&dir).on(&later).is_empty());
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn pages_and_names_of_people_are_not_menus() {
        let (behind, chat) = (Behind::default(), "https://web.whatsapp.com/");
        let before = page(&[("btn", "New chat")], chat);
        let opened = Pressed::new(&before, &before.nodes[0]).unwrap();
        let contacts = page(&[("btn", "New chat"), ("item", "Maria"), ("item", "João"), ("item", "Ana"), ("btn", "Back")], chat);
        assert!(!behind.learn(&opened, &contacts));
        assert!(behind.learn(&opened, &page(&[("btn", "Back")], "https://web.whatsapp.com/other")), "another page ends the wait");
        assert!(behind.on(&before).is_empty());
        assert!(Pressed::new(&before, &UiNode { role: "link".into(), name: "Maria".into(), ..Default::default() }).is_none());
    }
}
