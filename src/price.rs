//! Fiyatlama: toplu piyasa verisi (poe.ninja) + trade sitesindeki ilanlar.

use crate::config::Source;
use crate::data::{self, Stats};
use crate::item::{Item, Rarity};
use crate::net::Net;
use anyhow::{anyhow, bail, Result};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::HashMap;

const NINJA: &str = "https://poe.ninja/poe2/api/economy";
const EXCHANGE: [&str; 14] = [
    "Currency", "Fragments", "Runes", "Essences", "SoulCores", "Idols", "UncutGems", "Abyss", "Ritual",
    "Delirium", "Breach", "Expedition", "LineageSupportGems", "Verisium",
];
const UNIQUES: [&str; 8] = [
    "UniqueWeapons", "UniqueArmours", "UniqueAccessories", "UniqueFlasks", "UniqueJewels", "UniqueCharms",
    "UniqueTablets", "UniqueSanctumRelics",
];

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq)]
pub struct Price {
    /// Value of one unit, in Divine Orbs.
    pub divine: f64,
    /// Listings behind the number; under 3 is shown as approximate.
    pub samples: u32,
    /// Only a price list's word for a unique, whose rolls and sellers it does not know.
    #[serde(default)]
    pub rough: bool,
}

impl Price {
    /// Whether to show it as approximate.
    pub fn approx(&self) -> bool {
        self.rough || self.samples < 3
    }
}

/// A line of the market list.
#[derive(Clone, Debug, Serialize)]
pub struct Entry {
    pub id: String,
    pub name: String,
    pub cat: &'static str,
    pub image: String,
    pub divine: f64,
    /// Change over the last week in percent, and its course.
    pub change: Option<f64>,
    pub spark: Vec<Option<f64>>,
    /// Divines traded, or number of listings for uniques.
    pub volume: f64,
    /// Base type of a unique.
    pub base: Option<String>,
}

struct Unique {
    base: String,
    corrupted: bool,
    divine: f64,
    listings: u32,
}

/// Market snapshot used for instant prices and currency conversion.
#[derive(Default)]
pub struct Market {
    by_id: HashMap<String, f64>,
    by_name: HashMap<String, f64>,
    uniques: HashMap<String, Vec<Unique>>,
    pub entries: Vec<Entry>,
    pub exalted_per_divine: f64,
    pub chaos_per_divine: f64,
}

