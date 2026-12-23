//! Tek eşyaya fiyat bakma: eşyanın özelliklerinden düzenlenebilir bir arama kurar,
//! benzer ilanları getirir.

use crate::app::unix_now;
use crate::data::{self, Stats};
use crate::filter::Verdict;
use crate::item::{self, Item, Rarity};
use crate::lang::t;
use crate::net::Net;
use crate::price::{self, Market, Price};
use crate::render::Rates;
use anyhow::Result;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::HashMap;

/// One line of the search the user can switch on or off and give bounds.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Row {
    /// Trade stat id, or "alan:grup/ad" for a filter that is not a modifier.
    pub id: String,
    pub text: String,
    /// "toplam", "ozellik", "explicit", "implicit" ...
    pub kind: String,
    pub tier: Option<String>,
    pub roll: Option<f64>,
    pub value: Option<f64>,
    pub min: Option<f64>,
    pub max: Option<f64>,
    pub on: bool,
    /// Lowest and highest roll of the modifier's tier; `None` where the item's text does not say.
    #[serde(default)]
    pub range: Option<(f64, f64)>,
    /// Other ids under which the site knows the same modifier.
    #[serde(default)]
    pub twins: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Options {
    /// Trade site sale status: "securable" (instant), "available", "online", "any".
    pub durum: String,
    /// Same base type only, rather than the whole class.
    pub taban: bool,
    /// How many of the chosen lines a listing has to match; `None` means all.
    pub en_az: Option<usize>,
    /// "" does not matter, "evet", "hayir".
    pub corrupted: String,
    /// The way of searching these came from.
    #[serde(default)]
    pub onayar: Preset,
    /// Look for this unique's name; off searches every unique of the base or kind.
    #[serde(default = "yes")]
    pub isim: bool,
    /// Trade site rarity: "unique", "rare", "magic", "normal", "nonunique"; "" is any.
    #[serde(default)]
    pub rarity: String,
    /// Currency asked for, as the trade site's price option; "" is any.
    #[serde(default)]
    pub fiyat: String,
    /// Listed within, as the trade site's option ("1day" ...); "" is any time.
    #[serde(default)]
    pub sure: String,
    #[serde(default)]
    pub sira: Sort,
    /// The other way round: dearest, oldest or lowest first.
    #[serde(default)]
    pub ters: bool,
    /// Currency to pay stackables with, one of [`PAY`]; "" is any of them.
    #[serde(default)]
    pub odeme: String,
    /// Rows, by their id, that every listing must match whatever `en_az` lets go.
    #[serde(default)]
    pub sart: Vec<String>,
}

impl Options {
    pub fn must(&self, id: &str) -> bool {
        self.sart.iter().any(|s| s == id)
    }

    pub fn toggle_must(&mut self, id: &str) {
        if self.must(id) {
            self.sart.retain(|s| s != id);
        } else {
            self.sart.push(id.into());
        }
    }
}

/// Free places for prefixes and suffixes, where the text of the item leaves no doubt.
pub fn open_affixes(item: &Item) -> Option<(u8, u8)> {
    let (p, s) = item.affixes?;
    let kind = kind_of(item).category?;
    let most = match item.rarity {
        Rarity::Magic => 1,
        Rarity::Rare if kind.starts_with("jewel") => 2,
        Rarity::Rare if ["weapon", "armour", "accessory"].iter().any(|k| kind.starts_with(k)) => 3,
        _ => return None,
    };
    // Some bases and corruptions change how many there can be.
    let odd = item.mods.iter().any(|m| m.text.to_lowercase().contains("modifier allowed") || m.text.to_lowercase().contains("modifiers allowed"));
    (item.identified && !item.corrupted && !odd && p <= most && s <= most).then(|| (most - p, most - s))
}

/// What stackables are paid with, as the trade site names them.
pub const PAY: [&str; 3] = ["exalted", "divine", "chaos"];

fn yes() -> bool {
    true
}

/// What the listings are ordered by.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub enum Sort {
    /// Cheapest first.
    #[default]
    Fiyat,
    /// Newest first.
    Yeni,
    /// Highest item level first.
    Seviye,
    /// Highest value of the row with this id first.
    Mod(String),
    /// Most in stock first; only for stackables, and always among the listings at hand.
    Stok,
    /// Least purchase first; like `Stok`.
    EnAz,
}

/// Why a search can find nothing, whatever is for sale.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Problem {
    /// The least value of the row with this number is above its greatest.
    MinOverMax(usize),
}

pub fn problem(rows: &[Row]) -> Option<Problem> {
    rows.iter().position(|r| r.on && matches!((r.min, r.max), (Some(a), Some(b)) if a > b)).map(Problem::MinOverMax)
}

/// Brings the options in line with the rows: no more modifiers can be asked for than are chosen.
pub fn tidy(rows: &[Row], o: &mut Options) {
    let chosen = chosen(rows);
    o.sart.retain(|s| rows.iter().any(|r| r.on && r.id == *s && !r.id.starts_with("alan:")));
    o.en_az = o.en_az.filter(|_| chosen > 0).map(|n| n.clamp(o.sart.len().max(1), chosen));
}

/// Rows that are modifiers and are searched for.
fn chosen(rows: &[Row]) -> usize {
    rows.iter().filter(|r| r.on && !r.id.starts_with("alan:")).count()
}

/// Whether a ready-made search asks for the same as the quick one.
pub fn same_as_quick(item: &Item, first: &[Row], p: Preset, pay: f64) -> bool {
    let ask = |p| {
        let (rows, o) = apply(item, first, p, pay);
        query(item, &rows, &o)
    };
    ask(p) == ask(Preset::Hizli)
}

/// One tier a modifier can have on the item.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Step {
    /// 1 is the best.
    pub tier: u32,
    /// Item level it takes.
    pub ilvl: u32,
    /// As in [`Row::range`].
    pub range: (f64, f64),
    /// The item's own.
    pub here: bool,
}

/// Every tier of a line's modifier, best first. Empty unless the item's own range and tier are found
/// in the game's data just as the item names them.
pub fn ladder(item: &Item, row: &Row) -> Vec<Step> {
    let (Some(own), Some(tier)) = (row.range, row.tier.as_deref()) else { return vec![] };
    let (Some(side), Some(number)) = (tier.get(..1), tier.get(1..).and_then(|n| n.parse::<u32>().ok())) else { return vec![] };
    let tables = data::tables();
    let groups: Vec<&Vec<usize>> = tables.groups.iter().filter(|(g, _)| !item.class.is_empty() && g.contains(&item.class)).map(|(_, f)| f).collect();
    let less = row.value.is_some_and(|v| v < 0.0) && row.text.to_lowercase().contains("reduced");
    let steps = |n: usize| -> Vec<Step> {
        let of = |(at, (_, ilvl, text)): (usize, &(String, u32, String))| {
            let spans = data::spread(text).1;
            let mean = |f: fn(&(f64, f64)) -> f64| spans.iter().map(f).sum::<f64>() / spans.len().max(1) as f64;
            let (a, b) = (mean(|s| s.0), mean(|s| s.1));
            let range = if less { (-b, -a) } else { (a, b) };
            let near = |a: f64, b: f64| (a - b).abs() < 0.01;
            Step { tier: at as u32 + 1, ilvl: *ilvl, range, here: at as u32 + 1 == number && near(range.0, own.0) && near(range.1, own.1) }
        };
        tables.families[n].t.iter().enumerate().map(of).collect()
    };
    let mut found: Vec<Vec<Step>> = data::rolls()
        .get(&data::template(&row.text).0)
        .into_iter()
        .flatten()
        .filter(|n| tables.families[**n].k.eq_ignore_ascii_case(side) && (groups.is_empty() || groups.iter().any(|g| g.contains(n))))
        .map(|n| steps(*n))
        .filter(|s| s.iter().any(|s| s.here))
        .collect();
    found.dedup();
    if found.len() == 1 { found.remove(0) } else { vec![] }
}

/// An old price for want of a new one.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Guess {
    pub divine: f64,
    /// Unix time; `None`: from the last count of the stash.
    pub at: Option<u64>,
}

/// The cheapest way to buy a number of pieces.
#[derive(Clone, Debug, PartialEq)]
pub struct Buy {
    /// Can be more than wanted where lots do not add up to it, and less where sellers have too few.
    pub pieces: u32,
    /// For all of them.
    pub divine: f64,
    /// Which listings, by their place in [`Check::listings`], and how many pieces of each.
    pub from: Vec<(usize, u32)>,
}

/// So much more a purchase may cost when it saves sellers to deal with.
const EASE: f64 = 1.05;

/// Pieces from each listing so that `goal` of them come from as few as possible, at most `most`, for up
/// to `limit`. `can` is the trades each can still make, `order` the places cheapest first.
fn fewest(price: &dyn Fn(usize) -> f64, lot: &dyn Fn(usize) -> u32, can: &[u32], order: &[usize], goal: u32, most: usize, limit: f64) -> Option<Vec<u32>> {
    /// Larger numbers are counted in steps, always to the safe side.
    const WIDE: u32 = 2000;
    let most = most.min(8);
    if most == 0 || goal == 0 {
        return None;
    }
    let step = goal.div_ceil(WIDE);
    let wide = goal.div_ceil(step) as usize;
    let at = |k: usize, w: usize| k * wide + w;
    let all = |n: usize| can[n].saturating_mul(lot(n));
    // All but the dearest seller give everything they have: what so many of them cost by pieces.
    let mut cost = vec![f64::INFINITY; most * wide];
    cost[0] = 0.0;
    let mut part = vec![false; order.len() * most * wide];
    let mut best: Vec<Option<(f64, usize, usize)>> = vec![None; most];
    for (i, &n) in order.iter().enumerate() {
        for k in 0..most {
            for w in 0..wide {
                let trades = (goal - w as u32 * step).div_ceil(lot(n));
                let sum = cost[at(k, w)] + price(n) * trades as f64 * lot(n) as f64;
                if trades <= can[n] && sum < best[k].map_or(f64::INFINITY, |b| b.0) {
                    best[k] = Some((sum, i, w));
                }
            }
        }
        let gives = (all(n) / step) as usize;
        if gives > 0 {
            for k in 1..most {
                for w in gives..wide {
                    // From the row before, which this seller is not in yet: `k` goes down below.
                    let k = most - k;
                    let with = cost[at(k - 1, w - gives)] + price(n) * all(n) as f64;
                    if with < cost[at(k, w)] {
                        cost[at(k, w)] = with;
                        part[i * most * wide + at(k, w)] = true;
                    }
                }
            }
        }
    }
    let (mut k, (_, last, mut w)) = best.into_iter().enumerate().find_map(|(k, b)| Some((k, b.filter(|b| b.0 <= limit)?)))?;
    let mut taken = vec![0u32; can.len()];
    for i in (0..last).rev() {
        if k > 0 && part[i * most * wide + at(k, w)] {
            let n = order[i];
            taken[n] = all(n);
            (k, w) = (k - 1, w - (all(n) / step) as usize);
        }
    }
    let n = order[last];
    taken[n] = goal.saturating_sub(taken.iter().sum()).div_ceil(lot(n)) * lot(n);
    Some(taken)
}

/// From this many times the going price on, a seller is dear.
const DEAR: f64 = 1.5;

/// A way to buy, and what to know about it.
#[derive(Clone, Debug, PartialEq)]
pub struct Plan {
    pub buy: Buy,
    /// What each seller gets, in the order of [`Buy::from`].
    pub pay: Vec<Pay>,
    /// All pieces the listings at hand hold, whatever they cost.
    pub there: u32,
    /// Those of them at about the going price.
    pub fair: u32,
    /// Pieces of this plan that cost far more than the going price, and what they cost together.
    pub dear: u32,
    pub dear_divine: f64,
    /// The cheapest listing, by its place, when the plan does without it.
    pub skipped: Option<(usize, Skip)>,
    /// The very cheapest way has so many sellers and costs so much, in divine.
    pub cheapest_sellers: usize,
    pub cheapest_divine: f64,
    /// The way with the fewest sellers that costs at most a twentieth more; the same where none is better.
    pub fewest_sellers: usize,
    pub fewest_divine: f64,
}

/// What one seller is paid for all pieces, in the currency they ask for.
#[derive(Clone, Debug, PartialEq)]
pub struct Pay {
    pub listing: usize,
    pub pieces: u32,
    pub amount: f64,
    pub currency: String,
    /// The message to the seller, for just these pieces.
    pub whisper: String,
}

/// Why nothing is bought from a listing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Skip {
    /// The seller is not online, and only those who are were asked for.
    Away,
    /// Fewer in stock than one trade takes.
    Stock,
    /// Sells at least this many, which is more than wanted.
    Least(u32),
    /// Sells only multiples of this, which come dearer for the number wanted.
    Lots(u32),
    /// Has only this many, fewer than wanted, and the rest would take more sellers or cost more.
    Short(u32, u32),
}

/// Ready-made ways to look for similar items.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Preset {
    /// What moves the price, a little lower.
    #[default]
    Hizli,
    /// Every modifier with at least the value it has.
    Birebir,
    /// What moves the price, but some of it may be missing.
    Genis,
    /// Only the base and its item level.
    Taban,
}

impl Preset {
    pub const ALL: [Preset; 4] = [Preset::Hizli, Preset::Birebir, Preset::Genis, Preset::Taban];

    pub fn name(self) -> &'static str {
        match self {
            Preset::Hizli => t("Hızlı", "Quick"),
            Preset::Birebir => t("Birebir", "Exact"),
            Preset::Genis => t("Geniş", "Broad"),
            Preset::Taban => t("Taban", "Craft base"),
        }
    }

    pub fn about(self) -> &'static str {
        match self {
            Preset::Hizli => t("Fiyatı belirleyen özellikler, değerleri biraz aşağıdan", "What makes the price, values a little lower"),
            Preset::Birebir => t("Bütün modlar, en az bu eşyadaki kadar", "Every modifier, at least as high as here"),
            Preset::Genis => t("Fiyatı belirleyenlerin üçte ikisi yeter", "Two thirds of what makes the price will do"),
            Preset::Taban => t("Modlara bakmaz: craft için aynı taban ve seviye", "Ignores modifiers: same base and level, for crafting"),
        }
    }
}

