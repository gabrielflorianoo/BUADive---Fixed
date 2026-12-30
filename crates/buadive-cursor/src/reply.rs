//! What the agent says, written on the screen in a text bubble of its own above the taskbar.
//! Clicks go through it and screenshots don't include it.
//!
//! Windows draws the letters here, unlike in the bar: replies can hold names in any script and
//! emoji, and Windows finds a font for each.
use anyhow::{anyhow, Result};
use std::collections::VecDeque;
use std::sync::{mpsc, Mutex};
use std::time::{Duration, Instant};
use tiny_skia::{Color, FillRule, Paint, PathBuilder, Pixmap, PremultipliedColorU8, Transform};
use windows::core::w;
use windows::Win32::Foundation::{COLORREF, HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::{
    CreateCompatibleDC, CreateDIBSection, CreateFontW, DeleteDC, DeleteObject, DrawTextW, SelectObject, SetBkMode,
    SetTextColor, ANTIALIASED_QUALITY, BITMAPINFO, BITMAPINFOHEADER, BI_RGB, CLIP_DEFAULT_PRECIS, DEFAULT_CHARSET,
    DIB_RGB_COLORS, DRAW_TEXT_FORMAT, DT_CALCRECT, DT_EDITCONTROL, DT_NOPREFIX, DT_WORDBREAK, FW_NORMAL,
    OUT_DEFAULT_PRECIS, TRANSPARENT,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, RegisterClassW, ShowWindow, SW_HIDE, SW_SHOWNOACTIVATE,
    WNDCLASSW, WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST,
    WS_EX_TRANSPARENT, WS_POPUP,
};

/// Sizes at 100% scale.
const FONT: i32 = 19;
const TEXT_WIDTH: i32 = 560;
const PADDING: (i32, i32) = (20, 14);
const ABOVE_EDGE: i32 = 28;
const MAX_CHARS: usize = 2400;
/// What stands on the screen at once. A longer answer follows page by page, each with time to read it.
const PAGE_CHARS: usize = 240;
/// A line of its own with these dashes puts what follows into another box, for a few short things
/// that are easier to compare side by side. Longer ones are read page by page instead.
const NEXT_BOX: &str = "---";
const BOXES: usize = 3;
const BOX_CHARS: usize = 160;
const BOX_GAP: i32 = 8;
const FADE: Duration = Duration::from_millis(220);
/// One word at a time, fast enough not to hold up a quick reader.
const PER_WORD: Duration = Duration::from_millis(45);

/// What the agent is about to do, smaller and dimmer above the result.
const THOUGHT_FONT: i32 = 15;
const THOUGHT_CHARS: usize = 180;
const BETWEEN: i32 = 6;
const FROM_SIDE: i32 = 24;
/// A place in use a while ago is free again.
const IN_USE: Duration = Duration::from_secs(20);
/// A place chosen by the agent for one text, not by the user.
const BORROWED: Duration = Duration::from_secs(120);

type Area = (i32, i32, i32, i32);

enum Message {
    Thought(String),
    Say(String),
    /// The beginning of an answer that is still being written.
    Writing(String),
    /// The next part of a long answer.
    Page(String),
}

struct Placing {
    /// Chosen by the user. `None` keeps clear of what is being used.
    spot: Option<Spot>,
    /// Chosen by the agent for now.
    borrowed: Option<(Spot, Instant)>,
    in_use: Vec<Area>,
    since: Instant,
}

/// Where the bubble rests, as a share of the free width and height.
type Spot = (f32, f32);
/// In the order in which they are tried.
const SPOTS: [(&str, Spot); 8] = [
    ("bottom", (0.5, 1.0)), ("top", (0.5, 0.0)), ("bottom-right", (1.0, 1.0)), ("top-right", (1.0, 0.0)),
    ("bottom-left", (0.0, 1.0)), ("top-left", (0.0, 0.0)), ("right", (1.0, 0.5)), ("left", (0.0, 0.5)),
];

static SENDER: Mutex<Option<mpsc::Sender<Message>>> = Mutex::new(None);
static PLACING: Mutex<Option<Placing>> = Mutex::new(None);

fn placing<T>(body: impl FnOnce(&mut Placing) -> T) -> T {
    let mut lock = PLACING.lock().unwrap_or_else(|e| e.into_inner());
    body(lock.get_or_insert_with(|| Placing { spot: std::fs::read_to_string(file()).ok().and_then(|s| spot(&s)), borrowed: None, in_use: Vec::new(), since: Instant::now() }))
}

fn file() -> std::path::PathBuf {
    buadive_core::AppConfig::config_path().with_file_name("reply-position.txt")
}

/// The place that the user chose, or "auto".
pub fn place_name() -> &'static str {
    let chosen = placing(|p| p.spot);
    SPOTS.iter().find(|(_, s)| Some(*s) == chosen).map_or("auto", |(name, _)| name)
}

