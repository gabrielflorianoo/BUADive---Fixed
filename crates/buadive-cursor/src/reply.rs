//! What the agent says, written on the screen in a text bubble of its own above the taskbar.
//! Clicks go through it and screenshots don't include it.
//!
//! Windows draws the letters here, unlike in the bar: replies can hold names in any script and
//! emoji, and Windows finds a font for each.
use anyhow::{anyhow, Result};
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
    CreateWindowExW, DefWindowProcW, RegisterClassW, SetWindowDisplayAffinity, ShowWindow, SW_HIDE, SW_SHOWNOACTIVATE,
    WDA_EXCLUDEFROMCAPTURE, WNDCLASSW, WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST,
    WS_EX_TRANSPARENT, WS_POPUP,
};

/// Sizes at 100% scale.
const FONT: i32 = 19;
const TEXT_WIDTH: i32 = 560;
const PADDING: (i32, i32) = (20, 14);
const ABOVE_EDGE: i32 = 28;
const MAX_CHARS: usize = 600;
const FADE: Duration = Duration::from_millis(220);
/// One word at a time, fast enough not to hold up a quick reader.
const PER_WORD: Duration = Duration::from_millis(45);

static SENDER: Mutex<Option<mpsc::Sender<String>>> = Mutex::new(None);

/// Writes `text` on the screen. A newer text replaces it.
pub fn say(text: &str) {
    let text = tidy(text);
    if text.is_empty() {
        return;
    }
    let mut sender = SENDER.lock().unwrap_or_else(|e| e.into_inner());
    if sender.as_ref().is_some_and(|s| s.send(text.clone()).is_ok()) {
        return;
    }
    let (tx, rx) = mpsc::channel();
    let _ = tx.send(text);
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
        // Older versions of Windows refuse this. The bubble then shows up in screenshots.
        let _ = SetWindowDisplayAffinity(hwnd, WDA_EXCLUDEFROMCAPTURE);
        Ok(hwnd)
    }
}

fn run(rx: mpsc::Receiver<String>) -> Result<()> {
    let hwnd = create_window()?;
    let mut next = rx.recv().ok();
    while let Some(text) = next.take() {
        let scale = (unsafe { windows::Win32::UI::HiDpi::GetDpiForWindow(hwnd) } as f32 / 96.0).clamp(1.0, 3.0);
        let bubble = Bubble::new(&text, scale)?;
        let ends = word_ends(&text);
        let begin = Instant::now();
        let written = PER_WORD * ends.len() as u32;
        let end = written + reading_time(&text);
        let mut shown = 0;
        while begin.elapsed() < end + FADE {
            let words = ((begin.elapsed().as_millis() / PER_WORD.as_millis()) as usize + 1).min(ends.len());
            let opacity = 1.0 - begin.elapsed().saturating_sub(end).as_secs_f32() / FADE.as_secs_f32();
            if words != shown || opacity < 1.0 {
                shown = words;
                let picture = bubble.paint(&text[..ends[words - 1]])?;
                let (x, y) = place(picture.width() as i32, picture.height() as i32, scale);
                crate::overlay::present_layered_pixmap(hwnd, x, y, &picture, opacity.clamp(0.0, 1.0));
                let _ = unsafe { ShowWindow(hwnd, SW_SHOWNOACTIVATE) };
            }
            crate::overlay::pump_messages();
            let nap = if shown < ends.len() || opacity < 1.0 { 25 } else { 100 };
            match rx.recv_timeout(Duration::from_millis(nap)) {
                Ok(newer) => {
                    next = Some(newer);
                    break;
                }
                Err(mpsc::RecvTimeoutError::Timeout) => {}
                Err(mpsc::RecvTimeoutError::Disconnected) => return Ok(()),
            }
        }
        if next.is_none() {
            let _ = unsafe { ShowWindow(hwnd, SW_HIDE) };
            next = rx.recv().ok();
        }
    }
    Ok(())
}

/// Bottom center above the taskbar, and above BUA Dive's bar when that rests there.
fn place(w: i32, h: i32, scale: f32) -> (i32, i32) {
    let area = crate::notch::screen();
    let x = area.left + (area.right - area.left - w) / 2;
    let mut bottom = area.bottom;
    if let Some((left, top, right, _)) = crate::notch::rect().filter(|_| crate::notch::edge() == Some(crate::notch::Edge::Bottom)) {
        if left < x + w && right > x {
            bottom = top;
        }
    }
    (x, (bottom - h - (ABOVE_EDGE as f32 * scale) as i32).max(area.top))
}

struct Bubble {
    text_size: (i32, i32),
    padding: (i32, i32),
    font_height: i32,
    scale: f32,
}

