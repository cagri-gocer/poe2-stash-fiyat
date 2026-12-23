//! Trade sitesinde kendi araman: sorgu, kayıtlı aramalar, paylaşım kodu ve nöbet.
//! Siteye soran `app::Worker`'dır; burada ağ yoktur.

use crate::app::unix_now;
use crate::check::Listing;
use crate::item::Item;
use crate::lang::t;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::path::Path;
use std::sync::Arc;

/// Least and most.
pub type Range = [Option<f64>; 2];

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Line {
    pub id: String,
    pub text: String,
    pub range: Range,
    /// Only for weighted sums, which come from imported searches.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub weight: Option<f64>,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub off: bool,
}

/// Modifiers that belong together.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Group {
    /// "and", "count", "not"; "if", "weight" and others only from imported searches.
    pub kind: String,
    pub range: Range,
    pub lines: Vec<Line>,
}

impl Default for Group {
    fn default() -> Group {
        Group { kind: "and".into(), range: [None; 2], lines: vec![] }
    }
}

/// A search as the user puts it together. Filters are kept as "group/name", so an imported
/// search loses nothing, not even what the page has no field for.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Search {
    /// Empty: the league being played.
    pub league: String,
    /// Name of a unique.
    pub name: String,
    /// Exact base type.
    pub base: String,
    /// Free words, as the site's own box takes them.
    pub term: String,
    pub status: String,
    pub ranges: BTreeMap<String, Range>,
    pub options: BTreeMap<String, String>,
    pub price: Range,
    /// As the site names it; empty for the worth in exalted.
    pub currency: String,
    pub groups: Vec<Group>,
}

impl Default for Search {
    fn default() -> Search {
        Search {
            league: String::new(),
            name: String::new(),
            base: String::new(),
            term: String::new(),
            status: "securable".into(),
            ranges: BTreeMap::new(),
            options: BTreeMap::from([("trade_filters/collapse".into(), "true".into())]),
            price: [None; 2],
            currency: String::new(),
            groups: vec![Group::default()],
        }
    }
}

/// A filter for a modifier, and the same for each of its other ids. Ids with an option at their end
/// name one value of many, and only stand for each other.
pub fn with_twins(f: Value, twins: &[String]) -> Vec<Value> {
    let option = f["id"].as_str().is_some_and(|id| id.contains('|'));
    let more: Vec<Value> = twins
        .iter()
        .filter(|t| t.contains('|') == option)
        .map(|t| {
            let mut other = f.clone();
            other["id"] = json!(t);
            other
        })
        .collect();
    std::iter::once(f).chain(more).collect()
}

const GROUPS: [&str; 7] = ["type_filters", "equipment_filters", "req_filters", "map_filters", "misc_filters", "trade_filters", "status_filters"];

fn bounds(r: &Range) -> Option<Value> {
    let mut b = json!({});
    for (k, v) in ["min", "max"].iter().zip(r) {
        if let Some(v) = v {
            b[*k] = json!(v);
        }
    }
    b.as_object().is_some_and(|b| !b.is_empty()).then_some(b)
}

fn range(v: &Value) -> Range {
    let n = |k: &str| v[k].as_f64().or_else(|| v[k].as_str()?.parse().ok()).filter(|v: &f64| v.is_finite());
    [n("min"), n("max")]
}

/// A name may come as text or as `{option, discriminator}`.
fn word(v: &Value) -> String {
    v.as_str().or(v["option"].as_str()).unwrap_or("").into()
}

impl Search {
    /// A new search among the same sellers of the same league.
    pub fn anew(&self) -> Search {
        Search { league: self.league.clone(), status: self.status.clone(), ..Search::default() }
    }

    /// The first pair of numbers nothing can lie between: "price", a key of `ranges` or the id of a modifier.
    pub fn problem(&self) -> Option<&str> {
        let wrong = |r: &Range| matches!(r, [Some(a), Some(b)] if a > b);
        if wrong(&self.price) {
            return Some("price");
        }
        let field = self.ranges.iter().find(|(_, r)| wrong(r)).map(|(k, _)| k.as_str());
        field.or_else(|| self.groups.iter().flat_map(|g| &g.lines).find(|l| !l.off && wrong(&l.range)).map(|l| l.id.as_str()))
    }

    pub fn option(&self, key: &str) -> &str {
        self.options.get(key).map_or("", String::as_str)
    }

    pub fn set_option(&mut self, key: &str, v: &str) {
        if v.is_empty() {
            self.options.remove(key);
        } else {
            self.options.insert(key.into(), v.into());
        }
    }

    /// Whether anything narrows it; the site has hundreds of thousands of listings.
    pub fn is_empty(&self) -> bool {
        let plain = |k: &String| k.starts_with("trade_filters/");
        self.name.trim().is_empty()
            && self.base.trim().is_empty()
            && self.term.trim().is_empty()
            && self.options.keys().all(plain)
            && self.ranges.values().all(|r| *r == [None; 2])
            && self.groups.iter().all(|g| g.lines.iter().all(|l| l.off))
    }

    /// What it looks for in a few words.
    pub fn title(&self) -> String {
        for s in [&self.name, &self.base, &self.term] {
            if !s.trim().is_empty() {
                return s.trim().into();
            }
        }
        let mods = self.groups.iter().flat_map(|g| &g.lines).filter(|l| !l.off);
        let kind = category_name(self.option("type_filters/category"));
        match (kind, mods.clone().next()) {
            (Some(k), Some(m)) => format!("{k}: {}", m.text),
            (Some(k), None) => k.into(),
            (None, Some(m)) => m.text.clone(),
            _ => t("Yeni arama", "New search").into(),
        }
    }

