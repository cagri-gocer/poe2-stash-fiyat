//! Fiyat bak: tek eşyanın değeri, benzer ilanlar ve düzenlenebilir arama.

use super::kit::*;
use super::{ago, images, Live, Ui};
use crate::actions;
use crate::check::{Check, Listing, Options, Row};
use crate::filter::{Level, Verdict};
use crate::item::{Mod, Rarity};
use crate::price::Price;
use egui::epaint::{Mesh, RectShape, Vertex, WHITE_UV};
use egui::*;

#[derive(Default)]
pub struct Page {
    paste: String,
    draft: Option<Draft>,
    /// The filter was changed here and the game has not read it again yet.
    reload: bool,
    /// A check was asked for and its result is not there yet.
    pub waiting: bool,
}

/// The search as it is being edited; starts anew when the program's own changes.
struct Draft {
    id: u64,
    from: (Vec<Row>, Options),
    rows: Vec<Row>,
    options: Options,
}

const CORRUPT: [(&str, &str); 3] = [("", "Fark etmez"), ("hayir", "Hayır"), ("evet", "Evet")];
const SALE: [(&str, &str); 4] = [("securable", "Anında satın al"), ("available", "Anında ya da yüz yüze"), ("online", "Yüz yüze (çevrimiçi)"), ("any", "Hepsi")];

/// The price to go by: listings when there are enough of them, else the market.
fn best(c: &Check) -> Option<Price> {
    match (c.estimate, c.market) {
        (Some(e), m) if m.is_none() || e.samples >= 5 => Some(e),
        (e, m) => m.or(e),
    }
}

/// What was found, in one paragraph.
fn found(c: &Check, d: &Live) -> String {
    let mut known = c.listings.iter().filter_map(|l| l.divine);
    let (first, last) = (known.next(), c.listings.iter().rev().find_map(|l| l.divine));
    let mut out = vec![];
    if let Some(m) = c.market {
        out.push(format!("Piyasa (poe.ninja): {}", price(Some(m.divine), d)));
    }
    if first.is_some() {
        let total = if c.total >= 10000 { "10.000+".into() } else { whole(c.total as f64) };
        out.push(format!("{total} ilan, gösterilenler {} – {}", price(first, d), price(last, d)));
    } else if c.market.is_none() {
        out.push("Benzer ilan bulunamadı. Aşağıdan bazı satırları kapatıp yeniden ara.".into());
    }
    if c.loosened {
        out.push("Birebir benzeri az olduğu için daha gevşek arandı.".into());
    }
    out.join(" · ")
}

pub fn show(u: &mut Ui, ui: &mut egui::Ui) {
    let d = u.d.clone();
    if let Some(c) = &d.check {
        u.check.waiting = false;
        let from = (c.rows.clone(), c.options.clone());
        if u.check.draft.as_ref().is_none_or(|x| x.id != c.id || x.from != from) {
            if u.check.draft.as_ref().is_none_or(|x| x.id != c.id) {
                u.check.reload = false;
            }
            u.check.draft = Some(Draft { id: c.id, rows: c.rows.clone(), options: c.options.clone(), from });
        }
        section(ui, |ui| {
            columns(ui, &[1.0, 2.0], 560.0, |ui, i| match i {
                0 => item(u, ui, c),
                _ => result(u, ui, c, &d),
            });
        });
        if !c.listings.is_empty() {
            listings(u, ui, &c.listings);
        }
    }
    intro(u, ui, &d);
}

// ---- another item ----

