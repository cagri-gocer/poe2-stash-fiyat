//! Yeni sürüm denetimi ve hata raporu. Güncelleme kendiliğinden inmez; yalnızca haber verilir.

use crate::app::App;
use std::path::Path;
use std::sync::OnceLock;
use std::time::Duration;

pub const REPO: &str = "https://github.com/cagri-gocer/poe2-hermes";
const LATEST: &str = "https://api.github.com/repos/cagri-gocer/poe2-hermes/releases/latest";

/// The newer version there is, once one was seen.
static NEWER: OnceLock<String> = OnceLock::new();

pub fn newer() -> Option<&'static str> {
    NEWER.get().map(String::as_str)
}

fn numbers(v: &str) -> Vec<u32> {
    v.trim().trim_start_matches(['v', 'V']).split('.').map(|p| p.chars().take_while(char::is_ascii_digit).collect::<String>().parse().unwrap_or(0)).collect()
}

fn is_newer(there: &str, here: &str) -> bool {
    let (mut a, mut b) = (numbers(there), numbers(here));
    let n = a.len().max(b.len());
    a.resize(n, 0);
    b.resize(n, 0);
    a > b
}

/// Asks GitHub once per start; stays silent if there is no answer.
pub fn look() {
    if crate::window::trial().is_some() {
        return;
    }
    std::thread::spawn(|| {
        let agent = crate::net::builder().user_agent("poe2-hermes").timeout(Duration::from_secs(15)).build();
        let answer = agent.get(LATEST).call().ok().and_then(|r| r.into_json::<serde_json::Value>().ok());
        let tag = answer.as_ref().and_then(|v| v["tag_name"].as_str()).unwrap_or("");
        let sane = tag.len() < 20 && tag.chars().all(|c| c.is_ascii_alphanumeric() || ".-_".contains(c));
        if sane && is_newer(tag, env!("CARGO_PKG_VERSION")) {
            let _ = NEWER.set(tag.trim_start_matches('v').into());
        }
    });
}

/// Keeps the last crash in a file next to the settings, for the report.
pub fn remember_crashes(file: std::path::PathBuf) {
    let usual = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |p| {
        let _ = std::fs::write(&file, format!("{}\n{p}\n", env!("CARGO_PKG_VERSION")));
        usual(p);
    }));
}

/// Takes the account and the name of the Windows user out of a text.
fn clean(text: &str, account: &str, home: Option<&str>) -> String {
    let mut out = text.to_string();
    if let Some(h) = home.filter(|h| h.len() > 3) {
        out = out.replace(h, "~").replace(&h.replace('\\', "/"), "~").replace(&h.replace('\\', "\\\\"), "~");
    }
    for a in [account, account.split('#').next().unwrap_or("")] {
        if a.len() > 2 {
            out = out.replace(a, "[hesap]");
        }
    }
    out
}

/// What helps to find a mistake; nothing in it tells who the player is.
pub fn report(app: &App) -> String {
    let s = app.lock();
    let log = app.log();
    let yes = |b: bool| if b { "evet/yes" } else { "hayır/no" };
    let game = crate::window::game();
    let screen = crate::window::monitor();
    let (message, activity) = s.news();
    let crash = std::fs::read_to_string(app.cfg.cache("hata.txt")).unwrap_or_default();
    let items: usize = s.pages.iter().map(|p| p.items.len()).sum();
    let text = [
        format!("PoE 2 Hermes {}", env!("CARGO_PKG_VERSION")),
        format!("Windows {}", crate::window::windows_version()),
        format!("ekran/screen: {}x{}", screen.w, screen.h),
        format!("oyun/game: {}", game.map_or("kapalı/closed".into(), |g| format!("{}x{}", g.0.w, g.0.h))),
        format!("günlük/log: {}", yes(log.now > 0)),
        format!("lig/league: {}", s.league),
        format!("piyasa/market: {}", yes(s.ready())),
        format!("hesap yazılı/account set: {}", yes(!s.account.is_empty())),
        format!("sekme/tabs: {}, eşya/items: {items}", s.pages.len().saturating_sub(1)),
        format!("mesaj/message: {}", message.or(s.notice.as_deref()).unwrap_or("-")),
        format!("iş/activity: {}", activity.unwrap_or("-")),
        if crash.is_empty() { String::new() } else { format!("son çökme/last crash:\n{crash}") },
    ];
    let home = std::env::var("USERPROFILE").ok();
    clean(text.join("\n").trim_end(), &s.account, home.as_deref())
}

// ---- backup ----

/// Files that belong to the player; the rest comes from the sites again.
const LEFT_OUT: [&str; 6] = ["sekmeler", "yer", "istek", "fiyatlar", "ligler", "modlar"];

/// Whoever has the Discord address can write there, so it stays on this computer.
const SECRET: &str = "/ticaret/discord_adres";

