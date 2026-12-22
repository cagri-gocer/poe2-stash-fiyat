//! Ana ekran: hideout. Her araç odada bir nesne; ışığı canlı veriye göre yanar, üzerine
//! gelince neler olduğunu söyler, tıklayınca içine girilir.

use super::art::{self, Scene, ASPECT, LAMPS};
use super::kit::*;
use super::{ago, count, filter, guide, pins, Live, Ui, View};
use crate::actions::Judged;
use crate::app::{Scope, Worth};
use crate::data;
use crate::lang::t;
use crate::report::Known;
use egui::epaint::PathShape;
use egui::*;

#[derive(Default)]
pub struct Page {
    /// When the hideout was first drawn, for lighting up.
    born: Option<f64>,
    /// The thing being entered and since when.
    dive: Option<(View, f64)>,
    /// The thing whose card is open, and where the card is.
    open: Option<(View, Rect)>,
    scene: Scene,
}

/// What pressing a line of the card does besides opening the page.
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

/// One live thing of a tool: a name, a value and more words.
struct Sat {
    /// `None`: asleep.
    colour: Option<Color32>,
    tip: Vec<String>,
    go: Go,
}

/// Live state of one tool: lit, a line of text, how much waits, its things.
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

const ON: Option<Color32> = Some(MOLTEN);
const RED: Option<Color32> = Some(BAD);
const GREEN: Option<Color32> = Some(GOOD);

