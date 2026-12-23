//! Oyunun arama kutusu için metin üretir: istenmeyen ve istenen modlar, en az sayılar.

use super::kept::{Marks, Saved};
use super::kit::*;
use super::{Ui, View};
use crate::config::Macro;
use crate::data::{self, Token};
use crate::lang::t as tr;
use egui::*;

#[derive(Default)]
pub struct Page {
    q: String,
    /// Name for the search to be saved.
    name: String,
    /// Folder for it.
    folder: String,
}

const KINDS: [(&str, &str); 4] = [("waystone", "Waystone"), ("tablet", "Tablet"), ("relic", "Relic"), ("esya", "Satıcı ve ekipman")];

/// A ready choice: names, unwanted and wanted modifiers by search text, least numbers.
struct Ready {
    name: (&'static str, &'static str),
    no: &'static [&'static str],
    yes: &'static [&'static str],
    n: &'static [(&'static str, f64)],
}

const fn ready(turkish: &'static str, english: &'static str, no: &'static [&'static str], yes: &'static [&'static str], n: &'static [(&'static str, f64)]) -> Ready {
    Ready { name: (turkish, english), no, yes, n }
}

fn presets(kind: &str) -> &'static [Ready] {
    const WAYSTONE: &[Ready] = &[
        ready("Tehlikeliler olmasın", "No dangerous ones", &["% max", "ess r", "rs an", "e mar", "ed at"], &[], &[]),
        ready("Chaos ve kanama olmasın", "No chaos or bleeding", &["ra ch", "to po", "ict b"], &[], &[]),
        ready("Element hasarı olmasın", "No elemental damage", &["tra f", "ra co", "tra l", "age p", "th el", "% max"], &[], &[]),
        ready("Kötü zemin olmasın", "No bad ground", &["of ig", "of ch", "ked g", "f man"], &[], &[]),
        ready("Curse olmasın", "No curses", &["th en", "ith t", "th el"], &[], &[]),
        ready("Critical build'e uygun", "Fits critical builds", &["ers t"], &[], &[]),
        ready("Abyss bol olsun", "Lots of Abyss", &[], &["nal a", "ses s", "sal d", "sal b", "yss c"], &[]),
        ready("Tier 15 ve üstü", "Tier 15 and up", &[], &[], &[("tier", 15.0)]),
    ];
    const TABLET: &[Ready] = &[
        ready("Rarity ve pack", "Rarity and packs", &[], &["ems f", "ize i", "r of ra", "d monster r", "ed ma"], &[]),
        ready("Boss ganimeti", "Boss loot", &[], &["nes d", "rity of items d", "tity of i"], &[]),
        ready("Waystone bol olsun", "More waystones", &[], &["nes f", "nes d"], &[]),
        ready("Ritual", "Ritual", &[], &["ers s", "ling favours a", "ring f", "ap al", "ual f"], &[]),
        ready("Delirium", "Delirium", &[], &["sed s", "map l", "ap di", "um mo", "sed f", "ed mi"], &[]),
        ready("Abyss", "Abyss", &[], &["ses in map s", "are s", "to le", "n additional a", "for d"], &[]),
        ready("Expedition", "Expedition", &[], &["of ex", "ter m", "nal b", "aal r", "tain an"], &[]),
    ];
    const RELIC: &[Ready] = &[
        ready("Honour koru", "Keep Honour", &[], &["d maximum h", "to ho", "to ma", "on ro", "sed h"], &[]),
        ready("Boss kolay olsun", "Easier bosses", &[], &["ses t", "ses d", "on ki"], &[]),
        ready("Anahtar ve relic", "Keys and relics", &[], &["f rel", "of ke", "you g", "nce f"], &[]),
        ready("Sacred Water", "Sacred Water", &[], &["er at", "to dr", "ins h", "ter w", "ced m"], &[]),
    ];
    const VENDOR: &[Ready] = &[
        ready("Hızlı ayakkabı", "Fast boots", &[], &[], &[("ms", 25.0)]),
        ready("Yüksek life", "High life", &[], &[], &[("life", 80.0)]),
        ready("+2 skill", "+2 skills", &[], &[], &[("skill", 2.0)]),
        ready("Spirit 30+", "Spirit 30+", &[], &[], &[("spirit", 30.0)]),
        ready("Physical silah", "Physical weapon", &[], &[], &[("phys", 100.0)]),
        ready("Eşya seviyesi 82+", "Item level 82+", &[], &[], &[("ilvl", 82.0)]),
    ];
    match kind {
        "waystone" => WAYSTONE,
        "tablet" => TABLET,
        "relic" => RELIC,
        _ => VENDOR,
    }
}

