use crate::screenshot::capture_scaled_bgra;
use anyhow::{anyhow, Result};
use std::time::{Duration, Instant};
use windows::Win32::Foundation::{HWND, RECT};
use windows::Win32::UI::WindowsAndMessaging::{
    GetForegroundWindow, GetSystemMetrics, GetWindowRect, SM_CXSCREEN, SM_CYSCREEN,
};

pub const CV_W: usize = 96;
pub const CV_H: usize = 54;
pub const TILE_COLS: usize = 8;
pub const TILE_ROWS: usize = 6;
pub const TOTAL_TILES: usize = TILE_COLS * TILE_ROWS; // 48 tiles (12x9 px each)

/// Ultra-lightweight pure-Rust 96x54 luma + Sobel-edge frame (~10 KB) for ~30 Hz temporal
/// screen-state change detection with <0.1 ms comparison latency and ~3-6 ms GDI capture.
#[derive(Debug, Clone)]
pub struct LumaFrame {
    pub hwnd: isize,
    pub bounds: (i32, i32, i32, i32),
    /// Optional explicit screen-space crop `(left, top, width, height)` so temporal CV watches
    /// can monitor ONLY a specific board/panel/canvas and ignore background PiP videos or ads!
    pub region: Option<(i32, i32, i32, i32)>,
    pub luma: Vec<u8>,
    pub edges: Vec<u8>,
}

#[derive(Debug, Clone, Copy, Default)]
pub struct FrameDelta {
    pub global_mad: f32,
    pub edge_mad: f32,
    pub changed_tiles: usize,
    pub max_tile_mad: f32,
    pub window_switched: bool,
}

impl FrameDelta {
    /// Whether this delta represents a meaningful visual UI state transition (not cursor blink/noise).
    pub fn is_visual_change(&self) -> bool {
        self.window_switched
            || self.changed_tiles >= 2
            || self.global_mad >= 3.2
            || self.edge_mad >= 4.0
            || self.max_tile_mad >= 14.0
    }

    /// Whether two consecutive frames during settling have stabilized (animation/render finished).
    pub fn is_settled(&self) -> bool {
        !self.window_switched
            && self.changed_tiles == 0
            && self.global_mad < 1.8
            && self.edge_mad < 2.2
    }
}

#[derive(Debug, Clone)]
pub struct CvTransitionReport {
    pub changed: bool,
    pub settled: bool,
    pub onset_ms: Option<u64>,
    pub total_ms: u64,
    pub changed_tiles: usize,
    pub global_mad: f32,
    pub window_switched: bool,
    pub frames_sampled: usize,
}

impl CvTransitionReport {
    /// Compact single-line telemetry note appended to tool results so the model immediately knows
    /// whether the screen visually updated or whether an action had no visible effect.
    pub fn summary_tag(&self) -> String {
        if self.changed {
            let win_note = if self.window_switched { ", window switched" } else { "" };
            let settle_note = if self.settled { "settled" } else { "updating" };
            format!(
                "[CV: screen changed ({}/{} tiles{}, onset {}ms, {} in {}ms)]",
                self.changed_tiles,
                TOTAL_TILES,
                win_note,
                self.onset_ms.unwrap_or(self.total_ms),
                settle_note,
                self.total_ms
            )
        } else {
            format!("[CV: no visual screen change in {}ms]", self.total_ms)
        }
    }
}

impl LumaFrame {
    /// Builds a `LumaFrame` from a `CV_W x CV_H` BGRA buffer (Rec.601 integer luma + fast gradient map).
    pub fn from_bgra(hwnd: isize, bounds: (i32, i32, i32, i32), bgra: &[u8]) -> Result<Self> {
        let pixels = CV_W * CV_H;
        if bgra.len() < pixels * 4 {
            return Err(anyhow!(
                "BGRA buffer too small for CV frame: {} < {}",
                bgra.len(),
                pixels * 4
            ));
        }
        let mut luma = vec![0u8; pixels];
        for (i, px) in bgra.chunks_exact(4).take(pixels).enumerate() {
            // Integer Rec.601 luma: (77*R + 150*G + 29*B) >> 8
            luma[i] = ((77u32 * px[2] as u32 + 150u32 * px[1] as u32 + 29u32 * px[0] as u32) >> 8)
                as u8;
        }
        let edges = compute_edge_map(&luma);
        Ok(Self {
            hwnd,
            bounds,
            region: None,
            luma,
            edges,
        })
    }

