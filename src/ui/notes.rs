//! Notlar: pano gibi dizilen kartlar, açılan notun yazısı ve görünüşü, oyunun üstüne iğneleme,
//! kopya kâğıdı resimleri.

use super::kit::*;
use super::pins::{self, Note, Pin};
use super::{hud, images, Ui};
use crate::actions;
use crate::lang::t;
use egui::epaint::PathShape;
use egui::*;

#[derive(Default)]
pub struct Page {
    /// The note being read or written, as it is in the fields.
    open: Option<Note>,
    /// Typed, but not on the disk yet: when it was typed.
    typed: Option<f64>,
    /// How the last writing went.
    saved: Option<bool>,
    /// Asked once more before a note is deleted.
    sure: bool,
    /// Folder whose notes are shown; `None` for all.
    folder: Option<String>,
    /// An area name being typed.
    place: String,
    pictures: Vec<String>,
    /// Number of the frame the page was last drawn in.
    drawn: u64,
}

/// Seconds of silence before a note is written.
const PAUSE: f64 = 0.5;
const PICTURES: [&str; 6] = ["png", "jpg", "jpeg", "webp", "gif", "bmp"];

/// Saves a note that was typed but not written yet.
pub fn flush(u: &mut Ui) {
    if u.notes.typed.take().is_none() {
        return;
    }
    let Some(n) = u.notes.open.clone() else { return };
    u.notes.saved = Some(pins::change(|all| all.iter_mut().filter(|x| x.id == n.id).for_each(|x| *x = n.clone())));
}

/// A path to a picture that is there, as pasted or dropped: quotes around it are fine.
fn picture_path(s: &str) -> Option<String> {
    let s = s.trim().trim_matches('"').trim_start_matches("file:///");
    let kind = s.rsplit_once('.')?.1.to_lowercase();
    (!s.contains('\n') && PICTURES.contains(&kind.as_str()) && std::path::Path::new(s).is_file()).then(|| s.to_string())
}

fn add_picture(path: &str) -> u64 {
    let name = path.rsplit(['\\', '/']).next().unwrap_or(path);
    let name = name.rsplit_once('.').map_or(name, |n| n.0);
    pins::add(Note { ad: name.into(), resim: Some(path.into()), ..Default::default() })
}

pub fn show(u: &mut Ui, ui: &mut egui::Ui) {
    let ctx = ui.ctx().clone();
    let frame = ctx.cumulative_pass_nr();
    if frame > u.notes.drawn + 1 {
        // The page was opened just now.
        u.notes.pictures = actions::pictures(&u.app);
        (u.notes.saved, u.notes.sure) = (None, false);
    }
    u.notes.drawn = frame;

    // Pictures dropped onto the page, or a path pasted while nothing is being typed.
    let free = ctx.memory(|m| m.focused().is_none());
    let (dropped, pasted) = ctx.input(|i| {
        let pasted = i.events.iter().filter_map(|e| if let Event::Paste(s) = e { picture_path(s) } else { None }).collect::<Vec<_>>();
        (i.raw.dropped_files.iter().filter_map(|f| picture_path(&f.path.as_ref()?.to_string_lossy())).collect::<Vec<_>>(), pasted)
    });
    for p in dropped.into_iter().chain(pasted.into_iter().filter(|_| free)) {
        let id = add_picture(&p);
        open(u, id);
    }

    let all = pins::all();
    // What the game's panels changed shows here too, unless it is being typed.
    if u.notes.typed.is_none() {
        let id = u.notes.open.as_ref().map(|n| n.id);
        u.notes.open = all.iter().find(|n| Some(n.id) == id).cloned();
    }
    section(ui, |ui| board(u, ui, &all));
    if u.notes.open.is_some() {
        edged(ui, AMBER, |ui| paper(u, ui));
    }
    section(ui, |ui| pictures(u, ui));

    let now = ui.input(|i| i.time);
    if let Some(at) = u.notes.typed {
        if now - at >= PAUSE {
            flush(u);
            ctx.request_repaint();
        } else {
            ctx.request_repaint_after(std::time::Duration::from_secs_f64(PAUSE - (now - at) + 0.01));
        }
    }
}

