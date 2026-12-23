//! Piyasa: çevirici, fiyat alarmları, bütün fiyatlar ve kazandıran birleştirmeler.

use super::images;
use super::kit::*;
use super::Ui;
use crate::actions;
use crate::config::Alarm;
use crate::lang::t as tr;
use crate::price::{Entry, Market};
use egui::epaint::PathShape;
use egui::*;
use std::cmp::Ordering;
use std::collections::HashMap;

#[derive(Clone, Copy, Default, PartialEq)]
enum Sort {
    Name,
    #[default]
    Value,
    Change,
    Volume,
}

pub struct Page {
    /// Text typed into the market's search.
    pub q: String,
    /// Chosen category as in `Entry::cat`; "yildiz" for the starred ones.
    pub cat: String,
    sort: Sort,
    /// The alarm being set up.
    alarm: Option<Alarm>,
    /// The alarm form has to come into view and take the keyboard.
    show_alarm: bool,
    /// What is typed into the converter's fields until it names something.
    names: [Option<String>; 2],
    /// Line picked with the arrow keys in the converter's suggestions.
    picked: usize,
    sky: Sky,
    /// The list has to come into view.
    to_list: bool,
    /// All of a long list is shown.
    whole: bool,
}

impl Default for Page {
    fn default() -> Page {
        Page { q: String::new(), cat: "Currency".into(), sort: Sort::Value, alarm: None, show_alarm: false, names: [None, None], picked: 0, sky: Sky::default(), to_list: false, whole: false }
    }
}

const CATS: [(&str, &str); 22] = [
    ("Currency", "Currency"),
    ("Fragments", "Fragment"),
    ("Runes", "Rune"),
    ("Essences", "Essence"),
    ("SoulCores", "Soul core"),
    ("Idols", "Idol"),
    ("UncutGems", "Uncut gem"),
    ("Abyss", "Abyss"),
    ("Ritual", "Omen"),
    ("Delirium", "Delirium"),
    ("Breach", "Breach"),
    ("Expedition", "Expedition"),
    ("LineageSupportGems", "Lineage gem"),
    ("Verisium", "Verisium"),
    ("UniqueWeapons", "Unique silah"),
    ("UniqueArmours", "Unique zırh"),
    ("UniqueAccessories", "Unique takı"),
    ("UniqueFlasks", "Unique flask"),
    ("UniqueJewels", "Unique jewel"),
    ("UniqueCharms", "Unique charm"),
    ("UniqueTablets", "Unique tablet"),
    ("UniqueSanctumRelics", "Unique relic"),
];

fn cat_name(cat: &str) -> &str {
    let name = CATS.iter().find(|c| c.0 == cat).map_or(cat, |c| c.1);
    let english = match name {
        "Unique silah" => "Unique weapon",
        "Unique zırh" => "Unique armour",
        "Unique takı" => "Unique jewellery",
        _ => name,
    };
    tr(name, english)
}

/// How an entry is remembered as a favourite.
fn key(e: &Entry) -> String {
    format!("{}/{}", e.cat, e.name)
}

/// What can be exchanged against each other; uniques cannot.
fn tradable(m: &Market) -> impl Iterator<Item = &Entry> {
    m.entries.iter().filter(|e| e.base.is_none())
}

fn by_name<'a>(m: &'a Market, name: &str) -> Option<&'a Entry> {
    let name = name.trim();
    tradable(m).find(|e| e.name.eq_ignore_ascii_case(name))
}

/// Names that go on with what is typed, those starting with it first.
fn suggestions<'a>(m: &'a Market, typed: &str) -> Vec<&'a Entry> {
    let q = typed.trim().to_lowercase();
    let mut v: Vec<(bool, &Entry)> = tradable(m).map(|e| (e.name.to_lowercase(), e)).filter(|(n, _)| n.contains(&q)).map(|(n, e)| (!n.starts_with(&q), e)).collect();
    v.sort_by(|a, b| a.0.cmp(&b.0).then(b.1.volume.total_cmp(&a.1.volume)));
    v.into_iter().take(8).map(|x| x.1).collect()
}

/// The lines to show: a search goes through everything, otherwise one category or the favourites.
fn pick<'a>(m: &'a Market, q: &str, cat: &str, stars: &[String], sort: Sort) -> Vec<&'a Entry> {
    let q = q.trim().to_lowercase();
    let wanted = |e: &&Entry| match (q.is_empty(), cat) {
        (false, _) => e.name.to_lowercase().contains(&q),
        (_, "yildiz") => stars.iter().any(|s| s.strip_prefix(e.cat).and_then(|s| s.strip_prefix('/')) == Some(&e.name)),
        _ => e.cat == cat,
    };
    let mut v: Vec<&Entry> = m.entries.iter().filter(wanted).collect();
    // Unknown numbers go last.
    let down = |a: Option<f64>, b: Option<f64>| match (a, b) {
        (Some(a), Some(b)) => b.total_cmp(&a),
        (a, b) => b.is_some().cmp(&a.is_some()),
    };
    v.sort_by(|a, b| -> Ordering {
        match sort {
            Sort::Name => a.name.cmp(&b.name),
            Sort::Value => down(Some(a.divine), Some(b.divine)),
            Sort::Change => down(a.change, b.change),
            Sort::Volume => down(Some(a.volume), Some(b.volume)),
        }
    });
    v
}

