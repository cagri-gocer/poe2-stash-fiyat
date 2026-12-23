//! Oyunun kendi günlüğü (logs/Client.txt): harita süreleri, ölümler, seviye ve ticaret mesajları.
//! Yalnızca okunur.

use crate::data;
use std::collections::{BTreeMap, HashSet, VecDeque};
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};

/// Days since 1970 of a calendar date.
pub fn days(y: i64, m: i64, d: i64) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + d - 1;
    era * 146097 + yoe * 365 + yoe / 4 - yoe / 100 + doy - 719468
}

/// One visited map; leaving to the hideout and coming back continues the same run.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Run {
    pub code: String,
    pub name: String,
    pub level: u32,
    seed: String,
    /// Local time in seconds, as the log writes it.
    pub start: i64,
    pub secs: i64,
    pub deaths: u32,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Zone {
    pub code: String,
    pub name: String,
    pub level: u32,
    pub kind: String,
    pub since: i64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Trade {
    pub id: u64,
    pub at: i64,
    pub incoming: bool,
    pub player: String,
    pub item: String,
    pub price: String,
    pub league: String,
    pub tab: Option<String>,
    /// Column and row in the tab, from 1.
    pub place: Option<(u32, u32)>,
    /// Anything the buyer added.
    pub note: String,
    /// Later whispers from the same player.
    pub messages: Vec<String>,
    /// The player entered our area.
    pub here: bool,
    pub done: bool,
    /// The whisper as it was written.
    pub text: String,
    /// Its line in the ledger, once the trade was made.
    pub saved: Option<u64>,
    /// When it was closed, 0 while it is open.
    pub ended: i64,
}

/// Open offers before finished ones, newest first.
pub fn order(all: &[Trade]) -> Vec<&Trade> {
    let mut v: Vec<&Trade> = all.iter().collect();
    v.sort_by_key(|t| (t.done, std::cmp::Reverse((t.at, t.id))));
    v
}

#[derive(Default)]
pub struct Tracker {
    /// Where the time went.
    pub visits: crate::visits::Visits,
    pub zone: Option<Zone>,
    pub runs: VecDeque<Run>,
    pub trades: Vec<Trade>,
    /// Own characters and their last known level.
    pub characters: BTreeMap<String, (String, u32)>,
    pub last_whisper: Option<String>,
    /// The game answers for the player because nobody is there.
    pub afk: bool,
    /// Offers just closed by the game's own "Trade accepted.", until someone takes them.
    pub accepted: Vec<Trade>,
    /// Buyers who just came in, until someone takes them.
    pub arrived: Vec<Trade>,
    /// The offer the shortcuts work on, if the player picked one.
    picked: Option<u64>,
    /// Whispers that are not trade offers, newest last: time, player, text.
    pub whispers: VecDeque<(i64, String, String)>,
    pub now: i64,
    /// Deaths of our own characters since the start, wherever they happened.
    pub died: u64,
    current: Option<usize>,
    entered: i64,
    /// The map left standing while the player is away.
    away: Option<usize>,
    others: HashSet<String>,
    next_id: u64,
    /// Rises with every change, so views know when to redraw.
    pub version: u64,
}

const KEEP_RUNS: usize = 2000;
const SESSION_GAP: i64 = 2 * 3600;
/// Shorter visits are misclicks, not maps.
const SHORTEST: i64 = 20;

fn between<'a>(s: &'a str, a: &str, b: &str) -> Option<&'a str> {
    let s = &s[s.find(a)? + a.len()..];
    Some(&s[..s.find(b)?])
}

