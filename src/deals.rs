//! Ticaret ayarları: hazır yanıtlar, sesler, kısayollar ve oyuncunun kendi Discord'una haber.

use crate::lang::t;
use crate::log::Trade;
use crate::price::Market;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::sync::Mutex;

/// A prepared line for an offer; one press writes it once.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Answer {
    pub ad: String,
    pub metin: String,
    /// The offer is over once this was sent.
    #[serde(default)]
    pub kapat: bool,
}

/// From this amount on an offer has its own sound.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Rule {
    pub sinir: f64,
    pub birim: String,
    pub ses: String,
}

pub const MOST_RULES: usize = 5;

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Discord {
    #[default]
    Kapali,
    Afk,
    Hep,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Deals {
    /// `None`: the ones the program brings, named in the chosen language.
    pub gelen: Option<Vec<Answer>>,
    pub giden: Option<Vec<Answer>>,
    pub tesekkur: String,
    /// The panel over the game stays away while in a map.
    pub kasabada: bool,
    pub sesli: bool,
    pub ses: String,
    pub ses_geldi: String,
    pub ses_duzeyi: f32,
    pub kurallar: Vec<Rule>,
    /// Shortcuts by `Step::id`.
    pub tuslar: BTreeMap<String, String>,
    pub discord: Discord,
    pub discord_adres: String,
}

impl Default for Deals {
    fn default() -> Deals {
        Deals {
            gelen: None,
            giden: None,
            tesekkur: "@{player} thanks, have fun!".into(),
            kasabada: false,
            sesli: true,
            ses: "can".into(),
            ses_geldi: "kapi".into(),
            ses_duzeyi: 0.6,
            kurallar: vec![Rule { sinir: 1.0, birim: "divine".into(), ses: "altin".into() }],
            tuslar: BTreeMap::new(),
            discord: Discord::Kapali,
            discord_adres: String::new(),
        }
    }
}

/// The answers the program brings. The buyers read them, so they are in English.
pub fn first(incoming: bool) -> Vec<Answer> {
    let a = |tr: &str, en: &str, metin: &str| Answer { ad: t(tr, en).into(), metin: metin.into(), kapat: false };
    let ends = |x: Answer| Answer { kapat: true, ..x };
    if incoming {
        return vec![
            a("Davet et", "Invite", "/invite {player}"),
            a("Trade aç", "Trade", "/tradewith {player}"),
            a("Bekle", "Wait", "@{player} one moment please, I am in a map"),
            a("İlgileniyor mu?", "Still want it?", "@{player} hi, are you still interested in my {item} for {price}?"),
            a("Teşekkür et", "Thanks", "@{player} thanks, have fun!"),
            ends(a("Satıldı", "Sold", "@{player} sorry, already sold")),
            a("Partiden çıkar", "Kick", "/kick {player}"),
            a("Kim bu?", "Who is", "/whois {player}"),
        ];
    }
    vec![
        a("Hideout'una git", "Visit hideout", "/hideout {player}"),
        a("Trade aç", "Trade", "/tradewith {player}"),
        a("Yeniden yaz", "Resend", "@{player} {message}"),
        a("Hâlâ var mı?", "Still there?", "@{player} hi, is the {item} still available?"),
        a("Teşekkür et", "Thanks", "@{player} thanks, have fun!"),
        a("Partiden ayrıl", "Leave party", "/leave"),
        a("Kim bu?", "Who is", "/whois {player}"),
        ends(a("Vazgeç", "Never mind", "@{player} never mind, thanks")),
    ]
}

/// Names the game cannot have are not written into its chat.
pub fn safe(player: &str) -> bool {
    !player.is_empty() && !player.contains(|c: char| c.is_whitespace() || c.is_control() || c == '@' || c == '/')
}

/// Puts the offer into a template. Everything a stranger wrote stays plain text on one line.
pub fn fill(template: &str, o: &Trade) -> Result<String, String> {
    let names = ["{oyuncu}", "{player}"];
    if names.iter().any(|n| template.contains(n)) && !safe(&o.player) {
        return Err(t("Oyuncu adı okunamadı", "The player's name could not be read").into());
    }
    let clean = |s: &str| s.chars().map(|c| if c.is_control() { ' ' } else { c }).collect::<String>();
    let price = if o.price.is_empty() { "?".to_string() } else { clean(&o.price) };
    let values = [
        ("{oyuncu}", o.player.clone()),
        ("{player}", o.player.clone()),
        ("{esya}", clean(&o.item)),
        ("{item}", clean(&o.item)),
        ("{fiyat}", price.clone()),
        ("{price}", price),
        ("{mesaj}", clean(&o.text)),
        ("{message}", clean(&o.text)),
    ];
    // In one pass: a value that looks like a variable must not be filled in again.
    let (mut out, mut rest) = (String::new(), template);
    while let Some(i) = rest.find('{') {
        out.push_str(&rest[..i]);
        rest = &rest[i..];
        match values.iter().find(|(n, _)| rest.starts_with(n)) {
            Some((n, v)) => {
                out.push_str(v);
                rest = &rest[n.len()..];
            }
            None => {
                out.push('{');
                rest = &rest[1..];
            }
        }
    }
    Ok(out + rest)
}

/// "1.5 divine" -> 1.5 and "divine"; the currency as short as the trade site writes it.
pub fn price(text: &str) -> Option<(f64, String)> {
    let text = text.trim().trim_start_matches("~b/o ").trim_start_matches("~price ");
    let (n, what) = text.split_once(' ')?;
    let n: f64 = n.replace(',', ".").parse().ok().filter(|n: &f64| n.is_finite() && *n >= 0.0)?;
    let what = what.trim();
    let low = what.to_lowercase();
    let short = match low.as_str() {
        "div" | "divine" | "divine orb" => "divine",
        "ex" | "exa" | "exalted" | "exalted orb" => "exalted",
        "c" | "chaos" | "chaos orb" => "chaos",
        _ => what,
    };
    (!short.is_empty()).then(|| (n, short.to_string()))
}

/// What a buyer offers instead of the asked price: "can you do 2.5?". Without a currency it is that of
/// the price. `None` unless there is one number, and it is less than what is asked.
pub fn haggle(asked: &str, said: &str, m: Option<&Market>) -> Option<(f64, String)> {
    let (full, own) = price(asked)?;
    let low = said.to_lowercase();
    let start = |i: usize| low[..i].chars().next_back().is_none_or(|c| !c.is_ascii_digit());
    let mut found = low.char_indices().filter(|(i, c)| c.is_ascii_digit() && start(*i)).filter(|(i, _)| {
        // "2.5" is one number.
        !(*i > 1 && low[..*i].ends_with(['.', ',']) && low[..*i - 1].ends_with(|c: char| c.is_ascii_digit()))
    });
    let (at, _) = found.next()?;
    if found.next().is_some() {
        return None;
    }
    // Part of a word, as in "t15".
    if low[..at].ends_with(|c: char| c.is_alphabetic()) {
        return None;
    }
    let end = low[at..].find(|c: char| !c.is_ascii_digit() && c != '.' && c != ',').map_or(low.len(), |e| at + e);
    let n = crate::data::typed_number(low[at..end].trim_end_matches(['.', ',']))?;
    let word: String = low[end..].trim_start().chars().take_while(|c| c.is_alphabetic()).collect();
    let currency = match word.as_str() {
        "d" | "div" | "divs" | "divine" | "divines" => "divine".to_string(),
        "e" | "ex" | "exa" | "exalt" | "exalts" | "exalted" => "exalted".into(),
        "c" | "chaos" => "chaos".into(),
        "" | "ok" | "okay" | "please" | "pls" | "plz" | "instead" | "possible" | "for" | "olur" | "olurmu" | "yeter" | "versem" | "veririm" | "lütfen" => own.clone(),
        // Not money: "5 min", "1 map", "2nd".
        _ => return None,
    };
    let less = if currency == own { n < full } else { divines(n, &currency, m)? < divines(full, &own, m)? };
    (n > 0.0 && less).then_some((n, currency))
}

/// The same in divines by today's rates.
pub fn divines(n: f64, currency: &str, m: Option<&Market>) -> Option<f64> {
    if currency == "divine" {
        return Some(n);
    }
    let m = m?;
    let rate = |per: f64| (per > 0.0).then(|| n / per);
    match currency {
        "exalted" => rate(m.exalted_per_divine),
        "chaos" => rate(m.chaos_per_divine),
        other => m.to_divine(n, other).or_else(|| {
            let orb = format!("{other} Orb");
            let e = m.entries.iter().find(|e| e.name.eq_ignore_ascii_case(other) || e.name.eq_ignore_ascii_case(&orb))?;
            Some(e.divine * n)
        }),
    }
}

impl Deals {
    pub fn answers(&self, incoming: bool) -> Vec<Answer> {
        if incoming { &self.gelen } else { &self.giden }.clone().unwrap_or_else(|| first(incoming))
    }

    /// Ends the party after a trade: a buyer is sent off, someone else's party is left.
    pub fn ayrilma(&self, incoming: bool) -> &'static str {
        if incoming { "/kick {player}" } else { "/leave" }
    }

    /// The sound of the highest limit the price reaches.
    pub fn sound_for(&self, offered: &str, m: Option<&Market>) -> &str {
        let Some((n, unit)) = price(offered) else { return &self.ses };
        let worth = divines(n, &unit, m);
        let mut best: Option<(f64, &str)> = None;
        for r in &self.kurallar {
            // Without rates only the same currency can be compared.
            let (limit, reached) = match (divines(r.sinir, &r.birim, m), worth) {
                (Some(l), Some(w)) => (l, w >= l * 0.999),
                _ => (r.sinir, r.birim == unit && n >= r.sinir),
            };
            if reached && best.is_none_or(|b| limit > b.0) {
                best = Some((limit, &r.ses));
            }
        }
        best.map_or(&self.ses, |b| b.1)
    }

    /// Tells the player's own Discord channel about an offer, if they asked for it.
    pub fn tell_discord(&self, o: &Trade, afk: bool) {
        let wanted = match self.discord {
            Discord::Kapali => false,
            Discord::Afk => afk,
            Discord::Hep => true,
        };
        if wanted && webhook(&self.discord_adres) {
            let (to, text) = (self.discord_adres.clone(), discord_text(o));
            std::thread::spawn(move || {
                if let Err(e) = post(&to, &text) {
                    eprintln!("{e}");
                }
            });
        }
    }
}

