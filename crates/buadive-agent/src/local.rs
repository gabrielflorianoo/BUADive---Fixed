//! Deterministic shortcuts only for complete, unambiguous requests or clear
//! multi-clause prefixes ("open docs and type ...", "open blender, delete cube").
//! Also resolves installed Windows apps via `AppCatalog` so ANY installed app
//! launches in <25ms mid-sentence while the user is still speaking!
use buadive_cursor::AppCatalog;
use buadive_uia::UiSnapshot;
use serde_json::{json, Value};

#[derive(Debug, Clone, PartialEq)]
pub struct LocalLaunch {
    pub tool: &'static str,
    pub args: Value,
    /// True when the user's goal has more instructions after the launch (or is still streaming),
    /// so the harness must continue into the LLM loop after launching instead of calling Done.
    pub has_trailing_clause: bool,
}

fn command(goal: &str) -> String {
    let text = goal
        .trim()
        .trim_end_matches(['.', '!', '?'])
        .to_ascii_lowercase();
    let mut rest = text.as_str().trim();
    loop {
        let before = rest;
        for prefix in [
            "uh, ",
            "uh ",
            "um, ",
            "um ",
            "erm, ",
            "erm ",
            "oh, ",
            "oh ",
            "hey, ",
            "hey ",
            "yo, ",
            "yo ",
            "bro, ",
            "bro ",
            "okay, ",
            "okay ",
            "ok, ",
            "ok ",
            "alright, ",
            "alright ",
            "cool, ",
            "cool ",
            "nice, ",
            "nice ",
            "yeah, ",
            "yeah ",
            "yes, ",
            "yes ",
            "so, ",
            "so ",
            "but, ",
            "but ",
            "and, ",
            "and ",
            "now, ",
            "now ",
            "actually, ",
            "actually ",
            "wait no, ",
            "wait no ",
            "wait, ",
            "again you ",
            "can you ",
            "could you ",
            "would you ",
            "please ",
            "just ",
        ] {
            if let Some(stripped) = rest.strip_prefix(prefix) {
                rest = stripped.trim_start();
            }
        }
        if rest == before {
            break;
        }
    }
    buadive_core::portuguese::canonical(rest).unwrap_or_else(|| rest.to_string())
}

#[allow(dead_code)]
pub fn launch(goal: &str) -> Option<(&'static str, Value)> {
    launch_with_catalog(goal, None)
}

pub fn launch_with_catalog(goal: &str, apps: Option<&AppCatalog>) -> Option<(&'static str, Value)> {
    launch_with_catalog_state(goal, true, apps)
}

fn known_site_url(name: &str) -> Option<&'static str> {
    match name {
        "youtube" | "you tube" | "yt" => Some("https://www.youtube.com/"),
        "google docs" | "docs" | "google doc" => Some("https://docs.google.com/"),
        "google sheets" | "sheets" => Some("https://sheets.google.com/"),
        "google slides" | "slides" => Some("https://slides.google.com/"),
        "gmail" | "google mail" => Some("https://mail.google.com/"),
        "whatsapp" | "whats app" => Some("https://web.whatsapp.com/"),
        "x" | "twitter" => Some("https://x.com/"),
        "chatgpt" | "chat gpt" => Some("https://chatgpt.com/"),
        "claude" => Some("https://claude.ai/"),
        "gemini" => Some("https://gemini.google.com/"),
        "github" | "git hub" => Some("https://github.com/"),
        "google" => Some("https://www.google.com/"),
        "excalidraw" | "xcalidraw" | "xkly draw" | "x carry draw" | "x-carry draw"
        | "excaliber draw" | "excalibur draw" => Some("https://excalidraw.com/"),
        "figma" => Some("https://www.figma.com/"),
        "krea" | "krea ai" => Some("https://www.krea.ai/"),
        "reddit" => Some("https://www.reddit.com/"),
        "linkedin" | "linked in" => Some("https://www.linkedin.com/"),
        "notion" => Some("https://www.notion.so/"),
        "vercel" => Some("https://vercel.com/"),
        "perplexity" => Some("https://www.perplexity.ai/"),
        "netflix" => Some("https://www.netflix.com/"),
        "twitch" => Some("https://www.twitch.tv/"),
        "instagram" => Some("https://www.instagram.com/"),
        "amazon" => Some("https://www.amazon.com/"),
        "wikipedia" => Some("https://www.wikipedia.org/"),
        "google drive" | "drive" => Some("https://drive.google.com/"),
        "facebook" => Some("https://www.facebook.com/"),
        "tiktok" => Some("https://www.tiktok.com/"),
        "pinterest" => Some("https://www.pinterest.com/"),
        "g1" => Some("https://g1.globo.com/"),
        "uol" => Some("https://www.uol.com.br/"),
        "google calendar" | "calendar" => Some("https://calendar.google.com/"),
        "google maps" | "maps" => Some("https://maps.google.com/"),
        "chess" | "chess.com" | "chess dot com" => Some("https://www.chess.com/"),
        "krillion" | "krillian" | "krilion" | "krilian" | "grillian" | "guralian" | "crillion"
        | "krillion game" => Some("https://krillion.io/"),
        _ => None,
    }
}

fn known_desktop_app(name: &str) -> Option<&'static str> {
    match name {
        "file explorer" | "my file explorer" | "explorer" | "files" => Some("explorer"),
        "calculator" | "calc" => Some("calculator"),
        "notepad" => Some("notepad"),
        "spotify" => Some("spotify"),
        "discord" => Some("discord"),
        "settings" => Some("settings"),
        "paint" | "ms paint" | "microsoft paint" => Some("paint"),
        "blender" => Some("blender"),
        "audacity" => Some("audacity"),
        "capcut" => Some("capcut"),
        "terminal" => Some("terminal"),
        "powershell" => Some("powershell"),
        "camera" => Some("camera"),
        "control panel" => Some("control panel"),
        "command prompt" => Some("command prompt"),
        "snipping tool" => Some("snipping tool"),
        "recycle bin" => Some("recycle bin"),
        "microsoft store" => Some("microsoft store"),
        "clock" => Some("clock"),
        "photos" => Some("photos"),
        "dia" | "dia browser" => Some("Dia"),
        "brave" | "brave browser" => Some("brave"),
        "google chrome" | "chrome" => Some("google chrome"),
        "microsoft edge" | "edge" => Some("microsoft edge"),
        "firefox" => Some("firefox"),
        "opera" | "opera gx" => Some("opera"),
        "vivaldi" => Some("vivaldi"),
        _ => None,
    }
}

fn is_self_app_alias(name: &str) -> bool {
    let compact: String = name
        .trim()
        .to_ascii_lowercase()
        .chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .collect();
    matches!(compact.as_str(), "buadive" | "buadiveexe" | "buadivecomputer")
}

/// Instant target-return / tab-switch resolver for `"go back to whatsapp"`, `"return to youtube"`,
/// `"switch back to paint"`, `"switch to github"`, etc. NEVER fires browser Back (`alt+left`)
/// when a destination target is named; switches to the already-open tab or window instead!
fn switch_target_action(
    cmd: &str,
    is_final: bool,
    apps: Option<&AppCatalog>,
) -> Option<(&'static str, Value)> {
    let raw_target = [
        "go back to ",
        "back to ",
        "return to ",
        "switch back to ",
        "switch to ",
        "bring back ",
        "take me back to ",
        "jump back to ",
        "hop back to ",
        "go back on ",
        "back on ",
    ]
    .iter()
    .find_map(|prefix| cmd.strip_prefix(prefix))?
    .trim();

    if raw_target.is_empty()
        || raw_target.contains(" and ")
        || raw_target.contains(" then ")
        || raw_target.contains(", ")
        || raw_target.ends_with(" and")
        || raw_target.ends_with(" then")
        || raw_target.ends_with(',')
    {
        return None;
    }

    // "go back to the previous page" / "go back to last page" IS browser history Back!
    if matches!(
        raw_target,
        "previous page"
            | "the previous page"
            | "last page"
            | "the last page"
            | "previous"
            | "before"
    ) {
        return is_final.then(|| ("hotkey", json!({"keys": "alt+left"})));
    }

    let mut target = raw_target;
    for suffix in [
        " on my browser",
        " in my browser",
        " on browser",
        " in browser",
        " on the browser",
        " in the browser",
        " tab",
        " window",
        " page",
        " app",
        " please",
    ] {
        if let Some(stripped) = target.strip_suffix(suffix) {
            target = stripped.trim();
        }
    }
    if matches!(
        target,
        "browser" | "my browser" | "the browser" | "web browser"
    ) {
        return Some(("window_control", json!({"action": "focus", "title": "browser"})));
    }
    for leading in ["the ", "my "] {
        if let Some(stripped) = target.strip_prefix(leading) {
            target = stripped.trim();
        }
    }

    // Skip generic pronouns, STT mishearings like "our screen", and self ("BUA Dive")
    if target.len() < 2
        || is_self_app_alias(target)
        || matches!(
            target,
            "it" | "that"
                | "this"
                | "there"
                | "here"
                | "where"
                | "screen"
                | "our screen"
                | "my screen"
                | "home"
                | "top"
                | "bottom"
                | "our"
                | "a"
                | "an"
        )
    {
        return None;
    }

    let site_url = known_site_url(target);
    let desktop_app = known_desktop_app(target);
    let catalog_app = if site_url.is_none() && desktop_app.is_none() && target.len() >= 4 {
        apps.and_then(|c| c.search(Some(target), 1).into_iter().next())
            .filter(|best| {
                let b = best.name.to_ascii_lowercase();
                b == target
                    || b.strip_prefix(target)
                        .is_some_and(|rest| rest.starts_with(' ') || rest.starts_with('-'))
            })
            .map(|best| best.name)
    } else {
        None
    };

    // Mid-sentence partial speech safety: only fire early when the target is an unambiguous known
    // site or app (never on partial fragments like "Now go back to our"!).
    if !is_final && site_url.is_none() && desktop_app.is_none() && catalog_app.is_none() {
        return None;
    }

    let mut payload = serde_json::Map::new();
    payload.insert("target".into(), json!(target));
    if let Some(url) = site_url {
        payload.insert("fallback_url".into(), json!(url));
    }
    if let Some(app) = desktop_app {
        payload.insert("fallback_app".into(), json!(app));
    } else if let Some(app) = catalog_app {
        payload.insert("fallback_app".into(), json!(app));
    }
    Some(("switch_tab", Value::Object(payload)))
}