impl Bubble {
    /// Measures the whole text, so that the bubble keeps its size while it is written.
    fn new(text: &str, scale: f32) -> Result<Self> {
        let px = |v: i32| (v as f32 * scale).round() as i32;
        let mut bubble = Self { text_size: (px(TEXT_WIDTH), 0), padding: (px(PADDING.0), px(PADDING.1)), font_height: px(FONT), scale };
        bubble.text_size = bubble.with_dc(1, 1, |dc, _| {
            let mut area = RECT { left: 0, top: 0, right: px(TEXT_WIDTH), bottom: 0 };
            draw(dc, text, &mut area, DT_CALCRECT);
            (area.right.min(px(TEXT_WIDTH)), area.bottom)
        })?;
        Ok(bubble)
    }

    /// Runs `body` with a memory picture of the given size and the bubble's font.
    fn with_dc<T>(&self, w: i32, h: i32, body: impl FnOnce(windows::Win32::Graphics::Gdi::HDC, *const u8) -> T) -> Result<T> {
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
                -self.font_height, 0, 0, 0, FW_NORMAL.0 as i32, 0, 0, 0, DEFAULT_CHARSET.0.into(), OUT_DEFAULT_PRECIS.0.into(),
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

    fn paint(&self, text: &str) -> Result<Pixmap> {
        let (tw, th) = (self.text_size.0.max(1), self.text_size.1.max(1));
        let (w, h) = (tw + 2 * self.padding.0, th + 2 * self.padding.1);
        let mut picture = Pixmap::new(w as u32, h as u32).ok_or_else(|| anyhow!("empty bubble"))?;
        let mut paint = Paint::default();
        paint.set_color(Color::from_rgba8(16, 17, 20, 238));
        paint.anti_alias = true;
        if let Some(shape) = rounded(w as f32, h as f32, 16.0 * self.scale) {
            picture.fill_path(&shape, &paint, FillRule::Winding, Transform::identity(), None);
        }
        // White letters on black: their brightness is how much of each pixel they cover.
        let letters = self.with_dc(tw, th, |dc, bits| {
            let mut area = RECT { left: 0, top: 0, right: tw, bottom: th };
            draw(dc, text, &mut area, DRAW_TEXT_FORMAT(0));
            unsafe { std::slice::from_raw_parts(bits, (tw * th * 4) as usize) }.to_vec()
        })?;
        let pixels = picture.pixels_mut();
        for (i, letter) in letters.chunks_exact(4).enumerate() {
            let cover = u32::from(letter[0].max(letter[1]).max(letter[2]));
            if cover == 0 {
                continue;
            }
            let (x, y) = (i as i32 % tw + self.padding.0, i as i32 / tw + self.padding.1);
            let under = &mut pixels[(y * w + x) as usize];
            let mix = |a: u8| ((u32::from(a) * (255 - cover) + 244 * cover) / 255) as u8;
            let alpha = ((u32::from(under.alpha()) * (255 - cover) + 255 * cover) / 255) as u8;
            if let Some(color) = PremultipliedColorU8::from_rgba(mix(under.red()).min(alpha), mix(under.green()).min(alpha), mix(under.blue()).min(alpha), alpha) {
                *under = color;
            }
        }
        Ok(picture)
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
    Bubble::new(text, 1.0)?.paint(text)?.save_png(path).map_err(Into::into)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn long_text_keeps_whole_words_and_is_written_word_by_word() {
        assert_eq!(tidy("  **Pronto!** Abri `eBay`. "), "Pronto! Abri eBay.");
        let long = tidy(&"cachorro ".repeat(200));
        assert!(long.chars().count() <= MAX_CHARS + 1 && long.ends_with("cachorro…"));
        let text = "É mesmo! 😄 Pronto";
        let shown: Vec<&str> = word_ends(text).iter().map(|end| &text[..*end]).collect();
        assert_eq!(shown, ["É", "É mesmo!", "É mesmo! 😄", text]);
        assert!(reading_time("Pronto") < reading_time(&long) && reading_time(&long) <= Duration::from_secs(16));
    }

    #[test]
    fn bubble_grows_with_the_text_but_not_while_it_is_written() {
        let short = Bubble::new("Pronto.", 1.0).unwrap();
        let long = Bubble::new(&"uma resposta comprida ".repeat(12), 1.0).unwrap();
        assert!(short.text_size.0 < long.text_size.0 && short.text_size.1 < long.text_size.1);
        let (first, all) = (long.paint("uma").unwrap(), long.paint(&"uma resposta comprida ".repeat(12)).unwrap());
        assert_eq!((first.width(), first.height()), (all.width(), all.height()));
        let lit = |p: &Pixmap| p.pixels().iter().filter(|c| c.red() > 150).count();
        assert!(lit(&first) > 0 && lit(&all) > lit(&first) * 5);
    }
}
