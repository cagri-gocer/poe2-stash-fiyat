//! Harita günlüğü: koştuğun haritaların izi, süreler, hız, ölümler, zamanın nerede geçtiği ve
//! oturum özeti; hepsi oyunun günlüğünden.

use super::kit::*;
use crate::pace as pace_of;
use super::{art, hud, Ui, View};
use crate::actions::Maps;
use crate::app::App;
use crate::lang::t;
use crate::log::Run;
use crate::visits::{self, Kind, Visit};
use egui::*;
use std::collections::BTreeMap;
use std::time::{Duration, Instant};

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

fn end_of(r: &Run) -> i64 {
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
    all.iter().map(|s| s.iter().map(end_of).max().unwrap_or(0) - s[0].start).sum()
}

const RED: Color32 = Color32::from_rgb(0xe0, 0x5f, 0x52);

/// Everything about one stay in the game, for the panel and the card at its end.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Session {
    pub start: i64,
    pub end: i64,
    pub runs: Vec<Run>,
    /// Maps per hour.
    pub pace: f64,
    /// Seconds by kind of place, in the order of `Kind::ALL`.
    pub spent: [i64; 6],
    /// How much more the stash was worth at the end, in divines; `None` if it was not counted twice.
    pub gain: Option<f64>,
    /// The same against the time played between those counts, once that is long enough to say something.
    pub earned: Option<pace_of::Pace>,
    pub sold: usize,
    pub bought: usize,
}

impl Session {
    pub fn deaths(&self) -> u32 {
        self.runs.iter().map(|r| r.deaths).sum()
    }

    fn played(&self) -> i64 {
        self.spent.iter().sum()
    }
}

/// The latest session. `worth` holds local time and value of the stash, oldest first.
pub fn session(m: &Maps, worth: &[(i64, f64)]) -> Option<Session> {
    let start = visits::session_start(&m.visits)?;
    let end = m.visits.iter().map(Visit::end).max()?;
    let runs: Vec<Run> = sittings(m).into_iter().flatten().filter(|r| end_of(r) > start).collect();
    let secs = runs.last().map_or(0, |l| end_of(l) - runs[0].start);
    let pace = if secs > 0 { runs.len() as f64 * 3600.0 / secs as f64 } else { 0.0 };
    let done = |sold: bool| m.traded.iter().filter(|(at, s)| *at >= start && *s == sold).count();
    Some(Session { start, end, pace, spent: visits::spent(&m.visits, start), gain: pace_of::gain(worth, start, end), earned: pace_of::session(worth, &m.visits), sold: done(true), bought: done(false), runs })
}

fn session_of(app: &App) -> Option<Session> {
    let m = crate::actions::maps(app);
    let state = app.lock();
    let worth = pace_of::counts(&state.worth, &state.league);
    drop(state);
    session(&m, &worth)
}

fn kind_name(k: Kind) -> &'static str {
    match k {
        Kind::Map => t("harita", "maps"),
        Kind::Hideout => "hideout",
        Kind::Town => t("kasaba", "town"),
        Kind::Trial => "trial",
        Kind::Campaign => t("hikâye", "campaign"),
        Kind::Other => t("diğer", "other"),
    }
}

fn kind_colour(k: Kind) -> Color32 {
    match k {
        Kind::Map => art::accent(View::Maps),
        Kind::Hideout => AMBER,
        Kind::Town => VERDIGRIS,
        Kind::Trial => art::accent(View::Search),
        Kind::Campaign => art::accent(View::Market),
        Kind::Other => AXIS,
    }
}

/// `+3,2 div`, green or red.
fn change_of(g: f64) -> (String, Color32) {
    let sign = if g > 0.0 { "+" } else { "" };
    (format!("{sign}{} div", num(g)), if g < 0.0 { BAD } else { GOOD })
}

/// "39 dk oyunda +1,5 div → 2,31 div/saat": with the time it was made in, which is not the whole session.
fn earning(p: &pace_of::Pace) -> [String; 2] {
    let (gain, hourly) = (change_of(p.gain).0, change_of(p.hourly()).0);
    [tf!("{} oyunda {gain}", "{gain} in {} played", short(p.secs)), tf!("{hourly}/saat", "{hourly}/hour")]
}

/// The span a sum is about, with its hours where that is one stay.
fn period(span: Span, live: bool, from: i64, to: i64) -> String {
    match span {
        Span::Sitting => format!("{}, {}–{}", if live { t("bu oturum", "this session") } else { t("son oturum", "last session") }, hour(from), hour(to)),
        Span::Day => t("bugün", "today").into(),
        Span::Week => t("son 7 gün", "last 7 days").into(),
        Span::All => t("tüm günlük", "the whole log").into(),
    }
}