impl Ready {
    fn on(&self, m: &Marks) -> bool {
        let key = |k: &&str| format!("{}:{k}", m.kind);
        self.no.iter().all(|k| m.no.contains_key(&key(k))) && self.yes.iter().all(|k| m.yes.contains_key(&key(k))) && self.n.iter().all(|(k, v)| m.n.get(&key(k)) == Some(v))
    }

    /// Adds its choices to those already made, or takes them back.
    fn press(&self, m: &mut Marks) {
        let on = self.on(m);
        let kind = m.kind.clone();
        let mut set = |all: &[&str], good: bool| {
            for k in all {
                let key = format!("{kind}:{k}");
                let (own, other) = if good { (&mut m.yes, &mut m.no) } else { (&mut m.no, &mut m.yes) };
                if on {
                    own.remove(&key);
                } else {
                    other.remove(&key);
                    own.insert(key, 1);
                }
            }
        };
        set(self.no, false);
        set(self.yes, true);
        for (k, v) in self.n {
            let key = format!("{kind}:{k}");
            if on { m.n.remove(&key) } else { m.n.insert(key, *v) };
        }
    }
}

/// The game takes no longer text.
const LONGEST: usize = 250;

fn nothing() -> &'static str {
    tr("Önce aşağıdan en az bir şey seç", "Choose at least one thing below first")
}

/// Name, label and the search text; # stands for "this number or more".
type Number = (&'static str, &'static str, &'static str);

fn numbers(kind: &str) -> &'static [Number] {
    match kind {
        "waystone" => &[
            ("tier", "Waystone tier", r"ne \(tier #\)"),
            ("iir", "Item Rarity %", "m rarity: .#"),
            ("pack", "Pack Size %", "k size: .#"),
            ("drop", "Waystone Drop Chance %", "chance: .#"),
            ("rev", "Revive", "available: #"),
        ],
        "tablet" => &[("uses", "Kalan kullanım", r"(^|\D)# uses? remain")],
        "esya" => &[
            ("ms", "Hareket hızı %", "#% increased mov"),
            ("life", "Maximum life", "# to maximum lif"),
            ("mana", "Maximum mana", "# to maximum man"),
            ("fire", "Fire resistance %", "#% to fire res"),
            ("cold", "Cold resistance %", "#% to cold res"),
            ("light", "Lightning resistance %", "#% to lightning res"),
            ("chaos", "Chaos resistance %", "#% to chaos res"),
            ("rar", "Item rarity %", "#% increased rar"),
            ("phys", "Increased physical damage %", "#% increased phy"),
            ("spirit", "Spirit", "spirit: #"),
            ("skill", "Tüm skill seviyeleri +", r"\+# to level of all"),
            ("ilvl", "Eşya seviyesi", "item level: #"),
        ],
        _ => &[],
    }
}

/// Matches whole numbers from n up to three digits.
fn at_least(n: f64) -> String {
    let n = n as u64;
    if n == 0 {
        return r"\d+".into();
    }
    let s = n.to_string();
    let any = |k: usize| r"\d".repeat(k);
    let mut out = vec![];
    for (i, c) in s.bytes().enumerate().rev() {
        let d = c - b'0' + (i + 1 < s.len()) as u8;
        let first = match d {
            10.. => continue,
            9 => "9".into(),
            0 => r"\d".into(),
            _ => format!("[{d}-9]"),
        };
        out.push(format!("{}{first}{}", &s[..i], any(s.len() - 1 - i)));
    }
    if s.len() < 3 {
        out.push(any(s.len() + 1));
    }
    if s.len() < 2 {
        out.push(any(3));
    }
    if out.len() > 1 { format!("({})", out.join("|")) } else { out.remove(0) }
}

fn mods(kind: &str) -> &'static [Token] {
    data::tables().regex.get(kind).map_or(&[], Vec::as_slice)
}

