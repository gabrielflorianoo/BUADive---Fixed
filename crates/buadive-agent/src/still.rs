//! Telling a screen that has come to rest from one that never will. A video, an advertisement or a
//! game goes on moving, and every wait for a calm screen lasted as long as it was allowed to. What
//! moves all the time is known after half a second, and from then on only the rest counts.
use buadive_cursor::{window_title, ScreenPrint};
use std::collections::VecDeque;
use std::sync::Mutex;
use std::time::{Duration, Instant};

/// So many of the last looks are compared, and in so many of them a part has to have moved.
const LOOKS: usize = 6;
const MOVED: usize = 5;
/// How long it is known what moves in a window. A video may have ended by then.
const KNOWN_FOR: Duration = Duration::from_secs(25);

struct Known {
    hwnd: isize,
    title: String,
    tiles: u64,
    at: Instant,
}

static KNOWN: Mutex<Option<Known>> = Mutex::new(None);

/// The parts of this window that move all the time, as far as that is known for this page.
pub(crate) fn restless(hwnd: isize) -> u64 {
    let known = KNOWN.lock().unwrap_or_else(|e| e.into_inner());
    known.as_ref().filter(|k| k.hwnd == hwnd && k.at.elapsed() < KNOWN_FOR && k.title == window_title(hwnd)).map_or(0, |k| k.tiles)
}

pub(crate) fn remember(hwnd: isize, tiles: u64) {
    let new = (tiles != 0).then(|| Known { hwnd, title: window_title(hwnd), tiles: whole(tiles), at: Instant::now() });
    *KNOWN.lock().unwrap_or_else(|e| e.into_inner()) = new;
}

/// Some parts of a video change little. They belong to it if most of what is around them moves.
fn whole(tiles: u64) -> u64 {
    use buadive_cursor::cv_watch::{TILE_COLS, TILE_ROWS};
    let on = |x: usize, y: usize| tiles >> (y * TILE_COLS + x) & 1 == 1;
    let all = || (0..TILE_ROWS).flat_map(|y| (0..TILE_COLS).map(move |x| (x, y)));
    let moving: Vec<(usize, usize)> = all().filter(|(x, y)| on(*x, *y)).collect();
    let (Some(l), Some(r)) = (moving.iter().map(|t| t.0).min(), moving.iter().map(|t| t.0).max()) else { return 0 };
    let (t, b) = (moving.iter().map(|t| t.1).min().unwrap_or(0), moving.iter().map(|t| t.1).max().unwrap_or(0));
    if moving.len() * 2 < (r - l + 1) * (b - t + 1) { return tiles; }
    all().filter(|(x, y)| (l..=r).contains(x) && (t..=b).contains(y)).fold(0, |bits, (x, y)| bits | 1 << (y * TILE_COLS + x))
}

/// One look after the other at the same window.
pub(crate) struct Rest {
    last: ScreenPrint,
    known: u64,
    moves: VecDeque<u64>,
    /// The parts that count at all.
    within: u64,
}

impl Rest {
    pub(crate) fn new(first: ScreenPrint) -> Self {
        Self { known: restless(first.hwnd), last: first, moves: VecDeque::new(), within: u64::MAX }
    }

    /// Only these parts. Around a page the browser shows a wheel that turns while it loads, and the
    /// title of the page up to a second late.
    pub(crate) fn within(mut self, tiles: u64) -> Self {
        self.within = tiles;
        self
    }

    /// What never stops moving here.
    pub(crate) fn restless(&self) -> u64 {
        let often = (0..64).filter(|t| self.moves.iter().filter(|m| **m >> t & 1 == 1).count() >= MOVED).fold(0, |all, t| all | 1 << t);
        self.known | whole(often)
    }

    /// What moved since the last look, apart from what never stops and from the program's own bar.
    pub(crate) fn moved(&mut self, now: ScreenPrint) -> u64 {
        let changed = now.changed_tiles(&self.last) & self.within & !crate::eye::under_bar(&now);
        self.last = now;
        self.count(changed);
        changed & !self.restless()
    }

    fn count(&mut self, changed: u64) {
        self.moves.push_back(changed);
        if self.moves.len() > LOOKS { self.moves.pop_front(); }
    }
}

impl Drop for Rest {
    fn drop(&mut self) {
        // Loading a page moves everything for a while too. Only what went on to the end counts.
        let to_the_end = self.moves.iter().rev().take(2).fold(u64::MAX, |all, m| all & m);
        let found = self.restless() & !self.known & to_the_end;
        if self.moves.len() >= LOOKS && found != 0 {
            remember(self.last.hwnd, self.known | found);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use buadive_cursor::cv_watch::{PRINT_H, PRINT_W};

    fn rest() -> Rest {
        Rest { last: ScreenPrint::from_luma(0, (0, 0, 960, 540), vec![90; PRINT_W * PRINT_H]), known: 0, moves: VecDeque::new(), within: u64::MAX }
    }

    #[test]
    fn a_video_is_ignored_and_what_changes_beside_it_is_not() {
        let mut rest = rest();
        let (video, menu) = (0b0110 << 8 | 0b0110 << 16, 1 << 40);
        for _ in 0..4 { rest.count(video); }
        assert_eq!(rest.restless(), 0, "it may still be a page that loads");
        rest.count(video);
        assert_eq!(rest.restless(), video);
        rest.count(video | menu);
        assert_eq!((video | menu) & !rest.restless(), menu);
        // It ends, and soon that is known.
        for _ in 0..2 { rest.count(0); }
        assert_eq!(rest.restless(), 0);
    }

    #[test]
    fn a_calm_corner_of_a_video_belongs_to_it() {
        let video = 0b0111 | 0b0101 << 8 | 0b0111 << 16;
        assert_eq!(whole(video), 0b0111 | 0b0111 << 8 | 0b0111 << 16);
        let two_banners = 1 | 1 << 47;
        assert_eq!(whole(two_banners), two_banners, "what is between them is the page");
        assert_eq!(whole(0), 0);
    }
}