    /// The request body. `newest`: latest listings first instead of cheapest. `twins` gives the other
    /// ids of a modifier; any of them will do.
    pub fn query(&self, newest: bool, twins: impl Fn(&str) -> Vec<String>) -> Value {
        let mut stats = vec![];
        for g in &self.groups {
            // Where every line must hold, the ids of one make a group of their own.
            let mut apart = vec![];
            let filters: Vec<Value> = g
                .lines
                .iter()
                .filter(|l| !l.off && !l.id.is_empty())
                .flat_map(|l| {
                    let mut f = json!({ "id": l.id });
                    let mut v = bounds(&l.range).unwrap_or(json!({}));
                    if let Some(w) = l.weight {
                        v["weight"] = json!(w);
                    }
                    if v.as_object().is_some_and(|v| !v.is_empty()) {
                        f["value"] = v;
                    }
                    let same = with_twins(f, &twins(&l.id));
                    if same.len() > 1 && !matches!(g.kind.as_str(), "count" | "not" | "weight" | "weight2") {
                        apart.push(json!({ "type": "count", "value": { "min": 1 }, "filters": same }));
                        return vec![];
                    }
                    same
                })
                .collect();
            stats.extend(apart);
            if filters.is_empty() {
                continue;
            }
            let n = g.lines.iter().filter(|l| !l.off && !l.id.is_empty()).count();
            let mut s = json!({ "type": g.kind, "filters": filters });
            let r = if g.kind == "count" && g.range == [None; 2] { [Some(n.div_ceil(2) as f64), None] } else { g.range };
            if let Some(b) = bounds(&r).filter(|_| g.kind != "and" && g.kind != "not") {
                s["value"] = b;
            }
            stats.push(s);
        }
        if stats.is_empty() {
            stats.push(json!({ "type": "and", "filters": [] }));
        }
        let mut q = json!({ "status": { "option": self.status }, "stats": stats });
        for (k, v) in [("name", &self.name), ("type", &self.base), ("term", &self.term)] {
            if !v.trim().is_empty() {
                q[k] = json!(v.trim());
            }
        }
        let mut filters = json!({});
        let mut put = |key: &str, v: Value| {
            if let Some((g, n)) = key.split_once('/').filter(|(g, _)| GROUPS.contains(g)) {
                filters[g]["filters"][n] = v;
            }
        };
        for (k, r) in &self.ranges {
            if let Some(b) = bounds(r) {
                put(k, b);
            }
        }
        for (k, o) in &self.options {
            // The seller is typed in, everything else is chosen.
            put(k, if k.ends_with("/account") { json!({ "input": o }) } else { json!({ "option": o }) });
        }
        if self.price != [None; 2] || !self.currency.is_empty() {
            let mut p = bounds(&self.price).unwrap_or(json!({}));
            if !self.currency.is_empty() {
                p["option"] = json!(self.currency);
            }
            put("trade_filters/price", p);
        }
        q["filters"] = filters;
        json!({ "query": q, "sort": if newest { json!({ "indexed": "desc" }) } else { json!({ "price": "asc" }) } })
    }

    /// Reads a query of the site. `texts` names a modifier by its id.
    pub fn from_query(v: &Value, texts: impl Fn(&str) -> Option<String>) -> Option<Search> {
        let q = if v["query"].is_object() { &v["query"] } else { v };
        q.as_object().filter(|q| !q.is_empty())?;
        let mut s = Search { options: BTreeMap::new(), groups: vec![], ..Search::default() };
        (s.name, s.base, s.term) = (word(&q["name"]), word(&q["type"]), word(&q["term"]));
        if !word(&q["status"]).is_empty() {
            s.status = word(&q["status"]);
        }
        for g in q["stats"].as_array().into_iter().flatten().take(20) {
            let line = |f: &Value| {
                let id = f["id"].as_str()?;
                Some(Line {
                    text: texts(id).unwrap_or(id.into()),
                    id: id.into(),
                    range: range(&f["value"]),
                    weight: f["value"]["weight"].as_f64(),
                    off: f["disabled"] == true,
                })
            };
            let lines: Vec<Line> = g["filters"].as_array().into_iter().flatten().take(60).filter_map(line).collect();
            if !lines.is_empty() {
                s.groups.push(Group { kind: g["type"].as_str().unwrap_or("and").into(), range: range(&g["value"]), lines });
            }
        }
        for g in GROUPS {
            if q["filters"][g]["disabled"] == true {
                continue;
            }
            for (n, f) in q["filters"][g]["filters"].as_object().into_iter().flatten() {
                if (g, n.as_str()) == ("trade_filters", "price") {
                    (s.price, s.currency) = (range(f), word(f));
                    continue;
                }
                let key = format!("{g}/{n}");
                if let Some(o) = f["option"].as_str().or(f["input"].as_str()) {
                    s.options.insert(key, o.into());
                } else if range(f) != [None; 2] {
                    s.ranges.insert(key, range(f));
                }
            }
        }
        if s.groups.is_empty() {
            s.groups.push(Group::default());
        }
        Some(s)
    }

    // ---- sharing ----

    /// A short text that holds the whole search.
    pub fn code(&self) -> String {
        let bytes = serde_json::to_vec(self).unwrap_or_default();
        format!("{CODE}{}", to_64(&miniz_oxide::deflate::compress_to_vec_zlib(&bytes, 9)))
    }

    /// Reads a code out of a message; words around it do not matter.
    pub fn from_code(text: &str) -> Option<Search> {
        let rest = &text[text.find(CODE)? + CODE.len()..];
        let end = rest.find(|c: char| !(c.is_ascii_alphanumeric() || c == '-' || c == '_')).unwrap_or(rest.len());
        // The checksum of the packing finds typing mistakes; the limit stops a small text from growing huge.
        let bytes = miniz_oxide::inflate::decompress_to_vec_zlib_with_limit(&from_64(&rest[..end])?, 64 << 10).ok()?;
        let s: Search = serde_json::from_slice(&bytes).ok()?;
        let sane = s.groups.len() <= 20 && s.groups.iter().all(|g| g.lines.len() <= 60);
        sane.then_some(s)
    }
}

const CODE: &str = "SF1-";
const DIGITS: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";

fn to_64(b: &[u8]) -> String {
    let mut out = String::new();
    for c in b.chunks(3) {
        let n = (c[0] as u32) << 16 | (*c.get(1).unwrap_or(&0) as u32) << 8 | *c.get(2).unwrap_or(&0) as u32;
        (0..=c.len()).for_each(|i| out.push(DIGITS[(n >> (18 - 6 * i) & 63) as usize] as char));
    }
    out
}

fn from_64(s: &str) -> Option<Vec<u8>> {
    let mut out = vec![];
    for c in s.as_bytes().chunks(4) {
        let mut n = 0;
        for i in 0..4 {
            n = n << 6 | c.get(i).map_or(Some(0), |c| DIGITS.iter().position(|d| d == c))? as u32;
        }
        if c.len() < 2 {
            return None;
        }
        out.extend(&n.to_be_bytes()[1..c.len()]);
    }
    Some(out)
}

