//! Hikâye: perdelerin bölgeleri sırayla, kalıcı ödüller ve işaretleri.

use super::kit::*;
use super::Ui;
use crate::data;
use egui::epaint::{Mesh, Vertex, WHITE_UV};
use egui::text::{LayoutJob, TextFormat};
use egui::*;

/// Area, what it gives and how: PoB's data for acts 1 to 4, theclick.gg's list for 1.0 for 5 and 6.
pub const REWARDS: [(&str, &str, &str); 19] = [
    ("G1_2", "+%10 Cold Resistance", "Beira'yı öldür, düşen kafayı kullan"),
    ("G1_11", "+2 Weapon Set Passive", "The Crowbell"),
    ("G1_12", "+30 Spirit", "The King in the Mists"),
    ("G1_13_1", "+2 Weapon Set Passive", "Una'nın lavtasını bul ve geri götür"),
    ("G1_15", "+20 Maximum Life", "Candlemass' Essence"),
    ("G2_4_1", "+2 Weapon Set Passive", "Kabala, Constrictor Queen"),
    ("G2_8", "+2 Weapon Set Passive", "Final Letter'ı bul, Shambrin'e götür"),
    ("G2_9_2", "+%10 Lightning Resistance", "Sisters of Garukhan sunağı"),
    ("G3_3", "+2 Weapon Set Passive", "Mighty Silverfist"),
    ("G3_7", "+30 Spirit", "Gemrot Skull"),
    ("G3_6_1", "+%10 Fire Resistance", "The Flame Core"),
    ("G3_16", "+2 Weapon Set Passive", "Sacrificial Heart'ı sunakta kullan"),
    ("G4_2_2", "+2 Weapon Set Passive", "Dark Mists görevini bitir, Tujen'le konuş"),
    ("G4_4_1", "%5 Maximum Mana", "Navali"),
    ("G4_4_2", "+2 Weapon Set Passive", "Yama the White, Tattoo of Hinekora ödülü"),
    ("G5_6", "+2 Weapon Set Passive", "Thrax, Dear Veronica görevi"),
    ("G5_4", "+2 Weapon Set Passive", "Armando, Pleasure and Pain görevi"),
    ("G6_5", "+2 Weapon Set Passive", "Oriana, the Fractured"),
    ("G6_6_1", "+2 Weapon Set Passive", "The Beast'ten sonra Doryani ile konuş"),
];

#[derive(Default)]
pub struct Page {
    /// Chosen act; `None` follows the character.
    pub act: Option<u32>,
}

