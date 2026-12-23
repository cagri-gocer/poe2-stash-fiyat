//! Stash'in bu oturumdaki artışı ve saatlik hızı.

use crate::app::Worth;
use crate::ui::kit::to_local;
use crate::visits::{session_start, spent, Visit};

/// Less play than this between two counts says nothing about an hour.
const LEAST: i64 = 30 * 60;

/// How long before a span of time a count may lie to stand for its start, and how much of that may
/// have been played.
const BEFORE: (i64, i64) = (12 * 3600, 10 * 60);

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

/// What changed between two counts. A tab only one of them has seen came or went as a whole, which is
/// no gain and no loss.
fn change(old: &Worth, new: &Worth) -> f64 {
    // Counted in another way: what changed cannot be told.
    if old.rule != new.rule {
        return 0.0;
    }
    if old.tabs.is_empty() || new.tabs.is_empty() {
        return new.divine - old.divine;
    }
    let both = |a: &Worth, b: &Worth| a.tabs.iter().filter(|t| b.tabs.iter().any(|o| o.0 == t.0)).map(|t| t.1).sum::<f64>();
    both(new, old) - both(old, new)
}

/// The counts of one league as local time and divine, oldest first. The last is as it was counted; those
/// before differ from it by what really changed, so that any two can be set against each other.
pub fn counts(all: &[Worth], league: &str) -> Vec<(i64, f64)> {
    let own: Vec<&Worth> = all.iter().filter(|w| w.league == league).collect();
    let Some(last) = own.last() else { return vec![] };
    let mut v = last.divine;
    let mut out = vec![(to_local(last.at), v)];
    for w in own.windows(2).rev() {
        v -= change(w[0], w[1]);
        out.push((to_local(w[0].at), v));
    }
    out.reverse();
    out
}

/// Change of the stash from the first count in a span of time to the last in it; `None` for fewer than two.
pub fn gain(counts: &[(i64, f64)], from: i64, to: i64) -> Option<f64> {
    ends(counts, from, to).map(|(a, b)| b.1 - a.1)
}

type Count = (i64, f64);

fn ends(counts: &[Count], from: i64, to: i64) -> Option<(Count, Count)> {
    let mut own = counts.iter().filter(|w| (from..=to).contains(&w.0));
    Some((*own.next()?, *own.next_back()?))
}

/// Why [`since`] has no answer: how many counts there are from then on, and the seconds played between
/// the first and the last of them.
pub fn missing(worth: &[(i64, f64)], visits: &[Visit], from: i64) -> (usize, i64) {
    let own: Vec<i64> = worth.iter().map(|w| w.0).filter(|t| *t >= from).collect();
    let played = |from| spent(visits, from).iter().sum::<i64>();
    let secs = own.first().zip(own.last()).map_or(0, |(a, b)| played(*a) - played(*b));
    (own.len(), secs)
}

/// How the stash grew in the latest session, see [`since`].
pub fn session(worth: &[(i64, f64)], visits: &[Visit]) -> Option<Pace> {
    since(worth, visits, session_start(visits)?)
}

