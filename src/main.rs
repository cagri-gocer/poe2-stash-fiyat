//! Path of Exile 2 yardımcısı.
#![cfg_attr(not(test), windows_subsystem = "windows")]

#[macro_use]
mod lang;

mod actions;
mod app;
mod capture;
mod chat;
mod check;
mod config;
mod count;
mod data;
mod deals;
mod filter;
mod item;
mod layout;
mod ledger;
mod log;
mod looked;
mod net;
mod pace;
#[cfg(debug_assertions)]
mod prepare;
mod price;
mod render;
mod replay;
mod report;
mod sound;
mod search;
mod stash;
mod ui;
mod update;
mod visits;
mod window;

use anyhow::{Context, Result};
use app::{App, Scope};
use capture::Copied;
use config::{Config, Strip, View};
use layout::{Calibration, Pos, Screen, Spot, TabKind};
use render::Renderer;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use ui::shell::{self, Status};
use window::{Event, Overlay};

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    window::use_real_pixels();
    if !args.is_empty() {
        window::attach_console();
    }
    let res = match args.iter().map(String::as_str).collect::<Vec<_>>()[..] {
        [] => run(false),
        // Windows starts it this way: the window waits in the taskbar.
        ["sessiz"] => run(true),
        ["fiyatla", file] => price_file(file),
        ["onizle", out] => preview(out),
        #[cfg(debug_assertions)]
        ["veri", folder] => prepare::run(folder, "data/oyun.json"),
        #[cfg(debug_assertions)]
        ["dene", script] => Config::load().and_then(|c| ui::trial::run(Arc::new(App::new(c)), script)),
        #[cfg(debug_assertions)]
        ["kayitdene", secs] => Config::load().and_then(|c| replay::probe::run(Arc::new(App::new(c)), secs.parse()?)),
        #[cfg(debug_assertions)]
        ["kayitbak", file, at, out] => replay::probe::look(file, at, out),
        ["kart", file, out] => preview_card(file, out),
        _ => {
            println!(
                "{}",
                lang::t(
                    "Kullanım:\n  poe2-hermes                  programı başlat\n  \
                     poe2-hermes fiyatla <dosya>  Ctrl+C metnini fiyatla\n  \
                     poe2-hermes onizle <png>     ayardaki hesabın ilk public sekmesini resme çiz\n  \
                     poe2-hermes kart <dosya> <png>  oyundaki fiyat kartını resme çiz",
                    "Usage:\n  poe2-hermes                  start the program\n  \
                     poe2-hermes fiyatla <file>   price a Ctrl+C text\n  \
                     poe2-hermes onizle <png>     draw the first public tab of the account in the settings\n  \
                     poe2-hermes kart <file> <png>   draw the price card shown in the game",
                )
            );
            Ok(())
        }
    };
    if let Err(e) = res {
        eprintln!("{}: {e:#}", lang::t("Hata", "Error"));
        if matches!(args.iter().map(String::as_str).collect::<Vec<_>>()[..], [] | ["sessiz"]) {
            window::alert(&format!("{e:#}"));
        }
        std::process::exit(1);
    }
}

/// Position of the key that brings the window to the front in `keys`.
const FRONT_KEY: usize = 9;

/// Ids of the shortcuts chosen in the window, after the fixed ones in the config file.
const CHECK_KEY: usize = 100;
const WINDOW_KEY: usize = 101;
const WIKI_KEY: usize = 102;
const FIND_KEY: usize = 103;
/// The wheels, in the order of the settings; fewer than fifty.
const WHEEL_KEYS: usize = 150;
const REPLAY_KEY: usize = 104;
/// Escape, ours only while the search panel is open: it closes the panel and leaves the stash.
const CLOSE_KEY: usize = 105;
/// Alt+E, the price key players know from PoE Overlay II.
const SECOND_CHECK_KEY: usize = 106;
const OTHER_OVERLAY: &str = "PoE Overlay II Standalone.exe";
const MACRO_KEYS: usize = 200;
/// One for each of `deals::Step::ALL`.
const OFFER_KEYS: usize = 1000;

/// Milliseconds between two looks at the game, and while something moves with the mouse.
const TICK: u32 = 40;
const TICK_FAST: u32 = 12;

/// The quick answer goes away once the cursor has moved this far (at 1440p).
const CARD_REACH: f32 = 110.0;

