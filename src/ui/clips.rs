//! Kayıtlar: ölümlerin ve tuşla saklanan anların klipleri, film karesi gibi dizilir.

use super::kit::*;
use super::{images, settings, Ui, View};
use crate::lang::t;
use crate::replay::{Boy, Clip, Library, Look, State, Why};
use egui::*;

#[derive(Default)]
pub struct Page {
    /// The clip being renamed and its new name.
    naming: Option<(String, String)>,
    /// The folder while it is being typed.
    folder: Option<String>,
    only: Option<Why>,
}

fn size(bytes: u64) -> String {
    let mb = bytes as f64 / 1e6;
    if mb < 1000.0 { format!("{} MB", whole(mb.max(1.0))) } else { format!("{} GB", fixed(mb / 1000.0, 1)) }
}

/// One line about what the recorder does right now: short word, explanation, colour.
pub fn state(s: &State) -> (String, String, Color32) {
    match s {
        State::Off => (t("Kapalı", "Off").into(), t("Hiçbir şey kaydedilmiyor, bilgisayara yükü yok.", "Nothing is recorded and nothing is used.").into(), INK2),
        State::Waiting => (t("Oyunu bekliyor", "Waiting for the game").into(), t("Oyun açılınca kendiliğinden başlar.", "Starts by itself once the game is open.").into(), AMBER),
        State::Problem(why) => (t("Kaydedemiyor", "Cannot record").into(), tf!("{why}. Birazdan yeniden denerim.", "{why}. I will try again shortly."), BAD),
        State::Recording(i) => {
            let by = if i.software { t("işlemci kodluyor (ekran kartında kodlayıcı yok)", "coded by the processor (no encoder on the graphics card)") } else { t("ekran kartı kodluyor", "coded by the graphics card") };
            let sound = if i.sound { t("oyun sesiyle", "with the game's sound") } else { t("sessiz", "no sound") };
            let line = tf!(
                "Son {} sn bellekte ({} MB) · {}x{}, {} fps · {by} · {sound}",
                "Last {} s in memory ({} MB) · {}x{}, {} fps · {by} · {sound}",
                i.secs, i.mb, i.w, i.h, i.fps
            );
            (t("Kaydediyor", "Recording").into(), line, GOOD)
        }
    }
}

pub fn show(u: &mut Ui, ui: &mut egui::Ui) {
    let look = u.app.replay.look();
    section(ui, |ui| switch(u, ui, &look));
    if look.library.clips.is_empty() {
        section(ui, |ui| {
            empty(ui, if u.d.prefs.kayit.acik {
                t("Henüz klip yok. Ölünce ya da tuşa basınca ilk karen burada belirir.", "No clips yet. Your first one appears here when you die or press the key.")
            } else {
                t("Kaydı açarsan ölümlerin ve sakladığın anlar burada birikir.", "Turn recording on and your deaths and saved moments collect here.")
            })
        });
    } else {
        section(ui, |ui| film(u, ui, &look.library));
    }
    section(ui, |ui| choices(u, ui, &look));
}

fn switch(u: &mut Ui, ui: &mut egui::Ui, look: &Look) {
    let on = u.d.prefs.kayit.acik;
    let (word, line, c) = state(&look.state);
    between(ui, 520.0, |ui, side| {
        if side == 1 {
            let label = if on { t("Kaydı kapat", "Stop recording") } else { t("Kaydı aç", "Start recording") };
            if if on { btn(ui, label) } else { main_btn(ui, label) }.clicked() {
                u.set(|p| p.kayit.acik = !on);
            }
            if matches!(look.state, State::Recording(_)) && btn(ui, t("Şimdi sakla", "Save now")).clicked() {
                let r = u.app.keep_clip(Why::Tus);
                u.run(r);
            }
            return;
        }
        ui.horizontal(|ui| {
            let (r, _) = ui.allocate_exact_size(vec2(20.0, 26.0), Sense::hover());
            if matches!(look.state, State::Recording(_)) {
                halo(ui.painter(), r.center(), 6.0, 13.0, fade(BAD, 0.5));
                ui.painter().circle_filled(r.center(), 6.0, BAD);
            } else {
                ui.painter().circle_stroke(r.center(), 6.0, Stroke::new(1.5_f32, c));
            }
            ui.label(RichText::new(word.clone()).font(display(21.0)).color(c));
        });
    });
    muted(ui, line);
    if look.saving > 0 {
        text(ui, t("Klip hazırlanıyor…", "Finishing a clip…"), SMALL, MOLTEN);
    }
}