fn sat(colour: Option<Color32>, tip: Vec<String>, go: Go) -> Sat {
    Sat { colour, tip, go }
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
            let sats = tabs.iter().take(12).map(|(i, tab)| {
                let value = worth(d.items_of(*i));
                let left = d.items_of(*i).filter(|i| i.known == Known::Waiting).count();
                let state = match left {
                    0 => format!("{} divine", num(value)),
                    n if n == tab.count => t("Sayılmadı, tıkla say", "Not counted, click to count").into(),
                    _ => tf!("{} divine, sayım sürüyor", "{} divine, still counting", num(value)),
                };
                sat(if left < tab.count { ON } else { None }, vec![tab.name.clone(), state, tf!("{} eşya", "{} items", tab.count)], Go::Count(tab.name.clone()))
            });
            let text = if d.account.is_empty() { t("Hesap adını yaz", "Enter your account").into() } else { tf!("{} sekme, {} eşya", "{} tabs, {} items", tabs.len(), whole(d.items.len() as f64)) };
            Pulse { lit: d.items.iter().any(|i| i.total.is_some()), text, sats: sats.collect(), ..Default::default() }
        }
        View::Check => {
            let sats = d.recent.iter().take(8).map(|x| {
                let c = rarity(x.rarity);
                let value = x.divine.map_or(t("fiyat bulunamadı", "no price found").into(), |v| price(Some(v), d));
                sat(Some(c), vec![x.name.clone(), value, since(ago(x.at))], Go::Recent(x.id))
            });
            let text = match d.recent.first() {
                Some(r) => r.name.clone() + &r.divine.map_or(String::new(), |v| format!(", {}", price(Some(v), d))),
                None if d.prefs.tus_fiyat.is_empty() => t("Metin yapıştır", "Paste an item").into(),
                None => d.prefs.tus_fiyat.clone(),
            };
            Pulse { lit: !d.recent.is_empty(), text, sats: sats.collect(), ..Default::default() }
        }
        View::Market => {
            let entries = u.market.as_ref().map_or(&[][..], |m| &m.entries);
            let mut movers: Vec<_> = entries.iter().filter(|e| e.base.is_none() && e.volume > 200.0 && e.divine * d.exalted > 1.0).filter_map(|e| Some((e, e.change?))).collect();
            movers.sort_by(|a, b| b.1.abs().total_cmp(&a.1.abs()));
            let sats = movers.iter().take(8).map(|(e, c)| {
                let tip = vec![e.name.clone(), apiece(e.divine, d.exalted), tf!("7 günde {}{}%", "{}{}% in 7 days", if *c > 0.0 { "+" } else { "" }, whole(*c))];
                sat(if *c > 0.0 { GREEN } else { RED }, tip, Go::Market(e.name.clone()))
            });
            let rung = d.prefs.alarmlar.iter().filter(|a| a.caldi.is_some()).count();
            let text = if rung > 0 { if rung == 1 { t("1 fiyat alarmı çaldı", "1 price alarm rang").into() } else { tf!("{rung} fiyat alarmı çaldı", "{rung} price alarms rang") } } else if d.ready { format!("1 div = {} ex", num(d.exalted)) } else { t("Yükleniyor", "Loading").into() };
            Pulse { lit: d.ready, count: rung, text, sats: sats.collect(), ..Default::default() }
        }
        View::Trades => {
            let open: Vec<_> = d.trades.iter().filter(|t| !t.done).collect();
            let sats = open.iter().rev().take(10).rev().map(|o| sat(if o.incoming { ON } else { None }, vec![o.item.clone(), o.price.clone(), o.player.clone()], Go::Page));
            let text = if open.is_empty() { t("Bekleyen yok", "Nobody waiting").into() } else { {
                // The badge counts only those waiting for the player.
                let n = open.iter().filter(|t| t.incoming).count();
                match (n, open.len() - n) {
                    (n, 0) => tf!("{n} gelen", "{n} incoming"),
                    (0, m) => tf!("{m} giden", "{m} outgoing"),
                    (n, m) => tf!("{n} gelen, {m} giden", "{n} incoming, {m} outgoing"),
                }
            } };
            Pulse { lit: !open.is_empty(), count: open.iter().filter(|t| t.incoming).count(), text, sats: sats.collect(), ..Default::default() }
        }
        View::Maps => {
            let (runs, pace) = super::maps::sitting(&u.maps);
            let last = &runs[runs.len().saturating_sub(16)..];
            let sats = last.iter().rev().map(|r| {
                let end = if r.deaths > 0 { tf!("{} ölüm", "{} deaths", r.deaths) } else { tf!("seviye {}", "level {}", r.level) };
                sat(if r.deaths > 0 { RED } else { ON }, vec![r.name.clone(), clock(r.secs), end], Go::Page)
            });
            let running = u.maps.running.filter(|_| u.maps.playing);
            let text = match (&running, &u.maps.zone) {
                (Some((i, _)), _) if u.maps.runs.get(*i).is_some() => u.maps.runs[*i].name.clone(),
                _ if !runs.is_empty() => tf!("{} harita, {} / saat", "{} maps, {} / hour", runs.len(), num(pace)),
                _ => t("Oyun günlüğünden sayar", "Counts from the game log").into(),
            };
            Pulse { lit: !last.is_empty(), text, clock: running.map(|r| r.1), sats: sats.collect(), ..Default::default() }
        }
        View::Filter => {
            let lost = hidden(u);
            let text = match (&u.audit, &lost) {
                (Some(Err(e)), _) if e.contains("Belgeler") || e.contains("Documents") => t("Oyun klasörü bulunamadı", "Game folder not found").into(),
                (Some(Err(_)), _) => t("Okunamadı", "Could not be read").into(),
                (Some(Ok(a)), _) if a.files.is_empty() => t("Filtre bulunamadı", "No filter found").into(),
                (_, None) => t("Denetleniyor", "Checking").into(),
                (_, Some(l)) if l.is_empty() => t("Değerli her şey görünüyor", "Everything valuable shows").into(),
                (_, Some(l)) => tf!("{} değerli eşya gizli", "{} valuables hidden", l.len()),
            };
            let lost = lost.map(|l| (l.len(), l));
            let n = lost.as_ref().map_or(0, |l| l.0);
            let sats = lost.iter().flat_map(|l| l.1.iter().take(10)).map(|e| {
                sat(RED, vec![e.name.clone(), format!("{} ex", num(e.divine * d.exalted)), t("filtren yerde göstermiyor", "your filter does not show it").into()], Go::Hidden)
            });
            Pulse { lit: lost.is_some() && n == 0, count: n, alert: n > 0, text, sats: sats.collect(), ..Default::default() }
        }
        View::Regex => {
            let (saved, marks) = (&u.kept.searches, u.kept.marks.no.len());
            let sats = saved.iter().take(10).map(|a| sat(ON, vec![a.ad.clone(), a.metin.chars().take(40).collect(), t("Tıkla, kopyala", "Click to copy").into()], Go::Copy(a.metin.clone())));
            let text = match (saved.len(), marks) {
                (0, 0) => t("Waystone, tablet, satıcı", "Waystones, tablets, vendors").into(),
                (0, n) => tf!("{n} istenmeyen mod", "{n} unwanted mods"),
                (n, _) => tf!("{n} kayıtlı arama", "{n} saved searches"),
            };
            Pulse { lit: saved.len() + marks > 0, text, sats: sats.collect(), ..Default::default() }
        }
        View::Guide => {
            let done = |z: &str| u.kept.rewards.iter().any(|r| r == z);
            let sats = guide::rewards().map(|(z, what, how)| {
                let act = z[1..2].parse().unwrap_or(1);
                let area = data::tables().areas.get(z).map_or("", |a| &a.0);
                sat(if done(z) { ON } else { None }, vec![what.to_string(), tf!("{area}, perde {act}", "{area}, act {act}"), how.to_string()], Go::Act(act))
            });
            Pulse { lit: !u.kept.rewards.is_empty(), text: tf!("{} / {} kalıcı ödül", "{} / {} permanent rewards", u.kept.rewards.len(), guide::rewards().len()), sats: sats.collect(), ..Default::default() }
        }
        View::Notes => {
            let all = pins::all();
            let sats = all.iter().take(7).map(|n| sat(if super::hud::place(&pins::Pin::of(n.clone())).on { GREEN } else { ON }, vec![n.title(), n.klasor.clone()], Go::Page));
            let text = if all.is_empty() { t("Boş", "Empty").into() } else { tf!("{} not", "{} notes", all.len()) };
            Pulse { lit: !all.is_empty(), text, sats: sats.collect(), ..Default::default() }
        }
        View::Search => Pulse { text: t("Sitede ara, kaydet, izle", "Search, save and watch").into(), ..Default::default() },
        View::Clips => {
            let look = u.app.replay.look();
            let (word, _, _) = super::clips::state(&look.state);
            let clips = look.library.clips.iter().map(|c| {
                let what = if c.name.is_empty() { &c.map } else { &c.name };
                sat(if c.why == crate::replay::Why::Olum { RED } else { ON }, vec![what.clone(), when(c.at)], Go::Page)
            });
            Pulse {
                lit: matches!(look.state, crate::replay::State::Recording(_)),
                alert: matches!(look.state, crate::replay::State::Problem(_)),
                text: word,
                sats: clips.collect(),
                ..Default::default()
            }
        }
        _ => Pulse { lit: true, text: tf!("{}, sv {}", "{}, ilvl {}", u.kept.mods.group, u.kept.mods.ilvl), ..Default::default() },
    }
}