fn run(quiet: bool) -> Result<()> {
    if !window::only_copy() {
        shell::front();
        return Ok(());
    }
    // After an update the entry still names the old file.
    if window::trial().is_none() && window::starts_with_windows() {
        window::start_with_windows(true);
    }
    let cfg = Config::load()?;
    update::remember_crashes(cfg.cache("hata.txt"));
    let t = &cfg.tuslar;
    // `on_key` relies on this order.
    let keys: Vec<(String, window::Key)> = [
        &t.esya_oku,
        &t.elle_temizle,
        &t.sonraki_sekme,
        &t.sekmeleri_yenile,
        &t.duzen,
        &t.klasor,
        &t.kalibre,
        &t.goster_gizle,
        &t.gosterim_degistir,
        &t.rapor,
    ]
    .into_iter()
    .map(|k| Ok((k.clone(), window::parse_key(k)?)))
    .collect::<Result<_>>()?;
    let mut overlay = Overlay::new(true)?;
    let mut card = Overlay::new(false)?;
    let mut strip = Overlay::new(false)?;
    let renderer = Renderer::new()?;
    let app = start(cfg);
    let beside = window::game().map_or_else(window::monitor, |g| g.0);
    let mut window = shell::open(app.clone(), &beside, quiet);

    let busy = Arc::new(AtomicBool::new(false));
    ui::hud::load(app.cfg.cache("paneller.json"));
    let mut panels = ui::hud::Panels::new(ui::hud::World::new(app.clone(), busy.clone()));
    let world = ui::hud::World::new(app.clone(), busy.clone());
    let mut wheels = ui::wheel::Wheels::default();
    let (mut leaving, mut held) = (ui::maps::Leaving::default(), false);
    let mut registered: Vec<(usize, window::Key)> = vec![];
    let mut refused: Vec<String> = vec![];
    let (mut looked, mut other): (Option<std::time::Instant>, bool) = (None, true);
    let (mut ctrl_was_down, mut esc_was_down) = (false, false);
    let mut drawn = None;
    let mut image = None;
    let mut carded = None;
    let mut marked = None;
    let mut told: Option<Vec<render::Span>> = None;

    while let Some(event) = overlay.next() {
        let topmost = app.lock().prefs.ustte;
        let in_window = match window.tick(topmost) {
            Status::Closed => break,
            Status::Open { focused } => focused,
        };
        let game = window::game();
        let in_game = game.is_some_and(|(_, f)| f);
        let focused = game.is_some() && (in_game || in_window);
        // Hotkeys are claimed only while the game or our window has focus, so other programs keep theirs.
        if in_game && looked.is_none_or(|t| t.elapsed() > std::time::Duration::from_secs(5)) {
            // It catches the key without claiming it, so both programs would answer.
            (looked, other) = (Some(std::time::Instant::now()), window::running(OTHER_OVERLAY));
        }
        let ours = app.lock().prefs.alt_e_bizde;
        let mut wanted = wanted_keys(&app.lock().prefs, &keys, focused, in_game, second_key(other, ours));
        // A field being typed into needs Escape itself.
        if in_game && !panels.typing() && app.lock().lookup {
            wanted.push((CLOSE_KEY, window::ESCAPE, "Esc".into()));
        }
        let now: Vec<(usize, window::Key)> = wanted.iter().map(|(i, k, _)| (*i, *k)).collect();
        if now != registered {
            registered.iter().for_each(|(i, _)| overlay.unregister(*i));
            let taken: Vec<String> = wanted.iter().filter(|(i, k, _)| !overlay.register(*i, *k) && (*i != SECOND_CHECK_KEY || ours)).map(|(_, _, n)| n.clone()).collect();
            registered = now;
            if !taken.is_empty() && taken != refused {
                app.lock().say(tf!("Başka bir programın kullandığı tuşlar: {}", "Keys another program is using: {}", taken.join(", ")));
                refused = taken;
            }
        }
        let parting = leaving.tick(window::game_open(), held, std::time::Instant::now());
        if !in_game && wheels.is_open() {
            wheels.close();
            overlay.pace(TICK);
        }
        let Some((screen, _)) = game.filter(|_| focused) else {
            overlay.hide();
            card.hide();
            strip.hide();
            if parting {
                held = panels.farewell(&window::monitor());
            } else {
                panels.hide();
            }
            (drawn, carded, marked, told) = (None, None, None, None);
            continue;
        };
        let wheel_open = wheels.is_open();
        match event {
            Event::Hotkey(FRONT_KEY | WINDOW_KEY) => {
                shell::front();
            }
            Event::Hotkey(CHECK_KEY | SECOND_CHECK_KEY) => aside(&app, &busy, |app| read_for_check(app, window::cursor())),
            Event::Hotkey(CLOSE_KEY) => app.lock().lookup = false,
            Event::Hotkey(WIKI_KEY) => aside(&app, &busy, |app| {
                if hovered(app).is_some_and(|i| !window::open(&i.wiki())) {
                    app.lock().tell(lang::t("Tarayıcı açılamadı", "The browser could not be opened"));
                }
            }),
            Event::Hotkey(FIND_KEY) => aside(&app, &busy, |app| {
                if let Some(Err(e)) = hovered(app).map(|i| chat::send(&i.search_text(), chat::Into::Search)) {
                    app.lock().tell(&e);
                }
            }),
            Event::Hotkey(id) if id >= OFFER_KEYS => aside(&app, &busy, move |app| {
                let step = deals::Step::ALL.get(id - OFFER_KEYS);
                if let Some(Err(e)) = step.map(|s| actions::offer_step(app, *s)) {
                    app.lock().tell(&e);
                }
            }),
            Event::Hotkey(id) if (WHEEL_KEYS..MACRO_KEYS).contains(&id) => {
                let wheel = app.lock().prefs.carklar.get(id - WHEEL_KEYS).cloned();
                // Holding the key sends it again and again.
                if let (Some(w), Some((_, key)), false) = (wheel, registered.iter().find(|r| r.0 == id), wheel_open) {
                    wheels.open(&app, &w, *key, &screen);
                    overlay.pace(TICK_FAST);
                }
            }
            Event::Hotkey(REPLAY_KEY) => {
                if let Err(e) = app.keep_clip(replay::Why::Tus) {
                    app.lock().tell(&e);
                }
            }
            Event::Hotkey(id) if id >= MACRO_KEYS => {
                aside(&app, &busy, move |app| {
                    let m = app.lock().prefs.makrolar.get(id - MACRO_KEYS).cloned();
                    if let Some(Err(e)) = m.map(|m| actions::run_macro(app, &m)) {
                        app.lock().say(e);
                    }
                });
            }
            Event::Hotkey(id) => on_key(&app, id, &screen, &busy),
            Event::Tick | Event::Panel => {}
        }
        wheels.tick(&world);
        if wheel_open && !wheels.is_open() {
            overlay.pace(TICK);
        }
        let typing = panels.typing();
        panels.tick(&screen, screen.h as f32 / 1440.0);

        let mut s = app.lock();
        s.expire_message();
        // Escape first leaves the field being typed into.
        let (ctrl, esc) = (window::ctrl_down(), window::escape_down() && !typing);
        let k = screen.h as f32 / 1440.0;
        if in_game && esc && !esc_was_down && !wheel_open {
            (s.card, s.toast, s.highlight, s.lookup) = (None, None, None, false);
            if s.calibrating.take().is_some() {
                s.version += 1;
            } else if s.prefs.esc_gizler && s.visible {
                s.visible = false;
                s.version += 1;
            }
        } else if in_game && ctrl && !ctrl_was_down && s.calibrating.is_some() {
            mark_corner(&app, &mut s, &screen);
        }
        (ctrl_was_down, esc_was_down) = (ctrl, esc);

        // The quick answer follows the item, an offer sits at the top.
        let (cx, cy) = window::cursor();
        if s.card.is_some_and(|(x, y)| ((x - cx) as f32).hypot((y - cy) as f32) > CARD_REACH * k) {
            s.card = None;
        }
        s.toast.take_if(|t| t.1 <= std::time::Instant::now());
        s.highlight.take_if(|h| h.until <= std::time::Instant::now());
        let content = match (&s.card, &s.toast, &s.check) {
            (Some(at), _, Some(c)) if in_game => Some((Some(*at), c.id, c.busy, None, s.activity.clone().filter(|_| c.busy))),
            (Some(at), _, None) if in_game && s.waiting_item().is_some() => Some((Some(*at), 0, true, None, s.activity.clone())),
            (_, Some((_, until)), _) if in_game => Some((None, 0, false, Some(*until), None)),
            _ => None,
        };
        if content != carded {
            let lines = match (&content, &s.check, &s.toast) {
                (Some((Some(_), ..)), Some(c), _) => render::check_card(c, s.rates(), &s.prefs.tus_pencere, content.as_ref().and_then(|c| c.4.as_deref())),
                (Some((Some(_), ..)), None, _) => s.waiting_item().map(|i| render::waiting_card(i, s.activity.as_deref())).unwrap_or_default(),
                (Some((None, ..)), _, Some((t, _))) => toast_card(t),
                _ => vec![],
            };
            match renderer.card(&lines, k).filter(|_| !lines.is_empty()) {
                Some(pm) => card.show(&pm, place_card(&screen, &pm, content.as_ref().and_then(|c| c.0), k), 1.0),
                None => card.hide(),
            }
            carded = content;
        }

        let facts = (in_game && s.prefs.serit != Strip::Kapali).then(|| {
            let log = app.log();
            let map = log.running().and_then(|(i, secs)| Some((log.runs.get(i)?.name.clone(), secs + log.quiet())));
            render::map_strip(map.as_ref().map(|(n, secs)| (n.as_str(), *secs)), log.session(), s.rates().exalted)
        });
        if facts != told {
            match facts.as_ref().and_then(|f| renderer.hud(f, k)) {
                Some(pm) => {
                    let x = match s.prefs.serit {
                        Strip::Sol => screen.x,
                        Strip::Sag => screen.x + screen.w - pm.width() as i32,
                        _ => screen.x + (screen.w - pm.width() as i32) / 2,
                    };
                    strip.show(&pm, Screen { x, y: screen.y, w: pm.width() as i32, h: pm.height() as i32 }, 1.0);
                }
                None => strip.hide(),
            }
            told = facts;
        }

        // Pointing at a sold item goes before the prices.
        if let Some(h) = s.highlight.clone() {
            drawn = None;
            if marked.as_ref() == Some(&(h.clone(), screen)) {
                continue;
            }
            let page = s.pages.iter().find(|p| p.public && p.name == h.tab);
            let kind = page.map_or(if h.place.0.max(h.place.1) > 12 { TabKind::Quad } else { TabKind::Normal }, |p| p.kind);
            let pos = Pos::Cell { x: h.place.0.saturating_sub(1), y: h.place.1.saturating_sub(1), w: 1, h: 1 };
            // The whole item if we know it, else the one cell the buyer named.
            let pos = page.and_then(|p| p.items.iter().find(|i| i.pos.covers(pos))).map_or(pos, |i| i.pos);
            let grid = screen.grid(page.is_some_and(|p| p.folder), &s.calibration);
            let text = tf!("{} · {}. sütun, {}. satır (Esc: kapat)", "{} · column {}, row {} (Esc: close)", h.tab, h.place.0, h.place.1);
            drop(s);
            let picture = layout::rect(&screen, &grid, kind, pos).and_then(|r| renderer.frame(&screen, &grid, r, &text));
            if let Some(pm) = picture {
                overlay.show(&pm, screen.canvas(&grid), 1.0);
            }
            marked = Some((h, screen));
            continue;
        }
        marked = None;
        // With several tabs chosen there is no telling which one is open in the game.
        if !s.visible || s.scope != Scope::Tab {
            drop(s);
            overlay.hide();
            drawn = None;
            continue;
        }
        let grid = screen.grid(s.page().folder, &s.calibration);
        let (px, py) = panel_point(&screen);
        let hover = s.calibrating.is_none() && layout::locate(&screen, &grid, s.page().kind, px, py).is_some();
        let picture = (s.version, screen);
        if drawn == Some((picture, hover)) {
            continue;
        }
        if image.is_none() || drawn.is_none_or(|(p, _)| p != picture) {
            image = renderer.draw(&screen, &grid, s.page(), s.rates(), s.prefs.gosterim, &s.status(), |i| s.label(i));
        }
        drop(s);
        if let Some(pm) = &image {
            overlay.show(pm, screen.canvas(&grid), if hover { app.cfg.imlec_ustunde_opaklik } else { 1.0 });
            drawn = Some((picture, hover));
        }
    }
    Ok(())
}