/// The wanted modifiers by ready choice, and those chosen one by one together: an item has to have
/// one of each group.
fn groups<'a>(m: &Marks, yes: &[&'a str]) -> Vec<Vec<&'a str>> {
    let on: Vec<&Ready> = presets(&m.kind).iter().filter(|p| !p.yes.is_empty() && p.on(m)).collect();
    let mut out: Vec<Vec<&str>> = on.iter().map(|p| yes.iter().copied().filter(|y| p.yes.contains(y)).collect()).collect();
    out.push(yes.iter().copied().filter(|y| !on.iter().any(|p| p.yes.contains(y))).collect());
    out.retain(|g| !g.is_empty());
    out
}

/// The text for the game's search box; empty when nothing is chosen.
pub fn search_text(m: &Marks) -> String {
    let key = |k: &str| format!("{}:{k}", m.kind);
    let pick = |set: &std::collections::BTreeMap<String, u8>| -> Vec<&str> {
        mods(&m.kind).iter().filter(|t| set.get(&key(&t.r)).is_some_and(|v| *v > 0)).map(|t| t.r.as_str()).collect()
    };
    let mut out = vec![];
    for (name, _, text) in numbers(&m.kind) {
        if let Some(v) = m.n.get(&key(name)).filter(|v| **v > 0.0) {
            out.push(text.replace('#', &at_least(*v)));
        }
    }
    let (no, yes) = (pick(&m.no), pick(&m.yes));
    if !no.is_empty() {
        out.push(format!("!{}", no.join("|")));
    }
    if m.all {
        out.extend(yes.iter().map(|y| y.to_string()));
    } else {
        out.extend(groups(m, &yes).iter().map(|g| g.join("|")));
    }
    out.iter().map(|t| format!("\"{t}\"")).collect::<Vec<_>>().join(" ")
}

pub fn show(u: &mut Ui, ui: &mut egui::Ui) {
    if !KINDS.iter().any(|k| k.0 == u.kept.marks.kind) {
        u.kept.marks.kind = KINDS[0].0.into();
    }
    let before = u.kept.marks.clone();
    section(ui, |ui| result(u, ui));
    if !u.kept.searches.is_empty() {
        section(ui, |ui| saved(u, ui));
    }
    let kind = u.kept.marks.kind.clone();
    if !numbers(&kind).is_empty() {
        section(ui, |ui| least(u, ui, &kind));
    }
    if !mods(&kind).is_empty() {
        list(ui, |ui| choices(u, ui, &kind));
    }
    if u.kept.marks != before {
        u.save();
        // The text above was made before the press.
        ui.ctx().request_repaint();
    }
}

