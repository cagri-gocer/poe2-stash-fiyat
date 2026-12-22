//! Uygulamanın penceresi: çerçevesi, sayfalar arası geçiş ve sayfaların ortak verisi.

pub mod check;
pub mod filter;
pub mod find;
pub mod guide;
pub mod images;
pub mod kept;
pub mod kit;
pub mod maps;
pub mod market;
pub mod mods;
pub mod notes;
pub mod raster;
pub mod regex;
pub mod settings;
pub mod shell;
pub mod stash;
pub mod trades;
pub mod tree;
#[cfg(debug_assertions)]
pub mod trial;
mod wic;

use crate::actions::{self, Audit, Done, Maps};
use crate::app::{unix_now, App, Worth};
use crate::check::Check;
use crate::log::{Trade, Zone};
use crate::price::Market;
use crate::report::{self, Snapshot};
use egui::*;
use kept::Kept;
use kit::*;
use std::ops::Deref;
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::Arc;
use std::time::{Duration, Instant};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum View {
    Tree,
    Stash,
    Check,
    Market,
    Trades,
    Maps,
    Filter,
    Regex,
    Mods,
    Guide,
    Notes,
    Settings,
}

impl View {
    pub const ALL: [View; 12] = [
        View::Tree,
        View::Stash,
        View::Check,
        View::Market,
        View::Trades,
        View::Maps,
        View::Filter,
        View::Regex,
        View::Mods,
        View::Guide,
        View::Notes,
        View::Settings,
    ];

    /// Name of its sign, also used by the trial driver.
    pub fn id(self) -> &'static str {
        ["agac", "stash", "fiyat", "piyasa", "ticaret", "harita", "filtre", "regex", "modlar", "rehber", "notlar", "ayarlar"][self as usize]
    }

    pub fn title(self) -> &'static str {
        ["Ağaç", "Stash", "Fiyat bak", "Piyasa", "Ticaret", "Haritalar", "Loot filtresi", "Regex", "Modlar", "Hikâye", "Notlar", "Ayarlar"][self as usize]
    }
}

/// The program's state as the pages see it; replaced as a whole when something changed.
#[derive(Clone, Debug, PartialEq)]
pub struct Live {
    pub tabs: Snapshot,
    pub check: Option<Check>,
    pub trades: Vec<Trade>,
    /// Time, player and text of other whispers, newest last.
    pub whispers: Vec<(i64, String, String)>,
    pub zone: Option<Zone>,
    /// The game is running.
    pub game: bool,
    pub worth: Vec<Worth>,
}

impl Deref for Live {
    type Target = Snapshot;
    fn deref(&self) -> &Snapshot {
        &self.tabs
    }
}

impl Live {
    fn of(app: &App) -> Live {
        let game = crate::window::game().is_some();
        let s = app.lock();
        let (tabs, check, worth) = (report::collect(&s), s.check.clone(), s.worth.clone());
        drop(s);
        let l = app.log();
        Live { tabs, check, trades: l.trades.clone(), whispers: l.whispers.iter().cloned().collect(), zone: l.zone.clone(), game, worth }
    }

    pub fn items_of(&self, tab: usize) -> impl Iterator<Item = &report::Entry> {
        self.items.iter().filter(move |i| i.tab == tab)
    }
}

/// What a piece of work off the drawing thread brings back.
enum News {
    Done(Done),
    /// With the time it was asked for; only the latest one counts.
    Audit(Instant, Result<Audit, String>),
}

pub struct Ui {
    pub ctx: Context,
    pub app: Arc<App>,
    pub d: Arc<Live>,
    pub maps: Arc<Maps>,
    pub market: Option<Arc<Market>>,
    pub kept: Kept,
    /// The loot filter judged against the market; `None` until it is in.
    pub audit: Option<Result<Arc<Audit>, String>>,
    audit_asked: Option<Instant>,
    /// Problem with the last thing pressed.
    pub error: Option<String>,
    pub view: View,
    /// A text field had the keyboard at the end of the last frame.
    typing: bool,
    /// Set when the page changed, so it starts at its top.
    moved: bool,
    news: (Sender<News>, Receiver<News>),
    last_check: Option<u64>,
    pub tree: tree::Page,
    pub find: find::Find,
    pub stash: stash::Page,
    pub check: check::Page,
    pub market_page: market::Page,
    pub maps_page: maps::Page,
    pub filter: filter::Page,
    pub regex: regex::Page,
    pub mods: mods::Page,
    pub guide: guide::Page,
    pub notes: notes::Page,
    pub settings: settings::Page,
}

