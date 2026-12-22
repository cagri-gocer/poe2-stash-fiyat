//! Public stash sekmelerini resmi trade sitesinden konumlarıyla okur.

use crate::lang::t as tr;
use crate::item::{self, Item};
use crate::layout::{Page, Placed, Pos, TabKind};
use crate::net::Net;
use anyhow::Result;
use serde_json::{json, Value};
use std::collections::{BTreeMap, HashSet};
use std::time::Instant;

/// A search returns at most 100 ids, so larger stashes are split by category.
const SPLIT: [&str; 9] =
    ["weapon", "armour", "accessory", "gem", "jewel", "flask", "map", "currency", "sanctum.relic"];

fn query(account: &str, category: Option<&str>, sort: &str) -> Value {
    let mut types = json!({});
    if let Some(c) = category {
        types["category"] = json!({ "option": c });
    }
    json!({
        "query": {
            "status": { "option": "any" },
            "stats": [{ "type": "and", "filters": [] }],
            "filters": {
                "type_filters": { "filters": types },
                "trade_filters": { "filters": {
                    "account": { "input": account },
                    "sale_type": { "option": "any" },
                } },
            },
        },
        "sort": { "price": sort },
    })
}

/// Reads every public tab.
pub fn load(net: &mut Net, league: &str, account: &str, mut progress: impl FnMut(String)) -> Result<Vec<Page>> {
    progress(tr("Public sekmeler aranıyor…", "Looking for public tabs…").into());
    let mut batches = Vec::new();
    let (id, ids, total) = net.search(league, &query(account, None, "asc"))?;
    if total as usize > ids.len() {
        for c in SPLIT {
            progress(tf!("{total} eşya bulundu, aranıyor: {c}", "{total} items found, searching: {c}"));
            let (id, ids, t) = net.search(league, &query(account, Some(c), "asc"))?;
            if t as usize > ids.len() {
                let (id, ids, _) = net.search(league, &query(account, Some(c), "desc"))?;
                batches.push((id, ids));
            }
            batches.push((id, ids));
        }
    }
    batches.push((id, ids));

    let mut seen = HashSet::new();
    let mut listings = Vec::new();
    for (qid, ids) in batches {
        let new: Vec<String> = ids.into_iter().filter(|i| seen.insert(i.clone())).collect();
        for chunk in new.chunks(10) {
            listings.extend(net.fetch(&qid, chunk)?);
            progress(tf!("Eşyalar okunuyor: {} / {total}", "Reading items: {} / {total}", listings.len()));
        }
    }
    if (listings.len() as u64) < total {
        eprintln!("Not: {total} eşyanın {} tanesi alınabildi (sitenin arama başına 100 sonuç sınırı).", listings.len());
    }
    Ok(pages(&listings))
}

fn pages(listings: &[Value]) -> Vec<Page> {
    let mut tabs: BTreeMap<String, Vec<(u32, u32, u32, u32, Item)>> = BTreeMap::new();
    for l in listings {
        let (s, i) = (&l["listing"]["stash"], &l["item"]);
        let (Some(name), Some(x), Some(y)) = (s["name"].as_str(), s["x"].as_u64(), s["y"].as_u64()) else {
            continue;
        };
        let size = |k: &str| i[k].as_u64().unwrap_or(1).max(1) as u32;
        tabs.entry(name.into()).or_default().push((x as u32, y as u32, size("w"), size("h"), item::parse_api(i)));
    }
    tabs.into_iter()
        .map(|(name, items)| {
            let max = items.iter().map(|(x, y, w, h, _)| (x + w).max(y + h)).max().unwrap_or(0);
            let kind = match max {
                0..=12 => TabKind::Normal,
                13..=24 => TabKind::Quad,
                _ => TabKind::Special, // currency-style tabs report a slot index, not a position
            };
            let items = items
                .into_iter()
                .map(|(x, y, w, h, item)| Placed { pos: Pos::Cell { x, y, w, h }, item })
                .collect();
            Page { name, public: true, kind, folder: false, items, seen: Some(Instant::now()) }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn groups_by_tab_and_detects_quad() {
        let l = |tab: &str, x: u32, y: u32| {
            json!({"listing":{"stash":{"name":tab,"x":x,"y":y}},
                   "item":{"w":2,"h":3,"baseType":"Iron Ring","typeLine":"Iron Ring","rarity":"Normal"}})
        };
        let all = [l("b", 0, 0), l("a", 10, 9), l("b", 22, 1), json!({"listing":{}, "item":{}})];
        let p = pages(&all);
        assert_eq!(p.len(), 2);
        assert_eq!((p[0].name.as_str(), p[0].kind), ("a", TabKind::Normal));
        assert_eq!((p[1].items.len(), p[1].kind), (2, TabKind::Quad));
        assert_eq!(p[1].items[0].pos, Pos::Cell { x: 0, y: 0, w: 2, h: 3 });
    }
}