fn intro(u: &mut Ui, ui: &mut egui::Ui, d: &Live) {
    let mut paste = None;
    // Pasting works anywhere on the page, not just in the box.
    if !ui.ctx().wants_keyboard_input() && !u.find.open {
        paste = pasted(ui);
    }
    let mut again = None;
    section(ui, |ui| {
        ui.spacing_mut().item_spacing.y = 10.0;
        h2(ui, if d.check.is_some() { "Başka bir eşya" } else { "Eşyanın fiyatına bak" });
        let key = if d.prefs.tus_fiyat.is_empty() { "(tuş atanmadı)" } else { &d.prefs.tus_fiyat };
        let tail = " tuşuna bas: fiyat eşyanın yanında, ayrıntılar burada çıkar. Tuşu Ayarlar'dan değiştirebilirsin.";
        mixed(ui, &[("Oyunda imleci eşyanın üzerine getirip ", BODY, INK2), (key, BODY, MOLTEN), (tail, BODY, INK2)]);
        let hint = RichText::new("Oyunda eşyanın üzerindeyken Ctrl+C yap, buraya yapıştır").color(INK2);
        let w = ui.available_width() - 20.0;
        let r = ui.add(TextEdit::multiline(&mut u.check.paste).hint_text(hint).font(body(13.5)).margin(Margin::symmetric(10, 7)).desired_rows(3).desired_width(w));
        name(ui, &r, "Eşya metni");
        if r.changed() {
            paste = pasted(ui).map(|_| u.check.paste.clone());
        }
        if !u.check.paste.trim().is_empty() && paste.is_none() && btn(ui, "Fiyatına bak").clicked() {
            paste = Some(u.check.paste.clone());
        }
        if u.check.waiting {
            text(ui, d.activity.clone().unwrap_or("Eşyaya bakılıyor…".into()), BODY, MOLTEN);
        } else if !d.ready {
            muted(ui, d.activity.clone().unwrap_or("Piyasa verisi yükleniyor…".into()));
        }
        if !d.recent.is_empty() {
            ui.add_space(4.0);
            text(ui, "Son baktıkların", 13.0, INK2);
            again = recent(ui, d);
        }
    });
    if let Some(t) = paste {
        u.check.paste.clear();
        let r = actions::check_text(&u.app, &t);
        u.check.waiting = u.run(r);
    }
    if let Some(id) = again {
        u.check.waiting = u.app.check_recent(id);
        u.refresh();
    }
}

fn pasted(ui: &egui::Ui) -> Option<String> {
    ui.input(|i| i.events.iter().find_map(|e| if let Event::Paste(t) = e { Some(t.clone()) } else { None }))
}

/// Places of equal boxes that fill the width, at least `least` wide.
pub fn grid(ui: &mut egui::Ui, n: usize, least: f32, height: impl Fn(f32) -> f32, gap: f32) -> Vec<Rect> {
    let full = ui.available_width();
    let per = (((full + gap) / (least + gap)) as usize).max(1);
    let w = (full - gap * (per - 1) as f32) / per as f32;
    let (h, rows) = (height(w), n.div_ceil(per));
    let (r, _) = ui.allocate_exact_size(vec2(full, (rows as f32 * (h + gap) - gap).max(0.0)), Sense::hover());
    (0..n).map(|i| Rect::from_min_size(r.min + vec2((i % per) as f32 * (w + gap), (i / per) as f32 * (h + gap)), vec2(w, h))).collect()
}

/// The items looked at last; gives the one pressed.
fn recent(ui: &mut egui::Ui, d: &Live) -> Option<u64> {
    let list = &d.recent[..d.recent.len().min(12)];
    let mut hit = None;
    for (x, r) in list.iter().zip(grid(ui, list.len(), 190.0, |_| 50.0, 6.0)) {
        let resp = ui.interact(r, ui.id().with(("son", x.id)), Sense::click());
        name(ui, &resp, &format!("son {}", x.name));
        if ui.is_rect_visible(r) {
            let c = rarity(x.rarity);
            ui.painter().rect(r, 3.0, TILE, Stroke::new(1.0_f32, if resp.hovered() { VERDIGRIS } else { LINE }), StrokeKind::Inside);
            let pic = Rect::from_center_size(pos2(r.left() + 26.0, r.center().y), Vec2::splat(34.0));
            if !images::paint(ui, &x.icon, pic) {
                ui.painter().circle_filled(pic.center(), 4.5, c);
            }
            let area = Rect::from_min_max(pos2(r.left() + 52.0, r.top()), r.max - vec2(9.0, 0.0));
            cut(ui, area.left_top() + vec2(0.0, 8.0), area.width(), &x.name, BODY, c);
            let line = format!("{} · {}", price(x.divine, d), since(ago(x.at)));
            cut(ui, area.left_top() + vec2(0.0, 26.0), area.width(), &line, SMALL, INK2);
            focus_ring(ui, &resp, r, 3.0);
        }
        if hand(resp).on_hover_text("Yeniden bak").clicked() {
            hit = Some(x.id);
        }
    }
    hit
}

