//! Oyunun üstündeki arama paneli: fiyat tuşuna basınca eşyanın kendisi bir filtre olur. Adına, tabanına,
//! türüne ya da bir özelliğine basınca aramaya girer veya çıkar; satıştaki benzerleri altında durur.

use super::check::{self as page, choices, cut, grade, old, together, SALE};
use super::hud::{self, World};
use super::kit::*;
use crate::actions;
use crate::app::App;
use crate::check::{self, ADDED, Check, Listing, Options, Plan, Preset, Row, Skip, Sort, Step};
use crate::item::Rarity;
use crate::lang::t;
use crate::render::Rates;
use crate::search::{self, StatText};
use egui::*;
use std::collections::HashMap;
use std::sync::Arc;

#[derive(Default)]
pub struct Lookup {
    app: Option<Arc<App>>,
    draft: Option<Draft>,
    stats: Vec<StatText>,
    adding: String,
    /// The listing shown with all its modifiers.
    open: Option<usize>,
    /// How many listings there were when more were last asked for.
    more: usize,
    /// Every tier of the lines that have more than one, by the line's id.
    steps: HashMap<String, Vec<Step>>,
    /// How many of a stackable to buy, and the cheapest way: worked out anew when that or the listings change.
    want: Option<f64>,
    buy: Option<((u32, u64, bool), Option<Plan>)>,
    /// Buy the cheapest way, however many sellers that takes.
    cheap: bool,
    /// What the estimate was before the player's own rolls were searched for.
    plain: Option<f64>,
    /// What was made of a number that cannot be, and until when to say so.
    told: Option<(String, f64)>,
}

type Search = (Vec<Row>, Options);

/// The search as it is being edited.
struct Draft {
    id: u64,
    /// What the listings shown were searched with.
    from: Search,
    rows: Vec<Row>,
    options: Options,
    /// The search before it was loosened at a press, and what it was loosened to.
    undo: Option<(Search, Search)>,
}

/// Height of the listings: the same whether they are loading, missing or many. Six lines, and more room
/// for stackables and for a listing that is unfolded.
const LISTINGS: f32 = 156.0;
const ROOMY: f32 = 264.0;
/// Height of a line of the search, and of the rule between the two kinds.
const LINE_HIGH: f32 = 25.0;
const GAP: f32 = 7.0;
/// Width of a box for a number.
const BOX: f32 = 56.0;

impl Draft {
    fn new(c: &Check) -> Draft {
        Draft::of(c.id, (c.rows.clone(), c.options.clone()))
    }

    fn of(id: u64, now: Search) -> Draft {
        Draft { id, rows: now.0.clone(), options: now.1.clone(), from: now, undo: None }
    }

    fn is(&self, s: &Search) -> bool {
        s.0 == self.rows && s.1 == self.options
    }

    fn edited(&self) -> bool {
        !self.is(&self.from)
    }

    /// Takes over what the program changed itself, keeping what the player edited meanwhile.
    fn follow(&mut self, now: Search) {
        if self.edited() {
            self.from = now;
        } else {
            *self = Draft { undo: self.undo.take(), ..Draft::of(self.id, now) };
        }
    }

    /// An edit after loosening leaves nothing to take back.
    fn watch(&mut self) {
        if self.undo.as_ref().is_some_and(|(_, to)| !self.is(to)) {
            self.undo = None;
        }
    }

    /// Whether a line has its place while the others are folded away: chosen ones do, and those left out
    /// just now until the next search, so that a slip can be taken back.
    fn shows(from: &[Row], r: &Row) -> bool {
        r.on || from.iter().any(|f| f.on && f.id == r.id)
    }

    /// Marks the search as sent, so that one change is never searched twice.
    fn sent(&mut self) -> Search {
        self.from = (self.rows.clone(), self.options.clone());
        self.from.clone()
    }

    /// Changes the search in a way that can be taken back.
    fn loosen(&mut self, how: impl FnOnce(&mut Vec<Row>, &mut Options)) {
        let before = self.undo.take().map_or_else(|| (self.rows.clone(), self.options.clone()), |u| u.0);
        how(&mut self.rows, &mut self.options);
        self.undo = Some((before, (self.rows.clone(), self.options.clone())));
    }

    fn take_back(&mut self) {
        if let Some((before, _)) = self.undo.take() {
            (self.rows, self.options) = before;
        }
    }
}

fn lately(s: &crate::app::State) -> Vec<crate::looked::Seen> {
    crate::looked::lately(&s.recent, crate::app::unix_now(), 180)
}

/// Whether every check of this kind of item starts with what is chosen now; true for stackables too,
/// which have nothing of the sort.
fn usual(c: &Check, o: &Options, p: &crate::config::Prefs) -> bool {
    let preset = p.fiyat_onayar.get(check::family(&c.item)).copied().unwrap_or_default();
    c.bulk.is_some() || (preset, &p.fiyat_durum, &p.fiyat_sure, &p.fiyat_para) == (o.onayar, &o.durum, &o.sure, &o.fiyat)
}

/// Whether the site did not answer because it was asked too often.
fn limit(error: &str) -> bool {
    error.contains("hız sınırı") || error.contains("limit")
}

/// The most that fits into `room` without a line cut in half. `own`: for every line, whether it is one
/// of the item's own numbers, which stand apart from its modifiers.
fn whole_lines(own: impl Iterator<Item = bool>, room: f32) -> f32 {
    let (mut sum, mut last) = (0.0, None);
    for own in own {
        let gap = if last.replace(own).is_some_and(|l| l != own) { GAP } else { 0.0 };
        if sum + gap + LINE_HIGH > room {
            break;
        }
        sum += gap + LINE_HIGH;
    }
    sum
}

/// How many modifiers a listing would need if it could have one fewer.
fn fewer(rows: &[Row], o: &Options) -> Option<usize> {
    let chosen = modifiers(rows);
    let now = o.en_az.unwrap_or(chosen).min(chosen);
    (now > 1).then(|| now - 1)
}

fn modifiers(rows: &[Row]) -> usize {
    rows.iter().filter(|r| r.on && !r.id.starts_with("alan:")).count()
}

/// Whether a line's least value can go down any further.
fn lowers(r: &Row) -> bool {
    r.on && !r.id.ends_with("/ilvl") && r.min.is_some_and(|m| lower(m) < m)
}

/// A tenth less; a single level or socket stays, as less would ask for nothing.
fn lower(v: f64) -> f64 {
    let less = v - v.abs() * 0.1;
    match v.fract() == 0.0 {
        true if v == 1.0 => v,
        true => less.floor(),
        false => (less * 100.0).round() / 100.0,
    }
}

/// Whether the price key opens this panel rather than the small card.
pub fn wanted() -> bool {
    hud::place(&Lookup::default()).on
}

const CORRUPT: [(&str, &str, &str); 3] = [("", "Corrupted: fark etmez", "Corrupted: any"), ("hayir", "Corrupted değil", "Not corrupted"), ("evet", "Yalnız corrupted", "Only corrupted")];
const RARITY: [(&str, &str, &str); 5] = [("", "Rarity: hepsi", "Any rarity"), ("normal", "Normal", "Normal"), ("magic", "Magic", "Magic"), ("rare", "Rare", "Rare"), ("nonunique", "Unique hariç", "Any non-unique")];
const UNIQUE: [(&str, &str, &str); 2] = [("", "Rarity: hepsi", "Any rarity"), ("unique", "Unique", "Unique")];
pub const LISTED: [(&str, &str, &str); 10] = [
    ("", "Ne zaman olursa", "Listed any time"),
    ("1hour", "Son 1 saat", "Last hour"),
    ("3hours", "Son 3 saat", "Last 3 hours"),
    ("12hours", "Son 12 saat", "Last 12 hours"),
    ("1day", "Son 1 gün", "Last day"),
    ("3days", "Son 3 gün", "Last 3 days"),
    ("1week", "Son 1 hafta", "Last week"),
    ("2weeks", "Son 2 hafta", "Last 2 weeks"),
    ("1month", "Son 1 ay", "Last month"),
    ("2months", "Son 2 ay", "Last 2 months"),
];
pub const MONEY: [(&str, &str, &str); 5] = [
    ("", "Her para birimi", "Any currency"),
    ("exalted_divine", "Exalted ya da divine", "Exalted or divine"),
    ("exalted", "Yalnız exalted", "Only exalted"),
    ("divine", "Yalnız divine", "Only divine"),
    ("chaos", "Yalnız chaos", "Only chaos"),
];

const PAID: [(&str, &str, &str); 4] = [("", "Her parayla", "Paid with anything"), ("exalted", "Exalted ile", "Paid in exalted"), ("divine", "Divine ile", "Paid in divine"), ("chaos", "Chaos ile", "Paid in chaos")];
const SELLERS: [(&str, &str, &str); 2] = [("online", "Çevrimiçi satıcılar", "Sellers online"), ("any", "Bütün satıcılar", "All sellers")];

/// The easiest unit to read a value in.
fn cost(divine: Option<f64>, r: Rates) -> String {
    match divine {
        None => "–".into(),
        Some(v) if v >= 1.0 || r.exalted <= 0.0 => format!("{} div", num(v)),
        Some(v) => format!("{} ex", num(v * r.exalted)),
    }
}

