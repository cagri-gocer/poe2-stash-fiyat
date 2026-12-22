//! Oyunun arama kutusu için metin üretir: istenmeyen ve istenen modlar, en az sayılar.

use super::kept::{Marks, Saved};
use super::kit::*;
use super::{Ui, View};
use crate::config::Macro;
use crate::data::{self, Token};
use egui::*;

#[derive(Default)]
pub struct Page {
    q: String,
    /// Name for the search to be saved.
    name: String,
}

const KINDS: [(&str, &str); 4] = [("waystone", "Waystone"), ("tablet", "Tablet"), ("relic", "Relic"), ("esya", "Satıcı ve ekipman")];

/// The game takes no longer text.
const LONGEST: usize = 250;
const NOTHING: &str = "Önce aşağıdan en az bir şey seç";

/// Name, label and the search text; # stands for "this number or more".
type Number = (&'static str, &'static str, &'static str);

fn numbers(kind: &str) -> &'static [Number] {
    match kind {
        "waystone" => &[
            ("tier", "Waystone tier", r"ne \(tier #\)"),
            ("iir", "Item Rarity %", "m rarity: .#"),
            ("pack", "Pack Size %", "k size: .#"),
            ("drop", "Waystone Drop Chance %", "chance: .#"),
            ("rev", "Revive", "available: #"),
        ],
        "tablet" => &[("uses", "Kalan kullanım", r"(^|\D)# uses? remain")],
        "esya" => &[
            ("ms", "Hareket hızı %", "#% increased mov"),
            ("life", "Maximum life", "# to maximum lif"),
            ("mana", "Maximum mana", "# to maximum man"),
            ("fire", "Fire resistance %", "#% to fire res"),
            ("cold", "Cold resistance %", "#% to cold res"),
            ("light", "Lightning resistance %", "#% to lightning res"),
            ("chaos", "Chaos resistance %", "#% to chaos res"),
            ("rar", "Item rarity %", "#% increased rar"),
            ("phys", "Increased physical damage %", "#% increased phy"),
            ("spirit", "Spirit", "spirit: #"),
            ("skill", "Tüm skill seviyeleri +", r"\+# to level of all"),
            ("ilvl", "Eşya seviyesi", "item level: #"),
        ],
        _ => &[],
    }
}

/// Matches whole numbers from n up to three digits.
fn at_least(n: f64) -> String {
    let n = n as u64;
    if n == 0 {
        return r"\d+".into();
    }
    let s = n.to_string();
    let any = |k: usize| r"\d".repeat(k);
    let mut out = vec![];
    for (i, c) in s.bytes().enumerate().rev() {
        let d = c - b'0' + (i + 1 < s.len()) as u8;
        let first = match d {
            10.. => continue,
            9 => "9".into(),
            0 => r"\d".into(),
            _ => format!("[{d}-9]"),
        };
        out.push(format!("{}{first}{}", &s[..i], any(s.len() - 1 - i)));
    }
    if s.len() < 3 {
        out.push(any(s.len() + 1));
    }
    if s.len() < 2 {
        out.push(any(3));
    }
    if out.len() > 1 { format!("({})", out.join("|")) } else { out.remove(0) }
}

fn mods(kind: &str) -> &'static [Token] {
    data::tables().regex.get(kind).map_or(&[], Vec::as_slice)
}

/// The text for the game's search box; empty when nothing is chosen.
pub fn search_text(m: &Marks) -> String {
    let key = |k: &str| format!("{}:{k}", m.kind);
    let pick = |set: &std::collections::BTreeMap<String, u8>| -> Vec<&str> {
        mods(&m.kind).iter().filter(|t| set.get(&key(&t.r)).is_some_and(|v| *v > 0)).map(|t| t.r.as_str()).collect()
    };
    let mut out = vec![];
    for (name, _, text) in numbers(&m.kind) {
        if let Some(v) = m.n.get(&key(name)).filter(|v| **v > 0.0) {
            out.push(text.replace('#', &at_least(*v)));
        }
    }
    let (no, yes) = (pick(&m.no), pick(&m.yes));
    if !no.is_empty() {
        out.push(format!("!{}", no.join("|")));
    }
    if m.all {
        out.extend(yes.iter().map(|y| y.to_string()));
    } else if !yes.is_empty() {
        out.push(yes.join("|"));
    }
    out.iter().map(|t| format!("\"{t}\"")).collect::<Vec<_>>().join(" ")
}