fn open(u: &mut Ui, id: u64) {
    flush(u);
    u.notes.open = pins::get(id);
    (u.notes.sure, u.notes.saved) = (false, None);
}

// ---- the board ----

fn board(u: &mut Ui, ui: &mut egui::Ui, all: &[Note]) {
    between(ui, 420.0, |ui, side| {
        if side == 0 {
            h2(ui, t("Panon", "Your board"));
            return;
        }
        ui.spacing_mut().item_spacing.x = 8.0;
        if main_btn(ui, t("Yeni not", "New note")).clicked() {
            let id = pins::add(Note { klasor: u.notes.folder.clone().unwrap_or_default(), ..Default::default() });
            open(u, id);
        }
        if btn(ui, t("Resim seç", "Choose a picture")).on_hover_text(t("Resmi sayfaya sürükleyebilir ya da yolunu yapıştırabilirsin", "You can also drop a picture here or paste its path")).clicked() {
            u.aside(|_| {
                if let Some(p) = crate::window::pick_picture() {
                    add_picture(&p);
                }
                Ok(())
            });
        }
    });
    let mut folders: Vec<&str> = all.iter().map(|n| n.klasor.trim()).filter(|f| !f.is_empty()).collect();
    folders.sort();
    folders.dedup();
    if !folders.is_empty() {
        chips(ui, |ui| {
            if pill(ui, t("Hepsi", "All"), u.notes.folder.is_none()).clicked() {
                u.notes.folder = None;
            }
            for f in &folders {
                need_letters(ui.ctx(), f);
                if pill(ui, f, u.notes.folder.as_deref() == Some(f)).clicked() {
                    u.notes.folder = Some(f.to_string());
                }
            }
        });
    }
    let chosen = u.notes.folder.clone().filter(|f| folders.contains(&f.as_str()));
    let list: Vec<&Note> = all.iter().filter(|n| chosen.as_ref().is_none_or(|f| n.klasor.trim() == f)).collect();
    if list.is_empty() {
        return empty(ui, t("Panon boş. Craft planı, satılacaklar, boss notları… İlk notunu ekle.", "Your board is empty. Craft plans, things to sell, boss notes… Add the first one."));
    }
    let (gap, wide) = (12.0, ui.available_width());
    let per_row = (((wide + gap) / (196.0 + gap)) as usize).max(2);
    let w = ((wide - gap * (per_row - 1) as f32) / per_row as f32).floor();
    ui.spacing_mut().item_spacing.y = gap;
    let mut press = None;
    for row in list.chunks(per_row) {
        let (r, _) = ui.allocate_exact_size(vec2(wide, 138.0), Sense::hover());
        for (i, n) in row.iter().enumerate() {
            let at = Rect::from_min_size(pos2(r.left() + (w + gap) * i as f32, r.top() + 4.0), vec2(w, 132.0));
            if card(ui, n, at, u.notes.open.as_ref().is_some_and(|o| o.id == n.id)) {
                press = Some(n.id);
            }
        }
    }
    if let Some(id) = press {
        if u.notes.open.as_ref().is_some_and(|o| o.id == id) {
            flush(u);
            u.notes.open = None;
        } else {
            open(u, id);
        }
    }
}

