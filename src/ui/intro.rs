//! İlk açılış: dört adımda dil, hesap, tuşlar. Her adımda hideout'un birkaç lambası daha yanar.

use super::kit::*;
use super::{hud, Ui};
use crate::actions;
use crate::lang::{t, Lang};
use egui::*;

#[derive(Default)]
pub struct Intro {
    step: usize,
    account: String,
    /// The account field has been given the keyboard once.
    ready: bool,
}

const STEPS: usize = 4;

/// Whether the introduction is on; it is shown until it was gone through once.
pub fn wanted(u: &Ui) -> bool {
    !u.d.prefs.tanitim && u.d.account.is_empty()
}

/// Share of the lamps that are lit already.
pub fn light(u: &Ui) -> f32 {
    if wanted(u) || u.intro.step > 0 { u.intro.step as f32 / STEPS as f32 } else { 1.0 }
}

pub fn show(u: &mut Ui, ctx: &Context) {
    if !wanted(u) {
        // Naming the account must not end the introduction halfway.
        if u.intro.step == 0 || u.d.prefs.tanitim {
            u.intro.step = 0;
            return;
        }
    }
    let screen = ctx.content_rect();
    let w = (screen.width() - 40.0).min(540.0);
    let step = u.intro.step;
    let area = Area::new(Id::new("tanıtım")).order(Order::Foreground).anchor(Align2::CENTER_BOTTOM, vec2(0.0, -(screen.height() * 0.07).min(70.0)));
    area.show(ctx, |ui| {
        ui.set_width(w);
        plaque(ui, Margin::same(26), fade(VOID, 0.96), Some(MOLTEN), |ui| {
            ui.spacing_mut().item_spacing.y = 10.0;
            let title = [
                t("Hideout'una hoş geldin", "Welcome to your hideout"),
                t("Hesabın ve ligin", "Your account and league"),
                t("Oyunun içinde", "Inside the game"),
                t("Lambalar yandı", "The lamps are lit"),
            ][step];
            ui.label(RichText::new(title).font(display(28.0)).color(MOLTEN));
            let mut next = false;
            match step {
                0 => next = first(u, ui),
                1 => next = second(u, ui),
                2 => {
                    third(u, ui);
                }
                _ => {
                    say(ui, t("Hideout'taki her nesne bir araç. Üzerine gel, neler olduğunu söylesin; tıkla, içine gir. Aradığını bulamazsan yazmaya başla: arama kendiliğinden açılır.", "Everything in the hideout is a tool. Point at it to hear what is going on, click to step in. Cannot find something? Just start typing and the search opens."));
                    muted(ui, t("Bunların hepsini Ayarlar'dan değiştirebilirsin.", "You can change all of this in Settings."));
                }
            }
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                for i in 0..STEPS {
                    let (r, _) = ui.allocate_exact_size(vec2(12.0, 27.0), Sense::hover());
                    ui.painter().circle_filled(r.center(), 4.0, if i <= step { MOLTEN } else { AXIS });
                }
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if step == 3 {
                        next |= main_btn(ui, t("Hadi başlayalım", "Let's go")).clicked();
                    } else if step > 0 {
                        next |= main_btn(ui, t("Devam", "Next")).clicked();
                    }
                    if step > 0 && link(ui, t("Geri", "Back")).clicked() {
                        u.intro.step -= 1;
                    }
                });
            });
            if !next {
                return;
            }
            if step == 1 && !u.intro.account.trim().is_empty() {
                let r = actions::set_account(&u.app, &u.intro.account.clone());
                if !u.run(r) {
                    return;
                }
            }
            u.intro.step += 1;
            if u.intro.step == STEPS {
                u.intro.step = 0;
                u.set(|p| p.tanitim = true);
            }
        });
    });
}

