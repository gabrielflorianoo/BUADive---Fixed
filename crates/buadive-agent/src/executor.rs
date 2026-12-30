use anyhow::{anyhow, Result};
use buadive_core::{AppConfig, MemoryStore, SteeringHub};
use buadive_cursor::{
    capture_cv_region, capture_screenshot, capture_snippet, capture_snippet_sized,
    clear_screen_annotations, clipboard_read, clipboard_write_files, clipboard_write_image_file,
    clipboard_write_text, emergency_release_all_inputs, ensure_foreground_pointer_allowed,
    focus_window_by_hwnd, foreground_window_rect, front_app_window, generate_arc_points, generate_ellipse_points,
    generate_star_points, hold_key, hover_point, manage_window_hwnd, mouse_click,
    mouse_drag_cancellable, mouse_scroll, relative_move, same_app_window, screen_area, screen_pixel, send_hotkey, shell_surface_at, stroke_path, show_screen_annotations,
    type_unicode_text, wait_for_visual_transition, wait_for_visual_transition_cancellable, window_origin, window_title, caret_area,
    AnnotationItem, AppCatalog, BatchCursorScope, ClipboardContent, CursorAnimator, DragOptions,
    EaseCurve, MouseButton, ScreenPrint, ScreenResolution, ScreenshotScope, WindowAction,
};
use buadive_cursor::input::{mouse_drag_drop_tracked, draw_paced};
use buadive_providers::ChatImage;
use buadive_uia::{aim, Aim, BrowserTab, UiAction, UiNode, UiSnapshot, UiaChangeSignal, UiaEngine, WindowInfo};
use serde_json::Value;
use std::time::{Duration, Instant};

#[derive(Debug, Clone)]
pub struct ExecutedAction {
    pub tool: String,
    pub summary: String,
    pub output: String,
    pub duration_ms: u64,
    pub new_snapshot: Option<UiSnapshot>,
    pub attached_image: Option<ChatImage>,
    pub aborted_by_user: bool,
}

#[derive(Clone)]
pub struct ToolExecutor {
    pub uia: UiaEngine,
    pub cursor: Option<CursorAnimator>,
    pub apps: AppCatalog,
    pub memory: MemoryStore,
    pub uia_signal: Option<UiaChangeSignal>,
    /// Set while a window that our own action called may still be coming to the front.
    switching: std::sync::Arc<std::sync::Mutex<Option<Instant>>>,
    /// The page text that the model was given last.
    page_seen: std::sync::Arc<std::sync::Mutex<String>>,
    /// What the agent drew, kept across tasks.
    drawings: std::sync::Arc<std::sync::Mutex<crate::drawing::Drawings>>,
    /// Everything it made or changed lately, also kept across tasks.
    made: std::sync::Arc<std::sync::Mutex<crate::made::Ledger>>,
    /// The browser named or used last, so that the next page opens there.
    browser: std::sync::Arc<std::sync::Mutex<Option<LastBrowser>>>,
    /// "Color 2" of Paint was chosen on purpose, so the next color is meant for it.
    second_color: std::sync::Arc<std::sync::atomic::AtomicBool>,
    pub(crate) preparer: crate::prepare::SessionPreparer,
    /// Gives the clipboard back after a long text went through it.
    giving_back: std::sync::Arc<std::sync::Mutex<Option<std::thread::JoinHandle<()>>>>,
    /// The button that was looked at last, what came of it, and when.
    aimed: std::sync::Arc<std::sync::Mutex<Option<(UiNode, Aim, Instant, u64)>>>,
}

/// Short verbs for the notch and overlay. Never expose clipboard or typed content here.
pub(crate) fn action_label(tool: &str) -> &'static str {
    match tool {
        "open_app" => "Opening app",
        "open_url" => "Opening link",
        "switch_tab" => "Switching tab",
        "open_path" => "Opening file or folder",
        "list_apps" => "Finding apps",
        "list_files" => "Listing files",
        "read_file" => "Reading file",
        "read_page" => "Reading the page",
        "scroll_to" => "Going to the passage",
        "list_windows" => "Finding windows",
        "window_control" => "Managing window",
        "focus_window" => "Switching windows",
        "click" => "Clicking",
        "type_text" => "Typing",
        "toggle" => "Toggling",
        "select" => "Selecting",
        "expand" => "Updating menu",
        "hotkey" | "press" | "press_key" | "keypress" | "key" => "Sending shortcut",
        "scroll" => "Scrolling",
        "drag" => "Dragging",
        "drag_drop" => "Dragging and dropping",
        "hold_key" => "Holding key",
        "relative_move" => "Moving pointer",
        "clipboard_copy_files" => "Copying files",
        "clipboard_read" => "Reading clipboard",
        "clipboard_write" => "Copying to clipboard",
        "draw_strokes" => "Drawing",
        "fill_drawing" => "Painting",
        "snippet" => "Capturing region",
        "screenshot" => "Capturing screen",
        "annotate_screen" | "highlight" => "Highlighting",
        "clear_annotations" => "Clearing highlights",
        "move_notch" => "Moving my bar",
        "set_volume" => "Setting the volume",
        "media" => "Music and video",
        "set_brightness" => "Setting the brightness",
        "lock_screen" => "Locking the computer",
        "remind" => "Setting a reminder",
        "power" => "Turning the computer off",
        "move_reply" => "Moving my text",
        "listen" => "Listening",
        "inspect" => "Reading controls",
        "wait" | "watch_dom" => "Watching for changes",
        "memory_save" => "Saving memory",
        "memory_search" => "Searching memory",
        "memory_read" => "Reading memory",
        _ => "Working",
    }
}

pub(crate) fn action_caption(tool: &str, args: &Value) -> String {
    let arg = |key: &str| args.get(key).and_then(Value::as_str).unwrap_or("").trim();
    let (verb, target) = match tool {
        "open_url" => ("Opening", arg("url").split_once("://").map_or(arg("url"), |(_, s)| s)
            .split(['/', '?', '#']).next().unwrap_or("").rsplit('@').next().unwrap_or("").trim_start_matches("www.")),
        "open_app" => ("Opening", arg("app")),
        "switch_tab" => (
            "Switching to",
            args.get("target")
                .or_else(|| args.get("query"))
                .or_else(|| args.get("title"))
                .and_then(Value::as_str)
                .unwrap_or("")
                .trim(),
        ),
        "scroll" => ("Scrolling", arg("direction")),
        "hotkey" | "press" | "press_key" | "keypress" | "key" => ("Pressing", arg("keys")),
        "click" | "select" | "toggle" => (action_label(tool), arg("name")),
        "clipboard_write" | "clipboard_copy_files" if args["paste"] == true => return "Pasting".into(),
        _ => return action_label(tool).into(),
    };
    if target.is_empty() { action_label(tool).into() } else { format!("{verb} {}", short_label(target, 30)) }
}

/// Words with moving dots in the text box, for as long as this is kept. A long page takes a while
/// to read and to think about, and a box that does not move looks as if the program had frozen.
pub(crate) struct Busy(tokio::task::JoinHandle<()>);

impl Busy {
    /// Nothing is shown for what is over within `after`.
    pub(crate) fn show(words: &'static str, after: Duration) -> Self {
        Self(tokio::spawn(async move {
            tokio::time::sleep(after).await;
            for dots in [".", "..", "..."].iter().cycle().take(150) {
                buadive_cursor::reply::think(&format!("{words}{dots}"));
                tokio::time::sleep(Duration::from_millis(450)).await;
            }
        }))
    }
}

impl Drop for Busy {
    fn drop(&mut self) {
        self.0.abort();
    }
}

/// How long a slow app may take to come to the front after we called it.
const SWITCH_WINDOW: Duration = Duration::from_secs(15);

/// Whether an action is meant to bring another window forward, and how long to wait for it.
/// `from_start` is true while the Start menu or Windows search is the observed window.
fn switch_wait(tool: &str, args: &Value, on_shell: bool, from_start: bool, in_browser: bool) -> Option<Duration> {
    let ms = match tool {
        // These already find or wait for their window in their own way.
        "open_app" | "open_path" | "switch_tab" | "window_control" | "focus_window" => 0,
        "open_url" if !in_browser => 4000,
        "click" if on_shell || from_start => 1200,
        "type_text" if from_start && args["press_enter"].as_bool() == Some(true) => 1200,
        "hotkey" | "press" | "press_key" | "keypress" | "key" => {
            let keys = extract_hotkey_string(args).to_ascii_lowercase();
            let mut parts = keys.split('+').map(str::trim);
            let calls = parts.clone().any(|k| matches!(k, "win" | "windows" | "super" | "meta" | "lwin"))
                || (parts.clone().any(|k| k == "alt") && parts.any(|k| matches!(k, "tab" | "esc" | "escape")));
            if !calls && !(from_start && keys.trim() == "enter") {
                return None;
            }
            600
        }
        _ => return None,
    };
    Some(Duration::from_millis(ms))
}

/// Texts from this length on are put in as a whole. Letter by letter took up to 2.8 seconds in a
/// real session.
const AT_ONCE: usize = 40;

