//! What changed on the screen between two looks, worked out from the pixels and the list of
//! elements alone, without asking any model. A small change away from where the agent works, such
//! as a clock, is not worth telling unless the request is about time.
use buadive_core::portuguese::fold;

/// The picture is compared in this many columns and rows.
pub(crate) const COLS: u32 = 8;
pub(crate) const ROWS: u32 = 6;
/// With this many of the 48 parts different, it is another screen.
const WHOLE: u32 = 30;
/// Up to this many parts, away from the aim and with no element coming or going, is noise.
const SMALL: u32 = 2;
/// An element that went farther than this has moved.
const MOVED: i32 = 24;
const LISTED: usize = 6;

/// An element with a name and its center.
#[derive(Debug, Clone)]
pub(crate) struct Item {
    pub name: String,
    pub at: (i32, i32),
}

pub(crate) struct Facts<'a> {
    pub title_before: &'a str,
    pub title: &'a str,
    /// One bit for each part of the picture that differs.
    pub tiles: u64,
    /// The parts under the place that the agent clicked last, or 0.
    pub aim: u64,
    pub before: &'a [Item],
    pub now: &'a [Item],
    pub time_matters: bool,
}

#[derive(Debug, PartialEq, Eq, Clone, Copy)]
pub(crate) enum Size {
    Nothing,
    Part,
    Whole,
}

pub(crate) fn asks_about_time(request: &str) -> bool {
    request.to_lowercase().split(|c: char| !c.is_alphanumeric()).map(fold).any(|w| {
        matches!(w.as_str(), "hora" | "horas" | "horario" | "relogio" | "tempo" | "minuto" | "minutos" | "segundos" | "cronometro"
            | "contagem" | "timer" | "time" | "clock" | "countdown")
    })
}

/// "15:14", "1:02 / 3:45", "(3)": text that changes by itself.
fn counts_only(name: &str) -> bool {
    name.chars().any(|c| c.is_ascii_digit()) && name.chars().filter(|c| c.is_alphabetic()).count() <= 3
}

/// Without the numbers, so that a counter of new messages is not another page.
fn steady(title: &str, time_matters: bool) -> String {
    title.chars().filter(|c| time_matters || !c.is_ascii_digit() && !matches!(c, '(' | ')')).collect::<String>().trim().to_string()
}

fn short(name: &str) -> String {
    name.chars().take(40).collect()
}

fn list(names: &[&str]) -> String {
    let mut out: Vec<String> = names.iter().take(LISTED).map(|n| format!("\"{}\"", short(n))).collect();
    if names.len() > LISTED {
        out.push(format!("and {} more", names.len() - LISTED));
    }
    out.join(", ")
}

/// Where the changed parts are, in words.
fn areas(tiles: u64) -> String {
    let mut found: Vec<String> = Vec::new();
    for tile in (0..COLS * ROWS).filter(|t| tiles >> t & 1 == 1) {
        let (column, row) = (tile % COLS, tile / COLS);
        let across = if column < 3 { "left" } else if column > 4 { "right" } else { "middle" };
        let down = if row < 2 { "top" } else if row > 3 { "bottom" } else { "center" };
        let area = format!("{down} {across}");
        if !found.contains(&area) {
            found.push(area);
        }
    }
    if found.len() > 4 {
        return "several areas".into();
    }
    found.join(", ")
}