/// "Hi, I would like to buy your X listed for 1 exalted in League (stash tab "T"; position: left 6, top 1) note"
pub fn parse_offer(text: &str) -> Option<Trade> {
    let rest = ["Hi, I would like to buy your ", "Hi, I'd like to buy your "].iter().find_map(|p| text.strip_prefix(p))?;
    let (head, tail) = match rest.find(" (stash tab \"") {
        Some(i) => (&rest[..i], &rest[i..]),
        None => (rest, ""),
    };
    let (goods, league) = head.rsplit_once(" in ")?;
    let split = goods.split_once(" listed for ").or_else(|| goods.split_once(" for my "));
    let (item, price) = split.unwrap_or((goods, ""));
    let number = |a: &str| -> Option<u32> {
        let s = &tail[tail.find(a)? + a.len()..];
        s.chars().take_while(char::is_ascii_digit).collect::<String>().parse().ok()
    };
    let place = number("left ").zip(number("top "));
    let note = if tail.is_empty() { "" } else { tail.rsplit_once(')').map_or("", |(_, n)| n.trim()) };
    Some(Trade {
        id: 0,
        at: 0,
        incoming: true,
        player: String::new(),
        item: item.trim().into(),
        price: price.trim().into(),
        // A bulk offer has no tab, so anything after the league name is the buyer's own words.
        league: league.trim_end_matches('.').into(),
        tab: between(tail, "stash tab \"", "\"; position").map(String::from),
        place,
        note: note.into(),
        messages: vec![],
        here: false,
        done: false,
        text: text.into(),
        saved: None,
        ended: 0,
    })
}

/// "<GUILD> Name" -> "Name"
fn player(s: &str) -> &str {
    s.rsplit_once("> ").map_or(s, |(_, n)| n).trim()
}

impl Tracker {
    fn stamp(line: &str) -> Option<i64> {
        let b = line.as_bytes();
        if b.len() < 20 || b[4] != b'/' || b[13] != b':' {
            return None;
        }
        let n = |a: usize, b: usize| line.get(a..b)?.parse::<i64>().ok();
        Some(days(n(0, 4)?, n(5, 7)?, n(8, 10)?) * 86400 + n(11, 13)? * 3600 + n(14, 16)? * 60 + n(17, 19)?)
    }

    /// Adds the time spent since entering the area to the running map.
    fn leave(&mut self, at: i64) {
        if let Some(r) = self.current.take().and_then(|i| self.runs.get_mut(i)) {
            r.secs += (at - self.entered).max(0);
        }
    }

    fn enter(&mut self, at: i64, level: u32, code: &str, seed: &str) {
        self.leave(at);
        self.away = None;
        let area = data::area(code);
        let kind = area.as_ref().map_or(if code.contains("Hideout") { 'h' } else { 'o' }, |a| a.kind);
        let name = area.map_or(code, |a| a.name).to_string();
        if kind == 'm' || (kind == 'o' && level >= 65) {
            let from = self.runs.len().saturating_sub(12);
            let known = (from..self.runs.len()).find(|&i| self.runs[i].seed == seed && self.runs[i].code == code);
            self.current = Some(known.unwrap_or_else(|| {
                if self.runs.len() == KEEP_RUNS {
                    self.runs.pop_front();
                }
                self.runs.push_back(Run { code: code.into(), name: name.clone(), level, seed: seed.into(), start: at, secs: 0, deaths: 0 });
                self.runs.len() - 1
            }));
        }
        self.entered = at;
        self.visits.enter(at, code, kind, level);
        for t in &mut self.trades {
            t.here = false;
        }
        self.zone = Some(Zone { code: code.into(), name, level, kind: kind.to_string(), since: at });
    }

    /// Seconds since the log last wrote something; the game is silent while nothing happens.
    pub fn quiet(&self) -> i64 {
        (crate::window::local_time() - self.now).max(0)
    }

    /// Maps of the sitting still going on and the seconds since it began. A break of two hours ends it.
    pub fn session(&self) -> (usize, i64) {
        let running = self.running();
        let (mut n, mut start, mut next) = (0, self.now, self.now);
        for (i, r) in self.runs.iter().enumerate().rev() {
            let secs = running.filter(|(c, _)| *c == i).map_or(r.secs, |(_, s)| s);
            if next - (r.start + secs) >= SESSION_GAP {
                break;
            }
            (start, next) = (r.start, r.start);
            n += usize::from(secs >= SHORTEST);
        }
        (n, self.now - start)
    }

