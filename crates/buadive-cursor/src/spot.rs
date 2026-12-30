//! A place on the screen that has no name, such as a tile of a game or a shape in a drawing,
//! remembered by how it looks: 32 x 32 pixels in 16 shades, less than one kilobyte. It is found
//! again to the pixel after the window moved or its content shifted, and not at all rather than
//! wrongly if it looks different.
use base64::Engine;

const SIDE: usize = 32;
const LETTERS: base64::engine::GeneralPurpose = base64::engine::general_purpose::STANDARD_NO_PAD;
/// Mean difference of two pixels, out of 255, up to which both are the same place.
const SAME: u32 = 11;
/// How much worse every other place has to be.
const ALONE: u32 = 7;
/// Expected and found this close, the place counts even if another one looks the same.
const STAYED: i32 = 6;

/// A window in shades of gray, one byte for each pixel of the screen.
pub struct Gray {
    pub left: i32,
    pub top: i32,
    pub width: usize,
    pub height: usize,
    pub pixels: Vec<u8>,
}

/// Where a place was, as a share of the window, and its look.
#[derive(Debug, Clone, PartialEq)]
pub struct Spot {
    pub across: f64,
    pub down: f64,
    pub look: String,
}

impl Gray {
    /// The window in front, without BUA Dive's own texts.
    pub fn capture() -> Option<Self> {
        let (_, left, top, right, bottom) = crate::foreground_window_rect()?;
        let (width, height) = (right - left, bottom - top);
        let bgra = crate::screenshot::window_pixels(left, top, width, height)?;
        let pixels = bgra.chunks_exact(4).map(|p| ((29 * u32::from(p[0]) + 150 * u32::from(p[1]) + 77 * u32::from(p[2])) >> 8) as u8).collect();
        Some(Self { left, top, width: width as usize, height: height as usize, pixels })
    }

    fn patch(&self, x: usize, y: usize) -> Vec<u8> {
        (0..SIDE).flat_map(|row| self.pixels[(y + row) * self.width + x..][..SIDE].iter().copied()).collect()
    }

    /// Mean difference to the patch whose corner is at (x, y), or `None` once it is over `limit`.
    fn off(&self, patch: &[u8], x: usize, y: usize, limit: u32) -> Option<u32> {
        let at = |row: usize, col: usize| u32::from(self.pixels[(y + row) * self.width + x + col].abs_diff(patch[row * SIDE + col]));
        // A coarse grid first. Nearly every place fails there after a few pixels.
        let mut sum = 0;
        for i in 0..64 {
            let (row, col) = (i / 8 * 4 + 2, i % 8 * 4 + 2);
            sum += at(row, col);
            if sum > 64 * (limit + 9) {
                return None;
            }
        }
        let mut sum = 0;
        for row in 0..SIDE {
            sum += (0..SIDE).map(|col| at(row, col)).sum::<u32>();
            if sum > (SIDE * SIDE) as u32 * limit {
                return None;
            }
        }
        Some(sum / (SIDE * SIDE) as u32)
    }

    /// The corner of the patch around a point of the screen, and the point inside it.
    fn around(&self, x: i32, y: i32) -> Option<((usize, usize), (i32, i32))> {
        if self.width < SIDE || self.height < SIDE {
            return None;
        }
        let corner = |v: i32, size: usize| (v - SIDE as i32 / 2).clamp(0, (size - SIDE) as i32);
        let (x, y) = (x - self.left, y - self.top);
        if x < 0 || y < 0 || x >= self.width as i32 || y >= self.height as i32 {
            return None;
        }
        let (cx, cy) = (corner(x, self.width), corner(y, self.height));
        Some(((cx as usize, cy as usize), (x - cx, y - cy)))
    }

    /// Remembers a point. `None` if it looks like nothing in particular, such as an empty page, or
    /// if other places look the same.
    pub fn remember(&self, x: i32, y: i32) -> Option<Spot> {
        let ((cx, cy), inside) = self.around(x, y)?;
        // The point has to be in the middle of the patch, to need no second number.
        if inside != (SIDE as i32 / 2, SIDE as i32 / 2) {
            return None;
        }
        let patch = rough(&self.patch(cx, cy));
        let mean = patch.iter().map(|p| u32::from(*p)).sum::<u32>() / patch.len() as u32;
        let spread = patch.iter().map(|p| u32::from(*p).abs_diff(mean)).sum::<u32>() / patch.len() as u32;
        if spread < 9 || self.search(&patch, None).is_none() {
            return None;
        }
        let packed: Vec<u8> = patch.chunks_exact(2).map(|p| p[0] / 17 << 4 | p[1] / 17).collect();
        let share = |v: i32, size: usize| (f64::from(v) / size as f64 * 10_000.0).round() / 10_000.0;
        Some(Spot { across: share(x - self.left, self.width), down: share(y - self.top, self.height), look: LETTERS.encode(packed) })
    }

