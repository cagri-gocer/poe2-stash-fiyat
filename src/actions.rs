//! Penceredeki düğmelerin yaptırdıkları ve sayfalara verilen listeler.

use crate::lang::t as tr;
use crate::app::App;
use crate::chat::{self, Into};
use crate::config::{Alarm, Macro, Prefs};
use crate::data;
use crate::filter::{self, Level, Rule, Verdict};
use crate::layout::Calibration;
use crate::log::{Run, Zone};
use std::collections::BTreeMap;

pub type Done = Result<(), String>;

pub fn set_account(app: &App, name: &str) -> Done {
    let name = name.trim();
    let valid = name.rsplit_once('#').is_some_and(|(n, d)| !n.trim().is_empty() && !d.is_empty() && d.chars().all(|c| c.is_ascii_digit()));
    if !valid || name.chars().any(char::is_control) {
        return Err(tr("Hesap adı Isim#1234 biçiminde olmalı", "The account name has to look like Name#1234").into());
    }
    app.set_account(name).map_err(|e| tf!("config.toml yazılamadı: {e}", "config.toml could not be written: {e}"))
}

/// Changes the settings kept by the window; nothing changes if a key is not usable.
pub fn set_prefs(app: &App, change: impl FnOnce(&mut Prefs)) -> Done {
    let mut s = app.lock();
    let mut p = s.prefs.clone();
    change(&mut p);
    let keys = [&p.tus_fiyat, &p.tus_pencere, &p.tus_wiki, &p.tus_bul].into_iter().chain(p.makrolar.iter().map(|m| &m.tus));
    for k in keys.filter(|k| !k.is_empty()) {
        crate::window::parse_key(k).map_err(|e| tf!("{e}. Örnek: F5, Ctrl+D, Shift+F2", "{e}. For example: F5, Ctrl+D, Shift+F2"))?;
    }
    p.save(&app.cfg);
    s.prefs = p;
    s.version += 1;
    Ok(())
}

pub fn set_alarms(app: &App, list: Vec<Alarm>) -> Done {
    if list.len() > 50 || list.iter().any(|a| !a.sinir.is_finite() || a.sinir <= 0.0) {
        return Err(tr("Alarm için sıfırdan büyük bir sınır yaz", "Enter a limit above zero for the alarm").into());
    }
    app.set_alarms(list);
    Ok(())
}

/// Shows or hides the prices over the game.
pub fn show(app: &App, on: bool) {
    let mut s = app.lock();
    s.visible = on;
    s.version += 1;
}

/// Starts marking the grid corners in the game, or gives it up.
pub fn calibrate(app: &App) {
    let mut s = app.lock();
    s.calibrating = if s.calibrating.is_some() { None } else { Some(None) };
    s.highlight = None; // it is drawn instead of the instructions
    s.visible = true;
    s.version += 1;
}

pub fn forget_calibration(app: &App) {
    let mut s = app.lock();
    s.calibration = Calibration::default();
    app.save_calibration(&s.calibration);
    s.version += 1;
}

/// Checks the price of a pasted item text.
pub fn check_text(app: &App, text: &str) -> Done {
    let i = crate::item::parse_clipboard(text.trim_start())
        .ok_or(tr("Bu bir eşya metni değil. Oyunda eşyanın üzerindeyken Ctrl+C yap (oyun dili İngilizce olmalı)", "This is not an item text. Press Ctrl+C over an item in the game (the game language has to be English)"))?;
    app.check(i, None);
    Ok(())
}

/// Checks the item at a place in the list.
pub fn check_listed(app: &App, tab: usize, n: usize) -> Done {
    let i = app.lock().pages.get(tab).and_then(|p| p.items.get(n)).map(|p| p.item.clone());
    app.check(i.ok_or(tr("Bu eşya artık listede yok", "This item is no longer in the list"))?, None);
    Ok(())
}

/// Marks an offer as finished or not, or forgets it.
pub fn trade(app: &App, id: u64, forget: bool) {
    let mut log = app.log();
    if forget {
        log.trades.retain(|t| t.id != id);
    } else {
        log.trades.iter_mut().filter(|t| t.id == id).for_each(|t| t.done = !t.done);
    }
    log.version += 1;
}