/// The next place in the list, for the button in Settings.
pub fn next_place() -> &'static str {
    let now = SPOTS.iter().position(|(n, _)| *n == place_name());
    let next = now.map_or(0, |i| i + 1);
    SPOTS.get(next).map_or("auto", |(name, _)| name)
}

fn spot(name: &str) -> Option<Spot> {
    let name = name.trim().to_ascii_lowercase().replace([' ', '_'], "-");
    SPOTS.iter().find(|(n, _)| *n == name).map(|(_, s)| *s)
}

/// Where the user wants the texts: a place such as "top-left", or "auto". False if unknown.
pub fn set_place(name: &str) -> bool {
    let auto = name.trim().eq_ignore_ascii_case("auto");
    let to = spot(name);
    if auto || to.is_some() {
        placing(|p| (p.spot, p.borrowed) = (to, None));
        let _ = std::fs::write(file(), place_name());
    }
    auto || to.is_some()
}

/// Where the agent wants its next texts, for as long as it is busy there.
pub fn borrow_place(name: &str) -> bool {
    let to = spot(name);
    if let Some(to) = to {
        placing(|p| p.borrowed = Some((to, Instant::now())));
    }
    to.is_some()
}

/// Areas (left, top, right, bottom) that the agent or the user works in right now.
/// A bubble that covers one moves away.
pub fn keep_clear(areas: &[Area]) {
    placing(|p| (p.in_use, p.since) = (areas.to_vec(), Instant::now()));
}

/// Writes what the agent is about to do. The result later appears below it.
pub fn think(text: &str) {
    let text: String = tidy(text).split_whitespace().collect::<Vec<_>>().join(" ").chars().take(THOUGHT_CHARS).collect();
    send(Message::Thought(text));
}

/// Writes `text` on the screen. A newer text replaces it.
pub fn say(text: &str) {
    send(Message::Say(tidy(text)));
}

/// Writes what there is of an answer so far. `say` with all of it goes on from there.
pub fn writing(text: &str) {
    send(Message::Writing(tidy(text)));
}

fn send(message: Message) {
    if matches!(&message, Message::Thought(t) | Message::Say(t) | Message::Writing(t) if t.is_empty()) {
        return;
    }
    let mut sender = SENDER.lock().unwrap_or_else(|e| e.into_inner());
    let message = match sender.as_ref() {
        Some(s) => match s.send(message) {
            Ok(()) => return,
            Err(mpsc::SendError(back)) => back,
        },
        None => message,
    };
    let (tx, rx) = mpsc::channel();
    let _ = tx.send(message);
    let started = std::thread::Builder::new().name("buadive-reply-bubble".into()).spawn(move || {
        if let Err(e) = run(rx) {
            tracing::warn!("Reply bubble closed: {e:#}");
        }
    });
    *sender = started.ok().map(|_| tx);
}

/// Plain text without Markdown marks, short enough for the bubble.
fn tidy(text: &str) -> String {
    let plain: String = text.trim().replace("**", "").replace('`', "");
    if plain.chars().count() <= MAX_CHARS {
        return plain;
    }
    let cut: String = plain.chars().take(MAX_CHARS).collect();
    format!("{}…", cut.rsplit_once(char::is_whitespace).map_or(cut.as_str(), |(start, _)| start))
}