    /// Builds a `LumaFrame` directly from a grayscale luma slice (used in unit tests).
    pub fn from_luma(hwnd: isize, bounds: (i32, i32, i32, i32), luma: Vec<u8>) -> Self {
        let edges = compute_edge_map(&luma);
        Self {
            hwnd,
            bounds,
            region: None,
            luma,
            edges,
        }
    }

    /// Takes `other`'s content in these places of the screen, so that they don't count as a change.
    pub fn ignore(&mut self, areas: &[(i32, i32, i32, i32)], other: &LumaFrame) {
        let (left, top, width, height) = self.bounds;
        if areas.is_empty() || self.bounds != other.bounds || width <= 0 || height <= 0 {
            return;
        }
        for (l, t, r, b) in areas {
            let x = |v: i32| ((v - left) * CV_W as i32 / width).clamp(0, CV_W as i32) as usize;
            let y = |v: i32| ((v - top) * CV_H as i32 / height).clamp(0, CV_H as i32) as usize;
            for row in y(*t).saturating_sub(1)..(y(*b) + 2).min(CV_H) {
                let part = row * CV_W + x(*l).saturating_sub(1)..row * CV_W + (x(*r) + 2).min(CV_W);
                if part.start < part.end && r > &left && l < &(left + width) && b > &top && t < &(top + height) {
                    self.luma[part.clone()].copy_from_slice(&other.luma[part]);
                }
            }
        }
        self.edges = compute_edge_map(&self.luma);
    }

    /// Computes global MAD, Sobel edge-energy MAD, and spatial 8x6 tile change counts against `other`.
    pub fn diff(&self, other: &LumaFrame) -> FrameDelta {
        let window_switched = self.hwnd != 0 && other.hwnd != 0 && self.hwnd != other.hwnd;
        let tile_w = CV_W / TILE_COLS; // 12
        let tile_h = CV_H / TILE_ROWS; // 9
        let tile_pixels = (tile_w * tile_h) as f32;

        let mut total_luma_diff = 0u64;
        let mut total_edge_diff = 0u64;
        let mut changed_tiles = 0usize;
        let mut max_tile_mad = 0.0f32;

        for tr in 0..TILE_ROWS {
            let y0 = tr * tile_h;
            for tc in 0..TILE_COLS {
                let x0 = tc * tile_w;
                let mut t_luma = 0u32;
                let mut t_edge = 0u32;
                for y in y0..(y0 + tile_h) {
                    let row_off = y * CV_W + x0;
                    for x in 0..tile_w {
                        let idx = row_off + x;
                        t_luma += self.luma[idx].abs_diff(other.luma[idx]) as u32;
                        t_edge += self.edges[idx].abs_diff(other.edges[idx]) as u32;
                    }
                }
                total_luma_diff += t_luma as u64;
                total_edge_diff += t_edge as u64;

                let tile_luma_mad = t_luma as f32 / tile_pixels;
                let tile_edge_mad = t_edge as f32 / tile_pixels;
                if tile_luma_mad > max_tile_mad {
                    max_tile_mad = tile_luma_mad;
                }
                if tile_luma_mad >= 7.0 || tile_edge_mad >= 9.0 {
                    changed_tiles += 1;
                }
            }
        }

        let total_px = (CV_W * CV_H) as f32;
        FrameDelta {
            global_mad: total_luma_diff as f32 / total_px,
            edge_mad: total_edge_diff as f32 / total_px,
            changed_tiles,
            max_tile_mad,
            window_switched,
        }
    }
}

