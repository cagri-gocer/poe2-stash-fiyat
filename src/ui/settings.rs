//! Ayarlar: pencere, oyun içi şerit, tuşlar, makrolar ve hesap.

use super::kit::*;
use super::Ui;
use crate::actions;
use crate::app::Scope;
use crate::config::{Macro, Strip, View as Shown};
use crate::lang::t;
use egui::*;

#[derive(Default)]
pub struct Page {
    /// A shortcut box is waiting for a key.
    pub catching: bool,
    /// The account name while it is being changed.
    account: Option<String>,
    /// The macros while one of their texts is being changed.
    draft: Option<Vec<Macro>>,
}

/// Leaves the page: no box waits for a key, and a half typed macro is kept.
pub fn flush(u: &mut Ui) {
    u.settings.catching = false;
    if let Some(m) = u.settings.draft.take().filter(|m| *m != u.d.prefs.makrolar) {
        u.set(|p| p.makrolar = m);
    }
}

pub fn show(u: &mut Ui, ui: &mut egui::Ui) {
    u.settings.catching = false;
    section(ui, |ui| window(u, ui));
    section(ui, |ui| strip(u, ui));
    section(ui, |ui| panels(u, ui));
    section(ui, |ui| {
        ui.scope(|ui| keys(u, ui));
        ui.add_space(14.0);
        macros(u, ui);
    });
    section(ui, |ui| super::wheel::settings(u, ui, key_box));
}

/// Space between the lines of a settings section.
const APART: f32 = 11.0;

fn window(u: &mut Ui, ui: &mut egui::Ui) {
    let d = u.d.clone();
    let mut p = d.prefs.clone();
    h2(ui, "Pencere ve stash");
    ui.add_space(3.0);
    ui.spacing_mut().item_spacing.y = APART;
    check(ui, &mut p.ustte, "Bu pencere oyunun üstünde dursun");
    check(ui, &mut p.esc_gizler, "Oyunda Esc'ye basınca fiyatlar gizlensin");
    let mut all = p.gosterim == Shown::Hepsi;
    if check(ui, &mut all, "Oyunda üç birimi birden yaz (divine, exalted, chaos)").changed() {
        p.gosterim = if all { Shown::Hepsi } else { Shown::Tek };
    }
    ui.scope(|ui| {
        ui.spacing_mut().item_spacing.y = 4.0;
        check(ui, &mut p.kisayollar, "Klavye kısayolları");
        let t = &u.app.cfg.tuslar;
        let what = format!("{}: imlecin altındaki eşyayı oku (public olmayan sekmeler için) · {}: sıradaki sekme · {}: göster/gizle", t.esya_oku, t.sonraki_sekme, t.goster_gizle);
        ui.horizontal(|ui| {
            ui.add_space(24.0);
            ui.vertical(|ui| muted(ui, what));
        });
    });
    if p != d.prefs {
        u.set(|now| (now.ustte, now.esc_gizler, now.gosterim, now.kisayollar) = (p.ustte, p.esc_gizler, p.gosterim, p.kisayollar));
    }
    ui.scope(|ui| {
        ui.spacing_mut().item_spacing.y = 6.0;
        row(ui, |ui| {
            let ready = d.calibrating || (d.scope == Scope::Tab && d.game);
            if ui.add_enabled_ui(ready, |ui| btn(ui, if d.calibrating { "Vazgeç" } else { "Fiyatların yerini ayarla" })).inner.clicked() {
                actions::calibrate(&u.app);
                u.refresh();
            }
            if d.calibrated && link(ui, "Varsayılan yere dön").clicked() {
                actions::forget_calibration(&u.app);
                u.refresh();
            }
        });
        if d.calibrating {
            text(ui, "Oyuna geç. İmleci ızgaranın sol üst köşesine getirip Ctrl'ye, sonra sağ alt köşesine getirip yine Ctrl'ye bas.", SMALL, MOLTEN);
        } else {
            muted(ui, "Fiyatlar eşyaların üzerine tam oturmuyorsa kullan. Önce bir sekme seç, oyun açık olsun.");
        }
    });
    row(ui, |ui| {
        say(ui, "Hesap");
        let mut name = u.settings.account.clone().unwrap_or(d.account.clone());
        let f = field(ui, &mut name, "Isim#1234", 200.0);
        let enter = f.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
        if f.changed() {
            u.settings.account = Some(name.clone());
        }
        if btn(ui, "Değiştir").clicked() || enter {
            let r = actions::set_account(&u.app, &name);
            if u.run(r) {
                u.settings.account = None;
            } else {
                f.request_focus();
            }
        }
    });
}