/// The boxes that a text asks for, if it is a few short things.
fn boxes(text: &str) -> Option<Vec<String>> {
    let mut all = vec![String::new()];
    for line in text.lines() {
        if line.trim() == NEXT_BOX {
            all.push(String::new());
        } else if let Some(last) = all.last_mut() {
            last.push_str(line);
            last.push('\n');
        }
    }
    let all: Vec<String> = all.iter().map(|b| b.trim().to_string()).filter(|b| !b.is_empty()).collect();
    ((2..=BOXES).contains(&all.len()) && all.iter().all(|b| b.chars().count() <= BOX_CHARS)).then_some(all)
}

/// A long answer in parts that can be read at a glance, cut after a sentence or an item of a list
/// where there is one. The first part stays the same however much text follows it.
fn pages(text: &str) -> VecDeque<String> {
    if boxes(text).is_some() {
        return VecDeque::from([text.to_string()]);
    }
    let lines: Vec<&str> = text.lines().filter(|l| l.trim() != NEXT_BOX).collect();
    let mut rest = lines.join("\n").trim().to_string();
    let mut out = VecDeque::new();
    while rest.chars().count() > PAGE_CHARS {
        let limit = rest.char_indices().nth(PAGE_CHARS).map_or(rest.len(), |(i, _)| i);
        let head = &rest[..limit];
        // Not at a point inside a number or a name: a space or a new line has to follow.
        let after = |marks: &[char]| head.char_indices().filter(|(i, c)| marks.contains(c) && rest[i + c.len_utf8()..].starts_with(char::is_whitespace))
            .map(|(i, c)| i + c.len_utf8()).filter(|end| *end >= limit / 3).last();
        let end = head.rfind('\n').filter(|end| *end >= limit / 3)
            .or_else(|| after(&['.', '!', '?', ';']))
            .or_else(|| after(&[',', ':']))
            .or_else(|| head.rfind(char::is_whitespace))
            .unwrap_or(limit);
        out.push_back(format!("{} …", rest[..end].trim_end()));
        rest = rest[end..].trim_start().to_string();
    }
    out.push_back(rest);
    out
}

/// One box below the other, in one picture.
fn stack(texts: &[String], scale: f32) -> Result<Pixmap> {
    let each = texts.iter().map(|t| Bubble::new("", t, scale)?.paint("", t)).collect::<Result<Vec<_>>>()?;
    let gap = (BOX_GAP as f32 * scale) as u32;
    let width = each.iter().map(Pixmap::width).max().unwrap_or(1);
    let height = each.iter().map(Pixmap::height).sum::<u32>() + gap * (each.len() as u32).saturating_sub(1);
    let mut all = Pixmap::new(width, height.max(1)).ok_or_else(|| anyhow!("empty bubble"))?;
    let mut top = 0;
    for one in &each {
        all.draw_pixmap(((width - one.width()) / 2) as i32, top, one.as_ref(), &tiny_skia::PixmapPaint::default(), Transform::identity(), None);
        top += (one.height() + gap) as i32;
    }
    Ok(all)
}

/// Time to read the text once it is all there.
fn reading_time(text: &str) -> Duration {
    Duration::from_millis((2500 + 55 * text.chars().count() as u64).min(16_000))
}

/// Byte positions where each word ends.
fn word_ends(text: &str) -> Vec<usize> {
    let mut ends: Vec<usize> =
        text.char_indices().zip(text.chars().skip(1)).filter(|((_, a), b)| !a.is_whitespace() && b.is_whitespace()).map(|((i, a), _)| i + a.len_utf8()).collect();
    ends.push(text.len());
    ends
}

unsafe extern "system" fn wnd_proc(hwnd: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    unsafe { DefWindowProcW(hwnd, msg, w, l) }
}

