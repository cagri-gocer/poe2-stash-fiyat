//! Oyun verisini (repoe-fork.github.io/poe2) programın kullandığı küçük dosyaya çevirir.
//! `poe2-hermes veri <indirilen json'ların klasörü>` data/oyun.json yazar; yalnızca geliştirme sürümünde.
//! Gerekenler: mods, mbb (mods_by_base), base_items, item_classes, world_areas.

use anyhow::{Context, Result};
use serde::de::{Deserialize, DeserializeOwned, Deserializer, IgnoredAny, MapAccess, Visitor};
use serde_json::{json, Map, Value};
use std::collections::{HashMap, HashSet};
use std::path::Path;

/// A JSON object in the order of its file.
struct Pairs<T>(Vec<(String, T)>);

impl<'de, T: Deserialize<'de>> Deserialize<'de> for Pairs<T> {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        struct V<T>(std::marker::PhantomData<T>);
        impl<'de, T: Deserialize<'de>> Visitor<'de> for V<T> {
            type Value = Pairs<T>;
            fn expecting(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
                f.write_str("nesne")
            }
            fn visit_map<A: MapAccess<'de>>(self, mut m: A) -> Result<Pairs<T>, A::Error> {
                let mut out = vec![];
                while let Some(e) = m.next_entry()? {
                    out.push(e);
                }
                Ok(Pairs(out))
            }
        }
        d.deserialize_map(V(std::marker::PhantomData))
    }
}

#[derive(serde::Deserialize)]
struct Weight {
    tag: String,
    weight: i64,
}

#[derive(serde::Deserialize)]
struct Mod {
    #[serde(default)]
    name: String,
    required_level: u32,
    text: Option<String>,
    domain: String,
    generation_type: String,
    implicit_tags: Vec<String>,
    spawn_weights: Vec<Weight>,
    r#type: String,
}

type Ids = Pairs<IgnoredAny>;

#[derive(serde::Deserialize)]
struct Affixes {
    prefix: Option<Pairs<Ids>>,
    suffix: Option<Pairs<Ids>>,
}

#[derive(serde::Deserialize)]
struct Bases {
    bases: Vec<String>,
    mods: Affixes,
}

#[derive(serde::Deserialize)]
struct Base {
    name: String,
    release_state: String,
}

#[derive(serde::Deserialize)]
struct Class {
    #[serde(default)]
    name: String,
}

#[derive(serde::Deserialize)]
struct Area {
    id: String,
    name: Option<String>,
    act: u32,
    area_level: u32,
    is_town: bool,
    #[serde(default)]
    connections: Vec<String>,
}

/// Affix families: kind, whether desecrated, tags and tiers, highest first.
struct Family {
    kind: char,
    extra: bool,
    tags: Vec<String>,
    tiers: Vec<(String, u32, String)>,
}

const ATTR: [(&str, &str); 10] = [
    ("str_armour", "STR"),
    ("dex_armour", "DEX"),
    ("int_armour", "INT"),
    ("str_dex_armour", "STR/DEX"),
    ("str_int_armour", "STR/INT"),
    ("dex_int_armour", "DEX/INT"),
    ("str_dex_int_armour", "STR/DEX/INT"),
    ("strjewel", "Ruby"),
    ("dexjewel", "Emerald"),
    ("intjewel", "Sapphire"),
];

const WANTED: &str = "Two Hand Swords,One Hand Swords,Rings,Belts,Tower Shields,Helmets,Body Armours,Boots,Gloves,Jewels,Daggers,One Hand Axes,Two Hand Axes,One Hand Maces,Two Hand Maces,Spears,Claws,\
Quarterstaves,Flails,Wands,Staves,Bows,Crossbows,Sceptres,Talismans,Targes,Crest Shields,Bucklers,Foci,Quivers,Amulets,Life Flasks,Mana Flasks,Charms,Relics,Waystones,Tablet";

