//! Ticaret defteri: biten her alışveriş, kazanç ve harcama.

use crate::deals::{divines, price};
use crate::lang::en;
use crate::log::Trade;
use crate::price::Market;
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Entry {
    pub id: u64,
    /// Local time in seconds, as the game's log counts it.
    pub at: i64,
    /// Sold by the player; otherwise bought.
    pub sold: bool,
    pub item: String,
    pub amount: f64,
    /// "divine", "exalted", "chaos" or the name of another currency; empty if no price was named.
    pub currency: String,
    pub player: String,
    pub league: String,
}

impl Entry {
    /// How many of what: "50 Regal Orb" or "50x Regal Orb".
    pub fn goods(&self) -> (u32, &str) {
        let split = self.item.split_once(' ').and_then(|(n, rest)| Some((n.strip_suffix(['x', 'X']).unwrap_or(n).parse().ok().filter(|n| *n > 0)?, rest)));
        split.unwrap_or((1, &self.item))
    }

    pub fn divine(&self, m: Option<&Market>) -> Option<f64> {
        if self.currency.is_empty() { None } else { divines(self.amount, &self.currency, m) }
    }
}

#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
struct Book {
    /// The game's log was read up to here.
    seen: i64,
    entries: Vec<Entry>,
}

#[derive(Default)]
pub struct Ledger {
    file: Option<PathBuf>,
    book: Book,
    /// Rises with every change.
    pub version: u64,
}

/// Earned, spent and how many trades.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Sum {
    pub earned: f64,
    pub spent: f64,
    pub sales: usize,
    pub buys: usize,
    /// Trades whose price has no known value.
    pub unknown: usize,
}

impl Ledger {
    pub fn load(file: PathBuf) -> Ledger {
        let mut book = Book::default();
        if let Ok(b) = std::fs::read(&file) {
            match serde_json::from_slice(&b) {
                Ok(x) => book = x,
                // Years of trades are not thrown away because of one bad byte.
                Err(_) => drop(std::fs::rename(&file, file.with_extension("bozuk.json"))),
            }
        }
        Ledger { file: Some(file), book, version: 1 }
    }

    pub fn entries(&self) -> &[Entry] {
        &self.book.entries
    }

    pub fn seen(&self) -> i64 {
        self.book.seen
    }

    fn changed(&mut self) {
        self.version += 1;
        let Some(file) = &self.file else { return };
        let next = file.with_extension("yeni");
        let write = || -> std::io::Result<()> {
            std::fs::write(&next, serde_json::to_vec(&self.book)?)?;
            std::fs::rename(&next, file)
        };
        if let Err(e) = write() {
            eprintln!("Defter kaydedilemedi: {e}");
        }
    }

    pub fn save_to(&mut self, seen: i64) {
        if seen > self.book.seen {
            self.book.seen = seen;
            self.changed();
        }
    }

    /// Writes down a made trade and gives its number.
    pub fn add(&mut self, t: &Trade, save: bool) -> Option<u64> {
        if let Some(e) = self.book.entries.iter().find(|e| e.at == t.at && e.player == t.player && e.item == t.item) {
            return Some(e.id);
        }
        let (amount, currency) = price(&t.price).unwrap_or_default();
        let e = Entry { id: 0, at: t.at, sold: t.incoming, item: t.item.clone(), amount, currency, player: t.player.clone(), league: t.league.clone() };
        let id = self.put(e, false);
        self.book.seen = self.book.seen.max(t.at);
        if save {
            self.changed();
        }
        Some(id)
    }

    /// Adds an entry (number 0) or replaces the one with its number.
    pub fn put(&mut self, mut e: Entry, save: bool) -> u64 {
        if e.id == 0 {
            e.id = self.book.entries.iter().map(|e| e.id).max().unwrap_or(0) + 1;
        }
        let id = e.id;
        self.book.entries.retain(|o| o.id != id);
        self.book.entries.push(e);
        self.book.entries.sort_by_key(|e| (e.at, e.id));
        if save {
            self.changed();
        }
        id
    }

    pub fn remove(&mut self, id: u64) {
        self.book.entries.retain(|e| e.id != id);
        self.changed();
    }

    /// A table for spreadsheets, written the way the chosen language's Excel reads it.
    pub fn csv(&self, m: Option<&Market>) -> String {
        let (sep, point) = if en() { (',', ".") } else { (';', ",") };
        let n = |v: f64| format!("{}", (v * 1000.0).round() / 1000.0).replace('.', point);
        let word = |s: &str| {
            // A name must not become a formula.
            let s = if s.starts_with(['=', '+', '-', '@']) { format!("'{s}") } else { s.to_string() };
            format!("\"{}\"", s.replace('"', "\"\""))
        };
        let head = if en() { ["Date", "Time", "Type", "Item", "Count", "Price", "Currency", "Divine", "Player", "League"] } else { ["Tarih", "Saat", "Tür", "Eşya", "Adet", "Fiyat", "Birim", "Divine", "Oyuncu", "Lig"] };
        let mut out = format!("\u{feff}{}\r\n", head.join(&sep.to_string()));
        for e in &self.book.entries {
            let (y, mo, d) = date(e.at);
            let s = e.at.rem_euclid(86400);
            let kind = match (e.sold, en()) {
                (true, true) => "sold",
                (false, true) => "bought",
                (true, false) => "satış",
                _ => "alış",
            };
            let cells = [
                format!("{y}-{mo:02}-{d:02}"),
                format!("{:02}:{:02}", s / 3600, s / 60 % 60),
                kind.into(),
                word(e.goods().1),
                e.goods().0.to_string(),
                n(e.amount),
                word(&e.currency),
                e.divine(m).map_or(String::new(), n),
                word(&e.player),
                word(&e.league),
            ];
            out += &(cells.join(&sep.to_string()) + "\r\n");
        }
        out
    }
}

