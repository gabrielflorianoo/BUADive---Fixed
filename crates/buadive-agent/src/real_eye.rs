//! What the agent's eyes tell the model about a real page that changes. Needs a desktop.
use crate::eye::{settle, Album};
use buadive_cursor::{capture_screenshot, mouse_click, ScreenPrint, ScreenResolution, ScreenshotScope, WindowAction};
use buadive_uia::{UiSnapshot, UiaEngine};
use std::time::{Duration, Instant};

async fn wait(ms: u64) {
    tokio::time::sleep(Duration::from_millis(ms)).await;
}

/// Closes the page even when a check fails, so it cannot get in the way of the next tests.
struct Page(isize);

impl Drop for Page {
    fn drop(&mut self) {
        let _ = buadive_cursor::manage_window_hwnd(self.0, WindowAction::Close);
    }
}

async fn look(uia: &UiaEngine, hwnd: isize, album: &mut Album) -> (String, UiSnapshot) {
    settle(hwnd, None, crate::eye::REACTS).await;
    let print = ScreenPrint::capture(hwnd).expect("the window cannot be read");
    let shot = capture_screenshot(ScreenResolution::P480, ScreenshotScope::Window, &[]).expect("no picture");
    let snap = uia.snapshot_window(hwnd, 90).await.expect("no element list");
    let note = album.add(shot, print, Some(&snap), None, false).note;
    eprintln!("[eye] {note}");
    (note, snap)
}

fn click(hwnd: isize, snap: &UiSnapshot, name: &str) {
    let node = snap.nodes.iter().find(|n| n.name == name).unwrap_or_else(|| panic!("no {name}"));
    let (x, y) = node.center();
    mouse_click(hwnd, x, y, false, false).unwrap();
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "Opens Edge"]
async fn changes_of_a_real_page_are_told() {
    let edge = [r"C:\Program Files (x86)\Microsoft\Edge\Application\msedge.exe", r"C:\Program Files\Microsoft\Edge\Application\msedge.exe"]
        .into_iter().find(|p| std::path::Path::new(p).exists()).expect("Edge is not installed");
    let file = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/pages/screen.html");
    let url = format!("file:///{}", file.display().to_string().replace('\\', "/"));
    let profile = std::env::temp_dir().join(format!("buadive-eye-{}", std::process::id()));
    std::process::Command::new(edge)
        .args([&format!("--app={url}"), &format!("--user-data-dir={}", profile.display())])
        .args(["--no-first-run", "--no-default-browser-check", "--disable-sync", "--force-renderer-accessibility"])
        .args(["--window-position=0,0", "--window-size=1000,720"])
        .spawn()
        .unwrap();
    let uia = UiaEngine::start().unwrap();
    let mut hwnd = 0;
    for _ in 0..150 {
        wait(200).await;
        if let Some(w) = uia.list_windows().await.unwrap_or_default().into_iter().find(|w| w.process_name.eq_ignore_ascii_case("msedge.exe") && w.title.starts_with("Files")) {
            hwnd = w.hwnd;
            break;
        }
    }
    assert!(hwnd != 0, "the page did not open");
    let _page = Page(hwnd);
    let _ = buadive_cursor::manage_window_hwnd(hwnd, WindowAction::Focus);
    wait(2000).await;
    // The first start of the browser on a busy computer: the window is there before the page.
    for _ in 0..60 {
        if uia.snapshot_window(hwnd, 90).await.is_ok_and(|s| s.nodes.iter().any(|n| n.name == "Delete file")) { break; }
        wait(250).await;
    }
    let mut album = Album::default();
    let (_, first) = look(&uia, hwnd, &mut album).await;
    assert!(first.nodes.iter().any(|n| n.name == "Delete file"), "{:?}", first.nodes.iter().map(|n| &n.name).collect::<Vec<_>>());

    // Only the clock went on.
    wait(2500).await;
    let (quiet, snap) = look(&uia, hwnd, &mut album).await;
    assert!(quiet.contains("NONE"), "the clock counted as a change: {quiet}");

    click(hwnd, &snap, "Delete file");
    let (opened, snap) = look(&uia, hwnd, &mut album).await;
    assert!(!opened.contains("NONE") && opened.contains("Keep the file"), "the dialog was not told: {opened}");

    click(hwnd, &snap, "Keep the file");
    let (closed, snap) = look(&uia, hwnd, &mut album).await;
    assert!(closed.contains("gone: ") && closed.contains("Keep the file"), "closing was not told: {closed}");

    // A button that moves while nobody clicks.
    let hopper = snap.nodes.iter().find(|n| n.name == "Hopper").expect("no Hopper").center();
    click(hwnd, &snap, "Make it hop");
    wait(100).await;
    let (_, _) = look(&uia, hwnd, &mut album).await;
    let started = Instant::now();
    while !album.moved_at(hopper.0, hopper.1) && started.elapsed() < Duration::from_secs(6) {
        wait(100).await;
    }
    assert!(album.moved_at(hopper.0, hopper.1), "the old place of the button still counts as the same");
    // The browser may draw the new place a moment before it says so in its element list.
    let (mut moved, mut looks) = (String::new(), 0);
    while !moved.contains("moved: ") && looks < 4 {
        (moved, _) = look(&uia, hwnd, &mut album).await;
        looks += 1;
        wait(300).await;
    }
    eprintln!("[eye] the move was told at look {looks}");
    assert!(moved.contains("moved: ") && moved.contains("Hopper"), "the move was not told: {moved}");
}