fn create_window() -> Result<HWND> {
    unsafe {
        let instance = GetModuleHandleW(None)?;
        let class = WNDCLASSW {
            lpfnWndProc: Some(wnd_proc),
            hInstance: instance.into(),
            lpszClassName: w!("BUADiveReplyClass"),
            ..Default::default()
        };
        RegisterClassW(&class);
        let hwnd = CreateWindowExW(
            WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
            w!("BUADiveReplyClass"), w!("BUADive Reply"), WS_POPUP, 0, 0, 16, 16, None, None, instance, None,
        )?;
        crate::own::leave_out(hwnd);
        Ok(hwnd)
    }
}

fn run(rx: mpsc::Receiver<Message>) -> Result<()> {
    let hwnd = create_window()?;
    let mut next = rx.recv().ok();
    let mut thought = String::new();
    // What stands there of a text that goes on.
    let mut there = String::new();
    // Whether the answer of Windows was true, seen once on the screen.
    let mut checked = false;
    // What is still to be shown of a long answer.
    let mut later: VecDeque<String> = VecDeque::new();
    while let Some(message) = next.take() {
        let (text, goes_on) = match message {
            Message::Thought(t) => {
                thought = t;
                (String::new(), false)
            }
            Message::Say(t) => {
                later = pages(&t);
                (later.pop_front().unwrap_or_default(), false)
            }
            // While it is written, only the first part is shown. The rest follows once all is there.
            Message::Writing(t) => (pages(&t).pop_front().unwrap_or_default(), true),
            Message::Page(t) => (t, false),
        };
        if text.is_empty() || goes_on {
            later.clear();
        }
        let scale = (unsafe { windows::Win32::UI::HiDpi::GetDpiForWindow(hwnd) } as f32 / 96.0).clamp(1.0, 3.0);
        let boxed = boxes(&text);
        let bubble = Bubble::new(if boxed.is_some() { "" } else { &thought }, if boxed.is_some() { "" } else { &text }, scale)?;
        // A thought is there at once. The result is written word by word, boxes all at once.
        let ends = if text.is_empty() { vec![0] } else if boxed.is_some() { vec![text.len()] } else { word_ends(&text) };
        // Words that are there already are not written again.
        let ready = if text.is_empty() || !text.starts_with(there.as_str()) { 0 } else { ends.iter().take_while(|e| **e <= there.len()).count() as u32 };
        let begin = Instant::now().checked_sub(PER_WORD * ready).unwrap_or_else(Instant::now);
        let written = if text.is_empty() { Duration::ZERO } else { PER_WORD * ends.len() as u32 };
        let end = written + if text.is_empty() || goes_on { Duration::from_secs(12) } else { reading_time(&text) };
        let (mut shown, mut at) = (0, None);
        let mut picture = None;
        while begin.elapsed() < end + FADE {
            let words = ((begin.elapsed().as_millis() / PER_WORD.as_millis()) as usize + 1).min(ends.len());
            let opacity = 1.0 - begin.elapsed().saturating_sub(end).as_secs_f32() / FADE.as_secs_f32();
            if words != shown || picture.is_none() {
                shown = words;
                picture = Some(match &boxed {
                    Some(boxed) => stack(boxed, scale)?,
                    None => bubble.paint(&thought, &text[..ends[words - 1]])?,
                });
                there = text[..ends[words - 1]].to_string();
                at = None;
            }
            if let Some(picture) = &picture {
                let place = place(picture.width() as i32, picture.height() as i32, scale);
                if at != Some(place) || opacity < 1.0 {
                    at = Some(place);
                    crate::overlay::present_layered_pixmap(hwnd, place.0, place.1, picture, opacity.clamp(0.0, 1.0));
                    let _ = unsafe { ShowWindow(hwnd, SW_SHOWNOACTIVATE) };
                    crate::own::text_at((place.0, place.1, place.0 + picture.width() as i32, place.1 + picture.height() as i32));
                }
                if let Some((x, y)) = at.filter(|_| !checked && boxed.is_none() && opacity >= 1.0 && begin.elapsed() > Duration::from_millis(250)) {
                    let (w, h) = (picture.width() as i32, picture.height() as i32);
                    let seen = crate::screenshot::capture_scaled_bgra(None, x, y, w, h, w, h).ok().and_then(|now| crate::own::shows(picture, &now));
                    if let Some(seen) = seen {
                        checked = true;
                        crate::own::set_in_pictures(seen);
                    }
                }
            }
            crate::overlay::pump_messages();
            let nap = if shown < ends.len() || opacity < 1.0 { 25 } else { 120 };
            match rx.recv_timeout(Duration::from_millis(nap)) {
                Ok(newer) => {
                    next = Some(newer);
                    break;
                }
                Err(mpsc::RecvTimeoutError::Timeout) => {}
                Err(mpsc::RecvTimeoutError::Disconnected) => return Ok(()),
            }
        }
        // Only a text that is still being written goes on in the next message.
        if !goes_on || next.is_none() {
            there.clear();
        }
        if !text.is_empty() && !goes_on || next.is_none() {
            thought.clear();
        }
        if next.is_none() {
            next = later.pop_front().map(Message::Page);
        }
        if next.is_none() {
            let _ = unsafe { ShowWindow(hwnd, SW_HIDE) };
            crate::own::text_gone();
            next = rx.recv().ok();
        }
    }
    Ok(())
}