fn first(u: &mut Ui, ui: &mut egui::Ui) -> bool {
    mixed(ui, &[("Dilini seç", BODY, INK), ("  ·  ", BODY, INK2), ("Choose your language", BODY, INK)]);
    let mut chosen = None;
    ui.columns(2, |c| {
        for (ui, (l, name_, line)) in c.iter_mut().zip([(Lang::Tr, "Türkçe", "Fiyatlar, haritalar, ticaret"), (Lang::En, "English", "Prices, maps, trading")]) {
            let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 74.0), Sense::click());
            name(ui, &resp, name_);
            let on = resp.hovered() || resp.has_focus();
            ui.painter().rect(r, 3.0, if on { RAISED } else { PANEL }, Stroke::new(1.0_f32, if on { MOLTEN } else { EDGE }), StrokeKind::Inside);
            ui.painter().text(r.center() - vec2(0.0, 10.0), Align2::CENTER_CENTER, name_, display(22.0), if on { MOLTEN } else { INK });
            ui.painter().text(r.center() + vec2(0.0, 17.0), Align2::CENTER_CENTER, line, body(SMALL), INK2);
            if hand(resp).clicked() {
                chosen = Some(l);
            }
        }
    });
    if let Some(l) = chosen {
        crate::lang::choose(l);
        u.set(|p| {
            p.dil = l;
            crate::config::rename_macros(&mut p.makrolar);
        });
    }
    chosen.is_some()
}

fn second(u: &mut Ui, ui: &mut egui::Ui) -> bool {
    say(ui, t("Path of Exile hesabının adını yaz. Sonundaki # ile dört rakam da gerekli.", "Enter the name of your Path of Exile account, with the # and the four digits at its end."));
    let r = field(ui, &mut u.intro.account, t("Isim#1234 (boş bırakabilirsin)", "Name#1234 (may be left empty)"), ui.available_width());
    if !std::mem::replace(&mut u.intro.ready, true) {
        r.request_focus();
    }
    let enter = r.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
    if let Some(e) = &u.error {
        text(ui, e.clone(), SMALL, BAD);
    }
    muted(ui, t("Şifre istemem. Bu ad yalnızca pathofexile.com'a gider, herkese açık (public) sekmelerini bulmak için.", "No password is needed. The name goes only to pathofexile.com, to find your public tabs."));
    muted(ui, t("Oyunda bir sekmeyi açmak için: sekmeye sağ tıkla, Public'i seç. Fiyat koymadığın eşya satılmaz.", "To open a tab in the game: right click it and choose Public. Items without a price are not for sale."));
    ui.add_space(2.0);
    row(ui, |ui| {
        say(ui, t("Hangi ligde oynuyorsun?", "Which league do you play in?"));
        super::settings::league(u, ui);
    });
    enter
}

fn third(u: &mut Ui, ui: &mut egui::Ui) {
    let p = u.d.prefs.clone();
    for (key, what) in [
        (&p.tus_fiyat, t("imlecin altındaki eşyanın fiyatı", "price of the item under the cursor")),
        (&p.tus_pencere, t("bu pencereyi öne getirir", "brings this window to the front")),
        (&p.tus_wiki, t("eşyanın bilgi sayfası", "the item's wiki page")),
    ] {
        ui.horizontal(|ui| {
            let g = ui.painter().layout_no_wrap(key.clone(), body(13.5), MOLTEN);
            let (r, _) = ui.allocate_exact_size(vec2(118.0, 25.0), Sense::hover());
            ui.painter().rect(r, 3.0, TILE, Stroke::new(1.0_f32, AXIS), StrokeKind::Inside);
            ui.painter().galley(r.center() - g.size() / 2.0, g, MOLTEN);
            say(ui, what);
        });
    }
    if p.alt_e {
        muted(ui, t("Alt+E de fiyata bakar. PoE Overlay II açıkken ona kalır; Ayarlar'dan değişir.", "Alt+E checks prices too. PoE Overlay II keeps it while running; change that in Settings."));
    }
    muted(ui, t("Oyunun dili İngilizce, penceresi \"Windowed Fullscreen\" olmalı.", "The game has to run in English and in \"Windowed Fullscreen\"."));
    ui.add_space(2.0);
    muted(ui, t("Oyunun üstünde duracak paneller:", "Panels to keep over the game:"));
    chips(ui, |ui| {
        for q in hud::all().into_iter().filter(|q| !q.after()) {
            let mut on = hud::place(&*q).on;
            if check(ui, &mut on, &q.title()).changed() {
                hud::change(&*q, |x| x.on = on);
            }
        }
    });
}
