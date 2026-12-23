//! HTTP + trade sitesinin X-Rate-Limit başlıklarına uyan sınırlayıcı.

use crate::lang::t;
use anyhow::{anyhow, bail, Result};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::{HashMap, VecDeque};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

const UA: &str = concat!("poe2-hermes/", env!("CARGO_PKG_VERSION"), " (PoE2 price overlay)");
const TRADE: &str = "https://www.pathofexile.com/api/trade2";

/// How long leagues and mod names are used without asking again.
const DATA_TTL: Duration = Duration::from_secs(24 * 3600);

/// Requests of any kind within ten seconds; one of these always stays free.
const BURST: (usize, u64) = (8, 10);
/// Besides the limits it announces, the site closes for ten minutes after too many requests
/// of any kind. Not documented; measured on 2026-12-22: 33 passed after a long rest, 20 right
/// after a closure, which fits a store of about 27 that refills by 1.6 a minute. Pricing in the
/// background starts nothing beyond this number in this many seconds, so price checks still
/// get through.
const QUIET: (usize, u64) = (12, 10 * 60);

/// How long so many requests take at that pace, where nothing was asked before.
pub fn rested(requests: usize) -> Duration {
    Duration::from_secs(requests.saturating_sub(QUIET.0) as u64 * QUIET.1 / QUIET.0 as u64)
}
/// Requests of a burst that pricing leaves to price checks and to reading the stash.
const BURST_SPARE: usize = 5;
/// The store of requests measured above, a little on the safe side, and its refill per second.
const STORE: f64 = 25.0;
const REFILL: f64 = 1.6 / 60.0;
/// An empty store is full again after this many seconds.
const MEMORY: u64 = (STORE / REFILL) as u64 + 1;

struct Rule {
    max: usize,
    period: Duration,
    hits: VecDeque<Instant>,
}

/// One server-side policy ("search" or "fetch").
struct Policy {
    rules: Vec<Rule>,
    blocked_until: Option<Instant>,
}

impl Policy {
    fn new(max: usize, secs: u64) -> Policy {
        Policy {
            rules: vec![Rule { max, period: Duration::from_secs(secs), hits: VecDeque::new() }],
            blocked_until: None,
        }
    }

    /// Time to wait before the next request; keeps one request of headroom per rule
    /// because other trade tools on this PC share the same IP quota.
    fn delay(&self, now: Instant) -> Duration {
        self.delay_sparing(now, 1, 1)
    }

    /// What is left of a penalty.
    fn closed(&self, now: Instant) -> Duration {
        self.blocked_until.map_or(Duration::ZERO, |t| t.saturating_duration_since(now))
    }

    /// Like `delay`, leaving `long` requests of every rule from a minute up unused, and `short` of the others.
    fn delay_sparing(&self, now: Instant, short: usize, long: usize) -> Duration {
        let mut d = self.closed(now);
        for r in &self.rules {
            let spare = if r.period.as_secs() >= 60 { long } else { short };
            let allowed = r.max.saturating_sub(spare).max(1);
            let live: Vec<&Instant> = r.hits.iter().filter(|t| now.duration_since(**t) < r.period).collect();
            if live.len() >= allowed {
                let frees_at = *live[live.len() - allowed] + r.period;
                d = d.max(frees_at.saturating_duration_since(now));
            }
        }
        d
    }

    fn hit(&mut self, now: Instant) {
        for r in &mut self.rules {
            while r.hits.front().is_some_and(|t| now.duration_since(*t) >= r.period) {
                r.hits.pop_front();
            }
            r.hits.push_back(now);
        }
    }

    /// Adopts limits ("5:10:60,...") and the server's own counters ("1:10:0,...").
    fn sync(&mut self, limits: &str, state: &str, now: Instant) {
        let triples = |s: &str| -> Vec<[u64; 3]> {
            s.split(',')
                .filter_map(|p| {
                    let v: Vec<u64> = p.trim().split(':').filter_map(|x| x.parse().ok()).collect();
                    v.try_into().ok()
                })
                .collect()
        };
        let limits = triples(limits);
        if limits.is_empty() {
            return;
        }
        let longest = self.rules.iter().max_by_key(|r| r.hits.len()).map(|r| r.hits.clone()).unwrap_or_default();
        let mut old: HashMap<Duration, VecDeque<Instant>> =
            self.rules.drain(..).map(|r| (r.period, r.hits)).collect();
        for [max, period, _] in limits {
            let period = Duration::from_secs(period);
            let hits = old.remove(&period).unwrap_or_else(|| longest.clone());
            self.rules.push(Rule { max: max as usize, period, hits });
        }
        for [count, period, penalty] in triples(state) {
            if penalty > 0 {
                self.block(now, penalty);
            }
            if let Some(r) = self.rules.iter_mut().find(|r| r.period.as_secs() == period) {
                let live = r.hits.iter().filter(|t| now.duration_since(**t) < r.period).count();
                for _ in live..count as usize {
                    r.hits.push_back(now); // requests made by other tools
                }
            }
        }
    }