fn result(u: &mut Ui, ui: &mut egui::Ui) {
    between(ui, 560.0, |ui, side| {
        if side == 0 {
            h2(ui, tr("Stash arama metni", "Search text for your stash"));
            return;
        }
        let mut kinds = KINDS;
        if ui.layout().prefer_right_to_left() {
            kinds.reverse();
        }
        ui.spacing_mut().item_spacing.x = 6.0;
        for (k, t) in kinds {
            let t = if k == "esya" { tr(t, "Vendor and gear") } else { t };
            if pill(ui, t, u.kept.marks.kind == k).clicked() && u.kept.marks.kind != k {
                u.kept.marks.kind = k.into();
                u.regex.q.clear();
            }
        }
    });
    let key = Some(u.d.prefs.tus_fiyat.clone()).filter(|k| !k.is_empty()).unwrap_or(tr("fiyat tuşu", "price key").into());
    muted(ui, tf!("Metni stash'teki ya da satıcıdaki arama kutusuna yapıştır; uyan eşyalar parlar. İstemem dediğin modlar, eşyaya {key} ile bakınca oyunda da kırmızı uyarı verir.", "Paste the text into the search box of your stash or a vendor; what fits lights up. Mods you avoid also warn you in red when you check an item with {key} in the game."));
    let made = search_text(&u.kept.marks);
    code(ui, &made);
    gauge(ui, made.chars().count());
    chips(ui, |ui| {
        for p in presets(&u.kept.marks.kind) {
            if pill(ui, tr(p.name.0, p.name.1), p.on(&u.kept.marks)).on_hover_text(tr("Hazır seçim: seçtiklerine ekler, bir daha basınca geri alır", "Ready choice: adds to yours, press again to take it back")).clicked() {
                p.press(&mut u.kept.marks);
            }
        }
    });
    row(ui, |ui| {
        if made.is_empty() {
            if main_btn(ui, tr("Kopyala", "Copy")).clicked() {
                u.run(Err(nothing().into()));
            }
        } else if copy_btn(ui, tr("Kopyala", "Copy"), &made, true).clicked() {
            u.error = None;
        }
        let game = u.d.game;
        let ask = ui.add_enabled_ui(game, |ui| btn(ui, tr("Oyunda ara", "Search in the game"))).inner;
        let why = if game { tr("Oyunda stash açıkken Ctrl+F kutusuna yazar", "Types it into the Ctrl+F box while your stash is open") } else { tr("Path of Exile 2 açık değil", "Path of Exile 2 is not running") };
        if ask.on_hover_text(why).on_disabled_hover_text(why).clicked() {
            if made.is_empty() {
                u.run(Err(nothing().into()));
            } else {
                u.search_in_game(made.clone());
            }
        }
        if btn(ui, tr("Temizle", "Clear")).clicked() {
            let m = &mut u.kept.marks;
            let other = format!("{}:", m.kind);
            m.no.retain(|k, _| !k.starts_with(&other));
            m.yes.retain(|k, _| !k.starts_with(&other));
            m.n.retain(|k, _| !k.starts_with(&other));
        }
        together(ui, 350.0, |ui| {
            let r = field(ui, &mut u.regex.name, tr("Ad ver", "Name it"), 140.0);
            field(ui, &mut u.regex.folder, tr("Klasör", "Folder"), 110.0);
            let enter = r.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
            if btn(ui, tr("Kaydet", "Save")).clicked() || enter {
                let ad = u.regex.name.trim().to_string();
                if made.is_empty() || ad.is_empty() {
                    let why = if made.is_empty() { nothing() } else { tr("Aramayı kaydetmek için bir ad ver", "Give the search a name to save it") };
                    u.run(Err(why.into()));
                } else {
                    u.error = None;
                    u.kept.searches.retain(|s| s.ad != ad);
                    u.kept.searches.push(Saved { ad, metin: made.clone(), klasor: u.regex.folder.trim().to_string() });
                    u.regex.name.clear();
                    u.save();
                }
            }
        });
    });
    if made.chars().count() > LONGEST {
        text(ui, tr("Oyunun arama kutusu bu kadar uzun metin almaz; birkaç seçimi kaldır.", "The game's search box does not take a text this long; remove a few choices."), SMALL, BAD);
    }
}

/// The made text carved into a stone, each part in the colour of what it does.
fn code(ui: &mut egui::Ui, made: &str) {
    let mut job = text::LayoutJob::default();
    let font = |c| TextFormat::simple(FontId::monospace(16.0), c);
    for (i, part) in made.split_inclusive("\" ").enumerate() {
        let c = match () {
            _ if part.starts_with("\"!") => BAD,
            _ if part.contains("\\d") || part.contains('[') => MOLTEN,
            _ => GOOD,
        };
        job.append(part, if i > 0 { 2.0 } else { 0.0 }, font(c));
    }
    if made.is_empty() {
        job.append(tr("Aşağıdan seçim yap, taş kendini yazar", "Choose below and the stone writes itself"), 0.0, TextFormat::simple(display(17.0), INK2));
    }
    let edge = if ui.available_width() > 560.0 { 58.0 } else { 22.0 };
    job.wrap.max_width = ui.available_width() - 2.0 * edge;
    let g = ui.painter().layout_job(job);
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), (g.size().y + 44.0).max(108.0)), Sense::hover());
    slab(ui, r, edge, made.chars().count());
    let at = Rect::from_center_size(r.center(), g.size() + vec2(2.0, 2.0));
    // The dark lower edge makes the letters look cut into the stone.
    ui.painter().galley_with_override_text_color(at.min - vec2(0.0, 1.5), g.clone(), Color32::BLACK);
    ui.new_child(UiBuilder::new().max_rect(at)).add(Label::new(g).selectable(!made.is_empty()));
}

