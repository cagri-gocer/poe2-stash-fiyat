//! Statik veri: eşya boyutları/sınıfları ve trade sitesinin stat tablosu.

use crate::item::Mod;
use serde_json::Value;
use std::collections::HashMap;
use std::sync::OnceLock;

pub struct Base {
    pub w: u32,
    pub h: u32,
    pub class: &'static str,
}

fn bases() -> &'static HashMap<&'static str, Base> {
    static B: OnceLock<HashMap<&'static str, Base>> = OnceLock::new();
    B.get_or_init(|| {
        include_str!("../data/bases.tsv")
            .lines()
            .filter_map(|l| {
                let mut f = l.trim_end().split('\t');
                let name = f.next()?;
                Some((name, Base { w: f.next()?.parse().ok()?, h: f.next()?.parse().ok()?, class: f.next()? }))
            })
            .collect()
    })
}

pub fn base(name: &str) -> Option<&'static Base> {
    bases().get(name)
}

/// Every base type with its class.
pub fn base_names() -> impl Iterator<Item = (&'static str, &'static str)> {
    bases().iter().map(|(n, b)| (*n, b.class))
}

/// Longest known base name contained as whole words in a magic item's full name.
pub fn find_base_in(full: &str) -> Option<&'static str> {
    let words: Vec<&str> = full.split(' ').collect();
    for len in (1..=words.len()).rev() {
        for start in 0..=words.len() - len {
            if let Some((k, _)) = bases().get_key_value(words[start..start + len].join(" ").as_str()) {
                return Some(k);
            }
        }
    }
    None
}

/// Name the game prints for a class id ("TowerShield" -> "Tower Shields").
pub fn class_name(id: &str) -> Option<&'static str> {
    tables().classes.get(id).map(String::as_str)
}

/// Areas, modifiers and search tokens, prepared by `poe2-hermes veri`.
const GAME: &str = include_str!("../data/oyun.json");

/// Modifiers of one kind, best tier first.
#[derive(serde::Deserialize)]
pub struct Family {
    /// "p" prefix, "s" suffix.
    pub k: String,
    /// 1 if only desecration gives it.
    #[serde(default)]
    pub d: u8,
    /// Words the game files it under.
    pub g: Vec<String>,
    /// Name, item level it needs and text.
    pub t: Vec<(String, u32, String)>,
}

/// A modifier and the shortest text that finds it in the game's search.
#[derive(serde::Deserialize)]
pub struct Token {
    pub k: String,
    pub t: String,
    pub r: String,
}

/// The game's own data as the pages use it.
#[derive(serde::Deserialize)]
pub struct Tables {
    /// Name the game prints by class id.
    classes: HashMap<String, String>,
    /// Name, act, level and kind (as in `Area`) by code.
    pub areas: std::collections::BTreeMap<String, (String, u32, u32, String)>,
    pub links: HashMap<String, Vec<String>>,
    pub families: Vec<Family>,
    /// Item kinds and their families.
    pub groups: std::collections::BTreeMap<String, Vec<usize>>,
    pub regex: HashMap<String, Vec<Token>>,
}

pub fn tables() -> &'static Tables {
    static T: OnceLock<Tables> = OnceLock::new();
    T.get_or_init(|| serde_json::from_str(GAME).expect("data/oyun.json"))
}

/// A family's text as a template, and the lowest and highest value for each of its numbers.
pub fn spread(text: &str) -> (String, Vec<(f64, f64)>) {
    let (mut low, mut high, mut rest) = (String::new(), String::new(), text);
    while let Some((before, after)) = rest.split_once('(') {
        let inner = after.split_once(')').and_then(|(r, after)| {
            // The first sign may be a minus.
            let (n, _) = r.char_indices().skip(1).find(|(_, c)| *c == '-')?;
            (r[..n].parse::<f64>().is_ok() && r[n + 1..].parse::<f64>().is_ok()).then_some((&r[..n], &r[n + 1..], after))
        });
        for (out, n) in [(&mut low, 0), (&mut high, 1)] {
            out.push_str(before);
            match inner {
                Some(r) => out.push_str([r.0, r.1][n]),
                None => out.push('('),
            }
        }
        rest = inner.map_or(after, |r| r.2);
    }
    let ((tpl, a), (_, b)) = (template(&(low + rest)), template(&(high + rest)));
    (tpl, a.into_iter().zip(b).map(|(a, b)| (a.min(b), a.max(b))).collect())
}