    fn block(&mut self, now: Instant, secs: u64) {
        let until = now + Duration::from_secs(secs);
        self.blocked_until = Some(self.blocked_until.map_or(until, |t| t.max(until)));
    }
}

static PROXY: std::sync::OnceLock<ureq::Proxy> = std::sync::OnceLock::new();

/// Sends everything through the user's proxy; set once at the start.
pub fn use_proxy(address: &str) {
    if let Some(p) = (!address.is_empty()).then(|| ureq::Proxy::new(address).ok()).flatten() {
        let _ = PROXY.set(p);
    }
}

/// Every connection of the program starts here.
pub fn builder() -> ureq::AgentBuilder {
    let b = ureq::AgentBuilder::new();
    match PROXY.get() {
        Some(p) => b.proxy(p.clone()),
        None => b,
    }
}

pub struct Net {
    agent: ureq::Agent,
    search: Policy,
    fetch: Policy,
    exchange: Policy,
    /// Every request to the trade site together.
    site: Policy,
    /// Where `site` is kept, since closing the program does not make the site forget.
    memory: Option<PathBuf>,
    /// Times of the requests within the last `MEMORY` seconds.
    recent: VecDeque<Instant>,
}

enum Kind {
    Search,
    Fetch,
    Exchange,
    Data,
}

/// Times in Unix seconds.
#[derive(Default, Serialize, Deserialize)]
struct Memory {
    requests: Vec<u64>,
    closed_until: u64,
}

impl Net {
    pub fn new() -> Net {
        Net {
            agent: builder().user_agent(UA).timeout(Duration::from_secs(30)).build(),
            search: Policy::new(5, 10),
            fetch: Policy::new(12, 4),
            exchange: Policy { rules: [(5, 15), (10, 90), (30, 300)].into_iter().flat_map(|(n, s)| Policy::new(n, s).rules).collect(), blocked_until: None },
            site: Policy::new(BURST.0, BURST.1),
            memory: None,
            recent: VecDeque::new(),
        }
    }

    /// Goes on from what an earlier run left in `file`.
    pub fn remembering(file: PathBuf) -> Net {
        let mut net = Net::new();
        let old: Memory = std::fs::read(&file).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
        let (now, unix) = (Instant::now(), unix());
        for at in old.requests {
            // A clock that was set back must not fill the window.
            if let Some(t) = unix.checked_sub(at).and_then(|age| now.checked_sub(Duration::from_secs(age))) {
                net.recent.push_back(t);
            }
        }
        let left = old.closed_until.saturating_sub(unix);
        if (1..=3600).contains(&left) {
            net.site.block(now, left);
        }
        net.memory = Some(file);
        net
    }

    /// Sends a request, following every limit, and remembers it.
    fn limited(&mut self, kind: Kind, send: impl FnOnce() -> Result<ureq::Response, ureq::Error>) -> Result<Value> {
        let p = match kind {
            Kind::Search => &mut self.search,
            Kind::Fetch => &mut self.fetch,
            Kind::Exchange => &mut self.exchange,
            Kind::Data => &mut Policy::new(2, 1),
        };
        let res = limited(p, &mut self.site, send);
        let now = Instant::now();
        self.recent.push_back(now);
        let since = |t: &Instant| now.saturating_duration_since(*t).as_secs();
        while self.recent.front().is_some_and(|t| since(t) >= MEMORY) {
            self.recent.pop_front();
        }
        if let Some(file) = &self.memory {
            let unix = unix();
            let closed = self.site.closed(now).as_secs();
            let m = Memory {
                requests: self.recent.iter().map(|t| unix.saturating_sub(since(t))).collect(),
                closed_until: if closed > 0 { unix + closed + 1 } else { 0 },
            };
            if let Ok(b) = serde_json::to_vec(&m) {
                let _ = std::fs::write(file, b);
            }
        }
        res
    }

