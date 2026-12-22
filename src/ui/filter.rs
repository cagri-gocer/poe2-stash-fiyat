//! Loot filtresi: piyasa fiyatlarına göre ne gizleniyor, ne boşuna gösteriliyor; değiştirme ve geri alma.

use super::images;
use super::kit::*;
use super::market::lines;
use super::Ui;
use crate::actions::{self, Audit, Judged};
use crate::filter::{Level, Verdict};
use egui::*;
use std::collections::HashSet;

#[derive(Clone, Copy, Default, PartialEq)]
pub enum List {
    /// Hidden although valuable.
    #[default]
    Hidden,
    /// Shown although cheap.
    Cheap,
    /// Changed by the user here.
    Mine,
    All,
}

#[derive(Default)]
pub struct Page {
    /// Name of the filter being looked at; `None` is the one chosen in the game.
    pub file: Option<String>,
    pub list: List,
    q: String,
    /// The game does not know the last change yet.
    changed: bool,
    /// The earlier copies are unfolded.
    copies: bool,
    /// Last frame the page was drawn in; the filter is read anew when it opens.
    seen: u64,
}

const LISTS: [(List, &str, &str); 4] = [
    (List::Hidden, "Gizlenen ama değerli", "Filtren bunları yerde göstermiyor."),
    (List::Cheap, "Gösterilen ama ucuz", "Tanesi eşiğinin altında kalanlar."),
    (List::Mine, "Değiştirdiklerim", "Filtrenin başına yazılan kuralların."),
    (List::All, "Hepsi", "Eşya ara ve filtrenin ne yaptığını gör."),
];

fn unique(e: &Judged) -> bool {
    e.cat == "unique"
}

/// Whether something belongs into a list; prices in exalted.
fn belongs(a: &Audit, e: &Judged, list: List, exalted: f64, low: f64, high: f64) -> bool {
    let ex = e.divine * exalted;
    match list {
        List::Hidden => e.known && !e.verdict.shown && ex >= high,
        List::Cheap => e.known && e.verdict.shown && ex < low && !unique(e),
        List::Mine => a.rules.contains_key(&e.name) && !unique(e),
        List::All => true,
    }
}

/// "200 184 148 255" as the filter writes it.
fn colour(v: &Verdict, key: &str, first: [u8; 4]) -> Color32 {
    let read = |s: &String| {
        let n: Vec<u8> = s.split_whitespace().filter_map(|n| n.parse().ok()).collect();
        (n.len() >= 3).then(|| [n[0], n[1], n[2], n.get(3).copied().unwrap_or(255)])
    };
    let [r, g, b, a] = v.style.get(key).and_then(read).unwrap_or(first);
    Color32::from_rgba_unmultiplied(r, g, b, a)
}

/// The label on the ground, in the colours and size of the filter, with the verdict below.
fn ground(ui: &mut egui::Ui, e: &Judged, height: f32) {
    let v = &e.verdict;
    let sub = format!("{}{}", if v.shown { "gösterir" } else { "gizler" }, v.line.map_or(", kural yok".into(), |l| format!(", satır {l}")));
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::hover());
    let p = ui.painter();
    let below = p.layout_no_wrap(sub, body(SMALL), INK2);
    let mut p2 = p.clone();
    let size = v.style.get("SetFontSize").and_then(|s| s.parse::<f32>().ok()).unwrap_or(32.0) * 0.42;
    let ink = colour(v, "SetTextColor", [200, 184, 148, 255]);
    let mut job = text::LayoutJob::simple_singleline(e.name.clone(), body(size.clamp(11.0, 20.0)), ink);
    job.wrap = text::TextWrapping { max_rows: 1, break_anywhere: true, ..text::TextWrapping::from_wrap_mode_and_width(TextWrapMode::Truncate, r.width().min(260.0) - 20.0) };
    if !v.shown {
        p2.multiply_opacity(0.45);
        job.sections.iter_mut().for_each(|s| s.format.strikethrough = Stroke::new(1.0_f32, ink));
    }
    let g = if e.known { p.layout_job(job) } else { p.layout_no_wrap("sınıfı bilinmiyor".into(), body(SMALL), INK2) };
    let label = g.size() + if e.known { vec2(18.0, 3.0) } else { Vec2::ZERO };
    let top = r.center().y - (label.y + 3.0 + below.size().y) / 2.0;
    let b = Rect::from_min_size(pos2(r.left(), top), label);
    if e.known {
        p2.rect(b, 0.0, colour(v, "SetBackgroundColor", [0, 0, 0, 200]), Stroke::new(1.0_f32, colour(v, "SetBorderColor", [0, 0, 0, 0])), StrokeKind::Inside);
    }
    p2.galley(b.center() - g.size() / 2.0, g, INK);
    p.galley(pos2(r.left(), b.bottom() + 3.0), below, INK2);
}

