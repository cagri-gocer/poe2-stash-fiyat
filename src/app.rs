//! Ortak durum ve arka plan fiyatlama işçisi.

use crate::lang::t as tr;
use crate::check::{Check, FilterNote, Options, Row};
use crate::count::Batch;
use crate::config::{Alarm, Config, Prefs};
use crate::data::Stats;
use crate::filter;
use crate::item::{Item, Rarity};
use crate::ledger::Ledger;
use crate::log::{self, Tracker};
use crate::layout::{self, Calibration, Page, Spot, TabKind};
use crate::net::Net;
use crate::price::{self, Market, Price};
use crate::render::{amount, Label, Rates};
use crate::search::{self, Ask, Desk, Found, Hit, Search};
use crate::replay::{self, Recorder};
use crate::stash;
use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

const MARKET_TTL: Duration = Duration::from_secs(30 * 60);
const RETRY: Duration = Duration::from_secs(60);
/// An item missing from the tabs loads them again, unless they are younger than this.
const TABS_MISS: Duration = Duration::from_secs(45);
/// Age from which choosing a tab reads all tabs again; each reading costs a request per ten items.
const TABS_TTL: u64 = 5 * 60;
/// The site drops a tab for a while after it changes. Its last known content is kept this
/// long while the app keeps asking for it.
const KEEP_MISSING: Duration = Duration::from_secs(30 * 60);
/// Every look reads all tabs, so looking each minute would get the site to refuse everything.
const RECHECK: Duration = Duration::from_secs(5 * 60);
const RECHECKS: u32 = 6;

#[derive(Clone, Copy)]
enum Outcome {
    /// Price and the unix time it stops being current.
    Priced(Price, u64),
    /// Nobody sells anything like it; asked again after this unix time.
    NoListing(u64),
    Failed(Instant),
}

/// What the user asked to have counted. Nothing else uses up the search quota.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Scope {
    Nothing,
    /// The current page.
    Tab,
    All,
}

pub struct State {
    /// Page 0 holds items read with the capture key; the rest are public tabs.
    pub pages: Vec<Page>,
    pub current: usize,
    pub scope: Scope,
    /// Public tabs the user chose to hide.
    pub hidden: Vec<Page>,
    pub prefs: Prefs,
    pub visible: bool,
    pub calibration: Calibration,
    /// Set while the user is marking the grid corners; holds the first one once marked.
    pub calibrating: Option<Option<(f32, f32)>>,
    /// Transient message; replaced by the tab summary once it expires.
    message: Option<(String, Instant)>,
    /// What the worker is doing, if anything notable.
    pub activity: Option<String>,
    prices: HashMap<String, Outcome>,
    /// Items that look cheap and are to be searched for all the same, by their key.
    wanted: HashSet<String>,
    /// Counted before the rest: single items by price key, and a group as in `report::group`; "" for none.
    front: HashSet<String>,
    pub first: String,
    market: Option<Arc<Market>>,
    pub account: String,
    pub league: String,
    /// Leagues to choose from.
    pub leagues: Vec<String>,
    pub reload: bool,
    tabs_loaded: Option<Instant>,
    /// Unix time of the last successful read, for display.
    pub tabs_at: Option<u64>,
    /// Item waiting for the public tabs to arrive so its tab can be recognised.
    pending: Option<(Spot, Item)>,
    /// Why a tab the user expects is not up to date.
    pub notice: Option<String>,
    /// When to ask the site again on our own, and how many more times.
    recheck: Option<Instant>,
    rechecks_left: u32,
    /// Bumped on every change that affects the picture.
    pub version: u64,
    pub check: Option<Check>,
    /// What the worker still has to do for the price check.
    job: Option<Job>,
    checks: u64,
    /// Where the quick result is shown over the game.
    pub card: Option<(i32, i32)>,
    /// The search panel over the game is open.
    pub lookup: bool,
    /// The trade site has room for searches nobody pressed a button for.
    roomy: bool,
    pub toast: Option<(Vec<String>, Instant)>,
    pub highlight: Option<Highlight>,
    pub worth: Vec<Worth>,
    pub left: Option<Left>,
    pub desk: Desk,
    /// What the user wants from the trade site next.
    ask: Option<Ask>,
    /// Items looked at lately, newest last.
    pub recent: Vec<Looked>,
}

/// One earlier price check, kept so it can be repeated.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Looked {
    pub short: LookedShort,
    item: Item,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct LookedShort {
    pub id: u64,
    pub at: u64,
    pub name: String,
    pub base: String,
    pub rarity: Rarity,
    pub icon: String,
    pub stack: u32,
    pub divine: Option<f64>,
}

const KEEP_LOOKED: usize = 30;

/// What the filter chosen in the game does with an item; `None` without one.
fn filter_note(item: &Item) -> Option<FilterNote> {
    let f = filter::files(&crate::window::game_documents()?).into_iter().find(|f| f.active)?;
    let blocks = filter::parse(&filter::read(&f.path).ok()?);
    Some(FilterNote { sonuc: filter::judge(&blocks, &filter::Drop::of_item(item)), dosya: f.name, online: f.online })
}

enum Job {
    /// Check a new item.
    New(Box<Item>, Option<FilterNote>),
    /// Search again with the lines the user edited; `true` asks the site even for what is on show.
    Again(bool),
    /// Fetch more listings of the search with this address.
    More(String),
}

/// A place in a tab to frame over the game.
#[derive(Clone, PartialEq, Debug)]
pub struct Highlight {
    pub tab: String,
    /// Column and row from 1.
    pub place: (u32, u32),
    pub until: Instant,
}

/// Value of all public tabs at one time.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Worth {
    pub at: u64,
    pub league: String,
    pub divine: f64,
    pub items: usize,
    pub exalted: f64,
    /// Value of each tab; missing in older records.
    #[serde(default)]
    pub tabs: Vec<(String, f64)>,
    /// How it was counted; only counts made the same way can be compared.
    #[serde(default)]
    pub rule: u32,
}

/// What a count still has before it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Left {
    /// Different items without a price.
    pub items: usize,
    /// Unix time it should be through; an estimate that moves with what else asks the site.
    pub until: u64,
}

/// Requests one item takes on average: its search, and its share of one that reads listings of several.
/// 42 of a real stash take 51.
const PER_ITEM: f64 = 1.3;

/// Requests a count of so many items takes.
fn requests(items: usize) -> usize {
    (items as f64 * PER_ITEM).ceil() as usize
}

/// How long a count of so many items usually takes, as long as the worker has not said it.
pub fn usual_time(items: usize) -> Duration {
    crate::net::rested(requests(items))
}

/// The way a stash is counted now, for [`Worth::rule`]: 1 leaves out what looks cheap, 2 goes by the middle
/// of the listings instead of their mean.
const RULE: u32 = 2;

const WORTH_EVERY: u64 = 10 * 60;

pub struct App {
    pub cfg: Config,
    state: Mutex<State>,
    pub log: Mutex<Tracker>,
    pub ledger: Mutex<Ledger>,
    pub replay: Recorder,
    wake: Condvar,
}

/// The last tabs read, shown right after a start until the site answers.
#[derive(Serialize, Deserialize)]
struct SavedTabs {
    account: String,
    at: u64,
    /// Each tab with the unix time the site last listed it.
    tabs: Vec<(u64, Page)>,
}

impl SavedTabs {
    fn of(s: &State, at: u64) -> SavedTabs {
        let listed = |p: &Page| p.seen.map_or(0, |t| unix_now().saturating_sub(t.elapsed().as_secs()));
        let tabs = s.pages[1..].iter().chain(&s.hidden).map(|p| (listed(p), p.clone())).collect();
        SavedTabs { account: s.account.clone(), at, tabs }
    }

    /// The tabs as they were, so one the site stops listing is still explained after a restart.
    fn pages(self) -> Vec<Page> {
        let now = unix_now();
        let seen = |at: u64| Instant::now().checked_sub(Duration::from_secs(now.saturating_sub(at)));
        self.tabs.into_iter().map(|(at, p)| Page { seen: seen(at), ..p }).collect()
    }
}

/// Trade results survive restarts so the site is not asked twice within hours.
#[derive(Serialize, Deserialize, Default)]
struct DiskCache {
    league: String,
    prices: HashMap<String, (Price, u64)>,
    /// Items without a single listing. Asking about them again costs as much as a price.
    #[serde(default)]
    unlisted: HashMap<String, u64>,
}

/// "45 sn" or "7 dk 10 sn".
fn clock(d: Duration) -> String {
    match d.as_secs() + 1 {
        s if s < 60 => tf!("{s} sn", "{s} s"),
        s => tf!("{} dk {} sn", "{} min {} s", s / 60, s % 60),
    }
}

pub fn unix_now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

/// Whether a notice is about a price alarm, see `State::ring`.
fn alarm_text(s: &str) -> bool {
    s.starts_with(tr("Fiyat alarmı", "Price alarm"))
}

impl State {
    /// A price as if it had been counted.
    #[cfg(test)]
    pub fn know(&mut self, item: &Item, divine: f64) {
        self.market.get_or_insert_with(Arc::default);
        self.prices.insert(item.price_key(), Outcome::Priced(Price { divine, samples: 9, rough: false }, u64::MAX));
    }

    pub fn page(&self) -> &Page {
        &self.pages[self.current]
    }

    pub fn page_mut(&mut self) -> &mut Page {
        &mut self.pages[self.current]
    }

    pub fn say(&mut self, msg: impl Into<String>) {
        let msg = msg.into();
        let secs = if msg.chars().count() > 70 { 8 } else { 4 };
        self.message = Some((msg, Instant::now() + Duration::from_secs(secs)));
        self.version += 1;
    }

    /// Like `say`, but also over the game.
    pub fn tell(&mut self, msg: &str) {
        self.say(msg);
        self.toast = Some((vec![msg.into()], Instant::now() + Duration::from_secs(3)));
    }

    /// The item whose price check has not begun: the worker is still busy with something else.
    pub fn waiting_item(&self) -> Option<&Item> {
        match &self.job {
            Some(Job::New(i, _)) => Some(i),
            _ => None,
        }
    }

    /// News that must not be missed: in the window and over the game.
    pub fn alert(&mut self, lines: Vec<String>) {
        self.say(lines.join(" · "));
        if self.prefs.ticaret.sesli {
            crate::sound::play(&self.prefs.ticaret.ses, self.prefs.ticaret.ses_duzeyi);
        }
        self.toast = Some((lines, Instant::now() + Duration::from_secs(12)));
    }

    pub fn expire_message(&mut self) {
        if self.message.as_ref().is_some_and(|(_, t)| *t <= Instant::now()) {
            self.message = None;
            self.version += 1;
        }
    }

    /// The current message and whatever the worker is busy with, for the window.
    pub fn news(&self) -> (Option<&str>, Option<&str>) {
        let now = Instant::now();
        let message = self.message.as_ref().filter(|(_, t)| *t > now).map(|(m, _)| m.as_str());
        (message, self.activity.as_deref())
    }

    /// Sets off the alarms whose limit has been passed. `true` if any did.
    fn ring(&mut self) -> bool {
        let (Some(m), rates) = (self.market.clone(), self.rates()) else { return false };
        let mut lines = vec![];
        for a in self.prefs.alarmlar.iter_mut().filter(|a| a.caldi.is_none()) {
            let Some(e) = m.entries.iter().find(|e| e.name == a.ad && e.cat == a.tur) else { continue };
            let now = e.divine * match a.birim.as_str() {
                "exalted" => rates.exalted,
                "chaos" => rates.chaos,
                _ => 1.0,
            };
            if if a.ustune { now >= a.sinir } else { now <= a.sinir } {
                a.caldi = Some(unix_now());
                lines.push(format!("{}: {} {}", a.ad, amount(now), a.birim));
            }
        }
        if lines.is_empty() {
            return false;
        }
        self.say(tf!("Fiyat alarmı: {}", "Price alarm: {}", lines.join(", ")));
        lines.insert(0, tr("Fiyat alarmı", "Price alarm").into());
        self.toast = Some((lines, Instant::now() + Duration::from_secs(12)));
        true
    }

    pub fn market(&self) -> Option<Arc<Market>> {
        self.market.clone()
    }

    pub fn ready(&self) -> bool {
        self.market.is_some()
    }

    pub fn rates(&self) -> Rates {
        self.market
            .as_ref()
            .map_or(Rates::default(), |m| Rates { exalted: m.exalted_per_divine, chaos: m.chaos_per_divine })
    }