/// Year, month and day of a local time.
pub fn date(local: i64) -> (i64, usize, i64) {
    let (d, m, y) = crate::ui::kit::day_of(local);
    (y, m, d)
}

pub fn sum<'a>(all: impl Iterator<Item = &'a Entry>, m: Option<&Market>) -> Sum {
    all.fold(Sum::default(), |mut s, e| {
        let v = e.divine(m);
        s.unknown += usize::from(v.is_none());
        if e.sold {
            s.earned += v.unwrap_or(0.0);
            s.sales += 1;
        } else {
            s.spent += v.unwrap_or(0.0);
            s.buys += 1;
        }
        s
    })
}

/// One sum per day, the last one being today.
pub fn days(all: &[Entry], n: usize, now: i64, m: Option<&Market>) -> Vec<Sum> {
    let today = now.div_euclid(86400);
    (0..n as i64).rev().map(|back| sum(all.iter().filter(|e| e.at.div_euclid(86400) == today - back), m)).collect()
}

/// Every player with what they paid and got, the biggest turnover first.
pub fn players<'a>(all: impl Iterator<Item = &'a Entry>, m: Option<&Market>) -> Vec<(String, Sum)> {
    let mut by: std::collections::BTreeMap<&str, Vec<&Entry>> = Default::default();
    for e in all {
        by.entry(&e.player).or_default().push(e);
    }
    let mut out: Vec<(String, Sum)> = by.into_iter().map(|(p, l)| (p.to_string(), sum(l.into_iter(), m))).collect();
    out.sort_by(|a, b| (b.1.earned + b.1.spent).total_cmp(&(a.1.earned + a.1.spent)));
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn e(at: i64, sold: bool, amount: f64, currency: &str, player: &str) -> Entry {
        Entry { id: 0, at, sold, item: "=X \"y\"".into(), amount, currency: currency.into(), player: player.into(), league: "Standard".into() }
    }

    #[test]
    fn adds_up() {
        let m = Market::sample("Regal Orb", 200.0);
        let day = 86400;
        let mut l = Ledger::default();
        for x in [e(10 * day + 5, true, 2.0, "divine", "A"), e(10 * day + 9, false, 100.0, "exalted", "B"), e(9 * day, true, 50.0, "exalted", "A"), e(3 * day, true, 1.0, "nedir", "C")] {
            l.put(x, false);
        }
        let s = sum(l.entries().iter(), Some(&m));
        assert_eq!((s.earned, s.spent, s.sales, s.buys, s.unknown), (2.25, 0.5, 3, 1, 1));
        let d = days(l.entries(), 7, 10 * day + 100, Some(&m));
        assert_eq!((d.len(), d[6].earned, d[6].spent, d[5].earned, d[0].sales), (7, 2.0, 0.5, 0.25, 0));
        assert_eq!(players(l.entries().iter(), Some(&m))[0].0, "A");
        assert_eq!(l.entries()[0].at, 3 * day);
        let csv = l.csv(Some(&m));
        assert!(csv.contains("\"'=X \"\"y\"\"\";1;2;\"divine\";2;\"A\"") && csv.lines().count() == 5, "{csv}");
    }

    #[test]
    fn the_count_stands_before_the_name() {
        let goods = |s: &str| {
            let e = Entry { item: s.into(), ..Default::default() };
            (e.goods().0, e.goods().1.to_string())
        };
        assert_eq!([goods("50 Regal Orb"), goods("1000x Regal Orb"), goods("Doom Edge Gold Ring")], [(50, "Regal Orb".into()), (1000, "Regal Orb".into()), (1, "Doom Edge Gold Ring".into())]);
        assert_eq!([goods("0 Orb").0, goods("5").0, goods("").0], [1, 1, 1]);
    }

    #[test]
    fn a_trade_is_written_once_and_survives_a_restart() {
        let f = std::env::temp_dir().join(format!("stash-fiyat-defter-{}.json", std::process::id()));
        let _ = std::fs::remove_file(&f);
        let mut t = crate::log::Tracker::default();
        t.line("2026/12/21 10:00:00 1 a [INFO Client 1] @From Ada: Hi, I would like to buy your Ring listed for 3 divine in Standard");
        let mut l = Ledger::load(f.clone());
        let a = l.add(&t.trades[0], true).unwrap();
        assert_eq!(l.add(&t.trades[0], true), Some(a));
        let l = Ledger::load(f.clone());
        assert_eq!((l.entries().len(), l.entries()[0].amount, l.seen()), (1, 3.0, t.now));
        std::fs::remove_file(f).unwrap();
    }
}