/// How the stash grew from a moment on, for each hour played. `worth` holds the counts of one league as
/// local time and divine, oldest first. Those from before the first known visit are left out: how long
/// was played after them is not known.
pub fn since(worth: &[(i64, f64)], visits: &[Visit], from: i64) -> Option<Pace> {
    let (start, end) = (visits.first()?.at.max(from), visits.last()?.end());
    let played = |from| spent(visits, from).iter().sum::<i64>();
    let between = |from| {
        let (first, last) = ends(worth, from, end)?;
        let secs = played(first.0) - played(last.0);
        (secs >= LEAST).then_some(Pace { gain: last.1 - first.1, secs })
    };
    // Counted once in this time: a count shortly before that nearly nothing was played after shows how
    // things stood at its start.
    let near = visits.first()?.at.max(start.saturating_sub(BEFORE.0))..start;
    let before = || worth.iter().rev().find(|w| near.contains(&w.0)).filter(|w| played(w.0) - played(start) <= BEFORE.1);
    between(start).or_else(|| between(before()?.0))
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
    fn tabs_that_come_and_go_are_no_gain() {
        let w = |at: u64, league: &str, tabs: &[(&str, f64)]| Worth { at, league: league.into(), divine: tabs.iter().map(|t| t.1).sum(), items: 1, exalted: 300.0, rule: 0, tabs: tabs.iter().map(|t| (t.0.to_string(), t.1)).collect() };
        let old = Worth { divine: 9.0, ..w(1, "A", &[]) };
        let all = [old, w(2, "A", &[("x", 10.0)]), w(3, "B", &[("x", 99.0)]), w(4, "A", &[("x", 12.0), ("y", 20.0)]), w(5, "A", &[("y", 21.0)])];
        let c = counts(&all, "A");
        assert_eq!(c.iter().map(|c| c.1).collect::<Vec<_>>(), [17.0, 18.0, 20.0, 21.0]);
        assert_eq!(c.iter().map(|x| x.0 - c[0].0).collect::<Vec<_>>(), [0, 1, 3, 4]);
        // A new way of counting is neither, and growth goes on from there.
        let new = Worth { rule: 1, ..w(6, "A", &[("y", 5.0)]) };
        let next = Worth { rule: 1, ..w(7, "A", &[("y", 6.0)]) };
        let both = counts(&[all[3].clone(), all[4].clone(), new, next], "A");
        assert_eq!(both.iter().map(|c| c.1).collect::<Vec<_>>(), [4.0, 5.0, 5.0, 6.0]);
        assert_eq!((gain(&c, c[1].0, c[3].0), gain(&c, c[3].0, i64::MAX), counts(&all, "C")), (Some(3.0), None, vec![]));
    }

    #[test]
    fn a_week_counts_only_the_hours_played() {
        // Two evenings of three hours; the days between them are no play.
        let two = [stay(100 * H, 3 * H), stay(200 * H, 3 * H)];
        let worth = [(50 * H, 1.0), (101 * H, 10.0), (103 * H, 14.0), (201 * H, 15.0), (203 * H, 20.0)];
        assert_eq!(since(&worth, &two, 99 * H), Some(Pace { gain: 10.0, secs: 5 * H }));
        // Everything: not the count from before the log begins.
        assert_eq!(since(&worth, &two, i64::MIN), since(&worth, &two, 99 * H));
        assert_eq!(since(&worth, &two, 200 * H), session(&worth, &two));
        assert_eq!(session(&worth, &two), Some(Pace { gain: 5.0, secs: 2 * H }));
        assert_eq!((since(&worth, &two, 203 * H), since(&worth, &[], 0)), (None, None));
    }

    #[test]
    fn too_little_to_go_by_gives_nothing() {
        let one = [stay(100 * H, 4 * H)];
        assert_eq!(session(&[(101 * H, 10.0)], &one), None);
        assert_eq!(session(&[(101 * H, 10.0), (101 * H + 29 * 60, 14.0)], &one), None);
        assert!(session(&[(101 * H, 10.0), (101 * H + 30 * 60, 14.0)], &one).is_some());
        // The end of the evening before stands for the morning's start, unless it is long ago.
        let days = [stay(90 * H, 2 * H), stay(100 * H, 2 * H), stay(130 * H, 2 * H)];
        assert_eq!(session(&[(92 * H - 300, 10.0), (101 * H, 14.0)], &days[..2]), Some(Pace { gain: 4.0, secs: H + 300 }));
        assert_eq!(session(&[(102 * H, 10.0), (131 * H, 14.0)], &days), None);
        assert_eq!(missing(&[(92 * H, 1.0), (101 * H, 1.0), (101 * H + 600, 1.0)], &days, 100 * H), (2, 600));
        // Counted before the session or after it.
        assert_eq!(session(&[(99 * H, 10.0), (103 * H, 14.0)], &one), None);
        assert_eq!(session(&[(101 * H, 10.0), (105 * H, 14.0)], &one), None);
        // An earlier session.
        let two = [stay(90 * H, 2 * H), stay(100 * H, 4 * H)];
        assert_eq!(session(&[(91 * H, 10.0), (103 * H, 14.0)], &two), None);
        assert_eq!(session(&[(101 * H, 10.0), (103 * H, 14.0)], &[]), None);
    }
}