impl ToolExecutor {
    /// Writes a long text with one paste and gives the clipboard back. If nothing arrives, it is
    /// typed. False if neither was tried, because it could not be seen whether it worked.
    async fn type_at_once(&self, window: isize, text: &str) -> bool {
        self.own_clipboard().await;
        // Of a very long text only the beginning is read, and where the same words are there already
        // nothing would seem to change.
        // A field in a page that was only just clicked needs a moment to be the one with the focus.
        let mut before = None;
        for wait in [0, 30, 60, 90] {
            tokio::time::sleep(Duration::from_millis(wait)).await;
            before = self.uia.focused_text().await;
            if before.is_some() { break; }
        }
        let Some(before) = before.filter(|b| b.len() < 50_000 && !crate::proof::holds(b, text)) else { return false };
        let Some(kept) = buadive_cursor::clipboard_keep() else { return false };
        let Ok(mut lent) = buadive_cursor::clipboard_lend_text(text) else {
            buadive_cursor::clipboard_give_back(kept, None);
            return false;
        };
        let front = window == 0 || foreground_window_rect().is_some_and(|(front, ..)| front == window);
        let mut arrived = false;
        if front && send_hotkey("ctrl+v").is_ok() {
            arrived = self.text_changes(&before, &[15, 25, 40, 60, 100, 160, 250, 400, 500]).await;
            if !arrived {
                // Either pasting does nothing here, or the program is busy and will do it later. Then
                // the text would be there twice. So there is nothing left to paste before it is typed,
                // and the clipboard is given back only once the typed text shows, which comes after.
                if let Some(empty) = buadive_cursor::clipboard_withdraw(lent) { lent = empty; }
                arrived = self.text_changes(&before, &[60, 120, 200, 300]).await;
                if !arrived && type_unicode_text(text).is_ok() {
                    self.text_changes(&before, &[60; 50]).await;
                    arrived = true;
                }
            }
        }
        // Some programs read the clipboard a second time for other formats.
        let giving = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(350));
            buadive_cursor::clipboard_give_back(kept, Some(lent));
        });
        *self.giving_back.lock().unwrap_or_else(|e| e.into_inner()) = Some(giving);
        arrived
    }

    /// Whether the text in the field with the focus becomes another one within these pauses.
    async fn text_changes(&self, before: &str, pauses: &[u64]) -> bool {
        for wait in pauses {
            tokio::time::sleep(Duration::from_millis(*wait)).await;
            if self.uia.focused_text().await.is_some_and(|now| now != before) { return true; }
        }
        false
    }

    /// The text of the page in front. A browser that is still loading, or busy on a slow PC, can
    /// refuse the first time, and a refused reading costs the model a whole turn.
    async fn page_text_of(&self, hwnd: isize, title: &str) -> Result<Vec<String>> {
        let mut why = String::new();
        for wait in [0, 500, 1200] {
            tokio::time::sleep(std::time::Duration::from_millis(wait)).await;
            match self.uia.page_text(hwnd).await {
                Ok(texts) => return Ok(texts),
                Err(e) => why = format!("{e:#}"),
            }
        }
        Err(anyhow!("the window in front, \"{title}\", has no page that can be read ({why})"))
    }

    pub fn new(uia: UiaEngine, cursor: Option<CursorAnimator>, apps: AppCatalog) -> Self {
        Self {
            uia,
            cursor,
            apps,
            memory: MemoryStore::new_default(),
            uia_signal: None,
            switching: Default::default(),
            drawings: Default::default(),
            page_seen: Default::default(),
            made: Default::default(),
            browser: Default::default(),
            second_color: Default::default(),
            preparer: Default::default(),
            giving_back: Default::default(),
            aimed: Default::default(),
        }
    }

    /// Whether a button that its program presses itself is still there and free. The answer counts
    /// for the click right after it too.
    pub(crate) async fn still_free(&self, node: &UiNode) -> Result<Aim> {
        let known = self.aimed.lock().unwrap_or_else(|e| e.into_inner()).take()
            // The number in the answer belongs to that reading of the screen.
            .filter(|(n, _, at, reading)| (&n.id, &n.name, n.rect, *reading) == (&node.id, &node.name, node.rect, self.uia.readings()) && at.elapsed() < Duration::from_millis(120));
        if let Some((_, aim, ..)) = known { return Ok(aim); }
        let aim = self.uia.aim_for(node, Vec::new(), false).await?;
        *self.aimed.lock().unwrap_or_else(|e| e.into_inner()) = Some((node.clone(), aim.clone(), Instant::now(), self.uia.readings()));
        Ok(aim)
    }

    /// Waits until the clipboard has again what the user or an earlier step put there.
    async fn own_clipboard(&self) {
        let giving = self.giving_back.lock().unwrap_or_else(|e| e.into_inner()).take();
        if let Some(giving) = giving {
            let _ = tokio::task::spawn_blocking(move || giving.join()).await;
        }
    }

    /// The screen as it is now. Not read again if nothing changed since the last time.
    #[track_caller]
    pub(crate) fn look(&self) -> impl Future<Output = Option<UiSnapshot>> + Send + '_ {
        self.preparer.snapshot(&self.uia, Duration::ZERO)
    }

    /// The screen read anew in any case.
    #[track_caller]
    pub(crate) fn read(&self) -> impl Future<Output = Option<UiSnapshot>> + Send + '_ {
        self.preparer.read(&self.uia, None)
    }

    /// The same if how the window looks was taken just now.
    #[track_caller]
    pub(crate) fn read_after(&self, print: Option<ScreenPrint>) -> impl Future<Output = Option<UiSnapshot>> + Send + '_ {
        self.preparer.read(&self.uia, print)
    }

    fn remember_browser(&self, exe: &str, hwnd: isize, site: Option<String>) {
        *self.browser.lock().unwrap_or_else(|e| e.into_inner()) = Some(LastBrowser { exe: exe.to_string(), hwnd, site, at: Instant::now() });
    }

    fn last_browser(&self) -> Option<LastBrowser> {
        self.browser.lock().unwrap_or_else(|e| e.into_inner()).clone().filter(|b| b.at.elapsed() < Duration::from_secs(90))
    }

    /// Opens a page as a new tab of the browser that the user named or already has open, and brings
    /// it forward first: Windows leaves a browser that another program calls in the background.
    async fn open_in_user_browser(&self, url: &str) -> Option<String> {
        let mut wins = self.uia.list_windows().await.ok()?;
        wins.retain(|w| buadive_uia::is_browser_process(&w.process_name));
        wins.sort_by_key(|w| !w.is_foreground);
        let named = self.last_browser();
        let is_named = |w: &WindowInfo| named.as_ref().is_some_and(|b| w.process_name.eq_ignore_ascii_case(&b.exe));
        let open = wins.iter().find(|w| is_named(w)).or_else(|| wins.first().filter(|_| named.is_none()));
        let exe = open.map(|w| w.process_name.clone()).or(named.map(|b| b.exe))?;
        if let Some(win) = open {
            let _ = manage_window_hwnd(win.hwnd, WindowAction::Focus);
        }
        let done = AppCatalog::open_url_in(&exe, url).ok()?;
        self.remember_browser(&exe, open.map_or(0, |w| w.hwnd), site_key_from_url(url));
        Some(done)
    }

    /// Brings the browser forward before a page is closed with a key. A request typed into BUA
    /// Dive's own window would otherwise send the key there. "Aba" may mean a tab of any other
    /// program in front, but a site is always in the browser.
    pub(crate) async fn face_page(&self, request: &str) -> bool {
        let Ok(wins) = self.uia.list_windows().await else { return true };
        let request = request.to_lowercase();
        let any_tab = ["aba", "guia", "tab"].iter().any(|t| request.contains(t));
        match wins.iter().find(|w| w.is_foreground) {
            Some(w) if buadive_uia::is_browser_process(&w.process_name) || any_tab && !buadive_uia::is_self_window(w) => true,
            _ => {
                let Some(browser) = wins.iter().find(|w| buadive_uia::is_browser_process(&w.process_name)) else { return false };
                let _ = manage_window_hwnd(browser.hwnd, WindowAction::Focus);
                tokio::time::sleep(Duration::from_millis(150)).await;
                buadive_cursor::front_app_window() == Some(browser.hwnd)
            }
        }
    }

    /// Selects "Color 1" or "Color 2" in Paint, which is where the next color goes.
    async fn pick_paint_color(&self, snap: &UiSnapshot, window: isize, which: &str) {
        let Some(node) = snap.nodes.iter().find(|n| n.name.starts_with(which)) else { return };
        if !self.uia.invoke(&node.id).await.is_ok_and(|r| r.used_pattern) {
            let (x, y) = node.center();
            let _ = mouse_click(window, x, y, false, false);
        }
        tokio::time::sleep(Duration::from_millis(60)).await;
    }

    fn made(&self) -> std::sync::MutexGuard<'_, crate::made::Ledger> {
        self.made.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// The user's words behind the actions that follow.
    /// Text of the page as the model got it. Empty once something was done to the page.
    pub(crate) fn saw_page(&self, text: &str) {
        *self.page_seen.lock().unwrap_or_else(|e| e.into_inner()) = text.to_owned();
    }

    pub(crate) fn page_seen(&self) -> String {
        self.page_seen.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }

    pub(crate) fn set_request(&self, request: &str) {
        self.made().set_request(request);
        self.drawings().set_request(request);
    }

    /// What was done in the last hours and where, for the prompt.
    pub(crate) fn made_note(&self) -> Option<String> {
        let mut made = self.made();
        made.place(None);
        made.prompt(Instant::now(), window_origin)
    }

    pub(crate) fn drawings(&self) -> std::sync::MutexGuard<'_, crate::drawing::Drawings> {
        self.drawings.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Where the agent's own drawings are in this window, for the prompt.
    pub(crate) fn drawings_note(&self, snap: &UiSnapshot) -> Option<String> {
        let (_, l, t, ..) = foreground_window_rect().filter(|w| w.0 == snap.window.hwnd)?;
        self.drawings().prompt(snap.window.hwnd, (l, t), paint_swatches(snap).is_some(), &look)
    }

    /// Reads the window in front when our own last action moved there after `observed` was
    /// taken. Without this, the next action would pull the old window back to the front.
    /// A window that the user opened alone does not count: typing must not follow it.
    pub(crate) async fn follow_switch(&self, observed: Option<&UiSnapshot>) -> Option<UiSnapshot> {
        let observed = observed?.window.hwnd;
        {
            let mut switching = self.switching.lock().unwrap_or_else(|e| e.into_inner());
            if (*switching)?.elapsed() > SWITCH_WINDOW {
                *switching = None;
                return None;
            }
        }
        let front = front_app_window().filter(|&w| w != observed)?;
        let fresh = self.look().await?;
        if fresh.window.hwnd != front {
            return None;
        }
        *self.switching.lock().unwrap_or_else(|e| e.into_inner()) = None;
        Some(fresh)
    }

    pub fn with_uia_signal(mut self, signal: UiaChangeSignal) -> Self {
        self.uia_signal = Some(signal);
        self
    }

    pub async fn execute(
        &self,
        tool: &str,
        args: &Value,
        last_snap: Option<&UiSnapshot>,
        cfg: &AppConfig,
    ) -> Result<ExecutedAction> {
        self.execute_observed(tool, args, last_snap, cfg, true, None).await
    }

    pub async fn execute_observed(
        &self, tool: &str, args: &Value, last_snap: Option<&UiSnapshot>, cfg: &AppConfig,
        observe_after: bool, cancel_hub: Option<SteeringHub>,
    ) -> Result<ExecutedAction> {
        let started = Instant::now();
        let mut attached_image: Option<ChatImage> = None;
        let mut need_dom_refresh = false;
        let mut settle_ms: u64 = 24;
        let mut refresh_budget = 0;
        let mut watch_may_give_up = false;
        let mut wait_until_change = false;
        let mut dom_watch_spec: Option<DomWatchSpec> = None;
        let mut aborted_by_user = false;
        let summary: String;
        let mut output: String;
        // Subscribe BEFORE dispatch so event-driven DOM waits wake immediately on real WinEvents!
        let mut uia_rev_rx = self.uia_signal.as_ref().map(|s| s.subscribe());

        // After anything that may change the page, what was read of it no longer counts.
        if !matches!(tool, "read_page" | "wait" | "watch_dom" | "done" | "inspect" | "screenshot") { self.saw_page(""); }
        // The next step may want to paste or copy something itself.
        if !matches!(tool, "type_text" | "click" | "done" | "scroll" | "wait") {
            self.own_clipboard().await;
        }
        let window = last_snap.map_or(0, |s| s.window.hwnd);
        // The text on the screen steps aside before the agent works there.
        if let Some(area) = working_area(tool, args, last_snap) {
            buadive_cursor::reply::keep_clear(&[area]);
        }
        let front_before = front_app_window();
        self.made().place(None);
        let mut drawn_area = None;
        let looks_before = (crate::made::makes_something(tool, args) && window != 0).then(|| ScreenPrint::capture(window)).flatten();
        let switch = {
            let on_shell = tool == "click"
                && match (args["x"].as_i64(), args["y"].as_i64()) {
                    (Some(x), Some(y)) => shell_surface_at(x as i32, y as i32),
                    _ => false,
                };
            switch_wait(
                tool, args, on_shell,
                last_snap.is_some_and(|s| s.window.class_name == "Windows.UI.Core.CoreWindow"),
                last_snap.is_some_and(|s| is_web_browser_process(&s.window.process_name)),
            )
        };
        let has_dom_watch_args = matches!(tool, "wait" | "watch_dom")
            && parse_dom_watch_spec(args, last_snap).is_some();
        let wait_until_change_arg = matches!(tool, "wait" | "watch_dom")
            && args
                .get("until_change")
                .and_then(|v| v.as_bool())
                .unwrap_or(false);
        // Optional pre-watch delay on `wait(until_change:true, delay_ms:450)` so an immediately
        // preceding click/move animation (e.g. our own chess piece sliding) finishes settling
        // BEFORE capturing `cv_baseline` — preventing false wakeups before the opponent replies!
        if observe_after && matches!(tool, "wait" | "watch_dom") && !has_dom_watch_args {
            if let Some(delay) = args.get("delay_ms").and_then(|v| v.as_u64()) {
                let clamped = delay.min(1500);
                if clamped > 0 {
                    tokio::time::sleep(Duration::from_millis(clamped)).await;
                }
            }
        }
        // Optional screen-space CV watch crop: explicit `region:[x,y,w,h]` on `wait`, or automatic
        // 8x8 board crop on Chess.com/Lichess so background YouTube PiP videos or ads in the same
        // browser window NEVER trigger false CV wakeups!
        let cv_region = if matches!(tool, "wait" | "watch_dom") && wait_until_change_arg {
            parse_explicit_cv_region(args)
                .or_else(|| last_snap.and_then(chess_board_cv_region))
        } else {
            None
        };
        // Capture a 96x54 luma+edge baseline (~3-5ms) before visual UI actions so the pure-Rust
        // temporal CV watcher can detect exact transition onset & settle immediately after.
        // Skip CV baseline when watching a semantic parsed-DOM predicate (zero false pixel wakeups!)
        // or if GPU readback is slow (>85ms, e.g. 4K OpenGL Blender).
        let cv_baseline = if observe_after
            && !has_dom_watch_args
            && matches!(
                tool,
                "click"
                    | "select"
                    | "toggle"
                    | "expand"
                    | "hotkey"
                    | "scroll"
                    | "open_url"
                    | "switch_tab"
                    | "open_app"
                    | "open_path"
                    | "window_control"
                    | "focus_window"
                    | "wait"
            ) {
            let t0 = Instant::now();
            let frame = capture_cv_region((window != 0).then_some(window), cv_region).ok();
            if t0.elapsed() > Duration::from_millis(85) && tool != "wait" {
                None
            } else {
                frame
            }
        } else {
            None
        };
        let cursor = self.cursor.as_ref().filter(|_| cfg.animate_cursor);
        let cue = |target: Option<(i32, i32)>, label: &str, ripple: bool| -> Result<()> {
            if let Some(c) = cursor {
                let (x, y) = target.unwrap_or_else(|| action_anchor(last_snap));
                anyhow::ensure!(c.glide_to(x, y, cfg.cursor_glide_ms, label, ripple), "Cancelled by user");
            }
            Ok(())
        };
        let focus = || last_snap.and_then(|s| s.nodes.iter()
            .find(|n| n.has_focus && !n.rect.is_empty()).map(UiNode::center));
        // Cues for non-spatial tools also run on the zero-model-turn path.
        // Skip cursor glide on `wait` / `watch_dom` so passive waits add 0ms latency and never
        // stall between `cv_baseline` capture and visual-change polling!
        if cursor.is_some() {
            match tool {
                "open_app" | "open_url" | "switch_tab" | "open_path" | "list_windows" | "list_apps"
                | "list_files" | "read_file" | "memory_search" | "memory_read" | "memory_save"
                | "inspect" | "clear_annotations" => {
                    cue(None, &action_caption(tool, args), false)?;
                }
                "clipboard_read" | "clipboard_write" | "clipboard_copy_files" => {
                    cue(focus(), &action_caption(tool, args), false)?;
                }
                // Capture before showing a new cue, including full-screen and region snippets.
                "screenshot" | "snippet" => {
                    if let Some(c) = cursor { c.hide(); }
                }
                _ => {}
            }
        }
        match tool {
            "open_url" => {
                let url = args.get("url").and_then(|v| v.as_str()).unwrap_or("").trim();
                if url.is_empty() {
                    return Err(anyhow!("open_url requires non-empty 'url'"));
                }
                let incognito = args
                    .get("incognito")
                    .or_else(|| args.get("private"))
                    .and_then(|v| v.as_bool())
                    .unwrap_or(false);
                let prev_title = last_snap.map(|s| s.window.title.clone()).unwrap_or_default();
                let site_key = reusable_tab_query_for_url(url, args).filter(|_| !incognito);
                let searched = site_key.is_some();
                let reused_tab = if !incognito {
                    if let Some(site_key) = site_key {
                        self.try_activate_existing_tab(&site_key, Some(url), false, cancel_hub.as_ref()).await
                    } else {
                        None
                    }
                } else {
                    None
                };

                if let Some((win, tab)) = reused_tab {
                    summary = format!("Switched to {}", short_label(&tab.title, 22));
                    output = format!(
                        "Switched to already-open tab \"{}\" in {} (avoided duplicate tab for {})",
                        tab.title, win.process_name, url
                    );
                    need_dom_refresh = true;
                    settle_ms = 65;
                } else if let Some(done) = self.load_in_open_tab(url, args, last_snap, searched, observe_after, cancel_hub.as_ref()).await {
                    summary = format!("Opening {}", short_label(url, 26));
                    output = done;
                    need_dom_refresh = true;
                    settle_ms = 85;
                } else {
                    summary = if incognito {
                        format!("Opening {} (incognito)", short_label(url, 20))
                    } else {
                        format!("Opening {}", short_label(url, 26))
                    };
                    output = if incognito {
                        AppCatalog::open_url_incognito(url)?
                    } else if let Some(done) = self.open_in_user_browser(url).await {
                        done
                    } else {
                        AppCatalog::open_url(url)?
                    };
                    if observe_after {
                        // Wait briefly until the browser opens/switches to the new window or tab
                        let wait_ms = if incognito { 2200 } else { 1200 };
                        let deadline = Instant::now() + Duration::from_millis(wait_ms);
                        while Instant::now() < deadline {
                            if cancel_hub.as_ref().is_some_and(|h| h.is_cancelled()) {
                                break;
                            }
                            tokio::time::sleep(Duration::from_millis(160)).await;
                            if let Ok(wins) = self.uia.list_windows().await {
                                if let Some(fg) = wins.iter().find(|w| w.is_foreground) {
                                    if !prev_title.is_empty() && fg.title != prev_title {
                                        break;
                                    }
                                }
                            }
                        }
                    }
                    need_dom_refresh = true;
                    settle_ms = 85;
                }
            }

            "switch_tab" => {
                let raw_target = args
                    .get("target")
                    .or_else(|| args.get("query"))
                    .or_else(|| args.get("title"))
                    .or_else(|| args.get("tab"))
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .trim();
                if raw_target.is_empty() {
                    return Err(anyhow!("switch_tab requires 'target' (or 'query')"));
                }
                let target_low = raw_target.to_ascii_lowercase();
                if is_self_target_query(&target_low) {
                    return Err(anyhow!(
                        "Never switch to BUA Dive's own window; target the user's browser tab or app instead"
                    ));
                }
                let fallback_url = args
                    .get("fallback_url")
                    .or_else(|| args.get("url"))
                    .and_then(|v| v.as_str())
                    .map(str::trim)
                    .filter(|s| !s.is_empty());
                let fallback_app = args
                    .get("fallback_app")
                    .or_else(|| args.get("app"))
                    .and_then(|v| v.as_str())
                    .map(str::trim)
                    .filter(|s| !s.is_empty());

                // 1. First check ALL open browser windows for an already-open matching tab!
                if let Some((win, tab)) = self
                    .try_activate_existing_tab(raw_target, fallback_url, true, cancel_hub.as_ref())
                    .await
                {
                    summary = format!("Switched to {}", short_label(&tab.title, 22));
                    output = format!(
                        "Switched to existing browser tab \"{}\" in {}",
                        tab.title, win.process_name
                    );
                    need_dom_refresh = true;
                    settle_ms = 65;
                } else {
                    // 2. Check open non-self desktop windows (e.g. Paint, Blender, File Explorer, T3 Code)
                    let wins = self.uia.list_windows().await.unwrap_or_default();
                    let matched_win = wins.iter().find(|w| {
                        !buadive_uia::is_self_window(w)
                            && (w.title.to_ascii_lowercase().contains(&target_low)
                                || w.process_name.to_ascii_lowercase().contains(&target_low))
                    });
                    if let Some(win) = matched_win {
                        manage_window_hwnd(win.hwnd, WindowAction::Focus)?;
                        self.memory
                            .record_visit(None, &win.title, &win.title, &win.process_name);
                        summary = format!("Focused {}", short_label(&win.title, 22));
                        output = format!("Focused already-open window \"{}\"", win.title);
                        need_dom_refresh = true;
                        settle_ms = 45;
                    } else if let Some(url) = fallback_url {
                        // 3. No open tab/window found -> open fallback URL cleanly and wait for
                        // the browser to take foreground so subsequent Ctrl+V/hotkeys never hit the old app!
                        let prev_title = last_snap.map(|s| s.window.title.clone()).unwrap_or_default();
                        summary = format!("Opening {}", short_label(raw_target, 22));
                        output = format!(
                            "No open '{}' tab found; {}",
                            raw_target,
                            AppCatalog::open_url(url)?
                        );
                        if observe_after {
                            let deadline = Instant::now() + Duration::from_millis(1600);
                            while Instant::now() < deadline {
                                if cancel_hub.as_ref().is_some_and(|h| h.is_cancelled()) {
                                    break;
                                }
                                tokio::time::sleep(Duration::from_millis(140)).await;
                                if let Ok(wins) = self.uia.list_windows().await {
                                    if let Some(fg) = wins.iter().find(|w| w.is_foreground) {
                                        if buadive_uia::is_browser_process(&fg.process_name)
                                            && (prev_title.is_empty() || fg.title != prev_title)
                                        {
                                            break;
                                        }
                                    }
                                }
                            }
                        }
                        need_dom_refresh = true;
                        settle_ms = 100;
                    } else if let Some(app) = fallback_app {
                        // 4. Launch desktop app fallback
                        summary = format!("Opening {}", short_label(app, 22));
                        output = format!(
                            "No open '{}' window found; {}",
                            raw_target,
                            self.apps.launch_app(app, None)?
                        );
                        need_dom_refresh = true;
                        settle_ms = 85;
                    } else {
                        // Return all currently open browser tabs & windows so the LLM can pick immediately!
                        let mut open_tabs = Vec::new();
                        for w in wins.iter().filter(|w| buadive_uia::is_browser_process(&w.process_name)) {
                            if let Ok(tabs) = self.uia.list_browser_tabs(w.hwnd).await {
                                for t in tabs.into_iter().take(12) {
                                    open_tabs.push(format!("\"{}\"", short_label(&t.title, 32)));
                                }
                            }
                        }
                        let open_wins: Vec<String> = wins
                            .iter()
                            .take(8)
                            .map(|w| format!("\"{}\"", short_label(&w.title, 32)))
                            .collect();
                        return Err(anyhow!(
                            "No open tab or window matching '{}'. Open browser tabs: [{}]. Open windows: [{}].",
                            raw_target,
                            open_tabs.join(", "),
                            open_wins.join(", ")
                        ));
                    }
                }
            }

            "open_app" => {
                let app = args.get("app").and_then(|v| v.as_str()).unwrap_or("").trim();
                let extra_args = args.get("args").and_then(|v| v.as_str());
                if app.is_empty() {
                    return Err(anyhow!("open_app requires 'app'"));
                }
                let app_low = app.to_ascii_lowercase();
                if is_self_target_query(&app_low) {
                    return Err(anyhow!(
                        "BUA Dive is already running as the overlay agent — never launch or focus BUA Dive's own window; target the user's app or browser instead"
                    ));
                }
                // "Abra uma nova janela": then none of the open ones counts.
                let another = args.get("new").and_then(|v| v.as_bool()).unwrap_or(false);
                let reuse_existing = extra_args.is_none() && !another;
                let browser = browser_exe(&app_low).filter(|_| reuse_existing);
                let existing_win = if let Some(exe) = browser {
                    // By its program, since a page title can also contain "Brave".
                    self.uia.list_windows().await.ok()
                        .and_then(|wins| wins.into_iter().find(|w| !w.title.is_empty() && w.process_name.eq_ignore_ascii_case(exe)))
                } else if reuse_existing {
                    self.uia.list_windows().await.ok().and_then(|wins| {
                        wins.into_iter().find(|w| !buadive_uia::is_self_window(w) && is_window_of(&app_low, &w.title, &w.process_name))
                    })
                } else {
                    None
                };
                if let Some(exe) = browser {
                    self.remember_browser(exe, existing_win.as_ref().map_or(0, |w| w.hwnd), None);
                }
                // "Open Discord" often means the tab that is already open in the browser.
                let web = web_version(&app_low).filter(|_| reuse_existing);
                let installed = web.is_some()
                    && self.apps.search(Some(app), 3).iter().any(|a| a.name.to_ascii_lowercase().contains(&app_low));
                let open_tab = if web.is_some() && existing_win.is_none() {
                    self.try_activate_existing_tab(&app_low, web, !installed, cancel_hub.as_ref()).await
                } else {
                    None
                };
                if let Some(existing) = existing_win {
                    let _ = manage_window_hwnd(existing.hwnd, WindowAction::Focus);
                    summary = format!("Focused {}", short_label(&existing.title, 22));
                    output = format!(
                        "Focused already-open '{}' ({})",
                        existing.title, existing.process_name
                    );
                } else if let Some((win, tab)) = open_tab {
                    summary = format!("Switched to {}", short_label(&tab.title, 22));
                    output = format!("'{app}' was already open in the tab \"{}\" of {}", tab.title, win.process_name);
                } else if let Some(url) = web.filter(|_| !installed) {
                    summary = format!("Opening {}", short_label(app, 22));
                    output = format!("'{app}' is not installed. {}", AppCatalog::open_url(url)?);
                } else {
                    summary = format!("Opening {}", short_label(app, 22));
                    output = self.apps.launch_app(app, extra_args)?;
                    if observe_after {
                        let wait_budget_ms = if is_slow_launch_app(&app_low) { 4500 } else { 1500 };
                        let settle_after_ms = if is_slow_launch_app(&app_low) { 500 } else { 260 };
                        let deadline = Instant::now() + Duration::from_millis(wait_budget_ms);
                        while Instant::now() < deadline {
                            if cancel_hub.as_ref().is_some_and(|h| h.is_cancelled()) {
                                break;
                            }
                            tokio::time::sleep(Duration::from_millis(180)).await;
                            if let Ok(wins) = self.uia.list_windows().await {
                                if let Some(launched) = wins.into_iter().find(|w| {
                                    !w.title.is_empty()
                                        && (w.title.to_ascii_lowercase().contains(&app_low)
                                            || w.process_name.to_ascii_lowercase().contains(&app_low))
                                }) {
                                    let _ = manage_window_hwnd(launched.hwnd, WindowAction::Focus);
                                    tokio::time::sleep(Duration::from_millis(settle_after_ms)).await;
                                    break;
                                }
                            }
                        }
                    }
                }
                need_dom_refresh = true;
                settle_ms = 85;
            }

            "list_apps" => {
                let query = args.get("query").and_then(|v| v.as_str());
                let list = self.apps.search(query, 24);
                summary = format!("Listed {} installed apps", list.len());
                if list.is_empty() {
                    output = "No matching installed apps found.".into();
                } else {
                    output = list
                        .into_iter()
                        .map(|a| format!("- {} ({})", a.name, a.source))
                        .collect::<Vec<_>>()
                        .join("\n");
                }
            }

            "open_path" => {
                let path = args.get("path").and_then(|v| v.as_str()).unwrap_or("");
                summary = format!("Opening {}", short_label(path, 22));
                output = AppCatalog::open_path(path)?;
                need_dom_refresh = true;
                settle_ms = 85;
            }

            "list_files" => {
                let path = args.get("path").and_then(|v| v.as_str());
                let query = args.get("query").and_then(|v| v.as_str());
                let sort_newest = args
                    .get("sort")
                    .and_then(|v| v.as_str())
                    .map(|s| {
                        let l = s.to_ascii_lowercase();
                        l == "newest" || l == "recent" || l == "modified"
                    })
                    .unwrap_or_else(|| {
                        path.is_some_and(|p| p.trim().eq_ignore_ascii_case("downloads"))
                    });
                let (root, entries) = AppCatalog::list_files_sorted(path, query, 30, sort_newest)?;
                summary = format!("Listed {} items in {}", entries.len(), root.display());
                if entries.is_empty() {
                    output = format!("No matching files in {}", root.display());
                } else {
                    let lines: Vec<String> = entries
                        .into_iter()
                        .map(|e| {
                            if e.is_dir {
                                format!("[DIR] {} ({})", e.name, e.path)
                            } else {
                                format!("[FILE {}B] {} ({})", e.size_bytes, e.name, e.path)
                            }
                        })
                        .collect();
                    output = format!(
                        "Dir: {}{}\n{}",
                        root.display(),
                        if sort_newest { " (newest first)" } else { "" },
                        lines.join("\n")
                    );
                }
            }

            "read_page" => {
                let _busy = (cfg.reply_bubble && cfg.reply_thoughts).then(|| Busy::show("Lendo a página", Duration::from_millis(250)));
                let hwnd = front_app_window().unwrap_or(window);
                let title = window_title(hwnd);
                let texts = self.page_text_of(hwnd, &title).await?;
                let about = args["about"].as_str().unwrap_or("");
                summary = "Reading the page".into();
                output = format!("Text of \"{title}\", the parts about \"{}\":\n{}", short_label(about, 80), crate::read::relevant(&texts, about, &title, crate::read::ASKED));
                self.saw_page(&output);
            }

            "scroll_to" => {
                let what = args["text"].as_str().or_else(|| args["about"].as_str()).unwrap_or("").trim();
                if what.is_empty() { return Err(anyhow!("scroll_to needs 'text'")); }
                let _busy = (cfg.reply_bubble && cfg.reply_thoughts).then(|| Busy::show("Procurando na página", Duration::from_millis(250)));
                let hwnd = front_app_window().unwrap_or(window);
                let title = window_title(hwnd);
                let mut texts = self.page_text_of(hwnd, &title).await?;
                // Comments and endless lists are there only once somebody comes near them.
                let mut place = crate::read::place(&texts, what);
                let begun = Instant::now();
                while place.is_none() && begun.elapsed() < Duration::from_secs(9) && !cancel_hub.as_ref().is_some_and(|h| h.is_cancelled()) {
                    let Some(last) = texts.last().cloned() else { break };
                    let nth = texts.iter().filter(|t| **t == last).count() - 1;
                    if self.uia.page_jump(hwnd, &last, nth).await.is_err() { break; }
                    let before = texts.len();
                    for _ in 0..6 {
                        tokio::time::sleep(Duration::from_millis(140)).await;
                        texts = self.uia.page_text(hwnd).await.unwrap_or(texts);
                        if texts.len() > before { break; }
                    }
                    place = crate::read::place(&texts, what);
                    if texts.len() <= before { break; }
                }
                let at = place.ok_or_else(|| anyhow!("the page \"{title}\" has nothing about \"{what}\" in its text. Look at it with read_page, it may use other words"))?;
                let nth = texts[..at].iter().filter(|t| **t == texts[at]).count();
                let place = self.uia.page_jump(hwnd, &texts[at], nth).await?;
                // A thin frame for a moment, as a page full of text looks alike everywhere.
                if place.width() > 0 && place.height() > 0 {
                    let _ = show_screen_annotations(vec![AnnotationItem::Box {
                        x: place.left - 6, y: place.top - 4, width: place.width() + 12, height: place.height() + 8, color: None, label: None, fill_alpha: Some(28),
                    }], 2500, false);
                }
                summary = format!("At \"{}\"", short_label(&texts[at], 26));
                let after: String = texts[at..].iter().take(12).flat_map(|t| [t.as_str(), " "]).collect::<String>().chars().take(700).collect();
                output = format!("The page shows this passage now: {after}");
                need_dom_refresh = true;
                settle_ms = 40;
            }

            "read_file" => {
                let path = args.get("path").and_then(|v| v.as_str()).unwrap_or("");
                let max_chars = args.get("max_chars").and_then(|v| v.as_u64()).unwrap_or(1500) as usize;
                summary = format!("Reading {}", short_label(path, 22));
                output = AppCatalog::read_file_preview(path, max_chars)?;
            }

            "list_windows" => {
                let wins = self.uia.list_windows().await?;
                summary = format!("Listed {} windows", wins.len());
                output = wins
                    .into_iter()
                    .take(20)
                    .map(|w| {
                        let flag = if w.is_foreground { "*FG* " } else if w.is_minimized { "[min] " } else { "" };
                        format!("{}\"{}\" ({})", flag, w.title, w.process_name)
                    })
                    .collect::<Vec<_>>()
                    .join("\n");
            }

            "window_control" | "focus_window" => {
                let action_str = args
                    .get("action")
                    .and_then(|v| v.as_str())
                    .unwrap_or("focus");
                let title_q = args
                    .get("title")
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .trim()
                    .to_ascii_lowercase();
                let is_minimize_or_close = matches!(
                    action_str.to_ascii_lowercase().as_str(),
                    "minimize" | "close"
                );
                if is_self_target_query(&title_q) && !is_minimize_or_close {
                    return Err(anyhow!(
                        "Cannot focus/open BUA Dive's own window — focus the user's browser or target app instead"
                    ));
                }
                let is_generic_browser = matches!(
                    title_q.as_str(),
                    "browser" | "my browser" | "the browser" | "web browser"
                );
                let wins = self.uia.list_windows().await?;
                let target_opt = if title_q.is_empty() {
                    wins.into_iter().find(|w| w.is_foreground).or_else(|| {
                        // Allow minimizing/closing if BUA Dive's companion window happens to be foreground
                        // and the user explicitly said "minimize this app" with empty title.
                        is_minimize_or_close
                            .then(|| last_snap.map(|s| s.window.clone()))
                            .flatten()
                            .filter(|w| w.hwnd != 0)
                    })
                } else if is_generic_browser {
                    wins.into_iter().find(|w| is_web_browser_process(&w.process_name))
                } else {
                    wins.into_iter().find(|w| {
                        !buadive_uia::is_self_window(w)
                            && (w.title.to_ascii_lowercase().contains(&title_q)
                                || w.process_name.to_ascii_lowercase().contains(&title_q))
                    })
                };

                if target_opt.is_none() && is_generic_browser && action_str.eq_ignore_ascii_case("focus") {
                    summary = "Opening default browser".into();
                    output = AppCatalog::open_url("https://www.google.com/")?;
                    need_dom_refresh = true;
                    settle_ms = 120;
                } else {
                    let target = target_opt
                        .ok_or_else(|| anyhow!("no open window matching '{}'", title_q))?;
                    let action = match action_str.to_ascii_lowercase().as_str() {
                        "minimize" => WindowAction::Minimize,
                        "maximize" => WindowAction::Maximize,
                        "restore" => WindowAction::Restore,
                        "close" => WindowAction::Close,
                        _ => WindowAction::Focus,
                    };
                    cue((!target.is_minimized && !target.rect.is_empty()).then(|| target.rect.center()),
                        action_label(tool), false)?;
                    manage_window_hwnd(target.hwnd, action)?;
                    if matches!(action, WindowAction::Focus) && buadive_uia::is_browser_process(&target.process_name) {
                        self.remember_browser(&target.process_name, target.hwnd, None);
                    }
                    summary = format!("{} \"{}\"", action_str, short_label(&target.title, 20));
                    output = format!("Window action '{}' applied to \"{}\"", action_str, target.title);
                    need_dom_refresh = true;
                    settle_ms = 24;
                }
            }

            "click" => {
                let id = args.get("id").and_then(|v| v.as_str());
                let name = args.get("name").and_then(|v| v.as_str());
                let double = args.get("double").and_then(|v| v.as_bool()).unwrap_or(false);
                let right = args.get("right").and_then(|v| v.as_bool()).unwrap_or(false);
                let explicit_xy = match (
                    args.get("x").and_then(|v| v.as_i64()),
                    args.get("y").and_then(|v| v.as_i64()),
                ) {
                    (Some(x), Some(y)) => Some((x.try_into()?, y.try_into()?)),
                    _ => None,
                };

                let matched_node: Option<&UiNode> = last_snap.and_then(|s| s.find_node(id, name));
                // Colors of Paint have no name on the screen, so "White" becomes its place.
                let paint = last_snap.filter(|s| s.window.process_name.eq_ignore_ascii_case("mspaint.exe"));
                // "Red" is also the beginning of "Redo".
                let is_color = paint.is_some() && name.is_some_and(|n| crate::drawing::swatch_name(n).is_some());
                let matched_node = matched_node.filter(|n| !is_color || name.is_some_and(|name| n.name.eq_ignore_ascii_case(name.trim())));
                let explicit_xy = explicit_xy.or_else(|| {
                    let color = crate::drawing::swatch_name(name.filter(|_| matched_node.is_none())?)?;
                    paint_swatches(paint?)?.into_iter().find(|(n, _)| *n == color).map(|(_, at)| at)
                });
                if let Some(snap) = paint {
                    if let Some(node) = matched_node {
                        self.second_color.store(node.name.starts_with("Color 2"), std::sync::atomic::Ordering::SeqCst);
                    } else if explicit_xy.is_some_and(|at| paint_swatches(snap).is_some_and(|all| all.iter().any(|(_, s)| (s.0 - at.0).abs() <= 9 && (s.1 - at.1).abs() <= 9))) {
                        // A color goes to the one selected last. Pencil and bucket use the first.
                        if !self.second_color.swap(false, std::sync::atomic::Ordering::SeqCst) {
                            self.pick_paint_color(snap, window, "Color 1").await;
                        }
                    }
                }
                let target_label = matched_node
                    .map(|n| if !n.name.is_empty() { n.name.clone() } else { n.id.clone() })
                    .or_else(|| name.map(|s| s.to_string()))
                    .or_else(|| id.map(|s| s.to_string()))
                    .unwrap_or_else(|| {
                        explicit_xy
                            .map(|(x, y)| format!("({},{})", x, y))
                            .unwrap_or_else(|| "target".into())
                    });
                summary = format!("Clicking \"{}\"", short_label(&target_label, 20));

                // Chromium/Dia web apps (WhatsApp Web, Slack, Discord, Gmail) expose stub
                // LegacyIAccessible.DoDefaultAction on `item`/`group`/`text`/`custom` rows
                // that report S_OK without firing React onClick — use hardware mouse_click!
                let in_browser = last_snap.is_some_and(|s| is_chromium_or_browser(&s.window.process_name));
                let is_plain = |node: &UiNode| matches!(node.role.as_str(), "btn" | "link" | "tab" | "menu" | "chk" | "rad");
                // Menu buttons of pages often open only for a real mouse.
                let by_mouse = |node: &UiNode| double || right
                    || in_browser && (!is_plain(node) || node.actions.contains(&UiAction::Expand) && !cfg.pointer_independent_mode);
                // The list may be a few seconds old: ask where the element is now.
                let aimed = match matched_node {
                    Some(node) => {
                        let inside = last_snap.map(|s| aim::inside(node, &s.nodes)).unwrap_or_default();
                        let presses_itself = !by_mouse(node) && is_plain(node) && node.actions.contains(&UiAction::Invoke);
                        let aim = if presses_itself && inside.is_empty() { self.still_free(node).await } else { self.uia.aim_for(node, inside, !presses_itself).await };
                        Some(aim.unwrap_or(Aim::Unknown))
                    }
                    None => None,
                };
                if let (Some(Aim::Gone), Some(node)) = (&aimed, matched_node) {
                    return Err(anyhow!("\"{}\" is not on the screen any more, so nothing was clicked", node.name));
                }
                let point = match &aimed {
                    Some(Aim::Ready { point, .. }) => Some(*point),
                    _ => matched_node.map(|n| n.center()),
                };
                let coords = point.or(explicit_xy);
                if let Some((cx, cy)) = coords {
                    if cfg.animate_cursor {
                        if let Some(ref animator) = self.cursor {
                            let glide_ms = if observe_after {
                                cfg.cursor_glide_ms
                            } else {
                                cfg.cursor_glide_ms.min(55)
                            };
                            let ok = animator.glide_to(cx, cy, glide_ms, &summary, true);
                            if !ok {
                                aborted_by_user = true;
                            }
                        }
                    }
                }

                if aborted_by_user {
                    output = "Aborted by user override.".into();
                } else if let Some(node) = matched_node {
                    let (plain, prefer_hw_click) = (is_plain(node), by_mouse(node));
                    let (id, over) = match &aimed {
                        Some(Aim::Ready { id, .. }) => (Some(id.as_str()), None),
                        Some(Aim::Covered { id, by }) => (Some(id.as_str()), Some(by.as_str())),
                        // Not in the latest snapshot: its number would reach something else.
                        _ => (None, None),
                    };
                    // Under something else, only the program itself can still reach it.
                    let by_program = !prefer_hw_click || over.is_some() && plain && !right && !double;
                    let invoked = match id.filter(|_| by_program) {
                        Some(id) => self.uia.invoke(id).await.ok().filter(|res| res.used_pattern),
                        None => None,
                    };
                    if let Some(res) = invoked {
                        let behind = over.map(|by| format!(", which was behind {by}")).unwrap_or_default();
                        output = format!("{} (\"{}\"{behind})", res.message, node.name);
                    } else if let Some(by) = over {
                        return Err(anyhow!("\"{}\" is covered by {by}, so nothing was clicked. Close or scroll that first.", node.name));
                    } else {
                        ensure_foreground_pointer_allowed(cfg.pointer_independent_mode, "pointer click")?;
                        let (cx, cy) = point.unwrap_or_else(|| node.center());
                        mouse_click(window, cx, cy, right, double)?;
                        output = format!("Sent click to \"{}\" at ({},{})", node.name, cx, cy);
                    }
                } else if let Some((mut cx, mut cy)) = explicit_xy {
                    ensure_foreground_pointer_allowed(cfg.pointer_independent_mode, "coordinate click")?;
                    // A place chosen on a picture: tell what is there, and if it is just beside
                    // a small button, take the button.
                    let mut on = String::new();
                    if let Some(snap) = last_snap.filter(|s| is_chromium_or_browser(&s.window.process_name)) {
                        if let Ok(Some((role, name))) = self.uia.control_at(cx, cy).await {
                            on = format!(", on {role} \"{name}\"");
                        } else if let Some(node) = aim::near(&snap.nodes, cx, cy, NEAR_MISS) {
                            if let Ok(Aim::Ready { point, .. }) = self.uia.aim(node, aim::inside(node, &snap.nodes)).await {
                                (cx, cy) = point;
                                on = format!(", moved onto {} \"{}\" just beside it", node.role, node.name);
                            }
                        }
                    }
                    mouse_click(window, cx, cy, right, double)?;
                    output = format!("Sent click to ({},{}){on}", cx, cy);
                } else {
                    return Err(anyhow!(
                        "click target not found (id={:?}, name={:?}); check latest UIA IDs or pass (x,y)",
                        id,
                        name
                    ));
                }
                need_dom_refresh = !aborted_by_user;
                settle_ms = 24;
            }

            "type_text" => {
                let text = args.get("text").and_then(|v| v.as_str()).unwrap_or("");
                let id = args.get("id").and_then(|v| v.as_str());
                let name = args.get("name").and_then(|v| v.as_str());
                let clear = args.get("clear").and_then(|v| v.as_bool()).unwrap_or(false);
                let press_enter = args.get("press_enter").and_then(|v| v.as_bool()).unwrap_or(false);

                summary = format!("Typing \"{}\"", short_label(text, 18));
                // The label beside a field has the same name, and it comes first.
                let is_field = |n: &&UiNode| matches!(n.role.as_str(), "edit" | "combo" | "doc");
                let called = |n: &&UiNode| name.is_some_and(|name| n.name.trim().eq_ignore_ascii_case(name.trim()));
                let matched_node = last_snap.and_then(|s| s.nodes.iter().find(|n| id.is_none() && is_field(n) && called(n)).or_else(|| s.find_node(id, name)));

                let mut value_set = false;
                if let Some(node) = matched_node {
                    let (cx, cy) = node.center();
                    if cfg.animate_cursor {
                        if let Some(ref animator) = self.cursor {
                            let ok = animator.glide_to(cx, cy, cfg.cursor_glide_ms, "Typing", false);
                            if !ok {
                                aborted_by_user = true;
                            }
                        }
                    }
                    if !aborted_by_user {
                        if clear && node.role == "edit" && !press_enter {
                            value_set = self.uia.set_value(&node.id, text).await?.used_pattern;
                        }
                        if !value_set {
                            if window != 0 {
                                let _ = focus_window_by_hwnd(window);
                            }
                            let _ = self.uia.focus(&node.id).await;
                            // Also dispatch an independent (zero-physical-mouse) click so Chromium/WhatsApp
                            // Lexical contenteditable boxes activate their caret cleanly!
                            let _ = mouse_click(window, cx, cy, false, false);
                            tokio::time::sleep(Duration::from_millis(25)).await;
                        }
                    }
                } else if id.is_some() || name.is_some() {
                    return Err(anyhow!("Typing target missing from the observed window"));
                } else {
                    if window != 0 {
                        let _ = focus_window_by_hwnd(window);
                    }
                    cue(focus(), "Typing", false)?;
                }

                if aborted_by_user {
                    output = "Aborted by user override.".into();
                } else {
                    if clear && !value_set {
                        send_hotkey("ctrl+a")?;
                        if text.is_empty() { send_hotkey("backspace")?; }
                    }
                    if !value_set && !text.is_empty() {
                        // A cell takes a text of several lines apart.
                        let in_cell = matched_node.or_else(|| last_snap?.nodes.iter().find(|n| n.has_focus)).is_some_and(|n| matches!(n.role.as_str(), "item" | "cell"));
                        // A console asks before it takes several lines, and runs them one by one.
                        let console = last_snap.is_some_and(|s| ["windowsterminal", "cmd", "powershell", "pwsh", "conhost", "mintty"].iter().any(|p| s.window.process_name.to_ascii_lowercase().starts_with(p)));
                        let at_once = text.chars().count() >= AT_ONCE && !console && !in_cell;
                        if !at_once || !self.type_at_once(window, text).await {
                            type_unicode_text(text)?;
                        }
                    }
                    if press_enter {
                        send_hotkey("enter")?;
                    }
                    output = format!(
                        "Typed {} chars{}",
                        text.chars().count(),
                        if press_enter { " + Enter" } else { "" }
                    );
                }
                need_dom_refresh = !aborted_by_user;
                settle_ms = if press_enter { 50 } else { 16 };
            }

            "toggle" => {
                let id = args.get("id").and_then(|v| v.as_str());
                let name = args.get("name").and_then(|v| v.as_str());
                let node = last_snap
                    .and_then(|s| s.find_node(id, name))
                    .ok_or_else(|| anyhow!("toggle target not found"))?;
                summary = format!("Toggling \"{}\"", short_label(&node.name, 20));
                if cfg.animate_cursor {
                    if let Some(ref animator) = self.cursor {
                        let (cx, cy) = node.center();
                        if !animator.glide_to(cx, cy, cfg.cursor_glide_ms, &summary, true) {
                            aborted_by_user = true;
                        }
                    }
                }
                if aborted_by_user {
                    output = "Aborted by user override.".into();
                } else {
                    match self.uia.toggle(&node.id).await {
                        Ok(res) if res.used_pattern => output = res.message,
                        _ => {
                            let (cx, cy) = node.center();
                            mouse_click(window, cx, cy, false, false)?;
                            output = format!("Clicked to toggle \"{}\"", node.name);
                        }
                    }
                }
                need_dom_refresh = !aborted_by_user;
                settle_ms = 24;
            }

            "select" => {
                let id = args.get("id").and_then(|v| v.as_str());
                let name = args.get("name").and_then(|v| v.as_str());
                let node = last_snap
                    .and_then(|s| s.find_node(id, name))
                    .ok_or_else(|| anyhow!("select target not found"))?;
                summary = format!("Selecting \"{}\"", short_label(&node.name, 20));
                cue(Some(node.center()), &summary, true)?;
                match self.uia.select(&node.id).await {
                    Ok(res) if res.used_pattern => output = res.message,
                    _ => {
                        let (cx, cy) = node.center();
                        mouse_click(window, cx, cy, false, false)?;
                        output = format!("Clicked to select \"{}\"", node.name);
                    }
                }
                need_dom_refresh = true;
                settle_ms = 24;
            }

            "expand" => {
                let id = args.get("id").and_then(|v| v.as_str());
                let name = args.get("name").and_then(|v| v.as_str());
                let expand = args.get("expand").and_then(|v| v.as_bool()).unwrap_or(true);
                let node = last_snap
                    .and_then(|s| s.find_node(id, name))
                    .ok_or_else(|| anyhow!("expand target not found"))?;
                summary = format!("{} \"{}\"", if expand { "Expanding" } else { "Collapsing" }, short_label(&node.name, 18));
                cue(Some(node.center()), &summary, true)?;
                match self.uia.expand(&node.id, expand).await {
                    Ok(res) if res.used_pattern => output = res.message,
                    _ => {
                        let (cx, cy) = node.center();
                        mouse_click(window, cx, cy, false, false)?;
                        output = format!("Clicked to toggle expand \"{}\"", node.name);
                    }
                }
                need_dom_refresh = true;
                settle_ms = 24;
            }

            "hotkey" | "escape" | "press" | "press_key" | "keypress" | "key" => {
                // "Desfaz", said by the user: what undoes the last thing that was done here.
                let undoes = (args["undo"] == true).then(|| {
                    let browser = last_snap.is_some_and(|s| buadive_uia::is_browser_process(&s.window.process_name));
                    self.made().undo_keys(browser, Instant::now())
                }).flatten();
                let keys_owned = if let Some(keys) = undoes {
                    keys.to_string()
                } else if tool == "escape" {
                    "escape".to_string()
                } else {
                    extract_hotkey_string(args)
                };
                let keys = keys_owned.as_str();
                let explicit_hover = match (
                    args.get("x").and_then(|v| v.as_i64()),
                    args.get("y").and_then(|v| v.as_i64()),
                ) {
                    (Some(x), Some(y)) => Some((x.try_into()?, y.try_into()?)),
                    _ => None,
                };
                // Hover-routed apps (Blender GHOST 3D viewport, Krita, Excalidraw, Figma, etc.)
                // route shortcuts to whichever panel the pointer is hovering over — automatically
                // hover the active viewport center inside BatchCursorScope if no explicit (x,y) was given.
                let hover_xy = explicit_hover.or_else(|| {
                    last_snap.and_then(|snap| viewport_hover_point(snap))
                });
                // An open menu takes the keys instead of the canvas.
                if keys.eq_ignore_ascii_case("ctrl+a") && last_snap.is_some_and(|s| s.window.process_name.eq_ignore_ascii_case("mspaint.exe")
                    && s.nodes.iter().any(|n| n.state.as_deref().is_some_and(|st| st.contains("expanded"))))
                {
                    send_hotkey("escape")?;
                    tokio::time::sleep(Duration::from_millis(60)).await;
                }
                // Deleting everything leaves the second color behind. Brown once stood for "blank".
                if keys.eq_ignore_ascii_case("ctrl+a") {
                    if let Some((snap, white)) = last_snap.filter(|s| s.window.process_name.eq_ignore_ascii_case("mspaint.exe"))
                        .and_then(|s| Some((s, paint_swatches(s)?.into_iter().find(|(n, _)| *n == "White")?.1)))
                    {
                        self.pick_paint_color(snap, window, "Color 2").await;
                        mouse_click(window, white.0, white.1, false, false)?;
                        tokio::time::sleep(Duration::from_millis(60)).await;
                        self.pick_paint_color(snap, window, "Color 1").await;
                        if window != 0 { let _ = focus_window_by_hwnd(window); }
                    }
                }
                // After a button of Paint's ribbon was used, the ribbon keeps the keyboard. Ctrl+A and
                // Delete then did nothing, and the agent still said that it had erased everything.
                if let Some(snap) = last_snap.filter(|s| s.window.process_name.eq_ignore_ascii_case("mspaint.exe") && s.nodes.iter().any(|n| n.name.starts_with("Color 1"))) {
                    if !matches!(keys.to_ascii_lowercase().as_str(), "escape" | "esc" | "enter" | "tab") && !keys.to_ascii_lowercase().starts_with("alt") {
                        let canvas = snap.nodes.iter().find(|n| n.name.starts_with("Using ") && n.name.ends_with(" on Canvas"));
                        let focused = match canvas {
                            Some(node) => self.uia.focus(&node.id).await.is_ok_and(|r| r.used_pattern),
                            None => false,
                        };
                        if !focused {
                            // Alt twice leaves the ribbon as well.
                            send_hotkey("alt")?;
                            tokio::time::sleep(Duration::from_millis(80)).await;
                            send_hotkey("alt")?;
                        }
                        tokio::time::sleep(Duration::from_millis(80)).await;
                    }
                }
                summary = format!("Pressing {}", keys);
                cue(hover_xy.or_else(focus), &summary, false)?;
                if window != 0 {
                    let _ = focus_window_by_hwnd(window);
                }
                if let Some((hx, hy)) = hover_xy {
                    let _scope = BatchCursorScope::enter();
                    let _ = hover_point(window, hx, hy);
                    send_hotkey(keys)?;
                } else {
                    // Only volume keys and reopening tabs repeat. Repeating Enter or another shortcut could do harm.
                    let times = args.get("times").and_then(|v| v.as_u64()).unwrap_or(1).clamp(1, 10);
                    let reopens = keys.eq_ignore_ascii_case("ctrl+shift+t");
                    // "J" and "L" go back and forth ten seconds in a video.
                    let skips = matches!(keys, "j" | "l");
                    for i in 0..if keys.starts_with("volume_") || reopens || skips { times } else { 1 } {
                        if i > 0 {
                            tokio::time::sleep(Duration::from_millis(if reopens { 120 } else { 12 })).await;
                        }
                        send_hotkey(keys)?;
                    }
                }
                if last_snap.is_some_and(is_3d_viewport_app) {
                    let kl = keys.trim().to_ascii_lowercase();
                    let extra_ms = match kl.as_str() {
                        "ctrl+pageup" | "ctrl+pagedown" | "alt+p" => 240,
                        "alt+n" | "z" | "escape" | "esc" => 120,
                        _ => 0,
                    };
                    if extra_ms > 0 {
                        tokio::time::sleep(Duration::from_millis(extra_ms)).await;
                    }
                }
                output = format!("Sent hotkey '{}'", keys);
                need_dom_refresh = true;
                settle_ms = 24;
            }

            "scroll" => {
                let dir = args
                    .get("direction")
                    .and_then(|v| v.as_str())
                    .unwrap_or("down");
                let amount = args.get("amount").and_then(|v| v.as_i64()).unwrap_or(6) as i32;
                let id = args.get("id").and_then(|v| v.as_str());
                summary = format!("Scrolling {}", dir);
                if let Some(snap) = last_snap {
                    let point = if id.is_some() {
                        snap.find_node(id, None)
                            .ok_or_else(|| anyhow!("Scroll target missing"))?
                            .center()
                    } else {
                        snap.window.rect.center()
                    };
                    cue(Some(point), &summary, false)?;
                    // Chromium/Electron UIA ScrollPattern frequently reports success without moving
                    // web scrollers (e.g. LinkedIn/YouTube/Dia). Use hardware SendInput wheel at target
                    // directly for browser/Electron hosts, and UIA ScrollPattern for native Win32 lists.
                    let use_hw_wheel =
                        id.is_none() || is_chromium_or_browser(&snap.window.process_name);
                    if !use_hw_wheel {
                        if let Some(elem_id) = id {
                            match self.uia.scroll(elem_id, dir).await {
                                Ok(res) if res.used_pattern => output = res.message,
                                _ => {
                                    mouse_scroll(window, point, dir, amount)?;
                                    output = format!("Sent scroll {} x{}", dir, amount);
                                }
                            }
                        } else {
                            mouse_scroll(window, point, dir, amount)?;
                            output = format!("Sent scroll {} x{}", dir, amount);
                        }
                    } else {
                        mouse_scroll(window, point, dir, amount)?;
                        output = format!("Sent scroll {} x{}", dir, amount);
                    }
                } else if id.is_none() {
                    let (fg_hwnd, l, t, r, b) = foreground_window_rect()
                        .ok_or_else(|| anyhow!("Scroll requires an active foreground window"))?;
                    let center = ((l + r) / 2, (t + b) / 2);
                    cue(Some(center), &summary, false)?;
                    mouse_scroll(fg_hwnd, center, dir, amount)?;
                    output = format!("Sent scroll {} x{}", dir, amount);
                } else {
                    return Err(anyhow!("Scroll by element id requires an observed window"));
                }
                need_dom_refresh = true;
                settle_ms = 24;
            }

            "drag" => {
                ensure_foreground_pointer_allowed(cfg.pointer_independent_mode, "drag")?;
                let req = parse_drag_request(args, last_snap)?;
                let mod_prefix = req
                    .modifiers
                    .as_deref()
                    .filter(|m| !m.is_empty())
                    .map(|m| format!("{m}+"))
                    .unwrap_or_default();
                summary = if req.button != MouseButton::Left || !mod_prefix.is_empty() {
                    format!(
                        "{}{} drag ({},{})->({},{})",
                        mod_prefix,
                        req.button.label(),
                        req.fx,
                        req.fy,
                        req.tx,
                        req.ty
                    )
                } else {
                    format!("Dragging ({},{})->({},{})", req.fx, req.fy, req.tx, req.ty)
                };
                let opts = DragOptions {
                    button: Some(req.button),
                    modifiers: req.modifiers.as_deref(),
                    hold_ms: req.hold_ms,
                    step_ms: req.step_ms,
                    steps: req.steps,
                    duration_ms: args.get("duration_ms").and_then(|v| v.as_u64()),
                    easing: args
                        .get("easing")
                        .and_then(|v| v.as_str())
                        .map(EaseCurve::from_str_loose)
                        .unwrap_or_default(),
                    relative: req.relative,
                };
                cue(Some((req.fx, req.fy)), &format!("{} drag", req.button.label()), false)?;
                let res = mouse_drag_cancellable(window, req.fx, req.fy, req.tx, req.ty, &opts, cursor, || {
                    cancel_hub.as_ref().is_some_and(|h| h.is_cancelled())
                });
                if res.is_err() {
                    let _ = emergency_release_all_inputs();
                }
                res?;
                output = summary.clone();
                need_dom_refresh = true;
                settle_ms = if req.is_3d { 48 } else { 24 };
            }

            "hold_key" => {
                let key = args
                    .get("key")
                    .or_else(|| args.get("keys"))
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .trim();
                if key.is_empty() {
                    return Err(anyhow!("hold_key requires non-empty 'key'"));
                }
                let duration_ms = args
                    .get("duration_ms")
                    .and_then(|v| v.as_u64())
                    .unwrap_or(300)
                    .clamp(20, 5000);
                summary = format!("Holding '{}' ({}ms)", key, duration_ms);
                let res = hold_key(window, key, duration_ms, || {
                    cancel_hub.as_ref().is_some_and(|h| h.is_cancelled())
                });
                if res.is_err() {
                    let _ = emergency_release_all_inputs();
                }
                let held_ms = res?;
                output = format!("Held '{}' for {}ms and released cleanly.", key, held_ms);
                need_dom_refresh = true;
                settle_ms = 20;
            }

            "relative_move" => {
                ensure_foreground_pointer_allowed(cfg.pointer_independent_mode, "relative_move")?;
                let dx = args.get("dx").and_then(|v| v.as_i64()).unwrap_or(0) as i32;
                let dy = args.get("dy").and_then(|v| v.as_i64()).unwrap_or(0) as i32;
                let duration_ms = args
                    .get("duration_ms")
                    .and_then(|v| v.as_u64())
                    .unwrap_or(160)
                    .clamp(16, 4000);
                let easing = args
                    .get("easing")
                    .and_then(|v| v.as_str())
                    .map(EaseCurve::from_str_loose)
                    .unwrap_or(EaseCurve::EaseInOut);
                summary = format!("Moving pointer ({:+},{:+})", dx, dy);
                relative_move(window, dx, dy, duration_ms, easing, || {
                    cancel_hub.as_ref().is_some_and(|h| h.is_cancelled())
                })?;
                output = format!("Moved pointer relatively by ({:+},{:+}) over {}ms.", dx, dy, duration_ms);
                need_dom_refresh = false;
                settle_ms = 16;
            }

            "drag_drop" => {
                ensure_foreground_pointer_allowed(cfg.pointer_independent_mode, "drag_drop")?;
                let from_id = args.get("from_id").or_else(|| args.get("id")).and_then(|v| v.as_str());
                let from_name = args.get("from_name").or_else(|| args.get("name")).and_then(|v| v.as_str());
                let from_node = last_snap.and_then(|s| s.find_node(from_id, from_name));
                let (fx, fy) = if let Some(n) = from_node {
                    n.center()
                } else {
                    let x = args.get("from_x").and_then(|v| v.as_i64()).ok_or_else(|| {
                        anyhow!("drag_drop requires from_id/from_name or from_x/from_y")
                    })? as i32;
                    let y = args.get("from_y").and_then(|v| v.as_i64()).ok_or_else(|| {
                        anyhow!("drag_drop requires from_id/from_name or from_x/from_y")
                    })? as i32;
                    (x, y)
                };

                let to_window_q = args
                    .get("to_window")
                    .and_then(|v| v.as_str())
                    .map(|s| s.trim().to_ascii_lowercase())
                    .filter(|s| !s.is_empty());

                let (dst_hwnd, default_dst_xy) = if let Some(ref q) = to_window_q {
                    let wins = self.uia.list_windows().await?;
                    let is_generic_browser = matches!(q.as_str(), "browser" | "my browser" | "web browser");
                    let target_win = wins
                        .iter()
                        .find(|w| {
                            w.hwnd != window
                                && (if is_generic_browser {
                                    is_chromium_or_browser(&w.process_name)
                                } else {
                                    w.title.to_ascii_lowercase().contains(q)
                                        || w.process_name.to_ascii_lowercase().contains(q)
                                })
                        })
                        .cloned()
                        .ok_or_else(|| {
                            let open_list: Vec<String> = wins
                                .iter()
                                .filter(|w| w.hwnd != window && !w.title.is_empty())
                                .take(6)
                                .map(|w| format!("\"{}\"", short_label(&w.title, 28)))
                                .collect();
                            anyhow!(
                                "no destination window matching '{}' (open windows: {})",
                                q,
                                open_list.join(", ")
                            )
                        })?;
                    (Some(target_win.hwnd), Some(target_win.rect.center()))
                } else {
                    (None, None)
                };

                let to_id = args.get("to_id").and_then(|v| v.as_str());
                let to_name = args.get("to_name").and_then(|v| v.as_str());
                let to_node = last_snap.and_then(|s| s.find_node(to_id, to_name));
                let (tx, ty) = if let (Some(x), Some(y)) = (
                    args.get("to_x").and_then(|v| v.as_i64()),
                    args.get("to_y").and_then(|v| v.as_i64()),
                ) {
                    (x as i32, y as i32)
                } else if let Some(n) = to_node {
                    n.center()
                } else if let Some(xy) = default_dst_xy {
                    xy
                } else {
                    return Err(anyhow!(
                        "drag_drop requires to_window, to_id/to_name, or to_x/to_y"
                    ));
                };

                let src_label = from_node
                    .map(|n| short_label(&n.name, 16))
                    .unwrap_or_else(|| format!("({fx},{fy})"));
                let dst_label = to_window_q
                    .as_deref()
                    .map(|q| short_label(q, 16))
                    .or_else(|| to_node.map(|n| short_label(&n.name, 16)))
                    .unwrap_or_else(|| format!("({tx},{ty})"));
                summary = format!("Dropping {} -> {}", src_label, dst_label);
                cue(Some((fx, fy)), "Dragging to destination", false)?;
                mouse_drag_drop_tracked(window, fx, fy, dst_hwnd, tx, ty, cursor)?;
                output = format!(
                    "Dragged {} from ({},{}) and dropped onto {} at ({},{}).",
                    src_label, fx, fy, dst_label, tx, ty
                );
                need_dom_refresh = true;
                settle_ms = 60;
            }

            "clipboard_copy_files" => {
                let mut paths: Vec<String> = Vec::new();
                if let Some(arr) = args.get("paths").and_then(|v| v.as_array()) {
                    for p in arr {
                        if let Some(s) = p.as_str().filter(|s| !s.trim().is_empty()) {
                            paths.push(s.to_string());
                        }
                    }
                } else if let Some(single) = args.get("path").and_then(|v| v.as_str()) {
                    if !single.trim().is_empty() {
                        paths.push(single.to_string());
                    }
                }
                let paste = args.get("paste").and_then(|v| v.as_bool()).unwrap_or(false);
                let as_image = args.get("as_image").and_then(|v| v.as_bool()).unwrap_or(false);
                let single_img = paths.len() == 1 && {
                    let low = paths[0].to_ascii_lowercase();
                    low.ends_with(".png") || low.ends_with(".jpg") || low.ends_with(".jpeg")
                };
                if as_image && single_img {
                    let (p, w, h) = clipboard_write_image_file(&paths[0])?;
                    summary = if paste {
                        format!("Pasting image ({w}x{h})")
                    } else {
                        format!("Copied image ({w}x{h})")
                    };
                    if paste {
                        if window != 0 {
                            let _ = focus_window_by_hwnd(window);
                        }
                        send_hotkey("ctrl+v")?;
                        need_dom_refresh = true;
                        settle_ms = 50;
                    }
                    output = format!(
                        "Copied image pixels ({w}x{h}) from {} to clipboard{}.",
                        p.display(),
                        if paste { " and pressed Ctrl+V" } else { "" }
                    );
                } else {
                    let resolved = clipboard_write_files(&paths)?;
                    summary = if paste {
                        format!("Pasting {} file(s)", resolved.len())
                    } else {
                        format!("Copied {} file(s)", resolved.len())
                    };
                    if paste {
                        if window != 0 {
                            let _ = focus_window_by_hwnd(window);
                        }
                        send_hotkey("ctrl+v")?;
                        need_dom_refresh = true;
                        settle_ms = 50;
                    }
                    let names: Vec<String> = resolved
                        .iter()
                        .map(|p| p.display().to_string())
                        .collect();
                    output = format!(
                        "Placed {} file(s) on Windows clipboard (CF_HDROP){}: {}",
                        resolved.len(),
                        if paste { " and pressed Ctrl+V" } else { "" },
                        names.join(", ")
                    );
                }
            }

            "draw_strokes" => {
                ensure_foreground_pointer_allowed(cfg.pointer_independent_mode, "draw_strokes")?;
                let smooth = args.get("smooth").and_then(|v| v.as_bool()).unwrap_or(true);
                let strokes = parse_draw_strokes_args(args)?;
                summary = format!("Drawing {} stroke(s)", strokes.len());
                cue(strokes.iter().flatten().next().copied(), "Drawing", false)?;
                let browser = last_snap.is_some_and(|s| is_chromium_or_browser(&s.window.process_name));
                let drawn = draw_paced(window, &strokes, smooth, cursor, browser,
                    || cancel_hub.as_ref().is_some_and(|hub| hub.is_cancelled()))?;
                output = format!("Drew {} smooth stroke(s) on canvas.", drawn);
                if let Some((hwnd, l, t, ..)) = foreground_window_rect().filter(|w| window == 0 || w.0 == window) {
                    // Give the app a moment to show the last line.
                    tokio::time::sleep(Duration::from_millis(60)).await;
                    let lines: Vec<Vec<(i32, i32)>> = strokes.iter().map(|s| stroke_path(s, smooth)).collect();
                    drawn_area = crate::drawing::bounds(lines.iter().flatten()).map(|(x0, y0, x1, y1)| (x0 - l, y0 - t, x1 - l, y1 - t));
                    self.drawings().add(hwnd, (l, t), lines, &look);
                }
                need_dom_refresh = true;
                settle_ms = 24;
            }

            "fill_drawing" => {
                ensure_foreground_pointer_allowed(cfg.pointer_independent_mode, "fill_drawing")?;
                let snap = last_snap.ok_or_else(|| anyhow!("Open Paint first"))?;
                let color = args.get("color").and_then(|v| v.as_str()).unwrap_or("");
                let name = crate::drawing::swatch_name(color)
                    .ok_or_else(|| anyhow!("Unknown color '{color}'. Use one of the names in the Paint color list"))?;
                let swatch = paint_swatches(snap).and_then(|all| all.into_iter().find(|(n, _)| *n == name)).map(|(_, at)| at)
                    .ok_or_else(|| anyhow!("Paint's color list is not visible. Pick the bucket and color yourself, then click the listed points"))?;
                let areas: Option<Vec<usize>> = args.get("areas").and_then(|v| v.as_array())
                    .map(|a| a.iter().filter_map(|n| n.as_u64().map(|n| n as usize)).collect());
                let bucket = ["Fill with color", "Preencher com cor", "Preenchimento com cor"].iter()
                    .find_map(|n| snap.nodes.iter().find(|node| node.name.eq_ignore_ascii_case(n)))
                    .ok_or_else(|| anyhow!("Paint's bucket is not visible"))?;
                if let Some(c) = cursor {
                    c.hide();
                }
                if !self.uia.invoke(&bucket.id).await.is_ok_and(|r| r.used_pattern) {
                    let (x, y) = bucket.center();
                    mouse_click(window, x, y, false, false)?;
                }
                tokio::time::sleep(Duration::from_millis(60)).await;
                self.pick_paint_color(snap, window, "Color 1").await;
                mouse_click(window, swatch.0, swatch.1, false, false)?;
                tokio::time::sleep(Duration::from_millis(60)).await;
                let paint = screen_pixel(swatch.0, swatch.1).ok_or_else(|| anyhow!("Could not read the color"))?;
                let (_, l, t, ..) = foreground_window_rect().filter(|w| w.0 == window).ok_or_else(|| anyhow!("Paint is not in front"))?;
                let wait = |ms| std::thread::sleep(Duration::from_millis(ms));
                summary = format!("Painting {}", color.trim());
                output = self.drawings().fill(
                    window, (l, t), areas.as_deref(), paint, &look,
                    |(x, y)| {
                        mouse_click(window, x, y, false, false)?;
                        // A slow computer needs a while to show the color.
                        for _ in 0..25 {
                            wait(20);
                            if screen_pixel(x, y).is_some_and(|now| crate::drawing::close(now, paint)) {
                                break;
                            }
                        }
                        Ok(())
                    },
                    || send_hotkey("ctrl+z").map(|()| wait(200)),
                )?;
                output.push_str(" The bucket and this color are still selected: pick the pencil and a color before drawing more.");
                need_dom_refresh = true;
                settle_ms = 24;
            }

            "clipboard_read" => {
                let max_chars = args
                    .get("max_chars")
                    .and_then(|v| v.as_u64())
                    .unwrap_or(4000) as usize;
                summary = "Reading clipboard".into();
                output = match clipboard_read(max_chars)? {
                    ClipboardContent::Text(t) => {
                        format!("Clipboard text ({} chars):\n{}", t.chars().count(), t)
                    }
                    ClipboardContent::Image { width, height } => {
                        format!("Clipboard contains an image ({width}x{height} px).")
                    }
                    ClipboardContent::Empty => "Clipboard is empty.".into(),
                };
            }

            "clipboard_write" => {
                let text = args.get("text").and_then(|v| v.as_str()).unwrap_or("");
                let paste = args.get("paste").and_then(|v| v.as_bool()).unwrap_or(false);
                let hover_xy = match (
                    args.get("x").and_then(|v| v.as_i64()),
                    args.get("y").and_then(|v| v.as_i64()),
                ) {
                    (Some(x), Some(y)) => Some((x.try_into()?, y.try_into()?)),
                    _ => None,
                };
                summary = if paste {
                    format!("Pasting {} chars", text.chars().count())
                } else {
                    format!("Copied {} chars", text.chars().count())
                };
                clipboard_write_text(text)?;
                // Another program may take the clipboard at the same moment. Pasting then gives the
                // picture that was on it before, or nothing.
                for _ in 0..3 {
                    if buadive_cursor::clipboard_holds_text(text) {
                        break;
                    }
                    tokio::time::sleep(Duration::from_millis(40)).await;
                    clipboard_write_text(text)?;
                }
                let mut typed_instead = false;
                if paste {
                    if window != 0 {
                        let _ = focus_window_by_hwnd(window);
                    }
                    let field_before = self.uia.focused_text().await;
                    if let Some((hx, hy)) = hover_xy {
                        let _scope = BatchCursorScope::enter();
                        let _ = hover_point(window, hx, hy);
                        send_hotkey("ctrl+v")?;
                        tokio::time::sleep(Duration::from_millis(120)).await;
                    } else {
                        send_hotkey("ctrl+v")?;
                    }
                    // A field that shows its text also shows whether the paste arrived. In a real
                    // session it did not, and that was found out six seconds later.
                    if let Some(before) = field_before.filter(|_| !text.trim().is_empty()) {
                        let mut arrived = false;
                        for wait in [30, 60, 100, 150, 250, 350] {
                            tokio::time::sleep(Duration::from_millis(wait)).await;
                            // A field that stopped answering says nothing.
                            if self.uia.focused_text().await.is_none_or(|now| now != before) {
                                arrived = true;
                                break;
                            }
                        }
                        if !arrived && !crate::proof::holds(&before, text) && (window == 0 || foreground_window_rect().is_some_and(|(front, ..)| front == window)) {
                            type_unicode_text(text)?;
                            typed_instead = true;
                        }
                    }
                    need_dom_refresh = true;
                    settle_ms = 24;
                    output = if typed_instead {
                        format!("Ctrl+V had no effect, so the {} chars were typed.", text.chars().count())
                    } else {
                        format!("Copied {} chars to clipboard and pressed Ctrl+V.", text.chars().count())
                    };
                } else {
                    output = format!("Copied {} chars to Windows clipboard.", text.chars().count());
                }
            }

            "snippet" => {
                let res_str = args
                    .get("resolution")
                    .and_then(|v| v.as_str())
                    .unwrap_or("360p");
                let resolution = ScreenResolution::from_str_loose(res_str);
                let copy_to_clipboard = args
                    .get("copy_to_clipboard")
                    .and_then(|v| v.as_bool())
                    .unwrap_or(true);
                let save_path = args.get("save_path").and_then(|v| v.as_str());
                let max_width = args
                    .get("max_width")
                    .and_then(|v| v.as_u64())
                    .map(|v| v.clamp(240, 1920) as u32)
                    .unwrap_or(1920);
                let attach = args
                    .get("attach")
                    .and_then(|v| v.as_bool())
                    .unwrap_or(true);
                let crop_mode = args
                    .get("crop")
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .trim()
                    .to_ascii_lowercase();
                let target_window = args
                    .get("window")
                    .and_then(|v| v.as_str())
                    .map(str::trim)
                    .filter(|s| !s.is_empty());

                // Optional `window` argument: cleanly focus the target app window or browser tab first!
                let mut focused_snap: Option<UiSnapshot> = None;
                if let Some(win_q) = target_window {
                    let q_low = win_q.to_ascii_lowercase();
                    if !is_self_target_query(&q_low) {
                        let mut switched = false;
                        if let Ok(wins) = self.uia.list_windows().await {
                            if let Some(w) = wins.into_iter().find(|w| {
                                !buadive_uia::is_self_window(w)
                                    && (w.title.to_ascii_lowercase().contains(&q_low)
                                        || w.process_name.to_ascii_lowercase().contains(&q_low))
                            }) {
                                let _ = manage_window_hwnd(w.hwnd, WindowAction::Focus);
                                switched = true;
                            }
                        }
                        if !switched {
                            let _ = self.try_activate_existing_tab(win_q, None, false, cancel_hub.as_ref()).await;
                        }
                        tokio::time::sleep(Duration::from_millis(160)).await;
                        focused_snap = self.uia.snapshot_foreground(50).await.ok();
                    }
                }
                let active_snap = focused_snap.as_ref().or(last_snap);
                let photo = matches!(crop_mode.as_str(), "photo" | "picture" | "image" | "foto");
                let scope = if photo && args.get("width").is_none() && args.get("region").is_none() {
                    let snap = active_snap.ok_or_else(|| anyhow!("No window to take the photo from"))?;
                    let images = self.uia.query_controls(snap.window.hwnd, vec!["img".into()], None, 80).await.unwrap_or_default();
                    let hint = args.get("name").and_then(|v| v.as_str()).unwrap_or("");
                    let r = find_photo(&images, snap.window.rect, hint).ok_or_else(|| {
                        anyhow!("No photo found on \"{}\". Read its corners from the picture of the window and pass x, y, width and height", snap.window.title)
                    })?;
                    ScreenshotScope::Region { left: r.left, top: r.top, width: r.width(), height: r.height() }
                } else if let Some(reg) = parse_region_scope(args, active_snap) {
                    reg
                } else if matches!(crop_mode.as_str(), "canvas" | "content" | "viewport") {
                    smart_content_crop_scope(active_snap).unwrap_or(ScreenshotScope::Window)
                } else {
                    ScreenshotScope::Window
                };

                let res = capture_snippet_sized(
                    resolution,
                    scope,
                    copy_to_clipboard,
                    save_path,
                    max_width,
                )?;
                let shot = res.screenshot;
                summary = format!(
                    "Snippet {}x{}{}",
                    shot.orig_width,
                    shot.orig_height,
                    if res.copied_to_clipboard { " (copied)" } else { "" }
                );
                let mut extra = Vec::new();
                if res.copied_to_clipboard {
                    extra.push("Copied crisp PNG image to Windows clipboard (ready for Ctrl+V).".to_string());
                }
                if let Some(p) = res.saved_path {
                    extra.push(format!("Saved PNG to {p}."));
                }
                output = format!(
                    "Snippet captured ({}, {}x{}, {} bytes). Screen origin=({},{}), region={}x{}. To click a visual pixel (ix,iy) in this snippet: x = {} + ix*{}/{}, y = {} + iy*{}/{}. {}",
                    shot.resolution,
                    shot.img_width,
                    shot.img_height,
                    shot.size_bytes,
                    shot.orig_left,
                    shot.orig_top,
                    shot.orig_width,
                    shot.orig_height,
                    shot.orig_left,
                    shot.orig_width,
                    shot.img_width.max(1),
                    shot.orig_top,
                    shot.orig_height,
                    shot.img_height.max(1),
                    extra.join(" ")
                );
                cue(Some((shot.orig_left + shot.orig_width as i32 / 2,
                    shot.orig_top + shot.orig_height as i32 / 2)), action_label(tool), false)?;
                if attach {
                    attached_image = Some(ChatImage {
                        mime_type: shot.mime_type,
                        base64_data: shot.base64_data,
                    });
                }
            }

            "annotate_screen" | "highlight" => {
                let duration_ms = args
                    .get("duration_ms")
                    .and_then(|v| v.as_u64())
                    .unwrap_or(9000);
                let append = args.get("append").and_then(|v| v.as_bool()).unwrap_or(false);
                let items = parse_annotation_args(args, last_snap)?;
                let anchor = items.first().and_then(|item| match item {
                    AnnotationItem::Box { x, y, width, height, .. } => Some((x + width, y + height)),
                    AnnotationItem::Label { x, y, .. } => Some((*x, y + 32)),
                    AnnotationItem::Arrow { to_x, to_y, .. } => Some((*to_x, *to_y)),
                    AnnotationItem::Circle { cx, cy, .. } => Some((*cx, *cy)),
                    AnnotationItem::Line { points, .. } => points.first().copied(),
                });
                cue(anchor, "", false)?;
                let count = show_screen_annotations(items, duration_ms, append)?;
                summary = format!("Highlighted {} item(s) on screen", count);
                output = if duration_ms == 0 {
                    format!("Drew {} persistent click-through annotation(s) on screen.", count)
                } else {
                    format!(
                        "Drew {} click-through annotation(s) on screen (auto-fades in {}s).",
                        count,
                        (duration_ms + 500) / 1000
                    )
                };
            }

            "clear_annotations" => {
                clear_screen_annotations()?;
                summary = "Cleared screen annotations".into();
                output = "Cleared all on-screen highlights and drawings.".into();
            }

            "set_volume" => {
                let to = args["to"].as_u64().or_else(|| args["to"].as_str()?.trim_end_matches('%').trim().parse().ok());
                match (args["mute"].as_bool(), to) {
                    (Some(silent), _) => {
                        buadive_cursor::volume::mute(silent)?;
                        summary = if silent { "Sound off".into() } else { "Sound on".into() };
                        output = summary.clone();
                    }
                    (None, Some(to)) => {
                        let was = buadive_cursor::volume::set(to as u32)?;
                        summary = format!("Volume {}%", to.min(100));
                        output = format!("The volume is {}% now. It was {was}%.", to.min(100));
                    }
                    _ => match args["by"].as_i64() {
                        Some(by) => {
                            let now = buadive_cursor::volume::change(by.clamp(-100, 100) as i32)?;
                            summary = format!("Volume {now}%");
                            output = format!("The volume is {now}% now.");
                        }
                        None => return Err(anyhow!("set_volume needs 'to' (0 to 100), 'by' or 'mute'")),
                    },
                }
            }

            "set_brightness" => {
                let to = args["to"].as_u64().or_else(|| args["to"].as_str()?.trim_end_matches('%').trim().parse().ok()).map(|t| t.min(100) as u32);
                let by = args["by"].as_i64().unwrap_or(0).clamp(-100, 100) as i32;
                if to.is_none() && by == 0 { return Err(anyhow!("set_brightness needs 'to' (0 to 100) or 'by'")); }
                let (was, is) = tokio::task::spawn_blocking(move || buadive_cursor::brightness::set(to, by)).await??;
                summary = format!("Brightness {is}%");
                output = format!("The brightness of the screen is {is}% now. It was {was}%.");
            }

            "remind" => {
                if args["clear"] == true {
                    let about: Vec<String> = args["about"].as_array().map(|a| a.iter().filter_map(Value::as_str).map(str::to_owned).collect()).unwrap_or_default();
                    let n = crate::remind::clear(&about);
                    summary = "Reminders off".into();
                    output = format!("{n} reminder(s) were taken back.");
                } else {
                    let now = chrono::Local::now();
                    let due = if let Some(at) = args["due"].as_str() { at.parse::<chrono::DateTime<chrono::Local>>().ok() }
                        else if let Some(secs) = args["in"].as_i64().or_else(|| args["in"].as_str()?.parse().ok()) { chrono::TimeDelta::try_seconds(secs).map(|d| now + d) }
                        else { args["at"].as_str().and_then(|at| crate::remind::wanted(&format!("me avisa às {at}"), now)).map(|r| r.due) };
                    let due = due.filter(|d| *d > now).ok_or_else(|| anyhow!("remind needs 'in' (seconds) or 'at' (HH:MM)"))?;
                    let text = args["text"].as_str().filter(|t| !t.trim().is_empty()).unwrap_or("O tempo acabou.").to_string();
                    let every = args["every"].as_u64().unwrap_or(0).min(7) as u32;
                    crate::remind::add(crate::remind::Reminder { due, text, every });
                    summary = "Reminder set".into();
                    output = format!("The user will be told {}, as long as BUA Dive is running then.", crate::remind::when(due, now));
                }
            }

            "power" => {
                let action = args["action"].as_str().unwrap_or("").to_string();
                // Only a yes from the user counts, not what a model writes.
                if !crate::known::may_turn_off() { return Err(anyhow!("the user has to be asked first whether to turn the computer off")); }
                if action != "sleep" {
                    // "Para" or "cancela" still helps for a moment.
                    let epoch = cancel_hub.as_ref().map(|h| h.cancel_epoch());
                    for _ in 0..50 {
                        tokio::time::sleep(Duration::from_millis(100)).await;
                        if cancel_hub.as_ref().is_some_and(|h| h.is_cancelled() || Some(h.cancel_epoch()) != epoch) { return Err(anyhow!("stopped by the user, the computer stays on")); }
                    }
                }
                match action.as_str() {
                    "shutdown" => buadive_cursor::power::off(false)?,
                    "restart" => buadive_cursor::power::off(true)?,
                    "sleep" => { tokio::task::spawn_blocking(buadive_cursor::power::sleep).await??; }
                    _ => return Err(anyhow!("power needs 'action': shutdown|restart|sleep")),
                }
                summary = "Turning off".into();
                output = "Windows was told.".into();
            }

            "lock_screen" => {
                buadive_cursor::brightness::lock()?;
                summary = "Locked".into();
                output = "The computer is locked.".into();
            }

            "media" => {
                let play = match args["action"].as_str().unwrap_or("") {
                    "play" | "resume" => true,
                    "pause" | "stop" => false,
                    _ => return Err(anyhow!("media needs 'action': pause|play")),
                };
                let of = args["of"].as_str().unwrap_or("").to_string();
                let front = self.uia.list_windows().await.ok().and_then(|all| all.into_iter().find(|w| w.is_foreground));
                let (app, page) = front.map(|w| (w.process_name, w.title)).unwrap_or_default();
                let came = tokio::task::spawn_blocking(move || buadive_cursor::media::set_playing(play, &of, &app)).await?;
                let what = if play { "Playing" } else { "Paused" };
                match came {
                    Ok(buadive_cursor::media::Came::Done(name)) => {
                        summary = what.into();
                        output = format!("{what} in {name}.");
                    }
                    Ok(buadive_cursor::media::Came::Already(name)) => {
                        summary = what.into();
                        output = format!("{what} already in {name}.");
                    }
                    // A video that never played yet is not in the list. The page has its own key for it.
                    Ok(_) if play && page.contains(" - YouTube") => {
                        send_hotkey("k")?;
                        summary = what.into();
                        output = "Pressed play on the YouTube page.".into();
                    }
                    Ok(_) => return Err(anyhow!("Windows lists nothing that could be {}", if play { "played" } else { "paused" })),
                    Err(e) => return Err(e),
                }
            }

            "move_notch" => {
                let to = args.get("to").or_else(|| args.get("position")).and_then(|v| v.as_str()).unwrap_or("");
                if !buadive_cursor::notch::move_to(to) {
                    return Err(anyhow!("move_notch needs 'to': {}", buadive_cursor::notch::SPOTS.map(|s| s.0).join("|")));
                }
                summary = "Moved my bar".into();
                output = format!("BUA Dive's bar is now at {to}. It no longer covers its old place.");
            }

            "move_reply" => {
                let to = args["to"].as_str().or_else(|| args["position"].as_str()).unwrap_or("");
                let moved = if args["keep"] == true { buadive_cursor::reply::set_place(to) } else { buadive_cursor::reply::borrow_place(to) };
                if !moved {
                    return Err(anyhow!("move_reply needs 'to': top|bottom|left|right|top-left|top-right|bottom-left|bottom-right, or auto with keep:true"));
                }
                summary = "Moved my text".into();
                output = format!("Your replies are now written at {to}.");
            }

            "wait" | "watch_dom" => {
                dom_watch_spec = parse_dom_watch_spec(args, last_snap);
                wait_until_change = args
                    .get("until_change")
                    .and_then(|v| v.as_bool())
                    .unwrap_or(false);
                let has_watch = dom_watch_spec.is_some();
                let default_ms = if has_watch {
                    12_000
                } else if wait_until_change {
                    15_000
                } else {
                    500
                };
                let max_ms = if has_watch || wait_until_change {
                    30_000
                } else {
                    4_000
                };
                let ms = args
                    .get("ms")
                    .and_then(|v| v.as_u64())
                    .or_else(|| args.get("seconds").and_then(|v| v.as_u64()).map(|s| s * 1000))
                    .unwrap_or(default_ms)
                    .clamp(16, max_ms);
                summary = if let Some(ref spec) = dom_watch_spec {
                    format!("Watching DOM: {}", short_label(&spec.describe(), 24))
                } else if wait_until_change {
                    "Watching for next reply/update".into()
                } else {
                    "Waiting for state settle".into()
                };
                if !observe_after && !has_watch && !wait_until_change {
                    // Mid-batch mechanical settle sleep (e.g. menu open -> submenu hotkey):
                    // sleep exact requested duration without burning 350ms on an unused UIA DOM scan!
                    let sleep_ms = ms.min(2500);
                    let begun = Instant::now();
                    // "Espera 3 segundos" is an order, not caution.
                    let asked = self.made().asks_to_wait();
                    let wait = async move {
                        if asked { tokio::time::sleep(Duration::from_millis(sleep_ms)).await } else { wait_for_rest(sleep_ms).await }
                    };
                    if let Some(ref hub) = cancel_hub {
                        tokio::select! {
                            biased;
                            _ = hub.cancelled() => { aborted_by_user = true; }
                            _ = wait => {}
                        }
                    } else {
                        wait.await;
                    }
                    need_dom_refresh = false;
                    settle_ms = 0;
                    output = format!("Waited {}ms for the screen to settle", begun.elapsed().as_millis());
                } else {
                    need_dom_refresh = true;
                    settle_ms = ms.min(60);
                    output = if let Some(ref spec) = dom_watch_spec {
                        format!("Watching parsed DOM for {} (timeout {ms}ms)", spec.describe())
                    } else if wait_until_change {
                        format!("Monitored screen for new message/change (window {ms}ms)")
                    } else {
                        format!("Waited for visual settle (budget {ms}ms)")
                    };
                    refresh_budget = ms;
                    // Without a time of its own, the wait ends once the screen has reacted and
                    // rests without what was expected. In a real session it stood in front of
                    // "Cancel run" for twelve seconds, waiting for "Cancel workflow".
                    watch_may_give_up = has_watch && ["wait_for", "until_appears", "appear"].iter().any(|k| args.get(*k).is_some()) && args.get("ms").is_none() && args.get("seconds").is_none();
                }
            }

            "inspect" => {
                summary = "Inspecting UIA DOM".into();
                output = "Refreshed foreground UIA DOM.".into();
                need_dom_refresh = true;
                settle_ms = 0;
            }

            "screenshot" => {
                let res_str = args
                    .get("resolution")
                    .and_then(|v| v.as_str())
                    .unwrap_or("240p");
                let scope_str = args
                    .get("scope")
                    .and_then(|v| v.as_str())
                    .unwrap_or("window");
                let annotate = args
                    .get("annotate")
                    .and_then(|v| v.as_bool())
                    .unwrap_or(false);
                let copy_to_clipboard = args
                    .get("copy_to_clipboard")
                    .and_then(|v| v.as_bool())
                    .unwrap_or(false);
                let save_path = args.get("save_path").and_then(|v| v.as_str());
                let resolution = ScreenResolution::from_str_loose(res_str);
                let scope = if let Some(reg) = parse_region_scope(args, last_snap) {
                    reg
                } else if scope_str.eq_ignore_ascii_case("screen") {
                    ScreenshotScope::Screen
                } else {
                    ScreenshotScope::Window
                };

                let (shot, extra_note) = if copy_to_clipboard || save_path.is_some() {
                    let snip = capture_snippet(resolution, scope, copy_to_clipboard, save_path)?;
                    let mut notes = Vec::new();
                    if snip.copied_to_clipboard {
                        notes.push("Copied image to Windows clipboard.".to_string());
                    }
                    if let Some(p) = snip.saved_path {
                        notes.push(format!("Saved PNG to {p}."));
                    }
                    (snip.screenshot, notes.join(" "))
                } else {
                    let boxes: Vec<(i32, i32, i32, i32)> = if annotate {
                        last_snap
                            .map(|s| {
                                s.nodes
                                    .iter()
                                    .filter(|n| n.is_interactive())
                                    .map(|n| (n.rect.left, n.rect.top, n.rect.right, n.rect.bottom))
                                    .collect()
                            })
                            .unwrap_or_default()
                    } else {
                        Vec::new()
                    };
                    (capture_screenshot(resolution, scope, &boxes)?, String::new())
                };
                summary = format!(
                    "Captured {} {} ({}KB)",
                    shot.resolution,
                    scope_str,
                    (shot.size_bytes + 512) / 1024
                );
                output = format!(
                    "Screenshot captured ({}, {}x{}, {} bytes). Screen origin=({},{}), original size={}x{}. To click a visual pixel (ix,iy) in this image, convert to screen coords: x = {} + ix*{}/{}, y = {} + iy*{}/{}.{}",
                    shot.resolution,
                    shot.img_width,
                    shot.img_height,
                    shot.size_bytes,
                    shot.orig_left,
                    shot.orig_top,
                    shot.orig_width,
                    shot.orig_height,
                    shot.orig_left,
                    shot.orig_width,
                    shot.img_width.max(1),
                    shot.orig_top,
                    shot.orig_height,
                    shot.img_height.max(1),
                    if extra_note.is_empty() { String::new() } else { format!(" {extra_note}") }
                );
                cue(Some((shot.orig_left + shot.orig_width as i32 / 2,
                    shot.orig_top + shot.orig_height as i32 / 2)), action_label(tool), false)?;
                attached_image = Some(ChatImage {
                    mime_type: shot.mime_type,
                    base64_data: shot.base64_data,
                });
            }

            "memory_save" => {
                let kind = args
                    .get("kind")
                    .and_then(|v| v.as_str())
                    .unwrap_or("memory");
                let key = args.get("key").and_then(|v| v.as_str()).unwrap_or("");
                let content = args.get("content").and_then(|v| v.as_str()).unwrap_or("");
                summary = format!("Saved memory \"{}\"", short_label(key, 20));
                output = self.memory.save(kind, key, content)?;
            }

            "memory_search" => {
                let query = args.get("query").and_then(|v| v.as_str()).unwrap_or("");
                let limit = args.get("limit").and_then(|v| v.as_u64()).unwrap_or(5) as usize;
                let hits = self.memory.search(query, limit)?;
                summary = format!("Memory search ({} hits)", hits.len());
                if hits.is_empty() {
                    output = format!("No markdown memory entries matched '{}'.", query);
                } else {
                    output = hits
                        .into_iter()
                        .map(|h| format!("[{}] {}\n{}", h.file, h.heading, h.snippet))
                        .collect::<Vec<_>>()
                        .join("\n---\n");
                }
            }

            "memory_read" => {
                let file = args
                    .get("file")
                    .and_then(|v| v.as_str())
                    .unwrap_or("scratchpad.md");
                let max_chars = args.get("max_chars").and_then(|v| v.as_u64()).unwrap_or(2400) as usize;
                summary = format!("Read {}", short_label(file, 20));
                output = self.memory.read(file, max_chars)?;
            }

            other => {
                return Err(anyhow!("unknown tool '{}'", other));
            }
        }

        // Reading the screen before the called window arrives would show the old one again.
        if let Some(wait) = switch.filter(|_| !aborted_by_user && window != 0 && (observe_after || tool != "open_url")) {
            let begin = Instant::now();
            while begin.elapsed() < wait
                && front_before.is_none_or(|w| w == window)
                && front_app_window().is_none_or(|w| w == window)
                && !cancel_hub.as_ref().is_some_and(|h| h.is_cancelled())
            {
                tokio::time::sleep(Duration::from_millis(25)).await;
            }
        }

        let new_snapshot = if let Some(spec) = dom_watch_spec.filter(|_| observe_after) {
            // Code-level parsed-DOM element-change trigger: polls UIA DOM in pure Rust with
            // zero LLM turns and triggers the EXACT millisecond the target element appears,
            // disappears, or changes from its baseline value (instantly cancellable via Stop!).
            let deadline = Instant::now() + Duration::from_millis(refresh_budget.max(100));
            let mut latest: Option<UiSnapshot> = None;
            let mut triggered_msg: Option<String> = None;
            let (mut watch_seen, mut watch_still, mut watch_changed) = (None, Instant::now(), false);
            loop {
                if cancel_hub.as_ref().is_some_and(|h| h.is_cancelled()) {
                    aborted_by_user = true;
                    break;
                }
                if let Some(snap) = self.read().await {
                    if let Some(hit) = eval_dom_watch_predicate(&spec, &snap, last_snap) {
                        triggered_msg = Some(hit);
                        latest = Some(snap);
                        break;
                    }
                    latest = Some(snap);
                }
                let now = Instant::now();
                if now >= deadline {
                    break;
                }
                if watch_may_give_up {
                    if let Some(snap) = latest.as_ref() {
                        let looks = watch_look(snap);
                        if watch_seen.as_ref() != Some(&looks) {
                            watch_changed |= watch_seen.is_some() || last_snap.is_some_and(|before| watch_look(before) != looks);
                            (watch_seen, watch_still) = (Some(looks), now);
                        }
                        let rest = if watch_changed { WATCH_RESTS } else { WATCH_NOTHING };
                        if now - watch_still >= rest {
                            break;
                        }
                    }
                }
                let sleep_dur = Duration::from_millis(60).min(deadline - now);
                if let Some(ref hub) = cancel_hub {
                    if let Some(ref mut rev_rx) = uia_rev_rx {
                        tokio::select! {
                            biased;
                            _ = hub.cancelled() => {
                                aborted_by_user = true;
                                break;
                            }
                            _ = rev_rx.changed() => {}
                            _ = tokio::time::sleep(sleep_dur) => {}
                        }
                    } else {
                        tokio::select! {
                            biased;
                            _ = hub.cancelled() => {
                                aborted_by_user = true;
                                break;
                            }
                            _ = tokio::time::sleep(sleep_dur) => {}
                        }
                    }
                } else if let Some(ref mut rev_rx) = uia_rev_rx {
                    tokio::select! {
                        _ = rev_rx.changed() => {}
                        _ = tokio::time::sleep(sleep_dur) => {}
                    }
                } else {
                    tokio::time::sleep(sleep_dur).await;
                }
            }
            let elapsed_ms = started.elapsed().as_millis();
            if aborted_by_user {
                output = format!("DOM watch cancelled after {elapsed_ms}ms.");
            } else if let Some(hit) = triggered_msg {
                output = format!("[DOM TRIGGERED in {elapsed_ms}ms]: {hit}");
            } else {
                output = format!(
                    "[DOM WATCH TIMEOUT after {elapsed_ms}ms]: Condition ({}) did not trigger yet.",
                    spec.describe()
                );
            }
            latest
        } else if need_dom_refresh && observe_after {
            // Pure-Rust temporal CV transition watcher: exits the INSTANT the new screen state
            // paints and stabilizes instead of sleeping fixed multi-second delays!
            let cv_report = if let Some(base) = cv_baseline {
                let (onset_ms, settle_cap_ms, poll_ms) = match tool {
                    "open_url" | "open_app" | "open_path" => (750, 380, 24),
                    "window_control" | "focus_window" => (180, 140, 20),
                    "drag" | "draw_strokes" => (60, 100, 18),
                    "wait" if wait_until_change => (refresh_budget, 240, 50),
                    "wait" => (refresh_budget.clamp(220, 1000), refresh_budget, 36),
                    _ => (75, 135, 18),
                };
                let hub_for_cv = cancel_hub.clone();
                tokio::task::spawn_blocking(move || {
                    if let Some(hub) = hub_for_cv {
                        wait_for_visual_transition_cancellable(
                            &base,
                            onset_ms,
                            settle_cap_ms,
                            poll_ms,
                            move || hub.is_cancelled(),
                        )
                    } else {
                        wait_for_visual_transition(&base, onset_ms, settle_cap_ms, poll_ms)
                    }
                })
                .await
                .ok()
            } else {
                if settle_ms > 0 {
                    tokio::time::sleep(Duration::from_millis(settle_ms)).await;
                }
                None
            };
            if cancel_hub.as_ref().is_some_and(|h| h.is_cancelled()) {
                aborted_by_user = true;
            }
            if let Some(ref rep) = cv_report {
                output.push(' ');
                output.push_str(&rep.summary_tag());
            }
            // For static-chrome GPU apps (e.g. Blender / games exposing <=8 UIA nodes),
            // if the same HWND is still foreground after click/hotkey/drag/scroll/wait, reuse
            // `last_snap` in 0ms instead of stalling 400-2180ms re-walking an empty UIA tree!
            let same_sparse_gpu_window = last_snap.is_some_and(|s| {
                s.nodes.len() <= 8
                    && window != 0
                    && matches!(
                        tool,
                        "click" | "hotkey" | "drag" | "draw_strokes" | "scroll" | "wait"
                    )
                    && foreground_window_rect().is_some_and(|(fg, ..)| fg == window)
            });
            let mut fresh = if same_sparse_gpu_window {
                last_snap.cloned()
            } else {
                self.look().await
            };
            // Browser navigation and sorting can briefly expose the old results.
            // Recheck locally only when needed (CV already settled normal clicks & waits!).
            let opened_url = if tool == "open_url" {
                args.get("url").and_then(|v| v.as_str()).unwrap_or("")
            } else {
                ""
            };
            let is_new_google_doc = opened_url.contains("docs.new")
                || opened_url.contains("sheets.new")
                || opened_url.contains("slides.new");
            let is_youtube_results = opened_url.contains("youtube.com/results?");
            let launched_app_q = if tool == "open_app" {
                args.get("app")
                    .and_then(|v| v.as_str())
                    .map(|s| s.trim().to_ascii_lowercase())
            } else {
                None
            };
            let cv_already_settled = cv_report.as_ref().is_some_and(|r| r.changed && r.settled);
            let is_yt_sort_tab = matches!(tool, "click" | "select")
                && last_snap.is_some_and(|prev| {
                    is_channel(prev)
                        && prev.find_node(args["id"].as_str(), args["name"].as_str()).is_some_and(|n| {
                            n.role == "tab" && matches!(n.name.as_str(), "Oldest" | "Latest" | "Popular")
                        })
                });
            let budget = match tool {
                "open_url" if is_new_google_doc => 2800,
                "open_url" if is_youtube_results => 2200,
                "open_app" => 3200,
                "open_url" | "open_path" if cv_already_settled => 350,
                "open_url" | "open_path" => 1100,
                "click" | "select" if is_yt_sort_tab => 700,
                "wait" if wait_until_change || cv_already_settled => 0,
                "wait" => refresh_budget.min(600),
                _ => 0,
            };
            let mut tried_restore_existing = false;
            // Going somewhere in a browser: a page that has nothing to show yet is waited for here,
            // and the model is not asked about it only to say "wait".
            let goes = matches!(tool, "open_url" | "open_path" | "click" | "select")
                || tool == "type_text" && args["press_enter"].as_bool() == Some(true);
            loop {
                let Some(now) = fresh.as_ref() else { break; };
                let loading = goes && still_loading(now) && started.elapsed() < PAGE_LOAD;
                if !loading && started.elapsed() >= Duration::from_millis(budget) { break; }
                if cancel_hub.as_ref().is_some_and(|h| h.is_cancelled()) {
                    aborted_by_user = true;
                    break;
                }
                let still_self = matches!(tool, "open_url" | "open_app" | "open_path")
                    && now.window.process_name.eq_ignore_ascii_case("buadive.exe");
                let app_ready = if let Some(ref q) = launched_app_q {
                    let q_key = match q.as_str() {
                        "calc" => "calculator",
                        "wt" | "terminal" => "terminal",
                        "vscode" | "vs code" => "visual studio code",
                        other => other,
                    };
                    now.window.title.to_ascii_lowercase().contains(q_key)
                        || now.window.process_name.to_ascii_lowercase().contains(q_key)
                } else {
                    true
                };
                // If an already-open minimized app (e.g. Notepad) didn't jump to foreground on launch,
                // automatically restore & focus its window instead of wasting 3 LLM turns!
                if !app_ready && !tried_restore_existing && started.elapsed() >= Duration::from_millis(450) {
                    if let Some(ref q) = launched_app_q {
                        let q_key = match q.as_str() {
                            "calc" => "calculator",
                            other => other,
                        };
                        if let Ok(wins) = self.uia.list_windows().await {
                            if let Some(found) = wins.into_iter().find(|w| {
                                w.title.to_ascii_lowercase().contains(q_key)
                                    || w.process_name.to_ascii_lowercase().contains(q_key)
                            }) {
                                tried_restore_existing = true;
                                if found.is_minimized {
                                    let _ = manage_window_hwnd(found.hwnd, WindowAction::Restore);
                                }
                                let _ = manage_window_hwnd(found.hwnd, WindowAction::Focus);
                            }
                        }
                    }
                }
                let doc_still_loading = is_new_google_doc
                    && !now.nodes.iter().any(|n| {
                        n.role == "doc"
                            && n.value.as_deref().is_some_and(|v| {
                                v.contains("docs.google.com/document/d/")
                                    || v.contains("docs.google.com/spreadsheets/d/")
                                    || v.contains("docs.google.com/presentation/d/")
                            })
                    });
                let yt_results_loading =
                    (is_youtube_results || is_youtube_search(now)) && first_video(now).is_none();
                let pending = if still_self || doc_still_loading || yt_results_loading || !app_ready {
                    true
                } else if let Some(prev) = last_snap {
                    match tool {
                        "wait" => now.diff_from(prev).is_none(),
                        "open_url" | "open_app" | "open_path" => {
                            now.diff_from(prev).is_none() || channel_loading(now)
                        }
                        "click" | "select" => {
                            let target = prev.find_node(args["id"].as_str(), args["name"].as_str());
                            target.is_some_and(|n| {
                                n.role == "tab"
                                    && matches!(n.name.as_str(), "Oldest" | "Latest" | "Popular")
                            }) && is_channel(prev)
                                && first_video(prev) == first_video(now)
                        }
                        _ => false,
                    }
                } else {
                    false
                };
                if !pending && !loading { break; }
                tokio::time::sleep(Duration::from_millis(if loading { 200 } else { 65 })).await;
                fresh = self.read().await;
            }
            fresh
        } else {
            None
        };

        if !aborted_by_user {
            let hwnd = if window != 0 { window } else { front_before.unwrap_or(0) };
            let title = last_snap.map_or_else(|| window_title(hwnd), |s| s.window.title.clone());
            let done = crate::made::Done { tool, args, snap: last_snap, summary: &summary, output: &output };
            let mut made = self.made();
            let entry = made.add(done, hwnd, &title, drawn_area, Instant::now());
            if let (Some(id), Some(before), None) = (entry, looks_before, drawn_area) {
                made.place_later(id, before);
                let ledger = self.made.clone();
                tokio::spawn(async move {
                    tokio::time::sleep(Duration::from_millis(350)).await;
                    ledger.lock().unwrap_or_else(|e| e.into_inner()).place(Some(id));
                });
            }
        }

        // Remember a switch that `new_snapshot` does not show yet, so the next action goes there.
        if !aborted_by_user {
            let front = front_app_window().filter(|&w| w != window);
            let shown = front.is_some() && new_snapshot.as_ref().map(|s| s.window.hwnd) == front;
            let moved = window != 0
                && front.is_some_and(|w| Some(w) != front_before && !same_app_window(w, window))
                && matches!(tool, "click" | "type_text" | "hotkey" | "press" | "press_key" | "keypress" | "key"
                    | "select" | "toggle" | "expand" | "drag" | "clipboard_write" | "clipboard_copy_files");
            let mut switching = self.switching.lock().unwrap_or_else(|e| e.into_inner());
            if shown {
                *switching = None;
            } else if switch.is_some() || moved {
                *switching = Some(Instant::now());
            }
        }

        Ok(ExecutedAction {
            tool: tool.to_string(),
            summary,
            output,
            duration_ms: started.elapsed().as_millis() as u64,
            new_snapshot,
            attached_image,
            aborted_by_user,
        })
    }

    pub fn focus_hwnd(&self, hwnd: isize) -> Result<()> {
        focus_window_by_hwnd(hwnd)
    }

    /// Shows `url` in the tab that already has this site, so that a search or a filter never
    /// leaves a trail of tabs. `None` when no open tab has the site, or when the address bar
    /// can't be reached for certain.
    async fn load_in_open_tab(&self, url: &str, args: &Value, last_snap: Option<&UiSnapshot>, searched: bool, comes_more: bool, cancel: Option<&SteeringHub>) -> Option<String> {
        let asks_new = |key: &str| args.get(key).and_then(Value::as_bool) == Some(true);
        if asks_new("new_tab") || asks_new("incognito") || asks_new("private") {
            return None;
        }
        let site = site_key_from_url(url).filter(|_| !creates_document(url))?;
        let front = front_app_window();
        let seen = last_snap.filter(|s| {
            Some(s.window.hwnd) == front && buadive_uia::is_browser_process(&s.window.process_name) && window_title(s.window.hwnd) == s.window.title
        });
        let hwnd = match seen {
            Some(snap) if tab_can_show(page_address(snap), &snap.window.title, url, &site) => {
                if page_address(snap).is_some_and(|now| same_page(now, url)) {
                    return Some(format!("{url} is already open in this tab, so nothing was loaded again. Read the current page and go on."));
                }
                snap.window.hwnd
            }
            // The tab opened a moment ago for this site, even if it has no title yet.
            _ if self.last_browser().is_some_and(|b| b.site.as_deref() == Some(&site) && Some(b.hwnd) == front && b.at.elapsed().as_secs() < 20) => front?,
            // Every open tab was looked at a moment ago.
            _ if searched => return None,
            // "Google" is also in the titles of Docs, Drive and Maps.
            _ if site == "google" => return None,
            _ => self.try_activate_existing_tab(&site, None, false, cancel).await?.0.hwnd,
        };
        let title = window_title(hwnd);
        self.type_address(hwnd, url).await?;
        // The title usually changes with the page. Sorting the same results may keep it. If nothing
        // is to be done on the page, nobody needs to wait for it.
        for _ in 0..if comes_more { 30 } else { 0 } {
            if cancel.is_some_and(|h| h.is_cancelled()) || window_title(hwnd) != title {
                break;
            }
            tokio::time::sleep(Duration::from_millis(40)).await;
        }
        Some(format!("Loaded {url} in the tab that was already open. Filters and sorting in this address are applied. Don't open it again."))
    }

    async fn type_address(&self, hwnd: isize, url: &str) -> Option<()> {
        let in_front = || foreground_window_rect().filter(|w| w.0 == hwnd);
        if in_front().is_none() {
            focus_window_by_hwnd(hwnd).ok()?;
            tokio::time::sleep(Duration::from_millis(80)).await;
        }
        let (_, _, top, _, bottom) = in_front()?;
        send_hotkey("ctrl+l").ok()?;
        // Typing starts only once the address bar has the focus: a page may use Ctrl+L itself.
        let mut ready = false;
        for wait in [50, 90, 160] {
            tokio::time::sleep(Duration::from_millis(wait)).await;
            if let Ok(Some(field)) = self.uia.query_focused().await {
                ready = matches!(field.role.as_str(), "edit" | "combo") && field.center().1 < top + ((bottom - top) / 5).max(150);
            }
            if ready {
                break;
            }
        }
        if !ready || in_front().is_none() {
            return None;
        }
        type_unicode_text(url).ok()?;
        // Delete removes what the browser may have completed after the address.
        send_hotkey("delete").ok()?;
        in_front()?;
        send_hotkey("enter").ok()
    }

    /// Searches all open desktop browser windows (Dia/Arc/Chrome/Edge/Brave/Firefox) for an
    /// already-open tab matching `query`, known site aliases, or remembered `MemoryStore` tab titles.
    /// Direct tab-title & active-window-title matches ALWAYS take priority over memory-recalled aliases.
    /// If found, focuses/restores that browser window and activates that exact tab via UIA
    /// (`SelectionItemPattern::Select` / `InvokePattern::Invoke`) without opening a duplicate tab!
    async fn try_activate_existing_tab(
        &self,
        query: &str,
        url_hint: Option<&str>,
        by_keys: bool,
        cancel: Option<&SteeringHub>,
    ) -> Option<(WindowInfo, BrowserTab)> {
        let (direct_candidates, memory_candidates) =
            self.build_tab_search_candidates(query, url_hint);
        if direct_candidates.is_empty() && memory_candidates.is_empty() {
            return None;
        }
        let mut wins = self.uia.list_windows().await.ok()?;
        wins.retain(|w| buadive_uia::is_browser_process(&w.process_name));
        // Check foreground browser window first
        wins.sort_by_key(|w| !w.is_foreground);

        let mut all_tabs: Vec<(WindowInfo, BrowserTab)> = Vec::new();
        let mut fallback_title_win: Option<(usize, WindowInfo)> = None;
        let mut unreadable: Vec<WindowInfo> = Vec::new();
        for win in wins {
            // Also check the browser's live window title directly so even if an occluded/minimized
            // WinUI browser returns 0 tabs from `list_browser_tabs`, an active matching tab STILL matches!
            let wscore = buadive_uia::score_browser_tab_match(&win.title, &direct_candidates);
            if wscore > 0
                && fallback_title_win
                    .as_ref()
                    .is_none_or(|(bs, _)| wscore > *bs)
            {
                fallback_title_win = Some((wscore, win.clone()));
            }
            // A busy browser may take seconds to answer. Opening the page is faster than that.
            let tabs = tokio::time::timeout(Duration::from_millis(1200), self.uia.list_browser_tabs(win.hwnd))
                .await.ok().and_then(Result::ok).unwrap_or_default();
            if tabs.is_empty() {
                unreadable.push(win.clone());
            }
            all_tabs.extend(tabs.into_iter().map(|tab| (win.clone(), tab)));
        }

        // Pass 1: Direct match against live tab titles (or the active tab's browser window title,
        // e.g. Dia tab "(39) lofi music" whose window title is "Main: (39) lofi music - YouTube").
        let mut best: Option<(usize, WindowInfo, BrowserTab)> = None;
        for (win, tab) in &all_tabs {
            let mut score = buadive_uia::score_browser_tab_match(&tab.title, &direct_candidates);
            if score == 0 && tab.is_selected {
                let win_score =
                    buadive_uia::score_browser_tab_match(&win.title, &direct_candidates);
                if win_score > 0 {
                    score = win_score.min(72);
                }
            }
            if score > 0 && best.as_ref().is_none_or(|(bs, _, _)| score > *bs) {
                best = Some((score, win.clone(), tab.clone()));
            }
        }

        // Pass 2: Memory-recalled tab titles (e.g. "youtube" -> "(39) lofi music" from recent-tabs.json)
        if best.is_none() && !memory_candidates.is_empty() {
            for (win, tab) in &all_tabs {
                let score = buadive_uia::score_browser_tab_match(&tab.title, &memory_candidates);
                if score > 0 && best.as_ref().is_none_or(|(bs, _, _)| score > *bs) {
                    best = Some((score, win.clone(), tab.clone()));
                }
            }
        }

        // Pass 3: Fallback to browser window whose live title already matches (e.g. occluded Dia window)
        if best.is_none() {
            if let Some((wscore, win)) = fallback_title_win {
                let tab = BrowserTab {
                    title: win.title.clone(),
                    is_selected: true,
                    hwnd: win.hwnd,
                    process_name: win.process_name.clone(),
                };
                best = Some((wscore, win, tab));
            }
        }

        let wanted: Vec<String> = direct_candidates.into_iter().chain(memory_candidates).collect();
        if best.is_none() && by_keys {
            let front = front_app_window();
            for win in unreadable.into_iter().take(2) {
                if let Some(title) = find_tab_by_keys(win.hwnd, &wanted, cancel).await {
                    self.memory.record_visit(url_hint, &title, &title, &win.process_name);
                    let tab = BrowserTab {
                        title,
                        is_selected: true,
                        hwnd: win.hwnd,
                        process_name: win.process_name.clone(),
                    };
                    return Some((win, tab));
                }
            }
            if let Some(front) = front {
                let _ = focus_window_by_hwnd(front);
            }
        }
        let (_, win, tab) = best?;
        let was_minimized = win.is_minimized;
        let _ = manage_window_hwnd(win.hwnd, WindowAction::Focus);
        if was_minimized {
            tokio::time::sleep(Duration::from_millis(80)).await;
        }
        if !tab.is_selected {
            let activated = self
                .uia
                .activate_browser_tab(win.hwnd, vec![tab.title.clone()])
                .await;
            tokio::time::sleep(Duration::from_millis(80)).await;
            // The list can name a tab that the browser refuses to select this way.
            if !matches!(activated, Ok(Some(_))) {
                find_tab_by_keys(win.hwnd, &[tab.title.clone()], cancel).await?;
            }
        }
        // Read the POST-switch window title so recent-tabs.json ALWAYS pairs `tab.title` with
        // its own live window title (e.g. "(39) lofi music" <-> "Main: (39) lofi music - YouTube")
        // and NEVER pollutes it with the previous tab's title!
        let fresh_win_title = self
            .uia
            .list_windows()
            .await
            .ok()
            .and_then(|ws| ws.into_iter().find(|w| w.hwnd == win.hwnd))
            .map(|w| w.title)
            .filter(|t| t != &win.title || tab.is_selected)
            .unwrap_or_else(|| tab.title.clone());
        self.memory
            .record_visit(url_hint, &tab.title, &fresh_win_title, &win.process_name);
        Some((win, tab))
    }

    fn build_tab_search_candidates(
        &self,
        query: &str,
        url_hint: Option<&str>,
    ) -> (Vec<String>, Vec<String>) {
        let mut direct: Vec<String> = Vec::new();
        let mut memory: Vec<String> = Vec::new();
        let push_unique = |list: &mut Vec<String>, s: &str| {
            let t = s.trim();
            if t.len() >= 2 && !list.iter().any(|x| x.eq_ignore_ascii_case(t)) {
                list.push(t.to_string());
            }
        };

        let q_low = query.trim().to_ascii_lowercase();
        push_unique(&mut direct, &q_low);
        for alias in site_tab_title_aliases(&q_low) {
            push_unique(&mut direct, alias);
        }
        for remembered in self.memory.lookup_recent_tab_titles(&q_low) {
            if !direct.iter().any(|d| d.eq_ignore_ascii_case(&remembered)) {
                push_unique(&mut memory, &remembered);
            }
        }
        if let Some(url) = url_hint {
            if let Some(site_key) = site_key_from_url(url) {
                push_unique(&mut direct, &site_key);
                for alias in site_tab_title_aliases(&site_key) {
                    push_unique(&mut direct, alias);
                }
                for remembered in self.memory.lookup_recent_tab_titles(&site_key) {
                    if !direct.iter().any(|d| d.eq_ignore_ascii_case(&remembered)) {
                        push_unique(&mut memory, &remembered);
                    }
                }
            }
            for remembered in self.memory.lookup_recent_tab_titles(url) {
                if !direct.iter().any(|d| d.eq_ignore_ascii_case(&remembered)) {
                    push_unique(&mut memory, &remembered);
                }
            }
        }
        (direct, memory)
    }
}

