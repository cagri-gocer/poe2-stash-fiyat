//! Eşya ara: trade sitesinde kendi araman, kayıtlı aramalar ve nöbet.

use super::check::{centre, choices, graded, item_card, old, together, SALE};
use super::kit::*;
use super::{ago, art, Ui, View};
use crate::actions;
use crate::lang::t;
use crate::search::{self, Ask, Found, Group, Hit, Line, Link, Saved, Search, StatText, Watch};
use egui::epaint::PathShape;
use egui::*;
use std::sync::Arc;

#[derive(Default)]
pub struct Page {
    form: Search,
    /// What stands in the big box.
    words: String,
    /// What is being typed into the box that adds modifiers, by group.
    adding: Vec<String>,
    /// Every filter is shown, not just the usual ones.
    more: bool,
    stats: Arc<Vec<StatText>>,
    leagues: Vec<String>,
    /// Number of the search brought in last.
    brought: u64,
    paste: String,
    paste_error: bool,
    name: String,
    folder: String,
    new_folder: String,
    /// The saved search whose buttons are shown.
    open: Option<u64>,
    /// What a second press will really delete: a search by its number, a folder by its name.
    sure: Option<String>,
}

type Names = [(&'static str, &'static str, &'static str)];

const RARITIES: &Names = &[("", "Her nadirlik", "Any rarity"), ("normal", "Normal", "Normal"), ("magic", "Magic", "Magic"), ("rare", "Rare", "Rare"), ("unique", "Unique", "Unique"), ("nonunique", "Unique olmayan", "Not unique")];
const EITHER: &Names = &[("", "Fark etmez", "Either"), ("true", "Evet", "Yes"), ("false", "Hayır", "No")];
const LISTED: &Names = &[("", "Ne zaman olursa", "Any time"), ("1hour", "Son 1 saat", "Last hour"), ("12hours", "Son 12 saat", "Last 12 hours"), ("1day", "Son 1 gün", "Last day"), ("3days", "Son 3 gün", "Last 3 days"), ("1week", "Son 1 hafta", "Last week")];
const CURRENCIES: &Names = &[
    ("", "exalted karşılığı", "worth in exalted"),
    ("exalted", "Exalted Orb", "Exalted Orb"),
    ("divine", "Divine Orb", "Divine Orb"),
    ("chaos", "Chaos Orb", "Chaos Orb"),
    ("exalted_divine", "Exalted ya da Divine", "Exalted or Divine"),
    ("annul", "Orb of Annulment", "Orb of Annulment"),
    ("vaal", "Vaal Orb", "Vaal Orb"),
    ("regal", "Regal Orb", "Regal Orb"),
];
const KINDS: &Names = &[("and", "Hepsi olsun", "All of these"), ("count", "En az şu kadarı", "At least some"), ("not", "Hiçbiri olmasın", "None of these")];
/// Yes-or-no filters of the site; only the first is always shown.
const FLAGS: &Names = &[
    ("misc_filters/corrupted", "Corrupted", "Corrupted"),
    ("misc_filters/mirrored", "Mirrored", "Mirrored"),
    ("misc_filters/identified", "Identified", "Identified"),
    ("misc_filters/fractured_item", "Fractured", "Fractured"),
    ("misc_filters/desecrated", "Desecrated", "Desecrated"),
    ("misc_filters/sanctified", "Sanctified", "Sanctified"),
    ("misc_filters/crafted", "Crafted", "Crafted"),
];

fn violet() -> Color32 {
    art::accent(View::Search)
}

impl Page {
    /// Takes a search over into the form.
    fn load(&mut self, s: Search) {
        self.words = [&s.name, &s.base, &s.term].into_iter().find(|w| !w.is_empty()).cloned().unwrap_or_default();
        self.adding.clear();
        self.name.clear();
        self.form = s;
    }

    /// Reads mod and league names once they are there.
    fn read(&mut self, u: &crate::app::App) {
        let json = |f: &str| std::fs::read(u.cfg.cache(f)).ok().and_then(|b| serde_json::from_slice::<serde_json::Value>(&b).ok()).unwrap_or_default();
        if self.stats.is_empty() {
            self.stats = Arc::new(search::stat_texts(&json("modlar.json")));
        }
        if self.leagues.is_empty() {
            let v = json("ligler.json");
            let here = v["result"].as_array().into_iter().flatten().filter(|l| l["realm"].as_str().is_none_or(|r| r == "poe2"));
            self.leagues = here.filter_map(|l| Some(l["id"].as_str()?.to_string())).collect();
        }
    }
}

pub fn show(u: &mut Ui, ui: &mut egui::Ui) {
    let mut p = std::mem::take(&mut u.search);
    p.read(&u.app);
    if let Some((n, s)) = u.d.desk.brought.clone().filter(|b| b.0 != p.brought) {
        p.brought = n;
        p.load((*s).clone());
        run(u, &p.form);
    }
    let found = u.d.desk.found.clone();
    columns(ui, &[2.35, 1.0], 860.0, |ui, i| {
        ui.spacing_mut().item_spacing.y = 14.0;
        if i == 0 {
            edged(ui, violet(), |ui| form(u, ui, &mut p));
            results(u, ui, &mut p, found.as_deref());
        } else {
            section(ui, |ui| bring(u, ui, &mut p));
            section(ui, |ui| book(u, ui, &mut p));
            past(u, ui, &mut p);
        }
    });
    u.search = p;
}

/// Turkish and English name, kind of item, and modifiers with their least value.
type Starter = (&'static str, &'static str, &'static str, &'static [(&'static str, f64)]);
const STARTERS: [Starter; 4] = [
    ("Hızlı bot", "Fast boots", "armour.boots", &[("pseudo.pseudo_increased_movement_speed", 30.0), ("pseudo.pseudo_total_elemental_resistance", 60.0)]),
    ("Can ve direnç yüzüğü", "Life and resistance ring", "accessory.ring", &[("pseudo.pseudo_total_life", 60.0), ("pseudo.pseudo_total_elemental_resistance", 60.0)]),
    ("Spirit kolyesi", "Spirit amulet", "accessory.amulet", &[("explicit.stat_3981240776", 40.0)]),
    ("Rarity yüzüğü", "Rarity ring", "accessory.ring", &[("explicit.stat_3917489142", 20.0)]),
];

/// Before the first search: ready-made ones that fill the form above.
fn starters(ui: &mut egui::Ui, p: &mut Page) {
    h2(ui, t("Nereden başlasam?", "Where to begin?"));
    muted(ui, t("Birini seç, form dolsun; sayıları değiştirip ara. İlanlar burada belirir.", "Choose one to fill the form, change the numbers, then search. The listings appear here."));
    ui.add_space(4.0);
    chips(ui, |ui| {
        for (tr, en, kind, mods) in STARTERS {
            if btn(ui, t(tr, en)).clicked() {
                let mut s = p.form.anew();
                s.options.insert("type_filters/category".into(), kind.into());
                let known = |id: &str| p.stats.iter().find(|s| s.id == id);
                s.groups[0].lines = mods.iter().filter_map(|(id, min)| known(id).map(|m| Line { id: m.id.clone(), text: m.text.clone(), range: [Some(*min), None], ..Line::default() })).collect();
                p.load(s);
            }
        }
    });
}

/// How the form calls a pair of numbers.
fn wrong_name(s: &Search, key: &str) -> String {
    if key == "price" {
        return t("Fiyat", "Price").into();
    }
    let number = search::NUMBERS.iter().find(|n| n.0 == key).map(|n| t(n.1, n.2).to_string());
    number.or_else(|| s.groups.iter().flat_map(|g| &g.lines).find(|l| l.id == key).map(|l| l.text.clone())).unwrap_or_else(|| key.into())
}

fn run(u: &mut Ui, s: &Search) {
    if s.problem().is_some() {
        return;
    }
    if s.is_empty() {
        let why = t("Önce ne aradığını yaz ya da bir tür seç", "First type what you look for or choose a kind");
        u.run(Err(why.into()));
        return;
    }
    u.app.ask(Ask::Run(s.clone()));
    u.run(Ok(()));
}

// ---- the form ----

/// The orb: holds the number found, and stirs while the site is asked.
fn orb(ui: &mut egui::Ui, u: &Ui, r: f32) {
    let (at, resp) = ui.allocate_exact_size(Vec2::splat(r * 2.0 + 12.0), Sense::hover());
    let (o, p, c) = (at.center(), ui.painter(), violet());
    let busy = u.d.desk.busy;
    let time = if busy && !crate::window::calm() { ui.input(|i| i.time) as f32 } else { 0.0 };
    halo(p, o, r * 0.9, r * 1.35, fade(c, if busy { 0.45 } else { 0.25 }));
    p.circle(o, r, DEEP, Stroke::new(1.5_f32, fade(c, 0.8)));
    halo(p, o + vec2(0.0, r * 0.25), 0.0, r * 0.95, fade(c, 0.35));
    // Mist inside: three slow curls.
    for k in 0..3 {
        let turn = k as f32 * 2.1 + time * 1.4;
        let curl = (0..=22).map(|i| {
            let f = i as f32 / 22.0;
            o + Vec2::angled(turn + f * 2.6) * r * (0.92 - f * 0.55)
        });
        p.add(PathShape::line(curl.collect(), Stroke::new(1.3_f32, fade(c, 0.35))));
    }
    p.circle_filled(o + vec2(-r * 0.36, -r * 0.42), r * 0.11, fade(INK, 0.55));
    let text = match &u.d.desk.found {
        _ if busy => "…".into(),
        Some(f) if f.total >= 10_000 => "10k+".into(),
        Some(f) => whole(f.total as f64),
        None => "?".into(),
    };
    p.text(o, Align2::CENTER_CENTER, &text, display(if text.len() > 4 { r * 0.5 } else { r * 0.68 }), INK);
    tip(resp, &[t("Son aramada bulunan ilan sayısı", "Listings found by the last search").into()]);
    if busy {
        ui.ctx().request_repaint_after(std::time::Duration::from_millis(60));
    }
}

fn form(u: &mut Ui, ui: &mut egui::Ui, p: &mut Page) {
    ui.spacing_mut().item_spacing.y = 12.0;
    ui.horizontal(|ui| {
        let big = ui.available_width() > 460.0;
        orb(ui, u, if big { 40.0 } else { 27.0 });
        ui.vertical(|ui| {
            ui.add_space(if big { 6.0 } else { 0.0 });
            what(u, ui, p);
            ui.add_space(8.0);
            row(ui, |ui| {
                let kinds: Vec<(String, &str)> = choices(&search::CATEGORIES);
                pick(ui, "tur", &kinds, &mut p.form, "type_filters/category");
                pick(ui, "nadirlik", &choices(RARITIES), &mut p.form, "type_filters/rarity");
            });
        });
    });
    numbers(ui, p);
    groups(ui, p);
    ui.separator();
    row(ui, |ui| {
        together(ui, "fiyat", |ui| {
            say(ui, t("Fiyat", "Price"));
            number(ui, "enaz", &mut p.form.price[0], 58.0);
            muted(ui, "–");
            number(ui, "encok", &mut p.form.price[1], 58.0);
            combo(ui, "birim", &choices(CURRENCIES), &mut p.form.currency);
        });
        together(ui, "satis", |ui| {
            say(ui, t("Satış", "Sale"));
            combo(ui, "satis", &choices(&SALE), &mut p.form.status);
        });
        together(ui, "zaman", |ui| {
            say(ui, t("İlan", "Listed"));
            pick(ui, "zaman", &choices(LISTED), &mut p.form, "trade_filters/indexed");
        });
        together(ui, "lig", |ui| {
            say(ui, t("Lig", "League"));
            let now = tf!("Şimdiki: {}", "Current: {}", u.d.league);
            let mut all = vec![(String::new(), now.as_str())];
            all.extend(p.leagues.iter().map(|l| (l.clone(), l.as_str())));
            if !all.iter().any(|l| l.0 == p.form.league) {
                all.push((p.form.league.clone(), "?"));
            }
            combo(ui, "lig", &all, &mut p.form.league);
        });
    });
    let wrong = p.form.problem().map(|key| wrong_name(&p.form, key));
    if let Some(what) = &wrong {
        text(ui, tf!("En az değer en çoktan büyük: {what}", "The least is more than the most: {what}"), 13.0, BAD);
    }
    row(ui, |ui| {
        let label = if u.d.desk.busy { t("Aranıyor…", "Searching…") } else { t("Trade sitesinde ara", "Search the trade site") };
        if ui.add_enabled_ui(!u.d.desk.busy && wrong.is_none(), |ui| main_btn(ui, label)).inner.clicked() {
            run(u, &p.form);
        }
        if btn(ui, t("Temizle", "Clear")).clicked() {
            p.load(Search::default());
        }
        if !p.form.is_empty() {
            let code = p.form.code();
            copy_btn(ui, t("Paylaşım kodu", "Share code"), &code, false).on_hover_text(t("Arkadaşın bunu sağdaki kutuya yapıştırır", "Your friend pastes it into the box on this page"));
        }
    });
    let note = u.d.activity.clone().filter(|_| u.d.desk.busy);
    if let Some(e) = &u.d.desk.error {
        text(ui, tf!("Olmadı: {e}", "That did not work: {e}"), BODY, BAD);
    } else if let Some(n) = note {
        muted(ui, n);
    }
}

fn pick(ui: &mut egui::Ui, id: &str, list: &[(String, &str)], s: &mut Search, key: &str) -> bool {
    let mut v = s.option(key).to_string();
    let mut list = list.to_vec();
    let own = v.clone(); // an imported value the page has no name for
    if !list.iter().any(|l| l.0 == v) {
        list.push((v.clone(), &own));
    }
    let changed = combo(ui, id, &list, &mut v);
    if changed {
        s.set_option(key, &v);
    }
    changed
}

/// Something the big box can stand for.
struct Known {
    name: String,
    /// Base of a unique; for a base type its class.
    about: String,
    unique: bool,
}

fn known(u: &Ui, typed: &str) -> Vec<Known> {
    let low = typed.trim().to_lowercase();
    if low.len() < 2 {
        return vec![];
    }
    let mut out: Vec<Known> = vec![];
    for e in u.market.iter().flat_map(|m| &m.entries) {
        if let Some(b) = e.base.as_ref().filter(|_| e.name.to_lowercase().contains(&low)) {
            let name = e.name.strip_suffix(" (corrupted)").unwrap_or(&e.name);
            if !out.iter().any(|k| k.name == name) {
                out.push(Known { name: name.into(), about: b.clone(), unique: true });
            }
        }
    }
    out.extend(crate::data::base_names().filter(|b| b.0.to_lowercase().contains(&low)).map(|(n, c)| Known { name: n.into(), about: crate::data::class_name(c).unwrap_or(c).into(), unique: false }));
    out.sort_by_key(|k| (!k.name.to_lowercase().starts_with(&low), k.name.len(), k.name.clone()));
    out.truncate(8);
    out
}

/// The site's kind for a base type, as the list of kinds names it; empty if it names none.
fn kind_of(base: &str) -> &'static str {
    let kind = crate::data::base(base).and_then(|b| crate::data::trade_category(b.class)).unwrap_or("");
    match kind {
        "armour.towershield" | "armour.targe" | "armour.crestshield" => "armour.shield",
        k if search::category_name(k).is_some() => k,
        _ => "",
    }
}

/// The big box: a unique, a base type, or free words.
fn what(u: &Ui, ui: &mut egui::Ui, p: &mut Page) {
    let r = field(ui, &mut p.words, t("Unique, taban ya da herhangi bir kelime", "A unique, a base type or any words"), 0.0);
    let f = &mut p.form;
    if r.changed() {
        (f.name, f.base, f.term) = (String::new(), String::new(), p.words.trim().into());
    }
    let settled = p.words.trim().is_empty() || f.term.is_empty();
    if !settled && (r.has_focus() || r.lost_focus() || ui.ctx().memory(|m| m.focused().is_none())) {
        let list = known(u, &p.words);
        let mut chosen = (r.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) && !list.is_empty()).then_some(0);
        for (i, k) in list.iter().enumerate() {
            let c = if k.unique { rarity(crate::item::Rarity::Unique) } else { INK };
            if offer(ui, ("oneri", i), &k.name, &k.about, c, i == 0) {
                chosen = Some(i);
            }
        }
        if let Some(k) = chosen.map(|i| &list[i]) {
            f.term.clear();
            p.words = k.name.clone();
            (f.name, f.base) = if k.unique { (k.name.clone(), k.about.clone()) } else { (String::new(), k.name.clone()) };
            // A kind chosen for something else would find nothing.
            f.set_option("type_filters/category", kind_of(&f.base));
        }
    }
    if !f.name.is_empty() && !f.base.is_empty() {
        muted(ui, tf!("Unique, tabanı {}", "Unique on {}", f.base));
    } else if !f.term.is_empty() {
        muted(ui, t("Bu kelimeler eşyanın adında aranır", "These words are looked for in item names"));
    }
}

/// One line that can be picked while typing. `true` if it was.
fn offer(ui: &mut egui::Ui, id: impl std::hash::Hash, left: &str, right: &str, c: Color32, first: bool) -> bool {
    let w = ui.available_width();
    let side = ui.painter().layout_no_wrap(right.into(), body(SMALL), INK2);
    let g = ui.painter().layout(left.into(), body(BODY), c, (w - side.size().x - 34.0).max(80.0));
    let (r, _) = ui.allocate_exact_size(vec2(w, g.size().y + 8.0), Sense::hover());
    let resp = ui.interact(r, ui.id().with(id), Sense::click());
    name(ui, &resp, left);
    let fill = if resp.hovered() { RAISED } else { TILE };
    ui.painter().rect_filled(r, 2.0, fill);
    if first || resp.hovered() {
        ui.painter().rect_filled(Rect::from_min_size(r.min, vec2(2.0, r.height())), 0.0, violet());
    }
    ui.painter().galley(r.min + vec2(10.0, 4.0), g, c);
    ui.painter().galley(pos2(r.right() - 10.0 - side.size().x, r.center().y - side.size().y / 2.0), side, INK2);
    focus_ring(ui, &resp, r, 2.0);
    // Pressed counts too: letting go of the text field moves the lines.
    hand(resp).clicked()
}

fn numbers(ui: &mut egui::Ui, p: &mut Page) {
    let category = p.form.option("type_filters/category").to_string();
    let usual = ["type_filters/ilvl", "type_filters/quality", "equipment_filters/rune_sockets"];
    row(ui, |ui| {
        ui.spacing_mut().item_spacing = vec2(18.0, 8.0);
        for (key, tr, en, kind) in search::NUMBERS {
            let set = p.form.ranges.contains_key(key);
            if !(set || search::suits(kind, &category) && (p.more || usual.contains(&key))) {
                continue;
            }
            together(ui, key, |ui| {
                say(ui, t(tr, en));
                let mut r = p.form.ranges.get(key).copied().unwrap_or_default();
                let a = number(ui, (key, 0), &mut r[0], 52.0);
                muted(ui, "–");
                let b = number(ui, (key, 1), &mut r[1], 52.0);
                if a.changed() || b.changed() {
                    p.form.ranges.insert(key.into(), r);
                }
                // Gone only when nobody is typing in it, or the box would vanish under the cursor.
                if r == [None; 2] && !a.has_focus() && !b.has_focus() {
                    p.form.ranges.remove(key);
                }
            });
        }
        for (i, (key, tr, en)) in FLAGS.iter().enumerate() {
            if i == 0 || p.more || p.form.options.contains_key(*key) {
                together(ui, key, |ui| {
                    say(ui, t(tr, en));
                    pick(ui, key, &choices(EITHER), &mut p.form, key);
                });
            }
        }
        if link(ui, if p.more { t("Daha az filtre", "Fewer filters") } else { t("Daha çok filtre", "More filters") }).clicked() {
            p.more = !p.more;
        }
    });
    // Filters from the site the page has no box for are named, so nothing works in secret.
    let named = |k: &str| k.starts_with("trade_filters/") || k.starts_with("type_filters/") || FLAGS.iter().any(|f| f.0 == k) || search::NUMBERS.iter().any(|n| n.0 == k);
    let f = &p.form;
    let other: Vec<String> = f.ranges.keys().chain(f.options.keys()).filter(|k| !named(k)).cloned().collect();
    if !other.is_empty() {
        row(ui, |ui| {
            muted(ui, tf!("Siteden gelen başka filtreler: {}", "Other filters from the site: {}", other.join(", ")));
            if link(ui, t("Kaldır", "Remove")).clicked() {
                p.form.ranges.retain(|k, _| !other.contains(k));
                p.form.options.retain(|k, _| !other.contains(k));
            }
        });
    }
}

/// How the site calls the kind of a modifier, short.
fn kind_name(id: &str) -> &str {
    match search::stat_kind(id) {
        "pseudo" => t("toplam", "total"),
        "rune" => "augment",
        k => k,
    }
}

fn groups(ui: &mut egui::Ui, p: &mut Page) {
    p.adding.resize(p.form.groups.len(), String::new());
    let category = p.form.option("type_filters/category").to_string();
    let mut gone = None;
    let many = p.form.groups.len() > 1;
    for (n, g) in p.form.groups.iter_mut().enumerate() {
        let tone = if g.kind == "not" { BAD } else { violet() };
        let (room, back, edge) = if many { (Margin::symmetric(14, 11), TILE, Some(fade(tone, 0.5))) } else { (Margin::ZERO, Color32::TRANSPARENT, None) };
        plaque(ui, room, back, edge, |ui| {
            ui.set_width(ui.available_width());
            ui.spacing_mut().item_spacing.y = 7.0;
            row(ui, |ui| {
                let mut kinds = choices(KINDS);
                let own = g.kind.clone();
                if !kinds.iter().any(|k| k.0 == own) {
                    kinds.push((own.clone(), &own));
                }
                combo(ui, ("grup", n), &kinds, &mut g.kind);
                if g.kind != "and" && g.kind != "not" {
                    // As many as the site would be asked for when nothing is typed.
                    let on = g.lines.iter().filter(|l| !l.off).count();
                    number(ui, ("grupen", n), &mut g.range[0], 46.0);
                    if g.kind == "count" {
                        muted(ui, tf!("tanesi ({on} moddan; boşsa yarısı)", "of {on} modifiers (empty: half of them)"));
                    }
                }
                if many && link(ui, t("Grubu sil", "Remove group")).clicked() {
                    gone = Some(n);
                }
            });
            let mut drop = None;
            for (i, l) in g.lines.iter_mut().enumerate() {
                stat_line(ui, (n, i), l, &mut drop, i);
            }
            if let Some(i) = drop {
                g.lines.remove(i);
            }
            add_stat(ui, n, &mut p.adding[n], &p.stats, g, &category);
        });
    }
    if let Some(n) = gone {
        p.form.groups.remove(n);
        p.adding.remove(n);
    }
    if p.form.groups.len() < 8 && p.form.groups.iter().any(|g| !g.lines.is_empty()) {
        chips(ui, |ui| {
            for (kind, label) in [("and", t("+ Hepsi olsun grubu", "+ All group")), ("count", t("+ En az grubu", "+ At least group")), ("not", t("+ Olmasın grubu", "+ None group"))] {
                if link(ui, label).clicked() {
                    p.form.groups.push(Group { kind: kind.into(), ..Group::default() });
                }
            }
        });
    }
}

fn stat_line(ui: &mut egui::Ui, id: (usize, usize), l: &mut Line, drop: &mut Option<usize>, i: usize) {
    let boxes = 176.0;
    let wide = ui.available_width() > 430.0;
    let words = |ui: &mut egui::Ui, l: &mut Line, w: f32| {
        let mut on = !l.off;
        let mut job = text::LayoutJob::default();
        job.wrap.max_width = w - 30.0;
        job.append(&l.text, 0.0, TextFormat::simple(body(BODY), if on { MODS } else { INK2 }));
        job.append(kind_name(&l.id), 8.0, TextFormat::simple(body(SMALL), INK2));
        check_job(ui, &mut on, &l.text, job);
        l.off = !on;
    };
    let mut values = |ui: &mut egui::Ui, l: &mut Line| {
        number(ui, (id, 0), &mut l.range[0], 58.0);
        muted(ui, "–");
        number(ui, (id, 1), &mut l.range[1], 58.0);
        if link(ui, "×").on_hover_text(t("Bu modu kaldır", "Remove this modifier")).clicked() {
            *drop = Some(i);
        }
    };
    if wide {
        ui.horizontal(|ui| {
            let w = ui.available_width() - boxes;
            ui.allocate_ui_with_layout(vec2(w, 0.0), Layout::top_down(Align::Min), |ui| {
                ui.set_width(w);
                words(ui, l, w);
            });
            ui.spacing_mut().item_spacing.x = 6.0;
            values(ui, l);
        });
    } else {
        let w = ui.available_width();
        words(ui, l, w);
        ui.horizontal(|ui| {
            ui.add_space(26.0);
            ui.spacing_mut().item_spacing.x = 6.0;
            values(ui, l);
        });
    }
}

fn add_stat(ui: &mut egui::Ui, n: usize, typed: &mut String, all: &[StatText], g: &mut Group, category: &str) {
    if all.is_empty() {
        muted(ui, t("Mod listesi yükleniyor…", "Loading the list of modifiers…"));
        return;
    }
    let r = ui.push_id(("ekle", n), |ui| field(ui, typed, t("Mod ekle: \"can\", \"ateş direnci\", \"fire resist\"…", "Add a modifier: \"maximum life\", \"fire resist\"…"), 0.0)).inner;
    if typed.trim().len() < 2 {
        return;
    }
    let list = search::find_stats_for(all, typed, 9, category);
    if list.is_empty() {
        muted(ui, t("Böyle bir mod yok. Oyundaki İngilizce adıyla yaz.", "No such modifier"));
        return;
    }
    let mut chosen = (r.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter))).then_some(0);
    for (i, s) in list.iter().enumerate() {
        if offer(ui, ("mod", n, i), &s.text, kind_name(&s.id), MODS, i == 0) {
            chosen = Some(i);
        }
    }
    if let Some(s) = chosen.map(|i| list[i]) {
        if !g.lines.iter().any(|l| l.id == s.id) && g.lines.len() < 40 {
            g.lines.push(Line { id: s.id.clone(), text: s.text.clone(), ..Line::default() });
        }
        typed.clear();
        r.request_focus();
    }
}

// ---- results ----

fn results(u: &mut Ui, ui: &mut egui::Ui, p: &mut Page, found: Option<&Found>) {
    let Some(f) = found else {
        section(ui, |ui| starters(ui, p));
        return;
    };
    between(ui, 620.0, |ui, i| {
        if i == 0 {
            let n = if f.total >= 10_000 { t("10.000+", "10,000+").into() } else { whole(f.total as f64) };
            h2(ui, tf!("{n} ilan: {}", "{n} listings: {}", f.search.title()));
        } else {
            if link(ui, t("Trade sitesinde aç", "Open on the trade site")).clicked() {
                let r = actions::open_site(&f.link());
                u.run(r);
            }
            muted(ui, format!("{} · {}", f.league, old(Some(ago(f.at)))));
        }
    });
    if f.hits.is_empty() {
        section(ui, |ui| centre(ui, t("Buna uyan ilan yok. Bir filtreyi gevşet.", "Nothing matches. Loosen a filter.").into(), INK2));
        return;
    }
    let two = ui.available_width() > 560.0;
    let n = if two { 2 } else { 1 };
    columns(ui, &[1.0, 1.0][..n], 0.0, |ui, c| {
        ui.spacing_mut().item_spacing.y = 14.0;
        for h in f.hits.iter().skip(c).step_by(n) {
            ui.push_id(&h.id, |ui| card(u, ui, h, &f.link()));
        }
    });
    if f.taken < f.ids.len() {
        ui.vertical_centered(|ui| {
            let left = f.ids.len() - f.taken;
            if ui.add_enabled_ui(!u.d.desk.busy, |ui| btn(ui, &tf!("Sonraki {} ilan", "Next {} listings", left.min(10)))).inner.clicked() {
                u.app.ask(Ask::More);
                u.run(Ok(()));
            }
        });
    }
}

fn card(u: &mut Ui, ui: &mut egui::Ui, h: &Hit, page: &str) {
    ui.spacing_mut().item_spacing.y = 7.0;
    let (i, l) = (&h.item, &h.sale);
    need_letters(ui.ctx(), &l.seller);
    let mut line = vec![];
    if l.ilvl > 0 {
        line.push(tf!("eşya seviyesi {}", "item level {}", l.ilvl));
    }
    if i.stack > 1 {
        line.push(tf!("{} adet", "{} pieces", whole(i.stack as f64)));
    }
    if l.corrupted {
        line.push("corrupted".into());
    }
    item_card(ui, &i.icon, i.label(), &i.base, i.rarity, &line.join(" · "), |ui| {
        let main = ["Damage", "Armour", "Evasion", "Energy Shield", "per Second", "Quality", "Spirit"];
        for (k, v) in l.props.iter().filter(|(k, _)| main.iter().any(|m| k.contains(m))) {
            mixed(ui, &[(&format!("{k}: "), 13.0, INK2), (v, 13.0, INK)]);
        }
        graded(ui, &i.mods);
        ui.add_space(4.0);
        super::check::shine(ui);
        ui.label(RichText::new(format!("{} {}", num(l.amount), l.currency)).font(display(24.0)).color(MOLTEN));
        if l.divine.is_some() && !matches!(l.currency.as_str(), "divine" | "exalted") {
            muted(ui, price(l.divine, &u.d));
        }
    });
    row(ui, |ui| {
        match (l.instant, l.online) {
            (true, _) => badge(ui, t("anında", "instant"), true),
            (_, true) => text(ui, t("çevrimiçi", "online"), SMALL, GOOD),
            _ => muted(ui, t("çevrimdışı", "offline")),
        };
        muted(ui, format!("{} · {}", l.seller, old(l.age)));
        if l.instant {
            let how = t("Orada \"Travel to Hideout\" düğmesiyle hemen alırsın", "Buy it there at once with \"Travel to Hideout\"");
            if link(ui, t("Sitede aç", "Open on site")).on_hover_text(how).clicked() {
                let r = actions::open_site(page);
                u.run(r);
            }
        } else if !l.whisper.is_empty() {
            if btn(ui, t("Mesaj at", "Whisper")).on_hover_text(&l.whisper).clicked() {
                u.chat(&l.whisper);
            }
            copy_btn(ui, t("Mesajı kopyala", "Copy whisper"), &l.whisper, false);
        }
    });
    ui.add_space(8.0);
}

// ---- searches kept ----

fn bring(u: &mut Ui, ui: &mut egui::Ui, p: &mut Page) {
    h2(ui, t("Bağlantı ya da kod getir", "Bring a link or code"));
    let r = field(ui, &mut p.paste, t("Trade adresi ya da SF1-… kodu", "Trade site address or SF1-… code"), 0.0);
    if r.changed() {
        p.paste_error = false;
    }
    if p.paste.trim().is_empty() {
        return;
    }
    if btn(ui, t("Getir", "Bring")).clicked() || r.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) {
        let names = p.stats.clone();
        let named = move |id: &str| names.iter().find(|s| s.id == id).map(|s| s.text.clone());
        let whole = Search::from_code(&p.paste);
        match (whole, search::link(&p.paste)) {
            (Some(s), _) => p.load(s),
            (_, Some(Link::Id(league, id))) => {
                u.app.ask(Ask::Bring(league, id));
                u.run(Ok(()));
            }
            (_, Some(Link::Query(league, q))) => match Search::from_query(&q, named) {
                Some(mut s) => {
                    s.league = if league == u.d.league { String::new() } else { league };
                    p.load(s);
                }
                None => p.paste_error = true,
            },
            _ => p.paste_error = true,
        }
        if !p.paste_error {
            p.paste.clear();
        }
    }
    if p.paste_error {
        text(ui, t("Bunu okuyamadım. Adresin ya da kodun tamamını yapıştır.", "I cannot read this. Paste the whole address or code."), BODY, BAD);
    }
}

