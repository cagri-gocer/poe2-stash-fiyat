//! Stash sayımı: birkaç eşyanın ilanlarını tek istekte okur, pahalı olmayanların hepsini okumaz.

use crate::price::{middle, Price};

/// Listings the site hands out for one request, whatever searches they come from.
pub const FULL: usize = 10;
/// From this many divines on an item gets all its listings read.
const DEAR: f64 = 0.25;

/// An item whose listings were found and are not all read yet.
struct Job {
    key: String,
    /// The search they come from; the site wants to be told one with every request.
    query: String,
    /// Cheapest first.
    ids: Vec<String>,
    /// Read so far: the place in `ids` and the price in divine, `None` for one that is gone or the player's own.
    read: Vec<(usize, Option<f64>)>,
    /// Places to be read.
    wanted: Vec<usize>,
}

/// The middle of a list sorted by price, which is what the price goes by.
fn picks(n: usize) -> Vec<usize> {
    match n {
        0..=2 => (0..n).collect(),
        _ if n % 2 == 1 => vec![n / 2],
        _ => vec![n / 2 - 1, n / 2],
    }
}

impl Job {
    /// The price once enough is known; asks for the rest of the listings when it is not.
    fn price(&mut self) -> Option<Option<Price>> {
        if !self.wanted.is_empty() {
            return None;
        }
        let known: Vec<f64> = self.read.iter().filter_map(|r| r.1).filter(|v| v.is_finite() && *v > 0.0).collect();
        if self.read.len() == self.ids.len() {
            return Some(middle(known));
        }
        let (low, high) = known.iter().fold((f64::INFINITY, 0.0f64), |a, v| (a.0.min(*v), a.1.max(*v)));
        // One is missing, it may be worth something, or the two in the middle say different things.
        if known.len() < self.read.len() || high >= DEAR || high > 4.0 * low {
            self.wanted = (0..self.ids.len()).filter(|n| !self.read.iter().any(|r| r.0 == *n)).collect();
            return None;
        }
        Some(Some(Price { divine: (low + high) / 2.0, samples: self.ids.len() as u32, rough: false }))
    }
}

#[derive(Default)]
pub struct Batch(Vec<Job>);

impl Batch {
    pub fn add(&mut self, key: String, query: String, mut ids: Vec<String>) {
        ids.truncate(FULL);
        let wanted = picks(ids.len());
        self.0.push(Job { key, query, ids, read: vec![], wanted });
    }

    pub fn holds(&self, key: &str) -> bool {
        self.0.iter().any(|j| j.key == key)
    }

    /// Whether the next request would be used to the full.
    pub fn full(&self) -> bool {
        self.0.iter().map(|j| j.wanted.len()).sum::<usize>() >= FULL
    }

    /// The next listings to read and a search to name with them.
    pub fn next(&self) -> Option<(String, Vec<String>)> {
        let ids: Vec<String> = self.0.iter().flat_map(|j| j.wanted.iter().map(|n| j.ids[*n].clone())).take(FULL).collect();
        Some((self.0.iter().find(|j| !j.wanted.is_empty())?.query.clone(), ids))
    }

    /// Takes in what was read; `price` gives a listing's by its id. Returns the items that are done with.
    pub fn take(&mut self, ids: &[String], price: impl Fn(&str) -> Option<f64>) -> Vec<(String, Option<Price>)> {
        let mut done = vec![];
        self.0.retain_mut(|j| {
            let (now, later): (Vec<usize>, Vec<usize>) = j.wanted.iter().partition(|n| ids.contains(&j.ids[**n]));
            j.wanted = later;
            j.read.extend(now.iter().map(|n| (*n, price(&j.ids[*n]))));
            match j.price() {
                Some(p) => done.push((j.key.clone(), p)),
                None => return true,
            }
            false
        });
        done
    }

    /// Gives up on the items these listings belong to.
    pub fn fail(&mut self, ids: &[String]) -> Vec<String> {
        let mut gone = vec![];
        self.0.retain(|j| {
            let hit = j.wanted.iter().any(|n| ids.contains(&j.ids[*n]));
            if hit {
                gone.push(j.key.clone());
            }
            !hit
        });
        gone
    }

