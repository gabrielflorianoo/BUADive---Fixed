//! The click tool against confusing pages in a real Edge: does each click reach what was meant,
//! also after the page moved? Needs a desktop and `--test-threads=1`.
#![cfg(windows)]

use base64::Engine as _;
use buadive_agent::ToolExecutor;
use buadive_core::AppConfig;
use buadive_cursor::{capture_screenshot, mouse_click, AppCatalog, ScreenResolution, ScreenshotScope, WindowAction};
use buadive_uia::{UiNode, UiSnapshot, UiaEngine};
use serde_json::{json, Value};
use std::time::Duration;

const EDGE: [&str; 2] = [r"C:\Program Files (x86)\Microsoft\Edge\Application\msedge.exe", r"C:\Program Files\Microsoft\Edge\Application\msedge.exe"];

async fn wait(ms: u64) {
    tokio::time::sleep(Duration::from_millis(ms)).await;
}

struct Page {
    exec: ToolExecutor,
    uia: UiaEngine,
    cfg: AppConfig,
    hwnd: isize,
    name: &'static str,
    passed: usize,
    failed: Vec<String>,
}

impl Page {
    async fn open(name: &'static str) -> Self {
        let edge = EDGE.iter().find(|p| std::path::Path::new(p).exists()).expect("Edge is not installed");
        let file = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/pages").join(format!("{name}.html"));
        let url = format!("file:///{}", file.display().to_string().replace('\\', "/"));
        let profile = std::env::temp_dir().join(format!("buadive-clicks-{name}-{}", std::process::id()));
        let start = || std::process::Command::new(edge)
            .args([&format!("--app={url}"), &format!("--user-data-dir={}", profile.display())])
            .args(["--no-first-run", "--no-default-browser-check", "--disable-sync", "--force-renderer-accessibility"])
            .args(["--window-position=0,0", "--window-size=1000,720"])
            .spawn()
            .expect("Edge did not start");
        start();
        let uia = UiaEngine::start().unwrap();
        let mut hwnd = 0;
        for i in 0..300 {
            wait(200).await;
            // The first start on a cold machine sometimes comes to nothing.
            if i == 120 { start(); }
            let windows = uia.list_windows().await.unwrap_or_default();
            if let Some(w) = windows.iter().find(|w| w.process_name.eq_ignore_ascii_case("msedge.exe") && w.title.starts_with("HIT 0")) {
                hwnd = w.hwnd;
                break;
            }
        }
        assert!(hwnd != 0, "[{name}] the page did not open: {:?}", uia.list_windows().await.map(|w| w.into_iter().map(|w| w.title).collect::<Vec<_>>()));
        let _ = buadive_cursor::manage_window_hwnd(hwnd, WindowAction::Focus);
        wait(1500).await;
        let exec = ToolExecutor::new(uia.clone(), None, AppCatalog::default());
        let cfg = AppConfig { animate_cursor: false, ..AppConfig::default() };
        Self { exec, uia, cfg, hwnd, name, passed: 0, failed: Vec::new() }
    }

    async fn snap(&self) -> UiSnapshot {
        for _ in 0..20 {
            if let Ok(snap) = self.uia.snapshot_window(self.hwnd, 90).await {
                if snap.nodes.iter().filter(|n| n.role == "btn").count() > 2 {
                    return snap;
                }
            }
            wait(300).await;
        }
        panic!("[{}] the page's buttons are not in the list", self.name);
    }

    /// How many clicks the page got, and what the last one reached.
    async fn hits(&self) -> (usize, String) {
        let windows = self.uia.list_windows().await.unwrap_or_default();
        let title = windows.into_iter().find(|w| w.hwnd == self.hwnd).map(|w| w.title).unwrap_or_default();
        let mut words = title.split_whitespace().skip(1);
        let count = words.next().and_then(|n| n.parse().ok()).unwrap_or(0);
        (count, words.next().unwrap_or("").to_string())
    }

    async fn tool(&self, snap: &UiSnapshot, tool: &str, args: Value) -> Result<String, String> {
        self.exec.execute_observed(tool, &args, Some(snap), &self.cfg, false, None).await.map(|o| o.output).map_err(|e| e.to_string())
    }

    fn mark(&mut self, ok: bool, what: String) {
        eprintln!("[{}] {} {what}", self.name, if ok { "ok  " } else { "FAIL" });
        if ok {
            self.passed += 1;
        } else {
            self.failed.push(what);
        }
    }

