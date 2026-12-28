//! Remembers what the agent drew and where, so that "now paint it pink" needs no guessing.
//!
//! The lines say where to look. The closed areas come from the screen itself, the way a paint
//! bucket sees them, because a busy computer can drop parts of a line. After an undo, a scroll
//! or a new file the lines are no longer there, and the drawing does not count.
use anyhow::{anyhow, Result};
use std::collections::VecDeque;

type Point = (i32, i32);
type Rgb = (u8, u8, u8);

const MAX_DRAWINGS: usize = 8;
/// Smaller gaps between lines are slivers that nobody asks to paint.
const MIN_AREA: usize = 30;
const MAX_AREAS: usize = 40;
/// Paper kept around a drawing, to tell inside from outside.
const MARGIN: i32 = 8;

/// A piece of the screen at full size.
pub(crate) struct Shot {
    pub left: i32,
    pub top: i32,
    pub width: i32,
    pub height: i32,
    pub bgra: Vec<u8>,
}

impl Shot {
    fn get(&self, (x, y): Point) -> Option<Rgb> {
        let (x, y) = (x - self.left, y - self.top);
        ((0..self.width).contains(&x) && (0..self.height).contains(&y)).then(|| self.at((y * self.width + x) as usize))
    }

    fn at(&self, i: usize) -> Rgb {
        (self.bgra[i * 4 + 2], self.bgra[i * 4 + 1], self.bgra[i * 4])
    }
}

/// Takes a picture of left, top, width, height.
pub(crate) type Look<'a> = &'a dyn Fn(i32, i32, i32, i32) -> Option<Shot>;

#[derive(Debug, Clone)]
struct Drawing {
    window: isize,
    /// Top left corner of the window while drawing. The lines move with it.
    origin: Point,
    /// The user's words that led to it.
    request: String,
    lines: Vec<Vec<Point>>,
    ink: Rgb,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Area {
    /// Farthest from any line, so a click there can't hit one.
    pub point: Point,
    pub width: i32,
    pub height: i32,
    pub color: Rgb,
}

#[derive(Debug, Default)]
pub(crate) struct Drawings {
    drawn: VecDeque<Drawing>,
    request: String,
}

impl Drawings {
    pub(crate) fn set_request(&mut self, request: &str) {
        self.request = request.trim().chars().take(120).collect();
    }

    /// Call after the lines are on the screen. Lines that left no trace are not kept.
    pub(crate) fn add(&mut self, window: isize, origin: Point, lines: Vec<Vec<Point>>, look: Look) {
        let Some(shot) = around(lines.iter().flatten()).and_then(|(l, t, w, h)| look(l, t, w, h)) else { return };
        let mut inks: Vec<Rgb> = samples(&lines)
            .into_iter()
            .filter_map(|p| near(p).filter_map(|q| shot.get(q)).min_by_key(|c| brightness(*c)))
            .collect();
        inks.sort_by_key(|c| brightness(*c));
        let Some(&ink) = inks.get(inks.len() / 4).filter(|c| brightness(**c) < 720) else { return };
        self.drawn.push_back(Drawing { window, origin, request: self.request.clone(), lines, ink });
        if self.drawn.len() > MAX_DRAWINGS {
            self.drawn.pop_front();
        }
    }

    /// The drawings still visible in this window, at their present place, and a picture of them all.
    fn present(&self, window: isize, origin: Point, look: Look) -> Option<(Vec<Drawing>, Shot)> {
        let mut here: Vec<Drawing> = self.drawn.iter().filter(|d| d.window == window).cloned().collect();
        for d in &mut here {
            let (dx, dy) = (origin.0 - d.origin.0, origin.1 - d.origin.1);
            d.lines.iter_mut().flatten().for_each(|p| *p = (p.0 + dx, p.1 + dy));
        }
        let (l, t, w, h) = around(here.iter().flat_map(|d| d.lines.iter().flatten()))?;
        let shot = look(l, t, w, h)?;
        here.retain(|d| {
            let points = samples(&d.lines);
            let there = points.iter().filter(|p| near(**p).any(|q| shot.get(q).is_some_and(|c| close(c, d.ink)))).count();
            there * 10 >= points.len() * 4
        });
        (!here.is_empty()).then_some((here, shot))
    }

