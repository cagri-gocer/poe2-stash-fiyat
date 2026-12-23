//! Loot filtresi: hangi kuralın eşyayı yakaladığını bulur, piyasa değerine göre denetler ve
//! dosyanın başına kendi bölümünü yazar. Filtrenin geri kalanına dokunulmaz.

use crate::lang::t as tr;
use crate::data;
use crate::item::{Item, Rarity};
use anyhow::{bail, Context, Result};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, PartialEq)]
struct Condition {
    key: String,
    op: String,
    values: Vec<String>,
}

#[derive(Debug, Clone)]
pub struct Block {
    show: bool,
    line: usize,
    /// Comment behind Show/Hide, usually the filter author's name for the rule.
    pub note: String,
    conditions: Vec<Condition>,
    actions: Vec<(String, Vec<String>)>,
    goes_on: bool,
}

/// What a filter can know about something lying on the ground.
#[derive(Debug, Clone, Default)]
pub struct Drop {
    pub class: String,
    pub base: String,
    /// 0 normal, 1 magic, 2 rare, 3 unique
    pub rarity: usize,
    pub stack: f64,
    pub ilvl: f64,
    pub area: f64,
    pub quality: f64,
    pub sockets: f64,
    pub gem_level: f64,
    pub size: (f64, f64),
    pub corrupted: bool,
    pub identified: bool,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Verdict {
    pub shown: bool,
    /// Line of the deciding rule; `None` if no rule matched and the game shows it plainly.
    pub line: Option<usize>,
    pub note: String,
    pub style: BTreeMap<String, String>,
    /// Which of our own levels decided, if any.
    pub own: Option<Level>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Level {
    Vurgula,
    Goster,
    Gizle,
}

const RARITIES: [&str; 4] = ["normal", "magic", "rare", "unique"];
/// The lines around our own part of a file, Turkish and English, then those of the time the program was
/// called Stash Fiyat. All are known whatever language is chosen, and must stay as they are: files out there have
/// them. New parts are written with the first two.
const MARKS: [(&str, &str); 4] = [
    ("#==== POE 2 HERMES BASLANGIC ====", "#==== POE 2 HERMES BITIS ===="),
    ("#==== POE 2 HERMES START ====", "#==== POE 2 HERMES END ===="),
    ("#==== STASH FIYAT BASLANGIC ====", "#==== STASH FIYAT BITIS ===="),
    ("#==== STASH FIYAT START ====", "#==== STASH FIYAT END ===="),
];
const LEVELS: [(Level, [&str; 2]); 3] = [(Level::Vurgula, ["vurgula", "highlight"]), (Level::Goster, ["goster", "show"]), (Level::Gizle, ["gizle", "hide"])];

/// The level one of our blocks names.
fn level_of(note: &str) -> Option<Level> {
    let word = ["PoE 2 Hermes: ", "Stash Fiyat: "].iter().find_map(|p| note.strip_prefix(p))?;
    LEVELS.iter().find(|(_, w)| w.contains(&word)).map(|(l, _)| *l)
}

fn words(s: &str) -> (Vec<String>, String) {
    let (mut out, mut rest) = (Vec::new(), s.trim());
    while !rest.is_empty() {
        if let Some(r) = rest.strip_prefix('#') {
            return (out, r.trim().to_string());
        }
        let (word, tail) = if let Some(r) = rest.strip_prefix('"') {
            r.split_once('"').unwrap_or((r, ""))
        } else {
            let end = rest.find(|c: char| c.is_whitespace() || c == '#').unwrap_or(rest.len());
            rest.split_at(end)
        };
        out.push(word.to_string());
        rest = tail.trim_start();
    }
    (out, String::new())
}

pub fn parse(text: &str) -> Vec<Block> {
    let mut blocks: Vec<Block> = Vec::new();
    for (n, line) in text.lines().enumerate() {
        let (mut w, note) = words(line);
        if w.is_empty() {
            continue;
        }
        let key = w.remove(0);
        match key.as_str() {
            "Show" | "Hide" | "Minimal" => {
                blocks.push(Block { show: key != "Hide", line: n + 1, note, conditions: vec![], actions: vec![], goes_on: false });
                continue;
            }
            _ => {}
        }
        let Some(b) = blocks.last_mut() else { continue };
        let action = ["Set", "Play", "Custom", "Disable", "Enable", "Minimap", "AlwaysShow"].iter().any(|p| key.starts_with(p));
        if key == "Continue" {
            b.goes_on = true;
        } else if action {
            b.actions.push((key, w));
        } else {
            let op = w.first().filter(|o| matches!(o.as_str(), "=" | "==" | "!" | "!=" | "<" | ">" | "<=" | ">=")).cloned();
            if op.is_some() {
                w.remove(0);
            }
            b.conditions.push(Condition { key, op: op.unwrap_or_default(), values: w });
        }
    }
    blocks
}

fn compare(op: &str, have: f64, want: f64) -> bool {
    match op {
        "<" => have < want,
        ">" => have > want,
        "<=" => have <= want,
        ">=" => have >= want,
        "!" | "!=" => have != want,
        _ => have == want,
    }
}

impl Condition {
    /// Conditions about things we cannot know count as not met.
    fn met(&self, d: &Drop) -> bool {
        let negated = matches!(self.op.as_str(), "!" | "!=");
        let text = |have: &str| {
            let have = have.to_lowercase();
            let hit = self.values.iter().map(|v| v.to_lowercase()).any(|v| if self.op == "==" { have == v } else { have.contains(&v) });
            hit != negated
        };
        let number = |have: f64| {
            let mut wanted = self.values.iter().filter_map(|v| v.parse::<f64>().ok());
            if negated { wanted.all(|w| have != w) } else { wanted.any(|w| compare(&self.op, have, w)) }
        };
        let flag = |have: bool| self.values.first().is_none_or(|v| v.eq_ignore_ascii_case("true")) == have;
        match self.key.as_str() {
            "Class" => text(&d.class),
            "BaseType" => text(&d.base),
            "Rarity" => {
                let mut ranks = self.values.iter().filter_map(|v| RARITIES.iter().position(|r| v.eq_ignore_ascii_case(r)));
                if negated { ranks.all(|r| d.rarity != r) } else { ranks.any(|r| compare(&self.op, d.rarity as f64, r as f64)) }
            }
            "ItemLevel" => number(d.ilvl),
            "AreaLevel" => number(d.area),
            "StackSize" => number(d.stack),
            "Quality" => number(d.quality),
            "Sockets" => number(d.sockets),
            "GemLevel" => number(d.gem_level),
            "Width" => number(d.size.0),
            "Height" => number(d.size.1),
            "WaystoneTier" => match d.base.split_once("(Tier ").and_then(|(_, r)| r.trim_end_matches(')').parse().ok()) {
                Some(t) => number(t),
                None => false,
            },
            "UnidentifiedItemTier" => number(0.0),
            "Corrupted" => flag(d.corrupted),
            "Identified" => flag(d.identified),
            "Mirrored" | "TwiceCorrupted" | "AnyEnchantment" | "Replica" | "IsVaalUnique" | "HasVaalUniqueMod" => flag(false),
            _ => false,
        }
    }
}

pub fn judge(blocks: &[Block], d: &Drop) -> Verdict {
    let mut v = Verdict { shown: true, line: None, note: String::new(), style: BTreeMap::new(), own: None };
    for b in blocks {
        if !b.conditions.iter().all(|c| c.met(d)) {
            continue;
        }
        for (k, w) in &b.actions {
            v.style.insert(k.clone(), w.join(" "));
        }
        (v.shown, v.line, v.note) = (b.show, Some(b.line), b.note.clone());
        v.own = level_of(&b.note);
        if !b.goes_on {
            break;
        }
    }
    v
}

/// What a filter does with the look of something when nothing hides it, key by key as it is written.
type Style = BTreeMap<String, Vec<String>>;

/// How the filter's own rules would show something they hide. `None` if only a rule about anything at
/// all would show it, which is the filter's way of marking what it does not know; NeverSink has such
/// rules for each kind of thing and says so in their names.
pub fn own_style(blocks: &[Block], d: &Drop) -> Option<Style> {
    let (mut style, mut named) = (Style::new(), false);
    for b in blocks.iter().filter(|b| b.show && level_of(&b.note).is_none()) {
        if !b.conditions.iter().all(|c| c.met(d)) {
            continue;
        }
        style.extend(b.actions.iter().cloned());
        named |= !b.goes_on && !b.note.contains("unknownitem") && b.conditions.iter().any(|c| ["BaseType", "Class"].contains(&c.key.as_str()));
        if !b.goes_on {
            break;
        }
    }
    Some(style).filter(|s| named && !s.is_empty())
}

/// The stack sizes at which the filter's own rules about something change, largest first.
fn steps(blocks: &[Block], d: &Drop) -> Vec<u32> {
    let about = |b: &&Block| b.show && level_of(&b.note).is_none() && b.conditions.iter().filter(|c| c.key == "BaseType").any(|c| c.met(d));
    let mut out: Vec<u32> = blocks.iter().filter(about).flat_map(|b| &b.conditions).filter(|c| c.key == "StackSize").filter_map(|c| {
        let n: u32 = c.values.first()?.parse().ok()?;
        // Another look begins one above such a limit.
        Some(n + u32::from(matches!(c.op.as_str(), ">" | "<=")))
    }).collect();
    out.sort_by_key(|n| std::cmp::Reverse(*n));
    out.dedup();
    out
}

fn style_lines(s: &Style) -> Vec<String> {
    // The name of a sound file may hold spaces.
    let word = |w: &String| if w.chars().all(|c| c.is_ascii_alphanumeric()) { w.clone() } else { format!("\"{w}\"") };
    s.iter().map(|(k, w)| std::iter::once(k.clone()).chain(w.iter().map(word)).collect::<Vec<_>>().join(" ")).collect()
}

impl Drop {
    /// Something of this base lying in an endgame map.
    pub fn of_base(base: &str, unique: bool) -> Drop {
        let b = data::base(base);
        let gem_level = base.split_once("(Level ").and_then(|(_, r)| r.trim_end_matches(')').parse().ok()).unwrap_or(0.0);
        Drop {
            class: b.and_then(|b| data::class_name(b.class)).unwrap_or("").into(),
            base: base.into(),
            rarity: if unique { 3 } else { 0 },
            stack: 1.0,
            ilvl: 80.0,
            area: 80.0,
            gem_level,
            size: b.map_or((1.0, 1.0), |b| (b.w as f64, b.h as f64)),
            ..Drop::default()
        }
    }

    pub fn of_item(i: &Item) -> Drop {
        let plain = Drop::of_base(&i.base, i.rarity == Rarity::Unique);
        Drop {
            class: if i.class.is_empty() { plain.class.clone() } else { i.class.clone() },
            rarity: match i.rarity {
                Rarity::Magic => 1,
                Rarity::Rare => 2,
                Rarity::Unique => 3,
                _ => 0,
            },
            stack: i.stack as f64,
            ilvl: if i.item_level > 0 { i.item_level as f64 } else { plain.ilvl },
            quality: i.number("Quality").unwrap_or(0.0),
            sockets: i.prop("Sockets").map_or(0.0, |s| s.split_whitespace().filter(|p| *p == "S").count() as f64),
            corrupted: i.corrupted,
            identified: i.identified && !matches!(i.rarity, Rarity::Normal | Rarity::Currency),
            ..plain
        }
    }
}

/// How a rule of ours writes the label, instead of the level's own look.
#[derive(Clone, Debug, PartialEq, PartialOrd)]
pub struct Look {
    /// As the game counts it, 18 to 45.
    pub size: u32,
    pub text: [u8; 3],
    pub back: [u8; 3],
    pub edge: [u8; 3],
    /// Number of the game's alert, 1 to 16; 0 is silent.
    pub sound: u32,
    /// Colour name of the beam and the mark on the map; empty for none.
    pub beam: String,
}

/// The colours the game knows for beams.
pub const BEAMS: [&str; 11] = ["Red", "Green", "Blue", "Brown", "White", "Yellow", "Cyan", "Grey", "Orange", "Pink", "Purple"];

/// One rule of ours for a base type.
#[derive(Clone, Debug, PartialEq, PartialOrd)]
pub struct Rule {
    pub level: Level,
    /// Shown from this stack size up, or hidden below it; the rest is left to the filter. 0 is always.
    pub stack: u32,
    /// The same for quality.
    pub quality: u32,
    pub look: Option<Look>,
}

impl Default for Rule {
    fn default() -> Rule {
        Level::Goster.into()
    }
}

impl Rule {
    /// The least thing of a base the rule is about.
    fn least(&self, base: &str) -> Drop {
        Drop { stack: self.stack.max(1) as f64, quality: self.quality as f64, ..Drop::of_base(base, false) }
    }
}

impl From<Level> for Rule {
    fn from(level: Level) -> Rule {
        Rule { level, stack: 0, quality: 0, look: None }
    }
}

impl Look {
    /// What a level looks like by itself.
    pub fn of(level: Level) -> Look {
        match level {
            Level::Vurgula => Look { size: 45, text: [20, 16, 8], back: [240, 200, 90], edge: [255; 3], sound: 1, beam: "Yellow".into() },
            _ => Look { size: 40, text: [245, 235, 200], back: [40, 34, 20], edge: [200, 170, 90], sound: 0, beam: String::new() },
        }
    }

    fn lines(&self) -> Vec<String> {
        let c = |k: &str, [r, g, b]: [u8; 3]| format!("{k} {r} {g} {b} 255");
        let mut out = vec![format!("SetFontSize {}", self.size), c("SetTextColor", self.text), c("SetBackgroundColor", self.back), c("SetBorderColor", self.edge)];
        if self.sound > 0 {
            out.push(format!("PlayAlertSound {} 300", self.sound));
        }
        if !self.beam.is_empty() {
            out.extend([format!("PlayEffect {}", self.beam), format!("MinimapIcon 0 {} Star", self.beam)]);
        }
        out
    }

    /// What a rule without a look of its own shows: a hidden thing comes back the way the filter
    /// itself writes it, a highlight has our look.
    pub fn first(rule: &Rule, base: &str, blocks: &[Block]) -> Look {
        let own = (rule.level == Level::Goster).then(|| own_style(blocks, &rule.least(base))).flatten();
        own.map_or(Look::of(rule.level), |s| Look::read(&s))
    }

    fn read(style: &Style) -> Look {
        let words = |k: &str| style.get(k).map_or(&[][..], |w| w.as_slice());
        let number = |k: &str| words(k).first().and_then(|w| w.parse().ok());
        let colour = |k: &str| std::array::from_fn(|i| words(k).get(i).and_then(|w| w.parse().ok()).unwrap_or(0));
        Look {
            size: number("SetFontSize").unwrap_or(40),
            text: colour("SetTextColor"),
            back: colour("SetBackgroundColor"),
            edge: colour("SetBorderColor"),
            sound: number("PlayAlertSound").unwrap_or(0),
            beam: words("PlayEffect").first().cloned().unwrap_or_default(),
        }
    }

    /// What the game accepts; anything else would make it refuse the whole file.
    fn fair(&self) -> bool {
        (18..=45).contains(&self.size) && self.sound <= 16 && (self.beam.is_empty() || BEAMS.contains(&self.beam.as_str()))
    }
}

/// Our rules by base type.
pub type Rules = BTreeMap<String, Rule>;

fn own_section(text: &str) -> Option<(usize, usize)> {
    let (from, last) = MARKS.iter().filter_map(|(a, b)| Some((text.find(a)?, b))).min()?;
    let end = from + text[from..].find(last)? + last.len();
    let rest = &text[end..];
    let newline = if rest.starts_with("\r\n") { 2 } else { rest.starts_with('\n') as usize };
    Some((from, end + newline))
}

pub fn own_rules(text: &str) -> Rules {
    let Some((a, b)) = own_section(text) else { return Rules::new() };
    let mut out = Rules::new();
    let rest = [parse(&text[..a]), parse(&text[b..])].concat();
    for b in parse(&text[a..b]) {
        let level = level_of(&b.note).unwrap_or(Level::Gizle);
        let least = |key: &str| b.conditions.iter().find(|c| c.key == key).and_then(|c| c.values.first()?.parse().ok()).unwrap_or(0);
        let look = Look::read(&b.actions.iter().cloned().collect());
        let rule = Rule { level, stack: least("StackSize"), quality: least("Quality"), look: None };
        // Larger stacks with another look stand first, the rule itself last.
        for base in b.conditions.iter().filter(|c| c.key == "BaseType").flat_map(|c| &c.values) {
            // Our plain look was written for every shown thing until 0.6; nobody chose it.
            let own = level != Level::Gizle && look != Look::of(level) && look != Look::first(&rule, base, &rest);
            out.insert(base.clone(), Rule { look: own.then(|| look.clone()), ..rule.clone() });
        }
    }
    out
}

/// The file with our section replaced; an empty rule set removes the section.
pub fn with_rules(text: &str, rules: &Rules) -> String {
    written(text, rules, crate::lang::en())
}

fn written(text: &str, rules: &Rules, english: bool) -> String {
    let rest = match own_section(text) {
        Some((a, b)) => format!("{}{}", &text[..a], &text[b..]),
        None => text.to_string(),
    };
    if rules.is_empty() {
        return rest;
    }
    let nl = if rest.contains("\r\n") { "\r\n" } else { "\n" };
    // Without Turkish letters: the game reads these files in its own way.
    let about = if english { "# Written by the PoE 2 Hermes program. To remove it delete everything between the two marker lines." } else { "# Bu bolumu PoE 2 Hermes programi yazar. Silmek icin iki isaret satiri arasini sil." };
    let (first, last) = MARKS[english as usize];
    let mut lines = vec![first.to_string(), about.into()];
    // Things with the same rule share one block; highlights come first, then the larger stacks.
    let blocks = parse(&rest);
    let mut kinds: BTreeMap<(Level, std::cmp::Reverse<u32>, u32, Vec<String>), Vec<String>> = BTreeMap::new();
    for (base, r) in rules {
        let style = |stack: u32| own_style(&blocks, &Rule { stack, ..r.clone() }.least(base));
        let mut looks = vec![];
        match (r.level, &r.look) {
            (Level::Gizle, _) => looks.push((r.stack, vec![])),
            (Level::Goster, None) if style(r.stack).is_some() => {
                let more = steps(&blocks, &r.least(base)).into_iter().filter(|n| *n > r.stack.max(1));
                looks.extend(more.chain([r.stack]).filter_map(|n| Some((n, style_lines(&style(n)?)))));
            }
            (level, look) => looks.push((r.stack, look.clone().unwrap_or_else(|| Look::of(level)).lines())),
        }
        for (stack, lines) in looks {
            kinds.entry((r.level, std::cmp::Reverse(stack), r.quality, lines)).or_default().push(format!("\"{base}\""));
        }
    }
    for ((level, std::cmp::Reverse(stack), quality, look), names) in kinds {
        let word = if level == Level::Gizle { "Hide" } else { "Show" };
        let name = LEVELS.iter().find(|(l, _)| *l == level).map_or("", |(_, w)| w[english as usize]);
        lines.push(format!("{word} # PoE 2 Hermes: {name}"));
        lines.push(format!("\tBaseType == {}", names.join(" ")));
        let op = if level == Level::Gizle { "<" } else { ">=" };
        for (key, v) in [("StackSize", stack), ("Quality", quality)] {
            if v > 0 {
                lines.push(format!("\t{key} {op} {v}"));
            }
        }
        lines.extend(look.iter().map(|l| format!("\t{l}")));
    }
    lines.push(last.into());
    // A byte order mark has to stay the first thing in the file.
    let (mark, rest) = match rest.strip_prefix('\u{feff}') {
        Some(r) => ("\u{feff}", r),
        None => ("", rest.as_str()),
    };
    format!("{mark}{}{nl}{rest}", lines.join(nl))
}

/// One filter file the game can load.
#[derive(Clone, Debug, Serialize)]
pub struct FilterFile {
    pub name: String,
    /// Followed on the site; the game overwrites it, so it is only read.
    pub online: bool,
    pub active: bool,
    #[serde(skip)]
    pub path: PathBuf,
}

pub fn files(folder: &Path) -> Vec<FilterFile> {
    let active = std::fs::read_to_string(folder.join("poe2_production_Config.ini"))
        .ok()
        .and_then(|t| t.lines().find_map(|l| l.strip_prefix("item_filter=").map(|v| v.trim().to_string())))
        .unwrap_or_default();
    let list = |dir: PathBuf| std::fs::read_dir(dir).into_iter().flatten().flatten().map(|e| e.path()).filter(|p| p.is_file());
    let mut out: Vec<FilterFile> = list(folder.to_path_buf())
        .filter(|p| p.extension().is_some_and(|e| e.eq_ignore_ascii_case("filter")))
        .map(|p| {
            let name = p.file_name().unwrap_or_default().to_string_lossy().into_owned();
            FilterFile { active: name == active, name, online: false, path: p }
        })
        .collect();
    out.extend(list(folder.join("OnlineFilters")).filter_map(|p| {
        let id = p.file_name()?.to_string_lossy().into_owned();
        let head = String::from_utf8_lossy(&std::fs::read(&p).ok()?.into_iter().take(400).collect::<Vec<u8>>()).into_owned();
        let name = head.lines().find_map(|l| l.strip_prefix("#name:")).map_or(id.clone(), |n| n.trim().to_string());
        Some(FilterFile { active: id == active, name, online: true, path: p })
    }));
    out.sort_by_key(|f| (!f.active, f.online, f.name.to_lowercase()));
    out
}

pub fn read(path: &Path) -> Result<String> {
    let bytes = std::fs::read(path).with_context(|| tf!("{} okunamadı", "{} could not be read", path.display()))?;
    String::from_utf8(bytes).ok().context(tr("filtre dosyasının kodlaması tanınmadı (UTF-8 değil)", "the encoding of the filter file is unknown (not UTF-8)"))
}

/// Copies kept of a file: name and when each was made, newest first.
pub fn backups(path: &Path, folder: &Path) -> Vec<(String, u64)> {
    let stem = path.file_stem().unwrap_or_default().to_string_lossy().into_owned() + "-";
    let mut out: Vec<(String, u64)> = std::fs::read_dir(folder)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| {
            let n = e.file_name().to_string_lossy().into_owned();
            let at = n.strip_prefix(&stem)?.strip_suffix(".filter")?.parse().ok()?;
            Some((n, at))
        })
        .collect();
    out.sort_by_key(|b| std::cmp::Reverse(b.1));
    out
}

/// Puts a kept copy back in place of the file, keeping the file as it was among the copies.
pub fn restore(path: &Path, folder: &Path, name: &str) -> Result<()> {
    let list = backups(path, folder);
    let Some((name, _)) = list.iter().find(|b| b.0 == name) else { bail!("{}", tr("bu yedek bulunamadı", "this copy was not found")) };
    let (old, now) = (std::fs::read(folder.join(name))?, std::fs::read(path)?);
    if !list.iter().any(|b| std::fs::read(folder.join(&b.0)).is_ok_and(|b| b == now)) {
        let stem = path.file_stem().unwrap_or_default().to_string_lossy();
        std::fs::write(folder.join(format!("{stem}-{}.filter", crate::app::unix_now())), &now)?;
    }
    replace(path, &old)
}

/// Swaps the content in one step, so the game never sees half a file.
fn replace(path: &Path, bytes: &[u8]) -> Result<()> {
    let part = path.with_extension("filter-yeni");
    std::fs::write(&part, bytes)?;
    std::fs::rename(&part, path).with_context(|| tf!("{} yazılamadı", "{} could not be written", path.display()))
}

/// Writes the rules after saving a copy of the file as it was.
pub fn save(path: &Path, rules: &Rules, backups: &Path) -> Result<()> {
    if rules.keys().any(|b| b.is_empty() || b.contains(['"', '\n', '\r'])) {
        bail!("{}", tr("eşya adı geçersiz", "invalid item name"));
    }
    if rules.values().any(|r| r.look.as_ref().is_some_and(|l| !l.fair())) {
        bail!("{}", tr("görünüş geçersiz", "invalid look"));
    }
    let old = read(path)?;
    let new = with_rules(&old, rules);
    if new == old {
        return Ok(());
    }
    // What the author wrote must come out unchanged.
    if with_rules(&new, &Rules::new()) != with_rules(&old, &Rules::new()) {
        bail!("{}", tr("filtre güvenle değiştirilemedi, dosyaya dokunulmadı", "the filter could not be changed safely, the file was not touched"));
    }
    std::fs::create_dir_all(backups)?;
    let stem = path.file_stem().unwrap_or_default().to_string_lossy();
    // Our own edits need no copies of each other, only the file as someone else left it.
    let untouched = with_rules(&old, &Rules::new());
    let known = std::fs::read_dir(backups)?.flatten().any(|e| {
        e.file_name().to_string_lossy().starts_with(stem.as_ref()) && std::fs::read(e.path()).is_ok_and(|b| b == untouched.as_bytes())
    });
    if !known {
        std::fs::write(backups.join(format!("{stem}-{}.filter", crate::app::unix_now())), untouched.as_bytes())?;
    }
    replace(path, new.as_bytes())
}

#[cfg(test)]
mod tests {
    use super::*;

