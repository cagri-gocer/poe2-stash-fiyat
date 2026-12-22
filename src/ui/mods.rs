//! Hangi eşyaya hangi mod gelebilir: tier'lar ve istedikleri eşya seviyesi.

use super::kit::*;
use super::Ui;
use crate::data::{self, Family};
use egui::*;
use std::collections::BTreeSet;

#[derive(Default)]
pub struct Page {
    q: String,
    /// Families shown with all their tiers.
    open: BTreeSet<usize>,
}

/// Prefixes ("p") or suffixes ("s") of an item kind that fit the search, ordinary ones first.
fn families(group: &str, kind: &str, q: &str) -> Vec<(usize, &'static Family)> {
    let all = data::tables();
    let q = q.trim().to_lowercase();
    let fits = |f: &Family| q.is_empty() || format!("{} {}", f.t[0].2, f.g.join(" ")).to_lowercase().contains(&q);
    let mut own: Vec<_> = all.groups.get(group).into_iter().flatten().map(|i| (*i, &all.families[*i])).filter(|(_, f)| f.k == kind && fits(f)).collect();
    own.sort_by_cached_key(|(_, f)| (f.d, f.t[0].2.chars().filter(char::is_ascii_alphabetic).collect::<String>().to_ascii_lowercase()));
    own
}

pub fn show(u: &mut Ui, ui: &mut egui::Ui) {
    let before = u.kept.mods.clone();
    section(ui, |ui| {
        h2(ui, "Hangi modlar gelebilir?");
        muted(ui, "Eşya türünü ve seviyesini seç: gelebilecek en iyi tier görünür, satıra tıklayınca tüm tier'lar açılır. T1 en iyisidir. Gelme olasılıkları oyun verisinde yer almıyor.");
        row(ui, |ui| {
            let names: Vec<(String, &str)> = data::tables().groups.keys().map(|g| (g.clone(), g.as_str())).collect();
            combo(ui, "eşya türü", &names, &mut u.kept.mods.group);
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 8.0;
                say(ui, "Eşya seviyesi");
                let mut v = Some(u.kept.mods.ilvl as f64);
                if number(ui, "eşya seviyesi", &mut v, 64.0).changed() {
                    u.kept.mods.ilvl = v.map_or(1, |v| v.clamp(1.0, 100.0) as u32);
                }
            });
            field(ui, &mut u.mods.q, "Mod ara", 190.0);
        });
    });
    if u.kept.mods != before {
        u.save();
    }
    let m = u.kept.mods.clone();
    let page = &mut u.mods;
    columns(ui, &[1.0, 1.0], 660.0, |ui, i| {
        let (kind, title) = [("p", "Prefix"), ("s", "Suffix")][i];
        let own = families(&m.group, kind, &page.q);
        list(ui, |ui| {
            pad(ui, |ui| h2(ui, format!("{title} ({})", own.len())));
            if own.is_empty() {
                empty(ui, if page.q.trim().is_empty() { "Bu eşyaya gelmiyor." } else { "Bu adla mod yok." });
            }
            for (n, f) in own {
                family(ui, page, n, f, m.ilvl);
            }
        });
    });
}

fn family(ui: &mut egui::Ui, page: &mut Page, n: usize, f: &Family, ilvl: u32) {
    let at = f.t.iter().position(|t| t.1 <= ilvl);
    let (ink, side) = match at {
        Some(i) => (INK, format!("T{} / {}", i + 1, f.t.len())),
        None => (INK2, format!("seviye {} ister", f.t.last().map_or(0, |t| t.1))),
    };
    let open = page.open.contains(&n);
    let side = ui.painter().layout_no_wrap(side, body(SMALL), INK2);
    let mut job = text::LayoutJob::simple(f.t[at.unwrap_or(0)].2.clone(), body(BODY), ink, (ui.available_width() - 32.0 - side.size().x - 14.0).max(80.0));
    if f.d > 0 {
        job.append("\ndesecrated", 0.0, TextFormat::simple(body(SMALL), INK2));
    }
    let g = ui.painter().layout_job(job);
    let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), g.size().y + 14.0), Sense::click());
    if ui.is_rect_visible(r) {
        name(ui, &resp, &f.t[at.unwrap_or(0)].2);
        ui.painter().rect_filled(r, 0.0, if open || resp.hovered() { RAISED } else { Color32::TRANSPARENT });
        ui.painter().hline(r.x_range(), r.top(), Stroke::new(1.0_f32, LINE));
        ui.painter().galley(pos2(r.left() + 16.0, r.top() + 7.0), g, ink);
        ui.painter().galley(pos2(r.right() - 16.0 - side.size().x, r.center().y - side.size().y / 2.0), side, INK2);
        if resp.has_focus() {
            ui.painter().rect_stroke(r.shrink(1.0), 0.0, Stroke::new(2.0_f32, MOLTEN), StrokeKind::Inside);
        }
    }
    if hand(resp).clicked() && !page.open.remove(&n) {
        page.open.insert(n);
    }
    if !open {
        return;
    }
    Frame::new().fill(TILE).inner_margin(Margin { left: 12, right: 8, top: 2, bottom: 8 }).show(ui, |ui| {
        ui.set_width(ui.available_width());
        for (i, (own, level, what)) in f.t.iter().enumerate() {
            // Tiers the item level does not reach yet are dim.
            let ink = if *level <= ilvl { INK } else { INK2 };
            zone(ui, |ui, side| {
                if side == 0 {
                    let tier = format!("T{}  ", i + 1);
                    mixed(ui, &[(&tier, SMALL, if i == 0 { MOLTEN } else { INK2 }), (&what.replace('\n', " / "), 13.5, ink), ("  ", SMALL, INK2), (own, SMALL, INK2)]);
                } else {
                    text(ui, format!("sv {level}"), 13.5, ink);
                }
            });
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn same_order_as_before() {
        let v: serde_json::Value = serde_json::from_str(include_str!("../../data/deneme.json")).unwrap();
        for g in v["mods"].as_array().unwrap() {
            for (i, k) in ["p", "s"].into_iter().enumerate() {
                let own: Vec<usize> = families(g[0].as_str().unwrap(), k, "").iter().map(|f| f.0).collect();
                assert_eq!(serde_json::json!(own), g[i + 1], "{} {k}", g[0]);
            }
        }
    }

    #[test]
    fn finds_by_text_and_by_word() {
        assert!(families("Rings", "p", "MAXIMUM life").iter().all(|f| f.1.t[0].2.to_lowercase().contains("maximum life")));
        assert!(!families("Rings", "s", "resistance").is_empty() && families("Rings", "p", "yok böyle").is_empty());
        assert!(families("yok", "p", "").is_empty());
    }
}