/// Bench recipes of three into the next grade that pay, as far as names show the grade.
fn upgrades(m: &Market) -> Vec<(&Entry, &Entry, f64)> {
    let all: HashMap<&str, &Entry> = tradable(m).map(|e| (e.name.as_str(), e)).collect();
    let mut out: Vec<(&Entry, &Entry, f64)> = tradable(m)
        .filter(|e| (e.name.ends_with("Rune") || e.name.contains("Essence ")) && !e.name.starts_with("Greater ") && !e.name.starts_with("Perfect "))
        .filter_map(|e| {
            let next = e.name.strip_prefix("Lesser ").map_or(format!("Greater {}", e.name), String::from);
            let to = *all.get(next.as_str())?;
            let gain = to.divine - 3.0 * e.divine;
            (gain > 0.0 && e.divine > 0.0 && e.volume > 0.0 && to.volume > 0.0).then_some((e, to, gain))
        })
        .collect();
    out.sort_by(|a, b| (b.2 / b.0.divine).total_cmp(&(a.2 / a.0.divine)));
    out.truncate(8);
    out
}

/// Price of an alarm's item now, in the alarm's unit.
fn value(m: &Market, a: &Alarm) -> Option<f64> {
    let e = m.entries.iter().find(|e| e.name == a.ad && e.cat == a.tur)?;
    let unit = match a.birim.as_str() {
        "exalted" => m.exalted_per_divine,
        "chaos" => m.chaos_per_divine,
        _ => 1.0,
    };
    Some(e.divine * unit)
}

/// A limit a tenth away from the price, so a new alarm does not go off at once.
fn suggest(m: &Market, a: &mut Alarm) {
    let v = value(m, a).unwrap_or(0.0) * if a.ustune { 1.1 } else { 0.9 };
    // Three digits are enough and easy to read.
    a.sinir = format!("{v:.2e}").parse().unwrap_or(v);
}

/// One or two lines of text in the middle of a table cell, cut off where the room ends.
pub fn lines(ui: &mut egui::Ui, top: &str, c: Color32, sub: &str) -> Response {
    let (r, resp) = ui.allocate_exact_size(ui.available_size(), Sense::hover());
    let cut = |s: &str, size: f32, c: Color32| {
        let mut job = text::LayoutJob::simple_singleline(s.into(), body(size), c);
        job.wrap = text::TextWrapping { max_rows: 1, break_anywhere: true, ..text::TextWrapping::from_wrap_mode_and_width(TextWrapMode::Truncate, r.width()) };
        ui.painter().layout_job(job)
    };
    let a = cut(top, BODY, c);
    if sub.is_empty() {
        ui.painter().galley(pos2(r.left(), r.center().y - a.size().y / 2.0), a, c);
    } else {
        let b = cut(sub, SMALL, INK2);
        let y = r.center().y - (a.size().y + b.size().y) / 2.0;
        let low = y + a.size().y;
        ui.painter().galley(pos2(r.left(), y), a, c);
        ui.painter().galley(pos2(r.left(), low), b, INK2);
    }
    resp
}

/// The course of a week as a small line, in the colour of what it came to. The days are told against the one
/// before the first, so the line starts there: else a fall followed by a rise would look like a gain.
fn spark(ui: &mut egui::Ui, v: &[Option<f64>], change: Option<f64>) {
    let v: Vec<Option<f64>> = std::iter::once(Some(0.0)).chain(v.iter().copied()).collect();
    let (r, _) = ui.allocate_exact_size(vec2(70.0, 20.0), Sense::hover());
    let known = v.iter().enumerate().filter_map(|(i, y)| Some((i as f32, (*y)? as f32)));
    let (lo, hi) = known.clone().fold((f32::MAX, f32::MIN), |(l, h), (_, y)| (l.min(y), h.max(y)));
    let span = if hi > lo { hi - lo } else { 1.0 };
    let pts: Vec<Pos2> = known.map(|(x, y)| r.min + vec2(2.0 + x / (v.len() - 1).max(1) as f32 * 66.0, 18.0 - (y - lo) / span * 16.0)).collect();
    if pts.len() > 1 {
        let ink = match change.unwrap_or(0.0) {
            c if c > 0.0 => GOOD,
            c if c < 0.0 => BAD,
            _ => INK2,
        };
        ui.painter().add(PathShape::line(pts, Stroke::new(1.5_f32, ink)));
    }
}

/// A signed number as a percentage, the sign of it where the language has it: "−%5", "−5%".
fn percent(n: &str) -> String {
    if crate::lang::en() {
        return format!("{n}%");
    }
    let digits = n.trim_start_matches(['+', '-', '−', '>']);
    format!("{}%{digits}", &n[..n.len() - digits.len()])
}

fn change(v: Option<f64>) -> (String, Color32) {
    let Some(v) = v else { return ("–".into(), INK2) };
    let c = if v > 0.0 { GOOD } else if v < 0.0 { BAD } else { INK };
    // A thing sold once can jump by any amount; the exact number says nothing then.
    let t = if v > 9999.0 { tr(">9.999", ">9,999").into() } else { format!("{}{}", if v > 0.0 { "+" } else { "" }, whole(v)) };
    (percent(&t), c)
}

