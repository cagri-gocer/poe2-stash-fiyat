//! Ana ekran: araçlar bir pasif ağaç, çevrelerindeki küçük düğümler canlı veri.

use super::guide::REWARDS;
use super::kit::*;
use super::{ago, count, filter, Live, Ui, View};
use crate::actions::Judged;
use crate::app::{Scope, Worth};
use crate::data;
use crate::report::Known;
use egui::epaint::PathShape;
use egui::*;
use std::sync::Arc;

#[derive(Default)]
pub struct Page {
    /// When the tree was first drawn, for growing in.
    born: Option<f64>,
    /// The node being entered and since when.
    dive: Option<(View, f64)>,
    /// The quiet rest of the tree, made once per size.
    back: Option<(Vec2, Arc<Vec<Shape>>)>,
}

/// Page, angle clockwise from the top, ring; ring 1 hangs on the core, ring 2 on the given page.
const KNOTS: [(View, f32, u8, Option<View>); 10] = [
    (View::Stash, 0.0, 1, None),
    (View::Check, 56.0, 1, None),
    (View::Market, 141.0, 1, None),
    (View::Maps, 219.0, 1, None),
    (View::Trades, 304.0, 1, None),
    (View::Mods, 82.0, 2, Some(View::Check)),
    (View::Filter, 119.0, 2, Some(View::Market)),
    (View::Regex, 180.0, 2, Some(View::Maps)),
    (View::Guide, 241.0, 2, Some(View::Maps)),
    (View::Notes, 278.0, 2, Some(View::Trades)),
];

/// What pressing a satellite does besides opening the page.
#[derive(Clone)]
enum Go {
    Page,
    Count(String),
    Recent(u64),
    Market(String),
    Hidden,
    Copy(String),
    Act(u32),
}

struct Sat {
    /// Fill and rim; without a fill it is asleep.
    colour: Option<(Color32, Color32)>,
    size: f32,
    tip: Vec<String>,
    go: Go,
}

/// Live state of one tool: lit, a line of text, how much waits, its satellites.
#[derive(Default)]
struct Pulse {
    lit: bool,
    text: String,
    count: usize,
    alert: bool,
    /// Seconds of the running map, shown after the text.
    clock: Option<i64>,
    sats: Vec<Sat>,
}

const ON: Option<(Color32, Color32)> = Some((AMBER, MOLTEN));
const RED: Option<(Color32, Color32)> = Some((Color32::from_rgb(0xa3, 0x39, 0x2f), BAD));
const GREEN: Option<(Color32, Color32)> = Some((Color32::from_rgb(0x2c, 0x7a, 0x49), GOOD));

fn sat(colour: Option<(Color32, Color32)>, size: f32, tip: Vec<String>, go: Go) -> Sat {
    Sat { colour, size, tip, go }
}

/// How the stash's value moved since the count of about a day ago, in divines and days.
fn growth(all: &[Worth], league: &str) -> Option<(f64, u64)> {
    let mut mine = all.iter().filter(|w| w.league == league).rev();
    let last = mine.next()?;
    let old = mine.find(|w| last.at.saturating_sub(w.at) >= 18 * 3600)?;
    Some((last.divine - old.divine, ((last.at - old.at) as f64 / 86400.0).round().max(1.0) as u64))
}

/// Valuable things the filter hides, dearest first; `None` until the audit is in.
fn hidden(u: &Ui) -> Option<Vec<Judged>> {
    let a = u.audit.as_ref()?.as_ref().ok().filter(|a| !a.items.is_empty())?;
    let limit = u.kept.limits.high;
    let mut v: Vec<Judged> = a.items.iter().filter(|e| e.known && !e.verdict.shown && e.divine * u.d.exalted >= limit).cloned().collect();
    v.sort_by(|a, b| b.divine.total_cmp(&a.divine));
    Some(v)
}

fn worth<'a>(items: impl Iterator<Item = &'a crate::report::Entry>) -> f64 {
    items.filter_map(|i| i.total).sum()
}