/// Every shortcut that should work right now: id, key and its name.
fn wanted_keys(p: &config::Prefs, fixed: &[(String, window::Key)], focused: bool, in_game: bool, second: bool) -> Vec<(usize, window::Key, String)> {
    let mut out: Vec<(usize, window::Key, String)> = vec![];
    if in_game && p.oyun_tuslari {
        let chosen = [(CHECK_KEY, &p.tus_fiyat), (WINDOW_KEY, &p.tus_pencere), (WIKI_KEY, &p.tus_wiki), (FIND_KEY, &p.tus_bul)];
        let wheels = p.carklar.iter().take(MACRO_KEYS - WHEEL_KEYS).enumerate().map(|(i, w)| (WHEEL_KEYS + i, &w.tus));
        let macros = p.makrolar.iter().enumerate().map(|(i, m)| (MACRO_KEYS + i, &m.tus));
        let offers = deals::Step::ALL.iter().enumerate().filter_map(|(i, s)| Some((OFFER_KEYS + i, p.ticaret.tuslar.get(s.id())?)));
        for (id, name) in chosen.into_iter().chain(macros).chain(wheels).chain(offers) {
            if let Ok(k) = window::parse_key(name) {
                if !out.iter().any(|(_, o, _)| *o == k) {
                    out.push((id, k, name.clone()));
                }
            }
        }
    }
    if let (true, Ok(k)) = (in_game && p.kayit.acik, window::parse_key(&p.kayit.tus)) {
        if !out.iter().any(|(_, o, _)| *o == k) {
            out.push((REPLAY_KEY, k, p.kayit.tus.clone()));
        }
    }
    if focused && p.kisayollar {
        for (i, (name, k)) in fixed.iter().enumerate() {
            if !out.iter().any(|(_, o, _)| o == k) {
                out.push((i, *k, name.clone()));
            }
        }
    }
    // Last, so that a key the player chose for something else keeps its work.
    if let (true, Ok(k)) = (in_game && second && p.oyun_tuslari && p.alt_e, window::parse_key("Alt+E")) {
        if !out.iter().any(|(_, o, _)| *o == k) {
            out.push((SECOND_CHECK_KEY, k, "Alt+E".into()));
        }
    }
    out
}