pub fn discord_text(o: &Trade) -> String {
    let price = if o.price.is_empty() { String::new() } else { format!(" · **{}**", o.price) };
    let note = if o.note.is_empty() { String::new() } else { format!("\n> {}", o.note) };
    let text = tf!("{} almak istiyor: {}{price}{note}", "{} wants to buy: {}{price}{note}", o.player, o.item);
    text.chars().take(1500).collect()
}

/// Only Discord's own webhook addresses are ever written to.
pub fn webhook(address: &str) -> bool {
    let rest = ["https://discord.com/api/webhooks/", "https://discordapp.com/api/webhooks/"].iter().find_map(|p| address.strip_prefix(p));
    rest.and_then(|r| r.split_once('/')).is_some_and(|(id, key)| {
        !id.is_empty() && id.bytes().all(|b| b.is_ascii_digit()) && !key.is_empty() && key.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
    })
}

pub fn post(address: &str, text: &str) -> Result<(), String> {
    if !webhook(address) {
        return Err(t("Bu bir Discord webhook adresi değil", "This is not a Discord webhook address").into());
    }
    if crate::window::trial().is_some() {
        println!("discord: {text}");
        return Ok(());
    }
    let agent = crate::net::builder().timeout(std::time::Duration::from_secs(10)).redirects(0).build();
    // Nobody can be called by name through an offer's text.
    let body = serde_json::json!({ "content": text, "allowed_mentions": { "parse": [] } });
    // The address is a secret, so it never shows up in a message.
    agent.post(address).send_json(body).map(|_| ()).map_err(|e| match e {
        ureq::Error::Status(n, _) => tf!("Discord kabul etmedi ({n}). Adresi yeniden kopyala.", "Discord refused it ({n}). Copy the address again."),
        _ => t("Discord'a ulaşılamadı", "Discord could not be reached").into(),
    })
}

