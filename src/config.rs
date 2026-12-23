use crate::lang::{t, Lang};
use crate::layout::TabKind;
use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

const TEMPLATE: &str = include_str!("../config.ornek.toml");

#[derive(Clone, Copy, Debug, Deserialize, PartialEq)]
#[serde(rename_all = "lowercase")]
pub enum Source {
    Karma,
    Trade,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "lowercase")]
pub enum View {
    Hepsi,
    Tek,
}

fn report_key() -> String {
    "F11".into()
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Keys {
    pub esya_oku: String,
    pub elle_temizle: String,
    pub sonraki_sekme: String,
    pub sekmeleri_yenile: String,
    pub duzen: String,
    pub klasor: String,
    pub kalibre: String,
    pub goster_gizle: String,
    pub gosterim_degistir: String,
    /// Added later, so older config files may lack it.
    #[serde(default = "report_key")]
    pub rapor: String,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Config {
    pub lig: String,
    pub hesap: String,
    /// Tab names hidden at first; afterwards the window decides.
    #[serde(default)]
    pub gizli_sekmeler: Vec<String>,
    pub fiyat_kaynagi: Source,
    pub gosterim: View,
    pub imlec_ustunde_opaklik: f32,
    pub esc_gizler: bool,
    pub tuslar: Keys,
    #[serde(skip)]
    pub dir: PathBuf,
}

impl Config {
    /// Loads `config.toml` from the working directory, else next to the exe,
    /// creating it from the template on first run.
    pub fn load() -> Result<Config> {
        let cwd = std::env::current_dir()?;
        let dir = if cwd.join("config.toml").exists() || cwd.join("Cargo.toml").exists() {
            cwd
        } else {
            let exe = std::env::current_exe()?;
            exe.parent().unwrap_or(Path::new(".")).to_path_buf()
        };
        let path = dir.join("config.toml");
        if !path.exists() {
            std::fs::write(&path, TEMPLATE).with_context(|| crate::tf!("{} yazılamadı", "{} could not be written", path.display()))?;
            println!("Ayar dosyası oluşturuldu: {}", path.display());
        }
        let text = std::fs::read_to_string(&path)?;
        let mut cfg: Config = toml::from_str(text.trim_start_matches('\u{feff}'))
            .with_context(|| format!("{} okunamadı", path.display()))?;
        std::fs::create_dir_all(dir.join("cache"))?;
        cfg.dir = dir;
        Ok(cfg)
    }

    /// Writes the account name into `config.toml`, leaving the rest of the file as it is.
    pub fn save_account(&self, name: &str) -> Result<()> {
        let path = self.dir.join("config.toml");
        let text = std::fs::read_to_string(&path)?;
        std::fs::write(&path, with_account(&text, name))?;
        Ok(())
    }

    pub fn cache(&self, name: &str) -> PathBuf {
        self.dir.join("cache").join(name)
    }
}

fn with_account(text: &str, name: &str) -> String {
    let line = format!("hesap = {}", toml::Value::String(name.into()));
    let mut done = false;
    let mut lines: Vec<String> = text
        .lines()
        .map(|l| {
            if !done && l.trim_start().split('=').next().is_some_and(|k| k.trim() == "hesap") {
                done = true;
                return line.clone();
            }
            l.to_string()
        })
        .collect();
    if !done {
        lines.insert(0, line); // before any [section]
    }
    lines.join("\n") + "\n"
}

/// A line written into the game by one key press or click.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Macro {
    pub ad: String,
    /// Empty: only a button in the window.
    pub tus: String,
    /// Written into the search box instead of the chat.
    #[serde(default)]
    pub arama: bool,
    /// `{son}` stands for the last player who whispered.
    pub metin: String,
}

/// What a slice of a wheel does.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "lowercase")]
pub enum Act {
    /// One line into the chat; `{son}` as in macros.
    Sohbet(String),
    /// A text into the search box of the open stash or shop.
    Arama(String),
    /// Shows or hides the pinned note with this number.
    Not(u64),
    /// Opens this page of the window.
    Sayfa(String),
    /// Shows or hides an in-game panel.
    Panel(String),
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Slice {
    pub ad: String,
    pub is: Act,
}

/// A ring of choices that opens at the cursor while its key is held.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Wheel {
    /// "komut", "arama", "not" or "sayfa"; without slices of their own searches and notes list all there are.
    pub tur: String,
    pub tus: String,
    #[serde(default)]
    pub dilim: Vec<Slice>,
}

/// The wheels as they are before the user changes them.
pub fn wheels() -> Vec<Wheel> {
    let s = |ad: &str, is: Act| Slice { ad: ad.into(), is };
    let say = |line: &str| s("", Act::Sohbet(line.into()));
    let page = |v: &str| s("", Act::Sayfa(v.into()));
    let wheel = |tur: &str, tus: &str, dilim| Wheel { tur: tur.into(), tus: tus.into(), dilim };
    vec![
        wheel(
            "komut",
            "F2",
            vec![
                say("/hideout"),
                say("/invite {son}"),
                say("/tradewith {son}"),
                say("@{son} thanks, have fun!"),
                say("@{son} one moment please"),
                say("/kick {son}"),
                say("/dnd"),
                say("/exit"),
            ],
        ),
        wheel("arama", "F3", vec![]),
        wheel("not", "F4", vec![]),
        wheel("sayfa", "Ctrl+F2", ["stash", "fiyat", "ara", "piyasa", "ticaret", "harita", "rehber", "notlar"].map(page).to_vec()),
    ]
}

/// Tells the user once a market price passes a limit.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Alarm {
    /// Name and category as in the market list.
    pub ad: String,
    pub tur: String,
    /// Above the limit; otherwise below it.
    pub ustune: bool,
    pub sinir: f64,
    /// "divine", "exalted" or "chaos".
    pub birim: String,
    /// Unix time it went off; it stays quiet afterwards.
    #[serde(default)]
    pub caldi: Option<u64>,
}

