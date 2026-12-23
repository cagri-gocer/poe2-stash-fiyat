//! Ticaret: teklifler mühürlü mektuplar olarak, biten alışverişlerin defteri ve ayarları.

use super::kit::*;
use super::settings::key_box;
use super::{art, hud, offers, Ui, View};
use crate::actions;
use crate::deals::{self, Answer, Deals, Discord, Rule, Step};
use crate::lang::t;
use crate::ledger::{self, Entry, Sum};
use crate::log::{self, Trade};
use crate::price::Market;
use crate::sound;
use egui::epaint::PathShape;
use egui::*;

/// Whispers shown below the offers.
const WHISPERS: usize = 15;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
enum Tab {
    #[default]
    Letters,
    Ledger,
    Setup,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
enum Span {
    Day,
    #[default]
    Week,
    Month,
    All,
}

#[derive(Default)]
pub struct Page {
    tab: Tab,
    span: Span,
    /// The ledger entry being changed; number 0 for a new one.
    edit: Option<Entry>,
    /// An entry asked to be deleted, until it is confirmed.
    gone: Option<u64>,
    /// The settings while something is being typed.
    draft: Option<Deals>,
    /// The table file written last.
    file: Option<String>,
    /// How many entries of the ledger are shown.
    more: usize,
    /// Column the ledger is sorted by, and whether from the top down.
    sort: (By, bool),
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
enum By {
    #[default]
    Time,
    Item,
    Player,
    Count,
    Price,
}

/// The entries in the order asked for; those without a known price last.
fn sorted<'a>(all: &[&'a Entry], (by, down): (By, bool), m: Option<&Market>) -> Vec<&'a Entry> {
    let mut v = all.to_vec();
    // Newest first among equals.
    v.sort_by_key(|e| std::cmp::Reverse((e.at, e.id)));
    v.sort_by(|a, b| {
        let turn = |o: std::cmp::Ordering| if down { o.reverse() } else { o };
        match by {
            By::Time => turn((a.at, a.id).cmp(&(b.at, b.id))),
            By::Item => turn(a.goods().1.to_lowercase().cmp(&b.goods().1.to_lowercase())),
            By::Player => turn(a.player.to_lowercase().cmp(&b.player.to_lowercase())),
            By::Count => turn(a.goods().0.cmp(&b.goods().0)),
            By::Price => match (a.divine(m), b.divine(m)) {
                (Some(a), Some(b)) => turn(a.total_cmp(&b)),
                (a, b) => b.is_some().cmp(&a.is_some()),
            },
        }
    });
    v
}

/// Leaving the page keeps what was typed.
pub fn flush(u: &mut Ui) {
    if let Some(d) = u.trades.draft.take().filter(|d| *d != u.d.prefs.ticaret) {
        u.set(|p| p.ticaret = d);
    }
}

pub fn show(u: &mut Ui, ui: &mut egui::Ui) {
    let open = u.d.trades.iter().filter(|t| !t.done).count();
    let first = if open > 0 { tf!("Teklifler ({open})", "Offers ({open})") } else { t("Teklifler", "Offers").to_string() };
    let tabs = [(Tab::Letters, first.as_str()), (Tab::Ledger, t("Defter", "Ledger")), (Tab::Setup, t("Yanıtlar ve sesler", "Answers and sounds"))];
    bar(ui, &tabs, &mut u.trades.tab);
    match u.trades.tab {
        Tab::Letters => letters(u, ui),
        Tab::Ledger => book(u, ui),
        Tab::Setup => setup(u, ui),
    }
}

/// Large words on a line, the chosen one lit from below.
fn bar(ui: &mut egui::Ui, tabs: &[(Tab, &str)], now: &mut Tab) {
    let c = art::accent(View::Trades);
    let top = ui.cursor().top();
    let line = ui.available_rect_before_wrap().x_range();
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 26.0;
        for (tab, label) in tabs {
            let size = if ui.max_rect().width() < 520.0 { 16.0 } else { 20.0 };
            let g = ui.painter().layout_no_wrap(label.to_string(), display(size), Color32::PLACEHOLDER);
            let (r, resp) = ui.allocate_exact_size(vec2(g.size().x, 36.0), Sense::click());
            name(ui, &resp, label);
            let on = tab == now;
            let ink = if on { c } else if resp.hovered() { INK } else { INK2 };
            ui.painter().galley(pos2(r.left(), r.center().y - g.size().y / 2.0), g, ink);
            if on {
                ui.painter().hline(r.x_range(), top + 36.0, Stroke::new(3.0_f32, c));
            }
            focus_ring(ui, &resp, r, 3.0);
            if hand(resp).clicked() {
                *now = *tab;
            }
        }
    });
    ui.painter().hline(line, top + 37.0, Stroke::new(1.0_f32, AXIS));
}

// ---- letters ----

const PAPER: Color32 = hex(0xd6c296);
const SHADE: Color32 = hex(0xb39a69);
const PEN: Color32 = hex(0x2a1c0f);
const PEN2: Color32 = hex(0x5e482b);

/// A steady "random" number from 0 to 1.
fn rough(seed: u64, i: usize) -> f32 {
    let mut x = seed.wrapping_mul(0x9e37_79b9_7f4a_7c15) ^ (i as u64).wrapping_mul(0xd6e8_feb8_6659_fd93);
    x ^= x >> 32;
    x = x.wrapping_mul(0xd6e8_feb8_6659_fd93);
    ((x >> 40) as f32) / 16_777_216.0
}

/// A sheet of old paper with torn upper and lower edges.
fn sheet(r: Rect, seed: u64) -> Shape {
    let mut m = Mesh::default();
    let n = (r.width() / 8.0).ceil() as usize;
    for i in 0..=n {
        let x = r.left() + r.width() * i as f32 / n as f32;
        let side = ((x - r.left()).min(r.right() - x) / 26.0).min(1.0);
        let tone = |c: Color32, k: f32| c.lerp_to_gamma(hex(0x6e5632), (1.0 - side) * 0.35 + k);
        let (up, down) = (rough(seed, i) * 2.0, rough(seed, i + 500) * 4.5);
        for (y, c) in [
            (r.top() + up, tone(PAPER, 0.18)),
            (r.top() + 7.0, tone(PAPER, rough(seed, i + 900) * 0.05)),
            (r.bottom() - 16.0, tone(SHADE, rough(seed, i + 1300) * 0.05)),
            (r.bottom() - down, tone(SHADE, 0.3)),
        ] {
            m.colored_vertex(pos2(x, y), c);
        }
        if i > 0 {
            let (a, b) = (4 * (i as u32 - 1), 4 * i as u32);
            for k in 0..3 {
                m.add_triangle(a + k, b + k, a + k + 1);
                m.add_triangle(b + k, b + k + 1, a + k + 1);
            }
        }
    }
    Shape::mesh(m)
}