/// What the shortcuts for offers do.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Step {
    Next,
    Previous,
    Invite,
    Trade,
    /// Thanks on the first press, leaving the party on the second.
    Goodbye,
}

impl Step {
    pub const ALL: [Step; 5] = [Step::Next, Step::Previous, Step::Invite, Step::Trade, Step::Goodbye];

    pub fn id(self) -> &'static str {
        ["sonraki", "onceki", "davet", "trade", "veda"][self as usize]
    }

    pub fn title(self) -> &'static str {
        let (tr, en) = [
            ("Sonraki teklifi seç", "Pick the next offer"),
            ("Önceki teklifi seç", "Pick the previous offer"),
            ("Seçili oyuncuyu davet et", "Invite the picked player"),
            ("Seçili oyuncuyla trade aç", "Open trade with the picked player"),
            ("Vedalaş: ilk basış teşekkür, ikincisi partiyi bitirir", "Goodbye: first press thanks, second ends the party"),
        ][self as usize];
        t(tr, en)
    }
}

/// The offer the player is saying goodbye to and how many lines were sent.
static GOODBYE: Mutex<(u64, u32)> = Mutex::new((0, 0));

fn goodbyes(id: u64) -> u32 {
    let g = GOODBYE.lock().unwrap_or_else(|e| e.into_inner());
    if g.0 == id { g.1 } else { 0 }
}

pub fn thanked(id: u64) -> bool {
    goodbyes(id) == 1
}

pub fn said_goodbye(id: u64) -> bool {
    goodbyes(id) >= 2
}

pub fn note_goodbye(id: u64) {
    let n = goodbyes(id) + 1;
    *GOODBYE.lock().unwrap_or_else(|e| e.into_inner()) = (id, n);
}