/// Whether Alt+E is ours: another overlay that runs keeps it, unless the player decided otherwise.
fn second_key(other: bool, ours: bool) -> bool {
    !other || ours
}

/// Runs slow work off the message loop, one piece at a time.
fn aside(app: &Arc<App>, busy: &Arc<AtomicBool>, work: impl FnOnce(&App) + Send + 'static) {
    if !busy.swap(true, Ordering::SeqCst) {
        let (app, busy) = (app.clone(), busy.clone());
        std::thread::spawn(move || {
            work(&app);
            busy.store(false, Ordering::SeqCst);
        });
    }
}

fn toast_card(lines: &[String]) -> Vec<render::Line> {
    let style = [([150, 240, 160], 20.0), ([255, 255, 255], 18.0), ([255, 208, 90], 18.0)];
    lines
        .iter()
        .enumerate()
        .map(|(i, l)| {
            let (c, size) = style.get(i).copied().unwrap_or(([165, 160, 150], 15.0));
            render::Line::new(l.clone(), c, size)
        })
        .collect()
}

/// Beside the item, or at the top centre for messages; always inside the game.
fn place_card(screen: &Screen, pm: &tiny_skia::Pixmap, at: Option<(i32, i32)>, k: f32) -> Screen {
    let (w, h) = (pm.width() as i32, pm.height() as i32);
    let gap = (36.0 * k) as i32;
    let (x, y) = match at {
        Some((x, y)) => (if x + gap + w > screen.x + screen.w { x - gap - w } else { x + gap }, y + gap),
        None => (screen.x + (screen.w - w) / 2, screen.y + (90.0 * k) as i32),
    };
    Screen {
        x: x.clamp(screen.x, (screen.x + screen.w - w).max(screen.x)),
        y: y.clamp(screen.y, (screen.y + screen.h - h).max(screen.y)),
        w,
        h,
    }
}