/// Sealing wax with the first letter of the currency: red for offers to the player, green for their own.
pub fn seal(p: &Painter, c: Pos2, r: f32, o: &Trade) {
    let (wax, deep, light) = if o.incoming { (hex(0xa8281f), hex(0x64120e), hex(0xf0a08c)) } else { (hex(0x23695f), hex(0x0f3a35), hex(0x9fdccf)) };
    let edge: Vec<Pos2> = (0..48)
        .map(|i| {
            let a = i as f32 / 48.0 * std::f32::consts::TAU;
            let s = o.id as f32;
            let k = 1.0 + 0.045 * (a * 3.0 + s).sin() + 0.03 * (a * 5.0 + s * 2.0).sin();
            c + Vec2::angled(a) * r * k
        })
        .collect();
    p.add(PathShape::convex_polygon(edge.iter().map(|q| *q + vec2(0.0, r * 0.09)).collect(), fade(Color32::BLACK, 0.45), Stroke::NONE));
    p.add(PathShape::convex_polygon(edge, wax, Stroke::new((r * 0.05).max(0.8), deep)));
    p.circle(c, r * 0.72, wax.lerp_to_gamma(deep, 0.35), Stroke::new((r * 0.06).max(0.8), deep));
    if r > 14.0 {
        let arc = (0..=14).map(|i| c + Vec2::angled(3.5 + i as f32 * 0.09) * r * 0.86).collect();
        p.add(PathShape::line(arc, Stroke::new(r * 0.07, fade(light, 0.55))));
    }
    let letter = deals::price(&o.price).and_then(|(_, u)| u.chars().next()).map_or("?".into(), |c| c.to_uppercase().to_string());
    let font = display(r * 1.05);
    p.text(c + vec2(0.0, r * 0.05), Align2::CENTER_CENTER, &letter, font.clone(), deep);
    p.text(c, Align2::CENTER_CENTER, &letter, font, light);
}

/// How many answers an offer has in front; the rest wait behind "More".
pub const FRONT: usize = 2;

/// Whether the rest of an offer's buttons is unfolded, and the word that does it.
pub fn more(ui: &egui::Ui, id: u64) -> (egui::Id, bool, &'static str) {
    let key = Id::new(("teklif diğer", id));
    let on = ui.data(|d| d.get_temp(key)).unwrap_or(false);
    (key, on, if on { t("Daha az", "Less") } else { t("Diğer", "More") })
}

/// A button that needs the game; its tip says what it writes.
fn into_game(ui: &mut egui::Ui, on: bool, label: &str, hint: &str) -> bool {
    // `add_enabled_ui` would keep the button from wrapping into the next line.
    let r = ui.add_enabled(on, |ui: &mut egui::Ui| btn(ui, label));
    let off = format!("{hint}\n{}", t("Oyun açıkken çalışır", "Works while the game is running"));
    r.on_hover_text(hint).on_disabled_hover_text(off).clicked()
}

fn letters(u: &mut Ui, ui: &mut egui::Ui) {
    let d = u.d.clone();
    let all = log::order(&d.trades);
    let (closed, open): (Vec<&Trade>, Vec<&Trade>) = all.into_iter().partition(|t| t.done);
    if open.is_empty() {
        nothing(ui);
    } else if !d.game {
        muted(ui, t("Soluk düğmeler oyuna yazar; Path of Exile 2 açılınca çalışır.", "The dimmed buttons write into the game; they work once Path of Exile 2 is running."));
    }
    let two = ui.available_width() >= 760.0 && open.len() > 1;
    columns(ui, if two { &[1.0, 1.0] } else { &[1.0] }, 760.0, |ui, col| {
        ui.spacing_mut().item_spacing.y = 16.0;
        for (_, o) in open.iter().enumerate().filter(|(i, _)| !two || i % 2 == col) {
            ui.push_id(o.id, |ui| letter(u, ui, o));
        }
    });
    if !closed.is_empty() {
        section(ui, |ui| {
            h2(ui, t("Kapananlar", "Closed"));
            for o in closed {
                ui.push_id(o.id, |ui| past(u, ui, o));
            }
        });
    }
    let macros: Vec<_> = d.prefs.makrolar.iter().filter(|m| !m.arama && !m.ad.trim().is_empty() && !m.metin.trim().is_empty()).collect();
    if !macros.is_empty() {
        section(ui, |ui| {
            h2(ui, t("Makroların", "Your macros"));
            chips(ui, |ui| {
                for m in macros {
                    let hint = if m.tus.is_empty() { stand_in(&m.metin) } else { format!("{} ({})", stand_in(&m.metin), m.tus) };
                    if into_game(ui, d.game, &m.ad, &hint) {
                        let m = m.clone();
                        u.aside(move |app| actions::run_macro(app, &m));
                    }
                }
            });
        });
    }
    if d.whispers.is_empty() {
        return;
    }
    section(ui, |ui| {
        h2(ui, t("Diğer mesajlar", "Other messages"));
        ui.spacing_mut().item_spacing.y = 0.0;
        for (at, who, said) in d.whispers.iter().rev().take(WHISPERS) {
            need_letters(ui.ctx(), who);
            need_letters(ui.ctx(), said);
            zone(ui, |ui, side| {
                if side == 0 {
                    mixed(ui, &[(who, BODY, MOLTEN), ("  ", BODY, INK), (said, BODY, INK)]);
                } else {
                    muted(ui, hour(*at));
                }
            });
        }
    });
}

/// An empty desk: a blank sheet waiting for its first seal.
fn nothing(ui: &mut egui::Ui) {
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 150.0), Sense::hover());
    let p = ui.painter();
    let s = Rect::from_center_size(r.center(), vec2(r.width().min(470.0), 122.0));
    p.add(sheet(s, 3));
    p.text(s.center() - vec2(0.0, 13.0), Align2::CENTER_CENTER, t("Bekleyen teklif yok", "No offers waiting"), display(23.0), PEN);
    let line = t("Oyunda biri yazınca mektubu buraya düşer", "When someone whispers you in the game, their letter lands here");
    p.text(s.center() + vec2(0.0, 16.0), Align2::CENTER_CENTER, line, body(13.5), PEN2);
}

/// What an offer card says about the money.
#[derive(Default)]
pub struct Worth {
    pub about: Option<String>,
    /// The price or what the buyer offers is well below it.
    pub low: Option<String>,
}

/// Less than this part of what an item is worth is pointed out.
const LOW: f64 = 0.7999;

