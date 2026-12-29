//! Where to click on an element, and which element is meant after the screen changed. Only
//! arithmetic on the list, so it is the same everywhere.
use crate::types::{Rect, UiAction, UiNode};

/// Something that does its own thing when clicked.
pub fn takes_clicks(node: &UiNode) -> bool {
    matches!(node.role.as_str(), "btn" | "link" | "chk" | "rad" | "tab" | "menu" | "combo" | "edit" | "slider")
        || node.actions.iter().any(|a| matches!(a, UiAction::Invoke | UiAction::Toggle | UiAction::Expand))
            && !matches!(node.role.as_str(), "win" | "pane" | "doc" | "text" | "img" | "group")
}

/// The things inside `target` that would take a click meant for it: a link in the middle of a
/// row, the cross on a tab.
pub fn inside(target: &UiNode, nodes: &[UiNode]) -> Vec<Rect> {
    let area = target.rect.area();
    nodes.iter()
        .filter(|n| n.id != target.id && takes_clicks(n) && n.rect.area() > 0 && n.rect.area() < area)
        .filter(|n| {
            let (x, y) = n.rect.center();
            target.rect.contains_point(x, y)
        })
        .map(|n| n.rect)
        .collect()
}

/// The link that a row is about: the highest one, and of those the leftmost. A row often does
/// nothing when it is clicked, and its title opens what was meant.
pub fn title_link<'a>(row: &UiNode, nodes: &'a [UiNode]) -> Option<&'a UiNode> {
    nodes.iter()
        .filter(|n| n.role == "link" && n.is_enabled && n.name.trim().chars().count() >= 2)
        .filter(|n| { let (x, y) = n.rect.center(); row.rect.contains_point(x, y) && x < row.rect.center().0 })
        .min_by_key(|n| (n.rect.center().1 / 8, n.rect.left))
}

/// The same places after what holds them moved from `old` to `now`.
pub fn follow(rects: &[Rect], old: Rect, now: Rect) -> Vec<Rect> {
    let (dx, dy) = (now.left - old.left, now.top - old.top);
    rects.iter().map(|r| Rect { left: r.left + dx, top: r.top + dy, right: r.right + dx, bottom: r.bottom + dy }).collect()
}

/// Places of `rect` to try, best first: the middle, then away from it, never on one of `avoid`.
pub fn places(rect: Rect, avoid: &[Rect]) -> Vec<(i32, i32)> {
    const ACROSS: [i32; 7] = [50, 25, 75, 12, 88, 4, 96];
    const DOWN: [i32; 5] = [50, 28, 72, 14, 86];
    let at = |low: i32, high: i32, percent: i32| low + (high - low) * percent / 100;
    let hits = |x: i32, y: i32| avoid.iter().any(|r| x >= r.left - 2 && x <= r.right + 2 && y >= r.top - 2 && y <= r.bottom + 2);
    let mut found = Vec::new();
    for down in DOWN {
        for across in ACROSS {
            let point = (at(rect.left, rect.right, across), at(rect.top, rect.bottom, down));
            if !hits(point.0, point.1) && !found.contains(&point) {
                found.push(point);
            }
        }
    }
    if found.is_empty() {
        found.push(rect.center());
    }
    found
}

/// The one thing that a click just beside it was meant for. None if the place is on something
/// already, or if two are as likely.
pub fn near(nodes: &[UiNode], x: i32, y: i32, within: i32) -> Option<&UiNode> {
    let clickable = || nodes.iter().filter(|n| takes_clicks(n) && !n.rect.is_empty());
    if clickable().any(|n| n.rect.contains_point(x, y)) {
        return None;
    }
    let off = |r: &Rect| (r.left - x).max(x - r.right).max(0).max((r.top - y).max(y - r.bottom));
    let mut close = clickable().filter(|n| off(&n.rect) <= within);
    let first = close.next()?;
    close.next().is_none().then_some(first)
}

fn alike(a: &UiNode, b: &UiNode) -> bool {
    a.role == b.role && a.name.trim() == b.name.trim() && a.automation_id == b.automation_id
}