pub fn launch_with_catalog_state(
    goal: &str,
    is_final: bool,
    apps: Option<&AppCatalog>,
) -> Option<(&'static str, Value)> {
    // Preserve exact case for direct URLs (e.g. file:///C:/Users/... or https://...)
    let trimmed = goal.trim().trim_end_matches(['.', '!', '?']);
    let low = trimmed.to_ascii_lowercase();
    for prefix in ["open ", "go to ", "launch ", "start "] {
        if low.starts_with(prefix) {
            let raw_target = trimmed[prefix.len()..].trim();
            if raw_target.contains("://") && !raw_target.contains(char::is_whitespace) {
                return Some(("open_url", json!({"url": raw_target})));
            }
        }
    }

    let cmd = command(goal);
    if let Some(url) = cmd.strip_prefix("open ").filter(|url| url.starts_with("https://")) {
        return Some(("open_url", json!({"url": url})));
    }
    if let Some(action) = switch_target_action(&cmd, is_final, apps) {
        return Some(action);
    }
    // CRITICAL: instant browser nav hotkeys ("go back" -> alt+left, "close tab" -> ctrl+w)
    // MUST ONLY fire on a finalized utterance! On a live partial ("Now go back."), the user may
    // still be saying "...to WhatsApp", so firing alt+left mid-sentence breaks the current tab!
    if let Some(action) = instant_scroll(&cmd).or_else(|| is_final.then(|| instant_nav_hotkey(&cmd)).flatten()) {
        return Some(action);
    }
    // Finalized bare well-known site/app utterance (e.g. user says "LinkedIn." or "Excalidraw."
    // as a quick follow-up correction) — execute locally in <50ms instead of a 10s LLM turn!
    if is_final && cmd.split_whitespace().count() <= 2 {
        if let Some(url) = known_site_url(&cmd).filter(|_| cmd != "x" && cmd != "google") {
            return Some(("switch_tab", json!({"target": cmd, "fallback_url": url})));
        }
        if let Some(app) = known_desktop_app(&cmd) {
            return Some(("open_app", json!({"app": app})));
        }
    }
    let name = cmd
        .strip_prefix("open ")
        .or_else(|| cmd.strip_prefix("go to "))
        .or_else(|| cmd.strip_prefix("launch "))
        .or_else(|| cmd.strip_prefix("start "))?
        .trim();
    let (name, explicit_browser) = [
        " on my browser",
        " in my browser",
        " on browser",
        " in browser",
        " on the browser",
        " in the browser",
        " in this",
        " here",
    ]
    .iter()
    .find_map(|sfx| name.strip_suffix(sfx).map(|s| (s.trim(), sfx.contains("browser"))))
    .unwrap_or((name, false));
    match name {
        "youtube" | "you tube" => Some(("open_url", json!({"url":"https://www.youtube.com/"}))),
        "google docs" | "docs" | "google doc" | "a google doc" | "new doc" | "new google doc"
        | "a new doc" | "a new google doc" | "blank doc" | "blank google doc" => {
            Some(("open_url", json!({"url":"https://docs.new"})))
        }
        "google sheets" | "sheets" | "new sheet" | "a new sheet" => {
            Some(("open_url", json!({"url":"https://sheets.new"})))
        }
        "google slides" | "slides" | "new slide" | "a new slide" => {
            Some(("open_url", json!({"url":"https://slides.new"})))
        }
        "gmail" | "google mail" => Some(("open_url", json!({"url":"https://mail.google.com/"}))),
        "whatsapp" | "whats app" => Some(("open_url", json!({"url":"https://web.whatsapp.com/"}))),
        // Single-letter "x" on partial speech is frequently the prefix of "xcalidraw" (Excalidraw) —
        // only fast-launch x.com on finalized speech (or explicit "twitter")!
        "x" if is_final => Some(("open_url", json!({"url":"https://x.com/"}))),
        "twitter" => Some(("open_url", json!({"url":"https://x.com/"}))),
        "chatgpt" | "chat gpt" => Some(("open_url", json!({"url":"https://chatgpt.com/"}))),
        "claude" => Some(("open_url", json!({"url":"https://claude.ai/"}))),
        "gemini" => Some(("open_url", json!({"url":"https://gemini.google.com/"}))),
        "github" => Some(("open_url", json!({"url":"https://github.com/"}))),
        "google" => Some(("open_url", json!({"url":"https://www.google.com/"}))),
        "excalidraw" | "xcalidraw" | "xkly draw" | "x carry draw" | "x-carry draw"
        | "excaliber draw" | "excalibur draw" => {
            Some(("open_url", json!({"url":"https://excalidraw.com/"})))
        }
        "figma" => Some(("open_url", json!({"url":"https://www.figma.com/"}))),
        "krea" | "krea ai" => Some(("open_url", json!({"url":"https://www.krea.ai/"}))),
        "reddit" => Some(("open_url", json!({"url":"https://www.reddit.com/"}))),
        "linkedin" | "linked in" => Some(("open_url", json!({"url":"https://www.linkedin.com/"}))),
        "notion" => Some(("open_url", json!({"url":"https://www.notion.so/"}))),
        "vercel" => Some(("open_url", json!({"url":"https://vercel.com/"}))),
        "perplexity" => Some(("open_url", json!({"url":"https://www.perplexity.ai/"}))),
        "netflix" => Some(("open_url", json!({"url":"https://www.netflix.com/"}))),
        "twitch" => Some(("open_url", json!({"url":"https://www.twitch.tv/"}))),
        "instagram" => Some(("open_url", json!({"url":"https://www.instagram.com/"}))),
        "amazon" => Some(("open_url", json!({"url":"https://www.amazon.com/"}))),
        "wikipedia" => Some(("open_url", json!({"url":"https://www.wikipedia.org/"}))),
        "google drive" | "drive" => Some(("open_url", json!({"url":"https://drive.google.com/"}))),
        "google calendar" | "calendar" => Some(("open_url", json!({"url":"https://calendar.google.com/"}))),
        "google maps" | "maps" => Some(("open_url", json!({"url":"https://maps.google.com/"}))),
        "browser" | "my browser" | "the browser" | "web browser" => {
            Some(("window_control", json!({"action":"focus","title":"browser"})))
        }
        "dia" | "dia browser" | "brave" | "brave browser" | "google chrome" | "chrome" | "microsoft edge" | "edge" | "firefox" | "opera"
        | "opera gx" | "vivaldi" => Some(("open_app", json!({"app": known_desktop_app(name)?}))),
        "facebook" | "tiktok" | "pinterest" | "g1" | "uol" => Some(("open_url", json!({"url": known_site_url(name)?}))),
        "chess" | "chess.com" | "chess dot com" => Some(("open_url", json!({"url":"https://www.chess.com/"}))),
        "krillion" | "krillian" | "krilion" | "krilian" | "grillian" | "guralian" | "crillion"
        | "krillion game" => Some(("open_url", json!({"url":"https://krillion.io/"}))),
        // Pages of the settings of Windows have addresses of their own.
        "wifi settings" => Some(("open_app", json!({"app": "ms-settings:network-wifi"}))),
        "bluetooth settings" => Some(("open_app", json!({"app": "ms-settings:bluetooth"}))),
        "sound settings" => Some(("open_app", json!({"app": "ms-settings:sound"}))),
        "display settings" => Some(("open_app", json!({"app": "ms-settings:display"}))),
        "battery settings" => Some(("open_app", json!({"app": "ms-settings:batterysaver"}))),
        "windows update" => Some(("open_app", json!({"app": "ms-settings:windowsupdate"}))),
        "installed apps" => Some(("open_app", json!({"app": "ms-settings:appsfeatures"}))),
        "printer settings" => Some(("open_app", json!({"app": "ms-settings:printers"}))),
        "wallpaper settings" => Some(("open_app", json!({"app": "ms-settings:personalization-background"}))),
        "notification center" => Some(("open_app", json!({"app": "ms-actioncenter:"}))),
        "downloads" | "my downloads" | "downloads folder" | "file explorer downloads" => {
            Some(("open_path", json!({"path":"Downloads"})))
        }
        "desktop" | "my desktop" | "desktop folder" => Some(("open_path", json!({"path":"Desktop"}))),
        "documents" | "my documents" | "documents folder" => {
            Some(("open_path", json!({"path":"Documents"})))
        }
        "pictures" | "my pictures" | "pictures folder" => {
            Some(("open_path", json!({"path":"Pictures"})))
        }
        "videos" | "my videos" | "videos folder" => Some(("open_path", json!({"path":"Videos"}))),
        "music" | "my music" | "music folder" => Some(("open_path", json!({"path":"Music"}))),
        "file explorer" | "my file explorer" | "files" => Some(("open_app", json!({"app":"explorer"}))),
        "calculator" | "calc" | "notepad" | "spotify" | "discord" | "explorer" | "settings"
        | "paint" | "ms paint" | "microsoft paint" | "blender" | "audacity" | "capcut"
        | "terminal" | "powershell" | "camera" | "control panel" | "command prompt" | "snipping tool" | "recycle bin" | "microsoft store" | "clock" | "photos" => {
            let app_key = match name {
                "ms paint" | "microsoft paint" => "paint",
                other => other,
            };
            Some(("open_app", json!({"app": app_key})))
        }
        _ => {
            // Direct bare domain like "excalidraw.com", "krea.ai", "rust-lang.org"
            if !name.contains(char::is_whitespace)
                && [".com", ".ai", ".io", ".org", ".dev", ".app", ".net", ".co", ".gg", ".tv", ".so"]
                    .iter()
                    .any(|tld| name.ends_with(tld) && name.len() > tld.len() + 1)
            {
                return Some(("open_url", json!({"url": format!("https://{name}")})));
            }
            // Explicit "open <X> on my browser" -> instant Google search with 0 LLM turns!
            if explicit_browser && name.len() >= 2 && !name.starts_with("my ") {
                return Some((
                    "open_url",
                    json!({"url": format!("https://www.google.com/search?q={}", encode_query_param(name))}),
                ));
            }
            // Dynamically match any installed Windows app in AppCatalog (exact or clean prefix match, >= 4 chars)
            if name.len() >= 4
                && !is_self_app_alias(name)
                && !name.contains('.')
                && !name.starts_with("my ")
                && !name.starts_with("the ")
            {
                if let Some(catalog) = apps {
                    if let Some(best) = catalog.search(Some(name), 1).into_iter().next() {
                        let best_low = best.name.to_ascii_lowercase();
                        let clean_prefix = best_low == name
                            || best_low
                                .strip_prefix(name)
                                .is_some_and(|rest| rest.starts_with(' ') || rest.starts_with('-'));
                        if clean_prefix {
                            return Some(("open_app", json!({"app": best.name})));
                        }
                    }
                }
            }
            None
        }
    }
}