impl hud::Panel for Lookup {
    fn id(&self) -> &'static str {
        "arama"
    }
    fn title(&self) -> String {
        t("Fiyat ve ilanlar", "Price and listings").into()
    }
    /// The league the prices are of; a press changes it.
    fn beside(&mut self, ui: &mut Ui, w: &World) {
        let (now, all) = {
            let s = w.app.lock();
            (s.league.clone(), s.leagues.clone())
        };
        if now.is_empty() {
            return;
        }
        ui.style_mut().wrap_mode = Some(TextWrapMode::Truncate);
        let r = link(ui, &format!("{now} ▾"));
        name(ui, &r, "panel ligi");
        Popup::menu(&r).show(|ui| {
            ui.style_mut().wrap_mode = Some(TextWrapMode::Extend);
            if all.is_empty() {
                muted(ui, t("Lig listesi siteden henüz gelmedi", "The list of leagues has not come from the site yet"));
            }
            for l in &all {
                let r = ui.selectable_label(*l == now, l.as_str());
                name(ui, &r, l);
                if r.clicked() && *l != now {
                    w.app.set_league(l);
                }
            }
        });
    }
    fn first(&self) -> hud::Place {
        // Between the stash and the inventory, covering neither.
        hud::Place { x: 0.5, y: 0.03, scale: 1.25, ..Default::default() }
    }
    fn width(&self, small: bool) -> f32 {
        if small { 400.0 } else { 610.0 }
    }
    fn dismissed(&mut self) -> bool {
        if let Some(a) = &self.app {
            a.lock().lookup = false;
        }
        true
    }

    fn key(&mut self, w: &World) -> Option<u64> {
        self.app.get_or_insert_with(|| w.app.clone());
        let s = w.app.lock();
        // Three minutes later they are no longer news.
        let seen: Vec<u64> = lately(&s).iter().map(|x| x.id).collect();
        s.lookup.then(|| hud::hash((seen, s.version, s.check.as_ref().map(|c| (c.id, c.busy, c.listings.len())), &s.activity, crate::lang::en())))
    }

    fn draw(&mut self, ui: &mut Ui, w: &World, small: bool) {
        let (seen, version, c, waiting, rates, doing) = {
            let s = w.app.lock();
            (lately(&s), s.version, s.check.clone(), s.waiting_item().map(|i| (i.label().to_string(), i.rarity)), s.rates(), s.activity.clone())
        };
        ui.spacing_mut().item_spacing.y = 6.0;
        let Some(c) = c else {
            let (name, r) = waiting.unwrap_or((t("Eşyaya bakılıyor", "Looking at the item").into(), Rarity::Other));
            let at = band(ui, r, 44.0);
            title(ui, at.min + vec2(12.0, 9.0), at.width() - 28.0, &name, rarity(r));
            muted(ui, doing.unwrap_or(t("Eşyaya bakılıyor…", "Looking at the item…").into()));
            return;
        };
        if self.draft.as_ref().is_none_or(|x| x.id != c.id) {
            self.adding.clear();
            (self.want, self.buy) = (None, None);
            self.steps = c.rows.iter().map(|r| (r.id.clone(), check::ladder(&c.item, r))).filter(|s| !s.1.is_empty()).collect();
            (self.open, self.more, self.draft) = (None, 0, Some(Draft::new(&c)));
            (self.cheap, self.plain, self.told) = (false, None, None);
        }
        let Some(x) = &mut self.draft else { return };
        if x.from.0 != c.rows || x.from.1 != c.options {
            x.follow((c.rows.clone(), c.options.clone()));
            self.open = None;
        }
        let fresh = c.answers(&x.rows, &x.options);
        let week = page::week(w.app.lock().market().as_deref(), &c);
        head(ui, w, &c, x, rates, fresh, week, self.plain);
        if small {
            state(ui, &c, doing);
            return;
        }
        let fold = hud::place(self);
        let mut search = self.filters(ui, w, &c, fold.mods || c.bulk.is_some());
        // The trial has no site to ask, so there is always room.
        let alone = !c.busy && if actions::trial() { !c.error.as_deref().is_some_and(limit) } else { w.app.may_search_alone() };
        let mut sure = false;
        if c.bulk.is_none() {
            sure = self.tools(ui, &c, alone, &fold);
            if fold.filters {
                self.draft.iter_mut().for_each(|x| presets(ui, w, &c, x));
            }
        }
        if c.bulk.is_some() || fold.filters {
            let (now, pressed) = self.options(ui, &c, alone, rates, version);
            (search, sure) = (search | now, sure | pressed);
        }
        if let Some(x) = &mut self.draft {
            // Of a fixed height: what stands here must not move the listings.
            let (at, _) = ui.allocate_exact_size(vec2(ui.available_width(), 18.0), Sense::hover());
            let mut ui = ui.new_child(UiBuilder::new().max_rect(at).layout(Layout::right_to_left(Align::Center)));
            if x.undo.is_some() && link(&mut ui, t("Gevşetmeyi geri al", "Undo loosening")).clicked() {
                x.take_back();
                search = true;
            }
            // Only where there are two ways to buy so many.
            if !x.edited() && !c.busy && self.buy.as_ref().and_then(|b| b.1.as_ref()).is_some_and(|p| p.dear == 0 && p.fewest_sellers < p.cheapest_sellers) {
                let label = if self.cheap { t("Az satıcıdan al", "Buy from few sellers") } else { t("En ucuzundan al", "Buy the cheapest way") };
                if link(&mut ui, label).clicked() {
                    self.cheap = !self.cheap;
                    ui.ctx().request_repaint();
                }
            }
            let o = &x.options;
            if fold.filters && x.undo.is_none() && !usual(&c, o, &w.app.lock().prefs) {
                let what = t("Bu tür eşyalar bu hazır ayarla, her arama da bu satış türü, ilan yaşı ve parayla başlar. Ayarlar'dan değişir.", "This kind of item starts with this ready-made search, and every search with this sale, age and currency. Change it in Settings.");
                if link(&mut ui, t("Hep böyle başla", "Always start so")).on_hover_text(what).clicked() {
                    let kind = check::family(&c.item).to_string();
                    let done = actions::set_prefs(&w.app, |p| {
                        p.fiyat_onayar.insert(kind, o.onayar);
                        (p.fiyat_durum, p.fiyat_sure, p.fiyat_para) = (o.durum.clone(), o.sure.clone(), o.fiyat.clone());
                    });
                    if let Err(e) = done {
                        w.app.lock().tell(&e);
                    }
                }
            }
            let wrong = check::problem(&x.rows).is_some();
            let warned = self.buy.as_ref().and_then(|b| caution(b.1.as_ref()?, b.0 .0, &c, rates));
            let waits = x.edited() && !c.busy;
            let now = ui.input(|i| i.time);
            let told = unread(&ui).map(|(_, s)| tf!("\"{s}\" sayı değil, eskisi kaldı", "\"{s}\" is no number, the old one stays"));
            let told = told.or(self.told.as_ref().filter(|x| x.1 > now).map(|x| x.0.clone()));
            if let Some((_, until)) = self.told.as_ref().filter(|x| x.1 > now) {
                ui.ctx().request_repaint_after(std::time::Duration::from_secs_f64(until - now + 0.05));
            }
            ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                if wrong {
                    text(ui, page::over_max(), 13.0, BAD);
                } else if let Some(told) = &told {
                    text(ui, told, 13.0, AMBER);
                } else if waits && alone {
                    text(ui, t("Arama değişti: Ara'ya ya da Enter'a bas", "The search has changed: press Search or Enter"), 13.0, MOLTEN);
                } else if waits {
                    text(ui, t("Site sınırına az kaldı: hazır olunca Ara'ya bas", "Near the site's limit: press Search when ready"), 13.0, AMBER);
                } else if let Some((line, ink)) = warned.filter(|_| !c.busy && c.error.is_none()) {
                    ui.add(Label::new(RichText::new(&line).font(body(13.0)).color(ink)).truncate()).on_hover_text(&line);
                } else if c.partly_sorted() {
                    muted(ui, tf!("Yalnız eldeki {} ilan sıralı", "Only the {} listings at hand are in order", c.listings.len()));
                    if c.site_sorts() && link(ui, t("Sitede hepsini sırala", "Sort all on the site")).clicked() {
                        w.app.sort_on_site();
                    }
                } else {
                    state(ui, &c, doing);
                }
            });
        }
        if let Some(x) = &mut self.draft {
            search |= columns_head(ui, &c, x, rates);
        }
        search |= self.listings(ui, w, &c, rates, alone, fresh);
        foot(ui, w, &c, fresh);
        if let Some(id) = super::looked::show(ui, &seen, rates) {
            w.app.check_recent(id);
            return;
        }

        let Some(x) = &mut self.draft else { return };
        // What is half typed may be on its way to more modifiers.
        if !ui.ctx().wants_keyboard_input() {
            check::tidy(&x.rows, &mut x.options);
        }
        x.watch();
        if c.busy || check::problem(&x.rows).is_some() {
            return;
        }
        // Only at a press: several changes make one search.
        if sure || search && x.edited() {
            (self.more, self.open) = (0, None);
            let (rows, options) = x.sent();
            w.app.check_again(rows, options);
        } else if !alone {
            // Whether there is room again is looked at now and then.
            ui.ctx().request_repaint_after(std::time::Duration::from_secs(3));
        }
    }
}

// ---- the item, which is the first filter ----

/// The strip an item's name stands on in the game: its colour in the middle, fading outwards, between two lines.
fn band(ui: &mut Ui, r: Rarity, height: f32) -> Rect {
    let (at, _) = ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::hover());
    let ink = rarity(r);
    let mut m = Mesh::default();
    for (n, a) in [0.05, 0.17, 0.05].into_iter().enumerate() {
        let x = at.left() + at.width() * n as f32 / 2.0;
        m.colored_vertex(pos2(x, at.top()), fade(ink, a * 1.3));
        m.colored_vertex(pos2(x, at.bottom()), fade(ink, a * 0.5));
    }
    for v in [0, 2] {
        m.add_triangle(v, v + 1, v + 2);
        m.add_triangle(v + 1, v + 3, v + 2);
    }
    let p = ui.painter();
    p.rect_filled(at, 0.0, DEEP);
    p.add(m);
    for y in [at.top(), at.bottom()] {
        p.hline(at.x_range(), y, Stroke::new(1.0_f32, fade(ink, 0.55)));
    }
    at
}

/// The item's name where it cannot be pressed.
fn title(ui: &Ui, at: Pos2, room: f32, s: &str, ink: Color32) {
    let mut job = text::LayoutJob::simple_singleline(s.into(), display(20.0), ink);
    job.wrap = text::TextWrapping::truncate_at_width(room);
    let g = ui.painter().layout_job(job);
    ui.painter().galley(at, g, ink);
}

/// The sign before everything that can be in the search: a cut stone, set when it is.
fn gem(p: &Painter, c: Pos2, r: f32, ink: Color32, on: bool) {
    let points = vec![c - vec2(0.0, r), c + vec2(r, 0.0), c + vec2(0.0, r), c - vec2(r, 0.0)];
    p.add(epaint::PathShape::convex_polygon(points, if on { ink } else { TILE }, Stroke::new(1.2_f32, if on { ink } else { EDGE })));
}

/// A part of the item's name that can be put into the search or taken out.
struct Part<'a> {
    label: &'a str,
    on: bool,
    font: FontId,
    ink: Color32,
    tip: &'a str,
}

/// Draws it at `at`; returns its answer and where it ends.
fn part(ui: &mut Ui, at: Pos2, room: f32, p: Part) -> (Response, f32) {
    let mut job = text::LayoutJob::simple_singleline(p.label.into(), p.font, Color32::PLACEHOLDER);
    job.wrap = text::TextWrapping::truncate_at_width((room - 18.0).max(20.0));
    let g = ui.painter().layout_job(job);
    let r = Rect::from_min_size(at, g.size() + vec2(18.0, 0.0));
    let resp = ui.interact(r.expand2(vec2(3.0, 0.0)), ui.id().with(("parca", p.label)), Sense::click());
    name(ui, &resp, p.label);
    let ink = if p.on { p.ink } else if resp.hovered() { INK } else { INK2 };
    let q = ui.painter();
    gem(q, pos2(r.left() + 6.0, r.center().y + 1.0), 4.5, if p.on { MOLTEN } else { ink }, p.on);
    if resp.hovered() {
        q.hline(r.left() + 18.0..=r.right(), r.bottom(), Stroke::new(1.0_f32, fade(ink, 0.7)));
    }
    q.galley(pos2(r.left() + 18.0, r.top()), g, ink);
    focus_ring(ui, &resp, r, 2.0);
    (hand(resp).on_hover_text(p.tip), r.right())
}

/// Name, base and kind, each a filter of its own, and the price with how far to trust it. `plain`: the
/// price without a look at the rolls.
#[allow(clippy::too_many_arguments)]
fn head(ui: &mut Ui, w: &World, c: &Check, x: &mut Draft, r: Rates, fresh: bool, week: Option<f64>, plain: Option<f64>) {
    // The line with the item level says it already.
    let leveled = x.rows.iter().any(|r| r.id.ends_with("/ilvl"));
    let o = &mut x.options;
    let i = &c.item;
    let unique = i.rarity == Rarity::Unique && !i.name.is_empty();
    let named = !i.name.is_empty() && i.name != i.base;
    let kind = check::kind_of(i).category;
    let at = band(ui, i.rarity, if kind.is_some() && named { 80.0 } else { 66.0 });
    let left = at.left() + 12.0;
    // Every line of the price leaves its own room.
    let [first, second, third] = worth(ui, c, at, r, fresh, plain).map(|x| x - left - 12.0);
    let mut y = at.top() + 7.0;
    let ink = rarity(i.rarity);
    let tip = |on: bool| if on { t("Aramada. Tıkla: çıkar", "In the search. Click to leave it out") } else { t("Aramada değil. Tıkla: ekle", "Not in the search. Click to add it") };
    let Some(kind) = kind else {
        // Nothing but the thing itself can be meant.
        title(ui, pos2(left, at.top() + 5.0), first, i.label(), ink);
        let market = c.market.filter(|_| !c.prices.is_empty() && !c.by_market()).map_or(String::new(), |m| format!("poe.ninja: {}", page::single(c, m.divine, r.exalted)));
        let own = if named { &i.base } else { &market };
        cut(ui, pos2(left, at.top() + 30.0), second, own, 13.0, INK);
        // Not the first letters alone, where the small panel has no room.
        if let Some(v) = week.filter(|_| third > 90.0) {
            cut(ui, pos2(left, at.top() + 47.0), third, &tf!("7 günde {}", "{} in 7 days", change(v)), 13.0, if v < 0.0 { BAD } else { GOOD });
        } else if named && third > 90.0 {
            cut(ui, pos2(left, at.top() + 47.0), third, &market, 13.0, INK2);
        }
        warnings(ui, c);
        return;
    };
    if unique {
        let p = Part { label: &i.name, on: o.isim, font: display(20.0), ink, tip: tip(o.isim) };
        if part(ui, pos2(left, y), first, p).0.clicked() {
            press_name(o);
        }
        y += 27.0;
    } else if named {
        // A rare's name is made up at random, so there is nothing to search by.
        title(ui, pos2(left, y), first, &i.name, ink);
        let spot = Rect::from_min_size(pos2(left, y), vec2(first, 24.0));
        ui.interact(spot, ui.id().with("ad"), Sense::hover()).on_hover_text(t("Rare isimleri rastgeledir, aranmaz", "Rare names are random and cannot be searched"));
        y += 27.0;
    }
    let (font, shade) = if named { (body(15.0), if unique { ink } else { INK }) } else { (display(20.0), ink) };
    let p = Part { label: &i.base, on: o.taban, font, ink: shade, tip: tip(o.taban) };
    if part(ui, pos2(left, y), if named { second } else { first }, p).0.clicked() {
        press_base(o, unique);
    }
    y += if named { 21.0 } else { 28.0 };
    let all = tf!("Herhangi bir {}", "Any {}", kind_name(kind));
    let on = any_base(o, unique);
    let p = Part { label: &all, on, font: body(13.5), ink: INK, tip: if on { t("Bütün tabanlarda arıyor", "Searching every base") } else { t("Tabana bakmadan bu türün hepsinde ara", "Search all of this kind whatever the base") } };
    let (resp, end) = part(ui, pos2(left, y), third, p);
    if resp.clicked() {
        press_kind(o, unique);
    }
    let mut line = vec![];
    if i.item_level > 0 && !leveled {
        line.push(tf!("seviye {}", "item level {}", i.item_level));
    }
    if i.corrupted {
        line.push("corrupted".into());
    }
    let mut at = end + 14.0;
    if !line.is_empty() && left + third - at > 40.0 {
        let g = ui.painter().layout_no_wrap(line.join(" · "), body(SMALL), INK2);
        cut(ui, pos2(at, y + 0.5), left + third - at, &line.join(" · "), SMALL, INK2);
        at += g.size().x + 14.0;
    }
    let (p, s) = check::open_affixes(i).unwrap_or_default();
    for (n, id, label) in [(p, "prefix", tf!("{p} boş prefix", "{p} open prefix")), (s, "suffix", tf!("{s} boş suffix", "{s} open suffix"))] {
        let wide = ui.painter().layout_no_wrap(label.clone(), body(SMALL), INK).size().x + 19.0;
        if n == 0 || at + wide > left + third {
            continue;
        }
        let id = check::free_places(id);
        let own = x.rows.iter().position(|r| r.id == id);
        let on = own.is_some_and(|n| x.rows[n].on);
        let tip = if on { t("Aramada. Tıkla: çıkar", "In the search. Click to leave it out") } else { t("Yalnız en az bu kadar boş yeri olanları ara: craft için", "Search only for those with as many free places, to craft on") };
        let (resp, end) = part(ui, pos2(at, y), wide, Part { label: &label, on, font: body(SMALL), ink: INK, tip });
        at = end + 12.0;
        if resp.clicked() {
            match own {
                Some(n) if on => check::remove(&mut x.rows, &mut x.options, n),
                Some(own) => {
                    let row = Row { min: Some(n as f64), ..x.rows[own].clone() };
                    check::add(&mut x.rows, &mut x.options, row);
                }
                // Only what the site knows can be asked of it.
                None => match known_stats(w).into_iter().find(|s| s.id == id) {
                    Some(s) => check::add(&mut x.rows, &mut x.options, Row { min: Some(n as f64), ..added(&s) }),
                    None => w.app.lock().tell(t("Trade sitesinin mod listesi henüz gelmedi", "The trade site's list of modifiers has not come yet")),
                },
            }
        }
    }
    warnings(ui, c);
}