/// Where the strip with the running map sits over the game.
#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "lowercase")]
pub enum Strip {
    Kapali,
    Sol,
    Orta,
    Sag,
}

/// The macros everybody starts with: both names, key and line.
const MACROS: [(&str, &str, &str, &str); 5] = [
    ("Hideout'a dön", "To the hideout", "F5", "/hideout"),
    ("Son yazanı davet et", "Invite last whisper", "", "/invite {son}"),
    ("Son yazana teşekkür", "Thank last whisper", "", "@{son} thanks, have fun!"),
    ("Karakter ekranı", "Character screen", "", "/exit"),
    ("Rahatsız etmeyin", "Do not disturb", "", "/dnd"),
];

fn macros() -> Vec<Macro> {
    let one = |m: &(&str, &str, &str, &str)| Macro { ad: t(m.0, m.1).into(), tus: m.2.into(), arama: false, metin: m.3.into() };
    MACROS.iter().map(one).collect()
}

/// Names we gave follow the language; names the player gave stay.
pub fn rename_macros(all: &mut [Macro]) {
    for m in all {
        if let Some(d) = MACROS.iter().find(|d| d.0 == m.ad || d.1 == m.ad) {
            m.ad = t(d.0, d.1).into();
        }
    }
}

/// Choices made in the window, kept between runs.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Prefs {
    pub dil: Lang,
    /// The introduction was gone through.
    pub tanitim: bool,
    /// Size of everything in the window.
    pub olcek: f32,
    /// Ask GitHub for a newer version at the start.
    pub guncelleme: bool,
    /// "http://host:port"; empty for none. Used from the next start on.
    pub vekil: String,
    /// Keep the window above the game.
    pub ustte: bool,
    pub kisayollar: bool,
    pub esc_gizler: bool,
    pub gosterim: View,
    pub gizli: Vec<String>,
    /// Layout set by hand per tab: kind and whether it sits in a folder.
    pub duzen: BTreeMap<String, (TabKind, bool)>,
    /// Shortcuts for the price check, the macros and the window; independent of `kisayollar`.
    pub oyun_tuslari: bool,
    pub tus_fiyat: String,
    /// Alt+E looks at prices too, as in another overlay, while that one is not running.
    pub alt_e: bool,
    /// Alt+E is ours even while PoE Overlay II is running.
    pub alt_e_bizde: bool,
    pub tus_pencere: String,
    /// Opens the item under the cursor on poe2db.
    pub tus_wiki: String,
    /// Searches the open stash for more of the item under the cursor.
    pub tus_bul: String,
    pub makrolar: Vec<Macro>,
    /// Show a card over the game when someone wants to buy something.
    pub ticaret_uyari: bool,
    pub alarmlar: Vec<Alarm>,
    pub serit: Strip,
    pub ticaret: crate::deals::Deals,
    /// Way of searching a price check starts with, by kind of item.
    pub fiyat_onayar: BTreeMap<String, crate::check::Preset>,
    /// How far below the item's own values a loose price check looks, in percent.
    pub fiyat_pay: f64,
    /// League chosen in the window; "" leaves it to `config.toml`.
    pub lig: String,
    /// What a price check starts with: sale status, age and currency as in `check::Options`.
    pub fiyat_durum: String,
    pub fiyat_sure: String,
    pub fiyat_para: String,
    /// The menu shows the seldom used pages too.
    pub menu_acik: bool,
    pub carklar: Vec<Wheel>,
    /// The session panel opens by itself while the player is away.
    pub oturum_afk: bool,
    /// A summary of the session once the game is closed.
    pub oturum_ozet: bool,
    /// The replay recorder.
    pub kayit: crate::replay::Settings,
    /// Last known place of the game's log.
    pub gunluk: Option<String>,
}

