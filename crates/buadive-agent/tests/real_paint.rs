//! With the Paint of this Windows: colors land where they should, and erasing leaves white behind.
//! Needs a desktop and `--test-threads=1`. Passes without a word where Paint is not installed.
#![cfg(windows)]

use buadive_agent::ToolExecutor;
use buadive_core::AppConfig;
use buadive_cursor::{screen_pixel, AppCatalog};
use buadive_uia::{UiSnapshot, UiaEngine};
use serde_json::{json, Value};
use std::time::Duration;

#[tokio::test(flavor = "multi_thread")]
#[ignore = "Opens Paint"]
async fn colors_and_erasing_work_in_the_real_paint() {
    let Ok(mut paint) = std::process::Command::new("mspaint").spawn() else { eprintln!("[PAINT] not installed"); return };
    let uia = UiaEngine::start().unwrap();
    let mut snap = None;
    for _ in 0..60 {
        tokio::time::sleep(Duration::from_millis(300)).await;
        if let Some(w) = uia.list_windows().await.unwrap_or_default().into_iter().find(|w| w.process_name.eq_ignore_ascii_case("mspaint.exe") && w.title.contains("Paint")) {
            let _ = buadive_cursor::manage_window_hwnd(w.hwnd, buadive_cursor::WindowAction::Focus);
            snap = uia.snapshot_window(w.hwnd, 120).await.ok();
            if snap.as_ref().is_some_and(|s| s.nodes.iter().any(|n| n.name.starts_with("Color 1"))) { break; }
        }
    }
    let snap: UiSnapshot = snap.expect("Paint did not open");
    for n in snap.nodes.iter().filter(|n| n.name.contains("olor") || n.name.contains("anvas")) { eprintln!("[PAINT] {} {:?} {:?}", n.name, n.rect, n.state); }
    if !snap.nodes.iter().any(|n| n.name.starts_with("Color 1")) {
        eprintln!("[PAINT] another layout: {:?}", snap.nodes.iter().map(|n| n.name.as_str()).collect::<Vec<_>>());
        let _ = paint.kill();
        return;
    }
    let exec = ToolExecutor::new(uia, None, AppCatalog::default());
    let cfg = AppConfig { animate_cursor: false, ..AppConfig::default() };
    let r = snap.window.rect;
    let (x, y) = (r.left + (r.right - r.left) / 4, r.top + (r.bottom - r.top) / 2);
    let run = |tool: &'static str, args: Value| {
        let (exec, snap, cfg) = (&exec, &snap, &cfg);
        async move {
            let out = exec.execute_observed(tool, &args, Some(snap), cfg, false, None).await;
            eprintln!("[PAINT] {tool} {args}: {:?}", out.map(|o| o.output));
            tokio::time::sleep(Duration::from_millis(500)).await;
        }
    };
    let color = || screen_pixel(x, y).unwrap();
    // As in the session: "Color 2" was the one selected.
    run("click", json!({"name": "Color 2"})).await;
    run("click", json!({"name": "Brown"})).await;
    let mut seen = vec![color()];
    for name in ["Red", "Turquoise", "White", "Black", "Lavender"] {
        run("click", json!({"name": "Fill with color"})).await;
        run("click", json!({"name": name})).await;
        run("click", json!({"x": x, "y": y})).await;
        seen.push(color());
    }
    run("hotkey", json!({"keys": "ctrl+a"})).await;
    run("hotkey", json!({"keys": "delete"})).await;
    run("hotkey", json!({"keys": "escape"})).await;
    seen.push(color());
    eprintln!("[PAINT] seen {seen:?}");
    let _ = paint.kill();
    assert_eq!(seen[1..], [(237, 28, 36), (0, 162, 232), (255, 255, 255), (0, 0, 0), (200, 191, 231), (255, 255, 255)]);
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "probe"]
async fn probe() {
    use buadive_cursor::{send_hotkey, mouse_click};
    let mut paint = std::process::Command::new("mspaint").spawn().unwrap();
    let uia = UiaEngine::start().unwrap();
    tokio::time::sleep(Duration::from_millis(3000)).await;
    let w = uia.list_windows().await.unwrap().into_iter().find(|w| w.process_name.eq_ignore_ascii_case("mspaint.exe")).unwrap();
    let _ = buadive_cursor::manage_window_hwnd(w.hwnd, buadive_cursor::WindowAction::Focus);
    let snap = uia.snapshot_window(w.hwnd, 120).await.unwrap();
    let id = |n: &str| snap.nodes.iter().find(|x| x.name.starts_with(n)).unwrap().id.clone();
    let at = |i: i32, row: i32| (642 + 22 * i, 146 + 22 * row);
    let nap = |ms| tokio::time::sleep(Duration::from_millis(ms));
    for variant in 0..7 {
        // Paint everything lavender with color 1, color 2 is brown.
        let _ = uia.invoke(&id("Color 2")).await; nap(100).await;
        let (x, y) = at(2, 1); let _ = mouse_click(w.hwnd, x, y, false, false); nap(150).await;
        let _ = uia.invoke(&id("Color 1")).await; nap(100).await;
        let (x, y) = at(9, 1); let _ = mouse_click(w.hwnd, x, y, false, false); nap(150).await;
        let _ = uia.invoke(&id("Fill with color")).await; nap(150).await;
        let _ = mouse_click(w.hwnd, 306, 383, false, false); nap(500).await;
        let painted = screen_pixel(306, 383);
        if variant >= 2 {
            let _ = uia.invoke(&id("Color 2")).await; nap(60).await;
            let (x, y) = at(0, 1); let _ = mouse_click(w.hwnd, x, y, false, false); nap(60).await;
            let _ = uia.invoke(&id("Color 1")).await; nap(60).await;
        }
        let _ = buadive_cursor::manage_window_hwnd(w.hwnd, buadive_cursor::WindowAction::Focus); nap(100).await;
        let now = uia.snapshot_window(w.hwnd, 120).await.unwrap();
        let canvas = now.nodes.iter().find(|n| n.name.ends_with("on Canvas")).cloned();
        match variant {
            2 => { let c = canvas.unwrap(); eprintln!("[PAINT] focus says {:?}", uia.focus(&c.id).await.map(|r| r.used_pattern)); nap(150).await; }
            3 => { let _ = uia.invoke(&id("Select")).await; nap(150).await; let _ = mouse_click(w.hwnd, 306, 383, false, false); nap(200).await; }
            4 => { let _ = send_hotkey("alt"); nap(100).await; let _ = send_hotkey("alt"); nap(150).await; }
            5 => { let _ = uia.invoke(&id("Select")).await; nap(150).await; let c = canvas.unwrap(); let _ = uia.focus(&c.id).await; nap(150).await; }
            6 => { let _ = mouse_click(w.hwnd, 905, 650, false, false); nap(200).await; }
            _ => {}
        }
        let _ = send_hotkey("ctrl+a"); nap(500).await;
        let after = uia.snapshot_window(w.hwnd, 120).await.unwrap();
        let tool = after.nodes.iter().find(|n| n.name.starts_with("Using")).map(|n| (n.name.clone(), n.has_focus));
        let focus = after.nodes.iter().find(|n| n.has_focus).map(|n| n.name.clone());
        let _ = send_hotkey("delete"); nap(500).await;
        eprintln!("[PAINT] variant {variant}: painted {painted:?} after ctrl+a {tool:?} focus {focus:?} -> {:?}", screen_pixel(306, 383));
        let _ = send_hotkey("escape"); nap(200).await;
    }
    let _ = paint.kill();
}
