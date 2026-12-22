//! Zamanın nerede geçtiği: günlükteki bölge değişimlerinden harita, hideout, kasaba, trial ve
//! hikâye süreleri ile perde süreleri.

use std::collections::VecDeque;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Kind {
    Map,
    Hideout,
    Town,
    Trial,
    Campaign,
    Other,
}

impl Kind {
    pub const ALL: [Kind; 6] = [Kind::Map, Kind::Hideout, Kind::Town, Kind::Trial, Kind::Campaign, Kind::Other];

    /// By the area's code, its letter in the game data and its level.
    pub fn of(code: &str, letter: char, level: u32) -> Kind {
        let trial = ["Sanctum_", "G2_13", "G3_10", "G4_4_3", "Ultimatum", "Trial"];
        match letter {
            _ if trial.iter().any(|t| code == *t || (!t.starts_with('G') && code.starts_with(t))) || code.starts_with("G3_10_") => Kind::Trial,
            'h' => Kind::Hideout,
            't' => Kind::Town,
            'c' => Kind::Campaign,
            'm' => Kind::Map,
            'o' if level >= 65 => Kind::Map,
            _ => Kind::Other,
        }
    }
}

/// One uninterrupted stay in one kind of place.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Visit {
    /// Local time in seconds, as the log writes it.
    pub at: i64,
    pub secs: i64,
    pub kind: Kind,
    /// Act of a campaign area or town, else 0.
    pub act: u8,
    /// A new character's first area: the acts are counted from here.
    pub fresh: bool,
}

impl Visit {
    pub fn end(&self) -> i64 {
        self.at + self.secs
    }
}

const KEEP: usize = 6000;
/// A pause this long starts a new session.
pub const PAUSE: i64 = 2 * 3600;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Visits {
    pub list: VecDeque<Visit>,
    /// The last entry is still going on.
    pub open: bool,
    /// The game says the player is away.
    pub afk: bool,
}

fn act_of(code: &str) -> u8 {
    let mut c = code.chars();
    match (c.next(), c.next().and_then(|c| c.to_digit(10)), c.next()) {
        (Some('G'), Some(a @ 1..=6), Some('_')) => a as u8,
        _ => 0,
    }
}

impl Visits {
    pub fn enter(&mut self, at: i64, code: &str, letter: char, level: u32) {
        self.close(at);
        let v = Visit { at, secs: 0, kind: Kind::of(code, letter, level), act: act_of(code), fresh: code == "G1_1" };
        self.afk = false;
        self.push(v);
    }

    fn push(&mut self, v: Visit) {
        self.open = true;
        // The next area of the same kind goes on with the same stay.
        if let Some(l) = self.list.back() {
            if (l.kind, l.act) == (v.kind, v.act) && l.end() == v.at && !v.fresh {
                return;
            }
        }
        if self.list.len() == KEEP {
            self.list.pop_front();
        }
        self.list.push_back(v);
    }

    /// The stay ends: another area, the game closed or the player went away.
    pub fn close(&mut self, at: i64) {
        if std::mem::take(&mut self.open) {
            if let Some(l) = self.list.back_mut() {
                l.secs = (at - l.at).max(l.secs);
            }
        }
    }

    pub fn away(&mut self, last: i64) {
        self.close(last);
        self.afk = true;
    }

    pub fn back(&mut self, at: i64) {
        if std::mem::take(&mut self.afk) {
            if let Some(l) = self.list.back().copied() {
                self.push(Visit { at, secs: 0, fresh: false, ..l });
            }
        }
    }

    /// All stays, the open one counted up to `now`.
    pub fn until(&self, now: i64) -> Vec<Visit> {
        let mut all: Vec<Visit> = self.list.iter().copied().collect();
        if let Some(l) = all.last_mut().filter(|_| self.open) {
            l.secs = (now - l.at).max(l.secs);
        }
        all
    }
}

/// When the latest session began; a long pause starts a new one.
pub fn session_start(all: &[Visit]) -> Option<i64> {
    let mut start = all.last()?.at;
    for w in all.windows(2).rev() {
        if w[1].at - w[0].end() >= PAUSE {
            break;
        }
        start = w[0].at;
    }
    Some(start)
}

/// Seconds in each kind of place since `from`, in the order of `Kind::ALL`.
pub fn spent(all: &[Visit], from: i64) -> [i64; 6] {
    let mut out = [0; 6];
    for v in all {
        out[v.kind as usize] += (v.end() - v.at.max(from)).max(0);
    }
    out
}

/// Seconds played on each day, days counted from 1970.
pub fn by_day(all: &[Visit]) -> std::collections::BTreeMap<i64, i64> {
    let mut out = std::collections::BTreeMap::new();
    for v in all {
        let (mut at, end) = (v.at, v.end());
        while at < end {
            let day = at.div_euclid(86400);
            let to = end.min((day + 1) * 86400);
            *out.entry(day).or_default() += to - at;
            at = to;
        }
    }
    out
}