/// The modifiers the site can search for.
fn known_stats(w: &World) -> Vec<StatText> {
    let list = std::fs::read(w.app.cfg.cache("modlar.json")).ok().and_then(|b| serde_json::from_slice(&b).ok());
    search::stat_texts(&list.unwrap_or_default())
}

/// A line for a modifier the item does not have.
fn added(s: &StatText) -> Row {
    Row { id: s.id.clone(), text: s.text.clone(), kind: ADDED.into(), tier: None, roll: None, value: None, min: None, max: None, on: true, range: None, twins: s.twins.clone() }
}

fn warnings(ui: &mut Ui, c: &Check) {
    for m in &c.warnings {
        text(ui, tf!("İstemediğin mod: {m}", "Unwanted modifier: {m}"), 13.5, BAD);
    }
    let new = c.unknown_mods();
    if !new.is_empty() {
        let line = tf!("Trade sitesinin tanımadığı {} mod aramaya katılmadı: {}", "Not searched for, the trade site does not know them ({}): {}", new.len(), new.join(", "));
        ui.add(Label::new(RichText::new(&line).font(body(13.0)).color(AMBER)).truncate()).on_hover_text(new.join("\n"));
    }
}

fn press_name(o: &mut Options) {
    o.isim = !o.isim;
    // A unique's name says its base as well.
    o.taban |= o.isim;
}

/// Only a unique is searched by name; for others that choice means nothing and is left as it was.
fn press_base(o: &mut Options, unique: bool) {
    o.taban = !o.taban;
    if unique {
        o.isim &= o.taban;
    }
}

fn any_base(o: &Options, unique: bool) -> bool {
    !o.taban && !(unique && o.isim)
}

fn press_kind(o: &mut Options, unique: bool) {
    o.taban = any_base(o, unique);
    if unique {
        o.isim = false;
    }
}

/// The kind as the trade site calls it.
fn kind_name(category: &str) -> String {
    let last = category.rsplit('.').next().unwrap_or(category);
    match last {
        "twosword" => "Two-Handed Sword",
        "onesword" => "One-Handed Sword",
        "twoaxe" => "Two-Handed Axe",
        "oneaxe" => "One-Handed Axe",
        "twomace" => "Two-Handed Mace",
        "onemace" => "One-Handed Mace",
        "warstaff" => "Quarterstaff",
        "chest" => "Body Armour",
        "towershield" => "Tower Shield",
        "crestshield" => "Crest Shield",
        "soulcore" => "Soul Core",
        "activegem" => "Skill Gem",
        "supportgem" => "Support Gem",
        "metagem" => "Meta Gem",
        _ => {
            let mut all = last.chars();
            return all.next().map_or(String::new(), |f| f.to_ascii_uppercase().to_string() + all.as_str());
        }
    }
    .into()
}

/// Why this price, in few words: the listings it is the middle of, and how many of them ask less.
/// Nothing where it does not rest on the listings on show.
fn reason(c: &Check) -> Option<(String, String)> {
    let below = match c.cheaper().filter(|_| page::estimated(c))? {
        0 => t("daha ucuzu yok", "none is cheaper").into(),
        1 => t("1 ilan daha ucuz", "1 listing is cheaper").into(),
        n => tf!("{n} ilan daha ucuz", "{n} listings are cheaper"),
    };
    let from = match c.estimate?.samples {
        0 | 1 => t("tek benzer ilandan", "from the one similar listing").into(),
        n => tf!("benzer {n} ilanın ortası", "middle of {n} similar"),
    };
    Some((from, below))
}

/// The price to write at the right of the band, what speaks for less under it, and dimmer what most ask and
/// how far to trust it; returns where each line begins.
fn worth(ui: &Ui, c: &Check, at: Rect, r: Rates, fresh: bool, plain: Option<f64>) -> [f32; 3] {
    let p = ui.painter();
    let dim = |c: Color32| if fresh { c } else { fade(c, PALE) };
    let edge = at.right() - 14.0;
    let top = at.top() + if at.height() > 70.0 { 5.0 } else { 1.0 };
    let asked = page::asking(c, r);
    // For want of an answer an earlier price stands in, and says so.
    let guess = c.guess().filter(|_| asked.is_none());
    let big = match &asked {
        None if guess.is_some() => format!("~{}", cost(guess.map(|g| g.divine), r)),
        Some((n, unit)) => format!("{}{n} {unit}", if c.best().is_some_and(|b| b.approx()) { "~" } else { "" }),
        None if c.busy => "…".into(),
        None => "–".into(),
    };
    let gold = if guess.is_some() { fade(MOLTEN, PALE) } else { dim(MOLTEN) };
    let big = p.layout_no_wrap(big, display(26.0), gold);
    let mut one = edge - big.size().x;
    p.galley(pos2(one, top), big, gold);
    // The number is for one of them, or what to write; the short word where the name is long.
    let say = if page::one_of_many(c, r.exalted) {
        [t("tanesi", "each"); 2]
    } else if c.note(r, true).is_some() && fresh {
        [t("yazılacak fiyat", "price to write"), t("yaz", "write")]
    } else {
        [""; 2]
    };
    if !say[0].is_empty() {
        let long = p.layout_no_wrap(c.item.label().into(), display(20.0), INK).size().x + 40.0;
        let word = |s: &str| p.layout_no_wrap(s.into(), body(13.5), dim(INK2));
        let full = word(say[0]);
        let g = if one - 8.0 - full.size().x > at.left() + long { full } else { word(say[1]) };
        one -= 8.0 + g.size().x;
        p.galley(pos2(one, top + 12.0), g, dim(INK2));
    }
    let earlier = match guess.and_then(|g| g.at) {
        Some(at) => tf!("eski fiyat, {}", "old price, {}", old(Some(crate::app::unix_now().saturating_sub(at)))),
        None => t("eski fiyat, stash sayımından", "old price, from the stash count").into(),
    };
    let (word, ink) = match (fresh && guess.is_none(), &asked) {
        (true, _) => page::trust(c),
        (_, Some(_)) => (t("önceki arama", "previous search"), AMBER),
        _ if guess.is_some() => (earlier.as_str(), AMBER),
        _ => ("", INK2),
    };
    // From right to left, the most telling part at the edge.
    let line = |y: f32, parts: &[(&str, f32, Color32)]| {
        let mut x = edge;
        for (s, size, ink) in parts.iter().filter(|p| !p.0.is_empty()) {
            x = p.text(pos2(x, top + y), Align2::RIGHT_TOP, s, body(*size), *ink).left() - 10.0;
        }
        x + 10.0
    };
    let rush = page::rush(c, r).unwrap_or_default();
    let other = page::beside(c, r, asked.as_ref().map_or("", |a| a.1)).join(" · ");
    let most = page::range(c, r.exalted).unwrap_or_default();
    // What of a unique was not looked at says more than who is cheaper.
    let warn = (c.best().is_some() && c.rolls_unasked(&c.rows)).then(|| t("roll'lara bakılmadı", "rolls not looked at").to_string());
    let warned = warn.is_some();
    let (why, told) = match reason(c).filter(|_| fresh && !page::stackable(c)) {
        _ if !fresh => (String::new(), String::new()),
        Some((from, below)) => (from, warn.or(plain.map(|p| tf!("roll'lara bakmadan {}", "{} without the rolls", cost(Some(p), r)))).unwrap_or(below)),
        None if page::stackable(c) => (rush.clone(), String::new()),
        None => (String::new(), warn.unwrap_or_default()),
    };
    // Without a reason the word on trust moves up, and leaves the last line to what most ask.
    let alone = why.is_empty() && told.is_empty();
    let up = if alone { (word, 13.0, ink) } else { ("", 13.0, ink) };
    let down = if alone { ("", 13.0, ink) } else { (word, 13.0, ink) };
    // The small panel has no button at its foot that says what sells fast.
    let last = if at.width() < 450.0 && !alone && !rush.is_empty() && !page::stackable(c) { &rush } else { &most };
    let shade = if c.item.stack > 1 { INK } else { INK2 };
    // Beside the advice there is no room for the sum in another coin: its tip has it.
    let (other, more) = if alone || page::stackable(c) { (other, String::new()) } else { (String::new(), other) };
    let out = [one, line(30.0, &[(&told, 13.0, if warned { AMBER } else { dim(INK) }), (&why, 13.0, dim(INK)), up, (&other, 13.0, dim(shade))]), line(47.0, &[down, (last, 13.0, dim(INK2))])];
    if c.note(r, true).is_some() {
        let spot = Rect::from_min_max(pos2(out[1].min(out[0]), at.top()), at.max);
        tip(ui.interact(spot, ui.id().with("fiyat"), Sense::hover()), &[more, page::how().into()]);
    }
    out
}

/// The ready-made searches. One that is chosen waits for "Search", as every other change does.
fn presets(ui: &mut Ui, w: &World, c: &Check, x: &mut Draft) {
    if c.first.is_empty() && !c.item.priced_by_mods() {
        return;
    }
    let mut chosen = None;
    let share = w.app.lock().prefs.fiyat_pay;
    chips(ui, |ui| {
        ui.spacing_mut().item_spacing.x = 6.0;
        for p in Preset::ALL {
            if p == Preset::Taban && check::kind_of(&c.item).category.is_none() {
                continue;
            }
            // Without the base there is nothing left of "Craft base".
            let on = p == x.options.onayar && (p != Preset::Taban || x.options.taban);
            let same = page::needless(p, c, share);
            let r = ui.add_enabled_ui(!same, |ui| pill(ui, p.name(), on)).inner;
            if r.on_hover_text(page::about(p, c)).on_disabled_hover_text(page::needless_why()).clicked() {
                chosen = Some(p);
            }
        }
    });
    if let Some(p) = chosen {
        ready_made(c, x, p, share);
    }
}

fn ready_made(c: &Check, x: &mut Draft, p: Preset, share: f64) {
    let (mut rows, options) = check::apply(&c.item, &c.first, p, share);
    x.options = page::keep_sale(options, &x.options);
    check::keep_added(&x.rows, &mut rows, &mut x.options);
    x.rows = rows;
}

// ---- the lines ----

/// A bound that is typed or turned with the wheel. `true`: Enter was pressed.
fn bound(ui: &mut Ui, id: impl std::hash::Hash, v: &mut Option<f64>, base: Option<f64>, on: &mut bool, hint: &str, called: &str) -> bool {
    let f = number_as(ui, id, v, BOX, hint, !*on);
    name(ui, &f, called);
    if f.changed() {
        *on = true;
    }
    let notches = |i: &InputState| -> f32 {
        i.events.iter().map(|e| if let Event::MouseWheel { delta, .. } = e { delta.y } else { 0.0 }).sum()
    };
    let turned = if f.contains_pointer() { ui.input(notches) } else { 0.0 };
    if turned != 0.0 {
        if let Some(now) = v.or(base) {
            let times = (turned.abs().round() as usize).max(1);
            *v = Some((0..times).fold(now, |v, _| turn(v, turned > 0.0)));
            *on = true;
        }
        ui.input_mut(|i| (i.raw_scroll_delta, i.smooth_scroll_delta) = (Vec2::ZERO, Vec2::ZERO));
    }
    // What could not be read is not searched for.
    f.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) && unread(ui).is_none_or(|u| u.0 != f.id)
}

/// One notch of the wheel: about a twentieth, whole steps for all but small fractions.
fn turn(v: f64, up: bool) -> f64 {
    let step = if v.fract() != 0.0 && v.abs() < 10.0 { 0.1 } else { (v.abs() / 20.0).round().max(1.0) };
    let new = if up { v + step } else { v - step };
    (new * 100.0).round() / 100.0
}