fn strip(u: &mut Ui, ui: &mut egui::Ui) {
    h2(ui, "Oyun içi şerit");
    muted(ui, "Oyunun üst kenarında ince bir satır: haritadaki süren, bu oturumdaki harita sayın ve hızın, divine kuru.");
    chips(ui, |ui| {
        for (s, t) in [(Strip::Kapali, "Kapalı"), (Strip::Sol, "Solda"), (Strip::Orta, "Ortada"), (Strip::Sag, "Sağda")] {
            if pill(ui, t, u.d.prefs.serit == s).clicked() {
                u.set(|p| p.serit = s);
            }
        }
    });
}

fn panels(u: &mut Ui, ui: &mut egui::Ui) {
    h2(ui, t("Oyun içi paneller", "In-game panels"));
    muted(ui, t(
        "Oyunun üstünde duran küçük pencereler. Başlığından sürükle; kilitlersen tıklamalar oyuna geçer. Notlarını Notlar sayfasından iğnele.",
        "Small windows over the game. Drag them by the title; once locked, clicks go through to the game. Pin your notes on the Notes page.",
    ));
    ui.add_space(3.0);
    super::hud::settings(ui);
    let mut p = u.d.prefs.clone();
    check(ui, &mut p.oturum_afk, t("AFK olunca oturum paneli kendiliğinden açılsın", "Open the session panel by itself while I am AFK"));
    check(ui, &mut p.oturum_ozet, t("Oyundan çıkınca oturum özetini göster", "Sum up the session when I leave the game"));
    if p != u.d.prefs {
        u.set(|x| (x.oturum_afk, x.oturum_ozet) = (p.oturum_afk, p.oturum_ozet));
    }
}

fn keys(u: &mut Ui, ui: &mut egui::Ui) {
    h2(ui, "Oyun içi tuşlar");
    muted(ui, "Kutuya tıklayıp tuşa bas; Backspace tuşu kaldırır. Yalnızca oyun öndeyken çalışırlar ve seçtiğin tuş o sırada oyuna gitmez.");
    ui.add_space(3.0);
    ui.spacing_mut().item_spacing.y = APART;
    let d = u.d.clone();
    let mut on = d.prefs.oyun_tuslari;
    if check(ui, &mut on, "Oyun içi tuşlar açık").changed() {
        u.set(|p| p.oyun_tuslari = on);
    }
    type Slot = fn(&mut crate::config::Prefs) -> &mut String;
    let all: [(&str, &str, &String, Slot); 4] = [
        ("Fiyat bakma tuşu", "İmlecin altındaki eşyanın fiyatına bak", &d.prefs.tus_fiyat, |p| &mut p.tus_fiyat),
        ("Pencere tuşu", "Bu pencereyi öne getir", &d.prefs.tus_pencere, |p| &mut p.tus_pencere),
        ("Benzerini bulma tuşu", "İmlecin altındaki eşyanın benzerlerini açık stash'te parlat", &d.prefs.tus_bul, |p| &mut p.tus_bul),
        ("Bilgi sayfası tuşu", "İmlecin altındaki eşyayı poe2db'de aç", &d.prefs.tus_wiki, |p| &mut p.tus_wiki),
    ];
    for k in doubles(&d.prefs) {
        text(ui, format!("{k} birden fazla yerde seçili; yalnızca biri çalışır."), SMALL, BAD);
    }
    for (label, what, now, slot) in all {
        ui.horizontal(|ui| {
            if let Some(k) = key_box(u, ui, label, now) {
                u.set(|p| *slot(p) = k);
            }
            ui.add(Label::new(RichText::new(what).font(body(BODY)).color(INK)).wrap());
        });
    }
}

/// Shortcuts chosen in more than one place; only one of them can work.
fn doubles(p: &crate::config::Prefs) -> Vec<String> {
    let all = [&p.tus_fiyat, &p.tus_pencere, &p.tus_bul, &p.tus_wiki].into_iter().chain(p.makrolar.iter().map(|m| &m.tus)).chain(p.carklar.iter().map(|w| &w.tus));
    let all: Vec<&String> = all.filter(|k| !k.is_empty()).collect();
    let mut out: Vec<String> = vec![];
    for (i, k) in all.iter().enumerate() {
        if all[..i].iter().any(|a| a.eq_ignore_ascii_case(k)) && !out.contains(k) {
            out.push(k.to_string());
        }
    }
    out
}

const KEY_WIDE: f32 = 124.0;