fn place(w: i32, h: i32, scale: f32) -> (i32, i32) {
    let area = crate::notch::screen();
    placing(|p| {
        if p.since.elapsed() > IN_USE {
            p.in_use.clear();
        }
        p.borrowed = p.borrowed.filter(|(_, at)| at.elapsed() < BORROWED);
        let fixed = p.borrowed.map(|(s, _)| s).or(p.spot);
        choose((area.left, area.top, area.right, area.bottom), (w, h), scale, fixed, crate::notch::rect(), &p.in_use)
    })
}

/// The chosen place, or the first one that covers nothing in use. BUA Dive's bar is never covered.
fn choose(screen: Area, (w, h): (i32, i32), scale: f32, fixed: Option<Spot>, bar: Option<Area>, in_use: &[Area]) -> (i32, i32) {
    let px = |v: i32| (v as f32 * scale) as i32;
    let overlap = |a: Area, b: &Area| i64::from((a.2.min(b.2) - a.0.max(b.0)).max(0)) * i64::from((a.3.min(b.3) - a.1.max(b.1)).max(0));
    let at = |(sx, sy): Spot| {
        let (side, edge) = (px(FROM_SIDE), px(ABOVE_EDGE));
        let x = screen.0 + side + ((screen.2 - screen.0 - w - 2 * side) as f32 * sx) as i32;
        let mut y = screen.1 + edge + ((screen.3 - screen.1 - h - 2 * edge) as f32 * sy) as i32;
        if let Some(bar) = bar.filter(|bar| overlap((x, y, x + w, y + h), bar) > 0) {
            y = if sy > 0.5 { bar.1 - h - px(8) } else { bar.3 + px(8) };
        }
        (x.max(screen.0), y.clamp(screen.1, (screen.3 - h).max(screen.1)))
    };
    let covers = |s: Spot| {
        let (x, y) = at(s);
        in_use.iter().map(|a| overlap((x, y, x + w, y + h), a)).sum::<i64>()
    };
    let spot = fixed.unwrap_or_else(|| SPOTS.iter().map(|(_, s)| *s).min_by_key(|s| covers(*s)).unwrap_or((0.5, 1.0)));
    at(spot)
}

struct Bubble {
    /// Heights of the thought and of the result, and their common width.
    thought: i32,
    result: i32,
    width: i32,
    padding: (i32, i32),
    scale: f32,
}