impl Lookup {
    /// The lines of the search and, with `all` of them, a field for adding one.
    fn filters(&mut self, ui: &mut Ui, w: &World, c: &Check, all: bool) -> bool {
        let Some(x) = &mut self.draft else { return false };
        let mut search = false;
        let mut todo: Option<(usize, Todo)> = None;
        if !x.rows.is_empty() {
            // Only where some of the lines may be missing does it matter which may not.
            let few = x.options.en_az.is_some_and(|n| n < modifiers(&x.rows));
            let must = x.options.sart.clone();
            let from = &x.from.0;
            let shown = |r: &Row| all || Draft::shows(from, r);
            search |= numbers(ui, c.id, &mut x.rows, &shown);
            let before = x.undo.as_ref().map(|u| &u.0 .0);
            let own = x.rows.iter().filter(|r| own_number(&r.id).is_none() && shown(r)).map(|r| r.id.starts_with("alan:"));
            let high = whole_lines(own, if self.adding.trim().len() < 2 { 286.0 } else { 160.0 });
            // The bar has its place whether there is one or not.
            let wide = ui.available_width() - 10.0;
            // Without any line there is nothing to keep apart from the rest.
            if high > 0.0 {
                ScrollArea::vertical().id_salt(("satirlar", c.id)).max_height(high).show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 0.0;
                let mut group = None;
                for (n, r) in x.rows.iter_mut().enumerate().filter(|(_, r)| own_number(&r.id).is_none() && shown(r)) {
                    // The item's own numbers stand apart from its modifiers.
                    let own = r.id.starts_with("alan:");
                    if group.replace(own).is_some_and(|g| g != own) {
                        let (at, _) = ui.allocate_exact_size(vec2(wide, GAP), Sense::hover());
                        ui.painter().hline(at.x_range(), at.center().y, Stroke::new(1.0_f32, AXIS));
                    }
                    let was = before.and_then(|b| b.iter().find(|b| b.id == r.id)).and_then(|b| b.min).filter(|m| r.min != Some(*m));
                    let mut own = None;
                    search |= line(ui, wide, (c.id, n), r, self.steps.get(&r.id).map_or(&[], |s| s), was, (few && r.on && !r.id.starts_with("alan:")).then(|| must.contains(&r.id)), &mut own);
                    todo = own.map(|t| (n, t)).or(todo.take());
                }
                });
            }
        }
        match todo {
            Some((n, Todo::Must)) => {
                let id = x.rows[n].id.clone();
                x.options.toggle_must(&id);
            }
            Some((n, Todo::Drop)) => check::remove(&mut x.rows, &mut x.options, n),
            Some((n, Todo::Tier(step))) => check::pick_tier(&mut x.rows, n, &step),
            None => {}
        }
        if !all || !adds(c) {
            return search;
        }
        let r = field(ui, &mut self.adding, t("Mod ekle: \"can\", \"ateş direnci\", \"fire resist\"…", "Add a modifier: \"maximum life\", \"fire resist\"…"), 0.0);
        if self.adding.trim().len() < 2 {
            // Nothing to add: Enter searches, as in the boxes.
            return search | (self.adding.trim().is_empty() && r.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)));
        }
        if self.stats.is_empty() {
            self.stats = known_stats(w);
        }
        let found = search::find_stats_for(&self.stats, &self.adding, 6, check::kind_of(&c.item).category.unwrap_or(""));
        if found.is_empty() {
            muted(ui, t("Böyle bir mod yok", "No such modifier"));
        }
        let mut chosen = (r.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter))).then_some(0);
        for (n, s) in found.iter().enumerate() {
            let (at, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 22.0), Sense::click());
            name(ui, &resp, &s.text);
            if resp.hovered() || n == 0 {
                ui.painter().rect_filled(at, 2.0, TILE);
            }
            let kind = search::stat_kind(&s.id);
            ui.painter().text(at.right_center() - vec2(8.0, 0.0), Align2::RIGHT_CENTER, kind, body(SMALL), INK2);
            cut(ui, at.min + vec2(8.0, 2.0), at.width() - 90.0, &s.text, BODY, MODS);
            if hand(resp).clicked() {
                chosen = Some(n);
            }
        }
        if let Some(s) = chosen.and_then(|n| found.get(n)) {
            check::add(&mut x.rows, &mut x.options, added(s));
            self.adding.clear();
        }
        search
    }

    /// What unfolds the rest, what of it differs from the usual, and the button that searches. `true`: pressed.
    fn tools(&mut self, ui: &mut Ui, c: &Check, alone: bool, at: &hud::Place) -> bool {
        let Some(x) = &mut self.draft else { return false };
        let (all, _) = ui.allocate_exact_size(vec2(ui.available_width(), 28.0), Sense::hover());
        let mut right = ui.new_child(UiBuilder::new().max_rect(all).layout(Layout::right_to_left(Align::Center)));
        let sure = go(&mut right, c, x, alone);
        let room = Rect::from_min_max(all.min, pos2(right.min_rect().left() - 10.0, all.bottom()));
        let mut left = ui.new_child(UiBuilder::new().max_rect(room).layout(Layout::left_to_right(Align::Center)));
        let ui = &mut left;
        ui.spacing_mut().item_spacing.x = 6.0;
        let hidden = folded(&x.rows, &x.from.0);
        if hidden != (0, 0) || adds(c) {
            let label = fold_label(hidden);
            let tip = if at.mods { t("Yalnız aranan modları göster", "Show only what is searched for") } else { t("Eşyanın öbür modlarını göster, mod ekle. Böyle kalır.", "Show the item's other modifiers and add some. It stays so.") };
            if pill(ui, &label, at.mods).on_hover_text(tip).clicked() {
                hud::change(&Lookup::default(), |p| p.mods = !p.mods);
            }
        }
        let tip = if at.filters { t("Filtreleri katla", "Fold the filters away").into() } else { setting(c, x).join("\n") };
        if pill(ui, t("Filtreler", "Filters"), at.filters).on_hover_text(tip).clicked() {
            hud::change(&Lookup::default(), |p| p.filters = !p.filters);
        }
        // Never by itself: it asks the site once more.
        let mut rolls = false;
        if c.rolls_unasked(&x.rows) && !c.busy && c.link.is_some() {
            let tip = t("Bütün modları en az bu eşyadaki değerlerle arar: siteye bir istek", "Searches for every modifier at least as high as here: one request to the site");
            if link(ui, t("Roll'larımla ara", "Search with my rolls")).on_hover_text(tip).clicked() {
                ready_made(c, x, Preset::Birebir, 0.0);
                self.plain = c.best().map(|b| b.divine);
                rolls = true;
            }
        }
        // Nothing that narrows the search may do so unseen: what the player chose in amber, the usual dimmer.
        let own = unusual(c, x);
        let usual: Vec<String> = narrowing(c, x).into_iter().filter(|s| !own.contains(s)).collect();
        if !at.filters && own.len() + usual.len() > 0 {
            let mut job = text::LayoutJob::default();
            for (n, s) in own.iter().chain(&usual).enumerate() {
                if n > 0 {
                    job.append(" · ", 0.0, text::TextFormat::simple(body(13.0), INK2));
                }
                job.append(s, 0.0, text::TextFormat::simple(body(13.0), if n < own.len() { AMBER } else { INK2 }));
            }
            let own = job.text.replace(" · ", "\n");
            let r = ui.add(Label::new(job).truncate().sense(Sense::click()));
            name(ui, &r, "etkin filtreler");
            if hand(r).on_hover_text(own).clicked() {
                hud::change(&Lookup::default(), |p| p.filters = true);
            }
        }
        sure || rolls
    }

    /// What is asked of the listing rather than the item. Returns whether to search, and whether even if nothing changed.
    fn options(&mut self, ui: &mut Ui, c: &Check, alone: bool, rates: Rates, version: u64) -> (bool, bool) {
        let Some(x) = &mut self.draft else { return (false, false) };
        let (mut search, mut sure) = (false, false);
        let gear = check::kind_of(&c.item).category.is_some();
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
            let o = &mut x.options;
            if let Some(want) = &c.bulk {
                together(ui, "k-ödeme", |ui| {
                    let list: Vec<_> = choices(&PAID).into_iter().filter(|(v, _)| v != want).collect();
                    _ = combo(ui, ("ödeme", c.id), &list, &mut o.odeme);
                });
                together(ui, "k-satıcı", |ui| {
                    // The exchange knows only these two.
                    let mut who = if o.durum == "any" { "any" } else { "online" }.to_string();
                    if combo(ui, ("satıcı", c.id), &choices(&SELLERS), &mut who) {
                        o.durum = who;
                    }
                });
                if !c.listings.is_empty() {
                    together(ui, "kaç tane", |ui| {
                        muted(ui, t("Kaç tane", "How many"));
                        let mut on = true;
                        bound(ui, ("kaç tane", c.id), &mut self.want, Some(c.item.stack as f64), &mut on, "", t("Kaç tane", "How many"));
                        let want = self.want.filter(|v| *v >= 1.0 && v.fract() == 0.0).map(|v| v.min(1e6) as u32);
                        if self.want.is_some() && want.is_none() {
                            text(ui, t("tam sayı yaz, en az 1", "a whole number, at least 1"), 13.0, BAD);
                        }
                        if self.buy.as_ref().map(|b| b.0) != want.map(|w| (w, version, self.cheap)) {
                            self.buy = want.map(|w| ((w, version, self.cheap), c.plan(w, self.cheap)));
                        }
                        if let (Some(want), Some((_, found))) = (want, &self.buy) {
                            let (line, ink, tip) = cheapest(found.as_ref().map(|p| &p.buy), want, rates);
                            text(ui, line, 14.0, ink).on_hover_text(tip);
                        }
                    });
                }
            } else {
                together(ui, "k-satış", |ui| _ = combo(ui, ("satış", c.id), &choices(&SALE), &mut o.durum));
                together(ui, "k-süre", |ui| _ = combo(ui, ("süre", c.id), &choices(&LISTED), &mut o.sure));
                together(ui, "k-para", |ui| _ = combo(ui, ("para", c.id), &choices(&MONEY), &mut o.fiyat));
                if gear {
                    let list = if c.item.rarity == Rarity::Unique { choices(&UNIQUE) } else { choices(&RARITY) };
                    together(ui, "k-rarity", |ui| _ = combo(ui, ("rarity", c.id), &list, &mut o.rarity));
                }
                together(ui, "k-corrupted", |ui| _ = combo(ui, ("corrupted", c.id), &choices(&CORRUPT), &mut o.corrupted));
                let chosen = modifiers(&x.rows);
                // Always there, so that nothing moves as lines are switched on and off.
                if x.rows.iter().any(|r| !r.id.starts_with("alan:")) {
                    together(ui, "en az", |ui| {
                        muted(ui, t("En az", "At least"));
                        let (mut v, mut on) = (Some(o.en_az.unwrap_or(chosen).min(chosen) as f64), false);
                        search |= bound(ui, ("en az", c.id), &mut v, None, &mut on, "", t("En az kaç mod", "At least how many mods"));
                        if on {
                            o.en_az = v.filter(|v| *v >= 1.0).map(|v| (v as usize).min(chosen));
                            let until = ui.input(|i| i.time) + TOLD;
                            self.told = v.and_then(|v| not_so(v, chosen)).map(|s| (s, until));
                        }
                        muted(ui, tf!("/ {chosen} mod", "of {chosen} mods"));
                    });
                }
            }
            if c.bulk.is_some() {
                together(ui, "ara", |ui| sure = go(ui, c, x, alone));
            }
        });
        (search, sure)
    }

    fn plan(&self) -> Option<&Plan> {
        self.buy.as_ref()?.1.as_ref()
    }

    /// What to buy of a listing.
    fn take(&self, n: usize) -> Option<&check::Pay> {
        self.plan()?.pay.iter().find(|p| p.listing == n)
    }

    /// As tall whether there is something to show or not. `true`: the search was loosened.
    fn listings(&mut self, ui: &mut Ui, w: &World, c: &Check, r: Rates, alone: bool, fresh: bool) -> bool {
        let high = if c.bulk.is_some() || self.open.is_some() { ROOMY } else { LISTINGS };
        let (all, _) = ui.allocate_exact_size(vec2(ui.available_width(), high), Sense::hover());
        let ui = &mut ui.new_child(UiBuilder::new().max_rect(all).layout(Layout::top_down(Align::Min)));
        ui.set_clip_rect(all.intersect(ui.clip_rect()));
        ui.painter().rect_filled(all, 2.0, fade(DEEP, 0.7));
        if c.listings.is_empty() {
            return self.draft.as_mut().is_some_and(|x| nothing(ui, c, x, all));
        }
        let picked = picked(c);
        let cols = Columns::new(all.left(), all.width(), picked.len(), c.bulk.is_some());
        let measure = c.bulk.as_ref().map(|_| page::measure(c, r.exalted));
        let counted = if page::estimated(c) { c.counted() } else { vec![] };
        let some = counted.contains(&true);
        // Where the player's own price would stand; none where they are not in the order of price.
        let own = c.best().map(|b| b.divine).filter(|_| some && c.options.sira == Sort::Fiyat && !c.options.ters);
        let place = own.and_then(|own| c.listings.iter().position(|l| l.divine.is_some_and(|v| v >= own))).filter(|n| *n > 0);
        let out = ScrollArea::vertical().id_salt(("ilanlar", c.id)).auto_shrink(false).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.spacing_mut().item_spacing.y = 1.0;
            if c.busy || !fresh {
                // Still readable, but not the answer to what is chosen now.
                ui.set_opacity(0.9);
            }
            for (n, l) in c.listings.iter().enumerate() {
                if place == Some(n) && self.open == Some(n - 1) {
                    // The tag stands above the line, where the buttons of the one unfolded are.
                    ui.add_space(15.0);
                }
                let pressed = ui.scope(|ui| {
                    let out = some && counted.get(n) == Some(&false);
                    if out {
                        ui.multiply_opacity(PALE);
                    }
                    listing(ui, n, l, r, measure, self.take(n), self.open == Some(n), &cols, &picked, out)
                });
                let at = pressed.response.rect;
                if place == Some(n) {
                    mark(ui, at, cols.worth, &page::asking(c, r).map_or(String::new(), |a| format!("{} {}", a.0, a.1)));
                }
                if pressed.inner {
                    self.open = if self.open == Some(n) { None } else { Some(n) };
                }
                if self.open == Some(n) {
                    details(ui, w, c, l, self.take(n));
                }
            }
            if c.rest.is_empty() {
                return false;
            }
            let label = if c.loading { t("Devamı geliyor…", "Loading more…").to_string() } else { tf!("Devamını getir ({} ilan daha)", "Load more ({} to go)", c.rest.len()) };
            let (at, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 26.0), Sense::click());
            name(ui, &resp, "devamı");
            ui.painter().text(at.center(), Align2::CENTER_CENTER, label, body(13.0), if resp.hovered() { MOLTEN } else { INK2 });
            hand(resp).clicked()
        });
        // Reaching the end asks once by itself; should that fail, pressing the line asks again.
        let end = out.state.offset.y > 0.0 && out.state.offset.y + out.inner_rect.height() > out.content_size.y - 40.0;
        let wants = out.inner || end && alone && self.more != c.listings.len();
        if wants && !c.busy && !c.loading && !c.rest.is_empty() && w.app.check_more() {
            self.more = c.listings.len();
        }
        false
    }
}

