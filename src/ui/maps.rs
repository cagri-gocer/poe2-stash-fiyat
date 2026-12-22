//! Harita sayacı: süreler, hız, ölümler; hepsi oyunun günlüğünden.

use super::kit::*;
use super::{hud, Ui};
use crate::actions::Maps;
use crate::lang::t;
use crate::log::Run;
use egui::*;
use std::collections::BTreeMap;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
enum Span {
    #[default]
    Sitting,
    Day,
    Week,
    All,
}

#[derive(Default)]
pub struct Page {
    span: Span,
}

/// Shorter visits are misclicks.
const SHORTEST: i64 = 20;
/// A pause this long starts a new sitting.
const PAUSE: i64 = 2 * 3600;

/// Maps grouped by sitting, oldest first; the running one counts up to now.
pub fn sittings(m: &Maps) -> Vec<Vec<Run>> {
    let mut out: Vec<Vec<Run>> = vec![];
    for (i, r) in m.runs.iter().enumerate() {
        let secs = m.running.filter(|x| x.0 == i).map_or(r.secs, |x| x.1);
        if secs < SHORTEST {
            continue;
        }
        let mut r = r.clone();
        r.secs = secs;
        let goes_on = out.last().and_then(|s| s.last()).is_some_and(|p| r.start - p.start - p.secs < PAUSE);
        if goes_on { out.last_mut().unwrap().push(r) } else { out.push(vec![r]) }
    }
    out
}

/// The latest sitting and its maps per hour.
pub fn sitting(m: &Maps) -> (Vec<Run>, f64) {
    let list = sittings(m).pop().unwrap_or_default();
    let secs = list.last().map_or(0, |l| l.start + l.secs - list[0].start);
    let pace = if secs > 0 { list.len() as f64 * 3600.0 / secs as f64 } else { 0.0 };
    (list, pace)
}

fn end(r: &Run) -> i64 {
    r.start + r.secs
}

/// The sittings inside a span of time, without what lies before it.
fn within(all: Vec<Vec<Run>>, span: Span, now: i64) -> Vec<Vec<Run>> {
    let today = now.div_euclid(86400) * 86400;
    let from = match span {
        Span::Sitting => return all.into_iter().last().into_iter().collect(),
        Span::Day => today,
        Span::Week => today - 6 * 86400,
        Span::All => i64::MIN,
    };
    all.into_iter().map(|s| s.into_iter().filter(|r| r.start >= from).collect::<Vec<_>>()).filter(|s| !s.is_empty()).collect()
}

/// Seconds from the first to the last moment of every sitting.
fn lasted(all: &[Vec<Run>]) -> i64 {
    all.iter().map(|s| s.iter().map(end).max().unwrap_or(0) - s[0].start).sum()
}

const RED: Color32 = Color32::from_rgb(0xc9, 0x57, 0x4b);
const HIGH: f32 = 132.0;
/// Room for the words under a chart.
const FOOT: f32 = 20.0;

/// An empty chart: its place and the height of its ground line.
fn ground(ui: &mut egui::Ui) -> (Rect, f32) {
    ui.add_space(4.0);
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), HIGH), Sense::hover());
    let y = r.bottom() - FOOT;
    ui.painter().hline(r.x_range(), y, Stroke::new(1.0_f32, AXIS));
    (r, y)
}

/// A bar that explains itself; the whole column above it reacts to the pointer.
fn bar(ui: &mut egui::Ui, id: Id, chart: Rect, bar: Rect, c: Color32, lines: &[String]) {
    let reach = Rect::from_x_y_ranges(bar.x_range(), chart.top()..=bar.bottom());
    let resp = ui.interact(reach, id, Sense::hover());
    ui.painter().rect_filled(bar, CornerRadius { nw: 2, ne: 2, sw: 0, se: 0 }, if resp.hovered() { c.lerp_to_gamma(INK, 0.35) } else { c });
    tip(resp, lines);
}

/// Seconds of a full bar. A map left open over dinner must not flatten all the others.
pub fn tallest(list: &[Run]) -> i64 {
    let mut all: Vec<i64> = list.iter().map(|r| r.secs).collect();
    all.sort();
    all.last().copied().unwrap_or(1).min(all.get(all.len() / 2).map_or(1, |m| m * 4)).max(1)
}