/// Frames a place in a tab over the game; column and row from 1.
pub fn point_at(app: &App, tab: &str, x: u32, y: u32) {
    app.point_at(tab, (x, y));
    crate::window::focus_game();
}

/// Fills in the last whisperer and writes the line into the game.
pub fn run_macro(app: &App, m: &Macro) -> Done {
    let mut text = m.metin.clone();
    if text.contains("{son}") {
        let who = app.log().last_whisper.clone().ok_or(tr("Henüz sana yazan olmadı", "Nobody has whispered to you yet"))?;
        text = text.replace("{son}", &who);
    }
    chat::send(&text, if m.arama { Into::Search } else { Into::Chat })
}

/// Opens an address in the user's own browser; only sites the program links to.
pub fn open_site(address: &str) -> Done {
    let ok = ["https://www.pathofexile.com/", "https://poe2db.tw/", "https://www.poe2wiki.net/", "https://poe.ninja/"];
    let clean = ok.iter().any(|p| address.starts_with(p)) && !address.chars().any(|c| c.is_control() || c == '"');
    if clean && crate::window::open(address) { Ok(()) } else { Err(tr("Adres açılamadı", "The address could not be opened").into()) }
}

// ---- loot filter ----

/// The folder with the game's settings and filters.
fn documents() -> Result<std::path::PathBuf, String> {
    crate::window::game_documents().ok_or(tr("Oyunun Belgeler klasörü bulunamadı", "The game's folder in Documents was not found").into())
}

fn filter_file(name: &str, online: bool) -> Result<filter::FilterFile, String> {
    let found = filter::files(&documents()?).into_iter().find(|f| f.name == name && f.online == online);
    found.ok_or(tr("Bu filtre dosyası bulunamadı", "This filter file was not found").into())
}

/// Sets the level of base types in a loot filter; without one our rule is removed.
pub fn filter_level(app: &App, file: &str, bases: &[String], level: Option<Level>) -> Done {
    let f = filter_file(file, false)?;
    let mut rules = filter::read(&f.path).map(|t| filter::own_rules(&t)).map_err(|e| format!("{e:#}"))?;
    for b in bases {
        match level {
            // Thresholds and colours of a rule survive a change of its level.
            Some(l) => rules.entry(b.clone()).or_default().level = l,
            None => drop(rules.remove(b)),
        }
    }
    filter::save(&f.path, &rules, &app.cfg.cache("filtre-yedek")).map_err(|e| format!("{e:#}"))?;
    app.filter_changed();
    Ok(())
}

/// Writes one whole rule of our own, with its thresholds and looks.
pub fn filter_rule(app: &App, file: &str, base: &str, rule: Rule) -> Done {
    let f = filter_file(file, false)?;
    let mut rules = filter::read(&f.path).map(|t| filter::own_rules(&t)).map_err(|e| format!("{e:#}"))?;
    rules.insert(base.into(), rule);
    filter::save(&f.path, &rules, &app.cfg.cache("filtre-yedek")).map_err(|e| format!("{e:#}"))?;
    app.filter_changed();
    Ok(())
}

/// Puts back an earlier copy of a filter.
pub fn filter_restore(app: &App, file: &str, copy: &str) -> Done {
    let f = filter_file(file, false)?;
    filter::restore(&f.path, &app.cfg.cache("filtre-yedek"), copy).map_err(|e| format!("{e:#}"))?;
    app.filter_changed();
    Ok(())
}

/// Makes an editable copy of a filter that is followed online; gives its name.
pub fn filter_copy(file: &str) -> Result<String, String> {
    let f = filter_file(file, true)?;
    let safe: String = f.name.chars().map(|c| if c.is_alphanumeric() || " -_.".contains(c) { c } else { '_' }).collect();
    let name = tf!("{} (kopya).filter", "{} (copy).filter", safe.trim());
    let to = documents()?.join(&name);
    if to.exists() {
        return Err(tf!("{name} zaten var", "{name} already exists"));
    }
    std::fs::copy(&f.path, &to).map_err(|e| tf!("Kopyalanamadı: {e}", "Could not be copied: {e}"))?;
    Ok(name)
}