/// Families by the template of their text: what an item can roll.
pub fn rolls() -> &'static HashMap<String, Vec<usize>> {
    static R: OnceLock<HashMap<String, Vec<usize>>> = OnceLock::new();
    R.get_or_init(|| {
        let mut all: HashMap<String, Vec<usize>> = HashMap::new();
        for (n, f) in tables().families.iter().enumerate() {
            if let Some(t) = f.t.first() {
                all.entry(spread(&t.2.replace('\n', " ")).0).or_default().push(n);
            }
        }
        all
    })
}

pub struct Area {
    pub name: &'static str,
    /// h: hideout, t: town, c: campaign, m: map, o: other
    pub kind: char,
}

pub fn area(code: &str) -> Option<Area> {
    let (name, _, _, kind) = tables().areas.get(code)?;
    Some(Area { name, kind: kind.chars().next()? })
}

/// Trade site category for a game item class; `None` means "search by base type".
pub fn trade_category(class: &str) -> Option<&'static str> {
    Some(match class {
        "Two Hand Sword" => "weapon.twosword",
        "One Hand Sword" => "weapon.onesword",
        "Two Hand Axe" => "weapon.twoaxe",
        "One Hand Axe" => "weapon.oneaxe",
        "Two Hand Mace" => "weapon.twomace",
        "One Hand Mace" => "weapon.onemace",
        "Dagger" => "weapon.dagger",
        "Claw" => "weapon.claw",
        "Spear" => "weapon.spear",
        "Flail" => "weapon.flail",
        "Warstaff" => "weapon.warstaff",
        "Talisman" => "weapon.talisman",
        "Bow" => "weapon.bow",
        "Crossbow" => "weapon.crossbow",
        "Wand" => "weapon.wand",
        "Sceptre" => "weapon.sceptre",
        "Staff" => "weapon.staff",
        "TrapTool" => "weapon.trap",
        "Helmet" => "armour.helmet",
        "Body Armour" => "armour.chest",
        "Gloves" => "armour.gloves",
        "Boots" => "armour.boots",
        "Quiver" => "armour.quiver",
        "TowerShield" => "armour.towershield",
        "Targe" => "armour.targe",
        "CrestShield" => "armour.crestshield",
        "Buckler" => "armour.buckler",
        "Focus" => "armour.focus",
        "Ring" => "accessory.ring",
        "Amulet" => "accessory.amulet",
        "Belt" => "accessory.belt",
        "Jewel" => "jewel",
        _ => return None,
    })
}

/// "[Resistances|Cold Resistance]" -> "Cold Resistance", "[Physical]" -> "Physical".
pub fn strip_markup(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(open) = rest.find('[') {
        let Some(len) = rest[open..].find(']') else { break };
        out.push_str(&rest[..open]);
        let inner = &rest[open + 1..open + len];
        out.push_str(inner.rsplit('|').next().unwrap_or(inner));
        rest = &rest[open + len + 1..];
    }
    out.push_str(rest);
    out
}

fn parse_number(s: &str) -> f64 {
    // A separator followed by exactly three final digits groups thousands; else it is decimal.
    let grouped = s
        .rfind(['.', ','])
        .is_some_and(|p| s.len() - p - 1 == 3 && !s.starts_with("0"));
    let cleaned: String = if grouped {
        s.chars().filter(char::is_ascii_digit).collect()
    } else {
        s.replace(',', ".")
    };
    cleaned.parse().unwrap_or(0.0)
}

