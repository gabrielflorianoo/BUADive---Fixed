//! Text inside pictures, games and programs that tell Windows nothing about themselves, read by
//! the reader that is part of Windows 10. It runs on this computer, takes no download and no
//! question to a model, and reads small print exactly: from a picture of the screen in reduced
//! size the model got an address wrong twice.
use serde::Serialize;
use std::hash::{DefaultHasher, Hasher};
use std::sync::{Mutex, OnceLock};
use windows::Media::Ocr::OcrEngine;

/// A line of text and the place of each word: left, top, right, bottom on the screen.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Line {
    pub words: Vec<(String, (i32, i32, i32, i32))>,
}

impl Line {
    pub fn text(&self) -> String {
        self.words.iter().map(|(w, _)| w.as_str()).collect::<Vec<_>>().join(" ")
    }

    pub fn center(&self) -> (i32, i32) {
        middle(&self.words)
    }
}

fn middle(words: &[(String, (i32, i32, i32, i32))]) -> (i32, i32) {
    let edge = |pick: fn(&(i32, i32, i32, i32)) -> i32| words.iter().map(move |(_, r)| pick(r));
    let (l, r) = (edge(|r| r.0).min().unwrap_or(0), edge(|r| r.2).max().unwrap_or(0));
    let (t, b) = (edge(|r| r.1).min().unwrap_or(0), edge(|r| r.3).max().unwrap_or(0));
    ((l + r) / 2, (t + b) / 2)
}

fn bare(text: &str) -> String {
    let text: String = text.to_lowercase().chars().filter(|c| c.is_alphanumeric()).collect();
    buadive_core::portuguese::fold(&text)
}

/// Where these words stand, if they stand in one place only.
pub fn place_of(lines: &[Line], wanted: &str) -> Option<(i32, i32)> {
    let want: Vec<String> = wanted.split_whitespace().map(bare).filter(|w| !w.is_empty()).collect();
    if want.is_empty() || want.concat().chars().count() < 2 {
        return None;
    }
    let mut hits: Vec<(bool, (i32, i32))> = Vec::new();
    for line in lines {
        let have: Vec<String> = line.words.iter().map(|(w, _)| bare(w)).collect();
        for at in 0..(have.len() + 1).saturating_sub(want.len()) {
            if have[at..at + want.len()] == want[..] {
                hits.push((have.len() == want.len(), middle(&line.words[at..at + want.len()])));
            }
        }
    }
    // A line with only these words is a button. In a sentence they are part of a text.
    let alone: Vec<_> = hits.iter().filter(|(whole, _)| *whole).collect();
    match (alone.as_slice(), hits.as_slice()) {
        ([(_, at)], _) | ([], [(_, at)]) => Some(*at),
        _ => None,
    }
}

/// Reads the window in front. Empty if there is no reader or no text.
pub fn read_window() -> Vec<Line> {
    let Some((_, left, top, right, bottom)) = crate::foreground_window_rect() else { return Vec::new() };
    read(left, top, right - left, bottom - top).unwrap_or_else(|e| {
        tracing::warn!("Text in the picture was not read: {e:#}");
        Vec::new()
    })
}

/// The reader. Making it and its first reading take a second, so it is kept.
fn reader() -> Option<&'static OcrEngine> {
    static READER: OnceLock<Option<OcrEngine>> = OnceLock::new();
    READER.get_or_init(|| OcrEngine::TryCreateFromUserProfileLanguages().ok()).as_ref()
}

pub fn available() -> bool {
    reader().is_some()
}

/// What was read last: which part of the screen, a sum over its pixels, and its lines.
type Kept = Option<((i32, i32, i32, i32), u64, Vec<Line>)>;

/// Reads a part of the screen, without BUA Dive's own bar and texts.
pub fn read(left: i32, top: i32, width: i32, height: i32) -> anyhow::Result<Vec<Line>> {
    use windows::Graphics::Imaging::{BitmapPixelFormat, SoftwareBitmap};
    use windows::Storage::Streams::DataWriter;
    static LAST: Mutex<Kept> = Mutex::new(None);
    let Some(engine) = reader().filter(|_| width >= 40 && height >= 20) else { return Ok(Vec::new()) };
    // Letters on a screen are smaller than the reader likes. Larger ones are read better.
    let most = f64::from(OcrEngine::MaxImageDimension().unwrap_or(2600));
    let wish = if width <= 1000 { 2.0 } else { 1.5 };
    let scale = f64::min(wish, most / f64::from(width.max(height)));
    let (w, h) = ((f64::from(width) * scale) as i32, (f64::from(height) * scale) as i32);
    // A second reader waits for the first, and has its result if the screen is still the same.
    let mut last = LAST.lock().unwrap_or_else(|e| e.into_inner());
    let pixels = crate::screenshot::area_pixels(left, top, width, height, w, h).ok_or_else(|| anyhow::anyhow!("no picture of the screen"))?;
    let mut sum = DefaultHasher::new();
    sum.write(&pixels);
    let (area, sum) = ((left, top, width, height), sum.finish());
    if let Some((_, _, lines)) = last.as_ref().filter(|(a, s, _)| (*a, *s) == (area, sum)) {
        return Ok(lines.clone());
    }
    let writer = DataWriter::new()?;
    writer.WriteBytes(&pixels)?;
    let picture = SoftwareBitmap::CreateCopyFromBuffer(&writer.DetachBuffer()?, BitmapPixelFormat::Bgra8, w, h)?;
    let found = engine.RecognizeAsync(&picture)?.get()?;
    let mut lines = Vec::new();
    for line in found.Lines()? {
        let mut words = Vec::new();
        for word in line.Words()? {
            let r = word.BoundingRect()?;
            let at = |v: f32, from: i32| from + (f64::from(v) / scale).round() as i32;
            words.push((word.Text()?.to_string_lossy(), (at(r.X, left), at(r.Y, top), at(r.X + r.Width, left), at(r.Y + r.Height, top))));
        }
        if !words.is_empty() {
            lines.push(Line { words });
        }
    }
    *last = Some((area, sum, lines.clone()));
    Ok(lines)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn line(words: &[&str], y: i32) -> Line {
        Line { words: words.iter().enumerate().map(|(i, w)| (w.to_string(), (i as i32 * 50, y, i as i32 * 50 + 40, y + 20))).collect() }
    }

    #[test]
    fn a_button_is_found_by_its_words_and_never_guessed() {
        let lines = [line(&["Press", "Start", "Game", "to", "begin"], 0), line(&["Start", "Game"], 100), line(&["Opções"], 200), line(&["Quit"], 300), line(&["Quit"], 400)];
        assert_eq!(place_of(&lines, "start game"), Some((45, 110)), "the line of its own");
        assert_eq!(place_of(&lines, "Opcoes"), Some((20, 210)));
        assert_eq!(place_of(&lines, "to begin"), Some((195, 10)));
        assert_eq!(place_of(&lines, "Quit"), None, "two of them");
        assert_eq!(place_of(&lines, "Load"), None);
        assert_eq!(place_of(&lines, "!"), None);
        assert_eq!(lines[1].text(), "Start Game");
    }
}