/// Text with a dark breath behind it, so it reads over the picture.
fn over(p: &Painter, at: Pos2, align: Align2, s: &str, font: FontId, c: Color32) -> Rect {
    let g = p.layout_no_wrap(s.into(), font, c);
    let r = align.anchor_size(at, g.size());
    p.add(epaint::RectShape::filled(r.expand2(vec2(6.0, 0.0)), 6.0, fade(VOID, 0.72)).with_blur_width(9.0));
    p.galley(r.min, g, c);
    r
}

pub fn show(u: &mut Ui, ui: &mut egui::Ui) {
    let full = ui.max_rect();
    let now = ui.input(|i| i.time);
    let born = *u.home.born.get_or_insert(now);
    // Going to a thing: the picture grows out of it and fades.
    let mut zoom = None;
    if let Some((v, since)) = u.home.dive {
        let p = ((now - since) / 0.26).clamp(0.0, 1.0) as f32;
        if p >= 1.0 || crate::window::calm() {
            (u.home.dive, u.home.open) = (None, None);
            return u.go(v);
        }
        zoom = Some((v, p * p));
        ui.ctx().request_repaint();
    }

    // The picture takes the width; what is left below shows the day.
    let (w, h) = (full.width(), full.height());
    let high = (w / ASPECT).min(h);
    let day = h - high >= 118.0;
    let high = if day { high } else { h };
    let size = vec2(high * ASPECT, high).min(vec2(w.max(high * ASPECT), h));
    let pic = Rect::from_min_size(pos2(full.center().x - size.x / 2.0, full.top()), size);
    let spot = |v: Vec2| pic.min + v * pic.size();

    let live: Vec<(View, Pulse)> = View::ALL.into_iter().filter(|v| art::place(*v).is_some()).map(|v| (v, pulse(u, v))).collect();

    // What can be pressed comes first, so hovering is known before anything is drawn.
    let mut go: Option<(View, Option<Go>)> = None;
    let mut hot: Option<View> = None;
    for (v, l) in &live {
        let Some(q) = art::place(*v) else { continue };
        let r = q.r * pic.width();
        let area = Rect::from_center_size(spot(q.at), vec2(r * 1.7, (q.foot - q.head) * pic.height()).max(Vec2::splat(r * 1.4)));
        let resp = ui.interact(area, Id::new(("nesne", v)), Sense::click());
        name(ui, &resp, &format!("nesne {}: {}", v.title(), l.text));
        let resp = hand(resp);
        if resp.hovered() || resp.has_focus() {
            hot = Some(*v);
        }
        if resp.clicked() {
            go = Some((*v, None));
        }
    }
    // The card stays while the pointer is on it or on the way there.
    if hot.is_none() {
        let at = ui.input(|i| i.pointer.hover_pos());
        hot = u.home.open.filter(|(_, r)| at.is_some_and(|p| r.expand(16.0).contains(p))).map(|o| o.0);
    }
    if hot != u.home.open.map(|o| o.0) {
        u.home.open = hot.map(|v| (v, Rect::NOTHING));
    }

    let d = u.d.clone();
    let priced = d.items.iter().filter(|i| i.known != Known::Waiting).count();
    let share = if d.items.is_empty() { 0.0 } else { priced as f32 / d.items.len() as f32 };
    let mut light = [0.0; LAMPS + 1];
    light[0] = if hot.is_some() { 0.75 } else { 1.0 };
    for (v, l) in &live {
        let Some(q) = art::place(*v) else { continue };
        let base = match v {
            View::Stash => 0.45 + 0.6 * share,
            _ if l.alert || l.count > 0 => 1.1,
            _ if l.lit => 0.85,
            _ => 0.4,
        };
        light[q.lamp + 1] = if hot == Some(*v) { 1.55 } else if hot.is_some() { base * 0.55 } else { base };
    }

    // The introduction lights the lamps a few at a time.
    let part = super::intro::light(u);
    if part < 1.0 {
        hot = None;
        light.iter_mut().enumerate().for_each(|(i, l)| *l *= if i as f32 <= part * LAMPS as f32 { 1.0 } else if i == 0 { 0.6 } else { 0.03 });
    }

    let mut p = ui.painter().with_clip_rect(full);
    if let Some((_, t)) = zoom {
        p.set_opacity(1.0 - t);
    }
    // The zoom is applied to every shape at the end, so all of it is drawn on one painter.
    let first = p.add(Shape::Noop);
    u.home.scene.paint(ui, &p, pic, &light);

    // ---- names ----
    let small = pic.width() < 760.0;
    let seen = (((now - born - 0.5) / 0.7).clamp(0.0, 1.0) as f32).powf(0.7);
    let seen = if crate::window::calm() { 1.0 } else { seen };
    if seen < 1.0 {
        ui.ctx().request_repaint();
    }
    {
        let mut p = p.clone();
        p.multiply_opacity(seen);
        // From the back to the front; a name that would touch another one steps down.
        let mut order: Vec<_> = live.iter().filter(|_| part >= 1.0).filter_map(|(v, l)| Some((v, l, art::place(*v)?))).collect();
        order.sort_by(|a, b| a.2.foot.total_cmp(&b.2.foot));
        let mut taken: Vec<Rect> = vec![];
        for (v, l, q) in order {
            let warm = hot == Some(*v);
            let c = art::accent(*v);
            let x = spot(q.at).x;
            let two = !small && (l.alert || l.count > 0 || l.clock.is_some() || *v == View::Stash);
            let font = display(if small { 13.5 } else { 17.0 });
            let mut size = p.layout_no_wrap(v.title().into(), font.clone(), INK).size() + vec2(4.0, 0.0);
            if two {
                let line = p.layout_no_wrap(l.text.chars().take(26).collect(), body(12.0), INK).size();
                size = vec2(size.x.max(line.x), size.y + line.y);
            }
            let mut y = pic.top() + q.foot * pic.height();
            let room = |y: f32| Rect::from_min_size(pos2(x - size.x / 2.0, y), size);
            while let Some(o) = taken.iter().find(|o| o.intersects(room(y))) {
                y = o.bottom() + 1.0;
            }
            taken.push(room(y));
            let r = over(&p, pos2(x, y), Align2::CENTER_TOP, v.title(), font, if warm { c } else { INK });
            // Only what matters now has a second line; the rest tells it when pointed at.
            if two || (warm && !small) {
                let mut line = l.text.clone();
                if let Some(s) = l.clock {
                    line = format!("{line} {}", clock(s));
                }
                if line.chars().count() > 26 {
                    line = line.chars().take(25).chain(['…']).collect();
                }
                over(&p, pos2(x, r.bottom() - 1.0), Align2::CENTER_TOP, &line, body(12.0), if l.alert { BAD } else { INK2 });
            }
            // The line below already says how many.
            if l.count > 0 && small {
                count(&p, pos2(r.right() + 10.0, r.center().y), l.count, if l.alert { BAD } else { c });
            }
        }
    }

    // ---- the big number ----
    let total = worth(d.items.iter());
    let counting = d.scope != Scope::Nothing && priced < d.items.len();
    let k = (pic.width() / 1000.0).clamp(0.62, 1.1);
    let at = pos2(full.left() + 26.0, full.top() + 18.0);
    let head = Rect::from_min_size(at - vec2(8.0, 6.0), vec2(300.0, 116.0) * k);
    let resp = ui.interact(head, Id::new("deger"), Sense::click());
    name(ui, &resp, "değer");
    let resp = hand(resp);
    let (label, big, unit) = if total > 0.0 {
        let l = if counting { t("sayılıyor", "counting") } else if d.loading { t("yenileniyor", "refreshing") } else { t("stash değerin", "your stash is worth") };
        (l, num(total), "div")
    } else {
        match (d.account.is_empty(), d.items.is_empty()) {
            (true, _) => (t("hesap adını yaz, başlayalım", "enter your account name to begin"), t("Başla", "Begin").into(), ""),
            (_, true) if d.loading => (t("sekmeler okunuyor", "reading your tabs"), "Stash".to_string(), ""),
            (_, true) => (t("public sekme bekleniyor", "waiting for a public tab"), "Stash".into(), ""),
            _ => (t("hepsini fiyatla", "price everything"), t("Stash'ini say", "Count your stash").into(), ""),
        }
    };
    p.text(at, Align2::LEFT_TOP, label, body(13.0), INK2);
    let g = p.layout_no_wrap(big, display(if unit.is_empty() { 34.0 } else { 58.0 } * k), if resp.hovered() { Color32::from_rgb(0xff, 0xee, 0xcc) } else { MOLTEN });
    let y = at.y + 13.0;
    let end = at + g.size();
    p.galley(pos2(at.x, y), g, MOLTEN);
    if !unit.is_empty() {
        p.text(pos2(end.x + 8.0, end.y - 4.0 * k), Align2::LEFT_BOTTOM, unit, display(22.0 * k), AMBER);
    }
    let mut y = end.y + 16.0;
    if counting {
        let bar = Rect::from_min_size(pos2(at.x + 1.0, y), vec2(180.0 * k, 3.0));
        p.rect_filled(bar, 1.5, LINE);
        p.rect_filled(Rect::from_min_size(bar.min, vec2(bar.width() * share, 3.0)), 1.5, MOLTEN);
        p.text(pos2(bar.right() + 8.0, bar.center().y), Align2::LEFT_CENTER, format!("{priced} / {}", d.items.len()), body(12.0), INK2);
        y += 12.0;
    }
    if let Some((by, days)) = growth(&d.worth, &d.league).filter(|g| !counting && g.0.abs() >= 0.05) {
        let line = tf!("{}{} div · son {} günde", "{}{} div · last {} days", if by > 0.0 { "+" } else { "−" }, num(by.abs()), days);
        p.text(pos2(at.x, y), Align2::LEFT_TOP, line, body(13.0), if by > 0.0 { GOOD } else { BAD });
    }
    focus_ring(ui, &resp, head, 4.0);
    if resp.clicked() {
        if !d.account.is_empty() && d.scope == Scope::Nothing && !d.items.is_empty() {
            u.app.select(None);
        }
        go = Some((View::Stash, None));
    }

    if day {
        let at = Rect::from_min_max(pos2(full.left(), pic.bottom() - 6.0), full.max).shrink2(vec2(18.0, 10.0));
        let n = today(u, ui, &p, at, counting);
        go = go.or(n);
    }

    // ---- the open card ----
    if let (Some(v), None) = (hot, zoom) {
        if let (Some(q), Some((_, l))) = (art::place(v), live.iter().find(|x| x.0 == v)) {
            if let Some(g) = card(u, ui, v, l, spot(q.at), q.r * pic.width(), full) {
                go = Some((v, Some(g)));
            }
        }
    }

    if let Some((v, t)) = zoom {
        let at = art::place(v).map_or(full.center(), |q| spot(q.at));
        let grow = 1.0 + 2.6 * t;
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
        Some(Go::Copy(text)) => {
            ui.ctx().copy_text(text);
            u.app.lock().say(t("Arama metni kopyalandı", "Search text copied"));
            u.refresh();
            return;
        }
        Some(Go::Page) | None => {}
    }
    u.refresh();
    u.home.dive = Some((v, now));
    ui.ctx().request_repaint();
}