/// "2 sn" for new offers, then as elsewhere.
pub fn age(o: &Trade) -> String {
    match (crate::window::local_time() - o.at).max(0) {
        s if s < 60 => tf!("{s} sn", "{s} s"),
        s => crate::ui::kit::since(s as u64),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn offer(player: &str, item: &str, price: &str) -> Trade {
        let mut t = crate::log::Tracker::default();
        t.line(&format!("2026/12/21 10:00:00 1 a [INFO Client 1] @From {player}: Hi, I would like to buy your {item} listed for {price} in Standard"));
        t.trades.remove(0)
    }

    #[test]
    fn a_lower_offer_is_understood() {
        let h = |said: &str| haggle("3 divine", said, None);
        let div = |n: f64| Some((n, "divine".to_string()));
        assert_eq!([h("can you do 2.5?"), h("2,5 olur mu"), h("2 div?"), h("would you take 2d")], [div(2.5), div(2.5), div(2.0), div(2.0)]);
        // Not less, not a price, or more than one number.
        for said in ["4 div?", "3 div ok", "in 2 min", "t15 map?", "1 map left", "2nd tab", "hi", "1 or 2 div", "2 more?"] {
            assert_eq!(h(said), None, "{said}");
        }
        assert_eq!(haggle("", "2 div", None), None);
        assert_eq!(haggle("1500 exalted", "1.000 ex?", None), Some((1000.0, "exalted".into())));
        // Another currency can only be compared by its rate.
        assert_eq!(h("200 ex?"), None);
    }

    #[test]
    fn templates_take_both_languages() {
        let o = offer("Ada", "Grim {player} Ring", "3 divine");
        assert_eq!(fill("@{oyuncu} {esya} = {fiyat}", &o).unwrap(), "@Ada Grim {player} Ring = 3 divine");
        assert_eq!(fill("@{player} {item} {x} {price}", &o).unwrap(), "@Ada Grim {player} Ring {x} 3 divine");
        assert!(fill("@{player} {message}", &o).unwrap().starts_with("@Ada Hi, I would like"));
        for i in [true, false] {
            for a in first(i) {
                assert!(fill(&a.metin, &o).is_ok_and(|l| !l.is_empty() && l.chars().count() < 450), "{}", a.ad);
            }
        }
    }

    #[test]
    fn only_real_names_reach_the_chat() {
        assert!(safe("빛나는용사") && safe("Ada_1"));
        for bad in ["", "a b", "a\n/exit", "@a", "/x"] {
            assert!(!safe(bad), "{bad:?}");
        }
        let o = Trade { player: "a\n/exit".into(), ..offer("A", "x", "1 divine") };
        assert!(fill("/kick {player}", &o).is_err() && fill("/leave", &o).is_ok());
    }

    #[test]
    fn prices_are_read() {
        let p = |s: &str| price(s).map(|(n, c)| format!("{n} {c}"));
        assert_eq!(p("1.5 divine").as_deref(), Some("1.5 divine"));
        assert_eq!(p("900 Exalted Orb").as_deref(), Some("900 exalted"));
        assert_eq!(p("~b/o 2 div").as_deref(), Some("2 divine"));
        assert_eq!(p("3 Regal Orb").as_deref(), Some("3 Regal Orb"));
        assert_eq!((p(""), p("bedava"), p("x divine")), (None, None, None));
    }

    #[test]
    fn the_highest_reached_limit_decides_the_sound() {
        let r = |sinir: f64, birim: &str, ses: &str| Rule { sinir, birim: birim.into(), ses: ses.into() };
        let d = Deals { kurallar: vec![r(1.0, "divine", "a"), r(50.0, "exalted", "b"), r(10.0, "divine", "c")], ..Default::default() };
        let m = Market::sample("Regal Orb", 200.0);
        let s = |p: &str| d.sound_for(p, Some(&m)).to_string();
        assert_eq!([s("5 exalted"), s("60 exalted"), s("250 exalted"), s("12 divine"), s("")], ["can", "b", "a", "c", "can"]);
        assert_eq!(d.sound_for("60 exalted", None), "b");
        assert_eq!(d.sound_for("2 divine", None), "a");
    }

    #[test]
    fn only_discord_is_written_to() {
        assert!(webhook("https://discord.com/api/webhooks/123/ab-C_d"));
        for bad in ["", "http://discord.com/api/webhooks/1/a", "https://discord.com.evil.com/api/webhooks/1/a", "https://discord.com/api/webhooks/1/a/../../x", "https://discord.com/api/webhooks/x/a", "https://discord.com/api/webhooks/1/"] {
            assert!(!webhook(bad), "{bad}");
        }
    }
}