/// The stone itself; its runes light up one by one as the text grows towards the limit.
fn slab(ui: &egui::Ui, r: Rect, edge: f32, used: usize) {
    let p = ui.painter();
    let c = 14.0;
    let outline = |r: Rect| {
        vec![
            pos2(r.left() + c, r.top()),
            pos2(r.right() - c, r.top()),
            pos2(r.right(), r.top() + c),
            pos2(r.right(), r.bottom() - c),
            pos2(r.right() - c, r.bottom()),
            pos2(r.left() + c, r.bottom()),
            pos2(r.left(), r.bottom() - c),
            pos2(r.left(), r.top() + c),
        ]
    };
    p.add(Shape::convex_polygon(outline(r), Color32::from_rgb(58, 62, 62), Stroke::NONE));
    p.add(Shape::convex_polygon(outline(Rect::from_min_max(r.min + vec2(2.0, 3.0), r.max)), Color32::from_rgb(18, 20, 21), Stroke::NONE));
    let face = r.shrink(4.0);
    p.add(Shape::convex_polygon(outline(face), Color32::from_rgb(30, 33, 34), Stroke::NONE));
    // Grain, the same every time.
    let mut seed = 7u32;
    let mut next = || {
        seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
        (seed >> 16) as f32 / 65535.0
    };
    for _ in 0..(r.width() * r.height() / 900.0) as usize {
        let at = pos2(face.left() + 8.0 + next() * (face.width() - 40.0), face.top() + 8.0 + next() * (face.height() - 16.0));
        let long = 3.0 + next() * 20.0;
        let c = if next() > 0.5 { Color32::from_white_alpha(7) } else { Color32::from_black_alpha(50) };
        p.line_segment([at, at + vec2(long, next() * 3.0 - 1.5)], Stroke::new(1.0_f32, c));
    }
    if edge < 40.0 {
        return;
    }
    // Runes: strokes between the points of a 3 by 4 grid.
    const RUNES: [&[(u8, u8)]; 8] = [
        &[(0, 9), (0, 5), (5, 3)],
        &[(1, 10), (1, 3), (1, 5)],
        &[(0, 9), (0, 5), (5, 6), (6, 11)],
        &[(0, 11), (2, 9)],
        &[(1, 10), (3, 1), (5, 1)],
        &[(0, 9), (2, 11), (0, 5), (3, 2)],
        &[(1, 3), (1, 5), (3, 10), (5, 10)],
        &[(0, 9), (0, 4), (4, 6)],
    ];
    let lit = used as f32 / LONGEST as f32 * RUNES.len() as f32;
    let col = if used > LONGEST { BAD } else { super::art::accent(View::Regex) };
    for (i, rune) in RUNES.iter().enumerate() {
        let (side, step) = (i % 2, i / 2);
        let x = if side == 0 { r.left() + edge / 2.0 } else { r.right() - edge / 2.0 };
        let gap = (r.height() - 20.0) / 4.0;
        let at = pos2(x, r.top() + 10.0 + gap * (step as f32 + 0.5));
        let on = (lit - i as f32).clamp(0.0, 1.0);
        let k = (gap * 0.2).min(6.5);
        let point = |n: u8| at + vec2((n % 3) as f32 - 1.0, (n / 3) as f32 - 1.5) * k;
        if on > 0.0 {
            halo(p, at, 0.0, k * 3.4, fade(col, 0.3 * on));
        }
        for (a, b) in *rune {
            p.line_segment([point(*a) + vec2(0.0, 1.0), point(*b) + vec2(0.0, 1.0)], Stroke::new(2.0_f32, Color32::BLACK));
            p.line_segment([point(*a), point(*b)], Stroke::new(1.8_f32, if on > 0.0 { fade(col, 0.35 + 0.65 * on) } else { Color32::from_rgb(52, 56, 57) }));
        }
    }
}