fn read_for_check(app: &App, at: (i32, i32)) {
    if let Some(i) = hovered(app) {
        app.check(i, Some(at));
    }
}

fn not_an_item() -> &'static str {
    lang::t("Kopyalanan metin bir eşya değil (oyun dili İngilizce olmalı)", "The copied text is not an item (the game must be in English)")
}

fn blocked() -> &'static str {
    lang::t("Tuş gönderilemedi: oyun yönetici modundaysa bunu da öyle çalıştır", "The key could not be sent: if the game runs as administrator, run this the same way")
}

/// The item under the cursor; says why if there is none.
fn hovered(app: &App) -> Option<item::Item> {
    let problem = match capture::copy_hovered(true) {
        Copied::Text(t) => match item::parse_clipboard(&t) {
            Some(i) => return Some(i),
            None => not_an_item(),
        },
        Copied::Nothing => lang::t("İmlecin altında eşya yok", "There is no item under the cursor"),
        Copied::Blocked => blocked(),
    };
    app.lock().tell(problem);
    None
}

/// Starts the pricing thread and lists the public tabs.
fn start(cfg: Config) -> Arc<App> {
    let app = Arc::new(App::new(cfg));
    let worker = app.clone();
    std::thread::spawn(move || worker.worker());
    let watcher = app.clone();
    std::thread::spawn(move || watcher.watch_log());
    let recorder = app.clone();
    std::thread::spawn(move || replay::run(&recorder));
    app.first_look();
    if app.lock().prefs.guncelleme {
        update::look();
    }
    app
}