/// What is made of a number of modifiers that cannot be.
fn not_so(v: f64, chosen: usize) -> Option<String> {
    match v {
        v if v < 1.0 => Some(tf!("En az 1 olur: {chosen} modun hepsi aranıyor", "It takes at least 1: all {chosen} mods are asked for")),
        v if v > chosen as f64 => Some(tf!("{chosen} mod seçili: en çok {chosen} olur", "{chosen} mods are chosen: it takes {chosen} at most")),
        v if v.fract() != 0.0 => Some(tf!("Tam sayı olur: {} aranıyor", "It takes a whole number: {} are asked for", v as usize)),
        _ => None,
    }
}

/// Where the price to write stands among the listings.
fn mark(ui: &Ui, row: Rect, x: f32, price: &str) {
    let (p, y) = (ui.painter(), row.top() - 0.5);
    p.hline(row.x_range(), y, Stroke::new(1.0_f32, MOLTEN));
    let g = p.layout_no_wrap(tf!("sen: {price}", "you: {price}"), body(11.0), COAL);
    let tag = Rect::from_min_size(pos2(x - 4.0, y - 14.0), vec2(g.size().x + 10.0, 14.0));
    p.rect_filled(tag, 2.0, MOLTEN);
    p.galley(tag.center() - g.size() / 2.0, g, COAL);
}

/// Whether modifiers the item does not have can be asked for.
fn adds(c: &Check) -> bool {
    c.item.rarity != Rarity::Currency && c.bulk.is_none()
}

/// The button that searches. `true`: pressed.
fn go(ui: &mut Ui, c: &Check, x: &Draft, alone: bool) -> bool {
    // Golden only when it is needed: nothing searched yet, or a change that waits for the player.
    let (first, edited) = (c.link.is_none(), x.edited());
    let label = if first && c.listings.is_empty() { t("İlanları getir", "Show listings") } else if edited { t("Ara", "Search") } else { t("Yenile", "Refresh") };
    // The same question again has to wait for the site, and one nothing can answer is not asked.
    let resting = !first && !edited && !alone;
    let ready = !c.busy && !resting && check::problem(&x.rows).is_none();
    let mut r = ui.add_enabled_ui(ready, |ui| if first || edited && !c.busy { main_btn(ui, label) } else { btn(ui, label) }).inner;
    if resting && !c.busy {
        r = r.on_disabled_hover_text(t("Site sınırı doldu, birazdan yeniden açılır", "The site's limit is reached, this opens again in a moment"));
    }
    r.clicked()
}