    /// Seconds in the current map including the visit still going on.
    pub fn running(&self) -> Option<(usize, i64)> {
        let i = self.current?;
        Some((i, self.runs.get(i)?.secs + (self.now - self.entered).max(0)))
    }

    /// Takes one line; `true` if it was a new incoming offer.
    pub fn line(&mut self, line: &str) -> bool {
        if line.contains("LOG FILE OPENING") {
            self.leave(self.now);
            self.visits.close(self.now);
            self.visits.afk = false;
            self.away = None;
            self.zone = None;
            self.afk = false;
            return false;
        }
        let Some(at) = Self::stamp(line) else { return false };
        let before = std::mem::replace(&mut self.now, at);
        let Some((_, body)) = line.split_once("] ") else { return false };
        if let Some(r) = body.strip_prefix("Generating level ") {
            let level = r.split(' ').next().and_then(|n| n.parse().ok()).unwrap_or(0);
            if let Some(code) = between(r, "area \"", "\"") {
                self.enter(at, level, code, r.rsplit("seed ").next().unwrap_or("").trim());
                self.version += 1;
            }
            return false;
        }
        // The game says so only after a quarter of an hour, so count up to the last thing that happened.
        if body.starts_with(": AFK mode is now ON") {
            self.afk = true;
            self.away = self.away.or(self.current);
            self.leave(before);
            self.visits.away(before);
            self.version += 1;
            return false;
        }
        if body.starts_with(": AFK mode is now OFF") {
            self.afk = false;
            self.visits.back(at);
            if let Some(i) = self.away.take() {
                (self.current, self.entered) = (Some(i), at);
                self.version += 1;
            }
            return false;
        }
        if let Some(text) = body.strip_prefix(": ") {
            self.system(text.trim_end());
            return false;
        }
        let incoming = body.starts_with("@From ");
        if incoming || body.starts_with("@To ") {
            let Some((who, text)) = body[if incoming { 6 } else { 4 }..].split_once(": ") else { return false };
            return self.whisper(at, incoming, player(who), text.trim());
        }
        false
    }

    fn system(&mut self, text: &str) {
        let mut changed = true;
        if let Some(p) = text.strip_suffix(" has been slain.") {
            let own = self.characters.is_empty() || self.characters.contains_key(p);
            self.died += u64::from(own && !self.others.contains(p));
            if let Some(r) = self.current.filter(|_| own).and_then(|i| self.runs.get_mut(i)) {
                r.deaths += 1;
            }
        } else if let Some((who, level)) = text.split_once(" is now level ") {
            if let (Some((name, class)), Ok(level)) = (who.split_once(" ("), level.trim_end_matches('.').parse()) {
                if !self.others.contains(name) {
                    self.characters.insert(name.into(), (class.trim_end_matches(')').into(), level));
                }
            }
        } else if let Some(p) = text.strip_suffix(" has joined the area.") {
            self.others.insert(p.into());
            self.characters.remove(p);
            for t in self.trades.iter_mut().filter(|t| t.player == p) {
                t.here = true;
                if t.incoming && !t.done && !self.arrived.iter().any(|a| a.player == p) {
                    self.arrived.push(t.clone());
                }
            }
        } else if let Some(p) = text.strip_suffix(" has left the area.") {
            self.trades.iter_mut().filter(|t| t.player == p).for_each(|t| t.here = false);
        } else if text == "Trade accepted." {
            // With exactly one buyer standing here there is no doubt whose trade it was.
            let mut open: Vec<&mut Trade> = self.trades.iter_mut().filter(|t| t.here && !t.done).collect();
            let one = open.windows(2).all(|w| w[0].player == w[1].player);
            if let (true, Some(t)) = (one, open.first_mut()) {
                (t.done, t.ended) = (true, self.now);
                self.accepted.push((*t).clone());
            }
        } else {
            changed = false;
        }
        self.version += changed as u64;
    }