/// Kind of item a preferred preset is kept for.
pub fn family(item: &Item) -> &'static str {
    match kind_of(item).category.and_then(|c| c.split('.').next()) {
        Some("weapon") => "silah",
        Some("armour") => "zirh",
        Some("accessory") => "taki",
        Some("jewel") => "jewel",
        _ => "diger",
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct FilterNote {
    pub dosya: String,
    pub online: bool,
    pub sonuc: Verdict,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Listing {
    /// Asked for one trade: for [`Listing::lot`] pieces.
    pub amount: f64,
    pub currency: String,
    /// For one piece, in divine.
    pub divine: Option<f64>,
    /// For one piece, in `currency`.
    pub unit: f64,
    /// Pieces of one trade, the least that can be bought; 1 for anything that does not stack.
    pub lot: u32,
    /// Pieces the seller has; only known for stackables.
    pub stock: Option<u32>,
    pub seller: String,
    pub online: bool,
    /// Instant buyout, no whisper needed.
    pub instant: bool,
    /// Seconds since it was listed.
    pub age: Option<u64>,
    pub ilvl: u32,
    /// Its base type; "" for what is sold by the piece.
    pub base: String,
    pub corrupted: bool,
    pub props: Vec<(String, String)>,
    pub mods: Vec<(String, Option<String>)>,
    pub whisper: String,
    /// The same for stackables, with places for the numbers.
    ask: String,
    /// The estimate rests on it, see [`Check::counted`].
    counted: bool,
    /// What each of `mods` is ("implicit", "explicit"…); "" where that is not known.
    kinds: Vec<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Check {
    pub id: u64,
    pub at: u64,
    pub item: Item,
    pub rows: Vec<Row>,
    /// The rows as first chosen, which the presets start from.
    pub first: Vec<Row>,
    /// The site's name for a stackable: its listings come from the exchange, where only
    /// `odeme`, `durum` and `sira` matter.
    pub bulk: Option<String>,
    pub options: Options,
    /// Earlier answers for the same item: unix time and divine.
    pub past: Vec<(u64, f64)>,
    /// What the count of the stash last found for it, in divine.
    pub stash: Option<f64>,
    /// Price of the exact thing from the market snapshot (currency, uniques).
    pub market: Option<Price>,
    pub estimate: Option<Price>,
    pub listings: Vec<Listing>,
    pub total: u64,
    /// Address of this search on the trade site.
    pub link: Option<String>,
    /// Modifiers of a waystone, tablet or relic the user does not want to meet.
    pub warnings: Vec<String>,
    /// Whether the user has listed any such modifiers for this kind of item.
    pub watched: bool,
    /// What the loot filter chosen in the game does with it.
    pub filter: Option<FilterNote>,
    pub busy: bool,
    pub error: Option<String>,
    /// The search was loosened by itself to find something.
    pub loosened: bool,
    /// Results of this search whose listings were not fetched yet.
    pub rest: Vec<String>,
    /// More listings of this search are on their way.
    pub loading: bool,
    /// Asking prices in divine the estimate rests on, cheapest first.
    pub prices: Vec<f64>,
    /// The search those prices came from, whatever it was ordered by.
    asked: Value,
    /// The first search for the item, before anything was changed by hand.
    start: Value,
    /// The question on show, and when the site was asked it.
    shown: Option<Value>,
    pub seen: u64,
    /// See [`Check::unknown_mods`].
    unknown: Vec<String>,
}

fn round(v: f64) -> f64 {
    if v.abs() >= 20.0 { v.floor() } else { (v * 100.0).round() / 100.0 }
}

/// Modifiers that hardly move a price.
const JUNK: [&str; 16] = [
    "light radius", "attribute requirements", "accuracy rating", "stun threshold", "stun buildup", "thorns",
    "life regeneration per second", "life per enemy", "mana per enemy", "freeze buildup", "ailment threshold",
    "stun recovery", "armour break", "bleeding on you", "poison on you", "freeze duration on you",
];

/// How likely a rare is to be worth something, from its modifiers alone: good tiers of those that
/// matter count, and the best far more than middling ones. Only says which to price first.
pub fn promise(item: &Item) -> u32 {
    let points = |m: &crate::item::Mod| {
        let low = m.text.to_lowercase();
        let tier = m.tier.as_deref().and_then(|t| t.get(1..)?.parse::<usize>().ok())?;
        let good = !JUNK.iter().any(|j| low.contains(j));
        [9, 5, 3, 1].get(tier.checked_sub(1)?).copied().filter(|_| good)
    };
    item.mods.iter().filter_map(points).sum()
}

/// Up to this much promise a rare or magic item is not worth a search. Of 42 priced in a real stash two
/// were below it, at 0.0007 and 0.05 divine; that is too few to promise more than "probably".
const LITTLE: u32 = 6;

/// Whether an item is probably cheap, so that the count leaves it out until the player asks for it.
/// Anything that is not fully known is not.
pub fn looks_cheap(item: &Item) -> bool {
    let known = |m: &crate::item::Mod| match m.kind.as_str() {
        "implicit" | "rune" | "enchant" | "augmented" => true,
        _ => m.tier.is_some(),
    };
    let sought = |m: &crate::item::Mod| {
        let low = m.text.to_lowercase();
        // Dear at any tier, or a best tier.
        m.tier.as_deref().is_some_and(|t| t.get(1..) == Some("1")) || low.contains("to level of ") || low.contains("rarity of items")
    };
    matches!(item.rarity, Rarity::Rare | Rarity::Magic)
        && item.identified
        && !item.corrupted
        && item.mods.iter().any(|m| m.tier.is_some())
        && item.mods.iter().all(|m| known(m) && !sought(m))
        && promise(item) <= LITTLE
}

/// Whether the modifier only feeds a number the item already shows (damage, armour).
fn feeds_property(text: &str, weapon: bool, armour: bool) -> bool {
    let t = text.to_lowercase();
    let damage = (t.starts_with("adds ") && t.contains(" damage") && !t.contains("to attacks"))
        || t.ends_with("increased physical damage")
        || t.ends_with("increased attack speed");
    let defence = ["armour", "evasion rating", "energy shield"].iter().any(|d| t.contains(d))
        && (t.starts_with('+') || t.contains("% increased"))
        && !["recharge", "recovery", "per ", "faster", "gained", "elemental damage"].iter().any(|x| t.contains(x));
    (weapon && damage) || (armour && defence)
}

pub struct Kind {
    pub category: Option<&'static str>,
    pub weapon: bool,
    pub armour: bool,
}

pub fn kind_of(item: &Item) -> Kind {
    let category = data::trade_category(data::base(&item.base).map_or("", |b| b.class));
    let is = |p: &str| category.is_some_and(|c| c.starts_with(p));
    Kind { category, weapon: is("weapon"), armour: is("armour") && category != Some("armour.quiver") }
}

/// Small whole numbers that are no percentage, such as +3 to the level of skills.
fn is_level(v: f64, text: &str) -> bool {
    v.abs() <= 10.0 && v.fract() == 0.0 && !text.contains('%')
}

/// The least value to look for, `part` percent below the item's own.
fn least(r: &Row, percent: f64) -> Option<f64> {
    let v = r.value?;
    // Counts and small whole numbers (+3 to skill level) either match or they do not.
    let counted = ["rune_sockets", "gem_level", "ilvl", "quality"].iter().any(|k| r.id.ends_with(k));
    let level = !r.id.starts_with("pseudo.") && !r.id.starts_with("alan:") && is_level(v, &r.text);
    if counted || level {
        return Some(v);
    }
    let low = v - v.abs() * percent / 100.0;
    // Modifiers that only roll whole numbers are not asked for in parts of one.
    let whole = !r.id.starts_with("alan:") && v.fract() == 0.0 && r.range.is_none_or(|(a, b)| a.fract() == 0.0 && b.fract() == 0.0);
    let low = if whole && v.abs() < 20.0 { low.ceil() } else { round(low) };
    // Not below the worst roll of its tier: that would let the next tier in.
    let floor = r.range.filter(|(a, _)| r.tier.is_some() && *a <= v).map(|x| x.0);
    Some(floor.map_or(low, |f| low.max(f)))
}

/// Asks for a modifier at this tier or better, on its own: the sum it is part of is no longer asked for.
pub fn pick_tier(rows: &mut [Row], n: usize, step: &Step) {
    let Some(r) = rows.get_mut(n) else { return };
    (r.min, r.on) = (Some(step.range.0), true);
    if r.max.is_some_and(|m| m < step.range.0) {
        r.max = None;
    }
    let (res, life) = sums(std::iter::once(r.text.as_str()));
    for r in rows.iter_mut().filter(|r| r.kind == "toplam") {
        if res.is_some() && r.id.ends_with("_resistance") || life.is_some() && r.id.ends_with("_life") {
            r.on = false;
        }
    }
}

/// Sets the rows for one of the ready-made searches; `first` are the rows as they were chosen for the item.
pub fn apply(item: &Item, first: &[Row], preset: Preset, percent: f64) -> (Vec<Row>, Options) {
    let mut rows = first.to_vec();
    let modded = item.priced_by_mods();
    for r in &mut rows {
        let field = r.id.starts_with("alan:");
        let level = r.id.ends_with("/ilvl");
        r.max = None;
        r.min = least(r, if preset == Preset::Birebir { 0.0 } else { percent.clamp(0.0, 90.0) });
        match preset {
            Preset::Birebir if modded => r.on = !field && r.kind != "toplam" && !matches!(r.kind.as_str(), "rune" | "augmented"),
            // What sets one copy of a unique apart from another is how its own modifiers rolled.
            Preset::Birebir if item.rarity == Rarity::Unique => r.on = r.kind == "explicit" && r.value.is_some(),
            Preset::Taban => r.on = level,
            _ => {}
        }
    }
    let mut o = options(item, &rows);
    match preset {
        Preset::Hizli => {}
        Preset::Birebir => {
            (o.en_az, o.taban) = (None, true);
            if item.corrupted {
                o.corrupted = "evet".into();
            }
        }
        Preset::Genis => {
            // Two thirds, and in any case fewer than the quick search wants.
            let (chosen, quick) = (chosen(&rows), o.en_az.unwrap_or(chosen(&rows)));
            o.en_az = (quick > 1).then(|| (chosen * 2).div_ceil(3).min(quick - 1));
        }
        Preset::Taban => {
            (o.en_az, o.taban) = (None, true);
            // A unique is no base to craft on, but others of its base are.
            o.isim = false;
            if let Some(kind) = kind_of(item).category {
                // A finished rare is no base either. Jewels only come with modifiers.
                o.rarity = if kind.starts_with("jewel") { "nonunique" } else { "normal" }.into();
            }
        }
    }
    o.onayar = preset;
    (rows, o)
}

/// The site's id for the number of free places for prefixes or suffixes.
pub fn free_places(kind: &str) -> String {
    format!("pseudo.pseudo_number_of_empty_{kind}_mods")
}

/// Kind of a line the player added; only these can be removed again.
pub const ADDED: &str = "eklenen";

/// Adds a line the player asks for to the search, or puts it back in. It is one more that has to be
/// there, not one of those that may be missing.
pub fn add(rows: &mut Vec<Row>, o: &mut Options, row: Row) {
    let id = row.id.clone();
    let before = chosen(rows);
    match rows.iter_mut().find(|r| r.id == id) {
        Some(r) => (r.on, r.min) = (true, r.min.or(row.min)),
        None => rows.push(row),
    }
    if let Some(n) = o.en_az.filter(|_| chosen(rows) > before) {
        o.en_az = Some(n + 1);
        if n < before && !o.must(&id) {
            o.toggle_must(&id);
        }
    }
    // A normal item has no modifiers, so nothing would be found.
    if o.rarity == "normal" {
        o.rarity = "nonunique".into();
    }
}

/// Takes a line out again; the others stay as they were asked for.
pub fn remove(rows: &mut Vec<Row>, o: &mut Options, n: usize) {
    let r = rows.remove(n);
    if r.on && o.must(&r.id) {
        o.toggle_must(&r.id);
        o.en_az = o.en_az.map(|n| n.saturating_sub(1).max(1));
    }
}

/// Carries the lines the player added over to a ready-made search.
pub fn keep_added(old: &[Row], rows: &mut Vec<Row>, o: &mut Options) {
    for r in old.iter().filter(|r| r.kind == ADDED) {
        if r.on { add(rows, o, r.clone()) } else { rows.push(r.clone()) }
    }
}

/// A search for a base to craft on that finds too little, widened to magic and rare ones of it.
pub fn wider_base(o: &Options) -> Option<Options> {
    (o.onayar == Preset::Taban && o.rarity == "normal").then(|| Options { rarity: "nonunique".into(), ..o.clone() })
}

fn field(group: &str, name: &str, text: &str, value: f64, on: bool) -> Row {
    Row {
        id: format!("alan:{group}/{name}"),
        text: text.into(),
        kind: "ozellik".into(),
        tier: None,
        roll: None,
        value: Some(round(value)),
        min: Some(round(value * 0.9)),
        max: None,
        on,
        range: None,
        twins: vec![],
    }
}

pub fn rows(item: &Item, stats: &Stats) -> Vec<Row> {
    let k = kind_of(item);
    let modded = item.priced_by_mods();
    // What a map gives is what it is bought for; its modifiers are the price of that.
    let map = item.base.contains("Waystone");
    let mut out = Vec::new();
    let quality = quality(item);

    if k.weapon {
        if let Some([phys, ele, chaos]) = item.dps() {
            let phys = phys * quality;
            let all = phys + ele + chaos;
            let main = modded && all > 0.0;
            out.push(field("equipment_filters", "dps", t("Toplam DPS", "Total DPS"), all, main && phys > 0.25 * all && ele + chaos > 0.25 * all));
            if phys > 0.0 {
                out.push(field("equipment_filters", "pdps", t("Fiziksel DPS", "Physical DPS"), phys, main && ele + chaos <= 0.25 * all));
            }
            if ele > 0.0 {
                out.push(field("equipment_filters", "edps", "Elemental DPS", ele, main && phys <= 0.25 * all));
            }
        }
        for (name, key, text) in [("Critical Hit Chance", "crit", t("Kritik şansı", "Critical chance")), ("Attacks per Second", "aps", t("Saniyede saldırı", "Attacks per second"))] {
            if let Some(v) = item.number(name) {
                out.push(field("equipment_filters", key, text, v, false));
            }
        }
    }
    if k.armour {
        let defences = [("Energy Shield", "es", "Energy Shield"), ("Evasion Rating", "ev", "Evasion"), ("Armour", "ar", "Armour"), ("Runic Ward", "ward", "Runic Ward")];
        let has: Vec<_> = defences.iter().filter_map(|(n, f, t)| Some((item.number(n)?, *f, *t))).collect();
        for (v, f, t) in has {
            out.push(field("equipment_filters", f, t, v * quality, modded));
        }
        if let Some(v) = item.number("Block chance") {
            out.push(field("equipment_filters", "block", t("Block şansı", "Block chance"), v, false));
        }
    }
    if let Some(v) = item.number("Spirit") {
        out.push(field("equipment_filters", "spirit", "Spirit", v, modded));
    }
    // There to be filled in, even where the item has none.
    if k.weapon || k.armour || sockets(item) > 0.0 {
        let v = sockets(item);
        out.push(Row { min: Some(v), ..field("equipment_filters", "rune_sockets", t("Rune yuvası", "Rune sockets"), v, false) });
    }
    if k.weapon || k.armour {
        let v = item.number("Quality").unwrap_or(0.0);
        out.push(Row { min: Some(v), ..field("type_filters", "quality", t("Kalite", "Quality"), v, false) });
    }
    for (name, key, text) in [
        ("Item Rarity", "map_iir", "Item Rarity"),
        ("Pack Size", "map_packsize", "Pack Size"),
        ("Monster Rarity", "map_rare_monsters", "Monster Rarity"),
        ("Waystone Drop Chance", "map_bonus", "Waystone Drop Chance"),
    ] {
        if let Some(v) = item.number(name) {
            out.push(field("map_filters", key, text, v, map && modded && v > 0.0 && key != "map_rare_monsters"));
        }
    }
    if let Some(l) = item.gem_level.filter(|_| item.rarity == Rarity::Gem) {
        out.push(Row { min: Some(l as f64), ..field("misc_filters", "gem_level", t("Gem seviyesi", "Gem level"), l as f64, true) });
    }
    if item.item_level > 0 && k.category.is_some() {
        let v = item.item_level as f64;
        out.push(Row { min: Some(v), ..field("type_filters", "ilvl", t("Eşya seviyesi", "Item level"), v, item.rarity == Rarity::Normal && v >= 75.0) });
    }

    // Sums the way players compare gear: one line for all resistances, one for life.
    let (res, life) = sums(item.mods.iter().filter(|m| m.kind != "rune").map(|m| m.text.as_str()));
    let (has_res, has_life) = (res.is_some(), life.is_some());
    let (res, life) = (res.unwrap_or(0.0), life.unwrap_or(0.0));
    let sum = |id: &str, text: &str, v: f64| Row {
        id: format!("pseudo.{id}"),
        text: text.into(),
        kind: "toplam".into(),
        tier: None,
        roll: None,
        value: Some(v),
        min: Some(round(v * 0.9)),
        max: None,
        on: item.rarity == Rarity::Rare,
        range: None,
        twins: vec![],
    };
    if modded && res > 0.0 {
        out.push(sum("pseudo_total_elemental_resistance", t("Toplam elemental resistance", "Total elemental resistance"), res));
    }
    if modded && life > 0.0 {
        out.push(sum("pseudo_total_life", t("Toplam maximum life", "Total maximum life"), life));
    }

    for m in &item.mods {
        let Some(f) = stats.resolve(m, k.weapon || k.armour) else { continue };
        if out.iter().any(|r| r.id == f.id) {
            continue;
        }
        let low = m.text.to_lowercase();
        let summed = (has_res && low.contains("resistance") && !low.contains("chaos") && !low.contains("maximum") && !low.contains("minion") && !low.contains("penetrat"))
            || (has_life && data::template(&low).0 == "# to maximum life");
        let weak_tier = m.tier.as_deref().and_then(|t| t[1..].parse::<u32>().ok()).is_some_and(|t| t > 5);
        let on = modded
            && !map
            && !matches!(m.kind.as_str(), "rune" | "implicit" | "enchant" | "augmented")
            && !(summed && item.rarity == Rarity::Rare)
            && !feeds_property(&m.text, k.weapon && item.dps().is_some(), k.armour)
            && !JUNK.iter().any(|j| low.contains(j))
            && !weak_tier;
        let twins = stats.twins(&f.id);
        let mut r = Row {
            id: f.id,
            text: m.text.clone(),
            kind: m.kind.clone(),
            tier: m.tier.clone(),
            roll: m.roll,
            value: f.value,
            min: None,
            max: None,
            on,
            // "reduced" is searched as less than nothing of "increased".
            range: m.range.map(|(a, b)| if f.value.is_some_and(|v| (a > 0.0 && v < 0.0) || (b < 0.0 && v > 0.0)) { (-b, -a) } else { (a, b) }),
            twins,
        };
        r.min = least(&r, 10.0);
        out.push(r);
    }
    if modded && !map && !out.iter().any(|r| r.on) {
        // Nothing stood out: the item's own modifiers are all there is to go by.
        for r in out.iter_mut().filter(|r| r.kind == "explicit" || r.kind == "ozellik" && !["ilvl", "quality", "rune_sockets"].iter().any(|k| r.id.ends_with(k))) {
            r.on = true;
        }
    }
    out
}

/// Modifiers the site's list has no name for. Only the advanced text tells them from other lines.
fn unknown(item: &Item, stats: &Stats) -> Vec<String> {
    let k = kind_of(item);
    let plain = |m: &&crate::item::Mod| !matches!(m.kind.as_str(), "rune" | "augmented") && !m.text.is_empty() && !m.text.starts_with('(');
    item.mods.iter().filter(|_| item.affixes.is_some()).filter(plain).filter(|m| stats.resolve(m, k.weapon || k.armour).is_none()).map(|m| m.text.clone()).collect()
}

pub fn options(item: &Item, rows: &[Row]) -> Options {
    let chosen = chosen(rows);
    let equipment = kind_of(item).category.is_some();
    Options {
        durum: "securable".into(),
        taban: !item.priced_by_mods() || !equipment || !rows.iter().any(|r| r.on),
        en_az: (item.priced_by_mods() && chosen > 4).then(|| chosen - 1),
        corrupted: if item.corrupted { "" } else if equipment { "hayir" } else { "" }.into(),
        onayar: Preset::Hizli,
        isim: true,
        rarity: default_rarity(item).into(),
        fiyat: String::new(),
        sure: String::new(),
        sira: Sort::Fiyat,
        ters: false,
        odeme: String::new(),
        sart: vec![],
    }
}

fn default_rarity(item: &Item) -> &'static str {
    match item.rarity {
        Rarity::Unique => "unique",
        Rarity::Rare => "rare",
        Rarity::Magic => "magic",
        Rarity::Normal => "normal",
        _ => "",
    }
}

pub fn query(item: &Item, rows: &[Row], o: &Options) -> Value {
    let mut groups: [(&str, Value); 4] =
        [("type_filters", json!({})), ("equipment_filters", json!({})), ("map_filters", json!({})), ("misc_filters", json!({}))];
    let mut stats = Vec::new();
    let bounds = |r: &Row| {
        let mut b = json!({});
        for (k, v) in [("min", r.min), ("max", r.max)] {
            if let Some(v) = v {
                b[k] = json!(v);
            }
        }
        b
    };
    for r in rows.iter().filter(|r| r.on) {
        match r.id.strip_prefix("alan:").and_then(|p| p.split_once('/')) {
            Some((group, name)) => {
                if let Some((_, g)) = groups.iter_mut().find(|(n, _)| *n == group) {
                    g[name] = bounds(r);
                }
            }
            None => {
                let mut f = json!({ "id": r.id });
                if r.value.is_some() || r.min.is_some() || r.max.is_some() {
                    f["value"] = bounds(r);
                }
                stats.push((o.must(&r.id), crate::search::with_twins(f, &r.twins)));
            }
        }
    }
    let mut q = json!({ "status": { "option": o.durum }, "stats": [{ "type": "and", "filters": [] }] });
    if !stats.is_empty() {
        // Those that must be there stand apart, and count towards the number asked for.
        let few = o.en_az.filter(|n| *n < stats.len());
        let (must, may): (Vec<_>, Vec<_>) = stats.into_iter().partition(|s| few.is_none() || s.0);
        let left = few.map_or(0, |n| n.max(1).saturating_sub(must.len()));
        let (one, several): (Vec<_>, Vec<_>) = must.into_iter().map(|s| s.1).partition(|f| f.len() == 1);
        let mut all = vec![];
        if !one.is_empty() || !several.is_empty() {
            all.push(json!({ "type": "and", "filters": one.concat() }));
        }
        all.extend(several.into_iter().map(|f| json!({ "type": "count", "value": { "min": 1 }, "filters": f })));
        if left > 0 {
            // An item with one modifier under two ids would count twice; none is known.
            all.push(json!({ "type": "count", "value": { "min": left }, "filters": may.into_iter().map(|s| s.1).collect::<Vec<_>>().concat() }));
        }
        q["stats"] = json!(all);
    }
    if !o.rarity.is_empty() {
        groups[0].1["rarity"] = json!({ "option": o.rarity });
    }
    if named(item, o) {
        q["name"] = json!(item.name);
        if o.taban {
            q["type"] = json!(item.base);
        }
    } else {
        match kind_of(item).category.filter(|_| !o.taban) {
            Some(c) => groups[0].1["category"] = json!({ "option": c }),
            // Without a kind the site knows, the base is all there is to go by.
            None => q["type"] = json!(item.base),
        }
    }
    if !item.identified {
        groups[3].1["identified"] = json!({ "option": "false" });
    }
    match o.corrupted.as_str() {
        "evet" => groups[3].1["corrupted"] = json!({ "option": "true" }),
        "hayir" => groups[3].1["corrupted"] = json!({ "option": "false" }),
        _ => {}
    }
    let mut filters = json!({ "trade_filters": { "filters": { "collapse": { "option": "true" } } } });
    for (name, v) in [("price", &o.fiyat), ("indexed", &o.sure)] {
        if !v.is_empty() {
            filters["trade_filters"]["filters"][name] = json!({ "option": v });
        }
    }
    for (name, g) in groups {
        if g.as_object().is_some_and(|o| !o.is_empty()) {
            filters[name] = json!({ "filters": g });
        }
    }
    q["filters"] = filters;
    let sort = match site_order(rows, o) {
        Some(key) => json!({ key: if o.ters { "asc" } else { "desc" } }),
        None if o.sira == Sort::Fiyat && o.ters => json!({ "price": "desc" }),
        None => cheapest(),
    };
    json!({ "query": q, "sort": sort })
}

/// The site's word for cheapest first.
fn cheapest() -> Value {
    json!({ "price": "asc" })
}

/// The site's name for the wanted order; `None` for the price, and for lines it is not known to order
/// by: those come cheapest first and are put in order here.
fn site_order(rows: &[Row], o: &Options) -> Option<String> {
    match &o.sira {
        Sort::Fiyat | Sort::Stok | Sort::EnAz => None,
        Sort::Yeni => Some("indexed".into()),
        Sort::Seviye => Some("ilvl".into()),
        Sort::Mod(id) => {
            rows.iter().find(|r| r.on && r.id == *id)?;
            match id.strip_prefix("alan:").and_then(|p| p.split_once('/')) {
                Some((_, "rune_sockets" | "quality")) => None,
                Some(("equipment_filters" | "type_filters", name)) => Some(name.into()),
                Some(_) => None,
                None => (!id.starts_with("pseudo.")).then(|| format!("stat.{id}")),
            }
        }
    }
}

/// Whether the search asks for this very unique.
fn named(item: &Item, o: &Options) -> bool {
    o.isim && item.rarity == Rarity::Unique && !item.name.is_empty() && matches!(o.rarity.as_str(), "unique" | "")
}

/// Sums of elemental resistance and maximum life; `None` when no line gives any.
fn sums<'a>(mods: impl Iterator<Item = &'a str>) -> (Option<f64>, Option<f64>) {
    let (mut res, mut life) = (None, None);
    let add = |to: &mut Option<f64>, v: f64| *to = Some(to.unwrap_or(0.0) + v);
    for m in mods {
        let (t, v) = data::template(m);
        let v = v.first().copied().unwrap_or(0.0);
        match t.as_str() {
            "#% to fire resistance" | "#% to cold resistance" | "#% to lightning resistance" => add(&mut res, v),
            "#% to all elemental resistances" => add(&mut res, 3.0 * v),
            "# to maximum life" => add(&mut life, v),
            _ if t.starts_with("#% to fire and ") || t.starts_with("#% to cold and ") || t.starts_with("#% to lightning and ") => {
                add(&mut res, v * ["fire", "cold", "lightning"].iter().filter(|e| t.contains(*e)).count() as f64);
            }
            _ => {}
        }
    }
    (res, life)
}

/// Rune sockets, filled or not.
fn sockets(item: &Item) -> f64 {
    item.prop("Sockets").map_or(0, |s| s.split_whitespace().filter(|p| *p == "S").count()) as f64
}

/// How the site sees the numbers of equipment: as if it had 20% quality.
fn quality(item: &Item) -> f64 {
    1.2 / (1.0 + item.number("Quality").unwrap_or(0.0).min(20.0) / 100.0)
}

/// "2026-12-21T18:35:36Z" as unix time.
fn parse_time(s: &str) -> Option<u64> {
    let n = |a: usize, b: usize| s.get(a..b)?.parse::<i64>().ok();
    let secs = crate::log::days(n(0, 4)?, n(5, 7)?, n(8, 10)?) * 86400 + n(11, 13)? * 3600 + n(14, 16)? * 60 + n(17, 19)?;
    u64::try_from(secs).ok()
}

pub fn listing(l: &Value, market: &Market) -> Option<Listing> {
    let (x, p) = (&l["listing"], &l["listing"]["price"]);
    let (amount, currency) = (p["amount"].as_f64()?, p["currency"].as_str()?);
    let mut it = item::parse_api(&l["item"]);
    if let Some(s) = l["item"]["sockets"].as_array().filter(|s| !s.is_empty() && it.prop("Sockets").is_none()) {
        it.props.push(("Sockets".into(), vec!["S"; s.len()].join(" ")));
    }
    Some(Listing {
        amount,
        unit: amount,
        lot: 1,
        stock: None,
        currency: currency.into(),
        divine: market.to_divine(amount, currency),
        seller: x["account"]["name"].as_str().unwrap_or("").into(),
        online: x["account"]["online"].is_object(),
        instant: x["method"] == "psapi" && x["fee"].is_number(),
        age: x["indexed"].as_str().and_then(parse_time).map(|t| unix_now().saturating_sub(t)),
        ilvl: it.item_level,
        base: it.base,
        corrupted: it.corrupted,
        props: it.props,
        kinds: it.mods.iter().map(|m| m.kind.clone()).collect(),
        mods: it.mods.into_iter().map(|m| (m.text, m.tier)).collect(),
        whisper: x["whisper"].as_str().unwrap_or("").into(),
        ask: String::new(),
        counted: false,
    })
}

/// The site's own names for what its exchange trades, by the name the game shows.
#[derive(Default)]
pub struct Bulk(HashMap<String, String>);

impl Bulk {
    /// From the site's "static" data.
    pub fn from_json(v: &Value) -> Bulk {
        let mut ids: HashMap<String, String> = HashMap::new();
        for e in v["result"].as_array().into_iter().flatten().flat_map(|g| g["entries"].as_array().into_iter().flatten()) {
            // "sep" is a heading within a group.
            if let (Some(id), Some(name)) = (e["id"].as_str().filter(|i| *i != "sep"), e["text"].as_str().filter(|n| !n.is_empty())) {
                ids.entry(name.to_lowercase()).or_insert_with(|| id.into());
            }
        }
        Bulk(ids)
    }

    pub fn id(&self, item: &Item) -> Option<String> {
        let plain = match item.rarity {
            Rarity::Currency => true,
            // A waystone with modifiers is not one of many equal ones.
            Rarity::Normal => item.mods.is_empty() && !item.corrupted,
            _ => false,
        };
        self.0.get(&item.base.to_lowercase()).filter(|_| plain).cloned()
    }
}

/// The question to the exchange. Several currencies can be paid with in one request.
fn bulk_query(want: &str, o: &Options) -> Value {
    let have: Vec<&str> = PAY.into_iter().filter(|p| *p != want && (o.odeme.is_empty() || o.odeme == want || o.odeme == *p)).collect();
    let status = if o.durum == "any" { "any" } else { "online" };
    json!({ "engine": "new", "query": { "status": { "option": status }, "have": have, "want": [want] }, "sort": { "have": "asc" } })
}

/// Where the numbers go in the whisper for a stackable.
const GET: &str = "{get}";
const PAID: &str = "{pay}";

fn fill(ask: &str, get: f64, pay: f64) -> String {
    ask.replace(GET, &get.to_string()).replace(PAID, &((pay * 100.0).round() / 100.0).to_string())
}

impl Listing {
    /// The whisper for so many pieces, with what they cost; for anything but stackables it is always the same.
    pub fn whisper_for(&self, pieces: u32) -> String {
        if self.ask.is_empty() {
            return self.whisper.clone();
        }
        fill(&self.ask, pieces as f64, self.amount * pieces as f64 / self.lot.max(1) as f64)
    }
}

/// The offers of one listing of the exchange.
fn offers(l: &Value, market: &Market) -> Vec<Listing> {
    let x = &l["listing"];
    let one = |o: &Value| {
        let (pay, get) = (&o["exchange"], &o["item"]);
        let (amount, currency, lot) = (pay["amount"].as_f64()?, pay["currency"].as_str()?, get["amount"].as_f64()?);
        if !(amount > 0.0 && lot >= 1.0) {
            return None;
        }
        // "{0}" and "{1}" stand for what is bought and paid, each with a "{0}" for its number.
        let part = |v: &Value, to: &str| v["whisper"].as_str().unwrap_or("").replace("{0}", to);
        let ask = x["whisper"].as_str().unwrap_or("").replace("{0}", &part(get, GET)).replace("{1}", &part(pay, PAID));
        Some(Listing {
            amount,
            currency: currency.into(),
            divine: market.to_divine(amount / lot, currency),
            unit: amount / lot,
            lot: lot as u32,
            stock: get["stock"].as_u64().map(|v| v.min(u32::MAX as u64) as u32),
            seller: x["account"]["name"].as_str().unwrap_or("").into(),
            online: x["account"]["online"].is_object(),
            instant: false,
            age: x["indexed"].as_str().and_then(parse_time).map(|t| unix_now().saturating_sub(t)),
            ilvl: 0,
            base: String::new(),
            corrupted: false,
            props: vec![],
            mods: vec![],
            kinds: vec![],
            whisper: fill(&ask, lot, amount),
            ask,
            counted: false,
        })
    };
    x["offers"].as_array().into_iter().flatten().filter_map(one).collect()
}

/// Offers the estimate may rest on, by their place in a list sorted cheapest first: one for each
/// seller, and none from a stock too small to be more than bait beside what others have.
fn fair(list: &[Listing]) -> Vec<usize> {
    let mut sellers = std::collections::HashSet::new();
    let real: Vec<(usize, &Listing)> = list
        .iter()
        .enumerate()
        .filter(|(_, l)| l.divine.is_some())
        .filter(|(_, l)| l.stock.is_none_or(|s| s >= l.lot) && (l.seller.is_empty() || sellers.insert(l.seller.as_str())))
        .collect();
    let mut stocks: Vec<u32> = real.iter().take(20).filter_map(|(_, l)| l.stock).collect();
    stocks.sort_unstable();
    let usual = stocks.get(stocks.len() / 2).copied().unwrap_or(0);
    real.iter().filter(|(_, l)| l.stock.is_none_or(|s| s as u64 * 5 >= usual as u64)).map(|(n, _)| *n).take(10).collect()
}

/// Answers of the last minutes, so that going back to a filter costs no request.
#[derive(Default)]
pub struct Memory(Vec<(bool, Check)>);

impl Memory {
    const KEPT: u64 = 120;

    /// Fills the check from an earlier answer to the same question. What is on show already needs none;
    /// whether the player wants it `fresh` only the button knows.
    pub fn recall(&mut self, c: &mut Check, first: bool, fresh: bool, now: u64) -> bool {
        self.0.retain(|(_, k)| now.saturating_sub(k.seen) < Self::KEPT);
        let question = Some(c.question());
        if fresh {
            return false;
        }
        // After a search loosened itself the listings answer another question than the one asked.
        if c.shown == question && !c.loosened {
            c.error = None;
            return true;
        }
        // A loosened answer changed its filters, which belong to that very item.
        let fits = |(f, k): &&(bool, Check)| k.shown == question && if k.loosened { first && k.item == c.item } else { *f || !first };
        let Some((_, k)) = self.0.iter().rev().find(fits).cloned() else { return false };
        if k.loosened {
            (c.rows, c.options) = (k.rows, k.options);
        }
        if first {
            c.start = k.asked.clone();
        }
        (c.listings, c.rest, c.total, c.link, c.loosened) = (k.listings, k.rest, k.total, k.link, k.loosened);
        (c.estimate, c.prices, c.asked, c.shown, c.seen) = (k.estimate, k.prices, k.asked, k.shown, k.seen);
        (c.error, c.loading) = (None, false);
        true
    }

    pub fn keep(&mut self, c: &Check, first: bool) {
        if c.shown.is_some() {
            self.0.retain(|(_, k)| k.shown != c.shown);
            let excess = (self.0.len() + 1).saturating_sub(12);
            self.0.drain(..excess);
            self.0.push((first, c.clone()));
        }
    }

    #[cfg(test)]
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// Takes over the listings fetched later.
    pub fn grow(&mut self, c: &Check) {
        if let Some((_, k)) = self.0.iter_mut().find(|(_, k)| k.link == c.link) {
            (k.listings, k.rest) = (c.listings.clone(), c.rest.clone());
        }
    }
}

/// The listings that are not the user's own.
fn theirs(got: &[Value], own: &str, market: &Market) -> Vec<Listing> {
    got.iter().filter(|l| own.is_empty() || l["listing"]["account"]["name"] != own).filter_map(|l| listing(l, market)).collect()
}

impl Listing {
    /// Whether the line with this number belongs to the base, as an implicit does.
    pub fn implicit(&self, n: usize) -> bool {
        self.kinds.get(n).is_some_and(|k| k == "implicit")
    }

    /// What this listing has for a line of the search, to show next to its price.
    /// `None` when it does not have it or the text leaves it open.
    pub fn value_of(&self, row: &Row) -> Option<f64> {
        if let Some((_, name)) = row.id.strip_prefix("alan:").and_then(|p| p.split_once('/')) {
            return self.field(name);
        }
        if row.id.starts_with("pseudo.") {
            let (res, life) = sums(self.mods.iter().map(|m| m.0.as_str()));
            return match row.id.trim_start_matches("pseudo.") {
                "pseudo_total_elemental_resistance" => res,
                "pseudo_total_life" => life,
                _ => None,
            };
        }
        let mean = |v: &[f64]| (!v.is_empty()).then(|| v.iter().sum::<f64>() / v.len() as f64);
        let (own, shown) = data::template(&row.text);
        let own = own.trim_end_matches(" (local)").to_string();
        // The site counts "19% reduced" as -19 where it knows the line as "increased".
        let sign = match (row.value, mean(&shown)) {
            (Some(a), Some(b)) if a * b < 0.0 => -1.0,
            _ => 1.0,
        };
        let turned = if own.contains("reduced") { own.replace("reduced", "increased") } else { own.replace("increased", "reduced") };
        // An implicit, an enchantment and a rune are searched for apart from all others.
        let apart = |k: &str| if matches!(k, "implicit" | "enchant" | "rune") { k.to_string() } else { String::new() };
        let found: Vec<(f64, Option<String>)> = self
            .mods
            .iter()
            .enumerate()
            .filter_map(|(n, m)| {
                let (t, v) = data::template(&m.0);
                let side = if t == own { sign } else if t == turned { -sign } else { return None };
                Some((mean(&v)? * side, self.kinds.get(n).filter(|k| !k.is_empty()).map(|k| apart(k))))
            })
            .collect();
        let kind = apart(if row.kind == "augmented" { "rune" } else { &row.kind });
        let mut of = found.iter().filter(|f| f.1.as_ref().is_none_or(|k| *k == kind)).map(|f| f.0);
        // The same line twice and nothing to tell them apart: which one was meant is not known.
        of.next().filter(|_| of.next().is_none())
    }

    /// A filter of the site that is not a modifier, measured the way `rows` does.
    fn field(&self, name: &str) -> Option<f64> {
        let i = Item { name: String::new(), base: String::new(), rarity: Rarity::Rare, stack: 1, item_level: self.ilvl, gem_level: None, identified: true, corrupted: self.corrupted, mods: vec![], props: self.props.clone(), class: String::new(), icon: String::new(), affixes: None };
        let q = quality(&i);
        let hurts = |pick: fn([f64; 3], f64) -> f64| i.dps().map(|d| pick(d, q)).filter(|v| *v > 0.0);
        let v = match name {
            "ilvl" => (self.ilvl > 0).then_some(self.ilvl as f64),
            "es" => i.number("Energy Shield").map(|v| v * q),
            "ev" => i.number("Evasion Rating").map(|v| v * q),
            "ar" => i.number("Armour").map(|v| v * q),
            "ward" => i.number("Runic Ward").map(|v| v * q),
            "block" => i.number("Block chance").or(i.number("Block Chance")),
            "spirit" => i.number("Spirit"),
            "crit" => i.number("Critical Hit Chance"),
            "aps" => i.number("Attacks per Second"),
            "dps" => hurts(|[p, e, c], q| p * q + e + c),
            "pdps" => hurts(|[p, _, _], q| p * q),
            "edps" => hurts(|[_, e, _], _| e),
            "map_iir" => i.number("Item Rarity"),
            "map_packsize" => i.number("Pack Size"),
            "map_rare_monsters" => i.number("Monster Rarity"),
            "map_bonus" => i.number("Waystone Drop Chance"),
            "gem_level" => i.number("Level"),
            // Not mentioned means none, as long as anything is known of the item.
            "quality" => i.number("Quality").or((!i.props.is_empty()).then_some(0.0)),
            "rune_sockets" => (!i.props.is_empty()).then(|| sockets(&i)),
            _ => None,
        };
        v.map(round)
    }
}

impl Check {
    pub fn new(id: u64, item: Item, stats: &Stats, market: &Market, preset: Preset, percent: f64) -> Check {
        let first = rows(&item, stats);
        let (rows, options) = apply(&item, &first, preset, percent);
        let market = market.instant(&item, crate::config::Source::Karma);
        Check {
            id,
            at: unix_now(),
            unknown: unknown(&item, stats),
            item,
            rows,
            first,
            bulk: None,
            options,
            past: vec![],
            stash: None,
            market,
            estimate: None,
            listings: vec![],
            total: 0,
            link: None,
            warnings: vec![],
            watched: false,
            filter: None,
            busy: true,
            error: None,
            loosened: false,
            rest: vec![],
            loading: false,
            prices: vec![],
            asked: Value::Null,
            start: Value::Null,
            shown: None,
            seen: 0,
        }
    }

    /// Starts with the player's own choice of sale status, age and currency instead of ours.
    pub fn sold(mut self, p: &crate::config::Prefs) -> Check {
        let o = &mut self.options;
        if !p.fiyat_durum.is_empty() {
            o.durum = p.fiyat_durum.clone();
        }
        (o.sure, o.fiyat) = (p.fiyat_sure.clone(), p.fiyat_para.clone());
        // The exchange only knows a few currencies to pay with.
        o.odeme = if PAY.contains(&p.fiyat_para.as_str()) { p.fiyat_para.clone() } else { String::new() };
        self
    }

    /// A finished check with made-up listings. The lines to search for come from the item's text as in a
    /// real one; "satirlar" of older scene files is not looked at. "aranmadi": not searched yet;
    /// "eski": the price is from an earlier search; "kalan": how many more listings there are.
    #[cfg(any(debug_assertions, test))]
    pub fn scene(item: Item, v: &Value) -> Check {
        let own = |m: &item::Mod| json!({ "id": format!("{}.{}", m.kind, data::template(&m.text).0), "text": data::template(&m.text).0 });
        let stats = Stats::from_json(&json!({ "result": [{ "entries": item.mods.iter().map(own).collect::<Vec<_>>() }] }));
        Check::scene_with(item, v, &stats)
    }

    /// Like [`Check::scene`], with the site's own names for the modifiers.
    #[cfg(any(debug_assertions, test))]
    pub fn scene_with(item: Item, v: &Value, stats: &Stats) -> Check {
        let first = rows(&item, stats);
        let (rows, options) = apply(&item, &first, Preset::default(), 10.0);
        let text = |v: &Value| v.as_str().unwrap_or("").to_string();
        let listing = |l: &Value| Listing {
            amount: l["amount"].as_f64().unwrap_or(1.0),
            unit: l["amount"].as_f64().unwrap_or(1.0) / l["lot"].as_f64().unwrap_or(1.0),
            lot: l["lot"].as_u64().unwrap_or(1) as u32,
            stock: l["stock"].as_u64().map(|v| v as u32),
            currency: text(&l["currency"]),
            divine: l["divine"].as_f64(),
            seller: text(&l["seller"]),
            online: l["online"].as_bool().unwrap_or(true),
            instant: l["instant"].as_bool().unwrap_or(false),
            age: l["age"].as_u64(),
            ilvl: l["ilvl"].as_u64().unwrap_or(0) as u32,
            base: text(&l["taban"]),
            corrupted: false,
            props: serde_json::from_value(l["props"].clone()).unwrap_or_default(),
            // Text, tier and, where it matters, the kind.
            mods: l["mods"].as_array().into_iter().flatten().map(|m| (text(&m[0]), m[1].as_str().map(Into::into))).collect(),
            kinds: l["mods"].as_array().into_iter().flatten().map(|m| text(&m[2])).collect(),
            whisper: text(&l["whisper"]),
            ask: text(&l["ask"]),
            counted: false,
        };
        let listings: Vec<Listing> = v["ilanlar"].as_array().into_iter().flatten().map(listing).collect();
        let total = v["toplam"].as_u64().unwrap_or(0);
        let bulk = v["takas"].as_str().map(str::to_string);
        // The site gives at most a hundred, and the exchange all at once.
        let more = v["kalan"].as_u64().unwrap_or(total.min(100).saturating_sub(listings.len() as u64));
        let more = if bulk.is_some() || listings.is_empty() { 0 } else { more };
        let searched = !v["aranmadi"].as_bool().unwrap_or(false);
        let mut c = Check {
            id: 1,
            at: unix_now(),
            unknown: unknown(&item, stats),
            options,
            first,
            rows,
            past: serde_json::from_value(v["gecmis"].clone()).unwrap_or_default(),
            stash: v["stash"].as_f64(),
            market: v["piyasa"].as_f64().map(|divine| Price { divine, samples: 99, rough: false }),
            estimate: v["tahmin"].as_f64().map(|divine| Price { divine, samples: 8, rough: false }),
            prices: listings.iter().filter_map(|l| l.divine).take(10).collect(),
            listings,
            total,
            link: searched.then(|| "https://www.pathofexile.com/trade2/search/poe2".into()),
            warnings: serde_json::from_value(v["uyari"].clone()).unwrap_or_default(),
            watched: true,
            filter: None,
            busy: v["mesgul"].as_bool().unwrap_or(false),
            error: v["hata"].as_str().map(Into::into),
            loosened: v["gevsek"].as_bool().unwrap_or(false),
            rest: (0..more).map(|n| format!("sahne{n}")).collect(),
            loading: false,
            asked: Value::Null,
            start: Value::Null,
            shown: None,
            bulk,
            seen: unix_now(),
            item,
        };
        if searched && !v["eski"].as_bool().unwrap_or(false) {
            // As in a real search; what the file says stands only where no listings are.
            if c.bulk.is_none() && c.estimate.is_some() {
                c.estimate = price::middle(c.prices.clone()).or(c.estimate);
            }
            let near = price::near_median(&c.prices);
            c.listings.iter_mut().take(10).for_each(|l| l.counted = l.divine.is_some_and(|d| near.contains(&d)));
            c.asked = c.asks(&c.rows, &c.options);
            (c.start, c.shown) = (c.asked.clone(), Some(c.question()));
        }
        c
    }

    /// Whether listings on the trade site say more than the market snapshot.
    pub fn worth_searching(&self) -> bool {
        self.market.is_none() || self.item.rarity == Rarity::Unique || self.bulk.is_some()
    }

    /// Runs the search. `loosen`: drop conditions until something is found.
    pub fn run(&mut self, net: &mut Net, market: &Market, league: &str, own: &str, loosen: bool) -> Result<()> {
        if let Some(want) = self.bulk.clone() {
            return self.run_bulk(&want, net, market, league, own, loosen);
        }
        let question = self.question();
        (self.loosened, self.loading, self.shown) = (false, false, None);
        self.rest.clear();
        let mut found = net.search(league, &query(&self.item, &self.rows, &self.options))?;
        for step in 0..2 {
            let now = self.options.en_az.unwrap_or(chosen(&self.rows));
            if !loosen || matches!(self.options.onayar, Preset::Birebir | Preset::Taban) || found.2 >= 3 || now < 2 || !self.item.priced_by_mods() {
                break;
            }
            let options = Options { en_az: Some(if step == 0 { now - 1 } else { (now / 2).max(1) }), ..self.options.clone() };
            let next = net.search(league, &query(&self.item, &self.rows, &options))?;
            if next.2 >= found.2 {
                (found, self.options, self.loosened) = (next, options, true);
            }
        }
        let (id, ids, total) = found;
        self.total = total;
        self.link = (!id.is_empty()).then(|| format!("https://www.pathofexile.com/trade2/search/poe2/{}/{id}", crate::net::encode(league)));
        self.listings.clear();
        let (now, later) = ids.split_at(ids.len().min(20));
        for chunk in now.chunks(10) {
            self.listings.extend(theirs(&net.fetch(&id, chunk)?, own, market));
        }
        self.rest = later.to_vec();
        let asked = query(&self.item, &self.rows, &self.options)["query"].take();
        if loosen {
            self.start = asked.clone();
        }
        self.judge(asked);
        self.arrange();
        (self.shown, self.seen) = (Some(question), unix_now());
        Ok(())
    }

    fn run_bulk(&mut self, want: &str, net: &mut Net, market: &Market, league: &str, own: &str, first: bool) -> Result<()> {
        let (question, q) = (self.question(), bulk_query(want, &self.options));
        let (id, mut found, total) = net.exchange(league, &q)?;
        // The site orders by the bare number whatever the currency, so of a cut list the usual one may
        // be missing: then that one is asked for alone.
        let main = if self.market.is_some_and(|m| m.divine >= 1.0) { "divine" } else { "exalted" };
        if total > found.len() as u64 && self.options.odeme.is_empty() && main != want && net.exchange_delay().is_zero() {
            let o = Options { odeme: main.into(), ..self.options.clone() };
            found.extend(net.exchange(league, &bulk_query(want, &o))?.1);
        }
        self.link = (!id.is_empty()).then(|| format!("https://www.pathofexile.com/trade2/exchange/poe2/{}/{id}", crate::net::encode(league)));
        (self.total, self.error) = (total, None);
        self.take_offers(found.values(), own, market);
        // One seller can offer several, and the second question may bring new ones.
        self.total = total.max(self.listings.len() as u64);
        self.asked = q["query"].clone();
        if first {
            self.start = self.asked.clone();
        }
        (self.shown, self.seen) = (Some(question), unix_now());
        Ok(())
    }

    fn take_offers<'a>(&mut self, found: impl Iterator<Item = &'a Value>, own: &str, market: &Market) {
        (self.loosened, self.loading) = (false, false);
        self.rest.clear();
        self.listings = found.filter(|l| own.is_empty() || l["listing"]["account"]["name"] != own).flat_map(|l| offers(l, market)).collect();
        // Each price is for one piece, in one unit.
        self.listings.sort_by(|a, b| a.divine.unwrap_or(f64::INFINITY).total_cmp(&b.divine.unwrap_or(f64::INFINITY)));
        self.rest_on(fair(&self.listings));
        self.sort();
    }

    /// Takes the estimate from the listings just found. Listings ordered by anything but the price are
    /// no sample of what it goes for, so then an earlier answer to the same search stays.
    fn judge(&mut self, asked: Value) {
        let cheapest_first = query(&self.item, &self.rows, &self.options)["sort"] == cheapest();
        if !cheapest_first && !self.rest.is_empty() {
            if self.asked != asked {
                (self.prices, self.estimate, self.asked) = (vec![], None, Value::Null);
            }
            return;
        }
        let price = |n: &usize| self.listings[*n].divine.unwrap_or(f64::INFINITY);
        let mut all: Vec<usize> = (0..self.listings.len()).filter(|n| self.listings[*n].divine.is_some()).collect();
        if !cheapest_first {
            all.sort_by(|a, b| price(a).total_cmp(&price(b)));
        }
        all.truncate(10);
        self.rest_on(all);
        self.asked = asked;
    }

    /// Makes the estimate from these listings.
    fn rest_on(&mut self, used: Vec<usize>) {
        self.prices = used.iter().filter_map(|n| self.listings[*n].divine).collect();
        self.estimate = if self.bulk.is_some() { price::trimmed_mean(self.prices.clone()) } else { price::middle(self.prices.clone()) };
        let near = price::near_median(&self.prices);
        for (n, l) in self.listings.iter_mut().enumerate() {
            l.counted = used.contains(&n) && l.divine.is_some_and(|d| near.contains(&d));
        }
    }

    /// The next listings of the search made before; the estimate stays as it is.
    pub fn more(&mut self, net: &mut Net, market: &Market, own: &str) -> Result<()> {
        let id = self.link.as_deref().and_then(|l| l.rsplit('/').next()).unwrap_or("").to_string();
        let next: Vec<String> = self.rest.iter().take(10).cloned().collect();
        let got = net.fetch(&id, &next)?;
        self.rest.drain(..next.len());
        self.listings.extend(theirs(&got, own, market));
        self.arrange();
        Ok(())
    }

    /// Puts the listings in the wanted order where the site could not.
    fn arrange(&mut self) {
        if !self.as_given() {
            self.sort();
        }
    }

    /// Orders the listings at hand; those that do not say what is asked come last.
    fn sort(&mut self) {
        let o = &self.options;
        let row = match &o.sira {
            Sort::Mod(id) => self.rows.iter().find(|r| r.id == *id),
            _ => None,
        };
        let of = |l: &Listing| match &o.sira {
            Sort::Fiyat => l.divine,
            Sort::Yeni => l.age.map(|v| v as f64),
            Sort::Seviye => Some(l.ilvl as f64),
            Sort::Mod(_) => row.and_then(|r| l.value_of(r)),
            Sort::Stok => l.stock.map(|v| v as f64),
            Sort::EnAz => Some(l.lot as f64),
        };
        // Cheapest, newest and least first; of everything else the most.
        let up = matches!(o.sira, Sort::Fiyat | Sort::Yeni | Sort::EnAz) != o.ters;
        let price = |l: &Listing| l.divine.unwrap_or(f64::INFINITY);
        self.listings.sort_by(|a, b| {
            let by = match (of(a), of(b)) {
                (Some(a), Some(b)) if up => a.total_cmp(&b),
                (Some(a), Some(b)) => b.total_cmp(&a),
                (a, b) => b.is_some().cmp(&a.is_some()),
            };
            by.then(price(a).total_cmp(&price(b)))
        });
    }

    /// For every listing, in their order, whether the estimate rests on it. All `false` where it comes
    /// from an earlier search or, for a stackable, where the market's price is shown instead of it.
    pub fn counted(&self) -> Vec<bool> {
        self.listings.iter().map(|l| l.counted && self.estimate.is_some() && !self.by_market()).collect()
    }

    /// Whether listings are on show that can be put in another order.
    pub fn at_hand(&self) -> bool {
        self.shown.is_some() && !self.busy && self.error.is_none()
    }

    /// Whether the order on show is the one the site gave the listings in.
    fn as_given(&self) -> bool {
        let given = self.shown.as_ref().is_none_or(|s| s[0]["sort"] == query(&self.item, &self.rows, &self.options)["sort"]);
        given && self.site_sorts()
    }

    /// Whether only the listings at hand are in this order, while the site has more of them.
    pub fn partly_sorted(&self) -> bool {
        self.at_hand() && self.bulk.is_none() && !self.rest.is_empty() && !self.as_given()
    }

    /// Whether the site can put all of them in this order, see [`App::sort_on_site`](crate::app::App::sort_on_site).
    pub fn site_sorts(&self) -> bool {
        self.options.sira == Sort::Fiyat || site_order(&self.rows, &self.options).is_some()
    }

    /// How many of the listings the estimate rests on ask for less than the price to be written; `None`
    /// where it rests on none of those on show, since then nothing can be said.
    pub fn cheaper(&self) -> Option<usize> {
        let price = self.best().map(|b| if b.divine >= WHOLE { b.divine.round() } else { b.divine })?;
        let counted = self.counted();
        let own = self.listings.iter().zip(&counted).filter(|(l, on)| **on && l.divine.is_some_and(|d| d < price * (1.0 - 1e-6))).count();
        counted.contains(&true).then_some(own)
    }

    /// How many listings on show the estimate leaves out for asking far more or less than the rest (or in
    /// a currency without a rate), and how many because only the cheapest are looked at.
    pub fn uncounted(&self) -> (usize, usize) {
        let counted = self.counted();
        if !counted.contains(&true) {
            return (0, 0);
        }
        let near = price::near_median(&self.prices);
        let out = self.listings.iter().zip(&counted).filter(|(_, on)| !**on);
        let (later, far): (Vec<_>, Vec<_>) = out.partition(|(l, _)| l.divine.is_some_and(|d| near.contains(&d)));
        (far.len(), later.len())
    }

    /// Whether the search says nothing of how a unique's own modifiers rolled, although they differ from
    /// one copy to the next. Where the ranges are unknown any of its numbers may.
    pub fn rolls_unasked(&self, rows: &[Row]) -> bool {
        let known = rows.iter().any(|r| r.range.is_some());
        let rolls = |r: &Row| !r.id.starts_with("alan:") && r.value.is_some() && (!known || r.range.is_some_and(|(a, b)| a != b));
        self.item.rarity == Rarity::Unique && rows.iter().any(rolls) && !rows.iter().any(|r| r.on && rolls(r))
    }

    /// What one piece of a stackable sells for: as the cheapest seller who counts asks, or what the in-game
    /// exchange pays where that is more. `true`: the exchange, as nobody buys at that price on the site.
    pub fn selling(&self) -> Option<(f64, bool)> {
        self.bulk.as_ref()?;
        let rate = self.market.map_or(0.0, |m| m.divine);
        // Whatever order they are shown in.
        let mut list = self.listings.clone();
        list.sort_by(|a, b| a.divine.unwrap_or(f64::INFINITY).total_cmp(&b.divine.unwrap_or(f64::INFINITY)));
        fair(&list).first().and_then(|n| list[*n].divine).map(|low| if rate > low { (rate, true) } else { (low, false) })
    }

    /// Modifiers of the item that no search asks for, because the site's list does not have them.
    pub fn unknown_mods(&self) -> Vec<String> {
        self.unknown.clone()
    }

    /// Takes in the listings of a later page, in the order now on show.
    pub fn grow(&mut self, listings: Vec<Listing>, rest: Vec<String>) {
        (self.listings, self.rest) = (listings, rest);
        self.arrange();
    }

    pub fn sort_here(&mut self, s: Sort, ters: bool) {
        (self.options.sira, self.options.ters) = (s, ters);
        self.sort();
        // The answer on show is one to the new order now. What the site was asked stays, unless nothing
        // is left to fetch: then every order is the same to it.
        let now = self.question();
        if let Some(shown) = &mut self.shown {
            shown[1] = now[1].clone();
            if self.rest.is_empty() && self.bulk.is_none() {
                shown[0]["sort"] = now[0]["sort"].clone();
            }
        }
    }

    /// The note for a quick sale; none when it would be the same as [`Check::note`].
    pub fn quick_note(&self, r: Rates) -> Option<Note> {
        // How the price of a stack has to be written is not settled yet, see `STACK_NOTES`.
        let (divine, _) = self.quick().filter(|_| self.item.stack <= 1)?;
        if r.exalted > 0.0 && divine * r.exalted < LEAST_NOTE {
            return None;
        }
        let (amount, currency) = whole_price(divine, r)?;
        let quick = Note { text: note(divine, r, true)?, pieces: 1, amount, currency };
        (self.note(r, true).as_ref() != Some(&quick)).then_some(quick)
    }

    /// The way to buy so many pieces of a stackable from the listings at hand: from the fewest sellers
    /// that cost at most a twentieth more than the cheapest way.
    /// Not for every frame: ask again only when the number or the listings change.
    #[cfg(test)]
    pub fn buy(&self, want: u32) -> Option<Buy> {
        self.plan(want, false).map(|p| p.buy)
    }

    /// Like [`Check::buy`], with what has to be known before buying so. `cheap`: the cheapest way, however
    /// many sellers it takes.
    pub fn plan(&self, want: u32, cheap: bool) -> Option<Plan> {
        /// So many pieces are divided among the sellers in the very best way, which takes work for each;
        /// of a larger number the rest is taken from the cheapest first.
        const EXACT: u32 = 10_000;
        self.bulk.as_ref()?;
        // Those away can still be listed; someone who asked for sellers online cannot buy from them.
        let away = |l: &Listing| self.options.durum != "any" && !l.online;
        let price = |n: usize| self.listings[n].divine.filter(|p| p.is_finite() && *p > 0.0);
        // Trades each seller can still make.
        let mut trades: Vec<u32> = self.listings.iter().map(|l| if away(l) { 0 } else { l.stock.unwrap_or(l.lot.max(1)) / l.lot.max(1) }).collect();
        (0..trades.len()).filter(|n| price(*n).is_none()).for_each(|n| trades[n] = 0);
        let lot = |n: usize| self.listings[n].lot.max(1);
        let all = |of: &dyn Fn(usize) -> bool| (0..trades.len()).filter(|n| of(*n)).fold(0u32, |a, n| a.saturating_add(trades[n].saturating_mul(lot(n))));
        let limit = self.best().map(|b| b.divine * DEAR).filter(|_| self.market.is_some() || self.estimate.is_some()).unwrap_or(f64::INFINITY);
        let near = |n: usize| price(n).is_some_and(|p| p <= limit);
        let (there, fair) = (all(&|_| true), all(&near));
        let mut left = want.min(there);
        if left == 0 {
            return None;
        }

        let (goal, can) = (left, trades.clone());
        let mut taken = vec![0u32; trades.len()];
        let mut cheapest: Vec<usize> = (0..trades.len()).filter(|n| trades[*n] > 0).collect();
        cheapest.sort_by(|a, b| price(*a).unwrap_or(0.0).total_cmp(&price(*b).unwrap_or(0.0)));
        for n in &cheapest {
            let whole = trades[*n].min(left.saturating_sub(EXACT) / lot(*n));
            (trades[*n], left) = (trades[*n] - whole, left - whole * lot(*n));
            taken[*n] = whole * lot(*n);
        }

        // Whole trades in packs of one, two, four… so that any number of them can be made up.
        let mut packs: Vec<(usize, u32, f64)> = vec![];
        for n in &cheapest {
            let mut rest = trades[*n].min(left.div_ceil(lot(*n)));
            let mut size = 1;
            while rest > 0 {
                let pieces = lot(*n).saturating_mul(size.min(rest));
                packs.push((*n, pieces, price(*n).unwrap_or(0.0) * pieces as f64));
                rest -= size.min(rest);
                size *= 2;
            }
        }
        // The least that at least so many pieces cost, and whether the pack at hand is part of it.
        let wide = left as usize + 1;
        let mut cost = vec![f64::INFINITY; wide];
        cost[0] = 0.0;
        let mut part = vec![false; packs.len() * wide];
        for (n, (_, pieces, price)) in packs.iter().enumerate() {
            for w in (1..wide).rev() {
                let with = cost[w.saturating_sub(*pieces as usize)] + price;
                if with < cost[w] - 1e-12 {
                    cost[w] = with;
                    part[n * wide + w] = true;
                }
            }
        }
        let mut w = left as usize;
        for (n, (listing, pieces, _)) in packs.iter().enumerate().rev() {
            if w > 0 && part[n * wide + w] {
                w = w.saturating_sub(*pieces as usize);
                taken[*listing] += pieces;
            }
        }

        let cost = |t: &[u32]| t.iter().enumerate().filter(|t| *t.1 > 0).map(|(n, p)| price(n).unwrap_or(0.0) * *p as f64).sum::<f64>();
        let sellers = |t: &[u32]| {
            let used = || t.iter().enumerate().filter(|t| *t.1 > 0).map(|(n, _)| self.listings[n].seller.as_str());
            used().filter(|s| !s.is_empty()).collect::<std::collections::HashSet<_>>().len() + used().filter(|s| s.is_empty()).count()
        };
        let (cheapest_sellers, cheapest_divine) = (sellers(&taken), cost(&taken));
        let few = fewest(&|n| price(n).unwrap_or(0.0), &lot, &can, &cheapest, goal, cheapest_sellers - 1, cheapest_divine * EASE).unwrap_or_else(|| taken.clone());
        let (fewest_sellers, fewest_divine) = (sellers(&few), cost(&few));
        if !cheap {
            taken = few;
        }

        let from: Vec<(usize, u32)> = cheapest.iter().filter(|n| taken[**n] > 0).map(|n| (*n, taken[*n])).collect();
        let sum = |of: &dyn Fn(usize) -> bool| from.iter().filter(|f| of(f.0)).map(|(n, p)| price(*n).unwrap_or(0.0) * *p as f64).sum::<f64>();
        let pay = from.iter().map(|(n, p)| Pay { listing: *n, pieces: *p, amount: self.listings[*n].amount * (*p / lot(*n)) as f64, currency: self.listings[*n].currency.clone(), whisper: self.listings[*n].whisper_for(*p) });
        // The cheapest of all is what the player sees first and would wonder about.
        let first = (0..self.listings.len()).filter(|n| price(*n).is_some()).min_by(|a, b| price(*a).unwrap_or(0.0).total_cmp(&price(*b).unwrap_or(0.0)));
        let dearest = from.last().and_then(|f| price(f.0)).unwrap_or(0.0);
        let skipped = first.filter(|n| taken[*n] == 0 && price(*n).is_some_and(|p| p < dearest)).map(|n| {
            let l = &self.listings[n];
            let why = match () {
                _ if away(l) => Skip::Away,
                _ if l.stock.is_some_and(|s| s < lot(n)) => Skip::Stock,
                _ if lot(n) > want => Skip::Least(lot(n)),
                _ if l.stock.is_some_and(|s| s / lot(n) * lot(n) < want) => Skip::Short(l.stock.unwrap_or(0) / lot(n) * lot(n), lot(n)),
                _ => Skip::Lots(lot(n)),
            };
            (n, why)
        });
        let dear = from.iter().filter(|f| !near(f.0)).map(|f| f.1).sum();
        Some(Plan {
            pay: pay.collect(),
            there,
            fair,
            dear,
            dear_divine: sum(&|n| !near(n)),
            skipped,
            cheapest_sellers,
            cheapest_divine,
            fewest_sellers,
            fewest_divine,
            buy: Buy { pieces: from.iter().map(|f| f.1).sum(), divine: sum(&|_| true), from },
        })
    }

    /// Span and trust of the estimate.
    pub fn span(&self) -> Option<Span> {
        let s = span(self.prices.clone(), self.loosened)?;
        // Prices of copies whose rolls nobody compared say less about this one.
        let less = match s.trust {
            _ if !self.rolls_unasked(&self.rows) => s.trust,
            Trust::High => Trust::Some,
            _ => Trust::Low,
        };
        Some(Span { trust: less, ..s })
    }

    /// Everything that decides what comes back.
    fn question(&self) -> Value {
        let q = match &self.bulk {
            Some(want) => bulk_query(want, &self.options),
            None => query(&self.item, &self.rows, &self.options),
        };
        json!([q, format!("{:?} {}", self.options.sira, self.options.ters)])
    }

    /// The price for the item itself, for its label in the stash: from listings, and from the search as
    /// it was first made, since one narrowed or widened by hand is about something else.
    pub fn verdict(&self) -> Option<Price> {
        let own = match &self.bulk {
            // These are the units everything else is counted in.
            Some(id) => self.asked == self.start && !PAY.contains(&id.as_str()),
            None => self.asked == self.start && self.options.onayar != Preset::Taban,
        };
        self.best().filter(|b| own && (self.by_market() || self.estimate == Some(*b)))
    }

    /// The note for this item's own stack; none when no right one can be written.
    pub fn note(&self, r: Rates, fixed: bool) -> Option<Note> {
        let divine = self.best()?.divine;
        if self.item.stack > 1 {
            return stack_note(divine, self.item.stack, r, fixed).filter(|_| STACK_NOTES);
        }
        // "1 exalted" would ask for clearly more than it is worth.
        if divine * r.exalted < LEAST_NOTE && r.exalted > 0.0 {
            return None;
        }
        let (amount, currency) = whole_price(divine, r)?;
        Some(Note { text: note(divine, r, fixed)?, pieces: 1, amount, currency })
    }

    /// Whether the price shown answers this search; a change of order alone keeps it.
    /// The market's price belongs to the item, whatever is searched for.
    pub fn answers(&self, rows: &[Row], o: &Options) -> bool {
        match self.best() {
            Some(b) if self.by_market() || self.estimate != Some(b) => return true,
            None if self.asked.is_null() => return true,
            _ => {}
        }
        self.asks(rows, o) == self.asked
    }

    /// The question to the site without its order.
    fn asks(&self, rows: &[Row], o: &Options) -> Value {
        match &self.bulk {
            Some(want) => bulk_query(want, o)["query"].take(),
            None => query(&self.item, rows, o)["query"].take(),
        }
    }

    /// Price of one piece (divine) for a quick sale, and whether a cheaper, doubtful listing was left out.
    /// A listing far below the next one is more likely bait or a slip than a price to match.
    pub fn quick(&self) -> Option<(f64, bool)> {
        /// Up to this much dearer, the next listing backs the one before it. A first guess.
        const GAP: f64 = 1.35;
        let mut v: Vec<f64> = self.prices.iter().copied().filter(|x| x.is_finite() && *x > 0.0).collect();
        v.sort_by(f64::total_cmp);
        if v.len() < 3 || self.by_market() {
            return None;
        }
        let low = self.span()?.low;
        // What the span leaves out as too cheap is no price to match either.
        let mid = v[v.len() / 2];
        let mut at = v.iter().take_while(|x| **x < mid * 0.4).count();
        for _ in 0..2 {
            if v.get(at + 1).is_some_and(|next| *next > v[at] * GAP) {
                at += 1;
            }
        }
        let price = v[at].min(low);
        // Many equal listings may lie above the estimate: selling in a hurry never asks for more.
        Some((self.best().map_or(price, |b| price.min(b.divine)), at > 0))
    }

    /// Currency changes hands on the in-game exchange, and the price list knows its rates. What sellers
    /// ask for it on the site is up to several times more, so it is no measure of its worth.
    pub fn by_market(&self) -> bool {
        self.bulk.is_some() && self.market.is_some()
    }

    pub fn best(&self) -> Option<Price> {
        if self.by_market() {
            return self.market;
        }
        self.estimate.filter(|e| self.market.is_none() || e.samples >= 5).or(self.market).or(self.estimate)
    }

    /// Something to go by while there is no price, for want of an answer from the site: what the same
    /// item was worth earlier. `None` once there is a price or nothing is known.
    pub fn guess(&self) -> Option<Guess> {
        if self.best().is_some() {
            return None;
        }
        let old = self.past.iter().max_by_key(|p| p.0).map(|p| Guess { divine: p.1, at: Some(p.0) });
        old.or(self.stash.map(|divine| Guess { divine, at: None })).filter(|g| g.divine.is_finite() && g.divine > 0.0)
    }

    /// Short text for the clipboard or chat.
    pub fn summary(&self, r: Rates) -> String {
        let n = self.item.stack;
        match self.best() {
            Some(p) if n > 1 => {
                let ex = |v: f64| crate::render::amount(v * r.exalted);
                let all = p.divine * n as f64;
                let total = if all >= 1.0 { format!("{} div / {} ex", crate::render::amount(all), ex(all)) } else { format!("{} ex", ex(all)) };
                tf!("{n} {}: {total} (tanesi {} ex)", "{n} {}: {total} ({} ex each)", self.item.label(), ex(p.divine))
            }
            Some(p) => format!("{}: {} div / {} ex", self.item.label(), crate::render::amount(p.divine), crate::render::amount(p.divine * r.exalted)),
            None => tf!("{}: benzer ilan yok", "{}: nothing similar for sale", self.item.label()),
        }
    }
}