/// Things that stay side by side inside a `row`; they move to the next line together.
pub fn together(ui: &mut egui::Ui, id: impl std::hash::Hash, add: impl FnOnce(&mut egui::Ui)) {
    let id = ui.make_persistent_id(id);
    let need = ui.data(|d| d.get_temp::<f32>(id));
    if need.is_some_and(|w| ui.available_size_before_wrap().x < w) {
        ui.end_row();
    }
    let r = ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 7.0;
        add(ui);
    });
    let w = r.response.rect.width();
    if need.is_none_or(|n| (n - w).abs() > 0.5) {
        ui.data_mut(|d| d.insert_temp(id, w));
        ui.ctx().request_repaint();
    }
}

/// One line of text, shortened with dots when it does not fit.
pub fn cut(ui: &egui::Ui, at: Pos2, width: f32, s: &str, size: f32, c: Color32) {
    let mut job = egui::text::LayoutJob::simple_singleline(s.into(), body(size), c);
    job.wrap = egui::text::TextWrapping::truncate_at_width(width.max(10.0));
    let g = ui.painter().layout_job(job);
    ui.painter().galley(at, g, c);
}

// ---- the item ----

/// The dark box of an item as in the game: picture, name, base, a dim line and what `rest` adds.
pub fn item_card(ui: &mut egui::Ui, icon: &str, title: &str, base: &str, r: Rarity, line: &str, rest: impl FnOnce(&mut egui::Ui)) {
    Frame::new().fill(DEEP).stroke(Stroke::new(1.0_f32, AXIS)).inner_margin(Margin::same(14)).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.spacing_mut().item_spacing.y = 4.0;
        ui.vertical_centered(|ui| {
            if let Some(s) = images::size(ui.ctx(), icon).filter(|_| !icon.is_empty()) {
                let k = (96.0 / s.y).min(ui.available_width() / s.x).min(1.0);
                let (at, _) = ui.allocate_exact_size(s * k, Sense::hover());
                images::paint(ui, icon, at);
                ui.add_space(2.0);
            }
            ui.label(RichText::new(title).font(display(21.0)).color(rarity(r)));
            if base != title {
                text(ui, base, BODY, rarity(r));
            }
            if !line.is_empty() {
                muted(ui, line);
            }
            rest(ui);
        });
    });
}

/// A rule that fades out at both ends.
pub fn shine(ui: &mut egui::Ui) {
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 17.0), Sense::hover());
    let y = r.center().y;
    let mut m = Mesh::default();
    for (i, (x, c)) in [(r.left(), Color32::TRANSPARENT), (r.center().x, VERDIGRIS), (r.right(), Color32::TRANSPARENT)].into_iter().enumerate() {
        for y in [y - 0.5, y + 0.5] {
            m.vertices.push(Vertex { pos: pos2(x, y), uv: WHITE_UV, color: c });
        }
        if i > 0 {
            let n = i as u32 * 2;
            m.add_triangle(n - 2, n - 1, n);
            m.add_triangle(n - 1, n + 1, n);
        }
    }
    ui.painter().add(m);
}

/// Modifiers under a rule.
pub fn mods(ui: &mut egui::Ui, list: &[Mod]) {
    if !list.is_empty() {
        shine(ui);
        list.iter().for_each(|m| mod_line(ui, m));
    }
}