    const F: &str = "# baslik\r\nShow # $type->currency\r\n\tClass == \"Stackable Currency\"\r\n\tBaseType == \"Divine Orb\" \"Mirror of Kalandra\"\r\n\tSetFontSize 45\r\n\r\nHide\r\n\tBaseType \"Orb of\"\r\n\tStackSize < 3\r\n\r\nShow\r\n\tRarity >= Rare\r\n\tItemLevel >= 80\r\n\tSetFontSize 30\r\n\tContinue\r\nHide\r\n\tRarity Rare\r\n\tWidth 2\r\n";

    #[test]
    fn showing_again_keeps_the_filters_own_look() {
        let mirror = "Show # top\n\tBaseType == \"Mirror of Kalandra\"\n\tSetFontSize 45\n\tSetTextColor 255 0 0 255\n\tPlayAlertSound 6 300\n\tPlayEffect Red\n\tMinimapIcon 0 Red Star\n\tCustomAlertSound \"my sound.mp3\" 300\n";
        let regal = "Show\n\tBaseType \"Regal Orb\"\n\tStackSize >= 10\n\tSetFontSize 44\n\tPlayEffect Cyan\nShow\n\tBaseType \"Regal Orb\"\n\tSetFontSize 33\n";
        let text = format!("Hide\n\tBaseType \"Mirror of Kalandra\" \"Regal Orb\" \"Chaos Orb\"\n{mirror}{regal}Show # $tier->restex !utility_unknownitem\n\tBaseType \"Chaos\"\n\tSetFontSize 22\nShow\n\tSetFontSize 20\n");
        let at = |t: &str, base: &str, stack| judge(&parse(t), &Drop { stack, ..Drop::of_base(base, false) });
        assert!(!at(&text, "Mirror of Kalandra", 1.0).shown);
        let rules: Rules = ["Mirror of Kalandra", "Regal Orb", "Chaos Orb"].map(|b| (b.to_string(), Level::Goster.into())).into();
        let new = written(&text, &rules, true);
        let v = at(&new, "Mirror of Kalandra", 1.0);
        let style = |k: &str| v.style.get(k).map_or("", |s| s.as_str());
        assert!(v.shown && v.own == Some(Level::Goster));
        assert_eq!([style("SetFontSize"), style("PlayAlertSound"), style("PlayEffect"), style("MinimapIcon")], ["45", "6 300", "Red", "0 Red Star"]);
        assert!(new.contains("CustomAlertSound \"my sound.mp3\" 300\n\t"));
        // A larger stack keeps its brighter rule.
        let size = |base, stack| at(&new, base, stack).style["SetFontSize"].clone();
        assert_eq!([size("Regal Orb", 1.0), size("Regal Orb", 9.0), size("Regal Orb", 10.0)], ["33", "33", "44"]);
        // Nothing but a rule for what is unknown knows this one, so it has our look.
        assert_eq!(size("Chaos Orb", 1.0), "40");
        // Read back they are the plain rules again, and written again nothing moves.
        assert_eq!(own_rules(&new), rules);
        assert_eq!(written(&new, &rules, true), new);
        assert_eq!(with_rules(&new, &Rules::new()), text);
        // A rule written before with our plain look gets the filter's own at the next change.
        let before = "#==== STASH FIYAT START ====\nShow # Stash Fiyat: show\n\tBaseType == \"Mirror of Kalandra\"\n".to_string() + &Look::of(Level::Goster).lines().join("\n") + "\n#==== STASH FIYAT END ====\n" + &text;
        assert_eq!(own_rules(&before), Rules::from([("Mirror of Kalandra".to_string(), Level::Goster.into())]));
        // Changing it leaves one section, with today's name.
        let after = written(&before, &rules, true);
        assert!(after.contains("POE 2 HERMES START") && !after.to_lowercase().contains("stash fiyat"));
        assert_eq!(with_rules(&before, &Rules::new()), text);
        // A look chosen by hand and a highlight are ours alone.
        let chosen = Rule { look: Some(Look { size: 30, ..Look::of(Level::Goster) }), ..Level::Goster.into() };
        let hand = Rules::from([("Mirror of Kalandra".to_string(), chosen), ("Regal Orb".into(), Level::Vurgula.into())]);
        let new = written(&text, &hand, false);
        assert_eq!(own_rules(&new), hand);
        assert_eq!(at(&new, "Mirror of Kalandra", 1.0).style["SetFontSize"], "30");
        // A limit of ours stays the limit, whatever stacks the filter knows.
        let some = Rules::from([("Regal Orb".to_string(), Rule { stack: 5, ..Level::Goster.into() })]);
        let new = written(&text, &some, true);
        assert_eq!([4.0, 5.0, 10.0].map(|n| at(&new, "Regal Orb", n).shown), [false, true, true]);
        assert_eq!(own_rules(&new), some);
    }