type Reward = (&'static str, &'static str, &'static str);

/// Text pieces and numbers in turn, so "G1_2" comes before "G1_13".
fn natural(id: &str) -> Vec<(u8, u64, String)> {
    let mut out: Vec<(u8, u64, String)> = vec![];
    for c in id.chars() {
        match (c.to_digit(10), out.last_mut()) {
            (Some(d), Some((1, n, _))) => *n = *n * 10 + d as u64,
            (Some(d), _) => out.push((1, d as u64, String::new())),
            // An underscore comes before everything, as it does in a dictionary.
            (None, _) => out.push((if c == '_' { 0 } else { 2 }, 0, c.to_lowercase().to_string())),
        }
    }
    out
}

/// Code, name and level of an act's areas in the order they are visited.
fn stops(act: u32) -> Vec<(&'static str, &'static str, u32)> {
    let areas = data::tables().areas.iter().filter(|(_, a)| a.1 == act && a.3 == "c");
    let mut all: Vec<_> = areas.map(|(id, a)| (id.as_str(), a.0.as_str(), a.2)).collect();
    all.sort_by_cached_key(|(id, _, level)| (*level, natural(id)));
    let mut seen = std::collections::HashSet::new();
    all.retain(|a| seen.insert(a.1));
    all
}

fn act_of(code: &str) -> Option<u32> {
    code.chars().nth(1)?.to_digit(10).filter(|a| (1..=6).contains(a))
}

/// A reward with its box; `true` when it was pressed.
fn gift(ui: &mut egui::Ui, r: &Reward, taken: bool) -> bool {
    let mut job = LayoutJob::simple(r.1.into(), body(BODY), if taken { INK2 } else { GOOD }, 0.0);
    job.append(r.2, 8.0, TextFormat { valign: Align::Center, ..TextFormat::simple(body(SMALL), INK2) });
    let mut on = taken;
    check_job(ui, &mut on, &format!("ödül {} {}", r.0, r.1), job).changed()
}

pub fn show(u: &mut Ui, ui: &mut egui::Ui) {
    let d = u.d.clone();
    let zone = d.zone.as_ref();
    let here = zone.filter(|z| z.kind == "c" || z.kind == "t");
    let act = u.guide.act.or(here.and_then(|z| act_of(&z.code))).unwrap_or(1);
    let mut pressed: Option<&str> = None;
    section(ui, |ui| {
        between(ui, 660.0, |ui, side| {
            if side == 0 {
                h2(ui, "Hikâye rehberi");
                return;
            }
            let mut acts = [1, 2, 3, 4, 5, 6];
            if ui.layout().prefer_right_to_left() {
                acts.reverse();
            }
            ui.spacing_mut().item_spacing.x = 6.0;
            for a in acts {
                if pill(ui, &format!("Perde {a}"), a == act).clicked() {
                    u.guide.act = Some(a);
                }
            }
        });
        let place = match here {
            None => "Hikâyede ilerlerken bulunduğun bölge burada işaretlenir.".to_string(),
            Some(z) => {
                let all = data::tables();
                let mut next: Vec<&str> = vec![];
                for n in all.links.get(&z.code).into_iter().flatten().filter_map(|c| all.areas.get(c)) {
                    if !next.contains(&n.0.as_str()) {
                        next.push(&n.0);
                    }
                }
                let on = if next.is_empty() { String::new() } else { format!(" Buradan: {}.", next.join(", ")) };
                format!("Şu an {} bölgesindesin.{on}", z.name)
            }
        };
        let less = if act > 1 { format!("%{} düşük.", (act - 1) * 10) } else { "normal.".into() };
        muted(ui, format!("{place} Bu perdede tüm elemental resistance'ların {less} Hikâye bitince ceza %60 olur."));
    });
    let taken = u.kept.rewards.clone();
    let has = |id: &str| taken.iter().any(|t| t == id);
    let mut clear = false;
    columns(ui, &[1.0, 1.0], 660.0, |ui, i| {
        section(ui, |ui| {
            if i == 0 {
                h2(ui, "Bölgeler");
                ui.add_space(4.0);
                ui.spacing_mut().item_spacing.y = 0.0;
                let all = stops(act);
                for (n, (id, area, level)) in all.iter().enumerate() {
                    let own: Vec<&Reward> = REWARDS.iter().filter(|r| r.0 == *id).collect();
                    let now = zone.is_some_and(|z| z.name == *area);
                    stop(ui, (n == 0, n + 1 == all.len()), now, (!own.is_empty()).then(|| has(id)), *level, |ui| {
                        say(ui, *area);
                        for r in own {
                            if gift(ui, r, has(r.0)) {
                                pressed = Some(r.0);
                            }
                        }
                    });
                }
                return;
            }
            between(ui, 200.0, |ui, side| {
                if side == 0 {
                    h2(ui, "Kalıcı ödüller");
                } else {
                    muted(ui, format!("{} / {}", taken.len(), REWARDS.len()));
                }
            });
            muted(ui, "Karakterine kalıcı güç veren görevler. Aldıklarını işaretle; yeni karakterde sıfırla.");
            let mut left = REWARDS.iter().filter(|r| !has(r.0)).peekable();
            if left.peek().is_none() {
                say(ui, "Hepsini aldın.");
            }
            for r in left {
                let y = ui.cursor().top();
                ui.painter().hline(ui.available_rect_before_wrap().x_range(), y, Stroke::new(1.0_f32, LINE));
                ui.add_space(5.0);
                ui.spacing_mut().item_spacing.y = 5.0;
                let area = data::tables().areas.get(r.0).map_or("", |a| &a.0);
                text(ui, format!("{area} (perde {})", &r.0[1..2]), SMALL, INK);
                if gift(ui, r, false) {
                    pressed = Some(r.0);
                }
            }
            ui.add_space(4.0);
            muted(ui, "Listede olmayan iki ödül daha var: Gemcrust Skull (+40 Spirit) ve Mysterious Vial (%5 Maximum Life). Hangi bölgede oldukları kesin değil.");
            if !taken.is_empty() && btn(ui, "Sıfırla").clicked() {
                clear = true;
            }
        });
    });
    if let Some(id) = pressed {
        if has(id) {
            u.kept.rewards.retain(|r| r != id);
        } else {
            u.kept.rewards.push(id.into());
        }
    }
    if clear {
        u.kept.rewards.clear();
    }
    if clear || pressed.is_some() {
        u.save();
        ui.ctx().request_repaint();
    }
}

/// One area on the path: `ends` says if it is the first or last, `gift` if it has a reward and whether that was taken.
fn stop(ui: &mut egui::Ui, ends: (bool, bool), now: bool, gift: Option<bool>, level: u32, add: impl FnOnce(&mut egui::Ui)) {
    let under = ui.painter().add(Shape::Noop);
    let path = ui.painter().add(Shape::Noop);
    let full = ui.available_rect_before_wrap();
    let level = ui.painter().layout_no_wrap(format!("sv {level}"), body(SMALL), INK2);
    let inner = Rect::from_min_max(full.min + vec2(30.0, 5.0), pos2(full.right() - level.size().x - 14.0, f32::INFINITY));
    let mut child = ui.new_child(UiBuilder::new().max_rect(inner).layout(Layout::top_down(Align::Min)));
    child.set_width(inner.width());
    child.spacing_mut().item_spacing.y = 4.0;
    add(&mut child);
    let r = Rect::from_min_max(full.min, pos2(full.right(), child.min_rect().bottom() + 5.0));
    ui.allocate_rect(r, Sense::hover());
    let p = ui.painter();
    p.galley(pos2(r.right() - level.size().x - 4.0, r.top() + 6.0), level, INK2);
    let c = pos2(r.left() + 10.0, r.top() + 14.0);
    let line = (if ends.0 { c.y } else { r.top() })..=(if ends.1 { c.y } else { r.bottom() });
    p.set(path, Shape::line_segment([pos2(c.x, *line.start()), pos2(c.x, *line.end())], Stroke::new(2.0_f32, LINE)));
    if now {
        let mut m = Mesh::default();
        for (at, a) in [(r.left_top(), 0.16), (r.left_bottom(), 0.16), (r.right_top(), 0.0), (r.right_bottom(), 0.0)] {
            m.vertices.push(Vertex { pos: at, uv: WHITE_UV, color: fade(Color32::from_rgb(255, 176, 74), a) });
        }
        m.add_triangle(0, 1, 2);
        m.add_triangle(1, 2, 3);
        p.set(under, m);
    }
    let size = if now { 8.0 } else { 5.0 };
    if now || gift == Some(true) {
        glow(p, c, size, 0.7);
    }
    let fill = if gift == Some(true) { MOLTEN } else { VOID };
    p.circle(c, size - 0.75, fill, Stroke::new(1.5_f32, if now || gift.is_some() { MOLTEN } else { AXIS }));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn same_path_as_before() {
        let v: serde_json::Value = serde_json::from_str(include_str!("../../data/deneme.json")).unwrap();
        for (n, act) in v["zones"].as_array().unwrap().iter().enumerate() {
            let own: Vec<&str> = stops(n as u32 + 1).iter().map(|s| s.0).collect();
            assert_eq!(serde_json::json!(own), *act, "perde {}", n + 1);
        }
    }

    #[test]
    fn every_reward_has_its_area() {
        for (id, ..) in REWARDS {
            let a = data::tables().areas.get(id).unwrap_or_else(|| panic!("{id}"));
            assert_eq!(Some(a.1), act_of(id), "{id}");
        }
        assert_eq!((act_of("G4_town"), act_of("MapPlaza"), act_of("")), (Some(4), None, None));
    }
}