/// How the filter writes a thing on the ground.
pub fn drop_label(ui: &mut egui::Ui, s: &str, v: &Verdict) -> Response {
    let colour = |key: &str, plain: [u8; 4]| {
        let n: Vec<u8> = v.style.get(key).map_or(vec![], |t| t.split_whitespace().filter_map(|x| x.parse().ok()).collect());
        let [r, g, b, a] = if n.len() >= 3 { [n[0], n[1], n[2], n.get(3).copied().unwrap_or(255)] } else { plain };
        fade(Color32::from_rgba_unmultiplied(r, g, b, a), if v.shown { 1.0 } else { 0.45 })
    };
    let size = v.style.get("SetFontSize").and_then(|t| t.parse().ok()).unwrap_or(32.0f32);
    let ink = colour("SetTextColor", [200, 184, 148, 255]);
    let mut job = egui::text::LayoutJob::default();
    let look = egui::text::TextFormat { strikethrough: if v.shown { Stroke::NONE } else { Stroke::new(1.0_f32, ink) }, ..egui::text::TextFormat::simple(body((size * 0.42).clamp(11.0, 20.0)), ink) };
    job.append(s, 0.0, look);
    job.wrap = egui::text::TextWrapping::truncate_at_width((ui.available_width() - 20.0).clamp(40.0, 240.0));
    let g = ui.painter().layout_job(job);
    let (r, resp) = ui.allocate_exact_size(g.size() + vec2(20.0, 6.0), Sense::hover());
    ui.painter().rect(r, 0.0, colour("SetBackgroundColor", [0, 0, 0, 200]), Stroke::new(1.0_f32, colour("SetBorderColor", [0, 0, 0, 0])), StrokeKind::Inside);
    ui.painter().galley(r.center() - g.size() / 2.0, g, ink);
    resp
}

fn boxed(ui: &mut egui::Ui, fill: u32, line: u32, add: impl FnOnce(&mut egui::Ui)) {
    let c = |c: u32| Color32::from_rgb((c >> 16) as u8, (c >> 8) as u8, c as u8);
    ui.add_space(6.0);
    Frame::new().fill(c(fill)).stroke(Stroke::new(1.0_f32, c(line))).inner_margin(Margin::symmetric(10, 7)).show(ui, |ui| {
        ui.set_width(ui.available_width());
        add(ui);
    });
}

/// Things side by side in the middle, wrapping line by line. `widths` are guessed by the caller's texts.
fn centred(ui: &mut egui::Ui, labels: &[&str], size: f32, pad: f32, gap: f32, mut add: impl FnMut(&mut egui::Ui, usize)) {
    let w: Vec<f32> = labels.iter().map(|l| ui.painter().layout_no_wrap(l.to_string(), body(size), INK).size().x + pad).collect();
    let full = ui.available_width();
    let mut i = 0;
    while i < w.len() {
        let (first, mut sum) = (i, w[i]);
        i += 1;
        while i < w.len() && sum + gap + w[i] <= full {
            sum += gap + w[i];
            i += 1;
        }
        ui.allocate_ui_with_layout(vec2(full, 22.0), Layout::left_to_right(Align::Center), |ui| {
            ui.spacing_mut().item_spacing.x = gap;
            ui.add_space(((full - sum) / 2.0).max(0.0) - gap.min((full - sum) / 2.0).max(0.0));
            (first..i).for_each(|n| add(ui, n));
        });
    }
}