/// Filter and market barely change, so the audit is repeated only this often by itself.
const AUDIT_EVERY: Duration = Duration::from_secs(10 * 60);

impl Ui {
    pub fn new(app: Arc<App>) -> Ui {
        let ctx = Context::default();
        setup(&ctx);
        images::Images::install(&ctx, app.cfg.cache("simge"), true);
        let d = Arc::new(Live::of(&app));
        let kept = Kept::load(&app.cfg.cache("sayfa.json"));
        let market = app.lock().market();
        Ui {
            ctx,
            maps: Arc::new(actions::maps(&app)),
            market,
            last_check: d.check.as_ref().map(|c| c.id),
            d,
            app,
            kept,
            audit: None,
            audit_asked: None,
            error: None,
            view: View::Tree,
            typing: false,
            moved: false,
            news: channel(),
            tree: Default::default(),
            find: Default::default(),
            stash: Default::default(),
            check: Default::default(),
            market_page: Default::default(),
            maps_page: Default::default(),
            filter: Default::default(),
            regex: Default::default(),
            mods: Default::default(),
            guide: Default::default(),
            notes: Default::default(),
            settings: Default::default(),
        }
    }

    // ---- what pages use ----

    pub fn go(&mut self, v: View) {
        self.flush();
        if self.view != v {
            self.error = None;
        }
        (self.view, self.moved) = (v, true);
        self.ctx.request_repaint();
    }

    /// Shows why something did not work; a success clears the last problem.
    /// Also takes over what the action changed at once.
    pub fn run(&mut self, r: Done) -> bool {
        let ok = r.is_ok();
        self.error = r.err();
        self.refresh();
        self.ctx.request_repaint();
        ok
    }

    /// Runs something slow (writing into the game) off the drawing thread and shows its problem, if any.
    pub fn aside(&self, work: impl FnOnce(&App) -> Done + Send + 'static) {
        let (app, tell, ctx) = (self.app.clone(), self.news.0.clone(), self.ctx.clone());
        std::thread::spawn(move || {
            let _ = tell.send(News::Done(work(&app)));
            ctx.request_repaint();
        });
    }

    /// Writes one line into the game's chat.
    pub fn chat(&self, line: impl Into<String>) {
        let line = line.into();
        self.aside(move |_| crate::chat::send(&line, crate::chat::Into::Chat));
    }

    /// Writes into the search box of the open stash or shop.
    pub fn search_in_game(&self, text: impl Into<String>) {
        let text = text.into();
        self.aside(move |_| crate::chat::send(&text, crate::chat::Into::Search));
    }

    /// Frames a place in a tab over the game; column and row from 1.
    pub fn point_at(&self, tab: &str, x: u32, y: u32) {
        let tab = tab.to_string();
        self.aside(move |app| {
            actions::point_at(app, &tab, x, y);
            Ok(())
        });
    }

    /// Changes settings and saves them.
    pub fn set(&mut self, change: impl FnOnce(&mut crate::config::Prefs)) -> bool {
        let r = actions::set_prefs(&self.app, change);
        self.run(r)
    }

    /// Writes `kept` to the disk; call after changing it.
    pub fn save(&mut self) -> bool {
        let r = self.kept.save(&self.app.cfg.cache("sayfa.json"));
        if let Err(e) = &r {
            self.error = Some(format!("Kaydedilemedi: {e}"));
        }
        r.is_ok()
    }

    /// Judges a filter anew in the background; the result lands in `audit`.
    pub fn ask_audit(&mut self, file: Option<String>) {
        let asked = Instant::now();
        self.audit_asked = Some(asked);
        let (app, tell, ctx) = (self.app.clone(), self.news.0.clone(), self.ctx.clone());
        std::thread::spawn(move || {
            let r = actions::audit(&app, file.as_deref());
            let _ = tell.send(News::Audit(asked, r));
            ctx.request_repaint();
        });
    }

    /// The program is about to end.
    pub fn closing(&mut self) {
        self.flush();
    }

    /// Saves what was typed but not written yet.
    fn flush(&mut self) {
        notes::flush(self);
        settings::flush(self);
    }

    // ---- the frame ----

    /// Takes over the program's state; `true` if the picture has to change.
    pub fn refresh(&mut self) -> bool {
        self.app.lock().expire_message();
        let mut changed = false;
        let now = Live::of(&self.app);
        if now != *self.d {
            self.d = Arc::new(now);
            changed = true;
        }
        if matches!(self.view, View::Tree | View::Maps) {
            let m = actions::maps(&self.app);
            if m != *self.maps {
                self.maps = Arc::new(m);
                changed = true;
            }
        }
        let market = self.app.lock().market();
        if market.as_ref().map(Arc::as_ptr) != self.market.as_ref().map(Arc::as_ptr) {
            (self.market, self.audit_asked) = (market, None);
            changed = true;
        }
        let old = self.audit_asked.is_none_or(|t| t.elapsed() > AUDIT_EVERY);
        if self.market.is_some() && old && matches!(self.view, View::Tree | View::Filter) {
            self.ask_audit(self.filter.file.clone());
        }
        changed
    }