/// What the page wants done after it is drawn.
enum Do {
    Level(Vec<String>, Option<Level>),
    Copy,
    Restore(String),
    Choose(String),
}

pub fn show(u: &mut Ui, ui: &mut egui::Ui) {
    if u.market.is_none() {
        section(ui, |ui| empty(ui, "Piyasa verisi yükleniyor, denetim ondan sonra başlar."));
        return;
    }
    let now = ui.ctx().cumulative_pass_nr();
    if now > u.filter.seen + 1 {
        // The file may have been changed by the game or another program meanwhile.
        u.ask_audit(u.filter.file.clone());
    }
    u.filter.seen = now;
    let a = match &u.audit {
        Some(Ok(a)) => a.clone(),
        Some(Err(e)) => {
            let e = e.clone();
            return again(u, ui, &e);
        }
        None => {
            section(ui, |ui| empty(ui, "Filtre denetleniyor…"));
            return;
        }
    };
    if a.files.is_empty() {
        return again(u, ui, "Filtre bulunamadı. Filtre dosyaları Belgeler > My Games > Path of Exile 2 klasöründe olmalı.");
    }
    let mut wish = None;
    section(ui, |ui| about(u, ui, &a, &mut wish));
    if !a.backups.is_empty() && !a.online {
        section(ui, |ui| copies(u, ui, &a, &mut wish));
    }
    list(ui, |ui| table(u, ui, &a, &mut wish));
    if let Some(w) = wish {
        act(u, &a, w);
    }
}

/// A problem with the files, and a way to look again.
fn again(u: &mut Ui, ui: &mut egui::Ui, why: &str) {
    section(ui, |ui| {
        empty(ui, why);
        ui.vertical_centered(|ui| {
            if btn(ui, "Yeniden bak").clicked() {
                u.audit = None;
                u.ask_audit(None);
                u.filter.file = None;
            }
        });
        ui.add_space(12.0);
    });
}

fn act(u: &mut Ui, a: &Audit, w: Do) {
    let mut file = Some(a.chosen.clone());
    let ok = match w {
        Do::Level(names, level) => {
            let r = actions::filter_level(&u.app, &a.chosen, &names, level);
            u.run(r)
        }
        Do::Restore(copy) => {
            let r = actions::filter_restore(&u.app, &a.chosen, &copy);
            u.run(r)
        }
        Do::Copy => match actions::filter_copy(&a.chosen) {
            Ok(name) => {
                u.app.lock().say(format!("{name} oluşturuldu. Oyunun ayarlarından bu filtreyi seç."));
                file = Some(name);
                u.audit = None;
                u.run(Ok(()));
                false
            }
            Err(e) => u.run(Err(e)),
        },
        Do::Choose(name) => {
            file = Some(name);
            u.audit = None;
            u.filter.changed = false;
            false
        }
    };
    u.filter.changed |= ok;
    u.filter.file = file.clone();
    u.ask_audit(file);
}