/// Instant <20ms local fast-path for unambiguous scroll voice/text commands.
fn instant_scroll(cmd: &str) -> Option<(&'static str, Value)> {
    let normalized = cmd
        .strip_prefix("keep ")
        .unwrap_or(cmd)
        .trim();
    match normalized {
        "page down" | "go down a page" => return Some(("hotkey", json!({"keys": "pagedown"}))),
        "page up" | "go up a page" => return Some(("hotkey", json!({"keys": "pageup"}))),
        "go to top" | "go to the top" | "scroll to top" | "scroll to the top" => {
            return Some(("hotkey", json!({"keys": "home"})));
        }
        "go to bottom" | "go to the bottom" | "scroll to bottom" | "scroll to the bottom" => {
            return Some(("hotkey", json!({"keys": "end"})));
        }
        _ => {}
    }
    let rest = normalized.strip_prefix("scroll ")?.trim();
    let (dir, amount) = match rest {
        "down" | "down more" | "more down" | "further down" | "more" => ("down", 7),
        "down a bit" | "down a little" | "down slightly" | "slightly down" | "a bit down" | "a little down" => ("down", 4),
        "down a lot" | "way down" | "all the way down" | "to bottom" | "to the bottom" => ("down", 12),
        "up" | "back up" | "up more" | "more up" | "further up" => ("up", 7),
        "up a bit" | "up a little" | "up slightly" | "slightly up" | "a bit up" | "a little up" | "back up a bit" | "back up a little" => ("up", 4),
        "up a lot" | "way up" | "all the way up" | "back up a lot" | "to top" | "to the top" => ("up", 12),
        "left" | "more left" | "left more" => ("left", 6),
        "right" | "more right" | "right more" => ("right", 6),
        _ => return None,
    };
    Some(("scroll", json!({"direction": dir, "amount": amount})))
}

/// Instant <20ms local fast-path for standard browser/desktop navigation, editing, zoom,
/// window, and volume/media hotkeys.
fn instant_nav_hotkey(cmd: &str) -> Option<(&'static str, Value)> {
    if let Some(to) = cmd.strip_prefix("move your text to ") {
        return Some(("move_reply", json!({"to": to.replace(' ', "-"), "keep": true})));
    }
    if let Some(to) = cmd.strip_prefix("move your bar to ") {
        let to = to.strip_prefix("the ").unwrap_or(to).replace(' ', "-");
        return buadive_cursor::notch::SPOTS.iter().any(|(spot, _)| *spot == to)
            .then(|| ("move_notch", json!({"to": to})));
    }
    if let Some(n) = cmd.strip_prefix("reopen ").and_then(|r| r.strip_suffix(" tabs")).and_then(|n| n.parse::<u8>().ok()).filter(|n| (1..=5).contains(n)) {
        return Some(("hotkey", if n == 1 { json!({"keys": "ctrl+shift+t"}) } else { json!({"keys": "ctrl+shift+t", "times": n}) }));
    }
    if let Some(n) = cmd.strip_prefix("volume to ").and_then(|n| n.parse::<u32>().ok()).filter(|n| *n <= 100) {
        return Some(("set_volume", json!({"to": n})));
    }
    if let Some(n) = cmd.strip_prefix("volume by ").and_then(|n| n.parse::<i32>().ok()) {
        return Some(("set_volume", json!({"by": n})));
    }
    if let Some(n) = cmd.strip_prefix("brightness by ").and_then(|n| n.parse::<i32>().ok()) {
        return Some(("set_brightness", json!({"by": n})));
    }
    if let Some(n) = cmd.strip_prefix("brightness to ").and_then(|n| n.parse::<u32>().ok()).filter(|n| *n <= 100) {
        return Some(("set_brightness", json!({"to": n})));
    }
    if let Some(key) = cmd.strip_prefix("press ").filter(|k| matches!(*k, "space" | "tab" | "down" | "up" | "left" | "right") || k.strip_prefix('f').is_some_and(|n| n.parse::<u8>().is_ok_and(|n| (1..=12).contains(&n)))) {
        return Some(("hotkey", json!({"keys": key})));
    }
    if let Some(n) = cmd.strip_prefix("go to tab ").and_then(|n| n.parse::<u8>().ok()).filter(|n| (1..=8).contains(n)) {
        return Some(("hotkey", json!({"keys": format!("ctrl+{n}")})));
    }
    match cmd {
        "go back" | "navigate back" => Some(("hotkey", json!({"keys": "alt+left"}))),
        "go forward" | "navigate forward" => Some(("hotkey", json!({"keys": "alt+right"}))),
        "refresh" | "reload" | "refresh page" | "reload page" | "refresh this page" | "reload this page" => {
            Some(("hotkey", json!({"keys": "ctrl+r"})))
        }
        "close tab" | "close this tab" => Some(("hotkey", json!({"keys": "ctrl+w"}))),
        "new tab" | "open new tab" | "open a new tab" => Some(("hotkey", json!({"keys": "ctrl+t"}))),
        "next tab" | "switch to next tab" => Some(("hotkey", json!({"keys": "ctrl+tab"}))),
        "previous tab" | "prev tab" | "last tab" | "switch to previous tab" => {
            Some(("hotkey", json!({"keys": "ctrl+shift+tab"})))
        }
        "reopen tab" | "reopen closed tab" | "reopen last tab" => {
            Some(("hotkey", json!({"keys": "ctrl+shift+t"})))
        }
        "show desktop" => Some(("hotkey", json!({"keys": "win+d"}))),
        "go to last tab" => Some(("hotkey", json!({"keys": "ctrl+9"}))),
        "undo" | "undo that" | "undo last" | "undo it" => Some(("hotkey", json!({"keys": "ctrl+z", "undo": true}))),
        "redo" | "redo that" | "redo it" => Some(("hotkey", json!({"keys": "ctrl+y"}))),
        "copy" | "copy that" | "copy this" | "copy it" => Some(("hotkey", json!({"keys": "ctrl+c"}))),
        "paste" | "paste it" | "paste that" | "paste here" => Some(("hotkey", json!({"keys": "ctrl+v"}))),
        "cut" | "cut that" | "cut this" => Some(("hotkey", json!({"keys": "ctrl+x"}))),
        "select all" | "select everything" => Some(("hotkey", json!({"keys": "ctrl+a"}))),
        "save" | "save this" | "save file" | "save it" => Some(("hotkey", json!({"keys": "ctrl+s"}))),
        "zoom in" | "zoom in a bit" => Some(("hotkey", json!({"keys": "ctrl++"}))),
        "zoom out" | "zoom out a bit" => Some(("hotkey", json!({"keys": "ctrl+-"}))),
        "restore window" => Some(("window_control", json!({"action": "restore", "title": ""}))),
        "switch window" => Some(("hotkey", json!({"keys": "alt+tab"}))),
        "snap window right" => Some(("hotkey", json!({"keys": "win+right"}))),
        "snap window left" => Some(("hotkey", json!({"keys": "win+left"}))),
        // Windows keeps it in Pictures\Screenshots, and it can be pasted.
        // It goes to the clipboard.
        "copy a picture of the window" => Some(("hotkey", json!({"keys": "alt+printscreen"}))),
        "take a screenshot" => Some(("hotkey", json!({"keys": "win+printscreen"}))),
        "print page" => Some(("hotkey", json!({"keys": "ctrl+p"}))),
        "open task manager" => Some(("hotkey", json!({"keys": "ctrl+shift+escape"}))),
        "raise the brightness" => Some(("set_brightness", json!({"by": 20}))),
        "raise the brightness a bit" => Some(("set_brightness", json!({"by": 10}))),
        "lower the brightness" => Some(("set_brightness", json!({"by": -20}))),
        "lower the brightness a bit" => Some(("set_brightness", json!({"by": -10}))),
        "lock the computer" => Some(("lock_screen", json!({}))),
        "open start menu" => Some(("hotkey", json!({"keys": "win"}))),
        // Windows knows what plays in any program, so the page need not be read or be in front.
        "pause" | "pause it" | "pause video" | "pause the video" | "pause this video" | "pause music" | "pause the music" | "play it" | "play video" | "play the video" | "play music" | "play the music"
        | "resume" | "resume video" | "resume the video" | "resume music" | "unpause" => {
            let of = if cmd.ends_with("video") { "video" } else if cmd.ends_with("music") { "music" } else { "" };
            Some(("media", json!({"action": if cmd.starts_with("pause") { "pause" } else { "play" }, "of": of})))
        }
        "open incognito" => Some(("open_url", json!({"url": "https://www.google.com/", "incognito": true}))),
        "raise the volume a bit" => Some(("hotkey", json!({"keys": "volume_up", "times": 2}))),
        "lower the volume a bit" => Some(("hotkey", json!({"keys": "volume_down", "times": 2}))),
        "reset zoom" | "actual size" => Some(("hotkey", json!({"keys": "ctrl+0"}))),
        "find on page" | "open find" => Some(("hotkey", json!({"keys": "ctrl+f"}))),
        "press enter" | "hit enter" => Some(("hotkey", json!({"keys": "enter"}))),
        "press escape" | "hit escape" | "deselect" => Some(("hotkey", json!({"keys": "escape"}))),
        "volume up" | "turn up the volume" | "turn volume up" | "louder" => {
            Some(("hotkey", json!({"keys": "volume_up"})))
        }
        "volume down" | "turn down the volume" | "turn volume down" | "quieter" => {
            Some(("hotkey", json!({"keys": "volume_down"})))
        }
        // One key press moves the volume by 2%, too little to notice when spoken.
        "raise the volume" => Some(("hotkey", json!({"keys": "volume_up", "times": 5}))),
        "lower the volume" => Some(("hotkey", json!({"keys": "volume_down", "times": 5}))),
        "next song" | "next track" | "skip song" | "skip track" => {
            Some(("hotkey", json!({"keys": "media_next"})))
        }
        "previous song" | "previous track" | "last song" => {
            Some(("hotkey", json!({"keys": "media_prev"})))
        }
        "minimize" | "minimize window" | "minimize this" | "minimize this window" => {
            Some(("window_control", json!({"action": "minimize", "title": ""})))
        }
        "maximize" | "maximize window" | "maximize this" | "maximize this window" => {
            Some(("window_control", json!({"action": "maximize", "title": ""})))
        }
        _ => None,
    }
}