    /// Whether the count leaves the item out because it looks cheap.
    fn skips(&self, item: &Item) -> bool {
        crate::check::looks_cheap(item) && !self.wanted.contains(&item.price_key())
    }

    pub fn label(&self, item: &Item) -> Label {
        match self.prices.get(&item.price_key()) {
            Some(Outcome::Priced(p, _)) if self.market.is_some() => Label::Priced(*p),
            Some(Outcome::NoListing(_)) => Label::NoListing,
            Some(Outcome::Failed(_)) => Label::Failed,
            None if self.skips(item) => Label::Skipped,
            _ => Label::Pending,
        }
    }

    pub fn status(&self) -> String {
        match self.calibrating {
            Some(None) => return tr("İmleci ızgaranın SOL ÜST köşesine getir ve Ctrl'ye bas (Esc: vazgeç)", "Move the cursor to the TOP LEFT corner of the grid and press Ctrl (Esc: cancel)").into(),
            Some(Some(_)) => return tr("Şimdi SAĞ ALT köşeye getir ve Ctrl'ye bas (Esc: vazgeç)", "Now move to the BOTTOM RIGHT corner and press Ctrl (Esc: cancel)").into(),
            None => {}
        }
        if let Some((m, _)) = &self.message {
            return m.clone();
        }
        self.summary()
    }

    /// Tab name, item count and total value.
    pub fn summary(&self) -> String {
        let (mut total, mut waiting) = (0.0, 0);
        let page = self.page();
        for p in &page.items {
            match self.label(&p.item) {
                Label::Priced(x) => total += x.divine * p.item.stack as f64,
                Label::Pending => waiting += 1,
                _ => {}
            }
        }
        let mut s = tf!("{} · {} · {} eşya", "{} · {} · {} items", page.name, page.kind.name(), page.items.len());
        if page.folder {
            s.push_str(tr(" · klasör", " · folder"));
        }
        if total > 0.0 {
            s.push_str(&tf!(" · toplam {} div ({} ex)", " · total {} div ({} ex)", amount(total), amount(total * self.rates().exalted)));
        }
        if waiting > 0 {
            s.push_str(&tf!(" · {waiting} bekliyor", " · {waiting} waiting"));
        }
        for a in [&self.notice, &self.activity].into_iter().flatten() {
            s.push_str(&format!(" · {a}"));
        }
        s
    }

    /// Shows the public tab this item belongs to, or records the item on its own.
    fn place(&mut self, spot: Spot, item: Item) {
        if let Some((i, kind, folder)) = layout::find_tab(&self.pages, &spot, &item, &self.calibration) {
            (self.current, self.scope) = (i, Scope::Tab);
            (self.pages[i].kind, self.pages[i].folder) = (kind, folder);
            self.say(tf!("Sekme okundu: {} ({} eşya)", "Tab read: {} ({} items)", self.pages[i].name, self.pages[i].items.len()));
            return;
        }
        self.scope = Scope::Tab;
        if self.current != 0 {
            (self.pages[0].kind, self.pages[0].folder) = (self.page().kind, self.page().folder);
            self.current = 0;
        }
        let page = &mut self.pages[0];
        if let Some(pos) = spot.on(page.kind, page.folder, &self.calibration) {
            page.put(pos, item);
        }
        self.say(tr("Bu eşya public sekmelerde yok, tek başına eklendi (sekme özel ya da siteye henüz düşmedi)", "This item is in no public tab, so it was added on its own (the tab is private or not on the site yet)"));
    }

    /// Takes over a fresh answer from the site. Tabs it stopped listing are kept for a while.
    fn adopt(&mut self, found: Vec<Page>) {
        let (open, was_public) = (self.page().name.clone(), self.page().public);
        let (hidden, mut tabs): (Vec<Page>, Vec<Page>) = found.into_iter().partition(|p| self.prefs.hides(&p.name));
        let nothing = tabs.is_empty();
        for t in &mut tabs {
            t.folder = self.pages.iter().any(|p| p.public && p.name == t.name && p.folder);
            if let Some(&(kind, folder)) = self.prefs.duzen.get(&t.name) {
                (t.kind, t.folder) = (kind, folder);
            }
        }
        self.hidden = hidden;
        let mut missing: Vec<Page> = self.pages.split_off(1);
        missing.retain(|p| {
            !tabs.iter().any(|t| t.name == p.name) && p.seen.is_some_and(|t| t.elapsed() < KEEP_MISSING)
        });
        self.notice = if !missing.is_empty() {
            let names: Vec<&str> = missing.iter().map(|p| p.name.as_str()).collect();
            Some(tf!("{} şu an trade sitesinde yok, eski liste gösteriliyor", "{}: not on the trade site right now, showing the last known list", names.join(", ")))
        } else if nothing && !self.hidden.is_empty() {
            let names: Vec<&str> = self.hidden.iter().map(|p| p.name.as_str()).collect();
            Some(tf!("trade sitesinde yalnızca gizli sekmen var ({}), diğerleri yok", "the trade site only has your hidden tab ({}), none of the others", names.join(", ")))
        } else if nothing {
            Some("trade sitesinde public sekmen yok".into())
        } else {
            None
        };
        self.pages.extend(tabs);
        self.pages.extend(missing);
        self.reopen(&open, was_public);
        self.drop_duplicates();
    }

    /// Points `current` at the named tab again after the list changed.
    fn reopen(&mut self, name: &str, was_public: bool) {
        self.current = match self.pages.iter().position(|p| p.public && p.name == name) {
            Some(i) => i,
            None => {
                if was_public && self.scope == Scope::Tab {
                    self.scope = Scope::Nothing; // never count a tab the user did not pick
                }
                usize::from(self.pages[0].items.is_empty() && self.pages.len() > 1)
            }
        };
    }

    /// Whether the last read of the site is too old to count from.
    fn stale(&self) -> bool {
        // Counted from the clock, so it holds for a list read before a restart as well.
        self.tabs_at.is_none_or(|t| unix_now().abs_diff(t) > TABS_TTL)
    }

    /// Forgets single reads that a public tab now covers, so the report counts them once.
    fn drop_duplicates(&mut self) {
        let (manual, tabs) = self.pages.split_at_mut(1);
        manual[0].items.retain(|m| {
            !tabs.iter().flat_map(|t| &t.items).any(|q| q.item.price_key() == m.item.price_key() && q.pos.covers(m.pos))
        });
    }

    fn fresh(&self, key: &str) -> bool {
        match self.prices.get(key) {
            Some(Outcome::Priced(_, until) | Outcome::NoListing(until)) => unix_now() < *until,
            Some(Outcome::Failed(t)) => t.elapsed() < RETRY,
            None => false,
        }
    }

    /// True once every item on the page has been answered, successfully or not.
    pub fn settled(&self) -> bool {
        !self.reload && self.page().items.iter().all(|p| !matches!(self.label(&p.item), Label::Pending))
    }

    /// Items that need a trade search, within what the user asked for.
    fn unpriced(&self) -> impl Iterator<Item = &Item> {
        let pages = match self.scope {
            Scope::Nothing => &[],
            Scope::Tab => std::slice::from_ref(self.page()),
            Scope::All => &self.pages[..],
        };
        pages.iter().flat_map(|p| &p.items).map(|p| &p.item).filter(|i| !self.fresh(&i.price_key()) && !self.skips(i))
    }

    /// The most promising of them, but for those already on their way.
    fn next_search(&self, on_way: &Batch) -> Option<Item> {
        let left = || self.unpriced().filter(|i| !on_way.holds(&i.price_key()));
        search_pick(left().filter(|i| self.front.contains(&i.price_key())))
            .or_else(|| search_pick(left().filter(|i| crate::report::group(i) == self.first)))
            .or_else(|| search_pick(left()))
    }

    /// Equal items are searched once.
    fn searches_left(&self) -> usize {
        self.unpriced().map(Item::price_key).collect::<HashSet<_>>().len()
    }
}

/// Most promising item first.
fn search_pick<'a>(items: impl Iterator<Item = &'a Item>) -> Option<Item> {
    items
        .min_by_key(|i| match i.rarity {
            Rarity::Unique => (0, 0),
            Rarity::Rare => (2, u32::MAX - crate::check::promise(i)),
            Rarity::Magic => (3, 0),
            Rarity::Normal => (4, 0),
            _ => (1, 0),
        })
        .cloned()
}

impl App {
    pub fn new(cfg: Config) -> App {
        let calibration = std::fs::read(cfg.cache("kalibrasyon.json"))
            .ok()
            .and_then(|b| serde_json::from_slice(&b).ok())
            .unwrap_or_default();
        let mut prefs = Prefs::load(&cfg);
        crate::lang::choose(prefs.dil);
        crate::net::use_proxy(&prefs.vekil);
        crate::config::rename_macros(&mut prefs.makrolar);
        let account = cfg.hesap.trim().to_string();
        let saved = std::fs::read(cfg.cache("sekmeler.json"))
            .ok()
            .and_then(|b| serde_json::from_slice::<SavedTabs>(&b).ok())
            .filter(|s| s.account == account);
        let tabs_at = saved.as_ref().map(|s| s.at);
        let recent: Vec<Looked> =
            std::fs::read(cfg.cache("bakilan.json")).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
        let app = App {
            state: Mutex::new(State {
                pages: vec![Page::manual()],
                current: 0,
                scope: Scope::Nothing,
                hidden: vec![],
                prefs,
                visible: true,
                calibration,
                calibrating: None,
                message: None,
                activity: Some(tr("piyasa verisi yükleniyor", "loading market prices").into()),
                prices: HashMap::new(),
                wanted: HashSet::new(),
                front: HashSet::new(),
                first: String::new(),
                market: None,
                account,
                league: String::new(),
                leagues: vec![],
                reload: false,
                tabs_loaded: None,
                tabs_at,
                pending: None,
                notice: None,
                recheck: None,
                rechecks_left: 0,
                version: 1,
                check: None,
                job: None,
                checks: recent.iter().map(|r| r.short.id).max().unwrap_or(0),
                recent,
                desk: Desk { book: Arc::new(search::Book::load(&cfg.cache("arama-defteri.json"))), ..Desk::default() },
                ask: None,
                card: None,
                lookup: false,
                roomy: false,
                toast: None,
                highlight: None,
                left: None,
                worth: std::fs::read(cfg.cache("servet.json")).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default(),
            }),
            log: Mutex::new(Tracker::default()),
            ledger: Mutex::new(Ledger::load(cfg.cache("defter.json"))),
            replay: Recorder::default(),
            wake: Condvar::new(),
            cfg,
        };
        if let Some(s) = saved {
            let mut l = app.lock();
            l.adopt(s.pages());
            l.notice = None; // the first real answer decides what is missing
            if !l.stale() {
                l.tabs_loaded = Some(Instant::now());
            }
        }
        app
    }