pub fn show(u: &mut Ui, ui: &mut egui::Ui) {
    let Some(m) = u.market.clone().filter(|m| !m.entries.is_empty()) else {
        section(ui, |ui| empty(ui, tr("Piyasa verisi yükleniyor, birazdan burada.", "Market prices are loading and will be here shortly.")));
        return;
    };
    if std::mem::take(&mut u.market_page.to_list) {
        ui.scroll_to_rect(Rect::from_min_size(ui.cursor().min, vec2(10.0, 400.0)), Some(Align::Min));
    }
    list(ui, |ui| prices(u, ui, &m));
    section(ui, |ui| sky(u, ui, &m));
    section(ui, |ui| converter(u, ui, &m));
    section(ui, |ui| alarms(u, ui, &m));
    let up = upgrades(&m);
    if up.is_empty() {
        return;
    }
    list(ui, |ui| {
        pad(ui, |ui| {
            h2(ui, tr("Birleştirince kazandıran yükseltmeler", "Upgrades that pay when combined"));
            muted(ui, tr("Reforging Bench'te aynı eşyadan üçünü bir üst kaliteye çevirmenin farkı. Önce oyunda sonucu kontrol et; az işlem gören eşyayı bu fiyata satamayabilirsin.", "The gain from turning three of a kind into the next grade at the Reforging Bench. Check the result in the game first; things that are rarely traded may not sell at this price."));
        });
        let wide = ui.available_width() > 640.0;
        let t = Table::new(ui, if wide { &[(W::Part(1.0), false), (W::Pt(150.0), true), (W::Pt(80.0), true)][..] } else { &[(W::Part(1.0), false), (W::Pt(80.0), true)][..] });
        for (a, b, gain) in up {
            let cost = format!("{} → {}", price(Some(3.0 * a.divine), &u.d), price(Some(b.divine), &u.d));
            t.row(ui, if wide { 34.0 } else { 44.0 }, false, |ui, i| match (i, wide) {
                (0, _) => {
                    lines(ui, &format!("3 × {} → {}", a.name, b.name), INK, if wide { "" } else { &cost });
                }
                (1, true) => {
                    say(ui, &cost);
                }
                _ => {
                    text(ui, format!("+{}", price(Some(gain), &u.d)), BODY, GOOD);
                }
            });
        }
    });
}

// ---- the sky ----

/// Which things float in the sky.
#[derive(Clone, Copy, Default, PartialEq)]
enum Air {
    #[default]
    All,
    Risers,
    Fallers,
    Stars,
}

/// Where the bubbles stand; worked out again only when something about them changes.
#[derive(Default)]
struct Sky {
    air: Air,
    made: Option<(usize, u32, Air, usize)>,
    /// Entry, middle and radius inside the plot; larger ones first.
    all: Vec<(usize, Vec2, f32)>,
}

const SKY: f32 = 330.0;
/// More would only hide each other.
const BUBBLES: usize = 46;

/// Even steps for equal ratios, with room around zero: -1 to 1 for the largest change.
fn rise(change: f64, most: f64) -> f32 {
    let f = |v: f64| (1.0 + v.abs() / 12.0).ln();
    (f(change) / f(most.max(1.0)) * change.signum()).clamp(-1.0, 1.0) as f32
}

/// Places circles at their own heights, each from its own spot outwards, so that none covers another.
/// Those that find no room are left out.
fn float(size: Vec2, all: &[(f32, f32)]) -> Vec<Option<Vec2>> {
    let mut out: Vec<Option<Vec2>> = vec![];
    for (n, (y, r)) in all.iter().enumerate() {
        let free = |at: Vec2, out: &[Option<Vec2>]| {
            at.x >= *r && at.x <= size.x - r && out.iter().zip(all).all(|(o, (_, other))| o.is_none_or(|o| (o - at).length() >= r + other + 3.0))
        };
        // The golden ratio spreads the spots evenly; the first ones stand near the middle.
        let start = size.x * (0.08 + 0.84 * ((n as f32 * 0.618 + 0.42) % 1.0));
        let y = y.clamp(*r, (size.y - r).max(*r));
        let places = (0..(size.x / 4.0) as usize).flat_map(|i| [1.0, -1.0].map(|s| vec2(start + s * i as f32 * 4.0, y)));
        let found = places.into_iter().find(|at| free(*at, &out));
        out.push(found);
    }
    out
}