#[derive(Clone, Debug)]
pub struct Judged {
    pub name: String,
    /// Market category; "unique" for bases judged as a unique.
    pub cat: &'static str,
    pub divine: f64,
    pub image: String,
    /// The dearest unique on this base.
    pub best: Option<String>,
    pub verdict: Verdict,
    /// Without a known class the filter cannot be judged fairly.
    pub known: bool,
}

/// Every base type with a market price and what one filter does with it.
#[derive(Clone, Debug, Default)]
pub struct Audit {
    pub files: Vec<filter::FilterFile>,
    pub chosen: String,
    pub online: bool,
    pub rules: filter::Rules,
    pub backups: Vec<(String, u64)>,
    pub items: Vec<Judged>,
    /// The item last looked at: its name and what happens to it.
    pub checked: Option<(String, Verdict)>,
    /// The filter itself, for trying other stacks and qualities.
    pub blocks: std::sync::Arc<Vec<filter::Block>>,
}

/// `None` in place of a name takes the filter chosen in the game. Slow; not for the drawing thread.
pub fn audit(app: &App, name: Option<&str>) -> Result<Audit, String> {
    let files = filter::files(&documents()?);
    let Some(f) = files.iter().find(|f| name.map_or(f.active, |n| n == f.name)).or(files.first()).cloned() else {
        return Ok(Audit::default());
    };
    let text = filter::read(&f.path).map_err(|e| format!("{e:#}"))?;
    let (blocks, rules) = (filter::parse(&text), filter::own_rules(&text));
    let market = app.lock().market().ok_or(tr("Piyasa verisi henüz yüklenmedi", "Market prices are not loaded yet"))?;
    let mut uniques: BTreeMap<&str, (f64, &str)> = BTreeMap::new();
    let mut items = Vec::new();
    for e in &market.entries {
        match &e.base {
            Some(b) => {
                let best = uniques.entry(b).or_insert((0.0, ""));
                if e.divine > best.0 {
                    *best = (e.divine, &e.name);
                }
            }
            None => items.push(Judged {
                name: e.name.clone(),
                cat: e.cat,
                divine: e.divine,
                image: e.image.clone(),
                best: None,
                verdict: filter::judge(&blocks, &filter::Drop::of_base(&e.name, false)),
                known: data::base(&e.name).is_some(),
            }),
        }
    }
    for (base, (divine, best)) in uniques {
        items.push(Judged {
            name: base.into(),
            cat: "unique",
            divine,
            image: String::new(),
            best: Some(best.into()),
            verdict: filter::judge(&blocks, &filter::Drop::of_base(base, true)),
            known: data::base(base).is_some(),
        });
    }
    let checked = app.lock().check.as_ref().map(|c| (c.item.label().to_string(), filter::judge(&blocks, &filter::Drop::of_item(&c.item))));
    let backups = filter::backups(&f.path, &app.cfg.cache("filtre-yedek"));
    Ok(Audit { files, chosen: f.name, online: f.online, rules, backups, items, checked, blocks: std::sync::Arc::new(blocks) })
}

// ---- maps ----

/// What the game's log tells about maps.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Maps {
    pub found: bool,
    /// The game is running, so the last zone is where the player is now.
    pub playing: bool,
    pub now: i64,
    pub zone: Option<Zone>,
    pub runs: Vec<Run>,
    /// Place in `runs` and seconds of the map the player is in.
    pub running: Option<(usize, i64)>,
    /// Name, class and level.
    pub characters: Vec<(String, String, u32)>,
}