fn about(u: &mut Ui, ui: &mut egui::Ui, a: &Audit, wish: &mut Option<Do>) {
    let labels: Vec<(String, String)> = a
        .files
        .iter()
        .map(|f| (f.name.clone(), format!("{}{}{}", f.name, if f.active { " (oyunda seçili)" } else { "" }, if f.online { " (online)" } else { "" })))
        .collect();
    let choices: Vec<(String, &str)> = labels.iter().map(|(n, l)| (n.clone(), l.as_str())).collect();
    between(ui, 560.0, |ui, side| {
        if side == 0 {
            h2(ui, "Loot filtresi");
            return;
        }
        let mut file = a.chosen.clone();
        if combo(ui, "filtre dosyası", &choices, &mut file) {
            *wish = Some(Do::Choose(file));
        }
    });
    muted(
        ui,
        "Filtren piyasa fiyatlarıyla karşılaştırılır (tek adet, alan seviyesi 80). Değişiklikler dosyanın başına ayrı bir bölüm olarak yazılır, filtrenin kendisi değişmez; ilk hali cache/filtre-yedek klasöründe saklanır.",
    );
    let active = a.files.iter().any(|f| f.active && f.name == a.chosen && f.online == a.online);
    if a.online {
        row(ui, |ui| {
            say(ui, "Bu filtre siteden takip ediliyor, oyun üzerine yazar. Değiştirmek için kopyasını çıkar.");
            if btn(ui, "Düzenlenebilir kopya oluştur").clicked() {
                *wish = Some(Do::Copy);
            }
        });
    } else if !active {
        text(ui, "Oyunda bu filtre seçili değil. Değişikliklerin görünmesi için oyunun ayarlarından bu filtreyi seç.", 13.5, AMBER);
    }
    let old = u.kept.limits.clone();
    row(ui, |ui| {
        ui.spacing_mut().item_spacing.x = 22.0;
        for (label, id, v) in [("Değerli say: en az", "değerli", &mut u.kept.limits.high), ("Ucuz say: en çok", "ucuz", &mut u.kept.limits.low)] {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 8.0;
                say(ui, label);
                let mut n = Some(*v);
                if number(ui, id, &mut n, 70.0).changed() {
                    *v = n.unwrap_or(0.0).max(0.0);
                }
                muted(ui, "exalted");
            });
        }
        if u.filter.changed && active {
            let r = ui.add_enabled(u.d.game, |ui: &mut egui::Ui| main_btn(ui, "Oyunda yenile"));
            let hint = "Oyuna /reloaditemfilter yazar";
            if r.on_hover_text(hint).on_disabled_hover_text(format!("{hint}\nOyun açıkken çalışır")).clicked() {
                u.chat("/reloaditemfilter");
            }
        }
    });
    if u.kept.limits != old {
        u.save();
    }
    if let Some((what, v)) = &a.checked {
        need_letters(ui.ctx(), what);
        row(ui, |ui| {
            muted(ui, "Son baktığın eşya");
            say(ui, what);
            badge(ui, if v.shown { "gösterir" } else { "gizler" }, v.shown);
            muted(ui, rule(v));
        });
    }
}

/// The deciding rule in words.
fn rule(v: &Verdict) -> String {
    match v.line {
        Some(l) if v.note.is_empty() => format!("satır {l}"),
        Some(l) => format!("satır {l} · {}", v.note),
        None => "hiçbir kural tutmuyor".into(),
    }
}