/// Each map where it happened in time: height is how long it took.
fn timeline(ui: &mut egui::Ui, list: &[Run]) {
    let (r, floor) = ground(ui);
    let (a, b) = (list[0].start, list.iter().map(end).max().unwrap_or(0));
    let most = tallest(list) as f32;
    let x = |t: i64| r.left() + (t - a) as f32 / (b - a).max(1) as f32 * r.width();
    for m in list {
        let high = ((m.secs as f32 / most).min(1.0) * (floor - r.top() - 14.0)).max(3.0);
        let wide = (x(end(m)) - x(m.start) - 1.5).max(3.0);
        let place = Rect::from_min_max(pos2(x(m.start), floor - high), pos2(x(m.start) + wide, floor));
        let died = if m.deaths > 0 { format!("{} ölüm", m.deaths) } else { String::new() };
        let lines = [m.name.clone(), format!("{}, seviye {}", clock(m.secs), m.level), died];
        bar(ui, ui.id().with(("harita", m.start)), r, place, if m.deaths > 0 { RED } else { VERDIGRIS }, &lines);
    }
    ui.painter().text(r.left_bottom(), Align2::LEFT_BOTTOM, hour(a), body(12.0), INK2);
    ui.painter().text(r.right_bottom(), Align2::RIGHT_BOTTOM, hour(b), body(12.0), INK2);
    muted(ui, "Her çubuk bir harita: yüksekliği süresi, kırmızı olanlarda öldün.");
}

/// Maps per day.
fn calendar(ui: &mut egui::Ui, list: &[Run], now: i64) {
    let (r, floor) = ground(ui);
    let mut days: BTreeMap<i64, u32> = BTreeMap::new();
    list.iter().for_each(|r| *days.entry(r.start.div_euclid(86400)).or_default() += 1);
    let first = *days.keys().next().unwrap_or(&0);
    let n = (now.div_euclid(86400).max(*days.keys().last().unwrap_or(&0)) - first + 1) as usize;
    let most = days.values().copied().max().unwrap_or(1) as f32;
    let step = r.width() / n as f32;
    let left = |i: usize| r.left() + step * (i as f32 + 0.15);
    for (d, c) in &days {
        let i = (d - first) as usize;
        let high = *c as f32 / most * (floor - r.top() - 20.0);
        let wide = (step * 0.7).clamp(1.0, 60.0);
        let place = Rect::from_min_max(pos2(left(i), floor - high), pos2(left(i) + wide, floor));
        bar(ui, ui.id().with(("gün", d)), r, place, VERDIGRIS, &[day(d * 86400), format!("{c} harita")]);
        if n <= 14 {
            ui.painter().text(place.center_top() - vec2(0.0, 3.0), Align2::CENTER_BOTTOM, c, body(12.0), INK2);
        }
    }
    for i in (0..n).step_by(n.div_ceil(8)) {
        let g = ui.painter().layout_no_wrap(day((first + i as i64) * 86400), body(12.0), INK2);
        let x = left(i).min(r.right() - g.size().x);
        ui.painter().galley(pos2(x, r.bottom() - g.size().y), g, INK2);
    }
}