    pub(crate) fn prompt(&self, window: isize, origin: Point, can_fill: bool, look: Look) -> Option<String> {
        let (present, shot) = self.present(window, origin, look)?;
        let areas = closed_areas(&shot);
        let mut out = String::from("[YOUR DRAWINGS in this window. You drew these, and they were just found on the screen]:\n");
        let mut listed = vec![false; areas.len()];
        for d in present.iter().rev() {
            let (l, t, r, b) = bounds(d.lines.iter().flatten())?;
            out.push_str(&format!("- For \"{}\": x={l}..{r}, y={t}..{b}, {} lines.", d.request, d.lines.len()));
            let mut inside = Vec::new();
            for (i, a) in areas.iter().enumerate() {
                if !listed[i] && (l..=r).contains(&a.point.0) && (t..=b).contains(&a.point.1) {
                    listed[i] = true;
                    inside.push(format!("#{} {} at ({},{}) {}x{}", i + 1, color_name(a.color), a.point.0, a.point.1, a.width, a.height));
                }
            }
            if inside.is_empty() {
                out.push_str(" No closed area: close the outline with draw_strokes before painting.");
            } else {
                out.push_str(&format!(" Closed areas and their color now: {}.", inside.join(", ")));
            }
            out.push('\n');
        }
        if can_fill && !areas.is_empty() {
            out.push_str("To paint them, call fill_drawing {\"color\":\"pink\",\"areas\":[1,2]} (or \"areas\":\"all\"). It clicks inside each area and checks the result. Do not click the bucket or the colors yourself.\n");
        }
        Some(out)
    }

    /// Paints areas one by one and looks at each. A color that runs out into the paper is undone.
    pub(crate) fn fill(
        &self, window: isize, origin: Point, wanted: Option<&[usize]>, color: Rgb, look: Look,
        mut click: impl FnMut(Point) -> Result<()>, mut undo: impl FnMut() -> Result<()>,
    ) -> Result<String> {
        let (_, before) = self.present(window, origin, look).ok_or_else(|| anyhow!("None of your drawings is visible in this window"))?;
        let areas = closed_areas(&before);
        if areas.is_empty() {
            return Err(anyhow!("No closed area in your drawing. Close the outline with draw_strokes first"));
        }
        let (l, t) = (before.left + 1, before.top + 1);
        let (r, b) = (l + before.width - 3, t + before.height - 3);
        let outside = [(l, t), (r, t), (l, b), (r, b), ((l + r) / 2, t), ((l + r) / 2, b), (l, (t + b) / 2), (r, (t + b) / 2)];
        let all: Vec<usize> = (1..=areas.len()).collect();
        let (mut done, mut leaked, mut missed) = (Vec::new(), Vec::new(), Vec::new());
        for &number in wanted.unwrap_or(&all) {
            let area = number.checked_sub(1).and_then(|i| areas.get(i))
                .ok_or_else(|| anyhow!("There is no area {number}, only 1 to {}", areas.len()))?;
            click(area.point)?;
            let now = look(before.left, before.top, before.width, before.height).ok_or_else(|| anyhow!("Could not look at the result"))?;
            let spilled = outside.iter().any(|p| {
                now.get(*p).is_some_and(|c| close(c, color)) && before.get(*p).is_some_and(|c| !close(c, color))
            });
            if spilled {
                undo()?;
                leaked.push(number);
            } else if now.get(area.point).is_some_and(|c| close(c, color)) {
                done.push(number);
            } else {
                missed.push(number);
            }
        }
        let list = |v: &[usize]| v.iter().map(usize::to_string).collect::<Vec<_>>().join(", ");
        let mut report = Vec::new();
        if !done.is_empty() {
            report.push(format!("Painted and checked on the screen: {}.", list(&done)));
        }
        if !leaked.is_empty() {
            report.push(format!("The color ran out of the outline and was undone: {}. Close the outline with draw_strokes first.", list(&leaked)));
        }
        if !missed.is_empty() {
            report.push(format!("No change of color seen: {}.", list(&missed)));
        }
        if done.is_empty() { Err(anyhow!(report.join(" "))) } else { Ok(report.join(" ")) }
    }
}

fn brightness(c: Rgb) -> u32 {
    u32::from(c.0) + u32::from(c.1) + u32::from(c.2)
}

pub(crate) fn close(a: Rgb, b: Rgb) -> bool {
    a.0.abs_diff(b.0) <= 40 && a.1.abs_diff(b.1) <= 40 && a.2.abs_diff(b.2) <= 40
}

fn near((x, y): Point) -> impl Iterator<Item = Point> {
    (-2..=2).flat_map(move |dy| (-2..=2).map(move |dx| (x + dx, y + dy)))
}

/// Up to about 60 points spread over all lines.
fn samples(lines: &[Vec<Point>]) -> Vec<Point> {
    let step = (lines.iter().map(Vec::len).sum::<usize>() / 60).max(1);
    lines.iter().flatten().step_by(step).copied().collect()
}

pub(crate) fn bounds<'a>(points: impl Iterator<Item = &'a Point>) -> Option<(i32, i32, i32, i32)> {
    points.fold(None, |b, &(x, y)| Some(b.map_or((x, y, x, y), |(l, t, r, m): (i32, i32, i32, i32)| (l.min(x), t.min(y), r.max(x), m.max(y)))))
}