    /// One click: exactly one more, and on `want`.
    async fn click(&mut self, what: &str, snap: &UiSnapshot, args: Value, want: &str) {
        let before = self.hits().await.0;
        let said = self.tool(snap, "click", args).await;
        wait(700).await;
        let (count, key) = self.hits().await;
        let ok = count == before + 1 && key == want;
        self.mark(ok, format!("{what}: wanted {want}, the page got {} click(s), last {key} | {said:?}", count - before));
    }

    /// What clicking the middle of the listed rectangle would have done, as before this change.
    async fn old_way(&self, what: &str, node: &UiNode) {
        let (x, y) = node.center();
        let _ = mouse_click(self.hwnd, x, y, false, false);
        wait(700).await;
        eprintln!("[{}] old way, {what}: middle ({x},{y}) reached {}", self.name, self.hits().await.1);
    }

    fn picture(&self) {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/click-shots");
        let _ = std::fs::create_dir_all(&dir);
        if let Ok(shot) = capture_screenshot(ScreenResolution::P720, ScreenshotScope::Window, &[]) {
            if let Ok(bytes) = base64::engine::general_purpose::STANDARD.decode(shot.base64_data) {
                let _ = std::fs::write(dir.join(format!("{}.jpg", self.name)), bytes);
            }
        }
    }

    async fn close(self) {
        self.picture();
        let _ = buadive_cursor::manage_window_hwnd(self.hwnd, WindowAction::Close);
        wait(800).await;
        eprintln!("[{}] {} passed, {} failed", self.name, self.passed, self.failed.len());
        assert!(self.failed.is_empty(), "[{}] {:#?}", self.name, self.failed);
    }
}

fn find<'a>(snap: &'a UiSnapshot, name: &str) -> &'a UiNode {
    snap.nodes.iter().find(|n| n.name.trim() == name).unwrap_or_else(|| {
        panic!("no \"{name}\" in {:?}", snap.nodes.iter().map(|n| format!("{} {} {}", n.id, n.role, n.name)).collect::<Vec<_>>())
    })
}

fn by_id(snap: &UiSnapshot, name: &str) -> Value {
    json!({"id": find(snap, name).id})
}