fn copies(u: &mut Ui, ui: &mut egui::Ui, a: &Audit, wish: &mut Option<Do>) {
    let open = &mut u.filter.copies;
    let label = format!("Eski hallerine dön ({})", a.backups.len());
    let g = ui.painter().layout_no_wrap(label.clone(), body(BODY), INK);
    let (r, resp) = ui.allocate_exact_size(vec2(g.size().x + 22.0, 22.0), Sense::click());
    name(ui, &resp, &label);
    let (at, c) = (pos2(r.left() + 6.0, r.center().y), if resp.hovered() { MOLTEN } else { VERDIGRIS });
    let corners = if *open { [(-4.5, -2.5), (4.5, -2.5), (0.0, 3.5)] } else { [(-2.5, -4.5), (3.5, 0.0), (-2.5, 4.5)] };
    ui.painter().add(Shape::convex_polygon(corners.iter().map(|(x, y)| at + vec2(*x, *y)).collect(), c, Stroke::NONE));
    ui.painter().galley(pos2(r.left() + 20.0, r.center().y - g.size().y / 2.0), g, INK);
    focus_ring(ui, &resp, r, 2.0);
    if hand(resp).clicked() {
        *open = !*open;
    }
    if !*open {
        return;
    }
    muted(ui, "Program filtreyi değiştirmeden önceki halini saklar. Geri dönünce şimdiki hali de burada kalır.");
    ui.spacing_mut().item_spacing.y = 0.0;
    for (file, at) in &a.backups {
        let at = to_local(*at);
        zone(ui, |ui, side| {
            if side == 0 {
                say(ui, format!("{} {}, {}", day(at), day_of(at).2, hour(at)));
            } else if link(ui, "Bu hale dön").clicked() {
                *wish = Some(Do::Restore(file.clone()));
            }
        });
    }
}

fn table(u: &mut Ui, ui: &mut egui::Ui, a: &Audit, wish: &mut Option<Do>) {
    let (ex, lim) = (u.d.exalted, u.kept.limits.clone());
    let of = |l: List| a.items.iter().filter(move |e| belongs(a, e, l, ex, lim.low, lim.high));
    let mut found: Vec<&Judged> = vec![];
    pad(ui, |ui| {
        let p = &mut u.filter;
        chips(ui, |ui| {
            for (l, title, _) in LISTS {
                if pill(ui, &format!("{title} ({})", whole(of(l).count() as f64)), p.list == l).clicked() {
                    p.list = l;
                }
            }
        });
        let q = p.q.trim().to_lowercase();
        found = of(p.list).filter(|e| q.is_empty() || e.name.to_lowercase().contains(&q)).collect();
        // The dearest matters most, among cheap things the cheapest.
        found.sort_by(|x, y| if p.list == List::Cheap { x.divine.total_cmp(&y.divine) } else { y.divine.total_cmp(&x.divine) });
        // A base can stand in the list for its unique; only what has its own price is changed at once.
        let bases: HashSet<&str> = found.iter().filter(|e| !unique(e)).map(|e| e.name.as_str()).collect();
        let bulk = match p.list {
            _ if a.online || bases.is_empty() => None,
            List::Hidden => Some((format!("Listedekilerin hepsini göster ({})", bases.len()), Some(Level::Goster))),
            List::Cheap => Some((format!("Listedekilerin hepsini gizle ({})", bases.len()), Some(Level::Gizle))),
            List::Mine => Some((format!("Kurallarımın hepsini kaldır ({})", bases.len()), None)),
            List::All => None,
        };
        let hint = LISTS.iter().find(|l| l.0 == p.list).map_or("", |l| l.2);
        row(ui, |ui| {
            field(ui, &mut p.q, "Eşya ara", 230.0);
            if let Some((label, level)) = &bulk {
                if btn(ui, label).clicked() {
                    *wish = Some(Do::Level(bases.iter().map(|b| b.to_string()).collect(), *level));
                }
            }
            muted(ui, hint);
        });
    });
    if found.is_empty() {
        let none = if u.filter.list == List::Hidden && u.filter.q.trim().is_empty() { "Bu eşiğin üzerinde gizlenen eşya yok." } else { "Liste boş." };
        return empty(ui, none);
    }
    // Without room the look on the ground and the switches share a column.
    let wide = ui.available_width() > 700.0;
    let (t, names, high) = if wide {
        (Table::new(ui, &[(W::Part(1.0), false), (W::Pt(66.0), true), (W::Part(0.85), false), (W::Pt(184.0), false)]), &["Eşya", "Exalted", "Yerde görünüşü", "Değiştir"][..], 50.0)
    } else {
        (Table::new(ui, &[(W::Part(1.0), false), (W::Pt(62.0), true), (W::Pt(200.0), false)]), &["Eşya", "Exalted", "Görünüşü"][..], 82.0)
    };
    t.head(ui, names);
    for e in found {
        t.row(ui, high, false, |ui, i| match i {
            0 => {
                ui.spacing_mut().item_spacing.x = 9.0;
                if !e.image.is_empty() {
                    images::icon(ui, &e.image, 28.0);
                }
                let r = lines(ui, &e.name, INK, &e.best.as_ref().map_or(String::new(), |b| format!("en değerlisi {b}")));
                tip(r, &[e.name.clone(), e.best.as_ref().map_or(String::new(), |b| format!("En değerli unique: {b}")), rule(&e.verdict)]);
            }
            1 => drop(say(ui, num(e.divine * ex))),
            2 if wide => ground(ui, e, high),
            2 => {
                ui.vertical(|ui| {
                    ui.spacing_mut().item_spacing.y = 2.0;
                    ground(ui, e, 48.0);
                    levels(ui, a, e, wish);
                });
            }
            _ => levels(ui, a, e, wish),
        });
    }
}

