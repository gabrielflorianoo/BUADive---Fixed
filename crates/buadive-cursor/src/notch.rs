//! Where BUA Dive's own bar sits on the screen. The bar draws itself in the app crate. This is
//! shared so that the agent can move it away from whatever it covers, such as browser tabs.
use parking_lot::Mutex;
use std::path::PathBuf;
use std::sync::atomic::{AtomicIsize, Ordering};
use std::time::{Duration, Instant};
use windows::Win32::Foundation::{HWND, RECT};
use windows::Win32::UI::WindowsAndMessaging::{
    GetSystemMetrics, GetWindowRect, SetWindowPos, SystemParametersInfoW, SM_CXSCREEN, SPI_GETWORKAREA,
    SWP_NOACTIVATE, SWP_NOSIZE, SWP_NOZORDER, SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS,
};

static WINDOW: AtomicIsize = AtomicIsize::new(0);
/// Share of the free space left of and above the bar: (0, 0) is the top left corner, (1, 1) the
/// bottom right one. This keeps the bar on screen while it grows and shrinks.
static PLACE: Mutex<Option<(f32, f32)>> = Mutex::new(None);
static ASIDE: Mutex<Option<Instant>> = Mutex::new(None);

const TOP_CENTER: (f32, f32) = (0.5, 0.0);
/// How long the bar stays away after an action under it.
const ASIDE_FOR: Duration = Duration::from_secs(4);

/// The side of the screen that the bar rests against. `None` while it is being dragged.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Edge {
    Top,
    Bottom,
    Left,
    Right,
}

pub const SPOTS: [(&str, (f32, f32)); 8] = [
    ("left", (0.0, 0.5)),
    ("right", (1.0, 0.5)),
    ("top-left", (0.0, 0.0)),
    ("top", TOP_CENTER),
    ("top-right", (1.0, 0.0)),
    ("bottom-left", (0.0, 1.0)),
    ("bottom", (0.5, 1.0)),
    ("bottom-right", (1.0, 1.0)),
];

fn file() -> PathBuf {
    buadive_core::AppConfig::config_path().with_file_name("bar-position.json")
}

/// Called by the bar once its window exists.
pub fn attach(hwnd: isize) {
    let saved = std::fs::read_to_string(file()).ok().and_then(|s| serde_json::from_str::<(f32, f32)>(&s).ok());
    *PLACE.lock() = saved.filter(|(x, y)| (0.0..=1.0).contains(x) && (0.0..=1.0).contains(y));
    WINDOW.store(hwnd, Ordering::Release);
}

fn window() -> Option<HWND> {
    let raw = WINDOW.load(Ordering::Acquire);
    (raw != 0).then_some(HWND(raw as *mut core::ffi::c_void))
}

fn window_rect() -> Option<RECT> {
    let mut r = RECT::default();
    unsafe { GetWindowRect(window()?, &mut r) }.ok()?;
    Some(r)
}

/// The main screen without the taskbar.
pub(crate) fn screen() -> RECT {
    let mut area = RECT::default();
    let read = unsafe {
        SystemParametersInfoW(
            SPI_GETWORKAREA,
            0,
            Some(&mut area as *mut RECT as *mut core::ffi::c_void),
            SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
        )
    };
    if read.is_err() || area.right <= area.left || area.bottom <= area.top {
        area = RECT { left: 0, top: 0, right: unsafe { GetSystemMetrics(SM_CXSCREEN) }.max(800), bottom: 600 };
    }
    area
}

fn spot_now() -> (f32, f32) {
    let (x, y) = PLACE.lock().unwrap_or(TOP_CENTER);
    let away = ASIDE.lock().is_some_and(|at| at.elapsed() < ASIDE_FOR);
    if away { (x, if y < 0.5 { 1.0 } else { 0.0 }) } else { (x, y) }
}

fn place_in(area: RECT, (x, y): (f32, f32), w: i32, h: i32) -> (i32, i32) {
    let free = |total: i32, part: f32| ((total.max(0)) as f32 * part).round() as i32;
    (area.left + free(area.right - area.left - w, x), area.top + free(area.bottom - area.top - h, y))
}