/// A number as people type it: "1.000", "1,000" and "12.345,5" group thousands, "1,5" and "0.125" do not.
pub fn typed_number(text: &str) -> Option<f64> {
    let text = text.trim();
    let (sign, digits) = match text.strip_prefix('-') {
        Some(rest) => (-1.0, rest),
        None => (1.0, text.strip_prefix('+').unwrap_or(text)),
    };
    if !digits.contains(|c: char| c.is_ascii_digit()) || digits.contains(|c: char| !c.is_ascii_digit() && c != '.' && c != ',') {
        return None;
    }
    // Groups of three behind a first one of up to three, which does not begin with a zero.
    let grouped = |s: &str, by: char| {
        let mut parts = s.split(by);
        let first = parts.next().unwrap_or("");
        (1..=3).contains(&first.len()) && !first.starts_with('0') && parts.all(|p| p.len() == 3 && !p.contains(['.', ',']))
    };
    let plain = |s: &str| s.chars().filter(char::is_ascii_digit).collect::<String>();
    let number = match digits.rfind(['.', ',']) {
        None => digits.to_string(),
        Some(at) => {
            let (mark, other) = if digits[at..].starts_with('.') { ('.', ',') } else { (',', '.') };
            let (whole, part) = (&digits[..at], &digits[at + 1..]);
            if grouped(digits, mark) {
                plain(digits)
            } else if whole.contains(mark) || whole.contains(other) && !grouped(whole, other) {
                return None;
            } else {
                format!("{}.{part}", plain(whole))
            }
        }
    };
    number.parse::<f64>().ok().filter(|v| v.is_finite()).map(|v| v * sign)
}

/// A number for a field to be edited in, so that [`typed_number`] reads the same from it.
pub fn number_text(v: f64, mark: &str) -> String {
    let s = format!("{v}");
    // "1.234" would be read as a thousand and more.
    let s = if typed_number(&s) == Some(v) { s } else { s + "0" };
    s.replace('.', mark)
}

/// The highest tier of waystones there is.
pub fn top_waystone() -> u32 {
    base_names().filter_map(|(n, _)| n.strip_prefix("Waystone (Tier ")?.strip_suffix(')')?.parse().ok()).max().unwrap_or(16)
}

/// Replaces numbers with '#', returning the lowercase template and the values.
pub fn template(text: &str) -> (String, Vec<f64>) {
    let chars: Vec<char> = text.chars().collect();
    let (mut out, mut vals, mut i) = (String::new(), Vec::new(), 0);
    while i < chars.len() {
        let c = chars[i];
        let next = chars.get(i + 1).copied().unwrap_or(' ');
        let signed = matches!(c, '+' | '-') && (next.is_ascii_digit() || next == '#');
        let word_before = i > 0 && chars[i - 1].is_alphanumeric();
        if signed && !word_before && next == '#' {
            i += 1; // "+#" and "#" are the same stat
            continue;
        }
        if c.is_ascii_digit() || (signed && !word_before) {
            let neg = c == '-';
            let mut j = if signed { i + 1 } else { i };
            let start = j;
            while j < chars.len()
                && (chars[j].is_ascii_digit()
                    || (matches!(chars[j], '.' | ',') && chars.get(j + 1).is_some_and(char::is_ascii_digit)))
            {
                j += 1;
            }
            let v = parse_number(&chars[start..j].iter().collect::<String>());
            vals.push(if neg { -v } else { v });
            out.push('#');
            i = j;
            continue;
        }
        out.extend(c.to_lowercase());
        i += 1;
    }
    (out.trim().to_string(), vals)
}

struct Stat {
    id: String,
    local: bool,
    /// Number of real '#' placeholders; zero means the stat takes no value.
    slots: usize,
}

/// Lookup from mod text to trade stat id.
pub struct Stats {
    texts: HashMap<String, Vec<Stat>>,
    twins: HashMap<String, Vec<String>>,
}