pub fn show(u: &mut Ui, ui: &mut egui::Ui) {
    if !KINDS.iter().any(|k| k.0 == u.kept.marks.kind) {
        u.kept.marks.kind = KINDS[0].0.into();
    }
    let before = u.kept.marks.clone();
    section(ui, |ui| result(u, ui));
    let kind = u.kept.marks.kind.clone();
    if !numbers(&kind).is_empty() {
        section(ui, |ui| least(u, ui, &kind));
    }
    if !mods(&kind).is_empty() {
        list(ui, |ui| choices(u, ui, &kind));
    }
    if u.kept.marks != before {
        u.save();
        // The text above was made before the press.
        ui.ctx().request_repaint();
    }
}

fn result(u: &mut Ui, ui: &mut egui::Ui) {
    between(ui, 560.0, |ui, side| {
        if side == 0 {
            h2(ui, "Stash arama metni");
            return;
        }
        let mut kinds = KINDS;
        if ui.layout().prefer_right_to_left() {
            kinds.reverse();
        }
        ui.spacing_mut().item_spacing.x = 6.0;
        for (k, t) in kinds {
            if pill(ui, t, u.kept.marks.kind == k).clicked() && u.kept.marks.kind != k {
                u.kept.marks.kind = k.into();
                u.regex.q.clear();
            }
        }
    });
    let key = Some(u.d.prefs.tus_fiyat.clone()).filter(|k| !k.is_empty()).unwrap_or("fiyat tuşu".into());
    muted(ui, format!("Metni stash'teki ya da satıcıdaki arama kutusuna yapıştır; uyan eşyalar parlar. İstemem dediğin modlar, eşyaya {key} ile bakınca oyunda da kırmızı uyarı verir."));
    let made = search_text(&u.kept.marks);
    code(ui, &made);
    row(ui, |ui| {
        if made.is_empty() {
            if main_btn(ui, "Kopyala").clicked() {
                u.run(Err(NOTHING.into()));
            }
        } else if copy_btn(ui, "Kopyala", &made, true).clicked() {
            u.error = None;
        }
        let game = u.d.game;
        let ask = ui.add_enabled_ui(game, |ui| btn(ui, "Oyunda ara")).inner;
        let why = if game { "Oyunda stash açıkken Ctrl+F kutusuna yazar" } else { "Path of Exile 2 açık değil" };
        if ask.on_hover_text(why).on_disabled_hover_text(why).clicked() {
            if made.is_empty() {
                u.run(Err(NOTHING.into()));
            } else {
                u.search_in_game(made.clone());
            }
        }
        if btn(ui, "Temizle").clicked() {
            let m = &mut u.kept.marks;
            let other = format!("{}:", m.kind);
            m.no.retain(|k, _| !k.starts_with(&other));
            m.yes.retain(|k, _| !k.starts_with(&other));
            m.n.retain(|k, _| !k.starts_with(&other));
        }
        let n = made.chars().count();
        text(ui, format!("{n} / {LONGEST} karakter"), SMALL, if n > LONGEST { BAD } else { INK2 });
        together(ui, 230.0, |ui| {
            let r = field(ui, &mut u.regex.name, "Ad ver", 156.0);
            let enter = r.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
            if btn(ui, "Kaydet").clicked() || enter {
                let ad = u.regex.name.trim().to_string();
                if made.is_empty() || ad.is_empty() {
                    let why = if made.is_empty() { NOTHING } else { "Aramayı kaydetmek için bir ad ver" };
                    u.run(Err(why.into()));
                } else {
                    u.error = None;
                    u.kept.searches.retain(|s| s.ad != ad);
                    u.kept.searches.push(Saved { ad, metin: made.clone() });
                    u.regex.name.clear();
                    u.save();
                }
            }
        });
    });
    if made.chars().count() > LONGEST {
        text(ui, "Oyunun arama kutusu bu kadar uzun metin almaz; birkaç seçimi kaldır.", SMALL, BAD);
    }
    if !u.kept.searches.is_empty() {
        saved(u, ui);
    }
}