    fn whisper(&mut self, at: i64, incoming: bool, who: &str, text: &str) -> bool {
        self.version += 1;
        if incoming {
            self.last_whisper = Some(who.into());
        }
        if let Some(t) = parse_offer(text) {
            let repeat = self.trades.iter_mut().find(|o| {
                o.player == who && o.item == t.item && o.incoming == incoming && !o.done && o.place == t.place
            });
            if let Some(o) = repeat {
                (o.at, o.price) = (at, t.price);
                return false;
            }
            self.next_id += 1;
            self.trades.push(Trade { id: self.next_id, at, incoming, player: who.into(), ..t });
            if self.trades.len() > 60 {
                self.trades.remove(0);
            }
            return incoming;
        }
        let shown = if incoming { text.to_string() } else { tf!("Sen: {text}", "You: {text}") };
        match self.trades.iter_mut().rev().find(|t| t.player == who && !t.done) {
            Some(t) => t.messages.push(shown),
            None => {
                self.whispers.push_back((at, who.into(), shown));
                if self.whispers.len() > 40 {
                    self.whispers.pop_front();
                }
            }
        }
        false
    }

    /// The open offer the shortcuts work on: the picked one, else the newest.
    pub fn chosen(&self) -> Option<&Trade> {
        let open = |t: &&Trade| !t.done;
        self.trades.iter().filter(open).find(|t| Some(t.id) == self.picked).or_else(|| order(&self.trades).into_iter().find(open))
    }

    pub fn pick(&mut self, id: u64) {
        self.picked = Some(id);
        self.version += 1;
    }

    /// Picks the open offer below (or above) the chosen one, going round at the ends.
    pub fn step(&mut self, down: bool) {
        let open: Vec<u64> = order(&self.trades).into_iter().filter(|t| !t.done).map(|t| t.id).collect();
        let Some(at) = self.chosen().and_then(|c| open.iter().position(|id| *id == c.id)) else { return };
        let n = open.len();
        self.pick(open[if down { at + 1 } else { at + n - 1 } % n]);
    }

    /// Forgets offers from before the program was started.
    fn settle(&mut self) {
        let recent = self.now.max(crate::window::local_time()) - 15 * 60;
        self.arrived.clear();
        self.trades.retain(|t| t.at > recent);
        self.whispers.retain(|w| w.0 > recent);
    }
}

/// Reads what was appended since the last call.
pub struct Tail {
    path: PathBuf,
    at: u64,
    rest: Vec<u8>,
}

/// Older lines are not worth the start-up time.
const HISTORY: u64 = 80 << 20;

impl Tail {
    pub fn open(path: &Path, t: &mut Tracker) -> std::io::Result<Tail> {
        let len = std::fs::metadata(path)?.len();
        let mut tail = Tail { path: path.into(), at: len.saturating_sub(HISTORY), rest: vec![] };
        tail.read(t)?;
        t.settle();
        Ok(tail)
    }

    /// Returns whether a new offer came in.
    pub fn read(&mut self, t: &mut Tracker) -> std::io::Result<bool> {
        let mut f = File::open(&self.path)?;
        let len = f.metadata()?.len();
        if len < self.at {
            (self.at, self.rest) = (0, vec![]); // the file was cleared
        }
        if len == self.at {
            return Ok(false);
        }
        f.seek(SeekFrom::Start(self.at))?;
        self.at += f.take(len - self.at).read_to_end(&mut self.rest)? as u64;
        let end = self.rest.iter().rposition(|b| *b == b'\n').map_or(0, |i| i + 1);
        let mut offer = false;
        for line in self.rest[..end].split(|b| *b == b'\n') {
            offer |= t.line(String::from_utf8_lossy(line).trim_end());
        }
        self.rest.drain(..end);
        Ok(offer)
    }
}

