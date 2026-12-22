//! Ticaret: gelen ve gönderilen satın alma mesajları, tek satırlık yanıtlar ve diğer fısıltılar.

use super::kit::*;
use super::Ui;
use crate::actions;
use crate::log::Trade;
use egui::*;

/// Whispers shown below the offers.
const WHISPERS: usize = 15;

/// Names the game cannot have are not written into its chat.
fn safe(player: &str) -> bool {
    !player.is_empty() && !player.contains(|c: char| c.is_whitespace() || c.is_control() || c == '@' || c == '/')
}

/// Open offers before finished ones, newest first.
fn order(all: &[Trade]) -> Vec<&Trade> {
    let mut v: Vec<&Trade> = all.iter().collect();
    v.sort_by_key(|t| (t.done, std::cmp::Reverse((t.at, t.id))));
    v
}

/// Answers to an offer: label and the line written into the game.
fn answers(t: &Trade) -> Vec<(&'static str, String)> {
    let p = &t.player;
    if t.incoming {
        return vec![
            ("Davet et", format!("/invite {p}")),
            ("Trade aç", format!("/tradewith {p}")),
            ("Teşekkür et", format!("@{p} thanks, have fun!")),
            ("Bekle", format!("@{p} one moment please, I am in a map")),
            ("Satıldı", format!("@{p} sorry, already sold")),
            ("Partiden çıkar", format!("/kick {p}")),
        ];
    }
    vec![
        ("Hideout'una git", format!("/hideout {p}")),
        ("Trade aç", format!("/tradewith {p}")),
        ("Hâlâ var mı?", format!("@{p} hi, is it still available?")),
        ("Teşekkür et", format!("@{p} thanks, have fun!")),
    ]
}

/// A button that needs the game; its tip says what it writes.
fn into_game(ui: &mut egui::Ui, on: bool, label: &str, hint: &str) -> bool {
    // `add_enabled_ui` would keep the button from wrapping into the next line.
    let r = ui.add_enabled(on, |ui: &mut egui::Ui| btn(ui, label));
    r.on_hover_text(hint).on_disabled_hover_text(format!("{hint}\nOyun açıkken çalışır")).clicked()
}

pub fn show(u: &mut Ui, ui: &mut egui::Ui) {
    let d = u.d.clone();
    section(ui, |ui| {
        h2(ui, "Ticaret");
        muted(ui, "Oyunda gelen ve gönderdiğin satın alma mesajları burada toplanır. Her düğme oyuna tek bir satır yazar.");
        let mut on = d.prefs.ticaret_uyari;
        if check(ui, &mut on, "Alıcı yazınca oyunun üstünde göster").changed() {
            u.set(|p| p.ticaret_uyari = on);
        }
        let macros: Vec<_> = d.prefs.makrolar.iter().filter(|m| !m.arama && !m.ad.trim().is_empty() && !m.metin.trim().is_empty()).collect();
        if !macros.is_empty() {
            ui.add_space(2.0);
            muted(ui, "Makroların");
            chips(ui, |ui| {
                for m in macros {
                    let hint = if m.tus.is_empty() { m.metin.clone() } else { format!("{} ({})", m.metin, m.tus) };
                    if into_game(ui, d.game, &m.ad, &hint) {
                        let m = m.clone();
                        u.aside(move |app| actions::run_macro(app, &m));
                    }
                }
            });
        }
    });
    if d.trades.is_empty() {
        section(ui, |ui| empty(ui, "Henüz ticaret mesajı yok."));
    }
    for t in order(&d.trades) {
        let edge = match (t.done, t.incoming) {
            (true, _) => AXIS,
            (_, true) => MOLTEN,
            _ => VERDIGRIS,
        };
        ui.push_id(t.id, |ui| {
            if t.done {
                ui.set_opacity(0.5);
            }
            edged(ui, edge, |ui| offer(u, ui, t));
        });
    }
    if d.whispers.is_empty() {
        return;
    }
    section(ui, |ui| {
        h2(ui, "Diğer mesajlar");
        ui.spacing_mut().item_spacing.y = 0.0;
        for (at, who, said) in d.whispers.iter().rev().take(WHISPERS) {
            need_letters(ui.ctx(), who);
            need_letters(ui.ctx(), said);
            zone(ui, |ui, side| {
                if side == 0 {
                    mixed(ui, &[(who, BODY, MOLTEN), ("  ", BODY, INK), (said, BODY, INK)]);
                } else {
                    muted(ui, hour(*at));
                }
            });
        }
    });
}

fn offer(u: &mut Ui, ui: &mut egui::Ui, t: &Trade) {
    let game = u.d.game;
    for s in [&t.player, &t.item, &t.note].into_iter().chain(&t.messages).chain(&t.tab) {
        need_letters(ui.ctx(), s);
    }
    sides(ui, Vec2::ZERO, |ui, side| {
        if side == 1 {
            muted(ui, format!("{} · {}{}", hour(t.at), if t.incoming { "" } else { "sen → " }, t.player));
            return;
        }
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(10.0, 3.0);
            text(ui, &t.item, 15.5, INK);
            if !t.price.is_empty() {
                text(ui, &t.price, 15.5, MOLTEN);
            }
            if t.here {
                badge(ui, "yanında", true);
            }
        });
    });
    if let Some(tab) = &t.tab {
        muted(ui, format!("{tab}{}", t.place.map_or(String::new(), |(x, y)| format!(" · {x}. sütun, {y}. satır"))));
    }
    if !t.note.is_empty() {
        text(ui, format!("\"{}\"", t.note), 13.0, INK);
    }
    for m in &t.messages {
        text(ui, m, 13.0, INK);
    }
    ui.add_space(2.0);
    chips(ui, |ui| {
        if safe(&t.player) {
            for (i, (label, line)) in answers(t).into_iter().enumerate() {
                if into_game(ui, game, label, &line) {
                    u.chat(line);
                }
                let place = t.tab.as_ref().zip(t.place).filter(|_| t.incoming && i == 0);
                if let Some((tab, (x, y))) = place {
                    if into_game(ui, game, "Yerini göster", "Eşyanın yerini açık stash'in üstünde çerçeveler") {
                        u.point_at(tab, x, y);
                    }
                }
            }
        }
        if btn(ui, if t.done { "Geri al" } else { "Bitti" }).clicked() {
            actions::trade(&u.app, t.id, false);
            u.refresh();
        }
        if link(ui, "Sil").clicked() {
            actions::trade(&u.app, t.id, true);
            u.refresh();
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn open_offers_come_first() {
        let t = |id: u64, at: i64, done: bool| Trade {
            id,
            at,
            incoming: true,
            player: "A".into(),
            item: String::new(),
            price: String::new(),
            league: String::new(),
            tab: None,
            place: None,
            note: String::new(),
            messages: vec![],
            here: false,
            done,
        };
        let all = [t(1, 10, false), t(2, 40, true), t(3, 30, false), t(4, 30, false)];
        assert_eq!(order(&all).iter().map(|t| t.id).collect::<Vec<_>>(), [4, 3, 1, 2]);
    }

    #[test]
    fn only_real_names_reach_the_chat() {
        assert!(safe("빛나는용사") && safe("Ada_1"));
        for bad in ["", "a b", "a\n/exit", "@a", "/x"] {
            assert!(!safe(bad), "{bad:?}");
        }
    }
}
