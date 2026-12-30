#![cfg(windows)]
use buadive_cursor::*;
use std::time::Instant;
#[test]
#[ignore = "Needs a desktop"]
fn how_long_pictures_take() {
    let hwnd = front_app_window().unwrap_or(0);
    println!("[PIC] window {:?}", window_title(hwnd));
    let t = |name: &str, f: &mut dyn FnMut() -> usize| { let mut v = Vec::new(); let mut n = 0; for _ in 0..11 { let b = Instant::now(); n = f(); v.push(b.elapsed().as_secs_f64() * 1000.0); } v.sort_by(f64::total_cmp); println!("[PIC] {name}: median {:.1} ms, best {:.1}, worst {:.1}, size {n}", v[5], v[0], v[10]); };
    t("print", &mut || ScreenPrint::capture(hwnd).map_or(0, |_| 1));
    for (n, r) in [("240", ScreenResolution::P240), ("480", ScreenResolution::P480), ("720", ScreenResolution::P720)] {
        t(&format!("window {n}"), &mut || capture_screenshot(r, ScreenshotScope::Window, &[]).map_or(0, |s| s.base64_data.len()));
        t(&format!("screen {n}"), &mut || capture_screenshot(r, ScreenshotScope::Screen, &[]).map_or(0, |s| s.base64_data.len()));
    }
    t("gray", &mut || spot::Gray::capture().map_or(0, |_| 1));
    t("ocr", &mut || ocr::read_window().len());
}