/// Instant YouTube deep-search launcher: turns `"open skydive's launch video on youtube"`,
/// `"play lofi beats on youtube"`, `"put a youtube video about rust"`, or `"search youtube for X"`
/// directly into `open_url("https://www.youtube.com/results?search_query=...")` with zero wasted
/// screenshot/list_apps turns. When the user asked to open/play/watch/put a video, sets
/// `has_trailing_clause = true` so the LLM immediately clicks the matching `/watch?v=` result.
fn youtube_search_launch(goal: &str, is_final: bool) -> Option<LocalLaunch> {
    let cmd = command(goal);
    let (query, should_open_video) = if let Some(q) = cmd
        .strip_prefix("search youtube for ")
        .or_else(|| cmd.strip_prefix("search on youtube for "))
        .or_else(|| cmd.strip_prefix("search youtube "))
    {
        if !is_final {
            return None;
        }
        (q.trim(), false)
    } else if let Some(head) = cmd
        .strip_suffix(" on youtube")
        .or_else(|| cmd.strip_suffix(" in youtube"))
    {
        let q = head
            .strip_prefix("open ")
            .or_else(|| head.strip_prefix("play "))
            .or_else(|| head.strip_prefix("watch "))
            .or_else(|| head.strip_prefix("put on "))
            .or_else(|| head.strip_prefix("put "))
            .or_else(|| head.strip_prefix("find "))
            .or_else(|| head.strip_prefix("look up "))
            .or_else(|| head.strip_prefix("pull up "))?
            .trim();
        (q, true)
    } else if is_final {
        let rest = cmd
            .strip_prefix("open ")
            .or_else(|| cmd.strip_prefix("play "))
            .or_else(|| cmd.strip_prefix("watch "))
            .or_else(|| cmd.strip_prefix("put on "))
            .or_else(|| cmd.strip_prefix("put "))?;
        let after_yt = rest
            .strip_prefix("a youtube video ")
            .or_else(|| rest.strip_prefix("youtube video "))
            .or_else(|| rest.strip_prefix("a yt video "))
            .or_else(|| rest.strip_prefix("yt video "))?;
        let q = after_yt
            .strip_prefix("of ")
            .or_else(|| after_yt.strip_prefix("about "))
            .or_else(|| after_yt.strip_prefix("on "))
            .or_else(|| after_yt.strip_prefix("for "))
            .unwrap_or(after_yt)
            .trim();
        (q, true)
    } else {
        return None;
    };

    let clean = query
        .trim_start_matches("a ")
        .trim_start_matches("the ")
        .trim();
    if clean.len() < 2 || matches!(clean, "video" | "videos" | "music" | "something" | "this" | "that" | "it") {
        return None;
    }

    let url = format!(
        "https://www.youtube.com/results?search_query={}",
        encode_query_param(clean)
    );
    Some(LocalLaunch {
        tool: "open_url",
        args: json!({"url": url}),
        has_trailing_clause: should_open_video || !is_final,
    })
}

/// Instant mid-sentence launcher for action-in-app phrases like `"make it in blender"`,
/// `"play krillion for me"`, or `"play chess against the bot"` so the target app/game opens
/// immediately (<25ms) while the LLM plans the task!
fn action_in_target_launch(goal: &str) -> Option<LocalLaunch> {
    let cmd = command(goal);
    if cmd.ends_with(" in blender") || cmd.starts_with("make a ") && cmd.contains(" in blender") {
        return Some(LocalLaunch {
            tool: "open_app",
            args: json!({"app": "blender"}),
            has_trailing_clause: true,
        });
    }
    if [
        "play krillion",
        "play krillian",
        "play krilion",
        "play krilian",
        "play grillian",
    ]
    .iter()
    .any(|p| cmd == *p || cmd.starts_with(&format!("{p} ")))
    {
        return Some(LocalLaunch {
            tool: "switch_tab",
            args: json!({"target": "krillion", "fallback_url": "https://krillion.io/"}),
            has_trailing_clause: true,
        });
    }
    if cmd.starts_with("play chess") || (cmd.contains("chess.com") && cmd.contains("checkmate")) {
        return Some(LocalLaunch {
            tool: "switch_tab",
            args: json!({"target": "chess", "fallback_url": "https://www.chess.com/play/computer"}),
            has_trailing_clause: true,
        });
    }
    None
}

pub(crate) fn encode_query_param(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 16);
    let mut prev_space = false;
    for b in s.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(b as char);
                prev_space = false;
            }
            b' ' | b'\t' | b'\n' | b'\r' => {
                if !prev_space && !out.is_empty() {
                    out.push('+');
                    prev_space = true;
                }
            }
            other => {
                out.push_str(&format!("%{:02X}", other));
                prev_space = false;
            }
        }
    }
    while out.ends_with('+') {
        out.pop();
    }
    out
}

/// Instant <15ms fast-path for `"open (my) file explorer and go to downloads/desktop/documents"`
/// and `"search <query> on google"` / `"google <query>"` (when final).
fn direct_folder_or_web_search(goal: &str, is_final: bool) -> Option<LocalLaunch> {
    let cmd = command(goal);
    for (needle, folder) in [
        ("go to downloads", "Downloads"),
        ("to downloads", "Downloads"),
        ("go to desktop", "Desktop"),
        ("go to documents", "Documents"),
        ("go to pictures", "Pictures"),
        ("go to videos", "Videos"),
    ] {
        if cmd.contains("explorer") && cmd.ends_with(needle) {
            return Some(LocalLaunch {
                tool: "open_path",
                args: json!({"path": folder}),
                has_trailing_clause: !is_final,
            });
        }
    }
    if is_final {
        let google_q = cmd
            .strip_prefix("google ")
            .or_else(|| cmd.strip_prefix("search google for "))
            .or_else(|| cmd.strip_prefix("search on google for "))
            .or_else(|| {
                cmd.strip_suffix(" on google").and_then(|h| {
                    h.strip_prefix("search ")
                        .or_else(|| h.strip_prefix("search for "))
                        .or_else(|| h.strip_prefix("look up "))
                })
            });
        if let Some(q) = google_q.map(str::trim).filter(|q| q.len() >= 2) {
            return Some(LocalLaunch {
                tool: "open_url",
                args: json!({"url": format!("https://www.google.com/search?q={}", encode_query_param(q))}),
                has_trailing_clause: false,
            });
        }
    }
    None
}