impl Prefs {
    /// The config file gives the first values; what was chosen in the window wins.
    pub fn load(cfg: &Config) -> Prefs {
        let first = Prefs {
            dil: Lang::Oto,
            tanitim: false,
            olcek: 1.0,
            guncelleme: true,
            vekil: String::new(),
            ustte: true,
            kisayollar: false,
            esc_gizler: cfg.esc_gizler,
            gosterim: cfg.gosterim,
            gizli: cfg.gizli_sekmeler.clone(),
            duzen: BTreeMap::new(),
            oyun_tuslari: true,
            tus_fiyat: "Ctrl+D".into(),
            alt_e: true,
            alt_e_bizde: false,
            tus_pencere: "Ctrl+Shift+D".into(),
            tus_wiki: "Ctrl+Shift+W".into(),
            tus_bul: "Ctrl+Shift+F".into(),
            makrolar: macros(),
            ticaret_uyari: true,
            alarmlar: vec![],
            serit: Strip::Kapali,
            ticaret: Default::default(),
            fiyat_onayar: BTreeMap::new(),
            fiyat_pay: 10.0,
            lig: String::new(),
            fiyat_durum: "securable".into(),
            fiyat_sure: String::new(),
            fiyat_para: String::new(),
            menu_acik: false,
            carklar: wheels(),
            oturum_afk: true,
            oturum_ozet: true,
            kayit: Default::default(),
            gunluk: None,
        };
        let saved = std::fs::read(cfg.cache("pencere.json")).ok().and_then(|b| serde_json::from_slice(&b).ok());
        match (serde_json::to_value(&first), saved) {
            (Ok(serde_json::Value::Object(mut all)), Some(serde_json::Value::Object(mut saved))) => {
                // Settings from before the menu could be folded: it stays as the player knows it.
                saved.entry("menu_acik").or_insert(true.into());
                let read = |all: &serde_json::Map<String, serde_json::Value>| serde_json::from_value::<Prefs>(all.clone().into()).ok();
                let mut whole = all.clone();
                whole.extend(saved.clone());
                if let Some(p) = read(&whole) {
                    return p;
                }
                // One value nobody understands must not cost the player all the others.
                for (k, v) in saved {
                    let old = all.insert(k.clone(), v);
                    if read(&all).is_none() {
                        match old {
                            Some(o) => all.insert(k, o),
                            None => all.remove(&k),
                        };
                    }
                }
                read(&all).unwrap_or(first)
            }
            _ => first,
        }
    }

