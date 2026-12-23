//! Uygulamanın penceresi: çerçevesi, sayfalar arası geçiş ve sayfaların ortak verisi.

pub mod art;
pub mod check;
pub mod clips;
pub mod filter;
pub mod find;
pub mod guide;
pub mod home;
pub mod hud;
pub mod images;
pub mod intro;
pub mod kept;
pub mod kit;
pub mod maps;
pub mod looked;
pub mod lookup;
pub mod market;
pub mod mods;
pub mod notes;
pub mod offers;
pub mod pins;
pub mod raster;
pub mod regex;
pub mod search;
pub mod settings;
pub mod shell;
pub mod stash;
pub mod trades;
#[cfg(debug_assertions)]
pub mod trial;
pub mod wheel;
mod wic;

use crate::actions::{self, Audit, Done, Maps};
use crate::app::{unix_now, App, Worth};
use crate::check::Check;
use crate::lang::t;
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
    /// The hideout, the first page.
    Tree,
    Stash,
    Check,
    Search,
    Market,
    Trades,
    Maps,
    Clips,
    Filter,
    Regex,
    Mods,
    Guide,
    Notes,
    Settings,
}

impl View {
    pub const ALL: [View; 14] = [
        View::Tree,
        View::Stash,
        View::Check,
        View::Search,
        View::Market,
        View::Trades,
        View::Maps,
        View::Clips,
        View::Filter,
        View::Regex,
        View::Mods,
        View::Guide,
        View::Notes,
        View::Settings,
    ];

    /// What most open every day.
    pub const MAIN: [View; 9] = [View::Tree, View::Stash, View::Check, View::Search, View::Market, View::Trades, View::Maps, View::Regex, View::Settings];
    /// What stands behind "more" in the menu; the hideout and the search still lead there.
    pub const MORE: [View; 5] = [View::Guide, View::Filter, View::Mods, View::Clips, View::Notes];

    /// Name of its sign and picture, also used by the trial driver.
    pub fn id(self) -> &'static str {
        ["agac", "stash", "fiyat", "ara", "piyasa", "ticaret", "harita", "kayit", "filtre", "regex", "modlar", "rehber", "notlar", "ayarlar"][self as usize]
    }

    pub fn title(self) -> &'static str {
        let (tr, en) = [
            ("Hideout", "Hideout"),
            ("Stash", "Stash"),
            ("Fiyat bak", "Price check"),
            ("Eşya ara", "Item search"),
            ("Piyasa", "Market"),
            ("Ticaret", "Trades"),
            ("Haritalar", "Maps"),
            ("Kayıtlar", "Replays"),
            ("Loot filtresi", "Loot filter"),
            ("Regex", "Regex"),
            ("Modlar", "Mods"),
            ("Hikâye", "Campaign"),
            ("Notlar", "Notes"),
            ("Ayarlar", "Settings"),
        ][self as usize];
        t(tr, en)
    }

    /// What the page is for, under its name.
    fn about(self) -> &'static str {
        let (tr, en) = [
            ("", ""),
            ("Public sekmelerini sayar, fiyatları oyunda eşyaların üzerine yazar", "Prices your public tabs and writes the prices over the items in the game"),
            ("Bir eşyayı tart: ne eder, neden eder", "Weigh an item: what it is worth and why"),
            ("Trade sitesinde ara, aramanı sakla, yenisi düşünce haberin olsun", "Search the trade site, keep the search, hear about new listings"),
            ("Fiyatlar ve son 7 günde neyin yükselip düştüğü", "Prices, and what rose and fell in the last 7 days"),
            ("Alıcılar, sattıkların ve kazandıkların", "Buyers, what you sold and what you earned"),
            ("Haritaların, hızın ve oturumun özeti", "Your maps, your pace and the session"),
            ("Ölümlerin ve kaydettiğin anlar", "Your deaths and the moments you kept"),
            ("Filtren değerli bir şeyi gizliyor mu?", "Is your filter hiding something valuable?"),
            ("Oyunun arama kutusuna yapıştıracağın metni kurar", "Builds the text for the game's search box"),
            ("Bir eşyaya gelebilen modlar, tier'ları", "Which mods an item can roll, and their tiers"),
            ("Perde perde yol, kalıcı ödülleri kaçırma", "The road act by act, no permanent reward missed"),
            ("Aklında tutma, buraya yaz", "Do not remember it, write it down"),
            ("Dil, tuşlar, oyun içi paneller, hesap", "Language, keys, in-game panels, account"),
        ][self as usize];
        t(tr, en)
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
    pub desk: crate::search::Desk,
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
        let (tabs, check, worth, desk) = (report::collect(&s), s.check.clone(), s.worth.clone(), s.desk.clone());
        drop(s);
        let l = app.log();
        Live { tabs, check, trades: l.trades.clone(), whispers: l.whispers.iter().cloned().collect(), zone: l.zone.clone(), game, worth, desk }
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
    /// Version of the notes last shown.
    pins: u64,
    replay_seen: u64,
    pub home: home::Page,
    pub find: find::Find,
    pub stash: stash::Page,
    pub check: check::Page,
    pub search: search::Page,
    pub clips: clips::Page,
    pub market_page: market::Page,
    pub trades: trades::Page,
    pub maps_page: maps::Page,
    pub filter: filter::Page,
    pub regex: regex::Page,
    pub mods: mods::Page,
    pub guide: guide::Page,
    pub notes: notes::Page,
    pub settings: settings::Page,
    pub intro: intro::Intro,
}