/// How much of the game's limit is used.
fn gauge(ui: &mut egui::Ui, n: usize) {
    let c = match n {
        _ if n > LONGEST => BAD,
        _ if n > LONGEST * 4 / 5 => AMBER,
        _ => super::art::accent(View::Regex),
    };
    let label = tf!("{n} / {LONGEST} karakter", "{n} / {LONGEST} characters");
    let g = ui.painter().layout_no_wrap(label, body(SMALL), if n > LONGEST { BAD } else { INK2 });
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 18.0), Sense::hover());
    let bar = Rect::from_min_max(pos2(r.left(), r.center().y - 2.5), pos2(r.right() - g.size().x - 12.0, r.center().y + 2.5));
    ui.painter().rect_filled(bar, 2.5, LINE);
    let part = (n as f32 / LONGEST as f32).min(1.0);
    ui.painter().rect_filled(Rect::from_min_size(bar.min, vec2(bar.width() * part, bar.height())), 2.5, c);
    ui.painter().galley(pos2(r.right() - g.size().x, r.center().y - g.size().y / 2.0), g, INK2);
}

fn saved(u: &mut Ui, ui: &mut egui::Ui) {
    h2(ui, tr("Kayıtlı aramalar", "Saved searches"));
    ui.spacing_mut().item_spacing.y = 0.0;
    let mut gone = None;
    let mut key = None;
    let folders: std::collections::BTreeSet<String> = u.kept.searches.iter().map(|s| s.klasor.clone()).collect();
    for f in &folders {
        if !f.is_empty() {
            ui.add_space(8.0);
            text(ui, f.clone(), 13.0, super::art::accent(View::Regex));
        }
        for (n, s) in u.kept.searches.iter().enumerate().filter(|(_, s)| s.klasor == *f) {
            ui.push_id(n, |ui| {
                zone(ui, |ui, side| {
                    if side == 0 {
                        ui.style_mut().wrap_mode = Some(TextWrapMode::Truncate);
                        mixed(ui, &[(&s.ad, BODY, INK), ("   ", BODY, INK), (&s.metin, SMALL, INK2)]);
                        return;
                    }
                    ui.spacing_mut().item_spacing.x = 10.0;
                    if erase(ui) {
                        gone = Some(n);
                    }
                    if link(ui, tr("Kısayol yap", "Make a hotkey")).on_hover_text(tr("Bir tuşa bağlamak için makrolara ekler", "Adds it to your macros so a key can be set")).clicked() {
                        key = Some(s.clone());
                    }
                    if u.d.game && link(ui, tr("Oyunda ara", "Search in the game")).clicked() {
                        u.search_in_game(s.metin.clone());
                    }
                    copy_btn(ui, tr("Kopyala", "Copy"), &s.metin, false);
                });
            });
        }
    }
    if let Some(n) = gone {
        u.kept.searches.remove(n);
        u.save();
    }
    if let Some(s) = key {
        if u.set(|p| p.makrolar.push(Macro { ad: s.ad, tus: String::new(), arama: true, metin: s.metin })) {
            u.go(View::Settings);
        }
    }
}

/// Things that stay on one line when the row around them wraps.
fn together<R>(ui: &mut egui::Ui, width: f32, add: impl FnOnce(&mut egui::Ui) -> R) -> R {
    ui.allocate_ui_with_layout(vec2(width, 28.0), Layout::left_to_right(Align::Center), |ui| {
        ui.set_min_width(width);
        ui.spacing_mut().item_spacing.x = 8.0;
        add(ui)
    })
    .inner
}

fn least(u: &mut Ui, ui: &mut egui::Ui, kind: &str) {
    h2(ui, tr("En az", "At least"));
    row(ui, |ui| {
        ui.spacing_mut().item_spacing.x = 18.0;
        for (name, label, _) in numbers(kind) {
            let label = match *name {
                "uses" => tr(label, "Uses left"),
                "ms" => tr(label, "Movement speed %"),
                "skill" => tr(label, "All skill levels +"),
                "ilvl" => tr(label, "Item level"),
                _ => label,
            };
            let key = format!("{kind}:{name}");
            let mut v = u.kept.marks.n.get(&key).copied().filter(|v| *v > 0.0);
            let g = ui.painter().layout_no_wrap(label.to_string(), body(BODY), INK);
            together(ui, g.size().x + 8.0 + 64.0, |ui| {
                ui.label(g);
                if number(ui, &key, &mut v, 64.0).on_hover_text(label).changed() {
                    if *name == "tier" {
                        // A tier there is none of would light up nothing.
                        v = v.map(|v| v.min(crate::data::top_waystone() as f64));
                    }
                    match v.filter(|v| *v > 0.0) {
                        Some(v) => u.kept.marks.n.insert(key.clone(), v),
                        None => u.kept.marks.n.remove(&key),
                    };
                }
            });
        }
    });
}