/// What the item is worth and whether less is offered.
pub fn known_worth(s: &crate::app::State, o: &Trade) -> Worth {
    let m = s.market();
    let m = m.as_deref();
    let worth = worth_of(s, o);
    let paid = crate::deals::price(&o.price).and_then(|(n, c)| crate::deals::divines(n, &c, m));
    // The last word counts.
    let said = || o.messages.iter().rev().chain(Some(&o.note)).find_map(|t| crate::deals::haggle(&o.price, t, m));
    let bid = o.incoming.then(said).flatten().and_then(|(n, c)| Some((crate::deals::divines(n, &c, m)?, format!("{} {c}", num(n)))));
    // Whole hundredths, so that a rounding is not told as a difference.
    let under = |v: f64, of: f64| whole(((1.0 - v / of) * 100.0).round());
    let low = match (bid, worth, paid) {
        (Some((v, t)), Some(w), _) if v < w * LOW => Some(tf!("{t} öneriyor: tahminin %{} altında", "offers {t}: {}% below the estimate", under(v, w))),
        (Some((v, t)), _, Some(p)) if p > 0.0 => Some(tf!("{t} öneriyor: istediğinin %{} altında", "offers {t}: {}% below your price", under(v, p))),
        (None, Some(w), Some(p)) if o.incoming && p < w * LOW => Some(tf!("Fiyatın tahminin %{} altında", "Your price is {}% below the estimate", under(p, w))),
        _ => None,
    };
    let about = worth.map(|v| {
        let (n, unit) = total(v, 1, false, s.rates().exalted);
        tf!("tahmini değeri {n} {unit}", "worth about {n} {unit}")
    });
    Worth { about, low }
}

/// The league an offer names. What the buyer added may stand right behind it.
pub fn league_of<'a>(s: &'a crate::app::State, o: &'a Trade) -> Option<&'a str> {
    let known = s.leagues.iter().chain([&s.league]).filter(|l| !l.is_empty() && o.league.starts_with(l.as_str())).max_by_key(|l| l.len());
    known.map(|l| l.as_str()).or(Some(o.league.as_str())).filter(|l| !l.is_empty())
}

/// In divines, as last seen by a check or the count of the stash. Only for what is sold, in the league
/// the prices are of.
fn worth_of(s: &crate::app::State, o: &Trade) -> Option<f64> {
    if !o.incoming || !league_of(s, o).is_none_or(|l| l == s.league) {
        return None;
    }
    let asked = o.item.replace(", ", " ");
    let same = |name: &str, base: &str| asked == name || asked == format!("{name} {base}");
    let looked = || s.recent.iter().rev().map(|r| &r.short).find(|x| x.stack <= 1 && x.divine.is_some() && same(&x.name, &x.base))?.divine;
    let counted = || {
        let page = s.pages.iter().find(|p| o.tab.as_ref() == Some(&p.name))?;
        let at = |p: &crate::layout::Pos| matches!(p, crate::layout::Pos::Cell { x, y, .. } if o.place == Some((x + 1, y + 1)));
        let i = &page.items.iter().find(|p| at(&p.pos) && same(p.item.label(), &p.item.base))?.item;
        match s.label(i) {
            crate::render::Label::Priced(p) => Some(p.divine * i.stack as f64),
            _ => None,
        }
    };
    looked().or_else(counted)
}

fn letter(u: &mut Ui, ui: &mut egui::Ui, o: &Trade) {
    for s in [&o.player, &o.item, &o.note].into_iter().chain(&o.messages).chain(&o.tab) {
        need_letters(ui.ctx(), s);
    }
    let game = u.d.game;
    let (worth, league) = {
        let s = u.app.lock();
        (known_worth(&s, o), league_of(&s, o).map_or(String::new(), |l| format!("  ·  {l}")))
    };
    let back = ui.painter().add(Shape::Noop);
    // Where the sheet was folded.
    let mut fold = 0.0;
    let out = Frame::new().inner_margin(Margin { left: 20, right: 18, top: 15, bottom: 19 }).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.spacing_mut().item_spacing.y = 5.0;
        let top = ui.cursor().min;
        let right = ui.max_rect().right();
        // The seal takes the right corner; the words keep clear of it.
        ui.scope(|ui| {
            ui.set_max_width((right - top.x - 96.0).max(120.0));
            ui.set_min_height(92.0);
            let who = if o.incoming { tf!("{} yazdı", "From {}", o.player) } else { tf!("{} adlı oyuncuya yazdın", "To {}", o.player) };
            text(ui, format!("{who}  ·  {}{league}", deals::age(o)), 13.0, PEN2);
            ui.add(Label::new(RichText::new(&o.item).font(display(21.0)).color(PEN)).wrap());
            if let Some(v) = &worth.about {
                text(ui, v, 14.0, PEN);
            }
            if let Some(v) = &worth.low {
                text(ui, v, 14.0, hex(0x8a1f12));
            }
            if o.here {
                text(ui, t("Şu an yanında", "Standing right here with you"), 14.0, hex(0x1f5c2c));
            }
            if let Some(tab) = &o.tab {
                let place = o.place.map_or(String::new(), |(x, y)| tf!(": {x}. sütun, {y}. satır", ": column {x}, row {y}"));
                text(ui, tf!("Sekme {tab}{place}", "Tab {tab}{place}"), 13.0, PEN2);
            }
        });
        for m in Some(&o.note).filter(|n| !n.is_empty()).into_iter().chain(&o.messages) {
            text(ui, format!("“{m}”"), 14.0, PEN);
        }
        let c = pos2(right - 36.0, top.y + 33.0);
        seal(ui.painter(), c, 31.0, o);
        if !o.price.is_empty() {
            let mut size = 17.0;
            let mut g = ui.painter().layout_no_wrap(o.price.clone(), display(size), hex(0x5a130c));
            while g.size().x > 104.0 && size > 11.0 {
                size -= 1.0;
                g = ui.painter().layout_no_wrap(o.price.clone(), display(size), hex(0x5a130c));
            }
            let x = (c.x - g.size().x / 2.0).min(right + 6.0 - g.size().x);
            ui.painter().galley(pos2(x, c.y + 38.0), g, PEN);
        }
        ui.add_space(3.0);
        fold = ui.cursor().top();
        ui.add_space(9.0);
        // Those that cannot be filled in for this offer are left out.
        let answers: Vec<(Answer, String)> = u.d.prefs.ticaret.answers(o.incoming).into_iter().filter_map(|a| deals::fill(&a.metin, o).ok().map(|line| (a, line))).collect();
        let (first, rest) = answers.split_at(answers.len().min(FRONT));
        let say = |u: &mut Ui, ui: &mut egui::Ui, a: &Answer, line: &str| {
            if into_game(ui, game, &a.ad, line) {
                let (o, a) = (o.clone(), a.clone());
                u.aside(move |app| actions::answer(app, &o, &a));
            }
        };
        let (key, open, word) = more(ui, o.id);
        chips(ui, |ui| {
            for (a, line) in first {
                say(u, ui, a, line);
            }
            if let Some((tab, (x, y))) = o.tab.as_ref().zip(o.place).filter(|_| o.incoming) {
                let hint = t("Eşyanın yerini açık stash'in üstünde çerçeveler", "Frames the item's place over the open stash");
                if into_game(ui, game, t("Yerini göster", "Show place"), hint) {
                    u.point_at(tab, x, y);
                }
            }
            let done = main_btn(ui, t("Bitti", "Trade done")).on_hover_text(t("Teklifi kapatır ve deftere yazar", "Closes the offer and writes it into the ledger"));
            if done.clicked() {
                actions::finish(&u.app, o.id);
                u.refresh();
            }
            if btn(ui, word).clicked() {
                ui.data_mut(|d| d.insert_temp(key, !open));
            }
        });
        if open {
            chips(ui, |ui| {
                for (a, line) in rest {
                    say(u, ui, a, line);
                }
                if btn(ui, t("Kapat", "Close")).on_hover_text(t("Alışveriş olmadı; deftere yazılmaz", "No trade was made; nothing goes into the ledger")).clicked() {
                    actions::trade(&u.app, o.id, false);
                    u.refresh();
                }
            });
        }
    });
    let r = out.response.rect;
    let mut all = vec![epaint::RectShape::filled(r.translate(vec2(0.0, 5.0)), 2.0, fade(Color32::BLACK, 0.8)).with_blur_width(14.0).into()];
    if o.here {
        all.push(epaint::RectShape::filled(r.expand(6.0), 6.0, fade(GOOD, 0.55)).with_blur_width(16.0).into());
    }
    all.push(sheet(r, o.id + 7));
    let y = fold;
    all.push(Shape::hline(r.shrink(1.0).x_range(), y, Stroke::new(1.0_f32, fade(hex(0x6e5632), 0.28))));
    all.push(Shape::hline(r.shrink(1.0).x_range(), y + 1.0, Stroke::new(1.0_f32, fade(Color32::WHITE, 0.16))));
    ui.painter().set(back, Shape::Vec(all));
}