impl Bubble {
    /// Measures the whole text, so that the bubble keeps its size while it is written.
    fn new(thought: &str, text: &str, scale: f32) -> Result<Self> {
        let px = |v: i32| (v as f32 * scale).round() as i32;
        let measure = |text: &str, font: i32| -> Result<(i32, i32)> {
            if text.is_empty() {
                return Ok((0, 0));
            }
            Self::with_dc(1, 1, px(font), |dc, _| {
                let mut area = RECT { left: 0, top: 0, right: px(TEXT_WIDTH), bottom: 0 };
                draw(dc, text, &mut area, DT_CALCRECT);
                (area.right.min(px(TEXT_WIDTH)), area.bottom)
            })
        };
        let (thought, result) = (measure(thought, THOUGHT_FONT)?, measure(text, FONT)?);
        Ok(Self { thought: thought.1, result: result.1, width: thought.0.max(result.0).max(1), padding: (px(PADDING.0), px(PADDING.1)), scale })
    }

    /// Runs `body` with a memory picture of the given size and the bubble's font.
    fn with_dc<T>(w: i32, h: i32, font_height: i32, body: impl FnOnce(windows::Win32::Graphics::Gdi::HDC, *const u8) -> T) -> Result<T> {
        unsafe {
            let dc = CreateCompatibleDC(None);
            if dc.is_invalid() {
                return Err(anyhow!("no drawing context"));
            }
            let info = BITMAPINFO {
                bmiHeader: BITMAPINFOHEADER {
                    biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                    biWidth: w,
                    biHeight: -h,
                    biPlanes: 1,
                    biBitCount: 32,
                    biCompression: BI_RGB.0,
                    ..Default::default()
                },
                ..Default::default()
            };
            let mut bits = std::ptr::null_mut();
            let picture = match CreateDIBSection(dc, &info, DIB_RGB_COLORS, &mut bits, None, 0) {
                Ok(picture) if !bits.is_null() => picture,
                _ => {
                    let _ = DeleteDC(dc);
                    return Err(anyhow!("no memory for the reply bubble"));
                }
            };
            let font = CreateFontW(
                -font_height, 0, 0, 0, FW_NORMAL.0 as i32, 0, 0, 0, DEFAULT_CHARSET.0.into(), OUT_DEFAULT_PRECIS.0.into(),
                CLIP_DEFAULT_PRECIS.0.into(), ANTIALIASED_QUALITY.0.into(), 0, w!("Segoe UI"),
            );
            let (old_picture, old_font) = (SelectObject(dc, picture), SelectObject(dc, font));
            SetBkMode(dc, TRANSPARENT);
            SetTextColor(dc, COLORREF(0x00FF_FFFF));
            let result = body(dc, bits as *const u8);
            SelectObject(dc, old_font);
            SelectObject(dc, old_picture);
            let _ = DeleteObject(font);
            let _ = DeleteObject(picture);
            let _ = DeleteDC(dc);
            Ok(result)
        }
    }

    fn paint(&self, thought: &str, text: &str) -> Result<Pixmap> {
        let gap = if self.thought > 0 && self.result > 0 { (BETWEEN as f32 * self.scale) as i32 } else { 0 };
        let (w, h) = (self.width + 2 * self.padding.0, self.thought + gap + self.result + 2 * self.padding.1);
        let mut picture = Pixmap::new(w as u32, h.max(1) as u32).ok_or_else(|| anyhow!("empty bubble"))?;
        let mut paint = Paint::default();
        paint.set_color(Color::from_rgba8(16, 17, 20, 238));
        paint.anti_alias = true;
        if let Some(shape) = rounded(w as f32, h as f32, 16.0 * self.scale) {
            picture.fill_path(&shape, &paint, FillRule::Winding, Transform::identity(), None);
        }
        self.write(&mut picture, thought, THOUGHT_FONT, self.padding.1, self.thought, 158)?;
        self.write(&mut picture, text, FONT, self.padding.1 + self.thought + gap, self.result, 244)?;
        Ok(picture)
    }

