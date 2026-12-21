//! Numbered on-screen targets and the restricted grid (SOP p. 6, after the
//! Windows Voice Access model): "Show numbers. Choose twelve." and "Show
//! grid. Zoom into four."
//!
//! Rules (T09):
//! * Numbers are bound to the controls that were visible when they were
//!   shown, in one approved window. Choosing re-reads the window first; if
//!   its bounds or any numbered control changed (scroll, resize, layout),
//!   the numbers have expired and nothing is pressed.
//! * The grid is limited to the selected window. Choosing a cell only
//!   previews the control under its centre; a second "choose" on the same,
//!   unchanged cell presses it through UI Automation. There is no blind
//!   mouse click anywhere.
//! * Numbers and grid expire after two minutes, on Stop, and after any ZENO
//!   action that moves, scrolls or switches windows.

use crate::adapters::desktop::UiTarget;
use crate::adapters::{Identity, Rect};
use serde::Serialize;
use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};
use std::time::{Duration, Instant};

pub const MAX_MARKS: usize = 99;
pub const TTL: Duration = Duration::from_secs(120);
/// A grid preview must be confirmed within this time.
pub const PICK_TTL: Duration = Duration::from_secs(30);
/// Zoom levels: window -> 1/3 -> 1/9 -> 1/27.
pub const GRID_MAX_DEPTH: u32 = 3;
/// Rows closer than this (px) count as one line when numbering.
const ROW_BAND: i32 = 12;

/// What the overlay draws for one number (physical screen pixels).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct MarkView {
    pub n: u32,
    pub rect: Rect,
    /// Screen-reader label ("button Seven"); live only, never stored.
    pub label: String,
}

pub struct MarkSet {
    pub identity: Identity,
    pub app: String,
    pub window: Rect,
    pub fingerprint: u64,
    pub marks: Vec<(u32, UiTarget)>,
    pub created: Instant,
}

pub struct PendingPick {
    pub cell: u32,
    pub target: UiTarget,
    pub at: Instant,
}

pub struct Grid {
    pub identity: Identity,
    pub app: String,
    pub window: Rect,
    pub region: Rect,
    pub depth: u32,
    pub created: Instant,
    pub pending: Option<PendingPick>,
}

pub fn area(r: &Rect) -> i64 {
    ((r.right - r.left).max(0) as i64) * ((r.bottom - r.top).max(0) as i64)
}

pub fn center(r: &Rect) -> (i32, i32) {
    (r.left + (r.right - r.left) / 2, r.top + (r.bottom - r.top) / 2)
}

fn inside(p: (i32, i32), r: &Rect) -> bool {
    p.0 >= r.left && p.0 < r.right && p.1 >= r.top && p.1 < r.bottom
}

/// Number the usable controls in reading order (top to bottom, then left to
/// right). Disabled, empty and out-of-window controls get no number.
pub fn number(window: &Rect, targets: Vec<UiTarget>) -> Vec<(u32, UiTarget)> {
    let mut ts: Vec<UiTarget> = targets
        .into_iter()
        .filter(|t| t.enabled && area(&t.rect) >= 16 && inside(center(&t.rect), window))
        .collect();
    ts.sort_by_key(|t| ((t.rect.top - window.top) / ROW_BAND, t.rect.left, t.rect.top));
    ts.dedup_by(|a, b| a.key == b.key);
    ts.into_iter().take(MAX_MARKS).enumerate().map(|(i, t)| (i as u32 + 1, t)).collect()
}

/// Changes whenever the window moves or resizes or a numbered control
/// moves, appears, disappears or is renamed.
pub fn fingerprint(window: &Rect, marks: &[(u32, UiTarget)]) -> u64 {
    let mut h = DefaultHasher::new();
    (window.left, window.top, window.right, window.bottom).hash(&mut h);
    for (n, t) in marks {
        (n, &t.key, &t.kind, &t.name, t.rect.left, t.rect.top, t.rect.right, t.rect.bottom).hash(&mut h);
    }
    h.finish()
}