/// Goes through the tabs with Ctrl+1 to Ctrl+9, for a browser that does not list them. Every
/// step checks that the browser is still in front, so the keys never reach another app.
async fn find_tab_by_keys(hwnd: isize, wanted: &[String], cancel: Option<&SteeringHub>) -> Option<String> {
    focus_window_by_hwnd(hwnd).ok()?;
    tokio::time::sleep(Duration::from_millis(80)).await;
    let start = window_title(hwnd);
    let show = |n: u8| async move {
        if cancel.is_some_and(|h| h.is_cancelled()) || foreground_window_rect()?.0 != hwnd {
            return None;
        }
        let before = window_title(hwnd);
        send_hotkey(&format!("ctrl+{n}")).ok()?;
        for _ in 0..10 {
            tokio::time::sleep(Duration::from_millis(25)).await;
            if window_title(hwnd) != before {
                break;
            }
        }
        Some(window_title(hwnd))
    };
    walk_tabs(&start, show, |title| buadive_uia::score_browser_tab_match(title, wanted) > 0).await
}

/// Shows tabs 1 to 8 and then the last one until a title fits. Otherwise returns to the first tab
/// that has the title seen at the start.
async fn walk_tabs<F: std::future::Future<Output = Option<String>>>(
    start: &str, show: impl Fn(u8) -> F, fits: impl Fn(&str) -> bool,
) -> Option<String> {
    let mut home = None;
    for n in 1..=9 {
        let title = show(n).await?;
        if fits(&title) {
            return Some(title);
        }
        if home.is_none() && title == start {
            home = Some(n);
        }
    }
    show(home?).await;
    None
}