fn sky(u: &mut Ui, ui: &mut egui::Ui, m: &Market) {
    between(ui, 560.0, |ui, side| {
        if side == 0 {
            h2(ui, tr("Piyasa göğü", "The market sky"));
            return;
        }
        let mut all = [(Air::All, tr("Hepsi", "All")), (Air::Risers, tr("Yükselenler", "Rising")), (Air::Fallers, tr("Düşenler", "Falling")), (Air::Stars, tr("★ Favoriler", "★ Favourites"))];
        if ui.layout().prefer_right_to_left() {
            all.reverse();
        }
        ui.spacing_mut().item_spacing.x = 6.0;
        for (a, label) in all {
            if pill(ui, label, u.market_page.sky.air == a).clicked() {
                u.market_page.sky.air = a;
            }
        }
    });
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), SKY), Sense::hover());
    let plot = Rect::from_min_max(r.min + vec2(58.0, 6.0), r.max - vec2(4.0, 6.0));
    let air = u.market_page.sky.air;
    let stars = &u.kept.stars;
    let fits = |e: &Entry| match air {
        Air::All => true,
        Air::Risers => e.change.is_some_and(|c| c > 0.0),
        Air::Fallers => e.change.is_some_and(|c| c < 0.0),
        Air::Stars => stars.contains(&key(e)),
    };
    let sky = &mut u.market_page.sky;
    let want = (m as *const Market as usize, plot.width() as u32, air, if air == Air::Stars { stars.len() } else { 0 });
    // Uniques count listings, not divines, so their sizes could not be compared.
    let mut list: Vec<(usize, &Entry)> = m.entries.iter().enumerate().filter(|(_, e)| e.base.is_none() && e.change.is_some() && e.volume > 0.0 && fits(e)).collect();
    list.sort_by(|a, b| b.1.volume.total_cmp(&a.1.volume));
    list.truncate(if plot.width() < 600.0 { BUBBLES / 2 } else { BUBBLES });
    let most = list.iter().filter_map(|(_, e)| e.change).fold(20.0f64, |a, c| a.max(c.abs()));
    // The axis reaches as far as the things do on either side of zero, with one scale for both.
    let all = |f: fn(f32, f32) -> f32| list.iter().filter_map(|(_, e)| e.change).map(|c| rise(c, most)).fold(0.0f32, f);
    let (hi, lo) = (all(f32::max).max(0.12), all(f32::min).min(-0.12));
    let height = |c: f64| plot.height() * (0.07 + 0.86 * (hi - rise(c, most)) / (hi - lo));
    let zero = height(0.0) / plot.height();
    if sky.made != Some(want) {
        let top = list.first().map_or(1.0, |x| x.1.volume);
        let big = if plot.width() < 600.0 { 30.0 } else { 40.0 };
        // The area stands for the volume.
        let round: Vec<(f32, f32)> = list.iter().map(|(_, e)| (height(e.change.unwrap_or(0.0)), ((e.volume / top).sqrt() as f32 * big).max(11.0))).collect();
        sky.all = float(plot.size(), &round).into_iter().zip(&list).zip(&round).filter_map(|((at, (i, _)), (_, r))| Some((*i, at?, *r))).collect();
        sky.made = Some(want);
    }
    let p = ui.painter();
    p.rect_filled(r, 0.0, DEEP);
    let ground = plot.top() + plot.height() * zero;
    let mut haze = Mesh::default();
    let mut band = |y0: f32, y1: f32, c0: Color32, c1: Color32| {
        let n = haze.vertices.len() as u32;
        for (x, y, c) in [(r.left(), y0, c0), (r.right(), y0, c0), (r.left(), y1, c1), (r.right(), y1, c1)] {
            haze.colored_vertex(pos2(x, y), c);
        }
        haze.add_triangle(n, n + 1, n + 2);
        haze.add_triangle(n + 1, n + 3, n + 2);
    };
    band(r.top(), ground, fade(GOOD, 0.10), Color32::TRANSPARENT);
    band(ground, r.bottom(), Color32::TRANSPARENT, fade(BAD, 0.10));
    p.add(haze);
    let mut last = f32::MAX;
    for v in [0.0, 20.0, 100.0, 500.0, 2000.0].into_iter().flat_map(|v| if v == 0.0 { vec![0.0] } else { vec![v, -v] }).filter(|v: &f64| v.abs() <= most) {
        let y = plot.top() + height(v);
        if !plot.expand(4.0).y_range().contains(y) || (v != 0.0 && (y - ground).abs() < 14.0) || (y - last).abs() < 12.0 {
            continue;
        }
        last = y;
        p.hline(plot.x_range(), y, Stroke::new(1.0_f32, if v == 0.0 { AXIS } else { LINE }));
        p.text(pos2(plot.left() - 8.0, y), Align2::RIGHT_CENTER, if v == 0.0 { percent("0") } else { change(Some(v)).0 }, body(12.0), INK2);
    }
    if sky.all.is_empty() {
        p.text(plot.center(), Align2::CENTER_CENTER, if air == Air::Stars { tr("Yıldızladığın eşyalar burada yüzer.", "Things you star float here.") } else { tr("Gösterecek hareket yok.", "Nothing moved.") }, body(BODY), INK2);
    }
    let mut hit = None;
    for (n, (i, at, rad)) in sky.all.iter().enumerate() {
        let Some(e) = m.entries.get(*i) else { continue };
        let c = plot.min + *at;
        let resp = ui.interact(Rect::from_center_size(c, Vec2::splat(rad * 1.8)), ui.id().with(("balon", n)), Sense::click());
        name(ui, &resp, &format!("balon {}", e.name));
        let tone = match e.change.unwrap_or(0.0) {
            v if v > 0.0 => GOOD,
            v if v < 0.0 => BAD,
            _ => INK2,
        };
        let hot = resp.hovered() || resp.has_focus();
        let p = ui.painter();
        if hot {
            halo(p, c, *rad, rad + 12.0, fade(tone, 0.4));
        }
        p.circle(c, *rad, Color32::from_rgb(tone.r() / 7 + 6, tone.g() / 7 + 6, tone.b() / 7 + 8), Stroke::new(if hot { 2.0_f32 } else { 1.2 }, fade(tone, if hot { 1.0 } else { 0.7 })));
        if !images::paint(ui, &e.image, Rect::from_center_size(c, Vec2::splat(rad * 1.25))) && *rad > 16.0 {
            let short: String = e.name.split(' ').next().unwrap_or("").chars().take(7).collect();
            p.text(c, Align2::CENTER_CENTER, short, body(11.0), INK);
        }
        if *rad > 22.0 {
            let tag = Rect::from_center_size(c + vec2(0.0, rad - 5.0), vec2(48.0, 15.0));
            p.rect_filled(tag, 7.0, fade(VOID, 0.8));
            p.text(tag.center(), Align2::CENTER_CENTER, change(e.change).0, body(11.5), INK);
        }
        let sold = tf!("Hacim {} div", "Volume {} div", num(e.volume));
        let rates = rates(e.divine, m.exalted_per_divine, m.chaos_per_divine, e.base.is_some());
        let resp = hand(resp).on_hover_ui_at_pointer(|ui| {
            ui.spacing_mut().item_spacing.y = 3.0;
            text(ui, &e.name, 15.0, INK);
            let (t, c) = change(e.change);
            mixed(ui, &[(&t, BODY, c), (tr("  7 günde", "  in 7 days"), SMALL, INK2)]);
            spark(ui, &e.spark, e.change);
            muted(ui, rates);
            muted(ui, sold);
        });
        if resp.clicked() {
            hit = Some(e.name.clone());
        }
    }
    muted(ui, tr("Yükseklik son 7 günün değişimi, büyüklük işlem hacmi. Birine basınca yukarıdaki listede açılır.", "Height is the change over 7 days, size is the traded volume. Press one to open it in the list above."));
    if let Some(n) = hit {
        u.market_page.q = n;
        u.market_page.to_list = true;
        ui.ctx().request_repaint();
    }
}

