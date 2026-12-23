//! Hangi eşyaya hangi mod gelebilir: tier'lar ve istedikleri eşya seviyesi.

use super::kit::*;
use super::Ui;
use crate::data::{self, Family};
use crate::lang::t as tr;
use egui::*;
use std::collections::BTreeSet;

#[derive(Default)]
pub struct Page {
    q: String,
    /// Word of the game's data the list is narrowed to; empty for all.
    tag: String,
    /// Families shown with all their tiers.
    open: BTreeSet<usize>,
}

/// Prefixes ("p") or suffixes ("s") of an item kind that fit the search, ordinary ones first.
fn families(group: &str, kind: &str, q: &str) -> Vec<(usize, &'static Family)> {
    let all = data::tables();
    let q = q.trim().to_lowercase();
    // Words of the game's data count from their beginning: "mana" is not in "amanamu_mod".
    let tagged = |f: &Family, w: &str| f.g.iter().any(|g| format!(" {}", g.replace('_', " ")).contains(&format!(" {w}")));
    let words = crate::search::meant(&q);
    let fits = |f: &Family| {
        let text = f.t[0].2.to_lowercase();
        words.iter().all(|w| w.iter().any(|w| text.contains(w) || tagged(f, w)))
    };
    let mut own: Vec<_> = all.groups.get(group).into_iter().flatten().map(|i| (*i, &all.families[*i])).filter(|(_, f)| f.k == kind && fits(f)).collect();
    own.sort_by_cached_key(|(_, f)| (f.d, f.t[0].2.chars().filter(char::is_ascii_alphabetic).collect::<String>().to_ascii_lowercase()));
    own
}

/// The Abyss lord whose bones give a modifier.
fn lord(f: &Family) -> Option<&'static str> {
    [("amanamu_mod", "Amanamu"), ("kurgal_mod", "Kurgal"), ("ulaman_mod", "Ulaman")].into_iter().find(|l| f.g.iter().any(|g| g == l.0)).map(|l| l.1)
}

/// Words worth filtering by, as the game's data writes them.
const TAGS: [(&str, &str, &str); 18] = [
    ("life", "Life", "Life"),
    ("mana", "Mana", "Mana"),
    ("resistance", "Direnç", "Resistance"),
    ("defences", "Savunma", "Defences"),
    ("attribute", "Attribute", "Attribute"),
    ("damage", "Hasar", "Damage"),
    ("physical", "Physical", "Physical"),
    ("fire", "Fire", "Fire"),
    ("cold", "Cold", "Cold"),
    ("lightning", "Lightning", "Lightning"),
    ("chaos", "Chaos", "Chaos"),
    ("attack", "Attack", "Attack"),
    ("caster", "Caster", "Caster"),
    ("critical", "Critical", "Critical"),
    ("speed", "Hız", "Speed"),
    ("ailment", "Ailment", "Ailment"),
    ("minion", "Minion", "Minion"),
    ("gem", "Gem seviyesi", "Gem level"),
];

/// What a family does, without its numbers: the same on both of two compared kinds.
fn letters(f: &Family) -> String {
    f.t[0].2.chars().filter(char::is_ascii_alphabetic).collect::<String>().to_ascii_lowercase()
}

/// The best tier an item level reaches.
fn reach(f: &Family, ilvl: u32) -> Option<usize> {
    f.t.iter().position(|t| t.1 <= ilvl)
}

