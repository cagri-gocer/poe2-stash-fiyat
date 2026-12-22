//! Az önce bakılan eşyalar, birbiriyle karşılaştırılsın diye değerine göre sıralı.

use crate::app::Looked;
use crate::item::Rarity;

#[derive(Clone, Debug, PartialEq)]
pub struct Seen {
    pub id: u64,
    pub name: String,
    pub stack: u32,
    pub rarity: Rarity,
    /// Of the whole stack; `None` when no price is known.
    pub divine: Option<f64>,
}

/// What was looked at in the last `secs` seconds, dearest first and those without a price last.
/// Empty for fewer than two, which leave nothing to compare.
pub fn lately(all: &[Looked], now: u64, secs: u64) -> Vec<Seen> {
    // The newest first among equals.
    let near = all.iter().rev().map(|l| &l.short).filter(|s| now.saturating_sub(s.at) <= secs);
    let seen = |s: &crate::app::LookedShort| Seen { id: s.id, name: s.name.clone(), stack: s.stack, rarity: s.rarity, divine: s.divine };
    let mut out: Vec<Seen> = near.map(seen).collect();
    out.sort_by(|a, b| b.divine.unwrap_or(-1.0).total_cmp(&a.divine.unwrap_or(-1.0)));
    if out.len() < 2 {
        out.clear();
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn looked(id: u64, at: u64, stack: u32, divine: Option<f64>) -> Looked {
        serde_json::from_value(serde_json::json!({
            "short": { "id": id, "at": at, "name": format!("n{id}"), "base": "", "rarity": Rarity::Currency, "icon": "", "stack": stack, "divine": divine },
            "item": crate::item::parse_clipboard("Item Class: Rings\nRarity: Normal\nIron Ring\n").unwrap(),
        }))
        .unwrap()
    }

    #[test]
    fn the_dearest_comes_first() {
        let all = [looked(1, 100, 1, Some(9.0)), looked(2, 820, 1, None), looked(3, 900, 5, Some(0.5)), looked(4, 990, 1, Some(2.0)), looked(5, 1000, 1, Some(0.5))];
        let of = |now, secs| lately(&all, now, secs).iter().map(|s| s.id).collect::<Vec<_>>();
        assert_eq!(of(1000, 180), [4, 5, 3, 2]);
        assert_eq!(of(1001, 180), [4, 5, 3]);
        // A stack's price is its total already.
        assert_eq!((lately(&all, 1000, 180)[2].stack, lately(&all, 1000, 180)[2].divine), (5, Some(0.5)));
        // One alone has nothing to be compared with.
        assert!(of(1000, 5).is_empty() && lately(&[], 1000, 180).is_empty());
    }
}
