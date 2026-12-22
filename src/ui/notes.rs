//! Notlar ve kopya kâğıdı resimleri.

use super::kit::*;
use super::{images, Ui};
use crate::actions;
use egui::*;
use std::collections::BTreeSet;

#[derive(Default)]
pub struct Page {
    /// Typed, but not on the disk yet: when it was typed.
    typed: Option<f64>,
    /// How the last writing went.
    saved: Option<bool>,
    pictures: Vec<String>,
    /// Pictures shown as wide as the page.
    big: BTreeSet<String>,
    /// Number of the frame the page was last drawn in.
    drawn: u64,
}

/// Seconds of silence before the note is written.
const PAUSE: f64 = 0.5;

/// Saves a note that was typed but not written yet.
pub fn flush(u: &mut Ui) {
    if u.notes.typed.take().is_some() {
        u.notes.saved = Some(u.save());
    }
}

pub fn show(u: &mut Ui, ui: &mut egui::Ui) {
    let ctx = ui.ctx().clone();
    let frame = ctx.cumulative_pass_nr();
    if frame > u.notes.drawn + 1 {
        // The page was opened just now.
        u.notes.pictures = actions::pictures(&u.app);
        u.notes.saved = None;
    }
    u.notes.drawn = frame;
    section(ui, |ui| note(u, ui));
    section(ui, |ui| pictures(u, ui));
}

fn note(u: &mut Ui, ui: &mut egui::Ui) {
    let now = ui.input(|i| i.time);
    between(ui, 200.0, |ui, side| {
        if side == 0 {
            h2(ui, "Notlar");
            return;
        }
        match (u.notes.typed, u.notes.saved) {
            (Some(_), _) => muted(ui, "Kaydediliyor…"),
            (_, Some(true)) => muted(ui, "Kaydedildi"),
            (_, Some(false)) => text(ui, "Kaydedilemedi", SMALL, BAD),
            _ => return,
        };
    });
    need_letters(ui.ctx(), &u.kept.note);
    let hint = RichText::new("Craft planı, satılacaklar, build notları…").color(INK2);
    let edit = TextEdit::multiline(&mut u.kept.note).id(Id::new("not")).font(body(13.5)).hint_text(hint).margin(Margin::symmetric(11, 7)).desired_rows(12).desired_width(ui.available_width() - 22.0);
    let r = ui.add(edit);
    name(ui, &r, "not alanı");
    if r.changed() {
        u.notes.typed = Some(now);
    }
    if let Some(t) = u.notes.typed {
        if r.lost_focus() || now - t >= PAUSE {
            flush(u);
            ui.ctx().request_repaint();
        } else {
            ui.ctx().request_repaint_after(std::time::Duration::from_secs_f64(PAUSE - (now - t) + 0.01));
        }
    }
}

fn pictures(u: &mut Ui, ui: &mut egui::Ui) {
    between(ui, 300.0, |ui, side| {
        if side == 0 {
            h2(ui, "Resimler");
            return;
        }
        ui.spacing_mut().item_spacing.x = 8.0;
        if btn(ui, "Yenile").clicked() {
            u.notes.pictures = actions::pictures(&u.app);
            images::forget_files(ui.ctx());
        }
        if btn(ui, "Klasörü aç").clicked() {
            let r = actions::open_pictures(&u.app);
            u.run(r);
        }
    });
    muted(ui, "Kopya kâğıtlarını (png, jpg, webp, gif) klasöre at, burada görünsün. Büyütmek için tıkla.");
    if u.notes.pictures.is_empty() {
        return empty(ui, "Klasörde henüz resim yok.");
    }
    let dir = u.app.cfg.dir.join("resimler");
    let (gap, wide) = (8.0, ui.available_width());
    let per_row = (((wide + gap) / (190.0 + gap)) as usize).max(1);
    let small = ((wide - gap * (per_row - 1) as f32) / per_row as f32).floor();
    ui.spacing_mut().item_spacing.y = gap;
    let page = &mut u.notes;
    let mut at = 0;
    while at < page.pictures.len() {
        // A large picture has a row of its own.
        let big = page.big.contains(&page.pictures[at]);
        let n = if big { 1 } else { page.pictures[at..].iter().take(per_row).take_while(|p| !page.big.contains(*p)).count() };
        let w = if big { wide } else { small };
        let keys: Vec<(String, Option<Vec2>)> = page.pictures[at..at + n]
            .iter()
            .map(|p| format!("file:{}", dir.join(p).display()))
            .map(|k| (k.clone(), images::size(ui.ctx(), &k)))
            .collect();
        let high = |s: &Option<Vec2>| s.map_or(w.min(190.0) * 0.6, |s| w * s.y / s.x).round();
        let tall = keys.iter().map(|k| high(&k.1)).fold(0.0, f32::max);
        let (r, _) = ui.allocate_exact_size(vec2(wide, tall), Sense::hover());
        for (i, (key, size)) in keys.iter().enumerate() {
            let file = page.pictures[at + i].clone();
            let place = Rect::from_min_size(pos2(r.left() + (w + gap) * i as f32, r.top()), vec2(w, high(size)));
            let resp = ui.interact(place, ui.id().with(("resim", &file)), Sense::click());
            name(ui, &resp, &format!("resim {file}"));
            if !images::paint(ui, key, place) {
                ui.painter().rect_filled(place, 0.0, TILE);
                let g = ui.painter().layout(file.clone(), body(SMALL), INK2, w - 20.0);
                ui.painter().galley(place.center() - g.size() / 2.0, g, INK2);
            }
            ui.painter().rect_stroke(place, 0.0, Stroke::new(1.0_f32, if resp.hovered() { VERDIGRIS } else { LINE }), StrokeKind::Inside);
            focus_ring(ui, &resp, place, 0.0);
            let resp = resp.on_hover_cursor(if big { CursorIcon::ZoomOut } else { CursorIcon::ZoomIn });
            if tip(resp, std::slice::from_ref(&file)).clicked() && !page.big.remove(&file) {
                page.big.insert(file);
            }
        }
        at += n;
    }
}