pub fn show(u: &mut Ui, ui: &mut egui::Ui) {
    let before = u.kept.mods.clone();
    section(ui, |ui| {
        let names: Vec<(String, &str)> = data::tables().groups.keys().map(|g| (g.clone(), g.as_str())).collect();
        row(ui, |ui| {
            combo(ui, "eşya türü", &names, &mut u.kept.mods.group);
            muted(ui, tr("karşılaştır:", "compare with:"));
            let second: Vec<(String, &str)> = std::iter::once((String::new(), tr("yok", "nothing"))).chain(names.iter().filter(|n| n.0 != u.kept.mods.group).cloned()).collect();
            combo(ui, "ikinci tür", &second, &mut u.kept.mods.other);
            field(ui, &mut u.mods.q, tr("Mod ara", "Search mod"), 190.0);
        });
        if u.kept.mods.other == u.kept.mods.group {
            u.kept.mods.other.clear();
        }
        level(ui, &mut u.kept.mods.ilvl, &u.kept.mods.group);
        let all = data::tables();
        let has: BTreeSet<&str> = all.groups.get(&u.kept.mods.group).into_iter().flatten().flat_map(|i| all.families[*i].g.iter().map(|g| g.as_str())).collect();
        if !has.contains(u.mods.tag.as_str()) {
            u.mods.tag.clear();
        }
        chips(ui, |ui| {
            if pill(ui, tr("Hepsi", "All"), u.mods.tag.is_empty()).clicked() {
                u.mods.tag.clear();
            }
            for (key, turkish, english) in TAGS.iter().filter(|t| has.contains(t.0)) {
                let on = u.mods.tag == *key;
                if pill(ui, tr(turkish, english), on).clicked() {
                    u.mods.tag = if on { String::new() } else { key.to_string() };
                }
            }
        });
        muted(ui, tr("Satıra basınca merdiveni açılır: en üst basamak T1, en iyisi. Gelme olasılıkları oyun verisinde yer almıyor, o yüzden burada da yok.", "Press a line to open its ladder: the top rung is T1, the best. The game's data does not give the chances of mods, so they are not shown here."));
    });
    if u.kept.mods != before {
        u.save();
    }
    let m = u.kept.mods.clone();
    let page = &mut u.mods;
    let tag = page.tag.clone();
    let tagged = |f: &Family| tag.is_empty() || f.g.contains(&tag);
    columns(ui, &[1.0, 1.0], 660.0, |ui, i| {
        let (kind, title) = [("p", "Prefix"), ("s", "Suffix")][i];
        let mut own = families(&m.group, kind, &page.q);
        own.retain(|(_, f)| tagged(f));
        let mut second = if m.other.is_empty() { vec![] } else { families(&m.other, kind, &page.q) };
        second.retain(|(_, f)| tagged(f));
        list(ui, |ui| {
            pad(ui, |ui| h2(ui, format!("{title} ({})", own.len())));
            if own.is_empty() {
                empty(ui, if page.q.trim().is_empty() && tag.is_empty() { tr("Bu eşyaya gelmiyor.", "Not on this item.") } else { tr("Bu süzgece uyan mod yok.", "No mod fits this filter.") });
            }
            for (n, f) in own {
                let twin = second.iter().position(|(_, o)| letters(o) == letters(f) && o.d == f.d).map(|i| second.remove(i).1);
                let versus = (!m.other.is_empty()).then_some(twin);
                family(ui, page, n, f, m.ilvl, versus);
            }
            if !second.is_empty() {
                pad(ui, |ui| {
                    ui.add_space(6.0);
                    text(ui, tf!("Yalnızca {} ({})", "Only on {} ({})", m.other, second.len()), BODY, VERDIGRIS);
                });
                for (n, f) in second {
                    family(ui, page, n, f, m.ilvl, None);
                }
            }
        });
    });
}

/// The item level as a rail to drag, with a notch where a tier of this item kind begins.
fn level(ui: &mut egui::Ui, ilvl: &mut u32, group: &str) {
    let accent = super::art::accent(super::View::Mods);
    row(ui, |ui| {
        say(ui, tr("Eşya seviyesi", "Item level"));
        let mut v = Some(*ilvl as f64);
        if number(ui, "eşya seviyesi", &mut v, 64.0).changed() {
            *ilvl = v.map_or(1, |v| v.clamp(1.0, 100.0) as u32);
        }
        let all = data::tables();
        let own: Vec<&Family> = all.groups.get(group).into_iter().flatten().map(|i| &all.families[*i]).collect();
        let best = own.iter().filter(|f| reach(f, *ilvl) == Some(0)).count();
        muted(ui, tf!("{best} / {} mod T1 olabilir", "{best} / {} mods can be T1", own.len()));
    });
    let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 40.0), Sense::click_and_drag());
    let rail = Rect::from_min_max(pos2(r.left() + 8.0, r.top() + 12.0), pos2(r.right() - 8.0, r.top() + 18.0));
    let x = |v: f32| rail.left() + rail.width() * (v - 1.0) / 99.0;
    if let Some(at) = resp.interact_pointer_pos().filter(|_| resp.dragged() || resp.clicked()) {
        *ilvl = (1.0 + (at.x - rail.left()) / rail.width() * 99.0).round().clamp(1.0, 100.0) as u32;
    }
    name(ui, &resp, "seviye çubuğu");
    let p = ui.painter();
    p.rect_filled(rail, 3.0, LINE);
    let here = x(*ilvl as f32);
    p.rect_filled(Rect::from_min_max(rail.min, pos2(here, rail.bottom())), 3.0, fade(accent, 0.7));
    // The more top tiers begin at a level, the higher its notch.
    let all = data::tables();
    let mut starts = [0u32; 101];
    for i in all.groups.get(group).into_iter().flatten() {
        starts[(all.families[*i].t[0].1 as usize).min(100)] += 1;
    }
    let most = *starts.iter().max().unwrap_or(&1) as f32;
    for (v, n) in starts.iter().enumerate().filter(|(v, n)| **n > 0 && *v > 0) {
        let up = 3.0 + 8.0 * *n as f32 / most.max(1.0);
        p.vline(x(v as f32), Rangef::new(rail.top() - up, rail.top() - 1.0), Stroke::new(1.5_f32, if v as u32 <= *ilvl { accent } else { AXIS }));
    }
    for v in [1, 25, 50, 75, 100] {
        p.text(pos2(x(v as f32), rail.bottom() + 5.0), Align2::CENTER_TOP, v.to_string(), body(11.5), INK2);
    }
    halo(p, pos2(here, rail.center().y), 6.0, 17.0, fade(accent, 0.5));
    p.circle(pos2(here, rail.center().y), 7.0, COAL, Stroke::new(2.0_f32, MOLTEN));
    focus_ring(ui, &resp, r, 2.0);
    resp.on_hover_cursor(CursorIcon::ResizeHorizontal).on_hover_text(tr("Çentikler T1'in başladığı seviyeler", "The notches are the levels where T1 begins"));
}