/// Fast integer Sobel-like gradient magnitude map: emphasizes crisp UI structure (buttons, text,
/// popups, panels) while ignoring gradual lighting/animation noise.
fn compute_edge_map(luma: &[u8]) -> Vec<u8> {
    let mut edges = vec![0u8; CV_W * CV_H];
    for y in 1..(CV_H - 1) {
        let row = y * CV_W;
        let up = (y - 1) * CV_W;
        let dn = (y + 1) * CV_W;
        for x in 1..(CV_W - 1) {
            let dx = luma[row + x + 1].abs_diff(luma[row + x - 1]) as u16;
            let dy = luma[dn + x].abs_diff(luma[up + x]) as u16;
            edges[row + x] = ((dx + dy) >> 1).min(255) as u8;
        }
    }
    edges
}

/// Captures a 96x54 luma+edge CV frame of the active foreground window (or monitor fallback)
/// in ~3-6 ms via hardware GDI `StretchBlt`.
pub fn capture_cv_frame(prefer_hwnd: Option<isize>) -> Result<LumaFrame> {
    capture_cv_region(prefer_hwnd, None)
}

/// Captures a 96x54 luma+edge CV frame of either an explicit screen region `(left, top, w, h)`
/// or the active foreground window (when `region` is `None`). Region-scoped watching prevents
/// unrelated animations elsewhere on screen (e.g. YouTube PiP videos, clocks, ads) from causing
/// false wakeups during `wait(until_change:true)`.
pub fn capture_cv_region(
    prefer_hwnd: Option<isize>,
    region: Option<(i32, i32, i32, i32)>,
) -> Result<LumaFrame> {
    if let Some((left, top, width, height)) = region.filter(|(_, _, w, h)| *w >= 24 && *h >= 24) {
        let fg_raw = unsafe {
            let fg = GetForegroundWindow();
            if !fg.0.is_null() {
                fg.0 as isize
            } else {
                prefer_hwnd.unwrap_or(0)
            }
        };
        let bgra = capture_scaled_bgra(None, left, top, width, height, CV_W as i32, CV_H as i32)?;
        let mut frame = LumaFrame::from_bgra(fg_raw, (left, top, width, height), &bgra)?;
        frame.region = Some((left, top, width, height));
        return Ok(frame);
    }

    let (target_hwnd, hwnd_raw, left, top, width, height) = unsafe {
        let fg = GetForegroundWindow();
        let chosen = if !fg.0.is_null() {
            fg
        } else if let Some(raw) = prefer_hwnd.filter(|&h| h != 0) {
            HWND(raw as *mut _)
        } else {
            HWND(std::ptr::null_mut())
        };
        let mut r = RECT::default();
        if !chosen.0.is_null()
            && GetWindowRect(chosen, &mut r).is_ok()
            && (r.right - r.left) > 40
            && (r.bottom - r.top) > 40
        {
            (
                Some(chosen),
                chosen.0 as isize,
                r.left,
                r.top,
                r.right - r.left,
                r.bottom - r.top,
            )
        } else {
            (
                None,
                0,
                0,
                0,
                GetSystemMetrics(SM_CXSCREEN),
                GetSystemMetrics(SM_CYSCREEN),
            )
        }
    };

    let bgra = capture_scaled_bgra(
        target_hwnd,
        left,
        top,
        width,
        height,
        CV_W as i32,
        CV_H as i32,
    )?;
    LumaFrame::from_bgra(hwnd_raw, (left, top, width, height), &bgra)
}

/// A finer picture of the window in front, to tell whether anything on it changed. The tiny
/// `LumaFrame` above follows animations quickly, but skips over short lines of text.
#[derive(Clone)]
pub struct ScreenPrint {
    pub hwnd: isize,
    bounds: (i32, i32, i32, i32),
    luma: Vec<u8>,
}

pub const PRINT_W: usize = 480;
pub const PRINT_H: usize = 270;
const PRINT_TILE_W: usize = PRINT_W / TILE_COLS;
const PRINT_TILE_H: usize = PRINT_H / TILE_ROWS;