fn chosen(list: &[(&'static str, &'static str, &'static str)], v: &str) -> String {
    list.iter().find(|x| x.0 == v).map_or(v.into(), |x| t(x.1, x.2).into())
}

/// Every filter as it is set now.
fn setting(c: &Check, x: &Draft) -> Vec<String> {
    let o = &x.options;
    let mut out = vec![];
    if c.item.priced_by_mods() {
        out.push(o.onayar.name().into());
    }
    out.extend([chosen(&SALE, &o.durum), chosen(&LISTED, &o.sure), chosen(&MONEY, &o.fiyat)]);
    if check::kind_of(&c.item).category.is_some() {
        out.push(chosen(if c.item.rarity == Rarity::Unique { &UNIQUE } else { &RARITY }, &o.rarity));
    }
    out.push(chosen(&CORRUPT, &o.corrupted));
    let mods = modifiers(&x.rows);
    if let Some(n) = o.en_az.filter(|n| *n < mods) {
        out.push(tf!("{mods} moddan en az {n}", "at least {n} of {mods} mods"));
    }
    out
}

/// Those that leave listings out although every search starts with them, and what of a unique is not asked for.
fn narrowing(c: &Check, x: &Draft) -> Vec<String> {
    let o = &x.options;
    let mut out: Vec<String> = [(&SALE[..], &o.durum, "any"), (&LISTED, &o.sure, ""), (&MONEY, &o.fiyat, ""), (&CORRUPT, &o.corrupted, "")]
        .into_iter()
        .filter(|(_, v, all)| v != all)
        .map(|(list, v, _)| chosen(list, v))
        .collect();
    // Once there is a price it says so itself, beside the button that asks for them.
    if c.link.is_none() && c.rolls_unasked(&x.rows) {
        out.insert(0, t("roll'lar aranmıyor", "rolls not searched").into());
    }
    out
}

/// Lines folded away: modifiers, and the item's own numbers and sums, which are none.
fn folded(rows: &[Row], from: &[Row]) -> (usize, usize) {
    let hidden = rows.iter().filter(|r| !Draft::shows(from, r));
    let (mods, rest): (Vec<&Row>, Vec<&Row>) = hidden.partition(|r| !r.id.starts_with("alan:") && r.kind != "toplam");
    (mods.len(), rest.len())
}

fn fold_label(hidden: (usize, usize)) -> String {
    let many = |n: usize, tr: &str, en: &str| match n {
        0 => None,
        1 => Some(format!("1 {}", t(tr, en))),
        n => Some(format!("{n} {}{}", t(tr, en), t("", "s"))),
    };
    let said: Vec<String> = [many(hidden.0, "mod", "mod"), many(hidden.1, "özellik", "detail")].into_iter().flatten().collect();
    if said.is_empty() { t("Mod ekle", "Add a mod").into() } else { format!("+{}", said.join(", ")) }
}

/// Those of them that are not what every search of such an item has unless the player says so.
fn unusual(c: &Check, x: &Draft) -> Vec<String> {
    let first = check::options(&c.item, &c.first);
    let usual = Draft { id: x.id, rows: x.rows.clone(), options: Options { en_az: None, ..first }, from: x.from.clone(), undo: None };
    let usual = setting(c, &usual);
    setting(c, x).into_iter().filter(|s| !usual.contains(s)).collect()
}

/// What to know before buying so: pieces far above the going price, or why the cheapest seller is left out.
fn caution(p: &Plan, want: u32, c: &Check, r: Rates) -> Option<(String, Color32)> {
    let short = if p.buy.pieces < want { tf!("Yalnız {} tane bulundu. ", "Only {} found. ", whole(p.buy.pieces as f64)) } else { String::new() };
    if p.dear > 0 {
        let (sum, unit) = total(p.dear_divine, p.dear, true, r.exalted);
        if p.fair == 0 {
            return Some((tf!("{short}Hepsi piyasadan pahalı ({sum} {unit})", "{short}All of them are above the going price ({sum} {unit})"), AMBER));
        }
        let (fair, dear) = (whole(p.fair as f64), whole(p.dear as f64));
        return Some((tf!("{short}Bu fiyata yalnızca {fair} var, kalan {dear} tanesi pahalı ({sum} {unit})", "{short}Only {fair} at this price, the other {dear} are dear ({sum} {unit})"), AMBER));
    }
    if !short.is_empty() {
        return Some((short.trim_end().into(), AMBER));
    }
    // Two ways to choose from: what the other would change.
    if p.cheapest_sellers > p.fewest_sellers {
        let (off, unit) = total((p.fewest_divine - p.cheapest_divine).max(0.0), p.buy.pieces, true, r.exalted);
        let (few, all) = (p.fewest_sellers, p.cheapest_sellers);
        return Some((if p.buy.divine <= p.cheapest_divine + 1e-9 {
            tf!("En ucuz yol, {all} satıcıdan; {few} satıcıdan alırsan {off} {unit} fazla", "The cheapest way, from {all}; from {few} it is {off} {unit} more")
        } else {
            tf!("{few} satıcıdan; en ucuz yol {all} satıcıdan, {off} {unit} daha az", "From {few}; the cheapest way is from {all}, {off} {unit} less")
        }, INK2));
    }
    let (n, why) = p.skipped?;
    let l = c.listings.get(n)?;
    let why = match why {
        Skip::Away => t("çevrimdışı", "is offline").into(),
        Skip::Stock => t("stoğu bir alıma yetmiyor", "has too few for one trade").into(),
        Skip::Short(n, 1) => tf!("yalnız {} tane var", "has only {}", whole(n as f64)),
        Skip::Short(n, lot) => tf!("{}'lik gruplarla en çok {} tane satabiliyor", "in lots of {} can sell only {}", whole(lot as f64), whole(n as f64)),
        Skip::Least(n) => tf!("en az {} satıyor", "sells at least {}", whole(n as f64)),
        Skip::Lots(n) => tf!("yalnız {}'in katlarını satıyor", "sells only in lots of {}", whole(n as f64)),
    };
    Some((tf!("En ucuz satıcı ({}) atlandı: {why}", "The cheapest seller ({}) is left out: {why}", l.seller), INK2))
}

/// What so many pieces cost at the least, in a few words and in full.
fn cheapest(b: Option<&check::Buy>, want: u32, r: Rates) -> (String, Color32, String) {
    let Some(b) = b else {
        return (t("satan yok", "none for sale").into(), INK2, t("İlanlardaki paranın kuru ya da stoğu bilinmiyor", "The stock or the currency's rate of these listings is unknown").into());
    };
    let (sum, unit) = total(b.divine, b.pieces, true, r.exalted);
    let (n, from) = (whole(b.pieces as f64), b.from.len());
    let tip = tf!("Eldeki ilanlardan: {from} satıcıdan {n} tane. Satırlarda kaçar tane alacağın yazar.", "With these listings: {n} from {from} sellers. The lines say how many of each.");
    match b.pieces {
        p if p < want => (format!("{sum} {unit}"), AMBER, tip),
        // Far more than asked for: the sum is not for what was typed, and has to say so.
        p if p > want.saturating_add(want / 2) => (tf!("en az {n} alınıyor: {sum} {unit}", "sold from {n} up: {sum} {unit}"), AMBER, format!("{tip}\n{}", t("Satıcılar daha azını satmıyor. Az sayıda almak için oyun içi borsa daha uygundur.", "Sellers do not sell fewer. For a small number the in-game exchange suits better."))),
        p if p > want => (tf!("{n} tanesi {sum} {unit}", "{n} for {sum} {unit}"), MOLTEN, format!("{tip}\n{}", t("Satıcılar tam bu sayıya bölmüyor", "Sellers do not split it to this very number"))),
        _ => (format!("{sum} {unit}"), MOLTEN, tip),
    }
}

/// The place of the listings while there are none: loading, a problem or no such thing for sale.
/// `true`: the search was loosened.
fn nothing(ui: &mut Ui, c: &Check, x: &mut Draft, all: Rect) -> bool {
    let p = ui.painter();
    if c.busy {
        let cols = Columns::new(all.left(), all.width(), picked(c).len(), c.bulk.is_some());
        for n in 0..9 {
            let (y, a) = (all.top() + 26.0 * n as f32 + 7.0, 0.9 - 0.08 * n as f32);
            let stops: Vec<f32> = [cols.price].into_iter().chain(cols.values.iter().copied()).chain((cols.level < cols.age).then_some(cols.level)).chain([cols.age, cols.seller]).collect();
            for (n, x) in stops.iter().enumerate() {
                let room = stops.get(n + 1).unwrap_or(&cols.end) - x;
                p.rect_filled(Rect::from_min_size(pos2(*x, y), vec2((room * 0.6).min(80.0), 11.0)), 3.0, fade(RAISED, a));
            }
        }
        return false;
    }
    let mut none = false;
    let (big, small, ink) = if c.error.is_some() {
        (t("İlanlar alınamadı", "The listings could not be loaded"), "", BAD)
    } else if c.link.is_none() {
        (t("Fiyat poe.ninja'dan", "Price from poe.ninja"), t("Tek tek ilanları görmek için \"İlanları getir\"e bas.", "Press \"Show listings\" to see single offers."), INK)
    } else if c.bulk.is_some() {
        (t("Şu an satan yok", "Nobody sells it right now"), t("Başka parayla ya da bütün satıcılarda ara.", "Try another currency, or all sellers."), INK)
    } else if c.rows.is_empty() {
        (t("Trade sitesinde ilanı yok", "No listings on the trade site"), t("Bunlar daha çok oyundaki Currency Exchange'de satılır.", "These mostly sell on the in-game Currency Exchange."), INK)
    } else {
        none = true;
        (t("Benzeri satışta yok", "Nothing similar for sale"), t("Bir satırı kapat ya da aramayı gevşet.", "Switch off a line, or loosen the search."), INK)
    };
    let y = all.center().y - 38.0;
    p.text(pos2(all.center().x, y), Align2::CENTER_CENTER, big, display(18.0), ink);
    let g = p.layout(small.into(), body(13.0), INK2, all.width() - 80.0);
    p.galley(pos2(all.center().x - g.size().x / 2.0, y + 18.0), g, INK2);
    let (values, count) = (x.rows.iter().any(lowers), fewer(&x.rows, &x.options));
    let wider = check::wider_base(&x.options);
    if !none || !values && count.is_none() && wider.is_none() {
        return false;
    }
    let mut pressed = false;
    let spot = Rect::from_min_max(pos2(all.left() + 40.0, y + 48.0), pos2(all.right() - 40.0, y + 82.0));
    ui.scope_builder(UiBuilder::new().max_rect(spot), |ui| {
        ui.columns(2, |cols| {
            cols[0].with_layout(Layout::right_to_left(Align::Center), |ui| {
                if let Some(o) = &wider {
                    if btn(ui, t("Magic ve rare da olsun", "Magic and rare ones too")).clicked() {
                        x.loosen(|_, own| *own = o.clone());
                        pressed = true;
                    }
                } else if ui.add_enabled_ui(values, |ui| btn(ui, t("Değerleri %10 düşür", "Lower values by 10%"))).inner.clicked() {
                    x.loosen(|rows, _| rows.iter_mut().filter(|r| lowers(r)).for_each(|r| r.min = r.min.map(lower)));
                    pressed = true;
                }
            });
            cols[1].with_layout(Layout::left_to_right(Align::Center), |ui| {
                let label = count.map_or(t("Bir mod eksik olsun", "One modifier fewer").into(), |n| tf!("En az {n} mod yeter", "{n} modifiers are enough"));
                if ui.add_enabled_ui(count.is_some(), |ui| btn(ui, &label)).inner.clicked() {
                    x.loosen(|_, o| o.en_az = count);
                    pressed = true;
                }
            });
        });
    });
    pressed
}

/// Item level, quality and rune sockets, which nearly every item has: short names for one line together.
fn own_number(id: &str) -> Option<&'static str> {
    match id.strip_prefix("alan:")?.split_once('/')?.1 {
        "ilvl" => Some(t("Eşya seviyesi", "Item level")),
        "quality" => Some(t("Kalite", "Quality")),
        "rune_sockets" => Some(t("Rune yuvası", "Rune sockets")),
        _ => None,
    }
}

fn numbers(ui: &mut Ui, id: u64, rows: &mut [Row], shown: &dyn Fn(&Row) -> bool) -> bool {
    if !rows.iter().any(|r| own_number(&r.id).is_some() && shown(r)) {
        return false;
    }
    let mut enter = false;
    ui.horizontal(|ui| {
        ui.set_height(25.0);
        ui.spacing_mut().item_spacing.x = 6.0;
        let mut own: Vec<&mut Row> = rows.iter_mut().filter(|r| own_number(&r.id).is_some() && shown(r)).collect();
        own.sort_by_key(|r| ["/ilvl", "/quality", "/rune_sockets"].iter().position(|e| r.id.ends_with(e)));
        for r in own {
            let label = own_number(&r.id).unwrap_or_default();
            let ink = if r.on { INK } else { INK2 };
            let g = ui.painter().layout_no_wrap(label.into(), body(13.0), Color32::PLACEHOLDER);
            let (at, resp) = ui.allocate_exact_size(vec2(g.size().x + 26.0, 25.0), Sense::click());
            name(ui, &resp, label);
            gem(ui.painter(), pos2(at.left() + 13.0, at.center().y), 4.5, if r.on { MOLTEN } else { INK2 }, r.on);
            ui.painter().galley(pos2(at.left() + 26.0, at.center().y - g.size().y / 2.0), g, if resp.hovered() { INK } else { ink });
            let does = if r.on { t("Tıkla: aramadan çıkar", "Click to leave it out") } else { t("Tıkla: aramaya ekle", "Click to search for it") };
            if hand(resp).on_hover_text(does).clicked() {
                r.on = !r.on;
            }
            let base = r.value;
            enter |= bound(ui, ("sayı", id, &r.id), &mut r.min, base, &mut r.on, t("en az", "min"), &format!("{}: {label}", t("en az", "min")));
            ui.add_space(8.0);
        }
    });
    enter
}

/// What the sign of a tier and the share of a roll mean.
fn meaning(r: &Row) -> String {
    let mut out = String::new();
    if let Some(tier) = &r.tier {
        let side = match tier.get(..1) {
            Some("P") => "prefix, ",
            Some("S") => "suffix, ",
            _ => "",
        };
        let n = tier.trim_start_matches(|c: char| !c.is_ascii_digit());
        out += &tf!("\n{tier}: {side}{n}. tier (1 en iyisi)", "\n{tier}: {side}tier {n} (1 is best)");
    }
    if let Some(q) = r.roll {
        out += &tf!("\n%{0}: aralığı içindeki yeri", "\n{0}%: how high it rolled within its range", whole(q * 100.0));
        if let Some(r) = r.range {
            out += &format!(" ({})", span(r));
        }
    }
    out
}

/// "80–99"; with a minus in it dots tell the two apart.
fn span((a, b): (f64, f64)) -> String {
    match (a, b) {
        _ if a == b => num(a),
        _ if a < 0.0 || b < 0.0 => format!("{}…{}", num(a), num(b)),
        _ => format!("{}–{}", num(a), num(b)),
    }
}

/// The ladder of a modifier under its tag; returns the tier pressed.
fn tiers(tag: &Response, steps: &[Step]) -> Option<Step> {
    let mut chosen = None;
    Popup::menu(tag).show(|ui| {
        ui.spacing_mut().item_spacing.y = 1.0;
        for s in steps {
            let (at, resp) = ui.allocate_exact_size(vec2(210.0, 22.0), Sense::click());
            name(ui, &resp, &format!("tier {}", s.tier));
            let p = ui.painter();
            if resp.hovered() || s.here {
                p.rect_filled(at, 2.0, fade(MOLTEN, if resp.hovered() { 0.2 } else { 0.1 }));
            }
            let ink = if s.here { MOLTEN } else { INK };
            p.text(at.left_center() + vec2(8.0, 0.0), Align2::LEFT_CENTER, format!("T{}", s.tier), body(13.0), ink);
            p.text(at.left_center() + vec2(48.0, 0.0), Align2::LEFT_CENTER, span(s.range), body(13.0), ink);
            p.text(at.right_center() - vec2(8.0, 0.0), Align2::RIGHT_CENTER, tf!("seviye {}", "level {}", s.ilvl), body(TINY), INK2);
            if hand(resp).on_hover_text(t("En az bu tier'ı ara", "Search for this tier at least")).clicked() {
                chosen = Some(*s);
            }
        }
    });
    chosen
}

/// What a line asks of the whole search.
enum Todo {
    Drop,
    Must,
    Tier(Step),
}

/// One line of the search: pressing it anywhere but in its numbers puts it in or takes it out.
/// `was`: its least value before the search was loosened. `must`: whether a listing has to have it although
/// not all lines are asked for; `None` where they are.
#[allow(clippy::too_many_arguments)]
fn line(ui: &mut Ui, wide: f32, id: (u64, usize), r: &mut Row, steps: &[Step], was: Option<f64>, must: Option<bool>, todo: &mut Option<Todo>) -> bool {
    let bounded = r.value.is_some() || r.kind == ADDED && r.text.contains('#');
    let (at, resp) = ui.allocate_exact_size(vec2(wide, LINE_HIGH), Sense::click());
    name(ui, &resp, &r.text);
    if !ui.is_rect_visible(at) {
        return false;
    }
    let over = resp.hovered() || ui.rect_contains_pointer(at);
    let p = ui.painter();
    if r.on || over {
        p.rect_filled(at, 2.0, if r.on { fade(MOLTEN, if over { 0.13 } else { 0.08 }) } else { fade(INK, 0.05) });
    }
    let y = at.center().y;
    gem(p, pos2(at.left() + 13.0, y), 4.5, if r.on { MOLTEN } else { INK2 }, r.on);
    let mut left = at.left() + 26.0;
    if let Some(tier) = &r.tier {
        let chip = Rect::from_min_size(pos2(left, y - 8.0), vec2(26.0, 16.0));
        let tag = (!steps.is_empty()).then(|| ui.interact(chip.expand(2.0), ui.id().with(("tier", id)), Sense::click()));
        let lit = tag.as_ref().is_some_and(|t| t.hovered());
        p.rect(chip, 2.0, fade(grade(tier), if lit { 0.3 } else { 0.12 }), Stroke::new(1.0_f32, fade(grade(tier), if lit { 1.0 } else { 0.5 })), StrokeKind::Inside);
        p.text(chip.center(), Align2::CENTER_CENTER, tier, body(TINY), grade(tier));
        left += 33.0;
        if let Some(tag) = tag {
            name(ui, &tag, &format!("tier {}", r.text));
            let tag = hand(tag).on_hover_text(t("Bütün tier'ları göster", "Show every tier"));
            if let Some(step) = tiers(&tag, steps) {
                *todo = Some(Todo::Tier(step));
            }
        }
    }
    let mut right = at.right() - 4.0;
    if r.kind == ADDED {
        let spot = Rect::from_center_size(pos2(right - 7.0, y), vec2(18.0, 20.0));
        let x = ui.interact(spot, ui.id().with(("sil", id)), Sense::click());
        name(ui, &x, "satırı sil");
        let s = Stroke::new(1.5_f32, if x.hovered() { BAD } else { INK2 });
        ui.painter().line_segment([spot.center() - vec2(3.5, 3.5), spot.center() + vec2(3.5, 3.5)], s);
        ui.painter().line_segment([spot.center() + vec2(-3.5, 3.5), spot.center() + vec2(3.5, -3.5)], s);
        if hand(x).on_hover_text(t("Satırı sil", "Remove the line")).clicked() {
            *todo = Some(Todo::Drop);
        }
        right -= 20.0;
    }
    let mut enter = false;
    if bounded {
        let wrong = check::problem(std::slice::from_ref(r)).is_some();
        let wide = 2.0 * BOX + 5.0;
        right -= wide;
        let spot = Rect::from_min_size(pos2(right, at.top()), vec2(wide, at.height()));
        let mut boxes = ui.new_child(UiBuilder::new().max_rect(spot).layout(Layout::left_to_right(Align::Center)));
        boxes.spacing_mut().item_spacing.x = 5.0;
        let base = r.value;
        enter |= bound(&mut boxes, ("az", id), &mut r.min, base, &mut r.on, t("en az", "min"), &format!("{}: {}", t("en az", "min"), r.text));
        // An upper limit is rare: only where it can matter is there a word for it.
        let hint = if r.on || over { t("en çok", "max") } else { "" };
        enter |= bound(&mut boxes, ("cok", id), &mut r.max, base, &mut r.on, hint, &format!("{}: {}", t("en çok", "max"), r.text));
        if wrong {
            for x in [0.0, BOX + 5.0] {
                let at = Rect::from_min_size(spot.min + vec2(x, 0.0), vec2(BOX, spot.height()));
                boxes.painter().rect_stroke(at, 3.0, Stroke::new(1.5_f32, BAD), StrokeKind::Inside);
            }
        }
        right -= 8.0;
    }
    let p = ui.painter();
    if let Some(m) = was {
        let a = p.text(pos2(right, y), Align2::RIGHT_CENTER, tf!("{} idi", "was {}", num(m)), body(TINY), AMBER);
        right = a.left() - 8.0;
    } else if let Some(q) = r.roll {
        // How good the roll is within its tier.
        let c = if q >= 0.8 { MOLTEN } else if q >= 0.5 { GOOD } else { INK2 };
        // The range of a tier says more than the share, and the bar shows the share anyway.
        let says = r.range.filter(|(a, b)| a != b).map_or(percent(q * 100.0), span);
        let says = p.text(pos2(right, y - 2.0), Align2::RIGHT_CENTER, says, body(TINY), c);
        let bar = Rect::from_min_max(pos2(right - 32.0, y + 6.0), pos2(right, y + 8.0));
        p.rect_filled(bar, 1.0, AXIS);
        p.rect_filled(Rect::from_min_size(bar.min, vec2(bar.width() * q.clamp(0.0, 1.0) as f32, 2.0)), 1.0, c);
        right = (right - 40.0).min(says.left() - 8.0);
    }
    let kind = match r.kind.as_str() {
        "explicit" | "ozellik" | ADDED => "",
        "toplam" => t("toplam", "total"),
        k => k,
    };
    if !kind.is_empty() {
        right = p.text(pos2(right, y), Align2::RIGHT_CENTER, kind, body(TINY), INK2).left() - 8.0;
    }
    if let Some(on) = must {
        let g = ui.painter().layout_no_wrap(if on { t("şart", "must") } else { t("şart değil", "optional") }.into(), body(TINY), if on { MOLTEN } else { INK2 });
        let spot = Rect::from_min_max(pos2(right - g.size().x - 12.0, y - 9.0), pos2(right, y + 9.0));
        let tag = ui.interact(spot, ui.id().with(("şart", id)), Sense::click());
        name(ui, &tag, &format!("{}: {}", t("şart", "must"), r.text));
        let edge = if on || tag.hovered() { MOLTEN } else { AXIS };
        ui.painter().rect(spot, 2.0, if on { fade(MOLTEN, 0.14) } else { Color32::TRANSPARENT }, Stroke::new(1.0_f32, edge), StrokeKind::Inside);
        ui.painter().galley(spot.center() - g.size() / 2.0, g, INK2);
        let tip = if on { t("Bu mod her ilanda olmalı. Tıkla: olmasa da olur", "Every listing must have this. Click to make it optional") } else { t("Tıkla: bu mod her ilanda olsun, eksik olabilen öbürleri olsun", "Click: every listing must have this, only the others may be missing") };
        if hand(tag).on_hover_text(tip).clicked() {
            *todo = Some(Todo::Must);
        }
        right = spot.left() - 8.0;
    }
    let ink = match (r.on, r.id.starts_with("alan:")) {
        (true, false) => MODS,
        (true, true) => INK,
        _ => INK2,
    };
    cut(ui, pos2(left, y - 9.0), right - left, &r.text, BODY, ink);
    let does = if r.on { t("Tıkla: aramadan çıkar", "Click to leave it out") } else { t("Tıkla: aramaya ekle", "Click to search for it") };
    if hand(resp).on_hover_text(format!("{}{}\n{does}", r.text, meaning(r))).clicked() {
        r.on = !r.on;
    }
    enter
}

/// What the site answered, in one line.
fn state(ui: &mut Ui, c: &Check, doing: Option<String>) {
    if c.busy {
        text(ui, doing.unwrap_or(t("İlanlar aranıyor…", "Searching the listings…").into()), 13.0, MOLTEN);
    } else if let Some(e) = &c.error {
        ui.add(Label::new(RichText::new(e).font(body(13.0)).color(BAD)).truncate()).on_hover_text(e);
    } else if !c.listings.is_empty() {
        let more = if c.loosened { t(" · birebiri az, daha gevşek arandı", " · few exact ones, searched more loosely") } else { "" };
        // An answer from memory says so.
        let age = crate::app::unix_now().saturating_sub(c.seen);
        let age = if age >= 60 { format!(" · {}", old(Some(age))) } else { String::new() };
        ui.ctx().request_repaint_after(std::time::Duration::from_secs(30));
        let left = match c.uncounted() {
            (0, 0) => String::new(),
            (n, 0) => tf!(" · {n} ilan sayılmadı: fiyatı çok aykırı", " · {n} left out: price far off"),
            (0, n) => tf!(" · {n} ilan sayılmadı: en ucuz 10'a bakılır", " · {n} left out: only the cheapest 10 count"),
            (n, m) => tf!(" · {} ilan sayılmadı: aykırı ya da ilk 10 dışı", " · {} left out: far off or past the cheapest 10", n + m),
        };
        let r = ui.add(Label::new(RichText::new(format!("{}{left}{age}{more}", page::came(c))).font(body(13.0)).color(INK2)).truncate());
        if !left.is_empty() {
            r.on_hover_text(t("Tahmin en ucuz 10 ilandan çıkar; ortadakinin 2,5 katından pahalı ya da yarısından çok ucuz olanlar atılır. Sayılmayanlar listede soluk durur.", "The estimate comes from the cheapest 10, without those above 2.5 times or below 0.4 times the middle one. Listings that do not count are dimmed."));
        }
    } else if c.link.is_some() {
        muted(ui, t("0 ilan", "0 listings"));
    }
}

// ---- the listings ----

/// The lines whose values get a column: the chosen ones but for the item level, which has
/// its own, and for a unique what differs between two of them.
fn picked(c: &Check) -> Vec<&Row> {
    let mut out: Vec<&Row> = c.rows.iter().filter(|r| r.on && !r.id.ends_with("/ilvl") && (r.value.is_some() || r.min.is_some() || r.max.is_some())).collect();
    if c.item.rarity == Rarity::Unique {
        let known = c.rows.iter().any(|r| r.range.is_some());
        let rolls = |r: &&Row| !r.on && !r.id.starts_with("alan:") && r.value.is_some() && (!known || r.range.is_some_and(|(a, b)| a != b));
        // An implicit belongs to the base, so it says less than the unique's own lines.
        let (base, own): (Vec<&Row>, Vec<&Row>) = c.rows.iter().filter(rolls).partition(|r| r.kind == "implicit");
        out.extend(own.into_iter().chain(base));
    }
    out.truncate(3);
    out
}

/// Heads for these columns; those that would read the same say what sets them apart.
fn heads(rows: &[&Row]) -> Vec<String> {
    let plain: Vec<String> = rows.iter().map(|r| short(&r.text)).collect();
    let apart = |(n, r): (usize, &&Row)| match r.kind.as_str() {
        _ if plain.iter().filter(|p| **p == plain[n]).count() < 2 => plain[n].clone(),
        "toplam" => tf!("Top. {}", "Total {}", plain[n]),
        "implicit" => tf!("İmp. {}", "Imp. {}", plain[n]),
        _ if r.text.starts_with("Notable Passive") => format!("Ntbl {}", plain[n]),
        _ => plain[n].clone(),
    };
    rows.iter().enumerate().map(apart).collect()
}

/// A line's text short enough for the head of a column: without its number and small words, in the
/// short forms players use.
fn short(s: &str) -> String {
    const SMALL: [&str; 22] = ["to", "increased", "reduced", "more", "less", "of", "the", "maximum", "total", "toplam", "items", "found", "gain", "gained", "gains", "have", "has", "your", "you", "with", "and", "chance"];
    // What a jewel gives the passives around it: whose it is stands in the tip.
    let s = ["Small Passive Skills in Radius also grant ", "Notable Passive Skills in Radius also grant "].iter().find_map(|p| s.strip_prefix(p)).unwrap_or(s);
    let s = s.replace(" per Second", " /s").replace(" per second", " /s");
    let skip = |w: &&str| w.chars().any(|c| c.is_ascii_digit() || c == '#') || SMALL.contains(&w.to_lowercase().as_str());
    let players = |w: &str| {
        let short = match w.to_lowercase().as_str() {
            "resistance" | "resistances" => "Res",
            "elemental" => "Ele",
            "physical" => "Phys",
            "lightning" => "Light",
            "critical" => "Crit",
            "damage" => "Dmg",
            "charges" => "Chrg",
            "flasks" => "Flask",
            "charms" => "Charm",
            "movement" => "Move",
            "attributes" => "Attr",
            "strength" => "Str",
            "dexterity" => "Dex",
            "intelligence" => "Int",
            "accuracy" => "Acc",
            "regeneration" => "Regen",
            "duration" => "Dur",
            "recovery" => "Recov",
            "projectile" => "Proj",
            _ => w,
        };
        short.to_string()
    };
    let left: Vec<String> = s.split_whitespace().filter(|w| !skip(w)).map(players).collect();
    let out = if left.is_empty() { s } else { left.join(" ").replace("Energy Shield", "ES") };
    let mut all = out.chars();
    all.next().map_or(String::new(), |f| f.to_uppercase().to_string() + all.as_str())
}

/// Where the columns begin; the last one ends at the edge.
struct Columns {
    price: f32,
    worth: f32,
    values: Vec<f32>,
    level: f32,
    age: f32,
    seller: f32,
    end: f32,
}

/// Width of a column with a line's values.
const VALUE: f32 = 68.0;

impl Columns {
    /// `bulk`: the values are the stock and the least that is sold at once, and there is no item level.
    fn new(left: f32, width: f32, values: usize, bulk: bool) -> Columns {
        let price = left + 8.0;
        if bulk {
            let v = price + 212.0;
            return Columns { price, worth: price + 142.0, values: vec![v, v + 66.0], level: v + 124.0, age: v + 124.0, seller: v + 200.0, end: left + width - 12.0 };
        }
        let worth = price + 92.0;
        let first = worth + 64.0;
        let level = first + VALUE * values as f32;
        Columns { price, worth, values: (0..values).map(|n| first + VALUE * n as f32).collect(), level, age: level + 36.0, seller: level + 106.0, end: left + width - 12.0 }
    }
}

/// Names of the columns; pressing one sorts by it, pressing it again turns the order round.
fn columns_head(ui: &mut Ui, c: &Check, x: &mut Draft, rates: Rates) -> bool {
    let picked = picked(c);
    let heads = heads(&picked);
    // Two lines rather than names cut to the same beginning.
    let fit = |ui: &Ui, label: &str, room: f32, ink: Color32| {
        let mut job = text::LayoutJob::simple(label.into(), body(SMALL), ink, room);
        job.wrap.max_rows = 2;
        ui.painter().layout_job(job)
    };
    let narrow = |r: &Row| VALUE - if x.options.sira == Sort::Mod(r.id.clone()) { 16.0 } else { 6.0 };
    let tall = picked.iter().zip(&heads).any(|(r, h)| fit(ui, h, narrow(r), INK).rows.len() > 1);
    let (at, _) = ui.allocate_exact_size(vec2(ui.available_width(), if tall { 38.0 } else { 22.0 }), Sense::hover());
    ui.painter().hline(at.x_range(), at.bottom(), Stroke::new(1.0_f32, AXIS));
    let cols = Columns::new(at.left(), at.width(), picked.len(), c.bulk.is_some());
    let mut new = None;
    let (now, ters) = (x.options.sira.clone(), x.options.ters);
    let any = !c.listings.is_empty();
    let bulk = c.bulk.is_some();
    let measured = page::measure(c, rates.exalted);
    let falls = now == Sort::Fiyat && bulk && measured == Measure::PerEx;
    let mut put = |from: f32, to: f32, label: &str, sort: Option<Sort>, tip: &str| {
        let sort = sort.filter(|_| any);
        let r = Rect::from_min_max(pos2(from - 4.0, at.top()), pos2(to - 4.0, at.bottom()));
        let on = sort.as_ref() == Some(&now);
        let resp = ui.interact(r, ui.id().with(("sutun", from as i32)), if sort.is_some() { Sense::click() } else { Sense::hover() });
        let ink = if on { MOLTEN } else if resp.hovered() && sort.is_some() { INK } else { INK2 };
        let g = fit(ui, label, to - from - if on { 16.0 } else { 6.0 }, ink);
        let size = g.size();
        ui.painter().galley(pos2(from, at.bottom() - 2.0 - size.y), g, ink);
        if on {
            // Which way it is sorted: up means the smallest number first.
            let end = from + size.x + 8.0;
            let c = pos2(end.min(to - 10.0), at.bottom() - 11.0);
            // Cheapest first is most pieces for one exalted first.
            let d = if (matches!(now, Sort::Fiyat | Sort::Yeni | Sort::EnAz) != falls) != ters { -3.0 } else { 3.0 };
            ui.painter().add(Shape::convex_polygon(vec![c + vec2(-4.0, -d), c + vec2(4.0, -d), c + vec2(0.0, d)], MOLTEN, Stroke::NONE));
        }
        if sort.is_some() {
            name(ui, &resp, &format!("{} {label}", t("sırala:", "sort:")));
            let tip = if on { t("Tıkla: ters sırala", "Click to turn the order round") } else { tip };
            if hand(resp).on_hover_text(tip).clicked() {
                new = sort.map(|s| (s, on && !ters));
            }
        }
    };
    let cheap = t("En ucuz önce", "Cheapest first");
    if bulk {
        put(cols.price, cols.worth, t("Teklif", "Offer"), None, "");
        put(cols.worth, cols.values[0], measured.head(), Some(Sort::Fiyat), cheap);
        put(cols.values[0], cols.values[1], t("Stok", "Stock"), Some(Sort::Stok), t("En çok stok önce", "Most in stock first"));
        put(cols.values[1], cols.level, t("En az", "Min"), Some(Sort::EnAz), t("En küçük alım önce", "Smallest purchase first"));
    } else {
        put(cols.price, cols.worth, t("Fiyat", "Price"), Some(Sort::Fiyat), cheap);
    }
    for (n, r) in picked.iter().enumerate() {
        let tip = tf!("{}\nEn yüksek önce", "{}\nHighest first", r.text);
        put(cols.values[n], cols.values[n] + VALUE, &heads[n], Some(Sort::Mod(r.id.clone())), &tip);
    }
    if !bulk {
        put(cols.level, cols.age, "ilvl", Some(Sort::Seviye), t("En yüksek eşya seviyesi önce", "Highest item level first"));
    }
    put(cols.age, cols.seller, t("İlan", "Listed"), Some(Sort::Yeni), t("En yeni önce", "Newest first"));
    put(cols.seller, cols.end, t("Satıcı", "Seller"), None, "");
    let Some(s) = new.filter(|_| !c.busy) else { return false };
    (x.options.sira, x.options.ters) = s;
    true
}

/// One listing in a line; `true` when pressed. `out`: the estimate leaves it out. `each`: for stackables, what every offer is measured in; `take`: how many to buy here.
#[allow(clippy::too_many_arguments)]
fn listing(ui: &mut Ui, n: usize, l: &Listing, r: Rates, each: Option<Measure>, take: Option<&check::Pay>, open: bool, cols: &Columns, picked: &[&Row], out: bool) -> bool {
    need_letters(ui.ctx(), &l.seller);
    let (at, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 25.0), Sense::click());
    name(ui, &resp, &format!("ilan {n}"));
    if !ui.is_rect_visible(at) {
        return resp.clicked();
    }
    let fill = if resp.hovered() || open { hex(0x22333a) } else if n % 2 == 0 { TILE } else { Color32::TRANSPARENT };
    ui.painter().rect_filled(at, 2.0, fill);
    if take.is_some() {
        ui.painter().rect_filled(Rect::from_min_size(at.min, vec2(3.0, at.height())), 0.0, GOOD);
    }
    let y = at.top() + 3.5;
    let put = |from: f32, to: f32, s: &str, c: Color32| cut(ui, pos2(from, y), to - from - 6.0, s, 13.5, c);
    let bulk = each.is_some();
    // What to pay here says more than the rate, which the next column has.
    put(cols.price, cols.worth, &if let Some(p) = take { tf!("{} {} öde", "pay {} {}", num(p.amount), p.currency) } else if bulk { rate(l.amount, l.lot as f64, &l.currency) } else { format!("{} {}", num(l.amount), l.currency) }, if take.is_some() { GOOD } else if out { INK2 } else if bulk { INK } else { MOLTEN });
    // Only what the asked currency does not say already.
    let plain = l.currency == "divine" || l.currency == "exalted" && l.divine.is_some_and(|v| v < 1.0);
    if let Some(m) = each {
        put(cols.worth, cols.values[0], &l.divine.map_or("–".into(), |v| m.say(v, r.exalted)), MOLTEN);
    } else if !plain && l.divine.is_some() {
        put(cols.worth, cols.worth + 70.0, &format!("≈ {}", cost(l.divine, r)), INK2);
    }
    if bulk {
        // Where to buy, how many counts more than how many there are.
        let (stock, ink) = match take {
            Some(p) => (tf!("{} al", "buy {}", whole(p.pieces as f64)), GOOD),
            None => (l.stock.map_or("–".into(), |s| whole(s as f64)), INK),
        };
        put(cols.values[0], cols.values[1], &stock, ink);
        put(cols.values[1], cols.level, &whole(l.lot as f64), INK2);
    }
    for (r, x) in picked.iter().zip(&cols.values) {
        let v = l.value_of(r);
        let ink = match (v, r.value) {
            (None, _) => INK2,
            (Some(v), Some(own)) if v >= own => GOOD,
            _ => INK,
        };
        put(*x, x + VALUE, &v.map_or("–".into(), num), ink);
    }
    if l.ilvl > 0 && !bulk {
        put(cols.level, cols.age, &l.ilvl.to_string(), INK2);
    }
    put(cols.age, cols.seller, &old(l.age), INK2);
    let (word, ink) = match (l.instant, l.online) {
        (true, _) => (t("anında", "instant"), GOOD),
        (_, true) => (t("çevrimiçi", "online"), INK),
        _ => (t("çevrimdışı", "offline"), INK2),
    };
    let word = ui.painter().text(pos2(cols.end, at.center().y), Align2::RIGHT_CENTER, word, body(TINY), ink);
    put(cols.seller, word.left(), &l.seller, INK);
    hand(resp).clicked()
}