fn pulse(u: &Ui, v: View) -> Pulse {
    let d: &Live = &u.d;
    match v {
        View::Stash => {
            let tabs: Vec<(usize, &crate::report::Tab)> = d.tabs.tabs.iter().enumerate().filter(|(_, t)| t.count > 0).collect();
            let best = tabs.iter().map(|(i, _)| worth(d.items_of(*i))).fold(0.001, f64::max);
            let sats = tabs.iter().take(12).map(|(i, t)| {
                let value = worth(d.items_of(*i));
                let left = d.items_of(*i).filter(|i| i.known == Known::Waiting).count();
                let state = match left {
                    0 => format!("{} divine", num(value)),
                    n if n == t.count => "Sayılmadı, tıkla say".into(),
                    _ => format!("{} divine, sayım sürüyor", num(value)),
                };
                let size = 13.0 + 13.0 * (value / best).sqrt() as f32;
                sat(if left < t.count { ON } else { None }, size, vec![t.name.clone(), format!("{} eşya", t.count), state], Go::Count(t.name.clone()))
            });
            let text = if d.account.is_empty() { "Hesap adını yaz".into() } else { format!("{} sekme, {} eşya", tabs.len(), whole(d.items.len() as f64)) };
            Pulse { lit: d.items.iter().any(|i| i.total.is_some()), text, sats: sats.collect(), ..Default::default() }
        }
        View::Check => {
            let sats = d.recent.iter().take(8).map(|x| {
                let c = rarity(x.rarity);
                let value = x.divine.map_or("fiyat bulunamadı".into(), |v| price(Some(v), d));
                sat(Some((c, c)), 13.0, vec![x.name.clone(), value, since(ago(x.at))], Go::Recent(x.id))
            });
            let text = match d.recent.first() {
                Some(r) => r.name.clone() + &r.divine.map_or(String::new(), |v| format!(", {}", price(Some(v), d))),
                None if d.prefs.tus_fiyat.is_empty() => "Metin yapıştır".into(),
                None => d.prefs.tus_fiyat.clone(),
            };
            Pulse { lit: !d.recent.is_empty(), text, sats: sats.collect(), ..Default::default() }
        }
        View::Market => {
            let entries = u.market.as_ref().map_or(&[][..], |m| &m.entries);
            let mut movers: Vec<_> = entries.iter().filter(|e| e.base.is_none() && e.volume > 200.0 && e.divine * d.exalted > 1.0).filter_map(|e| Some((e, e.change?))).collect();
            movers.sort_by(|a, b| b.1.abs().total_cmp(&a.1.abs()));
            let sats = movers.iter().take(8).map(|(e, c)| {
                let tip = vec![e.name.clone(), price(Some(e.divine), d), format!("7 günde {}{}%", if *c > 0.0 { "+" } else { "" }, whole(*c))];
                sat(if *c > 0.0 { GREEN } else { RED }, 13.0, tip, Go::Market(e.name.clone()))
            });
            let rung = d.prefs.alarmlar.iter().filter(|a| a.caldi.is_some()).count();
            let text = if d.ready { format!("1 div = {} ex", num(d.exalted)) } else { "Yükleniyor".into() };
            Pulse { lit: d.ready, count: rung, text, sats: sats.collect(), ..Default::default() }
        }
        View::Trades => {
            let open: Vec<_> = d.trades.iter().filter(|t| !t.done).collect();
            let sats = open.iter().rev().take(10).rev().map(|t| sat(if t.incoming { ON } else { None }, 14.0, vec![t.item.clone(), t.price.clone(), t.player.clone()], Go::Page));
            let text = if open.is_empty() { "Bekleyen yok".into() } else { format!("{} açık mesaj", open.len()) };
            Pulse { lit: !open.is_empty(), count: open.iter().filter(|t| t.incoming).count(), text, sats: sats.collect(), ..Default::default() }
        }
        View::Maps => {
            let (runs, pace) = super::maps::sitting(&u.maps);
            let last = &runs[runs.len().saturating_sub(16)..];
            let longest = super::maps::tallest(last).max(60) as f32;
            let sats = last.iter().map(|r| {
                let end = if r.deaths > 0 { format!("{} ölüm", r.deaths) } else { format!("seviye {}", r.level) };
                sat(if r.deaths > 0 { RED } else { ON }, 8.0 + 10.0 * (r.secs as f32 / longest).min(1.0), vec![r.name.clone(), clock(r.secs), end], Go::Page)
            });
            let running = u.maps.running.filter(|_| u.maps.playing);
            let text = match (&running, &u.maps.zone) {
                (Some((i, _)), _) if u.maps.runs.get(*i).is_some() => u.maps.runs[*i].name.clone(),
                _ if !runs.is_empty() => format!("{} harita, {} / saat", runs.len(), num(pace)),
                _ => "Oyun günlüğünden sayar".into(),
            };
            Pulse { lit: !last.is_empty(), text, clock: running.map(|r| r.1), sats: sats.collect(), ..Default::default() }
        }
        View::Filter => {
            let lost = hidden(u);
            let text = match (&u.audit, &lost) {
                (Some(Err(e)), _) if e.contains("Belgeler") => "Oyun klasörü bulunamadı".into(),
                (Some(Err(_)), _) => "Okunamadı".into(),
                (Some(Ok(a)), _) if a.files.is_empty() => "Filtre bulunamadı".into(),
                (_, None) => "Denetleniyor".into(),
                (_, Some(l)) if l.is_empty() => "Değerli her şey görünüyor".into(),
                (_, Some(l)) => format!("{} değerli eşya gizli", l.len()),
            };
            let lost = lost.map(|l| (l.len(), l));
            let n = lost.as_ref().map_or(0, |l| l.0);
            let sats = lost.iter().flat_map(|l| l.1.iter().take(10)).map(|e| {
                sat(RED, 13.0, vec![e.name.clone(), format!("{} ex", num(e.divine * d.exalted)), "filtren yerde göstermiyor".into()], Go::Hidden)
            });
            Pulse { lit: lost.is_some() && n == 0, count: n, alert: n > 0, text, sats: sats.collect(), ..Default::default() }
        }
        View::Regex => {
            let (saved, marks) = (&u.kept.searches, u.kept.marks.no.len());
            let sats = saved.iter().take(10).map(|a| sat(ON, 13.0, vec![a.ad.clone(), a.metin.chars().take(80).collect(), "Tıkla, kopyala".into()], Go::Copy(a.metin.clone())));
            let text = match (saved.len(), marks) {
                (0, 0) => "Waystone, tablet, satıcı".into(),
                (0, n) => format!("{n} istenmeyen mod"),
                (n, _) => format!("{n} kayıtlı arama"),
            };
            Pulse { lit: saved.len() + marks > 0, text, sats: sats.collect(), ..Default::default() }
        }
        View::Guide => {
            let done = |z: &str| u.kept.rewards.iter().any(|r| r == z);
            let sats = REWARDS.iter().map(|(z, what, how)| {
                let act = z[1..2].parse().unwrap_or(1);
                let area = data::tables().areas.get(*z).map_or("", |a| &a.0);
                sat(if done(z) { ON } else { None }, 10.0, vec![what.to_string(), format!("{area}, perde {act}"), how.to_string()], Go::Act(act))
            });
            Pulse { lit: !u.kept.rewards.is_empty(), text: format!("{} / {} kalıcı ödül", u.kept.rewards.len(), REWARDS.len()), sats: sats.collect(), ..Default::default() }
        }
        View::Notes => {
            let first = u.kept.note.trim().lines().next().unwrap_or("");
            let text = if first.is_empty() { "Boş".into() } else { first.chars().take(34).collect() };
            Pulse { lit: !first.is_empty(), text, ..Default::default() }
        }
        _ => Pulse { lit: true, text: format!("{}, sv {}", u.kept.mods.group, u.kept.mods.ilvl), ..Default::default() },
    }
}

