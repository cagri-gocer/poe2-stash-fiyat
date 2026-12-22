//! Hikâye: perdelerin bölgeleri sırayla, kalıcı ödüller ve işaretleri.

use super::kit::*;
use super::{art, hud, Ui, View};
use crate::data;
use crate::lang::t;
use crate::visits::{self, Acts};
use egui::epaint::{Mesh, Vertex, WHITE_UV};
use egui::text::{LayoutJob, TextFormat};
use egui::*;
use std::sync::{Mutex, MutexGuard};

/// Area, what it gives and how: PoB's data for acts 1 to 4, theclick.gg's list for 1.0 for 5 and 6.
const REWARDS: [(&str, [&str; 2], [&str; 2]); 19] = [
    ("G1_2", ["+%10 Cold Resistance", "+10% Cold Resistance"], ["Beira'yı öldür, düşen kafayı kullan", "Kill Beira, use the head she drops"]),
    ("G1_11", ["+2 Weapon Set Passive", "+2 Weapon Set Passive"], ["The Crowbell", "The Crowbell"]),
    ("G1_12", ["+30 Spirit", "+30 Spirit"], ["The King in the Mists", "The King in the Mists"]),
    ("G1_13_1", ["+2 Weapon Set Passive", "+2 Weapon Set Passive"], ["Una'nın lavtasını bul ve geri götür", "Find Una's lute and take it back"]),
    ("G1_15", ["+20 Maximum Life", "+20 Maximum Life"], ["Candlemass' Essence", "Candlemass' Essence"]),
    ("G2_4_1", ["+2 Weapon Set Passive", "+2 Weapon Set Passive"], ["Kabala, Constrictor Queen", "Kabala, Constrictor Queen"]),
    ("G2_8", ["+2 Weapon Set Passive", "+2 Weapon Set Passive"], ["Final Letter'ı bul, Shambrin'e götür", "Find the Final Letter, take it to Shambrin"]),
    ("G2_9_2", ["+%10 Lightning Resistance", "+10% Lightning Resistance"], ["Sisters of Garukhan sunağı", "Shrine of the Sisters of Garukhan"]),
    ("G3_3", ["+2 Weapon Set Passive", "+2 Weapon Set Passive"], ["Mighty Silverfist", "Mighty Silverfist"]),
    ("G3_7", ["+30 Spirit", "+30 Spirit"], ["Gemrot Skull", "Gemrot Skull"]),
    ("G3_6_1", ["+%10 Fire Resistance", "+10% Fire Resistance"], ["The Flame Core", "The Flame Core"]),
    ("G3_16", ["+2 Weapon Set Passive", "+2 Weapon Set Passive"], ["Sacrificial Heart'ı sunakta kullan", "Use the Sacrificial Heart on the altar"]),
    ("G4_2_2", ["+2 Weapon Set Passive", "+2 Weapon Set Passive"], ["Dark Mists görevini bitir, Tujen'le konuş", "Finish the Dark Mists quest, talk to Tujen"]),
    ("G4_4_1", ["%5 Maximum Mana", "5% Maximum Mana"], ["Navali", "Navali"]),
    ("G4_4_2", ["+2 Weapon Set Passive", "+2 Weapon Set Passive"], ["Yama the White, Tattoo of Hinekora ödülü", "Yama the White, reward of Tattoo of Hinekora"]),
    ("G5_6", ["+2 Weapon Set Passive", "+2 Weapon Set Passive"], ["Thrax, Dear Veronica görevi", "Thrax, quest Dear Veronica"]),
    ("G5_4", ["+2 Weapon Set Passive", "+2 Weapon Set Passive"], ["Armando, Pleasure and Pain görevi", "Armando, quest Pleasure and Pain"]),
    ("G6_5", ["+2 Weapon Set Passive", "+2 Weapon Set Passive"], ["Oriana, the Fractured", "Oriana, the Fractured"]),
    ("G6_6_1", ["+2 Weapon Set Passive", "+2 Weapon Set Passive"], ["The Beast'ten sonra Doryani ile konuş", "Talk to Doryani after The Beast"]),
];