/// A box that takes the next key pressed. Gives the new key, empty for none.
fn key_box(u: &mut Ui, ui: &mut egui::Ui, label: &str, now: &str) -> Option<String> {
    let id = ui.make_persistent_id(("tuş", label));
    let (r, _) = ui.allocate_exact_size(vec2(KEY_WIDE, 27.0), Sense::hover());
    let resp = ui.interact(r, id, Sense::click());
    name(ui, &resp, label);
    if resp.clicked() {
        resp.request_focus();
    }
    let waits = ui.memory(|m| m.has_focus(id));
    let mut out = None;
    if waits {
        // Escape and the arrows are ours; Tab still goes to the next box.
        ui.memory_mut(|m| m.set_focus_lock_filter(id, EventFilter { tab: false, horizontal_arrows: true, vertical_arrows: true, escape: true }));
        u.settings.catching = true;
        match ui.input(|i| i.events.iter().find_map(caught)) {
            Some(Ok(k)) => {
                out = (k != now).then_some(k);
                u.error = None;
                resp.surrender_focus();
            }
            Some(Err(why)) => {
                u.run(Err(why.into()));
            }
            None => {}
        }
        if resp.clicked_elsewhere() {
            resp.surrender_focus();
        }
    }
    let line = if waits { MOLTEN } else if resp.hovered() { VERDIGRIS } else { AXIS };
    ui.painter().rect(r, 3.0, TILE, Stroke::new(1.0_f32, line), StrokeKind::Inside);
    let (shown, ink) = match (waits, now.is_empty()) {
        (true, _) => ("tuşa bas…", MOLTEN),
        (_, true) => ("tuş yok", INK2),
        _ => (now, INK),
    };
    let p = ui.painter().with_clip_rect(r.shrink(2.0).intersect(ui.clip_rect()));
    p.text(r.left_center() + vec2(11.0, 0.0), Align2::LEFT_CENTER, shown, body(13.5), ink);
    hand(resp);
    out
}

const NO_KEY: &str = "Bu tuş kullanılamaz. F1–F24 ya da Ctrl/Alt ile bir harf veya rakam seç";
const TYPED: &str = "Tek başına harf ya da rakam olmaz, oyunda sohbete yazamazdın. Yanına Ctrl ya da Alt ekle";
const TAKEN: &str = "Ctrl+A, Ctrl+C ve Ctrl+V oyunda kopyalayıp yapıştırmak için gerekli, başka bir tuş seç";

/// The shortcut in an event, empty to remove it, or why it cannot be one.
fn caught(e: &Event) -> Option<Result<String, &'static str>> {
    let (key, m) = match e {
        // These arrive as commands of the window, not as keys.
        Event::Copy | Event::Paste(_) => return Some(Err(TAKEN)),
        Event::Cut => return Some(Ok("Ctrl+X".into())),
        // The place of the key counts, so digits work with Shift and letters on every layout.
        Event::Key { key, physical_key, pressed: true, modifiers, .. } => (physical_key.unwrap_or(*key), modifiers),
        _ => return None,
    };
    let word = key.name();
    let f = word.strip_prefix('F').and_then(|n| n.parse::<u32>().ok());
    let plain = word.len() == 1 && word.as_bytes()[0].is_ascii_alphanumeric();
    match key {
        Key::Tab => return None,
        Key::Backspace | Key::Delete | Key::Escape => return Some(Ok(String::new())),
        // The game would never get the letter again, not even in its chat.
        _ if plain && !(m.ctrl || m.command || m.alt) => return Some(Err(TYPED)),
        // The program itself presses these in the game.
        Key::A | Key::C | Key::V if !m.shift && (m.ctrl || m.command) => return Some(Err(TAKEN)),
        _ if plain || f.is_some_and(|n| (1..=24).contains(&n)) => {}
        _ => return Some(Err(NO_KEY)),
    }
    let held = [(m.ctrl || m.command, "Ctrl+"), (m.shift, "Shift+"), (m.alt, "Alt+")];
    Some(Ok(held.iter().filter(|h| h.0).map(|h| h.1).collect::<String>() + word))
}