/// What a pasted address of the trade site points to.
#[derive(Clone, Debug, PartialEq)]
pub enum Link {
    /// League and id; the site knows the rest.
    Id(String, String),
    /// The query was in the address.
    Query(String, Value),
}

pub fn link(text: &str) -> Option<Link> {
    let rest = &text[text.find("pathofexile.com/trade2/search/poe2/")? + 35..];
    let rest = rest.split(|c: char| c.is_whitespace() || c == '"' || c == '<' || c == '#').next()?;
    let (path, args) = rest.split_once('?').unwrap_or((rest, ""));
    let mut parts = path.split('/').map(decode);
    let league = parts.next().filter(|l| !l.is_empty())?;
    if let Some(q) = args.split('&').find_map(|a| a.strip_prefix("q=")) {
        return Some(Link::Query(league, serde_json::from_str(&decode(&q.replace('+', " "))).ok()?));
    }
    let id = parts.next().filter(|i| (4..=6000).contains(&i.len()) && i.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_'))?;
    // Today's ids are the packed query itself, so the site need not be asked; older ones are just names.
    Some(match unpacked(&id) {
        Some(q) => Link::Query(league, q),
        None => Link::Id(league, id),
    })
}

/// The query inside an id of the trade site.
fn unpacked(id: &str) -> Option<Value> {
    let b = from_64(id)?;
    // A gzip file without any extra fields: ten bytes before, eight after the packed data.
    let data = b.strip_prefix(&[0x1f, 0x8b, 8, 0])?.get(6..)?;
    let data = &data[..data.len().checked_sub(8)?];
    serde_json::from_slice(&miniz_oxide::inflate::decompress_to_vec_with_limit(data, 256 << 10).ok()?).ok()
}

fn decode(s: &str) -> String {
    let b = s.as_bytes();
    let (mut out, mut i) = (vec![], 0);
    while i < b.len() {
        let hex = (b[i] == b'%').then(|| s.get(i + 1..i + 3)).flatten().and_then(|h| u8::from_str_radix(h, 16).ok());
        out.push(hex.unwrap_or(b[i]));
        i += if hex.is_some() { 3 } else { 1 };
    }
    String::from_utf8_lossy(&out).into_owned()
}

// ---- what the page offers ----

/// Categories of the site: id, Turkish and English name.
pub const CATEGORIES: [(&str, &str, &str); 56] = [
    ("", "Her tür", "Any kind"),
    ("weapon", "Bütün silahlar", "Any weapon"),
    ("weapon.onemelee", "Tek el yakın dövüş", "One-handed melee"),
    ("weapon.twomelee", "Çift el yakın dövüş", "Two-handed melee"),
    ("weapon.ranged", "Menzilli silah", "Ranged weapon"),
    ("weapon.caster", "Büyücü silahı", "Caster weapon"),
    ("weapon.bow", "Bow", "Bow"),
    ("weapon.crossbow", "Crossbow", "Crossbow"),
    ("weapon.wand", "Wand", "Wand"),
    ("weapon.sceptre", "Sceptre", "Sceptre"),
    ("weapon.staff", "Staff", "Staff"),
    ("weapon.warstaff", "Quarterstaff", "Quarterstaff"),
    ("weapon.spear", "Spear", "Spear"),
    ("weapon.talisman", "Talisman", "Talisman"),
    ("weapon.onemace", "One Hand Mace", "One Hand Mace"),
    ("weapon.twomace", "Two Hand Mace", "Two Hand Mace"),
    ("weapon.onesword", "One Hand Sword", "One Hand Sword"),
    ("weapon.twosword", "Two Hand Sword", "Two Hand Sword"),
    ("weapon.oneaxe", "One Hand Axe", "One Hand Axe"),
    ("weapon.twoaxe", "Two Hand Axe", "Two Hand Axe"),
    ("weapon.dagger", "Dagger", "Dagger"),
    ("weapon.claw", "Claw", "Claw"),
    ("weapon.flail", "Flail", "Flail"),
    ("armour", "Bütün zırhlar", "Any armour"),
    ("armour.helmet", "Helmet", "Helmet"),
    ("armour.chest", "Body Armour", "Body Armour"),
    ("armour.gloves", "Gloves", "Gloves"),
    ("armour.boots", "Boots", "Boots"),
    ("armour.shield", "Bütün kalkanlar", "Any shield"),
    ("armour.buckler", "Buckler", "Buckler"),
    ("armour.focus", "Focus", "Focus"),
    ("armour.quiver", "Quiver", "Quiver"),
    ("accessory", "Bütün takılar", "Any accessory"),
    ("accessory.ring", "Ring", "Ring"),
    ("accessory.amulet", "Amulet", "Amulet"),
    ("accessory.belt", "Belt", "Belt"),
    ("jewel", "Jewel", "Jewel"),
    ("flask", "Bütün flask'lar", "Any flask"),
    ("flask.life", "Life Flask", "Life Flask"),
    ("flask.mana", "Mana Flask", "Mana Flask"),
    ("flask.charm", "Charm", "Charm"),
    ("gem", "Bütün gem'ler", "Any gem"),
    ("gem.activegem", "Skill Gem", "Skill Gem"),
    ("gem.supportgem", "Support Gem", "Support Gem"),
    ("gem.metagem", "Meta Gem", "Meta Gem"),
    ("map", "Bütün endgame eşyaları", "Any endgame item"),
    ("map.waystone", "Waystone", "Waystone"),
    ("map.tablet", "Tablet", "Tablet"),
    ("map.fragment", "Map Fragment", "Map Fragment"),
    ("map.logbook", "Logbook", "Logbook"),
    ("map.bosskey", "Pinnacle Key", "Pinnacle Key"),
    ("sanctum.relic", "Relic", "Relic"),
    ("currency", "Bütün currency", "Any currency"),
    ("currency.omen", "Omen", "Omen"),
    ("currency.rune", "Rune", "Rune"),
    ("currency.soulcore", "Soul Core", "Soul Core"),
];

pub fn category_name(id: &str) -> Option<&'static str> {
    CATEGORIES.iter().find(|c| c.0 == id && !id.is_empty()).map(|c| t(c.1, c.2))
}