/// A sheet on the board, held by a pin; a green pin is in the game.
fn card(ui: &mut egui::Ui, n: &Note, r: Rect, on: bool) -> bool {
    let resp = ui.interact(r, Id::new(("not karti", n.id)), Sense::click());
    name(ui, &resp, &format!("not {}", n.title()));
    let hot = resp.hovered() || resp.has_focus();
    let r = if hot { r.translate(vec2(0.0, -2.0)) } else { r };
    need_letters(ui.ctx(), &n.ad);
    need_letters(ui.ctx(), &n.metin);
    let p = ui.painter().with_clip_rect(ui.clip_rect());
    // Old paper in the light of the desk's candle, one corner folded over.
    let fold = 15.0;
    let sheet = vec![r.left_top(), pos2(r.right() - fold, r.top()), pos2(r.right(), r.top() + fold), r.right_bottom(), r.left_bottom()];
    p.add(epaint::RectShape::filled(r.translate(vec2(2.0, 5.0)), 2.0, fade(Color32::BLACK, 0.55)).with_blur_width(8.0));
    let paper = if hot || on { hex(0x3a2f20) } else { hex(0x2b2419) };
    p.add(PathShape::convex_polygon(sheet, paper, Stroke::new(if on { 1.6_f32 } else { 1.0 }, if on { MOLTEN } else { hex(0x55462d) })));
    let ear = vec![pos2(r.right() - fold, r.top()), pos2(r.right(), r.top() + fold), pos2(r.right() - fold, r.top() + fold)];
    p.add(PathShape::convex_polygon(ear, hex(0x5d4c30), Stroke::NONE));
    let inner = r.shrink2(vec2(12.0, 10.0));
    let mut job = text::LayoutJob::simple_singleline(n.title(), display(15.5), MOLTEN);
    job.wrap = text::TextWrapping::truncate_at_width(inner.width() - 12.0);
    let g = p.layout_job(job);
    let top = inner.top() + 9.0 + g.size().y + 3.0;
    p.galley(pos2(inner.left(), inner.top() + 9.0), g, MOLTEN);
    let rest = Rect::from_min_max(pos2(inner.left(), top), inner.max);
    if let Some(path) = &n.resim {
        images::paint(ui, &format!("file:{path}"), rest);
    } else {
        let mut plain = String::new();
        for b in pins::blocks(&n.metin) {
            let (mark, parts) = match b {
                pins::Block::Head(_, p) | pins::Block::Line(p) => ("", p),
                pins::Block::Item(_, None, p) => ("· ", p),
                pins::Block::Item(_, Some((_, on)), p) => (if on { "✓ " } else { "○ " }, p),
                _ => continue,
            };
            plain += mark;
            parts.iter().for_each(|p| match p {
                pins::Part::Text(s) | pins::Part::Bold(s) | pins::Part::Link(s, _) => plain += s,
            });
            plain.push('\n');
            if plain.len() > 400 {
                break;
            }
        }
        let mut job = text::LayoutJob::simple(plain.trim_end().into(), body(12.0), hex(0xcdbf9f), rest.width());
        job.wrap.max_rows = (rest.height() / 15.0) as usize;
        let g = p.layout_job(job);
        p.with_clip_rect(rest.intersect(ui.clip_rect())).galley(rest.min, g, INK2);
    }
    let live = hud::place(&Pin::of(n.clone())).on;
    let c = pos2(r.center().x, r.top() + 3.0);
    let col = if live { GOOD } else { hex(0xc9574b) };
    if live {
        halo(&p, c, 5.0, 16.0, fade(GOOD, 0.45));
    }
    p.circle_filled(c + vec2(1.5, 3.0), 5.5, fade(Color32::BLACK, 0.5));
    p.circle_filled(c, 5.5, col);
    p.circle_filled(c - vec2(1.6, 1.6), 1.7, fade(Color32::WHITE, 0.6));
    focus_ring(ui, &resp, r, 2.0);
    hand(resp).clicked()
}

// ---- the open note ----