fn book(u: &mut Ui, ui: &mut egui::Ui, p: &mut Page) {
    let b = u.d.desk.book.clone();
    ui.spacing_mut().item_spacing.y = 9.0;
    h2(ui, t("Kayıtlı aramalar", "Saved searches"));
    let folders: Vec<(String, &str)> = std::iter::once((String::new(), t("Klasörsüz", "No folder"))).chain(b.folders.iter().map(|f| (f.clone(), f.as_str()))).collect();
    if !p.form.is_empty() {
        let hint = p.form.title();
        field(ui, &mut p.name, &hint, 0.0);
        row(ui, |ui| {
            if !folders.iter().any(|f| f.0 == p.folder) {
                p.folder.clear();
            }
            if folders.len() > 1 {
                combo(ui, "klasor", &folders, &mut p.folder);
            }
            if btn(ui, t("Bu aramayı kaydet", "Save this search")).clicked() {
                let name = if p.name.trim().is_empty() { hint.clone() } else { p.name.clone() };
                let id = u.app.book(|b| b.add(&name, &p.folder, p.form.clone()));
                p.name.clear();
                p.open = Some(id);
                u.run(Ok(()));
            }
        });
    }
    if b.saved.is_empty() {
        muted(ui, t("Bir aramayı kaydedersen buradan tek tıkla tekrarlar, yeni ilan için nöbet tutturursun.", "Save a search to repeat it with one click or to be told about new listings."));
    }
    for (folder, label) in &folders {
        let own: Vec<&Saved> = b.saved.iter().filter(|s| s.folder == *folder).collect();
        if own.is_empty() && folder.is_empty() {
            continue;
        }
        if !b.folders.is_empty() {
            ui.push_id(("klasor", folder), |ui| folder_head(u, ui, p, folder, label));
        }
        for s in own {
            ui.push_id(("kayit", s.id), |ui| saved(u, ui, p, s, &folders, b.watched()));
        }
    }
    row(ui, |ui| {
        let r = field(ui, &mut p.new_folder, t("Yeni klasör", "New folder"), 150.0);
        let enter = r.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
        if !p.new_folder.trim().is_empty() && (btn(ui, t("Ekle", "Add")).clicked() || enter) {
            u.app.book(|b| b.add_folder(&p.new_folder));
            p.new_folder.clear();
            u.run(Ok(()));
        }
    });
    muted(ui, t("Nöbet: siteye birkaç dakikada bir sorar. Anlık canlı arama site girişi (çerez) istediği için yok; çerezini hiçbir zaman istemem.", "Watching asks the site every few minutes. There is no instant live search: it needs your site login cookie, which this app never asks for."));
}