/// Dispatches unambiguous launches immediately — including mid-sentence prefixes like
/// "open google docs and", "open calculator and", or "open blender, delete the cube"
/// so the browser or desktop app opens in <25ms WHILE the user keeps speaking!
pub fn early_launch(input: &buadive_core::SteerEvent, apps: Option<&AppCatalog>) -> Option<LocalLaunch> {
    // A whole command that only changes the view was heard. It needs no end of sentence.
    if input.signal == buadive_core::SteerSignal::FirstStep && buadive_core::portuguese::is_instant(&input.text) {
        let (tool, args) = launch_with_catalog_state(&input.text, true, apps)?;
        return Some(LocalLaunch { tool, args, has_trailing_clause: true });
    }
    if input.is_final {
        // Portuguese requests with several parts, such as "abre o eBay, pesquisa carros
        // antigos, até 5 mil". The first part runs now and the rest follows.
        let steps = buadive_core::portuguese::direct_steps(&input.text);
        if steps.len() > 1 && buadive_core::portuguese::canonical(&steps[0]).is_some() {
            if let Some((tool, args)) = launch_with_catalog_state(&steps[0], true, apps) {
                return Some(LocalLaunch { tool, args, has_trailing_clause: true });
            }
            if let Some(launch) = direct_folder_or_web_search(&steps[0], true) {
                return Some(LocalLaunch { has_trailing_clause: true, ..launch });
            }
        }
    }
    if let Some(special) = direct_folder_or_web_search(&input.text, input.is_final) {
        return Some(special);
    }
    if let Some((tool, args)) = launch_with_catalog_state(&input.text, input.is_final, apps) {
        return Some(LocalLaunch {
            tool,
            args,
            has_trailing_clause: !input.is_final,
        });
    }
    if let Some(yt) = youtube_search_launch(&input.text, input.is_final) {
        return Some(yt);
    }
    if let Some(act) = action_in_target_launch(&input.text) {
        return Some(act);
    }
    let raw = input.text.trim().trim_end_matches(['.', '!', '?']);
    let low = raw.to_ascii_lowercase();

    // 1. Trailing conjunction (works even on a paused partial like "Open Calculator and")
    for suffix in [" and", " then", " e", " depois", ","] {
        if let Some(head) = low.strip_suffix(suffix) {
            let head_raw = &raw[..head.len()];
            if let Some((tool, args)) = launch_with_catalog_state(head_raw.trim_end_matches(','), false, apps) {
                return Some(LocalLaunch {
                    tool,
                    args,
                    has_trailing_clause: true,
                });
            }
        }
    }
    // 2. Multi-clause sentence: "open google docs and type what's up" / "go back to whatsapp and message saim"
    for sep in [" and ", " then ", " e depois ", " e ", " depois ", ", "] {
        if let Some(pos) = low.find(sep) {
            let head_raw = &raw[..pos];
            let tail = &raw[pos + sep.len()..];
            if !tail.trim().is_empty() {
                if let Some((tool, args)) = launch_with_catalog_state(head_raw.trim_end_matches(','), input.is_final, apps) {
                    return Some(LocalLaunch {
                        tool,
                        args,
                        has_trailing_clause: true,
                    });
                }
            }
        }
    }
    None
}

/// Opening something is reversible and shows at once whether it worked.
pub(crate) fn is_opening(launch: &LocalLaunch) -> bool {
    matches!(launch.tool, "open_app" | "open_url" | "open_path" | "switch_tab")
        || launch.tool == "window_control" && launch.args["action"] == "focus"
}

/// A later instruction of the same sentence that needs neither the model nor the screen.
pub(crate) fn follow_up(step: &str, more: bool, apps: Option<&AppCatalog>) -> Option<LocalLaunch> {
    let words = step.split_whitespace().count();
    let launch = early_launch(&buadive_core::SteerEvent::voice_final(step, words), apps)?;
    (!launch.has_trailing_clause && !buadive_providers::is_consequential_step(launch.tool, &launch.args))
        .then_some(LocalLaunch { has_trailing_clause: more, ..launch })
}

/// Whether two local actions ask for the same thing. "Desce" heard early and "desce um
/// pouco" in the final words are one scroll, not two.
pub(crate) fn same_action(tool: &str, args: &Value, other: &str, more: &Value) -> bool {
    tool == other && (args == more || tool == "scroll" && args["direction"] == more["direction"])
}