fn item(u: &mut Ui, ui: &mut egui::Ui, c: &Check) {
    let i = &c.item;
    let title = if i.name.is_empty() { &i.base } else { &i.name };
    let mut line = vec![];
    if i.item_level > 0 {
        line.push(format!("eşya seviyesi {}", i.item_level));
    }
    if i.corrupted {
        line.push("corrupted".into());
    }
    if i.stack > 1 {
        line.push(format!("{} adet", whole(i.stack as f64)));
    }
    item_card(ui, &i.icon, title, &i.base, i.rarity, &line.join(" · "), |ui| {
        if !i.props.is_empty() {
            ui.add_space(4.0);
            for (k, v) in &i.props {
                mixed(ui, &[(&format!("{k}: "), SMALL, INK2), (v, SMALL, INK)]);
            }
        }
        let dps: Vec<String> = c.rows.iter().filter(|r| r.text.ends_with("DPS")).map(|r| format!("{}: {}", r.text, opt(r.value))).collect();
        if !dps.is_empty() {
            muted(ui, dps.join(" · ")).on_hover_text("Trade sitesi gibi %20 kaliteye göre");
        }
        mods(ui, &i.mods);
        if !c.warnings.is_empty() {
            boxed(ui, 0x2b1210, 0x6b2f29, |ui| {
                let red = Color32::from_rgb(0xff, 0xb4, 0xaa);
                text(ui, "İstemediğin mod var", BODY, red);
                c.warnings.iter().for_each(|w| {
                    text(ui, w, 13.5, red);
                });
            });
        } else if c.watched {
            boxed(ui, 0x0e2016, 0x2c5a3d, |ui| {
                text(ui, "Temiz: istemediğin mod yok", 13.5, GOOD);
            });
        } else if i.base.starts_with("Waystone") || i.base.contains("Tablet") || i.base.ends_with("Relic") {
            ui.add_space(6.0);
            muted(ui, "Regex sayfasında istemediğin modları işaretlersen burada ve oyunda uyarırım.");
        }
        if let Some(f) = &c.filter {
            ui.add_space(8.0);
            muted(ui, if f.sonuc.shown { "Filtren yerde böyle gösteriyor" } else { "Filtren bunu yerde göstermiyor" });
            drop_label(ui, title, &f.sonuc);
            if i.rarity == Rarity::Currency && !f.online {
                let all = [(Level::Vurgula, "Vurgula"), (Level::Goster, "Göster"), (Level::Gizle, "Gizle")];
                let mut set = None;
                ui.add_space(4.0);
                centred(ui, &all.map(|a| a.1), SMALL, 18.0, 6.0, |ui, n| {
                    let on = f.sonuc.own == Some(all[n].0);
                    if mark(ui, all[n].1, on, all[n].0 != Level::Gizle).clicked() {
                        set = Some((!on).then_some(all[n].0));
                    }
                });
                if let Some(level) = set {
                    let r = actions::filter_level(&u.app, &f.dosya, std::slice::from_ref(&i.base), level);
                    if u.run(r) {
                        u.check.reload = true;
                        u.ask_audit(u.filter.file.clone());
                    }
                }
            }
            if u.check.reload && u.d.game && link(ui, "Oyunda yenile").on_hover_text("Oyun filtreyi yeniden okur").clicked() {
                u.chat("/reloaditemfilter");
                u.check.reload = false;
            }
        }
        ui.add_space(8.0);
        let page = i.wiki();
        let wiki = page.replace("https://poe2db.tw/us/", "https://www.poe2wiki.net/wiki/");
        let mut links = vec![("poe2db", page), ("Wiki", wiki)];
        if let Some(l) = &c.link {
            links.insert(0, ("Trade sitesinde aç", l.clone()));
        }
        let labels: Vec<&str> = links.iter().map(|l| l.0).collect();
        centred(ui, &labels, SMALL, 0.0, 14.0, |ui, n| {
            if link(ui, links[n].0).clicked() {
                let r = actions::open_site(&links[n].1);
                u.run(r);
            }
        });
    });
}

// ---- price and search ----