/// A closed offer: one line with its way back.
fn past(u: &mut Ui, ui: &mut egui::Ui, o: &Trade) {
    zone(ui, |ui, side| {
        if side == 0 {
            let how = if o.saved.is_some() { t("  defterde", "  in the ledger") } else { "" };
            let ink = if o.saved.is_some() { INK } else { INK2 };
            mixed(ui, &[(&o.item, BODY, ink), ("  ", BODY, INK), (&o.price, BODY, if o.saved.is_some() { MOLTEN } else { INK2 }), (&format!("  {}", o.player), SMALL, INK2), (how, SMALL, GOOD)]);
            return;
        }
        ui.spacing_mut().item_spacing.x = 12.0;
        if erase(ui) {
            actions::trade(&u.app, o.id, true);
            u.refresh();
        }
        if link(ui, t("Geri aç", "Reopen")).clicked() {
            actions::trade(&u.app, o.id, false);
            u.refresh();
        }
        muted(ui, hour(o.at));
    });
}

// ---- ledger ----

impl Span {
    /// How many days the chart draws. A single day says nothing, so today comes with its week.
    fn days(self) -> usize {
        match self {
            Span::Day | Span::Week => 7,
            Span::Month | Span::All => 30,
        }
    }
}

fn book(u: &mut Ui, ui: &mut egui::Ui) {
    let all: Vec<Entry> = u.app.ledger().entries().to_vec();
    let market = u.market.clone();
    let m = market.as_deref();
    let now = crate::window::local_time();
    let today = now.div_euclid(86400) * 86400;
    let from = match u.trades.span {
        Span::Day => today,
        Span::Week => today - 6 * 86400,
        Span::Month => today - 29 * 86400,
        Span::All => i64::MIN,
    };
    let list: Vec<&Entry> = all.iter().filter(|e| e.at >= from).collect();
    let s = ledger::sum(list.iter().copied(), m);
    section(ui, |ui| {
        between(ui, 520.0, |ui, side| {
            if side == 0 {
                h2(ui, t("Kasa", "The till"));
                return;
            }
            let mut spans = [(Span::Day, t("Bugün", "Today")), (Span::Week, t("7 gün", "7 days")), (Span::Month, t("30 gün", "30 days")), (Span::All, t("Tümü", "All"))];
            if ui.layout().prefer_right_to_left() {
                spans.reverse();
            }
            for (v, label) in spans {
                if pill(ui, label, u.trades.span == v).clicked() {
                    (u.trades.span, u.trades.more) = (v, 0);
                }
            }
        });
        ui.add_space(8.0);
        let net = s.earned - s.spent;
        let sign = if net < 0.0 { "−" } else { "" };
        tiles(
            ui,
            true,
            &[
                (format!("{sign}{}", num(net.abs())), t("net divine", "net divine")),
                (num(s.earned), t("kazanç", "earned")),
                (num(s.spent), t("harcama", "spent")),
                (s.sales.to_string(), t("satış", "sales")),
                (s.buys.to_string(), t("alış", "purchases")),
            ],
        );
        if s.unknown > 0 {
            muted(ui, tf!("{} kaydın fiyatı divine'a çevrilemedi, toplamda yok.", "{} entries have no known price and are not in the totals.", s.unknown));
        }
        ui.add_space(6.0);
        chart(ui, &ledger::days(&all, u.trades.span.days(), now, m), today);
    });
    let wide = ui.available_width() >= 900.0;
    let edit = u.trades.edit.clone();
    if let Some(e) = edit {
        edged(ui, art::accent(View::Trades), |ui| change(u, ui, e));
    }
    if wide {
        columns(ui, &[2.1, 1.0], 900.0, |ui, i| if i == 0 { entries(u, ui, &list, m) } else { players(ui, &list, m) });
    } else {
        entries(u, ui, &list, m);
        players(ui, &list, m);
    }
}

/// Earnings upwards, spending downwards, one pair per day.
fn chart(ui: &mut egui::Ui, days: &[Sum], today: i64) {
    let (up, down) = (art::accent(View::Trades), VERDIGRIS);
    let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 150.0), Sense::hover());
    let p = ui.painter();
    let plot = Rect::from_min_max(r.min + vec2(0.0, 22.0), r.max - vec2(0.0, 20.0));
    let (most, least) = days.iter().fold((0.0f64, 0.0f64), |a, d| (a.0.max(d.earned), a.1.max(d.spent)));
    let mut x = r.left();
    for (c, label) in [(up, t("kazanç", "earned")), (down, t("harcama", "spent"))] {
        p.rect_filled(Rect::from_min_size(pos2(x, r.top() + 3.0), Vec2::splat(9.0)), 2.0, c);
        x = p.text(pos2(x + 14.0, r.top() + 7.5), Align2::LEFT_CENTER, label, body(SMALL), INK2).right() + 16.0;
    }
    if most > 0.0 {
        p.text(r.right_top(), Align2::RIGHT_TOP, tf!("en iyi gün {} div", "best day {} div", num(most)), body(SMALL), INK2);
    }
    let all = (most + least).max(0.01) as f32;
    let zero = if most + least > 0.0 { plot.top() + plot.height() * most as f32 / all } else { plot.bottom() };
    let w = plot.width() / days.len() as f32;
    let mut told = None;
    for (i, d) in days.iter().enumerate() {
        let c = Rect::from_min_size(pos2(plot.left() + w * i as f32, plot.top()), vec2(w, plot.height()));
        let hot = resp.hover_pos().is_some_and(|h| h.x >= c.left() && h.x < c.right());
        if hot {
            p.rect_filled(c.expand2(vec2(0.0, 4.0)), 2.0, fade(INK, 0.06));
            told = Some((i, d));
        }
        let half = (w * 0.34).min(15.0);
        let bar = |v: f64, sign: f32, col: Color32| {
            let h = plot.height() * v as f32 / all;
            if v > 0.0 {
                let y = zero - sign * h.max(2.0);
                let round = if sign > 0.0 { CornerRadius { nw: 3, ne: 3, sw: 0, se: 0 } } else { CornerRadius { nw: 0, ne: 0, sw: 3, se: 3 } };
                p.rect_filled(Rect::from_two_pos(pos2(c.center().x - half, zero - sign), pos2(c.center().x + half, y)), round, if hot { col } else { fade(col, 0.88) });
            }
        };
        bar(d.earned, 1.0, up);
        bar(d.spent, -1.0, down);
        let every = days.len().div_ceil((plot.width() / 62.0) as usize + 1).max(1);
        if (days.len() - 1 - i) % every == 0 {
            let at = today - (days.len() - 1 - i) as i64 * 86400;
            let label = if i + 1 == days.len() { t("bugün", "today").to_string() } else { short(at) };
            let half = 22.0;
            let x = c.center().x.clamp(plot.left() + half, plot.right() - half);
            p.text(pos2(x, r.bottom()), Align2::CENTER_BOTTOM, label, body(SMALL), INK2);
        }
    }
    p.hline(plot.x_range(), zero, Stroke::new(1.0_f32, AXIS));
    if let Some((i, d)) = told {
        let at = today - (days.len() - 1 - i) as i64 * 86400;
        let lines = [short(at), tf!("kazanç {} div, {} satış", "earned {} div, {} sales", num(d.earned), d.sales), tf!("harcama {} div, {} alış", "spent {} div, {} purchases", num(d.spent), d.buys)];
        tip(resp, &lines);
    }
}