/// Records the grid corner under the cursor: top left first, then bottom right.
fn mark_corner(app: &App, s: &mut app::State, screen: &Screen) {
    let (px, py) = panel_point(screen);
    match s.calibrating.take() {
        Some(Some((x, y))) if px - x > 100.0 && py - y > 100.0 => {
            let h = screen.h as f32;
            let found = Some([x / h, y / h, ((px - x) + (py - y)) / 2.0 / h]);
            s.calibration = if s.page().folder {
                Calibration { folder: found, ..s.calibration }
            } else {
                Calibration { normal: found, ..s.calibration }
            };
            app.save_calibration(&s.calibration);
            s.say(lang::t("Izgara ayarlandı", "The grid is set"));
        }
        Some(Some(_)) => s.say(lang::t("Olmadı: önce sol üst, sonra sağ alt köşe. Baştan dene", "That did not work: first the top left, then the bottom right corner. Try again")),
        _ => s.calibrating = Some(Some((px, py))),
    }
    s.version += 1;
}

/// Cursor position relative to the stash panel.
fn panel_point(screen: &Screen) -> (f32, f32) {
    let (p, (x, y)) = (screen.panel(), window::cursor());
    ((x - p.x) as f32, (y - p.y) as f32)
}

fn on_key(app: &Arc<App>, id: usize, screen: &Screen, busy: &Arc<AtomicBool>) {
    let (px, py) = panel_point(screen);
    let mut s = app.lock();
    match id {
        0 => {
            let spot = Spot { screen: *screen, x: px, y: py };
            drop(s);
            aside(app, busy, move |app| read_hovered(app, spot));
            return;
        }
        1 => {
            s.pages[0].items.clear();
            s.say(lang::t("Elle okunanlar silindi", "Items read by hand were removed"));
        }
        2 | 3 => {
            drop(s);
            return app.next_tab(id == 3);
        }
        4 | 5 => {
            let (kind, folder) = (s.page().kind, s.page().folder);
            let (kind, folder) = if id == 4 { (kind.next(), folder) } else { (kind, !folder) };
            s.say(tf!("Düzen: {}{}", "Layout: {}{}", kind.name(), if folder { lang::t(", klasör içinde", ", in a folder") } else { "" }));
            drop(s);
            return app.set_layout(kind, folder);
        }
        6 => (s.calibrating, s.highlight) = (Some(None), None),
        7 => {
            s.visible = !s.visible;
            s.version += 1;
            return;
        }
        _ => {
            s.prefs.gosterim = if s.prefs.gosterim == View::Hepsi { View::Tek } else { View::Hepsi };
            s.prefs.save(&app.cfg);
        }
    }
    s.visible = true;
    s.version += 1;
}

fn read_hovered(app: &App, spot: Spot) {
    match capture::copy_hovered(false) {
        Copied::Text(t) => match item::parse_clipboard(&t) {
            Some(i) => app.captured(spot, i),
            None => app.lock().say(not_an_item()),
        },
        Copied::Nothing => app.captured_nothing(spot),
        Copied::Blocked => app.lock().say(blocked()),
    }
}

/// Runs the worker until every item on the page has an answer.
fn settle(app: &App) -> Result<()> {
    let mut w = app::Worker::start(app)?;
    while !app.lock().settled() {
        std::thread::sleep(w.step());
    }
    Ok(())
}

