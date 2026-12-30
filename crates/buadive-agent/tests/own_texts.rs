//! The app's own text on the screen, on a version of Windows that refuses to leave it out of
//! pictures: the agent must see the page under it, and its own words must not count as a change.
//! Needs a desktop. The only test here, because the setting is for the whole program.
#![cfg(windows)]

use base64::Engine as _;
use buadive_cursor::{capture_screenshot, ScreenPrint, ScreenResolution, ScreenshotResult, ScreenshotScope, WindowAction};
use buadive_uia::UiaEngine;
use std::time::Duration;

fn wait(ms: u64) {
    std::thread::sleep(Duration::from_millis(ms));
}

fn pixels(shot: &ScreenshotResult) -> image::RgbImage {
    image::load_from_memory(&base64::engine::general_purpose::STANDARD.decode(&shot.base64_data).unwrap()).unwrap().to_rgb8()
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "Opens Edge"]
async fn its_own_words_are_not_in_the_pictures_of_the_agent() {
    unsafe { std::env::set_var("BUA_TEST_BUBBLE_IN_PICTURES", "1") };
    let edge = [r"C:\Program Files (x86)\Microsoft\Edge\Application\msedge.exe", r"C:\Program Files\Microsoft\Edge\Application\msedge.exe"]
        .into_iter().find(|p| std::path::Path::new(p).exists()).expect("Edge is not installed");
    let file = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/pages/scattered.html");
    let profile = std::env::temp_dir().join(format!("buadive-own-{}", std::process::id()));
    std::process::Command::new(edge)
        .args([&format!("--app=file:///{}", file.display().to_string().replace('\\', "/")), &format!("--user-data-dir={}", profile.display())])
        .args(["--no-first-run", "--no-default-browser-check", "--disable-sync", "--start-maximized"])
        .spawn().unwrap();
    let uia = UiaEngine::start().unwrap();
    let mut hwnd = 0;
    for _ in 0..150 {
        wait(200);
        if let Some(w) = uia.list_windows().await.unwrap_or_default().into_iter().find(|w| w.process_name.eq_ignore_ascii_case("msedge.exe") && w.title.starts_with("HIT 0")) {
            hwnd = w.hwnd;
            break;
        }
    }
    assert!(hwnd != 0, "the page did not open");
    let _ = buadive_cursor::manage_window_hwnd(hwnd, WindowAction::Maximize);
    let _ = buadive_cursor::manage_window_hwnd(hwnd, WindowAction::Focus);
    wait(2000);
    // A window that has just opened is still painting its frame.
    let mut last = ScreenPrint::capture(hwnd).unwrap();
    for _ in 0..20 {
        wait(500);
        let now = ScreenPrint::capture(hwnd).unwrap();
        if now.changed_tiles(&last) == 0 { break; }
        last = now;
    }
    let shot = || capture_screenshot(ScreenResolution::P480, ScreenshotScope::Window, &[]).unwrap();
    let (clean, before) = (pixels(&shot()), ScreenPrint::capture(hwnd).unwrap());
    buadive_cursor::reply::say("Vou clicar no botão verde e depois conferir se a página mudou, porque esta frase é longa o bastante para cobrir uma parte dela.");
    wait(1800);
    assert!(buadive_cursor::own::in_pictures(), "the text was not noticed in the picture");
    let covers = buadive_cursor::own::now();
    let raw = ScreenPrint::capture(hwnd).unwrap();
    let hidden = buadive_cursor::own::lately().iter().fold(0, |t, a| t | raw.tiles_under(*a));
    eprintln!("[own] covers {covers:?}, changed tiles {:048b}, under the text {hidden:048b}", raw.changed_tiles(&before));
    assert!(raw.changed_tiles(&before) != 0, "the text does not show at all, so this proves nothing");
    assert_eq!(raw.changed_tiles(&before) & !hidden, 0, "its own words count as a change");
    let seen = pixels(&shot());
    assert_eq!(seen.dimensions(), clean.dimensions());
    let off = seen.pixels().zip(clean.pixels()).filter(|(a, b)| a.0.iter().zip(b.0).any(|(x, y)| x.abs_diff(y) > 70)).count();
    eprintln!("[own] {off} of {} pixels differ", seen.width() * seen.height());
    let _ = std::fs::create_dir_all("../../target/click-shots");
    let _ = seen.save("../../target/click-shots/own-text.png");
    let _ = buadive_cursor::manage_window_hwnd(hwnd, WindowAction::Close);
    assert!(off < 300, "the text is still in the picture");
}
