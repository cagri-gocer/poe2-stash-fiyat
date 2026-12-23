//! Ayarlar: pencere, oyun içi şerit, tuşlar, makrolar ve hesap.

use super::check::{choices, SALE};
use super::kit::*;
use super::lookup::{LISTED, MONEY};
use super::Ui;
use crate::actions;
use crate::app::Scope;
use crate::config::{Macro, Strip, View as Shown};
use crate::lang::{t, Lang};
use crate::update;
use egui::*;

#[derive(Default)]
pub struct Page {
    /// A shortcut box is waiting for a key.
    pub catching: bool,
    /// The account name while it is being changed.
    account: Option<String>,
    /// The macros while one of their texts is being changed.
    draft: Option<Vec<Macro>>,
    autostart: Option<bool>,
    /// The proxy while it is being typed.
    proxy: Option<String>,
}

/// Leaves the page: no box waits for a key, and a half typed macro is kept.
pub fn flush(u: &mut Ui) {
    (u.settings.catching, u.settings.autostart) = (false, None);
    if let Some(m) = u.settings.draft.take().filter(|m| *m != u.d.prefs.makrolar) {
        u.set(|p| p.makrolar = m);
    }
}

pub fn show(u: &mut Ui, ui: &mut egui::Ui) {
    u.settings.catching = false;
    section(ui, |ui| look(u, ui));
    section(ui, |ui| searches(u, ui));
    section(ui, |ui| window(u, ui));
    section(ui, |ui| {
        panels(u, ui);
        ui.add_space(12.0);
        strip(u, ui);
    });
    section(ui, |ui| {
        ui.scope(|ui| keys(u, ui));
        ui.add_space(14.0);
        macros(u, ui);
    });
    section(ui, |ui| super::wheel::settings(u, ui, key_box));
    section(ui, |ui| program(u, ui));
    section(ui, privacy);
}

/// The name in front of a row of choices.
fn before(ui: &mut egui::Ui, s: &str) {
    ui.allocate_ui_with_layout(vec2(60.0, 24.0), Layout::left_to_right(Align::Center), |ui| {
        ui.set_min_width(60.0);
        say(ui, s);
    });
}

fn look(u: &mut Ui, ui: &mut egui::Ui) {
    part(ui, "dil", t("Dil ve boyut", "Language and size"));
    ui.add_space(3.0);
    ui.spacing_mut().item_spacing.y = APART;
    chips(ui, |ui| {
        before(ui, t("Dil", "Language"));
        for (l, name) in [(Lang::Oto, t("Windows'un dili", "As Windows")), (Lang::Tr, "Türkçe"), (Lang::En, "English")] {
            if pill(ui, name, u.d.prefs.dil == l).clicked() {
                crate::lang::choose(l);
                u.set(|p| {
            p.dil = l;
            crate::config::rename_macros(&mut p.makrolar);
        });
            }
        }
    });
    chips(ui, |ui| {
        before(ui, t("Boyut", "Size"));
        for k in [0.85, 1.0, 1.15, 1.3, 1.5] {
            let n = (k * 100.0_f32).round();
            if pill(ui, &tf!("%{n}", "{n}%"), (u.d.prefs.olcek - k).abs() < 0.01).clicked() {
                u.set(|p| p.olcek = k);
            }
        }
    });
}