/// From this many exalted a single item can be asked 1 exalted for.
pub const LEAST_NOTE: f64 = 0.9;

/// A price note for the stash: `amount` `currency` for `pieces` pieces.
#[derive(Clone, Debug, PartialEq)]
pub struct Note {
    pub text: String,
    pub pieces: u32,
    pub amount: u32,
    pub currency: &'static str,
}

/// How much an estimate can be trusted.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Trust {
    High,
    Some,
    Low,
}

/// The span most listings ask for.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Span {
    pub low: f64,
    pub high: f64,
    /// Listings it rests on, without those far off.
    pub used: usize,
    pub trust: Trust,
}

/// Span and trust from the prices of the cheapest listings.
pub fn span(mut v: Vec<f64>, loosened: bool) -> Option<Span> {
    v.retain(|x| x.is_finite() && *x > 0.0);
    v.sort_by(f64::total_cmp);
    let mid = *v.get(v.len() / 2)?;
    v.retain(|x| (mid * 0.4..=mid * 2.5).contains(x));
    let at = |part: f64| v[((v.len() - 1) as f64 * part).round() as usize];
    let (low, high) = (at(0.2), at(0.8));
    let trust = match (v.len(), high / low) {
        (8.., w) if w < 1.6 && !loosened => Trust::High,
        (4.., w) if w < 2.6 => Trust::Some,
        _ => Trust::Low,
    };
    Some(Span { low, high, used: v.len(), trust })
}