/// Instructions still to run after `done`, the actions already taken while the user spoke.
/// If the live text was wrong, the whole sentence runs, or `None` when that needs the model.
pub(crate) fn remaining_steps(sentence: &str, done: &[(&'static str, Value)], apps: Option<&AppCatalog>) -> Option<Vec<String>> {
    let steps = buadive_core::portuguese::steps(sentence);
    for steps in [&steps, &buadive_core::portuguese::direct_steps(sentence)] {
        let matches = steps.len() >= done.len() && steps.iter().zip(done).all(|(step, done)| {
            follow_up(step, false, apps).is_some_and(|l| same_action(l.tool, &l.args, done.0, &done.1))
        });
        if matches {
            return Some(steps[done.len()..].to_vec());
        }
    }
    steps.iter().all(|s| follow_up(s, false, apps).is_some()).then_some(steps)
}

/// Location questions point to an existing control or text. Preserve filenames and punctuation.
pub(crate) fn location_query(goal: &str) -> Option<String> {
    let cmd = command(goal);
    let mut q = ["show me where ", "show where ", "where exactly is ", "where is ",
        "where's ", "where’s ", "where can i find ", "where does it say ", "point out ",
        "point to ", "highlight ", "locate ", "find on screen "]
        .iter().find_map(|prefix| cmd.strip_prefix(prefix))?.trim();
    for suffix in [" please", " on my screen", " on the screen", " on this page", " on screen",
        " written", " located", " shown", " is", " appears"] {
        q = q.strip_suffix(suffix).unwrap_or(q).trim();
    }
    for prefix in ["is ", "it says ", "it reads ", "i can find ", "the ", "file named ",
        "file called ", "file ", "words ", "word ", "phrase ", "text "] {
        q = q.strip_prefix(prefix).unwrap_or(q).trim();
    }
    for suffix in [" file", " button", " link"] {
        q = q.strip_suffix(suffix).unwrap_or(q).trim();
    }
    let q = q.trim_matches(['"', '\'', '“', '”', '‘', '’']).trim();
    (!q.is_empty()).then(|| q.to_lowercase())
}

fn contains_phrase(text: &str, q: &str) -> bool {
    text.match_indices(q).any(|(i, _)| {
        let is_word = |c: char| c.is_alphanumeric() || c == '_';
        !text[..i].chars().next_back().is_some_and(is_word)
            && !text[i + q.len()..].chars().next().is_some_and(is_word)
    })
}

pub(crate) fn point_out(goal: &str, snap: &UiSnapshot) -> Option<LocalLaunch> {
    let q = location_query(goal)?;
    let mut best = 0;
    let mut hit = None;
    for node in &snap.nodes {
        if node.rect.is_empty() || matches!(node.role.as_str(), "doc" | "window" | "pane") {
            continue;
        }
        let mut score = 0;
        for field in [node.name.as_str(), node.value.as_deref().unwrap_or("")] {
            let text = field.trim().to_lowercase();
            if text == q {
                score = 2;
                break;
            }
            // Never silently select the wrong file by matching a prefix like setup.exe.bak.
            if !q.contains('.') && q.chars().count() >= 3 && contains_phrase(&text, &q) {
                score = 1;
            }
        }
        if score > best {
            best = score;
            hit = Some(node);
        } else if score == best && hit.is_some_and(|n| n.rect != node.rect) {
            hit = None;
        }
    }
    let node = hit?;
    let label = if best == 2 && node.name.eq_ignore_ascii_case(&q) {
        node.name.as_str()
    } else { &q };
    Some(LocalLaunch {
        tool: "annotate_screen",
        args: json!({"id": node.id, "label": label, "arrow": false}),
        has_trailing_clause: false,
    })
}

pub fn playback(goal: &str, snap: &UiSnapshot) -> Option<(&'static str, Value)> {
    let cmd = command(goal);
    let is_youtube_watch = snap.nodes.iter().any(|n| {
        n.role == "doc"
            && n.value
                .as_deref()
                .is_some_and(|url| url.starts_with("https://www.youtube.com/watch?"))
    });
    let is_media_window = is_youtube_watch || {
        let t = snap.window.title.to_ascii_lowercase();
        let p = snap.window.process_name.to_ascii_lowercase();
        [
            "youtube",
            "spotify",
            "netflix",
            "twitch",
            "vlc",
            "media player",
            "prime video",
            "disney+",
            "soundcloud",
        ]
        .iter()
        .any(|k| t.contains(k) || p.contains(k))
    };

    // The button of the YouTube player for a key: "Pause (k)", "Pausar atalho do teclado k". It says
    // what it would do, which is also how things are now. If they are as wanted already, nothing is
    // pressed, as the key would undo it.
    let player = |key: &str, would: &[&str], would_undo: &[&str]| -> Option<(&'static str, Value)> {
        if !is_youtube_watch {
            return None;
        }
        let mut matches = snap.nodes.iter().filter(|n| n.role == "btn" && n.is_enabled).filter_map(|n| {
            let name = n.name.trim().to_lowercase();
            (name.ends_with(&format!("({key})")) || name.ends_with(&format!(" {key}")) && (name.contains("shortcut") || name.contains("atalho"))).then_some((n, name))
        });
        let (button, name) = matches.next()?;
        if matches.next().is_some() {
            return None;
        }
        let begins = |all: &[&str]| all.iter().any(|w| name.starts_with(w));
        if begins(would_undo) {
            return Some(("wait", json!({"ms": 1})));
        }
        begins(would).then(|| ("click", json!({"id": button.id})))
    };
    const PAUSES: &[&str] = &["pause", "pausa"];
    const PLAYS: &[&str] = &["play", "reproduz", "assistir", "tocar", "replay", "repetir", "retomar"];
    const MUTES: &[&str] = &["mute", "desativar", "silenciar", "sem som", "desligar"];
    const UNMUTES: &[&str] = &["unmute", "ativar", "reativar", "com som", "ligar"];
    const FILLS: &[&str] = &["full", "tela cheia", "modo tela cheia", "modo de tela cheia", "entrar"];
    const LEAVES: &[&str] = &["exit", "sair"];

    // YouTube's own keys go ten seconds at a time.
    let seconds = |way: &str| cmd.strip_prefix(way)?.strip_suffix(" seconds")?.parse::<u32>().ok();
    if let Some((key, n)) = seconds("forward ").map(|n| ("l", n)).or_else(|| seconds("rewind ").map(|n| ("j", n))).filter(|(_, n)| *n >= 10 && is_youtube_watch) {
        return Some(("hotkey", json!({"keys": key, "times": (n + 5) / 10})));
    }
    // The button tells whether it is on, so that asking twice does not turn it off again.
    let named = |starts: &[&str]| {
        let mut hits = snap.nodes.iter().filter(|n| n.is_enabled && n.is_interactive() && { let name = n.name.trim().to_lowercase(); starts.iter().any(|s| name.starts_with(s)) });
        hits.next().filter(|_| hits.next().is_none())
    };
    if let Some(on) = match cmd.as_str() { "subtitles on" => Some(true), "subtitles off" => Some(false), _ => None } {
        let button = named(&["subtitles/closed captions", "legendas/cc", "legendas (c)", "legendas ocultas"])?;
        let is_on = button.state.as_deref()?.split(',').any(|s| s == "checked");
        return Some(if is_on == on { ("wait", json!({"ms": 1})) } else { ("click", json!({"id": button.id, "name": button.name})) });
    }
    if cmd == "skip this part" {
        let button = named(&["skip", "pular"])?;
        return Some(("click", json!({"id": button.id, "name": button.name})));
    }

    match cmd.as_str() {
        "pause" | "pause it" | "pause video" | "pause the video" | "pause this video"
        | "pause music" | "pause the music" => {
            if let Some(hit) = player("k", PAUSES, PLAYS) {
                return Some(hit);
            }
            if is_youtube_watch {
                return Some(("hotkey", json!({"keys": "k"})));
            }
            is_media_window.then(|| ("hotkey", json!({"keys": "media_play_pause"})))
        }
        "play" | "play it" | "play video" | "play the video" | "play this video"
        | "resume" | "resume video" | "resume the video" | "resume music" | "unpause" => {
            if let Some(hit) = player("k", PLAYS, PAUSES) {
                return Some(hit);
            }
            if is_youtube_watch {
                return Some(("hotkey", json!({"keys": "k"})));
            }
            is_media_window.then(|| ("hotkey", json!({"keys": "media_play_pause"})))
        }
        "mute" | "mute it" | "mute video" | "mute the video" => {
            if let Some(hit) = player("m", MUTES, UNMUTES) {
                return Some(hit);
            }
            if is_youtube_watch {
                return Some(("hotkey", json!({"keys": "m"})));
            }
            Some(("set_volume", json!({"mute": true})))
        }
        "unmute" | "unmute it" | "unmute video" | "unmute the video" => {
            if let Some(hit) = player("m", UNMUTES, MUTES) {
                return Some(hit);
            }
            if is_youtube_watch {
                return Some(("hotkey", json!({"keys": "m"})));
            }
            Some(("set_volume", json!({"mute": false})))
        }
        "fullscreen" | "full screen" | "make it fullscreen" | "make it full screen" => {
            if let Some(hit) = player("f", FILLS, LEAVES) {
                return Some(hit);
            }
            is_media_window.then(|| ("hotkey", json!({"keys": "f"})))
        }
        "exit fullscreen" | "exit full screen" | "leave fullscreen" => {
            if let Some(hit) = player("f", LEAVES, FILLS) {
                return Some(hit);
            }
            is_media_window.then(|| ("hotkey", json!({"keys": "escape"})))
        }
        "skip forward" | "fast forward" | "forward 10 seconds" | "skip 10 seconds" => {
            if is_youtube_watch {
                return Some(("hotkey", json!({"keys": "l"})));
            }
            is_media_window.then(|| ("hotkey", json!({"keys": "right"})))
        }
        "rewind" | "skip back" | "go back 10 seconds" | "rewind 10 seconds" => {
            if is_youtube_watch {
                return Some(("hotkey", json!({"keys": "j"})));
            }
            is_media_window.then(|| ("hotkey", json!({"keys": "left"})))
        }
        "next video" => {
            if is_youtube_watch {
                return Some(("hotkey", json!({"keys": "shift+n"})));
            }
            is_media_window.then(|| ("hotkey", json!({"keys": "media_next"})))
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_command_that_changes_the_view_runs_before_the_sentence_ends_and_only_once() {
        use buadive_core::SteerEvent;
        for words in ["desce a página", "rola para cima", "abre uma nova aba", "aumenta o volume", "próxima música", "atualiza a página", "scroll down"] {
            let launch = early_launch(&SteerEvent::first_step(words.to_string()), None);
            assert!(launch.is_some_and(|l| l.has_trailing_clause), "{words}");
        }
        for words in ["fecha a aba", "envia a mensagem", "apaga tudo"] {
            assert!(!buadive_core::portuguese::is_instant(words), "{words}");
        }
        let first = early_launch(&SteerEvent::first_step("desce a página".to_string()), None).unwrap();
        let done = [(first.tool, first.args)];
        assert_eq!(remaining_steps("Desce um pouco a página.", &done, None).unwrap_or_default(), Vec::<String>::new());
        assert!(!same_action("scroll", &json!({"direction": "down"}), "scroll", &json!({"direction": "up"})));
    }
    #[test]
    fn location_questions_highlight_one_visible_match_without_opening_it() {
        let make = |name: &str, top| serde_json::from_value::<buadive_uia::UiNode>(json!({
            "id": format!("e{top}"), "role":"item", "name":name, "actions":[],
            "rect":{"left":12, "top":top, "right":252, "bottom":top+24}
        })).unwrap();
        let mut snap = UiSnapshot::default();
        snap.nodes.push(make("Report.pdf", 10));
        snap.nodes.push(make("Report.pdf.bak", 40));
        snap.nodes.push(make("Your payment is due on Friday", 70));
        for goal in ["Show me where the file Report.pdf is", "Where is report.pdf?",
            "Can you point to the Report.pdf file?"] {
            let launch = point_out(goal, &snap).unwrap();
            assert_eq!(launch.tool, "annotate_screen");
            assert_eq!(launch.args["id"], "e10");
        }
        for goal in ["Where is 'payment' written?", "Show me where it says payment is due",
            "Show me where payment is written",
            "Where does it say Friday?"] {
            assert_eq!(point_out(goal, &snap).unwrap().args["id"], "e70");
        }
        snap.nodes.push(make("Payment history", 100));
        for goal in ["Where is payment written", "Where is pay", "Open Report.pdf",
            "Where is missing.pdf", "Show me where report.pdf is and open it"] {
            assert!(point_out(goal, &snap).is_none(), "{goal}");
        }
    }

    #[test]
    fn launch_at_a_clear_clause_boundary() {
        use buadive_core::SteerEvent;
        let partial = |text| SteerEvent::voice_partial(text, text, 3);
        let final_ev = |text| SteerEvent::voice_final(text, 6);

        let yt = early_launch(&partial("Open YouTube and"), None).unwrap();
        assert_eq!((yt.tool, yt.args), launch("Open YouTube").unwrap());
        assert!(yt.has_trailing_clause);

        let docs_mid = early_launch(&partial("Uh, can you open Google Docs and"), None).unwrap();
        assert_eq!(docs_mid.tool, "open_url");
        assert_eq!(docs_mid.args["url"], "https://docs.new");
        assert!(docs_mid.has_trailing_clause);

        let docs_full = early_launch(&final_ev("Open docs and type what's up"), None).unwrap();
        assert_eq!(docs_full.tool, "open_url");
        assert_eq!(docs_full.args["url"], "https://docs.new");
        assert!(docs_full.has_trailing_clause);

        let blender_comma = early_launch(&final_ev("Open Blender, delete the cube"), None).unwrap();
        assert_eq!(blender_comma.tool, "open_app");
        assert_eq!(blender_comma.args["app"], "blender");
        assert!(blender_comma.has_trailing_clause);

        let file_url = early_launch(
            &final_ev("Open file:///C:/Temp/Form.html and fill Full Name"),
            None,
        )
        .unwrap();
        assert_eq!(file_url.tool, "open_url");
        assert_eq!(file_url.args["url"], "file:///C:/Temp/Form.html");
        assert!(file_url.has_trailing_clause);

        assert!(early_launch(&partial("Open YouTube Music"), None).is_none());
        assert!(early_launch(&partial("Open my account"), None).is_none());
        assert!(early_launch(&partial("Don't open YouTube"), None).is_none());
    }

    #[test]
    fn portuguese_commands_run_locally() {
        use buadive_core::SteerEvent;
        let run = |text: &str| early_launch(&SteerEvent::voice_final(text, 6), None);
        let calc = run("Abra a calculadora.").unwrap();
        assert_eq!((calc.tool, calc.args["app"].as_str(), calc.has_trailing_clause), ("open_app", Some("calculator"), false));
        assert_eq!(run("Abre o YouTube").unwrap().args["url"], "https://www.youtube.com/");
        assert_eq!(run("Rola a página para baixo").unwrap().tool, "scroll");
        assert_eq!(run("Fecha essa aba").unwrap().args["keys"], "ctrl+w");
        assert_eq!(run("Aumenta o volume").unwrap().args["times"], 5);
        let bar = run("Move a barra para a direita").unwrap();
        assert_eq!((bar.tool, bar.args["to"].as_str()), ("move_notch", Some("right")));
        assert_eq!(run("Abre a pasta de downloads").unwrap().args["path"], "Downloads");
        let search = run("Abre o YouTube e procura receita de bolo.").unwrap();
        assert_eq!(search.args["url"], "https://www.youtube.com/results?search_query=receita+de+bolo");
        assert!(!search.has_trailing_clause);
        // The first step opens at once and the model continues from there.
        let more = run("Abre o Discord e manda uma mensagem para o João").unwrap();
        assert_eq!((more.args["app"].as_str(), more.has_trailing_clause), (Some("discord"), true));
        for text in ["Não abra o YouTube", "Manda uma mensagem para a Ana", "Escreve um texto sobre o Discord"] {
            assert!(run(text).is_none(), "{text}");
        }
        // Mid-sentence, "volta" may still become "volta para o WhatsApp".
        assert!(early_launch(&SteerEvent::voice_partial("Volta", "Volta", 1), None).is_none());
    }

    /// The user's sentence: Brave comes forward and Wikipedia opens during the sentence, so
    /// nothing is left once it ends.
    #[test]
    fn a_browser_and_a_site_run_while_they_are_named() {
        for sentence in [
            "Você poderia abrir este navegador Brave que já está aberto e entrar no site da Wikipédia?",
            "Você pode clicar nesse navegador Brave que já está em aberto e entrar no site da Wikipedia?",
        ] {
            let mut done = Vec::new();
            for part in buadive_core::portuguese::ready_steps(sentence, false) {
                let ev = buadive_core::SteerEvent::first_step(part.clone());
                assert!(is_opening(&early_launch(&ev, None).unwrap()), "{part}");
                let run = follow_up(&part, true, None).unwrap();
                done.push((run.tool, run.args));
            }
            assert_eq!(done, [
                ("open_app", json!({"app": "brave"})),
                ("open_url", json!({"url": "https://pt.wikipedia.org/"})),
            ]);
            assert_eq!(remaining_steps(sentence, &done, None).unwrap().len(), 0);
        }
    }

    #[test]
    fn a_whole_sentence_can_run_without_the_model() {
        let done = [launch("abrir bloco de notas").unwrap()];
        let rest = remaining_steps("Abra o bloco de notas e cole o código.", &done, None).unwrap();
        assert_eq!(rest, ["cole o código"]);
        assert_eq!(follow_up(&rest[0], false, None).unwrap().args["keys"], "ctrl+v");
        assert_eq!(remaining_steps("Abra o bloco de notas.", &done, None).unwrap().len(), 0);
        // Heard wrong while speaking: the finished sentence decides.
        let youtube = [launch("abre o youtube").unwrap()];
        assert_eq!(remaining_steps("Abre o YouTube e procura receita de bolo.", &youtube, None).unwrap().len(), 1);
        assert!(remaining_steps("Abra a calculadora e some dois mais dois", &done, None).is_none());
        // Two parts ran during the sentence. Only the conditions are left for the model.
        let request = "Abra o eBay, pesquise por carros antigos, precisa ser até 5000 dólares, não quero carros da Ford.";
        let done = [launch("abra o ebay").unwrap(), launch("pesquise por carros antigos no ebay").unwrap()];
        assert_eq!(remaining_steps(request, &done, None).unwrap(), ["precisa ser até 5000 dólares", "não quero carros da ford"]);
        // Heard only at the end: go straight to the results.
        let first = early_launch(&buadive_core::SteerEvent::voice_final(request, 16), None).unwrap();
        assert_eq!(first.args["url"], "https://www.ebay.com/sch/i.html?_nkw=carros+antigos");
        assert!(first.has_trailing_clause);
        assert_eq!(remaining_steps(request, &[(first.tool, first.args)], None).unwrap().len(), 2);
        // These need the model or the screen.
        for step in ["escreve um poema", "clica no primeiro vídeo", "manda oi para o joão"] {
            assert!(follow_up(step, false, None).is_none(), "{step}");
        }
    }

    #[test]
    fn launch_only_exact_goals() {
        assert!(launch("Uh again you open Youtube.").is_some());
        assert_eq!(
            launch("Uh, can you open Google Docs.").unwrap().1["url"],
            "https://docs.new"
        );
        assert!(launch("open youtube and find music").is_none());
        assert!(launch("do not open YouTube").is_none());
        assert!(launch("open youtube.example").is_none());
        assert!(playback("pause it", &UiSnapshot::default()).is_none());
    }

    #[test]
    fn fast_paths_scroll_nav_and_youtube_video_queries() {
        use buadive_core::SteerEvent;
        let final_ev = |text| SteerEvent::voice_final(text, 6);
        let partial_ev = |text| SteerEvent::voice_partial(text, text, 4);

        let sc = early_launch(&final_ev("Can you scroll down?"), None).unwrap();
        assert_eq!(sc.tool, "scroll");
        assert_eq!(sc.args["direction"], "down");
        assert!(!sc.has_trailing_clause);

        let sc_up = early_launch(&final_ev("Please scroll back up."), None).unwrap();
        assert_eq!(sc_up.tool, "scroll");
        assert_eq!(sc_up.args["direction"], "up");
        assert_eq!(sc_up.args["amount"], 7);

        let sc_lot = early_launch(&final_ev("Scroll back up a lot"), None).unwrap();
        assert_eq!(sc_lot.args["amount"], 12);

        let yt = early_launch(&final_ev("Can you open sky dive's launch video on youtube?"), None).unwrap();
        assert_eq!(yt.tool, "open_url");
        assert_eq!(
            yt.args["url"],
            "https://www.youtube.com/results?search_query=sky+dive%27s+launch+video"
        );
        assert!(yt.has_trailing_clause);

        let yt_put = early_launch(&final_ev("Put a youtube video about rust async"), None).unwrap();
        assert_eq!(yt_put.tool, "open_url");
        assert_eq!(
            yt_put.args["url"],
            "https://www.youtube.com/results?search_query=rust+async"
        );
        assert!(yt_put.has_trailing_clause);

        let yt_search = early_launch(&final_ev("Search youtube for blender donut"), None).unwrap();
        assert_eq!(yt_search.tool, "open_url");
        assert!(!yt_search.has_trailing_clause);

        // Partial "Search youtube for..." waits until utterance finishes so query isn't cut off
        assert!(early_launch(&partial_ev("Search youtube for blender"), None).is_none());

        let back = early_launch(&final_ev("Go back"), None).unwrap();
        assert_eq!(back.tool, "hotkey");
        assert_eq!(back.args["keys"], "alt+left");

        let browser_q = early_launch(&final_ev("Can you open Krillian on my browser?"), None).unwrap();
        assert_eq!(browser_q.tool, "open_url");
        assert_eq!(browser_q.args["url"], "https://krillion.io/");
        assert!(!browser_q.has_trailing_clause);

        let browser_other = early_launch(&final_ev("Can you open zombocom on my browser?"), None).unwrap();
        assert_eq!(browser_other.tool, "open_url");
        assert_eq!(browser_other.args["url"], "https://www.google.com/search?q=zombocom");

        let excal = early_launch(&final_ev("Open excalidraw"), None).unwrap();
        assert_eq!(excal.args["url"], "https://excalidraw.com/");

        let bare = early_launch(&final_ev("Open krea.ai"), None).unwrap();
        assert_eq!(bare.args["url"], "https://krea.ai");

        let dl = early_launch(&final_ev("Can you open my file explorer and go to downloads"), None).unwrap();
        assert_eq!(dl.tool, "open_path");
        assert_eq!(dl.args["path"], "Downloads");
        assert!(!dl.has_trailing_clause);

        let chess = early_launch(&final_ev("Cool so can you go to chess.com"), None).unwrap();
        assert_eq!(chess.args["url"], "https://www.chess.com/");

        let li = early_launch(&final_ev("But can you open LinkedIn"), None).unwrap();
        assert_eq!(li.args["url"], "https://www.linkedin.com/");

        let g = early_launch(&final_ev("Search rust async on google"), None).unwrap();
        assert_eq!(g.args["url"], "https://www.google.com/search?q=rust+async");

        let br = early_launch(&final_ev("Ok, can you open my browser?"), None).unwrap();
        assert_eq!(br.tool, "window_control");
        assert_eq!(br.args["title"], "browser");

        let kr = early_launch(&final_ev("Can you open grillian in this."), None).unwrap();
        assert_eq!(kr.tool, "open_url");
        assert_eq!(kr.args["url"], "https://krillion.io/");
    }

    #[test]
    fn disambiguates_go_back_history_vs_go_back_to_target_and_blocks_partial_alt_left() {
        use buadive_core::SteerEvent;
        let partial = |text| SteerEvent::voice_partial(text, text, 3);
        let final_ev = |text| SteerEvent::voice_final(text, 5);

        // CRITICAL: Mid-sentence partial "Now go back." MUST NOT fire alt+left!
        assert!(early_launch(&partial("Now go back."), None).is_none());
        assert!(early_launch(&partial("Go back"), None).is_none());
        // Partial STT mishearing "Now go back to our screen" MUST NOT fire!
        assert!(early_launch(&partial("Now go back to our"), None).is_none());
        assert!(early_launch(&final_ev("Now go back to our screen"), None).is_none());

        // Finalized pure "Now go back." or "Go back to the previous page" DOES use alt+left
        let hist = early_launch(&final_ev("Now go back."), None).unwrap();
        assert_eq!(hist.tool, "hotkey");
        assert_eq!(hist.args["keys"], "alt+left");
        let prev_pg = early_launch(&final_ev("Go back to the previous page"), None).unwrap();
        assert_eq!(prev_pg.tool, "hotkey");
        assert_eq!(prev_pg.args["keys"], "alt+left");

        // "Now go back to WhatsApp." MUST route to switch_tab (never alt+left, never blind duplicate open_url!)
        let wa = early_launch(&final_ev("Now go back to WhatsApp."), None).unwrap();
        assert_eq!(wa.tool, "switch_tab");
        assert_eq!(wa.args["target"], "whatsapp");
        assert_eq!(wa.args["fallback_url"], "https://web.whatsapp.com/");
        assert!(!wa.has_trailing_clause);

        // Multi-clause "Go back to WhatsApp and message Saim" switches tab immediately and continues!
        let wa_multi = early_launch(&final_ev("Go back to WhatsApp and message Saim"), None).unwrap();
        assert_eq!(wa_multi.tool, "switch_tab");
        assert_eq!(wa_multi.args["target"], "whatsapp");
        assert!(wa_multi.has_trailing_clause);

        // Returning to desktop app or browser works too, and NEVER targets BUA Dive itself!
        let paint = early_launch(&final_ev("Switch back to Paint"), None).unwrap();
        assert_eq!(paint.tool, "switch_tab");
        assert_eq!(paint.args["fallback_app"], "paint");
        let br = early_launch(&final_ev("Go back to my browser"), None).unwrap();
        assert_eq!(br.tool, "window_control");
        assert_eq!(br.args["title"], "browser");
        assert!(early_launch(&final_ev("Go back to BUA Dive"), None).is_none());

        // Demo-grade generalized mid-sentence launches:
        let lofi = early_launch(&final_ev("Open lofi music in YouTube"), None).unwrap();
        assert_eq!(lofi.tool, "open_url");
        assert_eq!(lofi.args["url"], "https://www.youtube.com/results?search_query=lofi+music");
        assert!(lofi.has_trailing_clause);

        let bl = early_launch(&final_ev("Now make it in Blender"), None).unwrap();
        assert_eq!(bl.tool, "open_app");
        assert_eq!(bl.args["app"], "blender");
        assert!(bl.has_trailing_clause);

        let kr_play = early_launch(&final_ev("Play Krillion for me and guess the hardest things"), None).unwrap();
        assert_eq!(kr_play.tool, "switch_tab");
        assert_eq!(kr_play.args["target"], "krillion");
        assert!(kr_play.has_trailing_clause);

        // Single-letter "go to x" on partial speech must NOT launch x.com (prefix of "xcalidraw"!)
        assert!(early_launch(&partial("go to x"), None).is_none());
        let x_final = early_launch(&final_ev("go to x"), None).unwrap();
        assert_eq!(x_final.args["url"], "https://x.com/");
        let xcali = early_launch(&final_ev("go to xcalidraw"), None).unwrap();
        assert_eq!(xcali.args["url"], "https://excalidraw.com/");
        // Finalized bare well-known site ("LinkedIn.") fast-switches locally in <50ms!
        let bare_li = early_launch(&final_ev("LinkedIn."), None).unwrap();
        assert_eq!(bare_li.tool, "switch_tab");
        assert_eq!(bare_li.args["fallback_url"], "https://www.linkedin.com/");

        // Instant <20ms mini-actions (edit, zoom, tabs, scroll, volume, media)
        assert_eq!(early_launch(&final_ev("Undo"), None).unwrap().args["keys"], "ctrl+z");
        assert_eq!(early_launch(&final_ev("Redo that"), None).unwrap().args["keys"], "ctrl+y");
        assert_eq!(early_launch(&final_ev("Copy that"), None).unwrap().args["keys"], "ctrl+c");
        assert_eq!(early_launch(&final_ev("Paste here"), None).unwrap().args["keys"], "ctrl+v");
        assert_eq!(early_launch(&final_ev("Zoom in"), None).unwrap().args["keys"], "ctrl++");
        assert_eq!(early_launch(&final_ev("Next tab"), None).unwrap().args["keys"], "ctrl+tab");
        assert_eq!(early_launch(&final_ev("Page down"), None).unwrap().args["keys"], "pagedown");
        assert_eq!(early_launch(&final_ev("Volume up"), None).unwrap().args["keys"], "volume_up");

        // Playback mini-actions work across Spotify/YouTube/general media players
        let mut yt_snap = UiSnapshot::default();
        yt_snap.window.title = "Spotify".into();
        yt_snap.window.process_name = "Spotify.exe".into();
        assert_eq!(playback("Pause", &yt_snap).unwrap().1["keys"], "media_play_pause");
        assert_eq!(playback("Play", &yt_snap).unwrap().1["keys"], "media_play_pause");
        assert_eq!(playback("Mute", &yt_snap).unwrap().1["mute"], true);
        assert_eq!(playback("Skip forward", &yt_snap).unwrap().1["keys"], "right");
    }

    /// The button of the page tells how things are, in both languages. What is so already stays so.
    #[test]
    fn asking_twice_does_not_undo_it() {
        use buadive_uia::UiNode;
        let page = |names: &[&str]| {
            let mut s = UiSnapshot::default();
            s.window.title = "Lofi - YouTube - Brave".into();
            s.nodes.push(UiNode { id: "e1".into(), role: "doc".into(), value: Some("https://www.youtube.com/watch?v=abc".into()), ..Default::default() });
            s.nodes.extend(names.iter().enumerate().map(|(i, n)| UiNode { id: format!("b{i}"), role: "btn".into(), name: n.to_string(), is_enabled: true, ..Default::default() }));
            s
        };
        let loud = page(&["Pausar atalho do teclado k", "Desativar o som atalho do teclado m", "Tela cheia atalho do teclado f", "Próximo (SHIFT+n)"]);
        let silent = page(&["Reproduzir (k)", "Ativar o som (m)", "Sair do modo de tela cheia (f)"]);
        let english = page(&["Pause keyboard shortcut k", "Unmute (m)", "Full screen (f)"]);
        for (say, on, button) in [
            ("Tira o som", &loud, Some("b1")), ("Tira o som", &silent, None), ("Volta o som", &silent, Some("b1")), ("Volta o som", &loud, None), ("Volta o som", &english, Some("b1")), ("Muta", &english, None),
            ("Tela cheia", &loud, Some("b2")), ("Tela cheia", &silent, None), ("Sai da tela cheia", &silent, Some("b2")), ("Sai da tela cheia", &loud, None), ("Coloca em tela cheia", &english, Some("b2")),
        ] {
            let (tool, args) = playback(say, on).unwrap();
            assert_eq!((tool, args["id"].as_str()), (if button.is_some() { "click" } else { "wait" }, button), "{say}");
        }
    }

    #[test]
    fn pages_of_the_settings_open_directly() {
        for (say, page) in [("Abre o Wi-Fi", "ms-settings:network-wifi"), ("Abre as configurações de Bluetooth", "ms-settings:bluetooth"), ("Abre as configurações de som", "ms-settings:sound"), ("Abre a central de notificações", "ms-actioncenter:"), ("Abre o Windows Update", "ms-settings:windowsupdate")] {
            let l = early_launch(&buadive_core::SteerEvent::voice_final(say, 4), None).unwrap();
            assert_eq!((l.tool, l.args["app"].as_str()), ("open_app", Some(page)), "{say}");
        }
        assert_eq!(early_launch(&buadive_core::SteerEvent::voice_final("Tira um print dessa janela", 5), None).unwrap().args["keys"], "alt+printscreen");
    }

    #[test]
    fn the_brightness_and_the_lock_need_no_model() {
        for (say, tool, args) in [
            ("Aumenta o brilho", "set_brightness", json!({"by": 20})), ("Abaixa um pouco o brilho da tela", "set_brightness", json!({"by": -10})), ("Coloca o brilho em 40%", "set_brightness", json!({"to": 40})),
            ("Brilho no máximo", "set_brightness", json!({"to": 100})), ("Aumenta o volume em 10", "set_volume", json!({"by": 10})), ("Diminui o volume em 20", "set_volume", json!({"by": -20})),
            ("Diminui o brilho em 10", "set_brightness", json!({"by": -10})), ("Coloca o volume em 10", "set_volume", json!({"to": 10})), ("Bloqueia a tela", "lock_screen", json!({})),
        ] {
            let l = early_launch(&buadive_core::SteerEvent::voice_final(say, 4), None).unwrap();
            assert_eq!((l.tool, &l.args), (tool, &args), "{say}");
        }
        for say in ["Aumenta o brilho da foto", "Bloqueia esse contato", "Aumenta o brilho do vídeo em 20", "Não bloqueia a tela"] {
            assert!(early_launch(&buadive_core::SteerEvent::voice_final(say, 4), None).is_none(), "{say}");
        }
    }

    /// What plays anywhere is known without reading a page.
    #[test]
    fn music_needs_no_page() {
        for (say, action, of) in [("Pausa a música", "pause", "music"), ("Para o vídeo", "pause", "video"), ("Pausa", "pause", ""), ("Dá play", "play", ""), ("Continua o vídeo", "play", "video")] {
            let ev = buadive_core::SteerEvent::voice_final(say, 2);
            let l = early_launch(&ev, None).unwrap();
            assert_eq!((l.tool, l.args["action"].as_str(), l.args["of"].as_str()), ("media", Some(action), Some(of)), "{say}");
        }
    }
}