pub fn show(u: &mut Ui, ui: &mut egui::Ui) {
    let m = u.maps.clone();
    if !m.found {
        return section(ui, |ui| {
            h2(ui, "Harita sayacı");
            empty(ui, "Oyunun günlük dosyası bulunamadı. Path of Exile 2'yi bir kez açman yeterli.");
        });
    }
    let all = sittings(&m);
    let live = all.last().and_then(|s| s.last()).is_some_and(|r| m.now - end(r) < PAUSE);
    let span = u.maps_page.span;
    let chosen = within(all, span, m.now);
    let total = lasted(&chosen);
    let list: Vec<Run> = chosen.into_iter().flatten().collect();
    let in_maps: i64 = list.iter().map(|r| r.secs).sum();
    section(ui, |ui| {
        between(ui, 480.0, |ui, side| match side {
            0 => {
                h2(ui, "Harita sayacı");
            }
            _ => {
                let mut pills = [(Span::Sitting, if live { "Bu oturum" } else { "Son oturum" }), (Span::Day, "Bugün"), (Span::Week, "7 gün"), (Span::All, "Tümü")];
                // The right side is filled from its end.
                if ui.layout().prefer_right_to_left() {
                    pills.reverse();
                }
                ui.spacing_mut().item_spacing.x = 6.0;
                for (s, t) in pills {
                    if pill(ui, t, span == s).clicked() {
                        u.maps_page.span = s;
                    }
                }
            }
        });
        if let Some(z) = &m.zone {
            let on = m.running.map_or(String::new(), |r| format!(" (seviye {}) · {}", z.level, clock(r.1)));
            muted(ui, format!("{}: {}{on}", if m.playing { "Şu an" } else { "En son" }, z.name));
        }
        ui.add_space(4.0);
        let or = |ok: bool, t: String| if ok { t } else { "–".into() };
        let n = list.len();
        tiles(ui, false, &[
            (whole(n as f64), "harita"),
            (or(total > 0, num(n as f64 * 3600.0 / total.max(1) as f64)), "harita / saat"),
            (or(n > 0, clock(in_maps / n.max(1) as i64)), "ortalama süre"),
            (whole(list.iter().map(|r| r.deaths as f64).sum()), "ölüm"),
        ]);
        ui.add_space(2.0);
        muted(ui, match total {
            0 => "Bu aralıkta harita yok.".into(),
            t => format!("Toplam {}, bunun %{} kadarı haritada geçti.", clock(t), whole(in_maps as f64 / t as f64 * 100.0)),
        });
        if n > 1 {
            match span {
                Span::Sitting | Span::Day => timeline(ui, &list),
                _ => calendar(ui, &list, m.now),
            }
        }
    });
    if !list.is_empty() {
        columns(ui, &[1.0, 1.0], 660.0, |ui, i| self::list(ui, |ui| if i == 0 { by_map(ui, &list) } else { latest(ui, &list) }));
    }
    if !m.characters.is_empty() {
        section(ui, |ui| {
            h2(ui, "Karakterler");
            muted(ui, "Günlükte seviye atladığı görülen karakterler.");
            let mut all = m.characters.clone();
            all.sort_by(|a, b| b.2.cmp(&a.2));
            ui.spacing_mut().item_spacing.y = 0.0;
            for (name, class, level) in all.iter().take(8) {
                zone(ui, |ui, side| {
                    if side == 0 {
                        mixed(ui, &[(name, BODY, INK), ("  ", BODY, INK), (class, SMALL, INK2)]);
                    } else {
                        say(ui, format!("seviye {level}"));
                    }
                });
            }
        });
    }
}

const ROW: f32 = 32.0;

fn by_map(ui: &mut egui::Ui, list: &[Run]) {
    let mut by: BTreeMap<&str, (i64, i64, u32)> = BTreeMap::new();
    for r in list {
        let g = by.entry(&r.name).or_default();
        *g = (g.0 + 1, g.1 + r.secs, g.2 + r.deaths);
    }
    let mut by: Vec<_> = by.into_iter().collect();
    by.sort_by(|(_, a), (_, b)| b.0.cmp(&a.0).then((a.1 * b.0).cmp(&(b.1 * a.0))));
    pad(ui, |ui| h2(ui, "Haritaya göre"));
    let t = Table::new(ui, &[(W::Part(1.0), false), (W::Pt(30.0), true), (W::Pt(60.0), true), (W::Pt(36.0), true)]);
    t.head(ui, &["Harita", "Kez", "Ortalama", "Ölüm"]);
    for (name, (n, secs, deaths)) in by.into_iter().take(25) {
        let cells = [name.to_string(), n.to_string(), clock(secs / n), if deaths > 0 { deaths.to_string() } else { "–".into() }];
        t.row(ui, ROW, false, |ui, i| {
            say(ui, &cells[i]);
        });
    }
}