/// What a tool has to say, beside its thing. Gives back the pressed line.
fn card(u: &mut Ui, ui: &mut egui::Ui, v: View, l: &Pulse, at: Pos2, r: f32, full: Rect) -> Option<Go> {
    let c = art::accent(v);
    let wide = 268.0;
    let left = if at.x < full.center().x + 1.0 { at.x + r + 14.0 } else { at.x - r - 14.0 - wide };
    let rows = l.sats.len().min(7);
    let high = 66.0 + rows as f32 * 25.0;
    let top = (at.y - high / 2.0).clamp(full.top() + 8.0, (full.bottom() - high - 8.0).max(full.top() + 8.0));
    let left = left.clamp(full.left() + 8.0, (full.right() - wide - 8.0).max(full.left()));
    let mut go = None;
    let area = Area::new(Id::new("nesne karti")).order(Order::Foreground).fixed_pos(pos2(left, top)).constrain(false).fade_in(false);
    let out = area.show(ui.ctx(), |ui| {
        ui.set_width(wide);
        plaque(ui, Margin { left: 14, right: 12, top: 11, bottom: 11 }, fade(hex(0x0b0c0d), 0.96), Some(c), |ui| {
            ui.spacing_mut().item_spacing.y = 1.0;
            text(ui, v.title(), 19.0, c);
            let line = l.clock.map_or(l.text.clone(), |s| format!("{} {}", l.text, clock(s)));
            text(ui, line, 13.0, if l.alert { BAD } else { INK2 });
            if rows > 0 {
                ui.add_space(6.0);
            }
            for s in l.sats.iter().take(rows) {
                let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 24.0), Sense::click());
                name(ui, &resp, &format!("kart {}", s.tip[0]));
                let on = resp.hovered() || resp.has_focus();
                let p = ui.painter();
                if on {
                    p.rect_filled(r.expand2(vec2(5.0, 0.0)), 2.0, fade(c, 0.14));
                }
                p.circle_filled(pos2(r.left() + 4.0, r.center().y), 3.5, s.colour.unwrap_or(AXIS));
                let value = s.tip.get(1).cloned().unwrap_or_default();
                let g = p.layout(value, body(12.5), if on { INK } else { INK2 }, 150.0);
                let from = r.right() - g.size().x;
                p.galley(pos2(from, r.center().y - g.size().y / 2.0), g, INK2);
                let mut job = text::LayoutJob::simple_singleline(s.tip[0].clone(), body(13.0), INK);
                job.wrap = text::TextWrapping::truncate_at_width((from - r.left() - 22.0).max(40.0));
                let g = p.layout_job(job);
                p.galley(pos2(r.left() + 14.0, r.center().y - g.size().y / 2.0), g, INK);
                let resp = hand(resp);
                let resp = if s.tip.len() > 2 { tip(resp, &[s.tip[0].clone(), s.tip[2].clone()]) } else { resp };
                if resp.clicked() {
                    go = Some(s.go.clone());
                }
            }
        });
    });
    u.home.open = Some((v, out.response.rect.union(Rect::from_center_size(at, Vec2::splat(r * 1.4)))));
    go
}