    pub fn clear(&mut self) {
        self.0.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    /// Prices of an item's listings, cheapest first, as a site.
    struct Site(HashMap<String, f64>);

    fn count(items: &[Vec<f64>]) -> (Vec<Option<Price>>, usize) {
        let site = Site(items.iter().enumerate().flat_map(|(n, l)| l.iter().enumerate().map(move |(m, v)| (format!("{n}-{m}"), *v))).collect());
        let (mut b, mut found, mut requests, mut n) = (Batch::default(), vec![None; items.len()], 0, 0);
        loop {
            if n < items.len() && !b.full() {
                b.add(n.to_string(), format!("q{n}"), (0..items[n].len()).map(|m| format!("{n}-{m}")).collect());
                n += 1;
                requests += 1;
                // Nothing for sale needs no reading.
                b.take(&[], |_| None).into_iter().for_each(|(k, p)| found[k.parse::<usize>().unwrap()] = p);
            } else if let Some((_, ids)) = b.next() {
                assert!((1..=FULL).contains(&ids.len()));
                requests += 1;
                b.take(&ids, |i| site.0.get(i).copied()).into_iter().for_each(|(k, p)| found[k.parse::<usize>().unwrap()] = p);
            } else {
                return (found, requests);
            }
        }
    }

    #[test]
    fn dear_items_are_read_in_full_and_cheap_ones_by_two() {
        let one = |l: &[f64]| count(&[l.to_vec()]);
        // Ten of them: the fifth and the sixth.
        let ten: Vec<f64> = (1..=10).map(|n| n as f64 / 100.0).collect();
        assert_eq!(one(&ten), (vec![Some(Price { divine: 0.055, samples: 10, rough: false })], 2));
        // The one in the middle is just below the limit, and at it.
        let at = |v: f64| [0.1, 0.12, v, 0.4, 0.5];
        assert_eq!(one(&at(0.2499)).1, 2);
        let full = one(&at(0.25));
        assert_eq!((full.0[0].map(|p| p.samples), full.1), (middle(at(0.25).to_vec()).map(|p| p.samples), 3));
        // Bait at the bottom of a dear item does not make it cheap.
        let bait = [0.003, 0.003, 0.003, 2.0, 2.0, 2.0, 2.0, 2.0, 2.0, 2.0];
        assert_eq!(one(&bait).0[0].unwrap().divine, 2.0);
        // Cheap but far apart.
        assert_eq!((one(&[0.01, 0.01, 0.0400, 0.05]).1, one(&[0.01, 0.01, 0.0401, 0.05]).1), (2, 3));
        // A few dear ones pull nothing up, and what is read of ten says the same as all ten.
        let skewed = [0.024, 0.030, 0.030, 0.036, 0.046, 0.046, 0.061, 0.067, 0.070, 0.091];
        assert_eq!(one(&skewed).0[0].unwrap().divine, middle(skewed.to_vec()).unwrap().divine);
        // One, two, three or none for sale.
        for l in [&[0.02][..], &[0.02, 0.03], &[5.0], &[5.0, 6.0]] {
            assert_eq!(one(l), (vec![middle(l.to_vec())], 2));
        }
        assert_eq!(one(&[0.02, 0.02, 0.04]).0[0].unwrap().samples, 3);
        assert_eq!(one(&[]), (vec![None], 1));
    }

    #[test]
    fn a_listing_that_is_gone_is_made_up_for() {
        let mut b = Batch::default();
        b.add("a".into(), "q".into(), (0..6).map(|n| n.to_string()).collect());
        let (q, ids) = b.next().unwrap();
        assert_eq!((q.as_str(), ids.clone()), ("q", vec!["2".to_string(), "3".into()]));
        assert!(b.take(&ids, |i| (i == "2").then_some(0.02)).is_empty());
        let (_, rest) = b.next().unwrap();
        assert_eq!(rest, ["0", "1", "4", "5"]);
        assert_eq!(b.take(&rest, |_| Some(0.02)), [("a".into(), Some(Price { divine: 0.02, samples: 5, rough: false }))]);
        // All gone: nothing for sale.
        b.add("b".into(), "q".into(), vec!["7".into()]);
        assert_eq!(b.take(&["7".into()], |_| None), [("b".into(), None)]);
        // A request that failed takes only its own items along.
        b.add("c".into(), "q".into(), vec!["8".into()]);
        b.add("d".into(), "q".into(), vec!["9".into()]);
        assert_eq!(b.fail(&["8".into()]), ["c"]);
        assert!(b.holds("d") && !b.holds("c"));
    }

    /// Mean price and number of listings of 42 rare and magic items as a real stash was counted.
    const REAL: [(f64, usize); 42] = [
        (0.0726, 10), (0.0025, 10), (1.0, 3), (0.0354, 7), (0.0443, 10), (0.0028, 10), (0.0473, 9), (0.431, 7), (0.0871, 10), (0.0387, 7), (0.127, 2),
        (0.0347, 7), (0.0029, 10), (0.0027, 10), (0.0351, 8), (0.7721, 2), (0.0363, 7), (0.3144, 6), (1.25, 4), (0.2902, 3), (0.068, 8), (0.0331, 8),
        (1.1972, 1), (0.2419, 3), (0.1016, 9), (0.2394, 5), (0.0363, 10), (0.0771, 8), (0.0561, 7), (0.0029, 10), (0.0967, 3), (0.0032, 10), (0.0974, 10),
        (0.5896, 3), (1.4286, 7), (0.0048, 7), (0.032, 9), (0.0054, 8), (0.0544, 6), (0.0025, 10), (0.052, 9), (0.027, 10),
    ];

    #[test]
    fn a_real_stash_takes_far_fewer_requests() {
        // The listings themselves were not kept: here they rise evenly from 0.6 to 1.4 of the mean.
        let items: Vec<Vec<f64>> = REAL.iter().map(|(v, n)| (0..*n).map(|i| v * (0.6 + 0.8 * (i as f64 + 0.5) / *n as f64)).collect()).collect();
        let (found, now) = count(&items);
        // Then: a search and a reading for each.
        let before = 2 * items.len();
        assert_eq!((before, now), (84, 51));
        // Seven hours later all of them were asked for again; now only those worth it are.
        let again: Vec<Vec<f64>> = REAL.iter().zip(items.iter()).filter(|(r, _)| crate::price::keeps(Some(r.0)) < 7 * 3600).map(|(_, l)| l.clone()).collect();
        assert_eq!((again.len(), count(&again).1), (9, 13));
        for ((v, _), p) in REAL.iter().zip(&found) {
            let p = p.unwrap().divine;
            assert!((p - v).abs() < 0.05 * v, "{v} {p}");
        }
    }
}