impl ScreenPrint {
    /// `None` when `hwnd` is not in front.
    pub fn capture(hwnd: isize) -> Option<Self> {
        let window = HWND(hwnd as *mut core::ffi::c_void);
        let mut r = RECT::default();
        if hwnd == 0 || unsafe { GetForegroundWindow() } != window || unsafe { GetWindowRect(window, &mut r) }.is_err() {
            return None;
        }
        let (width, height) = (r.right - r.left, r.bottom - r.top);
        if width <= 40 || height <= 40 {
            return None;
        }
        let bgra = capture_scaled_bgra(Some(window), r.left, r.top, width, height, PRINT_W as i32, PRINT_H as i32).ok()?;
        let luma: Vec<u8> = bgra
            .chunks_exact(4)
            .map(|px| ((77 * u32::from(px[2]) + 150 * u32::from(px[1]) + 29 * u32::from(px[0])) >> 8) as u8)
            .collect();
        (luma.len() == PRINT_W * PRINT_H).then_some(Self { hwnd, bounds: (r.left, r.top, width, height), luma })
    }

    pub fn from_luma(hwnd: isize, bounds: (i32, i32, i32, i32), luma: Vec<u8>) -> Self {
        assert_eq!(luma.len(), PRINT_W * PRINT_H);
        Self { hwnd, bounds, luma }
    }

    /// Whether this part of the screen is one plain color, as a page that has not loaded.
    pub fn is_plain(&self, (l, t, r, b): (i32, i32, i32, i32)) -> bool {
        let (left, top, width, height) = self.bounds;
        if width <= 0 || height <= 0 {
            return false;
        }
        let at = |v: i32, from: i32, size: i32, print: usize| ((v - from).clamp(0, size) as usize * print / size as usize).min(print);
        // The edges belong to the window around it.
        let (x0, x1) = (at(l, left, width, PRINT_W) + 3, at(r, left, width, PRINT_W).saturating_sub(6));
        let (y0, y1) = (at(t, top, height, PRINT_H) + 3, at(b, top, height, PRINT_H).saturating_sub(3));
        if x1 <= x0 + 8 || y1 <= y0 + 8 {
            return false;
        }
        let first = self.luma[(y0 + y1) / 2 * PRINT_W + (x0 + x1) / 2];
        let other = (y0..y1).map(|y| self.luma[y * PRINT_W + x0..y * PRINT_W + x1].iter().filter(|p| p.abs_diff(first) > 6).count()).sum::<usize>();
        // The program's own bar or a small spinner may be there.
        other * 50 <= (x1 - x0) * (y1 - y0)
    }

    /// One bit for each of the 48 tiles that differs. A blinking text cursor is too narrow to
    /// count, but two typed letters do.
    pub fn changed_tiles(&self, other: &Self) -> u64 {
        if self.bounds != other.bounds {
            return (1 << TOTAL_TILES) - 1;
        }
        (0..TOTAL_TILES).fold(0, |bits, tile| {
            let (x0, y0) = (tile % TILE_COLS * PRINT_TILE_W, tile / TILE_COLS * PRINT_TILE_H);
            let (mut columns, mut pixels) = (0u64, 0u32);
            for y in y0..y0 + PRINT_TILE_H {
                let row = y * PRINT_W + x0;
                for (x, (a, b)) in self.luma[row..row + PRINT_TILE_W].iter().zip(&other.luma[row..row + PRINT_TILE_W]).enumerate() {
                    if a.abs_diff(*b) > 20 {
                        columns |= 1 << x;
                        pixels += 1;
                    }
                }
            }
            bits | u64::from(pixels >= 6 && columns.count_ones() >= 4) << tile
        })
    }