/// The site lists some modifiers under several ids with the very same text, and has listings under
/// more than one of them. For each such id the others.
pub fn twins(v: &Value) -> HashMap<String, Vec<String>> {
    let mut same: HashMap<(&str, String), Vec<&str>> = HashMap::new();
    for e in v["result"].as_array().into_iter().flatten().flat_map(|g| g["entries"].as_array().into_iter().flatten()) {
        if let (Some(id), Some(text)) = (e["id"].as_str(), e["text"].as_str()) {
            let ids = same.entry((id.split('.').next().unwrap_or(""), strip_markup(text))).or_default();
            if !ids.contains(&id) {
                ids.push(id);
            }
        }
    }
    let of = |ids: &Vec<&str>, id: &str| ids.iter().filter(|i| **i != id).map(|i| i.to_string()).collect();
    same.values().filter(|ids| ids.len() > 1).flat_map(|ids| ids.iter().map(|id| (id.to_string(), of(ids, id)))).collect()
}

#[derive(Debug, PartialEq)]
pub struct StatFilter {
    pub id: String,
    pub value: Option<f64>,
}

impl Stats {
    pub fn from_json(v: &Value) -> Stats {
        let mut map: HashMap<String, Vec<Stat>> = HashMap::new();
        for group in v["result"].as_array().into_iter().flatten() {
            for e in group["entries"].as_array().into_iter().flatten() {
                let (Some(id), Some(text)) = (e["id"].as_str(), e["text"].as_str()) else { continue };
                let clean = strip_markup(text);
                let bare = clean.strip_suffix(" (Local)");
                let body = bare.unwrap_or(&clean);
                let kind = id.split('.').next().unwrap_or("");
                map.entry(format!("{kind}:{}", template(body).0)).or_default().push(Stat {
                    id: id.to_string(),
                    local: bare.is_some(),
                    slots: body.matches('#').count(),
                });
            }
        }
        Stats { texts: map, twins: twins(v) }
    }

    /// Other ids of the same modifier.
    pub fn twins(&self, id: &str) -> Vec<String> {
        self.twins.get(id).cloned().unwrap_or_default()
    }