/// The made text on its dark plate; can be selected by hand.
fn code(ui: &mut egui::Ui, made: &str) {
    Frame::new().fill(DEEP).stroke(Stroke::new(1.0_f32, AXIS)).inner_margin(Margin::symmetric(12, 10)).show(ui, |ui| {
        ui.set_width(ui.available_width());
        let shown = if made.is_empty() { "Aşağıdan seçim yap" } else { made };
        ui.add(Label::new(RichText::new(shown).monospace().color(MOLTEN)).selectable(!made.is_empty()).wrap());
    });
}

fn saved(u: &mut Ui, ui: &mut egui::Ui) {
    ui.add_space(4.0);
    text(ui, "Kayıtlı aramalar", 13.0, INK2);
    ui.spacing_mut().item_spacing.y = 0.0;
    let mut gone = None;
    let mut key = None;
    for (n, s) in u.kept.searches.iter().enumerate() {
        ui.push_id(n, |ui| {
            zone(ui, |ui, side| {
                if side == 0 {
                    ui.style_mut().wrap_mode = Some(TextWrapMode::Truncate);
                    mixed(ui, &[(&s.ad, BODY, INK), ("   ", BODY, INK), (&s.metin, SMALL, INK2)]);
                    return;
                }
                ui.spacing_mut().item_spacing.x = 10.0;
                if link(ui, "Sil").clicked() {
                    gone = Some(n);
                }
                if link(ui, "Kısayol yap").on_hover_text("Bir tuşa bağlamak için makrolara ekler").clicked() {
                    key = Some(s.clone());
                }
                if u.d.game && link(ui, "Oyunda ara").clicked() {
                    u.search_in_game(s.metin.clone());
                }
                copy_btn(ui, "Kopyala", &s.metin, false);
            });
        });
    }
    if let Some(n) = gone {
        u.kept.searches.remove(n);
        u.save();
    }
    if let Some(s) = key {
        if u.set(|p| p.makrolar.push(Macro { ad: s.ad, tus: String::new(), arama: true, metin: s.metin })) {
            u.go(View::Settings);
        }
    }
}

/// Things that stay on one line when the row around them wraps.
fn together<R>(ui: &mut egui::Ui, width: f32, add: impl FnOnce(&mut egui::Ui) -> R) -> R {
    ui.allocate_ui_with_layout(vec2(width, 28.0), Layout::left_to_right(Align::Center), |ui| {
        ui.set_min_width(width);
        ui.spacing_mut().item_spacing.x = 8.0;
        add(ui)
    })
    .inner
}

fn least(u: &mut Ui, ui: &mut egui::Ui, kind: &str) {
    h2(ui, "En az");
    row(ui, |ui| {
        ui.spacing_mut().item_spacing.x = 18.0;
        for (name, label, _) in numbers(kind) {
            let key = format!("{kind}:{name}");
            let mut v = u.kept.marks.n.get(&key).copied().filter(|v| *v > 0.0);
            let g = ui.painter().layout_no_wrap(label.to_string(), body(BODY), INK);
            together(ui, g.size().x + 8.0 + 64.0, |ui| {
                ui.label(g);
                if number(ui, &key, &mut v, 64.0).on_hover_text(*label).changed() {
                    match v.filter(|v| *v > 0.0) {
                        Some(v) => u.kept.marks.n.insert(key.clone(), v),
                        None => u.kept.marks.n.remove(&key),
                    };
                }
            });
        }
    });
}