/// How much changed, and what to say about it.
pub(crate) fn tell(facts: &Facts) -> (Size, String) {
    let kept = |items: &[Item]| -> Vec<Item> {
        items.iter().filter(|i| facts.time_matters || !counts_only(&i.name)).cloned().collect()
    };
    let (before, now) = (kept(facts.before), kept(facts.now));
    let only_in = |these: &[Item], others: &[Item]| -> Vec<String> {
        let mut names: Vec<String> = these.iter().filter(|i| !others.iter().any(|o| o.name == i.name)).map(|i| i.name.clone()).collect();
        names.dedup();
        names
    };
    let (appeared, gone) = (only_in(&now, &before), only_in(&before, &now));
    // Only a name that stands once on both screens can be followed.
    let once = |items: &[Item], name: &str| items.iter().filter(|i| i.name == name).count() == 1;
    let moved: Vec<&str> = now.iter()
        .filter(|i| once(&now, &i.name) && once(&before, &i.name))
        .filter(|i| before.iter().any(|b| b.name == i.name && ((b.at.0 - i.at.0).abs() > MOVED || (b.at.1 - i.at.1).abs() > MOVED)))
        .map(|i| i.name.as_str()).collect();
    let titled = steady(facts.title_before, facts.time_matters) != steady(facts.title, facts.time_matters);
    let count = facts.tiles.count_ones();
    let aimed = facts.tiles & facts.aim != 0;
    let listed = !appeared.is_empty() || !gone.is_empty() || !moved.is_empty();
    if !(titled || aimed || listed || count > SMALL || facts.time_matters && count > 0) {
        return (Size::Nothing, "nothing that matters changed".into());
    }
    let size = if titled || count >= WHOLE { Size::Whole } else { Size::Part };
    let mut said = if titled {
        format!("another page or window: \"{}\" is now \"{}\"", short(facts.title_before), short(facts.title))
    } else if count >= WHOLE {
        "almost the whole screen is different".into()
    } else if count > 0 {
        format!("changed at the {}", areas(facts.tiles))
    } else {
        "the elements changed".into()
    };
    let refs = |names: &[String]| list(&names.iter().map(String::as_str).collect::<Vec<_>>());
    if !appeared.is_empty() {
        said += &format!("; appeared: {}", refs(&appeared));
    }
    if !gone.is_empty() {
        said += &format!("; gone: {}", refs(&gone));
    }
    if !moved.is_empty() {
        said += &format!("; moved: {}", list(&moved));
    }
    if facts.aim != 0 {
        said += if aimed { "; where you last clicked it changed" } else { "; where you last clicked it looks the same" };
    }
    (size, said)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn items(names: &[(&str, i32)]) -> Vec<Item> {
        names.iter().map(|(n, y)| Item { name: n.to_string(), at: (10, *y) }).collect()
    }

    fn told(tiles: u64, aim: u64, title: &str, before: &[Item], now: &[Item], time_matters: bool) -> (Size, String) {
        tell(&Facts { title_before: "Discord | Friends", title, tiles, aim, before, now, time_matters })
    }

    #[test]
    fn a_clock_is_not_news_unless_time_matters() {
        let (before, now) = (items(&[("15:14", 1), ("Send", 5)]), items(&[("15:15", 1), ("Send", 5)]));
        assert_eq!(told(1 << 47, 0, "Discord | Friends", &before, &now, false).0, Size::Nothing);
        assert_eq!(told(1 << 47, 0, "(2) Discord | Friends", &before, &now, false).0, Size::Nothing);
        let (size, said) = told(1 << 47, 0, "Discord | Friends", &before, &now, true);
        assert!(size == Size::Part && said.contains("15:15") && said.contains("bottom right"), "{said}");
        assert!(asks_about_time("que horas são") && asks_about_time("Veja o relógio.") && !asks_about_time("clique no botão"));
    }

    #[test]
    fn what_happens_to_the_target_is_told() {
        let button = items(&[("Join", 100)]);
        // The clicked place reacted, even if it is small.
        let (size, said) = told(1 << 8, 1 << 8, "Discord | Friends", &button, &button, false);
        assert!(size == Size::Part && said.contains("where you last clicked it changed"), "{said}");
        let (_, said) = told(0b111 << 20, 1 << 8, "Discord | Friends", &button, &items(&[("Join", 300)]), false);
        assert!(said.contains("moved: \"Join\"") && said.contains("looks the same"), "{said}");
        // A dialog closed, another page came up.
        let (_, said) = told(0b111 << 20, 0, "Discord | Friends", &items(&[("Close dialog", 1)]), &[], false);
        assert!(said.contains("gone: \"Close dialog\""), "{said}");
        let (size, said) = told((1 << 40) - 1, 0, "Discord | #gps-way", &button, &button, false);
        assert!(size == Size::Whole && said.contains("is now \"Discord | #gps-way\""), "{said}");
        assert_eq!(told(0, 1, "Discord | Friends", &button, &button, false).0, Size::Nothing);
    }
}