/// A heading and, dimmer, what time it is about.
fn titled(ui: &mut egui::Ui, title: &str, about: &str) {
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing.x = 10.0;
        h2(ui, title);
        muted(ui, about);
    });
}

/// One bar cut into the kinds of places, with their times below.
fn shares(ui: &mut egui::Ui, spent: &[i64; 6], size: f32) {
    let all: i64 = spent.iter().sum();
    if all == 0 {
        return;
    }
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), size), Sense::hover());
    let mut x = r.left();
    for k in Kind::ALL.into_iter().filter(|k| spent[*k as usize] > 0) {
        let w = r.width() * spent[k as usize] as f32 / all as f32;
        ui.painter().rect_filled(Rect::from_min_size(pos2(x, r.top()), vec2((w - 1.5).max(1.0), size)), 1.0, kind_colour(k));
        x += w;
    }
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = vec2(5.0, 2.0);
        for k in Kind::ALL.into_iter().filter(|k| spent[*k as usize] >= 60) {
            // Dot, name and time stay together when the line is full.
            let mut job = text::LayoutJob::default();
            job.append(kind_name(k), 0.0, TextFormat::simple(body(12.0), INK2));
            job.append(&short(spent[k as usize]), 5.0, TextFormat::simple(body(12.0), INK));
            let g = ui.painter().layout_job(job);
            let (r, _) = ui.allocate_exact_size(vec2(g.size().x + 20.0, 16.0), Sense::hover());
            ui.painter().circle_filled(pos2(r.left() + 3.5, r.center().y), 3.5, kind_colour(k));
            ui.painter().galley(pos2(r.left() + 11.0, r.center().y - g.size().y / 2.0), g, INK);
        }
    });
}

fn deaths(n: u32) -> String {
    if n == 1 { t("1 ölüm", "1 death").into() } else { tf!("{n} ölüm", "{n} deaths") }
}

/// Hours and minutes, without seconds.
fn short(s: i64) -> String {
    let (h, m) = (s / 3600, s % 3600 / 60);
    if h > 0 { tf!("{h} sa {m} dk", "{h}h {m}m") } else { tf!("{m} dk", "{m}m") }
}

// ---- the trail ----

/// Room one map takes on the trail.
const STEP: Vec2 = vec2(92.0, 84.0);
/// Lines of the trail; older maps are only in the lists.
const LINES: usize = 5;

/// Seconds of a full circle. A map left open over dinner must not dwarf all the others.
pub fn tallest(list: &[Run]) -> i64 {
    let mut all: Vec<i64> = list.iter().map(|r| r.secs).collect();
    all.sort();
    all.last().copied().unwrap_or(1).min(all.get(all.len() / 2).map_or(1, |m| m * 4)).max(1)
}

/// Column and line of a stop on a trail that turns back at the end of every line.
fn stop(i: usize, per_line: usize) -> (usize, usize) {
    let (line, col) = (i / per_line, i % per_line);
    (if line % 2 == 0 { col } else { per_line - 1 - col }, line)
}