fn spot_of(area: RECT, x: i32, y: i32, w: i32, h: i32) -> (f32, f32) {
    let share = |at: i32, free: i32| if free <= 0 { 0.0 } else { (at as f32 / free as f32).clamp(0.0, 1.0) };
    (share(x - area.left, area.right - area.left - w), share(y - area.top, area.bottom - area.top - h))
}

/// Top left corner for a bar of this size.
pub fn origin(w: i32, h: i32) -> (i32, i32) {
    place_in(screen(), spot_now(), w, h)
}

pub fn edge() -> Option<Edge> {
    edge_of(spot_now())
}

fn edge_of((x, y): (f32, f32)) -> Option<Edge> {
    match (x, y) {
        (_, 0.0) => Some(Edge::Top),
        (_, 1.0) => Some(Edge::Bottom),
        (0.0, _) => Some(Edge::Left),
        (1.0, _) => Some(Edge::Right),
        _ => None,
    }
}

/// Pulls a dropped bar to the closest side and keeps its place along that side.
fn against_edge(area: RECT, bar: RECT) -> (f32, f32) {
    let (x, y) = spot_of(area, bar.left, bar.top, bar.right - bar.left, bar.bottom - bar.top);
    [
        (bar.top - area.top, (x, 0.0)),
        (area.bottom - bar.bottom, (x, 1.0)),
        (bar.left - area.left, (0.0, y)),
        (area.right - bar.right, (1.0, y)),
    ]
    .into_iter()
    .min_by_key(|(distance, _)| *distance)
    .map_or(TOP_CENTER, |(_, spot)| spot)
}

/// Screen area of the bar: left, top, right, bottom.
pub fn rect() -> Option<(i32, i32, i32, i32)> {
    window_rect().map(|r| (r.left, r.top, r.right, r.bottom))
}

/// Whether the bar is not where it should be, such as after stepping aside.
pub fn misplaced() -> bool {
    window_rect().is_some_and(|r| (r.left, r.top) != origin(r.right - r.left, r.bottom - r.top))
}

fn move_now() {
    if let (Some(hwnd), Some(r)) = (window(), window_rect()) {
        let (x, y) = origin(r.right - r.left, r.bottom - r.top);
        unsafe {
            let _ = SetWindowPos(hwnd, HWND::default(), x, y, 0, 0, SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE);
        }
    }
}

/// Follows the user's drag. `drop_here` ends it.
pub fn drag_to(x: i32, y: i32) {
    if let Some(r) = window_rect() {
        *PLACE.lock() = Some(spot_of(screen(), x, y, r.right - r.left, r.bottom - r.top));
        *ASIDE.lock() = None;
        move_now();
    }
}

/// Leaves the bar on the side of the screen closest to where it was dropped.
pub fn drop_here() {
    if let Some(bar) = window_rect() {
        *PLACE.lock() = Some(against_edge(screen(), bar));
        move_now();
        save();
    }
}

fn save() {
    let place = *PLACE.lock();
    let written = match place {
        Some(place) => serde_json::to_string(&place).map_err(Into::into).and_then(|s| std::fs::write(file(), s)),
        None => return,
    };
    if let Err(e) = written {
        tracing::warn!("Could not save the bar position: {e}");
    }
}

/// Moves the bar to one of `SPOTS` and keeps it there.
pub fn move_to(name: &str) -> bool {
    let key = name.trim().to_ascii_lowercase().replace([' ', '_'], "-");
    let key = match key.as_str() {
        "center" | "top-center" => "top",
        "bottom-center" => "bottom",
        other => other,
    };
    let Some((_, spot)) = SPOTS.iter().find(|(spot, _)| *spot == key) else { return false };
    *PLACE.lock() = Some(*spot);
    *ASIDE.lock() = None;
    move_now();
    save();
    true
}