/// The element of a newer list that `seen` of an older one is. The numbers are only places in a
/// list, so "e92" is something else as soon as one thing above it is gone.
pub fn same_element<'a>(seen: &UiNode, older: &[UiNode], newer: &'a [UiNode]) -> Option<&'a UiNode> {
    let found: Vec<&UiNode> = newer.iter().filter(|n| alike(n, seen)).collect();
    if found.len() < 2 {
        return found.first().copied();
    }
    // Several of a kind: the third stays the third, unless their number changed.
    let before: Vec<&UiNode> = older.iter().filter(|n| alike(n, seen)).collect();
    if before.len() == found.len() {
        if let Some(at) = before.iter().position(|n| n.id == seen.id) {
            return Some(found[at]);
        }
    }
    let (x, y) = seen.rect.center();
    found.into_iter().min_by_key(|n| {
        let (a, b) = n.rect.center();
        (a - x).abs() + (b - y).abs()
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn node(id: &str, role: &str, name: &str, at: [i32; 4]) -> UiNode {
        UiNode {
            id: id.into(), role: role.into(), name: name.into(), automation_id: String::new(), value: None, state: None,
            rect: Rect { left: at[0], top: at[1], right: at[2], bottom: at[3] },
            actions: Vec::new(), has_focus: false, is_enabled: true, runtime_id: Vec::new(),
        }
    }

    #[test]
    fn a_row_is_not_clicked_on_the_link_in_its_middle() {
        // As on GitHub: the middle of the row "queued: Run 31" is the branch link "main".
        let row = node("e89", "item", "queued: Run 31", [337, 430, 1215, 494]);
        let link = node("e92", "link", "main", [766, 447, 806, 467]);
        let all = [row.clone(), link.clone()];
        let avoid = inside(&row, &all);
        assert_eq!(avoid, vec![link.rect]);
        assert!(link.rect.contains_point(776, 462), "the old place was on the link");
        let (x, y) = places(row.rect, &avoid)[0];
        assert!(row.rect.contains_point(x, y) && !link.rect.contains_point(x, y));
        // The link itself is still clicked in its middle.
        assert_eq!(places(link.rect, &inside(&link, &all))[0], link.center());
        // Moved down by a banner, the link moves with its row.
        let now = Rect { left: 337, top: 486, right: 1215, bottom: 550 };
        assert_eq!(follow(&avoid, row.rect, now)[0].top, 503);
    }

    #[test]
    fn the_title_of_a_row_is_its_first_link() {
        let row = node("e1", "item", "Run 30 of the app", [0, 100, 900, 160]);
        let mut nodes = vec![row.clone(), node("e2", "link", "main", [430, 118, 500, 136]), node("e3", "link", "me", [120, 134, 160, 150]), node("e4", "link", "The app", [16, 108, 200, 124]), node("e5", "link", "Other row", [16, 168, 200, 184])];
        nodes.iter_mut().for_each(|n| n.is_enabled = true);
        assert_eq!(title_link(&row, &nodes).map(|n| n.id.as_str()), Some("e4"));
        assert!(title_link(&row, &nodes[4..]).is_none());
    }

    #[test]
    fn a_near_miss_goes_to_the_only_button_beside_it() {
        let dots = node("e1", "btn", "More actions", [1198, 379, 1230, 411]);
        let other = node("e2", "btn", "Run workflow", [1100, 225, 1212, 257]);
        let all = [dots.clone(), other];
        assert_eq!(near(&all, 1233, 396, 12).map(|n| n.id.as_str()), Some("e1"));
        assert!(near(&all, 1214, 396, 12).is_none(), "already on it");
        assert!(near(&all, 700, 600, 12).is_none());
        let two = [node("a", "btn", "A", [0, 0, 20, 20]), node("b", "btn", "B", [30, 0, 50, 20])];
        assert!(near(&two, 25, 10, 12).is_none(), "either one");
    }

    #[test]
    fn an_old_number_leads_to_the_same_element() {
        let old = [node("e71", "btn", "Dismiss", [0, 0, 10, 10]), node("e89", "item", "Run 31", [0, 60, 90, 90]),
            node("e93", "btn", "More", [80, 60, 90, 90]), node("e95", "btn", "More", [80, 100, 90, 130])];
        // The notice is gone: all numbers moved by one and everything moved up.
        let new = [node("e88", "item", "Run 31", [0, 4, 90, 34]), node("e89", "link", "Windows", [0, 8, 40, 20]),
            node("e92", "btn", "More", [80, 4, 90, 34]), node("e94", "btn", "More", [80, 44, 90, 74])];
        assert_eq!(same_element(&old[1], &old, &new).map(|n| n.id.as_str()), Some("e88"));
        assert_eq!(same_element(&old[3], &old, &new).map(|n| n.id.as_str()), Some("e94"));
        assert!(same_element(&old[0], &old, &new).is_none());
    }
}
