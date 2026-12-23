//! Eşya modeli: oyunun Ctrl+C metni ve trade sitesinin JSON'u aynı yapıya çevrilir.

use crate::data;
use serde::{Deserialize, Serialize};
use serde_json::Value;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Rarity {
    Normal,
    Magic,
    Rare,
    Unique,
    Gem,
    Currency,
    Other,
}

impl Rarity {
    fn parse(s: &str) -> Rarity {
        match s.trim() {
            "Normal" => Rarity::Normal,
            "Magic" => Rarity::Magic,
            "Rare" => Rarity::Rare,
            "Unique" => Rarity::Unique,
            "Gem" => Rarity::Gem,
            "Currency" => Rarity::Currency,
            _ => Rarity::Other,
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Mod {
    /// "explicit", "implicit", "rune" ...
    pub kind: String,
    pub text: String,
    /// Trade stat id, when the source already provides it.
    pub stat_id: Option<String>,
    /// "P1" (best prefix) or "S3"; unknown for texts copied without the advanced view.
    #[serde(default)]
    pub tier: Option<String>,
    /// How good the roll is within its tier, 0 to 1.
    #[serde(default)]
    pub roll: Option<f64>,
    /// Lowest and highest value of the tier, the mean where the line has several numbers.
    #[serde(default)]
    pub range: Option<(f64, f64)>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Item {
    pub name: String,
    pub base: String,
    pub rarity: Rarity,
    pub stack: u32,
    pub item_level: u32,
    pub gem_level: Option<u32>,
    pub identified: bool,
    pub corrupted: bool,
    pub mods: Vec<Mod>,
    /// Lines such as ("Energy Shield", "214") printed above the modifiers.
    #[serde(default)]
    pub props: Vec<(String, String)>,
    /// Class name as the game prints it; empty for items from the trade site.
    #[serde(default)]
    pub class: String,
    /// Address of the item's picture; only the trade site gives one.
    #[serde(default)]
    pub icon: String,
    /// Prefixes and suffixes; only the game's advanced text names every single one.
    #[serde(default)]
    pub affixes: Option<(u8, u8)>,
}

impl Item {
    /// The name by which sites and searches know it: the unique's own, else the base without its level.
    pub fn known_as(&self) -> &str {
        let n = if self.rarity == Rarity::Unique && !self.name.is_empty() { &self.name } else { &self.base };
        n.split(" (").next().unwrap_or(n)
    }

    /// Its page on poe2db.
    pub fn wiki(&self) -> String {
        let safe = |b: u8| b.is_ascii_alphanumeric() || b"_-',.".contains(&b);
        let name = self.known_as().replace(' ', "_");
        name.bytes().fold("https://poe2db.tw/us/".to_string(), |u, b| if safe(b) { u + &(b as char).to_string() } else { format!("{u}%{b:02X}") })
    }

    /// Text for the game's own search box that finds more of the same.
    pub fn search_text(&self) -> String {
        let n = if self.rarity == Rarity::Unique && !self.name.is_empty() { &self.name } else { &self.base };
        // Brackets would group in the game's regular expressions.
        format!("\"{}\"", n.to_lowercase().replace(['(', ')'], "."))
    }

    pub fn prop(&self, name: &str) -> Option<&str> {
        self.props.iter().find(|(k, _)| k == name).map(|(_, v)| v.as_str())
    }

    /// First number of a property, such as 214 for "214" or 20 for "+20%".
    pub fn number(&self, name: &str) -> Option<f64> {
        data::template(self.prop(name)?).1.first().copied()
    }

    /// Physical, elemental and chaos damage per second.
    pub fn dps(&self) -> Option<[f64; 3]> {
        let rate = self.number("Attacks per Second")?;
        let mean = |names: &[&str]| -> f64 {
            let ranges = names.iter().filter_map(|n| self.prop(n)).flat_map(|v| v.split(", "));
            ranges
                .filter_map(|r| {
                    let (a, b) = r.split_once('-')?;
                    Some((grouped_int(a)? as f64 + grouped_int(b)? as f64) / 2.0)
                })
                .fold(0.0, |a, b| a + b)
        };
        let elemental = ["Elemental Damage", "Fire Damage", "Cold Damage", "Lightning Damage"];
        Some([mean(&["Physical Damage"]) * rate, mean(&elemental) * rate, mean(&["Chaos Damage"]) * rate])
    }

    /// Unique jewels roll different mods under one name, so the name alone has no useful price.
    pub fn priced_by_mods(&self) -> bool {
        let jewel = self.base.ends_with("Jewel") || data::base(&self.base).is_some_and(|b| b.class == "Jewel");
        matches!(self.rarity, Rarity::Rare | Rarity::Magic) || (self.rarity == Rarity::Unique && jewel)
    }

    /// Identity for pricing: equal keys share one price.
    pub fn price_key(&self) -> String {
        let mut k = format!(
            "{:?}|{}|{}|{}|{}",
            self.rarity, self.name, self.base, self.corrupted, self.identified
        );
        if self.priced_by_mods() {
            for m in &self.mods {
                k.push('|');
                k.push_str(&m.text);
            }
        }
        match self.rarity {
            Rarity::Gem => k.push_str(&format!("|{:?}", self.gem_level)),
            Rarity::Normal => k.push_str(&format!("|{}", self.item_level)),
            _ => {}
        }
        k
    }

    pub fn label(&self) -> &str {
        if self.name.is_empty() {
            &self.base
        } else {
            &self.name
        }
    }
}

/// Parses an integer such as "1,234", "1.234" or "1 234" (the game formats by locale).
fn grouped_int(s: &str) -> Option<u32> {
    let digits: String = s.chars().filter(char::is_ascii_digit).collect();
    digits.parse().ok()
}

fn level_in_parens(s: &str) -> Option<u32> {
    let rest = &s[s.find("(Level ")? + 7..];
    rest[..rest.find(')')?].parse().ok()
}

/// Parses the text the game puts on the clipboard for Ctrl+C. English client only.
pub fn parse_clipboard(text: &str) -> Option<Item> {
    let text = text.replace("\r\n", "\n");
    if !text.starts_with("Item Class:") && !text.starts_with("Rarity:") {
        return None;
    }
    let sections: Vec<Vec<&str>> = text
        .split("--------")
        .map(|s| s.lines().map(str::trim).filter(|l| !l.is_empty()).collect())
        .collect();

    let mut rarity = Rarity::Other;
    let mut names = Vec::new();
    let mut class = "";
    for line in &sections[0] {
        if let Some(c) = line.strip_prefix("Item Class:") {
            class = c.trim();
        }
        if let Some(r) = line.strip_prefix("Rarity:") {
            rarity = Rarity::parse(r);
        } else if !line.starts_with("Item Class:") && !line.starts_with("You cannot use") {
            names.push(*line);
        }
    }
    let first = *names.first()?;

    let mut item = Item {
        name: String::new(),
        base: String::new(),
        rarity,
        stack: 1,
        item_level: 0,
        gem_level: None,
        identified: !text.lines().any(|l| l.trim() == "Unidentified"),
        corrupted: text.lines().any(|l| matches!(l.trim(), "Corrupted" | "Twice Corrupted")),
        mods: Vec::new(),
        props: Vec::new(),
        class: class.to_string(),
        icon: String::new(),
        affixes: None,
    };
    match (rarity, names.get(1)) {
        (Rarity::Rare | Rarity::Unique, Some(base)) => {
            item.name = first.trim_start_matches("Foil ").to_string();
            item.base = base.to_string();
        }
        (Rarity::Magic, _) => item.base = data::find_base_in(first).unwrap_or(first).to_string(),
        _ => item.base = first.to_string(),
    }
    if let Some(b) = item.base.strip_prefix("Superior ") {
        item.base = b.to_string();
    }

    let mut past_item_level = false;
    // The advanced view announces every modifier; anything else down there is flavour text.
    let advanced = text.lines().any(|l| l.starts_with("{ "));
    let side = |s: &str| text.lines().filter(|l| l.starts_with("{ ") && l.split(['"', '(', '—']).next().is_some_and(|l| l.contains(s))).count() as u8;
    item.affixes = advanced.then(|| (side("Prefix Modifier"), side("Suffix Modifier")));
    for section in &sections[1..] {
        let mut head: Option<Head> = None;
        for line in section {
            if line.starts_with("{ ") {
                head = Some(Head::parse(line));
                continue;
            }
            if let Some(v) = line.strip_prefix("Stack Size:") {
                if let Some(n) = v.split('/').next().and_then(grouped_int) {
                    item.stack = n.max(1);
                }
            } else if let Some(v) = line.strip_prefix("Item Level:") {
                item.item_level = grouped_int(v).unwrap_or(0);
                past_item_level = true;
            } else if let Some(v) = line.strip_prefix("Level:") {
                // Gems list their own level first; requirements come later.
                let gem = rarity == Rarity::Gem || item.base.starts_with("Uncut ");
                if gem && item.gem_level.is_none() {
                    item.gem_level = v.split_whitespace().next().and_then(grouped_int);
                }
            } else if let Some((k, v)) = line.split_once(": ").filter(|(k, _)| !past_item_level && PROPS.contains(k)) {
                let v = v.replace(" (augmented)", "");
                item.props.push((k.into(), v.split(" (").next().unwrap_or("").trim().into()));
            } else if past_item_level && !line.starts_with("Note:") {
                let m = parse_mod_line(line);
                if let Some(h) = &head {
                    item.mods.push(h.apply(m));
                } else if !advanced || m.kind != "explicit" {
                    item.mods.push(m);
                }
            }
        }
    }
    if item.base.starts_with("Uncut ") {
        match (level_in_parens(&item.base), item.gem_level) {
            (Some(l), _) => item.gem_level = Some(l),
            (None, Some(l)) => item.base = format!("{} (Level {l})", item.base),
            _ => {}
        }
    }
    Some(item)
}

/// Properties worth keeping, as the game and the site name them.
const PROPS: [&str; 26] = [
    "Quality", "Armour", "Evasion Rating", "Energy Shield", "Block chance", "Runic Ward", "Spirit", "Physical Damage",
    "Elemental Damage", "Fire Damage", "Cold Damage", "Lightning Damage", "Chaos Damage", "Critical Hit Chance",
    "Attacks per Second", "Reload Time", "Revives Available", "Item Rarity", "Pack Size", "Monster Pack Size",
    "Monster Rarity", "Monster Effectiveness", "Waystone Drop Chance", "Waystone Tier", "Sockets", "Limited to",
];

/// `{ Prefix Modifier "Hale" (Tier: 8) — Life }`
struct Head {
    kind: &'static str,
    tier: Option<String>,
}

impl Head {
    fn parse(line: &str) -> Head {
        let intro = line.split(['"', '(', '—']).next().unwrap_or("");
        let kind = ["Implicit", "Fractured", "Crafted", "Desecrated", "Enchant", "Rune"]
            .into_iter()
            .zip(["implicit", "fractured", "crafted", "desecrated", "enchant", "rune"])
            .find(|(w, _)| intro.contains(w))
            .map_or("explicit", |(_, k)| k);
        let side = if intro.contains("Prefix") { "P" } else if intro.contains("Suffix") { "S" } else { "" };
        let number = line.split_once("(Tier: ").and_then(|(_, r)| r.split(')').next()?.trim().parse::<u32>().ok());
        Head { kind, tier: number.filter(|_| !side.is_empty()).map(|n| format!("{side}{n}")) }
    }

    fn apply(&self, m: Mod) -> Mod {
        let kind = if m.kind == "explicit" { self.kind.into() } else { m.kind };
        Mod { kind, tier: self.tier.clone(), ..m }
    }
}

/// Takes the ranges out of "+98(85-99) to maximum Life": the plain text, the mean roll and the range.
fn strip_ranges(line: &str) -> (String, Option<f64>, Option<(f64, f64)>) {
    let (mut out, mut rest, mut rolls) = (String::new(), line, Vec::new());
    // How far the line's numbers together could go below and above what they are.
    let (mut below, mut above, mut ranged) = (0.0, 0.0, false);
    while let Some(open) = rest.find('(') {
        let Some(len) = rest[open..].find(')') else { break };
        let inner = &rest[open + 1..open + len];
        let bounds = inner.char_indices().skip(1).find(|(_, c)| *c == '-').and_then(|(i, _)| {
            Some((inner[..i].parse::<f64>().ok()?, inner[i + 1..].parse::<f64>().ok()?))
        });
        out.push_str(&rest[..open]);
        match bounds.filter(|_| out.ends_with(|c: char| c.is_ascii_digit())) {
            Some((lo, hi)) => {
                let digits = out.rfind(|c: char| !c.is_ascii_digit() && c != '.').map_or(0, |i| i + out[i..].chars().next().map_or(1, char::len_utf8));
                let v: f64 = out[digits..].parse().unwrap_or(lo);
                let v = if digits > 0 && out[..digits].ends_with('-') && lo < 0.0 { -v } else { v };
                below += v - lo.min(hi);
                above += lo.max(hi) - v;
                ranged = true;
                if hi != lo {
                    rolls.push(((v - lo) / (hi - lo)).clamp(0.0, 1.0));
                }
            }
            None => out.push_str(&rest[open..open + len + 1]),
        }
        rest = &rest[open + len + 1..];
    }
    out.push_str(rest);
    let mean = (!rolls.is_empty()).then(|| rolls.iter().sum::<f64>() / rolls.len() as f64);
    let values = data::template(&out).1;
    let range = (ranged && !values.is_empty()).then(|| {
        let n = values.len() as f64;
        let now = values.iter().sum::<f64>() / n;
        let tidy = |v: f64| (v * 1000.0).round() / 1000.0;
        (tidy(now - below / n), tidy(now + above / n))
    });
    (out, mean, range)
}

fn parse_mod_line(line: &str) -> Mod {
    let (line, roll, range) = strip_ranges(line.split(" — ").next().unwrap_or(line));
    let line = line.trim();
    const KINDS: [&str; 7] =
        ["implicit", "enchant", "rune", "fractured", "crafted", "desecrated", "augmented"];
    for kind in KINDS {
        if let Some(t) = line.strip_suffix(&format!("({kind})")) {
            return Mod { kind: kind.into(), text: t.trim().into(), roll, range, ..Mod::default() };
        }
    }
    Mod { kind: "explicit".into(), text: line.into(), roll, range, ..Mod::default() }
}

/// Parses an `item` object from `/api/trade2/fetch`.
pub fn parse_api(v: &Value) -> Item {
    let s = |k: &str| v[k].as_str().unwrap_or("").to_string();
    let rarity = match (Rarity::parse(v["rarity"].as_str().unwrap_or("")), v["frameType"].as_u64()) {
        (Rarity::Other, Some(4)) => Rarity::Gem,
        (Rarity::Other, Some(5)) => Rarity::Currency,
        (r, _) => r,
    };
    let mut base = s("baseType");
    // Levelled/tiered names ("Uncut Skill Gem (Level 19)") only appear in typeLine.
    let type_line = s("typeLine");
    if base.is_empty() || type_line.starts_with(&format!("{base} (")) {
        base = type_line;
    }
    let mut mods = Vec::new();
    for (field, kind) in [
        ("implicitMods", "implicit"),
        ("explicitMods", "explicit"),
        ("fracturedMods", "fractured"),
        ("craftedMods", "crafted"),
        ("desecratedMods", "desecrated"),
        ("enchantMods", "enchant"),
        ("runeMods", "rune"),
    ] {
        for m in v[field].as_array().into_iter().flatten() {
            // The site returns either plain strings or {description, hash} objects.
            let text = m.as_str().or_else(|| m["description"].as_str()).unwrap_or("");
            let stat_id = m["hash"].as_str().and_then(|h| h.strip_prefix("stat.")).map(String::from);
            let text = data::strip_markup(text);
            let source = &m["mods"][0];
            let bounds = source["magnitudes"].as_array().map(|a| {
                let n = |v: &Value| v.as_str().and_then(|s| s.parse::<f64>().ok()).or_else(|| v.as_f64()).unwrap_or(0.0);
                a.iter().map(|x| (n(&x["min"]), n(&x["max"]))).collect::<Vec<_>>()
            });
            // Several modifiers can add up to one line; only a single one has a roll of its own.
            let single = m["mods"].as_array().is_some_and(|a| a.len() == 1);
            let bounds = bounds.filter(|_| single);
            let values = data::template(&text).1;
            // Fixed numbers have no bounds; then it is unclear which are which.
            let range = bounds.as_ref().filter(|b| !b.is_empty() && b.len() == values.len()).map(|b| {
                let mean = |f: fn(&(f64, f64)) -> f64| b.iter().map(f).sum::<f64>() / b.len() as f64;
                (mean(|x| x.0.min(x.1)), mean(|x| x.0.max(x.1)))
            });
            let roll = bounds.and_then(|b| roll_of(&values, &b));
            let tier = source["tier"].as_str().filter(|t| single && !t.is_empty()).map(String::from);
            mods.push(Mod { kind: kind.into(), text, stat_id, tier, roll, range });
        }
    }
    let props = v["properties"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|p| {
            let name = data::strip_markup(p["name"].as_str()?);
            let values: Vec<&str> = p["values"].as_array()?.iter().filter_map(|x| x[0].as_str()).collect();
            (PROPS.contains(&name.as_str()) && !values.is_empty()).then(|| (name, values.join(", ")))
        })
        .collect();
    let gem_level = level_in_parens(&base).or_else(|| {
        let p = v["properties"].as_array()?.iter().find(|p| p["name"] == "Level")?;
        grouped_int(p["values"][0][0].as_str()?.split_whitespace().next()?)
    });
    Item {
        name: s("name"),
        base,
        rarity,
        stack: v["stackSize"].as_u64().unwrap_or(1).max(1) as u32,
        item_level: v["ilvl"].as_u64().unwrap_or(0) as u32,
        gem_level,
        identified: v["identified"].as_bool().unwrap_or(true),
        corrupted: v["corrupted"].as_bool().unwrap_or(false),
        mods,
        props,
        class: String::new(),
        icon: s("icon"),
        affixes: None,
    }
}

fn roll_of(values: &[f64], bounds: &[(f64, f64)]) -> Option<f64> {
    if values.len() != bounds.len() {
        return None;
    }
    let rolls: Vec<f64> = values
        .iter()
        .zip(bounds)
        .filter(|(_, (lo, hi))| hi != lo)
        .map(|(v, (lo, hi))| {
            // "30% reduced" is stored as -30.
            let v = if *hi <= 0.0 { -v.abs() } else { *v };
            ((v - lo) / (hi - lo)).clamp(0.0, 1.0)
        })
        .collect();
    (!rolls.is_empty()).then(|| rolls.iter().sum::<f64>() / rolls.len() as f64)
}

#[cfg(test)]
mod tests {
    use super::*;

    const RARE: &str = "Item Class: Rings\r\nRarity: Rare\r\nBramble Coil\r\nIron Ring\r\n--------\r\nRequirements:\r\nLevel: 20\r\n--------\r\nItem Level: 12\r\n--------\r\nAdds 1 to 4 Physical Damage to Attacks (implicit)\r\n--------\r\n10% increased Cast Speed\r\n+9 to Intelligence\r\n--------\r\nCorrupted\r\n";

    #[test]
    fn names_an_item_for_sites_and_searches() {
        let of = |t: &str| parse_clipboard(t).unwrap();
        let way = of("Item Class: Waystones\nRarity: Normal\nWaystone (Tier 15)\n");
        assert_eq!((way.wiki().as_str(), way.search_text().as_str()), ("https://poe2db.tw/us/Waystone", "\"waystone .tier 15.\""));
        let unique = of("Item Class: Belts\nRarity: Unique\nHeadhunter\nHeavy Belt\n");
        assert_eq!((unique.known_as(), unique.search_text().as_str()), ("Headhunter", "\"headhunter\""));
        let rare = of("Item Class: Rings\nRarity: Rare\nGrim Loop\nRuby Ring\n");
        assert_eq!((rare.wiki().as_str(), rare.search_text().as_str()), ("https://poe2db.tw/us/Ruby_Ring", "\"ruby ring\""));
    }

    #[test]
    fn rare_item() {
        let i = parse_clipboard(RARE).unwrap();
        assert_eq!((i.name.as_str(), i.base.as_str()), ("Bramble Coil", "Iron Ring"));
        assert_eq!(i.rarity, Rarity::Rare);
        assert_eq!(i.item_level, 12);
        assert!(i.corrupted && i.identified);
        assert_eq!(i.gem_level, None);
        assert_eq!(i.mods[0].kind, "implicit");
        assert_eq!(i.mods[1].text, "10% increased Cast Speed");
    }

    #[test]
    fn currency_stack_with_either_thousands_separator() {
        for n in ["1.234/5.000", "1,234/5,000", "1234/5000"] {
            let t = format!("Item Class: Stackable Currency\nRarity: Currency\nExalted Orb\n--------\nStack Size: {n}\n--------\nAugments...\n");
            let i = parse_clipboard(&t).unwrap();
            assert_eq!((i.base.as_str(), i.stack), ("Exalted Orb", 1234));
        }
    }

    #[test]
    fn magic_base_and_uncut_gem() {
        let m = parse_clipboard("Item Class: Rings\nRarity: Magic\nGlinting Iron Ring of Talent\n--------\nItem Level: 5\n").unwrap();
        assert_eq!(m.base, "Iron Ring");
        let g = parse_clipboard("Item Class: Uncut Skill Gems\nRarity: Currency\nUncut Skill Gem\n--------\nLevel: 19\n").unwrap();
        assert_eq!(g.base, "Uncut Skill Gem (Level 19)");
    }

    #[test]
    fn advanced_view_gives_tiers_and_rolls() {
        let t = "Item Class: Crossbows\nRarity: Rare\nPlague Core\nDedalian Crossbow\n--------\nQuality: +20% (augmented)\nPhysical Damage: 27-111 (augmented)\nLightning Damage: 7-201 (lightning)\nCritical Hit Chance: 7.00%\nAttacks per Second: 1.30\n--------\nRequires: Level 57\n--------\nItem Level: 66\n--------\n{ Implicit Modifier }\nAimed Shot (implicit)\n--------\n{ Prefix Modifier \"Squire's\" (Tier: 8) — Damage, Physical, Attack }\n19(15-19)% increased Physical Damage\n+20(16-20) to Accuracy Rating\n{ Suffix Modifier \"of X\" (Tier: 2) }\n-12(-20--10)% to Chaos Resistance — Unscalable Value\n--------\nSome flavour text\n";
        let i = parse_clipboard(t).unwrap();
        assert_eq!(i.class, "Crossbows");
        let m: Vec<_> = i.mods.iter().map(|m| (m.kind.as_str(), m.text.as_str(), m.tier.as_deref())).collect();
        assert_eq!(m, [
            ("implicit", "Aimed Shot", None),
            ("explicit", "19% increased Physical Damage", Some("P8")),
            ("explicit", "+20 to Accuracy Rating", Some("P8")),
            ("explicit", "-12% to Chaos Resistance", Some("S2")),
        ]);
        assert_eq!(i.mods.iter().map(|m| m.range).collect::<Vec<_>>(), [None, Some((15.0, 19.0)), Some((16.0, 20.0)), Some((-20.0, -10.0))]);
        assert_eq!(parse_mod_line("Adds 12(10-14) to 25(21-27) Fire Damage").range, Some((15.5, 20.5)));
        assert_eq!((i.mods[1].roll, i.mods[3].roll), (Some(1.0), Some(0.8)));
        let d = i.dps().unwrap();
        assert!((d[0] - 89.7).abs() < 0.01 && (d[1] - 135.2).abs() < 0.01, "{d:?}");
        assert_eq!(i.number("Quality"), Some(20.0));
    }

    #[test]
    fn site_items_carry_tiers() {
        let i = parse_api(&serde_json::json!({"rarity":"Rare","baseType":"Iron Ring","typeLine":"Iron Ring",
            "properties":[{"name":"[Physical] Damage","values":[["27-111",1]]},{"name":"[Ring]","values":[]}],
            "explicitMods":[{"description":"+90 to maximum [Life]","hash":"stat.explicit.x","mods":[{"tier":"P3","magnitudes":[{"min":"80","max":"100"}]}]}]}));
        assert_eq!((i.mods[0].tier.as_deref(), i.mods[0].roll), (Some("P3"), Some(0.5)));
        assert_eq!(i.props, [("Physical Damage".to_string(), "27-111".to_string())]);
    }

    #[test]
    fn rejects_other_text() {
        assert!(parse_clipboard("merhaba").is_none());
        assert!(parse_clipboard("").is_none());
        assert!(parse_clipboard("Item Class: Rings").is_none());
    }
}