/// The entry of `SPOTS` where the bar rests, or `None` after a free drag.
pub fn current_spot() -> Option<&'static str> {
    let place = PLACE.lock().unwrap_or(TOP_CENTER);
    SPOTS.iter().find(|(_, spot)| *spot == place).map(|(name, _)| *name)
}

/// Clears the way when the bar covers a point that the agent is about to use.
pub fn step_aside(x: i32, y: i32) {
    if window_rect().is_some_and(|r| (r.left - 2..r.right + 2).contains(&x) && (r.top - 2..r.bottom + 2).contains(&y)) {
        let mut aside = ASIDE.lock();
        // Already away and covered again: the resting place must be the free one.
        *aside = if aside.is_some_and(|at| at.elapsed() < ASIDE_FOR) { None } else { Some(Instant::now()) };
        drop(aside);
        move_now();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bar_stays_on_screen_and_a_drag_survives_a_size_change() {
        let area = RECT { left: 0, top: 0, right: 1280, bottom: 984 };
        assert_eq!(place_in(area, TOP_CENTER, 342, 36), (469, 0));
        assert_eq!(place_in(area, (1.0, 1.0), 342, 36), (938, 948));
        // Dropped on the right side, then it opens to its full size.
        let spot = spot_of(area, 1100, 400, 166, 26);
        assert_eq!(place_in(area, spot, 166, 26), (1100, 400));
        let (x, y) = place_in(area, spot, 492, 230);
        assert!(x + 492 <= 1280 && y + 230 <= 984);
        assert_eq!(spot_of(area, 5000, 5000, 166, 26), (1.0, 1.0), "outside the screen");
    }

    #[test]
    fn bar_clears_the_point_that_the_agent_is_about_to_use() {
        use windows::Win32::UI::WindowsAndMessaging::{CreateWindowExW, DestroyWindow, WINDOW_EX_STYLE, WS_POPUP};
        let hwnd = unsafe {
            CreateWindowExW(WINDOW_EX_STYLE(0), windows::core::w!("STATIC"), None, WS_POPUP, 0, 0, 166, 26, None, None, None, None)
        }
        .unwrap();
        WINDOW.store(hwnd.0 as isize, Ordering::Release);
        move_now();
        let home = window_rect().unwrap();
        step_aside(home.left + 80, home.bottom + 60);
        assert_eq!(window_rect().unwrap().top, home.top, "moved without need");
        step_aside(home.left + 80, home.top + 10);
        let away = window_rect().unwrap();
        assert!(away.top >= home.bottom, "still over the browser tabs");
        assert!(!misplaced());
        // It returns once the time is over.
        *ASIDE.lock() = None;
        assert!(misplaced());
        WINDOW.store(0, Ordering::Release);
        let _ = unsafe { DestroyWindow(hwnd) };
    }

    #[test]
    fn a_dropped_bar_rests_on_the_closest_side_above_the_taskbar() {
        // 1280x1024 with a 40 px taskbar.
        let area = RECT { left: 0, top: 0, right: 1280, bottom: 984 };
        let drop = |x: i32, y: i32| {
            let spot = against_edge(area, RECT { left: x, top: y, right: x + 166, bottom: y + 26 });
            (edge_of(spot), place_in(area, spot, 166, 26))
        };
        assert_eq!(drop(300, 40), (Some(Edge::Top), (300, 0)));
        assert_eq!(drop(300, 900), (Some(Edge::Bottom), (300, 958)));
        assert_eq!(drop(600, 1010), (Some(Edge::Bottom), (600, 958)), "dropped on the taskbar");
        assert_eq!(drop(20, 500), (Some(Edge::Left), (0, 500)));
        assert_eq!(drop(1090, 500), (Some(Edge::Right), (1114, 500)));
        for (name, spot) in SPOTS {
            assert!(edge_of(spot).is_some(), "{name}");
            let (x, y) = place_in(area, spot, 492, 300);
            assert!(x >= 0 && y >= 0 && x + 492 <= 1280 && y + 300 <= 984, "{name}");
        }
    }
}
