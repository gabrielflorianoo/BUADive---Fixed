//! BUA Dive's own bar and texts in the pictures of the screen. Windows leaves them out on request,
//! but versions before 2020 refuse, and there the agent saw its own words: the bar hid three tabs
//! of the browser, every sentence it wrote counted as a change of the screen, and each wait for
//! the screen to come to rest lasted until the sentence was written. So it is checked whether the
//! request works. If not, pictures get the window's own content in those places, and changes there
//! don't count.
use std::sync::atomic::{AtomicU8, Ordering};
use std::sync::Mutex;
use std::time::{Duration, Instant};
use tiny_skia::Pixmap;

pub type Area = (i32, i32, i32, i32);

/// How long ago a text may have been in the picture that a new one is compared with.
const LATELY: Duration = Duration::from_secs(90);

const UNKNOWN: u8 = 0;
const LEFT_OUT: u8 = 1;
const IN_PICTURES: u8 = 2;
static STATE: AtomicU8 = AtomicU8::new(UNKNOWN);
/// Places of the texts, and since when each is gone.
static TEXTS: Mutex<Vec<(Area, Option<Instant>)>> = Mutex::new(Vec::new());

/// What Windows answered to the request. A look at the pixels decides later.
pub fn asked(accepted: bool) {
    let to = if accepted { LEFT_OUT } else { IN_PICTURES };
    let _ = STATE.compare_exchange(UNKNOWN, to, Ordering::AcqRel, Ordering::Acquire);
}

/// Asks Windows to leave a window of BUA Dive out of pictures of the screen. Older versions refuse.
/// Tests of that case ask for windows that can be seen.
pub(crate) fn leave_out(hwnd: windows::Win32::Foundation::HWND) {
    use windows::Win32::UI::WindowsAndMessaging::{SetWindowDisplayAffinity, WDA_EXCLUDEFROMCAPTURE};
    let wanted = std::env::var_os("BUA_TEST_BUBBLE_IN_PICTURES").is_none();
    asked(wanted && unsafe { SetWindowDisplayAffinity(hwnd, WDA_EXCLUDEFROMCAPTURE) }.is_ok());
}

pub fn in_pictures() -> bool {
    STATE.load(Ordering::Acquire) == IN_PICTURES
}

pub(crate) fn set_in_pictures(yes: bool) {
    let to = if yes { IN_PICTURES } else { LEFT_OUT };
    if STATE.swap(to, Ordering::AcqRel) != to {
        tracing::info!("BUA Dive's own texts are {} pictures of the screen", if yes { "part of" } else { "left out of" });
    }
}

fn texts<T>(body: impl FnOnce(&mut Vec<(Area, Option<Instant>)>) -> T) -> T {
    body(&mut TEXTS.lock().unwrap_or_else(|e| e.into_inner()))
}

pub(crate) fn text_at(area: Area) {
    texts(|all| {
        if all.last().is_some_and(|(a, gone)| *a == area && gone.is_none()) {
            return;
        }
        let now = Instant::now();
        all.retain(|(_, gone)| gone.is_none_or(|at| at.elapsed() < LATELY));
        all.iter_mut().for_each(|(_, gone)| *gone = gone.or(Some(now)));
        all.push((area, None));
    });
}

pub(crate) fn text_gone() {
    texts(|all| all.iter_mut().for_each(|(_, gone)| *gone = gone.or(Some(Instant::now()))));
}

/// What covers other windows in a picture taken now.
pub fn now() -> Vec<Area> {
    if !in_pictures() {
        return Vec::new();
    }
    let mut all: Vec<Area> = texts(|t| t.iter().filter(|(_, gone)| gone.is_none()).map(|(a, _)| *a).collect());
    all.extend(crate::notch::rect());
    all
}

/// What covered them now or in a picture taken lately.
pub fn lately() -> Vec<Area> {
    if !in_pictures() {
        return Vec::new();
    }
    let mut all: Vec<Area> = texts(|t| t.iter().filter(|(_, gone)| gone.is_none_or(|at| at.elapsed() < LATELY)).map(|(a, _)| *a).collect());
    all.extend(crate::notch::rect());
    all.dedup();
    all
}