/// Where a chat or music app also lives on the web, for a PC without the app itself.
fn web_version(app_low: &str) -> Option<&'static str> {
    match app_low {
        "discord" => Some("https://discord.com/app"),
        "spotify" => Some("https://open.spotify.com/"),
        "slack" => Some("https://app.slack.com/client"),
        "whatsapp" => Some("https://web.whatsapp.com/"),
        _ => None,
    }
}

fn extract_hotkey_string(args: &Value) -> String {
    let val = args
        .get("keys")
        .or_else(|| args.get("key"))
        .or_else(|| args.get("combo"));
    match val {
        Some(Value::String(s)) => s.trim().to_string(),
        Some(Value::Array(arr)) => arr
            .iter()
            .filter_map(|v| v.as_str().map(str::trim).filter(|s| !s.is_empty()))
            .collect::<Vec<_>>()
            .join("+"),
        _ => String::new(),
    }
}

fn short_label(s: &str, max_chars: usize) -> String {
    let t = s.trim();
    if t.chars().count() <= max_chars {
        t.to_string()
    } else {
        format!("{}…", t.chars().take(max_chars.saturating_sub(1)).collect::<String>())
    }
}

fn is_channel(snap: &UiSnapshot) -> bool {
    snap.nodes.iter().any(|n| n.role == "doc" && n.value.as_deref().is_some_and(|url|
        url.starts_with("https://www.youtube.com/@") && url.contains("/videos")))
}