fn details(ui: &mut Ui, w: &World, c: &Check, l: &Listing, take: Option<&check::Pay>) {
    let whisper = take.map_or(&l.whisper, |p| &p.whisper);
    Frame::new().fill(DEEP).inner_margin(Margin::symmetric(12, 8)).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.spacing_mut().item_spacing.y = 3.0;
        if !l.base.is_empty() {
            text(ui, &l.base, 13.5, INK);
        }
        page::traits(ui, l, &page::own_values(c), true);
        ui.add_space(3.0);
        row(ui, |ui| {
            if !l.instant && !whisper.is_empty() {
                if btn(ui, t("Mesaj at", "Whisper")).on_hover_text(whisper).clicked() {
                    let line = whisper.clone();
                    w.aside(move |_| crate::chat::send(&line, crate::chat::Into::Chat));
                }
                copy_btn(ui, t("Mesajı kopyala", "Copy whisper"), whisper, false);
            }
            if let Some(link) = &c.link {
                if btn(ui, t("Sitede al", "Buy on the site")).on_hover_text(t("Arama tarayıcında açılır; \"Travel to Hideout\" oradadır", "The search opens in your browser, with \"Travel to Hideout\"")).clicked() {
                    site(w, link);
                }
            }
        });
    });
}

fn site(w: &World, address: &str) {
    if let Err(e) = actions::open_site(address) {
        w.app.lock().tell(&e);
    }
}