/// Whether what was drawn is what a picture of the screen shows there: its bright letters are
/// bright and its dark ground is dark. `None` if there is too little of either to tell.
pub(crate) fn shows(drawn: &Pixmap, screen_bgra: &[u8]) -> Option<bool> {
    let (mut bright, mut dark) = ((0u32, 0u32), (0u32, 0u32));
    for (p, s) in drawn.pixels().iter().zip(screen_bgra.chunks_exact(4)) {
        let there = (u32::from(s[0]) + u32::from(s[1]) + u32::from(s[2])) / 3;
        if p.alpha() < 200 {
            continue;
        }
        let light = (u32::from(p.red()) + u32::from(p.green()) + u32::from(p.blue())) / 3;
        if light > 215 {
            bright = (bright.0 + there, bright.1 + 1);
        } else if light < 60 {
            dark = (dark.0 + there, dark.1 + 1);
        }
    }
    (bright.1 >= 30 && dark.1 >= 200).then(|| bright.0 / bright.1 > dark.0 / dark.1 + 110)
}

/// Copies the places in `areas` from `clean` to `picture`. Both show `from` (left, top, width,
/// height) of the screen in `size` pixels. An empty place in `clean` is not used: some programs
/// can't be drawn that way.
pub(crate) fn uncover(picture: &mut [u8], clean: &[u8], areas: &[Area], from: Area, (w, h): (i32, i32)) -> usize {
    let mut done = 0;
    for (l, t, r, b) in areas {
        let x = |v: i32| (i64::from(v - from.0) * i64::from(w) / i64::from(from.2.max(1))) as i32;
        let y = |v: i32| (i64::from(v - from.1) * i64::from(h) / i64::from(from.3.max(1))) as i32;
        let (x0, x1, y0, y1) = ((x(*l) - 2).clamp(0, w), (x(*r) + 3).clamp(0, w), (y(*t) - 2).clamp(0, h), (y(*b) + 3).clamp(0, h));
        if x0 >= x1 || y0 >= y1 {
            continue;
        }
        let row = |y: i32| ((y * w + x0) * 4) as usize..((y * w + x1) * 4) as usize;
        if (y0..y1).all(|y| clean[row(y)].chunks_exact(4).all(|p| p[0] == 0 && p[1] == 0 && p[2] == 0)) {
            continue;
        }
        for y in y0..y1 {
            picture[row(y)].copy_from_slice(&clean[row(y)]);
        }
        done += 1;
    }
    done
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_covered_place_gets_the_windows_own_content() {
        // A picture of 10 x 4 pixels that shows 100 x 40 of the screen, from (50, 20) on.
        let (mut picture, clean) = (vec![9u8; 160], vec![200u8; 160]);
        assert_eq!(uncover(&mut picture, &clean, &[(90, 30, 100, 40)], (50, 20, 100, 40), (10, 4)), 1);
        assert_eq!((picture[(1 * 10 + 4) * 4], picture[0]), (200, 9));
        let mut kept = vec![9u8; 160];
        assert_eq!(uncover(&mut kept, &vec![0u8; 160], &[(90, 30, 100, 40)], (50, 20, 100, 40), (10, 4)), 0, "nothing was drawn there");
        assert!(kept.iter().all(|p| *p == 9));
        assert_eq!(uncover(&mut kept, &clean, &[(0, 0, 20, 10)], (50, 20, 100, 40), (10, 4)), 0, "outside");
    }

    #[test]
    fn the_pixels_tell_whether_a_text_is_in_the_picture() {
        let mut drawn = Pixmap::new(40, 20).unwrap();
        drawn.fill(tiny_skia::Color::from_rgba8(20, 20, 20, 255));
        for i in 0..60 { drawn.pixels_mut()[i * 7] = tiny_skia::PremultipliedColorU8::from_rgba(250, 250, 250, 255).unwrap(); }
        let same: Vec<u8> = drawn.pixels().iter().flat_map(|p| [p.blue(), p.green(), p.red(), 255]).collect();
        assert_eq!(shows(&drawn, &same), Some(true));
        assert_eq!(shows(&drawn, &vec![180u8; 40 * 20 * 4]), Some(false));
        assert_eq!(shows(&Pixmap::new(40, 20).unwrap(), &same), None);
    }
}