/// Number filters: key, Turkish and English name, start of the categories they make sense for.
pub const NUMBERS: [(&str, &str, &str, &str); 27] = [
    ("type_filters/ilvl", "Eşya seviyesi", "Item level", ""),
    ("type_filters/quality", "Kalite", "Quality", ""),
    ("req_filters/lvl", "Gereken seviye", "Required level", ""),
    ("equipment_filters/rune_sockets", "Rune yuvası", "Rune sockets", "eq"),
    ("equipment_filters/dps", "Toplam DPS", "Total DPS", "weapon"),
    ("equipment_filters/pdps", "Fiziksel DPS", "Physical DPS", "weapon"),
    ("equipment_filters/edps", "Elemental DPS", "Elemental DPS", "weapon"),
    ("equipment_filters/crit", "Kritik şansı", "Critical chance", "weapon"),
    ("equipment_filters/aps", "Saniyede saldırı", "Attacks per second", "weapon"),
    ("equipment_filters/reload_time", "Doldurma süresi", "Reload time", "weapon"),
    ("equipment_filters/ar", "Armour", "Armour", "armour"),
    ("equipment_filters/ev", "Evasion", "Evasion", "armour"),
    ("equipment_filters/es", "Energy Shield", "Energy Shield", "armour"),
    ("equipment_filters/ward", "Runic Ward", "Runic Ward", "armour"),
    ("equipment_filters/block", "Block", "Block", "armour"),
    ("equipment_filters/spirit", "Spirit", "Spirit", "eq"),
    ("req_filters/str", "Gereken Str", "Required Str", "eq"),
    ("req_filters/dex", "Gereken Dex", "Required Dex", "eq"),
    ("req_filters/int", "Gereken Int", "Required Int", "eq"),
    ("map_filters/map_tier", "Waystone tier", "Waystone tier", "map"),
    ("map_filters/map_iir", "Item Rarity", "Item Rarity", "map"),
    ("map_filters/map_packsize", "Pack Size", "Pack Size", "map"),
    ("map_filters/map_rare_monsters", "Monster Rarity", "Monster Rarity", "map"),
    ("map_filters/map_magic_monsters", "Monster Effectiveness", "Monster Effectiveness", "map"),
    ("map_filters/map_bonus", "Waystone Drop Chance", "Waystone Drop Chance", "map"),
    ("misc_filters/gem_level", "Gem seviyesi", "Gem level", "gem"),
    ("misc_filters/gem_sockets", "Gem yuvası", "Gem sockets", "gem"),
];

/// Whether a number filter says something about a category.
pub fn suits(kind: &str, category: &str) -> bool {
    let equipment = ["weapon", "armour", "accessory", "jewel"].iter().any(|c| category.starts_with(c));
    kind.is_empty() || category.is_empty() || category.starts_with(kind) || kind == "eq" && equipment
}

/// A modifier the site can search for.
#[derive(Clone, Debug, PartialEq)]
pub struct StatText {
    pub id: String,
    pub text: String,
    /// Other ids under which the site knows the same modifier.
    pub twins: Vec<String>,
    low: String,
    /// Items can roll it; the site also lists what only uniques, passives or monsters have.
    rolls: bool,
}

pub fn stat_texts(v: &Value) -> Vec<StatText> {
    let mut out = vec![];
    let twins = crate::data::twins(v);
    let mut told = std::collections::HashSet::new();
    for e in v["result"].as_array().into_iter().flatten().flat_map(|g| g["entries"].as_array().into_iter().flatten()) {
        if let (Some(id), Some(text)) = (e["id"].as_str(), e["text"].as_str()) {
            // The others of its kind stand behind the first.
            let twins = twins.get(id).cloned().unwrap_or_default();
            if twins.iter().any(|t| told.contains(t.as_str())) || !told.insert(id) {
                continue;
            }
            let text = crate::data::strip_markup(text).replace('\n', " ");
            let rolls = crate::data::rolls().contains_key(&crate::data::template(text.trim_end_matches(" (Local)")).0);
            out.push(StatText { id: id.into(), low: text.to_lowercase(), text, twins, rolls });
        }
    }
    out
}

/// Kind of a modifier from its id: "explicit", "rune", "pseudo".
pub fn stat_kind(id: &str) -> &str {
    id.split('.').next().unwrap_or("")
}

/// Turkish words players use, without their special letters, and the game's own. Longer sayings first.
const TURKISH: [(&str, &str); 64] = [
    ("buyu hizi", "cast speed"), ("buyu yapma hizi", "cast speed"), ("enerji kalkani", "energy shield"), ("hareket hizi", "movement speed"),
    ("saldiri hizi", "attack speed"), ("esya nadirligi", "rarity of items"), ("can yenilenmesi", "life regeneration"), ("mana yenilenmesi", "mana regeneration"),
    ("tum direncler", "all elemental resistances"), ("yan etki", "ailment"), ("can calma", "leech life"), ("mana calma", "leech mana"),
    ("can", "life"), ("cani", "life"), ("yasam", "life"), ("ruh", "spirit"), ("ruhu", "spirit"), ("direnc", "resistance"), ("direnci", "resistance"), ("dayaniklilik", "resistance"),
    ("saldiri", "attack"), ("saldirilar", "attack"), ("hiz", "speed"), ("hizi", "speed"), ("kritik", "critical"), ("sans", "chance"), ("sansi", "chance"),
    ("hasar", "damage"), ("hasari", "damage"), ("ates", "fire"), ("soguk", "cold"), ("buz", "cold"), ("yildirim", "lightning"), ("simsek", "lightning"),
    ("kaos", "chaos"), ("fiziksel", "physical"), ("buyu", "spell"), ("zirh", "armour"), ("kacinma", "evasion"), ("blok", "block"), ("isabet", "accuracy"),
    ("hareket", "movement"), ("seviye", "level"), ("seviyesi", "level"), ("yetenek", "skill"), ("beceri", "skill"), ("guc", "strength"), ("ceviklik", "dexterity"),
    ("zeka", "intelligence"), ("nadirlik", "rarity"), ("nadirligi", "rarity"), ("esya", "item"), ("yenilenme", "regeneration"), ("calma", "leech"),
    ("sersemletme", "stun"), ("zehir", "poison"), ("kanama", "bleeding"), ("tutusma", "ignite"), ("donma", "freeze"), ("mermi", "projectile"),
    ("minyon", "minion"), ("maksimum", "maximum"), ("azami", "maximum"), ("lanet", "curse"),
];