fn short(at: i64) -> String {
    let (d, m, _) = day_of(at);
    format!("{d} {}", month(m))
}

fn paid(e: &Entry) -> String {
    match e.currency.as_str() {
        "" => "?".into(),
        c => format!("{} {c}", num(e.amount)),
    }
}

/// The price of one, where several changed hands.
fn each(e: &Entry) -> Option<String> {
    let n = e.goods().0;
    (n > 1 && !e.currency.is_empty()).then(|| format!("{} {}", exact(e.amount / n as f64), e.currency))
}

fn entries(u: &mut Ui, ui: &mut egui::Ui, all: &[&Entry], m: Option<&Market>) {
    list(ui, |ui| {
        pad(ui, |ui| {
            between(ui, 430.0, |ui, side| {
                if side == 0 {
                    h2(ui, t("Alışverişler", "Trades"));
                    return;
                }
                if btn(ui, t("Tabloya aktar", "Export table")).on_hover_text(t("Excel'de açılan bir .csv dosyasını programın klasörüne yazar", "Writes a .csv file for Excel into the program's folder")).clicked() {
                    match actions::export_ledger(&u.app) {
                        Ok(f) => u.trades.file = Some(f),
                        Err(e) => u.error = Some(e),
                    }
                }
                if btn(ui, t("Elle ekle", "Add by hand")).clicked() {
                    u.trades.edit = Some(Entry { at: crate::window::local_time(), sold: true, amount: 1.0, currency: "divine".into(), league: u.d.league.clone(), ..Default::default() });
                }
            });
            if let Some(f) = &u.trades.file {
                text(ui, tf!("{f} programın klasörüne yazıldı.", "{f} was written into the program's folder."), SMALL, GOOD);
            }
        });
        if all.is_empty() {
            return empty(ui, t("Bu sürede kayıt yok. Oyunda biten her alışveriş kendiliğinden buraya yazılır.", "Nothing in this time. Every trade you finish in the game is written here by itself."));
        }
        let wide = ui.available_width() >= 560.0;
        let last = if wide { 96.0 } else { 84.0 };
        let cols: &[Col] = if wide { &[(W::Part(1.7), false), (W::Part(1.0), false), (W::Pt(46.0), true), (W::Pt(98.0), true), (W::Pt(98.0), true), (W::Pt(66.0), true), (W::Pt(last), true)] } else { &[(W::Part(1.0), false), (W::Pt(98.0), true), (W::Pt(last), true)] };
        let table = Table::new(ui, cols);
        let heads = [(t("Eşya", "Item"), Some(By::Item)), (t("Oyuncu", "Player"), Some(By::Player)), (t("Adet", "Count"), Some(By::Count)), (t("Fiyat", "Price"), Some(By::Price)), (t("Tanesi", "Each"), None), (t("Zaman", "When"), Some(By::Time)), ("", None)];
        table.row(ui, 30.0, false, |ui, i| {
            let (label, by) = heads[if wide { i } else { [0, 3, 6][i] }];
            let (now, down) = u.trades.sort;
            let arrow = if by != Some(now) { "" } else if down { " ↓" } else { " ↑" };
            let r = Label::new(RichText::new(format!("{label}{arrow}")).font(body(13.0)).color(if arrow.is_empty() { INK2 } else { MOLTEN }));
            let Some(by) = by else { return drop(ui.add(r)) };
            let r = ui.add(r.sense(Sense::click()));
            name(ui, &r, &format!("başlık {label}"));
            focus_ring(ui, &r, r.rect, 2.0);
            if hand(r).clicked() {
                // Words begin with A, numbers and times with the largest.
                u.trades.sort = (by, if by == now { !down } else { !matches!(by, By::Item | By::Player) });
            }
        });
        let shown = 25 + u.trades.more * 50;
        for e in sorted(all, u.trades.sort, m).iter().take(shown) {
            need_letters(ui.ctx(), &e.player);
            ui.push_id(e.id, |ui| {
                table.row(ui, 34.0, false, |ui, i| {
                    let what = if wide { i } else { [0, 3, 6][i] };
                    let (count, item) = e.goods();
                    match what {
                        0 => {
                            let (c, _) = ui.allocate_exact_size(vec2(8.0, 8.0), Sense::hover());
                            ui.painter().circle_filled(c.center(), 4.0, if e.sold { art::accent(View::Trades) } else { VERDIGRIS });
                            say(ui, if e.item.is_empty() { "?" } else if wide { item } else { &e.item }).on_hover_text(if e.sold { t("sattın", "sold") } else { t("aldın", "bought") });
                        }
                        1 => {
                            muted(ui, &e.player);
                        }
                        2 => {
                            muted(ui, if count > 1 { whole(count as f64) } else { String::new() });
                        }
                        4 => {
                            // A single thing costs what its price says.
                            muted(ui, each(e).unwrap_or_default());
                        }
                        3 => {
                            let sign = if e.sold { "+" } else { "−" };
                            let r = text(ui, format!("{sign}{}", paid(e)), BODY, if e.sold { MOLTEN } else { INK2 });
                            if let Some(v) = e.divine(m).filter(|_| e.currency != "divine") {
                                r.on_hover_text(format!("{} div", num(v)));
                            }
                        }
                        5 => {
                            muted(ui, if crate::window::local_time().div_euclid(86400) == e.at.div_euclid(86400) { hour(e.at) } else { short(e.at) });
                        }
                        _ => {
                            let sure = u.trades.gone == Some(e.id);
                            if link(ui, if sure { t("Emin misin?", "Sure?") } else { t("Sil", "Delete") }).clicked() {
                                if sure {
                                    u.app.ledger().remove(e.id);
                                }
                                u.trades.gone = (!sure).then_some(e.id);
                            }
                            if !sure && link(ui, t("Düzelt", "Edit")).clicked() {
                                u.trades.edit = Some((*e).clone());
                            }
                        }
                    }
                });
            });
        }
        if all.len() > shown {
            pad(ui, |ui| {
                if link(ui, &tf!("Daha eski {} kayıt", "{} older entries", all.len() - shown)).clicked() {
                    u.trades.more += 1;
                }
            });
        }
    });
}