/// The three switches of one base type; pressing the lit one removes the rule.
fn levels(ui: &mut egui::Ui, a: &Audit, e: &Judged, wish: &mut Option<Do>) {
    if unique(e) {
        muted(ui, "unique, yalnızca bilgi");
        return;
    }
    if a.online {
        return;
    }
    let now = a.rules.get(&e.name).copied();
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 6.0;
        for (l, label) in [(Level::Vurgula, "Vurgula"), (Level::Goster, "Göster"), (Level::Gizle, "Gizle")] {
            if mark(ui, label, now == Some(l), l != Level::Gizle).clicked() {
                *wish = Some(Do::Level(vec![e.name.clone()], (now != Some(l)).then_some(l)));
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn verdict(shown: bool, style: &[(&str, &str)]) -> Verdict {
        Verdict { shown, line: None, note: String::new(), style: style.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect(), own: None }
    }

    #[test]
    fn sorts_things_into_lists() {
        let item = |name: &str, cat, divine, shown, known| Judged { name: name.into(), cat, divine, image: String::new(), best: None, verdict: verdict(shown, &[]), known };
        let mut a = Audit::default();
        a.rules.insert("Mine".into(), Level::Gizle);
        let is = |e: &Judged, l| belongs(&a, e, l, 300.0, 0.2, 5.0);
        assert!(is(&item("Dear", "Currency", 1.0, false, true), List::Hidden));
        assert!(is(&item("Dear", "unique", 1.0, false, true), List::Hidden));
        // Not judged fairly, or already shown.
        assert!(!is(&item("Dear", "Currency", 1.0, false, false), List::Hidden));
        assert!(!is(&item("Dear", "Currency", 1.0, true, true), List::Hidden));
        assert!(is(&item("Cheap", "Currency", 0.0001, true, true), List::Cheap));
        assert!(!is(&item("Cheap", "unique", 0.0001, true, true), List::Cheap));
        assert!(is(&item("Mine", "Currency", 1.0, true, true), List::Mine) && !is(&item("Mine", "unique", 1.0, true, true), List::Mine));
    }

    #[test]
    fn reads_colours() {
        let v = verdict(true, &[("a", "1 2 3"), ("b", "1 2 3 0"), ("c", "x")]);
        assert_eq!(colour(&v, "a", [0; 4]), Color32::from_rgb(1, 2, 3));
        assert_eq!(colour(&v, "b", [0; 4]), Color32::TRANSPARENT);
        assert_eq!(colour(&v, "c", [9, 9, 9, 255]), Color32::from_rgb(9, 9, 9));
    }
}