/// The words of a text typed in Turkish, or in English, or in both.
fn from_turkish(typed: &str) -> Vec<Vec<&str>> {
    let plain = |s: &str| -> String {
        s.chars()
            .filter_map(|c| match c {
                'ı' => Some('i'),
                'ş' => Some('s'),
                'ğ' => Some('g'),
                'ç' => Some('c'),
                'ö' => Some('o'),
                'ü' => Some('u'),
                // What is left of a capital İ in lower case.
                '\u{307}' => None,
                c => Some(c),
            })
            .collect()
    };
    let words: Vec<&str> = typed.split_whitespace().collect();
    let bare: Vec<String> = words.iter().map(|w| plain(w)).collect();
    let mut out = vec![];
    let mut at = 0;
    while at < words.len() {
        let known = TURKISH.iter().find_map(|(tr, en)| {
            let n = tr.split(' ').count();
            bare.get(at..at + n).filter(|b| b.join(" ") == *tr).map(|_| (n, *en))
        });
        if let Some((n, en)) = known {
            out.extend(en.split(' ').map(|w| vec![w]));
            at += n;
            continue;
        }
        // Still being typed: what it may become, besides what it is.
        let mut may = vec![words[at]];
        if bare[at].len() >= 3 {
            may.extend(TURKISH.iter().filter(|(tr, _)| !tr.contains(' ') && tr.starts_with(&bare[at])).map(|t| t.1));
        }
        out.push(may);
        at += 1;
    }
    out
}

/// For each typed word, in lower case, what it may stand for in the game's English; one of them has to be there.
pub fn meant(typed: &str) -> Vec<Vec<&str>> {
    if crate::lang::en() { typed.split_whitespace().map(|w| vec![w]).collect() } else { from_turkish(typed) }
}

/// Modifiers that hold every typed word, the likeliest first.
#[cfg(test)]
pub fn find_stats<'a>(all: &'a [StatText], typed: &str, most: usize) -> Vec<&'a StatText> {
    find_stats_for(all, typed, most, "")
}

/// The same for items of a kind, as the site names it ("accessory.ring"). Modifiers that change numbers
/// of the item itself come first where the item has those, and last elsewhere.
pub fn find_stats_for<'a>(all: &'a [StatText], typed: &str, most: usize, category: &str) -> Vec<&'a StatText> {
    let typed = typed.to_lowercase();
    let words = meant(&typed);
    if words.is_empty() {
        return vec![];
    }
    let rank = |s: &StatText| {
        let kind = ["pseudo", "explicit", "implicit", "fractured", "desecrated", "crafted", "enchant", "rune"].iter().position(|k| *k == stat_kind(&s.id)).unwrap_or(9);
        let own = s.low.strip_suffix(" (local)").map(|t| {
            let weapon = ["attack speed", "accuracy", "damage", "critical"].iter().any(|w| t.contains(w));
            category.starts_with(if weapon { "weapon" } else { "armour" }) && category != "armour.quiver"
        });
        let place = match own {
            Some(true) => 0,
            None => 1,
            Some(false) => 2,
        };
        // Short texts are the plain modifiers, long ones special cases of them.
        (place, kind > 2, kind > 0 && !s.rolls, s.low.len() / 12, kind)
    };
    let mut hits: Vec<&StatText> = all.iter().filter(|s| words.iter().all(|w| w.iter().any(|w| s.low.contains(w) || stat_kind(&s.id).starts_with(w)))).collect();
    hits.sort_by_key(|s| rank(s));
    hits.truncate(most);
    hits
}

// ---- results and the book of searches ----

#[derive(Clone, Debug, PartialEq)]
pub struct Hit {
    pub id: String,
    pub item: Item,
    pub sale: Listing,
}

/// What the site answered.
#[derive(Clone, Debug, PartialEq)]
pub struct Found {
    pub search: Search,
    pub league: String,
    /// The site's id for it, part of its address.
    pub id: String,
    pub total: u64,
    pub ids: Vec<String>,
    /// How many of `ids` have been read.
    pub taken: usize,
    pub hits: Vec<Hit>,
    pub at: u64,
}

impl Found {
    pub fn link(&self) -> String {
        format!("https://www.pathofexile.com/trade2/search/poe2/{}/{}", crate::net::encode(&self.league), self.id)
    }
}

/// Repeats a saved search and tells about new listings.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Watch {
    pub on: bool,
    pub minutes: u32,
    pub last: u64,
    /// Listings that were there already.
    pub seen: Vec<String>,
    /// Rounds in a row without anything new.
    pub quiet: u32,
    /// New ones since the user last looked: time and what.
    pub news: Vec<(u64, String)>,
}

impl Default for Watch {
    fn default() -> Watch {
        Watch { on: false, minutes: 5, last: 0, seen: vec![], quiet: 0, news: vec![] }
    }
}

/// So many searches may be watched at once; more would eat up what the site allows.
pub const MOST_WATCHED: usize = 3;
/// Hours without anything new after which a watch rests.
const TIRED: u64 = 12;

impl Watch {
    /// Seconds between two rounds: longer the longer nothing new came.
    pub fn every(&self) -> u64 {
        let m = self.minutes.clamp(3, 120) as u64 * 60;
        if self.quiet >= 24 { m * 2 } else { m }
    }

    pub fn due(&self, now: u64) -> bool {
        self.on && now >= self.last + self.every()
    }