    /// Writes one block in a shade of gray.
    fn write(&self, picture: &mut Pixmap, text: &str, font: i32, top: i32, height: i32, shade: u32) -> Result<()> {
        if text.is_empty() || height <= 0 {
            return Ok(());
        }
        let (tw, w) = (self.width, picture.width() as i32);
        // White letters on black: their brightness is how much of each pixel they cover.
        let letters = Self::with_dc(tw, height, (font as f32 * self.scale).round() as i32, |dc, bits| {
            let mut area = RECT { left: 0, top: 0, right: tw, bottom: height };
            draw(dc, text, &mut area, DRAW_TEXT_FORMAT(0));
            unsafe { std::slice::from_raw_parts(bits, (tw * height * 4) as usize) }.to_vec()
        })?;
        let pixels = picture.pixels_mut();
        for (i, letter) in letters.chunks_exact(4).enumerate() {
            let cover = u32::from(letter[0].max(letter[1]).max(letter[2]));
            if cover == 0 {
                continue;
            }
            let (x, y) = (i as i32 % tw + self.padding.0, i as i32 / tw + top);
            let under = &mut pixels[(y * w + x) as usize];
            let mix = |a: u8| ((u32::from(a) * (255 - cover) + shade * cover) / 255) as u8;
            let alpha = ((u32::from(under.alpha()) * (255 - cover) + 255 * cover) / 255) as u8;
            if let Some(color) = PremultipliedColorU8::from_rgba(mix(under.red()).min(alpha), mix(under.green()).min(alpha), mix(under.blue()).min(alpha), alpha) {
                *under = color;
            }
        }
        Ok(())
    }
}

fn draw(dc: windows::Win32::Graphics::Gdi::HDC, text: &str, area: &mut RECT, extra: DRAW_TEXT_FORMAT) {
    let mut wide: Vec<u16> = text.encode_utf16().collect();
    unsafe { DrawTextW(dc, &mut wide, area, DT_WORDBREAK | DT_NOPREFIX | DT_EDITCONTROL | extra) };
}

fn rounded(w: f32, h: f32, r: f32) -> Option<tiny_skia::Path> {
    let r = r.min(w / 2.0).min(h / 2.0);
    let mut p = PathBuilder::new();
    p.move_to(r, 0.0);
    p.line_to(w - r, 0.0);
    p.quad_to(w, 0.0, w, r);
    p.line_to(w, h - r);
    p.quad_to(w, h, w - r, h);
    p.line_to(r, h);
    p.quad_to(0.0, h, 0.0, h - r);
    p.line_to(0.0, r);
    p.quad_to(0.0, 0.0, r, 0.0);
    p.close();
    p.finish()
}