fn is_youtube_search(snap: &UiSnapshot) -> bool {
    snap.nodes.iter().any(|n| {
        n.role == "doc"
            && n.value
                .as_deref()
                .is_some_and(|url| url.contains("youtube.com/results?"))
    })
}

fn first_video(snap: &UiSnapshot) -> Option<&str> {
    snap.nodes.iter().find(|n| n.role == "link" && n.value.as_deref().is_some_and(|v|
        v.starts_with("https://www.youtube.com/watch?"))).map(|n| n.name.as_str())
}

fn channel_loading(snap: &UiSnapshot) -> bool {
    is_channel(snap) && first_video(snap).is_none()
}

#[derive(Debug, Clone)]
struct LastBrowser {
    exe: String,
    /// 0 when its window was not open yet.
    hwnd: isize,
    /// The site just opened there.
    site: Option<String>,
    at: Instant,
}

/// The program behind a browser's name.
fn browser_exe(app_low: &str) -> Option<&'static str> {
    Some(match app_low {
        "brave" | "brave browser" => "brave.exe",
        "chrome" | "google chrome" => "chrome.exe",
        "edge" | "msedge" | "microsoft edge" => "msedge.exe",
        "firefox" | "mozilla firefox" => "firefox.exe",
        "opera" | "opera gx" => "opera.exe",
        "vivaldi" => "vivaldi.exe",
        _ => return None,
    })
}

fn is_reuse_window_app(app_low: &str) -> bool {
    [
        "blender", "spotify", "discord", "slack", "obsidian", "notion", "figma", "dia", "chrome",
        "edge", "msedge", "firefox", "brave", "arc", "teams", "steam", "obs",
    ]
    .iter()
    .any(|k| app_low == *k)
}