fn choices(u: &mut Ui, ui: &mut egui::Ui, kind: &str) {
    pad(ui, |ui| {
        between(ui, 560.0, |ui, side| {
            if side == 0 {
                h2(ui, tr("Modlar", "Mods"));
                return;
            }
            // The field is the last thing on the line in both directions.
            let wide = ui.layout().prefer_right_to_left();
            if wide {
                field(ui, &mut u.regex.q, tr("Mod ara", "Search mod"), 190.0);
            }
            let label = tr("İstediklerimin hepsi bulunsun", "All I want have to be there");
            let g = ui.painter().layout_no_wrap(label.into(), body(BODY), INK);
            together(ui, g.size().x + 26.0, |ui| check(ui, &mut u.kept.marks.all, label));
            if !wide {
                field(ui, &mut u.regex.q, tr("Mod ara", "Search mod"), 190.0);
            }
        });
    });
    let q = u.regex.q.trim().to_lowercase();
    let mut any = false;
    for (k, title) in [("p", "Prefix"), ("s", "Suffix")] {
        let own: Vec<&Token> = mods(kind).iter().filter(|t| t.k == k && (q.is_empty() || t.t.to_lowercase().contains(&q))).collect();
        if own.is_empty() {
            continue;
        }
        any = true;
        pad(ui, |ui| {
            text(ui, title, 13.0, INK2);
            let per = ((ui.available_width() + 8.0) / 330.0).floor().max(1.0) as usize;
            let w = (ui.available_width() - 8.0 * (per - 1) as f32) / per as f32;
            ui.spacing_mut().item_spacing.y = 8.0;
            for line in own.chunks(per) {
                let words: Vec<_> = line.iter().map(|t| ui.painter().layout(t.t.clone(), body(13.5), INK, w - 28.0)).collect();
                let high = words.iter().map(|g| g.size().y).fold(0.0, f32::max) + 48.0;
                let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), high), Sense::hover());
                if !ui.is_rect_visible(r) {
                    continue;
                }
                for (i, (t, g)) in line.iter().zip(words).enumerate() {
                    pick(u, ui, t, g, Rect::from_min_size(r.min + vec2((w + 8.0) * i as f32, 0.0), vec2(w, high)));
                }
            }
        });
    }
    if !any {
        empty(ui, tr("Bu adla mod yok.", "No mod by that name."));
    }
}

