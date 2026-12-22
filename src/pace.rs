//! Stash'in bu oturumdaki artışı ve saatlik hızı.

use crate::visits::{session_start, spent, Visit};

/// Less play than this between two counts says nothing about an hour.
const LEAST: i64 = 30 * 60;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pace {
    /// Change of the stash in divine between the first and the last count of the session.
    pub gain: f64,
    /// Time played between those very counts.
    pub secs: i64,
}

impl Pace {
    pub fn hourly(&self) -> f64 {
        self.gain * 3600.0 / self.secs as f64
    }
}

/// How the stash grew in the latest session. `worth` holds the counts of one league as local time and
/// divine, oldest first; only those made during the session count.
pub fn session(worth: &[(i64, f64)], visits: &[Visit]) -> Option<Pace> {
    let (start, end) = (session_start(visits)?, visits.last()?.end());
    let mut own = worth.iter().filter(|w| (start..=end).contains(&w.0));
    let (first, last) = (own.next()?, own.next_back()?);
    let played = |from| spent(visits, from).iter().sum::<i64>();
    let secs = played(first.0) - played(last.0);
    (secs >= LEAST).then_some(Pace { gain: last.1 - first.1, secs })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::visits::Kind;

    const H: i64 = 3600;

    fn stay(at: i64, secs: i64) -> Visit {
        Visit { at, secs, kind: Kind::Map, act: 0, fresh: false }
    }

    #[test]
    fn growth_is_set_against_the_time_played() {
        let one = [stay(100 * H, 4 * H)];
        let p = session(&[(101 * H, 10.0), (102 * H, 11.0), (103 * H, 14.0)], &one).unwrap();
        assert_eq!((p.gain, p.secs, p.hourly()), (4.0, 2 * H, 2.0));
        // An hour away from the game in between is no play.
        let two = [stay(100 * H, 2 * H), stay(103 * H, H)];
        assert_eq!(session(&[(101 * H, 10.0), (104 * H, 14.0)], &two).unwrap().secs, 2 * H);
        assert_eq!(session(&[(101 * H, 10.0), (103 * H, 7.0)], &one).unwrap().hourly(), -1.5);
    }

    #[test]
    fn too_little_to_go_by_gives_nothing() {
        let one = [stay(100 * H, 4 * H)];
        assert_eq!(session(&[(101 * H, 10.0)], &one), None);
        assert_eq!(session(&[(101 * H, 10.0), (101 * H + 29 * 60, 14.0)], &one), None);
        assert!(session(&[(101 * H, 10.0), (101 * H + 30 * 60, 14.0)], &one).is_some());
        // Counted before the session or after it.
        assert_eq!(session(&[(99 * H, 10.0), (103 * H, 14.0)], &one), None);
        assert_eq!(session(&[(101 * H, 10.0), (105 * H, 14.0)], &one), None);
        // An earlier session.
        let two = [stay(90 * H, 2 * H), stay(100 * H, 4 * H)];
        assert_eq!(session(&[(91 * H, 10.0), (103 * H, 14.0)], &two), None);
        assert_eq!(session(&[(101 * H, 10.0), (103 * H, 14.0)], &[]), None);
    }
}