// ---- converter ----

fn converter(u: &mut Ui, ui: &mut egui::Ui, m: &Market) {
    h2(ui, tr("Çevir", "Convert"));
    let old = u.kept.convert.clone();
    level(ui, |ui| {
        let mut n = Some(u.kept.convert.n);
        let r = number(ui, "miktar", &mut n, 84.0);
        if r.changed() {
            u.kept.convert.n = n.unwrap_or(0.0);
        }
        let bad = no_number(ui, &r);
        thing(u, ui, m, 0);
        let c = &u.kept.convert;
        let worth = by_name(m, &c.a).zip(by_name(m, &c.b)).filter(|(_, b)| b.divine > 0.0 && !bad).map(|(a, b)| c.n * a.divine / b.divine);
        // Kept together, so the result cannot be torn from its unit.
        ui.horizontal(|ui| {
            text(ui, "=", 18.0, INK2);
            ui.label(RichText::new(worth.map_or("–".into(), exact)).font(display(22.0)).color(GOOD));
        });
        thing(u, ui, m, 1);
        if link(ui, tr("Ters çevir", "Swap")).clicked() {
            let c = &mut u.kept.convert;
            std::mem::swap(&mut c.a, &mut c.b);
            u.market_page.names = [None, None];
        }
    });
    if u.kept.convert != old {
        u.save();
    }
}

/// Next to nothing in this currency is left out; the tip has the exact rate.
fn column(v: f64) -> String {
    if v < 0.1 { "–".into() } else { num(v) }
}

/// A row in which fields, buttons and words of different height share their middle.
fn level<R>(ui: &mut egui::Ui, add: impl FnOnce(&mut egui::Ui) -> R) -> R {
    ui.scope(|ui| {
        ui.spacing_mut().interact_size.y = 32.0;
        row(ui, |ui| {
            ui.spacing_mut().interact_size.y = 27.0;
            add(ui)
        })
    })
    .inner
}

/// One side of the converter: a field that proposes names while typing.
fn thing(u: &mut Ui, ui: &mut egui::Ui, m: &Market, side: usize) {
    let p = &mut u.market_page;
    let c = &mut u.kept.convert;
    let now = if side == 0 { &mut c.a } else { &mut c.b };
    let id = ui.id().with(("cevir", side));
    let mut typed = p.names[side].clone().unwrap_or(now.clone());
    let was = ui.memory(|m| m.has_focus(id));
    // The list has the arrows and Enter while it is open.
    let (down, up, enter) = if was {
        ui.input_mut(|i| (i.consume_key(Modifiers::NONE, Key::ArrowDown), i.consume_key(Modifiers::NONE, Key::ArrowUp), i.consume_key(Modifiers::NONE, Key::Enter)))
    } else {
        (false, false, false)
    };
    let r = ui.add(TextEdit::singleline(&mut typed).id(id).font(body(13.5)).margin(Margin::symmetric(10, 5)).desired_width(172.0));
    name(ui, &r, [tr("Neyden", "From"), tr("Neye", "To")][side]);
    if r.gained_focus() {
        // All of it is selected, so typing starts anew.
        let mut s = TextEdit::load_state(ui.ctx(), id).unwrap_or_default();
        s.cursor.set_char_range(Some(text::CCursorRange::two(text::CCursor::new(0), text::CCursor::new(typed.chars().count()))));
        s.store(ui.ctx(), id);
        p.picked = 0;
    }
    if r.changed() {
        p.names[side] = Some(typed.clone());
        p.picked = 0;
    }
    let mut chosen: Option<String> = None;
    let open = Id::new(("cevir listesi", side));
    let under = ui.data(|d| d.get_temp::<bool>(open)).unwrap_or(false);
    if r.has_focus() || under {
        // Until something is typed everything is proposed, the most traded first.
        let found = suggestions(m, p.names[side].as_deref().unwrap_or(""));
        if !found.is_empty() {
            p.picked = (p.picked + down as usize + if up { found.len() - 1 } else { 0 }) % found.len();
        }
        if enter {
            chosen = found.get(p.picked).map(|e| e.name.clone());
        }
        let area = Area::new(open).order(Order::Foreground).fixed_pos(r.rect.left_bottom() + vec2(0.0, 3.0)).show(ui.ctx(), |ui| {
            Frame::new().fill(TILE).stroke(Stroke::new(1.0_f32, VERDIGRIS)).corner_radius(3).inner_margin(Margin::symmetric(0, 4)).show(ui, |ui| {
                ui.set_width(r.rect.width().max(230.0));
                ui.spacing_mut().item_spacing.y = 0.0;
                if found.is_empty() {
                    Frame::new().inner_margin(Margin::symmetric(10, 4)).show(ui, |ui| muted(ui, tr("Böyle bir şey yok", "There is no such thing")));
                }
                for (i, e) in found.iter().enumerate() {
                    let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 28.0), Sense::click());
                    name(ui, &resp, &format!("öneri {}", e.name));
                    if resp.hovered() || i == p.picked {
                        ui.painter().rect_filled(r, 0.0, RAISED);
                    }
                    images::paint(ui, &e.image, Rect::from_center_size(r.left_center() + vec2(20.0, 0.0), Vec2::splat(22.0)));
                    ui.painter().text(r.left_center() + vec2(38.0, 0.0), Align2::LEFT_CENTER, &e.name, body(13.5), INK);
                    if hand(resp).clicked() {
                        chosen = Some(e.name.clone());
                    }
                }
            });
        });
        // A press on the list takes the focus from the field, but must still count.
        let over = ui.input(|i| i.pointer.latest_pos()).is_some_and(|q| area.response.rect.contains(q));
        ui.data_mut(|d| d.insert_temp(open, over && chosen.is_none()));
        if !r.has_focus() && !over {
            ui.ctx().request_repaint();
        }
    }
    if let Some(n) = chosen {
        *now = n;
        p.names[side] = None;
        ui.memory_mut(|m| m.surrender_focus(id));
        ui.data_mut(|d| d.insert_temp(open, false));
        ui.ctx().request_repaint();
    } else if let Some(t) = &p.names[side] {
        // A full name counts at once; anything unfinished is dropped when the field is left.
        if let Some(e) = by_name(m, t) {
            *now = e.name.clone();
        }
        if !r.has_focus() && !ui.data(|d| d.get_temp::<bool>(open)).unwrap_or(false) {
            p.names[side] = None;
            ui.ctx().request_repaint();
        }
    }
}