    /// Fills in a saved moment so every page has something to show without the site or the game.
    #[cfg(debug_assertions)]
    pub fn scene(&self, v: &serde_json::Value) {
        let mut s = self.lock();
        let read = |v: &serde_json::Value| serde_json::from_value(v.clone()).unwrap_or_default();
        s.market = Some(Arc::new(Market::scene(&v["piyasa"])));
        s.league = v["lig"].as_str().unwrap_or("").into();
        s.activity = None;
        s.recent = v["bakilan"].as_array().into_iter().flatten().filter_map(|r| serde_json::from_value(r.clone()).ok()).collect();
        s.worth = serde_json::from_value(v["servet"].clone()).unwrap_or_default();
        s.prefs.alarmlar = read(&v["alarmlar"]);
        for p in v["fiyat"].as_array().into_iter().flatten() {
            let (tab, n) = (p["tab"].as_u64().unwrap_or(0) as usize, p["n"].as_u64().unwrap_or(0) as usize);
            let Some(item) = s.pages.get(tab).and_then(|t| t.items.get(n)).map(|i| i.item.clone()) else { continue };
            let known = match p["unit"].as_f64() {
                Some(divine) => Outcome::Priced(Price { divine, samples: p["samples"].as_u64().unwrap_or(1) as u32, rough: false }, u64::MAX),
                None => Outcome::NoListing(u64::MAX),
            };
            s.prices.insert(item.price_key(), known);
        }
        s.scope = Scope::All;
        if let Some(c) = v["bakis"].as_object() {
            if let Some(item) = c["metin"].as_str().and_then(crate::item::parse_clipboard) {
                // With the site's names if they are at hand, so that the search shown is a real one.
                let names = std::fs::read(self.cfg.cache("modlar.json")).ok().and_then(|b| serde_json::from_slice(&b).ok());
                s.check = Some(match names {
                    Some(n) => Check::scene_with(item, &v["bakis"], &Stats::from_json(&n)),
                    None => Check::scene(item, &v["bakis"]),
                });
                s.lookup = true;
            }
        }
        if v["arama"].is_object() {
            let a = &v["arama"];
            let q: Search = serde_json::from_value(a["sorgu"].clone()).unwrap_or_default();
            let market = s.market.clone().unwrap_or_default();
            let hits: Vec<Hit> = a["ilanlar"].as_array().into_iter().flatten().filter_map(|l| Some(Hit { id: l["id"].as_str()?.into(), item: crate::item::parse_api(&l["item"]), sale: crate::check::listing(l, &market)? })).collect();
            s.desk.found = Some(Arc::new(Found { search: q, league: s.league.clone(), id: "deneme1".into(), total: 214, ids: vec![String::new(); 30], taken: hits.len(), hits, at: unix_now() }));
            s.desk.book = Arc::new(serde_json::from_value(a["defter"].clone()).unwrap_or_default());
        }
        s.version += 1;
        drop(s);
        let mut log = self.log();
        // One scene after another: their logs do not add up.
        if v["gunluk"].is_array() {
            *log = Tracker::default();
        }
        for l in v["gunluk"].as_array().into_iter().flatten().filter_map(|l| l.as_str()) {
            log.line(l);
        }
        self.lock().prefs.gunluk = Some("sahne".into());
        self.filter_changed();
    }

    pub fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub fn log(&self) -> MutexGuard<'_, Tracker> {
        self.log.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub fn ledger(&self) -> MutexGuard<'_, Ledger> {
        self.ledger.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Looks up one item; `at` shows the short answer there over the game.
    pub fn check(&self, item: Item, at: Option<(i32, i32)>) {
        let note = filter_note(&item);
        let mut s = self.lock();
        s.lookup = at.is_some() && crate::ui::lookup::wanted();
        s.card = at.filter(|_| !s.lookup);
        s.check = None;
        s.job = Some(Job::New(Box::new(item), note));
        s.version += 1;
        self.wake.notify_all();
    }

    /// Asks the trade site for something; a search still waiting is replaced.
    pub fn ask(&self, a: Ask) {
        let mut s = self.lock();
        if matches!(&a, Ask::Run(q) if q.problem().is_some()) {
            s.desk.error = Some(tr("Bir filtrede en az, en çoktan büyük", "One filter has a minimum above its maximum").into());
            s.version += 1;
            return;
        }
        if let Ask::Run(q) = &a {
            Arc::make_mut(&mut s.desk.book).remember(q);
            self.save_book(&s.desk.book);
        }
        (s.desk.busy, s.desk.error, s.ask) = (true, None, Some(a));
        s.version += 1;
        self.wake.notify_all();
    }

    fn save_book(&self, b: &search::Book) {
        if let Err(e) = b.save(&self.cfg.cache("arama-defteri.json")) {
            eprintln!("Aramalar kaydedilemedi: {e}");
        }
    }

    /// Changes the saved searches.
    pub fn book<R>(&self, change: impl FnOnce(&mut search::Book) -> R) -> R {
        let mut s = self.lock();
        let r = change(Arc::make_mut(&mut s.desk.book));
        self.save_book(&s.desk.book);
        s.version += 1;
        self.wake.notify_all();
        r
    }

    /// Judges the checked item again after its filter was changed.
    pub fn filter_changed(&self) {
        let Some(item) = self.lock().check.as_ref().map(|c| c.item.clone()) else { return };
        let note = filter_note(&item);
        let mut s = self.lock();
        if let Some(c) = s.check.as_mut().filter(|c| c.item == item) {
            c.filter = note;
        }
        s.version += 1;
    }

    /// Looks up an earlier item once more.
    pub fn check_recent(&self, id: u64) -> bool {
        let item = self.lock().recent.iter().find(|r| r.short.id == id).map(|r| r.item.clone());
        item.map(|i| self.check(i, None)).is_some()
    }

    /// Modifiers the user marked as unwanted on the search page, found on this item;
    /// `None` if nothing is marked for its kind.
    fn unwanted(&self, item: &Item) -> Option<Vec<String>> {
        let is = |class: &str, base: &str| item.class == class || item.base.contains(base);
        let kind = [("waystone:", "Waystones", "Waystone"), ("tablet:", "Tablet", "Tablet"), ("relic:", "Relics", " Relic")]
            .into_iter()
            .find(|(_, c, b)| is(c, b))?
            .0;
        let kept: serde_json::Value = serde_json::from_slice(&std::fs::read(self.cfg.cache("sayfa.json")).ok()?).ok()?;
        let marks: Vec<&str> = kept["regex"]["no"].as_object()?.keys().filter_map(|k| k.strip_prefix(kind)).collect();
        let hit = |m: &&crate::item::Mod| marks.iter().any(|t| m.text.to_lowercase().contains(t));
        (!marks.is_empty()).then(|| item.mods.iter().filter(hit).map(|m| m.text.clone()).collect())
    }

    /// Replaces the price alarms.
    pub fn set_alarms(&self, list: Vec<Alarm>) {
        let mut s = self.lock();
        s.prefs.alarmlar = list;
        s.ring();
        s.prefs.save(&self.cfg);
        s.version += 1;
    }

    /// Prices and searches go on in this league; "" for the one of the settings file or the site's newest.
    pub fn set_league(&self, id: &str) {
        let mut s = self.lock();
        s.prefs.lig = id.into();
        s.prefs.save(&self.cfg);
        let next = league_of(id, &self.cfg.lig, &s.leagues);
        // Before the first answer of the site the worker chooses by itself.
        if let Some(next) = next.filter(|l| !s.league.is_empty() && *l != s.league) {
            self.leave(&mut s, next);
        }
        s.version += 1;
        self.wake.notify_all();
    }

    /// Drops everything that belongs to the league left behind; the worker brings the rest.
    fn leave(&self, s: &mut State, next: String) {
        s.league = next;
        s.activity = Some(tr("piyasa verisi yükleniyor", "loading market prices").into());
        (s.market, s.highlight, s.pending, s.recheck) = (None, None, None, None);
        // An alarm went off at a price of the old league, and may do so at one of the new.
        s.message.take_if(|m| alarm_text(&m.0));
        s.toast.take_if(|t| t.0.first().is_some_and(|l| alarm_text(l)));
        s.prefs.alarmlar.iter_mut().for_each(|a| a.caldi = None);
        s.prefs.save(&self.cfg);
        s.prices.clear();
        s.wanted.clear();
        s.front.clear();
        // Tabs are listed by league, and so are their prices.
        s.reload = !s.account.is_empty();
        s.pages.truncate(1);
        s.hidden.clear();
        (s.current, s.scope, s.notice, s.tabs_loaded, s.tabs_at) = (0, Scope::Nothing, None, None, None);
        let _ = std::fs::remove_file(self.cfg.cache("sekmeler.json"));
        s.recent.iter_mut().for_each(|r| r.short.divine = None);
        if let Ok(b) = serde_json::to_vec(&s.recent) {
            let _ = std::fs::write(self.cfg.cache("bakilan.json"), b);
        }
        // The item on show is looked up anew.
        if let Some(c) = s.check.take() {
            if !matches!(s.job, Some(Job::New(..))) {
                s.job = Some(Job::New(Box::new(c.item), c.filter));
            }
        } else if !matches!(s.job, Some(Job::New(..))) {
            s.job = None;
        }
        if s.desk.found.as_ref().is_some_and(|f| f.search.league.is_empty()) {
            s.desk.found = None;
            if s.ask == Some(Ask::More) {
                (s.ask, s.desk.busy) = (None, false);
            }
        }
        // What a watch has seen there says nothing about what is new here.
        for w in &mut Arc::make_mut(&mut s.desk.book).saved {
            if w.search.league.is_empty() {
                (w.watch.seen, w.watch.last, w.watch.quiet) = (vec![], 0, 0);
            }
        }
        self.save_book(&s.desk.book);
    }

    /// Searches with these lines; `false` when nothing can come of it. Asked for exactly what is on show,
    /// the player wants it fresh; anything else that comes down to the same question costs no request.
    pub fn check_again(&self, rows: Vec<Row>, mut options: Options) -> bool {
        if crate::check::problem(&rows).is_some() {
            return false;
        }
        let mut s = self.lock();
        let Some(c) = &mut s.check else { return false };
        let fresh = c.rows == rows && c.options == options;
        crate::check::tidy(&rows, &mut options);
        let order = Options { sira: c.options.sira.clone(), ters: c.options.ters, ..options.clone() };
        if !fresh && c.rows == rows && c.options == order && c.at_hand() {
            c.sort_here(options.sira, options.ters);
            s.version += 1;
            return true;
        }
        (c.rows, c.options, c.busy, c.error) = (rows, options, true, None);
        c.loading = false;
        s.job = Some(Job::Again(fresh));
        s.version += 1;
        self.wake.notify_all();
        true
    }

    /// Has the site put everything it found in the order the listings at hand are shown in. A search of
    /// its own, so only at a press; `false` when there is nothing to gain or it is busy.
    pub fn sort_on_site(&self) -> bool {
        let mut s = self.lock();
        let Some(c) = s.check.as_mut().filter(|c| c.partly_sorted() && c.site_sorts()) else { return false };
        (c.busy, c.loading) = (true, false);
        s.job = Some(Job::Again(false));
        s.version += 1;
        self.wake.notify_all();
        true
    }

    /// Fetches the next listings of the search shown; `false` when there are none or it is busy.
    pub fn check_more(&self) -> bool {
        let mut s = self.lock();
        if s.job.is_some() {
            return false;
        }
        let Some(c) = s.check.as_mut().filter(|c| !c.busy && !c.loading && !c.rest.is_empty()) else { return false };
        let Some(link) = c.link.clone() else { return false };
        c.loading = true;
        s.job = Some(Job::More(link));
        s.version += 1;
        self.wake.notify_all();
        true
    }

    /// Whether a search may start by itself after a filter was changed, or the site's limit is near.
    pub fn may_search_alone(&self) -> bool {
        let s = self.lock();
        s.roomy && s.job.is_none() && s.check.as_ref().is_none_or(|c| !c.busy)
    }

    /// Follows the game's log for as long as the program runs.
    pub fn watch_log(&self) {
        let mut tail: Option<log::Tail> = None;
        loop {
            if tail.is_none() {
                let saved = self.lock().prefs.gunluk.clone();
                if let Some(path) = log::find(saved.as_deref()) {
                    // Years of play take a moment, so read aside and hand over the result.
                    let mut t = Tracker::default();
                    if let Ok(x) = log::Tail::open(&path, &mut t) {
                        tail = Some(x);
                        crate::actions::book_past(self, &mut t);
                        *self.log() = t;
                        let mut s = self.lock();
                        let path = Some(path.to_string_lossy().into_owned());
                        if s.prefs.gunluk != path {
                            s.prefs.gunluk = path;
                            s.prefs.save(&self.cfg);
                        }
                    }
                }
            }
            if let Some(t) = &mut tail {
                let mut log = self.log();
                let died = log.died;
                let news = t.read(&mut log);
                let died = log.died > died;
                match news {
                    Ok(new) => {
                        let offer = log.trades.last().filter(|_| new).cloned();
                        let (came, made) = (std::mem::take(&mut log.arrived), std::mem::take(&mut log.accepted));
                        drop(log);
                        if died && self.lock().prefs.kayit.olum {
                            // Not possible while recording is off, and nobody asked for it then.
                            let _ = self.keep_clip(replay::Why::Olum);
                        }
                        for m in made {
                            crate::actions::book(self, &m);
                        }
                        if let Some(o) = offer {
                            self.announce(&o);
                        }
                        if let Some(c) = came.last() {
                            self.arrived(c);
                        }
                    }
                    Err(_) => tail = None,
                }
            }
            std::thread::sleep(Duration::from_millis(if tail.is_some() { 400 } else { 5000 }));
        }
    }