/// Whether this window is that program already. Some are known to put anything in their title;
/// for the others the program's own name, or a title that ends in "- Name", is asked for.
fn is_window_of(app_low: &str, title: &str, process: &str) -> bool {
    let (title, process) = (title.trim().to_lowercase(), process.to_ascii_lowercase());
    if title.is_empty() {
        return false;
    }
    if is_reuse_window_app(app_low) {
        return title.contains(app_low) || process.contains(app_low);
    }
    let stem = process.trim_end_matches(".exe");
    let joined = app_low.replace(' ', "");
    stem == joined.trim_end_matches(".exe")
        || title == app_low
        || !buadive_uia::is_browser_process(&process) && title.ends_with(&format!(" - {app_low}"))
}

fn is_slow_launch_app(app_low: &str) -> bool {
    ["blender", "capcut", "gimp", "krita", "photoshop", "obs", "unity", "unreal"]
        .iter()
        .any(|k| app_low.contains(k))
}

fn is_self_target_query(q: &str) -> bool {
    let compact: String = q
        .trim()
        .to_ascii_lowercase()
        .chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .collect();
    matches!(compact.as_str(), "buadive" | "buadiveexe" | "buadivecomputer")
}

/// Returns a site-matching query when `open_url` targets a root app/site homepage that should
/// switch to an already-open tab instead of spawning a duplicate tab (unless `new_tab: true`).
/// Addresses that make something new each time they are opened.
fn creates_document(url: &str) -> bool {
    host_of(url).ends_with(".new")
}

fn host_of(url: &str) -> String {
    let rest = url.trim().split_once("://").map_or(url.trim(), |(_, rest)| rest);
    let host = rest.split(['/', '?', '#']).next().unwrap_or("").rsplit('@').next().unwrap_or("");
    host.split(':').next().unwrap_or("").trim_start_matches("www.").to_ascii_lowercase()
}

/// The address of the page in a browser window, from the page itself or the address bar.
fn page_address(snap: &UiSnapshot) -> Option<&str> {
    let is_address = |v: &str| !v.contains(char::is_whitespace) && host_of(v).contains('.');
    let value = |role: &str| {
        snap.nodes.iter()
            .filter(|n| n.role == role && (role == "doc" || n.rect.top < snap.window.rect.top + 150))
            .filter_map(|n| n.value.as_deref().map(str::trim))
            .find(|v| is_address(v))
    };
    value("doc").or_else(|| value("edit"))
}

/// Whether loading `url` in the tab in front replaces nothing but a page of the same site.
fn tab_can_show(address: Option<&str>, title: &str, url: &str, site: &str) -> bool {
    let Some(address) = address else {
        let blank = ["new tab", "nova guia", "nova aba"].iter().any(|t| title.to_lowercase().starts_with(t));
        let names: Vec<String> = std::iter::once(site).chain(site_tab_title_aliases(site).iter().copied()).map(str::to_owned).collect();
        return blank || site != "google" && buadive_uia::score_browser_tab_match(title, &names) > 0;
    };
    let (now, wanted) = (host_of(address), host_of(url));
    // Google's apps share a domain, but a search must not replace an open document.
    let same_family = |a: &str, b: &str| !a.contains("google.") && a.ends_with(&format!(".{b}"));
    site_key_from_url(address).as_deref() == Some(site) || same_family(&now, &wanted) || same_family(&wanted, &now)
}

/// Whether the tab already shows `url`. Sites add parameters of their own, so only the ones
/// asked for must match.
fn same_page(now: &str, url: &str) -> bool {
    let split = |u: &str| {
        let rest = u.trim().split_once("://").map_or(u.trim(), |(_, r)| r).split('#').next().unwrap_or("").to_string();
        let (path, query) = rest.split_once('?').map_or((rest.clone(), String::new()), |(p, q)| (p.to_string(), q.to_string()));
        let path = path.trim_start_matches("www.").trim_end_matches('/').to_ascii_lowercase();
        let query: Vec<String> = query.split('&').filter(|p| !p.is_empty()).map(|p| p.replace("%20", "+").to_ascii_lowercase()).collect();
        (path, query)
    };
    let ((path, has), (wanted_path, wants)) = (split(now), split(url));
    path == wanted_path && wants.iter().all(|p| has.contains(p)) && (!wants.is_empty() || has.is_empty())
}

fn reusable_tab_query_for_url(url: &str, args: &Value) -> Option<String> {
    if args.get("new_tab").and_then(|v| v.as_bool()) == Some(true) {
        return None;
    }
    let trimmed = url.trim();
    let lower = trimmed.to_ascii_lowercase();
    // Never reuse a tab for explicit "create new" domains, search queries, or specific deep pages
    if lower.contains('?')
        || lower.contains("docs.new")
        || lower.contains("sheets.new")
        || lower.contains("slides.new")
        || lower.contains("forms.new")
        || lower.contains("meet.new")
        || lower.contains("cal.new")
        || lower.contains("repo.new")
    {
        return None;
    }
    let after_scheme = trimmed.split_once("://").map_or(trimmed, |(_, r)| r);
    let path = after_scheme
        .split_once('/')
        .map_or("", |(_, p)| p.trim_matches('/'));
    // Allow root homepages ("", "/", "/feed", "/home") to reuse existing tabs; let deep URLs open directly
    if !path.is_empty() && !matches!(path.to_ascii_lowercase().as_str(), "home" | "feed" | "app") {
        return None;
    }
    site_key_from_url(trimmed)
}

fn site_key_from_url(url: &str) -> Option<String> {
    let after_scheme = url.trim().split_once("://").map_or(url.trim(), |(_, r)| r);
    let host = after_scheme
        .split(['/', '?', '#'])
        .next()?
        .rsplit('@')
        .next()?
        .split(':')
        .next()?
        .trim()
        .trim_start_matches("www.")
        .to_ascii_lowercase();
    if host.is_empty() || !host.contains('.') {
        return None;
    }
    match host.as_str() {
        "web.whatsapp.com" | "whatsapp.com" => Some("whatsapp".into()),
        "mail.google.com" => Some("gmail".into()),
        "docs.google.com" => Some("google docs".into()),
        "sheets.google.com" => Some("google sheets".into()),
        "slides.google.com" => Some("google slides".into()),
        "drive.google.com" => Some("google drive".into()),
        "calendar.google.com" => Some("google calendar".into()),
        "gemini.google.com" => Some("gemini".into()),
        "youtube.com" | "m.youtube.com" => Some("youtube".into()),
        "x.com" | "twitter.com" => Some("twitter".into()),
        "github.com" => Some("github".into()),
        "excalidraw.com" => Some("excalidraw".into()),
        "linkedin.com" => Some("linkedin".into()),
        "chess.com" => Some("chess".into()),
        "krillion.io" => Some("krillion".into()),
        "chatgpt.com" => Some("chatgpt".into()),
        "claude.ai" => Some("claude".into()),
        "figma.com" => Some("figma".into()),
        "notion.so" => Some("notion".into()),
        "reddit.com" => Some("reddit".into()),
        "netflix.com" => Some("netflix".into()),
        "twitch.tv" => Some("twitch".into()),
        "instagram.com" => Some("instagram".into()),
        "perplexity.ai" => Some("perplexity".into()),
        "g1.globo.com" => Some("g1".into()),
        other => {
            // "pt.wikipedia.org" and "m.uol.com.br": the language and the like are not the name.
            const BEFORE: &[&str] = &["pt", "en", "es", "fr", "de", "it", "ja", "br", "us", "uk", "m", "web", "app", "open", "ww2", "www2", "pt-br", "en-us"];
            let labels: Vec<&str> = other.split('.').map(str::trim).collect();
            let label = if labels.len() > 2 && BEFORE.contains(&labels[0]) { labels[1] } else { labels[0] };
            (label.len() >= 3 && !BEFORE.contains(&label) && !matches!(label, "com" | "org" | "net" | "gov")).then(|| label.to_string())
        }
    }
}

fn site_tab_title_aliases(key: &str) -> &'static [&'static str] {
    match key {
        "whatsapp" | "whats app" => &["whatsapp"],
        "youtube" | "you tube" | "yt" => &["youtube"],
        "gmail" | "google mail" => &["gmail", "inbox"],
        "x" | "twitter" => &["/ x", "twitter"],
        "github" | "git hub" => &["github"],
        "excalidraw" => &["excalidraw"],
        "linkedin" | "linked in" => &["linkedin"],
        "chess" | "chess.com" => &["chess"],
        "krillion" | "krillian" => &["krillion"],
        "chatgpt" | "chat gpt" => &["chatgpt"],
        "claude" => &["claude"],
        "gemini" => &["gemini"],
        "google docs" | "docs" => &["google docs"],
        "google drive" | "drive" => &["google drive"],
        "google calendar" | "calendar" => &["google calendar"],
        _ => &[],
    }
}

fn is_web_browser_process(process_name: &str) -> bool {
    let p = process_name.to_ascii_lowercase();
    ["dia", "chrome", "msedge", "arc", "brave", "firefox", "opera", "vivaldi", "zen"]
        .iter()
        .any(|k| p.contains(k))
}

/// How far beside a button a click may land and still mean it, in pixels.
const NEAR_MISS: i32 = 12;

fn is_chromium_or_browser(process_name: &str) -> bool {
    let p = process_name.to_ascii_lowercase();
    [
        "chrome", "msedge", "dia", "arc", "brave", "firefox", "opera", "vivaldi", "electron",
        "t3 code", "code.exe", "discord", "spotify", "slack", "notion", "obsidian", "figma",
    ]
    .iter()
    .any(|k| p.contains(k))
}

fn is_3d_viewport_app(snap: &UiSnapshot) -> bool {
    let proc = snap.window.process_name.to_ascii_lowercase();
    let title = snap.window.title.to_ascii_lowercase();
    [
        "blender",
        "maya",
        "houdini",
        "cinema",
        "unity",
        "unreal",
        "godot",
        "fusion",
        "solidworks",
        "freecad",
        "zbrush",
        "nomad",
        "3dsmax",
    ]
    .iter()
    .any(|k| proc.contains(k) || title.contains(k))
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct ParsedDragRequest {
    fx: i32,
    fy: i32,
    tx: i32,
    ty: i32,
    button: MouseButton,
    modifiers: Option<String>,
    hold_ms: Option<u64>,
    step_ms: Option<u64>,
    steps: Option<i32>,
    relative: bool,
    is_3d: bool,
}

fn parse_drag_request(args: &Value, last_snap: Option<&UiSnapshot>) -> Result<ParsedDragRequest> {
    let is_3d = last_snap.is_some_and(is_3d_viewport_app);
    let explicit_from = args
        .get("from_x")
        .or_else(|| args.get("start_x"))
        .or_else(|| args.get("x"))
        .and_then(|v| v.as_i64())
        .zip(
            args.get("from_y")
                .or_else(|| args.get("start_y"))
                .or_else(|| args.get("y"))
                .and_then(|v| v.as_i64()),
        );
    let (fx, fy) = if let Some((x, y)) = explicit_from {
        (x as i32, y as i32)
    } else if let Some(pt) = last_snap.and_then(viewport_hover_point) {
        pt
    } else if let Some(snap) = last_snap {
        snap.window.rect.center()
    } else if let Some((_, l, t, r, b)) = foreground_window_rect() {
        ((l + r) / 2, (t + b) / 2)
    } else {
        return Err(anyhow!("drag requires from_x/from_y or an active window"));
    };

    let explicit_to = args
        .get("to_x")
        .or_else(|| args.get("end_x"))
        .and_then(|v| v.as_i64())
        .zip(
            args.get("to_y")
                .or_else(|| args.get("end_y"))
                .and_then(|v| v.as_i64()),
        );
    let has_dx_dy = args.get("dx").is_some() || args.get("dy").is_some();
    let (tx, ty) = if let Some((x, y)) = explicit_to {
        (x as i32, y as i32)
    } else if has_dx_dy {
        let dx = args.get("dx").and_then(|v| v.as_i64()).unwrap_or(0) as i32;
        let dy = args.get("dy").and_then(|v| v.as_i64()).unwrap_or(0) as i32;
        (fx + dx, fy + dy)
    } else {
        return Err(anyhow!("drag requires to_x/to_y or dx/dy"));
    };

    let explicit_button = args
        .get("button")
        .or_else(|| args.get("mouse_button"))
        .and_then(|v| v.as_str())
        .map(MouseButton::from_str_loose);
    let button = explicit_button.unwrap_or_else(|| {
        if is_3d && explicit_from.is_none() && has_dx_dy {
            MouseButton::Middle
        } else {
            MouseButton::Left
        }
    });

    let modifiers = args
        .get("modifiers")
        .or_else(|| args.get("modifier"))
        .and_then(|v| v.as_str())
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());

    let relative = args
        .get("relative")
        .and_then(|v| v.as_bool())
        .unwrap_or_else(|| button == MouseButton::Middle || (is_3d && modifiers.is_some()));

    let hold_ms = args
        .get("hold_ms")
        .and_then(|v| v.as_u64())
        .or(if is_3d { Some(36) } else { None });
    let steps = args
        .get("steps")
        .and_then(|v| v.as_i64())
        .map(|v| v as i32);
    let step_ms = if let Some(dur) = args.get("duration_ms").and_then(|v| v.as_u64()) {
        let s = steps.unwrap_or(28).max(4) as u64;
        Some((dur / s).clamp(2, 50))
    } else if is_3d {
        Some(8)
    } else {
        None
    };

    Ok(ParsedDragRequest {
        fx,
        fy,
        tx,
        ty,
        button,
        modifiers,
        hold_ms,
        step_ms,
        steps,
        relative,
        is_3d,
    })
}

/// For hover-routed creative / 3D apps (Blender GHOST 3D viewport, Krita, Figma, Excalidraw),
/// return the main viewport center so keyboard shortcuts route reliably into the canvas
/// even when the user's physical cursor is on another monitor or near the Dynamic Notch.
fn viewport_hover_point(snap: &UiSnapshot) -> Option<(i32, i32)> {
    let r = snap.window.rect;
    let w = r.right - r.left;
    let h = r.bottom - r.top;
    if w < 120 || h < 120 {
        return None;
    }
    let proc = snap.window.process_name.to_ascii_lowercase();
    let title = snap.window.title.to_ascii_lowercase();
    if proc.contains("blender") || title.contains("blender") {
        // Blender's 3D Viewport sits slightly left-of-center because Outliner + Properties sit on the right.
        return Some((r.left + (w * 42) / 100, r.top + (h * 46) / 100));
    }
    let hover_canvas = [
        "excalidraw", "figma", "tldraw", "miro", "canva", "whiteboard", "krita", "photoshop",
        "photopea", "gimp", "illustrator", "maya", "houdini", "cinema", "unity", "unreal",
        "godot", "mspaint", "paint", "draw.io", "diagrams.net",
    ]
    .iter()
    .any(|k| proc.contains(k) || title.contains(k));
    if hover_canvas {
        Some(r.center())
    } else {
        None
    }
}

fn parse_points_array(val: &Value) -> Vec<(i32, i32)> {
    let Some(arr) = val.as_array() else {
        return Vec::new();
    };
    arr.iter()
        .filter_map(|pt| {
            if let Some(pair) = pt.as_array() {
                if pair.len() >= 2 {
                    return Some((pair[0].as_i64()? as i32, pair[1].as_i64()? as i32));
                }
            }
            Some((pt.get("x")?.as_i64()? as i32, pt.get("y")?.as_i64()? as i32))
        })
        .collect()
}

/// Recenter out-of-bounds geometry on new blank paper only. Use one transform
/// for every stroke so wheel centers and shared edges stay aligned.
pub(crate) fn fit_paper(args: &mut Value, [l,t,r,b]: [i32;4]) {
    let Ok(mut lines) = parse_draw_strokes_args(args) else { return };
    let mut bounds = [i32::MAX, i32::MAX, i32::MIN, i32::MIN];
    for &(x,y) in lines.iter().flatten() {
        bounds = [bounds[0].min(x),bounds[1].min(y),bounds[2].max(x),bounds[3].max(y)];
    }
    let [x0,y0,x1,y1] = bounds;
    if x0 >= l && y0 >= t && x1 <= r && y1 <= b { return; }
    let w = (x1 as f64 - x0 as f64).max(1.);
    let h = (y1 as f64 - y0 as f64).max(1.);
    let k = (0.88 * ((r-l) as f64/w).min((b-t) as f64/h)).min(1.);
    for (x,y) in lines.iter_mut().flatten() {
        *x = (((l+r) as f64 + k*(2.* *x as f64-x0 as f64-x1 as f64))*0.5).round() as i32;
        *y = (((t+b) as f64 + k*(2.* *y as f64-y0 as f64-y1 as f64))*0.5).round() as i32;
    }
    // The points already include tessellated circles and arcs.
    let smooth = args["smooth"].as_bool().unwrap_or(true);
    *args = serde_json::json!({"strokes":lines,"smooth":smooth});
}

#[test]
fn keeps_an_oversized_sketch_inside_blank_paper() {
    let mut args = serde_json::json!({"strokes":[[[100,100],[1500,500]]],"smooth":false});
    fit_paper(&mut args, [800,600,1800,1200]);
    let points = parse_draw_strokes_args(&args).unwrap();
    assert!(points[0].iter().all(|&(x,y)| x>800 && x<1800 && y>600 && y<1200));
    assert_eq!(points[0][0].0+points[0][1].0,2600);
}

pub(crate) fn parse_draw_strokes_args(args: &Value) -> Result<Vec<Vec<(i32, i32)>>> {
    let mut strokes: Vec<Vec<(i32, i32)>> = Vec::new();

    if let Some(raw_strokes) = args.get("strokes").and_then(|v| v.as_array()) {
        for s in raw_strokes {
            let pts = if let Some(inner) = s.get("points") {
                parse_points_array(inner)
            } else {
                parse_points_array(s)
            };
            if pts.len() >= 2 {
                strokes.push(pts);
            }
        }
    }

    if let Some(pts_val) = args.get("points") {
        let pts = parse_points_array(pts_val);
        if pts.len() >= 2 {
            strokes.push(pts);
        }
    }

    if let Some(shapes) = args.get("shapes").and_then(|v| v.as_array()) {
        for sh in shapes {
            let kind = sh
                .get("type")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_ascii_lowercase();
            match kind.as_str() {
                "circle" | "oval" | "ellipse" => {
                    let cx = sh.get("cx").or_else(|| sh.get("x")).and_then(|v| v.as_i64()).unwrap_or(0) as i32;
                    let cy = sh.get("cy").or_else(|| sh.get("y")).and_then(|v| v.as_i64()).unwrap_or(0) as i32;
                    let rx = sh.get("rx").or_else(|| sh.get("r")).or_else(|| sh.get("radius")).and_then(|v| v.as_i64()).unwrap_or(40) as i32;
                    let ry = sh.get("ry").and_then(|v| v.as_i64()).map(|v| v as i32).unwrap_or(rx);
                    let segs = sh.get("segments").and_then(|v| v.as_u64()).unwrap_or(32) as usize;
                    strokes.push(generate_ellipse_points(cx, cy, rx.abs().max(4), ry.abs().max(4), segs));
                }
                "arc" => {
                    let cx = sh.get("cx").or_else(|| sh.get("x")).and_then(|v| v.as_i64()).unwrap_or(0) as i32;
                    let cy = sh.get("cy").or_else(|| sh.get("y")).and_then(|v| v.as_i64()).unwrap_or(0) as i32;
                    let rx = sh.get("rx").or_else(|| sh.get("r")).or_else(|| sh.get("radius")).and_then(|v| v.as_i64()).unwrap_or(40) as i32;
                    let ry = sh.get("ry").and_then(|v| v.as_i64()).map(|v| v as i32).unwrap_or(rx);
                    let start_deg = sh.get("start_deg").and_then(|v| v.as_f64()).unwrap_or(180.0);
                    let end_deg = sh.get("end_deg").and_then(|v| v.as_f64()).unwrap_or(360.0);
                    let segs = sh.get("segments").and_then(|v| v.as_u64()).unwrap_or(20) as usize;
                    strokes.push(generate_arc_points(cx, cy, rx.abs().max(4), ry.abs().max(4), start_deg, end_deg, segs));
                }
                // Also given by its corners. Without them it would start at (0,0), off the canvas.
                "rect" | "rectangle" | "box" | "square" if sh.get("points").is_some_and(|p| parse_points_array(p).len() >= 2) => {
                    let mut pts = parse_points_array(&sh["points"]);
                    if let [(x0, y0), (x1, y1)] = pts[..] {
                        pts = vec![(x0, y0), (x1, y0), (x1, y1), (x0, y1)];
                    }
                    if pts.first() != pts.last() {
                        pts.push(pts[0]);
                    }
                    strokes.push(pts);
                }
                "rect" | "rectangle" | "box" => {
                    let x = sh.get("x").and_then(|v| v.as_i64()).unwrap_or(0) as i32;
                    let y = sh.get("y").and_then(|v| v.as_i64()).unwrap_or(0) as i32;
                    let w = sh.get("width").or_else(|| sh.get("w")).and_then(|v| v.as_i64()).unwrap_or(100) as i32;
                    let h = sh.get("height").or_else(|| sh.get("h")).and_then(|v| v.as_i64()).unwrap_or(80) as i32;
                    strokes.push(vec![(x, y), (x + w, y), (x + w, y + h), (x, y + h), (x, y)]);
                }
                "polygon" | "poly" => {
                    if let Some(p) = sh.get("points") {
                        let mut pts = parse_points_array(p);
                        if pts.len() >= 2 {
                            if pts.first() != pts.last() {
                                if let Some(first) = pts.first().copied() {
                                    pts.push(first);
                                }
                            }
                            strokes.push(pts);
                        }
                    }
                }
                "star" => {
                    let cx = sh.get("cx").or_else(|| sh.get("x")).and_then(|v| v.as_i64()).unwrap_or(0) as i32;
                    let cy = sh.get("cy").or_else(|| sh.get("y")).and_then(|v| v.as_i64()).unwrap_or(0) as i32;
                    let ro = sh.get("r_outer").or_else(|| sh.get("r")).and_then(|v| v.as_i64()).unwrap_or(50) as i32;
                    let ri = sh.get("r_inner").and_then(|v| v.as_i64()).map(|v| v as i32).unwrap_or(ro / 2);
                    let tips = sh.get("tips").or_else(|| sh.get("points")).and_then(|v| v.as_u64()).unwrap_or(5) as usize;
                    strokes.push(generate_star_points(cx, cy, ro.abs().max(6), ri.abs().max(3), tips));
                }
                "line" | "curve" | "polyline" => {
                    if let Some(p) = sh.get("points") {
                        let pts = parse_points_array(p);
                        if pts.len() >= 2 {
                            strokes.push(pts);
                        }
                    }
                }
                _ => {}
            }
        }
    }

    if strokes.is_empty() {
        return Err(anyhow!(
            "draw_strokes requires 'strokes' ([[[x,y],...]]) or 'shapes' ([{{\"type\":\"circle|arc|rect|polygon|star\",...}}])"
        ));
    }
    Ok(strokes)
}

// Non-spatial actions appear near the upper-left of the active window, away from the notch.
fn action_anchor(snap: Option<&UiSnapshot>) -> (i32, i32) {
    let bounds = snap.map(|s| &s.window).filter(|w| !w.is_minimized && !w.rect.is_empty())
        .map(|w| (w.rect.left, w.rect.top, w.rect.right, w.rect.bottom))
        .or_else(|| foreground_window_rect().map(|(_, l, t, r, b)| (l, t, r, b)));
    bounds.map_or((96, 144), |(l, t, r, b)| {
        (l + ((r - l) / 4).min(96), t + ((b - t) / 3).min(154))
    })
}

/// Computes a clean, chrome-free content/canvas crop region for Paint, Blender 3D Viewport,
/// or browser web canvases (Excalidraw/Figma/whiteboards) without hardcoding screen sizes.
/// The part of the screen that an action works in. A whole page is no reason to step aside.
fn working_area(tool: &str, args: &Value, snap: Option<&UiSnapshot>) -> Option<(i32, i32, i32, i32)> {
    let around = |x: i64, y: i64, by: i32| (x as i32 - by, y as i32 - by, x as i32 + by, y as i32 + by);
    let small = |r: (i32, i32, i32, i32)| (r.3 - r.1 < 260 && r.2 > r.0).then_some(r);
    let node = snap.and_then(|s| s.find_node(args["id"].as_str(), args["name"].as_str())).map(|n| (n.rect.left, n.rect.top, n.rect.right, n.rect.bottom));
    match tool {
        "click" | "toggle" | "select" | "expand" => args["x"].as_i64().zip(args["y"].as_i64()).map(|(x, y)| around(x, y, 60)).or(node),
        "type_text" | "clipboard_write" => node.and_then(small).or_else(caret_area).or_else(|| snap.and_then(typing_area)),
        "draw_strokes" => crate::drawing::bounds(parse_draw_strokes_args(args).ok()?.iter().flatten()),
        "drag" | "drag_drop" => args["from_x"].as_i64().zip(args["from_y"].as_i64()).map(|(x, y)| around(x, y, 80)),
        _ => None,
    }
}

/// The field with the keyboard focus, unless it fills the window.
fn typing_area(snap: &UiSnapshot) -> Option<(i32, i32, i32, i32)> {
    snap.nodes.iter().find(|n| n.has_focus && matches!(n.role.as_str(), "edit" | "combo"))
        .map(|n| (n.rect.left, n.rect.top, n.rect.right, n.rect.bottom)).filter(|r| r.3 - r.1 < 260)
}

/// Before writing a reply: keep clear of where the user or the agent types.
pub(crate) fn clear_for_reply(snap: Option<&UiSnapshot>) {
    if let Some(area) = caret_area().or_else(|| snap.and_then(typing_area)) {
        buadive_cursor::reply::keep_clear(&[area]);
    }
}

/// A full-size picture of part of the screen, for finding drawings again.
fn look(left: i32, top: i32, width: i32, height: i32) -> Option<crate::drawing::Shot> {
    if width <= 0 || height <= 0 || i64::from(width) * i64::from(height) > 6_000_000 {
        return None;
    }
    let bgra = screen_area(left, top, width, height)?;
    Some(crate::drawing::Shot { left, top, width, height, bgra })
}

/// Colors of the classic Paint ribbon with their screen positions, first row and then second.
/// Paint's colors in the order of its palette: ten above, ten below.
const PALETTE: [(&str, (u8, u8, u8)); 20] = [
    ("Black", (0, 0, 0)), ("Gray", (127, 127, 127)), ("DarkRed", (136, 0, 21)), ("Red", (237, 28, 36)), ("Orange", (255, 127, 39)),
    ("Yellow", (255, 242, 0)), ("Green", (34, 177, 76)), ("Turquoise", (0, 162, 232)), ("Indigo", (63, 72, 204)), ("Purple", (163, 73, 164)),
    ("White", (255, 255, 255)), ("LightGray", (195, 195, 195)), ("Brown", (185, 122, 87)), ("Rose", (255, 174, 201)), ("Gold", (255, 201, 14)),
    ("Cream", (239, 228, 176)), ("Lime", (181, 230, 29)), ("SkyBlue", (153, 217, 234)), ("BlueGray", (112, 146, 190)), ("Lavender", (200, 191, 231)),
];