// ---- alarms ----

fn alarms(u: &mut Ui, ui: &mut egui::Ui, m: &Market) {
    let d = u.d.clone();
    let mut list = d.prefs.alarmlar.clone();
    let mut store = false;
    let top = ui.cursor().min;
    h2(ui, tr("Fiyat alarmı", "Price alarm"));
    if let Some(mut a) = u.market_page.alarm.take() {
        let (mut done, mut drop) = (false, false);
        let focus = std::mem::take(&mut u.market_page.show_alarm);
        level(ui, |ui| {
            say(ui, &a.ad);
            let mut again = combo(ui, "alarm yönü", &[(true, tr("şunun üstüne çıkınca", "when above")), (false, tr("şunun altına inince", "when below"))], &mut a.ustune);
            let mut limit = Some(a.sinir);
            let r = number(ui, "sınır", &mut limit, 96.0);
            a.sinir = limit.unwrap_or(0.0);
            if focus {
                r.request_focus();
                ui.scroll_to_rect(Rect::from_min_max(top - vec2(0.0, 40.0), r.rect.max + vec2(0.0, 40.0)), Some(Align::Center));
            }
            done = r.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
            again |= combo(ui, "alarm birimi", &["exalted", "chaos", "divine"].map(|b| (b.to_string(), b)), &mut a.birim);
            if again {
                suggest(m, &mut a);
            }
            done |= main_btn(ui, tr("Alarmı kur", "Set alarm")).clicked();
            drop = link(ui, tr("Vazgeç", "Cancel")).clicked();
        });
        muted(ui, tf!("Şu an {} {}", "Now {} {}", opt(value(m, &a)), a.birim));
        if done {
            // A refused limit leaves the form open with the reason above.
            let r = actions::set_alarms(&u.app, [list.clone(), vec![a.clone()]].concat());
            if u.run(r) {
                return;
            }
            u.market_page.show_alarm = true;
        }
        if !drop {
            u.market_page.alarm = Some(a);
        }
    } else {
        muted(ui, tr("Listedeki bir eşyanın yanında Alarm'a bas. Fiyat sınırı geçince burada ve oyunun üstünde haber veririm. Fiyatlar yarım saatte bir yenilenir, program açık olmalı.", "Press Alarm beside a thing in the list. You are told here and over the game once the price passes the limit. Prices refresh every half hour while the program is open."));
    }
    let mut gone = None;
    ui.scope(|ui| {
        ui.spacing_mut().item_spacing.y = 0.0;
        for (i, a) in list.iter_mut().enumerate() {
            zone(ui, |ui, side| {
                if side == 0 {
                    ui.horizontal_wrapped(|ui| {
                        ui.spacing_mut().item_spacing = vec2(10.0, 3.0);
                        if a.caldi.is_some() {
                            badge(ui, tr("çaldı", "rang"), true);
                        }
                        say(ui, format!("{} {} {} {}", a.ad, if a.ustune { "≥" } else { "≤" }, num(a.sinir), a.birim));
                        muted(ui, tf!("şu an {}", "now {}", opt(value(m, a))));
                    });
                    return;
                }
                if erase(ui) {
                    gone = Some(i);
                }
                if a.caldi.is_some() && link(ui, tr("Yeniden kur", "Set again")).clicked() {
                    a.caldi = None;
                    store = true;
                }
            });
        }
    });
    if let Some(i) = gone {
        list.remove(i);
        store = true;
    }
    if store {
        let r = actions::set_alarms(&u.app, list);
        u.run(r);
    }
}

// ---- prices ----

/// Lines of a long list before it is unfolded.
const FIRST: usize = 12;