fn bow(a: Pos2, b: Pos2, bend: f32) -> Vec<Pos2> {
    let m = (a + b.to_vec2()).to_vec2() / 2.0 + vec2(-(b.y - a.y), b.x - a.x) * bend;
    let n = 24;
    (0..=n)
        .map(|i| {
            let t = i as f32 / n as f32;
            let u = 1.0 - t;
            (a.to_vec2() * u * u + m * 2.0 * u * t + b.to_vec2() * t * t).to_pos2()
        })
        .collect()
}

/// Small sleeping nodes everywhere the tools are not.
fn backdrop(size: Vec2, busy: &[(Pos2, f32)]) -> Vec<Shape> {
    let mut seed = 7u64;
    let mut rnd = move || {
        seed = seed * 16807 % 2147483647;
        seed as f32 / 2147483647.0
    };
    let mut pts: Vec<Pos2> = vec![];
    for _ in 0..900 {
        if pts.len() as f32 >= size.x * size.y / 5200.0 {
            break;
        }
        let p = pos2(rnd() * size.x, rnd() * size.y);
        if busy.iter().all(|b| b.0.distance(p) > b.1) && pts.iter().all(|q| q.distance(p) > 34.0) {
            pts.push(p);
        }
    }
    let mut out = vec![];
    for (i, p) in pts.iter().enumerate() {
        let mut near: Vec<(f32, Pos2)> = pts[i + 1..].iter().map(|q| (q.distance(*p), *q)).filter(|x| x.0 < 92.0).collect();
        near.sort_by(|a, b| a.0.total_cmp(&b.0));
        for (_, q) in near.into_iter().take(2) {
            let line = bow(*p, q, (rnd() - 0.5) * 0.5).into_iter().step_by(3).collect();
            out.push(PathShape::line(line, Stroke::new(1.0_f32, fade(VERDIGRIS, 0.17))).into());
        }
    }
    for p in pts {
        let big = rnd() > 0.88;
        let line = Stroke::new(1.0_f32, fade(VERDIGRIS, if big { 0.42 } else { 0.3 }));
        out.push(epaint::CircleShape { center: p, radius: if big { 6.0 } else { 3.0 }, fill: Color32::from_rgb(10, 21, 22), stroke: line }.into());
    }
    out
}