/// The maps in the order they were run, along one winding path: the larger the longer, red where the player died.
fn trail(ui: &mut egui::Ui, list: &[Run], live: bool) {
    let wide = ui.available_width();
    let per_line = ((wide / STEP.x) as usize).max(3);
    let list = &list[list.len().saturating_sub(per_line * LINES)..];
    let lines = list.len().div_ceil(per_line);
    let (r, _) = ui.allocate_exact_size(vec2(wide, STEP.y * lines as f32 + 8.0), Sense::hover());
    let step = wide / per_line as f32;
    let at = |i: usize| {
        let (c, l) = stop(i, per_line);
        // A little up and down, so it is a path and not a table.
        let sway = [0.0, -5.0, 3.0, -2.0, 5.0][(c * 3 + l) % 5];
        pos2(r.left() + step * (c as f32 + 0.5), r.top() + STEP.y * l as f32 + 36.0 + sway)
    };
    let tone = art::accent(View::Maps);
    let p = ui.painter().clone();
    let most = tallest(list) as f32;
    let size = |s: i64| 10.0 + 15.0 * (s as f32 / most).min(1.0).sqrt();
    // The path grows brighter towards now.
    for i in 1..list.len() {
        let (a, b) = (at(i - 1), at(i));
        let age = i as f32 / list.len() as f32;
        let turns = stop(i, per_line).1 != stop(i - 1, per_line).1;
        let col = fade(tone, 0.22 + 0.55 * age);
        let bow = if turns { if a.x > r.center().x { step * 0.42 } else { -step * 0.42 } } else { 0.0 };
        let (c1, c2) = if turns { (a + vec2(bow, 14.0), b + vec2(bow, -14.0)) } else { (a + (b - a) * 0.4 + vec2(0.0, 5.0), a + (b - a) * 0.6 - vec2(0.0, 5.0)) };
        let points: Vec<Pos2> = (0..=16).map(|n| n as f32 / 16.0).map(|t| {
            let u = 1.0 - t;
            (a.to_vec2() * u * u * u + c1.to_vec2() * 3.0 * u * u * t + c2.to_vec2() * 3.0 * u * t * t + b.to_vec2() * t * t * t).to_pos2()
        }).collect();
        // A long pause between two maps breaks the path.
        if list[i].start - end_of(&list[i - 1]) >= PAUSE {
            p.extend(Shape::dashed_line(&points, Stroke::new(1.5_f32, fade(INK2, 0.6)), 3.0, 6.0));
        } else {
            p.line(points.clone(), Stroke::new(6.0_f32, fade(tone, 0.10 + 0.10 * age)));
            p.line(points, Stroke::new(2.0_f32, col));
        }
    }
    for (i, m) in list.iter().enumerate() {
        let (c, rad) = (at(i), size(m.secs));
        let now = live && i + 1 == list.len();
        let col = if m.deaths > 0 { RED } else { tone };
        let spot = Rect::from_center_size(c, Vec2::splat(rad * 2.0 + 6.0));
        let resp = ui.interact(spot, ui.id().with(("harita", m.start)), Sense::hover());
        if now || resp.hovered() {
            halo(&p, c, rad, rad + 18.0, fade(if now { MOLTEN } else { col }, 0.5));
        }
        p.circle_filled(c, rad + 3.0, VOID);
        let fill = hex(0x0c1418).lerp_to_gamma(col, if m.deaths > 0 { 0.42 } else { 0.26 });
        p.circle(c, rad, fill, Stroke::new(1.8_f32, if now { MOLTEN } else { col }));
        let mins = (m.secs as f64 / 60.0).round().max(1.0);
        p.text(c, Align2::CENTER_CENTER, whole(mins), display((rad * 0.92).clamp(11.0, 19.0)), INK);
        // One small red dot for every death.
        for d in 0..m.deaths.min(5) {
            let v = Vec2::angled(-std::f32::consts::FRAC_PI_2 + 0.5 * (d as f32 - (m.deaths.min(5) - 1) as f32 / 2.0));
            p.circle(c + v * (rad + 1.0), 3.0, RED, Stroke::new(1.0_f32, VOID));
        }
        let mut job = text::LayoutJob::simple_singleline(m.name.clone(), body(11.0), if resp.hovered() || now { INK } else { INK2 });
        job.wrap = text::TextWrapping::truncate_at_width(step - 8.0);
        let g = p.layout_job(job);
        let under = r.top() + STEP.y * stop(i, per_line).1 as f32 + 66.0;
        p.galley(pos2(c.x - g.size().x / 2.0, under), g, INK2);
        let died = if m.deaths > 0 { deaths(m.deaths) } else { String::new() };
        tip(resp, &[m.name.clone(), tf!("{}, seviye {}", "{}, level {}", clock(m.secs), m.level), when(m.start), died]);
    }
    muted(ui, t("Her durak bir harita, içindeki sayı dakikası. Kırmızılarda öldün; kesik çizgi uzun bir ara.", "Every stop is a map, the number is its minutes. You died in the red ones; a dashed line is a long break."));
}

// ---- days ----

const WEEKS: i64 = 26;