fn price_file(file: &str) -> Result<()> {
    let item = item::parse_clipboard(&std::fs::read_to_string(file)?).context(lang::t("dosyada geçerli bir eşya metni yok", "there is no valid item text in the file"))?;
    println!("{item:#?}");
    let app = App::new(Config::load()?);
    app.lock().scope = Scope::Tab;
    app.lock().page_mut().put(Pos::Cell { x: 0, y: 0, w: 1, h: 1 }, item.clone());
    settle(&app)?;
    let s = app.lock();
    println!("{:?}\n{}", s.label(&item), s.summary());
    Ok(())
}

/// Draws the quick answer for an item text, as it would appear over the game.
fn preview_card(file: &str, out: &str) -> Result<()> {
    let item = item::parse_clipboard(&std::fs::read_to_string(file)?).context(lang::t("dosyada geçerli bir eşya metni yok", "there is no valid item text in the file"))?;
    let app = App::new(Config::load()?);
    app.check(item, None);
    let mut w = app::Worker::start(&app)?;
    while app.lock().check.as_ref().is_none_or(|c| c.busy) {
        std::thread::sleep(w.step());
    }
    let s = app.lock();
    let c = s.check.as_ref().context(lang::t("sonuç yok", "no result"))?;
    println!("{}\n{}", c.summary(s.rates()), serde_json::to_string(&check::query(&c.item, &c.rows, &c.options))?);
    for r in &c.rows {
        println!("{} {:<8} {:>9} {:?} {}", if r.on { "x" } else { " " }, r.kind, r.min.unwrap_or(0.0), r.tier, r.text);
    }
    println!("{}", tf!("{} ilan, hata: {:?}, gevşetildi: {}", "{} listings, error: {:?}, loosened: {}", c.total, c.error, c.loosened));
    Renderer::new()?.card(&render::check_card(c, s.rates(), "Ctrl+Shift+D", None), 1.0).context(lang::t("çizilemedi", "could not be drawn"))?.save_png(out)?;
    Ok(())
}

fn preview(out: &str) -> Result<()> {
    let cfg = Config::load()?;
    let renderer = Renderer::new()?;
    let app = App::new(cfg);
    app.next_tab(true);
    settle(&app)?;
    let s = app.lock();
    for p in &s.page().items {
        println!("{:?} {} x{} -> {:?}", p.pos, p.item.label(), p.item.stack, s.label(&p.item));
    }
    let screen = window::game().map_or(Screen { x: 0, y: 0, w: 2560, h: 1440 }, |g| g.0);
    let grid = screen.grid(s.page().folder, &s.calibration);
    renderer
        .draw(&screen, &grid, s.page(), s.rates(), s.prefs.gosterim, &s.summary(), |i| s.label(i))
        .context(lang::t("çizilemedi", "could not be drawn"))?
        .save_png(out)?;
    println!("{}", tf!("{out} yazıldı", "wrote {out}"));
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn alt_e_is_the_second_price_key() {
        let cfg: Config = toml::from_str(include_str!("../config.ornek.toml")).unwrap();
        // No file there, so these are the first values.
        let mut p = config::Prefs::load(&Config { dir: std::env::temp_dir().join("poe2-hermes-tus-yok"), ..cfg });
        let id = |p: &config::Prefs, in_game, second| wanted_keys(p, &[], true, in_game, second).into_iter().find(|k| k.2 == "Alt+E").map(|k| k.0);
        assert_eq!(id(&p, true, true), Some(SECOND_CHECK_KEY));
        // The other overlay runs, or the game is not in front.
        assert_eq!((id(&p, true, false), id(&p, false, true)), (None, None));
        // Out of the box it is left to the other one, and the player can turn that round.
        assert!(!p.alt_e_bizde);
        assert_eq!([second_key(false, false), second_key(true, false), second_key(true, true), second_key(false, true)], [true, false, true, true]);
        p.alt_e = false;
        assert_eq!(id(&p, true, true), None);
        // The player's own use of the key wins.
        (p.alt_e, p.kayit.acik, p.kayit.tus) = (true, true, "Alt+E".into());
        assert_eq!(id(&p, true, true), Some(REPLAY_KEY));
        p.tus_fiyat = "Alt+E".into();
        assert_eq!(id(&p, true, true), Some(CHECK_KEY));
    }
}