struct Place {
    at: Pos2,
    r: f32,
    orbit: f32,
}

pub fn show(u: &mut Ui, ui: &mut egui::Ui) {
    let full = ui.max_rect();
    let (w, h) = (full.width(), full.height());
    let now = ui.input(|i| i.time);
    let born = *u.tree.born.get_or_insert(now);
    // Entering a node: the picture grows out of it and fades.
    let mut zoom = None;
    if let Some((v, t)) = u.tree.dive {
        let p = ((now - t) / 0.24).clamp(0.0, 1.0) as f32;
        if p >= 1.0 {
            u.tree.dive = None;
            return u.go(v);
        }
        zoom = Some((v, p * p));
        ui.ctx().request_repaint();
    }
    let age = now - born;
    if age < 2.2 {
        ui.ctx().request_repaint();
    }
    // 0 to 1 for things that appear `delay` seconds after the first picture.
    let kindle = |delay: f64, span: f64| (((age - delay) / span).clamp(0.0, 1.0) as f32).powf(0.6);

    let c = full.center() + vec2(0.0, 4.0);
    let k = (w / 1000.0).min(h / 880.0).clamp(0.5, 1.12);
    let (core, rim) = (80.0 * k, 100.0 * k);
    let ring1 = vec2(w * 0.27, h * 0.285);
    let place = |v: View| -> Place {
        let (_, a, ring, _) = KNOTS.into_iter().find(|x| x.0 == v).unwrap_or(KNOTS[0]);
        let r = if ring == 1 { ring1 } else { vec2(w * 0.40, h * 0.375) };
        let (s, co) = a.to_radians().sin_cos();
        let at = c + vec2(s * r.x, -co * r.y - if ring == 1 { 0.0 } else { 6.0 });
        Place { at, r: if ring == 1 { 33.0 } else { 27.0 } * k, orbit: if ring == 1 { 62.0 } else { 52.0 } * k }
    };

    let mut p = ui.painter().clone();
    if let Some((_, t)) = zoom {
        p.set_opacity(1.0 - t);
    }
    // The transform is applied to every shape at the end, so all of it is drawn on one painter.
    let first = p.add(Shape::Noop);
    radial(&p, full.center(), vec2(w * 0.46, h * 0.42), Color32::from_rgb(0x12, 0x28, 0x2a), VOID, 0.0);
    if u.tree.back.as_ref().is_none_or(|b| b.0 != full.size()) {
        let busy: Vec<(Pos2, f32)> = KNOTS.iter().map(|x| place(x.0)).map(|q| (q.at - full.min.to_vec2() + vec2(0.0, 16.0), q.orbit + 46.0)).chain([(c - full.min.to_vec2(), rim + 30.0)]).collect();
        u.tree.back = Some((full.size(), Arc::new(backdrop(full.size(), &busy))));
    }
    if let Some((_, shapes)) = &u.tree.back {
        p.extend(shapes.iter().cloned().map(|mut s| {
            s.translate(full.min.to_vec2());
            s
        }));
    }
    let oval: Vec<Pos2> = (0..96).map(|i| (i as f32 / 96.0 * std::f32::consts::TAU).sin_cos()).map(|(s, x)| c + vec2(x * ring1.x, s * ring1.y)).collect();
    p.add(PathShape::closed_line(oval, Stroke::new(1.5_f32, LINE)));

    // Things that can be pressed come first, so hovering is known before anything is drawn.
    let live: Vec<(View, Pulse)> = KNOTS.iter().map(|x| (x.0, pulse(u, x.0))).collect();
    let press = |ui: &mut egui::Ui, id: Id, at: Pos2, r: f32, label: &str| {
        let resp = ui.interact(Rect::from_center_size(at, Vec2::splat(r * 2.0)), id, Sense::click());
        name(ui, &resp, label);
        hand(resp)
    };
    let mut go: Option<(View, Option<Go>)> = None;
    let mut hot: Option<View> = None;
    let mut warm: Vec<(View, bool)> = vec![];
    for (v, l) in &live {
        let q = place(*v);
        let r = press(ui, Id::new(("dugum", v)), q.at, q.r, &format!("düğüm {}: {}", v.title(), l.text));
        if r.hovered() || r.has_focus() {
            hot = Some(*v);
        }
        warm.push((*v, r.hovered() || r.has_focus()));
        if r.clicked() {
            go = Some((*v, None));
        }
    }

    // ---- wires ----
    for (i, (v, a, ring, parent)) in KNOTS.into_iter().enumerate() {
        let q = place(v);
        let l = &live[i].1;
        let (s, co) = a.to_radians().sin_cos();
        let from = parent.map_or(c + vec2(s, -co) * rim, |x| place(x).at);
        let mut line = bow(from, q.at, if v == View::Stash { 0.0 } else if i % 2 == 1 { 0.16 } else { -0.16 });
        let grown = kindle(ring as f64 * 0.13, 0.8);
        line.truncate(2 + (grown * (line.len() - 2) as f32) as usize);
        let bright = hot.is_some_and(|h| h == v || KNOTS.iter().any(|x| x.0 == h && x.3 == Some(v)));
        if bright {
            lit_line(&p, line, 4.0, Color32::from_rgb(0xff, 0xe9, 0xc2));
        } else if l.lit {
            lit_line(&p, line, 2.5, AMBER);
        } else {
            p.add(PathShape::line(line, Stroke::new(2.0_f32, AXIS)));
        }
        if !l.sats.is_empty() {
            p.circle_stroke(q.at, q.orbit, Stroke::new(1.5_f32, Color32::from_rgb(0x24, 0x40, 0x3f)));
        }
    }

    // ---- core: how much of the stash has a price ----
    let d = u.d.clone();
    let priced = d.items.iter().filter(|i| i.known != Known::Waiting).count();
    let share = if d.items.is_empty() { 0.0 } else { priced as f32 / d.items.len() as f32 };
    for i in 0..72 {
        let t = i as f32 / 72.0;
        let (s, co) = (t * std::f32::consts::TAU).sin_cos();
        let long = if i % 6 == 0 { 11.0 } else { 6.0 };
        let ends = [7.0, 7.0 + long].map(|x| c + vec2(s, -co) * (core + x * k));
        if t < share {
            p.line_segment(ends, Stroke::new(5.0_f32, fade(AMBER, 0.2)));
            p.line_segment(ends, Stroke::new(2.0_f32, MOLTEN));
        } else {
            p.line_segment(ends, Stroke::new(2.0_f32, AXIS));
        }
    }
    let r = press(ui, Id::new("oz"), c, core, "öz");
    halo(&p, c, core, core + 55.0 * k, fade(AMBER, 0.22));
    p.circle_filled(c, core, Color32::from_rgb(0x0a, 0x09, 0x05));
    radial(&p, c, Vec2::splat(core - 1.0), Color32::from_rgb(0x3a, 0x2c, 0x10), Color32::from_rgb(0x0d, 0x0a, 0x05), 0.24);
    p.circle_stroke(c, core, Stroke::new(2.0_f32, if r.hovered() { Color32::from_rgb(0xff, 0xe9, 0xc2) } else { AMBER }));
    focus_ring(ui, &r, Rect::from_center_size(c, Vec2::splat(core * 2.0)), core);
    let total = worth(d.items.iter());
    // Nothing is counted until a tab is chosen, but the list of tabs loads at the start.
    let counting = d.scope != Scope::Nothing && priced < d.items.len();
    let busy = d.loading || counting;
    let sand = Color32::from_rgb(0xcb, 0xbd, 0x9d);
    let small = (13.0 * k).max(10.5);
    if total > 0.0 {
        p.text(c - vec2(0.0, 29.0 * k), Align2::CENTER_CENTER, if counting { "sayılıyor" } else if busy { "yenileniyor" } else { "stash değerin" }, body(small), sand);
        p.text(c - vec2(0.0, 1.0), Align2::CENTER_CENTER, num(total), display(36.0 * k), MOLTEN);
        p.text(c + vec2(0.0, 27.0 * k), Align2::CENTER_CENTER, "divine", body(small), sand);
        if let Some((by, days)) = growth(&d.worth, &d.league).filter(|g| !busy && g.0.abs() >= 0.05) {
            let line = format!("{}{} · {} gün", if by > 0.0 { "+" } else { "−" }, num(by.abs()), days);
            p.text(c + vec2(0.0, 47.0 * k), Align2::CENTER_CENTER, line, body(small), if by > 0.0 { GOOD } else { BAD });
        }
    } else {
        let (big, line) = match (d.account.is_empty(), d.items.is_empty()) {
            (true, _) => ("Başla", "hesap adını yaz"),
            (_, true) => ("Stash", if d.loading { "sekmeler okunuyor" } else { "sekme bekleniyor" }),
            _ => ("Stash'ini say", "hepsini fiyatla"),
        };
        p.text(c - vec2(0.0, 7.0 * k), Align2::CENTER_CENTER, big, display(23.0 * k), MOLTEN);
        p.text(c + vec2(0.0, 17.0 * k), Align2::CENTER_CENTER, line, body(small), sand);
    }
    if r.clicked() {
        if !d.account.is_empty() && d.scope == Scope::Nothing && !d.items.is_empty() {
            u.app.select(None);
        }
        go = Some((View::Stash, None));
    }

    // ---- nodes, their satellites and names ----
    for (i, (v, _, ring, _)) in KNOTS.into_iter().enumerate() {
        let (q, l) = (place(v), &live[i].1);
        let seen = kindle(0.35 + ring as f64 * 0.13, 0.4);
        let mut p = p.clone();
        p.multiply_opacity(seen);
        let warm = warm[i].1;
        let rad = q.r * if warm { 1.1 } else { 1.0 };
        let line = match (warm, l.alert, l.lit) {
            (true, ..) => Color32::from_rgb(0xff, 0xe9, 0xc2),
            (_, true, _) => BAD,
            (_, _, true) => AMBER,
            _ => AXIS,
        };
        if l.lit || warm {
            glow(&p, q.at, rad, 1.0);
            p.circle_filled(q.at, rad, Color32::from_rgb(0x12, 0x0f, 0x08));
            radial(&p, q.at, Vec2::splat(rad - 5.0), Color32::from_rgb(0x33, 0x28, 0x0f), Color32::from_rgb(0x12, 0x0f, 0x08), 0.0);
        } else {
            p.circle_filled(q.at, rad, Color32::from_rgb(0x0a, 0x16, 0x17));
        }
        p.circle_stroke(q.at, rad - 5.0, Stroke::new(1.0_f32, if l.lit { fade(AMBER, 0.45) } else { LINE }));
        p.circle_stroke(q.at, rad, Stroke::new(2.0_f32, line));
        glyph(&p, v.id(), q.at, rad * 0.92, if warm { Color32::from_rgb(0xff, 0xf3, 0xda) } else if l.lit { MOLTEN } else { INK2 });

        for (n, s) in l.sats.iter().enumerate() {
            let t = (n as f32 + 0.5) / l.sats.len() as f32 * std::f32::consts::TAU;
            let at = q.at + vec2(t.sin(), -t.cos()) * q.orbit;
            let r = s.size * k.max(0.8) / 2.0;
            let resp = press(ui, Id::new(("uydu", v, n)), at, r + 4.0, &format!("uydu {}", s.tip[0]));
            let r = r * if resp.hovered() || resp.has_focus() { 1.5 } else { 1.0 };
            let (fill, rim) = s.colour.unwrap_or((Color32::from_rgb(0x0c, 0x1b, 0x1c), AXIS));
            if s.colour == ON {
                halo(&p, at, r, r + 6.0, fade(AMBER, 0.35));
            }
            p.circle(at, r, fill, Stroke::new(1.5_f32, if resp.hovered() { Color32::WHITE } else { rim }));
            if tip(resp, &s.tip).clicked() {
                go = Some((v, Some(s.go.clone())));
            }
        }
        if l.count > 0 {
            count(&p, q.at + vec2(rad * 0.86, -rad * 0.82), l.count, if l.alert { BAD } else { MOLTEN });
        }

        let title = p.layout_no_wrap(v.title().into(), display(17.0), INK);
        let mut job = text::LayoutJob::default();
        let plain = |c: Color32| text::TextFormat::simple(body(13.0), c);
        job.append(&l.text, 0.0, plain(if l.alert { BAD } else { INK2 }));
        if let Some(s) = l.clock {
            job.append(&format!(" {}", clock(s)), 0.0, plain(MOLTEN));
        }
        job.wrap = text::TextWrapping { max_rows: 1, break_anywhere: true, ..text::TextWrapping::from_wrap_mode_and_width(TextWrapMode::Truncate, 190.0) };
        let info = p.layout_job(job);
        let high = title.size().y + info.size().y;
        let gap = if l.sats.is_empty() { rad + 6.0 * k } else { q.orbit + 10.0 * k };
        // The wire of the topmost node comes from below, so its name goes above.
        let top = if v == View::Stash { q.at.y - gap - high } else { q.at.y + gap };
        for (g, y) in [(title.clone(), top), (info, top + title.size().y)] {
            let x = (q.at.x - g.size().x / 2.0).clamp(full.left() + 4.0, (full.right() - g.size().x - 4.0).max(full.left()));
            // A dark breath behind the letters keeps lines from crossing them.
            let r = Rect::from_min_size(pos2(x, y), g.size());
            p.add(epaint::RectShape::filled(r.expand2(vec2(5.0, 0.0)), 4.0, fade(VOID, 0.75)).with_blur_width(8.0));
            p.galley(pos2(x, y), g, INK);
        }
    }

    if let Some((v, t)) = zoom {
        let (at, grow) = (place(v).at, 1.0 + 4.0 * t);
        let last = p.add(Shape::Noop);
        let turn = emath::TSTransform::new(at.to_vec2() * (1.0 - grow), grow);
        ui.ctx().graphics_mut(|g| g.entry(p.layer_id()).transform_range(first, last, turn));
    }

    let Some((v, more)) = go else { return };
    match more {
        Some(Go::Count(tab)) => {
            u.app.select(Some(&tab));
        }
        Some(Go::Recent(id)) => {
            u.app.check_recent(id);
        }
        Some(Go::Market(n)) => u.market_page.q = n,
        Some(Go::Hidden) => u.filter.list = filter::List::Hidden,
        Some(Go::Act(a)) => u.guide.act = Some(a),
        Some(Go::Copy(t)) => {
            ui.ctx().copy_text(t);
            u.app.lock().say("Arama metni kopyalandı");
            u.refresh();
            return;
        }
        Some(Go::Page) | None => {}
    }
    u.refresh();
    u.tree.dive = Some((v, now));
    ui.ctx().request_repaint();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn growth_over_a_day() {
        let w = |h: u64, league: &str, divine: f64| Worth { at: h * 3600, league: league.into(), divine, items: 1, exalted: 300.0 };
        let all = [w(0, "A", 5.0), w(30, "B", 99.0), w(40, "A", 8.0), w(47, "A", 9.0), w(48, "A", 10.5)];
        assert_eq!(growth(&all, "A"), Some((5.5, 2)));
        assert_eq!((growth(&all, "B"), growth(&all[2..], "A"), growth(&[], "A")), (None, None, None));
    }
}