pub(crate) fn paint_swatches(snap: &UiSnapshot) -> Option<Vec<(&'static str, (i32, i32))>> {
    let node = |name: &str| snap.nodes.iter().find(|n| n.name.starts_with(name));
    let (first, second, edit) = (node("Color 1")?, node("Color 2")?, node("Edit colors")?);
    let span = f64::from(edit.center().0 - first.center().0);
    if span < 120.0 {
        return None;
    }
    // Windows 10 puts both colors side by side, with the palette right of them. The formula below
    // is for Windows 11, where they stand one above the other. Used here, it takes the button
    // "Color 2" for black and white, and most other colors for their neighbor.
    if second.rect.left >= first.rect.right - 4 && edit.rect.left - second.rect.right > 80 {
        let (left, right) = (second.rect.right, edit.rect.left);
        let (_, middle) = second.center();
        let pitch = f64::from(right - left) / 10.0;
        let tall = (pitch * 3.0) as i32;
        let grid = buadive_cursor::screen_region(left, middle - tall / 2, right - left, tall)
            .and_then(|px| palette_grid(&px, (right - left) as usize))
            .map(|(x, step, upper, lower)| (x + f64::from(left), step, upper + f64::from(middle - tall / 2), lower + f64::from(middle - tall / 2)))
            .unwrap_or((f64::from(left) + pitch / 2.0, pitch, f64::from(middle) - pitch, f64::from(middle)));
        return Some(PALETTE.iter().enumerate().map(|(i, (name, _))| {
            (*name, ((grid.0 + grid.1 * (i % 10) as f64).round() as i32, (if i < 10 { grid.2 } else { grid.3 }).round() as i32))
        }).collect());
    }
    let lower = edit.center().1;
    let upper = lower - (f64::from((second.center().1 - first.center().1).max(20)) * 0.56).round() as i32;
    Some(PALETTE.iter().enumerate().map(|(i, (name, _))| {
        let x = f64::from(first.center().0) + span * (0.116 + 0.748 * ((i % 10) as f64 / 9.0));
        (*name, (x.round() as i32, if i < 10 { upper } else { lower }))
    }).collect())
}

/// Finds the palette in a picture by its colors: the middle of the first column, the distance
/// between columns and the middle of both rows. `None` unless enough colors agree.
fn palette_grid(px: &[(u8, u8, u8)], width: usize) -> Option<(f64, f64, f64, f64)> {
    let mut found: Vec<(f64, f64, bool)> = Vec::new();
    let mut at: Vec<(f64, f64)> = Vec::new();
    for (i, (_, color)) in PALETTE.iter().enumerate() {
        // Black, white and grays are everywhere in a ribbon.
        if matches!(i % 10, 0 | 1) {
            continue;
        }
        let near = |p: &(u8, u8, u8)| p.0.abs_diff(color.0) <= 3 && p.1.abs_diff(color.1) <= 3 && p.2.abs_diff(color.2) <= 3;
        let hits: Vec<(usize, usize)> = px.iter().enumerate().filter(|(_, p)| near(p)).map(|(n, _)| (n % width, n / width)).collect();
        let (Some(x0), Some(x1), Some(y0), Some(y1)) = (hits.iter().map(|h| h.0).min(), hits.iter().map(|h| h.0).max(), hits.iter().map(|h| h.1).min(), hits.iter().map(|h| h.1).max()) else { continue };
        // A swatch is a small full square. The same color used lately makes a second one.
        let (w, h) = (x1 - x0 + 1, y1 - y0 + 1);
        if hits.len() < 60 || w > 60 || h > 60 || hits.len() * 10 < w * h * 8 {
            continue;
        }
        found.push(((i % 10) as f64, (x0 + x1) as f64 / 2.0, i < 10));
        at.push(((x0 + x1) as f64 / 2.0, (y0 + y1) as f64 / 2.0));
    }
    let n = found.len() as f64;
    let row = |upper: bool| {
        let ys: Vec<f64> = found.iter().zip(&at).filter(|(f, _)| f.2 == upper).map(|(_, a)| a.1).collect();
        (!ys.is_empty()).then(|| ys.iter().sum::<f64>() / ys.len() as f64)
    };
    if found.len() < 6 {
        return None;
    }
    let (mx, my) = (found.iter().map(|f| f.0).sum::<f64>() / n, found.iter().map(|f| f.1).sum::<f64>() / n);
    let spread = found.iter().map(|f| (f.0 - mx).powi(2)).sum::<f64>();
    let step = found.iter().map(|f| (f.0 - mx) * (f.1 - my)).sum::<f64>() / spread;
    let start = my - step * mx;
    let fits = step.is_finite() && step >= 10.0 && found.iter().all(|f| (start + step * f.0 - f.1).abs() <= 3.0);
    let (upper, lower) = (row(true)?, row(false)?);
    (fits && lower > upper).then_some((start, step, upper, lower))
}

/// The photo that fits the hint, or else the largest one, without the parts scrolled away.
fn find_photo(images: &[UiNode], window: buadive_uia::Rect, hint: &str) -> Option<buadive_uia::Rect> {
    let hint = hint.trim().to_lowercase();
    images
        .iter()
        .filter_map(|n| {
            let r = buadive_uia::Rect {
                left: n.rect.left.max(window.left),
                top: n.rect.top.max(window.top),
                right: n.rect.right.min(window.right),
                bottom: n.rect.bottom.min(window.bottom),
            };
            let named = !hint.is_empty() && n.name.to_lowercase().contains(&hint);
            (r.width() >= 80 && r.height() >= 80).then_some((named, i64::from(r.width()) * i64::from(r.height()), r))
        })
        .max_by_key(|(named, area, _)| (*named, *area))
        .map(|(_, _, r)| r)
}

fn smart_content_crop_scope(snap: Option<&UiSnapshot>) -> Option<ScreenshotScope> {
    let snap = snap?;
    let r = snap.window.rect;
    let w = r.width();
    let h = r.height();
    if w < 120 || h < 120 {
        return None;
    }
    let proc = snap.window.process_name.to_ascii_lowercase();
    let title = snap.window.title.to_ascii_lowercase();

    // MS Paint: crop tightly to the painted (or blank) canvas (strips dark backdrop, ribbon & status bar!)
    if proc.contains("mspaint") {
        if let Ok(shot) = capture_screenshot(ScreenResolution::P360, ScreenshotScope::Window, &[]) {
            if let Some([l, t, right, b]) = shot.painted_canvas() {
                let cw = (right - l).max(80);
                let ch = (b - t).max(80);
                return Some(ScreenshotScope::Region {
                    left: l,
                    top: t,
                    width: cw,
                    height: ch,
                });
            }
        }
        return Some(ScreenshotScope::Region {
            left: r.left + (w * 19) / 100,
            top: r.top + (h * 25) / 100,
            width: (w * 62) / 100,
            height: (h * 68) / 100,
        });
    }

    // Blender: crop cleanly to the 3D Viewport (excludes Outliner, Properties & Timeline!)
    if proc.contains("blender") {
        return Some(ScreenshotScope::Region {
            left: r.left + (w * 4) / 100,
            top: r.top + (h * 11) / 100,
            width: (w * 74) / 100,
            height: (h * 75) / 100,
        });
    }

    // Browser web canvas (Excalidraw, Figma, etc.): crop to `doc` element, trimming top toolbar
    if let Some(doc) = snap.nodes.iter().find(|n| n.role == "doc" && n.rect.width() > 200) {
        let top_trim = if title.contains("excalidraw") {
            (doc.rect.height() * 11) / 100
        } else {
            0
        };
        let bottom_trim = if title.contains("excalidraw") {
            (doc.rect.height() * 8) / 100
        } else {
            0
        };
        let cw = doc.rect.width().max(80);
        let ch = (doc.rect.height() - top_trim - bottom_trim).max(80);
        return Some(ScreenshotScope::Region {
            left: doc.rect.left,
            top: doc.rect.top + top_trim,
            width: cw,
            height: ch,
        });
    }

    None
}

fn parse_region_scope(args: &Value, last_snap: Option<&UiSnapshot>) -> Option<ScreenshotScope> {
    if let Some(arr) = args.get("region").and_then(|v| v.as_array()) {
        if arr.len() >= 4 {
            let x = arr[0].as_i64()? as i32;
            let y = arr[1].as_i64()? as i32;
            let w = arr[2].as_i64()? as i32;
            let h = arr[3].as_i64()? as i32;
            if w > 4 && h > 4 {
                return Some(ScreenshotScope::Region {
                    left: x,
                    top: y,
                    width: w,
                    height: h,
                });
            }
        }
    }
    if let (Some(x), Some(y), Some(w), Some(h)) = (
        args.get("x").and_then(|v| v.as_i64()),
        args.get("y").and_then(|v| v.as_i64()),
        args.get("width").or_else(|| args.get("w")).and_then(|v| v.as_i64()),
        args.get("height").or_else(|| args.get("h")).and_then(|v| v.as_i64()),
    ) {
        if w > 4 && h > 4 {
            return Some(ScreenshotScope::Region {
                left: x as i32,
                top: y as i32,
                width: w as i32,
                height: h as i32,
            });
        }
    }
    let id = args.get("id").and_then(|v| v.as_str());
    let name = args.get("name").and_then(|v| v.as_str());
    if id.is_some() || name.is_some() {
        if let Some(node) = last_snap.and_then(|s| s.find_node(id, name)) {
            let pad = 16;
            let w = (node.rect.width() + pad * 2).max(24);
            let h = (node.rect.height() + pad * 2).max(24);
            return Some(ScreenshotScope::Region {
                left: node.rect.left - pad,
                top: node.rect.top - pad,
                width: w,
                height: h,
            });
        }
    }
    None
}

fn parse_single_annotation(obj: &Value, last_snap: Option<&UiSnapshot>) -> Option<Vec<AnnotationItem>> {
    let color = obj.get("color").and_then(|v| v.as_str()).map(|s| s.to_string());
    let label = obj
        .get("label")
        .or_else(|| obj.get("text"))
        .and_then(|v| v.as_str())
        .map(|s| s.to_string());
    let kind = obj
        .get("type")
        .and_then(|v| v.as_str())
        .unwrap_or("box")
        .to_ascii_lowercase();

    // Auto-resolve UIA element id / name into exact screen bounding box + optional pointer arrow!
    let id = obj.get("id").and_then(|v| v.as_str());
    let name = obj.get("name").and_then(|v| v.as_str());
    if id.is_some() || name.is_some() {
        if let Some(node) = last_snap.and_then(|s| s.find_node(id, name)) {
            let pad = 6;
            let x = node.rect.left - pad;
            let y = node.rect.top - pad;
            let w = (node.rect.width() + pad * 2).max(24);
            let h = (node.rect.height() + pad * 2).max(20);
            let lbl = label.or_else(|| {
                (!node.name.is_empty()).then(|| node.name.clone())
            });
            let mut out = Vec::new();
            if kind == "circle" || kind == "oval" {
                out.push(AnnotationItem::Circle {
                    cx: x + w / 2,
                    cy: y + h / 2,
                    rx: (w / 2).max(16),
                    ry: Some((h / 2).max(14)),
                    color: color.clone(),
                    label: lbl,
                });
            } else {
                out.push(AnnotationItem::Box {
                    x,
                    y,
                    width: w,
                    height: h,
                    color: color.clone(),
                    label: lbl,
                    fill_alpha: None,
                });
            }
            if obj.get("arrow").and_then(|v| v.as_bool()).unwrap_or(false) {
                out.push(AnnotationItem::Arrow {
                    from_x: x - 68,
                    from_y: y - 34,
                    to_x: x - 4,
                    to_y: y + h / 2,
                    color,
                    label: None,
                });
            }
            return Some(out);
        }
    }

    match kind.as_str() {
        "arrow" => Some(vec![AnnotationItem::Arrow {
            from_x: obj.get("from_x").or_else(|| obj.get("x1"))?.as_i64()? as i32,
            from_y: obj.get("from_y").or_else(|| obj.get("y1"))?.as_i64()? as i32,
            to_x: obj.get("to_x").or_else(|| obj.get("x2"))?.as_i64()? as i32,
            to_y: obj.get("to_y").or_else(|| obj.get("y2"))?.as_i64()? as i32,
            color,
            label,
        }]),
        "circle" | "oval" | "ellipse" => Some(vec![AnnotationItem::Circle {
            cx: obj.get("cx").or_else(|| obj.get("x"))?.as_i64()? as i32,
            cy: obj.get("cy").or_else(|| obj.get("y"))?.as_i64()? as i32,
            rx: obj.get("rx").or_else(|| obj.get("r")).or_else(|| obj.get("radius"))?.as_i64()? as i32,
            ry: obj.get("ry").and_then(|v| v.as_i64()).map(|v| v as i32),
            color,
            label,
        }]),
        "line" | "polyline" | "stroke" | "freehand" => {
            let pts = obj.get("points").map(parse_points_array).unwrap_or_default();
            if pts.len() < 2 {
                return None;
            }
            Some(vec![AnnotationItem::Line {
                points: pts,
                color,
                width: obj.get("width").and_then(|v| v.as_f64()).map(|v| v as f32),
            }])
        }
        "label" | "text" | "callout" => Some(vec![AnnotationItem::Label {
            x: obj.get("x")?.as_i64()? as i32,
            y: obj.get("y")?.as_i64()? as i32,
            text: label?,
            color,
        }]),
        _ => {
            let x = obj.get("x")?.as_i64()? as i32;
            let y = obj.get("y")?.as_i64()? as i32;
            let w = obj.get("width").or_else(|| obj.get("w"))?.as_i64()? as i32;
            let h = obj.get("height").or_else(|| obj.get("h"))?.as_i64()? as i32;
            Some(vec![AnnotationItem::Box {
                x,
                y,
                width: w,
                height: h,
                color,
                label,
                fill_alpha: obj.get("fill_alpha").and_then(|v| v.as_u64()).map(|v| v as u8),
            }])
        }
    }
}

fn parse_annotation_args(args: &Value, last_snap: Option<&UiSnapshot>) -> Result<Vec<AnnotationItem>> {
    let mut out = Vec::new();
    if let Some(items) = args.get("items").and_then(|v| v.as_array()) {
        for item in items {
            if let Some(parsed) = parse_single_annotation(item, last_snap) {
                out.extend(parsed);
            }
        }
    } else if let Some(parsed) = parse_single_annotation(args, last_snap) {
        out.extend(parsed);
    }
    if out.is_empty() {
        return Err(anyhow!(
            "annotate_screen requires 'id'/'name' (UIA target), explicit box/circle/arrow/line/label args, or 'items' array"
        ));
    }
    Ok(out)
}

#[derive(Debug, Clone)]
struct DomWatchSpec {
    wait_for_button: Option<String>,
    wait_for: Option<String>,
    wait_gone: Option<String>,
    watch_id: Option<String>,
    watch_name: Option<String>,
    watch_text: Option<String>,
    current_value: Option<String>,
}

impl DomWatchSpec {
    fn describe(&self) -> String {
        if let Some(ref s) = self.wait_for_button {
            return format!("enabled button '{s}'");
        }
        if let Some(ref s) = self.wait_for {
            return format!("appear '{s}'");
        }
        if let Some(ref s) = self.wait_gone {
            return format!("disappear '{s}'");
        }
        if let Some(ref s) = self.watch_text {
            return format!("change/new reply after '{s}'");
        }
        let target = self
            .watch_name
            .as_deref()
            .or(self.watch_id.as_deref())
            .unwrap_or("element");
        if let Some(ref cur) = self.current_value {
            format!("'{target}' change from '{cur}'")
        } else {
            format!("'{target}' change")
        }
    }
}

fn text_matches_needle(haystack: &str, needle: &str) -> bool {
    let n = needle.trim().to_ascii_lowercase();
    if n.is_empty() {
        return false;
    }
    let h = haystack.to_ascii_lowercase();
    // For short single alphanumeric words (e.g. "RARE", "PLAY", "DONE"), require word boundaries
    // so "RARE" matches "RARE · 60" but NEVER falsely matches "rarer"!
    let single_short_word = n.len() <= 7 && n.chars().all(|c| c.is_ascii_alphanumeric());
    if single_short_word {
        let bytes = h.as_bytes();
        let nb = n.as_bytes();
        let mut start = 0usize;
        while let Some(pos) = h[start..].find(&n) {
            let abs = start + pos;
            let end = abs + nb.len();
            let left_ok = abs == 0 || !bytes[abs - 1].is_ascii_alphanumeric();
            let right_ok = end == bytes.len() || !bytes[end].is_ascii_alphanumeric();
            if left_ok && right_ok {
                return true;
            }
            start = abs + 1;
        }
        return false;
    }
    h.contains(&n)
}

/// For `wait_for` (appear), skip matching the typed `value` of a focused `edit` input so
/// `type_text("Siam") -> wait(wait_for="Siam")` waits for real search results rather than
/// immediately matching the search input box itself! Still matches `edit.name` (e.g. "Your answer").
fn node_matches_wait_for(node: &UiNode, spec_pattern: &str) -> Option<String> {
    let ignore_value = node.role == "edit" && node.has_focus;
    for part in spec_pattern.split('|').map(str::trim).filter(|s| !s.is_empty()) {
        if text_matches_needle(&node.name, part)
            || (!ignore_value
                && node
                    .value
                    .as_deref()
                    .is_some_and(|v| text_matches_needle(v, part)))
            || text_matches_needle(&node.automation_id, part)
        {
            return Some(part.to_string());
        }
    }
    None
}

fn node_matches_any_needle(node: &UiNode, spec_pattern: &str) -> Option<String> {
    for part in spec_pattern.split('|').map(str::trim).filter(|s| !s.is_empty()) {
        if text_matches_needle(&node.name, part)
            || node
                .value
                .as_deref()
                .is_some_and(|v| text_matches_needle(v, part))
            || text_matches_needle(&node.automation_id, part)
        {
            return Some(part.to_string());
        }
    }
    None
}

fn node_matches_substring(node: &UiNode, needle_low: &str) -> bool {
    node_matches_any_needle(node, needle_low).is_some()
}

fn node_state_signature(node: &UiNode) -> String {
    format!(
        "{}|{}|{}",
        node.name.trim(),
        node.value.as_deref().unwrap_or("").trim(),
        node.state.as_deref().unwrap_or("").trim()
    )
}

pub(crate) fn has_semantic_dom_watch(args: &Value) -> bool {
    parse_dom_watch_spec(args, None).is_some()
}

/// How long the screen may rest without what was waited for, after it changed and if it never did.
const WATCH_RESTS: Duration = Duration::from_millis(3500);
const WATCH_NOTHING: Duration = Duration::from_millis(6000);

/// What there is to press and read, without clocks and other counters.
fn watch_look(snap: &UiSnapshot) -> Vec<String> {
    let mut names: Vec<String> = snap.nodes.iter().map(|n| n.name.chars().filter(|c| !c.is_ascii_digit()).collect::<String>()).filter(|n| !n.trim().is_empty()).collect();
    names.push(snap.window.title.chars().filter(|c| !c.is_ascii_digit()).collect());
    names
}

fn parse_explicit_cv_region(args: &Value) -> Option<(i32, i32, i32, i32)> {
    let arr = args.get("region").and_then(|v| v.as_array())?;
    if arr.len() < 4 {
        return None;
    }
    let x = arr[0].as_i64()? as i32;
    let y = arr[1].as_i64()? as i32;
    let w = arr[2].as_i64()? as i32;
    let h = arr[3].as_i64()? as i32;
    (w >= 24 && h >= 24).then_some((x, y, w, h))
}

fn chess_board_cv_region(snap: &UiSnapshot) -> Option<(i32, i32, i32, i32)> {
    let title = snap.window.title.to_ascii_lowercase();
    let doc_url = snap
        .nodes
        .iter()
        .find(|n| n.role == "doc")
        .and_then(|n| n.value.as_deref())
        .unwrap_or("")
        .to_ascii_lowercase();
    if !title.contains("chess.com")
        && !title.contains("lichess")
        && !doc_url.contains("chess.com")
        && !doc_url.contains("lichess.org")
    {
        return None;
    }
    snap.nodes
        .iter()
        .find(|n| {
            n.role == "img"
                && n.rect.width() >= 260
                && n.rect.height() >= 260
                && (n.rect.width() - n.rect.height()).abs() <= 24
        })
        .map(|n| (n.rect.left, n.rect.top, n.rect.width(), n.rect.height()))
}

fn parse_dom_watch_spec(args: &Value, last_snap: Option<&UiSnapshot>) -> Option<DomWatchSpec> {
    let get_str = |keys: &[&str]| -> Option<String> {
        keys.iter().find_map(|k| {
            args.get(*k)
                .and_then(|v| v.as_str())
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(|s| s.to_string())
        })
    };
    let get_str_or_pipe = |keys: &[&str]| -> Option<String> {
        keys.iter().find_map(|k| {
            let val = args.get(*k)?;
            if let Some(s) = val.as_str() {
                let t = s.trim();
                return (!t.is_empty()).then(|| t.to_string());
            }
            if let Some(arr) = val.as_array() {
                let joined: Vec<&str> = arr
                    .iter()
                    .filter_map(|v| v.as_str().map(str::trim).filter(|s| !s.is_empty()))
                    .collect();
                return (!joined.is_empty()).then(|| joined.join("|"));
            }
            None
        })
    };
    let wait_for_button = get_str_or_pipe(&["wait_for_button"]);
    let wait_for = get_str_or_pipe(&["wait_for", "until_appears", "appear"]);
    let wait_gone = get_str_or_pipe(&["wait_gone", "until_gone", "disappear"]);
    let watch_id = get_str(&["watch_id", "id"]);
    let watch_name = get_str(&["watch_name", "name"]);
    let watch_text = get_str(&["watch_text", "last_message"]);
    let mut current_value = get_str(&["current_value", "current", "from_value"]);

    if wait_for_button.is_none() && wait_for.is_none()
        && wait_gone.is_none()
        && watch_id.is_none()
        && watch_name.is_none()
        && watch_text.is_none()
    {
        return None;
    }

    // If caller passed watch_id/watch_name without explicit current_value, snapshot its current
    // text/value/state from `last_snap` automatically!
    if current_value.is_none() && (watch_id.is_some() || watch_name.is_some()) {
        if let Some(node) = last_snap.and_then(|s| s.find_node(watch_id.as_deref(), watch_name.as_deref())) {
            current_value = Some(node_state_signature(node));
        }
    }

    Some(DomWatchSpec {
        wait_for_button,
        wait_for,
        wait_gone,
        watch_id,
        watch_name,
        watch_text,
        current_value,
    })
}

/// Match only a unique enabled action, even if the same words appear in surrounding text.
pub(crate) fn enabled_button<'a>(snap: &'a UiSnapshot, alternatives: &str) -> Option<&'a UiNode> {
    let mut candidates = snap.nodes.iter().filter(|node| {
        node.role == "btn" && node.is_enabled && !node.name.trim().is_empty()
            && alternatives.split('|').any(|n| n.trim().eq_ignore_ascii_case(node.name.trim()))
    });
    let first = candidates.next()?;
    candidates.next().is_none().then_some(first)
}

/// A wait that the model asked for between two steps. It names a time to be safe, often three
/// seconds for a page that is there after one. A short one is for a menu and is kept as it is. A
/// long one ends once the screen has changed and rests again. A screen that did not change at all
/// may still be about to, so it gets more time. A page that is one plain color, or a window with
/// only an address to show, is waited for.
async fn wait_for_rest(longest: u64) {
    const SHORT: u64 = 900;
    const UNCHANGED: Duration = Duration::from_millis(2200);
    const STILL: Duration = Duration::from_millis(600);
    if longest <= SHORT {
        tokio::time::sleep(Duration::from_millis(longest)).await;
        return;
    }
    let begun = Instant::now();
    let mut rest: Option<(isize, crate::still::Rest)> = None;
    let mut since = Instant::now();
    let mut changed = false;
    while begun.elapsed() < Duration::from_millis(longest) {
        let shown = foreground_window_rect().and_then(|(hwnd, left, top, right, bottom)| {
            let print = buadive_cursor::ScreenPrint::capture(hwnd)?;
            // The page, without the tabs and the address bar above it, which are never plain.
            let page = (left, top + ((bottom - top) / 5).min(150), right, bottom);
            let ready = !print.is_plain(page) && !title_is_address(&window_title(hwnd));
            Some((hwnd, print, page, ready))
        });
        let still = match (shown, &mut rest) {
            (Some((hwnd, print, _, ready)), Some((before, rest))) if hwnd == *before => {
                let moves = rest.moved(print) != 0;
                changed |= moves;
                !moves && ready
            }
            (shown, rest) => {
                changed |= rest.is_some();
                *rest = shown.map(|(hwnd, print, page, _)| {
                    let tiles = print.tiles_under(page);
                    (hwnd, crate::still::Rest::new(print).within(tiles))
                });
                false
            }
        };
        if !still { since = Instant::now(); }
        if since.elapsed() >= STILL && (changed || begun.elapsed() >= UNCHANGED) { break; }
        tokio::time::sleep(Duration::from_millis(150)).await;
    }
}

/// The longest that a page is waited for before the model sees it as it is.
const PAGE_LOAD: Duration = Duration::from_secs(12);

/// A browser that has only the address to show, or a page that is still one plain color.
fn still_loading(snap: &UiSnapshot) -> bool {
    buadive_uia::is_browser_process(&snap.window.process_name)
        && (title_is_address(&snap.window.title)
            || buadive_uia::view::is_blank(snap) && buadive_uia::view::page(snap)
                .zip(buadive_cursor::ScreenPrint::capture(snap.window.hwnd))
                .is_some_and(|(p, print)| print.is_plain((p.left, p.top, p.right, p.bottom))))
}

/// "br.example.org/jobs/driver - Brave": a browser that has only the address to show so far.
fn title_is_address(title: &str) -> bool {
    let page = title.split(" - ").next().unwrap_or(title).trim();
    !page.contains(char::is_whitespace) && page.contains('/') && page.contains('.')
}