fn latest(ui: &mut egui::Ui, list: &[Run]) {
    pad(ui, |ui| h2(ui, "Son haritalar"));
    let t = Table::new(ui, &[(W::Part(1.0), false), (W::Pt(44.0), true), (W::Pt(48.0), true), (W::Pt(88.0), true)]);
    t.head(ui, &["Harita", "Seviye", "Süre", "Başlangıç"]);
    for r in list.iter().rev().take(25) {
        t.row(ui, ROW, false, |ui, i| match i {
            0 => {
                ui.spacing_mut().item_spacing.x = 7.0;
                if r.deaths == 0 {
                    say(ui, &r.name);
                    return;
                }
                // The deaths keep their place when the name is long.
                let died = format!("{} ölüm", r.deaths);
                let w = ui.painter().layout_no_wrap(died.clone(), body(SMALL), BAD).size().x;
                ui.scope(|ui| {
                    ui.set_max_width((ui.available_width() - w - 8.0).max(20.0));
                    say(ui, &r.name);
                });
                text(ui, died, SMALL, BAD);
            }
            1 => {
                say(ui, r.level.to_string());
            }
            2 => {
                say(ui, clock(r.secs));
            }
            _ => {
                say(ui, when(r.start));
            }
        });
    }
}

/// The sitting so far, small over the game.
#[derive(Default)]
pub struct Recap {
    m: Maps,
}

impl hud::Panel for Recap {
    fn id(&self) -> &'static str {
        "oturum"
    }
    fn title(&self) -> String {
        t("Oturum", "Session").into()
    }
    fn first(&self) -> hud::Place {
        hud::Place { on: false, x: 1.0, y: 0.25, ..Default::default() }
    }
    fn width(&self, small: bool) -> f32 {
        if small { 190.0 } else { 250.0 }
    }
    fn key(&mut self, w: &hud::World) -> Option<u64> {
        self.m = crate::actions::maps(&w.app);
        let (runs, _) = sitting(&self.m);
        (!runs.is_empty()).then(|| hud::hash((runs.len(), self.m.running)))
    }
    fn draw(&mut self, ui: &mut egui::Ui, _: &hud::World, small: bool) {
        let (runs, pace) = sitting(&self.m);
        let Some(last) = runs.last() else { return };
        sides(ui, Vec2::ZERO, |ui, side| {
            if side == 0 { say(ui, &last.name) } else { text(ui, clock(last.secs), BODY, MOLTEN) };
        });
        if !small {
            muted(ui, tf!("{} harita, saatte {}, {} ölüm", "{} maps, {} per hour, {} deaths", runs.len(), num(pace), runs.iter().map(|r| r.deaths).sum::<u32>()));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_long_map_does_not_flatten_the_rest() {
        let runs = |secs: &[i64]| {
            let mut r = crate::log::Run::default();
            secs.iter().map(|s| { r.secs = *s; r.clone() }).collect::<Vec<_>>()
        };
        assert_eq!(tallest(&runs(&[60, 90, 80, 5000])), 360);
        assert_eq!((tallest(&runs(&[60, 90, 100])), tallest(&runs(&[70])), tallest(&[])), (100, 70, 1));
    }
    use crate::log::Tracker;

    #[test]
    fn sittings_and_spans() {
        let mut t = Tracker::default();
        let mut feed = |time: &str, area: &str, seed: u32| t.line(&format!("{time} 1 a [INFO Client 1] Generating level 79 area \"{area}\" with seed {seed}"));
        feed("2026/12/19 20:00:00", "MapAugury", 1);
        feed("2026/12/19 20:10:00", "HideoutShoreline", 1);
        feed("2026/12/20 23:50:00", "MapPlaza", 2);
        feed("2026/12/21 00:00:00", "MapAugury", 3);
        feed("2026/12/21 00:05:00", "HideoutShoreline", 1);
        let m = Maps { runs: t.runs.iter().cloned().collect(), now: t.now, ..Default::default() };
        let all = sittings(&m);
        assert_eq!(all.iter().map(Vec::len).collect::<Vec<_>>(), [1, 2]);
        assert_eq!((lasted(&all), lasted(&all[1..])), (600 + 900, 900));
        let count = |s| within(all.clone(), s, m.now).iter().map(Vec::len).sum::<usize>();
        // The map begun before midnight belongs to yesterday.
        assert_eq!((count(Span::Sitting), count(Span::Day), count(Span::Week), count(Span::All)), (2, 1, 3, 3));
        assert_eq!((sitting(&m).0.len(), sitting(&m).1), (2, 8.0));
        assert!(within(vec![], Span::Sitting, 0).is_empty() && lasted(&[]) == 0);
    }
}