    /// Takes the ids of one round; gives the new ones, none in the first round.
    /// The watch turns itself off after a long silence.
    pub fn take(&mut self, ids: &[String], now: u64) -> Vec<String> {
        let first = self.seen.is_empty() && self.last == 0;
        let new: Vec<String> = ids.iter().filter(|i| !self.seen.contains(i)).cloned().collect();
        self.last = now;
        self.seen.extend(new.iter().cloned());
        let excess = self.seen.len().saturating_sub(400);
        self.seen.drain(..excess);
        if first || !new.is_empty() {
            self.quiet = 0;
        } else {
            self.quiet += 1;
            self.on = (self.quiet as u64) * self.every() < TIRED * 3600;
        }
        if first { vec![] } else { new }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Saved {
    pub id: u64,
    pub name: String,
    /// Empty: outside of any folder.
    pub folder: String,
    pub search: Search,
    pub watch: Watch,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Book {
    pub folders: Vec<String>,
    pub saved: Vec<Saved>,
    /// Latest first.
    pub past: Vec<(u64, Search)>,
    next: u64,
}

const KEEP_PAST: usize = 20;

impl Book {
    pub fn load(file: &Path) -> Book {
        std::fs::read(file).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
    }

    /// Writes through a second file, so a crash cannot leave half of it.
    pub fn save(&self, file: &Path) -> std::io::Result<()> {
        let next = file.with_extension("yeni");
        std::fs::write(&next, serde_json::to_vec(self)?)?;
        std::fs::rename(next, file)
    }

    /// The saved search that asks for the very same.
    pub fn same(&self, search: &Search) -> Option<u64> {
        self.saved.iter().find(|s| s.search == *search).map(|s| s.id)
    }

    /// Saves a search. One that is there already stays as it is, and its id comes back.
    pub fn add(&mut self, name: &str, folder: &str, search: Search) -> u64 {
        if let Some(id) = self.same(&search) {
            return id;
        }
        self.next = self.saved.iter().map(|s| s.id).max().unwrap_or(0).max(self.next) + 1;
        self.saved.push(Saved { id: self.next, name: name.trim().into(), folder: folder.into(), search, watch: Watch::default() });
        self.next
    }

    pub fn get(&mut self, id: u64) -> Option<&mut Saved> {
        self.saved.iter_mut().find(|s| s.id == id)
    }

    pub fn add_folder(&mut self, name: &str) -> bool {
        let name = name.trim();
        let new = !name.is_empty() && !self.folders.iter().any(|f| f == name);
        if new {
            self.folders.push(name.into());
        }
        new
    }

    pub fn rename_folder(&mut self, old: &str, name: &str) {
        let name = name.trim();
        if name.is_empty() || self.folders.iter().any(|f| f == name) {
            return;
        }
        self.folders.iter_mut().filter(|f| *f == old).for_each(|f| *f = name.into());
        self.saved.iter_mut().filter(|s| s.folder == old).for_each(|s| s.folder = name.into());
    }

    /// Its searches stay, outside of any folder.
    pub fn remove_folder(&mut self, name: &str) {
        self.folders.retain(|f| f != name);
        self.saved.iter_mut().filter(|s| s.folder == name).for_each(|s| s.folder.clear());
    }

    /// Moves a search one place up or down among those of its folder.
    pub fn shift(&mut self, id: u64, down: bool) {
        let Some(i) = self.saved.iter().position(|s| s.id == id) else { return };
        let same = |s: &Saved| s.folder == self.saved[i].folder;
        let to = if down { (i + 1..self.saved.len()).find(|j| same(&self.saved[*j])) } else { (0..i).rev().find(|j| same(&self.saved[*j])) };
        if let Some(j) = to {
            self.saved.swap(i, j);
        }
    }

    pub fn watched(&self) -> usize {
        self.saved.iter().filter(|s| s.watch.on).count()
    }

    /// Notes a search that was run.
    pub fn remember(&mut self, s: &Search) {
        self.past.retain(|p| p.1 != *s);
        self.past.insert(0, (unix_now(), s.clone()));
        self.past.truncate(KEEP_PAST);
    }
}

/// Everything about searching that the page shows.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Desk {
    pub book: Arc<Book>,
    pub found: Option<Arc<Found>>,
    pub busy: bool,
    pub error: Option<String>,
    /// A search brought in from the site, to be taken over by the form once; its number tells it from the last.
    pub brought: Option<(u64, Arc<Search>)>,
}

/// What the user wants from the site next.
#[derive(Clone, Debug, PartialEq)]
pub enum Ask {
    Run(Search),
    /// The next ten of the results shown.
    More,
    /// League and id of a search made on the site.
    Bring(String, String),
}

#[cfg(test)]
mod tests {
    use super::*;

    fn line(id: &str, min: Option<f64>) -> Line {
        Line { id: id.into(), text: id.into(), range: [min, None], ..Line::default() }
    }

    fn sample() -> Search {
        let mut s = Search { base: "Gold Ring".into(), price: [Some(1.0), Some(5.0)], currency: "divine".into(), ..Search::default() };
        s.set_option("type_filters/category", "accessory.ring");
        s.set_option("misc_filters/corrupted", "false");
        s.ranges.insert("type_filters/ilvl".into(), [Some(80.0), None]);
        s.groups = vec![
            Group { lines: vec![line("explicit.life", Some(80.0))], ..Group::default() },
            Group { kind: "count".into(), range: [Some(2.0), None], lines: vec![line("a", None), line("b", None), line("c", Some(3.0))] },
            Group { kind: "not".into(), range: [None; 2], lines: vec![line("bad", None)] },
        ];
        s
    }

    #[test]
    fn query_has_what_the_site_wants() {
        let s = sample();
        let v = s.query(false, |_| vec![]);
        let q = &v["query"];
        assert_eq!((&q["type"], &q["status"]["option"], &v["sort"]["price"]), (&json!("Gold Ring"), &json!("securable"), &json!("asc")));
        assert_eq!(q["stats"][0], json!({ "type": "and", "filters": [{ "id": "explicit.life", "value": { "min": 80.0 } }] }));
        assert_eq!((&q["stats"][1]["value"]["min"], q["stats"][2].get("value")), (&json!(2.0), None));
        assert_eq!(q["filters"]["trade_filters"]["filters"]["price"], json!({ "min": 1.0, "max": 5.0, "option": "divine" }));
        assert_eq!(q["filters"]["type_filters"]["filters"]["ilvl"]["min"], 80.0);
        assert_eq!(q["filters"]["misc_filters"]["filters"]["corrupted"]["option"], "false");
        assert_eq!(s.query(true, |_| vec![])["sort"]["indexed"], "desc");
        assert!(Search::default().is_empty() && !s.is_empty());
        assert_eq!(Search::default().query(false, |_| vec![])["query"]["stats"][0]["filters"], json!([]));
    }

    #[test]
    fn a_query_survives_the_way_there_and_back() {
        let s = sample();
        assert_eq!(Search::from_query(&s.query(false, |_| vec![]), |_| None), Some(s));
        let foreign = json!({ "query": { "name": { "option": "Andvarius" }, "status": { "option": "online" },
            "stats": [{ "type": "weight", "value": { "min": 100 }, "filters": [{ "id": "x", "value": { "weight": 3.5 }, "disabled": true }] }],
            "filters": { "misc_filters": { "filters": { "mutated": { "option": "true" } } }, "trade_filters": { "filters": { "account": { "input": "A#1" } } } } } });
        let s = Search::from_query(&foreign, |i| Some(format!("mod {i}"))).unwrap();
        assert_eq!((s.name.as_str(), s.groups[0].lines[0].weight, s.groups[0].lines[0].off), ("Andvarius", Some(3.5), true));
        assert_eq!(s.groups[0].lines[0].text, "mod x");
        let back = &s.query(false, |_| vec![])["query"]["filters"];
        assert_eq!((&back["misc_filters"]["filters"]["mutated"]["option"], &back["trade_filters"]["filters"]["account"]["input"]), (&json!("true"), &json!("A#1")));
        assert!(Search::from_query(&json!({}), |_| None).is_none() && Search::from_query(&json!("x"), |_| None).is_none());
    }

    #[test]
    fn codes() {
        let s = sample();
        let code = s.code();
        assert_eq!(Search::from_code(&format!("şuna bak: {code} güzel")), Some(s));
        for cut in 0..code.len() {
            assert!(Search::from_code(&code[..cut]).is_none(), "{cut}");
        }
        let mut wrong = code.clone().into_bytes();
        let mid = wrong.len() / 2;
        wrong[mid] = if wrong[mid] == b'A' { b'B' } else { b'A' };
        assert!(Search::from_code(&String::from_utf8(wrong).unwrap()).is_none());
        for bad in ["", "SF1-", "SF1-!!!", "SF1-A", "SF2-abcd", "SF1-ğü"] {
            assert!(Search::from_code(bad).is_none(), "{bad}");
        }
        for n in 0..5usize {
            let b: Vec<u8> = (0..n as u8).map(|i| i * 77).collect();
            assert_eq!(from_64(&to_64(&b)), Some(b));
        }
    }

    #[test]
    fn links() {
        let id = |l: &str, i: &str| Some(Link::Id(l.into(), i.into()));
        assert_eq!(link("https://www.pathofexile.com/trade2/search/poe2/Rise%20of%20X/Ab12Cd34"), id("Rise of X", "Ab12Cd34"));
        assert_eq!(link("bak https://pathofexile.com/trade2/search/poe2/Standard/Ab12Cd34/live diye"), id("Standard", "Ab12Cd34"));
        assert_eq!(link("https://www.pathofexile.com/trade2/search/poe2/Standard?q=%7B%22query%22:%7B%7D%7D"), Some(Link::Query("Standard".into(), json!({ "query": {} }))));
        let now = "https://www.pathofexile.com/trade2/search/poe2/X/H4sIAAAAAAAAA1WNwQrDMAiGX2V4LnuAPsZ2HCW4xnaCJCGawyh999kNRurFX_k-3WBhMaoK4wZWMVLoFl2cswgWpSPnYpwTjC40gt1rADU0Bx-d5JmjU261mK-_FiwbShBe3JwGsHfxm4ApfsfjTNPTE6W5VXyK83_8jqW8uNLlxmmF_QPnbGRlxgAAAA";
        let Some(Link::Query(l, q)) = link(now) else { panic!("the query is in the id") };
        let s = Search::from_query(&q, |_| None).unwrap();
        assert_eq!((l.as_str(), s.base.as_str(), s.groups[0].lines[0].id.as_str()), ("X", "Sapphire Ring", "pseudo.pseudo_total_life"));
        assert!(matches!(link(&now[..now.len() - 60]), Some(Link::Id(..))), "cut short it is no query");
        for bad in ["", "https://evil.test/trade2/search/poe2/A/Ab12Cd34", "https://www.pathofexile.com/trade2/search/poe2/Standard", "https://www.pathofexile.com/trade2/search/poe2/S/../x", "https://www.pathofexile.com/trade2/search/poe2/S?q=%7B"] {
            assert_eq!(link(bad), None, "{bad}");
        }
    }

    #[test]
    fn watches_tell_only_what_is_new() {
        let ids = |l: &[&str]| l.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        let mut w = Watch { on: true, ..Watch::default() };
        assert!(w.due(1_000));
        assert!(w.take(&ids(&["a", "b"]), 1_000).is_empty());
        assert!(!w.due(1_299) && w.due(1_300));
        assert_eq!(w.take(&ids(&["c", "a"]), 1_300), ["c"]);
        for n in 0..200 {
            w.take(&ids(&["a"]), 2_000 + n);
        }
        assert!(!w.on, "it rests after a long silence");
        let mut none = Watch { on: true, ..Watch::default() };
        none.take(&[], 5);
        assert_eq!(none.take(&ids(&["x"]), 900), ["x"], "the first listing ever is news too");
    }

    #[test]
    fn book() {
        let mut b = Book::default();
        assert!(b.add_folder("Build") && !b.add_folder(" Build ") && !b.add_folder(""));
        let of = |term: &str| Search { term: term.into(), ..sample() };
        let (x, y, z) = (b.add("x", "Build", of("x")), b.add("y", "", of("y")), b.add("z", "Build", of("z")));
        // The same once more is the one that is there.
        assert_eq!((b.same(&of("y")), b.same(&of("w")), b.add("again", "Build", of("y")), b.saved.len()), (Some(y), None, y, 3));
        assert_eq!(b.get(y).map(|s| s.name.as_str()), Some("y"));
        b.shift(z, false);
        assert_eq!(b.saved.iter().map(|s| s.id).collect::<Vec<_>>(), [z, y, x]);
        b.shift(z, false);
        b.rename_folder("Build", "Yeni");
        assert!(b.saved.iter().filter(|s| s.folder == "Yeni").count() == 2);
        b.remove_folder("Yeni");
        assert!(b.folders.is_empty() && b.saved.iter().all(|s| s.folder.is_empty()));
        for _ in 0..3 {
            b.remember(&sample());
        }
        assert_eq!(b.past.len(), 1);
    }

    #[test]
    fn modifiers_are_found_by_words() {
        let all = stat_texts(&json!({ "result": [{ "entries": [
            { "id": "explicit.a", "text": "# to maximum [Life]" }, { "id": "explicit.b", "text": "Gain # to maximum Life for each thing in the area around you" },
            { "id": "rune.a", "text": "# to maximum Life" }, { "id": "explicit.c", "text": "# to Mana" }] }] }));
        let ids = |q: &str| find_stats(&all, q, 9).iter().map(|s| s.id.clone()).collect::<Vec<_>>();
        assert_eq!(ids("life max"), ["explicit.a", "explicit.b", "rune.a"]);
        assert_eq!(ids("rune life"), ["rune.a"]);
        assert!(ids("  ").is_empty());
    }

    #[test]
    fn what_items_can_roll_is_offered_first_and_once() {
        let texts = [
            "#% less [MovementVelocity|Movement Speed]", "#% increased [MovementVelocity|Movement Speed]", "# to maximum Life per Level", "# to maximum [Life]", "#% to Fire Resistance",
            "#% Fire Resistance while on full Life", "#% less Attack Speed", "#% increased [Attack] Speed", "#% increased [Attack] Speed (Local)", "# to [Spirit|Spirit]", "# to [Spirit|Spirit]", "# Spirit",
        ];
        let entries: Vec<Value> = texts.iter().enumerate().map(|(n, t)| json!({ "id": format!("explicit.{n}"), "text": t })).collect();
        let all = stat_texts(&json!({ "result": [{ "entries": entries }] }));
        let first = |q: &str| find_stats(&all, q, 9)[0].text.clone();
        assert_eq!(["movement speed", "maximum life", "fire resistance", "attack speed", "spirit"].map(first), ["#% increased Movement Speed", "# to maximum Life", "#% to Fire Resistance", "#% increased Attack Speed", "# to Spirit"]);
        let spirit: Vec<_> = find_stats(&all, "to spirit", 9).iter().map(|s| (s.id.as_str(), s.twins.clone())).collect();
        assert_eq!(spirit, [("explicit.9", vec!["explicit.10".to_string()])]);
    }

    #[test]
    fn local_modifiers_are_offered_where_they_belong() {
        let texts = ["#% increased Attack Speed (Local)", "#% increased Attack Speed", "# to Armour (Local)", "# to Armour", "# to maximum Life"];
        let entries: Vec<Value> = texts.iter().enumerate().map(|(n, t)| json!({ "id": format!("explicit.{n}"), "text": t })).collect();
        let all = stat_texts(&json!({ "result": [{ "entries": entries }] }));
        let first = |q: &str, kind: &str| find_stats_for(&all, q, 9, kind)[0].id.clone();
        for kind in ["accessory.ring", "armour.gloves", "armour.quiver", ""] {
            assert_eq!(first("attack speed", kind), "explicit.1", "{kind}");
        }
        assert_eq!(first("attack speed", "weapon.bow"), "explicit.0");
        assert_eq!(["armour.chest", "accessory.belt", "weapon.bow"].map(|k| first("to armour", k)), ["explicit.2", "explicit.3", "explicit.3"]);
        // The other one can still be had.
        assert_eq!(find_stats_for(&all, "attack speed", 9, "accessory.ring").len(), 2);
    }

    #[test]
    fn turkish_words_find_modifiers() {
        let texts = [
            "# to maximum Life", "Arcane Surge gives # to Mana", "#% to Fire Resistance", "#% increased Attack Speed", "#% increased Critical Hit Chance", "# to maximum Mana",
            "# to Spirit", "#% to all Elemental Resistances", "#% increased Cast Speed", "#% increased Energy Shield", "Enemies can have less Armour",
        ];
        let entries: Vec<Value> = texts.iter().enumerate().map(|(n, t)| json!({ "id": format!("explicit.{n}"), "text": t })).collect();
        let all = stat_texts(&json!({ "result": [{ "entries": entries }] }));
        let first = |q: &str| find_stats(&all, q, 9).first().map_or(String::new(), |s| s.text.clone());
        for (q, want) in [
            ("can", 0), ("CAN", 0), ("maksimum can", 0), ("ateş direnci", 2), ("ates diren", 2), ("saldırı hızı", 3), ("SALDIRI HIZI", 3), ("kritik şans", 4), ("mana", 5), ("ruh", 6),
            ("tüm dirençler", 7), ("büyü hızı", 8), ("enerji kalkanı", 9), ("maximum life", 0), ("fire resist", 2), ("arcane", 1),
        ] {
            assert_eq!(first(q), all[want].text, "{q}");
        }
        assert!(find_stats(&all, "can", 9).iter().all(|s| s.low.contains("life")));
        assert!(find_stats(&all, "elma", 9).is_empty());
    }

    #[test]
    fn numbers_the_wrong_way_round_are_named() {
        let mut s = Search { groups: vec![Group { lines: vec![line("a", Some(5.0))], ..Group::default() }], ..Search::default() };
        assert_eq!(s.problem(), None);
        s.groups[0].lines[0].range = [Some(5.0), Some(4.0)];
        assert_eq!(s.problem(), Some("a"));
        s.groups[0].lines[0].off = true;
        assert_eq!(s.problem(), None);
        s.ranges.insert("req_filters/lvl".into(), [Some(90.0), Some(10.0)]);
        assert_eq!(s.problem(), Some("req_filters/lvl"));
        s.price = [Some(2.0), Some(1.0)];
        assert_eq!(s.problem(), Some("price"));
    }

    #[test]
    fn a_new_search_stays_in_its_league() {
        let s = Search { league: "HC X".into(), status: "any".into(), name: "Y".into(), ..Search::default() }.anew();
        assert_eq!((s.league.as_str(), s.status.as_str(), s.name.as_str()), ("HC X", "any", ""));
    }

    #[test]
    fn either_id_of_a_modifier_will_do() {
        let twins = |id: &str| if id == "a" { vec!["b".to_string(), "c|1".to_string()] } else { vec![] };
        let of = |kind: &str| Search { groups: vec![Group { kind: kind.into(), range: [None; 2], lines: vec![line("a", Some(5.0)), line("x", None)] }], ..Search::default() }.query(false, twins)["query"]["stats"].take();
        let same = json!([{ "id": "a", "value": { "min": 5.0 } }, { "id": "b", "value": { "min": 5.0 } }]);
        assert_eq!(of("and"), json!([{ "type": "count", "value": { "min": 1 }, "filters": same }, { "type": "and", "filters": [{ "id": "x" }] }]));
        assert_eq!(of("not")[0]["filters"].as_array().unwrap().len(), 3);
        assert_eq!((&of("count")[0]["value"]["min"], of("count")[0]["filters"].as_array().unwrap().len()), (&json!(1.0), 3));
    }
}