/// Name of a column that sorts by it; golden while it does.
fn head(ui: &mut egui::Ui, label: &str, by: Sort, now: &mut Sort) {
    let on = *now == by;
    let g = ui.painter().layout_no_wrap(label.into(), body(13.0), Color32::PLACEHOLDER);
    let (r, resp) = ui.allocate_exact_size(g.size() + vec2(if on { 12.0 } else { 0.0 }, 8.0), Sense::click());
    name(ui, &resp, &format!("sırala {label}"));
    let c = if on || resp.hovered() { MOLTEN } else { INK2 };
    ui.painter().galley(r.left_center() - vec2(0.0, g.size().y / 2.0), g, c);
    if on {
        let at = r.right_center() - vec2(5.0, 0.0);
        ui.painter().add(Shape::convex_polygon(vec![at + vec2(-3.5, -2.0), at + vec2(3.5, -2.0), at + vec2(0.0, 2.5)], c, Stroke::NONE));
    }
    focus_ring(ui, &resp, r, 2.0);
    if hand(resp).clicked() {
        *now = by;
    }
}

fn star(ui: &mut egui::Ui, on: bool, of: &str) -> bool {
    let (r, resp) = ui.allocate_exact_size(vec2(20.0, 26.0), Sense::click());
    name(ui, &resp, &format!("yıldız {of}"));
    let c = match (on, resp.hovered()) {
        (true, _) => MOLTEN,
        (_, true) => INK,
        _ => AXIS,
    };
    ui.painter().text(r.center() - vec2(0.0, 1.5), Align2::CENTER_CENTER, "★", body(17.0), c);
    focus_ring(ui, &resp, r, 3.0);
    hand(resp).on_hover_text(if on { tr("Favorilerden çıkar", "Remove from favourites") } else { tr("Favorilere ekle", "Add to favourites") }).clicked()
}