fn choices(u: &mut Ui, ui: &mut egui::Ui, kind: &str) {
    pad(ui, |ui| {
        between(ui, 560.0, |ui, side| {
            if side == 0 {
                h2(ui, "Modlar");
                return;
            }
            // The field is the last thing on the line in both directions.
            let wide = ui.layout().prefer_right_to_left();
            if wide {
                field(ui, &mut u.regex.q, "Mod ara", 190.0);
            }
            let label = "İstediklerimin hepsi bulunsun";
            let g = ui.painter().layout_no_wrap(label.into(), body(BODY), INK);
            together(ui, g.size().x + 26.0, |ui| check(ui, &mut u.kept.marks.all, label));
            if !wide {
                field(ui, &mut u.regex.q, "Mod ara", 190.0);
            }
        });
    });
    let q = u.regex.q.trim().to_lowercase();
    let mut any = false;
    for k in ["p", "s"] {
        for t in mods(kind).iter().filter(|t| t.k == k && (q.is_empty() || t.t.to_lowercase().contains(&q))) {
            any = true;
            pick(u, ui, t);
        }
    }
    if !any {
        empty(ui, "Bu adla mod yok.");
    }
}

/// One modifier with its two switches.
fn pick(u: &mut Ui, ui: &mut egui::Ui, t: &Token) {
    let key = format!("{}:{}", u.kept.marks.kind, t.r);
    let switches = 146.0;
    let g = ui.painter().layout(t.t.clone(), body(BODY), INK, (ui.available_width() - 32.0 - switches - 10.0).max(60.0));
    let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), (g.size().y + 8.0).max(31.0)), Sense::hover());
    if !ui.is_rect_visible(r) {
        return;
    }
    if resp.contains_pointer() {
        ui.painter().rect_filled(r, 0.0, RAISED);
    }
    ui.painter().hline(r.x_range(), r.top(), Stroke::new(1.0_f32, LINE));
    ui.painter().galley(pos2(r.left() + 16.0, r.center().y - g.size().y / 2.0), g, INK);
    let at = Rect::from_min_max(pos2(r.right() - 16.0 - switches, r.top()), pos2(r.right() - 16.0, r.bottom()));
    let mut side = ui.new_child(UiBuilder::new().max_rect(at).layout(Layout::right_to_left(Align::Center)).id_salt(&key));
    side.spacing_mut().item_spacing.x = 8.0;
    let m = &mut u.kept.marks;
    let mut switch = |label: &str, good: bool| {
        let (own, other) = if good { (&mut m.yes, &mut m.no) } else { (&mut m.no, &mut m.yes) };
        if mark(&mut side, label, own.contains_key(&key), good).on_hover_text(&t.t).clicked() && own.remove(&key).is_none() {
            own.insert(key.clone(), 1);
            other.remove(&key);
        }
    };
    switch("İsterim", true);
    switch("İstemem", false);
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::Value;
    use std::collections::BTreeMap;

    /// What the first version of this page produced for the same choices.
    fn expected() -> Value {
        serde_json::from_str(include_str!("../../data/deneme.json")).unwrap()
    }

    #[test]
    fn same_text_as_before() {
        for r in expected()["regex"].as_array().unwrap() {
            let kind = r[0].as_str().unwrap().to_string();
            let set = |v: &Value| v.as_array().unwrap().iter().map(|i| (format!("{kind}:{}", mods(&kind)[i.as_u64().unwrap() as usize].r), 1)).collect();
            let n = r[3].as_object().unwrap().iter().map(|(k, v)| (format!("{kind}:{k}"), v.as_f64().unwrap())).collect();
            let m = Marks { no: set(&r[1]), yes: set(&r[2]), n, all: r[4].as_bool().unwrap(), kind };
            assert_eq!(search_text(&m), r[5].as_str().unwrap());
        }
    }

    #[test]
    fn same_numbers_as_before() {
        for r in expected()["atleast"].as_array().unwrap() {
            assert_eq!(at_least(r[0].as_f64().unwrap()), r[1].as_str().unwrap(), "{}", r[0]);
        }
    }

    #[test]
    fn marks_of_other_kinds_stay_out() {
        let no = BTreeMap::from([("waystone:tra f".to_string(), 1), ("tablet:ems f".into(), 1), ("waystone:yok".into(), 1)]);
        let m = Marks { kind: "waystone".into(), no, yes: BTreeMap::new(), n: BTreeMap::from([("esya:life".into(), 80.0)]), all: false };
        assert_eq!(search_text(&m), "\"!tra f\"");
    }
}