    /// How long pricing has to rest to stay below `QUIET`.
    fn rest(&self, now: Instant) -> Duration {
        let period = Duration::from_secs(QUIET.1);
        let live: Vec<&Instant> = self.recent.iter().filter(|t| now.saturating_duration_since(**t) < period).collect();
        match live.len().checked_sub(QUIET.0) {
            Some(over) => (*live[over] + period).saturating_duration_since(now),
            None => Duration::ZERO,
        }
    }

    /// Wait before pricing another item. Leaves a few searches free so that reading the
    /// stash on a key press never queues behind pricing.
    pub fn search_delay(&self) -> Duration {
        let now = Instant::now();
        self.search.delay_sparing(now, 1, 4).max(self.site.delay_sparing(now, BURST_SPARE, BURST_SPARE)).max(self.rest(now))
    }

    /// About how long pricing takes for so many requests, which `rest` lets through evenly in the long run.
    pub fn time_for(&self, requests: usize) -> Duration {
        let now = Instant::now();
        let used = self.recent.iter().filter(|t| now.saturating_duration_since(**t).as_secs() < QUIET.1).count();
        rested(used + requests).max(self.search_delay())
    }

    /// Requests the site should still take right now.
    fn stock(&self, now: Instant) -> f64 {
        let mut have = STORE;
        let mut last = None;
        for t in self.recent.iter().filter(|t| now.saturating_duration_since(**t).as_secs() < MEMORY) {
            if let Some(l) = last {
                have = (have + t.saturating_duration_since(l).as_secs_f64() * REFILL).min(STORE);
            }
            have = (have - 1.0).max(0.0);
            last = Some(*t);
        }
        last.map_or(have, |l| (have + now.saturating_duration_since(l).as_secs_f64() * REFILL).min(STORE))
    }

    /// Wait before something the user asked for that takes up to `n` requests.
    pub fn ask_delay(&self, n: usize) -> Duration {
        let missing = n as f64 - self.stock(Instant::now());
        self.tabs_delay().max(Duration::from_secs_f64((missing / REFILL).max(0.0)))
    }

    /// Wait before asking the exchange. It has its own limit; whether the site's store counts it too
    /// is not known, so it is taken to.
    pub fn exchange_delay(&self) -> Duration {
        let now = Instant::now();
        let missing = 1.0 - self.stock(now);
        self.exchange.delay(now).max(self.site.closed(now)).max(Duration::from_secs_f64((missing / REFILL).max(0.0)))
    }

    /// Whether a repeated search may run: it leaves plenty for what the user does meanwhile.
    pub fn idle(&self) -> bool {
        self.spare(9.0)
    }

    /// Whether a search nobody pressed a button for may run: after its three requests there is
    /// still enough for three price checks by hand.
    pub fn roomy(&self) -> bool {
        self.spare(12.0)
    }

    fn spare(&self, least: f64) -> bool {
        let now = Instant::now();
        self.stock(now) >= least && self.search.delay_sparing(now, 1, 4).max(self.site.delay_sparing(now, 3, 3)).is_zero()
    }

    /// Wait before the stash tabs can be read.
    pub fn tabs_delay(&self) -> Duration {
        // A full burst passes within seconds and is waited for on the way; it is no refusal.
        let now = Instant::now();
        self.search.delay(now).max(self.site.closed(now))
    }

    pub fn get_json(&self, url: &str, query: &[(&str, &str)]) -> Result<Value> {
        let mut req = self.agent.get(url);
        for (k, v) in query {
            req = req.query(k, v);
        }
        Ok(req.call().map_err(describe)?.into_json()?)
    }