    /// Resolves a mod; `local` prefers the weapon/armour-local variant of a stat.
    pub fn resolve(&self, m: &Mod, local: bool) -> Option<StatFilter> {
        let (tpl, vals) = template(&strip_markup(&m.text));
        let mean = |v: &[f64]| (!v.is_empty()).then(|| v.iter().sum::<f64>() / v.len() as f64);
        if let Some(id) = &m.stat_id {
            return Some(StatFilter { id: id.clone(), value: mean(&vals) });
        }
        let flipped = if tpl.contains("reduced") {
            tpl.replace("reduced", "increased")
        } else {
            tpl.replace("increased", "reduced")
        };
        let kinds = if m.kind == "explicit" { vec!["explicit"] } else { vec![m.kind.as_str(), "explicit"] };
        for (t, sign) in [(&tpl, 1.0), (&flipped, -1.0)] {
            for kind in &kinds {
                if let Some(list) = self.texts.get(&format!("{kind}:{t}")) {
                    let s = list.iter().find(|s| s.local == local).unwrap_or(&list[0]);
                    let value = if s.slots == 0 { None } else { mean(&vals).map(|v| v * sign) };
                    return Some(StatFilter { id: s.id.clone(), value });
                }
            }
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn m(text: &str) -> Mod {
        Mod { kind: "explicit".into(), text: text.into(), ..Mod::default() }
    }

    #[test]
    fn typed_numbers() {
        for (text, n) in [
            ("1.000", 1000.0), ("1,000", 1000.0), ("1.200", 1200.0), ("1.000.000", 1e6), ("12.345,5", 12345.5), ("12,345.5", 12345.5), ("1.234,567", 1234.567), ("999.999", 999_999.0),
            ("0,125", 0.125), ("0.125", 0.125), ("1.5", 1.5), ("1,5", 1.5), ("1.2345", 1.2345), ("1234.567", 1234.567), ("00.125", 0.125), (".125", 0.125), ("1.", 1.0), ("12", 12.0), (" 7 ", 7.0), ("-1.000", -1000.0), ("-1,5", -1.5), ("+3", 3.0), ("0", 0.0),
        ] {
            assert_eq!(typed_number(text), Some(n), "{text}");
        }
        for text in ["", "-", ".", ",", "abc", "-5abc", "1.00.000", "1.000.00", "1,2,3", "1.000,000,0", "1e5", "inf", "NaN", "1 000", "--5", "12.34,5"] {
            assert_eq!(typed_number(text), None, "{text}");
        }
    }

    #[test]
    fn a_number_put_up_for_editing_reads_the_same() {
        for v in [1.234, 12.345, 999.999, 0.125, 0.911, 1.5, 1234.567, 1000.0, 1e6, -1.234, -12.0, 0.0, 3.05, 1.2345, 100.125] {
            for mark in [".", ","] {
                assert_eq!(typed_number(&number_text(v, mark)), Some(v), "{v} {mark}");
            }
        }
        assert_eq!((number_text(1.234, ","), number_text(1.5, ",")), ("1,2340".into(), "1,5".into()));
    }

    #[test]
    fn waystones_end_at_a_tier() {
        assert_eq!(top_waystone(), 16);
    }

    #[test]
    fn templates() {
        assert_eq!(template("+35% to Fire Resistance"), ("#% to fire resistance".into(), vec![35.0]));
        assert_eq!(template("Adds 3 to 7 Cold Damage").1, vec![3.0, 7.0]);
        assert_eq!(template("Leeches 5,41% of Damage").1, vec![5.41]);
        assert_eq!(template("+1.234 to Armour").1, vec![1234.0]);
        assert_eq!(template("-12% to Chaos Resistance").1, vec![-12.0]);
        assert_eq!(strip_markup("+9 to [Intelligence|Int] and [Life]"), "+9 to Int and Life");
    }

    #[test]
    fn families_say_what_can_roll() {
        assert_eq!(spread("Adds (34-51) to (58-86) Physical Damage"), ("adds # to # physical damage".into(), vec![(34.0, 51.0), (58.0, 86.0)]));
        assert_eq!(spread("(30-20)% reduced Movement Speed (Local)"), ("#% reduced movement speed (local)".into(), vec![(20.0, 30.0)]));
        assert_eq!(spread("35% increased Movement Speed").1, vec![(35.0, 35.0)]);
        assert!(rolls().contains_key("# to spirit") && rolls().contains_key("#% increased movement speed") && !rolls().contains_key("#% less movement speed"));
    }

    #[test]
    fn stat_lookup() {
        let s = Stats::from_json(&json!({"result":[{"entries":[
            {"id":"explicit.a","text":"#% to [Resistances|Fire Resistance]"},
            {"id":"explicit.loc","text":"# to Armour (Local)"},
            {"id":"explicit.glob","text":"# to Armour"},
            {"id":"explicit.red","text":"#% reduced Flask Charges used"},
            {"id":"explicit.flag","text":"Cannot be Frozen"}
        ]}]}));
        assert_eq!(s.resolve(&m("+35% to Fire Resistance"), false), Some(StatFilter { id: "explicit.a".into(), value: Some(35.0) }));
        assert_eq!(s.resolve(&m("+50 to Armour"), true).unwrap().id, "explicit.loc");
        assert_eq!(s.resolve(&m("+50 to Armour"), false).unwrap().id, "explicit.glob");
        assert_eq!(s.resolve(&m("10% increased Flask Charges used"), false).unwrap().value, Some(-10.0));
        assert_eq!(s.resolve(&m("Cannot be Frozen"), false).unwrap().value, None);
        assert!(s.resolve(&m("Some flavour text"), false).is_none());
    }

    #[test]
    fn base_table() {
        let b = base("Iron Ring").unwrap();
        assert_eq!((b.w, b.h, trade_category(b.class)), (1, 1, Some("accessory.ring")));
        assert_eq!(find_base_in("Runner's Padded Leggings of the Seal"), Some("Padded Leggings"));
    }
}