fn film(u: &mut Ui, ui: &mut egui::Ui, lib: &Library) {
    between(ui, 560.0, |ui, side| {
        if side == 0 {
            h2(ui, t("Film şeridi", "Film strip"));
        } else {
            let n = lib.clips.len();
            muted(ui, tf!("{n} klip, {}", "{n} clips, {}", size(lib.bytes())));
            for (w, label) in [(Some(Why::Tus), t("Sakladıkların", "Saved")), (Some(Why::Olum), t("Ölümler", "Deaths")), (None, t("Hepsi", "All"))] {
                if pill(ui, label, u.clips.only == w).clicked() {
                    u.clips.only = w;
                }
            }
        }
    });
    let list: Vec<&Clip> = lib.clips.iter().filter(|c| u.clips.only.is_none_or(|w| w == c.why)).collect();
    if list.is_empty() {
        return empty(ui, t("Bu türden klip yok.", "No clips of this kind."));
    }
    let gap = 14.0;
    let room = ui.available_width();
    let n = ((room + gap) / (250.0 + gap)).floor().max(1.0);
    let w = (room - gap * (n - 1.0)) / n;
    for line in list.chunks(n as usize) {
        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = gap;
            for c in line {
                ui.push_id(&c.file, |ui| {
                    ui.allocate_ui_with_layout(vec2(w, 10.0), Layout::top_down(Align::Min), |ui| {
                        ui.set_width(w);
                        ui.spacing_mut().item_spacing = vec2(10.0, 4.0);
                        card(u, ui, lib, c, w);
                    });
                });
            }
        });
    }
}

fn mmss(secs: f32) -> String {
    clock(secs.round() as i64)
}