    /// Keeps the last seconds of the game as a clip.
    pub fn keep_clip(&self, why: replay::Why) -> std::result::Result<(), String> {
        let map = self.log().zone.as_ref().map_or(String::new(), |z| z.name.clone());
        self.replay.keep(why, map, crate::window::local_time())
    }

    /// A new offer: sound, card over the game and the player's own Discord.
    fn announce(&self, o: &log::Trade) {
        let afk = self.log().afk;
        let shown = crate::ui::offers::on_screen(self);
        let mut s = self.lock();
        let deals = s.prefs.ticaret.clone();
        let market = s.market.clone();
        if s.prefs.ticaret_uyari && !shown {
            let place = match (&o.tab, o.place) {
                (Some(t), Some((x, y))) => tf!("{t} · {x}. sütun, {y}. satır", "{t} · column {x}, row {y}"),
                _ => String::new(),
            };
            let lines = [tf!("{} almak istiyor", "{} wants to buy", o.player), o.item.clone(), o.price.clone(), place, o.note.clone()];
            s.toast = Some((lines.into_iter().filter(|l| !l.is_empty()).collect(), Instant::now() + Duration::from_secs(9)));
        }
        drop(s);
        if deals.sesli {
            crate::sound::play(deals.sound_for(&o.price, market.as_deref()), deals.ses_duzeyi);
        }
        deals.tell_discord(o, afk);
    }

    /// The buyer of an open offer came in.
    fn arrived(&self, o: &log::Trade) {
        let shown = crate::ui::offers::on_screen(self);
        let mut s = self.lock();
        let deals = s.prefs.ticaret.clone();
        if s.prefs.ticaret_uyari && !shown {
            let lines = vec![tf!("{} geldi", "{} is here", o.player), o.item.clone(), o.price.clone()];
            s.toast = Some((lines, Instant::now() + Duration::from_secs(7)));
        }
        drop(s);
        if deals.sesli {
            crate::sound::play(&deals.ses_geldi, deals.ses_duzeyi);
        }
    }

    /// Frames a place in a stash tab over the game for a while.
    pub fn point_at(&self, tab: &str, place: (u32, u32)) {
        let mut s = self.lock();
        s.calibrating = None;
        s.highlight = Some(Highlight { tab: tab.into(), place, until: Instant::now() + Duration::from_secs(20) });
        s.version += 1;
    }

    pub fn save_calibration(&self, c: &Calibration) {
        let path = self.cfg.cache("kalibrasyon.json");
        if let Err(e) = serde_json::to_vec(c).map_err(std::io::Error::from).and_then(|b| std::fs::write(path, b)) {
            eprintln!("Kalibrasyon kaydedilemedi: {e}");
        }
    }

    /// The account name, re-reading the config file while it is still empty so that
    /// filling it in does not require a restart.
    fn has_account(&self, s: &mut State) -> bool {
        if s.account.is_empty() {
            if let Ok(c) = Config::load() {
                s.account = c.hesap.trim().to_string();
            }
        }
        !s.account.is_empty()
    }

    /// Main key: one item under the cursor identifies the open tab, which is then shown whole.
    pub fn captured(&self, spot: Spot, item: Item) {
        let mut guard = self.lock();
        let s = &mut *guard;
        s.visible = true;
        let account = self.has_account(s);
        let age = s.tabs_loaded.map(|t| t.elapsed());
        let known = layout::find_tab(&s.pages, &spot, &item, &s.calibration).is_some();
        if account && !known && (s.reload || age.is_none_or(|a| a > TABS_MISS)) {
            s.reload = true;
            s.pending = Some((spot, item));
            s.say(tr("Stash okunuyor…", "Reading your stash…"));
        } else {
            s.pending = None;
            s.place(spot, item);
            s.reload |= account && s.stale();
            if !account {
                s.say(tr("Tek eşya okundu. Tüm stash için pencereye hesap adını yaz", "Read one item. For the whole stash enter your account name in the window"));
            }
        }
        self.wake.notify_all();
    }

    /// Main key pressed away from any item.
    pub fn captured_nothing(&self, spot: Spot) {
        let mut guard = self.lock();
        let s = &mut *guard;
        s.visible = true;
        if self.has_account(s) && s.tabs_loaded.is_none() {
            s.reload = true;
            s.say(tr("Stash okunuyor…", "Reading your stash…"));
        } else {
            let (kind, folder) = (s.page().kind, s.page().folder);
            if let Some(pos) = spot.on(kind, folder, &s.calibration) {
                s.page_mut().remove_at(pos);
            }
            s.say(tr("Burada eşya yok. İmleci bir eşyanın üzerine getirip tekrar bas", "No item here. Point at an item and press again"));
        }
        self.wake.notify_all();
    }

    /// Shows the next public tab, loading them on first use.
    pub fn next_tab(&self, reload: bool) {
        let mut guard = self.lock();
        let s = &mut *guard;
        s.visible = true;
        s.scope = Scope::Tab;
        if !self.has_account(s) {
            s.say(tr("Tüm stash için pencereye hesap adını yaz", "For the whole stash enter your account name in the window"));
        } else if reload || s.tabs_loaded.is_none() {
            s.reload = true;
            s.say(tr("Stash okunuyor…", "Reading your stash…"));
        } else if s.pages.len() == 1 {
            s.say(tr("Public sekme bulunamadı. Oyunda sekmeyi public yapıp sekmeleri yenile", "No public tab found. Make a tab public in the game, then refresh the tabs"));
        } else {
            s.current = (s.current + 1) % s.pages.len();
            if s.current == 0 && s.pages[0].items.is_empty() {
                s.current = 1;
            }
        }
        s.version += 1;
        self.wake.notify_all();
    }

    /// Lists the public tabs at the start, unless the last run did so moments ago.
    pub fn first_look(&self) {
        if self.lock().tabs_loaded.is_none() {
            self.list_tabs();
        }
    }

    /// Lists the public tabs without counting anything yet.
    pub fn list_tabs(&self) {
        let mut s = self.lock();
        s.reload |= self.has_account(&mut s);
        s.version += 1;
        self.wake.notify_all();
    }

    /// Counts one tab, or all of them for `None`. Returns `false` if there is no such tab.
    pub fn select(&self, tab: Option<&str>) -> bool {
        let mut guard = self.lock();
        let s = &mut *guard;
        match tab {
            None => s.scope = Scope::All,
            Some(name) => {
                let Some(i) = s.pages.iter().position(|p| p.name == name) else { return false };
                (s.current, s.scope) = (i, Scope::Tab);
                s.visible = true;
            }
        }
        s.reload |= !s.account.is_empty() && s.stale();
        s.version += 1;
        self.wake.notify_all();
        true
    }

    /// Searches for what the count left out as probably cheap: one item, by its tab and place there, or
    /// all of them. They are counted with the rest from then on, until the program ends.
    /// Counts one kind of thing before the rest; "" for what may be dear first.
    pub fn count_first(&self, group: &str) {
        let mut s = self.lock();
        s.first = group.into();
        s.version += 1;
        self.wake.notify_all();
    }

    /// Looks up one item of the count next.
    pub fn count_next(&self, tab: usize, n: usize) {
        let mut s = self.lock();
        let Some(key) = s.pages.get(tab).and_then(|p| p.items.get(n)).map(|p| p.item.price_key()) else { return };
        s.front.insert(key);
        s.version += 1;
        self.wake.notify_all();
    }

    pub fn price_skipped(&self, one: Option<(usize, usize)>) {
        let mut s = self.lock();
        let keys: Vec<String> = match one {
            Some((tab, n)) => s.pages.get(tab).and_then(|p| p.items.get(n)).map(|p| p.item.price_key()).into_iter().collect(),
            None => s.pages.iter().flat_map(|p| &p.items).filter(|p| crate::check::looks_cheap(&p.item)).map(|p| p.item.price_key()).collect(),
        };
        s.wanted.extend(keys);
        // Without a count there is nothing they could be part of.
        if s.scope == Scope::Nothing {
            match one {
                Some((tab, _)) if tab < s.pages.len() => (s.current, s.scope) = (tab, Scope::Tab),
                _ => s.scope = Scope::All,
            }
        }
        s.version += 1;
        self.wake.notify_all();
    }

    /// Changes the account, forgetting the tabs of the previous one.
    pub fn set_account(&self, name: &str) -> Result<()> {
        self.cfg.save_account(name)?;
        let mut s = self.lock();
        if s.account != name {
            s.account = name.to_string();
            s.pages.truncate(1);
            s.hidden.clear();
            (s.current, s.scope, s.notice, s.tabs_loaded, s.tabs_at) = (0, Scope::Nothing, None, None, None);
        }
        drop(s);
        self.list_tabs();
        Ok(())
    }

    pub fn hide_tab(&self, name: &str, hide: bool) {
        let mut guard = self.lock();
        let s = &mut *guard;
        let (open, was_public) = (s.page().name.clone(), s.page().public);
        s.prefs.gizli.retain(|h| !h.trim().eq_ignore_ascii_case(name.trim()));
        if hide {
            s.prefs.gizli.push(name.to_string());
        }
        let mut all = s.pages.split_off(1);
        all.append(&mut s.hidden);
        all.sort_by(|a, b| a.name.cmp(&b.name));
        let (hidden, tabs) = all.into_iter().partition(|p: &Page| s.prefs.hides(&p.name));
        s.hidden = hidden;
        s.pages.extend::<Vec<Page>>(tabs);
        s.reopen(&open, was_public);
        s.version += 1;
        s.prefs.save(&self.cfg);
        self.wake.notify_all();
    }

    /// Sets the layout of the open tab and remembers it.
    pub fn set_layout(&self, kind: TabKind, folder: bool) {
        let mut s = self.lock();
        let page = s.page_mut();
        (page.kind, page.folder) = (kind, folder);
        if page.public {
            let name = page.name.clone();
            s.prefs.duzen.insert(name, (kind, folder));
            s.prefs.save(&self.cfg);
        }
        s.version += 1;
    }

    fn update(&self, f: impl FnOnce(&mut State)) {
        let mut s = self.lock();
        f(&mut s);
        s.version += 1;
    }

    /// Runs forever; owns all network access so one limiter sees every request.
    pub fn worker(&self) {
        let mut w = loop {
            match Worker::start(self) {
                Ok(w) => break w,
                Err(e) => {
                    eprintln!("Başlatılamadı, 30 sn sonra yeniden denenecek: {e:#}");
                    self.update(|s| s.activity = Some(tf!("henüz başlayamadı, kendisi yeniden deniyor: {e}", "could not start yet, trying again by itself: {e}")));
                    // Another league may well have prices, so its choice ends the wait.
                    let guard = self.lock();
                    let lig = guard.prefs.lig.clone();
                    drop(self.wake.wait_timeout_while(guard, Duration::from_secs(30), |s| s.prefs.lig == lig));
                }
            }
        };
        loop {
            let pause = w.step();
            if !pause.is_zero() {
                let guard = self.lock();
                let _ = self.wake.wait_timeout(guard, pause.min(Duration::from_secs(1)));
            }
        }
    }
}

/// The league to play in: the one chosen in the window as long as the site lists it, else the one of
/// the settings file, else the site's newest. `None` while the leagues are unknown.
fn league_of(chosen: &str, file: &str, all: &[String]) -> Option<String> {
    let named = |l: &&str| !l.is_empty() && *l != "auto";
    let chosen = Some(chosen).filter(|l| named(l) && (all.is_empty() || all.iter().any(|a| a == l)));
    chosen.or(Some(file).filter(named)).map(str::to_string).or(all.first().cloned())
}

/// Earlier prices are kept by league and item.
fn past_key(league: &str, item: &Item) -> String {
    format!("{league}\t{}", item.price_key())
}

enum Answer {
    Found(Found),
    Brought(Search),
}

/// Answers of earlier price checks by item.
fn read_past(file: &std::path::Path) -> HashMap<String, Vec<(u64, f64)>> {
    std::fs::read(file).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
}

pub struct Worker<'a> {
    app: &'a App,
    net: Net,
    stats: Stats,
    league: String,
    market: Arc<Market>,
    loaded: Instant,
    memory: crate::check::Memory,
    bulk: crate::check::Bulk,
    /// Items of the count whose listings are still to be read.
    batch: Batch,
    /// A league whose market could not be read, and when to try again.
    again: Option<(String, Instant)>,
}