/// Everything the player made, in one file. The account name is not in it.
pub fn backup(cache: &Path, to: &Path) -> Result<usize, String> {
    let mut all = serde_json::Map::new();
    for f in std::fs::read_dir(cache).map_err(|e| e.to_string())?.flatten() {
        let name = f.file_name().to_string_lossy().into_owned();
        let Some(stem) = name.strip_suffix(".json") else { continue };
        if LEFT_OUT.iter().any(|x| stem == *x) || f.metadata().map_or(true, |m| m.len() > 20_000_000) {
            continue;
        }
        if let Some(mut v) = std::fs::read(f.path()).ok().and_then(|b| serde_json::from_slice::<serde_json::Value>(&b).ok()) {
            if let Some(x) = v.pointer_mut(SECRET) {
                *x = "".into();
            }
            all.insert(name, v);
        }
    }
    let n = all.len();
    let v = serde_json::json!({ "poe2-hermes": env!("CARGO_PKG_VERSION"), "dosyalar": all });
    std::fs::write(to, v.to_string()).map_err(|e| e.to_string())?;
    Ok(n)
}

/// Puts a backup back; what it does not hold stays. The program has to start again afterwards.
pub fn restore(cache: &Path, from: &Path) -> Result<usize, String> {
    let bad = || crate::lang::t("Bu bir PoE 2 Hermes yedeği değil", "This is not a PoE 2 Hermes backup").to_string();
    let v: serde_json::Value = serde_json::from_slice(&std::fs::read(from).map_err(|e| e.to_string())?).map_err(|_| bad())?;
    let files = v["dosyalar"].as_object().filter(|_| ["poe2-hermes", "stash-fiyat"].iter().any(|k| v[*k].is_string())).ok_or_else(bad)?;
    // A name from the file must not lead out of our folder.
    let sane = |n: &str| n.strip_suffix(".json").is_some_and(|s| !s.is_empty() && s.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_'));
    if !files.keys().all(|n| sane(n)) {
        return Err(bad());
    }
    for (n, v) in files {
        let mut v = v.clone();
        if let Some(x) = v.pointer_mut(SECRET) {
            let here = std::fs::read(cache.join(n)).ok().and_then(|b| serde_json::from_slice::<serde_json::Value>(&b).ok());
            *x = here.and_then(|h| h.pointer(SECRET).cloned()).unwrap_or("".into());
        }
        std::fs::write(cache.join(n), v.to_string()).map_err(|e| e.to_string())?;
    }
    Ok(files.len())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn versions() {
        assert!(is_newer("v0.2.0", "0.1.9") && is_newer("1.0", "0.9.9") && is_newer("0.10.0", "0.9.0"));
        assert!(!is_newer("0.2.0", "0.2") && !is_newer("", "0.1.0") && !is_newer("v0.1.0", "0.2.0"));
    }

    #[test]
    fn reports_do_not_name_the_player() {
        let t = clean("C:\\Users\\Ada\\x C:/Users/Ada/y Gezgin#1234 Gezgin", "Gezgin#1234", Some("C:\\Users\\Ada"));
        assert_eq!(t, "~\\x ~/y [hesap] [hesap]");
    }

    #[test]
    fn a_backup_comes_back() {
        let d = std::env::temp_dir().join(format!("poe2-hermes-yedek-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        std::fs::write(d.join("sayfa.json"), r#"{"not":"a"}"#).unwrap();
        std::fs::write(d.join("sekmeler.json"), "{}").unwrap();
        let f = d.join("b.yedek");
        assert_eq!(backup(&d, &f).unwrap(), 1);
        std::fs::remove_file(d.join("sayfa.json")).unwrap();
        assert_eq!(restore(&d, &f).unwrap(), 1);
        assert_eq!(std::fs::read_to_string(d.join("sayfa.json")).unwrap(), r#"{"not":"a"}"#);
        let mine = r#"{"ticaret":{"discord_adres":"gizli"}}"#;
        std::fs::write(d.join("pencere.json"), mine).unwrap();
        backup(&d, &f).unwrap();
        assert!(!std::fs::read_to_string(&f).unwrap().contains("gizli"));
        restore(&d, &f).unwrap();
        assert_eq!(std::fs::read_to_string(d.join("pencere.json")).unwrap(), mine);
        // Backups from before the program was renamed.
        std::fs::write(&f, r#"{"stash-fiyat":"1","dosyalar":{"eski.json":1}}"#).unwrap();
        assert_eq!(restore(&d, &f), Ok(1));
        std::fs::write(&f, r#"{"stash-fiyat":"1","dosyalar":{"../x.json":1}}"#).unwrap();
        assert!(restore(&d, &f).is_err() && !d.parent().unwrap().join("x.json").exists());
        std::fs::remove_dir_all(d).unwrap();
    }
}