/// `versus`: with a second item kind, what the same modifier is there.
fn family(ui: &mut egui::Ui, page: &mut Page, n: usize, f: &Family, ilvl: u32, versus: Option<Option<&Family>>) {
    let at = reach(f, ilvl);
    let (ink, side) = match at {
        Some(i) => (INK, format!("T{} / {}", i + 1, f.t.len())),
        None => (INK2, tf!("seviye {} ister", "needs level {}", f.t.last().map_or(0, |t| t.1))),
    };
    let open = page.open.contains(&n);
    let side = ui.painter().layout_no_wrap(side, body(SMALL), INK2);
    let mut job = text::LayoutJob::simple(f.t[at.unwrap_or(0)].2.clone(), body(BODY), ink, (ui.available_width() - 32.0 - side.size().x - 14.0).max(80.0));
    let origin: Vec<&str> = (f.d > 0).then_some("desecrated").into_iter().chain(lord(f)).collect();
    if !origin.is_empty() {
        job.append(&format!("\n{}", origin.join(" · ")), 0.0, TextFormat::simple(body(SMALL), INK2));
    }
    match versus {
        Some(Some(o)) if o.t.iter().map(|t| &t.2).ne(f.t.iter().map(|t| &t.2)) => {
            let there = reach(o, ilvl).map_or("—".into(), |i| o.t[i].2.replace('\n', " / "));
            job.append(&tf!("\norada {there}", "\nthere {there}"), 0.0, TextFormat::simple(body(SMALL), VERDIGRIS));
        }
        Some(None) => job.append(tr("\nyalnızca burada", "\nonly here"), 0.0, TextFormat::simple(body(SMALL), super::art::accent(super::View::Mods))),
        _ => {}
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
    if open {
        ladder(ui, f, ilvl);
    }
}

/// The tiers as rungs between two poles: glowing up to where the item level reaches, cold above.
fn ladder(ui: &mut egui::Ui, f: &Family, ilvl: u32) {
    let accent = super::art::accent(super::View::Mods);
    let at = reach(f, ilvl);
    let wide = ui.available_width();
    let (left, right) = (58.0, wide - 16.0);
    let words: Vec<_> = f
        .t
        .iter()
        .enumerate()
        .map(|(i, (own, _, what))| {
            let on = at.is_some_and(|a| i >= a);
            let mut job = text::LayoutJob::simple(what.replace('\n', " / "), body(13.5), if on { INK } else { INK2 }, right - left - 76.0);
            job.append(own, 8.0, TextFormat::simple(body(12.0), INK2));
            ui.painter().layout_job(job)
        })
        .collect();
    let mark = 24.0;
    let high: f32 = words.iter().map(|g| g.size().y + 13.0).sum::<f32>() + mark + 18.0;
    let (r, _) = ui.allocate_exact_size(vec2(wide, high), Sense::hover());
    if !ui.is_rect_visible(r) {
        return;
    }
    let p = ui.painter();
    p.rect_filled(r, 0.0, TILE);
    let poles = (r.left() + left, r.left() + right);
    let mut y = r.top() + 8.0;
    let mut here = None;
    let first = y;
    for (i, g) in words.into_iter().enumerate() {
        if at == Some(i) {
            here = Some(y + mark / 2.0);
            y += mark;
        }
        let h = g.size().y + 13.0;
        let on = at.is_some_and(|a| i >= a);
        let best = at == Some(i);
        let rung = y + h - 3.0;
        let c = if best { MOLTEN } else if on { fade(accent, 0.75) } else { AXIS };
        if best {
            p.rect_filled(Rect::from_min_max(pos2(poles.0, y), pos2(poles.1, rung)), 0.0, fade(accent, 0.12));
        }
        p.line_segment([pos2(poles.0, rung + 1.5), pos2(poles.1, rung + 1.5)], Stroke::new(1.0_f32, Color32::BLACK));
        p.line_segment([pos2(poles.0, rung), pos2(poles.1, rung)], Stroke::new(if best { 3.0_f32 } else { 2.0 }, c));
        p.text(pos2(poles.0 - 12.0, y + h / 2.0 - 1.0), Align2::RIGHT_CENTER, format!("T{}", i + 1), display(if best { 17.0 } else { 14.0 }), if on { MOLTEN } else { INK2 });
        p.text(pos2(poles.1 - 10.0, y + h / 2.0 - 1.0), Align2::RIGHT_CENTER, tf!("sv {}", "lv {}", f.t[i].1), body(SMALL), if on { INK } else { INK2 });
        p.galley(pos2(poles.0 + 12.0, y + 4.0), g, INK);
        y += h;
    }
    let here = here.unwrap_or(y + mark / 2.0);
    let end = r.bottom() - 4.0;
    for x in [poles.0, poles.1] {
        p.vline(x, Rangef::new(first, here), Stroke::new(3.0_f32, AXIS));
        p.vline(x, Rangef::new(here, end), Stroke::new(3.0_f32, fade(accent, 0.8)));
    }
    // Where the item stands.
    let label = p.layout_no_wrap(tf!("eşya seviyesi {ilvl}", "item level {ilvl}"), body(12.0), COAL);
    let tag = Rect::from_center_size(pos2((poles.0 + poles.1) / 2.0, here), label.size() + vec2(18.0, 4.0));
    p.line_segment([pos2(poles.0, here), pos2(poles.1, here)], Stroke::new(1.0_f32, fade(MOLTEN, 0.5)));
    p.rect_filled(tag, 8.0, MOLTEN);
    p.galley(tag.center() - label.size() / 2.0, label, COAL);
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
    fn tags_exist_and_twins_are_found() {
        let all = data::tables();
        assert!(TAGS.iter().all(|t| all.families.iter().any(|f| f.g.iter().any(|g| g == t.0))));
        let (rings, belts) = (families("Rings", "p", "maximum life"), families("Belts", "p", "maximum life"));
        assert!(rings.iter().any(|a| belts.iter().any(|b| letters(a.1) == letters(b.1))));
        let f = rings[0].1;
        assert!(reach(f, 100) == Some(0) && reach(f, 0).is_none());
    }

    #[test]
    fn a_lord_is_not_mana() {
        let all = data::tables();
        let has = |f: &Family| f.t[0].2.to_lowercase().contains("mana") || f.g.iter().any(|g| g.split('_').any(|w| w == "mana"));
        for (g, k) in all.groups.keys().flat_map(|g| [(g, "p"), (g, "s")]) {
            assert!(families(g, k, "mana").iter().all(|f| has(f.1)), "{g}");
        }
        let own: Vec<_> = all.groups.keys().flat_map(|g| families(g, "s", "Amanamu")).collect();
        assert!(!own.is_empty() && own.iter().all(|f| lord(f.1) == Some("Amanamu")));
    }

    #[test]
    fn finds_by_text_and_by_word() {
        assert!(families("Rings", "p", "MAXIMUM life").iter().all(|f| f.1.t[0].2.to_lowercase().contains("maximum life")));
        assert!(!families("Rings", "s", "resistance").is_empty() && families("Rings", "p", "yok böyle").is_empty());
        assert!(families("yok", "p", "").is_empty());
        // In Turkish as in the panel: "can" is life, not what can be.
        let life = families("Rings", "p", "can");
        assert!(!life.is_empty() && life.iter().all(|f| f.1.t[0].2.to_lowercase().contains("life") || f.1.g.iter().any(|g| g.contains("life"))));
        assert!(families("Rings", "s", "ateş direnci").iter().any(|f| f.1.t[0].2.contains("Fire Resistance")));
    }
}