/// Area, what it gives and how, in the chosen language.
type Reward = (&'static str, &'static str, &'static str);

pub fn rewards() -> impl ExactSizeIterator<Item = Reward> + Clone {
    REWARDS.iter().map(|(area, what, how)| (*area, t(what[0], what[1]), t(how[0], how[1])))
}

/// The areas whose reward was taken, shared by the window and the panel over the game.
static TAKEN: Mutex<Vec<String>> = Mutex::new(vec![]);

fn taken() -> MutexGuard<'static, Vec<String>> {
    TAKEN.lock().unwrap_or_else(|e| e.into_inner())
}

/// Hands the saved marks to the panel, once at the start and whenever the page changed them.
pub fn publish(marks: &[String]) {
    *taken() = marks.to_vec();
}

/// Takes over and saves what was ticked over the game; `true` if anything was.
pub fn sync(u: &mut Ui) -> bool {
    let now = taken().clone();
    if now == u.kept.rewards {
        return false;
    }
    u.kept.rewards = now;
    u.save();
    true
}

#[derive(Default)]
pub struct Page {
    /// Chosen act; `None` follows the character.
    pub act: Option<u32>,
}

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

/// Names of the areas next to one.
fn ways(code: &str) -> Vec<&'static str> {
    let all = data::tables();
    let mut next: Vec<&str> = vec![];
    for n in all.links.get(code).into_iter().flatten().filter_map(|c| all.areas.get(c)) {
        if !next.contains(&n.0.as_str()) {
            next.push(&n.0);
        }
    }
    next
}

fn penalty(act: u32) -> String {
    if act > 1 {
        tf!("Bu perdede tüm elemental resistance'ların %{} düşük, hikâye bitince ceza %60 olur.", "In this act all your elemental resistances are {}% lower; after the campaign the penalty is 60%.", (act - 1) * 10)
    } else {
        t("Elemental resistance cezası her perdede %10 artar, hikâye bitince %60 olur.", "The elemental resistance penalty grows by 10% every act and ends at 60%.").into()
    }
}