    pub fn frame(&mut self, raw: RawInput) -> FullOutput {
        while let Ok(n) = self.news.1.try_recv() {
            match n {
                News::Done(r) => {
                    self.run(r);
                }
                News::Audit(asked, r) if self.audit_asked == Some(asked) => self.audit = Some(r.map(Arc::new)),
                News::Audit(..) => {}
            }
        }
        // A price check started in the game shows its page.
        let id = self.d.check.as_ref().map(|c| c.id);
        if id != self.last_check {
            if id.is_some() && self.view != View::Check {
                self.go(View::Check);
            }
            if id.is_some() {
                self.last_check = id;
            }
        }
        let ctx = self.ctx.clone();
        ctx.run(raw, |ctx| self.draw(ctx))
    }

    fn draw(&mut self, ctx: &Context) {
        ctx.data_mut(|d| d.remove::<Vec<(String, Rect, bool)>>(Id::new("adlar")));
        self.keys(ctx);
        let narrow = ctx.content_rect().width() < 760.0;
        let bar = Frame::new().fill(VOID).inner_margin(Margin::symmetric(14, 7));
        TopBottomPanel::top("ust").frame(bar).show_separator_line(true).show(ctx, |ui| self.top_bar(ui, narrow));
        let home = self.view == View::Tree;
        if !home {
            let side = Frame::new().fill(VOID).inner_margin(Margin { left: if narrow { 10 } else { 14 }, right: 0, top: 14, bottom: 14 });
            let w = if narrow { 48.0 } else { 144.0 };
            SidePanel::left("menu").frame(side).resizable(false).show_separator_line(false).exact_width(w).show(ctx, |ui| self.menu(ui, narrow));
        }
        CentralPanel::default().frame(Frame::new().fill(VOID)).show(ctx, |ui| {
            if home {
                tree::show(self, ui);
                self.messages(ui, true);
                return;
            }
            let mut area = ScrollArea::vertical().id_salt(self.view).auto_shrink([false, false]);
            if std::mem::take(&mut self.moved) {
                area = area.vertical_scroll_offset(0.0);
            }
            area.show(ui, |ui| {
                let left = ui.max_rect().left();
                let page = Margin { left: 24, right: 18, top: 16, bottom: 40 };
                let r = Frame::new().inner_margin(page).show(ui, |ui| {
                    ui.set_width(ui.available_width().min(1156.0));
                    ui.spacing_mut().item_spacing.y = 14.0;
                    set_branch(ui, left + 8.0);
                    self.messages(ui, false);
                    // Sections stand apart; inside them things are closer.
                    // The page keeps its own ids: a message coming up above must not take
                    // the keyboard away from the field being typed in.
                    ui.scope_builder(egui::UiBuilder::new().id(("sayfa", self.view)), |ui| self.page(ui));
                });
                let (top, end) = (r.response.rect.top() + 40.0, r.response.rect.bottom() - 40.0);
                if end > top {
                    let line = ui.painter().clone().with_layer_id(LayerId::background());
                    line.vline(left + 8.0, top..=end, Stroke::new(1.0_f32, AXIS));
                }
            });
        });
        find::show(self, ctx);
        self.typing = ctx.wants_keyboard_input();
    }

    fn page(&mut self, ui: &mut egui::Ui) {
        match self.view {
            View::Tree => {}
            View::Stash => stash::show(self, ui),
            View::Check => check::show(self, ui),
            View::Market => market::show(self, ui),
            View::Trades => trades::show(self, ui),
            View::Maps => maps::show(self, ui),
            View::Filter => filter::show(self, ui),
            View::Regex => regex::show(self, ui),
            View::Mods => mods::show(self, ui),
            View::Guide => guide::show(self, ui),
            View::Notes => notes::show(self, ui),
            View::Settings => settings::show(self, ui),
        }
    }