/// Text found on every waystone, tablet or relic, which a search may not hit.
const NOISE: [&str; 35] = [
    "item class: waystones",
    "rarity: magic",
    "rarity: rare",
    "rarity: normal",
    "rarity: unique",
    "waystone (tier",
    "waystone tier:",
    "revives available:",
    "monster pack size:",
    "monster rarity:",
    "monster effectiveness:",
    "item rarity:",
    "waystone drop chance:",
    "magic monsters:",
    "rare monsters:",
    "item level:",
    "corrupted",
    "unidentified",
    "mirrored",
    "requirements:",
    "requires: level",
    "can be used in a map device, allowing you to enter a map. waystones can only be used once.",
    "uses remaining",
    "can be used in a completed tower on your atlas to influence surrounding maps. tablets are consumed when placed.",
    "place this item on the relic altar at the start of the trial of the sekhemas",
    "precursor tablet",
    "tablet",
    "relic",
    "asking price:",
    "note: ~b/o",
    "note: ~price",
    "exalted orb",
    "divine orb",
    "chaos orb",
    "augmented",
];

/// `[Key|shown]` and `[shown]` become what the game shows.
fn plain(s: &str) -> String {
    let mut out = String::new();
    let mut rest = s;
    while let Some((before, after)) = rest.split_once('[') {
        let Some((inside, tail)) = after.split_once(']') else { break };
        out += before;
        out += inside.split_once('|').map_or(inside, |x| x.1);
        rest = tail;
    }
    out + rest
}

/// `G1_2` and the like: a place of the story.
fn story(id: &str) -> bool {
    id.strip_prefix('G').is_some_and(|r| r.starts_with(|c: char| c.is_ascii_digit()))
}

/// The parts of a line between its numbers; numbers vary, so a search may not cross one.
fn pieces(line: &str) -> Vec<String> {
    let t: Vec<char> = line.to_lowercase().chars().collect();
    let word = |c: char| c.is_ascii_lowercase() || "' ,%".contains(c);
    let digit = |c: char| c.is_ascii_digit() || c == '(';
    let mut out = vec![String::new()];
    let mut i = 0;
    while i < t.len() {
        let run = t[i..].iter().take_while(|c| !word(**c)).count();
        let Some(n) = t[i..i + run].iter().rposition(|c| digit(*c)) else {
            out.last_mut().unwrap().push(t[i]);
            i += 1;
            continue;
        };
        i += n + 1;
        i += t[i..].iter().take_while(|c| c.is_ascii_digit() || "().,–-".contains(**c)).count();
        i += t[i..].iter().take_while(|c| !c.is_ascii_lowercase() && !" %".contains(**c)).count();
        out.push(String::new());
    }
    out.iter().map(|s| s.trim().to_string()).filter(|s| s.chars().count() > 1).collect()
}

struct Line {
    kind: char,
    lines: Vec<String>,
}

/// The shortest text that only one modifier contains.
fn tokens(list: &[Line], names: &str) -> Vec<Value> {
    let every: Vec<String> = list.iter().map(|m| m.lines.iter().flat_map(|l| pieces(l)).collect::<Vec<_>>().join("\n")).collect();
    let noise = NOISE.join("\n");
    let mut out = vec![];
    for (n, m) in list.iter().enumerate() {
        let taken = |s: &str| noise.contains(s) || names.contains(s) || every.iter().enumerate().any(|(i, e)| i != n && e.contains(s));
        let mut best: Option<(usize, String)> = None;
        for p in pieces(&m.lines[0]) {
            let c: Vec<char> = p.chars().collect();
            for len in 5..=c.len() {
                for s in c.windows(len) {
                    let s: String = s.iter().collect();
                    // Short bits also turn up in the random names of rare items; two words together do not.
                    let cost = len + if s.contains(' ') { 0 } else { 3 };
                    let plain = s.trim() == s && s.chars().all(|c| c.is_ascii_lowercase() || "' %,".contains(c));
                    if plain && best.as_ref().is_none_or(|b| cost < b.0) && !taken(&s) {
                        best = Some((cost, s));
                    }
                }
            }
        }
        if let Some((_, r)) = best {
            out.push(json!({ "k": m.kind, "t": m.lines[0], "r": r }));
        }
    }
    out
}

fn read<T: DeserializeOwned>(dir: &Path, name: &str) -> Result<T> {
    let f = dir.join(format!("{name}.json"));
    serde_json::from_slice(&std::fs::read(&f).with_context(|| f.display().to_string())?).with_context(|| f.display().to_string())
}