/// The note that gives an item in the stash its price: whole numbers in the unit people use.
pub fn note(divine: f64, r: Rates, fixed: bool) -> Option<String> {
    let (n, unit) = whole_price(divine, r)?;
    Some(format!("{} {n} {unit}", tag(fixed)))
}

fn tag(fixed: bool) -> &'static str {
    if fixed { "~price" } else { "~b/o" }
}

/// Whether stacks get a note. Off until tried in the game: (1) whether a fraction such as
/// "~price 3/5 exalted" is listed with a price at all, and (2) whether a plain "~price 5 exalted" on a
/// stack means each piece, as [`stack_note`] takes it, or the whole stack.
const STACK_NOTES: bool = false;

/// A note for a stack: a plain number for each piece where that comes close, else the nearest
/// "total/pieces" the stack allows.
fn stack_note(divine: f64, stack: u32, r: Rates, fixed: bool) -> Option<Note> {
    if !(divine.is_finite() && divine > 0.0) {
        return None;
    }
    let note = |pieces: u32, amount: f64, currency| {
        let n = if pieces == 1 { format!("{amount}") } else { format!("{amount}/{pieces}") };
        Some(Note { text: format!("{} {n} {currency}", tag(fixed)), pieces, amount: amount as u32, currency })
    };
    let ex = divine * r.exalted;
    for (each, currency) in [(divine, "divine"), (ex, "exalted")] {
        let whole = each.round();
        if whole >= 1.0 && (each / whole - 1.0).abs() < 0.06 {
            return note(1, whole, currency);
        }
    }
    let (each, currency) = if divine * stack as f64 >= 1.0 - 1e-9 || r.exalted <= 0.0 { (divine, "divine") } else { (ex, "exalted") };
    if each * (stack as f64) < 1.0 - 1e-9 {
        return None;
    }
    let off = |n: u32| {
        let total = (each * n as f64).round();
        if total < 1.0 { f64::INFINITY } else { (total / n as f64 / each - 1.0).abs() }
    };
    // Of equally near ones the first, which has the fewest pieces.
    let n = (1..=stack.min(5000)).min_by(|a, b| off(*a).total_cmp(&off(*b)))?;
    note(n, (each * n as f64).round(), currency)
}