    /// Whether nothing at all changed outside of the `ignore`d tiles. Much stricter than
    /// [`Self::changed_tiles`]: a tick in a box counts, and so does a text cursor, which also
    /// tells that another field has the focus now. With `caret` that one does not count.
    pub fn is_same(&self, other: &Self, ignore: u64, caret: bool) -> bool {
        if self.hwnd != other.hwnd || self.bounds != other.bounds {
            return false;
        }
        let (mut left, mut right) = (PRINT_W, 0);
        for (i, _) in self.luma.iter().zip(&other.luma).enumerate().filter(|(_, (a, b))| a.abs_diff(**b) > 6) {
            let (x, y) = (i % PRINT_W, i / PRINT_W);
            if ignore >> (y / PRINT_TILE_H * TILE_COLS + x / PRINT_TILE_W) & 1 == 1 { continue; }
            (left, right) = (left.min(x), right.max(x));
            if !caret || right > left + 1 { return false; }
        }
        true
    }

    /// How many pixels of this reduced picture differ in these tiles.
    pub fn changed_pixels(&self, other: &Self, tiles: u64) -> usize {
        if self.bounds != other.bounds {
            return PRINT_W * PRINT_H;
        }
        (0..TOTAL_TILES).filter(|t| tiles >> t & 1 == 1).map(|tile| {
            let (x0, y0) = (tile % TILE_COLS * PRINT_TILE_W, tile / TILE_COLS * PRINT_TILE_H);
            (y0..y0 + PRINT_TILE_H).map(|y| {
                let row = y * PRINT_W + x0;
                self.luma[row..row + PRINT_TILE_W].iter().zip(&other.luma[row..row + PRINT_TILE_W]).filter(|(a, b)| a.abs_diff(**b) > 20).count()
            }).sum::<usize>()
        }).sum()
    }

    /// The part of the screen (left, top, right, bottom) where the largest change shows, exact
    /// to a few pixels. Far smaller changes elsewhere, such as a toolbar button, don't count.
    pub fn changed_area(&self, other: &Self) -> Option<(i32, i32, i32, i32)> {
        if self.hwnd != other.hwnd || self.bounds != other.bounds {
            return None;
        }
        let mut left = self.changed_tiles(other);
        let mut best: Option<(u32, (usize, usize, usize, usize))> = None;
        while left != 0 {
            // Tiles that touch each other belong together.
            let mut group = 1u64 << left.trailing_zeros();
            loop {
                let grown = (0..TOTAL_TILES).filter(|t| left >> t & 1 == 1).fold(group, |g, t| {
                    let near = (0..TOTAL_TILES).any(|o| g >> o & 1 == 1
                        && (t % TILE_COLS).abs_diff(o % TILE_COLS) <= 1 && (t / TILE_COLS).abs_diff(o / TILE_COLS) <= 1);
                    if near { g | 1 << t } else { g }
                });
                if grown == group { break; }
                group = grown;
            }
            left &= !group;
            let (mut count, mut b) = (0u32, (PRINT_W, PRINT_H, 0, 0));
            for (i, (p, q)) in self.luma.iter().zip(&other.luma).enumerate() {
                let (x, y) = (i % PRINT_W, i / PRINT_W);
                if p.abs_diff(*q) > 20 && group >> (y / PRINT_TILE_H * TILE_COLS + x / PRINT_TILE_W) & 1 == 1 {
                    count += 1;
                    b = (b.0.min(x), b.1.min(y), b.2.max(x), b.3.max(y));
                }
            }
            if best.is_none_or(|(most, _)| count > most) {
                best = Some((count, b));
            }
        }
        let (_, (l, t, r, b)) = best?;
        let (x0, y0, w, h) = self.bounds;
        let px = |v: usize| x0 + (v as i32 * w) / PRINT_W as i32;
        let py = |v: usize| y0 + (v as i32 * h) / PRINT_H as i32;
        Some((px(l), py(t), px(r + 1), py(b + 1)))
    }

    /// Tiles that a screen area (left, top, right, bottom) touches.
    pub fn tiles_under(&self, (l, t, r, b): (i32, i32, i32, i32)) -> u64 {
        let (left, top, width, height) = self.bounds;
        if width <= 0 || height <= 0 || r <= l || b <= t {
            return 0;
        }
        (0..TOTAL_TILES).fold(0, |bits, tile| {
            let (col, row) = ((tile % TILE_COLS) as i32, (tile / TILE_COLS) as i32);
            let (x0, x1) = (left + col * width / TILE_COLS as i32, left + (col + 1) * width / TILE_COLS as i32 + 1);
            let (y0, y1) = (top + row * height / TILE_ROWS as i32, top + (row + 1) * height / TILE_ROWS as i32 + 1);
            bits | u64::from(l <= x1 && r >= x0 && t <= y1 && b >= y0) << tile
        })
    }
}

