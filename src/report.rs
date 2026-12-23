//! Pencerede gösterilen veriler: sekmeler, eşyalar ve fiyatları.

use crate::lang::t as tr;
use crate::app::{LookedShort, Scope, State};
use crate::config::Prefs;
use crate::data;
use crate::item::{Item, Mod, Rarity};
use crate::layout::{Page, Pos, TabKind};
use crate::render::Label;

/// How far the price of an item is known.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Known {
    Priced,
    Waiting,
    NoListing,
    Failed,
    /// Looks cheap, so the site was not asked; see [`crate::app::App::price_skipped`].
    Skipped,
}

impl Known {
    pub fn text(self) -> &'static str {
        match self {
            Known::Priced => "",
            Known::Waiting => tr("bekliyor", "waiting"),
            Known::NoListing => tr("ilan yok", "no listing"),
            Known::Failed => tr("hata, yeniden denenecek", "error, will be tried again"),
            Known::Skipped => tr("bakılmadı, muhtemelen ucuz", "not looked up, probably cheap"),
        }
    }
}

/// One item of the tabs with its price.
#[derive(Clone, Debug, PartialEq)]
pub struct Entry {
    pub tab: usize,
    /// Place in the tab's list.
    pub n: usize,
    pub name: String,
    pub base: String,
    pub rarity: Rarity,
    pub group: &'static str,
    pub stack: u32,
    /// Divines for one, and for the whole stack.
    pub unit: Option<f64>,
    pub total: Option<f64>,
    pub samples: u32,
    /// Only a price list's word, see [`crate::price::Price::rough`].
    pub rough: bool,
    pub known: Known,
    /// Column and row from 1, width and height.
    pub place: Option<[u32; 4]>,
    pub ilvl: u32,
    pub corrupted: bool,
    pub mods: Vec<Mod>,
    pub icon: String,
    /// Stays the same while prices arrive.
    pub key: String,
    /// Lower case text to search in.
    pub text: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Tab {
    pub name: String,
    /// Read from the site; otherwise item by item with the key.
    pub public: bool,
    pub count: usize,
    pub kind: TabKind,
    pub folder: bool,
}

/// Everything the window shows about the tabs at one moment.
#[derive(Clone, Debug, PartialEq)]
pub struct Snapshot {
    pub ready: bool,
    pub league: String,
    pub exalted: f64,
    pub chaos: f64,
    pub account: String,
    pub loading: bool,
    pub read_at: Option<u64>,
    pub notice: Option<String>,
    pub message: Option<String>,
    pub activity: Option<String>,
    /// Items of the count that still need a search, and when it should be through.
    pub left: Option<crate::app::Left>,
    /// The kind that is counted first; "" for what may be dear.
    pub first: String,
    pub scope: Scope,
    pub current: usize,
    /// Prices are shown over the game.
    pub visible: bool,
    pub prefs: Prefs,
    pub calibrating: bool,
    pub calibrated: bool,
    pub tabs: Vec<Tab>,
    pub hidden: Vec<Tab>,
    pub items: Vec<Entry>,
    /// Newest first.
    pub recent: Vec<LookedShort>,
}

pub fn collect(s: &State) -> Snapshot {
    let rates = s.rates();
    let mut items = Vec::new();
    for (tab, page) in s.pages.iter().enumerate() {
        for (n, p) in page.items.iter().enumerate() {
            let i = &p.item;
            let (known, unit, samples, rough) = match s.label(i) {
                Label::Priced(x) => (Known::Priced, Some(x.divine), x.samples, x.rough),
                Label::NoListing => (Known::NoListing, None, 0, false),
                Label::Failed => (Known::Failed, None, 0, false),
                Label::Skipped => (Known::Skipped, None, 0, false),
                Label::Pending => (Known::Waiting, None, 0, false),
            };
            let place = match p.pos {
                Pos::Cell { x, y, w, h } => Some([x + 1, y + 1, w, h]),
                Pos::Free { .. } => None,
            };
            let mut text = format!("{}\n{}", i.label(), i.base);
            i.mods.iter().for_each(|m| text.extend(["\n", &m.text]));
            items.push(Entry {
                tab,
                n,
                name: i.label().into(),
                base: i.base.clone(),
                rarity: i.rarity,
                group: group(i),
                stack: i.stack,
                unit,
                total: unit.map(|u| u * i.stack as f64),
                samples,
                rough,
                known,
                place,
                ilvl: i.item_level,
                corrupted: i.corrupted,
                mods: i.mods.clone(),
                icon: i.icon.clone(),
                key: format!("{}|{:?}|{}", page.name, place.map_or([n as u32, 0, 0, 0], |p| p), i.label()),
                text: text.to_lowercase(),
            });
        }
    }
    let tab = |p: &Page| Tab { name: p.name.clone(), public: p.public, count: p.items.len(), kind: p.kind, folder: p.folder };
    let (message, activity) = s.news();
    Snapshot {
        ready: s.ready(),
        league: s.league.clone(),
        exalted: rates.exalted,
        chaos: rates.chaos,
        account: s.account.clone(),
        loading: s.reload,
        left: s.left,
        first: s.first.clone(),
        read_at: s.tabs_at,
        notice: s.notice.clone(),
        message: message.map(Into::into),
        activity: activity.map(Into::into),
        scope: s.scope,
        current: s.current,
        visible: s.visible,
        prefs: s.prefs.clone(),
        calibrating: s.calibrating.is_some(),
        calibrated: s.calibration != Default::default(),
        tabs: s.pages.iter().map(tab).collect(),
        hidden: s.hidden.iter().map(tab).collect(),
        items,
        recent: s.recent.iter().rev().map(|r| r.short.clone()).collect(),
    }
}

/// How a category is shown; the Turkish name is its key.
pub fn group_name(key: &str) -> &str {
    let english = match key {
        "Silah" => "Weapons",
        "Zırh" => "Armour",
        "Takı" => "Jewellery",
        "Rune ve soul core" => "Runes and soul cores",
        "Waystone ve tablet" => "Waystones and tablets",
        "Flask ve charm" => "Flasks and charms",
        "Diğer" => "Other",
        _ => return key,
    };
    tr(key, english)
}

/// Broad category for the value breakdown.
pub fn group(i: &Item) -> &'static str {
    let class = data::base(&i.base).map_or("", |b| b.class);
    match data::trade_category(class).map(|c| c.split('.').next().unwrap_or(c)) {
        Some("weapon") => return "Silah",
        Some("armour") => return "Zırh",
        Some("accessory") => return "Takı",
        Some("jewel") => return "Jewel",
        _ => {}
    }
    match class {
        "SoulCore" => "Rune ve soul core",
        "Omen" => "Omen",
        "Map" | "TowerAugmentation" => "Waystone ve tablet",
        "LifeFlask" | "ManaFlask" | "UtilityFlask" => "Flask ve charm",
        c if c.contains("Gem") => "Gem",
        c if c.contains("Currency") => "Currency",
        _ if i.rarity == Rarity::Gem || i.base.starts_with("Uncut ") => "Gem",
        _ if i.rarity == Rarity::Currency => "Currency",
        _ => "Diğer",
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::item::parse_clipboard;

    #[test]
    fn groups() {
        let g = |t: &str| group(&parse_clipboard(t).unwrap());
        assert_eq!(g("Item Class: Rings\nRarity: Normal\nIron Ring\n"), "Takı");
        assert_eq!(g("Item Class: X\nRarity: Currency\nDivine Orb\n"), "Currency");
        assert_eq!(g("Item Class: X\nRarity: Currency\nUncut Skill Gem (Level 19)\n"), "Gem");
        assert_eq!(g("Item Class: X\nRarity: Normal\nWaystone (Tier 15)\n"), "Waystone ve tablet");
        assert_eq!(g("Item Class: X\nRarity: Normal\nBilinmeyen Nesne\n"), "Diğer");
    }
}