/// Left, top, width and height with some paper around.
fn around<'a>(points: impl Iterator<Item = &'a Point>) -> Option<(i32, i32, i32, i32)> {
    let (l, t, r, b) = bounds(points)?;
    Some((l - MARGIN, t - MARGIN, r - l + 1 + 2 * MARGIN, b - t + 1 + 2 * MARGIN))
}

/// Areas of one color that do not reach the edge of the picture, from top to bottom.
fn closed_areas(shot: &Shot) -> Vec<Area> {
    let (w, h) = (shot.width as usize, shot.height as usize);
    if w < 3 || h < 3 || shot.bgra.len() < w * h * 4 {
        return Vec::new();
    }
    let sides = |i: usize| {
        let (x, y) = (i % w, i / w);
        [(x > 0).then(|| i - 1), (x < w - 1).then(|| i + 1), (y > 0).then(|| i - w), (y < h - 1).then(|| i + w)].into_iter().flatten()
    };
    // Which area each pixel belongs to. 0 is not seen yet.
    let mut owner = vec![0u32; w * h];
    let mut found = Vec::new();
    let mut todo = Vec::new();
    for start in 0..w * h {
        if owner[start] != 0 {
            continue;
        }
        let (id, color) = (found.len() as u32 + 1, shot.at(start));
        let (mut size, mut at_edge, mut x0, mut y0, mut x1, mut y1) = (0usize, false, w, h, 0, 0);
        owner[start] = id;
        todo.push(start);
        while let Some(i) = todo.pop() {
            size += 1;
            let (x, y) = (i % w, i / w);
            at_edge |= x == 0 || y == 0 || x == w - 1 || y == h - 1;
            (x0, y0, x1, y1) = (x0.min(x), y0.min(y), x1.max(x), y1.max(y));
            for n in sides(i) {
                let c = shot.at(n);
                if owner[n] == 0 && c.0.abs_diff(color.0) <= 6 && c.1.abs_diff(color.1) <= 6 && c.2.abs_diff(color.2) <= 6 {
                    owner[n] = id;
                    todo.push(n);
                }
            }
        }
        found.push((size >= MIN_AREA && !at_edge).then(|| (color, (x1 - x0 + 1) as i32, (y1 - y0 + 1) as i32)));
    }
    // How far each pixel is from another area, and the farthest one in each.
    let mut depth: Vec<u32> = (0..w * h).map(|i| if sides(i).any(|n| owner[n] != owner[i]) { 0 } else { u32::MAX / 2 }).collect();
    for i in 0..w * h {
        if i % w > 0 { depth[i] = depth[i].min(depth[i - 1] + 1); }
        if i >= w { depth[i] = depth[i].min(depth[i - w] + 1); }
    }
    let mut deepest = vec![(0u32, 0usize); found.len()];
    for i in (0..w * h).rev() {
        if i % w < w - 1 { depth[i] = depth[i].min(depth[i + 1] + 1); }
        if i / w < h - 1 { depth[i] = depth[i].min(depth[i + w] + 1); }
        let best = &mut deepest[owner[i] as usize - 1];
        if depth[i] >= best.0 { *best = (depth[i], i); }
    }
    found
        .into_iter()
        .zip(deepest)
        .filter_map(|(area, (deep, i))| area.filter(|_| deep >= 2).map(|a| (a, i)))
        .take(MAX_AREAS)
        .map(|((color, width, height), i)| Area { point: ((i % w) as i32 + shot.left, (i / w) as i32 + shot.top), width, height, color })
        .collect()
}