fn change(u: &mut Ui, ui: &mut egui::Ui, mut e: Entry) {
    h2(ui, if e.id == 0 { t("Yeni kayıt", "New entry") } else { t("Kaydı düzelt", "Edit entry") });
    chips(ui, |ui| {
        for (v, label) in [(true, t("Sattım", "I sold")), (false, t("Aldım", "I bought"))] {
            if pill(ui, label, e.sold == v).clicked() {
                e.sold = v;
            }
        }
    });
    // The count is kept in front of the name, as the game's trade messages write it.
    row(ui, |ui| {
        let (count, item) = e.goods();
        let (mut n, mut item) = (Some(count as f64), item.to_string());
        let left = ui.available_width() - 150.0;
        let a = field(ui, &mut item, t("Eşya", "Item"), left).changed();
        muted(ui, t("Adet", "Count"));
        let b = number(ui, ("adet", e.id), &mut n, 70.0).changed();
        if a || b {
            let n = n.unwrap_or(1.0).clamp(1.0, 1e6) as u32;
            e.item = if n > 1 { format!("{n} {item}") } else { item };
        }
    });
    row(ui, |ui| {
        let mut n = Some(e.amount);
        number(ui, ("miktar", e.id), &mut n, 90.0);
        e.amount = n.unwrap_or(0.0).max(0.0);
        let own = e.currency.clone();
        let mut units = vec![("divine".to_string(), "divine"), ("exalted".into(), "exalted"), ("chaos".into(), "chaos")];
        if !units.iter().any(|x| x.0 == own) {
            units.push((own.clone(), if own.is_empty() { "?" } else { &own }));
        }
        combo(ui, "birim", &units, &mut e.currency);
        field(ui, &mut e.player, t("Oyuncu", "Player"), 190.0);
        if let Some(v) = each(&e) {
            muted(ui, tf!("tanesi {v}", "{v} each"));
        }
    });
    let mut over = false;
    row(ui, |ui| {
        if main_btn(ui, t("Kaydet", "Save")).clicked() {
            e.item = e.item.trim().into();
            if e.goods().1.is_empty() {
                u.error = Some(t("Eşyanın adını yaz", "Enter the item's name").into());
            } else {
                u.error = None;
                u.app.ledger().put(e.clone(), true);
                over = true;
            }
        }
        over |= btn(ui, t("Vazgeç", "Cancel")).clicked();
    });
    u.trades.edit = (!over).then_some(e);
}

fn players(ui: &mut egui::Ui, all: &[&Entry], m: Option<&Market>) {
    let who = ledger::players(all.iter().copied().filter(|e| !e.player.is_empty()), m);
    if who.is_empty() {
        return;
    }
    list(ui, |ui| {
        pad(ui, |ui| h2(ui, t("Oyuncuya göre", "By player")));
        let table = Table::new(ui, &[(W::Part(1.0), false), (W::Pt(28.0), true), (W::Pt(66.0), true)]);
        table.head(ui, &[t("Oyuncu", "Player"), t("Kez", "×"), "Div"]);
        for (p, s) in who.iter().take(10) {
            table.row(ui, 32.0, false, |ui, i| {
                let net = s.earned - s.spent;
                match i {
                    0 => say(ui, p),
                    1 => muted(ui, (s.sales + s.buys).to_string()),
                    _ => text(ui, format!("{}{}", if net < 0.0 { "−" } else { "+" }, num(net.abs())), BODY, if net < 0.0 { INK2 } else { MOLTEN }),
                };
            });
        }
    });
}

// ---- answers, sounds, keys, Discord ----

fn setup(u: &mut Ui, ui: &mut egui::Ui) {
    let mut d = u.trades.draft.clone().unwrap_or_else(|| u.d.prefs.ticaret.clone());
    section(ui, |ui| {
        h2(ui, t("Oyunun içinde", "Inside the game"));
        let p = offers::Offers::default();
        let mut on = hud::place(&p).on;
        if check(ui, &mut on, t("Teklifler oyunda tıklanabilir bir panelde dursun", "Show offers in a clickable panel over the game")).changed() {
            hud::change(&p, |x| x.on = on);
        }
        if on {
            check(ui, &mut d.kasabada, t("Panel yalnızca hideout'ta ve kasabada görünsün", "Show the panel only in the hideout and in town"));
        }
        let mut toast = u.d.prefs.ticaret_uyari;
        if check(ui, &mut toast, t("Panel görünmüyorsa kısa bir uyarı göster", "Show a short notice when the panel is not visible")).changed() {
            u.set(|p| p.ticaret_uyari = toast);
        }
    });
    section(ui, |ui| {
        h2(ui, t("Hazır yanıtlar", "Prepared answers"));
        muted(ui, t(
            "Her basış oyuna tek satır yazar; GGG'nin kuralı bu. İlk iki yanıt küçük panelde de görünür. Yerine konanlar: {oyuncu}, {esya}, {fiyat}, {mesaj}.",
            "Every press writes one line into the game, as GGG's rules ask. The first two also show in the compact panel. Filled in for you: {player}, {item}, {price}, {message}.",
        ));
        ui.add_space(4.0);
        text(ui, t("Sana yazana", "To buyers"), 15.0, art::accent(View::Trades));
        answers(ui, "gelen", &mut d.gelen, true);
        ui.add_space(10.0);
        text(ui, t("Senin yazdığına", "To sellers you wrote to"), 15.0, art::accent(View::Trades));
        answers(ui, "giden", &mut d.giden, false);
    });
    section(ui, |ui| sounds(u, ui, &mut d));
    section(ui, |ui| {
        h2(ui, t("Teklif kısayolları", "Shortcuts for offers"));
        muted(ui, t("Seçili teklifle çalışır; panelde altın kenarlı olandır. Kutuya tıklayıp tuşa bas, Backspace kaldırır.", "They work on the picked offer, the one with the golden edge. Click a box and press a key; Backspace removes it."));
        for s in Step::ALL {
            ui.horizontal(|ui| {
                let now = d.tuslar.get(s.id()).cloned().unwrap_or_default();
                if let Some(k) = key_box(u, ui, s.title(), &now) {
                    d.tuslar.insert(s.id().into(), k);
                }
                ui.add(Label::new(RichText::new(s.title()).font(body(BODY)).color(INK)).wrap());
            });
        }
        let p = &u.d.prefs;
        let others = [&p.tus_fiyat, &p.tus_pencere, &p.tus_bul, &p.tus_wiki].into_iter().chain(p.makrolar.iter().map(|m| &m.tus));
        let others: Vec<&String> = others.collect();
        let mine: Vec<&String> = d.tuslar.values().filter(|k| !k.is_empty()).collect();
        for (i, k) in mine.iter().enumerate() {
            if others.contains(k) || mine[..i].contains(k) {
                text(ui, tf!("{k} birden fazla yerde seçili; yalnızca biri çalışır.", "{k} is used in more than one place; only one of them works."), SMALL, BAD);
            }
        }
        ui.add_space(4.0);
        muted(ui, t("Vedalaşırken yazılan", "Written as goodbye"));
        field(ui, &mut d.tesekkur, "@{player} thanks, have fun!", 0.0);
        muted(ui, t(
            "Veda iki ayrı basıştır: önce teşekkür gider, sonra alıcı partiden çıkarılır ya da sen satıcının partisinden ayrılırsın. Program kendiliğinden hiçbir şey göndermez.",
            "Goodbye takes two presses: first the thanks, then the buyer leaves your party or you leave the seller's. The program never sends anything by itself.",
        ));
    });
    section(ui, |ui| discord(u, ui, &mut d));

    if d != u.d.prefs.ticaret {
        // While a field is being typed in, nothing is written to the disk.
        if ui.ctx().wants_keyboard_input() {
            u.trades.draft = Some(d);
        } else {
            u.trades.draft = None;
            u.set(|p| p.ticaret = d);
        }
    } else {
        u.trades.draft = None;
    }
}