/// One square per day, weeks side by side; the brighter the longer it was played.
fn heat(ui: &mut egui::Ui, by_day: &BTreeMap<i64, i64>, runs: &[Run], now: i64) {
    let today = now.div_euclid(86400);
    // Day 0 was a Thursday; weeks begin on Monday.
    let weekday = |d: i64| (d + 3).rem_euclid(7);
    let gap = 3.0;
    let weeks = WEEKS.min(((ui.available_width() + gap) / 15.0) as i64).max(4);
    let cell = ((ui.available_width() + gap) / weeks as f32 - gap).clamp(9.0, 17.0);
    let first = today - weekday(today) - (weeks - 1) * 7;
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 7.0 * (cell + gap) + 16.0), Sense::hover());
    let most = by_day.range(first..).map(|d| *d.1).max().unwrap_or(1).max(3600) as f32;
    let mut maps: BTreeMap<i64, u32> = BTreeMap::new();
    runs.iter().for_each(|r| *maps.entry(r.start.div_euclid(86400)).or_default() += 1);
    let tone = art::accent(View::Maps);
    let mut named = 0;
    for d in first..=today {
        let (w, row) = ((d - first) / 7, weekday(d));
        let at = Rect::from_min_size(r.min + vec2(w as f32, row as f32) * (cell + gap), Vec2::splat(cell));
        let secs = by_day.get(&d).copied().unwrap_or(0);
        let col = if secs == 0 { hex(0x14181a) } else { hex(0x17323b).lerp_to_gamma(tone, (secs as f32 / most).sqrt()) };
        let resp = ui.interact(at, ui.id().with(("gün", d)), Sense::hover());
        ui.painter().rect_filled(at, 2.0, col);
        if d == today || resp.hovered() {
            ui.painter().rect_stroke(at, 2.0, Stroke::new(1.0_f32, if d == today { MOLTEN } else { INK }), StrokeKind::Outside);
        }
        // The month under its first whole week.
        let (dom, m, _) = day_of(d * 86400);
        if row == 0 && dom <= 7 && w >= named && w + 1 < weeks {
            ui.painter().text(pos2(at.left(), r.bottom()), Align2::LEFT_BOTTOM, month(m), body(11.0), INK2);
            named = w + 3;
        }
        let n = maps.get(&d).copied().unwrap_or(0);
        tip(resp, &[day(d * 86400), if secs == 0 { t("oynamadın", "not played").into() } else { short(secs) }, if n > 0 { tf!("{n} harita", "{n} maps") } else { String::new() }]);
    }
}

// ---- the page ----

