//! Oyunun üstündeki teklif paneli: gelen ve giden teklifler, her düğme oyuna tek satır yazar.

use super::kit::*;
use super::{hud, trades};
use crate::actions;
use crate::app::App;
use crate::deals::{self, Answer, Deals};
use crate::lang::t;
use crate::log::{self, Trade};
use egui::*;

#[derive(Default)]
pub struct Offers {
    open: Vec<Trade>,
    chosen: Option<u64>,
    deals: Deals,
}

/// In a map, where the panel may have to stay away.
fn in_map(app: &App) -> bool {
    app.log().zone.as_ref().is_some_and(|z| z.kind != "h" && z.kind != "t")
}

/// Whether offers show up in the panel, so no other card is needed.
pub fn on_screen(app: &App) -> bool {
    let only_home = app.lock().prefs.ticaret.kasabada;
    hud::place(&Offers::default()).on && !(only_home && in_map(app))
}

/// Seconds after which an unanswered offer no longer covers the game; the page still has it.
const STALE: i64 = 60 * 60;

/// Offers shown at once; the rest is on the page.
const MOST: usize = 5;

impl hud::Panel for Offers {
    fn id(&self) -> &'static str {
        "teklifler"
    }
    fn title(&self) -> String {
        match self.open.len() {
            0 => t("Teklifler", "Offers").into(),
            n => tf!("Teklifler ({n})", "Offers ({n})"),
        }
    }
    fn first(&self) -> hud::Place {
        hud::Place { x: 0.98, y: 0.42, ..Default::default() }
    }
    fn width(&self, small: bool) -> f32 {
        if small { 410.0 } else { 350.0 }
    }

    fn key(&mut self, w: &hud::World) -> Option<u64> {
        self.deals = w.app.lock().prefs.ticaret.clone();
        if self.deals.kasabada && in_map(&w.app) {
            return None;
        }
        let log = w.app.log();
        self.open = log::order(&log.trades).into_iter().filter(|t| !t.done && crate::window::local_time() - t.at < STALE).cloned().collect();
        self.chosen = log.chosen().map(|t| t.id);
        let seen: Vec<_> = self.open.iter().map(|t| (t.id, deals::age(t), t.here, t.messages.len(), &t.price)).collect();
        (!seen.is_empty()).then(|| hud::hash((seen, self.chosen, crate::lang::en(), format!("{:?}", (&self.deals.gelen, &self.deals.giden)))))
    }

    fn draw(&mut self, ui: &mut egui::Ui, w: &hud::World, small: bool) {
        for o in self.open.iter().take(MOST) {
            let picked = self.chosen == Some(o.id) && self.open.len() > 1;
            ui.push_id(o.id, |ui| {
                let edge = if o.here { Some(GOOD) } else if picked { Some(MOLTEN) } else { None };
                let fill = if o.here { hex(0x10251a) } else { PANEL };
                let pad = if small { Margin::symmetric(8, 5) } else { Margin::symmetric(10, 8) };
                plaque(ui, pad, fill, edge, |ui| {
                    ui.spacing_mut().item_spacing = vec2(5.0, 4.0);
                    let answers = self.deals.answers(o.incoming);
                    if small {
                        line(ui, w, o, &answers)
                    } else {
                        // Only the picked offer is unfolded, so many of them still leave the game visible.
                        let full = self.chosen == Some(o.id) || o.here;
                        card(ui, w, o, if full { &answers } else { &answers[..answers.len().min(2)] }, full)
                    }
                });
            });
        }
        if self.open.len() > MOST {
            muted(ui, tf!("ve {} teklif daha", "and {} more", self.open.len() - MOST));
        }
    }
}

fn send(w: &hud::World, o: &Trade, a: &Answer) {
    let (o, a) = (o.clone(), a.clone());
    w.aside(move |app| actions::answer(app, &o, &a));
}

/// The seal, the goods and the price in one row; pressing it picks the offer.
fn head(ui: &mut egui::Ui, w: &hud::World, o: &Trade, room: f32) {
    let (r, resp) = ui.allocate_exact_size(vec2(room, 22.0), Sense::click());
    name(ui, &resp, &o.item);
    let p = ui.painter();
    trades::seal(p, r.left_center() + vec2(10.0, 0.0), 10.0, o);
    let g = p.layout_no_wrap(o.price.clone(), body(BODY), MOLTEN);
    let from = r.right() - g.size().x;
    p.galley(pos2(from, r.center().y - g.size().y / 2.0), g, MOLTEN);
    let mut job = text::LayoutJob::simple_singleline(o.item.clone(), body(BODY), INK);
    job.wrap = text::TextWrapping::truncate_at_width((from - r.left() - 34.0).max(30.0));
    let g = p.layout_job(job);
    p.galley(pos2(r.left() + 27.0, r.center().y - g.size().y / 2.0), g, INK);
    if hand(resp).clicked() {
        w.app.log().pick(o.id);
    }
}