    #[test]
    fn an_earlier_copy_can_be_put_back() {
        let dir = std::env::temp_dir().join(format!("poe2-hermes-geri-{}", std::process::id()));
        let (file, kept) = (dir.join("a.filter"), dir.join("yedek"));
        std::fs::create_dir_all(&kept).unwrap();
        std::fs::write(&file, F).unwrap();
        // A file whose name only starts the same is not a copy of this one.
        std::fs::write(kept.join("a-b-5.filter"), "x").unwrap();
        save(&file, &Rules::from([("Divine Orb".to_string(), Level::Gizle.into())]), &kept).unwrap();
        let edited = std::fs::read_to_string(&file).unwrap();
        assert!(edited != F);
        let list = backups(&file, &kept);
        assert_eq!(list.len(), 1);
        assert!(restore(&file, &kept, "a-b-5.filter").is_err() && restore(&file, &kept, "..\\a.filter").is_err());
        std::fs::rename(kept.join(&list[0].0), kept.join("a-7.filter")).unwrap();
        restore(&file, &kept, "a-7.filter").unwrap();
        assert_eq!(std::fs::read_to_string(&file).unwrap(), F);
        // The state before going back is kept as well.
        let list = backups(&file, &kept);
        assert_eq!((list.len(), list[1].1), (2, 7));
        restore(&file, &kept, &list[0].0).unwrap();
        assert_eq!((std::fs::read_to_string(&file).unwrap(), backups(&file, &kept).len()), (edited, 2));
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn finds_the_deciding_rule() {
        let b = parse(F);
        assert_eq!(b.len(), 4);
        let v = judge(&b, &Drop::of_base("Divine Orb", false));
        assert_eq!((v.shown, v.line, v.note.as_str()), (true, Some(2), "$type->currency"));
        assert!(!judge(&b, &Drop::of_base("Orb of Alchemy", false)).shown);
        assert!(judge(&b, &Drop { stack: 5.0, ..Drop::of_base("Orb of Alchemy", false) }).line.is_none());
        let ring = Drop { rarity: 2, ..Drop::of_base("Iron Ring", false) };
        let v = judge(&b, &ring);
        assert_eq!((v.shown, v.style["SetFontSize"].as_str()), (true, "30"));
        assert!(!judge(&b, &Drop { size: (2.0, 3.0), ..ring }).shown);
        assert_eq!(Drop::of_base("Divine Orb", false).class, "Stackable Currency");
    }

    #[test]
    fn own_section_comes_and_goes_without_touching_the_rest() {
        let rules = Rules::from([("Orb of Alchemy".into(), Level::Vurgula.into()), ("Divine Orb".into(), Level::Gizle.into()), ("Chaos Orb".into(), Level::Goster.into())]);
        let t = with_rules(F, &rules);
        assert_eq!(own_rules(&t), rules);
        let b = parse(&t);
        let v = judge(&b, &Drop::of_base("Orb of Alchemy", false));
        assert_eq!((v.shown, v.own), (true, Some(Level::Vurgula)));
        assert!(!judge(&b, &Drop::of_base("Divine Orb", false)).shown);
        assert!(!t.replace("\r\n", "").contains('\n'));
        assert_eq!(with_rules(&with_rules(&t, &rules), &Rules::new()), F);
        let marked = with_rules(&format!("\u{feff}{F}"), &rules);
        assert!(marked.starts_with('\u{feff}') && marked.matches('\u{feff}').count() == 1);
        assert_eq!(with_rules(&marked, &Rules::new()), format!("\u{feff}{F}"));
    }

    #[test]
    fn a_file_written_in_one_language_is_read_in_the_other() {
        let rules: Rules = [("Divine Orb", Level::Vurgula), ("Regal Orb", Level::Goster), ("Gold Ring", Level::Gizle)].into_iter().map(|(n, l)| (n.to_string(), Rule::from(l))).collect();
        let text = "Show\n\tClass == \"Rings\"\n";
        for (from, to) in [(false, true), (true, false)] {
            let old = written(text, &rules, from);
            assert_eq!(own_rules(&old), rules);
            let new = written(&old, &rules, to);
            assert_eq!(new, written(text, &rules, to));
            assert_eq!((new.matches("#====").count(), own_rules(&new) == rules), (2, true));
            assert_eq!(written(&new, &Rules::new(), to).trim_start(), text);
        }
        assert!(written(text, &rules, true).contains("Show # PoE 2 Hermes: highlight"));
    }

    #[test]
    fn saving_keeps_the_original() {
        let dir = std::env::temp_dir().join(format!("poe2-hermes-filtre-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let (file, copies) = (dir.join("a.filter"), dir.join("yedek"));
        std::fs::write(&file, F).unwrap();
        let mut rules = Rules::from([("Chaos Orb".into(), Level::Gizle.into())]);
        save(&file, &rules, &copies).unwrap();
        rules.insert("Divine Orb".into(), Level::Goster.into());
        save(&file, &rules, &copies).unwrap();
        assert_eq!(own_rules(&read(&file).unwrap()), rules);
        let kept: Vec<_> = std::fs::read_dir(&copies).unwrap().flatten().collect();
        assert_eq!((kept.len(), std::fs::read_to_string(kept[0].path()).unwrap().as_str()), (1, F));
        assert!(save(&file, &Rules::from([("a\"b".into(), Level::Gizle.into())]), &copies).is_err());
        save(&file, &Rules::new(), &copies).unwrap();
        assert_eq!(std::fs::read_to_string(&file).unwrap(), F);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn thresholds_and_looks_survive_the_file() {
        let look = Look { size: 33, sound: 6, beam: "Pink".into(), ..Look::of(Level::Goster) };
        let rules = Rules::from([
            ("Orb of Alchemy".into(), Rule { stack: 5, ..Level::Gizle.into() }),
            ("Divine Orb".into(), Rule { look: Some(look.clone()), ..Level::Goster.into() }),
            ("Chaos Orb".into(), Rule { stack: 2, quality: 10, ..Level::Vurgula.into() }),
        ]);
        let t = with_rules(F, &rules);
        assert_eq!(own_rules(&t), rules);
        let b = parse(&t);
        let of = |stack: f64| judge(&b, &Drop { stack, ..Drop::of_base("Orb of Alchemy", false) });
        // Small stacks are hidden by us, larger ones are left to the filter.
        assert!(of(4.0).own == Some(Level::Gizle) && of(5.0).own.is_none());
        assert_eq!(judge(&b, &Drop::of_base("Divine Orb", false)).style["PlayAlertSound"], "6 300");
        let bad = Rules::from([("Divine Orb".to_string(), Rule { look: Some(Look { size: 99, ..look }), ..Default::default() })]);
        assert!(save(Path::new("yok"), &bad, Path::new("yok")).unwrap_err().to_string().contains("görünüş"));
    }
}