fn answers(ui: &mut egui::Ui, id: &str, kept: &mut Option<Vec<Answer>>, incoming: bool) {
    let first = deals::first(incoming);
    let mut all = kept.clone().unwrap_or_else(|| first.clone());
    let old = all.clone();
    let (mut gone, mut up) = (None, None);
    let wide = ui.available_width() >= 640.0;
    ui.push_id(id, |ui| {
        for (i, a) in all.iter_mut().enumerate() {
            ui.push_id(i, |ui| {
                let mut tail = |ui: &mut egui::Ui, a: &mut Answer| {
                    check(ui, &mut a.kapat, t("sonra kapat", "then close")).on_hover_text(t("Gönderdikten sonra teklifi kapatır", "Closes the offer after sending"));
                    if i > 0 && link(ui, "↑").on_hover_text(t("Yukarı al", "Move up")).clicked() {
                        up = Some(i);
                    }
                    if erase(ui) {
                        gone = Some(i);
                    }
                };
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 8.0;
                    field(ui, &mut a.ad, t("Ad", "Name"), 142.0);
                    let room = ui.available_width() - if wide { 200.0 } else { 0.0 };
                    field(ui, &mut a.metin, t("Yazılacak", "Text"), room);
                    if wide {
                        tail(ui, a);
                    }
                });
                if !wide {
                    chips(ui, |ui| tail(ui, a));
                    ui.add_space(4.0);
                }
            });
        }
        chips(ui, |ui| {
            if all.len() < 14 && btn(ui, t("Yanıt ekle", "Add answer")).clicked() {
                all.push(Answer { ad: t("Yeni yanıt", "New answer").into(), metin: "@{player} ".into(), kapat: false });
            }
            if kept.is_some() && btn(ui, t("Baştaki hâline dön", "Reset to default")).clicked() {
                all = first.clone();
            }
        });
    });
    if let Some(i) = up {
        all.swap(i, i - 1);
    }
    if let Some(i) = gone {
        all.remove(i);
    }
    if all != old {
        *kept = (all != first).then_some(all);
    }
}

/// A choice of sound with a button to hear it.
fn sound_box(u: &mut Ui, ui: &mut egui::Ui, id: &str, now: &mut String, volume: f32, put: fn(&mut Deals, String)) {
    let own = sound::title(now);
    let mut all: Vec<(String, &str)> = sound::OWN.iter().map(|o| (o.0.to_string(), t(o.1, o.2))).collect();
    if !all.iter().any(|x| x.0 == *now) {
        all.push((now.clone(), &own));
    }
    if combo(ui, id, &all, now) {
        sound::play(now, volume);
    }
    if link(ui, t("Dinle", "Listen")).clicked() {
        sound::play(now, volume);
    }
    if link(ui, t("Dosyadan", "From file")).on_hover_text(t("Kendi .wav dosyanı seç", "Choose your own .wav file")).clicked() {
        u.aside(move |app| actions::pick_sound(app, put));
    }
}

fn sounds(u: &mut Ui, ui: &mut egui::Ui, d: &mut Deals) {
    h2(ui, t("Sesler", "Sounds"));
    check(ui, &mut d.sesli, t("Teklif gelince ses çal", "Play a sound for offers"));
    if !d.sesli {
        return;
    }
    let volume = d.ses_duzeyi;
    let line = |ui: &mut egui::Ui, label: &str| {
        let (r, _) = ui.allocate_exact_size(vec2(118.0, 27.0), Sense::hover());
        ui.painter().text(r.left_center(), Align2::LEFT_CENTER, label, body(BODY), INK);
    };
    row(ui, |ui| {
        line(ui, t("Yeni teklif", "New offer"));
        sound_box(u, ui, "ses", &mut d.ses, volume, |d, f| d.ses = f);
    });
    row(ui, |ui| {
        line(ui, t("Alıcı geldi", "Buyer arrived"));
        sound_box(u, ui, "ses geldi", &mut d.ses_geldi, volume, |d, f| d.ses_geldi = f);
    });
    row(ui, |ui| {
        line(ui, t("Ses düzeyi", "Volume"));
        for v in [0.2, 0.4, 0.6, 0.8, 1.0] {
            if pill(ui, &tf!("%{:.0}", "{:.0}%", v * 100.0), (d.ses_duzeyi - v).abs() < 0.05).clicked() {
                d.ses_duzeyi = v;
                sound::play(&d.ses, v);
            }
        }
    });
    ui.add_space(6.0);
    text(ui, t("Büyük teklifin sesi başka olsun", "Another sound for big offers"), 15.0, art::accent(View::Trades));
    let mut gone = None;
    // `sound_box` hands the picked file over later, so it needs to know its rule without a closure.
    const PUT: [fn(&mut Deals, String); deals::MOST_RULES] = [|d, f| rule(d, 0, f), |d, f| rule(d, 1, f), |d, f| rule(d, 2, f), |d, f| rule(d, 3, f), |d, f| rule(d, 4, f)];
    for (i, r) in d.kurallar.iter_mut().enumerate().take(deals::MOST_RULES) {
        ui.push_id(("kural", i), |ui| {
            row(ui, |ui| {
                let mut n = Some(r.sinir);
                number(ui, "sinir", &mut n, 70.0);
                r.sinir = n.filter(|n| *n > 0.0).unwrap_or(r.sinir);
                combo(ui, "birim", &["divine", "exalted", "chaos"].map(|x| (x.to_string(), x)), &mut r.birim);
                muted(ui, t("ve üstü", "or more"));
                sound_box(u, ui, "ses", &mut r.ses, volume, PUT[i]);
                if erase(ui) {
                    gone = Some(i);
                }
            });
        });
    }
    if let Some(i) = gone {
        d.kurallar.remove(i);
    }
    if d.kurallar.len() < deals::MOST_RULES && btn(ui, t("Kural ekle", "Add rule")).clicked() {
        d.kurallar.push(Rule { sinir: 10.0, birim: "divine".into(), ses: "arp".into() });
    }
}