    /// The last problem and the program's notice.
    fn messages(&mut self, ui: &mut egui::Ui, floating: bool) {
        let d = self.d.clone();
        let notice = d.message.clone().or(d.notice.as_ref().map(|n| format!("Dikkat: {n}"))).filter(|_| !d.account.is_empty());
        let show = |ui: &mut egui::Ui| {
            for (t, edge, ink) in [(&self.error, BAD, BAD), (&notice, MOLTEN, INK)] {
                let Some(t) = t else { continue };
                let r = Frame::new().fill(RAISED).stroke(Stroke::new(1.0_f32, AXIS)).corner_radius(3).inner_margin(Margin { left: 14, right: 14, top: 8, bottom: 8 }).show(ui, |ui| {
                    if !floating {
                        ui.set_width(ui.available_width());
                    }
                    text(ui, t, BODY, ink)
                });
                let r = r.response.rect;
                ui.painter().rect_filled(Rect::from_min_max(r.min, pos2(r.left() + 3.0, r.bottom())), 0.0, edge);
            }
        };
        if floating {
            let w = ui.max_rect().width();
            Area::new(Id::new("haber")).anchor(Align2::CENTER_TOP, vec2(0.0, ui.max_rect().top() + 10.0)).interactable(false).show(ui.ctx(), |ui| {
                ui.set_max_width(w * 0.8);
                show(ui);
            });
        } else {
            show(ui);
        }
    }