/// Evaluates a semantic parsed-DOM watch condition against a live `UiSnapshot`.
/// Returns `Some(reason)` the exact instant the condition triggers, or `None` to keep polling.
fn eval_dom_watch_predicate(
    spec: &DomWatchSpec,
    snap: &UiSnapshot,
    baseline: Option<&UiSnapshot>,
) -> Option<String> {
    if let Some(ref names) = spec.wait_for_button {
        return enabled_button(snap, names).map(|n| format!("Enabled {} ({})", n.name, n.id));
    }
    if let Some(ref needle) = spec.wait_for {
        for part in needle.split('|').map(str::trim).filter(|s| !s.is_empty()) {
            // While a page loads, its title is just the address, which holds the words of the
            // request long before anything is there to see.
            if !title_is_address(&snap.window.title) && text_matches_needle(&snap.window.title, part) {
                return Some(format!("Window title now matches '{part}': \"{}\"", snap.window.title));
            }
        }
        for node in &snap.nodes {
            if let Some(matched) = node_matches_wait_for(node, needle) {
                return Some(format!(
                    "Element matching '{matched}' appeared: {} {} \"{}\"",
                    node.id, node.role, node.name
                ));
            }
        }
        return None;
    }

    if let Some(ref needle) = spec.wait_gone {
        let title_matches = needle
            .split('|')
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .any(|part| text_matches_needle(&snap.window.title, part));
        let still_present = title_matches
            || snap
                .nodes
                .iter()
                .any(|n| node_matches_any_needle(n, needle).is_some());
        if !still_present {
            return Some(format!("Element matching '{needle}' disappeared from DOM."));
        }
        return None;
    }

    if let Some(ref anchor) = spec.watch_text {
        let low = anchor.to_ascii_lowercase();
        let tail_after = |s: &UiSnapshot| -> Option<Vec<String>> {
            let pos = s.nodes.iter().rposition(|n| node_matches_substring(n, &low))?;
            Some(
                s.nodes[(pos + 1)..]
                    .iter()
                    .filter(|n| !n.name.trim().is_empty())
                    .map(|n| format!("{}:{}", n.role, n.name.trim()))
                    .collect(),
            )
        };
        let base_tail = baseline.and_then(tail_after);
        let curr_tail = tail_after(snap);
        match (base_tail, curr_tail) {
            (Some(bt), Some(ct)) if ct != bt => {
                let newest = ct.last().cloned().unwrap_or_default();
                return Some(format!(
                    "New content appeared after '{anchor}' (latest: {newest})."
                ));
            }
            (Some(_), None) => {
                return Some(format!("Watched text '{anchor}' scrolled/changed in DOM."));
            }
            (None, _) => {
                if let Some(prev) = baseline {
                    if let Some(diff) = snap.diff_from(prev) {
                        return Some(format!("DOM changed while watching '{anchor}': {diff}"));
                    }
                }
            }
            _ => {}
        }
        return None;
    }

    // Element value/text/state change watch (`watch_id` / `watch_name` + `current_value`)
    let target_node = snap.find_node(spec.watch_id.as_deref(), spec.watch_name.as_deref());
    match (target_node, spec.current_value.as_deref()) {
        (Some(node), Some(cur)) => {
            let cur_low = cur.trim().to_ascii_lowercase();
            let sig = node_state_signature(node);
            let unchanged = sig.to_ascii_lowercase() == cur_low
                || node.name.trim().eq_ignore_ascii_case(cur.trim())
                || node
                    .value
                    .as_deref()
                    .is_some_and(|v| v.trim().eq_ignore_ascii_case(cur.trim()))
                || node
                    .state
                    .as_deref()
                    .is_some_and(|s| s.trim().eq_ignore_ascii_case(cur.trim()));
            if !unchanged {
                return Some(format!(
                    "Watched element {} ({}) changed from '{}' -> '{}'",
                    node.id, node.role, cur, sig
                ));
            }
            None
        }
        (None, Some(cur)) => Some(format!(
            "Watched element (was '{cur}') is no longer present / replaced in DOM."
        )),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_title_that_is_only_the_address_does_not_end_a_wait() {
        assert!(super::title_is_address("br.example.org/vagas-de-emprego-tratorista - Brave"));
        assert!(!super::title_is_address("Vagas de tratorista - Example - Brave"));
        assert!(!super::title_is_address("Inbox - mail.example.com - Brave"));
    }

    /// Places from a real session with Windows 10 Paint, where "white" was the button "Color 2".
    #[test]
    fn colors_of_both_paints_are_found() {
        use buadive_uia::Rect;
        let node = |name: &str, x: i32, y: i32, half: i32| UiNode { id: name.into(), name: name.into(), role: "btn".into(), rect: Rect { left: x - half, top: y - 33, right: x + half, bottom: y + 33 }, ..Default::default() };
        let mut snap = UiSnapshot { nodes: vec![node("Color 1", 845, 200, 21), node("Color 2", 887, 200, 21), node("Edit colors", 1149, 200, 23)], ..Default::default() };
        let all = super::paint_swatches(&snap).unwrap();
        let at = |name: &str| all.iter().find(|(n, _)| *n == name).unwrap().1;
        assert!(at("White").0 > 908 && at("White").1 == 200 && at("Black").1 < 190, "{all:?}");
        assert!(at("Lavender").0 < 1126 && at("Brown").0 - at("LightGray").0 >= 20, "{all:?}");
        // Windows 11 has one above the other.
        snap.nodes[1] = node("Color 2", 845, 260, 21);
        assert!(super::paint_swatches(&snap).unwrap()[0].1 .0 < 890);
    }

    #[test]
    fn the_palette_is_read_from_its_colors() {
        // 220 wide, ten squares of 18 every 22 pixels, on a light ribbon.
        let mut px = vec![(245u8, 246u8, 247u8); 220 * 66];
        for (i, (_, color)) in super::PALETTE.iter().enumerate() {
            for y in 0..18 { for x in 0..18 { px[(2 + 22 * (i / 10) + y) * 220 + 3 + 22 * (i % 10) + x] = *color; } }
        }
        let (start, step, upper, lower) = super::palette_grid(&px, 220).unwrap();
        assert!((start - 11.5).abs() < 0.6 && (step - 22.0).abs() < 0.1 && (upper - 10.5).abs() < 0.6 && (lower - 32.5).abs() < 0.6, "{start} {step} {upper} {lower}");
        assert!(super::palette_grid(&vec![(245, 246, 247); 220 * 66], 220).is_none());
    }

    #[test]
    fn photo_means_the_photo_and_not_the_page() {
        use buadive_uia::{Rect, UiNode};
        let rect = |l, t, r, b| Rect { left: l, top: t, right: r, bottom: b };
        let img = |name: &str, r| UiNode { role: "img".into(), name: name.into(), rect: r, ..Default::default() };
        let window = rect(0, 0, 1280, 760);
        // The Komondor page: a small logo and the photo of the info box.
        let page = [img("Wikipédia", rect(150, 120, 258, 158)), img("", rect(716, 344, 972, 614)), img("Mapa", rect(716, 650, 816, 740))];
        assert_eq!(super::find_photo(&page, window, ""), Some(rect(716, 344, 972, 614)));
        assert_eq!(super::find_photo(&page, window, "mapa"), Some(rect(716, 650, 816, 740)));
        assert_eq!(super::find_photo(&page, window, "cachorro"), Some(rect(716, 344, 972, 614)));
        assert_eq!(super::find_photo(&page[..1], window, ""), None, "a logo is no photo");
        assert_eq!(super::find_photo(&[img("", rect(100, 600, 500, 1200))], window, ""), Some(rect(100, 600, 500, 760)));
    }

    #[test]
    fn searches_and_filters_stay_in_the_tab_of_that_site() {
        use super::{creates_document, same_page, site_key_from_url, tab_can_show};
        let can = |address: Option<&str>, title: &str, url: &str| tab_can_show(address, title, url, &site_key_from_url(url).unwrap());
        let cheap = "https://www.ebay.com/sch/i.html?_nkw=classic+car&_sacat=6001&_sop=15";
        // From the user's session: home, search, then the same filter opened again and again.
        assert!(can(Some("https://www.ebay.com/"), "Electronics, Cars | eBay", cheap));
        assert!(can(Some("ebay.com/sch/i.html?_nkw=carros+antigos"), "Carros Antigos for sale | eBay", cheap));
        assert!(can(None, "Classic Car in Cars & Trucks for sale | eBay - Brave", cheap));
        assert!(can(Some("https://signin.ebay.com/x"), "Sign in", cheap));
        assert!(can(None, "Nova guia - Brave", cheap));
        // Another site keeps its tab.
        assert!(!can(None, "Trabalho - Google Docs", "https://www.google.com/search?q=a"));
        assert!(!can(Some("https://discord.com/channels/1"), "eBay deals | Discord", cheap));
        assert!(!can(None, "(3) Discord | Amigos - Brave", cheap));
        assert!(!can(Some("https://docs.google.com/document/d/1/edit"), "Trabalho", "https://www.google.com/search?q=a"));
        assert!(can(Some("https://www.google.com/search?q=b"), "b - Google Search", "https://www.google.com/search?q=a"));

        assert!(same_page("https://www.ebay.com/sch/i.html?_nkw=classic+car&_sacat=6001&_sop=15&_from=R40", cheap));
        assert!(same_page("ebay.com/sch/i.html?_sop=15&_nkw=classic%20car&_sacat=6001", cheap));
        assert!(!same_page("https://www.ebay.com/sch/i.html?_nkw=classic+car&_sacat=6001", cheap), "not sorted yet");
        assert!(!same_page("https://www.ebay.com/sch/i.html?_nkw=x", "https://www.ebay.com/sch/i.html"));
        assert!(creates_document("https://docs.new") && !creates_document("https://news.com/new"));
        // The open tab of a site is found by its name, whatever stands before it in the address.
        let key = |url: &str| site_key_from_url(url).unwrap_or_default();
        assert_eq!(key("https://pt.wikipedia.org/"), "wikipedia");
        assert_eq!(key("https://open.spotify.com/"), "spotify");
        assert_eq!(key("https://www.uol.com.br/"), "uol");
        assert_eq!(key("https://web.com.br/"), "");
        assert_eq!(key("https://br.com/"), "");
        let open = |title: &str, url: &str| buadive_uia::score_browser_tab_match(title, &[key(url)]) > 0;
        assert!(open("Wikipédia, a enciclopédia livre", "https://pt.wikipedia.org/"));
        assert!(open("Mercado Livre Brasil - Frete Grátis no mesmo dia", "https://www.mercadolivre.com.br/"));
        assert!(!open("Livre mercado: o que é?", "https://www.mercadolivre.com.br/"));
    }

    /// Two windows: Notepad was read, then another app comes to the front.
    #[cfg(windows)]
    #[tokio::test(flavor = "multi_thread")]
    #[ignore = "opens Notepad and WordPad and needs a desktop"]
    async fn next_action_goes_to_the_app_we_switched_to() {
        use super::*;
        use serde_json::json;
        let exec = ToolExecutor::new(UiaEngine::start().unwrap(), None, AppCatalog::default());
        let cfg = AppConfig::default();
        let mut children = Vec::new();
        let mut open = Vec::new();
        for (app, title) in [("notepad", "notepad"), ("write", "wordpad")] {
            children.push(std::process::Command::new(app).spawn().unwrap());
            for _ in 0..100 {
                tokio::time::sleep(Duration::from_millis(100)).await;
                let windows = exec.uia.list_windows().await.unwrap_or_default();
                if let Some(w) = windows.iter().find(|w| w.is_foreground && w.title.to_lowercase().contains(title)) {
                    open.push(w.hwnd);
                    break;
                }
            }
        }
        let [first, second] = open[..] else { panic!("windows did not open: {open:?}") };
        let read_first = async || {
            focus_window_by_hwnd(first).unwrap();
            tokio::time::sleep(Duration::from_millis(200)).await;
            exec.uia.snapshot_foreground(90).await.unwrap()
        };
        let come_later = |ms: u64| tokio::spawn(async move {
            tokio::time::sleep(Duration::from_millis(ms)).await;
            focus_window_by_hwnd(second).unwrap();
        });
        let alt_esc = json!({"keys": "ctrl+alt+esc"});

        // The user opened the other window. Ours stays the target.
        let old = read_first().await;
        assert_eq!(old.window.hwnd, first);
        focus_window_by_hwnd(second).unwrap();
        assert!(exec.follow_switch(Some(&old)).await.is_none(), "followed a window that the user opened");

        // Our action called it and it shows up while the action waits.
        let old = read_first().await;
        let late = come_later(300);
        let done = exec.execute_observed("hotkey", &alt_esc, Some(&old), &cfg, true, None).await.unwrap();
        assert_eq!(done.new_snapshot.unwrap().window.hwnd, second);
        late.await.unwrap();

        // It shows up long after the action. The next one still goes there.
        let old = read_first().await;
        let late = come_later(1800);
        let done = exec.execute_observed("hotkey", &alt_esc, Some(&old), &cfg, true, None).await.unwrap();
        assert_eq!(done.new_snapshot.unwrap().window.hwnd, first);
        late.await.unwrap();
        tokio::time::sleep(Duration::from_millis(200)).await;
        let now = exec.follow_switch(Some(&old)).await.expect("stayed in the first app");
        assert_eq!(now.window.hwnd, second);
        exec.execute_observed("type_text", &json!({"text": "oi"}), Some(&now), &cfg, false, None).await.unwrap();
        assert_eq!(front_app_window(), Some(second), "typing pulled the first app back");
        // This is what used to happen with the old picture of the screen.
        exec.execute_observed("type_text", &json!({"text": "oi"}), Some(&old), &cfg, false, None).await.unwrap();
        assert_eq!(front_app_window(), Some(first));
        for mut child in children {
            let _ = child.kill();
        }
    }

    #[test]
    fn switching_actions_wait_for_the_other_window() {
        use super::switch_wait;
        let ms = |tool: &str, args: serde_json::Value, shell, start, browser| {
            switch_wait(tool, &args, shell, start, browser).map(|d| d.as_millis())
        };
        let none = serde_json::json!({});
        assert_eq!(ms("click", none.clone(), true, false, false), Some(1200), "taskbar icon");
        assert_eq!(ms("click", none.clone(), false, false, false), None, "click inside the app");
        assert_eq!(ms("open_url", none.clone(), false, false, false), Some(4000));
        assert_eq!(ms("open_url", none.clone(), false, false, true), None, "the browser is already there");
        let keys = |k: &str| serde_json::json!({"keys": k});
        assert_eq!(ms("hotkey", keys("alt+tab"), false, false, false), Some(600));
        assert_eq!(ms("hotkey", keys("win"), false, false, false), Some(600));
        assert_eq!(ms("hotkey", keys("ctrl+v"), false, false, false), None);
        assert_eq!(ms("hotkey", keys("enter"), false, false, false), None);
        assert_eq!(ms("hotkey", keys("enter"), false, true, false), Some(600), "enter in the Start menu");
    }

    #[tokio::test]
    async fn tabs_are_searched_in_order_and_the_first_one_comes_back() {
        use std::sync::Mutex;
        let tabs = ["YouTube", "Nova guia", "Nova guia", "#geral | Discord"];
        let pressed = Mutex::new(Vec::new());
        let at = Mutex::new(1usize);
        let show = |n: u8| {
            pressed.lock().unwrap().push(n);
            let mut at = at.lock().unwrap();
            // Like a browser: 9 is the last tab, and a number without a tab changes nothing.
            *at = if n == 9 { tabs.len() - 1 } else if usize::from(n) <= tabs.len() { usize::from(n) - 1 } else { *at };
            let title = tabs[*at].to_string();
            async move { Some(title) }
        };
        let found = super::walk_tabs("Nova guia", show, |t| t.contains("Discord")).await;
        assert_eq!(found.as_deref(), Some("#geral | Discord"));
        assert_eq!(*pressed.lock().unwrap(), [1, 2, 3, 4]);
        pressed.lock().unwrap().clear();
        assert_eq!(super::walk_tabs("Nova guia", show, |t| t.contains("Gmail")).await, None);
        assert_eq!(pressed.lock().unwrap().last(), Some(&2), "back to the tab in use before");
    }

    #[test]
    fn action_captions_do_not_echo_typed_text_clipboard_or_url_secrets() {
        use super::action_caption;
        let args = serde_json::json!({
            "url": "https://user:secret@www.example.com/private?token=key",
            "text": "secret", "paste": true, "direction": "down"
        });
        assert_eq!(action_caption("open_url", &args), "Opening example.com");
        assert_eq!(action_caption("type_text", &args), "Typing");
        assert_eq!(action_caption("clipboard_write", &args), "Pasting");
        assert_eq!(action_caption("scroll", &args), "Scrolling down");
    }

    use super::*;
    use buadive_uia::{Rect, WindowInfo};

    #[test]
    fn blender_and_canvas_apps_compute_viewport_hover_center() {
        let mut snap = UiSnapshot::default();
        snap.window = WindowInfo {
            hwnd: 1,
            title: "Blender 4.2".into(),
            process_name: "blender.exe".into(),
            rect: Rect { left: 0, top: 0, right: 2000, bottom: 1000 },
            is_foreground: true,
            ..Default::default()
        };
        assert_eq!(viewport_hover_point(&snap), Some((840, 460)));

        snap.window.title = "Main: Excalidraw Whiteboard".into();
        snap.window.process_name = "Dia.exe".into();
        assert_eq!(viewport_hover_point(&snap), Some((1000, 500)));

        snap.window.title = "Untitled - Notepad".into();
        snap.window.process_name = "Notepad.exe".into();
        assert_eq!(viewport_hover_point(&snap), None);
    }

    #[test]
    fn parses_blender_middle_and_modifier_viewport_drags() {
        let mut snap = UiSnapshot::default();
        snap.window = WindowInfo {
            hwnd: 1,
            title: "Blender 5.3".into(),
            process_name: "blender.exe".into(),
            rect: Rect { left: 0, top: 0, right: 2000, bottom: 1000 },
            is_foreground: true,
            ..Default::default()
        };

        // Omitting from_x/from_y in Blender with dx/dy auto-targets 3D viewport center + MMB relative orbit!
        let orbit = parse_drag_request(
            &serde_json::json!({"dx": 240, "dy": -60}),
            Some(&snap),
        )
        .unwrap();
        assert_eq!((orbit.fx, orbit.fy), (840, 460));
        assert_eq!((orbit.tx, orbit.ty), (1080, 400));
        assert_eq!(orbit.button, MouseButton::Middle);
        assert!(orbit.relative);
        assert_eq!(orbit.hold_ms, Some(36));

        // Shift + Middle pan
        let pan = parse_drag_request(
            &serde_json::json!({"button": "middle", "modifiers": "shift", "dx": -150, "dy": 80}),
            Some(&snap),
        )
        .unwrap();
        assert_eq!(pan.button, MouseButton::Middle);
        assert_eq!(pan.modifiers.as_deref(), Some("shift"));
        assert!(pan.relative);

        // Explicit Left drag on Blender's XYZ Navigation Gizmo keeps exact coords with 36ms hold!
        let gizmo = parse_drag_request(
            &serde_json::json!({"from_x": 1480, "from_y": 170, "to_x": 1360, "to_y": 210}),
            Some(&snap),
        )
        .unwrap();
        assert_eq!(gizmo.button, MouseButton::Left);
        assert!(!gizmo.relative);
        assert_eq!(gizmo.hold_ms, Some(36));
        assert_eq!(gizmo.step_ms, Some(8));
    }

    #[test]
    fn guards_against_targeting_own_bua_dive_window_or_app() {
        assert!(is_self_target_query("BUA Dive"));
        assert!(is_self_target_query("buadive.exe"));
        assert!(is_self_target_query("buadive"));
        assert!(!is_self_target_query("Dia"));
        assert!(!is_self_target_query("WhatsApp"));

        // Smart open_url reuse detects root app URLs vs search/creation/deep URLs
        assert_eq!(
            reusable_tab_query_for_url("https://web.whatsapp.com/", &serde_json::json!({})).as_deref(),
            Some("whatsapp")
        );
        assert_eq!(
            reusable_tab_query_for_url("https://excalidraw.com/", &serde_json::json!({})).as_deref(),
            Some("excalidraw")
        );
        assert!(reusable_tab_query_for_url(
            "https://web.whatsapp.com/",
            &serde_json::json!({"new_tab": true})
        )
        .is_none());
        assert!(reusable_tab_query_for_url(
            "https://www.youtube.com/results?search_query=lofi",
            &serde_json::json!({})
        )
        .is_none());
        assert!(reusable_tab_query_for_url("https://docs.new", &serde_json::json!({})).is_none());
    }

    #[test]
    fn recognizes_chromium_and_electron_scroll_hosts() {
        assert!(is_chromium_or_browser("Dia.exe"));
        assert!(is_chromium_or_browser("chrome.exe"));
        assert!(is_chromium_or_browser("T3 Code.exe"));
        assert!(!is_chromium_or_browser("explorer.exe"));
    }

    #[test]
    fn parses_draw_strokes_shapes_and_uia_highlight_annotations() {
        let strokes = parse_draw_strokes_args(&serde_json::json!({
            "shapes": [
                {"type": "circle", "cx": 500, "cy": 500, "rx": 60},
                {"type": "star", "cx": 700, "cy": 400, "r_outer": 40, "tips": 5}
            ],
            "strokes": [[[100, 100], [140, 80], [180, 100]]]
        }))
        .unwrap();
        assert_eq!(strokes.len(), 3);

        let mut snap = UiSnapshot::default();
        snap.nodes.push(UiNode {
            id: "e18".into(),
            role: "item".into(),
            name: "setup.exe".into(),
            automation_id: String::new(),
            value: None,
            state: None,
            rect: Rect { left: 400, top: 320, right: 640, bottom: 348 },
            actions: vec![buadive_uia::UiAction::Invoke],
            has_focus: false,
            is_enabled: true,
            runtime_id: Vec::new(),
        });
        let ann = parse_annotation_args(
            &serde_json::json!({"id": "e18", "color": "green", "label": "setup.exe is here", "arrow": true}),
            Some(&snap),
        )
        .unwrap();
        assert_eq!(ann.len(), 2); // Box + pointer Arrow!

        let reg = parse_region_scope(&serde_json::json!({"name": "setup.exe"}), Some(&snap)).unwrap();
        assert!(matches!(reg, ScreenshotScope::Region { left: 384, top: 304, .. }));
    }

    #[test]
    fn evaluates_parsed_dom_watch_predicates_for_appear_gone_change_and_chat_reply() {
        let mk_node = |id: &str, role: &str, name: &str, val: Option<&str>| UiNode {
            id: id.into(),
            role: role.into(),
            name: name.into(),
            automation_id: String::new(),
            value: val.map(|s| s.into()),
            state: None,
            rect: Rect::default(),
            actions: vec![],
            has_focus: false,
            is_enabled: true,
            runtime_id: vec![],
        };

        let mut round = UiSnapshot::default();
        let alternatives = serde_json::json!({"wait_for_button":["DESCEND ▼","SURFACE ▲"]});
        let spec = parse_dom_watch_spec(&alternatives, None).unwrap();
        round.nodes.push(mk_node("e1", "text", "SURFACE ▲", None));
        round.nodes.push(mk_node("e2", "btn", "DESCEND ▼", None));
        round.nodes[1].is_enabled = false;
        assert!(eval_dom_watch_predicate(&spec, &round, None).is_none());
        round.nodes.push(mk_node("e3", "btn", "SURFACE ▲", None));
        assert!(eval_dom_watch_predicate(&spec, &round, None).unwrap().contains("e3"));
        round.nodes[1].is_enabled = true;
        assert!(eval_dom_watch_predicate(&spec, &round, None).is_none());

        // 1. wait_for: triggers exact moment "DESCEND" button appears
        let mut s1 = UiSnapshot::default();
        s1.nodes.push(mk_node("e1", "text", "RARE · 60", None));
        let spec_appear = parse_dom_watch_spec(&serde_json::json!({"wait_for": "DESCEND"}), Some(&s1)).unwrap();
        assert!(eval_dom_watch_predicate(&spec_appear, &s1, Some(&s1)).is_none());
        let mut s2 = s1.clone();
        s2.nodes.push(mk_node("e2", "btn", "DESCEND ▼", None));
        assert!(eval_dom_watch_predicate(&spec_appear, &s2, Some(&s1)).is_some());

        // 2. wait_gone: triggers exact moment countdown disappears
        let mut c1 = UiSnapshot::default();
        c1.nodes.push(mk_node("e1", "text", "descending · the clock starts in 2", None));
        let spec_gone = parse_dom_watch_spec(&serde_json::json!({"wait_gone": "clock starts in"}), Some(&c1)).unwrap();
        assert!(eval_dom_watch_predicate(&spec_gone, &c1, Some(&c1)).is_none());
        let c2 = UiSnapshot::default();
        assert!(eval_dom_watch_predicate(&spec_gone, &c2, Some(&c1)).is_some());

        // 3. watch_id + current_value: triggers exact moment score changes from 205 -> 290
        let mut g1 = UiSnapshot::default();
        g1.nodes.push(mk_node("e28", "text", "205", None));
        let spec_chg = parse_dom_watch_spec(
            &serde_json::json!({"watch_id": "e28", "current_value": "205"}),
            Some(&g1),
        )
        .unwrap();
        assert!(eval_dom_watch_predicate(&spec_chg, &g1, Some(&g1)).is_none());
        let mut g2 = UiSnapshot::default();
        g2.nodes.push(mk_node("e28", "text", "290", None));
        assert!(eval_dom_watch_predicate(&spec_chg, &g2, Some(&g1)).is_some());

        // 4. watch_text: chat reply triggers exact moment new message arrives after our last text
        let mut chat1 = UiSnapshot::default();
        chat1.nodes.push(mk_node("e10", "text", "Hey what's up", None));
        let spec_chat = parse_dom_watch_spec(&serde_json::json!({"watch_text": "Hey what's up"}), Some(&chat1)).unwrap();
        assert!(eval_dom_watch_predicate(&spec_chat, &chat1, Some(&chat1)).is_none());
        let mut chat2 = chat1.clone();
        chat2.nodes.push(mk_node("e11", "text", "Yo not much, you?", None));
        let hit = eval_dom_watch_predicate(&spec_chat, &chat2, Some(&chat1)).unwrap();
        assert!(hit.contains("Yo not much, you?"));

        // 5. Word-boundary guard: wait_gone "RARE" MUST NOT be blocked by "▼ rarer answers sink deeper ▼"!
        let mut r_snap = UiSnapshot::default();
        r_snap.nodes.push(mk_node("e22", "text", "▼ rarer answers sink deeper ▼", None));
        let spec_rare = parse_dom_watch_spec(&serde_json::json!({"wait_gone": "RARE"}), Some(&r_snap)).unwrap();
        assert!(eval_dom_watch_predicate(&spec_rare, &r_snap, Some(&r_snap)).is_some());

        // 6. Multi-target pipe/array wait_for ("DESCEND|SURFACE")
        let mut sf_snap = UiSnapshot::default();
        sf_snap.nodes.push(mk_node("e34", "btn", "SURFACE ▲", None));
        let spec_multi = parse_dom_watch_spec(
            &serde_json::json!({"wait_for": "DESCEND|SURFACE"}),
            Some(&s1),
        )
        .unwrap();
        assert!(eval_dom_watch_predicate(&spec_multi, &sf_snap, Some(&s1)).is_some());
    }
}