fn result(u: &mut Ui, ui: &mut egui::Ui, c: &Check, d: &Live) {
    ui.spacing_mut().item_spacing.y = 8.0;
    // The large digits reach above their box.
    ui.add_space(6.0);
    let best = best(c);
    let tile = |k: f64| best.map_or(if c.busy { "…" } else { "–" }.into(), |b| num(b.divine * c.item.stack as f64 * k));
    tiles(ui, true, &[(tile(1.0), "Divine"), (tile(d.exalted), "Exalted"), (tile(d.chaos), "Chaos")]);
    if c.busy {
        muted(ui, d.activity.clone().unwrap_or("Benzer ilanlar aranıyor…".into()));
    } else if let Some(e) = &c.error {
        text(ui, e, SMALL, BAD);
    } else {
        muted(ui, found(c, d));
    }
    let known: Vec<&Listing> = c.listings.iter().filter(|l| l.divine.is_some_and(|v| v > 0.0)).collect();
    if known.len() > 2 {
        strip(ui, &known, best.map(|b| b.divine), d);
    }
    let Some(x) = &mut u.check.draft else { return };
    let mut search = false;
    if !x.rows.is_empty() {
        let t = Table::new(ui, &[(W::Part(1.0), false), (W::Pt(66.0), true), (W::Pt(66.0), true)]);
        ui.scope(|ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            t.head(ui, &["Aranacak özellikler", "En az", "En çok"]);
            for (n, r) in x.rows.iter_mut().enumerate() {
                t.tall(ui, |ui, i| match i {
                    0 => search_row(ui, r),
                    _ if r.value.is_none() => {}
                    _ => {
                        let v = if i == 1 { &mut r.min } else { &mut r.max };
                        let f = number(ui, ("sinir", c.id, n, i), v, 66.0);
                        if f.changed() {
                            r.on = true;
                        }
                        search |= f.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
                    }
                });
            }
        });
        ui.add_space(2.0);
    }
    row(ui, |ui| {
        let o = &mut x.options;
        let choice = |ui: &mut egui::Ui, label: &str, list: &[(&str, &str)], v: &mut String| {
            together(ui, label, |ui| {
                say(ui, label);
                let list: Vec<(String, &str)> = list.iter().map(|(v, t)| (v.to_string(), *t)).collect();
                combo(ui, (label, c.id), &list, v);
            });
        };
        choice(ui, "Satış", &SALE, &mut o.durum);
        choice(ui, "Corrupted", &CORRUPT, &mut o.corrupted);
        if c.item.rarity != Rarity::Unique {
            check(ui, &mut o.taban, &format!("Yalnızca {}", c.item.base)).on_hover_text("Kapatırsan aynı türdeki bütün tabanlarda arar");
        }
        let chosen = x.rows.iter().filter(|r| r.on && !r.id.starts_with("alan:")).count();
        if chosen > 1 {
            together(ui, "en az", |ui| {
                say(ui, "En az");
                let mut v = Some(o.en_az.unwrap_or(chosen) as f64);
                if number(ui, ("en az", c.id), &mut v, 46.0).on_hover_text("Seçili modların kaçı ilanda bulunmalı").changed() {
                    o.en_az = v.filter(|v| *v >= 1.0).map(|v| v as usize);
                }
                say(ui, "mod tutsun");
            });
        }
        together(ui, "ara", |ui| {
            search |= ui.add_enabled_ui(!c.busy, |ui| main_btn(ui, "Yeniden ara")).inner.clicked();
        });
    });
    if search && !c.busy {
        let (rows, options) = (x.rows.clone(), x.options.clone());
        u.app.check_again(rows, options);
        u.run(Ok(()));
    }
}

/// A line of the search: its switch, tier and text.
fn search_row(ui: &mut egui::Ui, r: &mut Row) {
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 8.0;
        ui.style_mut().wrap_mode = Some(TextWrapMode::Wrap);
        check(ui, &mut r.on, "");
        let ink = if r.on { INK } else { INK2 };
        let tier = r.tier.as_ref().map_or(String::new(), |t| format!("{t}  "));
        let n = r.tier.as_deref().and_then(|t| t.get(1..)).and_then(|t| t.parse().ok()).unwrap_or(9u32);
        let kind = if matches!(r.kind.as_str(), "explicit" | "ozellik") { String::new() } else { format!("  {}", r.kind) };
        let grade = match n {
            1 => MOLTEN,
            2 | 3 => GOOD,
            _ => INK2,
        };
        let label = mixed(ui, &[(&tier, SMALL, grade), (&r.text, BODY, ink), (&kind, SMALL, INK2)]).interact(Sense::click());
        name(ui, &label, &r.text);
        if hand(label).clicked() {
            r.on = !r.on;
        }
    });
}

/// Which place in the row of dots each one takes, and how many are already there.
fn stacked(xs: &[f32]) -> Vec<(i32, usize)> {
    let mut seen = std::collections::HashMap::new();
    xs.iter()
        .map(|x| {
            let slot = (x / 11.0).round() as i32;
            let n = seen.entry(slot).or_insert(0usize);
            *n += 1;
            (slot, *n - 1)
        })
        .collect()
}