/// "Abra o bloco de notas" with one open brings it forward. "Uma nova janela" opens another.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "Opens Notepad"]
async fn an_open_program_is_not_opened_twice() {
    let uia = UiaEngine::start().unwrap();
    let count = async || {
        let windows = uia.list_windows().await.unwrap_or_default();
        windows.iter().filter(|w| w.process_name.eq_ignore_ascii_case("notepad.exe")).count()
    };
    let exec = ToolExecutor::new(uia.clone(), None, AppCatalog::default());
    let cfg = AppConfig { animate_cursor: false, ..AppConfig::default() };
    let open = async |args: Value| {
        let out = exec.execute_observed("open_app", &args, None, &cfg, true, None).await.unwrap().output;
        wait(1500).await;
        eprintln!("[apps] open_app {args}: {out}");
        out
    };
    let _first = std::process::Command::new("notepad").spawn().unwrap();
    for _ in 0..100 {
        wait(200).await;
        if count().await == 1 { break; }
    }
    assert_eq!(count().await, 1);
    let out = open(json!({"app": "notepad"})).await;
    assert_eq!(count().await, 1, "a second one was opened: {out}");
    assert!(out.contains("already-open"), "{out}");
    open(json!({"app": "notepad", "new": true})).await;
    assert_eq!(count().await, 2, "no new window although one was asked for");
    for w in uia.list_windows().await.unwrap_or_default().into_iter().filter(|w| w.process_name.eq_ignore_ascii_case("notepad.exe")) {
        let _ = buadive_cursor::manage_window_hwnd(w.hwnd, WindowAction::Close);
    }
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "Opens Edge"]
async fn rows_with_a_link_in_the_middle() {
    let mut page = Page::open("rows").await;
    let first = page.snap().await;
    for n in first.nodes.iter() {
        eprintln!("[rows] {} {} \"{}\" {:?} {:?}", n.id, n.role, n.name, n.rect, n.actions);
    }
    page.old_way("row of run 31", find(&first, "Run 31 row")).await;
    page.click("row with a link in its middle", &first, by_id(&first, "Run 30 row"), "row30").await;
    page.click("the link in the middle itself", &first, by_id(&first, "branch-29"), "branch29").await;
    page.click("title link", &first, by_id(&first, "Build 28 of the app"), "title28").await;
    page.click("three dots", &first, by_id(&first, "More actions for run 29"), "more29").await;
    let open = page.snap().await;
    page.click("entry of the menu that opened", &open, by_id(&open, "Cancel run"), "cancel").await;
    // The notice goes away: everything moves up and is numbered anew.
    let old = page.snap().await;
    page.click("dismiss the notice", &old, by_id(&old, "Dismiss this message"), "dismiss").await;
    let new = page.snap().await;
    eprintln!("[rows] Run 27 was {:?} at {:?}, is {:?} at {:?}", find(&old, "Run 27 row").id, find(&old, "Run 27 row").rect, find(&new, "Run 27 row").id, find(&new, "Run 27 row").rect);
    page.click("row, with the list from before it moved", &old, by_id(&old, "Run 27 row"), "row27").await;
    page.click("three dots, with the list from before it moved", &old, by_id(&old, "More actions for run 28"), "more28").await;
    page.close().await;
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "Opens Edge"]
async fn forty_buttons_all_over_the_place() {
    let mut page = Page::open("scattered").await;
    let snap = page.snap().await;
    let buttons: Vec<UiNode> = snap.nodes.iter().filter(|n| n.role == "btn" && n.name.rsplit(' ').next().is_some_and(|d| d.parse::<u32>().is_ok())).cloned().collect();
    eprintln!("[scattered] {} of 40 buttons listed", buttons.len());
    page.mark(buttons.len() == 40, format!("all buttons are listed: {}", buttons.len()));
    let key = |n: &UiNode| format!("b{}", n.name.rsplit(' ').next().unwrap());
    for node in &buttons {
        page.click(&format!("\"{}\"", node.name), &snap, json!({"id": node.id}), &key(node)).await;
    }
    // A place read off a picture that is a few pixels beside a small button.
    let gap = |a: &UiNode, x: i32, y: i32| (a.rect.left - x).max(x - a.rect.right).max(0).max((a.rect.top - y).max(y - a.rect.bottom));
    let mut near = 0;
    for node in &buttons {
        let (x, y) = (node.rect.right + 5, node.center().1);
        if node.rect.width() > 40 || buttons.iter().any(|o| o.id != node.id && gap(o, x, y) <= 14) {
            continue;
        }
        near += 1;
        page.click(&format!("5 px beside \"{}\"", node.name), &snap, json!({"x": x, "y": y}), &key(node)).await;
        if near == 6 {
            break;
        }
    }
    page.close().await;
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "Opens Edge"]
async fn buttons_that_move_vanish_or_are_covered() {
    let mut page = Page::open("moving").await;
    let snap = page.snap().await;
    for n in snap.nodes.iter() {
        eprintln!("[moving] {} {} \"{}\" {:?}", n.id, n.role, n.name, n.rect);
    }
    page.click("make it jump", &snap, by_id(&snap, "Make it jump"), "jumpnow").await;
    page.click("a button that jumped after the list was read", &snap, by_id(&snap, "Jumper"), "jump").await;
    let before = page.hits().await.0;
    let _ = page.tool(&snap, "click", by_id(&snap, "Make it slide")).await;
    wait(150).await;
    let said = page.tool(&snap, "click", by_id(&snap, "Slider")).await;
    wait(700).await;
    let (count, key) = page.hits().await;
    page.mark(count == before + 2 && key == "slide", format!("a button that is still sliding: {} click(s), last {key} | {said:?}", count - before));
    page.click("half under a panel", &snap, by_id(&snap, "Half hidden"), "half").await;
    let said = page.tool(&snap, "click", by_id(&snap, "Buried")).await;
    wait(700).await;
    let (_, key) = page.hits().await;
    // Either the program reaches it behind the panel, or it says that it is covered. Never the panel.
    page.mark(key == "buried" || said.as_ref().is_err_and(|e| e.contains("covered")) && key != "lid", format!("fully covered: last {key} | {said:?}"));
    page.click("swap it away", &snap, by_id(&snap, "Swap it away"), "swap").await;
    let before = page.hits().await.0;
    let said = page.tool(&snap, "click", by_id(&snap, "Vanisher")).await;
    wait(700).await;
    let (count, key) = page.hits().await;
    page.mark(count == before && said.is_err(), format!("a button that was replaced must not be clicked: {} click(s), last {key} | {said:?}", count - before));
    let now = page.snap().await;
    page.click("a place just outside the tiny button", &now, json!({"x": find(&now, "Tiny dots").rect.right + 6, "y": find(&now, "Tiny dots").center().1}), "tiny").await;
    page.close().await;
}