/// One modifier on its own small stone with its two switches.
fn pick(u: &mut Ui, ui: &mut egui::Ui, t: &Token, g: std::sync::Arc<Galley>, r: Rect) {
    let key = format!("{}:{}", u.kept.marks.kind, t.r);
    let m = &mut u.kept.marks;
    let tone = match () {
        _ if m.yes.contains_key(&key) => Some(GOOD),
        _ if m.no.contains_key(&key) => Some(BAD),
        _ => None,
    };
    let hot = ui.rect_contains_pointer(r);
    let p = ui.painter();
    p.rect(r, 4.0, if hot { RAISED } else { TILE }, Stroke::new(1.0_f32, tone.map_or(LINE, |c| fade(c, 0.8))), StrokeKind::Inside);
    if let Some(c) = tone {
        p.rect_filled(r.shrink(1.0), 4.0, fade(c, 0.08));
    }
    p.galley(r.min + vec2(14.0, 9.0), g, INK);
    let at = Rect::from_min_max(pos2(r.left() + 14.0, r.bottom() - 32.0), r.max - vec2(8.0, 6.0));
    let mut side = ui.new_child(UiBuilder::new().max_rect(at).layout(Layout::left_to_right(Align::Center)).id_salt(&key));
    side.spacing_mut().item_spacing.x = 8.0;
    let mut switch = |label: &str, good: bool| {
        let (own, other) = if good { (&mut m.yes, &mut m.no) } else { (&mut m.no, &mut m.yes) };
        if mark(&mut side, label, own.contains_key(&key), good).on_hover_text(&t.t).clicked() && own.remove(&key).is_none() {
            own.insert(key.clone(), 1);
            other.remove(&key);
        }
    };
    switch(tr("İstemem", "Avoid"), false);
    switch(tr("İsterim", "Want"), true);
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::Value;
    use std::collections::BTreeMap;

    /// What the first version of this page produced for the same choices.
    fn expected() -> Value {
        serde_json::from_str(include_str!("../../data/deneme.json")).unwrap()
    }

    #[test]
    fn same_text_as_before() {
        for r in expected()["regex"].as_array().unwrap() {
            let kind = r[0].as_str().unwrap().to_string();
            let set = |v: &Value| v.as_array().unwrap().iter().map(|i| (format!("{kind}:{}", mods(&kind)[i.as_u64().unwrap() as usize].r), 1)).collect();
            let n = r[3].as_object().unwrap().iter().map(|(k, v)| (format!("{kind}:{k}"), v.as_f64().unwrap())).collect();
            let m = Marks { no: set(&r[1]), yes: set(&r[2]), n, all: r[4].as_bool().unwrap(), kind };
            assert_eq!(search_text(&m), r[5].as_str().unwrap());
        }
    }

    #[test]
    fn same_numbers_as_before() {
        for r in expected()["atleast"].as_array().unwrap() {
            assert_eq!(at_least(r[0].as_f64().unwrap()), r[1].as_str().unwrap(), "{}", r[0]);
        }
    }

    #[test]
    fn presets_know_their_mods_and_fit() {
        for (kind, _) in KINDS {
            for p in presets(kind) {
                let known = |k: &&str| mods(kind).iter().any(|t| t.r == **k);
                assert!(p.no.iter().chain(p.yes).all(known), "{}", p.name.0);
                assert!(p.n.iter().all(|(k, _)| numbers(kind).iter().any(|n| n.0 == *k)), "{}", p.name.0);
                let mut m = Marks { kind: kind.into(), no: BTreeMap::new(), yes: BTreeMap::new(), n: BTreeMap::new(), all: false };
                p.press(&mut m);
                assert!(p.on(&m) && (1..=LONGEST).contains(&search_text(&m).len()));
                p.press(&mut m);
                assert!(m.no.is_empty() && m.yes.is_empty() && m.n.is_empty());
            }
        }
    }

    #[test]
    fn one_of_each_ready_choice_is_wanted() {
        let mut m = Marks { kind: "tablet".into(), no: BTreeMap::new(), yes: BTreeMap::new(), n: BTreeMap::new(), all: false };
        let press = |m: &mut Marks, name: &str| presets("tablet").iter().find(|p| p.name.1 == name).unwrap().press(m);
        press(&mut m, "Expedition");
        assert_eq!(search_text(&m), "\"of ex|ter m|nal b|aal r|tain an\"");
        press(&mut m, "Rarity and packs");
        assert_eq!(search_text(&m), "\"ems f|ize i|ed ma|r of ra|d monster r\" \"of ex|ter m|nal b|aal r|tain an\"");
        // Those chosen by hand are a group of their own.
        m.yes.insert("tablet:sed g".into(), 1);
        m.yes.insert("tablet:nce g".into(), 1);
        assert!(search_text(&m).ends_with(" \"sed g|nce g\""));
        // Any two fit into the game's box.
        let all = presets("tablet");
        for (n, a) in all.iter().enumerate() {
            for b in &all[n + 1..] {
                let mut m = Marks { yes: BTreeMap::new(), ..m.clone() };
                a.press(&mut m);
                b.press(&mut m);
                let made = search_text(&m);
                assert!(made.chars().count() <= LONGEST && made.matches('"').count() == 4, "{made}");
            }
        }
    }

    #[test]
    fn marks_of_other_kinds_stay_out() {
        let no = BTreeMap::from([("waystone:tra f".to_string(), 1), ("tablet:ems f".into(), 1), ("waystone:yok".into(), 1)]);
        let m = Marks { kind: "waystone".into(), no, yes: BTreeMap::new(), n: BTreeMap::from([("esya:life".into(), 80.0)]), all: false };
        assert_eq!(search_text(&m), "\"!tra f\"");
    }
}