/// Listings along a logarithmic price axis, the estimate marked.
fn strip(ui: &mut egui::Ui, list: &[&Listing], est: Option<f64>, d: &Live) {
    let v: Vec<f64> = list.iter().filter_map(|l| l.divine).collect();
    let est = est.filter(|e| *e > 0.0);
    let cheapest = v.iter().copied().fold(f64::INFINITY, f64::min);
    let (lo, hi) = (cheapest.min(est.unwrap_or(f64::INFINITY)), v.iter().copied().fold(est.unwrap_or(0.0), f64::max));
    let (w, edge) = (ui.available_width(), 14.0);
    let span = if hi > lo { (hi / lo).ln() } else { 1.0 };
    let x = |p: f64| edge + ((p / lo).ln() / span) as f32 * (w - 2.0 * edge);
    let dots = stacked(&v.iter().map(|p| x(*p)).collect::<Vec<_>>());
    let most = dots.iter().map(|q| q.1).max().unwrap_or(0) as f32;
    let (r, _) = ui.allocate_exact_size(vec2(w, 54.0 + most * 10.0), Sense::hover());
    let y = r.bottom() - 32.0;
    ui.painter().hline(r.left() + edge..=r.right() - edge, y, Stroke::new(1.0_f32, AXIS));
    for (n, (l, (slot, up))) in list.iter().zip(dots).enumerate() {
        let at = pos2(r.left() + slot as f32 * 11.0, y - 8.0 - up as f32 * 10.0);
        let resp = ui.interact(Rect::from_center_size(at, Vec2::splat(10.0)), ui.id().with(("ilan", n)), Sense::hover());
        let size = if resp.hovered() { 5.5 } else { 4.5 };
        ui.painter().circle(at, size, if l.instant { VERDIGRIS } else { PANEL }, Stroke::new(1.5_f32, if resp.hovered() { INK } else { VERDIGRIS }));
        let how = if l.instant { "anında satın alınır" } else { "yüz yüze" };
        tip(resp, &[price(l.divine, d), format!("{} {}", num(l.amount), l.currency), format!("{how}, {}", old(l.age))]);
    }
    let put = |x: f32, a: Align2, s: String, c: Color32| ui.painter().text(pos2(r.left() + x, y + 14.0), a, s, body(12.0), c);
    if let Some(e) = est {
        let x = x(e);
        let c = pos2(r.left() + x, y);
        ui.painter().add(Shape::convex_polygon(vec![c + vec2(0.0, 2.0), c + vec2(6.0, 11.0), c + vec2(-6.0, 11.0)], MOLTEN, Stroke::NONE));
        put(x.clamp(60.0, (w - 60.0).max(60.0)), Align2::CENTER_TOP, format!("tahmin {}", price(est, d)), MOLTEN);
    }
    if est.is_none_or(|e| x(e) > 150.0) {
        put(edge, Align2::LEFT_TOP, format!("en ucuz {}", price(Some(lo), d)), INK2);
    }
    if est.is_none_or(|e| x(e) < w - 130.0) {
        put(w - edge, Align2::RIGHT_TOP, price(Some(hi), d), INK2);
    }
    let all: Vec<f64> = list.iter().filter_map(|l| l.divine).collect();
    let quick = quick_sale(&all, est);
    let wait = est.filter(|e| *e > quick * 1.05).map_or(".".into(), |_| format!(", beklersen {}.", price(est, d)));
    let bait = if quick > cheapest { " Daha ucuz ilan gerçek olmayabilir." } else { "" };
    muted(ui, format!("Çabuk satmak için {} ya da biraz altı{wait}{bait}", price(Some(quick), d)));
}

/// The lowest price that is not far below what such items go for; lone ones there are often bait.
fn quick_sale(prices: &[f64], est: Option<f64>) -> f64 {
    let low = |over: f64| prices.iter().copied().filter(|p| *p >= over).fold(f64::INFINITY, f64::min);
    let real = low(est.unwrap_or(0.0) * 0.5);
    if real.is_finite() { real } else { low(0.0) }
}

/// "5 dk önce"
fn old(age: Option<u64>) -> String {
    match age {
        None => "yaşı bilinmiyor".into(),
        Some(s) if s < 60 => "şimdi".into(),
        Some(s) => format!("{} önce", since(s)),
    }
}

// ---- listings ----