/// The parts of the page the search window knows: their name here, their title and other words for them.
pub fn parts() -> [(&'static str, &'static str, &'static str); 5] {
    [
        ("lig", t("Lig ve fiyat araması", "League and price search"), "lig league hc hardcore softcore ssf fiyat price"),
        ("gizlilik", t("Gizlilik", "Privacy"), "gizlilik privacy veri data"),
        ("dil", t("Dil ve boyut", "Language and size"), "dil language türkçe english boyut size ölçek scale yazı font"),
        ("paneller", t("Oyun içi paneller", "In-game panels"), "panel overlay"),
        ("tuşlar", t("Oyun içi tuşlar", "In-game keys"), "tuş kısayol key hotkey shortcut"),
    ]
}

/// Which part to show when the page opens.
pub fn seek(ctx: &Context, id: &'static str) {
    ctx.data_mut(|d| d.insert_temp(Id::new("aranan ayar"), id));
}

/// The heading of a part; it comes into view when it was looked for.
fn part(ui: &mut egui::Ui, id: &'static str, title: &str) {
    let r = h2(ui, title);
    let key = Id::new("aranan ayar");
    if ui.data(|d| d.get_temp::<&'static str>(key)) == Some(id) {
        r.scroll_to_me(Some(Align::Center));
        ui.data_mut(|d| d.remove::<&'static str>(key));
    }
}

/// The league whose prices are shown, or that the site's list has not come yet.
pub fn league(u: &mut Ui, ui: &mut egui::Ui) {
    let leagues = u.app.lock().leagues.clone();
    if leagues.is_empty() {
        muted(ui, t("Lig listesi siteden henüz gelmedi; gelince buradan seçilir", "The list of leagues has not come from the site yet; choose here once it has"));
        return;
    }
    let newest = leagues.first().map_or(String::new(), |l| tf!("Kendiliğinden: en yeni lig ({l})", "By itself: the newest league ({l})"));
    let all: Vec<(String, &str)> = std::iter::once((String::new(), newest.as_str())).chain(leagues.iter().map(|l| (l.clone(), l.as_str()))).collect();
    // A league that is over is no longer in the list, and the newest one is used.
    let mut now = Some(u.d.prefs.lig.clone()).filter(|l| leagues.contains(l)).unwrap_or_default();
    if combo(ui, "lig", &all, &mut now) {
        u.app.set_league(&now);
        u.refresh();
    }
}

/// The league, and what every price check starts with.
fn searches(u: &mut Ui, ui: &mut egui::Ui) {
    part(ui, "lig", t("Lig ve fiyat araması", "League and price search"));
    ui.add_space(3.0);
    ui.spacing_mut().item_spacing.y = APART;
    row(ui, |ui| {
        before(ui, t("Lig", "League"));
        league(u, ui);
    });
    let mut p = u.d.prefs.clone();
    row(ui, |ui| {
        before(ui, t("Arama", "Search"));
        combo(ui, "satış türü", &choices(&SALE), &mut p.fiyat_durum);
        combo(ui, "ilan yaşı", &choices(&LISTED), &mut p.fiyat_sure);
        combo(ui, "para birimi", &choices(&MONEY), &mut p.fiyat_para);
    });
    if p != u.d.prefs {
        u.set(|now| (now.fiyat_durum, now.fiyat_sure, now.fiyat_para) = (p.fiyat_durum, p.fiyat_sure, p.fiyat_para));
    }
    muted(ui, t("Her fiyat araması böyle başlar; panelde o arama için değiştirebilirsin.", "Every price search starts like this; in the panel you can change it for that search."));
}

/// What leaves this computer, and where it goes.
fn privacy(ui: &mut egui::Ui) {
    part(ui, "gizlilik", t("Gizlilik", "Privacy"));
    muted(ui, t("Dışarı yalnızca bunlar gider. Şifre ya da site çerezi istenmez, kullanım istatistiği toplanmaz.", "Only this leaves your computer. No password or site cookie is asked for, no usage statistics are collected."));
    ui.add_space(3.0);
    let all = [
        ("pathofexile.com", t("Aradığın eşyanın adı, tabanı, modları ve lig; stash'ini okumak için hesap adın", "Name, base and mods of the item you search for, and the league; your account name, to read your stash")),
        ("poe.ninja", t("Lig adı; fiyat listesi gelir", "The name of the league; the price list comes back")),
        (t("Resim sunucusu", "Picture servers"), t("Eşya resimlerinin adresleri", "The addresses of item pictures")),
        ("github.com", t("Yeni sürüm sorusu; yukarıdan kapatılır", "The question for a new version; switched off above")),
        ("Discord", t("Yalnız sen açarsan, kendi kanalına: alıcının adı, eşya, fiyat ve notu", "Only if you turn it on, to your own channel: the buyer's name, the item, the price and their note")),
    ];
    ui.scope(|ui| {
        ui.spacing_mut().item_spacing.y = 5.0;
        pairs(ui, &all);
    });
    ui.add_space(8.0);
    muted(ui, t("Bilgisayarında bunları okur:", "On your computer it reads:"));
    ui.add_space(3.0);
    let reads = [
        (t("Pano", "Clipboard"), t("Fiyat tuşuna basınca oyunun kopyaladığı eşya metni", "The item text the game copies when you press the price key")),
        (t("Oyun günlüğü", "Game log"), t("Client.txt: haritalar, ölümler ve ticaret mesajları", "Client.txt: maps, deaths and trade messages")),
        (t("Loot filtresi", "Loot filter"), t("Seçtiğin filtre dosyası. Değiştirilen tek oyun dosyası budur: yalnız sen istersen, yedeği alınır ve başına ayrı bir bölüm yazılır", "The filter file you choose. It is the only game file that is changed: only when you ask, after a backup, with a section of its own at the top")),
        (t("Klavye", "Keyboard"), t("Oyun öndeyken yalnız kendi kısayolları; bastığın tuşlar kaydedilmez", "Only its own shortcuts while the game is in front; what you press is not recorded")),
        (t("Oyun penceresi", "Game window"), t("Yeri ve önde olup olmadığı, açık programların adları; kaydı açarsan görüntü ve ses", "Where it is and whether it is in front, the names of open programs; picture and sound if you turn recording on")),
    ];
    ui.scope(|ui| {
        ui.spacing_mut().item_spacing.y = 5.0;
        pairs(ui, &reads);
    });
    ui.add_space(8.0);
    muted(ui, t("Programı kaldırmadan önce:", "Before you remove the program:"));
    ui.add_space(3.0);
    let gone = [
        (t("Loot filtresi", "Loot filter"), t("Filtreni değiştirdiysen Loot filtresi › Değiştirdiklerim › Kurallarımın hepsini kaldır; yedekler program klasöründedir (cache/filtre-yedek) ve onunla silinir", "If you changed your filter: Loot filter › Changed by me › Remove all my rules; the backups are in the program's folder (cache/filtre-yedek) and go with it")),
        (t("Başlangıç", "Startup"), t("Windows'la başlamasını açtıysan kapat", "If it starts with Windows, turn that off")),
        (t("Klasör", "Folder"), t("Sonra programı kapatıp klasörünü sil; başka yerde dosyası kalmaz, kayıt klasörünü değiştirdiysen videoların orada durur", "Then close the program and delete its folder; nothing is left elsewhere, except your videos if you chose another folder for them")),
    ];
    ui.scope(|ui| {
        ui.spacing_mut().item_spacing.y = 5.0;
        pairs(ui, &gone);
    });
    ui.add_space(8.0);
    text(ui, t("GGG üçüncü taraf araçlara onay vermez; kullanım kendi sorumluluğundadır.", "GGG does not approve third-party tools; you use it at your own risk."), SMALL, AMBER);
}

fn pairs(ui: &mut egui::Ui, all: &[(&str, &str)]) {
    for (place, what) in all {
        ui.horizontal(|ui| {
            ui.allocate_ui_with_layout(vec2(130.0, 18.0), Layout::left_to_right(Align::Min), |ui| {
                ui.set_min_width(130.0);
                say(ui, *place);
            });
            ui.add(Label::new(RichText::new(*what).font(body(SMALL)).color(INK2)).wrap());
        });
    }
}

/// Start, updates, backup and help.
fn program(u: &mut Ui, ui: &mut egui::Ui) {
    h2(ui, t("Program", "Program"));
    ui.add_space(3.0);
    ui.spacing_mut().item_spacing.y = APART;
    row(ui, |ui| {
        say(ui, format!("PoE 2 Hermes {}", env!("CARGO_PKG_VERSION")));
        if let Some(v) = update::newer() {
            badge(ui, &tf!("{v} çıktı", "{v} is out"), true);
        }
        if link(ui, t("Sürümler", "Releases")).clicked() {
            let r = actions::open_site(&format!("{}/releases", update::REPO));
            u.run(r);
        }
    });
    let mut on = u.d.prefs.guncelleme;
    if check(ui, &mut on, t("Açılışta yeni sürüm var mı diye bak", "Look for a newer version at the start")).changed() {
        u.set(|p| p.guncelleme = on);
    }
    // Asked once per page visit; the registry does not change by itself.
    let mut on = *u.settings.autostart.get_or_insert_with(crate::window::starts_with_windows);
    if check(ui, &mut on, t("Windows açılınca küçültülmüş olarak başla", "Start minimised together with Windows")).changed() {
        let ok = crate::window::start_with_windows(on);
        u.settings.autostart = None;
        u.run(if ok { Ok(()) } else { Err(t("Windows bu ayarı kabul etmedi", "Windows did not accept this setting").into()) });
    }
    ui.scope(|ui| {
        ui.spacing_mut().item_spacing.y = 6.0;
        row(ui, |ui| {
            say(ui, "Proxy");
            let mut v = u.settings.proxy.clone().unwrap_or(u.d.prefs.vekil.clone());
            let f = field(ui, &mut v, "http://127.0.0.1:8080", 230.0);
            if f.changed() {
                u.settings.proxy = Some(v.clone());
            }
            if f.lost_focus() {
                let v = v.trim().to_string();
                if v.is_empty() || ureq::Proxy::new(&v).is_ok() {
                    u.settings.proxy = None;
                    u.set(|p| p.vekil = v);
                } else {
                    u.run(Err(t("Proxy adresi http://sunucu:port biçiminde olmalı", "The proxy has to look like http://host:port").into()));
                }
            }
        });
        muted(ui, t("Çoğu kişi boş bırakır. Değişiklik programı yeniden açınca geçerli olur.", "Most people leave it empty. A change counts from the next start on."));
    });
    ui.scope(|ui| {
        ui.spacing_mut().item_spacing.y = 6.0;
        row(ui, |ui| {
            if btn(ui, t("Yedek al", "Back up")).clicked() {
                backup(u);
            }
            if btn(ui, t("Yedekten dön", "Restore a backup")).clicked() {
                restore(u);
            }
        });
        muted(ui, t("Ayarların, notların, aramaların ve kayıtların tek dosyada. Hesap adın içinde değildir.", "Your settings, notes, searches and records in one file. Your account name is not in it."));
    });
    ui.scope(|ui| {
        ui.spacing_mut().item_spacing.y = 6.0;
        row(ui, |ui| {
            if btn(ui, t("Hata raporunu kopyala", "Copy problem report")).clicked() {
                ui.ctx().copy_text(update::report(&u.app));
                u.app.lock().say(t("Rapor panoda. Hata bildirirken yapıştır.", "The report is on the clipboard. Paste it when you report a problem."));
                u.refresh();
            }
            if link(ui, t("Hata bildir", "Report a problem")).clicked() {
                let r = actions::open_site(&format!("{}/issues/new/choose", update::REPO));
                u.run(r);
            }
        });
        muted(ui, t("Raporda sürüm, ekran boyutu ve son hata var; hesap adın ve kullanıcı adın çıkarılır.", "The report has the version, screen size and last error; your account and user name are taken out."));
    });
}

fn backup(u: &mut Ui) {
    let (d, m, y) = day_of(crate::window::local_time());
    let dir = u.app.cfg.dir.join("yedek");
    let file = dir.join(format!("poe2-hermes-{y}-{m:02}-{d:02}.json"));
    let made = std::fs::create_dir_all(&dir).map_err(|e| e.to_string()).and_then(|_| update::backup(&u.app.cfg.cache(""), &file));
    if u.run(made.map(|_| ())) {
        u.app.lock().say(tf!("Yedek alındı: {}", "Backup saved: {}", file.file_name().unwrap_or_default().to_string_lossy()));
        crate::window::open(&dir.to_string_lossy());
        u.refresh();
    }
}

fn restore(u: &mut Ui) {
    let Some(f) = crate::window::pick_file(t("PoE 2 Hermes yedeği\0*.json\0", "PoE 2 Hermes backup\0*.json\0")) else { return };
    let r = update::restore(&u.app.cfg.cache(""), &f);
    if u.run(r.map(|_| ())) {
        // What is in memory must not be written over the restored files.
        *u = Ui::new(u.app.clone());
        u.app.lock().prefs = crate::config::Prefs::load(&u.app.cfg);
        super::hud::load(u.app.cfg.cache("paneller.json"));
        u.app.lock().say(t("Yedek geri yüklendi. Hepsinin görünmesi için programı yeniden aç.", "Backup restored. Start the program again to see all of it."));
        u.refresh();
    }
}

/// Space between the lines of a settings section.
const APART: f32 = 11.0;

fn window(u: &mut Ui, ui: &mut egui::Ui) {
    let d = u.d.clone();
    let mut p = d.prefs.clone();
    h2(ui, t("Pencere ve stash", "Window and stash"));
    ui.add_space(3.0);
    ui.spacing_mut().item_spacing.y = APART;
    check(ui, &mut p.ustte, t("Bu pencere oyunun üstünde dursun", "Keep this window above the game"));
    check(ui, &mut p.esc_gizler, t("Oyunda Esc'ye basınca fiyatlar gizlensin", "Hide the prices when Esc is pressed in the game"));
    let mut all = p.gosterim == Shown::Hepsi;
    if check(ui, &mut all, t("Oyunda üç birimi birden yaz (divine, exalted, chaos)", "Write all three currencies in the game (divine, exalted, chaos)")).changed() {
        p.gosterim = if all { Shown::Hepsi } else { Shown::Tek };
    }
    ui.scope(|ui| {
        ui.spacing_mut().item_spacing.y = 4.0;
        check(ui, &mut p.kisayollar, t("Klavye kısayolları", "Stash shortcuts"));
        let k = &u.app.cfg.tuslar;
        let what = tf!(
            "{}: imlecin altındaki eşyayı oku (public olmayan sekmeler için) · {}: sıradaki sekme · {}: göster/gizle",
            "{}: read the item under the cursor (for tabs that are not public) · {}: next tab · {}: show/hide",
            k.esya_oku,
            k.sonraki_sekme,
            k.goster_gizle
        );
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
            if ui.add_enabled_ui(ready, |ui| btn(ui, if d.calibrating { t("Vazgeç", "Cancel") } else { t("Fiyatların yerini ayarla", "Align the prices") })).inner.clicked() {
                actions::calibrate(&u.app);
                u.refresh();
            }
            if d.calibrated && link(ui, t("Varsayılan yere dön", "Back to the usual place")).clicked() {
                actions::forget_calibration(&u.app);
                u.refresh();
            }
        });
        if d.calibrating {
            text(ui, t("Oyuna geç. İmleci ızgaranın sol üst köşesine getirip Ctrl'ye, sonra sağ alt köşesine getirip yine Ctrl'ye bas.", "Go to the game. Put the cursor on the top left corner of the grid and press Ctrl, then on the bottom right corner and press Ctrl again."), SMALL, MOLTEN);
        } else {
            muted(ui, t("Fiyatlar eşyaların üzerine tam oturmuyorsa kullan. Önce bir sekme seç, oyun açık olsun.", "Use this if the prices do not sit right on the items. Choose a tab first and have the game open."));
        }
    });
    row(ui, |ui| {
        say(ui, t("Hesap", "Account"));
        let mut name = u.settings.account.clone().unwrap_or(d.account.clone());
        let f = field(ui, &mut name, t("Isim#1234", "Name#1234"), 200.0);
        let enter = f.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
        if f.changed() {
            u.settings.account = Some(name.clone());
        }
        if btn(ui, t("Değiştir", "Change")).clicked() || enter {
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
    h2(ui, t("Oyun içi şerit", "Map strip"));
    muted(ui, t("Oyunun üst kenarında ince bir satır: haritadaki süren, bu oturumdaki harita sayın ve hızın, divine kuru.", "A thin line at the top of the game: time in the map, maps of this session and your pace, the divine rate."));
    chips(ui, |ui| {
        for (s, label) in [(Strip::Kapali, t("Kapalı", "Off")), (Strip::Sol, t("Solda", "Left")), (Strip::Orta, t("Ortada", "Centre")), (Strip::Sag, t("Sağda", "Right"))] {
            if pill(ui, label, u.d.prefs.serit == s).clicked() {
                u.set(|p| p.serit = s);
            }
        }
    });
}

fn panels(u: &mut Ui, ui: &mut egui::Ui) {
    part(ui, "paneller", t("Oyun içi paneller", "In-game panels"));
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
    part(ui, "tuşlar", t("Oyun içi tuşlar", "In-game keys"));
    muted(ui, t("Kutuya tıklayıp tuşa bas; Backspace tuşu kaldırır. Yalnızca oyun öndeyken çalışırlar ve seçtiğin tuş o sırada oyuna gitmez.", "Click a box and press a key; Backspace clears it. They work only while the game is in front, and the game does not get the key then."));
    ui.add_space(3.0);
    ui.spacing_mut().item_spacing.y = APART;
    let d = u.d.clone();
    let mut on = d.prefs.oyun_tuslari;
    if check(ui, &mut on, t("Oyun içi tuşlar açık", "In-game keys on")).changed() {
        u.set(|p| p.oyun_tuslari = on);
    }
    let mut on = d.prefs.alt_e;
    if check(ui, &mut on, t("Alt+E de fiyata bakar", "Alt+E checks prices too")).changed() {
        u.set(|p| p.alt_e = on);
    }
    if on {
        ui.horizontal_wrapped(|ui| {
            muted(ui, t("PoE Overlay II de açıksa Alt+E'yi alan:", "With PoE Overlay II running too, Alt+E goes to:"));
            for (ours, label) in [(false, "PoE Overlay II"), (true, "PoE 2 Hermes")] {
                if pill(ui, label, d.prefs.alt_e_bizde == ours).clicked() {
                    u.set(|p| p.alt_e_bizde = ours);
                }
            }
        });
    }
    type Slot = fn(&mut crate::config::Prefs) -> &mut String;
    let all: [(&str, &str, &String, Slot); 4] = [
        (t("Fiyat bakma tuşu", "Price check key"), t("İmlecin altındaki eşyanın fiyatına bak", "Check the price of the item under the cursor"), &d.prefs.tus_fiyat, |p| &mut p.tus_fiyat),
        (t("Pencere tuşu", "Window key"), t("Bu pencereyi öne getir", "Bring this window to the front"), &d.prefs.tus_pencere, |p| &mut p.tus_pencere),
        (t("Benzerini bulma tuşu", "Find similar key"), t("İmlecin altındaki eşyanın benzerlerini açık stash'te parlat", "Highlight similar items in the open stash"), &d.prefs.tus_bul, |p| &mut p.tus_bul),
        (t("Bilgi sayfası tuşu", "Wiki key"), t("İmlecin altındaki eşyayı poe2db'de aç", "Open the item under the cursor on poe2db"), &d.prefs.tus_wiki, |p| &mut p.tus_wiki),
    ];
    for k in doubles(&d.prefs) {
        text(ui, tf!("{k} birden fazla yerde seçili; yalnızca biri çalışır.", "{k} is chosen in more than one place; only one of them works."), SMALL, BAD);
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
    let all = [&p.tus_fiyat, &p.tus_pencere, &p.tus_bul, &p.tus_wiki, &p.kayit.tus]
        .into_iter()
        .chain(p.makrolar.iter().map(|m| &m.tus))
        .chain(p.carklar.iter().map(|w| &w.tus))
        .chain(p.ticaret.tuslar.values());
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
pub fn key_box(u: &mut Ui, ui: &mut egui::Ui, label: &str, now: &str) -> Option<String> {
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
                u.run(Err(t(why.0, why.1).into()));
            }
            None => {}
        }
        if resp.clicked_elsewhere() {
            resp.surrender_focus();
        }
    }
    let line = if waits { MOLTEN } else if resp.hovered() { VERDIGRIS } else { EDGE };
    ui.painter().rect(r, 3.0, TILE, Stroke::new(1.0_f32, line), StrokeKind::Inside);
    let (shown, ink) = match (waits, now.is_empty()) {
        (true, _) => (t("tuşa bas…", "press a key…"), MOLTEN),
        (_, true) => (t("tuş yok", "no key"), INK2),
        _ => (now, INK),
    };
    let p = ui.painter().with_clip_rect(r.shrink(2.0).intersect(ui.clip_rect()));
    p.text(r.left_center() + vec2(11.0, 0.0), Align2::LEFT_CENTER, shown, body(13.5), ink);
    hand(resp);
    out
}

const NO_KEY: (&str, &str) = ("Bu tuş kullanılamaz. F1–F24 ya da Ctrl/Alt ile bir harf veya rakam seç", "This key cannot be used. Choose F1–F24, or a letter or digit with Ctrl/Alt");
const TYPED: (&str, &str) = ("Tek başına harf ya da rakam olmaz, oyunda sohbete yazamazdın. Yanına Ctrl ya da Alt ekle", "Not a letter or digit alone, you could not type it in the game's chat any more. Add Ctrl or Alt");
const TAKEN: (&str, &str) = ("Ctrl+A, Ctrl+C ve Ctrl+V oyunda kopyalayıp yapıştırmak için gerekli, başka bir tuş seç", "Ctrl+A, Ctrl+C and Ctrl+V are needed for copying and pasting in the game, choose another key");

/// The shortcut in an event, empty to remove it, or why it cannot be one.
fn caught(e: &Event) -> Option<Result<String, (&'static str, &'static str)>> {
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
    h2(ui, t("Makrolar", "Macros"));
    muted(ui, t("Her basış oyuna tek satır yazar. {son} sana en son yazan oyuncunun adıdır. \"Arama\" seçiliyse yazı sohbete değil arama kutusuna gider.", "Each press writes one line into the game. {last} is the name of the player who whispered last. With \"Search\" chosen the text goes into the search box instead of the chat."));
    let mut all = u.settings.draft.clone().unwrap_or(u.d.prefs.makrolar.clone());
    let (mut typing, mut done, mut gone, mut run) = (false, false, None, None);
    let game = u.d.game;
    let wide = ui.available_width() >= 640.0;
    all.iter_mut().for_each(|m| m.metin = stand_in(&m.metin));
    for (i, m) in all.iter_mut().enumerate() {
        ui.push_id(i, |ui| {
            ui.painter().hline(ui.available_rect_before_wrap().x_range(), ui.cursor().top(), Stroke::new(1.0_f32, LINE));
            ui.add_space(7.0);
            let mut words = |ui: &mut egui::Ui, value: &mut String, label: &str, w: f32| {
                let r = field(ui, value, label, w);
                typing |= r.has_focus() || r.changed();
                done |= r.lost_focus();
            };
            let side = 160.0;
            let first = |u: &mut Ui, ui: &mut egui::Ui, m: &mut Macro| {
                key_box(u, ui, &tf!("{} tuşu", "Key for {}", if m.ad.is_empty() { t("makro", "macro") } else { &m.ad }), &m.tus.clone()).map(|k| m.tus = k).is_some()
            };
            let mut key = false;
            let mut last = |ui: &mut egui::Ui, m: &mut Macro| {
                ui.spacing_mut().item_spacing.x = 10.0;
                let turned = check(ui, &mut m.arama, t("Arama", "Search")).changed();
                if ui.add_enabled_ui(game, |ui| link(ui, t("Çalıştır", "Run"))).inner.on_disabled_hover_text(t("Path of Exile 2 açık değil", "Path of Exile 2 is not running")).clicked() {
                    run = Some(i);
                }
                if erase(ui) {
                    gone = Some(i);
                }
                turned
            };
            if wide {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 10.0;
                    let room = ui.available_width() - KEY_WIDE - side - 30.0;
                    words(ui, &mut m.ad, t("Ad", "Name"), room * 0.36);
                    key |= first(u, ui, m);
                    words(ui, &mut m.metin, t("Yazılacak", "Text"), room * 0.64);
                    key |= last(ui, m);
                });
            } else {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 10.0;
                    let room = ui.available_width() - KEY_WIDE - 10.0;
                    words(ui, &mut m.ad, t("Ad", "Name"), room);
                    key |= first(u, ui, m);
                });
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 10.0;
                    let room = ui.available_width() - side - 10.0;
                    words(ui, &mut m.metin, t("Yazılacak", "Text"), room);
                    key |= last(ui, m);
                });
            }
            done |= key;
        });
    }
    // Kept as one word whatever the language, so that ready-made ones are known again.
    all.iter_mut().for_each(|m| m.metin = m.metin.replace("{last}", "{son}"));
    if let Some(i) = gone {
        all.remove(i);
        done = true;
    }
    if btn(ui, t("Makro ekle", "Add macro")).clicked() {
        all.push(Macro { ad: t("Yeni makro", "New macro").into(), tus: String::new(), arama: false, metin: "/hideout".into() });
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