pub fn run(dir: &str, to: &str) -> Result<()> {
    let dir = Path::new(dir);
    let mods: Pairs<Mod> = read(dir, "mods")?;
    let by_id: HashMap<&str, &Mod> = mods.0.iter().map(|m| (m.0.as_str(), &m.1)).collect();
    let by_base: HashMap<String, Pairs<Bases>> = read(dir, "mbb")?;
    let bases: HashMap<String, Base> = read(dir, "base_items")?;
    let areas: Pairs<Area> = read(dir, "world_areas")?;
    let classes: HashMap<String, Class> = read(dir, "item_classes")?;

    // ---- areas: id -> name, act, level, kind ----
    let mut places = Map::new();
    for a in areas.0.iter().map(|a| &a.1) {
        let Some(name) = a.name.as_ref().filter(|n| !n.is_empty() && !n.contains("DNT") && !n.contains("UNUSED")) else { continue };
        if a.id.contains("WorldMap") {
            continue;
        }
        let kind = match &a.id {
            i if i.contains("Hideout") => "h",
            _ if a.is_town => "t",
            i if story(i) => "c",
            i if i.starts_with("Map") => "m",
            _ => "o",
        };
        places.insert(a.id.clone(), json!([plain(name), a.act, a.area_level, kind]));
    }
    let mut links = Map::new();
    for a in areas.0.iter().map(|a| &a.1).filter(|a| story(&a.id) && places.contains_key(&a.id)) {
        let next: Vec<&String> = a.connections.iter().filter(|c| story(c) && places.contains_key(*c) && **c != a.id).collect();
        links.insert(a.id.clone(), json!(next));
    }

    // ---- affixes per class and attribute group ----
    let mut families: Vec<Family> = vec![];
    let mut known: HashMap<String, usize> = HashMap::new();
    let mut family = |kind: &str, ids: Vec<&str>, extra: bool| -> Option<usize> {
        let mut sorted = ids.clone();
        sorted.sort();
        let key = format!("{kind}{extra}{}", sorted.join(","));
        if let Some(i) = known.get(&key) {
            return Some(*i);
        }
        let mut list: Vec<&Mod> = ids.iter().filter_map(|i| by_id.get(i).copied()).filter(|m| m.text.as_ref().is_some_and(|t| !t.is_empty())).collect();
        if list.is_empty() {
            return None;
        }
        list.sort_by(|a, b| b.required_level.cmp(&a.required_level));
        known.insert(key, families.len());
        families.push(Family {
            kind: kind.chars().next()?,
            extra,
            tags: by_id[ids[0]].implicit_tags.iter().filter(|t| *t != "unveiled_mod").cloned().collect(),
            tiers: list.iter().map(|m| (m.name.clone(), m.required_level, plain(m.text.as_deref().unwrap_or("")))).collect(),
        });
        Some(families.len() - 1)
    };
    let released: HashSet<&str> = bases.values().filter(|b| b.release_state == "released").map(|b| b.name.as_str()).collect();
    let desecrated: Vec<&(String, Mod)> =
        mods.0.iter().filter(|(_, m)| m.domain == "desecrated" && ["prefix", "suffix"].contains(&m.generation_type.as_str()) && m.text.as_ref().is_some_and(|t| !t.is_empty())).collect();
    let mut groups: Vec<(String, Vec<usize>)> = vec![];
    for class in WANTED.split(',') {
        for (tags, v) in by_base.get(class).into_iter().flat_map(|p| &p.0) {
            let first = v.bases.iter().filter_map(|b| bases.get(b)).map(|b| b.name.as_str()).find(|n| released.contains(n));
            let tags: Vec<&str> = tags.split(',').collect();
            let (Some(first), false, Some(_)) = (first, tags.contains(&"not_for_sale"), &v.mods.prefix) else { continue };
            let attr = tags.iter().find_map(|t| ATTR.iter().find(|a| a.0 == *t)).map(|a| a.1);
            let label = match attr {
                _ if class == "Tablet" => first.to_string(),
                Some(a) => format!("{class} ({a})"),
                None => class.to_string(),
            };
            let at = groups.iter().position(|g| g.0 == label).unwrap_or_else(|| {
                groups.push((label, vec![]));
                groups.len() - 1
            });
            let mut found = vec![];
            for (kind, list) in [("prefix", &v.mods.prefix), ("suffix", &v.mods.suffix)] {
                for (_, ids) in list.iter().flat_map(|l| &l.0) {
                    found.extend(family(kind, ids.0.iter().map(|i| i.0.as_str()).collect(), false));
                }
                let mut extra: Vec<(&str, Vec<&str>)> = vec![];
                for (id, m) in desecrated.iter().copied().filter(|(_, m)| m.generation_type == kind) {
                    if m.spawn_weights.iter().find(|w| tags.contains(&w.tag.as_str())).is_some_and(|w| w.weight > 0) {
                        match extra.iter_mut().find(|e| e.0 == m.r#type) {
                            Some(e) => e.1.push(id),
                            None => extra.push((&m.r#type, vec![id])),
                        }
                    }
                }
                for (_, ids) in extra {
                    found.extend(family(kind, ids, true));
                }
            }
            for i in found {
                if !groups[at].1.contains(&i) {
                    groups[at].1.push(i);
                }
            }
        }
    }

    // ---- search tokens ----
    let searchable = |wanted: &dyn Fn(&str) -> bool| -> Vec<Value> {
        let mut ids: Vec<usize> = vec![];
        for i in groups.iter().filter(|g| wanted(&g.0)).flat_map(|g| &g.1) {
            if !ids.contains(i) {
                ids.push(*i);
            }
        }
        let (mut seen, mut names, mut list) = (HashSet::new(), String::new(), vec![]);
        for f in ids.into_iter().map(|i| &families[i]) {
            // Magic items carry the affix names in their own name.
            for (n, ..) in &f.tiers {
                for w in ["waystone", "tablet", "relic"] {
                    names += &(if f.kind == 'p' { format!("{n} {w}\n") } else { format!("{w} {n}\n") }).to_lowercase();
                }
            }
            let lines: Vec<String> = f.tiers[0].2.split('\n').map(Into::into).collect();
            let mut key = String::new();
            for c in lines[0].chars() {
                let c = if c.is_ascii_digit() || ".()–-".contains(c) { '#' } else { c };
                if c != '#' || !key.ends_with('#') {
                    key.push(c);
                }
            }
            if seen.insert(key) {
                list.push(Line { kind: f.kind, lines });
            }
        }
        tokens(&list, &names)
    };
    let regex = json!({
        "waystone": searchable(&|k| k == "Waystones"),
        "tablet": searchable(&|k| k.contains("Tablet")),
        "relic": searchable(&|k| k == "Relics"),
    });
    let family_out = |f: &Family| {
        let mut v = json!({ "k": f.kind, "g": f.tags, "t": f.tiers });
        if f.extra {
            v["d"] = json!(1);
        }
        v
    };
    let out = json!({
        "classes": classes.iter().filter(|c| !c.1.name.is_empty()).map(|(id, c)| (id.clone(), json!(plain(&c.name)))).collect::<Map<String, Value>>(),
        "areas": places,
        "links": links,
        "families": families.iter().map(family_out).collect::<Vec<_>>(),
        "groups": groups.iter().map(|g| (g.0.clone(), json!(g.1))).collect::<Map<String, Value>>(),
        "regex": regex,
    });
    std::fs::write(to, serde_json::to_string(&out)?)?;
    println!("{to}: {} aile, {} grup", families.len(), groups.len());
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shown_text() {
        assert_eq!(plain("(10–20)% increased [ItemRarity|Rarity of Items] and [Life]"), "(10–20)% increased Rarity of Items and Life");
        assert_eq!(pieces("Monsters deal (10–20)% of Damage as Extra Fire"), ["monsters deal", "% of damage as extra fire"]);
        assert_eq!(pieces("+1 to a, b"), ["to a, b"]);
    }

    #[test]
    fn shortest_text_of_one() {
        let l = |t: &str| Line { kind: 'p', lines: vec![t.into()] };
        let r = tokens(&[l("Monsters have 5% increased Fire Resistance"), l("Monsters have 5% increased Cold Resistance")], "");
        assert_eq!(r.iter().map(|x| x["r"].as_str().unwrap()).collect::<Vec<_>>(), ["sed f", "sed c"]);
    }
}