    /// Where it is now, on the screen.
    pub fn find(&self, spot: &Spot) -> Option<(i32, i32)> {
        let packed = LETTERS.decode(&spot.look).ok().filter(|p| p.len() == SIDE * SIDE / 2)?;
        let patch: Vec<u8> = packed.iter().flat_map(|b| [(b >> 4) * 17, (b & 15) * 17]).collect();
        let near = ((spot.across * self.width as f64).round() as i32, (spot.down * self.height as f64).round() as i32);
        let (x, y) = self.search(&patch, Some(near))?;
        Some((self.left + x, self.top + y))
    }

    /// The middle of the one place that looks like the patch.
    fn search(&self, patch: &[u8], near: Option<(i32, i32)>) -> Option<(i32, i32)> {
        if self.width < SIDE || self.height < SIDE {
            return None;
        }
        let half = SIDE as i32 / 2;
        let (mut best, mut second): (Option<(u32, i32, i32)>, u32) = (None, u32::MAX);
        for y in 0..=self.height - SIDE {
            for x in 0..=self.width - SIDE {
                let limit = best.map_or(SAME, |(off, ..)| (off + ALONE).min(SAME + ALONE));
                let Some(off) = self.off(patch, x, y, limit) else { continue };
                let (px, py) = (x as i32 + half, y as i32 + half);
                // Where it is expected, it has a small advantage.
                let stayed = near.is_some_and(|(nx, ny)| (nx - px).abs() <= STAYED && (ny - py).abs() <= STAYED);
                let off = if stayed { off / 2 } else { off };
                match best {
                    Some((o, bx, by)) if (bx - px).abs() < half && (by - py).abs() < half => if off < o { best = Some((off, px, py)) },
                    Some((o, ..)) if off < o => (second, best) = (o, Some((off, px, py))),
                    Some(_) => second = second.min(off),
                    None => best = Some((off, px, py)),
                }
            }
        }
        let (off, x, y) = best.filter(|(off, ..)| *off <= SAME)?;
        let stayed = near.is_some_and(|(nx, ny)| (nx - x).abs() <= STAYED && (ny - y).abs() <= STAYED);
        (stayed || second.saturating_sub(off) >= ALONE).then_some((x, y))
    }
}

/// In 16 shades, as it is kept.
fn rough(patch: &[u8]) -> Vec<u8> {
    patch.iter().map(|p| (u32::from(*p) + 8).min(255) as u8 / 17 * 17).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A plain page with a few marks, each different.
    fn page(marks: &[(usize, usize, usize)], width: usize, height: usize) -> Gray {
        let mut pixels = vec![240u8; width * height];
        for (x, y, kind) in marks {
            for row in 0..28 {
                for col in 0..28 {
                    let on = match kind { 0 => row / 4 % 2 == 0, 1 => (row + col) / 5 % 2 == 0, 2 => (row as i32 - 14).pow(2) + (col as i32 - 14).pow(2) < 120, _ => row > col };
                    if on { pixels[(y + row) * width + x + col] = 40 + 30 * *kind as u8; }
                }
            }
        }
        Gray { left: 100, top: 50, width, height, pixels }
    }

    #[test]
    fn a_place_is_found_to_the_pixel_after_it_moved() {
        let before = page(&[(200, 100, 0), (300, 100, 1), (400, 220, 2)], 640, 400);
        let spot = before.remember(100 + 314, 50 + 114).unwrap();
        assert!(spot.look.len() < 700, "{}", spot.look.len());
        assert_eq!(before.find(&spot), Some((414, 164)));
        // Another size of the window, another place in it, and a little noise.
        let mut after = page(&[(90, 40, 0), (512, 301, 1), (20, 220, 2)], 900, 500);
        after.pixels.iter_mut().enumerate().for_each(|(i, p)| *p = p.saturating_sub((i % 5) as u8));
        assert_eq!(after.find(&spot), Some((100 + 526, 50 + 315)));
        assert_eq!(page(&[(90, 40, 0), (20, 220, 2)], 900, 500).find(&spot), None, "it is gone");
    }

    #[test]
    fn what_cannot_be_told_apart_is_not_remembered() {
        let twins = page(&[(200, 100, 1), (300, 100, 1)], 640, 400);
        assert_eq!(twins.remember(100 + 314, 50 + 114), None);
        assert_eq!(twins.remember(100 + 500, 50 + 300), None, "an empty page");
        assert_eq!(twins.remember(5, 5), None, "outside");
        // It was alone and has a twin now: only the one that stayed can be meant.
        let spot = page(&[(300, 100, 1)], 640, 400).remember(100 + 314, 50 + 114).unwrap();
        assert_eq!(twins.find(&spot), Some((414, 164)));
        assert_eq!(page(&[(20, 200, 1), (500, 300, 1)], 640, 400).find(&spot), None);
    }
}