/// The six acts as milestones on one road: this character's time and the best one.
fn clocks(ui: &mut egui::Ui, a: &Acts, act: u32) {
    let timed = a.now.iter().any(|s| *s > 0) || a.best.iter().any(Option::is_some);
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), if timed { 74.0 } else { 40.0 }), Sense::hover());
    let p = ui.painter();
    let step = r.width() / 6.0;
    let y = r.top() + 17.0;
    let at = |i: usize| pos2(r.left() + step * (i as f32 + 0.5), y);
    let tone = art::accent(View::Guide);
    p.line_segment([at(0), at(5)], Stroke::new(2.0_f32, LINE));
    for i in 0..6 {
        let (c, now) = (at(i), i as u32 + 1 == act);
        if a.done[i] && i < 5 {
            p.line_segment([c, at(i + 1)], Stroke::new(2.0_f32, tone));
        }
        if now {
            halo(p, c, 12.0, 26.0, fade(tone, 0.5));
        }
        p.circle(c, 13.0, if a.done[i] { tone } else { VOID }, Stroke::new(1.6_f32, if now || a.done[i] { tone } else { AXIS }));
        p.text(c, Align2::CENTER_CENTER, i + 1, display(15.0), if a.done[i] { COAL } else if now { tone } else { INK2 });
        if !timed {
            continue;
        }
        let time = if a.now[i] > 0 { clock(a.now[i]) } else { "–".into() };
        p.text(c + vec2(0.0, 20.0), Align2::CENTER_TOP, time, body(13.5), if a.now[i] > 0 { INK } else { INK2 });
        if let Some(b) = a.best[i] {
            let words = if step > 92.0 { tf!("en iyi {}", "best {}", clock(b)) } else { clock(b) };
            p.text(c + vec2(0.0, 38.0), Align2::CENTER_TOP, words, body(11.5), if a.done[i] && a.now[i] == b { GOOD } else { INK2 });
        }
    }
    if a.now.iter().all(|s| *s == 0) {
        muted(ui, t("Yeni bir karakterle ilk bölgeye girdiğinde perde sürelerin sayılmaya başlar.", "Your act times start counting when a new character enters the first area."));
    }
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
                h2(ui, t("Yolun", "Your road"));
                return;
            }
            let mut acts = [1, 2, 3, 4, 5, 6];
            if ui.layout().prefer_right_to_left() {
                acts.reverse();
            }
            ui.spacing_mut().item_spacing.x = 6.0;
            for a in acts {
                if pill(ui, &tf!("Perde {a}", "Act {a}"), a == act).clicked() {
                    u.guide.act = Some(a);
                }
            }
        });
        let road = Road::default();
        let mut on = hud::place(&road).on;
        let what = t("Bulunduğun perdenin yolu küçük bir panelde oyunun üstünde durur", "The way through your act stays over the game in a small panel");
        if check(ui, &mut on, t("Oyunun üstünde göster", "Show over the game")).on_hover_text(what).changed() {
            hud::change(&road, |p| p.on = on);
        }
        let place = match here {
            None => t("Hikâyede ilerlerken bulunduğun bölge burada işaretlenir.", "While you play the campaign, the area you are in is marked here.").to_string(),
            Some(z) => {
                let next = ways(&z.code);
                let on = if next.is_empty() { String::new() } else { tf!(" Buradan: {}.", " From here: {}.", next.join(", ")) };
                tf!("Şu an {} bölgesindesin.{on}", "You are in {}.{on}", z.name)
            }
        };
        muted(ui, format!("{place} {}", penalty(act)));
        ui.add_space(6.0);
        clocks(ui, &visits::acts(&u.maps.visits), act);
    });
    let taken = u.kept.rewards.clone();
    let has = |id: &str| taken.iter().any(|t| t == id);
    let mut clear = false;
    columns(ui, &[1.0, 1.0], 660.0, |ui, i| {
        section(ui, |ui| {
            if i == 0 {
                h2(ui, t("Bölgeler", "Areas"));
                ui.add_space(4.0);
                ui.spacing_mut().item_spacing.y = 0.0;
                let all = stops(act);
                for (n, (id, area, level)) in all.iter().enumerate() {
                    let own: Vec<Reward> = rewards().filter(|r| r.0 == *id).collect();
                    let now = zone.is_some_and(|z| z.name == *area);
                    stop(ui, (n == 0, n + 1 == all.len()), now, (!own.is_empty()).then(|| has(id)), *level, |ui| {
                        say(ui, *area);
                        for r in &own {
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
                    h2(ui, t("Kalıcı ödüller", "Permanent rewards"));
                } else {
                    muted(ui, format!("{} / {}", taken.len(), REWARDS.len()));
                }
            });
            muted(ui, t("Karakterine kalıcı güç veren görevler. Aldıklarını işaretle; yeni karakterde sıfırla.", "Quests that make your character stronger for good. Tick what you took; reset for a new character."));
            let mut left = rewards().filter(|r| !has(r.0)).peekable();
            if left.peek().is_none() {
                say(ui, t("Hepsini aldın.", "You have them all."));
            }
            for r in left {
                let y = ui.cursor().top();
                ui.painter().hline(ui.available_rect_before_wrap().x_range(), y, Stroke::new(1.0_f32, LINE));
                ui.add_space(5.0);
                ui.spacing_mut().item_spacing.y = 5.0;
                let area = data::tables().areas.get(r.0).map_or("", |a| &a.0);
                text(ui, tf!("{area} (perde {})", "{area} (act {})", &r.0[1..2]), SMALL, INK);
                if gift(ui, &r, false) {
                    pressed = Some(r.0);
                }
            }
            ui.add_space(4.0);
            muted(ui, t("Listede olmayan iki ödül daha var: Gemcrust Skull (+40 Spirit) ve Mysterious Vial (%5 Maximum Life). Hangi bölgede oldukları kesin değil.", "Two more are not on the list: Gemcrust Skull (+40 Spirit) and Mysterious Vial (5% Maximum Life). Their areas are not certain."));
            if !taken.is_empty() && btn(ui, t("Sıfırla", "Reset")).clicked() {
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
        publish(&u.kept.rewards);
        u.save();
        ui.ctx().request_repaint();
    }
}

/// One area on the path: `ends` says if it is the first or last, `gift` if it has a reward and whether that was taken.
fn stop(ui: &mut egui::Ui, ends: (bool, bool), now: bool, gift: Option<bool>, level: u32, add: impl FnOnce(&mut egui::Ui)) {
    let under = ui.painter().add(Shape::Noop);
    let path = ui.painter().add(Shape::Noop);
    let full = ui.available_rect_before_wrap();
    let level = ui.painter().layout_no_wrap(tf!("sv {level}", "lvl {level}"), body(SMALL), INK2);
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

/// The way through the act, small over the game.
#[derive(Default)]
pub struct Road {
    zone: Option<crate::log::Zone>,
    acts: Acts,
}

impl hud::Panel for Road {
    fn id(&self) -> &'static str {
        "rehber"
    }
    fn title(&self) -> String {
        let act = self.zone.as_ref().and_then(|z| act_of(&z.code));
        act.map_or(t("Hikâye", "Campaign").into(), |a| tf!("Perde {a}", "Act {a}"))
    }
    fn first(&self) -> hud::Place {
        hud::Place { on: false, x: 1.0, y: 0.32, ..Default::default() }
    }
    fn width(&self, small: bool) -> f32 {
        if small { 230.0 } else { 300.0 }
    }
    fn key(&mut self, w: &hud::World) -> Option<u64> {
        let l = w.app.log();
        self.zone = l.zone.clone().filter(|z| z.kind == "c" || z.kind == "t");
        let act = act_of(&self.zone.as_ref()?.code)?;
        self.acts = visits::acts(&l.visits.until(l.now + if crate::window::game_open() { l.quiet() } else { 0 }));
        drop(l);
        Some(hud::hash((act, self.zone.as_ref().map(|z| z.code.clone()), self.acts, &*taken())))
    }
    fn draw(&mut self, ui: &mut egui::Ui, _: &hud::World, small: bool) {
        let Some(z) = self.zone.clone() else { return };
        let act = act_of(&z.code).unwrap_or(1);
        let marks = taken().clone();
        let has = |id: &str| marks.iter().any(|m| m == id);
        let i = act as usize - 1;
        sides(ui, Vec2::ZERO, |ui, side| {
            if side == 0 {
                say(ui, &z.name);
            } else if self.acts.now[i] > 0 {
                // Green while the best time can still be beaten.
                let good = self.acts.best[i].is_none_or(|b| self.acts.now[i] <= b);
                text(ui, clock(self.acts.now[i]), BODY, if good { GOOD } else { AMBER });
            }
        });
        if let Some(b) = self.acts.best[i].filter(|_| !small && self.acts.now[i] > 0) {
            muted(ui, tf!("bu perdede en iyin {}", "your best for this act {}", clock(b)));
        }
        let mut hit = None;
        let here: Vec<Reward> = rewards().filter(|r| r.0 == z.code).collect();
        for r in &here {
            if gift(ui, r, has(r.0)) {
                hit = Some(r.0);
            }
        }
        // The nearest reward that is still to be had, in the order the areas come.
        let order = stops(act);
        let place = |id: &str| order.iter().position(|s| s.0 == id).unwrap_or(0);
        let mut left: Vec<Reward> = rewards().filter(|r| act_of(r.0) == Some(act) && r.0 != z.code && !has(r.0)).collect();
        left.sort_by_key(|r| place(r.0));
        if left.is_empty() && here.iter().all(|r| has(r.0)) {
            text(ui, t("Bu perdenin kalıcı ödülleri tamam", "All permanent rewards of this act are yours"), SMALL, GOOD);
        }
        for (n, r) in left.iter().take(if small { 1 } else { 3 }).enumerate() {
            if n == 0 {
                muted(ui, t("Sıradaki ödüller", "Next rewards"));
            }
            let area = data::tables().areas.get(r.0).map_or("", |a| &a.0);
            mixed(ui, &[(area, 13.0, INK), ("  ", 13.0, INK), (r.1, 12.5, GOOD)]);
            if !small {
                text(ui, r.2, 12.0, INK2);
            }
        }
        let next = ways(&z.code);
        if !small && !next.is_empty() {
            muted(ui, tf!("Buradan: {}", "From here: {}", next.join(", ")));
        }
        if let Some(id) = hit {
            let mut all = taken();
            if has(id) { all.retain(|m| m != id) } else { all.push(id.into()) }
        }
    }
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
        assert!(rewards().all(|r| !r.1.is_empty() && !r.2.is_empty()));
        for (id, ..) in REWARDS {
            let a = data::tables().areas.get(id).unwrap_or_else(|| panic!("{id}"));
            assert_eq!(Some(a.1), act_of(id), "{id}");
        }
        assert_eq!((act_of("G4_town"), act_of("MapPlaza"), act_of("")), (Some(4), None, None));
    }
}