fn folder_head(u: &mut Ui, ui: &mut egui::Ui, p: &mut Page, folder: &str, label: &str) {
    ui.add_space(4.0);
    let id = ui.id().with("ad");
    let editing: Option<String> = ui.data(|d| d.get_temp(id));
    if let Some(mut s) = editing {
        let r = field(ui, &mut s, folder, 0.0);
        if r.lost_focus() {
            u.app.book(|b| b.rename_folder(folder, &s));
            u.run(Ok(()));
            ui.data_mut(|d| d.remove::<String>(id));
        } else {
            r.request_focus();
            ui.data_mut(|d| d.insert_temp(id, s));
        }
        return;
    }
    row(ui, |ui| {
        text(ui, label, 15.0, violet());
        if folder.is_empty() {
            return;
        }
        if link(ui, t("Ad", "Rename")).clicked() {
            ui.data_mut(|d| d.insert_temp(id, folder.to_string()));
        }
        if sure(ui, p, &format!("k{folder}"), t("Sil", "Delete")) {
            u.app.book(|b| b.remove_folder(folder));
            u.run(Ok(()));
        }
    });
}

/// A button that deletes only when pressed a second time.
fn sure(ui: &mut egui::Ui, p: &mut Page, what: &str, label: &str) -> bool {
    let asked = p.sure.as_deref() == Some(what);
    let r = link(ui, if asked { t("Emin misin? Sil", "Sure? Delete") } else { label });
    if !r.clicked() {
        return false;
    }
    p.sure = (!asked).then(|| what.into());
    asked
}