    fn top_bar(&mut self, ui: &mut egui::Ui, narrow: bool) {
        let d = self.d.clone();
        let meta = if d.ready {
            format!("{} · 1 div = {} ex = {} c", d.league, num(d.exalted), num(d.chaos))
        } else {
            d.activity.clone().unwrap_or("Piyasa verisi yükleniyor…".into())
        };
        let home = |ui: &mut egui::Ui| {
            let g = ui.painter().layout_no_wrap("Stash Fiyat".into(), display(17.0), INK);
            let (r, resp) = ui.allocate_exact_size(vec2(g.size().x + 35.0, 30.0), Sense::click());
            name(ui, &resp, "Stash Fiyat");
            let lit = resp.hovered() || self.view == View::Tree;
            glyph(ui.painter(), "agac", pos2(r.left() + 13.0, r.center().y), 22.0, if lit { MOLTEN } else { VERDIGRIS });
            ui.painter().galley(pos2(r.left() + 32.0, r.center().y - g.size().y / 2.0), g, INK);
            focus_ring(ui, &resp, r, 3.0);
            hand(resp).on_hover_text("Ağaca dön (Esc)").clicked()
        };
        let settings = |ui: &mut egui::Ui| {
            let (r, resp) = ui.allocate_exact_size(Vec2::splat(30.0), Sense::click());
            name(ui, &resp, "Ayarlar düğmesi");
            let on = resp.hovered();
            ui.painter().circle(r.center(), 14.5, VOID, Stroke::new(1.0_f32, if on { MOLTEN } else { AXIS }));
            glyph(ui.painter(), "ayarlar", r.center(), 16.0, if on { MOLTEN } else { INK2 });
            focus_ring(ui, &resp, r, 15.0);
            hand(resp).on_hover_text("Ayarlar").clicked()
        };
        let search = |ui: &mut egui::Ui, w: f32| {
            let (r, resp) = ui.allocate_exact_size(vec2(w, 30.0), Sense::click());
            name(ui, &resp, "Ara ya da hesapla");
            let on = resp.hovered();
            ui.painter().rect(r, 15.0, TILE, Stroke::new(1.0_f32, if on { VERDIGRIS } else { AXIS }), StrokeKind::Inside);
            ui.painter().text(r.left_center() + vec2(14.0, 0.0), Align2::LEFT_CENTER, "Ara ya da hesapla", body(BODY), if on { INK } else { INK2 });
            let k = Rect::from_center_size(r.right_center() - vec2(32.0, 0.0), vec2(42.0, 18.0));
            if w > 200.0 {
                ui.painter().rect_stroke(k, 3.0, Stroke::new(1.0_f32, AXIS), StrokeKind::Inside);
                ui.painter().text(k.center(), Align2::CENTER_CENTER, "Ctrl K", body(12.0), INK2);
            }
            focus_ring(ui, &resp, r, 15.0);
            resp.on_hover_cursor(CursorIcon::Text).clicked()
        };
        let (mut to_home, mut to_settings, mut to_find) = (false, false, false);
        if narrow {
            ui.horizontal(|ui| {
                to_home = home(ui);
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    to_settings = settings(ui);
                    let w = ui.available_width();
                    to_find = search(ui, w);
                });
            });
            muted(ui, meta);
        } else {
            let full = ui.available_rect_before_wrap();
            ui.horizontal(|ui| {
                to_home = home(ui);
                let w = (full.width() * 0.36).clamp(200.0, 380.0);
                let at = Rect::from_center_size(pos2(full.center().x, ui.min_rect().center().y), vec2(w, 30.0));
                let mut middle = ui.new_child(UiBuilder::new().max_rect(at));
                to_find = search(&mut middle, w);
                let right = Rect::from_min_max(pos2(at.right() + 10.0, at.top()), pos2(full.right(), at.bottom()));
                let mut right = ui.new_child(UiBuilder::new().max_rect(right).layout(Layout::right_to_left(Align::Center)));
                right.style_mut().wrap_mode = Some(TextWrapMode::Truncate);
                to_settings = settings(&mut right);
                muted(&mut right, meta);
            });
        }
        if to_home {
            self.go(View::Tree);
        }
        if to_settings {
            self.go(View::Settings);
        }
        if to_find {
            find::open(self, "");
        }
    }

    /// The pages as nodes on a branch, lit up to the open one.
    fn menu(&mut self, ui: &mut egui::Ui, narrow: bool) {
        let offers = self.d.trades.iter().filter(|t| t.incoming && !t.done).count();
        let step = ((ui.available_height() - 4.0) / View::ALL.len() as f32).clamp(36.0, 46.0);
        ui.spacing_mut().item_spacing.y = 0.0;
        let mut next = None;
        ScrollArea::vertical().id_salt("menu").show(ui, |ui| {
            let now = self.view as usize;
            for (i, v) in View::ALL.into_iter().enumerate() {
                let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), step), Sense::click());
                name(ui, &resp, &format!("menü {}", v.title()));
                let p = ui.painter();
                let c = pos2(r.left() + 16.0, r.center().y);
                let wire = |a: f32, b: f32, lit: bool| p.vline(c.x, a..=b, Stroke::new(2.0_f32, if lit { AMBER } else { LINE }));
                if i > 0 {
                    wire(r.top(), c.y - 16.0, i <= now);
                }
                if i + 1 < View::ALL.len() {
                    wire(c.y + 16.0, r.bottom(), i < now);
                }
                let (on, hot) = (i == now, resp.hovered());
                if on {
                    glow(p, c, 16.0, 0.7);
                }
                let (fill, line, sign) = match (on, hot) {
                    (true, _) => (Color32::from_rgb(29, 26, 16), MOLTEN, MOLTEN),
                    (_, true) => (VOID, VERDIGRIS, INK),
                    _ => (VOID, AXIS, INK2),
                };
                p.circle(c, 15.25, fill, Stroke::new(1.5_f32, line));
                glyph(p, v.id(), c, 17.0, sign);
                if !narrow {
                    p.text(pos2(r.left() + 42.0, c.y), Align2::LEFT_CENTER, v.title(), body(BODY), sign);
                }
                if v == View::Trades && offers > 0 {
                    count(p, if narrow { c + vec2(11.0, -12.0) } else { pos2(r.right() - 16.0, c.y) }, offers, MOLTEN);
                }
                focus_ring(ui, &resp, r.shrink(2.0), 3.0);
                let resp = hand(resp);
                let resp = if narrow { resp.on_hover_text(v.title()) } else { resp };
                if resp.clicked() {
                    next = Some(v);
                }
            }
        });
        if let Some(v) = next {
            self.go(v);
        }
    }

    fn keys(&mut self, ctx: &Context) {
        if self.find.open || self.settings.catching {
            return;
        }
        if ctx.input_mut(|i| i.consume_key(Modifiers::COMMAND, Key::K)) {
            return find::open(self, "");
        }
        // Escape has already left the field by now; it must not leave the page too.
        if self.typing || ctx.wants_keyboard_input() || Popup::is_any_open(ctx) {
            return;
        }
        if self.view != View::Tree && ctx.input(|i| i.key_pressed(Key::Escape)) {
            return self.go(View::Tree);
        }
        // Typing anywhere starts a search, as in the game's own tree.
        let typed = ctx.input_mut(|i| {
            let at = i.events.iter().position(|e| matches!(e, Event::Text(t) if t.chars().all(char::is_alphanumeric)))?;
            match i.events.remove(at) {
                Event::Text(t) => Some(t),
                _ => None,
            }
        });
        if let Some(t) = typed {
            find::open(self, &t);
        }
    }
}

/// A number in a small round box.
pub fn count(p: &Painter, c: Pos2, n: usize, fill: Color32) {
    let g = p.layout_no_wrap(n.to_string(), body(12.0), COAL);
    let r = Rect::from_center_size(c, vec2((g.size().x + 12.0).max(18.0), 18.0));
    p.rect_filled(r, 9.0, fill);
    p.galley(r.center() - g.size() / 2.0, g, COAL);
}

/// Seconds since a unix time.
pub fn ago(at: u64) -> u64 {
    unix_now().saturating_sub(at)
}