impl Market {
    pub fn load(net: &Net, league: &str) -> Result<Market> {
        let mut m = Market {
            by_id: HashMap::new(),
            by_name: HashMap::new(),
            uniques: HashMap::new(),
            entries: vec![],
            exalted_per_divine: 0.0,
            chaos_per_divine: 0.0,
        };
        let exchange = EXCHANGE.iter().map(|t| (*t, "exchange/current/overview"));
        let all: Vec<_> = exchange.chain(UNIQUES.iter().map(|t| (*t, "stash/current/item/overview"))).collect();
        // Price checks wait for this, so a few lists are read at a time.
        for part in all.chunks(5) {
            let got: Vec<_> = std::thread::scope(|s| {
                let ask = |(t, path): (&'static str, &str)| net.get_json(&format!("{NINJA}/{path}"), &[("league", league), ("type", t)]);
                let running: Vec<_> = part.iter().map(|p| s.spawn(move || ask(*p))).collect();
                running.into_iter().map(|r| r.join().unwrap_or_else(|_| Err(anyhow!("{}", crate::lang::t("beklenmeyen yanıt", "unexpected answer"))))).collect()
            });
            for ((t, path), res) in part.iter().zip(got) {
                match res {
                    Ok(v) if path.starts_with("exchange") => m.add_exchange(&v, t),
                    Ok(v) => m.add_uniques(&v, t),
                    Err(e) if *t == "Currency" => return Err(e),
                    Err(e) => eprintln!("poe.ninja {t}: {e}"),
                }
            }
        }
        if m.exalted_per_divine <= 0.0 || m.chaos_per_divine <= 0.0 {
            bail!(tf!("'{league}' ligi için exalted/chaos kuru bulunamadı", "no exalted/chaos rate found for league '{league}'"));
        }
        Ok(m)
    }

    fn add_exchange(&mut self, v: &Value, cat: &'static str) {
        let Some(unit) = unit(v) else { return };
        // How many of a currency one divine buys; rates are per one unit of the primary one.
        let core = &v["core"];
        let per = |id: &str| if core["primary"] == id { Some(1.0 / unit) } else { core["rates"][id].as_f64().map(|r| r / unit) };
        self.exalted_per_divine = per("exalted").unwrap_or(self.exalted_per_divine);
        self.chaos_per_divine = per("chaos").unwrap_or(self.chaos_per_divine);
        let images: HashMap<&str, &str> =
            v["items"].as_array().into_iter().flatten().filter_map(|i| Some((i["id"].as_str()?, i["image"].as_str()?))).collect();
        let names: HashMap<&str, &str> = v["items"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|i| Some((i["id"].as_str()?, i["name"].as_str()?)))
            .collect();
        for l in v["lines"].as_array().into_iter().flatten() {
            let (Some(id), Some(val)) = (l["id"].as_str(), l["primaryValue"].as_f64().map(|v| v * unit)) else { continue };
            self.by_id.insert(id.into(), val);
            if let Some(n) = names.get(id) {
                self.by_name.insert(n.to_lowercase(), val);
                self.entries.push(Entry {
                    id: id.into(),
                    name: (*n).into(),
                    cat,
                    image: images.get(id).copied().unwrap_or("").into(),
                    divine: val,
                    change: l["sparkline"]["totalChange"].as_f64(),
                    spark: spark(l),
                    volume: l["volumePrimaryValue"].as_f64().unwrap_or(0.0) * unit,
                    base: None,
                });
            }
        }
    }

    fn add_uniques(&mut self, v: &Value, cat: &'static str) {
        let Some(unit) = unit(v) else { return };
        for l in v["lines"].as_array().into_iter().flatten() {
            let (Some(name), Some(val)) = (l["name"].as_str(), l["primaryValue"].as_f64().map(|v| v * unit)) else { continue };
            self.entries.push(Entry {
                id: l["id"].as_i64().map_or_else(|| l["detailsId"].as_str().unwrap_or(name).into(), |i| i.to_string()),
                name: if l["corrupted"] == true { format!("{name} (corrupted)") } else { name.into() },
                cat,
                image: l["icon"].as_str().or(l["image"].as_str()).unwrap_or("").into(),
                divine: val,
                change: l["sparkline"]["totalChange"].as_f64().or(l["sparkLine"]["totalChange"].as_f64()),
                spark: spark(l),
                volume: l["listingCount"].as_f64().unwrap_or(0.0),
                base: l["baseType"].as_str().map(String::from),
            });
            self.uniques.entry(name.to_lowercase()).or_default().push(Unique {
                base: l["baseType"].as_str().unwrap_or("").into(),
                corrupted: l["corrupted"].as_bool().unwrap_or(false),
                divine: val,
                listings: l["listingCount"].as_u64().unwrap_or(0) as u32,
            });
        }
    }

    /// A market that knows one thing, worth 1 divine.
    #[cfg(test)]
    pub fn sample(name: &str, exalted: f64) -> Market {
        let v = serde_json::json!({ "core": { "rates": { "exalted": exalted } }, "items": [{ "id": "x", "name": name }], "lines": [{ "id": "x", "primaryValue": 1.0 }] });
        let mut m = Market::default();
        m.add_exchange(&v, "Currency");
        m.exalted_per_divine = exalted;
        m
    }

    /// A market list saved earlier.
    #[cfg(debug_assertions)]
    pub fn scene(v: &Value) -> Market {
        let text = |v: &Value| v.as_str().unwrap_or("").to_string();
        let entry = |e: &Value| Entry {
            id: text(&e["id"]),
            name: text(&e["name"]),
            cat: Box::leak(text(&e["cat"]).into_boxed_str()),
            image: text(&e["image"]),
            divine: e["divine"].as_f64().unwrap_or(0.0),
            change: e["change"].as_f64(),
            spark: e["spark"].as_array().into_iter().flatten().map(Value::as_f64).collect(),
            volume: e["volume"].as_f64().unwrap_or(0.0),
            base: e["base"].as_str().map(Into::into),
        };
        Market {
            entries: v["liste"].as_array().into_iter().flatten().map(entry).collect(),
            exalted_per_divine: v["exalted"].as_f64().unwrap_or(0.0),
            chaos_per_divine: v["chaos"].as_f64().unwrap_or(0.0),
            ..Default::default()
        }
    }

    /// Price available without a trade search.
    pub fn instant(&self, item: &Item, source: Source) -> Option<Price> {
        if item.rarity == Rarity::Unique {
            if source == Source::Trade || item.name.is_empty() || item.priced_by_mods() {
                return None;
            }
            let all = self.uniques.get(&item.name.to_lowercase())?;
            let best = all
                .iter()
                .max_by_key(|u| (u.base == item.base, u.corrupted == item.corrupted, u.listings))?;
            return Some(Price { divine: best.divine, samples: best.listings, rough: true });
        }
        if matches!(item.rarity, Rarity::Rare | Rarity::Magic) {
            return None;
        }
        let divine = *self.by_name.get(&item.base.to_lowercase())?;
        Some(Price { divine, samples: 99, rough: false })
    }

    /// Only what a few currencies are worth.
    #[cfg(test)]
    pub fn rates(list: &[(&str, f64)]) -> Market {
        Market { by_id: list.iter().map(|(k, v)| (k.to_string(), *v)).collect(), ..Market::default() }
    }

    pub fn to_divine(&self, amount: f64, currency: &str) -> Option<f64> {
        self.by_id.get(currency).map(|v| v * amount)
    }
}

/// What the currency a list counts in is worth in divine: a league with few divines, such as Standard
/// or one just begun, is counted in exalted. `None` when the list does not say.
fn unit(list: &Value) -> Option<f64> {
    match list["core"]["primary"].as_str() {
        None | Some("divine") => Some(1.0),
        Some(_) => list["core"]["rates"]["divine"].as_f64().filter(|r| *r > 0.0),
    }
}

fn spark(l: &Value) -> Vec<Option<f64>> {
    let line = if l["sparkline"].is_object() { &l["sparkline"] } else { &l["sparkLine"] };
    line["data"].as_array().into_iter().flatten().map(Value::as_f64).collect()
}

/// Prices this close to the median are taken for real.
pub fn near_median(v: &[f64]) -> std::ops::RangeInclusive<f64> {
    let mut v = v.to_vec();
    v.sort_by(f64::total_cmp);
    let mid = v.len() / 2;
    let median = if v.len() % 2 == 1 { v[mid] } else if mid > 0 { (v[mid - 1] + v[mid]) / 2.0 } else { 0.0 };
    median * 0.4..=median * 2.5
}

/// Median after discarding listings far from it, for a single thing: a few dear ones do not pull it up.
pub fn middle(mut v: Vec<f64>) -> Option<Price> {
    let kept = trimmed_mean(v.clone())?;
    let near = near_median(&v.iter().copied().filter(|x| x.is_finite() && *x > 0.0).collect::<Vec<_>>());
    v.retain(|x| x.is_finite() && *x > 0.0 && near.contains(x));
    if v.is_empty() {
        return Some(kept);
    }
    v.sort_by(f64::total_cmp);
    let mid = v.len() / 2;
    let divine = if v.len() % 2 == 1 { v[mid] } else { (v[mid - 1] + v[mid]) / 2.0 };
    Some(Price { divine, ..kept })
}

/// Mean after discarding listings far from the median (price fixing, joke prices).
pub fn trimmed_mean(mut v: Vec<f64>) -> Option<Price> {
    v.retain(|x| x.is_finite() && *x > 0.0);
    if v.is_empty() {
        return None;
    }
    let near = near_median(&v);
    let median = near.start() / 0.4;
    v.retain(|x| near.contains(x));
    if v.is_empty() {
        return Some(Price { divine: median, samples: 1, rough: false });
    }
    Some(Price { divine: v.iter().sum::<f64>() / v.len() as f64, samples: v.len() as u32, rough: false })
}

/// The item's own mods as trade filters, each under every id it has and allowing a 10% lower roll.
fn mod_filters(item: &Item, stats: &Stats, local: bool) -> Vec<Vec<Value>> {
    item.mods
        .iter()
        .filter(|m| !matches!(m.kind.as_str(), "rune" | "implicit" | "enchant" | "augmented"))
        .filter_map(|m| stats.resolve(m, local))
        .map(|f| {
            let twins = stats.twins(&f.id);
            crate::search::with_twins(one(f), &twins)
        })
        .collect()
}

fn one(f: data::StatFilter) -> Value {
    match f.value {
        // Small whole numbers (+3 to skill level) must match exactly.
        Some(v) if v.abs() <= 10.0 && v.fract() == 0.0 => json!({ "id": f.id, "value": { "min": v } }),
        Some(v) => json!({ "id": f.id, "value": { "min": ((v - v.abs() * 0.1) * 100.0).round() / 100.0 } }),
        None => json!({ "id": f.id }),
    }
}

fn count_of(filters: Vec<Vec<Value>>, share: f64) -> Value {
    let min = ((filters.len() as f64 * share).ceil() as usize).max(1);
    json!([{ "type": "count", "value": { "min": min }, "filters": filters.concat() }])
}

/// Builds the trade query. `share` is the fraction of the item's mods a listing must match.
fn build_query(item: &Item, stats: &Stats, share: f64) -> Value {
    let mut query = json!({ "status": { "option": "securable" }, "stats": [{ "type": "and", "filters": [] }] });
    let mut types = json!({});
    let mut misc = json!({});
    let class = data::base(&item.base).map_or("", |b| b.class);
    let category = data::trade_category(class);
    let mut by_base = true;

    match item.rarity {
        Rarity::Unique => {
            types["rarity"] = json!({ "option": "unique" });
            if !item.name.is_empty() {
                query["name"] = json!(item.name);
            }
            let filters = if item.priced_by_mods() { mod_filters(item, stats, false) } else { vec![] };
            if !filters.is_empty() {
                query["stats"] = count_of(filters, share);
            }
        }
        Rarity::Rare | Rarity::Magic => {
            let rarity = if item.rarity == Rarity::Rare { "rare" } else { "magic" };
            types["rarity"] = json!({ "option": rarity });
            let local = category.is_some_and(|c| c.starts_with("weapon") || c.starts_with("armour"));
            let filters = mod_filters(item, stats, local);
            if let (Some(c), false) = (category, filters.is_empty()) {
                types["category"] = json!({ "option": c });
                query["stats"] = count_of(filters, share);
                by_base = false;
            }
        }
        Rarity::Gem => {
            if let Some(l) = item.gem_level {
                misc["gem_level"] = json!({ "min": l });
            }
        }
        Rarity::Normal => {
            types["rarity"] = json!({ "option": "normal" });
            if category.is_some() && item.item_level >= 75 {
                types["ilvl"] = json!({ "min": item.item_level });
            }
        }
        _ => {}
    }
    if by_base {
        query["type"] = json!(item.base);
    }
    if !item.identified {
        misc["identified"] = json!({ "option": "false" });
    }
    if !item.corrupted && category.is_some() {
        misc["corrupted"] = json!({ "option": "false" });
    }
    query["filters"] = json!({
        "type_filters": { "filters": types },
        "misc_filters": { "filters": misc },
        "trade_filters": { "filters": { "collapse": { "option": "true" } } },
    });
    json!({ "query": query, "sort": { "price": "asc" } })
}

/// Searches for listings like the item: the search's id and its cheapest listings. A second search takes
/// fewer of the item's modifiers, and is only made when the first finds next to nothing.
pub fn look(net: &mut Net, stats: &Stats, league: &str, item: &Item) -> Result<(String, Vec<String>)> {
    let mut found = Default::default();
    for share in [0.8, 0.5] {
        let (id, ids, total) = net.search(league, &build_query(item, stats, share))?;
        if total > 0 {
            found = (id, ids);
        }
        if total >= 3 || !item.priced_by_mods() {
            break;
        }
    }
    Ok(found)
}

/// What a listing asks for in divine; `None` for the player's own.
pub fn asking(l: &Value, market: &Market, own_account: &str) -> Option<f64> {
    let l = &l["listing"];
    if !own_account.is_empty() && l["account"]["name"] == own_account {
        return None;
    }
    market.to_divine(l["price"]["amount"].as_f64()?, l["price"]["currency"].as_str()?)
}

/// How long a price stays good, in seconds: the less an item is worth, the less it matters.
pub fn keeps(divine: Option<f64>) -> u64 {
    match divine {
        Some(v) if v >= 0.25 => 6 * 3600,
        Some(v) if v >= 0.05 => 12 * 3600,
        _ => 24 * 3600,
    }
}

/// Takes a question such as "5 div in ex", "5 div kaç ex" or "how many ex is 5 div" apart: the amount
/// alone, and the currency asked for. Anything else comes back as it is, with `None`.
pub fn asked(text: &str) -> (String, Option<&'static str>) {
    let unit = |w: &str| match w {
        "d" | "div" | "divs" | "divine" | "divines" => Some("divine"),
        "e" | "ex" | "exa" | "exalt" | "exalts" | "exalted" => Some("exalted"),
        "c" | "chaos" => Some("chaos"),
        _ => None,
    };
    let low = text.to_lowercase().replace(['?', '='], " = ");
    let words: Vec<&str> = low.split_whitespace().collect();
    let link = |w: &str| matches!(w, "in" | "to" | "as" | "is" | "how" | "many" | "kaç" | "kac" | "ne" | "kadar" | "eder" | "=");
    let whole = || (text.to_string(), None);
    let is_amount = |w: &[&str]| w.first().is_some_and(|w| w.starts_with(|c: char| c.is_ascii_digit() || c == '-'));

    // "how many ex is 5 div"
    if let ["how", "many", to, rest @ ..] = &words[..] {
        let skip = rest.iter().take_while(|w| link(w)).count();
        let rest = &rest[skip..];
        let end = rest.iter().rposition(|w| !link(w)).map_or(0, |n| n + 1);
        return match unit(to) {
            Some(to) if is_amount(&rest[..end]) => (rest[..end].join(" "), Some(to)),
            _ => whole(),
        };
    }
    let Some(last) = words.iter().rposition(|w| !link(w)) else { return whole() };
    let Some(to) = unit(words[last]) else { return whole() };
    let Some(end) = words[..last].iter().rposition(|w| !link(w)).map(|n| n + 1) else { return whole() };
    if end == last || !is_amount(&words[..end]) {
        return whole();
    }
    (words[..end].join(" "), Some(to))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cheap_prices_are_kept_longer() {
        let h = |v| keeps(v) / 3600;
        assert_eq!([h(Some(9.0)), h(Some(0.25)), h(Some(0.2499)), h(Some(0.05)), h(Some(0.0499)), h(None)], [6, 6, 12, 12, 24, 24]);
    }

    #[test]
    fn own_listings_have_no_price() {
        let m = Market::rates(&[("divine", 1.0)]);
        let l = json!({ "listing": { "account": { "name": "Me#1" }, "price": { "amount": 2.0, "currency": "divine" } } });
        assert_eq!((asking(&l, &m, ""), asking(&l, &m, "You#1"), asking(&l, &m, "Me#1")), (Some(2.0), Some(2.0), None));
    }
    use crate::item::parse_clipboard;

    #[test]
    fn questions_about_money_are_understood() {
        for (q, amount, to) in [
            ("5 div in ex", "5 div", "exalted"),
            ("5 div kaç ex", "5 div", "exalted"),
            ("5 div kaç ex eder?", "5 div", "exalted"),
            ("2,5 DIV + 300 ex to chaos", "2,5 div + 300 ex", "chaos"),
            ("300ex = ? d", "300ex", "divine"),
            ("how many ex is 5 div?", "5 div", "exalted"),
            ("2 orb of annulment in div", "2 orb of annulment", "divine"),
        ] {
            assert_eq!(asked(q), (amount.into(), Some(to)), "{q}");
        }
        for no in ["", "5 div", "Ring in ex", "in ex", "5 div + 3 ex", "how many", "how many ex"] {
            assert_eq!(asked(no), (no.into(), None), "{no}");
        }
    }

    fn market() -> Market {
        let mut m = Market {
            by_id: HashMap::new(),
            by_name: HashMap::new(),
            uniques: HashMap::new(),
            entries: vec![],
            exalted_per_divine: 0.0,
            chaos_per_divine: 0.0,
        };
        m.add_exchange(&json!({"core":{"primary":"divine","rates":{"exalted":200.0,"chaos":30.0}},
            "items":[{"id":"exalted","name":"Exalted Orb"}],"lines":[{"id":"exalted","primaryValue":0.005}]}), "Currency");
        m.add_uniques(&json!({"lines":[
            {"name":"Andvarius","baseType":"Gold Ring","primaryValue":1.0,"listingCount":50,"corrupted":false},
            {"name":"Andvarius","baseType":"Gold Ring","primaryValue":3.0,"listingCount":4,"corrupted":true}]}), "UniqueAccessories");
        m
    }

    #[test]
    fn a_league_counted_in_exalted() {
        let mut m = Market::default();
        m.add_exchange(&json!({"core":{"primary":"exalted","rates":{"divine":0.04,"chaos":0.4}},
            "items":[{"id":"exalted","name":"Exalted Orb"},{"id":"divine","name":"Divine Orb"}],
            "lines":[{"id":"exalted","primaryValue":1.0},{"id":"divine","primaryValue":25.0,"volumePrimaryValue":50.0}]}), "Currency");
        let near = |a: f64, b: f64| assert!((a - b).abs() < 1e-9, "{a} {b}");
        near(m.exalted_per_divine, 25.0);
        near(m.chaos_per_divine, 10.0);
        near(m.to_divine(1.0, "divine").unwrap(), 1.0);
        near(m.to_divine(50.0, "exalted").unwrap(), 2.0);
        near(m.entries[1].volume, 2.0);
        // Nothing traded yet: no rate, and no made-up prices.
        let mut m = Market::default();
        m.add_exchange(&json!({"core":{"primary":"exalted","rates":{}},"lines":[{"id":"exalted","primaryValue":1.0}]}), "Currency");
        assert!(m.exalted_per_divine == 0.0 && m.to_divine(1.0, "exalted").is_none());
    }

    #[test]
    fn instant_prices() {
        let m = market();
        assert_eq!((m.exalted_per_divine, m.chaos_per_divine), (200.0, 30.0));
        let ex = parse_clipboard("Item Class: Stackable Currency\nRarity: Currency\nExalted Orb\n").unwrap();
        assert_eq!(m.instant(&ex, Source::Karma).unwrap().divine, 0.005);
        let u = "Item Class: Rings\nRarity: Unique\nAndvarius\nGold Ring\n--------\nItem Level: 50\n";
        let clean = parse_clipboard(u).unwrap();
        assert_eq!(m.instant(&clean, Source::Karma).unwrap().divine, 1.0);
        // However many listings the list counted, it is still only a guide.
        assert!(m.instant(&clean, Source::Karma).unwrap().approx() && !m.instant(&ex, Source::Karma).unwrap().approx());
        assert!(m.instant(&clean, Source::Trade).is_none());
        let cor = parse_clipboard(&format!("{u}--------\nCorrupted\n")).unwrap();
        assert_eq!(m.instant(&cor, Source::Karma).unwrap().divine, 3.0);
    }

    #[test]
    fn unique_jewels_are_searched_by_mod() {
        let stats = Stats::from_json(&json!({"result":[{"entries":[
            {"id":"explicit.s|1","text":"+# to Level of all Snipe Skills"},
            {"id":"explicit.s|2","text":"+# to Level of all Worldcutter Skills"}]}]}));
        let j = |skill: &str| {
            parse_clipboard(&format!("Item Class: Jewels\nRarity: Unique\nPrism of Belief\nDiamond\n--------\nItem Level: 80\n--------\n+2 to Level of all {skill} Skills\n--------\nCorrupted\n")).unwrap()
        };
        let (a, b) = (j("Worldcutter"), j("Snipe"));
        assert_ne!(a.price_key(), b.price_key());
        assert!(market().instant(&a, Source::Karma).is_none());
        let q = &build_query(&a, &stats, 0.8)["query"];
        assert_eq!(q["name"], "Prism of Belief");
        assert_eq!(q["stats"][0]["filters"], json!([{"id":"explicit.s|2","value":{"min":2.0}}]));
    }

    #[test]
    fn a_single_thing_is_worth_the_middle_of_its_listings() {
        let of = |v: &[f64]| middle(v.to_vec()).map(|p| (p.divine, p.samples));
        assert_eq!(of(&[24.0, 30.0, 30.0, 36.0, 46.0, 46.0, 61.0, 67.0, 91.0]), Some((46.0, 9)));
        // Bait and jokes go first, whatever the order.
        assert_eq!(of(&[500.0, 1.0, 0.01, 3.0, 2.0]), Some((2.0, 3)));
        assert_eq!((of(&[2.0, 4.0]), of(&[5.0]), of(&[]), of(&[0.0, f64::NAN])), (Some((3.0, 2)), Some((5.0, 1)), None, None));
        // Two that have nothing to do with each other.
        assert_eq!(of(&[1.0, 100.0]), trimmed_mean(vec![1.0, 100.0]).map(|p| (p.divine, p.samples)));
    }

    #[test]
    fn average_drops_outliers() {
        let p = trimmed_mean(vec![0.01, 1.0, 1.1, 0.9, 1.0, 500.0]).unwrap();
        assert!((p.divine - 1.0).abs() < 1e-9);
        assert_eq!(p.samples, 4);
        assert!(trimmed_mean(vec![]).is_none());
        assert_eq!(trimmed_mean(vec![2.0]).unwrap().samples, 1);
    }

    #[test]
    fn rare_query_uses_category_and_count() {
        let stats = Stats::from_json(&json!({"result":[{"entries":[
            {"id":"explicit.cs","text":"#% increased Cast Speed"},{"id":"explicit.int","text":"# to Intelligence"}]}]}));
        let i = parse_clipboard("Item Class: Rings\nRarity: Rare\nX Y\nIron Ring\n--------\nItem Level: 12\n--------\n20% increased Cast Speed\n+9 to Intelligence\n").unwrap();
        let q = &build_query(&i, &stats, 0.8)["query"];
        assert_eq!(q["filters"]["type_filters"]["filters"]["category"]["option"], "accessory.ring");
        assert_eq!(q["stats"][0]["value"]["min"], 2);
        assert_eq!(q["stats"][0]["filters"][0]["value"]["min"], 18.0);
        assert_eq!(q["stats"][0]["filters"][1]["value"]["min"], 9.0);
        assert!(q["type"].is_null());
    }
}