fn paper(u: &mut Ui, ui: &mut egui::Ui) {
    let now = ui.input(|i| i.time);
    let Some(mut n) = u.notes.open.clone() else { return };
    let before = n.clone();
    let (mut close, mut delete, mut up) = (false, false, false);
    between(ui, 520.0, |ui, side| {
        if side == 0 {
            ui.spacing_mut().item_spacing.x = 8.0;
            need_letters(ui.ctx(), &n.ad);
            field(ui, &mut n.ad, t("Notun adı", "Name of the note"), 220.0);
            field(ui, &mut n.klasor, t("Klasör", "Folder"), 130.0);
            return;
        }
        ui.spacing_mut().item_spacing.x = 12.0;
        close = link(ui, t("Kapat", "Close")).clicked();
        if u.notes.sure {
            delete = link(ui, t("Evet, sil", "Yes, delete it")).clicked();
        } else if link(ui, t("Sil", "Delete")).clicked() {
            u.notes.sure = true;
        }
        up = link(ui, t("Öne al", "Move forward")).clicked();
        match (u.notes.typed, u.notes.saved) {
            (Some(_), _) => muted(ui, t("Kaydediliyor…", "Saving…")),
            (_, Some(true)) => muted(ui, t("Kaydedildi", "Saved")),
            (_, Some(false)) => text(ui, t("Kaydedilemedi", "Could not be saved"), SMALL, BAD),
            _ => return,
        };
    });
    in_game(u, ui, &mut n);
    ui.add_space(4.0);
    if let Some(path) = n.resim.clone() {
        ui.scope(|ui| {
            ui.set_max_width(ui.available_width().min(760.0));
            pins::picture(ui, &path);
        });
        muted(ui, path);
    } else {
        need_letters(ui.ctx(), &n.metin);
        let mut tick = None;
        columns(ui, &[1.0, 1.0], 700.0, |ui, i| {
            if i == 0 {
                let hint = t("# Başlık\n- madde\n- [ ] yapılacak\n**kalın**, https://… bağlantı\n![](C:\\resim.png)", "# Heading\n- item\n- [ ] to do\n**bold**, https://… link\n![](C:\\picture.png)");
                let edit = TextEdit::multiline(&mut n.metin).id(Id::new("not")).font(body(13.5)).hint_text(RichText::new(hint).color(INK2)).margin(Margin::symmetric(11, 8)).desired_rows(12).desired_width(ui.available_width() - 22.0);
                let r = ui.add(edit);
                name(ui, &r, "not alanı");
            } else {
                Frame::new().fill(hex(0x17130d)).stroke(Stroke::new(1.0_f32, hex(0x3d3322))).inner_margin(Margin::symmetric(14, 10)).show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.set_min_height(150.0);
                    if n.metin.trim().is_empty() {
                        muted(ui, t("Yazdıkların burada biçimlenir.", "What you write takes shape here."));
                    }
                    tick = pins::markdown(ui, &n.metin, 14.0);
                });
            }
        });
        if let Some(line) = tick {
            n.metin = pins::tick(&n.metin, line);
        }
    }
    if delete {
        (u.notes.open, u.notes.typed, u.notes.sure) = (None, None, false);
        pins::change(|all| all.retain(|x| x.id != n.id));
        return;
    }
    if n != before {
        u.notes.typed = Some(now);
        u.notes.open = Some(n.clone());
    }
    if up {
        flush(u);
        pins::change(|all| {
            if let Some(i) = all.iter().position(|x| x.id == n.id).filter(|i| *i > 0) {
                all.swap(i, i - 1);
            }
        });
    }
    if close {
        flush(u);
        u.notes.open = None;
    }
}

/// Whether, where and how the note shows over the game.
fn in_game(u: &mut Ui, ui: &mut egui::Ui, n: &mut Note) {
    let pin = Pin::of(n.clone());
    let mut at = hud::place(&pin);
    let old = at.clone();
    row(ui, |ui| {
        check(ui, &mut at.on, t("Oyunun üstünde göster", "Show over the game"));
        if at.on {
            hud::looks(ui, &mut at);
        }
    });
    if at != old {
        hud::change(&pin, |x| *x = at.clone());
    }
    if !at.on {
        return;
    }
    // Where: everywhere, in some acts, in maps, or in areas by name.
    chips(ui, |ui| {
        if pill(ui, t("Her yerde", "Everywhere"), n.yer.is_empty()).clicked() {
            n.yer.clear();
        }
        let acts = (1..=6).map(|a| (format!("perde {a}"), tf!("Perde {a}", "Act {a}")));
        let rest = [("harita", t("Haritalar", "Maps")), ("hideout", "Hideout"), ("town", t("Kasaba", "Town"))].map(|(k, l)| (k.to_string(), l.to_string()));
        for (k, label) in acts.chain(rest) {
            let on = n.yer.contains(&k);
            if pill(ui, &label, on).clicked() {
                if on { n.yer.retain(|x| *x != k) } else { n.yer.push(k) }
            }
        }
        let own: Vec<String> = n.yer.iter().filter(|k| !k.starts_with("perde ") && !["harita", "hideout", "town"].contains(&k.as_str())).cloned().collect();
        for k in own {
            if pill(ui, &format!("{k}  ×"), true).clicked() {
                n.yer.retain(|x| *x != k);
            }
        }
        let r = field(ui, &mut u.notes.place, t("Bölge adı + Enter", "Area name + Enter"), 150.0);
        if r.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) && !u.notes.place.trim().is_empty() {
            n.yer.push(std::mem::take(&mut u.notes.place).trim().into());
        }
    });
}