/// Time in the acts of the latest character, and the best of all.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Acts {
    /// Seconds so far; an act ends with the first step into the next one.
    pub now: [i64; 6],
    /// Acts that were finished by this character.
    pub done: [bool; 6],
    pub best: [Option<i64>; 6],
}

pub fn acts(all: &[Visit]) -> Acts {
    let mut out = Acts::default();
    let mut act = 0usize;
    // Only a character seen from its first area has whole act times.
    let mut counted = false;
    let finish = |out: &mut Acts, a: usize| {
        out.done[a - 1] = true;
        let t = out.now[a - 1];
        out.best[a - 1] = Some(out.best[a - 1].map_or(t, |b| b.min(t)));
    };
    for v in all {
        if v.fresh {
            (out.now, out.done, act, counted) = ([0; 6], [false; 6], 1, true);
        }
        let here = v.act as usize;
        if counted && here == act + 1 {
            finish(&mut out, act);
            act = here;
        } else if counted && act == 6 && v.kind == Kind::Map {
            finish(&mut out, 6);
            counted = false;
        }
        // Trips back into earlier acts and to the hideout belong to the act being played.
        if counted && act > 0 {
            out.now[act - 1] += v.secs;
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fed(steps: &[(i64, &str, char, u32)], end: i64) -> Vec<Visit> {
        let mut v = Visits::default();
        steps.iter().for_each(|s| v.enter(s.0, s.1, s.2, s.3));
        v.until(end)
    }

    #[test]
    fn kinds() {
        let k = |c: &str, l, n| Kind::of(c, l, n);
        assert_eq!((k("MapForge", 'm', 65), k("HideoutFelled", 'h', 65), k("G1_town", 't', 15)), (Kind::Map, Kind::Hideout, Kind::Town));
        assert_eq!((k("Sanctum_1", 'o', 80), k("G3_10", 'c', 38), k("G3_1", 'c', 33), k("G3_10_Airlock", 'c', 38)), (Kind::Trial, Kind::Trial, Kind::Campaign, Kind::Trial));
        assert_eq!((k("Abyss_Depths1", 'o', 22), k("Abyss_Boss1", 'o', 79)), (Kind::Other, Kind::Map));
        assert_eq!((act_of("G4_town"), act_of("G_login"), act_of("MapX")), (4, 0, 0));
    }

    #[test]
    fn session_sums() {
        let day = 10 * 86400;
        let all = fed(&[(day, "MapForge", 'm', 80), (day + 300, "HideoutFelled", 'h', 65), (day + 360, "MapHive", 'm', 80), (day + 400, "MapHive2", 'm', 80)], day + 500);
        assert_eq!(all.len(), 3);
        assert_eq!(session_start(&all), Some(day));
        assert_eq!(spent(&all, day)[..3], [440, 60, 0]);
        // From the middle of the first map on.
        assert_eq!(spent(&all, day + 100)[0], 340);
        let mut v = Visits::default();
        v.enter(0, "MapForge", 'm', 80);
        v.close(100);
        v.enter(100 + PAUSE, "MapForge", 'm', 80);
        assert_eq!(session_start(&v.until(200 + PAUSE)), Some(100 + PAUSE));
    }

    #[test]
    fn away_does_not_count() {
        let mut v = Visits::default();
        v.enter(0, "HideoutFelled", 'h', 65);
        v.away(60);
        assert!(v.afk && v.until(999)[0].secs == 60);
        v.back(1000);
        assert_eq!(spent(&v.until(1010), 0)[1], 70);
    }

    #[test]
    fn days_are_split_at_midnight() {
        let all = [Visit { at: 86400 - 50, secs: 80, kind: Kind::Map, act: 0, fresh: false }];
        assert_eq!(by_day(&all).into_iter().collect::<Vec<_>>(), [(0, 50), (1, 30)]);
    }

    #[test]
    fn act_times() {
        let one = [(0, "G1_1", 'c', 1), (100, "G1_town", 't', 15), (150, "G2_1", 'c', 16), (400, "G1_town", 't', 15), (420, "G2_town", 't', 32), (500, "G3_1", 'c', 33)];
        let a = acts(&fed(&one, 510));
        assert_eq!((a.now, a.done[..3].to_vec()), ([150, 350, 10, 0, 0, 0], vec![true, true, false]));
        assert_eq!(a.best[..3], [Some(150), Some(350), None]);
        // A second character: its own times, the better ones stay.
        let mut two = one.to_vec();
        two.extend([(1000, "G1_1", 'c', 1), (1090, "G2_1", 'c', 16)]);
        let a = acts(&fed(&two, 1100));
        assert_eq!((a.now[0], a.now[1], a.best[0], a.best[1]), (90, 10, Some(90), Some(350)));
        // Without its start nothing is known.
        assert_eq!(acts(&fed(&[(0, "G2_1", 'c', 16), (9, "G3_1", 'c', 33)], 20)), Acts::default());
    }
}