/// Saves a finished bubble, to look at it.
pub fn preview(path: &str) -> Result<()> {
    let text = "Encontrei o Komondor, um cachorro de aparência bem esquisita, com pelagem longa que forma cordões. Mandei a foto para トビアス no Discord 😄";
    let thought = "Vou procurar a foto na Wikipédia e mandar no Discord.";
    Bubble::new(thought, text, 1.0)?.paint(thought, text)?.save_png(path).map_err(Into::into)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn long_text_keeps_whole_words_and_is_written_word_by_word() {
        assert_eq!(tidy("  **Pronto!** Abri `eBay`. "), "Pronto! Abri eBay.");
        let long = tidy(&"cachorro ".repeat(400));
        assert!(long.chars().count() <= MAX_CHARS + 1 && long.ends_with("cachorro…"));
        let text = "É mesmo! 😄 Pronto";
        let shown: Vec<&str> = word_ends(text).iter().map(|end| &text[..*end]).collect();
        assert_eq!(shown, ["É", "É mesmo!", "É mesmo! 😄", text]);
        assert!(reading_time("Pronto") < reading_time(&long) && reading_time(&long) <= Duration::from_secs(16));
    }

    #[test]
    fn a_long_answer_comes_in_parts_and_loses_nothing() {
        let long = "Adaptador Y na Amazon por R$ 3,58. ".repeat(20);
        let parts = pages(long.trim());
        assert!(parts.len() > 2 && parts.iter().all(|p| p.chars().count() <= PAGE_CHARS + 2));
        assert!(parts.iter().rev().skip(1).all(|p| p.ends_with("3,58. …")), "{parts:?}");
        assert_eq!(parts.iter().map(|p| p.trim_end_matches(" …")).collect::<Vec<_>>().join(" "), long.trim());
        // Written while it arrives, the first part does not change.
        assert_eq!(pages(&long[..300])[0], parts[0]);
        assert_eq!(pages("Pronto."), ["Pronto."]);
    }

    #[test]
    fn a_few_short_things_get_boxes_of_their_own() {
        let two = "Amazon: R$ 3,58\n---\nShopee: R$ 9,90";
        assert_eq!(boxes(two).unwrap(), ["Amazon: R$ 3,58", "Shopee: R$ 9,90"]);
        assert_eq!(pages(two).len(), 1);
        let (one, both) = (stack(&["Amazon: R$ 3,58".into()], 1.0).unwrap(), stack(&boxes(two).unwrap(), 1.0).unwrap());
        assert!(both.height() > 2 * one.height());
        // Long ones are read one after the other.
        let long = format!("{}\n---\nShopee", "Amazon ".repeat(60));
        assert!(boxes(&long).is_none() && pages(&long).len() > 1 && !pages(&long).iter().any(|p| p.contains("---")));
    }

    #[test]
    fn bubble_grows_with_the_text_but_not_while_it_is_written() {
        let long_text = "uma resposta comprida ".repeat(12);
        let (short, long) = (Bubble::new("", "Pronto.", 1.0).unwrap(), Bubble::new("", &long_text, 1.0).unwrap());
        assert!(short.width < long.width && short.result < long.result);
        let (first, all) = (long.paint("", "uma").unwrap(), long.paint("", &long_text).unwrap());
        assert_eq!((first.width(), first.height()), (all.width(), all.height()));
        let lit = |p: &Pixmap| p.pixels().iter().filter(|c| c.red() > 150).count();
        assert!(lit(&first) > 0 && lit(&all) > lit(&first) * 5);
        // The thought stands above the result and is dimmer.
        let both = Bubble::new("Vou abrir o Paint.", "Pronto.", 1.0).unwrap().paint("Vou abrir o Paint.", "Pronto.").unwrap();
        assert!(both.height() > short.paint("", "Pronto.").unwrap().height());
        let brightest = |rows: std::ops::Range<u32>| rows.flat_map(|y| (0..both.width()).map(move |x| (x, y))).filter_map(|(x, y)| both.pixel(x, y)).map(|c| c.red()).max().unwrap();
        assert!(brightest(0..both.height() / 2 - 2) < 200 && brightest(both.height() / 2..both.height()) > 200);
    }

    #[test]
    fn it_moves_away_from_what_is_in_use() {
        let (screen, size) = ((0, 0, 1366, 728), (400, 80));
        let at = |fixed: Option<&str>, bar: Option<Area>, used: &[Area]| choose(screen, size, 1.0, fixed.and_then(spot), bar, used);
        let hits = |(x, y): (i32, i32), a: Area| x < a.2 && x + size.0 > a.0 && y < a.3 && y + size.1 > a.1;
        let normal = at(None, None, &[]);
        assert_eq!(normal, (483, 620), "bottom center");
        // The user types at the bottom, for example in a chat.
        let chat = (300, 640, 1300, 700);
        assert!(!hits(at(None, None, &[chat]), chat) && at(None, None, &[chat]).1 < 100);
        // The top is in use as well.
        let top = (300, 0, 1100, 120);
        let corner = at(None, None, &[chat, top]);
        assert!(!hits(corner, chat) && !hits(corner, top));
        // A place that was asked for stays, but BUA Dive's bar is never covered.
        assert_eq!(at(Some("top-left"), None, &[]), (24, 28));
        let bar = (583, 0, 783, 40);
        assert!(!hits(at(Some("top"), Some(bar), &[]), bar));
        let below = (583, 688, 783, 728);
        assert!(!hits(at(None, Some(below), &[]), below));
        assert!(spot("Top Left").is_some() && spot("moon").is_none() && !borrow_place("moon"));
    }
}