// ---- pictures from the folder ----

fn pictures(u: &mut Ui, ui: &mut egui::Ui) {
    between(ui, 300.0, |ui, side| {
        if side == 0 {
            h2(ui, t("Resim klasörü", "Picture folder"));
            return;
        }
        ui.spacing_mut().item_spacing.x = 8.0;
        if btn(ui, t("Yenile", "Refresh")).clicked() {
            u.notes.pictures = actions::pictures(&u.app);
            images::forget_files(ui.ctx());
        }
        if btn(ui, t("Klasörü aç", "Open the folder")).clicked() {
            let r = actions::open_pictures(&u.app);
            u.run(r);
        }
    });
    muted(ui, t(
        "Kopya kâğıtlarını (png, jpg, webp, gif) klasöre at. Birine tıkla: panona gelir, oradan oyunun üstüne iğnelersin.",
        "Put your cheat sheets (png, jpg, webp, gif) into the folder. Click one: it comes onto the board, and from there over the game.",
    ));
    if u.notes.pictures.is_empty() {
        return empty(ui, t("Klasörde henüz resim yok.", "No pictures in the folder yet."));
    }
    let dir = u.app.cfg.dir.join("resimler");
    let (gap, wide) = (8.0, ui.available_width());
    let per_row = (((wide + gap) / (150.0 + gap)) as usize).max(2);
    let w = ((wide - gap * (per_row - 1) as f32) / per_row as f32).floor();
    ui.spacing_mut().item_spacing.y = gap;
    let mut press = None;
    for line in u.notes.pictures.chunks(per_row) {
        let (r, _) = ui.allocate_exact_size(vec2(wide, (w * 0.66).round()), Sense::hover());
        for (i, file) in line.iter().enumerate() {
            let path = dir.join(file).to_string_lossy().into_owned();
            let place = Rect::from_min_size(pos2(r.left() + (w + gap) * i as f32, r.top()), vec2(w, r.height()));
            let resp = ui.interact(place, ui.id().with(("resim", file)), Sense::click());
            name(ui, &resp, &format!("resim {file}"));
            ui.painter().rect_filled(place, 0.0, TILE);
            if !images::paint(ui, &format!("file:{path}"), place) {
                let g = ui.painter().layout(file.clone(), body(SMALL), INK2, w - 20.0);
                ui.painter().galley(place.center() - g.size() / 2.0, g, INK2);
            }
            ui.painter().rect_stroke(place, 0.0, Stroke::new(1.0_f32, if resp.hovered() { VERDIGRIS } else { LINE }), StrokeKind::Inside);
            focus_ring(ui, &resp, place, 0.0);
            if tip(hand(resp), std::slice::from_ref(file)).clicked() {
                press = Some(path);
            }
        }
    }
    if let Some(p) = press {
        // The same picture is not put up twice.
        let there = pins::all().iter().find(|n| n.resim.as_deref() == Some(&p)).map(|n| n.id);
        let id = there.unwrap_or_else(|| add_picture(&p));
        open(u, id);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pasted_paths() {
        let f = std::env::temp_dir().join(format!("stash fiyat {}.PNG", std::process::id()));
        std::fs::write(&f, b"x").unwrap();
        let p = f.to_string_lossy().into_owned();
        assert_eq!(picture_path(&format!(" \"{p}\"\n")), Some(p.clone()));
        std::fs::remove_file(f).unwrap();
        assert!(picture_path(&p).is_none() && picture_path("merhaba").is_none() && picture_path("C:\\Windows\\win.ini").is_none());
    }
}