fn line(ui: &mut egui::Ui, w: &hud::World, o: &Trade, answers: &[Answer]) {
    ui.horizontal(|ui| {
        let wide = |s: &str| ui.painter().layout_no_wrap(s.into(), body(SMALL), INK).size().x + 18.0 + ui.spacing().item_spacing.x;
        // The second answer goes first when the names are long.
        let mut n = answers.len().min(2);
        let need = |n: usize| answers.iter().take(n).map(|a| wide(&a.ad)).sum::<f32>() + wide("✓") + wide("×");
        while n > 1 && ui.available_width() - need(n) < 165.0 {
            n -= 1;
        }
        let room = ui.available_width() - need(n);
        head(ui, w, o, room.max(100.0));
        for a in answers.iter().take(n) {
            if mark(ui, &a.ad, false, true).clicked() {
                send(w, o, a);
            }
        }
        ends(ui, w, o, true);
    });
}

/// "Done" writes the trade into the ledger, "close" does not.
fn ends(ui: &mut egui::Ui, w: &hud::World, o: &Trade, small: bool) {
    let (done, close) = if small { ("✓", "×") } else { (t("Bitti", "Done"), t("Kapat", "Close")) };
    if mark(ui, done, true, true).clicked() {
        actions::finish(&w.app, o.id);
    }
    if mark(ui, close, false, true).clicked() {
        actions::trade(&w.app, o.id, false);
    }
}

fn card(ui: &mut egui::Ui, w: &hud::World, o: &Trade, answers: &[Answer], full: bool) {
    for s in [&o.player, &o.note].into_iter().chain(&o.messages) {
        need_letters(ui.ctx(), s);
    }
    head(ui, w, o, ui.available_width());
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing.x = 7.0;
        if o.here {
            badge(ui, t("BURADA", "HERE"), true);
        }
        text(ui, &o.player, 13.0, if o.here { GOOD } else { INK });
        muted(ui, deals::age(o));
        let (worth, away) = {
            let s = w.app.lock();
            (trades::known_worth(&s, o), trades::league_of(&s, o).filter(|l| *l != s.league).map(str::to_string))
        };
        if let Some(l) = away {
            // Prices here are of another league.
            text(ui, l, 13.0, AMBER);
        }
        if let Some(v) = worth.about {
            text(ui, v, 13.0, MOLTEN);
        }
        if let Some(v) = worth.low {
            text(ui, v, 13.0, BAD);
        }
        if let (Some(tab), Some((x, y))) = (&o.tab, o.place) {
            muted(ui, tf!("{tab}: {x}. sütun, {y}. satır", "{tab}: column {x}, row {y}"));
        }
    });
    let said = o.messages.iter().rev().take(2).rev();
    for m in Some(&o.note).filter(|n| !n.is_empty()).into_iter().chain(said) {
        text(ui, format!("“{m}”"), 13.0, INK);
    }
    let (first, rest) = answers.split_at(answers.len().min(trades::FRONT));
    let (key, open, word) = trades::more(ui, o.id);
    chips(ui, |ui| {
        ui.spacing_mut().item_spacing = vec2(5.0, 5.0);
        for a in first {
            if mark(ui, &a.ad, false, true).clicked() {
                send(w, o, a);
            }
        }
        if let (true, Some(tab), Some((x, y))) = (o.incoming && full, o.tab.clone(), o.place) {
            if mark(ui, t("Yerini göster", "Show place"), false, true).clicked() {
                w.app.point_at(&tab, (x, y));
            }
        }
        ends(ui, w, o, false);
        if !rest.is_empty() && mark(ui, word, false, true).clicked() {
            ui.data_mut(|d| d.insert_temp(key, !open));
        }
        for a in rest.iter().filter(|_| open) {
            if mark(ui, &a.ad, false, true).clicked() {
                send(w, o, a);
            }
        }
    });
}