fn card(u: &mut Ui, ui: &mut egui::Ui, lib: &Library, c: &Clip, w: f32) {
    let edge = 13.0;
    let (r, resp) = ui.allocate_exact_size(vec2(w, (w * 9.0 / 16.0).round() + edge * 2.0), Sense::click());
    let title = if !c.name.is_empty() { c.name.clone() } else if c.map.is_empty() { t("Adsız yer", "Unknown place").into() } else { c.map.clone() };
    name(ui, &resp, &tf!("klip {title}", "clip {title}"));
    let resp = hand(resp).on_hover_text(t("Oynatıcında aç", "Open in your player"));
    let tone = if c.why == Why::Olum { BAD } else { super::art::accent(View::Clips) };
    let hot = resp.hovered() || resp.has_focus();
    let p = ui.painter().with_clip_rect(r.intersect(ui.clip_rect()));
    // The strip: black film with its holes.
    p.rect_filled(r, 3.0, hex(0x020303));
    let holes = (w / 17.0).floor();
    for i in 0..holes as usize {
        let x = r.left() + (i as f32 + 0.5) * w / holes;
        for y in [r.top() + edge / 2.0, r.bottom() - edge / 2.0] {
            p.rect_filled(Rect::from_center_size(pos2(x, y), vec2(7.0, 5.0)), 1.5, if hot { AXIS } else { LINE });
        }
    }
    let pic = r.shrink2(vec2(0.0, edge));
    if !images::paint(ui, &format!("file:{}", lib.picture(c).display()), pic) {
        glyph(&p, "kayit", pic.center(), 40.0, AXIS);
    }
    if hot {
        p.circle_filled(pic.center(), 23.0, fade(VOID, 0.75));
        p.circle_stroke(pic.center(), 23.0, Stroke::new(1.5_f32, tone));
        let at = pic.center() + vec2(2.0, 0.0);
        p.add(Shape::convex_polygon(vec![at + vec2(-7.0, -10.0), at + vec2(10.0, 0.0), at + vec2(-7.0, 10.0)], INK, Stroke::NONE));
    }
    // How long it is and where in it the moment lies.
    let g = p.layout_no_wrap(mmss(c.secs), body(12.0), INK);
    let tag = Rect::from_min_size(pic.right_bottom() - vec2(g.size().x + 16.0, 28.0), g.size() + vec2(10.0, 4.0));
    p.rect_filled(tag, 2.0, fade(VOID, 0.8));
    p.galley(tag.min + vec2(5.0, 2.0), g, INK);
    let bar = Rect::from_min_max(pos2(pic.left(), pic.bottom() - 3.0), pic.max);
    p.rect_filled(bar, 0.0, fade(INK, 0.25));
    let x = bar.left() + bar.width() * (c.before / c.secs.max(0.1)).clamp(0.0, 1.0);
    p.rect_filled(Rect::from_min_max(pos2(x - 2.0, bar.top() - 5.0), pos2(x + 2.0, bar.bottom())), 0.0, tone);
    p.rect_stroke(r, 3.0, Stroke::new(1.0_f32, if hot { tone } else { LINE }), StrokeKind::Inside);
    focus_ring(ui, &resp, r, 3.0);
    if resp.clicked() {
        open(u, lib.video(c));
    }

    if let Some((_, new)) = u.clips.naming.as_mut().filter(|n| n.0 == c.file) {
        let f = field(ui, new, t("Klibin adı", "Name of the clip"), w);
        f.request_focus();
        let (done, stop) = ui.input(|i| (i.key_pressed(Key::Enter), i.key_pressed(Key::Escape)));
        let new = new.clone();
        if done || stop || f.clicked_elsewhere() {
            u.clips.naming = None;
            if !stop {
                let r = u.app.replay.rename(&c.file, &new);
                u.run(r);
            }
        }
    } else {
        ui.horizontal(|ui| {
            let (r, resp) = ui.allocate_exact_size(vec2(18.0, 20.0), Sense::click());
            let label = if c.fav { t("favoriden çıkar", "remove from favourites") } else { t("favori yap: yer açılırken silinmez", "favourite: never deleted to make room") };
            name(ui, &resp, label);
            ui.painter().text(r.center(), Align2::CENTER_CENTER, if c.fav { "★" } else { "☆" }, body(17.0), if c.fav { MOLTEN } else { INK2 });
            focus_ring(ui, &resp, r, 2.0);
            if hand(resp).on_hover_text(label).clicked() {
                let r = u.app.replay.favourite(&c.file, !c.fav);
                u.run(r);
            }
            ui.add(Label::new(RichText::new(&title).font(display(16.0)).color(INK)).truncate());
        });
    }
    let why = if c.why == Why::Olum { t("ölüm", "death") } else { t("saklanan an", "saved moment") };
    let mut facts = format!(" · {} · {}", when(c.at), size(c.bytes));
    if !c.sound {
        facts += &format!(" · {}", t("sessiz", "no sound"));
    }
    mixed(ui, &[(why, SMALL, tone), (&facts, SMALL, INK2)]);
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = vec2(12.0, 0.0);
        if link(ui, t("Kopyala", "Copy")).on_hover_text(t("Dosyayı panoya koyar; Discord'da Ctrl+V ile yapıştır", "Puts the file on the clipboard; paste it into Discord with Ctrl+V")).clicked() {
            let r = crate::capture::write_file(&lib.video(c));
            if u.run(r.then_some(()).ok_or(t("Pano başka bir program tarafından kullanılıyor", "Another program is using the clipboard").into())) {
                u.app.lock().say(t("Klip panoda, istediğin yere yapıştır", "The clip is on the clipboard, paste it anywhere"));
            }
        }
        if link(ui, t("Adlandır", "Rename")).clicked() {
            u.clips.naming = Some((c.file.clone(), c.name.clone()));
        }
        if link(ui, t("Sil", "Delete")).on_hover_text(t("Geri dönüşüm kutusuna gider", "Goes to the recycle bin")).clicked() {
            let r = u.app.replay.delete(&c.file);
            u.run(r);
        }
    });
    ui.add_space(8.0);
}

fn open(u: &mut Ui, path: std::path::PathBuf) {
    let ok = crate::window::open(&path.to_string_lossy());
    u.run(ok.then_some(()).ok_or(tf!("Açılamadı: {}", "Could not be opened: {}", path.display())));
}