fn prices(u: &mut Ui, ui: &mut egui::Ui, m: &Market) {
    pad(ui, |ui| {
        between(ui, 420.0, |ui, side| {
            if side == 0 {
                h2(ui, tr("Piyasa", "Market"));
            } else {
                field(ui, &mut u.market_page.q, tr("Tüm piyasada ara", "Search the whole market"), 230.0);
            }
        });
        chips(ui, |ui| {
            let p = &mut u.market_page;
            let have = CATS.iter().filter(|c| m.entries.iter().any(|e| e.cat == c.0));
            for (cat, label) in [("yildiz", "★ Favoriler")].iter().chain(have) {
                let label = if *cat == "yildiz" { tr(label, "★ Favourites") } else { cat_name(cat) };
                if pill(ui, label, p.q.trim().is_empty() && p.cat == *cat).clicked() {
                    p.cat = cat.to_string();
                    p.q.clear();
                }
            }
        });
    });
    let p = &u.market_page;
    let found = pick(m, &p.q, &p.cat, &u.kept.stars, p.sort);
    let searching = !p.q.trim().is_empty();
    if found.is_empty() {
        let stars = p.cat == "yildiz" && !searching;
        return empty(ui, if stars { tr("Yıldızladığın eşyalar burada toplanır.", "Things you star are collected here.") } else { tr("Eşleşen eşya yok.", "Nothing matches.") });
    }
    // Without room the columns that can be told from the others go, the tip still has them.
    let wide = ui.available_width() > 720.0;
    let all = [(W::Part(1.0), false), (W::Pt(66.0), true), (W::Pt(60.0), true), (W::Pt(66.0), true), (W::Pt(62.0), true), (W::Pt(70.0), false), (W::Pt(84.0), true), (W::Pt(40.0), true)];
    let shown: &[usize] = if wide { &[0, 1, 2, 3, 4, 5, 6, 7] } else { &[0, 1, 2, 4, 7] };
    let t = Table::new(ui, &shown.iter().map(|i| all[*i]).collect::<Vec<_>>());
    let volume = if found.iter().all(|e| e.base.is_some()) { tr("İlan", "Listings") } else { tr("Hacim (div)", "Volume (div)") };
    let mut sort = p.sort;
    t.row(ui, 32.0, false, |ui, i| match shown[i] {
        0 => head(ui, tr("Ad", "Name"), Sort::Name, &mut sort),
        1 => head(ui, "Exalted", Sort::Value, &mut sort),
        4 => head(ui, tr("7 gün", "7 days"), Sort::Change, &mut sort),
        6 => head(ui, volume, Sort::Volume, &mut sort),
        2 => drop(text(ui, "Divine", 13.0, INK2)),
        3 => drop(text(ui, "Chaos", 13.0, INK2)),
        _ => {}
    });
    let (mut starred, mut bell) = (None, None);
    // The rest of the page has to stay within reach.
    let shut = !searching && !p.whole && found.len() > FIRST + 3;
    let all_of = found.len();
    for e in found.into_iter().take(if shut { FIRST } else { usize::MAX }) {
        t.row(ui, 41.0, false, |ui, i| match shown[i] {
            0 => {
                ui.spacing_mut().item_spacing.x = 8.0;
                let k = key(e);
                if star(ui, u.kept.stars.contains(&k), &e.name) {
                    starred = Some(k);
                }
                images::icon(ui, &e.image, 28.0);
                let sub = e.base.as_deref().unwrap_or(if searching { cat_name(e.cat) } else { "" });
                let r = lines(ui, &e.name, INK, sub);
                let rates = rates(e.divine, m.exalted_per_divine, m.chaos_per_divine, e.base.is_some());
                let sold = if e.base.is_some() { tf!("{} ilan", "{} listings", num(e.volume)) } else { tf!("Hacim {} div", "Volume {} div", num(e.volume)) };
                tip(r, &[e.name.clone(), e.base.clone().unwrap_or_default(), rates, sold]);
            }
            1 => drop(say(ui, column(e.divine * m.exalted_per_divine))),
            2 => drop(say(ui, column(e.divine))),
            3 => drop(say(ui, column(e.divine * m.chaos_per_divine))),
            4 => {
                let (t, c) = change(e.change);
                text(ui, t, BODY, c);
            }
            5 => spark(ui, &e.spark, e.change),
            6 => drop(say(ui, num(e.volume))),
            _ => {
                if link(ui, "Alarm").clicked() {
                    bell = Some(e);
                }
            }
        });
    }
    if !searching && all_of > FIRST + 3 {
        pad(ui, |ui| {
            if link(ui, &if shut { tf!("Hepsini göster ({all_of})", "Show all ({all_of})") } else { tr("Kısalt", "Show fewer").into() }).clicked() {
                u.market_page.whole = shut;
                u.market_page.to_list |= !shut;
            }
        });
    }
    u.market_page.sort = sort;
    if let Some(k) = starred {
        let stars = &mut u.kept.stars;
        match stars.iter().position(|s| *s == k) {
            Some(i) => drop(stars.remove(i)),
            None => stars.push(k),
        }
        u.save();
    }
    if let Some(e) = bell {
        let mut a = Alarm { ad: e.name.clone(), tur: e.cat.into(), ustune: true, sinir: 0.0, birim: "exalted".into(), caldi: None };
        suggest(m, &mut a);
        (u.market_page.alarm, u.market_page.show_alarm) = (Some(a), true);
        ui.ctx().request_repaint();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn market(all: &[(&str, &'static str, f64, f64, Option<f64>)]) -> Market {
        let entry = |&(name, cat, divine, volume, change): &(&str, &'static str, f64, f64, Option<f64>)| Entry {
            id: name.into(),
            name: name.into(),
            cat,
            image: String::new(),
            divine,
            change,
            spark: vec![],
            volume,
            base: cat.starts_with("Unique").then(|| "Taban".into()),
        };
        let mut m = Market::default();
        (m.entries, m.exalted_per_divine, m.chaos_per_divine) = (all.iter().map(entry).collect(), 300.0, 30.0);
        m
    }

    #[test]
    fn lists_what_is_asked_for() {
        let m = market(&[("Orb B", "Currency", 1.0, 5.0, None), ("Orb A", "Currency", 2.0, 9.0, Some(-3.0)), ("Rune", "Runes", 3.0, 1.0, Some(4.0)), ("Orbala", "UniqueWeapons", 9.0, 2.0, None)]);
        let names = |q: &str, cat: &str, stars: &[String], sort| pick(&m, q, cat, stars, sort).iter().map(|e| e.name.clone()).collect::<Vec<_>>().join(",");
        assert_eq!(names("", "Currency", &[], Sort::Value), "Orb A,Orb B");
        assert_eq!(names(" ORB", "Runes", &[], Sort::Name), "Orb A,Orb B,Orbala");
        assert_eq!(names("", "yildiz", &["Runes/Rune".into(), "Runes/Orb A".into()], Sort::Value), "Rune");
        assert_eq!(names("r", "x", &[], Sort::Change), "Rune,Orb A,Orb B,Orbala");
        // Only what can be exchanged is proposed, the most traded first.
        assert_eq!(suggestions(&m, "orb").iter().map(|e| e.name.as_str()).collect::<Vec<_>>(), ["Orb A", "Orb B"]);
        assert!(by_name(&m, " orb a ").is_some() && by_name(&m, "Orbala").is_none());
    }

    #[test]
    fn bubbles_never_overlap() {
        let all: Vec<(f32, f32)> = (0..40).map(|i| (40.0 + (i % 7) as f32 * 36.0, 40.0 - i as f32 * 0.8)).collect();
        let at = float(vec2(700.0, 300.0), &all);
        assert!(at.iter().flatten().count() > 20);
        for (i, a) in at.iter().enumerate() {
            for (j, b) in at.iter().enumerate().skip(i + 1) {
                if let (Some(a), Some(b)) = (a, b) {
                    assert!((*a - *b).length() >= all[i].1 + all[j].1);
                }
            }
        }
        assert!(rise(0.0, 100.0) == 0.0 && rise(100.0, 100.0) == 1.0 && rise(-20.0, 100.0) == -rise(20.0, 100.0));
    }

    #[test]
    fn finds_paying_upgrades() {
        let m = market(&[
            ("Lesser Fire Rune", "Runes", 0.1, 1.0, None),
            ("Fire Rune", "Runes", 0.5, 1.0, None),
            ("Greater Fire Rune", "Runes", 1.0, 1.0, None),
            ("Essence of Ice", "Essences", 0.1, 1.0, None),
            ("Greater Essence of Ice", "Essences", 1.0, 0.0, None),
        ]);
        // Three for 0.3 become 0.5; three for 1.5 would only become 1, and nobody buys the last one.
        let up = upgrades(&m);
        assert!(up.len() == 1 && up[0].1.name == "Fire Rune" && (up[0].2 - 0.2).abs() < 1e-9);
    }

    #[test]
    fn proposes_a_limit_that_waits() {
        let m = market(&[("Orb", "Currency", 1.0123, 1.0, None)]);
        let mut a = Alarm { ad: "Orb".into(), tur: "Currency".into(), ustune: true, sinir: 0.0, birim: "exalted".into(), caldi: None };
        suggest(&m, &mut a);
        assert_eq!(a.sinir, 334.0);
        (a.ustune, a.birim) = (false, "divine".into());
        suggest(&m, &mut a);
        assert_eq!(a.sinir, 0.911);
        assert_eq!([column(0.02), column(0.545), column(4.99)], ["–", "0,55", "4,99"]);
    }
}