    /// Site data that rarely changes ("leagues", "stats"), kept in `file` for a day. An older
    /// copy is used when the site refuses, so a rate limit never stops the app from starting.
    pub fn trade_data(&mut self, name: &str, file: &Path) -> Result<Value> {
        let saved = || serde_json::from_slice::<Value>(&std::fs::read(file).ok()?).ok();
        let age = std::fs::metadata(file).and_then(|m| m.modified()).ok().and_then(|t| t.elapsed().ok());
        if age.is_some_and(|a| a < DATA_TTL) {
            if let Some(v) = saved() {
                return Ok(v);
            }
        }
        let closed = self.site.closed(Instant::now());
        if !closed.is_zero() {
            // Waiting here would keep the whole program from starting.
            return saved().ok_or_else(|| anyhow!(tf!("trade sitesi hız sınırı, {} sn beklemek gerekiyor", "trade site limit, {} s to wait", closed.as_secs() + 1)));
        }
        let req = self.agent.get(&format!("{TRADE}/data/{name}"));
        match self.limited(Kind::Data, || req.call()) {
            Ok(v) => {
                if let Err(e) = std::fs::write(file, v.to_string()) {
                    eprintln!("{} yazılamadı: {e}", file.display());
                }
                Ok(v)
            }
            Err(e) => saved().ok_or(e),
        }
    }

    /// Returns (query id, result ids, total).
    pub fn search(&mut self, league: &str, query: &Value) -> Result<(String, Vec<String>, u64)> {
        let url = format!("{TRADE}/search/poe2/{}", encode(league));
        let req = self.agent.post(&url);
        let v = self.limited(Kind::Search, || req.send_json(query))?;
        let ids = v["result"].as_array().into_iter().flatten().filter_map(|x| x.as_str().map(String::from)).collect();
        Ok((v["id"].as_str().unwrap_or("").into(), ids, v["total"].as_u64().unwrap_or(0)))
    }

    /// Offers for stackables: the query id, the listings by their id, and how many there are in all.
    pub fn exchange(&mut self, league: &str, query: &Value) -> Result<(String, serde_json::Map<String, Value>, u64)> {
        let req = self.agent.post(&format!("{TRADE}/exchange/poe2/{}", encode(league)));
        let mut v = self.limited(Kind::Exchange, || req.send_json(query))?;
        let (id, total) = (v["id"].as_str().unwrap_or("").to_string(), v["total"].as_u64().unwrap_or(0));
        match v["result"].take() {
            Value::Object(found) => Ok((id, found, total)),
            // An empty answer may come as a list.
            Value::Array(a) if a.is_empty() => Ok((id, Default::default(), total)),
            _ => bail!(t("beklenmeyen takas yanıtı", "unexpected answer from the exchange")),
        }
    }

    /// The query behind the id of a search made on the site.
    pub fn searched(&mut self, league: &str, id: &str) -> Result<Value> {
        let req = self.agent.get(&format!("{TRADE}/search/poe2/{}/{id}", encode(league)));
        self.limited(Kind::Search, || req.call())
    }

    /// Fetches up to ten listings.
    pub fn fetch(&mut self, query_id: &str, ids: &[String]) -> Result<Vec<Value>> {
        let req = self.agent.get(&format!("{TRADE}/fetch/{}", ids.join(","))).query("query", query_id);
        let mut v = self.limited(Kind::Fetch, || req.call())?;
        match v["result"].take() {
            Value::Array(a) => Ok(a.into_iter().filter(|x| x["item"].is_object()).collect()),
            _ => bail!(t("beklenmeyen fetch yanıtı", "unexpected answer from the trade site")),
        }
    }
}

fn unix() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

pub fn encode(s: &str) -> String {
    s.bytes()
        .map(|b| match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' => (b as char).to_string(),
            _ => format!("%{b:02X}"),
        })
        .collect()
}

#[allow(clippy::result_large_err)]
fn limited(p: &mut Policy, site: &mut Policy, send: impl FnOnce() -> Result<ureq::Response, ureq::Error>) -> Result<Value> {
    let now = Instant::now();
    let wait = p.delay(now).max(site.delay(now));
    if !wait.is_zero() {
        std::thread::sleep(wait);
    }
    p.hit(Instant::now());
    site.hit(Instant::now());
    let res = send();
    let now = Instant::now();
    if let Ok(r) | Err(ureq::Error::Status(_, r)) = &res {
        let (mut limits, mut state) = (Vec::new(), Vec::new());
        for rule in r.header("x-rate-limit-rules").unwrap_or("").split(',').map(str::trim) {
            limits.extend(r.header(&format!("x-rate-limit-{rule}")).map(String::from));
            state.extend(r.header(&format!("x-rate-limit-{rule}-state")).map(String::from));
        }
        p.sync(&limits.join(","), &state.join(","), now);
        if let Some(secs) = r.header("retry-after").and_then(|s| s.parse().ok()) {
            // A refusal that names no rule closes the whole site.
            if limits.is_empty() { &mut *site } else { p }.block(now, secs);
        }
    }
    Ok(res.map_err(describe)?.into_json()?)
}