fn foot(ui: &mut Ui, w: &World, c: &Check, fresh: bool) {
    let rates = w.app.lock().rates();
    row(ui, |ui| {
        ui.spacing_mut().item_spacing.x = 14.0;
        if let Some(l) = &c.link {
            if link(ui, t("Trade sitesinde aç", "Trade site")).clicked() {
                site(w, l);
            }
        }
        if link(ui, "poe2db").clicked() {
            site(w, &c.item.wiki());
        }
        let selling = c.selling().filter(|_| fresh);
        if selling.is_none() || c.note(rates, true).is_some() {
            page::note_btn(ui, c, rates, fresh, false);
        }
        if let Some((v, exchange)) = selling {
            let each = page::single(c, v, rates.exalted);
            let (line, tip) = if exchange {
                (tf!("Oyun içi borsada sat: tanesi ~{each}", "Sell on the in-game exchange: ~{each} each"), t("Borsa, sitedeki en ucuz satıcının istediğinden fazlasını veriyor (poe.ninja kuru)", "The exchange pays more than the cheapest seller on the site asks (poe.ninja rate)"))
            } else {
                (tf!("Satacaksan tanesi: {each}", "To sell, each: {each}"), t("Stoğu yeterli en ucuz satıcıyla aynı", "The same as the cheapest seller with a fair stock"))
            };
            text(ui, line, 13.0, INK).on_hover_text(tip);
        }
        if link(ui, t("Pencerede aç", "Open in the window")).clicked() {
            w.app.lock().lookup = false;
            super::shell::front();
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_wheel_turns_bounds() {
        assert_eq!((turn(100.0, true), turn(100.0, false)), (105.0, 95.0));
        assert_eq!((turn(3.0, true), turn(1.5, false)), (4.0, 1.4));
        assert_eq!(turn(0.0, false), -1.0);
    }

    #[test]
    fn values_have_a_unit() {
        let r = Rates { exalted: 300.0, chaos: 30.0 };
        assert_eq!(cost(Some(2.0), r), "2 div");
        assert_eq!(cost(Some(0.1), r), "30 ex");
        assert_eq!(cost(None, r), "–");
    }

    fn draft() -> Draft {
        let item = crate::item::parse_clipboard("Item Class: Rings\nRarity: Unique\nAndvarius\nGold Ring\n--------\nItem Level: 50\n").unwrap();
        let row = Row { id: "explicit.a".into(), text: "+92 to maximum Life".into(), kind: "explicit".into(), tier: None, roll: None, value: Some(92.0), min: Some(80.0), max: None, on: true, range: None, twins: vec![] };
        Draft::of(1, (vec![row], check::options(&item, &[])))
    }

    #[test]
    fn several_changes_make_one_search() {
        let mut d = draft();
        d.rows[0].on = false;
        d.options.sure = "1day".into();
        d.watch();
        assert!(d.edited());
        // A line left out just now can still be taken back, until the search is sent.
        assert!(Draft::shows(&d.from.0, &d.rows[0]));
        d.sent();
        assert!(!d.edited() && !Draft::shows(&d.from.0, &d.rows[0]));
        // Changed and changed back: nothing to look for.
        d.rows[0].on = true;
        d.rows[0].on = false;
        assert!(!d.edited());
    }

    #[test]
    fn folded_filters_say_what_they_change() {
        let item = crate::item::parse_clipboard("Item Class: Rings\nRarity: Unique\nAndvarius\nGold Ring\n--------\nItem Level: 50\n").unwrap();
        let c = Check::scene(item, &serde_json::json!({}));
        let mut x = Draft::new(&c);
        assert!(unusual(&c, &x).is_empty(), "{:?}", unusual(&c, &x));
        (x.options.sure, x.options.corrupted) = ("3days".into(), "evet".into());
        assert_eq!(unusual(&c, &x), ["Son 3 gün", "Yalnız corrupted"]);
        x.rows = vec![draft().rows[0].clone(), Row { id: "explicit.b".into(), ..draft().rows[0].clone() }];
        x.options.en_az = Some(1);
        assert_eq!(unusual(&c, &x).last().unwrap(), "2 moddan en az 1");
    }

    #[test]
    fn the_reason_is_given_only_where_there_is_one() {
        let item = crate::item::parse_clipboard("Item Class: Rings\nRarity: Rare\nX Y\nGold Ring\n--------\nItem Level: 80\n").unwrap();
        let of = |old: bool| {
            let l = |d: f64| serde_json::json!({ "amount": d, "currency": "divine", "divine": d });
            Check::scene(item.clone(), &serde_json::json!({ "ilanlar": [l(1.0), l(1.2), l(1.4)], "tahmin": 1.2, "eski": old }))
        };
        assert_eq!(reason(&of(false)), Some(("benzer 3 ilanın ortası".into(), "1 ilan daha ucuz".into())));
        // An estimate from an earlier search says nothing of the listings on show.
        assert_eq!(reason(&of(true)), None);
    }

    #[test]
    fn numbers_of_modifiers_that_cannot_be_are_answered() {
        assert_eq!(not_so(9.0, 3).unwrap(), "3 mod seçili: en çok 3 olur");
        assert!(not_so(0.0, 3).is_some() && not_so(2.5, 3).is_some() && not_so(2.0, 3).is_none());
    }

    #[test]
    fn what_is_folded_is_counted_as_what_it_is() {
        let row = |id: &str, kind: &str, on| Row { id: id.into(), kind: kind.into(), on, ..draft().rows[0].clone() };
        let rows = [row("explicit.a", "explicit", true), row("explicit.b", "explicit", false), row("alan:type_filters/ilvl", "ozellik", false), row("pseudo.c", "toplam", false)];
        assert_eq!(folded(&rows, &[]), (1, 2));
        let item = crate::item::parse_clipboard("Item Class: Rings\nRarity: Unique\nAndvarius\nGold Ring\n--------\nItem Level: 50\n").unwrap();
        let mut c = Check::scene(item, &serde_json::json!({}));
        let mut x = Draft::new(&c);
        (x.options.durum, x.options.corrupted) = ("securable".into(), String::new());
        assert_eq!(narrowing(&c, &x), ["Anında satın al"]);
        x.rows = vec![Row { on: false, range: Some((50.0, 70.0)), ..rows[1].clone() }];
        // Once searched, the button that asks for them stands there instead.
        assert_eq!(narrowing(&c, &x), ["Anında satın al"]);
        c.link = None;
        assert_eq!(narrowing(&c, &x), ["roll'lar aranmıyor", "Anında satın al"]);
        x.rows[0].on = true;
        assert_eq!(narrowing(&c, &x).len(), 1);
    }

    #[test]
    fn results_do_not_undo_what_was_edited_meanwhile() {
        let mut d = draft();
        let mut answer = d.sent();
        answer.0[0].min = Some(70.0);
        d.rows[0].on = false;
        d.follow(answer.clone());
        assert!(!d.rows[0].on && d.edited());
        let mut d = draft();
        d.follow(answer);
        assert!(d.rows[0].min == Some(70.0) && !d.edited());
    }

    #[test]
    fn name_base_and_kind_belong_together() {
        let mut o = Options { isim: true, taban: true, ..draft().options };
        press_name(&mut o);
        assert!(!o.isim && o.taban);
        press_base(&mut o, true);
        assert!(!o.isim && !o.taban);
        press_name(&mut o);
        assert!(o.isim && o.taban);
        press_kind(&mut o, true);
        assert!(!o.isim && !o.taban);
        press_kind(&mut o, true);
        assert!(!o.isim && o.taban);
        // Others have no name to search by: there and back is the same search.
        let first = Options { isim: true, taban: false, ..o };
        let mut o = first.clone();
        assert!(any_base(&o, false));
        press_base(&mut o, false);
        assert!(!any_base(&o, false));
        press_kind(&mut o, false);
        assert!(o == first);
    }

    #[test]
    fn loosening_can_be_taken_back() {
        assert_eq!((lower(80.0), lower(3.0), lower(1.0), lower(1.5), lower(-10.0)), (72.0, 2.0, 1.0, 1.35, -11.0));
        let mut d = draft();
        assert_eq!(fewer(&d.rows, &d.options), None);
        let first = d.rows[0].clone();
        d.rows.push(Row { id: "explicit.b".into(), ..first });
        assert_eq!(fewer(&d.rows, &d.options), Some(1));
        let before = d.sent();
        d.loosen(|rows, _| rows[0].min = Some(72.0));
        d.watch();
        d.loosen(|_, o| o.en_az = Some(1));
        d.watch();
        assert!(d.undo.is_some() && d.edited());
        d.take_back();
        assert!(d.is(&before));
        // An edit of the player's own ends it.
        d.loosen(|rows, _| rows[0].min = Some(72.0));
        d.rows[0].on = false;
        d.watch();
        assert!(d.undo.is_none());
    }

    #[test]
    fn ranges_read_well_with_a_minus() {
        assert_eq!([(80.0, 99.0), (35.0, 35.0), (-20.0, -10.0), (0.5, 1.5)].map(span), ["80–99", "35", "-20…-10", "0,5–1,5"]);
    }

    #[test]
    fn buying_many_says_what_it_costs() {
        let r = Rates { exalted: 300.0, chaos: 30.0 };
        let b = |pieces| check::Buy { pieces, divine: 0.1, from: vec![(0, pieces)] };
        assert_eq!(cheapest(Some(&b(7)), 7, r).0, "30 ex");
        assert_eq!(cheapest(Some(&b(10)), 7, r).0, "10 tanesi 30 ex");
        assert_eq!(cheapest(Some(&b(5)), 7, r).0, "30 ex");
        assert_eq!(cheapest(None, 7, r).0, "satan yok");
    }

    #[test]
    fn the_list_ends_with_a_whole_line() {
        assert_eq!(whole_lines([true, false, false].into_iter(), 286.0), 82.0);
        assert_eq!(whole_lines([false; 20].into_iter(), 286.0), 275.0);
        assert_eq!(whole_lines([true; 20].into_iter(), 160.0), 150.0);
        // A rule that would end the list goes with the line below it.
        assert_eq!(whole_lines([true, true, false].into_iter(), 60.0), 50.0);
    }

    #[test]
    fn columns_have_short_names() {
        assert_eq!(short("+92 to maximum Life"), "Life");
        assert_eq!(short("+38% to Fire Resistance"), "Fire Res");
        assert_eq!(short("Toplam elemental resistance"), "Ele Res");
        assert_eq!(short("Total DPS"), "DPS");
        let belt = ["Flasks gain 0.17 charges per Second", "20% increased Flask Charges gained", "31% increased Charm Effect Duration", "Charms gain 0.2 charges per Second"].map(short);
        assert_eq!(belt, ["Flask Chrg /s", "Flask Chrg", "Charm Effect Dur", "Charm Chrg /s"]);
        let jewel = ["Small Passive Skills in Radius also grant 2% increased Damage", "Notable Passive Skills in Radius also grant 8% increased Critical Damage Bonus", "Notable Passive Skills in Radius also grant 2% increased Attack Speed"].map(short);
        assert_eq!(jewel, ["Dmg", "Crit Dmg Bonus", "Attack Speed"]);
        assert_eq!((kind_name("accessory.ring"), kind_name("armour.chest")), ("Ring".into(), "Body Armour".into()));
        let item = crate::item::parse_clipboard("Item Class: Rings\nRarity: Unique\nAndvarius\nGold Ring\n--------\nItem Level: 50\n").unwrap();
        let mut c = Check::scene(item, &serde_json::json!({}));
        c.rows = draft().rows;
        assert_eq!(picked(&c).len(), 1);
    }
}