/// The strip below the picture: how the day went.
fn today(u: &Ui, ui: &mut egui::Ui, p: &Painter, r: Rect, counting: bool) -> Option<(View, Option<Go>)> {
    let d = &u.d;
    let mut go = None;
    let n = if r.width() < 760.0 { 2 } else { 3 };
    let gap = 26.0;
    let w = (r.width() - gap * (n - 1) as f32) / n as f32;
    let rows = ((r.height() - 34.0) / 24.0).floor().clamp(1.0, 6.0) as usize;
    for i in 0..n {
        let c = Rect::from_min_size(pos2(r.left() + (w + gap) * i as f32, r.top()), vec2(w, r.height()));
        let v = [View::Stash, View::Maps, View::Market][i];
        let title = [t("Servetin", "Your wealth"), t("Bu oturum", "This session"), t("En çok oynayanlar", "Biggest movers")][i];
        let resp = ui.interact(c, Id::new(("bugun", i)), Sense::click());
        name(ui, &resp, &format!("bugün {title}"));
        let resp = hand(resp);
        let tone = art::accent(v);
        p.text(c.min, Align2::LEFT_TOP, title, display(16.0), if resp.hovered() { tone } else { INK });
        p.hline(c.x_range(), c.top() + 24.0, Stroke::new(1.0_f32, if resp.hovered() { tone } else { LINE }));
        let line = |k: usize, name: &str, value: &str, ink: Color32| {
            let y = c.top() + 43.0 + 24.0 * k as f32;
            let g = p.layout_no_wrap(value.into(), body(13.0), ink);
            let from = c.right() - g.size().x;
            p.galley(pos2(from, y - g.size().y / 2.0), g, ink);
            let mut job = text::LayoutJob::simple_singleline(name.into(), body(13.0), INK2);
            job.wrap = text::TextWrapping::truncate_at_width((from - c.left() - 8.0).max(30.0));
            let g = p.layout_job(job);
            p.galley(pos2(c.left(), y - g.size().y / 2.0), g, INK2);
        };
        match i {
            0 => {
                let mine: Vec<f64> = d.worth.iter().filter(|x| x.league == d.league).map(|x| x.divine).collect();
                let mine = &mine[mine.len().saturating_sub(60)..];
                let (lo, hi) = mine.iter().fold((f64::MAX, 0.0f64), |a, x| (a.0.min(*x), a.1.max(*x)));
                if mine.len() < 3 {
                    line(0, t("Stash'ini saydıkça çizgisi burada büyür", "Count your stash and its curve grows here"), "", INK2);
                } else {
                    let g = Rect::from_min_max(pos2(c.left(), c.top() + 34.0), pos2(c.right() - 54.0, (c.top() + 34.0 + 24.0 * rows as f32).min(c.bottom())));
                    let at = |(i, x): (usize, &f64)| pos2(g.left() + g.width() * i as f32 / (mine.len() - 1) as f32, g.bottom() - g.height() * ((x - lo) / (hi - lo).max(0.01)) as f32);
                    let line: Vec<Pos2> = mine.iter().enumerate().map(at).collect();
                    let end = line[line.len() - 1];
                    p.add(PathShape::line(line, Stroke::new(2.0_f32, MOLTEN)));
                    p.circle_filled(end, 3.5, MOLTEN);
                    if !counting {
                        p.text(end + vec2(8.0, 0.0), Align2::LEFT_CENTER, num(mine[mine.len() - 1]), body(13.0), INK);
                    } else {
                        // The big number above is of a count still going on.
                        p.text(pos2(c.right(), c.top() + 3.0), Align2::RIGHT_TOP, tf!("son tam sayım: {} div", "last full count: {} div", num(mine[mine.len() - 1])), body(12.5), INK2);
                    }
                }
            }
            1 => {
                let (runs, pace) = super::maps::sitting(&u.maps);
                let deaths: u32 = runs.iter().map(|r| r.deaths).sum();
                let secs = runs.last().map_or(0, |l| l.start + l.secs - runs[0].start);
                let all = [
                    (t("Harita", "Maps"), runs.len().to_string()),
                    (t("Saatte", "Per hour"), num(pace)),
                    (t("Süre", "Time"), clock(secs)),
                    (t("Ölüm", "Deaths"), deaths.to_string()),
                ];
                for (k, (a, b)) in all.iter().take(rows).enumerate() {
                    line(k, a, b, if k == 3 && deaths > 0 { BAD } else { INK });
                }
            }
            _ => {
                let l = pulse(u, View::Market);
                for (k, s) in l.sats.iter().take(rows).enumerate() {
                    line(k, &s.tip[0], &s.tip[2], s.colour.unwrap_or(INK));
                }
            }
        }
        if resp.clicked() {
            go = Some((v, None));
        }
    }
    go
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn growth_over_a_day() {
        let w = |h: u64, league: &str, divine: f64| Worth { at: h * 3600, league: league.into(), divine, items: 1, exalted: 300.0, tabs: vec![] };
        let all = [w(0, "A", 5.0), w(30, "B", 99.0), w(40, "A", 8.0), w(47, "A", 9.0), w(48, "A", 10.5)];
        assert_eq!(growth(&all, "A"), Some((5.5, 2)));
        assert_eq!((growth(&all, "B"), growth(&all[2..], "A"), growth(&[], "A")), (None, None, None));
    }
}