/// The closest color name, to say what an area looks like now.
fn color_name(c: Rgb) -> &'static str {
    const NAMES: [(&str, Rgb); 16] = [
        ("white", (255, 255, 255)), ("black", (0, 0, 0)), ("gray", (127, 127, 127)), ("light gray", (195, 195, 195)),
        ("dark red", (136, 0, 21)), ("red", (237, 28, 36)), ("orange", (255, 127, 39)), ("yellow", (255, 242, 0)),
        ("green", (34, 177, 76)), ("lime", (181, 230, 29)), ("blue", (0, 162, 232)), ("light blue", (153, 217, 234)),
        ("dark blue", (63, 72, 204)), ("purple", (163, 73, 164)), ("brown", (185, 122, 87)), ("pink", (255, 174, 201)),
    ];
    let far = |o: Rgb| i32::from(c.0.abs_diff(o.0)).pow(2) + i32::from(c.1.abs_diff(o.1)).pow(2) + i32::from(c.2.abs_diff(o.2)).pow(2);
    NAMES.iter().min_by_key(|(_, o)| far(*o)).map_or("", |(name, _)| name)
}

/// Paint's name for a color said in English or Portuguese.
pub(crate) fn swatch_name(color: &str) -> Option<&'static str> {
    let low = color.trim().to_lowercase();
    Some(match low.trim_end_matches(['.', ',']) {
        "pink" | "rose" | "rosa" | "cor de rosa" | "light pink" => "Rose",
        "red" | "vermelho" | "vermelha" => "Red",
        "dark red" | "darkred" | "vermelho escuro" | "vinho" => "DarkRed",
        "orange" | "laranja" => "Orange",
        "yellow" | "amarelo" | "amarela" => "Yellow",
        "gold" | "dourado" | "dourada" => "Gold",
        "cream" | "beige" | "light yellow" | "creme" | "bege" => "Cream",
        "green" | "verde" | "dark green" | "verde escuro" => "Green",
        "lime" | "light green" | "verde claro" | "verde limão" => "Lime",
        "turquoise" | "blue" | "azul" | "turquesa" => "Turquoise",
        "skyblue" | "sky blue" | "light blue" | "azul claro" => "SkyBlue",
        "indigo" | "dark blue" | "azul escuro" | "navy" => "Indigo",
        "bluegray" | "blue gray" => "BlueGray",
        "purple" | "violet" | "roxo" | "roxa" => "Purple",
        "lavender" | "light purple" | "lilás" | "lilas" => "Lavender",
        "brown" | "marrom" => "Brown",
        "gray" | "grey" | "cinza" => "Gray",
        "lightgray" | "light gray" | "cinza claro" => "LightGray",
        "black" | "preto" | "preta" => "Black",
        "white" | "branco" | "branca" => "White",
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;

    const WHITE: Rgb = (255, 255, 255);
    const PINK: Rgb = (255, 174, 201);

    /// A canvas with a pencil and a bucket that behave like those of Paint.
    struct Paper {
        pixels: RefCell<Vec<Rgb>>,
        saved: RefCell<Vec<Rgb>>,
    }

    impl Paper {
        const W: i32 = 700;
        const H: i32 = 560;
        fn new() -> Self {
            let blank = vec![WHITE; (Self::W * Self::H) as usize];
            Self { pixels: RefCell::new(blank.clone()), saved: RefCell::new(blank) }
        }
        fn get(&self, (x, y): Point) -> Option<Rgb> {
            ((0..Self::W).contains(&x) && (0..Self::H).contains(&y)).then(|| self.pixels.borrow()[(y * Self::W + x) as usize])
        }
        fn look(&self, l: i32, t: i32, w: i32, h: i32) -> Option<Shot> {
            let bgra = (0..w * h).flat_map(|i| {
                let c = self.get((l + i % w, t + i / w)).unwrap_or_default();
                [c.2, c.1, c.0, 0]
            }).collect();
            Some(Shot { left: l, top: t, width: w, height: h, bgra })
        }
        fn draw(&self, lines: &[Vec<Point>]) {
            for pair in lines.iter().flat_map(|l| l.windows(2)) {
                let ((x0, y0), (x1, y1)) = (pair[0], pair[1]);
                let steps = (x1 - x0).abs().max((y1 - y0).abs()).max(1);
                for i in 0..=steps {
                    let (x, y) = (x0 + (x1 - x0) * i / steps, y0 + (y1 - y0) * i / steps);
                    self.pixels.borrow_mut()[(y * Self::W + x) as usize] = (0, 0, 0);
                }
            }
        }
        fn bucket(&self, (x, y): Point) {
            let mut pixels = self.pixels.borrow_mut();
            *self.saved.borrow_mut() = pixels.clone();
            let old = pixels[(y * Self::W + x) as usize];
            let mut todo = vec![(x, y)];
            while let Some((x, y)) = todo.pop() {
                if (0..Self::W).contains(&x) && (0..Self::H).contains(&y) && pixels[(y * Self::W + x) as usize] == old && old != PINK {
                    pixels[(y * Self::W + x) as usize] = PINK;
                    todo.extend([(x + 1, y), (x - 1, y), (x, y + 1), (x, y - 1)]);
                }
            }
        }
        fn undo(&self) {
            *self.pixels.borrow_mut() = self.saved.borrow().clone();
        }
    }

    /// The strokes of the flower from the user's session, with the center circle.
    fn flower() -> Vec<Vec<Point>> {
        let raw: [&[Point]; 8] = [
            &[(550, 380), (565, 360), (585, 360), (596, 380), (585, 398), (565, 398), (550, 380)],
            &[(550, 380), (532, 364), (518, 373), (522, 390), (540, 396), (550, 380)],
            &[(550, 380), (545, 357), (556, 344), (570, 354), (568, 373), (550, 380)],
            &[(550, 380), (570, 389), (574, 408), (560, 419), (546, 406), (550, 380)],
            &[(550, 380), (538, 397), (521, 404), (515, 393), (527, 381), (550, 380)],
            &[(552, 412), (552, 460), (548, 493)],
            &[(551, 440), (534, 430), (525, 433), (541, 445), (551, 440)],
            &[(550, 462), (565, 449), (576, 452), (558, 466), (550, 462)],
        ];
        raw.iter().map(|line| buadive_cursor::stroke_path(line, true)).collect()
    }

    fn areas(drawings: &Drawings, origin: Point, look: Look) -> Vec<Area> {
        drawings.present(7, origin, look).map(|(_, shot)| closed_areas(&shot)).unwrap_or_default()
    }

    fn drawn_flower() -> (Paper, Drawings) {
        let (paper, mut drawings) = (Paper::new(), Drawings::default());
        paper.draw(&flower());
        drawings.set_request("Não ficou muito bom essa flor, termine.");
        drawings.add(7, (243, 68), flower(), &|l, t, w, h| paper.look(l, t, w, h));
        (paper, drawings)
    }

    #[test]
    fn every_petal_gets_a_point_inside_it() {
        let (paper, drawings) = drawn_flower();
        let look = |l, t, w, h| paper.look(l, t, w, h);
        let areas = areas(&drawings, (243, 68), &look);
        assert!((6..=12).contains(&areas.len()), "{areas:?}");
        // The point where the AI clicked on that day was the menu, far from all of these.
        for petal in [(579, 379), (532, 379), (558, 358), (561, 403)] {
            assert!(areas.iter().any(|a| (a.point.0 - petal.0).abs() < 14 && (a.point.1 - petal.1).abs() < 14), "no area near {petal:?}: {areas:?}");
        }
        let prompt = drawings.prompt(7, (243, 68), true, &look).unwrap();
        assert!(prompt.contains("essa flor") && prompt.contains("#1 white at (") && prompt.contains("fill_drawing"), "{prompt}");
    }

    #[test]
    fn the_flower_turns_pink_and_the_paper_stays_white() {
        let (paper, drawings) = drawn_flower();
        let look = |l, t, w, h| paper.look(l, t, w, h);
        let report = drawings.fill(7, (243, 68), None, PINK, &look, |p| { paper.bucket(p); Ok(()) }, || { paper.undo(); Ok(()) }).unwrap();
        assert!(report.starts_with("Painted and checked") && !report.contains("ran out") && !report.contains("No change"), "{report}");
        assert_eq!(paper.get((20, 20)), Some(WHITE));
        assert_eq!(paper.get((579, 379)), Some(PINK));
        // Painting it does not make it disappear from memory, and the new color is known.
        let prompt = drawings.prompt(7, (243, 68), true, &look).unwrap();
        assert!(prompt.contains("#1 pink at (") && !prompt.contains(" white at ("), "{prompt}");
    }

    /// A busy computer drew only some of the lines. What counts is what is on the paper.
    #[test]
    fn lines_that_the_app_dropped_are_not_taken_for_areas() {
        let (paper, mut drawings) = (Paper::new(), Drawings::default());
        let look = |l, t, w, h| paper.look(l, t, w, h);
        paper.draw(&flower()[1..5]);
        drawings.add(7, (243, 68), flower(), &look);
        let found = areas(&drawings, (243, 68), &look);
        assert!(!found.is_empty() && !found.iter().any(|a| a.point.0 > 580), "{found:?}");
        let report = drawings.fill(7, (243, 68), None, PINK, &look, |p| { paper.bucket(p); Ok(()) }, || { paper.undo(); Ok(()) }).unwrap();
        assert!(!report.contains("ran out"), "{report}");
        assert_eq!(paper.get((590, 379)), Some(WHITE));
    }

    #[test]
    fn a_gap_in_the_outline_does_not_paint_the_whole_page() {
        let square = vec![vec![(100, 100), (200, 100), (200, 200), (100, 200), (100, 100)]];
        let (paper, mut drawings) = (Paper::new(), Drawings::default());
        let look = |l, t, w, h| paper.look(l, t, w, h);
        paper.draw(&square);
        drawings.add(7, (0, 0), square, &look);
        let hole = (100 * Paper::W + 150) as usize;
        // Opened between the look and the click: undone. Open from the start: not even clicked.
        for expected in ["ran out", "No closed area"] {
            let error = drawings.fill(7, (0, 0), Some(&[1]), PINK, &look, |p| {
                paper.pixels.borrow_mut()[hole] = WHITE;
                paper.bucket(p);
                Ok(())
            }, || { paper.undo(); Ok(()) }).unwrap_err();
            assert!(error.to_string().contains(expected), "{error}");
            assert_eq!(paper.get((20, 20)), Some(WHITE), "the page stayed pink");
        }
        assert!(drawings.prompt(7, (0, 0), true, &look).unwrap().contains("close the outline"));
    }

    #[test]
    fn a_drawing_moves_with_its_window_and_is_forgotten_once_erased() {
        let (paper, drawings) = drawn_flower();
        let look = |l, t, w, h| paper.look(l, t, w, h);
        let blank = |l, t, w, h| Paper::new().look(l, t, w, h);
        let at_home = areas(&drawings, (243, 68), &look);
        // The window is now 30 px further right and 10 px up.
        let shifted = |l, t, w, h| paper.look(l - 30, t + 10, w, h).map(|s| Shot { left: l, top: t, ..s });
        let moved = areas(&drawings, (273, 58), &shifted);
        assert_eq!(moved.len(), at_home.len());
        assert_eq!(moved[0].point, (at_home[0].point.0 + 30, at_home[0].point.1 - 10));
        assert!(drawings.prompt(7, (243, 68), true, &blank).is_none(), "undone or a new file");
        assert!(drawings.prompt(8, (243, 68), true, &look).is_none(), "another window");
        // Lines that never reached the canvas are not remembered.
        let mut none = Drawings::default();
        none.add(7, (0, 0), flower(), &blank);
        assert!(none.drawn.is_empty());
        assert_eq!(swatch_name("rosa"), Some("Rose"));
        assert_eq!(swatch_name("banana"), None);
    }
}