fn saved(u: &mut Ui, ui: &mut egui::Ui, p: &mut Page, s: &Saved, folders: &[(String, &str)], watched: usize) {
    let open = p.open == Some(s.id);
    let edge = if s.watch.on { Some(fade(violet(), 0.7)) } else { None };
    plaque(ui, Margin::symmetric(11, 8), TILE, edge, |ui| {
        ui.set_width(ui.available_width());
        ui.spacing_mut().item_spacing.y = 7.0;
        let w = ui.available_width();
        let (r, _) = ui.allocate_exact_size(vec2(w, 36.0), Sense::hover());
        let resp = ui.interact(r, ui.id().with("ac"), Sense::click());
        name(ui, &resp, &s.name);
        let ink = if resp.hovered() || open { INK } else { MODS };
        super::check::cut(ui, r.min, w - 60.0, &s.name, BODY, ink);
        let w1 = &s.watch;
        let line = match (w1.on, w1.last) {
            (true, 0) => t("nöbet başlıyor", "watch is starting").into(),
            (true, l) => tf!("nöbette · {} bakıldı", "watching · looked {}", old(Some(ago(l)))),
            _ => s.search.title(),
        };
        super::check::cut(ui, r.min + vec2(0.0, 19.0), w - 60.0, &line, SMALL, if w1.on { violet() } else { INK2 });
        if !w1.news.is_empty() {
            let c = pos2(r.right() - 18.0, r.center().y);
            glow(ui.painter(), c, 10.0, 0.8);
            ui.painter().circle_filled(c, 11.0, AMBER);
            ui.painter().text(c, Align2::CENTER_CENTER, w1.news.len(), body(12.5), COAL);
        }
        focus_ring(ui, &resp, r, 2.0);
        if hand(resp).on_hover_text(t("Aç", "Open")).clicked() {
            p.open = (!open).then_some(s.id);
        }
        if !open {
            return;
        }
        let mut again = false;
        for (at, what) in s.watch.news.iter().rev().take(6) {
            muted(ui, format!("{}: {what}", old(Some(ago(*at)))));
        }
        chips(ui, |ui| {
            if main_btn(ui, t("Ara", "Search")).clicked() {
                p.load(s.search.clone());
                run(u, &p.form);
                u.app.book(|b| b.get(s.id).map(|s| s.watch.news.clear()));
                again = true;
            }
            if btn(ui, t("Düzenle", "Edit")).on_hover_text(t("Siteye sormadan forma koyar", "Puts it into the form without asking the site")).clicked() {
                p.load(s.search.clone());
                p.name = s.name.clone();
            }
            if pill(ui, t("Nöbet tut", "Watch"), s.watch.on).clicked() {
                if s.watch.on {
                    u.app.book(|b| b.get(s.id).map(|s| s.watch.on = false));
                    again = true;
                } else if watched >= search::MOST_WATCHED {
                    let why = tf!("Aynı anda en çok {} arama nöbette olabilir; site daha fazlasına izin vermez", "At most {} searches can be watched at once; the site allows no more", search::MOST_WATCHED);
                    u.run(Err(why));
                } else {
                    let minutes = s.watch.minutes;
                    u.app.book(|b| b.get(s.id).map(|s| s.watch = Watch { on: true, minutes, ..Watch::default() }));
                    again = true;
                }
            }
        });
        row(ui, |ui| {
            let mut minutes = s.watch.minutes;
            together(ui, "dakika", |ui| {
                muted(ui, t("Sıklık", "Every"));
                let every: Vec<(u32, String)> = [3, 5, 10, 15, 30, 60].map(|m| (m, tf!("{m} dk", "{m} min"))).into();
                let every: Vec<(u32, &str)> = every.iter().map(|(m, s)| (*m, s.as_str())).collect();
                combo(ui, "dakika", &every, &mut minutes);
            });
            if minutes != s.watch.minutes {
                u.app.book(|b| b.get(s.id).map(|s| s.watch.minutes = minutes));
                again = true;
            }
            if folders.len() > 1 {
                let mut folder = s.folder.clone();
                if combo(ui, "tasi", folders, &mut folder) {
                    u.app.book(|b| b.get(s.id).map(|s| s.folder = folder));
                    again = true;
                }
            }
        });
        let id = ui.id().with("ad");
        let mut label = ui.data(|d| d.get_temp::<String>(id)).unwrap_or(s.name.clone());
        let r = field(ui, &mut label, t("Adı", "Name"), 0.0);
        if r.has_focus() {
            ui.data_mut(|d| d.insert_temp(id, label.clone()));
        }
        if r.lost_focus() {
            ui.data_mut(|d| d.remove::<String>(id));
            if !label.trim().is_empty() && label != s.name {
                u.app.book(|b| b.get(s.id).map(|s| s.name = label.trim().into()));
                again = true;
            }
        }
        chips(ui, |ui| {
            for (label, down) in [(t("Yukarı", "Up"), false), (t("Aşağı", "Down"), true)] {
                if link(ui, label).clicked() {
                    u.app.book(|b| b.shift(s.id, down));
                    again = true;
                }
            }
            // The site gives an address to what was searched, so there is none before.
            let page = u.d.desk.found.as_ref().filter(|f| f.search == s.search).map(|f| f.link());
            let live = ui.add_enabled_ui(page.is_some(), |ui| link(ui, t("Sitede canlı izle", "Watch live on the site"))).inner;
            let about = t("Tarayıcında giriş yapmışsan canlı aramayı sitenin kendisinde başlatabilirsin. Bu program girişini görmez.", "If you are signed in in your browser, you can start the live search on the site itself. This program does not see your sign-in.");
            let live = live.on_hover_text(about).on_disabled_hover_text(format!("{about}\n{}", t("Önce Ara'ya bas: adresi site aramayla verir.", "Press Search first: the site gives the address with the search.")));
            if let Some(page) = page.filter(|_| live.clicked()) {
                u.run(actions::open_site(&page));
            }
            copy_btn(ui, t("Kod", "Code"), &s.search.code(), false);
            if link(ui, t("Üstüne yaz", "Overwrite")).on_hover_text(t("Formdaki aramayı buraya kaydeder", "Saves the search in the form here")).clicked() && !p.form.is_empty() {
                u.app.book(|b| b.get(s.id).map(|s| s.search = p.form.clone()));
                again = true;
            }
            if sure(ui, p, &format!("a{}", s.id), t("Sil", "Delete")) {
                u.app.book(|b| b.saved.retain(|x| x.id != s.id));
                again = true;
            }
        });
        if again {
            u.run(Ok(()));
        }
    });
}

fn past(u: &mut Ui, ui: &mut egui::Ui, p: &mut Page) {
    let b = u.d.desk.book.clone();
    if b.past.is_empty() {
        return;
    }
    section(ui, |ui| {
        ui.spacing_mut().item_spacing.y = 5.0;
        between(ui, 0.0, |ui, i| {
            if i == 0 {
                h2(ui, t("Son aramalar", "Recent searches"));
            } else if link(ui, t("Temizle", "Clear")).clicked() {
                u.app.book(|b| b.past.clear());
                u.run(Ok(()));
            }
        });
        for (n, (at, s)) in b.past.iter().take(10).enumerate() {
            if offer(ui, ("gecmis", n), &s.title(), &since(ago(*at)), MODS, false) {
                p.load(s.clone());
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_item_brings_its_kind() {
        assert_eq!([kind_of("Amethyst Ring"), kind_of("Ruby"), kind_of("yok böyle")], ["accessory.ring", "jewel", ""]);
        // Kinds the list does not know by themselves.
        assert!(crate::data::base_names().all(|(n, _)| kind_of(n).is_empty() || search::category_name(kind_of(n)).is_some()));
    }
}
