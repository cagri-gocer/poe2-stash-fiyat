//! Stash panelinin ekrandaki geometrisi ve sekme içeriği.

use crate::lang::t as tr;
use std::time::Instant;
use crate::data;
use crate::item::Item;
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum TabKind {
    Normal,
    Quad,
    /// Currency/essence style tabs with free-form slots.
    Special,
}

impl TabKind {
    pub fn cells(self) -> u32 {
        if self == TabKind::Quad { 24 } else { 12 }
    }

    pub fn next(self) -> TabKind {
        match self {
            TabKind::Normal => TabKind::Quad,
            TabKind::Quad => TabKind::Special,
            TabKind::Special => TabKind::Normal,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            TabKind::Normal => "12x12",
            TabKind::Quad => "quad 24x24",
            TabKind::Special => tr("özel sekme", "special tab"),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub enum Pos {
    Cell { x: u32, y: u32, w: u32, h: u32 },
    /// Point inside the panel, as fractions of the game height.
    Free { u: f32, v: f32 },
}

impl Pos {
    /// Whether a point read under the cursor falls on this item.
    pub fn covers(self, at: Pos) -> bool {
        match (self, at) {
            (Pos::Cell { x, y, w, h }, Pos::Cell { x: bx, y: by, .. }) => {
                (x..x + w).contains(&bx) && (y..y + h).contains(&by)
            }
            (Pos::Free { u, v }, Pos::Free { u: bu, v: bv }) => (u - bu).abs() < 0.018 && (v - bv).abs() < 0.018,
            _ => false,
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Placed {
    pub pos: Pos,
    pub item: Item,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Page {
    pub name: String,
    pub public: bool,
    pub kind: TabKind,
    pub folder: bool,
    pub items: Vec<Placed>,
    /// When the trade site last listed this tab, if it did since the program started.
    #[serde(skip)]
    pub seen: Option<Instant>,
}

impl Page {
    pub fn manual() -> Page {
        Page { name: tr("Elle okunan", "Read by hand").into(), public: false, kind: TabKind::Normal, folder: false, items: vec![], seen: None }
    }

    /// Removes whatever is recorded at a position (used when the slot turned out empty).
    pub fn remove_at(&mut self, pos: Pos) {
        self.items.retain(|p| !p.pos.covers(pos));
    }

    /// Records an item read under the cursor, replacing an earlier read of the same one.
    pub fn put(&mut self, pos: Pos, item: Item) {
        self.remove_at(pos);
        let (w, h) = data::base(&item.base).map_or((1, 1), |b| (b.w, b.h));
        self.items.retain(|p| {
            let same_spot = match (p.pos, pos) {
                // The cursor may be over any cell of a large item, so a second read can land beside the first.
                (Pos::Cell { x: ax, y: ay, .. }, Pos::Cell { x: bx, y: by, .. }) => {
                    ax.abs_diff(bx) < w && ay.abs_diff(by) < h
                }
                // Special tabs have one slot per item type.
                (Pos::Free { .. }, Pos::Free { .. }) => true,
                _ => false,
            };
            !(same_spot && p.item.price_key() == item.price_key())
        });
        self.items.push(Placed { pos, item });
    }
}

/// User calibration: grid left, top and size as fractions of the game height.
#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize, PartialEq)]
pub struct Calibration {
    pub normal: Option<[f32; 3]>,
    pub folder: Option<[f32; 3]>,
}

/// Game client area in screen pixels.
#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub struct Screen {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Grid {
    pub x: f32,
    pub y: f32,
    pub size: f32,
}

impl Screen {
    /// The stash panel: anchored left, 8/13 of the height wide. The UI is centred past 2.4:1.
    pub fn panel(&self) -> Screen {
        let ui = (self.h as f32 * 2.4).min(self.w as f32);
        let margin = ((self.w as f32 - ui) / 2.0).round() as i32;
        let w = (self.h as f32 * 8.0 / 13.0).round() as i32;
        Screen { x: self.x + margin, y: self.y, w, h: self.h }
    }

    /// What the prices are drawn on: the panel, wider if the user marked the grid further right.
    pub fn canvas(&self, grid: &Grid) -> Screen {
        let p = self.panel();
        let reach = (grid.x + grid.size + 4.0).ceil() as i32;
        Screen { w: p.w.max(reach.min(self.x + self.w - p.x)), ..p }
    }

    /// Grid rectangle relative to the panel.
    pub fn grid(&self, folder: bool, cal: &Calibration) -> Grid {
        let h = self.h as f32;
        if let Some([x, y, size]) = if folder { cal.folder } else { cal.normal } {
            return Grid { x: x * h, y: y * h, size: size * h };
        }
        // Measured in game at 2560x1440: 70 px cells, first one at (22, 168).
        // Tabs inside a folder sit 53 px lower because of the second tab row.
        let y = if folder { 166.0 } else { 126.0 };
        Grid { x: h * 16.5 / 1080.0, y: h * y / 1080.0, size: h * 630.0 / 1080.0 }
    }
}

/// Position under a point given relative to the panel.
pub fn locate(screen: &Screen, grid: &Grid, kind: TabKind, px: f32, py: f32) -> Option<Pos> {
    if kind == TabKind::Special {
        let p = screen.panel();
        let inside = px >= 0.0 && py >= 0.0 && px < p.w as f32 && py < p.h as f32;
        return inside.then(|| Pos::Free { u: px / screen.h as f32, v: py / screen.h as f32 });
    }
    let n = kind.cells();
    let cell = grid.size / n as f32;
    let (cx, cy) = (((px - grid.x) / cell).floor(), ((py - grid.y) / cell).floor());
    let ok = |c: f32| c >= 0.0 && c < n as f32;
    (ok(cx) && ok(cy)).then(|| Pos::Cell { x: cx as u32, y: cy as u32, w: 1, h: 1 })
}

/// Cursor position relative to the panel, kept raw because which tab layout it falls on
/// may only become known later.
#[derive(Clone, Copy, Debug)]
pub struct Spot {
    pub screen: Screen,
    pub x: f32,
    pub y: f32,
}

impl Spot {
    pub fn on(&self, kind: TabKind, folder: bool, cal: &Calibration) -> Option<Pos> {
        locate(&self.screen, &self.screen.grid(folder, cal), kind, self.x, self.y)
    }
}

/// Finds the public tab holding this item under the cursor: (page index, layout, inside a folder).
pub fn find_tab(pages: &[Page], spot: &Spot, item: &Item, cal: &Calibration) -> Option<(usize, TabKind, bool)> {
    // The two grids overlap, so one item can fit both: trust what each tab was last set to first.
    [false, true].into_iter().find_map(|other| {
        // A quad tab with items only in its top left quarter looks like a normal one.
        [TabKind::Normal, TabKind::Quad].into_iter().find_map(|kind| {
            pages.iter().enumerate().find_map(|(i, p)| {
                let folder = p.folder != other;
                let at = spot.on(kind, folder, cal)?;
                let holds = p.public
                    && (p.kind == kind || p.kind == TabKind::Normal)
                    && p.items.iter().any(|q| q.item.label() == item.label() && q.pos.covers(at));
                holds.then_some((i, kind, folder))
            })
        })
    })
}

/// Rectangle (x, y, w, h) of a position relative to the panel; `None` if off the grid.
pub fn rect(screen: &Screen, grid: &Grid, kind: TabKind, pos: Pos) -> Option<[f32; 4]> {
    match pos {
        Pos::Cell { x, y, w, h } => {
            let n = kind.cells();
            if kind == TabKind::Special || x + w > n || y + h > n {
                return None;
            }
            let c = grid.size / n as f32;
            Some([grid.x + x as f32 * c, grid.y + y as f32 * c, w as f32 * c, h as f32 * c])
        }
        Pos::Free { u, v } => {
            let (h, side) = (screen.h as f32, screen.h as f32 * 0.045);
            Some([u * h - side / 2.0, v * h - side / 2.0, side, side])
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::item::parse_clipboard;

    const QHD: Screen = Screen { x: 0, y: 0, w: 2560, h: 1440 };

    #[test]
    fn geometry_round_trips() {
        assert_eq!(QHD.panel().w, 886);
        assert_eq!(QHD.canvas(&QHD.grid(false, &Calibration::default())), QHD.panel());
        assert_eq!(QHD.canvas(&Grid { x: 60.0, y: 250.0, size: 900.0 }).w, 964);
        assert_eq!(QHD.canvas(&Grid { x: 2000.0, y: 250.0, size: 900.0 }).w, QHD.w);
        for kind in [TabKind::Normal, TabKind::Quad] {
            let g = QHD.grid(false, &Calibration::default());
            for (x, y) in [(0, 0), (5, 7), (kind.cells() - 1, kind.cells() - 1)] {
                let pos = Pos::Cell { x, y, w: 1, h: 1 };
                let r = rect(&QHD, &g, kind, pos).unwrap();
                assert_eq!(locate(&QHD, &g, kind, r[0] + r[2] / 2.0, r[1] + r[3] / 2.0), Some(pos));
            }
            assert_eq!(locate(&QHD, &g, kind, g.x - 1.0, g.y + 5.0), None);
        }
        assert!(QHD.grid(true, &Calibration::default()).y > QHD.grid(false, &Calibration::default()).y);
    }

    /// Cell lines read off a real screenshot of the user's game.
    #[test]
    fn grid_matches_the_game() {
        let g = QHD.grid(false, &Calibration::default());
        assert_eq!((g.x, g.y, g.size / 12.0), (22.0, 168.0, 70.0));
        // The whole cell, down to its last pixels, belongs to the same row.
        for dy in [1.0, 69.0] {
            let at = locate(&QHD, &g, TabKind::Normal, 22.0 + 11.5 * 70.0, 168.0 + 4.0 * 70.0 + dy);
            assert_eq!(at, Some(Pos::Cell { x: 11, y: 4, w: 1, h: 1 }));
        }
    }

    #[test]
    fn folder_setting_wins_when_both_grids_fit() {
        let boots = parse_clipboard("Item Class: Boots\nRarity: Normal\nPadded Leggings\n").unwrap();
        let cal = Calibration::default();
        let mut tab = Page { name: "t".into(), public: true, ..Page::manual() };
        tab.items.push(Placed { pos: Pos::Cell { x: 2, y: 2, w: 2, h: 2 }, item: boots.clone() });
        let spot = Spot { screen: QHD, x: 22.0 + 3.0 * 70.0, y: 168.0 + 3.5 * 70.0 };
        for folder in [false, true] {
            tab.folder = folder;
            let found = find_tab(std::slice::from_ref(&tab), &spot, &boots, &cal);
            assert_eq!(found, Some((0, TabKind::Normal, folder)));
        }
    }

    #[test]
    fn open_tab_is_recognised_from_one_item() {
        let ring = parse_clipboard("Item Class: Rings\nRarity: Normal\nIron Ring\n").unwrap();
        let cal = Calibration::default();
        let tab = |kind, x, y| Page {
            name: "t".into(),
            public: true,
            kind,
            folder: false,
            items: vec![Placed { pos: Pos::Cell { x, y, w: 1, h: 1 }, item: ring.clone() }],
            seen: None,
        };
        let pages = [Page::manual(), tab(TabKind::Normal, 1, 1), tab(TabKind::Quad, 20, 20)];
        for (page, folder) in [(1, false), (2, false), (2, true)] {
            let p = &pages[page];
            let r = rect(&QHD, &QHD.grid(folder, &cal), p.kind, p.items[0].pos).unwrap();
            let spot = Spot { screen: QHD, x: r[0] + r[2] / 2.0, y: r[1] + r[3] / 2.0 };
            assert_eq!(find_tab(&pages, &spot, &ring, &cal), Some((page, p.kind, folder)));
        }
        let off = Spot { screen: QHD, x: 800.0, y: 200.0 };
        assert_eq!(find_tab(&pages, &off, &ring, &cal), None);
    }

    #[test]
    fn ultrawide_is_centred() {
        let s = Screen { x: 0, y: 0, w: 5120, h: 1440 };
        assert_eq!(s.panel().x, (5120 - 3456) / 2);
    }

    #[test]
    fn rereading_a_large_item_moves_it() {
        let boots = parse_clipboard("Item Class: Boots\nRarity: Normal\nPadded Leggings\n").unwrap();
        let cell = |x, y| Pos::Cell { x, y, w: 1, h: 1 };
        let mut p = Page::manual();
        p.put(cell(3, 3), boots.clone());
        p.put(cell(4, 4), boots.clone()); // same 2x2 item, other corner
        assert_eq!(p.items.len(), 1);
        p.put(cell(6, 4), boots); // a different pair
        assert_eq!(p.items.len(), 2);
        p.remove_at(cell(6, 4));
        assert_eq!(p.items.len(), 1);
    }
}