fn describe(e: ureq::Error) -> anyhow::Error {
    match e {
        ureq::Error::Status(429, r) => match r.header("retry-after") {
            Some(s) => anyhow!(tf!("trade sitesi hız sınırı, {s} sn beklemek gerekiyor", "trade site limit, {s} s to wait")),
            None => anyhow!(t("trade sitesi hız sınırı", "trade site limit")),
        },
        ureq::Error::Status(code, r) => {
            let body = r.into_string().unwrap_or_default();
            let msg = serde_json::from_str::<Value>(&body)
                .ok()
                .and_then(|v| v["error"]["message"].as_str().map(String::from))
                .unwrap_or_default();
            anyhow!("HTTP {code} {msg}")
        }
        ureq::Error::Transport(t) => anyhow!("{}: {:?}", crate::lang::t("bağlantı hatası", "connection error"), t.kind()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_store_empties_and_refills() {
        let mut net = Net::new();
        let now = Instant::now();
        let ago = |s: u64| now.checked_sub(Duration::from_secs(s));
        assert_eq!(net.stock(now), STORE);
        let Some(then) = ago(60) else { return }; // started a moment ago
        net.recent = std::iter::repeat_n(then, 25).collect();
        assert!((net.stock(now) - 1.6).abs() < 0.01);
        assert!(net.ask_delay(2) > Duration::from_secs(10) && net.ask_delay(1).is_zero() && !net.idle());
    }

    #[test]
    fn searches_of_their_own_leave_a_reserve() {
        let mut net = Net::new();
        assert!(net.roomy() && net.idle());
        let Some(then) = Instant::now().checked_sub(Duration::from_secs(30)) else { return };
        net.recent = std::iter::repeat_n(then, 15).collect();
        // Too little for an automatic search, plenty for one by hand.
        assert!(!net.roomy() && net.idle() && net.ask_delay(3).is_zero());
        let mut net = Net::new();
        net.site.block(Instant::now(), 60);
        assert!(!net.roomy());
    }

    #[test]
    fn the_exchange_has_its_own_limit_and_uses_the_store() {
        let mut net = Net::new();
        assert!(net.exchange_delay().is_zero());
        for _ in 0..4 {
            net.exchange.hit(Instant::now());
        }
        assert!(net.exchange_delay() > Duration::from_secs(13) && net.ask_delay(3).is_zero());
        // Through the common way every request counts for the whole site as well.
        let mut net = Net::new();
        let refused = net.limited(Kind::Exchange, || Err(ureq::get("yok").call().unwrap_err()));
        assert!(refused.is_err());
        assert_eq!((net.recent.len(), net.exchange.rules.iter().map(|r| r.hits.len()).collect::<Vec<_>>()), (1, vec![1, 1, 1]));
        let Some(then) = Instant::now().checked_sub(Duration::from_secs(20)) else { return };
        net.exchange = Net::new().exchange;
        net.recent = std::iter::repeat_n(then, 25).collect();
        assert!(!net.exchange_delay().is_zero());
    }

    #[test]
    fn saved_site_data_needs_no_request() {
        let file = std::env::temp_dir().join(format!("poe2-hermes-test-{}.json", std::process::id()));
        std::fs::write(&file, r#"{"result":[1]}"#).unwrap();
        // An unknown name would fail if it were requested.
        let v = Net::new().trade_data("yok-boyle-bir-sey", &file);
        std::fs::remove_file(&file).unwrap();
        assert_eq!(v.unwrap()["result"][0], 1);
    }

    #[test]
    fn a_closed_site_does_not_hold_up_the_start() {
        let file = std::env::temp_dir().join(format!("poe2-hermes-kapali-{}.json", std::process::id()));
        let mut net = Net::new();
        net.site.block(Instant::now(), 600);
        let began = Instant::now();
        assert!(net.trade_data("yok-boyle-bir-sey", &file).is_err());
        std::fs::write(&file, r#"{"result":[2]}"#).unwrap();
        // Too old to be used without asking, but better than nothing.
        let old = SystemTime::now() - DATA_TTL * 2;
        std::fs::File::options().write(true).open(&file).unwrap().set_modified(old).unwrap();
        let v = net.trade_data("yok-boyle-bir-sey", &file);
        std::fs::remove_file(&file).unwrap();
        assert_eq!(v.unwrap()["result"][0], 2);
        assert!(began.elapsed() < Duration::from_secs(5));
    }

    #[test]
    fn limiter_waits_and_follows_server_state() {
        let t = Instant::now();
        let mut p = Policy::new(5, 10);
        for _ in 0..3 {
            p.hit(t);
        }
        assert_eq!(p.delay(t), Duration::ZERO);
        p.hit(t);
        assert_eq!(p.delay(t), Duration::from_secs(10)); // 4 of 5 used, one kept free
        // Another tool used 14 of 15 in the minute window.
        let mut p = Policy::new(5, 10);
        p.hit(t);
        p.sync("5:10:60,15:60:300", "1:10:0,14:60:0", t);
        assert_eq!(p.delay(t), Duration::from_secs(60));
        p.sync("5:10:60,15:60:300", "6:10:60,14:60:0", t);
        assert!(p.delay(t) >= Duration::from_secs(60));
    }

    #[test]
    fn many_rules_keep_their_own_history() {
        let t = Instant::now();
        let mut p = Policy::new(5, 10);
        p.hit(t);
        p.sync("5:10:60,600:21600:3600", "1:10:0,90:21600:0", t);
        assert_eq!(p.delay(t), Duration::ZERO); // the 90 old hits must not fill the 10 s window
    }

    #[test]
    fn all_requests_share_one_burst() {
        let mut net = Net::new();
        let t = Instant::now();
        for _ in 0..3 {
            net.site.hit(t);
        }
        // Pricing stops early, a price check or the stash can still go on.
        assert!(net.search_delay() > Duration::from_secs(8));
        assert_eq!((net.site.delay(t), net.tabs_delay()), (Duration::ZERO, Duration::ZERO));
        for _ in 0..4 {
            net.site.hit(t);
        }
        assert_eq!(net.site.delay(t), Duration::from_secs(10));
        assert_eq!(net.tabs_delay(), Duration::ZERO); // full, but not refused
        net.site.block(t, 600);
        assert!(net.tabs_delay() > Duration::from_secs(590) && net.search_delay() > Duration::from_secs(590));
    }

    #[test]
    fn the_time_pricing_takes_follows_the_limit() {
        let mut net = Net::new();
        assert_eq!(net.time_for(QUIET.0), Duration::ZERO);
        assert_eq!(net.time_for(QUIET.0 + 12), Duration::from_secs(600));
        net.recent.push_back(Instant::now());
        assert_eq!(net.time_for(QUIET.0 + 12), Duration::from_secs(650));
        net.site.block(Instant::now(), 3000);
        assert!(net.time_for(1) > Duration::from_secs(2900));
    }

    #[test]
    fn a_restart_forgets_nothing() {
        let file = std::env::temp_dir().join(format!("poe2-hermes-istek-{}.json", std::process::id()));
        let now = unix();
        // The last one lies in the future, as after setting the clock back.
        let mut requests: Vec<u64> = (0..QUIET.0 as u64).map(|i| now - 60 + i).collect();
        requests.push(now + 500);
        std::fs::write(&file, serde_json::to_vec(&Memory { requests, closed_until: 0 }).unwrap()).unwrap();
        let net = Net::remembering(file.clone());
        let wait = net.search_delay().as_secs();
        assert!((QUIET.1 - 62..=QUIET.1 - 58).contains(&wait), "{wait}");
        assert_eq!(net.tabs_delay(), Duration::ZERO); // the user's own actions still go through
        std::fs::write(&file, format!(r#"{{"requests":[],"closed_until":{}}}"#, now + 400)).unwrap();
        assert!(Net::remembering(file.clone()).tabs_delay() > Duration::from_secs(390));
        std::fs::remove_file(&file).unwrap();
        assert_eq!(Net::remembering(file).search_delay(), Duration::ZERO);
    }

    #[test]
    fn encodes_league() {
        assert_eq!(encode("Conquerors of Wraeclast"), "Conquerors%20of%20Wraeclast");
    }
}