fn macros(u: &mut Ui, ui: &mut egui::Ui) {
    h2(ui, "Makrolar");
    muted(ui, "Her basış oyuna tek satır yazar. {son} sana en son yazan oyuncunun adıdır. \"Arama\" seçiliyse yazı sohbete değil arama kutusuna gider.");
    let mut all = u.settings.draft.clone().unwrap_or(u.d.prefs.makrolar.clone());
    let (mut typing, mut done, mut gone, mut run) = (false, false, None, None);
    let game = u.d.game;
    let wide = ui.available_width() >= 640.0;
    for (i, m) in all.iter_mut().enumerate() {
        ui.push_id(i, |ui| {
            ui.painter().hline(ui.available_rect_before_wrap().x_range(), ui.cursor().top(), Stroke::new(1.0_f32, LINE));
            ui.add_space(7.0);
            let mut words = |ui: &mut egui::Ui, t: &mut String, label: &str, w: f32| {
                let r = field(ui, t, label, w);
                typing |= r.has_focus() || r.changed();
                done |= r.lost_focus();
            };
            let side = 160.0;
            let first = |u: &mut Ui, ui: &mut egui::Ui, m: &mut Macro| {
                key_box(u, ui, &format!("{} tuşu", if m.ad.is_empty() { "makro" } else { &m.ad }), &m.tus.clone()).map(|k| m.tus = k).is_some()
            };
            let mut key = false;
            let mut last = |ui: &mut egui::Ui, m: &mut Macro| {
                ui.spacing_mut().item_spacing.x = 10.0;
                let turned = check(ui, &mut m.arama, "Arama").changed();
                if ui.add_enabled_ui(game, |ui| link(ui, "Çalıştır")).inner.on_disabled_hover_text("Path of Exile 2 açık değil").clicked() {
                    run = Some(i);
                }
                if link(ui, "Sil").clicked() {
                    gone = Some(i);
                }
                turned
            };
            if wide {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 10.0;
                    let room = ui.available_width() - KEY_WIDE - side - 30.0;
                    words(ui, &mut m.ad, "Ad", room * 0.36);
                    key |= first(u, ui, m);
                    words(ui, &mut m.metin, "Yazılacak", room * 0.64);
                    key |= last(ui, m);
                });
            } else {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 10.0;
                    let room = ui.available_width() - KEY_WIDE - 10.0;
                    words(ui, &mut m.ad, "Ad", room);
                    key |= first(u, ui, m);
                });
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 10.0;
                    let room = ui.available_width() - side - 10.0;
                    words(ui, &mut m.metin, "Yazılacak", room);
                    key |= last(ui, m);
                });
            }
            done |= key;
        });
    }
    if let Some(i) = gone {
        all.remove(i);
        done = true;
    }
    if btn(ui, "Makro ekle").clicked() {
        all.push(Macro { ad: "Yeni makro".into(), tus: String::new(), arama: false, metin: "/hideout".into() });
        done = true;
    }
    if done {
        u.settings.draft = None;
        if all != u.d.prefs.makrolar {
            u.set(|p| p.makrolar = all.clone());
        }
    } else if typing {
        u.settings.draft = Some(all.clone());
    }
    if let Some(m) = run.and_then(|i| all.get(i).cloned()) {
        u.aside(move |app| actions::run_macro(app, &m));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn doubled_keys_are_named_once() {
        let (app, dir) = crate::actions::tests::fresh("tus");
        let mut p = app.lock().prefs.clone();
        assert!(doubles(&p).is_empty());
        p.tus_bul = "f5".into();
        p.makrolar[1].tus = "F5".into();
        assert_eq!(doubles(&p).len(), 1);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn keys_become_shortcuts() {
        let press = |key, physical_key, modifiers| caught(&Event::Key { key, physical_key, pressed: true, repeat: false, modifiers });
        let some = |s: &str| Some(Ok(s.to_string()));
        let all = Modifiers { ctrl: true, shift: true, alt: true, ..Modifiers::NONE };
        assert_eq!(press(Key::F5, None, Modifiers::NONE), some("F5"));
        assert_eq!(press(Key::D, Some(Key::D), all), some("Ctrl+Shift+Alt+D"));
        // Shift+1 writes "!", but the key is still the 1.
        assert_eq!(press(Key::Exclamationmark, Some(Key::Num1), Modifiers::CTRL | Modifiers::SHIFT), some("Ctrl+Shift+1"));
        assert_eq!(press(Key::A, Some(Key::A), Modifiers::NONE), Some(Err(TYPED)));
        assert_eq!(press(Key::A, Some(Key::A), Modifiers::SHIFT), Some(Err(TYPED)));
        assert_eq!(press(Key::A, Some(Key::A), Modifiers::CTRL), Some(Err(TAKEN)));
        assert_eq!(press(Key::Backspace, None, Modifiers::NONE), some(""));
        assert_eq!(press(Key::Space, None, Modifiers::NONE), Some(Err(NO_KEY)));
        assert_eq!((press(Key::F30, None, Modifiers::NONE), press(Key::Tab, None, Modifiers::NONE)), (Some(Err(NO_KEY)), None));
        assert_eq!(caught(&Event::Copy), Some(Err(TAKEN)));
        for k in Key::ALL {
            // Everything that is accepted can be registered.
            if let Some(Ok(s)) = press(*k, None, all).filter(|s| s.as_ref().is_ok_and(|s| !s.is_empty())) {
                assert!(crate::window::parse_key(&s).is_ok(), "{s}");
            }
        }
    }
}