/// Pure-Rust temporal CV transition detector:
/// 1. Polls 96x54 luma+edge frames at ~30 Hz (`poll_ms`) until visual change onset vs `baseline`
///    (or exits immediately once `onset_timeout_ms` elapses with no visible change).
/// 2. Once visual change starts, tracks frame-to-frame temporal velocity and returns the INSTANT
///    the screen stabilizes (`motion.is_settled()`), eliminating slow fixed post-click waits!
pub fn wait_for_visual_transition(
    baseline: &LumaFrame,
    onset_timeout_ms: u64,
    settle_timeout_ms: u64,
    poll_ms: u64,
) -> CvTransitionReport {
    wait_for_visual_transition_cancellable(baseline, onset_timeout_ms, settle_timeout_ms, poll_ms, || false)
}

/// Cancellable variant of `wait_for_visual_transition` for long passive monitoring waits (e.g.
/// `wait(ms=15000, until_change=true)` while waiting for a friend's reply in continuous chat mode):
/// wakes up the instant the screen changes OR `is_cancelled()` returns true (<100ms abort!).
pub fn wait_for_visual_transition_cancellable<F: Fn() -> bool>(
    baseline: &LumaFrame,
    onset_timeout_ms: u64,
    settle_timeout_ms: u64,
    poll_ms: u64,
    is_cancelled: F,
) -> CvTransitionReport {
    let started = Instant::now();
    let poll = Duration::from_millis(poll_ms.clamp(16, 200));
    let onset_limit = Duration::from_millis(onset_timeout_ms);
    let total_limit = Duration::from_millis(onset_timeout_ms + settle_timeout_ms);

    let mut prev = baseline.clone();
    let mut onset_ms: Option<u64> = None;
    let mut best_tiles = 0usize;
    let mut best_mad = 0.0f32;
    let mut window_switched = false;
    let mut frames_sampled = 0usize;
    let mut quiet_ticks = 0usize;

    loop {
        if is_cancelled() {
            break;
        }
        std::thread::sleep(poll);
        if is_cancelled() {
            break;
        }
        let elapsed = started.elapsed();
        let frame_t0 = Instant::now();
        let Ok(mut cur) = capture_cv_region(Some(baseline.hwnd), baseline.region) else {
            break;
        };
        cur.ignore(&crate::own::lately(), baseline);
        let frame_ms = frame_t0.elapsed().as_millis() as u64;
        frames_sampled += 1;

        let vs_base = cur.diff(baseline);
        let vs_prev = cur.diff(&prev);
        if vs_base.changed_tiles > best_tiles {
            best_tiles = vs_base.changed_tiles;
        }
        if vs_base.global_mad > best_mad {
            best_mad = vs_base.global_mad;
        }
        window_switched |= vs_base.window_switched;

        // Guard against slow OpenGL/Vulkan DWM readback (e.g. 4K Blender viewport on integrated GPU):
        // if a single 96x54 capture took >120ms, never loop repeatedly and stall for 1.6+ seconds!
        if frame_ms > 120 && onset_timeout_ms <= 1200 {
            let changed = vs_base.is_visual_change();
            return CvTransitionReport {
                changed,
                settled: true,
                onset_ms: changed.then_some(elapsed.as_millis() as u64),
                total_ms: elapsed.as_millis() as u64,
                changed_tiles: best_tiles,
                global_mad: best_mad,
                window_switched,
                frames_sampled,
            };
        }

        if onset_ms.is_none() {
            if vs_base.is_visual_change() {
                onset_ms = Some(elapsed.as_millis() as u64);
                quiet_ticks = 0;
            } else if elapsed >= onset_limit {
                return CvTransitionReport {
                    changed: false,
                    settled: true,
                    onset_ms: None,
                    total_ms: elapsed.as_millis() as u64,
                    changed_tiles: best_tiles,
                    global_mad: best_mad,
                    window_switched,
                    frames_sampled,
                };
            }
        } else {
            // Visual transition already started; return the moment consecutive frames settle!
            if vs_prev.is_settled() {
                quiet_ticks += 1;
                if quiet_ticks >= 1 {
                    return CvTransitionReport {
                        changed: true,
                        settled: true,
                        onset_ms,
                        total_ms: elapsed.as_millis() as u64,
                        changed_tiles: best_tiles,
                        global_mad: best_mad,
                        window_switched,
                        frames_sampled,
                    };
                }
            } else {
                quiet_ticks = 0;
            }
            if elapsed >= total_limit {
                return CvTransitionReport {
                    changed: true,
                    settled: false,
                    onset_ms,
                    total_ms: elapsed.as_millis() as u64,
                    changed_tiles: best_tiles,
                    global_mad: best_mad,
                    window_switched,
                    frames_sampled,
                };
            }
        }

        prev = cur;
    }

    CvTransitionReport {
        changed: onset_ms.is_some(),
        settled: false,
        onset_ms,
        total_ms: started.elapsed().as_millis() as u64,
        changed_tiles: best_tiles,
        global_mad: best_mad,
        window_switched,
        frames_sampled,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_where_something_appeared() {
        let blank = vec![250u8; PRINT_W * PRINT_H];
        let paint = |areas: &[(usize, usize, usize, usize)]| {
            let mut luma = blank.clone();
            for &(x, y, w, h) in areas {
                for row in y..y + h {
                    luma[row * PRINT_W + x..row * PRINT_W + x + w].fill(60);
                }
            }
            ScreenPrint::from_luma(1, (100, 50, 960, 540), luma)
        };
        // A photo across several tiles, and a toolbar button that lit up far away.
        let after = paint(&[(200, 100, 90, 80), (10, 5, 10, 8)]);
        assert_eq!(paint(&[]).changed_area(&after), Some((500, 250, 680, 410)));
        assert_eq!(after.changed_area(&after), None);
        // A small tick, a text cursor and the program's own bar.
        let (tick, cursor, bar) = (paint(&[(300, 200, 4, 4)]), paint(&[(300, 200, 1, 7)]), paint(&[(200, 2, 60, 12)]));
        let blank = paint(&[]);
        assert!(blank.is_same(&blank, 0, false) && !blank.is_same(&tick, 0, true));
        assert!(!blank.is_same(&cursor, 0, false) && blank.is_same(&cursor, 0, true));
        assert!(!blank.is_same(&bar, 0, true) && blank.is_same(&bar, blank.changed_tiles(&bar), false));
    }

    #[test]
    fn detects_localized_popup_change_and_ignores_identical_frames() {
        let base = LumaFrame::from_luma(100, (0, 0, 1920, 1080), vec![20u8; CV_W * CV_H]);
        let same = LumaFrame::from_luma(100, (0, 0, 1920, 1080), vec![20u8; CV_W * CV_H]);
        let d0 = same.diff(&base);
        assert!(!d0.is_visual_change());
        assert!(d0.is_settled());

        // Simulate a small crisp dropdown menu opening in 4 tiles (24x18 px on 96x54 grid)
        let mut popup = vec![20u8; CV_W * CV_H];
        for y in 10..28 {
            for x in 24..48 {
                popup[y * CV_W + x] = 220;
            }
        }
        let changed = LumaFrame::from_luma(100, (0, 0, 1920, 1080), popup);
        let d1 = changed.diff(&base);
        assert!(d1.is_visual_change(), "expected localized popup to trigger visual change: {:?}", d1);
        assert!(d1.changed_tiles >= 2);
        // Once popup stops animating, consecutive frames immediately report settled!
        let settled = changed.diff(&changed);
        assert!(settled.is_settled());
    }
}