fn listings(u: &mut Ui, ui: &mut egui::Ui, all: &[Listing]) {
    let wide = ui.available_width() > 640.0;
    list(ui, |ui| {
        pad(ui, |ui| h2(ui, "Benzer ilanlar"));
        let t = if wide {
            Table::new(ui, &[(W::Pt(96.0), false), (W::Pt(58.0), true), (W::Part(1.0), false), (W::Pt(52.0), true), (W::Pt(64.0), true), (W::Pt(130.0), false)])
        } else {
            Table::new(ui, &[(W::Pt(88.0), false), (W::Part(1.0), false), (W::Pt(108.0), false)])
        };
        t.head(ui, if wide { &["Fiyat", "Divine", "Özellikler", "Seviye", "İlan yaşı", "Satıcı"] } else { &["Fiyat", "Özellikler", "Satıcı"] });
        for l in all {
            need_letters(ui.ctx(), &l.seller);
            t.tall(ui, |ui, i| match if wide { i } else { [0, 2, 5][i] } {
                0 => {
                    say(ui, format!("{} {}", num(l.amount), l.currency));
                    if !wide {
                        muted(ui, format!("{} div", opt(l.divine)));
                    }
                }
                1 => {
                    say(ui, opt(l.divine));
                }
                2 => traits(ui, l, wide),
                3 => {
                    say(ui, if l.ilvl > 0 { l.ilvl.to_string() } else { "–".into() });
                }
                4 => {
                    say(ui, l.age.map_or("–".into(), since));
                }
                _ => {
                    match (l.instant, l.online) {
                        (true, _) => badge(ui, "anında", true),
                        (_, true) => text(ui, "çevrimiçi", SMALL, INK),
                        _ => muted(ui, "çevrimdışı"),
                    };
                    muted(ui, &l.seller);
                    if !wide {
                        muted(ui, old(l.age));
                    }
                    if !l.instant && !l.whisper.is_empty() && link(ui, "Mesaj at").on_hover_text(&l.whisper).clicked() {
                        u.chat(&l.whisper);
                    }
                }
            });
        }
    });
}

/// Damage or defence of a listed item and its modifiers.
fn traits(ui: &mut egui::Ui, l: &Listing, wide: bool) {
    let main = ["Damage", "Armour", "Evasion", "Energy Shield", "per Second"];
    let mut line: Vec<String> = l.props.iter().filter(|(k, _)| main.iter().any(|m| k.contains(m))).map(|(k, v)| format!("{k} {v}")).collect();
    if !wide && l.ilvl > 0 {
        line.push(format!("seviye {}", l.ilvl));
    }
    if l.corrupted {
        line.push("corrupted".into());
    }
    if !line.is_empty() {
        muted(ui, line.join(" · "));
    }
    for (t, tier) in &l.mods {
        mod_line(ui, &Mod { kind: String::new(), text: t.clone(), stat_id: None, tier: tier.clone(), roll: None });
    }
}

/// Golden light around a box.
pub fn box_glow(p: &Painter, r: Rect) {
    p.add(RectShape::filled(r.expand(4.0), 4.0, fade(AMBER, 0.45)).with_blur_width(12.0));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bait_is_no_advice() {
        assert_eq!(quick_sale(&[0.01, 0.033, 0.036], Some(0.034)), 0.033);
        assert_eq!(quick_sale(&[0.02, 0.033], Some(0.034)), 0.02);
        assert_eq!((quick_sale(&[0.5], None), quick_sale(&[0.1], Some(1.0))), (0.5, 0.1));
    }

    #[test]
    fn dots_pile_up() {
        assert_eq!(stacked(&[0.0, 3.0, 12.0, 14.0, 40.0]), [(0, 0), (0, 1), (1, 0), (1, 1), (4, 0)]);
    }

    #[test]
    fn listings_beat_the_market_only_when_many() {
        let item = crate::item::parse_clipboard("Item Class: Stackable Currency\nRarity: Currency\nDivine Orb\n--------\nStack Size: 1/10").unwrap();
        let mut c = Check::scene(item, &serde_json::json!({ "piyasa": 1.0 }));
        let e = |samples| Some(Price { divine: 2.0, samples });
        assert_eq!(best(&c).map(|p| p.divine), Some(1.0));
        c.estimate = e(3);
        assert_eq!(best(&c).map(|p| p.divine), Some(1.0));
        c.estimate = e(5);
        assert_eq!(best(&c).map(|p| p.divine), Some(2.0));
        (c.estimate, c.market) = (e(1), None);
        assert_eq!(best(&c).map(|p| p.divine), Some(2.0));
    }
}