    pub fn save(&self, cfg: &Config) {
        let write = || anyhow::Ok(std::fs::write(cfg.cache("pencere.json"), serde_json::to_vec_pretty(self)?)?);
        if let Err(e) = write() {
            eprintln!("Pencere ayarları kaydedilemedi: {e}");
        }
    }

    pub fn hides(&self, tab: &str) -> bool {
        self.gizli.iter().any(|h| h.trim().eq_ignore_ascii_case(tab.trim()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_bad_setting_does_not_reset_the_rest() {
        let d = std::env::temp_dir().join(format!("stash-fiyat-ayar-{}", std::process::id()));
        std::fs::create_dir_all(d.join("cache")).unwrap();
        let mut cfg: Config = toml::from_str(TEMPLATE).unwrap();
        cfg.dir = d.clone();
        std::fs::write(cfg.cache("pencere.json"), r#"{"tus_fiyat":"Ctrl+E","kayit":{"boy":7},"olcek":1.3}"#).unwrap();
        let p = Prefs::load(&cfg);
        assert_eq!((p.tus_fiyat.as_str(), p.olcek, p.kayit.once, p.alt_e), ("Ctrl+E", 1.3, 20, true));
        std::fs::remove_dir_all(d).unwrap();
    }

    #[test]
    fn account_is_written_in_place() {
        let t = with_account(TEMPLATE, "Ada \"x\"#12");
        let c: Config = toml::from_str(&t).unwrap();
        assert_eq!(c.hesap, "Ada \"x\"#12");
        assert_eq!(t.lines().count(), TEMPLATE.lines().count());
        assert!(with_account("[tuslar]\na = 1\n", "A#1").starts_with("hesap"));
    }

    #[test]
    fn older_settings_are_kept_and_filled_in() {
        let mut cfg: Config = toml::from_str(TEMPLATE).unwrap();
        cfg.dir = std::env::temp_dir().join(format!("stash-fiyat-menu-{}", std::process::id()));
        std::fs::create_dir_all(cfg.dir.join("cache")).unwrap();
        assert!(!Prefs::load(&cfg).menu_acik);
        std::fs::write(cfg.cache("pencere.json"), r#"{"olcek":1.25}"#).unwrap();
        let mut p = Prefs::load(&cfg);
        assert_eq!((p.menu_acik, p.olcek), (true, 1.25));
        assert_eq!((p.lig.as_str(), p.fiyat_durum.as_str(), p.fiyat_sure.as_str(), p.fiyat_para.as_str()), ("", "securable", "", ""));
        p.menu_acik = false;
        (p.lig, p.fiyat_durum, p.fiyat_sure, p.fiyat_para) = ("Standard".into(), "any".into(), "1day".into(), "divine".into());
        p.save(&cfg);
        let back = Prefs::load(&cfg);
        assert!(!back.menu_acik);
        assert_eq!((back.lig, back.fiyat_durum, back.fiyat_sure, back.fiyat_para), (p.lig, p.fiyat_durum, p.fiyat_sure, p.fiyat_para));
        std::fs::remove_dir_all(&cfg.dir).unwrap();
    }

    #[test]
    fn shipped_template_is_valid() {
        let c: Config = toml::from_str(TEMPLATE).unwrap();
        assert_eq!((c.lig.as_str(), c.hesap.as_str()), ("auto", ""));
        assert!(crate::window::parse_key(&c.tuslar.kalibre).is_ok());
    }
}