/// From this many divines on nobody asks for exalted.
const WHOLE: f64 = 3.0;

/// A price for one thing as a whole number of the unit people use.
fn whole_price(divine: f64, r: Rates) -> Option<(u32, &'static str)> {
    if !(divine.is_finite() && divine > 0.0) {
        return None;
    }
    let ex = divine * r.exalted;
    let whole = divine.round();
    // 1.4 divine is better asked in exalted than as 1 divine.
    let (n, unit) = if divine >= WHOLE || whole >= 1.0 && (divine / whole - 1.0).abs() < 0.06 || r.exalted <= 0.0 {
        (whole.max(1.0), "divine")
    } else {
        (ex.round().max(1.0), "exalted")
    };
    Some((n as u32, unit))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::item::parse_clipboard;

    fn stats() -> Stats {
        Stats::from_json(&json!({"result":[{"entries":[
            {"id":"explicit.life","text":"# to maximum Life"},{"id":"explicit.fire","text":"#% to Fire Resistance"},
            {"id":"explicit.cold","text":"#% to Cold Resistance"},{"id":"explicit.ms","text":"#% increased Movement Speed"},
            {"id":"explicit.es","text":"#% increased Energy Shield (Local)"},{"id":"explicit.stun","text":"# to Stun Threshold"},
            {"id":"explicit.pd","text":"#% increased Physical Damage (Local)"},{"id":"explicit.lvl","text":"# to Level of all Projectile Skills"}]}]}))
    }

    #[test]
    fn boots_search_uses_sums_and_the_shown_defence() {
        let i = parse_clipboard("Item Class: Boots\nRarity: Rare\nX Y\nFeathered Sandals\n--------\nEnergy Shield: 120 (augmented)\n--------\nItem Level: 80\n--------\n30% increased Movement Speed\n+90 to maximum Life\n+40% to Fire Resistance\n+35% to Cold Resistance\n60% increased Energy Shield\n+100 to Stun Threshold\n").unwrap();
        let r = rows(&i, &stats());
        let on: Vec<_> = r.iter().filter(|r| r.on).map(|r| (r.text.as_str(), r.min.unwrap())).collect();
        assert_eq!(on, [("Energy Shield", 129.0), ("Toplam elemental resistance", 67.0), ("Toplam maximum life", 81.0), ("30% increased Movement Speed", 27.0)]);
        let o = options(&i, &r);
        assert_eq!((o.en_az, o.taban), (None, false));
        let o = Options { en_az: Some(2), ..o };
        let q = &query(&i, &r, &o)["query"];
        assert_eq!(q["filters"]["equipment_filters"]["filters"]["es"]["min"], 129.0);
        assert_eq!(q["filters"]["type_filters"]["filters"]["category"]["option"], "armour.boots");
        assert_eq!((q["stats"][0]["type"].as_str(), q["stats"][0]["filters"].as_array().unwrap().len()), (Some("count"), 3));
    }

    #[test]
    fn weapon_is_compared_by_dps() {
        let i = parse_clipboard("Item Class: Crossbows\nRarity: Rare\nX Y\nDedalian Crossbow\n--------\nQuality: +20% (augmented)\nPhysical Damage: 100-300 (augmented)\nAttacks per Second: 1.50 (augmented)\n--------\nItem Level: 80\n--------\n150% increased Physical Damage\n+5 to Level of all Projectile Skills\n").unwrap();
        let r = rows(&i, &stats());
        let on: Vec<_> = r.iter().filter(|r| r.on).map(|r| (r.text.as_str(), r.min.unwrap())).collect();
        assert_eq!(on, [("Fiziksel DPS", 270.0), ("+5 to Level of all Projectile Skills", 5.0)]);
    }

    #[test]
    fn uniques_and_plain_items_are_searched_by_name() {
        let u = parse_clipboard("Item Class: Rings\nRarity: Unique\nAndvarius\nGold Ring\n--------\nItem Level: 50\n--------\n+40% to Fire Resistance\n").unwrap();
        let r = rows(&u, &stats());
        assert!(r.iter().all(|r| !r.on));
        let q = &query(&u, &r, &options(&u, &r))["query"];
        assert_eq!((q["name"].as_str(), q["type"].as_str()), (Some("Andvarius"), Some("Gold Ring")));
        let w = parse_clipboard("Item Class: Waystones\nRarity: Rare\nX Y\nWaystone (Tier 15)\n--------\nItem Rarity: +12% (augmented)\n--------\nItem Level: 80\n").unwrap();
        let r = rows(&w, &stats());
        let q = &query(&w, &r, &options(&w, &r))["query"];
        assert_eq!(q["type"], "Waystone (Tier 15)");
        assert!(r.iter().any(|r| r.id == "alan:map_filters/map_iir" && r.value == Some(12.0)));
    }

    const BOOTS: &str = "Item Class: Boots\nRarity: Rare\nX Y\nFeathered Sandals\n--------\nEnergy Shield: 120 (augmented)\n--------\nItem Level: 80\n--------\n30% increased Movement Speed\n+90 to maximum Life\n+40% to Fire Resistance\n+35% to Cold Resistance\n";

    fn sale(divine: f64, props: &[(&str, &str)], mods: &[&str]) -> Listing {
        let mut l = Check::scene(parse_clipboard(BOOTS).unwrap(), &json!({ "ilanlar": [{}] })).listings.remove(0);
        l.divine = Some(divine);
        l.ilvl = 81;
        l.props = props.iter().map(|(a, b)| (a.to_string(), b.to_string())).collect();
        l.mods = mods.iter().map(|m| (m.to_string(), None)).collect();
        l
    }

    #[test]
    fn a_unique_is_searched_by_name_base_or_kind() {
        let u = parse_clipboard("Item Class: Rings\nRarity: Unique\nAndvarius\nGold Ring\n--------\nItem Level: 50\n").unwrap();
        let r = rows(&u, &stats());
        let ask = |isim, taban, rarity: &str| query(&u, &r, &Options { isim, taban, rarity: rarity.into(), ..options(&u, &r) })["query"].take();
        let kind = |q: &Value| q["filters"]["type_filters"]["filters"]["category"]["option"].as_str().map(str::to_string);
        let q = ask(true, false, "unique");
        assert_eq!((&q["name"], &q["type"], kind(&q)), (&json!("Andvarius"), &Value::Null, None));
        let q = ask(false, true, "unique");
        assert_eq!((&q["name"], &q["type"], kind(&q)), (&Value::Null, &json!("Gold Ring"), None));
        assert_eq!(q["filters"]["type_filters"]["filters"]["rarity"]["option"], "unique");
        let q = ask(false, false, "unique");
        assert_eq!((&q["name"], &q["type"], kind(&q)), (&Value::Null, &Value::Null, Some("accessory.ring".into())));
        // No rare item carries the name of a unique.
        assert_eq!(ask(true, true, "rare")["name"], Value::Null);
        assert_eq!(ask(true, true, "")["filters"]["type_filters"]["filters"]["rarity"], Value::Null);
    }

    #[test]
    fn a_modifier_is_searched_under_each_of_its_ids() {
        let stats = Stats::from_json(&json!({"result":[{"entries":[
            {"id":"explicit.spirit","text":"# to [Spirit|Spirit]"},{"id":"explicit.other","text":"# to [Spirit|Spirit]"},{"id":"explicit.ms","text":"#% increased Movement Speed"}]}]}));
        let i = parse_clipboard("Item Class: Amulets
Rarity: Rare
X Y
Gold Amulet
--------
Item Level: 80
--------
+50 to Spirit
30% increased Movement Speed
").unwrap();
        let mut r = rows(&i, &stats);
        r.iter_mut().for_each(|r| r.on = r.kind == "explicit");
        let ask = |en_az| query(&i, &r, &Options { en_az, ..options(&i, &r) })["query"]["stats"].take();
        let ids = |v: &Value| v["filters"].as_array().unwrap().iter().map(|f| f["id"].as_str().unwrap().to_string()).collect::<Vec<_>>();
        let all = ask(None);
        assert_eq!((ids(&all[0]), ids(&all[1])), (vec!["explicit.ms".to_string()], vec!["explicit.spirit".into(), "explicit.other".into()]));
        assert_eq!((&all[1]["type"], &all[1]["value"]["min"], &all[1]["filters"][1]["value"]["min"]), (&json!("count"), &json!(1), &json!(45.0)));
        let some = ask(Some(1));
        assert_eq!((ids(&some[0]).len(), &some[0]["value"]["min"]), (3, &json!(1)));
    }

    #[test]
    fn a_quick_sale_has_its_own_note() {
        let i = parse_clipboard(BOOTS).unwrap();
        let mut c = Check::scene(i, &json!({ "ilanlar": [] }));
        let mut of = |prices: &[f64], stack| {
            c.item.stack = stack;
            c.listings = prices.iter().map(|ex| sale(ex / R.exalted, &[], &[])).collect();
            c.judge(json!("one"));
            (c.note(R, true).map(|n| n.text), c.quick_note(R).map(|n| n.text))
        };
        let price = |n: &str| Some(format!("~price {n}"));
        assert_eq!(of(&[24.0, 25.0, 30.0, 32.0, 34.0], 1), (price("30 exalted"), price("24 exalted")));
        // The same as the other, too few to tell, and a stack.
        assert_eq!(of(&[24.0, 24.0, 24.0, 24.0], 1), (price("24 exalted"), None));
        assert_eq!(of(&[24.0, 30.0], 1).1, None);
        assert_eq!(of(&[24.0, 25.0, 30.0, 32.0, 34.0], 5).1, None);
        assert_eq!(of(&[0.3, 0.4, 0.4, 2.0], 1).1, None);
    }

    #[test]
    fn a_check_starts_with_the_players_defaults() {
        let i = parse_clipboard(BOOTS).unwrap();
        let mut cfg: crate::config::Config = toml::from_str(include_str!("../config.ornek.toml")).unwrap();
        cfg.dir = std::env::temp_dir().join("poe2-hermes-yok");
        let mut p = crate::config::Prefs::load(&cfg);
        let new = |p: &crate::config::Prefs| Check::new(1, i.clone(), &stats(), &Market::default(), Preset::default(), 10.0).sold(p).options;
        // Untouched they change nothing.
        assert_eq!(new(&p), options(&i, &rows(&i, &stats())));
        (p.fiyat_durum, p.fiyat_sure, p.fiyat_para) = ("any".into(), "1day".into(), "divine".into());
        let o = new(&p);
        assert_eq!([o.durum, o.sure, o.fiyat, o.odeme], ["any", "1day", "divine", "divine"]);
        (p.fiyat_durum, p.fiyat_para) = (String::new(), "exalted_divine".into());
        let o = new(&p);
        assert_eq!([o.durum, o.fiyat, o.odeme], ["securable", "exalted_divine", ""]);
    }

    #[test]
    fn a_line_knows_its_tiers() {
        let text = "Item Class: Rings\nRarity: Rare\nX Y\nAmethyst Ring\n--------\nItem Level: 81\n--------\n{ Prefix Modifier \"Robust\" (Tier: 3) — Life }\n+92(80-99) to maximum Life\n{ Suffix Modifier \"of the Volcano\" (Tier: 3) — Fire }\n+36(36-40)% to Fire Resistance\n{ Suffix Modifier \"of Ice\" }\n+30% to Cold Resistance\n";
        let i = parse_clipboard(text).unwrap();
        let r = rows(&i, &stats());
        let row = |id: &str| r.iter().find(|r| r.id == id).unwrap();
        let life = row("explicit.life");
        assert_eq!((life.range, life.tier.as_deref()), (Some((80.0, 99.0)), Some("P3")));
        let steps = ladder(&i, life);
        assert_eq!(steps.iter().map(|s| (s.tier, s.ilvl, s.range)).take(3).collect::<Vec<_>>(), [(1, 54, (120.0, 139.0)), (2, 46, (100.0, 119.0)), (3, 38, (80.0, 99.0))]);
        assert_eq!(steps.iter().filter(|s| s.here).map(|s| s.tier).collect::<Vec<_>>(), [3]);
        // The text and the game's data do not agree, or the text says nothing.
        assert!(ladder(&i, row("explicit.fire")).is_empty());
        assert_eq!((row("explicit.cold").range, ladder(&i, row("explicit.cold")).len()), (None, 0));
    }

    #[test]
    fn an_exact_search_asks_for_the_rolls_of_a_unique() {
        let text = "Item Class: Rings\nRarity: Unique\nAndvarius\nGold Ring\n--------\nItem Level: 50\n--------\n+92 to maximum Life\nYou are Blessed\n--------\nCorrupted\n";
        let u = parse_clipboard(text).unwrap();
        let first = rows(&u, &stats());
        let (r, o) = apply(&u, &first, Preset::Birebir, 10.0);
        let on: Vec<_> = r.iter().filter(|r| r.on).map(|r| (r.id.as_str(), r.min)).collect();
        assert_eq!(on, [("explicit.life", Some(92.0))]);
        assert_eq!(query(&u, &r, &o)["query"]["filters"]["misc_filters"]["filters"]["corrupted"]["option"], "true");
        let (r, o) = apply(&u, &first, Preset::Hizli, 10.0);
        assert!(r.iter().all(|r| !r.on) && o.corrupted.is_empty());
        assert_eq!(query(&u, &r, &o)["query"]["stats"][0]["filters"], json!([]));
    }

    #[test]
    fn an_item_of_no_known_kind_is_searched_by_base() {
        let i = parse_clipboard("Item Class: Something New\nRarity: Rare\nX Y\nOdd Thing\n--------\nItem Level: 80\n").unwrap();
        let o = Options { taban: false, isim: false, ..options(&i, &[]) };
        assert_eq!(query(&i, &[], &o)["query"]["type"], "Odd Thing");
    }

    #[test]
    fn currency_age_and_order_reach_the_site() {
        let i = parse_clipboard(BOOTS).unwrap();
        let r = rows(&i, &stats());
        let o = options(&i, &r);
        let v = query(&i, &r, &o);
        assert_eq!((&v["sort"], v["query"]["filters"]["trade_filters"]["filters"].as_object().unwrap().len()), (&json!({"price":"asc"}), 1));
        let v = query(&i, &r, &Options { fiyat: "divine".into(), sure: "3days".into(), ..o.clone() });
        let f = &v["query"]["filters"]["trade_filters"]["filters"];
        assert_eq!((&f["price"]["option"], &f["indexed"]["option"]), (&json!("divine"), &json!("3days")));
        let by = |sira| query(&i, &r, &Options { sira, ..o.clone() })["sort"].take();
        assert_eq!((by(Sort::Yeni), by(Sort::Seviye)), (json!({"indexed":"desc"}), json!({"ilvl":"desc"})));
        assert_eq!(by(Sort::Mod("explicit.ms".into())), json!({"stat.explicit.ms":"desc"}));
        assert_eq!(by(Sort::Mod("alan:equipment_filters/es".into())), json!({"es":"desc"}));
        let turned = |sira| query(&i, &r, &Options { sira, ters: true, ..o.clone() })["sort"].take();
        assert_eq!((turned(Sort::Yeni), turned(Sort::Fiyat), turned(Sort::Stok)), (json!({"indexed":"asc"}), json!({"price":"desc"}), json!({"price":"asc"})));
        // Not known to work there, not searched for, not on the item.
        for id in ["pseudo.pseudo_total_life", "explicit.fire", "explicit.none"] {
            assert_eq!(by(Sort::Mod(id.into())), json!({"price":"asc"}), "{id}");
        }
    }

    #[test]
    fn a_listing_knows_its_own_values() {
        let row = |id: &str, text: &str, value: f64| Row { id: id.into(), text: text.into(), kind: String::new(), tier: None, roll: None, value: Some(value), min: None, max: None, on: true, range: None, twins: vec![] };
        let l = sale(1.0, &[("Energy Shield", "100 (augmented)"), ("Quality", "+20%")], &["+77 to maximum Life", "+10% to Fire Resistance", "+5% to all Elemental Resistances", "Adds 10 to 20 Fire Damage", "15% reduced Attribute Requirements"]);
        assert_eq!(l.value_of(&row("explicit.life", "+90 to maximum Life", 90.0)), Some(77.0));
        assert_eq!(l.value_of(&row("explicit.add", "Adds 1 to 3 Fire Damage", 2.0)), Some(15.0));
        assert_eq!(l.value_of(&row("explicit.cold", "+35% to Cold Resistance", 35.0)), None);
        // The site counts "reduced" as less than nothing of "increased".
        assert_eq!(l.value_of(&row("explicit.req", "20% reduced Attribute Requirements", -20.0)), Some(-15.0));
        assert_eq!(l.value_of(&row("explicit.req", "20% increased Attribute Requirements", 20.0)), Some(-15.0));
        assert_eq!(l.value_of(&row("pseudo.pseudo_total_elemental_resistance", "", 75.0)), Some(25.0));
        assert_eq!(l.value_of(&row("pseudo.pseudo_total_life", "", 90.0)), Some(77.0));
        assert_eq!(l.value_of(&row("alan:equipment_filters/es", "Energy Shield", 129.0)), Some(100.0));
        assert_eq!(l.value_of(&row("alan:equipment_filters/ar", "Armour", 129.0)), None);
        assert_eq!(l.value_of(&row("alan:type_filters/ilvl", "", 80.0)), Some(81.0));
        let w = sale(1.0, &[("Physical Damage", "100-300"), ("Attacks per Second", "1.50"), ("Quality", "+20%")], &[]);
        assert_eq!((w.value_of(&row("alan:equipment_filters/pdps", "", 1.0)), w.value_of(&row("alan:equipment_filters/edps", "", 1.0))), (Some(300.0), None));
        // Once as an implicit and once not, as the site tells them: each line has its own.
        let mods = json!({ "listing": { "price": { "amount": 1.0, "currency": "divine" }, "account": { "name": "a" } },
            "item": { "rarity": "Unique", "baseType": "Gold Ring", "ilvl": 80, "implicitMods": ["12% increased [ItemRarity|Rarity of Items] found"], "explicitMods": ["52% increased Rarity of Items found", "+20 to maximum Life"] } });
        let ring = listing(&mods, &Market::rates(&[("divine", 1.0)])).unwrap();
        let of = |kind: &str| Row { kind: kind.into(), ..row(&format!("{kind}.rar"), "40% increased Rarity of Items found", 40.0) };
        assert_eq!((ring.value_of(&of("explicit")), ring.value_of(&of("implicit")), ring.value_of(&of("desecrated"))), (Some(52.0), Some(12.0), Some(52.0)));
        // The implicit alone is not what an explicit line asks for.
        let plain = Listing { mods: ring.mods[..1].to_vec(), kinds: ring.kinds[..1].to_vec(), ..ring };
        assert_eq!((plain.value_of(&of("explicit")), plain.value_of(&of("implicit"))), (None, Some(12.0)));
        // The same line twice: unclear which one is meant.
        let twice = sale(1.0, &[], &["+10 to maximum Life", "+20 to maximum Life"]);
        assert_eq!(twice.value_of(&row("explicit.life", "+90 to maximum Life", 90.0)), None);
    }

    #[test]
    fn only_the_cheapest_listings_make_the_estimate() {
        let i = parse_clipboard(BOOTS).unwrap();
        let mut c = Check::scene(i.clone(), &json!({ "ilanlar": [] }));
        c.rows = rows(&i, &stats());
        c.options = options(&i, &c.rows);
        c.listings = (1..=20).map(|n| sale(n as f64, &[], &[])).collect();
        c.rest = vec!["a".into()];
        c.judge(json!("one"));
        let first = c.estimate.unwrap();
        // Of the ten cheapest those from 0.4 to 2.5 times the middle one.
        let on: Vec<u32> = c.listings.iter().zip(c.counted()).filter(|(_, on)| *on).map(|(l, _)| l.divine.unwrap() as u32).collect();
        assert_eq!((on.first(), on.last(), on.len()), (Some(&3), Some(&10), first.samples as usize));
        // The mark stays with its listing.
        c.shown = Some(c.question());
        c.sort_here(Sort::Fiyat, true);
        assert!(!c.counted()[0] && c.counted()[10]);
        (c.options.sira, c.options.ters) = (Sort::Fiyat, false);
        assert_eq!(c.prices.len(), 10);
        // Ordered by item level the page shows dear ones: the answer to the same search stays.
        c.options.sira = Sort::Seviye;
        c.listings = vec![sale(500.0, &[], &[]), sale(900.0, &[], &[])];
        c.judge(json!("one"));
        assert_eq!(c.estimate.unwrap().divine, first.divine);
        assert_eq!(c.counted(), [false, false]);
        // To another search it is no answer.
        c.judge(json!("two"));
        assert!(c.estimate.is_none() && c.prices.is_empty());
        // With every listing at hand the order does not matter.
        c.rest.clear();
        c.judge(json!("two"));
        assert_eq!(c.prices, [500.0, 900.0]);
    }

    #[test]
    fn lines_the_site_cannot_order_by_are_ordered_here() {
        let i = parse_clipboard(BOOTS).unwrap();
        let mut c = Check::scene(i.clone(), &json!({ "ilanlar": [] }));
        c.rows = rows(&i, &stats());
        c.options = Options { sira: Sort::Mod("pseudo.pseudo_total_life".into()), ..options(&i, &c.rows) };
        c.listings = vec![sale(1.0, &[], &["+10 to maximum Life"]), sale(2.0, &[], &[]), sale(3.0, &[], &["+99 to maximum Life"])];
        c.rest = vec!["a".into()];
        c.judge(json!("one"));
        c.arrange();
        assert_eq!(c.prices, [1.0, 2.0, 3.0]);
        assert_eq!(c.listings.iter().map(|l| l.divine.unwrap()).collect::<Vec<_>>(), [3.0, 1.0, 2.0]);
    }

    #[test]
    fn listings_at_hand_are_sorted_without_the_site() {
        let i = parse_clipboard(BOOTS).unwrap();
        let mut c = Check::scene(i.clone(), &json!({ "ilanlar": [] }));
        c.rows = rows(&i, &stats());
        c.options = options(&i, &c.rows);
        c.listings = vec![sale(1.0, &[], &["10% increased Movement Speed"]), sale(2.0, &[], &[]), sale(3.0, &[], &["30% increased Movement Speed"])];
        for (n, l) in c.listings.iter_mut().enumerate() {
            (l.ilvl, l.age, l.stock, l.lot) = ([70, 82, 75][n], Some([50, 90, 10][n]), Some([5, 1, 9][n]), [2, 1, 3][n]);
        }
        let speed = Sort::Mod("explicit.ms".into());
        // Nothing was asked yet.
        c.shown = None;
        assert!(!c.at_hand());
        c.shown = Some(c.question());
        let mut order = |s: &Sort, ters| {
            assert!(c.at_hand());
            c.sort_here(s.clone(), ters);
            assert_eq!(c.shown, Some(c.question()));
            c.listings.iter().map(|l| l.divine.unwrap() as u32).collect::<Vec<_>>()
        };
        assert_eq!((order(&Sort::Yeni, false), order(&Sort::Yeni, true)), (vec![3, 1, 2], vec![2, 1, 3]));
        assert_eq!((order(&Sort::Seviye, false), order(&Sort::Seviye, true)), (vec![2, 3, 1], vec![1, 3, 2]));
        // One without the modifier is last either way.
        assert_eq!((order(&speed, false), order(&speed, true)), (vec![3, 1, 2], vec![1, 3, 2]));
        assert_eq!((order(&Sort::Stok, false), order(&Sort::EnAz, false)), (vec![3, 1, 2], vec![2, 1, 3]));
        assert_eq!((order(&Sort::Fiyat, false), order(&Sort::Fiyat, true)), (vec![1, 2, 3], vec![3, 2, 1]));

        assert!(!c.partly_sorted());

        // With more on the site what is at hand is sorted all the same, and said to be only that.
        c.options = options(&i, &c.rows);
        c.rest = vec!["a".into()];
        c.shown = Some(c.question());
        assert!(!c.partly_sorted());
        c.sort_here(Sort::Yeni, false);
        assert_eq!(c.listings.iter().map(|l| l.divine.unwrap() as u32).collect::<Vec<_>>(), [3, 1, 2]);
        assert!(c.partly_sorted() && c.site_sorts() && c.shown != Some(c.question()));
        // More of them take their places, and the order they came in is whole again.
        let more = [c.listings.clone(), vec![Listing { age: Some(5), ..sale(4.0, &[], &[]) }]].concat();
        c.grow(more, vec!["b".into()]);
        assert_eq!(c.listings.iter().map(|l| l.divine.unwrap() as u32).collect::<Vec<_>>(), [4, 3, 1, 2]);
        c.sort_here(Sort::Fiyat, false);
        assert!(!c.partly_sorted() && c.shown == Some(c.question()));
        // The other way round, and an order the site does not know.
        c.sort_here(Sort::Fiyat, true);
        assert!(c.partly_sorted() && c.site_sorts());
        c.sort_here(Sort::Mod("pseudo.pseudo_total_life".into()), false);
        assert!(c.partly_sorted() && !c.site_sorts());
    }

    #[test]
    fn a_question_asked_before_is_answered_from_memory() {
        let i = parse_clipboard(BOOTS).unwrap();
        let fresh = || {
            let mut c = Check::scene(i.clone(), &json!({ "ilanlar": [] }));
            c.rows = rows(&i, &stats());
            c.options = options(&i, &c.rows);
            c
        };
        let mut c = fresh();
        c.listings = vec![sale(4.0, &[], &[])];
        c.link = Some("a".into());
        (c.shown, c.seen) = (Some(c.question()), 1000);
        let mut m = Memory::default();
        m.keep(&c, true);
        // On show already: only the button for it asks again.
        assert!(!m.recall(&mut c.clone(), false, true, 1010));
        assert!(m.recall(&mut c.clone(), false, false, 1010));
        // Another question, and back.
        let mut other = c.clone();
        other.options.fiyat = "divine".into();
        assert!(!m.recall(&mut other, false, false, 1010));
        other.shown = Some(other.question());
        other.listings.clear();
        other.options.fiyat.clear();
        assert!(m.recall(&mut other, false, false, 1010));
        assert_eq!((other.listings.len(), other.seen), (1, 1000));
        // The same item looked at anew.
        assert!(m.recall(&mut fresh(), true, false, 1100));
        assert!(!m.recall(&mut fresh(), true, false, 1120));
        // Filters loosened for one item are not put on another.
        c.loosened = true;
        m.keep(&c, true);
        assert!(m.recall(&mut fresh(), true, false, 1010));
        let mut twin = fresh();
        twin.item.item_level = 81;
        assert!(!m.recall(&mut twin, true, false, 1010));
    }

    #[test]
    fn a_broad_search_asks_for_less_than_the_quick_one() {
        let i = parse_clipboard(BOOTS).unwrap();
        let row = |n: usize| Row { id: format!("explicit.{n}"), text: String::new(), kind: "explicit".into(), tier: None, roll: None, value: Some(30.0), min: Some(27.0), max: None, on: true, range: None, twins: vec![] };
        let need = |n: usize, p| apply(&i, &(0..n).map(row).collect::<Vec<_>>(), p, 10.0).1.en_az;
        assert_eq!([1, 2, 3, 4, 5, 6].map(|n| need(n, Preset::Genis)), [None, Some(1), Some(2), Some(3), Some(3), Some(4)]);
        let same = |n: usize| same_as_quick(&i, &(0..n).map(row).collect::<Vec<_>>(), Preset::Genis, 10.0);
        assert_eq!([same(1), same(2), same(5)], [true, false, false]);
    }

    #[test]
    fn what_cannot_be_asked_is_put_right_or_named() {
        let i = parse_clipboard(BOOTS).unwrap();
        let mut r = rows(&i, &stats());
        let mut o = Options { en_az: Some(99), ..options(&i, &r) };
        tidy(&r, &mut o);
        assert_eq!(o.en_az, Some(3));
        assert_eq!(problem(&r), None);
        let n = r.iter().position(|r| r.on).unwrap();
        (r[n].min, r[n].max) = (Some(82.0), Some(10.0));
        assert_eq!(problem(&r), Some(Problem::MinOverMax(n)));
        // A line that is not searched for does no harm.
        r[n].on = false;
        assert_eq!(problem(&r), None);
        r.iter_mut().for_each(|r| r.on = false);
        tidy(&r, &mut o);
        assert_eq!(o.en_az, None);
    }

    #[test]
    fn only_the_first_search_prices_the_item_itself() {
        let i = parse_clipboard(BOOTS).unwrap();
        let mut c = Check::scene(i.clone(), &json!({ "ilanlar": [] }));
        c.listings = (1..=6).map(|n| sale(n as f64, &[], &[])).collect();
        c.start = json!("first");
        c.judge(json!("first"));
        assert_eq!(c.verdict(), c.estimate);
        assert!(c.verdict().is_some());
        c.judge(json!("changed by hand"));
        assert!(c.estimate.is_some() && c.verdict().is_none());
        c.judge(json!("first"));
        c.options.onayar = Preset::Taban;
        assert!(c.verdict().is_none());
        // Too few listings against a price list: the panel goes by the list, and so does the label.
        c.options.onayar = Preset::default();
        c.listings.truncate(2);
        c.judge(json!("first"));
        c.market = Some(Price { divine: 9.0, samples: 40, rough: true });
        assert!(c.verdict().is_none());
    }

    fn names() -> Bulk {
        Bulk::from_json(&json!({"result":[{"id":"Currency","entries":[
            {"id":"sep","text":"Orbs"},{"id":"regal","text":"Regal Orb"},{"id":"exalted","text":"Exalted Orb"},{"id":"sep","text":""}]},
            {"id":"Waystones","entries":[{"id":"waystone-15","text":"Waystone (Tier 15)"}]},{"id":"Misc","entries":[]}]}))
    }

    fn regal(stack: u32) -> Check {
        let i = parse_clipboard(&format!("Item Class: Stackable Currency\nRarity: Currency\nRegal Orb\n--------\nStack Size: {stack}/20\n")).unwrap();
        let mut c = Check::scene(i, &json!({ "ilanlar": [] }));
        c.bulk = names().id(&c.item);
        c
    }

    fn offer(seller: &str, pay: f64, currency: &str, lot: u32, stock: u32) -> Value {
        json!({"id": seller, "item": null, "listing": {"indexed": "2026-12-21T02:42:42+00:00",
            "account": {"name": seller, "online": {"league": "L"}},
            "offers": [{"exchange": {"currency": currency, "amount": pay, "whisper": "{0} Exalted Orb"},
                "item": {"currency": "regal", "amount": lot, "stock": stock, "whisper": "{0} Regal Orb"}}],
            "whisper": "@someone Hi, I'd like to buy your {0} for my {1} in L"}})
    }

    #[test]
    fn only_the_sites_own_names_lead_to_the_exchange() {
        let id = |text: &str| names().id(&parse_clipboard(text).unwrap());
        assert_eq!(regal(3).bulk.as_deref(), Some("regal"));
        assert_eq!(id("Item Class: Stackable Currency\nRarity: Currency\nOrbs\n"), None);
        assert_eq!(id("Item Class: Waystones\nRarity: Normal\nWaystone (Tier 15)\n--------\nItem Level: 80\n").as_deref(), Some("waystone-15"));
        assert_eq!(id("Item Class: Waystones\nRarity: Rare\nX Y\nWaystone (Tier 15)\n--------\nItem Level: 80\n"), None);
        // Unknown there: the price list's word is enough, as before.
        let mut c = regal(1);
        c.market = Some(Price { divine: 1.0, samples: 99, rough: false });
        assert!(c.worth_searching());
        c.bulk = None;
        assert!(!c.worth_searching());
    }

    #[test]
    fn the_exchange_is_asked_for_the_chosen_currency() {
        let o = regal(1).options;
        let ask = |want, odeme: &str, durum: &str| bulk_query(want, &Options { odeme: odeme.into(), durum: durum.into(), ..o.clone() })["query"].take();
        let q = ask("regal", "", "securable");
        assert_eq!((&q["have"], &q["want"], &q["status"]["option"]), (&json!(PAY), &json!(["regal"]), &json!("online")));
        let q = ask("regal", "divine", "any");
        assert_eq!((&q["have"], &q["status"]["option"]), (&json!(["divine"]), &json!("any")));
        // Nothing is paid with itself.
        assert_eq!(ask("exalted", "", "online")["have"], json!(["divine", "chaos"]));
        assert_eq!(ask("exalted", "exalted", "online")["have"], json!(["divine", "chaos"]));
        // Another currency is another question, for the memory too.
        let mut c = regal(1);
        let before = c.question();
        c.options.odeme = "chaos".into();
        assert_ne!(c.question(), before);
    }

    #[test]
    fn exchange_prices_are_for_one_piece() {
        // 200 exalted or 30 chaos make a divine.
        let market = Market::rates(&[("exalted", 0.005), ("chaos", 1.0 / 30.0), ("divine", 1.0)]);
        let mut found = vec![
            offer("lots", 499.0, "exalted", 100, 237),
            offer("bait", 1.0, "exalted", 1, 1),
            offer("empty", 100.0, "exalted", 100, 50),
            offer("other", 1.0, "chaos", 2, 60),
            offer("joke", 9999.0, "exalted", 1, 71),
            offer("me", 1.0, "exalted", 1, 500),
            offer("odd", 1.0, "shells", 1, 40),
        ];
        found.extend((0..5).map(|n| offer(&format!("s{n}"), 4.0, "exalted", 1, 40 + n)));
        // The same seller again, dearer.
        found.push(offer("s0", 5.0, "exalted", 1, 40));
        let mut c = regal(10);
        c.take_offers(found.iter(), "me", &market);
        let l = c.listings.iter().find(|l| l.seller == "lots").unwrap();
        assert_eq!((l.amount, l.unit, l.lot, l.stock, l.online), (499.0, 4.99, 100, Some(237), true));
        assert_eq!(l.whisper, "@someone Hi, I'd like to buy your 100 Regal Orb for my 499 Exalted Orb in L");
        assert_eq!((c.listings[0].seller.as_str(), c.listings.last().unwrap().seller.as_str()), ("bait", "odd"));
        // Five at 4 ex, one at 3.33 and one at 4.99; not the bait, the empty stock, or the joke.
        let e = c.estimate.unwrap();
        assert_eq!((e.samples, (e.divine * 200.0 * 100.0).round()), (7, 405.0));
        assert_eq!(c.prices.len(), 8);
        let used: Vec<&str> = c.listings.iter().zip(c.counted()).filter(|(_, on)| *on).map(|(l, _)| l.seller.as_str()).collect();
        assert_eq!(used, ["other", "s0", "s1", "s2", "s3", "s4", "lots"]);
        // Sellers ask more than the exchange pays, so the price list decides where it knows the item.
        c.market = Some(Price { divine: 0.03, samples: 99, rough: false });
        assert!(c.quick().is_none() && c.answers(&c.rows, &Options { odeme: "chaos".into(), ..c.options.clone() }));
        assert_eq!((c.best(), c.verdict()), (c.market, c.market));
        assert!(e.divine > 0.0);
        c.bulk = Some("divine".into());
        assert_eq!(c.verdict(), None);
    }

    #[test]
    fn the_cheapest_way_to_a_number_of_pieces() {
        let market = Market::rates(&[("divine", 1.0)]);
        let of = |list: &[(f64, u32, u32)]| {
            let found: Vec<Value> = list.iter().enumerate().map(|(n, (pay, lot, stock))| offer(&format!("s{n}"), *pay, "divine", *lot, *stock)).collect();
            let mut c = regal(1);
            c.take_offers(found.iter(), "", &market);
            move |want| c.buy(want).map(|b| (b.pieces, (b.divine * 100.0).round() / 100.0, b.from.iter().map(|(n, p)| (c.listings[*n].seller.clone(), *p)).collect::<Vec<_>>()))
        };
        let s = |n: usize, p: u32| (format!("s{n}"), p);
        // The cheapest seller only sells a hundred at a time.
        let buy = of(&[(100.0, 100, 500), (3.0, 1, 5), (4.0, 1, 9)]);
        assert_eq!(buy(7), Some((7, 23.0, vec![s(1, 5), s(2, 2)])));
        assert_eq!(buy(90), Some((100, 100.0, vec![s(0, 100)])));
        assert_eq!(buy(0), None);
        // More than there are: all of them.
        assert_eq!(buy(99_999).unwrap().0, 514);
        // One dear piece is cheaper than a second pack.
        assert_eq!(of(&[(10.0, 5, 50), (3.0, 1, 50)])(6), Some((6, 13.0, vec![s(0, 5), s(1, 1)])));
        // A pack too many is cheaper than single pieces.
        assert_eq!(of(&[(10.0, 5, 50), (3.0, 1, 50)])(9), Some((10, 20.0, vec![s(0, 10)])));
        // Less in stock than one lot.
        assert_eq!(of(&[(1.0, 10, 9)])(3), None);
        assert_eq!(Check::scene(parse_clipboard(BOOTS).unwrap(), &json!({ "ilanlar": [{}] })).buy(1), None);
    }

    #[test]
    fn one_seller_is_worth_a_little_more() {
        let market = Market::rates(&[("divine", 1.0)]);
        let of = |list: &[(f64, u32, u32)]| {
            let found: Vec<Value> = list.iter().enumerate().map(|(n, (pay, lot, stock))| offer(&format!("s{n}"), *pay, "divine", *lot, *stock)).collect();
            let mut c = regal(1);
            c.take_offers(found.iter(), "", &market);
            c
        };
        let plan = |c: &Check, want: u32| {
            let p = c.plan(want, false).unwrap();
            let from: Vec<(String, u32)> = p.buy.from.iter().map(|(n, k)| (c.listings[*n].seller.clone(), *k)).collect();
            (p.buy.pieces, (p.buy.divine * 100.0).round() / 100.0, from, p.cheapest_sellers, (p.cheapest_divine * 100.0).round() / 100.0)
        };
        let s = |n: usize, p: u32| (format!("s{n}"), p);
        // A hundred for 100, or for 105 and 106 from one.
        let two = |one: f64| of(&[(1.0, 1, 50), (1.0, 1, 50), (one, 1, 500)]);
        assert_eq!(plan(&two(1.05), 100), (100, 105.0, vec![s(2, 100)], 2, 100.0));
        // The player may still want the cheapest way, and both know of each other.
        let p = two(1.05).plan(100, true).unwrap();
        assert_eq!((p.buy.divine, p.buy.from.len(), p.fewest_sellers, p.fewest_divine), (100.0, 2, 1, 105.0));
        assert_eq!(plan(&two(1.051), 100), (100, 100.0, vec![s(0, 50), s(1, 50)], 2, 100.0));
        // Two instead of five, the dearest only giving what is missing.
        let five = of(&[(1.0, 1, 20), (1.0, 1, 20), (1.0, 1, 20), (1.0, 1, 20), (1.0, 1, 20), (1.02, 1, 60), (1.06, 1, 80)]);
        assert_eq!(plan(&five, 100), (100, 103.6, vec![s(5, 60), s(6, 40)], 5, 100.0));
        // One seller with too few is no plan, and neither are all together when more is wanted.
        assert_eq!(plan(&of(&[(1.0, 1, 50), (1.0, 1, 50), (1.0, 1, 99)]), 100).2.iter().map(|f| f.1).sum::<u32>(), 100);
        assert_eq!(plan(&two(1.05), 900), (600, 625.0, vec![s(0, 50), s(1, 50), s(2, 500)], 3, 625.0));
        // Large numbers are counted in steps and still never come out short.
        let many = of(&[(1.0, 1, 7001), (1.0, 1, 7002), (1.0, 1, 7003), (1.02, 7, 14_000), (1.03, 1, 8000)].map(|(p, l, s)| (p * l as f64, l, s)));
        let p = many.plan(21_001, false).unwrap();
        assert!(p.buy.pieces >= 21_001 && p.buy.from.len() == 2 && p.buy.divine <= p.cheapest_divine * EASE + 1e-6, "{p:?}");
        // The left out one has too few; that they only sell by the hundred is not why.
        let lots = of(&[(100.0, 100, 237), (1.02, 1, 900)]);
        let p = lots.plan(300, false).unwrap();
        assert_eq!(p.skipped.map(|x| (lots.listings[x.0].seller.clone(), x.1)), Some(("s0".into(), Skip::Short(200, 100))));
        // As many as asked for, but not all of them can be bought.
        assert_eq!(lots.plan(237, false).unwrap().skipped.map(|x| x.1), Some(Skip::Short(200, 100)));
        // Whole lots that do not fit.
        let lots = of(&[(100.0, 100, 900), (1.02, 1, 900)]);
        assert_eq!(lots.plan(150, false).unwrap().skipped.map(|x| x.1), Some(Skip::Lots(100)));
        assert_eq!(lots.plan(50, false).unwrap().skipped.map(|x| x.1), Some(Skip::Least(100)));
    }

    #[test]
    fn the_price_to_write_is_not_above_most_others() {
        let mut c = Check::scene(parse_clipboard(BOOTS).unwrap(), &json!({ "ilanlar": [] }));
        assert_eq!(c.cheaper(), None);
        c.listings = [24.0, 30.0, 30.0, 36.0, 46.0, 46.0, 61.0, 67.0, 91.0].iter().map(|ex| sale(ex / R.exalted, &[], &[])).collect();
        c.judge(json!("one"));
        assert_eq!((c.note(R, true).unwrap().text.as_str(), c.cheaper()), ("~price 46 exalted", Some(4)));
        // Listings in another order than the price are no part of the older estimate: nothing is claimed of them.
        c.listings.iter_mut().for_each(|l| l.counted = false);
        assert_eq!((c.cheaper(), c.uncounted()), (None, (0, 0)));
        // Bait is not counted, and 4.6 is written as 5.
        c.listings = [0.1, 4.2, 4.6, 4.8, 5.5, 4.4].iter().map(|d| sale(*d, &[], &[])).collect();
        c.judge(json!("one"));
        assert_eq!((c.estimate.map(|e| (e.divine, e.samples)), c.cheaper()), (Some((4.6, 5)), Some(4)));
        assert_eq!(c.uncounted(), (1, 0));
        c.listings = (0..14).map(|n| sale(1.0 + n as f64 * 0.01, &[], &[])).collect();
        c.judge(json!("one"));
        assert_eq!(c.uncounted(), (0, 4));
    }

    #[test]
    fn added_lines_survive_a_ready_made_search() {
        let i = parse_clipboard(BOOTS).unwrap();
        let first = rows(&i, &stats());
        let free = Row { id: free_places("prefix"), min: Some(2.0), kind: ADDED.into(), value: None, ..field("a", "b", "2 open", 0.0, true) };
        let (mut r, mut o) = apply(&i, &first, Preset::Taban, 10.0);
        assert_eq!(o.rarity, "normal");
        // A normal item has no modifiers, so with one asked for nothing could be found.
        add(&mut r, &mut o, free.clone());
        assert_eq!((o.rarity.as_str(), query(&i, &r, &o)["query"]["stats"][0]["filters"][0]["value"]["min"].as_f64()), ("nonunique", Some(2.0)));
        let (mut again, mut o) = apply(&i, &first, Preset::Taban, 10.0);
        keep_added(&r, &mut again, &mut o);
        assert_eq!((again.iter().filter(|r| r.on && r.id == free.id).count(), o.rarity.as_str()), (1, "nonunique"));
        // Where some lines may be missing the added one may not, and as many of the others are wanted as before.
        let line = |n: usize| Row { id: format!("explicit.{n}"), ..free.clone() };
        let mut r: Vec<Row> = (0..5).map(line).collect();
        let mut o = Options { en_az: Some(4), ..options(&i, &r) };
        add(&mut r, &mut o, free.clone());
        assert_eq!((o.en_az, o.must(&free.id)), (Some(5), true));
        remove(&mut r, &mut o, 5);
        assert_eq!((o.en_az, o.sart.len(), r.len()), (Some(4), 0, 5));
        // All of them stay all of them.
        o.en_az = Some(5);
        add(&mut r, &mut o, free);
        assert_eq!((o.en_az, o.sart.len()), (Some(6), 0));
    }

    #[test]
    fn a_unique_with_rolls_nobody_asked_for_is_trusted_less() {
        let item = parse_clipboard("Item Class: Rings\nRarity: Unique\nAndvarius\nGold Ring\n--------\nItem Level: 50\n--------\n{ Unique Modifier }\n62(50-70)% increased Rarity of Items found\n").unwrap();
        let l = |n: usize| json!({ "amount": 40 + n, "currency": "exalted", "divine": 0.13 + n as f64 * 0.001, "seller": format!("s{n}") });
        let mut c = Check::scene(item, &json!({ "ilanlar": (0..9).map(l).collect::<Vec<_>>(), "toplam": 9, "tahmin": 0.13 }));
        assert!(c.rolls_unasked(&c.rows));
        assert_eq!(c.span().unwrap().trust, Trust::Some);
        c.rows = apply(&c.item, &c.first, Preset::Birebir, 0.0).0;
        assert_eq!((c.rolls_unasked(&c.rows), c.span().unwrap().trust), (false, Trust::High));
    }

    #[test]
    fn selling_goes_with_the_cheapest_seller_but_not_below_the_exchange() {
        let market = Market::rates(&[("divine", 1.0)]);
        let mut c = regal(1);
        assert_eq!(c.selling(), None);
        let found: Vec<Value> = [(5.0, 100), (6.0, 90), (4.0, 1)].iter().enumerate().map(|(n, (pay, stock))| offer(&format!("s{n}"), *pay, "divine", 1, *stock)).collect();
        c.take_offers(found.iter(), "", &market);
        c.market = Some(Price { divine: 4.5, samples: 99, rough: false });
        // The one with a single piece is bait.
        assert_eq!(c.selling(), Some((5.0, false)));
        c.sort_here(Sort::Fiyat, true);
        assert_eq!(c.selling(), Some((5.0, false)));
        c.market = Some(Price { divine: 5.5, samples: 99, rough: false });
        assert_eq!(c.selling(), Some((5.5, true)));
    }

    #[test]
    fn modifiers_nobody_knows_are_named() {
        let of = |mods: &str| Check::new(1, parse_clipboard(&format!("Item Class: Rings\nRarity: Rare\nX Y\nGold Ring\n--------\nItem Level: 80\n--------\n{mods}")).unwrap(), &stats(), &Market::default(), Preset::Hizli, 10.0).unknown_mods();
        assert_eq!(of("{ Prefix Modifier \"A\" (Tier: 1) }\n+130 to maximum Life\n{ Suffix Modifier \"B\" (Tier: 1) }\nAllocates Something New\n(Reminder of what that is)\n"), ["Allocates Something New"]);
        assert!(of("{ Prefix Modifier \"A\" (Tier: 1) }\n+130 to maximum Life\n").is_empty());
        // The plain text does not tell modifiers from other lines.
        assert!(of("+130 to maximum Life\nA line of a poem\n").is_empty());
    }

    #[test]
    fn a_plan_says_what_is_dear_and_who_is_left_out() {
        let market = Market::rates(&[("divine", 1.0), ("exalted", 0.005)]);
        let of = |list: &[(f64, &str, u32, u32)]| {
            let found: Vec<Value> = list.iter().enumerate().map(|(n, (pay, unit, lot, stock))| offer(&format!("s{n}"), *pay, unit, *lot, *stock)).collect();
            let mut c = regal(1);
            c.take_offers(found.iter(), "", &market);
            c.market = Some(Price { divine: 0.02, samples: 99, rough: false });
            c
        };
        let seller = |c: &Check, n: usize| c.listings[n].seller.clone();
        let mut c = of(&[(4.0, "exalted", 1, 1430), (1.0, "divine", 40, 400), (16.7, "exalted", 1, 36_540), (300.0, "exalted", 100, 500), (20.0, "exalted", 10, 5)]);
        // 7: the seller of hundreds is left out, and so is the one who has too few for a trade.
        let p = c.plan(7, false).unwrap();
        assert_eq!((p.pay.len(), p.pay[0].amount, p.pay[0].currency.as_str(), p.dear), (1, 28.0, "exalted", 0));
        assert_eq!((p.cheapest_sellers, p.cheapest_divine), (1, p.buy.divine));
        assert_eq!(p.skipped.map(|s| (seller(&c, s.0), s.1)), Some(("s4".into(), Skip::Stock)));
        c.listings.retain(|l| l.seller != "s4");
        assert_eq!(c.plan(7, false).unwrap().skipped.map(|s| (seller(&c, s.0), s.1)), Some(("s3".into(), Skip::Least(100))));
        assert_eq!(c.plan(100, false).unwrap().skipped, None);
        // Paid in what each asks for.
        let p = c.plan(2330, false).unwrap();
        let paid: Vec<_> = p.pay.iter().map(|x| (seller(&c, x.listing), x.pieces, x.amount, x.currency.as_str())).collect();
        assert_eq!(paid, [("s3".into(), 500, 1500.0, "exalted"), ("s0".into(), 1430, 5720.0, "exalted"), ("s1".into(), 400, 10.0, "divine")]);
        assert_eq!(p.pay[1].whisper, "@someone Hi, I'd like to buy your 1430 Regal Orb for my 5720 Exalted Orb in L");
        // More than there is at the going price.
        let p = c.plan(5000, false).unwrap();
        assert_eq!((p.fair, p.dear, p.there, p.buy.pieces), (2330, 2670, 38_870, 5000));
        assert!((p.dear_divine - 2670.0 * 16.7 * 0.005).abs() < 1e-6);
        // What is short is the stock, not a limit of ours.
        assert_eq!(c.plan(99_999, false).unwrap().buy.pieces, 38_870);
        assert_eq!(c.plan(20_000, false).unwrap().buy.pieces, 20_000);
        // Someone who is away is no seller, unless asked for.
        c.listings.iter_mut().filter(|l| l.seller == "s2").for_each(|l| l.online = false);
        assert_eq!((c.plan(5000, false).unwrap().buy.pieces, c.plan(5000, false).unwrap().there), (2330, 2330));
        c.options.durum = "any".into();
        assert_eq!(c.plan(5000, false).unwrap().buy.pieces, 5000);
    }

    #[test]
    fn least_values_are_whole_and_stay_in_their_tier() {
        let row = |v: f64, range: Option<(f64, f64)>, tier: Option<&str>| Row { id: "explicit.x".into(), text: "#% x".into(), kind: "explicit".into(), tier: tier.map(String::from), range, ..field("a", "b", "", v, true) };
        let min = |v, range, tier| least(&row(v, range, tier), 10.0).unwrap();
        assert_eq!([min(12.0, None, None), min(-14.0, None, None), min(1.0, None, None), min(62.0, None, None)], [11.0, -15.0, 1.0, 55.0]);
        // Parts of one where the modifier has them.
        assert_eq!([min(4.5, None, None), min(5.0, Some((4.5, 5.9)), None)], [4.05, 4.5]);
        assert_eq!([min(38.0, Some((36.0, 40.0)), Some("S2")), min(45.0, Some((36.0, 45.0)), Some("S2"))], [36.0, 40.0]);
        // What a unique rolls has no tier below it, and quality can lift a value out of its range.
        assert_eq!([min(38.0, Some((36.0, 40.0)), None), min(-14.0, Some((-14.0, -10.0)), Some("P3"))], [34.0, -14.0]);
    }

    #[test]
    fn a_tier_stands_for_its_sum() {
        let named = |id: &str, text: &str, kind: &str| Row { id: id.into(), text: text.into(), kind: kind.into(), ..field("a", "b", "", 50.0, true) };
        let all = || vec![named("pseudo.pseudo_total_elemental_resistance", "", "toplam"), named("pseudo.pseudo_total_life", "", "toplam"), named("explicit.l", "+82 to maximum Life", "explicit"), named("explicit.f", "+38% to Fire Resistance", "explicit"), named("explicit.m", "+38 to maximum Mana", "explicit")];
        let on = |n: usize| {
            let mut r = all();
            r[n].on = false;
            r[n].max = Some(100.0);
            pick_tier(&mut r, n, &Step { tier: 1, ilvl: 80, range: (120.0, 129.0), here: false });
            assert_eq!((r[n].min, r[n].max, r[n].on), (Some(120.0), None, true));
            (r[0].on, r[1].on)
        };
        assert_eq!([on(2), on(3), on(4)], [(true, false), (false, true), (true, true)]);
    }

    #[test]
    fn a_waystone_is_searched_by_what_it_gives() {
        let list = Stats::from_json(&json!({"result":[{"entries":[{"id":"explicit.res","text":"#% Monster Elemental Resistances"}]}]}));
        let on = |props: &str| {
            let w = parse_clipboard(&format!("Item Class: Waystones\nRarity: Rare\nX Y\nWaystone (Tier 15)\n--------\n{props}--------\nItem Level: 80\n--------\n+30% Monster Elemental Resistances\n")).unwrap();
            let r = rows(&w, &list);
            assert!(r.iter().any(|r| r.id == "explicit.res"));
            r.into_iter().filter(|r| r.on).map(|r| r.id).collect::<Vec<_>>()
        };
        assert_eq!(on("Item Rarity: +12% (augmented)\nPack Size: +20% (augmented)\nMonster Rarity: +9% (augmented)\nWaystone Drop Chance: +95% (augmented)\n"), ["alan:map_filters/map_iir", "alan:map_filters/map_packsize", "alan:map_filters/map_bonus"]);
        // One that gives nothing is one of its tier.
        assert!(on("Revives Available: 3\n").is_empty());
    }

    #[test]
    fn chosen_modifiers_can_be_a_must() {
        let i = parse_clipboard(BOOTS).unwrap();
        let mut r = rows(&i, &stats());
        r.iter_mut().for_each(|r| r.on = !r.id.starts_with("alan:"));
        let all = chosen(&r);
        let ask = |o: &Options| query(&i, &r, o)["query"]["stats"].take();
        let mut o = Options { en_az: Some(2), ..options(&i, &r) };
        assert_eq!((ask(&o).as_array().unwrap().len(), &ask(&o)[0]["type"], &ask(&o)[0]["value"]["min"]), (1, &json!("count"), &json!(2)));
        let ids: Vec<String> = r.iter().filter(|r| r.on).map(|r| r.id.clone()).collect();
        o.toggle_must(&ids[0]);
        let s = ask(&o);
        assert_eq!((&s[0]["type"], &s[0]["filters"][0]["id"], &s[1]["value"]["min"], s[1]["filters"].as_array().unwrap().len()), (&json!("and"), &json!(ids[0]), &json!(1), all - 1));
        // As many musts as are wanted: the rest does not matter.
        o.toggle_must(&ids[1]);
        assert_eq!(ask(&o).as_array().unwrap().len(), 1);
        // All wanted: a must changes nothing.
        assert_eq!(ask(&Options { en_az: None, ..o.clone() }), ask(&Options { en_az: None, sart: vec![], ..o.clone() }));
        // Fewer than the musts cannot be asked for, and a line switched off is none.
        o.en_az = Some(1);
        tidy(&r, &mut o);
        assert_eq!(o.en_az, Some(2));
        r.iter_mut().filter(|r| r.id == ids[0]).for_each(|r| r.on = false);
        tidy(&r, &mut o);
        assert_eq!(o.sart, [ids[1].clone()]);
        o.toggle_must(&ids[1]);
        assert!(o.sart.is_empty());
    }

    #[test]
    fn free_places_are_told_only_when_sure() {
        let of = |rarity: &str, class: &str, base: &str, mods: &str, end: &str| {
            open_affixes(&parse_clipboard(&format!("Item Class: {class}\nRarity: {rarity}\nX Y\n{base}\n--------\nItem Level: 80\n--------\n{mods}{end}")).unwrap())
        };
        let (p, s) = ("{ Prefix Modifier \"A\" (Tier: 1) }\n+130 to maximum Life\n", "{ Desecrated Suffix Modifier \"B\" (Tier: 2) }\n+40% to Fire Resistance\n+5 to Strength\n");
        let two = format!("{p}{s}");
        assert_eq!(of("Rare", "Rings", "Gold Ring", &two, ""), Some((2, 2)));
        assert_eq!(of("Rare", "Rings", "Gold Ring", &format!("{p}{p}{p}{s}"), ""), Some((0, 2)));
        assert_eq!(of("Rare", "Jewels", "Ruby", &two, ""), Some((1, 1)));
        // More than there can be, a corrupted one, one that says so itself, the plain text, a unique.
        assert_eq!(of("Rare", "Jewels", "Ruby", &p.repeat(3), ""), None);
        assert_eq!(of("Rare", "Rings", "Gold Ring", &two, "--------\nCorrupted\n"), None);
        assert_eq!(of("Rare", "Rings", "Gold Ring", &format!("{{ Implicit Modifier }}\n+1 Suffix Modifier allowed\n{two}"), ""), None);
        assert_eq!(of("Rare", "Rings", "Gold Ring", "+130 to maximum Life\n", ""), None);
        assert_eq!(of("Unique", "Rings", "Gold Ring", &two, ""), None);
    }

    #[test]
    fn a_unique_as_a_base_is_neither_named_nor_unique() {
        let u = parse_clipboard("Item Class: Rings\nRarity: Unique\nAndvarius\nGold Ring\n--------\nItem Level: 80\n").unwrap();
        let (r, o) = apply(&u, &rows(&u, &stats()), Preset::Taban, 10.0);
        let q = &query(&u, &r, &o)["query"];
        assert_eq!((&q["name"], &q["type"], &q["filters"]["type_filters"]["filters"]["rarity"]["option"]), (&Value::Null, &json!("Gold Ring"), &json!("normal")));
        assert_eq!(q["filters"]["type_filters"]["filters"]["ilvl"]["min"], 80.0);
    }

    #[test]
    fn an_old_price_stands_in_for_none() {
        let mut c = Check::scene(parse_clipboard(BOOTS).unwrap(), &json!({ "ilanlar": [] }));
        assert_eq!(c.guess(), None);
        c.stash = Some(0.5);
        assert_eq!(c.guess(), Some(Guess { divine: 0.5, at: None }));
        c.past = vec![(5, 1.0), (9, 2.0), (7, 3.0)];
        assert_eq!(c.guess(), Some(Guess { divine: 2.0, at: Some(9) }));
        c.market = Some(Price { divine: 9.0, samples: 40, rough: true });
        assert_eq!(c.guess(), None);
    }

    #[test]
    fn only_what_is_surely_poor_looks_cheap() {
        let of = |rarity: &str, mods: &[(&str, &str)], end: &str| {
            let mods: String = mods.iter().map(|(tier, text)| if tier.is_empty() { format!("{text}\n") } else { format!("{{ Prefix Modifier \"A\" (Tier: {tier}) }}\n{text}\n") }).collect();
            looks_cheap(&parse_clipboard(&format!("Item Class: Rings\nRarity: {rarity}\nX Y\nGold Ring\n--------\nItem Level: 80\n--------\n{mods}{end}")).unwrap())
        };
        let (life, fire) = ("+50 to maximum Life", "+20% to Fire Resistance");
        // Points: 5 for a second tier, 3 for a third, 1 for a fourth.
        assert!(of("Rare", &[("2", life), ("4", fire)], ""));
        assert!(!of("Rare", &[("2", life), ("3", fire)], ""));
        assert!(of("Magic", &[("5", life)], "") && of("Rare", &[("9", life)], ""));
        // One best tier, even of something of no use, or what sells at any tier.
        assert!(!of("Rare", &[("1", life)], "") && !of("Rare", &[("1", "+9 to Accuracy Rating")], ""));
        assert!(!of("Rare", &[("5", "+1 to Level of all Minion Skills")], "") && !of("Magic", &[("5", "8% increased Rarity of Items found")], ""));
        // Not known well enough, corrupted, or of another kind.
        assert!(!of("Rare", &[("", life)], "") && !of("Rare", &[("5", life)], "--------\nCorrupted\n") && !of("Unique", &[("5", life)], ""));
        assert!(!of("Rare", &[], "") && !of("Rare", &[("5", life)], "--------\nUnidentified\n"));
    }

    #[test]
    fn small_stocks_are_normal_for_dear_things() {
        let market = Market::rates(&[("divine", 1.0)]);
        let found: Vec<Value> = (0..5).map(|n| offer(&format!("s{n}"), 4.0, "divine", 1, 1 + n % 3)).collect();
        let mut c = regal(1);
        c.take_offers(found.iter(), "", &market);
        assert_eq!(c.estimate.map(|e| (e.divine, e.samples)), Some((4.0, 5)));
    }

    const R: Rates = Rates { exalted: 200.0, chaos: 30.0 };

    #[test]
    fn a_stack_note_is_never_worth_more_than_the_stack() {
        let n = |ex: f64, stack| stack_note(ex / 200.0, stack, R, true).map(|n| (n.text, n.pieces, n.amount));
        let is = |text: &str, pieces, amount| Some((text.to_string(), pieces, amount));
        assert_eq!(n(0.61, 7), is("~price 3/5 exalted", 5, 3));
        assert_eq!(n(5.0, 7), is("~price 5 exalted", 1, 5));
        assert_eq!(n(4.99, 100), is("~price 5 exalted", 1, 5));
        // 58 make a divine.
        for stack in [58, 100] {
            assert_eq!(n(200.0 / 58.0, stack), is("~price 1/58 divine", 58, 1));
        }
        let few = stack_note(1.0 / 58.0, 57, R, false).unwrap();
        assert_eq!(few.currency, "exalted");
        assert!(few.pieces <= 57 && few.text.starts_with("~b/o ") && (few.amount as f64 / few.pieces as f64 / (200.0 / 58.0) - 1.0).abs() < 0.01);
        // The whole stack does not come to one exalted.
        assert_eq!(n(0.1, 7), None);
        assert_eq!((n(f64::NAN, 7), n(0.0, 7), n(-1.0, 7)), (None, None, None));
    }

    #[test]
    fn notes_are_only_written_where_they_are_right() {
        let mut c = Check::scene(parse_clipboard(BOOTS).unwrap(), &json!({ "tahmin": 0.15, "ilanlar": [{}] }));
        assert_eq!(c.note(R, true), Some(Note { text: "~price 30 exalted".into(), pieces: 1, amount: 30, currency: "exalted" }));
        c.estimate = Some(Price { divine: 0.004, samples: 8, rough: false });
        assert_eq!(c.note(R, true), None);
        // Everyone asks 1 exalted, one a little less.
        c.estimate = Some(Price { divine: 0.97 / 200.0, samples: 8, rough: false });
        assert_eq!(c.note(R, true).map(|n| n.text).as_deref(), Some("~price 1 exalted"));
        let mut c = regal(7);
        c.market = Some(Price { divine: 0.025, samples: 99, rough: false });
        // Until both forms were tried in the game.
        assert_eq!(c.note(R, true).is_some(), STACK_NOTES);
        c.item.stack = 1;
        assert_eq!(c.note(R, false).unwrap().text, "~b/o 5 exalted");
    }

    #[test]
    fn an_old_price_is_known_as_such() {
        let i = parse_clipboard(BOOTS).unwrap();
        let mut c = Check::scene(i.clone(), &json!({ "tahmin": 0.2, "ilanlar": [{}] }));
        let (rows, o) = (c.rows.clone(), c.options.clone());
        assert!(c.answers(&rows, &o));
        assert!(c.answers(&rows, &Options { sira: Sort::Seviye, ..o.clone() }));
        assert!(!c.answers(&rows, &Options { corrupted: "evet".into(), ..o.clone() }));
        let mut other = rows.clone();
        other.iter_mut().find(|r| r.on).unwrap().min = Some(1.0);
        assert!(!c.answers(&other, &o));
        // A line that is off is not part of the question.
        let mut off = rows.clone();
        off.iter_mut().find(|r| !r.on).unwrap().min = Some(1.0);
        assert!(c.answers(&off, &o));
        // The new search failed: the lines are the new ones, the price is not.
        c.rows = other;
        c.error = Some("x".into());
        assert!(!c.answers(&c.rows, &c.options));
        // A price list does not depend on the search.
        c.estimate = None;
        c.market = Some(Price { divine: 1.0, samples: 99, rough: false });
        assert!(c.answers(&c.rows, &c.options));
        assert!(!Check::scene(i, &json!({ "tahmin": 0.2, "eski": true })).answers(&rows, &o));
        // The same for the exchange.
        let mut c = regal(7);
        c.asked = c.asks(&c.rows, &c.options);
        c.estimate = Some(Price { divine: 0.1, samples: 8, rough: false });
        assert!(c.answers(&c.rows, &c.options));
        assert!(!c.answers(&c.rows, &Options { odeme: "chaos".into(), ..c.options.clone() }));
    }

    #[test]
    fn a_quick_sale_never_asks_for_more() {
        // Seen in the game: 33 ex estimated, many listings at 34 ex.
        let item = item::parse_clipboard("Item Class: Belts\nRarity: Rare\nSoul Lock\nRawhide Belt\n--------\nItem Level: 81\n").unwrap();
        let l = serde_json::json!({ "amount": 3, "currency": "chaos", "divine": 34.0 / 300.0 });
        let mut c = Check::scene(item, &serde_json::json!({ "ilanlar": vec![l; 9], "toplam": 9, "tahmin": 32.9 / 300.0 }));
        c.estimate = Some(Price { divine: 32.9 / 300.0, samples: 9, rough: false });
        let r = Rates { exalted: 300.0, chaos: 27.0 };
        assert_eq!(c.note(r, true).unwrap().amount, 33);
        assert!(c.quick_note(r).is_none(), "{:?}", c.quick_note(r));
    }

    #[test]
    fn a_quick_sale_does_not_follow_bait() {
        let q = |v: &[f64]| {
            let mut c = Check::scene(parse_clipboard(BOOTS).unwrap(), &json!({}));
            c.prices = v.to_vec();
            c.quick()
        };
        assert_eq!(q(&[24.0, 30.0, 33.0, 35.0, 40.0]), Some((24.0, false)));
        assert_eq!(q(&[20.0, 30.0, 31.0, 32.0, 40.0]), Some((30.0, true)));
        // Two steps up, but not past where most of them begin.
        assert_eq!(q(&[14.0, 20.0, 30.0, 31.0, 32.0, 33.0]), Some((20.0, true)));
        // Two that back each other, both far too cheap.
        assert_eq!(q(&[10.0, 11.0, 30.0, 31.0, 32.0]), Some((30.0, true)));
        // Never above where most of them begin.
        let (v, _) = q(&[10.0, 14.0, 20.0, 28.0, 29.0]).unwrap();
        assert!(v <= span(vec![10.0, 14.0, 20.0, 28.0, 29.0], false).unwrap().low);
        assert_eq!((q(&[1.0, 2.0]), q(&[])), (None, None));
    }

    #[test]
    fn quality_and_sockets_can_always_be_asked_for() {
        let i = parse_clipboard(BOOTS).unwrap();
        let r = rows(&i, &stats());
        let get = |r: &[Row], id: &str| r.iter().find(|r| r.id.ends_with(id)).map(|r| (r.min, r.on));
        assert_eq!((get(&r, "/quality"), get(&r, "/rune_sockets")), (Some((Some(0.0), false)), Some((Some(0.0), false))));
        let fine = parse_clipboard(&BOOTS.replace("Energy Shield: 120", "Quality: +18% (augmented)\nEnergy Shield: 120").replace("Item Level: 80", "Sockets: S S \n--------\nItem Level: 80")).unwrap();
        // As it is, not a tenth below, in every way of searching.
        for preset in [Preset::Hizli, Preset::Genis] {
            let r = apply(&fine, &rows(&fine, &stats()), preset, 10.0).0;
            assert_eq!((get(&r, "/quality"), get(&r, "/rune_sockets")), (Some((Some(18.0), false)), Some((Some(2.0), false))));
        }
        let ring = parse_clipboard("Item Class: Rings\nRarity: Rare\nX Y\nGold Ring\n--------\nItem Level: 80\n").unwrap();
        assert_eq!(get(&rows(&ring, &stats()), "/quality"), None);
        let row = |id: &str| r.iter().find(|r| r.id.ends_with(id)).unwrap().clone();
        let l = sale(1.0, &[("Energy Shield", "100"), ("Quality", "+20%"), ("Sockets", "S S")], &[]);
        assert_eq!((l.value_of(&row("/quality")), l.value_of(&row("/rune_sockets"))), (Some(20.0), Some(2.0)));
        let l = sale(1.0, &[("Energy Shield", "100")], &[]);
        assert_eq!((l.value_of(&row("/quality")), l.value_of(&row("/rune_sockets"))), (Some(0.0), Some(0.0)));
        assert_eq!(sale(1.0, &[], &[]).value_of(&row("/quality")), None);
    }

    #[test]
    fn small_percentages_are_loosened_and_levels_are_not() {
        let stats = Stats::from_json(&json!({"result":[{"entries":[{"id":"explicit.chaos","text":"#% to Chaos Resistance"},{"id":"explicit.lvl","text":"# to Level of all Minion Skills"}]}]}));
        let i = parse_clipboard("Item Class: Rings\nRarity: Rare\nX Y\nGold Ring\n--------\nItem Level: 80\n--------\n+10% to Chaos Resistance\n+3 to Level of all Minion Skills\n").unwrap();
        let min = |r: &[Row]| (r.iter().find(|r| r.id == "explicit.chaos").unwrap().min, r.iter().find(|r| r.id == "explicit.lvl").unwrap().min);
        let first = rows(&i, &stats);
        assert_eq!(min(&first), (Some(9.0), Some(3.0)));
        assert_eq!(min(&apply(&i, &first, Preset::Hizli, 10.0).0), (Some(9.0), Some(3.0)));
    }

    #[test]
    fn a_summary_says_how_many() {
        let mut c = regal(7);
        c.market = Some(Price { divine: 0.00305, samples: 99, rough: false });
        assert_eq!(c.summary(R), "7 Regal Orb: 4.3 ex (tanesi 0.61 ex)");
        c.item.stack = 1;
        assert_eq!(c.summary(R), "Regal Orb: <0.01 div / 0.61 ex");
    }

    #[test]
    fn a_scene_is_built_like_a_real_check() {
        let text = "Item Class: Rings\nRarity: Rare\nX Y\nAmethyst Ring\n--------\nItem Level: 81\n--------\n{ Prefix Modifier \"Robust\" (Tier: 3) — Life }\n+92(80-99) to maximum Life\n{ Suffix Modifier \"of the Volcano\" (Tier: 2) — Elemental, Fire, Resistance }\n+36(36-40)% to Fire Resistance\n";
        let old = json!([{"id":"explicit.xElle","text":"Elle","kind":"toplam","tier":null,"roll":0.6,"value":1,"min":1,"max":null,"on":true}]);
        let sold = json!({ "divine": 0.1, "mods": [["+88 to maximum Life", "P3"], ["+36% to Fire Resistance", "S2"], ["+31% to Lightning Resistance", "S3"]] });
        let c = Check::scene(parse_clipboard(text).unwrap(), &json!({ "satirlar": old, "tahmin": 0.16, "toplam": 231, "ilanlar": [sold] }));
        assert!(c.rows.iter().all(|r| r.text != "Elle") && c.rows.iter().any(|r| r.id.ends_with("/ilvl")));
        let row = |id: &str| c.rows.iter().find(|r| r.id.contains(id)).unwrap();
        assert_eq!(c.listings[0].value_of(row("pseudo_total_elemental_resistance")), Some(67.0));
        let rolls: Vec<_> = c.rows.iter().filter_map(|r| r.roll).map(|r| (r * 100.0).round()).collect();
        assert_eq!(rolls, [63.0, 0.0]);
        assert!(c.answers(&c.rows, &c.options) && c.rest.len() == 99);
        let c = Check::scene(c.item.clone(), &json!({ "aranmadi": true, "piyasa": 0.4 }));
        assert!(c.link.is_none() && c.rest.is_empty() && c.answers(&c.rows, &c.options));
    }

    #[test]
    fn listing_time() {
        assert_eq!(parse_time("1970-01-02T00:00:05Z"), Some(86405));
        assert_eq!(parse_time("2026-12-21T18:35:36Z"), Some(1797878136));
    }

    #[test]
    fn presets() {
        let i = parse_clipboard("Item Class: Boots\nRarity: Rare\nX Y\nFeathered Sandals\n--------\nEnergy Shield: 120 (augmented)\n--------\nItem Level: 80\n--------\n30% increased Movement Speed\n+90 to maximum Life\n+40% to Fire Resistance\n+35% to Cold Resistance\n+100 to Stun Threshold\n").unwrap();
        let first = rows(&i, &stats());
        let (quick, o) = apply(&i, &first, Preset::Hizli, 10.0);
        assert_eq!((&quick, o.onayar), (&first, Preset::Hizli));
        let (exact, o) = apply(&i, &first, Preset::Birebir, 10.0);
        let on: Vec<_> = exact.iter().filter(|r| r.on).map(|r| (r.id.as_str(), r.min.unwrap())).collect();
        assert_eq!(on, [("explicit.ms", 30.0), ("explicit.life", 90.0), ("explicit.fire", 40.0), ("explicit.cold", 35.0), ("explicit.stun", 100.0)]);
        assert!(o.en_az.is_none() && o.taban);
        let (broad, o) = apply(&i, &first, Preset::Genis, 30.0);
        assert_eq!(broad.iter().find(|r| r.id == "explicit.ms").unwrap().min, Some(21.0));
        assert_eq!(o.en_az, Some(2));
        let (base, o) = apply(&i, &first, Preset::Taban, 10.0);
        let q = &query(&i, &base, &o)["query"];
        assert_eq!((&q["type"], &q["filters"]["type_filters"]["filters"]["ilvl"]["min"]), (&json!("Feathered Sandals"), &json!(80.0)));
        assert_eq!((&q["filters"]["type_filters"]["filters"]["rarity"]["option"], &q["stats"][0]["filters"]), (&json!("normal"), &json!([])));
        let wide = wider_base(&o).unwrap();
        assert_eq!(query(&i, &base, &wide)["query"]["filters"]["type_filters"]["filters"]["rarity"]["option"], "nonunique");
        // Once is all, and only for this search.
        assert_eq!((wider_base(&wide), wider_base(&apply(&i, &first, Preset::Hizli, 10.0).1)), (None, None));
        // There are no jewels without modifiers.
        let jewel = parse_clipboard("Item Class: Jewels\nRarity: Rare\nX Y\nRuby\n--------\nItem Level: 80\n").unwrap();
        assert_eq!(apply(&jewel, &rows(&jewel, &stats()), Preset::Taban, 10.0).1.rarity, "nonunique");
        assert_eq!(family(&i), "zirh");
    }

    #[test]
    fn spans() {
        let s = span(vec![1.0, 1.1, 1.2, 1.2, 1.3, 1.3, 1.4, 1.4, 0.01, 90.0], false).unwrap();
        assert_eq!((s.used, s.trust, s.low, s.high), (8, Trust::High, 1.1, 1.4));
        assert_eq!(span(vec![1.0, 2.0, 2.0, 2.4], false).unwrap().trust, Trust::Some);
        assert_eq!(span(vec![1.0, 1.0], false).unwrap().trust, Trust::Low);
        assert_eq!(span(vec![0.0, f64::NAN], false), None);
    }

    #[test]
    fn notes() {
        let r = Rates { exalted: 300.0, chaos: 27.0 };
        let n = |d: f64| note(d, r, true).unwrap();
        assert_eq!([n(12.4), n(3.05), n(1.4), n(0.1), n(0.0001)], ["~price 12 divine", "~price 3 divine", "~price 420 exalted", "~price 30 exalted", "~price 1 exalted"]);
        // From three divines on whole ones, below as close as exalted come.
        assert_eq!([n(4.6), n(3.49), n(3.5), n(3.0), n(2.7), n(2.5)], ["~price 5 divine", "~price 3 divine", "~price 4 divine", "~price 3 divine", "~price 810 exalted", "~price 750 exalted"]);
        // Something clearly dearer is never written cheaper.
        let worth = |d: f64| whole_price(d, r).map(|(n, u)| n as f64 * if u == "divine" { 300.0 } else { 1.0 }).unwrap();
        assert!((110..2000).map(|i| i as f64 / 100.0).all(|d| worth(d) <= worth(d + 0.12)));
        assert_eq!(note(2.0, r, false).unwrap(), "~b/o 2 divine");
        assert_eq!((note(0.0, r, true), note(f64::NAN, r, true)), (None, None));
    }
}