/// Filter and market barely change, so the audit is repeated only this often by itself.
const AUDIT_EVERY: Duration = Duration::from_secs(10 * 60);

impl Ui {
    pub fn new(app: Arc<App>) -> Ui {
        let ctx = Context::default();
        setup(&ctx);
        // The size is chosen in the settings.
        ctx.options_mut(|o| o.zoom_with_keyboard = false);
        art::warm();
        images::Images::install(&ctx, app.cfg.cache("simge"), true);
        let d = Arc::new(Live::of(&app));
        let kept = Kept::load(&app.cfg.cache("sayfa.json"));
        pins::load(&app.cfg.cache(""));
        guide::publish(&kept.rewards);
        let market = app.lock().market();
        Ui {
            ctx,
            maps: Arc::new(actions::maps(&app)),
            market,
            pins: 0,
            last_check: d.check.as_ref().map(|c| c.id),
            replay_seen: 0,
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
            home: Default::default(),
            find: Default::default(),
            stash: Default::default(),
            check: Default::default(),
            search: Default::default(),
            clips: Default::default(),
            market_page: Default::default(),
            trades: Default::default(),
            maps_page: Default::default(),
            filter: Default::default(),
            regex: Default::default(),
            mods: Default::default(),
            guide: Default::default(),
            notes: Default::default(),
            settings: Default::default(),
            intro: Default::default(),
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
            self.error = Some(tf!("Kaydedilemedi: {e}", "Could not be saved: {e}"));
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
        trades::flush(self);
    }

    // ---- the frame ----

    /// Takes over the program's state; `true` if the picture has to change.
    pub fn refresh(&mut self) -> bool {
        self.app.lock().expire_message();
        // What was ticked, chosen or changed over the game.
        let mut changed = guide::sync(self);
        changed |= std::mem::replace(&mut self.pins, pins::version()) != pins::version();
        if let Some(v) = wheel::asked_page() {
            self.go(v);
            changed = true;
        }
        let now = Live::of(&self.app);
        if now != *self.d {
            self.d = Arc::new(now);
            changed = true;
        }
        if matches!(self.view, View::Tree | View::Maps | View::Guide) {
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
        // The recorder counts every second; only these pages show it.
        let v = self.app.replay.version();
        if v != self.replay_seen && matches!(self.view, View::Tree | View::Clips) {
            self.replay_seen = v;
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
        ctx.set_zoom_factor(self.d.prefs.olcek.clamp(0.75, 2.0));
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
            let w = if narrow { 56.0 } else { 158.0 };
            SidePanel::left("menu").frame(side).resizable(false).show_separator_line(false).exact_width(w).show(ctx, |ui| self.menu(ui, narrow));
        }
        CentralPanel::default().frame(Frame::new().fill(VOID)).show(ctx, |ui| {
            if home {
                home::show(self, ui);
                self.messages(ui, true);
                return;
            }
            let mut area = ScrollArea::vertical().id_salt(self.view).auto_shrink([false, false]).scroll_bar_visibility(scroll_area::ScrollBarVisibility::AlwaysVisible);
            if std::mem::take(&mut self.moved) {
                area = area.vertical_scroll_offset(0.0);
            }
            area.show(ui, |ui| {
                self.head(ui);
                let page = Margin { left: 20, right: 18, top: 6, bottom: 40 };
                Frame::new().inner_margin(page).show(ui, |ui| {
                    ui.set_width(ui.available_width().min(1156.0));
                    ui.spacing_mut().item_spacing.y = 14.0;
                    self.messages(ui, false);
                    // Sections stand apart; inside them things are closer.
                    // The page keeps its own ids: a message coming up above must not take
                    // the keyboard away from the field being typed in.
                    ui.scope_builder(egui::UiBuilder::new().id(("sayfa", self.view)), |ui| self.page(ui));
                });
            });
        });
        if home {
            intro::show(self, ctx);
        }
        find::show(self, ctx);
        self.typing = ctx.wants_keyboard_input();
    }

    /// The page's name beside its thing, lit by its own lamp.
    fn head(&self, ui: &mut egui::Ui) {
        let v = self.view;
        let wide = ui.available_width().min(1194.0);
        let (r, _) = ui.allocate_exact_size(vec2(wide, 128.0), Sense::hover());
        if !ui.is_rect_visible(r) {
            return;
        }
        let c = art::accent(v);
        if v == View::Settings {
            glyph(ui.painter(), v.id(), pos2(r.right() - 90.0, r.center().y), 74.0, fade(c, 0.35));
        } else {
            art::banner(ui, v, r);
        }
        let p = ui.painter();
        let at = pos2(r.left() + 22.0, r.top() + 40.0);
        let name = p.text(at, Align2::LEFT_TOP, v.title(), display(36.0), c);
        let mut job = text::LayoutJob::simple(v.about().into(), body(BODY), INK2, (r.width() * 0.62 - 22.0).max(240.0));
        job.wrap.max_rows = 2;
        let g = p.layout_job(job);
        p.galley(pos2(at.x + 1.0, name.bottom() + 1.0), g, INK2);
    }

    fn page(&mut self, ui: &mut egui::Ui) {
        match self.view {
            View::Tree => {}
            View::Stash => stash::show(self, ui),
            View::Check => check::show(self, ui),
            View::Search => search::show(self, ui),
            View::Clips => clips::show(self, ui),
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
        let notice = d.message.clone().or(d.notice.as_ref().map(|n| tf!("Dikkat: {n}", "Note: {n}"))).filter(|_| !d.account.is_empty());
        let show = |ui: &mut egui::Ui| {
            for (t, edge, ink) in [(&self.error, BAD, BAD), (&notice, MOLTEN, INK)] {
                let Some(t) = t else { continue };
                Frame::new().fill(RAISED).stroke(Stroke::new(1.0_f32, edge)).corner_radius(3).inner_margin(Margin { left: 14, right: 14, top: 8, bottom: 8 }).show(ui, |ui| {
                    if !floating {
                        ui.set_width(ui.available_width());
                    }
                    text(ui, t, BODY, ink)
                });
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
            let doing = d.activity.clone().unwrap_or(t("Piyasa verisi yükleniyor…", "Loading market prices…").into());
            if d.league.is_empty() { doing } else { format!("{} · {doing}", d.league) }
        };
        let home = |ui: &mut egui::Ui| {
            let g = ui.painter().layout_no_wrap("PoE 2 Hermes".into(), display(17.0), INK);
            let (r, resp) = ui.allocate_exact_size(vec2(g.size().x + 35.0, 30.0), Sense::click());
            name(ui, &resp, "PoE 2 Hermes");
            let lit = resp.hovered() || self.view == View::Tree;
            glyph(ui.painter(), "agac", pos2(r.left() + 13.0, r.center().y), 22.0, if lit { MOLTEN } else { VERDIGRIS });
            ui.painter().galley(pos2(r.left() + 32.0, r.center().y - g.size().y / 2.0), g, INK);
            focus_ring(ui, &resp, r, 3.0);
            hand(resp).on_hover_text(t("Hideout'a dön (Esc)", "Back to the hideout (Esc)")).clicked()
        };
        let settings = |ui: &mut egui::Ui| {
            let (r, resp) = ui.allocate_exact_size(Vec2::splat(30.0), Sense::click());
            name(ui, &resp, "Ayarlar düğmesi");
            let on = resp.hovered();
            ui.painter().circle(r.center(), 14.5, VOID, Stroke::new(1.0_f32, if on { MOLTEN } else { EDGE }));
            glyph(ui.painter(), "ayarlar", r.center(), 16.0, if on { MOLTEN } else { INK2 });
            focus_ring(ui, &resp, r, 15.0);
            hand(resp).on_hover_text(View::Settings.title()).clicked()
        };
        let search = |ui: &mut egui::Ui, w: f32| {
            let (r, resp) = ui.allocate_exact_size(vec2(w, 30.0), Sense::click());
            name(ui, &resp, "Ara ya da hesapla");
            let on = resp.hovered();
            ui.painter().rect(r, 15.0, TILE, Stroke::new(1.0_f32, if on { VERDIGRIS } else { EDGE }), StrokeKind::Inside);
            ui.painter().text(r.left_center() + vec2(14.0, 0.0), Align2::LEFT_CENTER, t("Ara ya da hesapla", "Search or calculate"), body(BODY), if on { INK } else { INK2 });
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
            muted(ui, meta.clone()).on_hover_text(meta);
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
                muted(&mut right, meta.clone()).on_hover_text(meta);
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

    /// The things of the hideout, small, one below the other.
    fn menu(&mut self, ui: &mut egui::Ui, narrow: bool) {
        let offers = self.d.trades.iter().filter(|t| t.incoming && !t.done).count();
        // Folded, it still names the page one is on.
        let (open, here) = (self.d.prefs.menu_acik, self.view);
        let rest = View::MORE.into_iter().filter(|v| open || *v == here);
        let step = ((ui.available_height() - 4.0) / (View::MAIN.len() + 1 + rest.clone().count()) as f32).clamp(38.0, 58.0);
        ui.spacing_mut().item_spacing.y = 0.0;
        let (mut next, mut fold) = (None, false);
        ScrollArea::vertical().id_salt("menu").show(ui, |ui| {
            for v in View::MAIN.map(Some).into_iter().chain([None]).chain(rest.map(Some)) {
                let Some(v) = v else {
                    fold = more(ui, step, narrow, open);
                    continue;
                };
                let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), step), Sense::click());
                name(ui, &resp, &format!("menü {}", v.title()));
                let p = ui.painter();
                let (on, hot, tone) = (v == self.view, resp.hovered() || resp.has_focus(), art::accent(v));
                let rad = (step / 2.0 - 3.0).min(21.0);
                let c = pos2(r.left() + 23.0, r.center().y);
                if on {
                    halo(p, c, rad, rad + 11.0, fade(tone, 0.35));
                    p.rect_filled(Rect::from_min_max(pos2(r.left() - if narrow { 8.0 } else { 14.0 }, c.y - rad), pos2(r.left() - if narrow { 5.0 } else { 11.0 }, c.y + rad)), 1.0, tone);
                }
                p.circle_filled(c, rad, DEEP);
                let bright = if on || hot { 1.0 } else { 0.62 };
                if !art::medal(ui, p, v, c, rad, bright) {
                    glyph(p, v.id(), c, rad * 1.05, if on || hot { tone } else { INK2 });
                }
                p.circle_stroke(c, rad, Stroke::new(if on { 1.6_f32 } else { 1.0 }, if on { tone } else if hot { fade(tone, 0.7) } else { AXIS }));
                if !narrow {
                    let ink = if on { tone } else if hot { INK } else { INK2 };
                    p.text(pos2(c.x + 30.0, c.y), Align2::LEFT_CENTER, v.title(), body(BODY), ink);
                }
                if v == View::Trades && offers > 0 {
                    count(p, if narrow { c + vec2(14.0, -13.0) } else { pos2(r.right() - 14.0, c.y) }, offers, tone);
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
        if fold {
            self.set(|p| p.menu_acik = !open);
        }
    }

    fn keys(&mut self, ctx: &Context) {
        // What is typed during the introduction is meant for it.
        let intro = self.view == View::Tree && intro::light(self) < 1.0;
        if self.find.open || self.settings.catching || intro {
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

/// The line of the menu that shows or hides the seldom used pages; `true` when pressed.
fn more(ui: &mut egui::Ui, step: f32, narrow: bool, open: bool) -> bool {
    let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), step), Sense::click());
    name(ui, &resp, "menü daha fazla");
    let label = if open { t("Daha az", "Less") } else { t("Daha fazla", "More") };
    let ink = if resp.hovered() || resp.has_focus() { INK } else { INK2 };
    let (p, c) = (ui.painter(), pos2(r.left() + 23.0, r.center().y));
    let d = if open { -3.0 } else { 3.0 };
    p.line(vec![c + vec2(-6.0, -d), c + vec2(0.0, d), c + vec2(6.0, -d)], Stroke::new(1.6_f32, ink));
    if !narrow {
        p.text(pos2(c.x + 30.0, c.y), Align2::LEFT_CENTER, label, body(BODY), ink);
    }
    focus_ring(ui, &resp, r.shrink(2.0), 3.0);
    let resp = hand(resp);
    let resp = if narrow { resp.on_hover_text(label) } else { resp };
    resp.clicked()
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_menu_has_every_page_once() {
        let all: std::collections::HashSet<View> = View::MAIN.into_iter().chain(View::MORE).collect();
        assert!(all.len() == View::ALL.len() && View::MAIN.len() + View::MORE.len() == View::ALL.len());
    }
}