/// The log next to the running game, else in the usual install folders.
pub fn find(saved: Option<&str>) -> Option<PathBuf> {
    let log = |dir: &Path| Some(dir.join("logs").join("Client.txt")).filter(|p| p.exists());
    if let Some(p) = crate::window::trial().and_then(|d| log(&d)) {
        return Some(p);
    }
    if let Some(p) = crate::window::game_folder().and_then(|d| log(&d)) {
        return Some(p);
    }
    if let Some(p) = saved.map(PathBuf::from).filter(|p| p.exists()) {
        return Some(p);
    }
    let programs = std::env::var("ProgramFiles(x86)").unwrap_or_else(|_| "C:\\Program Files (x86)".into());
    let steam = Path::new(&programs).join("Steam");
    let mut dirs = vec![Path::new(&programs).join("Grinding Gear Games").join("Path of Exile 2")];
    let libraries = std::fs::read_to_string(steam.join("steamapps").join("libraryfolders.vdf")).unwrap_or_default();
    let roots = libraries.lines().filter_map(|l| l.trim().strip_prefix("\"path\"")).map(|p| PathBuf::from(p.trim().trim_matches('"').replace("\\\\", "\\")));
    dirs.extend(roots.chain([steam]).map(|r| r.join("steamapps").join("common").join("Path of Exile 2")));
    dirs.iter().find_map(|d| log(d))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn feed(t: &mut Tracker, time: &str, body: &str) -> bool {
        t.line(&format!("2026/12/21 {time} 12999812 3ef23181 [INFO Client 27000] {body}"))
    }

    #[test]
    fn counts_days() {
        assert_eq!((days(1970, 1, 1), days(2000, 3, 1), days(2026, 12, 21)), (0, 11017, 20808));
    }

    #[test]
    fn time_away_does_not_count() {
        let mut t = Tracker::default();
        feed(&mut t, "10:00:00", "Generating level 79 area \"MapPlaza\" with seed 5");
        feed(&mut t, "10:03:00", "[WINDOW] Gained focus");
        feed(&mut t, "10:18:00", ": AFK mode is now ON. Autoreply \"This player is AFK.\"");
        feed(&mut t, "15:00:00", "[WINDOW] Lost focus");
        assert!(t.running().is_none() && t.runs[0].secs == 180);
        feed(&mut t, "15:01:00", ": AFK mode is now OFF.");
        feed(&mut t, "15:02:00", "Generating level 65 area \"HideoutShoreline\" with seed 1");
        assert_eq!(t.runs[0].secs, 240);
    }

    #[test]
    fn a_map_left_for_the_hideout_stays_one_run() {
        let mut t = Tracker::default();
        feed(&mut t, "10:00:00", ": Ben (Duelist) is now level 80");
        feed(&mut t, "10:00:00", "Generating level 79 area \"MapAugury\" with seed 5");
        feed(&mut t, "10:03:00", ": Ben has been slain.");
        feed(&mut t, "10:03:00", ": Baskasi has been slain.");
        feed(&mut t, "10:05:00", "Generating level 65 area \"HideoutShoreline\" with seed 1");
        feed(&mut t, "10:06:00", "Generating level 79 area \"MapAugury\" with seed 5");
        feed(&mut t, "10:06:30", ": 1 Item identified");
        assert_eq!(t.running(), Some((0, 330)));
        feed(&mut t, "10:07:00", "Generating level 79 area \"MapAugury\" with seed 6");
        assert_eq!((t.runs.len(), t.runs[0].secs, t.runs[0].deaths, t.runs[0].name.as_str()), (2, 360, 1, "Augury"));
        // Closing the game ends the visit at the last line written.
        feed(&mut t, "10:09:00", ": x");
        t.line("2026/12/21 18:00:00 ***** LOG FILE OPENING *****");
        assert_eq!((t.runs[1].secs, t.running()), (120, None));
        assert_eq!(t.session(), (2, 540));
        feed(&mut t, "15:00:00", "Generating level 79 area \"MapForge\" with seed 7");
        feed(&mut t, "15:01:00", ": x");
        assert_eq!(t.session(), (1, 60));
    }

    #[test]
    fn offers_are_read_and_followed() {
        let mut t = Tracker::default();
        assert!(feed(&mut t, "10:00:00", "@From <ABC> Alici: Hi, I would like to buy your Plague Core Dedalian Crossbow listed for 1.5 divine in Conquerors of Wraeclast (stash tab \"~b/o 1 div\"; position: left 5, top 9) olur mu"));
        let o = &t.trades[0];
        assert_eq!((o.player.as_str(), o.item.as_str(), o.price.as_str()), ("Alici", "Plague Core Dedalian Crossbow", "1.5 divine"));
        assert_eq!((o.tab.as_deref(), o.place, o.note.as_str(), o.league.as_str()), (Some("~b/o 1 div"), Some((5, 9)), "olur mu", "Conquerors of Wraeclast"));
        assert!(!feed(&mut t, "10:00:30", "@From Alici: hala var mi"));
        assert!(!feed(&mut t, "10:00:40", "@From Dost: selam"));
        feed(&mut t, "10:01:00", ": Alici has joined the area.");
        assert!(t.trades[0].here && t.trades[0].messages == ["hala var mi"] && t.whispers.len() == 1);
        feed(&mut t, "10:02:00", ": Trade accepted.");
        assert!(t.trades[0].done && t.accepted.len() == 1 && t.arrived.len() == 1);
        assert!(!feed(&mut t, "10:03:00", "@To Satici: Hi, I'd like to buy your 5 Divine Orb for my 900 Exalted Orb in Conquerors of Wraeclast."));
        let o = &t.trades[1];
        assert_eq!((o.incoming, o.item.as_str(), o.price.as_str(), o.place), (false, "5 Divine Orb", "900 Exalted Orb", None));
        assert_eq!(t.last_whisper.as_deref(), Some("Dost"));
    }

    #[test]
    fn shortcuts_walk_through_the_open_offers() {
        let mut t = Tracker::default();
        for (i, who) in ["A", "B", "C"].iter().enumerate() {
            feed(&mut t, &format!("10:00:0{i}"), &format!("@From {who}: Hi, I would like to buy your X{who} listed for 1 divine in Standard"));
        }
        let who = |t: &Tracker| t.chosen().map(|t| t.player.clone()).unwrap_or_default();
        assert_eq!(who(&t), "C");
        t.step(true);
        assert_eq!(who(&t), "B");
        t.step(false);
        t.step(false);
        assert_eq!(who(&t), "A");
        // Once it is finished the newest open one is next.
        t.trades[0].done = true;
        assert_eq!(who(&t), "C");
        feed(&mut t, "10:01:00", ": AFK mode is now ON. Autoreply \"x\"");
        assert!(t.afk);
    }

    #[test]
    fn open_offers_come_first() {
        let t = |id: u64, at: i64, done: bool| Trade { id, at, done, ..parse_offer("Hi, I would like to buy your X in Standard").unwrap() };
        let all = [t(1, 10, false), t(2, 40, true), t(3, 30, false), t(4, 30, false)];
        assert_eq!(order(&all).iter().map(|t| t.id).collect::<Vec<_>>(), [4, 3, 1, 2]);
    }

    #[test]
    fn own_deaths_count_anywhere() {
        let mut t = Tracker::default();
        feed(&mut t, "10:00:00", ": Ben (Duelist) is now level 80");
        feed(&mut t, "10:00:01", ": Dost has joined the area.");
        feed(&mut t, "10:00:02", ": Dost has been slain.");
        assert_eq!(t.died, 0);
        feed(&mut t, "10:00:03", ": Ben has been slain.");
        assert_eq!((t.died, t.runs.len()), (1, 0));
    }
}