pub fn show(u: &mut Ui, ui: &mut egui::Ui) {
    let m = u.maps.clone();
    if !m.found {
        return section(ui, |ui| {
            h2(ui, t("Harita günlüğün", "Your map journal"));
            empty(ui, t("Oyunun günlük dosyası bulunamadı. Path of Exile 2'yi bir kez açman yeterli.", "The game's log file was not found. Opening Path of Exile 2 once is enough."));
        });
    }
    let all = sittings(&m);
    let live = all.last().and_then(|s| s.last()).is_some_and(|r| m.now - end_of(r) < PAUSE);
    let span = u.maps_page.span;
    let runs: Vec<Run> = all.iter().flatten().cloned().collect();
    let chosen = within(all, span, m.now);
    let total = lasted(&chosen);
    let list: Vec<Run> = chosen.into_iter().flatten().collect();
    let about = period(span, live, list.first().map_or(m.now, |r| r.start), list.iter().map(end_of).max().unwrap_or(m.now));
    let in_maps: i64 = list.iter().map(|r| r.secs).sum();
    let from = match span {
        Span::Sitting => visits::session_start(&m.visits).unwrap_or(i64::MAX),
        Span::Day => m.now.div_euclid(86400) * 86400,
        Span::Week => (m.now.div_euclid(86400) - 6) * 86400,
        Span::All => i64::MIN,
    };
    let pace = pace_of::since(&pace_of::counts(&u.d.worth, &u.d.league), &m.visits, from);
    section(ui, |ui| {
        between(ui, 480.0, |ui, side| match side {
            0 => {
                titled(ui, t("Yürüdüğün yol", "The road you took"), if list.is_empty() { "" } else { &about });
            }
            _ => {
                let mut pills = [(Span::Sitting, if live { t("Bu oturum", "This session") } else { t("Son oturum", "Last session") }), (Span::Day, t("Bugün", "Today")), (Span::Week, t("7 gün", "7 days")), (Span::All, t("Tümü", "All"))];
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
            let on = m.running.map_or(String::new(), |r| tf!(" (seviye {}) · {}", " (level {}) · {}", z.level, clock(r.1)));
            muted(ui, format!("{}: {}{on}", if m.playing { t("Şu an", "Now") } else { t("En son", "Last seen") }, z.name));
        }
        ui.add_space(4.0);
        let or = |ok: bool, t: String| if ok { t } else { "–".into() };
        let n = list.len();
        let mut all = vec![
            (whole(n as f64), t("harita", "maps")),
            (or(total > 0, num(n as f64 * 3600.0 / total.max(1) as f64)), t("harita / saat", "maps / hour")),
            (or(n > 0, clock(in_maps / n.max(1) as i64)), t("ortalama süre", "average time")),
            (whole(list.iter().map(|r| r.deaths as f64).sum()), t("ölüm", "deaths")),
        ];
        if let Some(p) = pace {
            all.push((super::stash::signed(p.hourly()).0.replace(" div", ""), t("div / saat", "div / hour")));
        }
        let r = ui.scope(|ui| tiles(ui, false, &all)).response;
        if pace.is_some() {
            tip(r, &super::stash::pace_tip());
        }
        if let Some(p) = &pace {
            let [made, hourly] = earning(p);
            muted(ui, tf!("Stash: {made} → {hourly}", "Stash: {made} → {hourly}"));
        }
        // An answer that is missing is explained, or it looks forgotten.
        if pace.is_none() && total > 0 {
            let (n, secs) = pace_of::missing(&pace_of::counts(&u.d.worth, &u.d.league), &m.visits, from);
            let now = match n {
                0 => t("bu aralıkta sayım yok", "no count in this span").to_string(),
                1 => t("bu aralıkta 1 sayım var", "1 count in this span").into(),
                _ => tf!("ilk ve son sayım arasında {} oynamışsın", "you played {} between the first and the last count", short(secs)),
            };
            muted(ui, tf!("div / saat için stash'in iki kez sayılmalı, arada en az 30 dakika oyunla; {now}.", "For div / hour the stash has to be counted twice with at least 30 minutes of play between; {now}."));
        }
        ui.add_space(6.0);
        if list.is_empty() {
            empty(ui, t("Bu aralıkta harita yok.", "No maps in this span."));
        } else {
            trail(ui, &list, m.running.is_some() && m.playing);
        }
    });
    let spent = visits::spent(&m.visits, from);
    let days = visits::by_day(&m.visits);
    section(ui, |ui| {
        columns(ui, &[1.0, 1.0], 700.0, |ui, i| {
            if i == 1 {
                h2(ui, t("Oynadığın günler", "Days you played"));
                heat(ui, &days, &runs, m.now);
                return;
            }
            let last = m.visits.iter().map(Visit::end).max().unwrap_or(m.now);
            titled(ui, t("Zamanın nereye gitti", "Where the time went"), &period(span, live, from, last));
            let all: i64 = spent.iter().sum();
            if all == 0 {
                muted(ui, t("Bu aralıkta oynamamışsın.", "You did not play in this span."));
                return;
            }
            mixed(ui, &[(&short(all), 22.0, art::accent(View::Maps)), (t("  oyunda", "  in the game"), SMALL, INK2)]);
            shares(ui, &spent, 12.0);
            let done = |sold: bool| m.traded.iter().filter(|x| x.0 >= from && x.1 == sold).count();
            let (sold, bought) = (done(true), done(false));
            if sold + bought > 0 {
                muted(ui, tf!("{sold} satış, {bought} alış yaptın.", "You made {sold} sales and {bought} purchases."));
            }
            if let Some(g) = pace_of::gain(&pace_of::counts(&u.d.worth, &u.d.league), from, m.now).filter(|_| pace.is_none()) {
                let (words, col) = change_of(g);
                mixed(ui, &[(t("Stash değerin: ", "Your stash: "), SMALL, INK2), (&words, BODY, col)]);
            }
        });
    });
    if !list.is_empty() {
        columns(ui, &[1.0, 1.0], 660.0, |ui, i| self::list(ui, |ui| if i == 0 { by_map(ui, &list, &about) } else { latest(ui, &list, &about) }));
    }
    if !m.characters.is_empty() {
        section(ui, |ui| {
            h2(ui, t("Karakterler", "Characters"));
            muted(ui, t("Günlükte seviye atladığı görülen karakterler.", "Characters the log saw levelling up."));
            let mut all = m.characters.clone();
            all.sort_by(|a, b| b.2.cmp(&a.2));
            ui.spacing_mut().item_spacing.y = 0.0;
            for (name, class, level) in all.iter().take(8) {
                zone(ui, |ui, side| {
                    if side == 0 {
                        mixed(ui, &[(name, BODY, INK), ("  ", BODY, INK), (class, SMALL, INK2)]);
                    } else {
                        say(ui, tf!("seviye {level}", "level {level}"));
                    }
                });
            }
        });
    }
}

const ROW: f32 = 32.0;

fn by_map(ui: &mut egui::Ui, list: &[Run], about: &str) {
    let mut by: BTreeMap<&str, (i64, i64, u32)> = BTreeMap::new();
    for r in list {
        let g = by.entry(&r.name).or_default();
        *g = (g.0 + 1, g.1 + r.secs, g.2 + r.deaths);
    }
    let mut by: Vec<_> = by.into_iter().collect();
    by.sort_by(|(_, a), (_, b)| b.0.cmp(&a.0).then((a.1 * b.0).cmp(&(b.1 * a.0))));
    pad(ui, |ui| titled(ui, t("Haritaya göre", "By map"), about));
    let table = Table::new(ui, &[(W::Part(1.0), false), (W::Pt(34.0), true), (W::Pt(60.0), true), (W::Pt(46.0), true)]);
    table.head(ui, &[t("Harita", "Map"), t("Kez", "Runs"), t("Ortalama", "Average"), t("Ölüm", "Deaths")]);
    for (name, (n, secs, deaths)) in by.into_iter().take(25) {
        let cells = [name.to_string(), n.to_string(), clock(secs / n), if deaths > 0 { deaths.to_string() } else { "–".into() }];
        table.row(ui, ROW, false, |ui, i| {
            say(ui, &cells[i]);
        });
    }
}

fn latest(ui: &mut egui::Ui, list: &[Run], about: &str) {
    pad(ui, |ui| titled(ui, t("Son haritalar", "Latest maps"), about));
    let table = Table::new(ui, &[(W::Part(1.0), false), (W::Pt(44.0), true), (W::Pt(48.0), true), (W::Pt(88.0), true)]);
    table.head(ui, &[t("Harita", "Map"), t("Seviye", "Level"), t("Süre", "Time"), t("Başlangıç", "Started")]);
    for r in list.iter().rev().take(25) {
        table.row(ui, ROW, false, |ui, i| match i {
            0 => {
                ui.spacing_mut().item_spacing.x = 7.0;
                if r.deaths == 0 {
                    say(ui, &r.name);
                    return;
                }
                // The deaths keep their place when the name is long.
                let died = deaths(r.deaths);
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

/// The session so far, small over the game. Opens by itself while the player is away.
#[derive(Default)]
pub struct Recap {
    s: Option<Session>,
    away: bool,
    /// Closed by hand during this absence.
    shut: bool,
}

impl hud::Panel for Recap {
    fn id(&self) -> &'static str {
        "oturum"
    }
    fn title(&self) -> String {
        if self.away { t("Oturum · uzaktasın", "Session · you are away").into() } else { t("Oturum", "Session").into() }
    }
    fn first(&self) -> hud::Place {
        hud::Place { on: false, x: 1.0, y: 0.25, ..Default::default() }
    }
    fn width(&self, small: bool) -> f32 {
        if small { 190.0 } else { 270.0 }
    }
    fn forced(&mut self, w: &hud::World) -> bool {
        let chosen = w.app.lock().prefs.oturum_afk;
        let afk = w.app.log().visits.afk;
        self.shut &= afk;
        chosen && afk && !self.shut
    }
    fn dismissed(&mut self) -> bool {
        self.shut = self.away;
        self.away && !hud::place(self).on
    }
    fn key(&mut self, w: &hud::World) -> Option<u64> {
        self.away = w.app.log().visits.afk;
        self.s = session_of(&w.app);
        let s = self.s.as_ref()?;
        let last = s.runs.last().map(|r| (r.start, r.secs, r.deaths));
        // Without a map running only whole minutes show.
        Some(hud::hash((self.away, s.start, s.runs.len(), last, s.played() / 60, s.sold, s.bought, s.gain.map(f64::to_bits), s.earned.map(|p| p.secs / 60))))
    }
    fn draw(&mut self, ui: &mut egui::Ui, _: &hud::World, small: bool) {
        let Some(s) = &self.s else { return };
        if let Some(last) = s.runs.last() {
            sides(ui, Vec2::ZERO, |ui, side| {
                if side == 0 { say(ui, &last.name) } else { text(ui, clock(last.secs), BODY, MOLTEN) };
            });
        }
        if small {
            muted(ui, tf!("{} harita · {}/sa · {} ölüm", "{} maps · {}/h · {} deaths", s.runs.len(), num(s.pace), s.deaths()));
            if let Some(p) = &s.earned {
                text(ui, earning(p)[1].clone(), SMALL, change_of(p.gain).1);
            }
            return;
        }
        facts(ui, s);
        beads(ui, &s.runs);
        shares(ui, &s.spent, 7.0);
        harvest(ui, s);
    }
}

/// The three numbers of a session in one line.
fn facts(ui: &mut egui::Ui, s: &Session) {
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 42.0), Sense::hover());
    let all = [
        (whole(s.runs.len() as f64), t("harita", "maps"), art::accent(View::Maps)),
        (if s.pace > 0.0 { num(s.pace) } else { "–".into() }, t("saatte", "per hour"), INK),
        (s.deaths().to_string(), t("ölüm", "deaths"), if s.deaths() > 0 { RED } else { INK }),
        (short(s.played()), t("oyunda", "played"), INK),
    ];
    let w = r.width() / all.len() as f32;
    for (i, (n, what, c)) in all.iter().enumerate() {
        let x = r.left() + w * i as f32;
        let mut job = text::LayoutJob::simple_singleline(n.clone(), display(19.0), *c);
        if ui.painter().layout_job(job.clone()).size().x > w - 4.0 {
            job = text::LayoutJob::simple_singleline(n.clone(), display(14.0), *c);
        }
        let g = ui.painter().layout_job(job);
        ui.painter().galley(pos2(x, r.top() + 24.0 - g.size().y), g, *c);
        ui.painter().text(pos2(x, r.top() + 25.0), Align2::LEFT_TOP, what, body(11.5), INK2);
    }
}

/// The latest maps as beads on a string.
fn beads(ui: &mut egui::Ui, runs: &[Run]) {
    let list = &runs[runs.len().saturating_sub(14)..];
    if list.is_empty() {
        return;
    }
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 20.0), Sense::hover());
    let (tone, most) = (art::accent(View::Maps), tallest(list) as f32);
    let x = |i: usize| r.left() + 9.0 + (r.width() - 18.0) / 13.0 * i as f32;
    ui.painter().line_segment([pos2(x(0), r.center().y), pos2(x(list.len() - 1), r.center().y)], Stroke::new(1.5_f32, fade(tone, 0.45)));
    for (i, m) in list.iter().enumerate() {
        let rad = 3.0 + 5.0 * (m.secs as f32 / most).min(1.0).sqrt();
        ui.painter().circle(pos2(x(i), r.center().y), rad, if m.deaths > 0 { RED } else { tone }, Stroke::new(1.5_f32, VOID));
    }
}

/// What the session brought: trades and the change of the stash.
fn harvest(ui: &mut egui::Ui, s: &Session) {
    if s.sold + s.bought > 0 {
        muted(ui, tf!("{} satış, {} alış", "{} sold, {} bought", s.sold, s.bought));
    }
    if let Some(p) = &s.earned {
        let [made, hourly] = earning(p);
        let ink = change_of(p.gain).1;
        mixed(ui, &[(&hourly, 15.0, ink), ("  ", SMALL, INK2), (&made, SMALL, INK2)]);
    } else if let Some(g) = s.gain {
        let (words, col) = change_of(g);
        mixed(ui, &[(t("stash ", "stash "), SMALL, INK2), (&words, BODY, col)]);
    }
}

/// The card that sums the session up once the game is closed.
#[derive(Default)]
pub struct Farewell {
    s: Option<Session>,
    /// End of the session whose card was closed by hand.
    shut: Option<i64>,
}

/// How long the card stays when nobody points at it.
pub const FAREWELL: Duration = Duration::from_secs(25);

/// Follows the game being opened and closed, for the card at the end.
#[derive(Default)]
pub struct Leaving {
    open: bool,
    until: Option<Instant>,
}

impl Leaving {
    /// `true` while the card should show. `held`: the mouse is on it.
    pub fn tick(&mut self, open: bool, held: bool, now: Instant) -> bool {
        if open {
            self.until = None;
        } else if self.open {
            self.until = Some(now + FAREWELL);
        } else if held && self.until.is_some() {
            self.until = self.until.max(Some(now + Duration::from_secs(5)));
        }
        self.open = open;
        self.until.take_if(|t| *t <= now);
        self.until.is_some()
    }
}

/// Shorter sessions need no summing up.
fn worth_telling(s: &Session) -> bool {
    s.played() >= 600 && !s.runs.is_empty()
}

impl hud::Panel for Farewell {
    fn id(&self) -> &'static str {
        "veda"
    }
    fn title(&self) -> String {
        t("Oturumun bitti", "Your session is over").into()
    }
    fn first(&self) -> hud::Place {
        hud::Place { on: false, x: 0.985, y: 0.93, ..Default::default() }
    }
    fn width(&self, _: bool) -> f32 {
        330.0
    }
    fn after(&self) -> bool {
        true
    }
    fn forced(&mut self, w: &hud::World) -> bool {
        w.app.lock().prefs.oturum_ozet
    }
    fn dismissed(&mut self) -> bool {
        self.shut = self.s.as_ref().map(|s| s.end);
        true
    }
    fn key(&mut self, w: &hud::World) -> Option<u64> {
        self.s = session_of(&w.app).filter(worth_telling);
        let s = self.s.as_ref().filter(|s| self.shut != Some(s.end))?;
        Some(hud::hash((s.start, s.end, s.gain.map(f64::to_bits))))
    }
    fn draw(&mut self, ui: &mut egui::Ui, _: &hud::World, _: bool) {
        let Some(s) = &self.s else { return };
        muted(ui, format!("{} – {}", hour(s.start), hour(s.end)));
        facts(ui, s);
        beads(ui, &s.runs);
        shares(ui, &s.spent, 8.0);
        harvest(ui, s);
        if let Some(best) = s.runs.iter().filter(|r| r.deaths == 0).min_by_key(|r| r.secs).filter(|_| s.runs.len() > 2) {
            muted(ui, tf!("En hızlı haritan {}: {}", "Your fastest map was {}: {}", best.name, clock(best.secs)));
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
    #[test]
    fn the_trail_turns_back() {
        assert_eq!((0..7).map(|i| stop(i, 3)).collect::<Vec<_>>(), [(0, 0), (1, 0), (2, 0), (2, 1), (1, 1), (0, 1), (0, 2)]);
    }

    #[test]
    fn session_sums() {
        let h = 3600;
        let run = |start, secs, deaths| {
            let mut r = Run::default();
            (r.start, r.secs, r.deaths) = (start, secs, deaths);
            r
        };
        let stay = |at, secs, kind| Visit { at, secs, kind, act: 0, fresh: false };
        let m = Maps {
            now: 101 * h,
            runs: vec![run(10 * h, 300, 3), run(100 * h, 900, 1), run(100 * h + 900, 10, 0), run(100 * h + 1200, 600, 0)],
            visits: vec![stay(10 * h, 300, Kind::Map), stay(100 * h, 900, Kind::Map), stay(100 * h + 900, 300, Kind::Hideout), stay(100 * h + 1200, 600, Kind::Map)],
            traded: vec![(10 * h, true), (100 * h + 5, true), (100 * h + 6, false), (100 * h + 7, true)],
            ..Default::default()
        };
        let s = session(&m, &[(9 * h, 5.0), (100 * h + 30, 10.0), (100 * h + 60, 12.5)]).unwrap();
        assert_eq!((s.start, s.end, s.runs.len(), s.deaths()), (100 * h, 100 * h + 1800, 2, 1));
        // Half an hour between the counts is the least that says something by the hour.
        assert_eq!(s.earned, None);
        assert_eq!(earning(&pace_of::Pace { gain: 1.5, secs: 39 * 60 }), ["39 dk oyunda +1,5 div", "+2,31 div/saat"]);
        assert_eq!((s.pace, s.sold, s.bought, s.gain), (4.0, 2, 1, Some(2.5)));
        assert_eq!((s.spent[Kind::Map as usize], s.spent[Kind::Hideout as usize], s.played()), (1500, 300, 1800));
        assert!(worth_telling(&s) && session(&Maps::default(), &[]).is_none());
        // One count says nothing about a change, nor do counts from before.
        assert_eq!(session(&m, &[(50 * h, 10.0), (100 * h + 60, 12.5)]).unwrap().gain, None);
    }

    #[test]
    fn the_card_comes_once_the_game_is_closed() {
        let t = Instant::now();
        let at = |s: u64| t + Duration::from_secs(s);
        let mut l = Leaving::default();
        assert!(!l.tick(false, false, at(0)), "the game was never open");
        assert!(!l.tick(true, false, at(1)) && l.tick(false, false, at(2)) && l.tick(false, false, at(26)));
        assert!(l.tick(false, true, at(26)) && l.tick(false, false, at(30)) && !l.tick(false, false, at(32)) && !l.tick(false, true, at(33)));
        assert!(!l.tick(true, false, at(40)) && l.tick(false, false, at(41)) && !l.tick(true, false, at(42)));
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