fn choices(u: &mut Ui, ui: &mut egui::Ui, look: &Look) {
    h2(ui, t("Nasıl kaydedeyim?", "How to record"));
    muted(ui, t(
        "Yalnızca oyun penceresi alınır, masaüstün asla. Son saniyeler bellekte döner; dosya ancak ölünce ya da tuşa basınca yazılır.",
        "Only the game's window is taken, never your desktop. The last seconds go round in memory; a file is written only when you die or press the key.",
    ));
    let old = u.d.prefs.kayit.clone();
    let mut s = old.clone();
    ui.add_space(2.0);
    check(ui, &mut s.olum, t("Her ölümümü sakla", "Save every death"));
    check(ui, &mut s.ses, t("Oyunun sesini de al (yalnızca oyunun; Discord ve müzik girmez)", "Take the game's sound too (only the game's, no Discord or music)"));
    ui.horizontal(|ui| {
        if let Some(k) = settings::key_box(u, ui, t("Kayıt tuşu", "Clip key"), &s.tus) {
            s.tus = k;
        }
        ui.add(Label::new(RichText::new(t("O anı sakla (kayıt açık ve oyun öndeyken)", "Save the moment (while recording, with the game in front)")).font(body(BODY)).color(INK)).wrap());
    });
    ui.add_space(4.0);
    let secs = |list: &[u32]| list.iter().map(|n| (*n, tf!("{n} sn", "{n} s"))).collect::<Vec<_>>();
    let mut boy = s.boy as u32;
    let mut all: [(&str, &str, Vec<(u32, String)>, &mut u32); 5] = [
        ("once", t("Öncesi", "Before"), secs(&[5, 10, 15, 20, 30, 45, 60, 90, 120]), &mut s.once),
        ("sonra", t("Sonrası", "After"), secs(&[0, 2, 5, 10, 15, 30]), &mut s.sonra),
        ("boy", t("Boyut", "Size"), vec![(0, "720p".into()), (1, "1080p".into()), (2, t("Oyunla aynı", "Same as the game").into())], &mut boy),
        ("fps", t("Akıcılık", "Smoothness"), [30, 60].map(|n| (n, format!("{n} fps"))).into(), &mut s.fps),
        ("kota", t("En çok yer", "Space at most"), [1, 2, 5, 10, 20, 50].map(|n| (n, format!("{n} GB"))).into(), &mut s.kota),
    ];
    let per_row = if ui.available_width() < 780.0 { 2 } else { 5 };
    for line in all.chunks_mut(per_row) {
        ui.horizontal(|ui| {
            for (id, label, list, v) in line {
                muted(ui, *label);
                let list: Vec<(u32, &str)> = list.iter().map(|(a, b)| (*a, b.as_str())).collect();
                combo(ui, *id, &list, *v);
                ui.add_space(8.0);
            }
        });
    }
    s.boy = [Boy::P720, Boy::P1080, Boy::Oyun][boy as usize];
    muted(ui, t(
        "Yer dolunca en eski klip silinir; yıldızlı olanlara dokunulmaz.",
        "When the space is full the oldest clip is deleted; starred ones are left alone.",
    ));
    ui.add_space(2.0);
    row(ui, |ui| {
        muted(ui, t("Klasör", "Folder"));
        let mut now = u.clips.folder.clone().unwrap_or(s.klasor.clone());
        let f = field(ui, &mut now, &look.library.dir.to_string_lossy(), (ui.available_width() - 130.0).min(400.0));
        if f.changed() {
            u.clips.folder = Some(now.clone());
        }
        if f.lost_focus() {
            u.clips.folder = None;
            match usable(&now) {
                Ok(()) => s.klasor = now.trim().trim_matches('"').into(),
                Err(e) => {
                    u.run(Err(e));
                }
            }
        }
        if btn(ui, t("Klasörü aç", "Open folder")).clicked() {
            let _ = std::fs::create_dir_all(&look.library.dir);
            // There may be nothing in it yet.
            let dir = u.d.prefs.kayit.folder(&u.app.cfg.cache(""));
            let _ = std::fs::create_dir_all(&dir);
            open(u, dir);
        }
    });
    if s != old {
        u.set(|p| p.kayit = s);
    }
}

/// Whether clips can be kept in a folder the player typed.
fn usable(folder: &str) -> Result<(), String> {
    let folder = folder.trim().trim_matches('"');
    if folder.is_empty() {
        return Ok(());
    }
    let p = std::path::Path::new(folder);
    if !p.is_absolute() {
        return Err(t("Klasörün tam yolunu yaz, örnek: D:\\Klipler", "Write the full path of the folder, for example D:\\Clips").into());
    }
    std::fs::create_dir_all(p).map_err(|e| tf!("Klasör kullanılamıyor: {e}", "The folder cannot be used: {e}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn folder_must_be_a_full_path() {
        assert!(usable("").is_ok() && usable("  ").is_ok());
        assert!(usable("klipler").is_err() && usable("Q?:\\x").is_err());
    }

    #[test]
    fn sizes_read_well() {
        assert_eq!((size(10), size(38_400_000), size(1_260_000_000)), ("1 MB".into(), "38 MB".into(), "1,3 GB".into()));
    }
}