impl<'a> Worker<'a> {
    pub fn start(app: &'a App) -> Result<Worker<'a>> {
        let mut net = Net::remembering(app.cfg.cache("istek.json"));
        let list = net.trade_data("leagues", &app.cfg.cache("ligler.json"));
        let leagues: Vec<String> = match &list {
            Ok(v) => v["result"].as_array().into_iter().flatten().filter(|l| l["realm"] == "poe2").filter_map(|l| Some(l["id"].as_str()?.to_string())).collect(),
            Err(_) => vec![],
        };
        // Shown even if the market of the chosen one cannot be read, so that another can be chosen.
        app.update(|s| s.leagues = leagues.clone());
        let chosen = app.lock().prefs.lig.clone();
        let league = match (league_of(&chosen, &app.cfg.lig, &leagues), list) {
            (Some(l), _) => l,
            (None, Err(e)) => return Err(e),
            _ => return Err(anyhow::anyhow!(tr("lig listesi okunamadı", "the list of leagues could not be read"))),
        };
        let stats = Stats::from_json(&net.trade_data("stats", &app.cfg.cache("modlar.json"))?);
        // Without it stackables keep the price list's word, so a refusal is no reason to stop.
        let bulk = net.trade_data("static", &app.cfg.cache("takas.json")).map(|v| crate::check::Bulk::from_json(&v)).unwrap_or_default();
        let market = Arc::new(Market::load(&net, &league)?);
        println!(
            "Lig: {league} · 1 divine = {:.0} exalted = {:.1} chaos",
            market.exalted_per_divine, market.chaos_per_divine
        );
        let disk: DiskCache = std::fs::read(app.cfg.cache("fiyatlar.json"))
            .ok()
            .and_then(|b| serde_json::from_slice(&b).ok())
            .unwrap_or_default();
        // Kept without their league until 0.5: they are from the one last played.
        let file = app.cfg.cache("fiyat-gecmisi.json");
        let past = read_past(&file);
        if past.keys().any(|k| !k.contains('\t')) {
            let of = if disk.league.is_empty() { &league } else { &disk.league };
            let past: HashMap<String, _> = past.into_iter().map(|(k, v)| (if k.contains('\t') { k } else { format!("{of}\t{k}") }, v)).collect();
            std::fs::write(file, serde_json::to_vec(&past)?)?;
        }
        app.update(|s| {
            // The program was closed in another one, or that one is over.
            if !disk.league.is_empty() && disk.league != league {
                app.leave(s, league.clone());
            }
            s.market = Some(market.clone());
            s.activity = None;
            // One chosen while this was loading is moved to in the first step.
            s.league = league.clone();
            if s.ring() {
                s.prefs.save(&app.cfg);
            }
            if disk.league == league {
                s.prices.extend(disk.prices.into_iter().map(|(k, (p, t))| (k, Outcome::Priced(p, t))));
                s.prices.extend(disk.unlisted.into_iter().map(|(k, t)| (k, Outcome::NoListing(t))));
            }
        });
        Ok(Worker { app, net, stats, league, market, loaded: Instant::now(), memory: Default::default(), bulk, batch: Default::default(), again: None })
    }

    /// Changes the shared state, unless the player has moved to another league meanwhile: then what
    /// was found out here is of no use any more.
    fn tell(&self, f: impl FnOnce(&mut State)) {
        self.app.update(|s| {
            if s.league == self.league {
                f(s);
            }
        });
    }

    /// Follows the player into another league. `Some`: how long to wait before trying again.
    fn follow(&mut self) -> Option<Duration> {
        let next = {
            let mut s = self.app.lock();
            // Chosen before the leagues were known.
            if let Some(l) = league_of(&s.prefs.lig, &self.app.cfg.lig, &s.leagues).filter(|l| *l != s.league) {
                self.app.leave(&mut s, l);
            }
            (s.league != self.league || s.market.is_none()).then(|| s.league.clone())?
        };
        if let Some(left) = self.again.as_ref().filter(|a| a.0 == next).map(|a| a.1.saturating_duration_since(Instant::now())).filter(|d| !d.is_zero()) {
            return Some(left);
        }
        match Market::load(&self.net, &next) {
            Ok(m) => {
                self.settle(next, m);
                None
            }
            Err(e) => {
                eprintln!("{next}: {e:#}");
                self.again = Some((next.clone(), Instant::now() + Duration::from_secs(30)));
                self.set_activity(Some(tf!("{next} fiyatları okunamadı, 30 sn sonra yeniden denenecek: {e}", "prices of {next} could not be read, trying again in 30 s: {e}")));
                Some(Duration::from_secs(1))
            }
        }
    }

    fn settle(&mut self, league: String, market: Market) {
        (self.league, self.market, self.loaded, self.again) = (league, Arc::new(market), Instant::now(), None);
        self.memory = Default::default();
        self.batch.clear();
        self.tell(|s| {
            s.market = Some(self.market.clone());
            s.activity = None;
            if s.ring() {
                s.prefs.save(&self.app.cfg);
            }
        });
    }

    /// Does one unit of work and returns how long to idle before the next.
    pub fn step(&mut self) -> Duration {
        if let Some(wait) = self.follow() {
            return wait;
        }
        if self.loaded.elapsed() > MARKET_TTL {
            match Market::load(&self.net, &self.league) {
                Ok(m) => {
                    self.market = Arc::new(m);
                    self.tell(|s| {
                        s.market = Some(self.market.clone());
                        if s.ring() {
                            s.prefs.save(&self.app.cfg);
                        }
                    });
                }
                Err(e) => eprintln!("Piyasa verisi yenilenemedi: {e:#}"),
            }
            self.loaded = Instant::now(); // on failure keep the old data for another round
        }
        let roomy = self.net.roomy();
        self.app.lock().roomy = roomy;
        if let Some(wait) = self.check().or_else(|| self.search()) {
            return wait;
        }
        let (asked, due) = {
            let s = self.app.lock();
            (s.reload, s.recheck.is_some_and(|t| t <= Instant::now()))
        };
        let wait = self.net.tabs_delay();
        let blocked = (asked || due) && wait > Duration::from_secs(2);
        if (asked || due) && !blocked {
            self.load_tabs(!asked);
        }
        self.price_instantly();
        if blocked {
            // Pricing shares this limit, so there is nothing else to do meanwhile.
            self.set_activity(Some(tf!("trade sitesi hız sınırı, sekmeler {} sonra okunacak", "trade site rate limit, tabs will be read in {}", clock(wait))));
            return Duration::from_secs(1);
        }

        self.watch();
        self.note_worth();
        let (next, items) = {
            let s = self.app.lock();
            (s.next_search(&self.batch), s.searches_left())
        };
        self.note_left(items);
        if next.is_none() && self.batch.next().is_none() {
            self.set_activity(None);
            return Duration::from_secs(1);
        }
        let wait = self.net.search_delay();
        if !wait.is_zero() {
            self.set_activity(Some(tf!("site sınırı, {} sonra devam", "site limit, continuing in {}", clock(wait))));
            return wait;
        }
        match next.filter(|_| !self.batch.full()) {
            Some(item) => self.find(&item),
            None => self.read(),
        }
        Duration::ZERO
    }

    /// Finds the listings for an item of the count; they are read together with those of others.
    fn find(&mut self, item: &Item) {
        self.set_activity(Some(tf!("aranıyor: {}", "searching: {}", item.label())));
        match price::look(&mut self.net, &self.stats, &self.league, item) {
            Ok((_, ids)) if ids.is_empty() => self.answer_count(vec![(item.price_key(), None)]),
            Ok((query, ids)) => self.batch.add(item.price_key(), query, ids),
            Err(e) => {
                eprintln!("{}: {e:#}", item.label());
                self.fail(vec![item.price_key()]);
            }
        }
    }

    /// Reads the listings that were found.
    fn read(&mut self) {
        let Some((query, ids)) = self.batch.next() else { return };
        self.set_activity(Some(tr("ilanlar okunuyor", "reading listings").into()));
        let account = self.app.lock().account.clone();
        match self.net.fetch(&query, &ids) {
            Ok(list) => {
                let price = |id: &str| price::asking(list.iter().find(|l| l["id"] == id)?, &self.market, &account);
                let done = self.batch.take(&ids, price);
                self.answer_count(done);
            }
            Err(e) => {
                eprintln!("{e:#}");
                let gone = self.batch.fail(&ids);
                self.fail(gone);
            }
        }
    }

    fn answer_count(&self, done: Vec<(String, Option<Price>)>) {
        if done.is_empty() {
            return;
        }
        let now = unix_now();
        self.tell(|s| {
            s.prices.extend(done.into_iter().map(|(k, p)| {
                let until = now + price::keeps(p.map(|p| p.divine));
                (k, p.map_or(Outcome::NoListing(until), |p| Outcome::Priced(p, until)))
            }));
        });
        self.save();
    }

    fn fail(&self, keys: Vec<String>) {
        self.tell(|s| s.prices.extend(keys.into_iter().map(|k| (k, Outcome::Failed(Instant::now())))));
    }

    /// Works on a waiting price check. `Some`: how long to wait for the site first.
    fn check(&mut self) -> Option<Duration> {
        let mut c = {
            let mut s = self.app.lock();
            if s.league != self.league {
                return Some(Duration::ZERO); // changed meanwhile; the next round starts there
            }
            if let Some(Job::New(item, note)) = s.job.take_if(|j| matches!(j, Job::New(..))) {
                s.checks += 1;
                let marked = self.app.unwanted(&item);
                let mut c = {
                    let preset = s.prefs.fiyat_onayar.get(crate::check::family(&item)).copied().unwrap_or_default();
                    Check::new(s.checks, *item, &self.stats, &self.market, preset, s.prefs.fiyat_pay).sold(&s.prefs)
                };
                c.past = self.prices_of(&c.item);
                c.stash = match s.label(&c.item) {
                    Label::Priced(p) => Some(p.divine),
                    _ => None,
                };
                (c.watched, c.warnings) = (marked.is_some(), marked.unwrap_or_default());
                c.filter = note;
                // The game's text has no picture; the market list knows one for currency and uniques.
                if c.item.icon.is_empty() {
                    let known = self.market.entries.iter().find(|e| e.name == c.item.label());
                    c.item.icon = known.map(|e| e.image.clone()).unwrap_or_default();
                }
                c.bulk = self.bulk.id(&c.item);
                c.busy = c.worth_searching();
                s.job = c.busy.then_some(Job::Again(false));
                self.remember(&mut s, &c);
                s.check = Some(c);
                s.version += 1;
            }
            s.job.as_ref()?;
            s.check.clone()?
        };
        let (more, fresh) = match &self.app.lock().job {
            Some(Job::More(link)) => (Some(link.clone()), false),
            job => (None, matches!(job, Some(Job::Again(true)))),
        };
        let first = c.link.is_none();
        if more.is_none() && self.memory.recall(&mut c, first, fresh, unix_now()) {
            self.tell(|s| s.job = None);
            self.finish(c);
            return Some(Duration::ZERO);
        }
        let wait = match (&more, &c.bulk) {
            (Some(_), _) => self.net.ask_delay(1),
            (None, Some(_)) => self.net.exchange_delay(),
            _ => self.net.ask_delay(3),
        };
        if !wait.is_zero() {
            self.set_activity(Some(tf!("trade sitesi hız sınırı, fiyat araması {} sonra", "trade site rate limit, price search in {}", clock(wait))));
            return Some(wait.min(Duration::from_millis(500)));
        }
        let own = {
            let mut s = self.app.lock();
            if s.league != self.league {
                return Some(Duration::ZERO); // changed meanwhile; the next round starts there
            }
            s.job = None;
            s.account.clone()
        };
        self.set_activity(None);
        if let Some(link) = more {
            let res = c.more(&mut self.net, &self.market, &own);
            if res.is_ok() {
                self.memory.grow(&c);
            }
            self.tell(|s| {
                // Listings of another item or an older search are of no use.
                if let Some(now) = s.check.as_mut().filter(|n| n.id == c.id && !n.busy && n.link.as_ref() == Some(&link)) {
                    now.loading = false;
                    match res {
                        // They may have been put in another order meanwhile.
                        Ok(()) => now.grow(c.listings, c.rest),
                        Err(e) => now.error = Some(format!("{e:#}")),
                    }
                }
            });
            return Some(Duration::ZERO);
        }
        let res = c.run(&mut self.net, &self.market, &self.league, &own, first);
        c.error = res.err().map(|e| format!("{e:#}"));
        if c.error.is_none() {
            self.note_price(&c);
            self.memory.keep(&c, first);
        }
        self.finish(c);
        Some(Duration::ZERO)
    }

    /// Shows the answer, and puts its price on the item in the stash.
    fn finish(&self, mut c: Check) {
        let known = c.verdict().filter(|_| c.error.is_none());
        self.tell(|s| {
            if let Some(p) = known {
                s.prices.insert(c.item.price_key(), Outcome::Priced(p, c.seen + price::keeps(Some(p.divine))));
            }
            // The user may have moved on to another item or edited the lines meanwhile.
            if s.job.is_none() && s.check.as_ref().is_some_and(|n| n.id == c.id) {
                c.busy = false;
                self.remember(s, &c);
                s.check = Some(c);
            }
        });
        if known.is_some() {
            self.save();
        }
    }

    /// Earlier answers for the same item.
    fn prices_of(&self, item: &Item) -> Vec<(u64, f64)> {
        let mut all = read_past(&self.app.cfg.cache("fiyat-gecmisi.json"));
        all.remove(&past_key(&self.league, item)).unwrap_or_default()
    }

    /// Keeps the answer, one an hour, so the item's price can be followed.
    fn note_price(&self, c: &Check) {
        let Some(p) = c.best() else { return };
        let file = self.app.cfg.cache("fiyat-gecmisi.json");
        let mut all = read_past(&file);
        let list = all.entry(past_key(&self.league, &c.item)).or_default();
        if list.last().is_some_and(|l| c.at < l.0 + 3600) {
            list.pop();
        }
        list.push((c.at, p.divine));
        let excess = list.len().saturating_sub(40);
        list.drain(..excess);
        if all.len() > 400 {
            let oldest = all.iter().min_by_key(|(_, l)| l.last().map_or(0, |x| x.0)).map(|(k, _)| k.clone());
            oldest.map(|k| all.remove(&k));
        }
        if let Ok(b) = serde_json::to_vec(&all) {
            let _ = std::fs::write(file, b);
        }
    }

    /// Does what the search page asked for. `Some`: how long to wait for the site first.
    fn search(&mut self) -> Option<Duration> {
        let ask = self.app.lock().ask.clone()?;
        let wait = self.net.ask_delay(if matches!(ask, Ask::Run(_)) { 2 } else { 1 });
        if !wait.is_zero() {
            self.set_activity(Some(tf!("trade sitesi hız sınırı, arama {} sonra", "trade site limit, search in {}", clock(wait))));
            return Some(wait.min(Duration::from_millis(500)));
        }
        self.set_activity(None);
        let res = self.answer(&ask);
        self.tell(|s| {
            if s.ask.as_ref() != Some(&ask) {
                return; // the user wants something else by now
            }
            (s.ask, s.desk.busy) = (None, false);
            match res {
                Ok(Answer::Found(f)) => s.desk.found = Some(Arc::new(f)),
                Ok(Answer::Brought(q)) => {
                    let n = s.desk.brought.as_ref().map_or(1, |b| b.0 + 1);
                    s.desk.brought = Some((n, Arc::new(q)));
                }
                Err(e) => s.desk.error = Some(format!("{e:#}")),
            }
        });
        Some(Duration::ZERO)
    }

    fn answer(&mut self, ask: &Ask) -> Result<Answer> {
        let mut f = match ask {
            Ask::Bring(league, id) => {
                let v = self.net.searched(league, id)?;
                let names = self.stat_names();
                let mut q = Search::from_query(&v, |i| names.get(i).cloned()).context(crate::lang::t("bu arama sitede bulunamadı", "the site does not know this search"))?;
                q.league = if *league == self.league { String::new() } else { league.clone() };
                return Ok(Answer::Brought(q));
            }
            Ask::Run(q) => {
                let league = if q.league.is_empty() { self.league.clone() } else { q.league.clone() };
                let (id, ids, total) = self.net.search(&league, &q.query(false, |id| self.stats.twins(id)))?;
                Found { search: q.clone(), league, id, total, ids, taken: 0, hits: vec![], at: unix_now() }
            }
            Ask::More => {
                let f = self.app.lock().desk.found.clone();
                f.map(|f| (*f).clone()).context(crate::lang::t("sonuç yok", "no results"))?
            }
        };
        let next: Vec<String> = f.ids.iter().skip(f.taken).take(10).cloned().collect();
        if !next.is_empty() {
            f.taken += next.len();
            f.hits.extend(self.hits(&f.id, &next)?);
        }
        Ok(Answer::Found(f))
    }

    fn hits(&mut self, query: &str, ids: &[String]) -> Result<Vec<Hit>> {
        let hit = |v: &serde_json::Value| Some(Hit { id: v["id"].as_str()?.into(), item: crate::item::parse_api(&v["item"]), sale: crate::check::listing(v, &self.market)? });
        let got = self.net.fetch(query, ids)?;
        Ok(got.iter().filter_map(hit).collect())
    }

    fn stat_names(&self) -> HashMap<String, String> {
        let v = std::fs::read(self.app.cfg.cache("modlar.json")).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
        search::stat_texts(&v).into_iter().flat_map(|s| s.twins.into_iter().chain([s.id]).map(move |id| (id, s.text.clone()))).collect()
    }

    /// Repeats one watched search if it is time and the site has room.
    fn watch(&mut self) {
        let next = {
            let s = self.app.lock();
            let due = s.desk.book.saved.iter().filter(|x| x.watch.due(unix_now()));
            due.min_by_key(|x| x.watch.last).map(|x| (x.id, x.name.clone(), x.search.clone()))
        };
        let Some((id, name, q)) = next.filter(|_| self.net.idle()) else { return };
        let league = if q.league.is_empty() { self.league.clone() } else { q.league.clone() };
        let res = self.net.search(&league, &q.query(true, |id| self.stats.twins(id)));
        let (query, ids) = match res {
            Ok((query, ids, _)) => (query, ids),
            Err(e) => {
                eprintln!("{name}: {e:#}");
                self.app.book(|b| b.get(id).map(|s| s.watch.last = unix_now())); // tried again in the next round
                return;
            }
        };
        if self.app.lock().league != self.league {
            return;
        }
        let (new, rests) = self.app.book(|b| b.get(id).map_or((vec![], false), |s| (s.watch.take(&ids, unix_now()), !s.watch.on)));
        if rests {
            self.app.lock().say(tf!("\"{name}\" nöbeti durdu: uzun zamandır yeni ilan yok", "Stopped watching \"{name}\": nothing new for a long time"));
        }
        if new.is_empty() {
            return;
        }
        let hits = self.hits(&query, &new[..new.len().min(5)]).unwrap_or_default();
        let what = |h: &Hit| format!("{} · {} {}", h.item.label(), amount(h.sale.amount), h.sale.currency);
        let mut lines = vec![tf!("Yeni ilan: {name}", "New listing: {name}")];
        lines.extend(hits.iter().take(3).map(what));
        if new.len() > 3 {
            lines.push(tf!("ve {} tane daha", "and {} more", new.len() - 3));
        }
        self.app.book(|b| {
            if let Some(s) = b.get(id) {
                s.watch.news.extend(hits.iter().map(|h| (unix_now(), what(h))));
                let excess = s.watch.news.len().saturating_sub(30);
                s.watch.news.drain(..excess);
            }
        });
        self.app.lock().alert(lines);
    }

    /// Adds a check to the list of recent ones, or updates its price there.
    fn remember(&self, s: &mut State, c: &Check) {
        let i = &c.item;
        let divine = c.best().map(|p| p.divine * i.stack as f64);
        match s.recent.iter_mut().find(|r| r.short.id == c.id) {
            Some(r) => r.short.divine = divine.or(r.short.divine),
            None => {
                s.recent.retain(|r| r.item.price_key() != i.price_key());
                let excess = (s.recent.len() + 1).saturating_sub(KEEP_LOOKED);
                s.recent.drain(..excess);
                let (name, base) = (i.label().to_string(), i.base.clone());
                let short = LookedShort { id: c.id, at: c.at, name, base, rarity: i.rarity, icon: i.icon.clone(), stack: i.stack, divine };
                s.recent.push(Looked { short, item: i.clone() });
            }
        }
        if let Ok(b) = serde_json::to_vec(&s.recent) {
            let _ = std::fs::write(self.app.cfg.cache("bakilan.json"), b);
        }
    }

    /// Notes the value of the whole stash once every item has an answer.
    fn note_worth(&self) {
        let mut s = self.app.lock();
        if s.league != self.league {
            return;
        }
        let recent = s.worth.last().is_some_and(|w| w.league == self.league && unix_now() < w.at + WORTH_EVERY);
        if recent || s.tabs_loaded.is_none() || s.pages.len() < 2 {
            return;
        }
        let (mut items, mut failed, mut tabs) = (0, 0, vec![]);
        for page in &s.pages[1..] {
            let mut own = 0.0;
            for p in &page.items {
                // Never part of it, searched for or not: else asking for them would look like a gain.
                if crate::check::looks_cheap(&p.item) {
                    continue;
                }
                match s.label(&p.item) {
                    Label::Pending => return,
                    Label::Priced(x) => own += x.divine * p.item.stack as f64,
                    Label::Failed => failed += 1,
                    Label::NoListing | Label::Skipped => {}
                }
                items += 1;
            }
            tabs.push((page.name.clone(), own));
        }
        // Without a connection many items have no price; that would look like a loss.
        if failed * 20 > items {
            return;
        }
        let divine = tabs.iter().map(|t| t.1).sum();
        let exalted = self.market.exalted_per_divine;
        s.worth.push(Worth { at: unix_now(), league: self.league.clone(), divine, items, exalted, tabs, rule: RULE });
        if let Ok(b) = serde_json::to_vec(&s.worth) {
            let _ = std::fs::write(self.app.cfg.cache("servet.json"), b);
        }
    }

    /// Tells how much is left; an estimate that is a little off is not worth drawing again for.
    fn note_left(&self, items: usize) {
        let new = (items > 0).then(|| Left { items, until: unix_now() + self.net.time_for(requests(items)).as_secs() });
        let old = self.app.lock().left;
        let same = matches!((old, new), (Some(a), Some(b)) if a.items == b.items && a.until.abs_diff(b.until) < 60);
        if old != new && !same {
            self.tell(|s| s.left = new);
        }
    }

    fn set_activity(&self, a: Option<String>) {
        let changed = self.app.lock().activity != a;
        if changed {
            self.app.update(|s| s.activity = a);
        }
    }

    /// `quiet`: our own repeat check, which must not disturb what is on screen.
    fn load_tabs(&mut self, quiet: bool) {
        let app = self.app;
        let account = app.lock().account.clone();
        self.set_activity(None);
        let res = stash::load(&mut self.net, &self.league, &account, |m| {
            if !quiet {
                app.update(|s| s.say(m));
            }
        });
        let blocked = self.net.tabs_delay() > Duration::from_secs(2);
        self.tell(|s| {
            if s.account != account {
                return; // changed meanwhile; the next round reads the new one
            }
            s.reload = false;
            s.activity = None;
            if res.is_ok() {
                s.tabs_loaded = Some(Instant::now());
                s.tabs_at = Some(unix_now());
            }
            s.rechecks_left = if quiet { s.rechecks_left.saturating_sub(1) } else { RECHECKS };
            let found = match res {
                Ok(f) => f,
                Err(e) => {
                    eprintln!("Sekmeler okunamadı: {e:#}");
                    s.recheck = (s.rechecks_left > 0).then(|| Instant::now() + RECHECK);
                    if !quiet {
                        if let Some((spot, item)) = s.pending.clone() {
                            s.place(spot, item);
                        }
                    }
                    if blocked {
                        s.reload = true; // `step` waits for the limit and shows the time left
                    } else {
                        s.notice = Some(tf!("sekmeler okunamadı ({e}), 5 dakikada bir yeniden denenecek", "tabs could not be read ({e}), trying again every 5 minutes"));
                    }
                    return;
                }
            };
            s.adopt(found);
            if let Ok(b) = serde_json::to_vec(&SavedTabs::of(s, unix_now())) {
                let _ = std::fs::write(app.cfg.cache("sekmeler.json"), b);
            }
            let n = s.pages.len() - 1;
            s.recheck = (s.notice.is_some() && s.rechecks_left > 0).then(|| Instant::now() + RECHECK);
            if !quiet {
                s.say(tf!("{n} sekme yüklendi", "{n} tabs loaded"));
            }
            if let Some((spot, item)) = s.pending.clone() {
                let known = layout::find_tab(&s.pages, &spot, &item, &s.calibration).is_some();
                if known || !quiet {
                    s.place(spot, item);
                }
                if known || s.recheck.is_none() {
                    s.pending = None;
                }
            }
            if let (Some(why), false) = (&s.notice, quiet) {
                s.say(tf!("{why}. Gelene kadar 5 dakikada bir yeniden bakılacak", "{why}. Looking again every 5 minutes until it is back"));
            }
        });
    }

    /// Fills in everything the market snapshot already knows.
    fn price_instantly(&self) {
        let mut s = self.app.lock();
        if s.league != self.league {
            return;
        }
        let until = unix_now() + MARKET_TTL.as_secs();
        let found: Vec<_> = s
            .pages
            .iter()
            .flat_map(|p| &p.items)
            .map(|p| (p.item.price_key(), &p.item))
            .filter(|(k, _)| !s.fresh(k))
            .filter_map(|(k, i)| Some((k, Outcome::Priced(self.market.instant(i, self.app.cfg.fiyat_kaynagi)?, until))))
            .collect();
        if !found.is_empty() {
            s.prices.extend(found);
            s.version += 1;
        }
    }

    fn save(&self) {
        let now = unix_now();
        let mut cache = DiskCache { league: self.league.clone(), ..Default::default() };
        let s = self.app.lock();
        if s.league != self.league {
            return;
        }
        for (k, o) in &s.prices {
            match o {
                Outcome::Priced(p, until) if now < *until => _ = cache.prices.insert(k.clone(), (*p, *until)),
                Outcome::NoListing(until) if now < *until => _ = cache.unlisted.insert(k.clone(), *until),
                _ => {}
            }
        }
        if let Ok(b) = serde_json::to_vec(&cache) {
            let _ = std::fs::write(self.app.cfg.cache("fiyatlar.json"), b);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::item::parse_clipboard;
    use crate::layout::{Placed, Pos};

    fn tab(name: &str) -> Page {
        let item = parse_clipboard("Item Class: Rings\nRarity: Normal\nIron Ring\n").unwrap();
        let items = vec![Placed { pos: Pos::Cell { x: 0, y: 0, w: 1, h: 1 }, item }];
        Page { name: name.into(), public: true, items, seen: Some(Instant::now()), ..Page::manual() }
    }

    #[test]
    fn more_listings_are_asked_for_once() {
        let app = test_app("daha");
        assert!(!app.check_more());
        let ring = parse_clipboard("Item Class: Rings\nRarity: Normal\nIron Ring\n").unwrap();
        let mut c = Check::scene(ring, &serde_json::json!({ "ilanlar": [{}] }));
        (c.busy, c.link, c.rest) = (false, Some("https://site/abc".into()), vec!["1".into()]);
        app.lock().check = Some(c);
        assert!(app.check_more());
        assert!(matches!(&app.lock().job, Some(Job::More(l)) if l == "https://site/abc"));
        // Already on its way.
        assert!(!app.check_more());
        // A changed search takes its place; one that cannot find anything does not.
        let (rows, options) = {
            let s = app.lock();
            let c = s.check.as_ref().unwrap();
            (c.rows.clone(), c.options.clone())
        };
        let mut odd = rows.clone();
        odd.push(serde_json::from_value(serde_json::json!({"id": "a", "text": "", "kind": "explicit", "tier": null, "roll": null, "value": 90.0, "min": 82.0, "max": 10.0, "on": true})).unwrap());
        assert!(!app.check_again(odd.clone(), options.clone()));
        assert!(matches!(app.lock().job, Some(Job::More(_))));
        assert!(app.check_again(rows, options.clone()));
        assert!(matches!(app.lock().job, Some(Job::Again(true))));
        odd[0].max = None;
        assert!(app.check_again(odd, Options { en_az: Some(99), ..options }));
        assert!(matches!(app.lock().job, Some(Job::Again(false))));
        assert_eq!(app.lock().check.as_ref().unwrap().options.en_az, Some(1));
        assert!(!app.check_more());
        std::fs::remove_dir_all(&app.cfg.dir).unwrap();
    }

    #[test]
    fn another_order_of_what_is_at_hand_needs_no_search() {
        let app = test_app("sira");
        let ring = parse_clipboard("Item Class: Rings\nRarity: Normal\nIron Ring\n").unwrap();
        let c = Check::scene(ring, &serde_json::json!({ "ilanlar": [{}] }));
        let (rows, o) = (c.rows.clone(), c.options.clone());
        app.lock().check = Some(c);
        assert!(app.check_again(rows.clone(), Options { sira: crate::check::Sort::Yeni, ..o.clone() }));
        assert!(app.lock().job.is_none());
        // Nothing more on the site: no reason to ask it for the order.
        assert!(!app.sort_on_site() && app.lock().job.is_none());
        app.lock().check.as_mut().unwrap().rest = vec!["a".into()];
        assert!(app.check_again(rows.clone(), Options { sira: crate::check::Sort::Seviye, ..o.clone() }));
        assert!(app.lock().job.is_none() && app.lock().check.as_ref().unwrap().partly_sorted());
        assert!(app.sort_on_site() && matches!(app.lock().job, Some(Job::Again(false))));
        // Once is enough.
        assert!(!app.sort_on_site());
        app.lock().job = None;
        app.lock().check.as_mut().unwrap().busy = false;
        assert!(app.check_again(rows, Options { sira: crate::check::Sort::Yeni, fiyat: "divine".into(), ..o }));
        assert!(app.lock().job.is_some());
        std::fs::remove_dir_all(&app.cfg.dir).unwrap();
    }

    #[test]
    fn searches_start_by_themselves_only_with_room() {
        let app = test_app("kendi");
        assert!(!app.may_search_alone());
        app.lock().roomy = true;
        assert!(app.may_search_alone());
        app.lock().job = Some(Job::Again(false));
        assert!(!app.may_search_alone());
        std::fs::remove_dir_all(&app.cfg.dir).unwrap();
    }

    #[test]
    fn the_panel_and_the_stash_show_one_price() {
        let app = test_app("tek-fiyat");
        let ring = parse_clipboard("Item Class: Rings\nRarity: Unique\nAndvarius\nGold Ring\n--------\nItem Level: 50\n").unwrap();
        let list = Price { divine: 9.0, samples: 40, rough: true };
        let listed = Price { divine: 3.0, samples: 8, rough: false };
        let market: Arc<Market> = Arc::default();
        app.lock().market = Some(market.clone());
        app.lock().prices.insert(ring.price_key(), Outcome::Priced(list, unix_now() + 60));
        let worker = Worker { app: &app, net: Net::new(), stats: Stats::from_json(&serde_json::json!({})), league: "L".into(), market, loaded: Instant::now(), memory: Default::default(), bulk: Default::default(), batch: Default::default(), again: None };
        app.lock().league = "L".into();
        let mut c = Check::scene(ring.clone(), &serde_json::json!({ "ilanlar": [{}] }));
        (c.estimate, c.market) = (Some(listed), Some(list));
        worker.finish(c);
        assert!(matches!(app.lock().label(&ring), Label::Priced(p) if p == listed));
        std::fs::remove_dir_all(&app.cfg.dir).unwrap();
    }

    #[test]
    fn a_search_nothing_can_answer_is_not_sent() {
        let app = test_app("ters-arama");
        let q = Search { price: [Some(9.0), Some(1.0)], ..Search::default() };
        app.ask(Ask::Run(q.clone()));
        let s = app.lock();
        assert!(s.ask.is_none() && !s.desk.busy && s.desk.error.is_some());
        drop(s);
        app.ask(Ask::Run(Search { price: [Some(1.0), Some(9.0)], ..q }));
        assert!(app.lock().desk.busy && app.lock().desk.error.is_none());
        std::fs::remove_dir_all(&app.cfg.dir).unwrap();
    }

    #[test]
    fn the_league_is_the_players_choice() {
        let all = ["New", "HC New", "Standard"].map(String::from);
        let of = |chosen, file| league_of(chosen, file, &all).unwrap();
        assert_eq!((of("", "auto"), of("Standard", "auto"), of("HC New", "Standard"), of("", "Standard")), ("New".into(), "Standard".into(), "HC New".into(), "Standard".into()));
        // One that is over; one only the settings file knows, such as a private league.
        assert_eq!((of("Old", "auto"), of("", "Ours (PL1)")), ("New".into(), "Ours (PL1)".into()));
        assert_eq!((league_of("", "auto", &[]), league_of("Standard", "auto", &[])), (None, Some("Standard".into())));
    }

    #[test]
    fn nothing_of_the_old_league_is_left() {
        let app = test_app("lig");
        let ring = parse_clipboard("Item Class: Rings\nRarity: Unique\nAndvarius\nGold Ring\n--------\nItem Level: 50\n").unwrap();
        let price = Price { divine: 9.0, samples: 40, rough: false };
        let market: Arc<Market> = Arc::default();
        let mut worker = Worker { app: &app, net: Net::new(), stats: Stats::from_json(&serde_json::json!({})), league: "A".into(), market: market.clone(), loaded: Instant::now(), memory: Default::default(), bulk: Default::default(), batch: Default::default(), again: None };
        let mut c = Check::scene(ring.clone(), &serde_json::json!({ "ilanlar": [{}] }));
        c.estimate = Some(price);
        {
            let mut s = app.lock();
            (s.league, s.leagues, s.market) = ("A".into(), vec!["A".into(), "B".into()], Some(market));
            s.adopt(vec![tab("t1")]);
            worker.remember(&mut s, &c);
            s.check = Some(c.clone());
        }
        worker.finish(c.clone());
        worker.note_price(&c);
        assert!(app.lock().prices.len() == 1 && app.lock().recent[0].short.divine.is_some());
        // The one already played changes nothing.
        app.set_league("A");
        assert!(app.lock().prices.len() == 1 && app.lock().market.is_some());

        app.set_league("B");
        {
            let s = app.lock();
            assert_eq!((s.league.as_str(), s.prefs.lig.as_str(), s.prices.len(), s.pages.len()), ("B", "B", 0, 1));
            assert!(s.market.is_none() && s.check.is_none() && s.recent[0].short.divine.is_none());
            assert!(matches!(s.job, Some(Job::New(..))));
        }
        // An answer that was on its way comes too late.
        worker.finish(c.clone());
        assert!(app.lock().prices.is_empty() && app.lock().check.is_none());
        assert_eq!(worker.check(), Some(Duration::ZERO));
        assert!(app.lock().job.is_some());

        worker.memory.keep(&c, true);
        worker.settle("B".into(), Market::rates(&[("divine", 1.0)]));
        assert!(app.lock().market.is_some());
        assert!(worker.memory.is_empty());
        assert!(worker.prices_of(&ring).is_empty());
        worker.league = "A".into();
        assert_eq!(worker.prices_of(&ring).len(), 1);
        std::fs::remove_dir_all(&app.cfg.dir).unwrap();
    }

    #[test]
    fn unwanted_map_modifiers_are_named() {
        let mut cfg: Config = toml::from_str(include_str!("../config.ornek.toml")).unwrap();
        cfg.dir = std::env::temp_dir().join(format!("stash-fiyat-uyari-{}", std::process::id()));
        std::fs::create_dir_all(cfg.dir.join("cache")).unwrap();
        let dir = cfg.dir.clone();
        let app = App::new(cfg);
        let map = parse_clipboard("Item Class: Waystones\nRarity: Rare\nGrim Trail\nWaystone (Tier 15)\n--------\nItem Level: 80\n--------\nMonsters deal 8% of Damage as Extra Fire\n12% more Monster Life\n").unwrap();
        assert!(app.unwanted(&map).is_none());
        std::fs::write(dir.join("cache/sayfa.json"), r#"{"regex":{"no":{"waystone:tra f":1,"tablet:re monst":1}}}"#).unwrap();
        assert_eq!(app.unwanted(&map).unwrap(), ["Monsters deal 8% of Damage as Extra Fire"]);
        let ring = parse_clipboard("Item Class: Rings\nRarity: Normal\nIron Ring\n").unwrap();
        assert!(app.unwanted(&ring).is_none());
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn an_alarm_goes_off_once() {
        let app = App::new(toml::from_str(include_str!("../config.ornek.toml")).unwrap());
        let mut s = app.lock();
        let alarm = |ustune, sinir| Alarm { ad: "Divine Orb".into(), tur: "Currency".into(), ustune, sinir, birim: "exalted".into(), caldi: None };
        s.prefs.alarmlar = vec![alarm(true, 300.0), alarm(false, 200.0)];
        assert!(!s.ring()); // no prices yet
        s.market = Some(Arc::new(Market::sample("Divine Orb", 304.0)));
        assert!(s.ring() && s.prefs.alarmlar[0].caldi.is_some() && s.prefs.alarmlar[1].caldi.is_none());
        assert_eq!(s.toast.as_ref().unwrap().0[1], "Divine Orb: 304 exalted");
        assert!(!s.ring());
    }

    #[test]
    fn an_alarm_belongs_to_the_league_it_rang_in() {
        let app = test_app("alarm-lig");
        let mut s = app.lock();
        s.prefs.alarmlar = vec![Alarm { ad: "Divine Orb".into(), tur: "Currency".into(), ustune: true, sinir: 300.0, birim: "exalted".into(), caldi: None }];
        s.market = Some(Arc::new(Market::sample("Divine Orb", 304.0)));
        assert!(s.ring() && s.toast.is_some() && s.message.is_some());
        // Another league has its own prices: the notice goes and the alarm waits again.
        app.leave(&mut s, "B".into());
        assert!(s.toast.is_none() && s.message.is_none() && s.prefs.alarmlar[0].caldi.is_none());
        // Any other notice stays.
        s.say("kaydedildi");
        app.leave(&mut s, "C".into());
        assert!(s.message.is_some());
        drop(s);
        std::fs::remove_dir_all(&app.cfg.dir).unwrap();
    }

    #[test]
    fn a_tab_missing_from_the_site_is_kept_and_explained() {
        let app = App::new(toml::from_str(include_str!("../config.ornek.toml")).unwrap());
        let mut s = app.lock();
        s.prefs.gizli = vec!["5".into()];
        s.scope = Scope::Tab;

        s.adopt(vec![tab("5")]);
        assert_eq!((s.pages.len(), s.current), (1, 0));
        assert!(s.notice.as_ref().unwrap().contains("gizli sekmen var (5)"));

        s.adopt(vec![tab("5"), tab("Pre2")]);
        assert!(s.notice.is_none());
        assert_eq!(s.page().name, "Pre2");

        s.adopt(vec![tab("5")]);
        assert_eq!(s.page().name, "Pre2");
        assert!(s.notice.as_ref().unwrap().starts_with("Pre2 şu an"));

        s.adopt(vec![tab("Pre2"), tab("X")]);
        assert_eq!((s.pages.len(), s.notice.is_none()), (3, true));
        assert_eq!(s.page().name, "Pre2");
    }

    fn test_app(name: &str) -> App {
        let mut cfg: Config = toml::from_str(include_str!("../config.ornek.toml")).unwrap();
        cfg.dir = std::env::temp_dir().join(format!("stash-fiyat-{name}-{}", std::process::id()));
        std::fs::create_dir_all(cfg.dir.join("cache")).unwrap();
        App::new(cfg)
    }

    #[test]
    fn clock_is_readable() {
        assert_eq!(clock(Duration::from_secs(44)), "45 sn");
        assert_eq!(clock(Duration::from_secs(429)), "7 dk 10 sn");
    }

    #[test]
    fn promising_rares_are_priced_first() {
        let rare = |name: &str, mods: &str| parse_clipboard(&format!("Item Class: Rings\nRarity: Rare\n{name}\nGold Ring\n--------\nItem Level: 80\n--------\n{mods}")).unwrap();
        let good = "{ Prefix Modifier \"A\" (Tier: 1) }\n+130 to maximum Life\n{ Suffix Modifier \"B\" (Tier: 2) }\n+40% to Fire Resistance\n";
        let junk = "{ Prefix Modifier \"A\" (Tier: 1) }\n+300 to Accuracy Rating\n{ Suffix Modifier \"B\" (Tier: 6) }\n+12% to Fire Resistance\n";
        let gem = Item { rarity: Rarity::Gem, ..rare("Gem", "") };
        let list = [rare("Junk", junk), rare("Good", good), gem];
        assert_eq!((crate::check::promise(&list[0]), crate::check::promise(&list[1])), (0, 14));
        assert_eq!(search_pick(list.iter()).unwrap().name, "Gem");
        assert_eq!(search_pick(list[..2].iter()).unwrap().name, "Good");
    }

    #[test]
    fn the_player_says_what_is_counted_first() {
        let app = test_app("once-say");
        let thing = |rarity: &str, name: &str, base: &str| parse_clipboard(&format!("Item Class: X\nRarity: {rarity}\n{name}\n{base}\n--------\nItem Level: 80\n")).unwrap();
        let mut page = tab("A");
        page.items.clear();
        for (x, i) in [thing("Unique", "Andvarius", "Gold Ring"), thing("Rare", "Doom Edge", "Iron Greaves"), thing("Rare", "Dire Loop", "Gold Ring")].into_iter().enumerate() {
            page.put(Pos::Cell { x: x as u32, y: 0, w: 1, h: 1 }, i);
        }
        app.lock().adopt(vec![page]);
        assert!(app.select(Some("A")));
        let next = || app.lock().next_search(&Batch::default()).unwrap().name;
        assert_eq!(next(), "Andvarius");
        app.count_first("Zırh");
        assert_eq!(next(), "Doom Edge");
        let (at, n) = {
            let s = app.lock();
            (s.current, s.page().items.iter().position(|p| p.item.name == "Dire Loop").unwrap())
        };
        app.count_next(at, n);
        assert_eq!(next(), "Dire Loop");
        app.count_first("");
        assert_eq!(next(), "Dire Loop");
        // What is known already does not hold up the rest.
        let key = app.lock().page().items[n].item.price_key();
        app.lock().prices.insert(key, Outcome::NoListing(u64::MAX));
        assert_eq!(next(), "Andvarius");
        std::fs::remove_dir_all(&app.cfg.dir).unwrap();
    }

    #[test]
    fn a_count_is_said_to_take_as_long_as_it_does() {
        assert_eq!([usual_time(5), usual_time(42)].map(|d| d.as_secs().div_ceil(60)), [0, 36]);
    }

    #[test]
    fn what_looks_cheap_is_searched_for_when_asked() {
        let app = test_app("ucuz");
        let poor = |life: u32| Placed { pos: Pos::Cell { x: life, y: 0, w: 1, h: 1 }, item: parse_clipboard(&format!("Item Class: Rings\nRarity: Rare\nPoor {life}\nGold Ring\n--------\nItem Level: 80\n--------\n{{ Prefix Modifier \"A\" (Tier: 8) }}\n+{life} to maximum Life\n")).unwrap() };
        app.lock().market = Some(Arc::default());
        app.lock().adopt(vec![Page { items: vec![poor(5), poor(6)], ..tab("A") }, tab("B")]);
        let label = |tab: usize, n: usize| {
            let s = app.lock();
            format!("{:?}", s.label(&s.pages[tab].items[n].item))
        };
        app.select(None);
        // The two are left out and hold nothing up.
        assert_eq!(([label(1, 0), label(1, 1), label(2, 0)], app.lock().searches_left()), (["Skipped", "Skipped", "Pending"].map(String::from), 1));
        app.price_skipped(Some((1, 1)));
        assert_eq!((label(1, 0), label(1, 1), app.lock().searches_left()), ("Skipped".into(), "Pending".into(), 2));
        app.price_skipped(Some((9, 9)));
        app.price_skipped(None);
        assert_eq!((label(1, 0), app.lock().searches_left()), ("Pending".into(), 3));
        // A price they have is shown, but the history leaves them out either way.
        let key = |n: usize| app.lock().pages[n].items[0].item.price_key();
        let price = |divine| Outcome::Priced(Price { divine, samples: 5, rough: false }, u64::MAX);
        let (a, b) = (key(1), key(2));
        app.lock().prices.extend([(a, price(7.0)), (b, price(2.0))]);
        app.lock().tabs_loaded = Some(Instant::now());
        let w = Worker { app: &app, net: Net::new(), stats: Stats::from_json(&serde_json::json!({})), league: String::new(), market: Arc::default(), loaded: Instant::now(), memory: Default::default(), bulk: Default::default(), batch: Default::default(), again: None };
        w.note_worth();
        let s = app.lock();
        assert_eq!(s.worth.iter().map(|w| (w.divine, w.items, w.rule)).collect::<Vec<_>>(), [(2.0, 1, RULE)]);
        drop(s);
        // Pressed without a count, it starts one.
        app.lock().scope = Scope::Nothing;
        app.price_skipped(Some((1, 0)));
        let s = app.lock();
        assert_eq!((s.scope, s.current), (Scope::Tab, 1));
        drop(s);
        std::fs::remove_dir_all(&app.cfg.dir).unwrap();
    }

    #[test]
    fn a_count_knows_what_is_left() {
        let app = test_app("kalan");
        // The same ring in three tabs is one search.
        app.lock().adopt(vec![tab("A"), tab("B"), tab("C")]);
        assert_eq!(app.lock().searches_left(), 0);
        app.select(None);
        assert_eq!(app.lock().searches_left(), 1);
        let w = Worker { app: &app, net: Net::new(), stats: Stats::from_json(&serde_json::json!({})), league: String::new(), market: Arc::default(), loaded: Instant::now(), memory: Default::default(), bulk: Default::default(), batch: Default::default(), again: None };
        w.note_left(30);
        // 39 requests, of which twelve go at once and twelve more every ten minutes.
        let left = app.lock().left.unwrap();
        assert_eq!((left.items, (left.until - unix_now()).div_ceil(60)), (30, 23));
        w.note_left(0);
        assert_eq!(app.lock().left, None);
        std::fs::remove_dir_all(&app.cfg.dir).unwrap();
    }

    #[test]
    fn only_the_chosen_tab_is_counted() {
        let app = test_app("secim");
        app.lock().adopt(vec![tab("A"), tab("B"), tab("C")]);
        assert!(app.lock().next_search(&Batch::default()).is_none());
        assert!(app.select(Some("B")) && !app.select(Some("yok")));
        let now = || {
            let s = app.lock();
            (s.page().name.clone(), s.scope, s.pages.len() - 1, s.hidden.len(), s.next_search(&Batch::default()).is_some())
        };
        assert_eq!(now(), ("B".into(), Scope::Tab, 3, 0, true));

        // The choice survives a refresh and other tabs being hidden, but not its own tab being hidden.
        app.lock().adopt(vec![tab("A"), tab("B"), tab("C")]);
        app.hide_tab("A", true);
        assert_eq!(now(), ("B".into(), Scope::Tab, 2, 1, true));
        app.hide_tab("B", true);
        assert_eq!(now(), ("C".into(), Scope::Nothing, 1, 2, false));
        app.hide_tab("A", false);
        assert!(app.select(None));
        assert_eq!(now().1, Scope::All);
        assert!(now().4);

        // A layout set by hand is kept when the site is read again, and after a restart.
        app.select(Some("C"));
        app.set_layout(TabKind::Quad, true);
        app.lock().adopt(vec![tab("C")]);
        let s = app.lock();
        assert_eq!((s.page().kind, s.page().folder), (TabKind::Quad, true));
        assert_eq!(Prefs::load(&app.cfg), s.prefs);
        drop(s);

        // The last known tabs are there right after a start, but only for the same account.
        let mut saved = SavedTabs::of(&app.lock(), 7);
        saved.tabs.push((unix_now(), tab("D")));
        saved.tabs.push((unix_now() - 2 * KEEP_MISSING.as_secs(), tab("E")));
        std::fs::write(app.cfg.cache("sekmeler.json"), serde_json::to_vec(&saved).unwrap()).unwrap();
        let again = App::new(app.cfg.clone());
        let mut s = again.lock();
        assert_eq!((s.pages.len(), s.tabs_at, s.scope), (5, Some(7), Scope::Nothing));
        // One the site listed shortly before the restart is kept and explained, an old one is not.
        s.adopt(vec![tab("C")]);
        assert_eq!(s.pages.len(), 4);
        assert!(s.notice.as_ref().unwrap().starts_with("A, D şu an"));
        drop(s);
        let other = App::new(Config { hesap: "X#1".into(), ..app.cfg.clone() });
        assert_eq!(other.lock().pages.len(), 1);
        std::fs::remove_dir_all(&app.cfg.dir).unwrap();
    }
}