pub fn maps(app: &App) -> Maps {
    let found = app.lock().prefs.gunluk.is_some();
    let playing = crate::window::game_open();
    let l = app.log();
    Maps {
        found,
        playing,
        now: l.now,
        zone: l.zone.clone(),
        runs: l.runs.iter().cloned().collect(),
        // Closed in the middle of a map: it lasted until the last line of the log.
        running: l.running().map(|(i, s)| (i, if playing { s + l.quiet() } else { s })),
        characters: l.characters.iter().map(|(n, (c, lv))| (n.clone(), c.clone(), *lv)).collect(),
    }
}

// ---- pictures under the notes ----

/// Pictures the user dropped into the folder, by file name.
pub fn pictures(app: &App) -> Vec<String> {
    let list = std::fs::read_dir(app.cfg.dir.join("resimler")).into_iter().flatten().flatten();
    let shown = |n: &String| n.rsplit_once('.').is_some_and(|(_, e)| ["png", "jpg", "jpeg", "webp", "gif", "bmp"].contains(&e.to_ascii_lowercase().as_str()));
    let mut names: Vec<String> = list.map(|e| e.file_name().to_string_lossy().into_owned()).filter(shown).collect();
    names.sort();
    names
}

pub fn open_pictures(app: &App) -> Done {
    let dir = app.cfg.dir.join("resimler");
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    if crate::window::open(&dir.to_string_lossy()) { Ok(()) } else { Err(tr("Klasör açılamadı", "The folder could not be opened").into()) }
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use std::path::PathBuf;

    /// A program with fresh settings in its own folder.
    pub fn fresh(name: &str) -> (App, PathBuf) {
        let mut cfg: crate::config::Config = toml::from_str(include_str!("../config.ornek.toml")).unwrap();
        cfg.dir = std::env::temp_dir().join(format!("stash-fiyat-{name}-{}", std::process::id()));
        std::fs::create_dir_all(cfg.dir.join("cache")).unwrap();
        std::fs::write(cfg.dir.join("config.toml"), include_str!("../config.ornek.toml")).unwrap();
        let dir = cfg.dir.clone();
        (App::new(cfg), dir)
    }

    #[test]
    fn refuses_what_makes_no_sense() {
        let (app, dir) = fresh("eylem");
        for bad in ["", "Isim", "#12", "Isim#", "Isim#12a", "Isi\nm#1234"] {
            assert!(set_account(&app, bad).is_err(), "{bad}");
        }
        set_account(&app, " Isim#1234 ").unwrap();
        assert_eq!(app.lock().account, "Isim#1234");

        // Keys are checked before anything is stored.
        assert!(set_prefs(&app, |p| (p.kisayollar, p.tus_fiyat) = (true, "Ctrl+?".into())).unwrap_err().contains("tanınmayan"));
        assert!(!app.lock().prefs.kisayollar);
        set_prefs(&app, |p| p.kisayollar = true).unwrap();
        assert!(Prefs::load(&app.cfg).kisayollar && app.lock().prefs.tus_fiyat == "Ctrl+D");

        let alarm = |sinir| Alarm { ad: "Divine Orb".into(), tur: "Currency".into(), ustune: true, sinir, birim: "exalted".into(), caldi: None };
        assert!(set_alarms(&app, vec![alarm(0.0)]).is_err() && set_alarms(&app, vec![alarm(f64::NAN)]).is_err());
        set_alarms(&app, vec![alarm(300.0)]).unwrap();
        assert_eq!(app.lock().prefs.alarmlar.len(), 1);

        assert!(check_text(&app, "selam").is_err() && check_listed(&app, 5, 0).is_err());
        assert!(open_site("https://example.com/").is_err() && open_site("https://poe2db.tw/\"x").is_err());
        assert!(run_macro(&app, &Macro { ad: "x".into(), tus: "".into(), arama: false, metin: "@{son} hi".into() }).unwrap_err().contains("yazan"));

        std::fs::create_dir_all(dir.join("resimler")).unwrap();
        for f in ["b.PNG", "a.jpg", "not.txt"] {
            std::fs::write(dir.join("resimler").join(f), "x").unwrap();
        }
        assert_eq!(pictures(&app), ["a.jpg", "b.PNG"]);
        std::fs::remove_dir_all(dir).unwrap();
    }
}