fn rule(d: &mut Deals, i: usize, file: String) {
    if let Some(r) = d.kurallar.get_mut(i) {
        r.ses = file;
    }
}

fn discord(u: &mut Ui, ui: &mut egui::Ui, d: &mut Deals) {
    h2(ui, t("Discord'dan haber al", "Hear about it on Discord"));
    muted(ui, t(
        "Kendi Discord sunucunda bir kanalın ayarlarından Entegrasyonlar > Webhook adresini kopyala. O kanala yalnızca alıcının adı, eşya, fiyat ve notu gider; hesabın ya da karakterin yazılmaz. Adresi kimseyle paylaşma.",
        "In your own Discord server open a channel's settings, Integrations, Webhooks and copy the address. Only the buyer's name, the item, the price and their note go to that channel, never your account or character. Keep the address to yourself.",
    ));
    chips(ui, |ui| {
        for (v, label) in [(Discord::Kapali, t("Kapalı", "Off")), (Discord::Afk, t("AFK iken", "While AFK")), (Discord::Hep, t("Her teklifte", "Every offer"))] {
            if pill(ui, label, d.discord == v).clicked() {
                d.discord = v;
            }
        }
    });
    if d.discord == Discord::Kapali {
        return;
    }
    let ok = deals::webhook(d.discord_adres.trim());
    ui.horizontal(|ui| {
        let room = ui.available_width() - 130.0;
        let hint = "https://discord.com/api/webhooks/…";
        // The address opens the channel to anyone, so it is not left readable on a stream.
        let id = ui.make_persistent_id("webhook");
        let typing = ui.memory(|m| m.has_focus(id));
        let edit = TextEdit::singleline(&mut d.discord_adres).id(id).password(!typing).hint_text(RichText::new(hint).color(INK2)).font(body(13.5)).margin(Margin::symmetric(10, 5)).desired_width(room - 20.0);
        let r = ui.add(edit);
        name(ui, &r, "webhook");
        if ui.add_enabled(ok, |ui: &mut egui::Ui| btn(ui, t("Dene", "Send a test"))).clicked() {
            let to = d.discord_adres.trim().to_string();
            u.aside(move |app| {
                deals::post(&to, t("PoE 2 Hermes bağlandı. Teklifler buraya düşecek.", "PoE 2 Hermes is connected. Offers will show up here."))?;
                app.lock().say(t("Discord'a gönderildi", "Sent to Discord"));
                Ok(())
            });
        }
    });
    if !typing_now(ui) {
        d.discord_adres = d.discord_adres.trim().into();
    }
    if !d.discord_adres.is_empty() && !ok {
        text(ui, t("Bu bir Discord webhook adresi değil.", "This is not a Discord webhook address."), SMALL, BAD);
    }
}

fn typing_now(ui: &egui::Ui) -> bool {
    ui.ctx().wants_keyboard_input()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::App;

    #[test]
    fn the_ledger_sorts_by_what_is_asked() {
        let e = |id: u64, item: &str, player: &str, amount: f64, currency: &str| Entry { id, at: id as i64, item: item.into(), player: player.into(), amount, currency: currency.into(), ..Default::default() };
        let all = [e(1, "50 Regal Orb", "b", 2.0, "divine"), e(2, "Axe", "C", 9.0, "divine"), e(3, "2 Belt", "a", 1.0, "")];
        let all: Vec<&Entry> = all.iter().collect();
        let ids = |by, down| sorted(&all, (by, down), None).iter().map(|e| e.id).collect::<Vec<_>>();
        assert_eq!([ids(By::Time, true), ids(By::Item, false), ids(By::Player, false), ids(By::Count, true)], [[3, 2, 1], [2, 3, 1], [3, 1, 2], [1, 3, 2]]);
        assert_eq!([ids(By::Price, true), ids(By::Price, false)], [[2, 1, 3], [1, 2, 3]]);
        assert_eq!((each(all[0]), each(all[1]), each(all[2])), (Some("0,04 divine".into()), None, None));
    }

    #[test]
    fn a_low_offer_is_pointed_out() {
        let app = App::new(toml::from_str(include_str!("../../config.ornek.toml")).unwrap());
        let mut s = app.lock();
        s.league = "Standard".into();
        s.recent.clear();
        let mut page = crate::layout::Page::manual();
        page.name = "A".into();
        let item = crate::item::parse_clipboard("Item Class: Rings\nRarity: Rare\nDoom Loop\nGold Ring\n--------\nItem Level: 80\n").unwrap();
        page.put(crate::layout::Pos::Cell { x: 0, y: 0, w: 1, h: 1 }, item.clone());
        s.pages.push(page);
        s.know(&item, 3.0);
        let offer = |price: &str, note: &str, league: &str| Trade { note: note.into(), ..log::parse_offer(&format!("Hi, I would like to buy your Doom Loop Gold Ring listed for {price} in {league} (stash tab \"A\"; position: left 1, top 1)")).unwrap() };
        let offer = |price: &str, note: &str, league: &str| Trade { incoming: true, ..offer(price, note, league) };
        let low = |o: &Trade| known_worth(&s, o).low;
        assert_eq!(low(&offer("3 divine", "", "Standard")), None);
        assert_eq!(low(&offer("2.4 divine", "", "Standard")), None);
        assert_eq!(low(&offer("1.5 divine", "", "Standard")).unwrap(), "Fiyatın tahminin %50 altında");
        assert_eq!(low(&offer("3 divine", "can you do 1.5?", "Standard")).unwrap(), "1,5 divine öneriyor: tahminin %50 altında");
        assert_eq!(low(&offer("3 divine", "can you do 2.7?", "Standard")).unwrap(), "2,7 divine öneriyor: istediğinin %10 altında");
        // Nothing is known of another league, but the asked price is.
        let o = offer("4 divine", "2 div?", "Hardcore");
        assert!(known_worth(&s, &o).about.is_none());
        assert_eq!(low(&o).unwrap(), "2 divine öneriyor: istediğinin %50 altında");
        assert_eq!(low(&offer("1 divine", "", "Hardcore")), None);
        let bulk = Trade { league: "Standard ok?".into(), ..offer("1.5 divine", "", "Standard") };
        assert!(league_of(&s, &bulk) == Some("Standard") && low(&bulk).is_some());
    }
}