pub fn views(marks: &[(u32, UiTarget)]) -> Vec<MarkView> {
    marks
        .iter()
        .map(|(n, t)| MarkView { n: *n, rect: t.rect.clone(), label: format!("{} {}", t.kind, if t.name.is_empty() { "(unnamed)" } else { t.name.as_str() }) })
        .collect()
}

/// Cell 1..=9 of a 3 x 3 grid, row by row.
pub fn cell(region: &Rect, n: u32) -> Option<Rect> {
    if !(1..=9).contains(&n) {
        return None;
    }
    let (row, col) = ((n - 1) / 3, (n - 1) % 3);
    let w = region.right - region.left;
    let h = region.bottom - region.top;
    let x = |c: u32| region.left + (w * c as i32) / 3;
    let y = |r: u32| region.top + (h * r as i32) / 3;
    Some(Rect { left: x(col), top: y(row), right: x(col + 1), bottom: y(row + 1) })
}

/// Same window, same place and size (within 4 px).
pub fn same_rect(a: &Rect, b: &Rect) -> bool {
    (a.left - b.left).abs() <= 4 && (a.top - b.top).abs() <= 4 && (a.right - b.right).abs() <= 4 && (a.bottom - b.bottom).abs() <= 4
}

#[cfg(test)]
mod tests {
    use super::*;

    fn t(key: &str, name: &str, l: i32, top: i32) -> UiTarget {
        UiTarget { key: key.into(), kind: "button".into(), name: name.into(), rect: Rect { left: l, top, right: l + 40, bottom: top + 30 }, enabled: true, password: false }
    }

    #[test]
    fn numbering_is_reading_order_and_skips_unusable() {
        let w = Rect { left: 0, top: 0, right: 400, bottom: 400 };
        let mut off = t("off", "Off", 900, 10);
        off.rect = Rect { left: 900, top: 10, right: 940, bottom: 40 };
        let mut dis = t("dis", "Disabled", 10, 300);
        dis.enabled = false;
        let ts = vec![t("b", "Eight", 60, 102), t("a", "Seven", 10, 100), t("c", "Four", 10, 150), off, dis, t("a", "Seven", 10, 100)];
        let m = number(&w, ts);
        let names: Vec<(u32, &str)> = m.iter().map(|(n, t)| (*n, t.name.as_str())).collect();
        assert_eq!(names, vec![(1, "Seven"), (2, "Eight"), (3, "Four")]);
    }

    #[test]
    fn fingerprint_changes_with_layout() {
        let w = Rect { left: 0, top: 0, right: 400, bottom: 400 };
        let a = number(&w, vec![t("a", "Seven", 10, 100)]);
        let moved = number(&w, vec![t("a", "Seven", 10, 140)]);
        let renamed = number(&w, vec![t("a", "Eight", 10, 100)]);
        let w2 = Rect { right: 500, ..w.clone() };
        assert_eq!(fingerprint(&w, &a), fingerprint(&w, &number(&w, vec![t("a", "Seven", 10, 100)])));
        assert_ne!(fingerprint(&w, &a), fingerprint(&w, &moved));
        assert_ne!(fingerprint(&w, &a), fingerprint(&w, &renamed));
        assert_ne!(fingerprint(&w, &a), fingerprint(&w2, &a));
    }

    #[test]
    fn grid_cells_cover_the_region() {
        let r = Rect { left: 100, top: 200, right: 400, bottom: 500 };
        assert_eq!(cell(&r, 1), Some(Rect { left: 100, top: 200, right: 200, bottom: 300 }));
        assert_eq!(cell(&r, 5), Some(Rect { left: 200, top: 300, right: 300, bottom: 400 }));
        assert_eq!(cell(&r, 9), Some(Rect { left: 300, top: 400, right: 400, bottom: 500 }));
        assert_eq!(cell(&r, 0), None);
        assert_eq!(cell(&r, 10), None);
        // Zooming twice stays inside the first cell.
        let c4 = cell(&r, 4).unwrap();
        let c4_6 = cell(&c4, 6).unwrap();
        assert!(c4_6.left >= c4.left && c4_6.right <= c4.right && c4_6.top >= c4.top && c4_6.bottom <= c4.bottom);
    }
}
