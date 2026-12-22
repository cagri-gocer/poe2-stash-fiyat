//! Çarklar: tuş basılı tutulurken imlecin çevresinde açılan seçenek halkası. İmleç bir dilimin
//! üstündeyken tuşu bırakmak onu çalıştırır; Esc ya da ortada bırakmak vazgeçer.

use super::kit::*;
use super::raster::{Canvas, Raster};
use super::{hud, kept, pins, Ui, View};
use crate::actions;
use crate::app::App;
use crate::config::{wheels, Act, Macro, Slice, Wheel};
use crate::lang::t;
use crate::layout::Screen;
use crate::window::{self, Overlay};
use egui::epaint::{Mesh, PathShape, PathStroke, Vertex, WHITE_UV};
use egui::*;
use std::f32::consts::{FRAC_PI_2, TAU};
use std::sync::Mutex;
use std::time::Instant;

/// More slices than this cannot be told apart by hand.
pub const MOST: usize = 12;
/// Radii in points at 1440p.
const HOLE: f32 = 62.0;
const RIM: f32 = 176.0;
/// Half the side of the picture, with room for the light around the ring.
const REACH: f32 = 230.0;

/// A slice as it is drawn.
#[derive(Clone, Debug, PartialEq)]
pub struct Choice {
    pub name: String,
    glyph: &'static str,
    colour: Color32,
    /// A pinned thing that is showing right now.
    lit: bool,
    act: Act,
}

fn sign(a: &Act) -> &'static str {
    match a {
        Act::Sohbet(s) => {
            let s = s.as_str();
            let has = |w: &str| s.starts_with(w);
            match s {
                _ if has("/hideout") || has("/guild") => "ev",
                _ if has("/invite") => "davet",
                _ if has("/kick") || has("/leave") => "at",
                _ if has("/tradewith") => "ticaret",
                _ if has("/dnd") || has("/afk") => "ay",
                _ if has("/exit") => "kapi",
                _ if s.contains("thank") || s.contains("ty") => "kalp",
                _ if s.contains("moment") || s.contains("wait") => "saat",
                _ => "soz",
            }
        }
        Act::Arama(_) => "buyutec",
        Act::Not(_) => "igne",
        Act::Sayfa(v) => View::ALL.into_iter().find(|x| x.id() == v).map_or("agac", |v| v.id()),
        Act::Panel(p) if p == "rehber" => "rehber",
        Act::Panel(p) if p == "oturum" => "saat",
        Act::Panel(p) if p == "ticaret" => "ticaret",
        Act::Panel(_) => "resim",
    }
}

fn colour(a: &Act) -> Color32 {
    match a {
        Act::Sohbet(s) if s.starts_with("/kick") || s.starts_with("/exit") => BAD,
        Act::Sohbet(_) => MOLTEN,
        Act::Arama(_) => super::art::accent(View::Regex),
        Act::Not(_) => AMBER,
        Act::Sayfa(v) => View::ALL.into_iter().find(|x| x.id() == v).map_or(MOLTEN, super::art::accent),
        Act::Panel(_) => super::art::accent(View::Maps),
    }
}

/// Names of the lines the first wheel holds, so they follow the language.
fn known(line: &str) -> Option<&'static str> {
    Some(match line {
        "/hideout" => "Hideout",
        "/invite {son}" => t("Davet et", "Invite"),
        "/tradewith {son}" => t("Trade aç", "Trade"),
        "@{son} thanks, have fun!" => t("Teşekkür", "Thanks"),
        "@{son} one moment please" => t("Bekle", "One moment"),
        "/kick {son}" => t("Partiden çıkar", "Kick"),
        "/dnd" => t("Rahatsız etme", "Do not disturb"),
        "/exit" => t("Karakterler", "Characters"),
        _ => return None,
    })
}

/// The name of a slice; pages and panels without a name of their own have theirs in the chosen language.
fn label(s: &Slice) -> String {
    if !s.ad.trim().is_empty() {
        return s.ad.clone();
    }
    match &s.is {
        Act::Sohbet(x) if known(x).is_some() => known(x).unwrap_or_default().into(),
        Act::Sohbet(x) | Act::Arama(x) => x.chars().take(18).collect(),
        Act::Not(id) => pins::get(*id).map_or("–".into(), |n| n.title()),
        Act::Sayfa(v) => View::ALL.into_iter().find(|x| x.id() == v).map_or("–", |v| v.title()).into(),
        Act::Panel(p) => hud::all().into_iter().find(|x| x.id() == p).map_or("–".into(), |p| p.title()),
    }
}

pub fn title(w: &Wheel) -> &'static str {
    match w.tur.as_str() {
        "komut" => t("Komutlar", "Commands"),
        "arama" => t("Aramalar", "Searches"),
        "not" => t("Notlar", "Notes"),
        "sayfa" => t("Sayfalar", "Pages"),
        _ => t("Karışık", "Mixed"),
    }
}

/// What a wheel offers right now.
pub fn choices(app: &App, w: &Wheel) -> Vec<Choice> {
    let mut all = w.dilim.clone();
    if all.is_empty() && w.tur == "arama" {
        let saved = kept::Kept::load(&app.cfg.cache("sayfa.json")).searches;
        all = saved.into_iter().map(|s| Slice { ad: s.ad, is: Act::Arama(s.metin) }).collect();
    } else if all.is_empty() && w.tur == "not" {
        all = pins::all().into_iter().map(|n| Slice { ad: String::new(), is: Act::Not(n.id) }).collect();
    }
    let on = |a: &Act| match a {
        Act::Not(id) => pins::get(*id).is_some_and(|n| hud::place(&pins::Pin::of(n)).on),
        Act::Panel(p) => hud::all().iter().find(|x| x.id() == p).is_some_and(|p| hud::place(&**p).on),
        _ => false,
    };
    all.truncate(MOST);
    all.into_iter().map(|s| Choice { name: label(&s), glyph: sign(&s.is), colour: colour(&s.is), lit: on(&s.is), act: s.is }).collect()
}

/// A page asked for from the game; the window opens it at its next look.
static GO: Mutex<Option<View>> = Mutex::new(None);

pub fn asked_page() -> Option<View> {
    GO.lock().unwrap_or_else(|e| e.into_inner()).take()
}

/// Does what a slice stands for. Writes at most one line into the game.
fn run(world: &hud::World, c: &Choice) {
    let line = |arama: bool, metin: &str| Macro { ad: String::new(), tus: String::new(), arama, metin: metin.into() };
    match &c.act {
        Act::Sohbet(s) => {
            let m = line(false, s);
            world.aside(move |app| actions::run_macro(app, &m));
        }
        Act::Arama(s) => {
            let m = line(true, s);
            world.aside(move |app| actions::run_macro(app, &m));
        }
        Act::Not(id) => {
            if let Some(n) = pins::get(*id) {
                hud::change(&pins::Pin::of(n), |p| p.on = !p.on);
            }
        }
        Act::Panel(id) => {
            if let Some(p) = hud::all().into_iter().find(|p| p.id() == id) {
                hud::change(&*p, |p| p.on = !p.on);
            }
        }
        Act::Sayfa(id) => {
            *GO.lock().unwrap_or_else(|e| e.into_inner()) = View::ALL.into_iter().find(|v| v.id() == id);
            super::shell::front();
        }
    }
}

/// The slice at a distance from the middle; the first one is centred at the top, the others follow clockwise.
/// Outside the ring still counts, so a quick flick is enough.
pub fn slice_at(d: Vec2, hole: f32, n: usize) -> Option<usize> {
    if n == 0 || d.length() < hole {
        return None;
    }
    let turn = (d.y.atan2(d.x) + FRAC_PI_2 + TAU / n as f32 / 2.0).rem_euclid(TAU);
    Some(((turn / TAU * n as f32) as usize).min(n - 1))
}

/// Middle of a slice as an angle for `Vec2::angled`.
fn angle(i: usize, n: usize) -> f32 {
    i as f32 / n as f32 * TAU - FRAC_PI_2
}

/// A piece of a ring, its colour fading from the inner to the outer edge, with soft edges.
fn arc(p: &Painter, c: Pos2, (r0, r1): (f32, f32), (a0, a1): (f32, f32), inner: Color32, outer: Color32) {
    let steps = (((a1 - a0) * r1 / 5.0) as u32).max(4);
    let soft = 1.0 / p.ctx().pixels_per_point();
    let mut m = Mesh::default();
    let rings = [(r0 - soft, Color32::TRANSPARENT), (r0, inner), (r1, outer), (r1 + soft, Color32::TRANSPARENT)];
    for i in 0..=steps {
        let v = Vec2::angled(a0 + (a1 - a0) * i as f32 / steps as f32);
        for (r, col) in rings {
            m.vertices.push(Vertex { pos: c + v * r, uv: WHITE_UV, color: col });
        }
        if i > 0 {
            let (a, b) = ((i - 1) * 4, i * 4);
            for j in 0..3 {
                m.add_triangle(a + j, a + j + 1, b + j);
                m.add_triangle(b + j, a + j + 1, b + j + 1);
            }
        }
    }
    p.add(m);
}

/// Draws the wheel. `grow` is how far it has opened, `warm` how bright each slice is, 0 to 1.
fn draw(p: &Painter, c: Pos2, head: &str, all: &[Choice], hot: Option<usize>, warm: &[f32], grow: f32) {
    let n = all.len();
    let k = 0.86 + 0.14 * grow;
    let (hole, rim) = (HOLE * k, RIM * k);
    if n == 0 {
        halo(p, c, hole + 26.0, hole + 54.0, fade(Color32::BLACK, 0.55 * grow));
        arc(p, c, (0.0, hole + 26.0), (0.0, TAU), fade(VOID, 0.94), fade(VOID, 0.94));
        arc(p, c, (hole + 23.5, hole + 26.0), (0.0, TAU), AXIS, AXIS);
        let tip = t("Burası boş. Pencereden doldur.", "Nothing here yet. Fill it in the window.");
        let mut job = text::LayoutJob::simple(tip.into(), body(12.5), INK2, 124.0);
        job.halign = Align::Center;
        let g = p.layout_job(job);
        p.galley(c - vec2(0.0, g.size().y / 2.0), g, INK2);
        return;
    }
    halo(p, c, rim, rim + 34.0, fade(Color32::BLACK, 0.55 * grow));
    let half = TAU / n as f32 / 2.0;
    for (i, s) in all.iter().enumerate() {
        let (a, w) = (angle(i, n), warm.get(i).copied().unwrap_or(0.0));
        // The gap between slices is as wide outside as inside.
        let gap = if n > 1 { 2.2 / rim } else { 0.0 };
        let out = rim + 9.0 * w;
        let span = (a - half + gap, a + half - gap);
        let dark = fade(hex(0x0c0e0f), 0.93 * grow);
        arc(p, c, (hole + 5.0, out), span, dark.lerp_to_gamma(fade(s.colour, 0.30), w), dark.lerp_to_gamma(fade(s.colour, 0.62), w));
        // The rim is lit in the slice's own colour.
        arc(p, c, (out - 2.5, out), span, fade(s.colour, (0.35 + 0.65 * w) * grow), fade(s.colour, (0.35 + 0.65 * w) * grow));
        if w > 0.02 {
            arc(p, c, (out + 1.0, out + 20.0), span, fade(s.colour, 0.42 * w * grow), fade(s.colour, 0.0));
        }
        let at = c + Vec2::angled(a) * ((hole + out) / 2.0 + 3.0);
        let room = (2.0 * half.min(1.0) * (hole + rim) / 2.0 - 10.0).clamp(46.0, 104.0);
        let ink = INK2.lerp_to_gamma(INK, 0.5 + 0.5 * w);
        let size = if n > 9 { 10.5 } else { 12.5 };
        let mut job = text::LayoutJob::simple(s.name.clone(), body(size), fade(ink, grow), room);
        job.halign = Align::Center;
        job.wrap.max_rows = 2;
        let g = p.layout_job(job);
        let sign = if n > 9 { 20.0 } else { 27.0 };
        let top = at.y - (sign + 4.0 + g.size().y) / 2.0;
        glyph(p, s.glyph, pos2(at.x, top + sign / 2.0), sign + 3.0 * w, fade(s.colour.lerp_to_gamma(INK, 0.25 * w), (0.8 + 0.2 * w) * grow));
        p.galley(pos2(at.x, top + sign + 4.0), g, ink);
        if s.lit {
            let dot = c + Vec2::angled(a) * (hole + 14.0);
            halo(p, dot, 3.0, 9.0, fade(GOOD, 0.6));
            p.circle_filled(dot, 3.5, GOOD);
        }
    }
    // The middle says what will happen.
    arc(p, c, (0.0, hole - 1.0), (0.0, TAU), fade(VOID, 0.95 * grow), fade(hex(0x101315), 0.95 * grow));
    let edge = hot.map_or(AXIS, |i| all[i].colour);
    let ring: Vec<Pos2> = (0..64).map(|i| c + Vec2::angled(i as f32 / 64.0 * TAU) * (hole - 1.0)).collect();
    p.add(PathShape::closed_line(ring, PathStroke::new(1.5_f32, fade(edge, grow))));
    if let Some(i) = hot {
        // A small pointer towards the chosen slice.
        let v = Vec2::angled(angle(i, n));
        let tip = [c + v * (hole + 4.0), c + v * (hole - 6.0) + v.rot90() * 6.0, c + v * (hole - 6.0) - v.rot90() * 6.0];
        p.add(PathShape::convex_polygon(tip.to_vec(), edge, PathStroke::NONE));
    }
    let (text, small) = match hot {
        Some(i) => (all[i].name.as_str(), note(&all[i])),
        None => (head, t("bırakırsan vazgeçer", "let go to cancel").to_string()),
    };
    let mut job = text::LayoutJob::simple(text.into(), display(16.0), fade(hot.map_or(INK, |i| all[i].colour), grow), 104.0);
    (job.halign, job.wrap.max_rows) = (Align::Center, 2);
    let a = p.layout_job(job);
    let mut job = text::LayoutJob::simple(small, body(10.5), fade(INK2, grow), 96.0);
    (job.halign, job.wrap.max_rows, job.wrap.break_anywhere) = (Align::Center, 2, true);
    let b = p.layout_job(job);
    let y = c.y - (a.size().y + b.size().y + 2.0) / 2.0;
    let under = y + a.size().y + 2.0;
    p.galley(pos2(c.x, y), a, INK);
    p.galley(pos2(c.x, under), b, INK2);
}

/// The small words under a choice.
fn note(c: &Choice) -> String {
    match &c.act {
        Act::Sohbet(s) | Act::Arama(s) => s.clone(),
        Act::Not(_) | Act::Panel(_) if c.lit => t("gizle", "hide").into(),
        Act::Not(_) | Act::Panel(_) => t("göster", "show").into(),
        Act::Sayfa(_) => t("pencerede aç", "open in the window").into(),
    }
}

/// The wheel over the game.
#[derive(Default)]
pub struct Wheels {
    open: Option<Open>,
    window: Option<Overlay>,
    ctx: Option<Context>,
    raster: Raster,
    canvas: Canvas,
}

struct Open {
    key: window::Key,
    head: String,
    all: Vec<Choice>,
    at: (i32, i32),
    place: Screen,
    k: f32,
    since: Instant,
    warm: Vec<f32>,
    hot: Option<usize>,
    /// Nothing moves any more, so there is nothing to draw.
    still: bool,
}

impl Wheels {
    pub fn is_open(&self) -> bool {
        self.open.is_some()
    }

    /// Opens a wheel around the cursor, whole inside the game if there is room.
    pub fn open(&mut self, app: &App, w: &Wheel, key: window::Key, screen: &Screen) {
        let (cx, cy) = window::cursor();
        let k = (screen.h as f32 / 1440.0).max(0.6);
        let half = (REACH * k) as i32;
        let fit = |v: i32, from: i32, size: i32| if size > 2 * half { v.clamp(from + half, from + size - half) } else { from + size / 2 };
        let at = (fit(cx, screen.x, screen.w), fit(cy, screen.y, screen.h));
        let all = choices(app, w);
        let place = Screen { x: at.0 - half, y: at.1 - half, w: 2 * half, h: 2 * half };
        self.open = Some(Open { key, head: title(w).into(), warm: vec![0.0; all.len()], all, at, place, k, since: Instant::now(), hot: None, still: false });
        if self.window.is_none() {
            self.window = Overlay::new(false).ok();
        }
    }

    pub fn close(&mut self) {
        self.open = None;
        if let Some(w) = &mut self.window {
            w.hide();
        }
    }

    /// Follows the cursor; runs the chosen slice once the key is let go.
    pub fn tick(&mut self, world: &hud::World) {
        let Some(o) = &mut self.open else { return };
        if window::escape_down() {
            return self.close();
        }
        let (cx, cy) = window::cursor();
        let hot = slice_at(vec2((cx - o.at.0) as f32, (cy - o.at.1) as f32), HOLE * o.k * 0.75, o.all.len());
        if !window::held(&o.key) {
            let chosen = hot.and_then(|i| o.all.get(i)).cloned();
            self.close();
            if let Some(c) = chosen {
                run(world, &c);
            }
            return;
        }
        if hot != o.hot {
            (o.hot, o.still) = (hot, false);
        }
        if !std::mem::replace(&mut o.still, true) {
            let grow = ease(o.since.elapsed().as_secs_f32() / 0.11);
            o.still = grow >= 1.0;
            for (i, w) in o.warm.iter_mut().enumerate() {
                let want = if hot == Some(i) { 1.0 } else { 0.0 };
                *w += (want - *w) * 0.45;
                if (want - *w).abs() < 0.02 { *w = want } else { o.still = false }
            }
            paint(&mut self.ctx, &mut self.raster, &mut self.canvas, o.k, &o.head, &o.all, o.hot, &o.warm, grow, o.place.w as usize);
            if let Some(w) = &mut self.window {
                w.blit(&self.canvas.px, (self.canvas.w, self.canvas.h), o.place, 1.0);
            }
        }
    }
}

fn ease(t: f32) -> f32 {
    1.0 - (1.0 - t.clamp(0.0, 1.0)).powi(3)
}

#[allow(clippy::too_many_arguments)]
fn paint(ctx: &mut Option<Context>, raster: &mut Raster, canvas: &mut Canvas, k: f32, head: &str, all: &[Choice], hot: Option<usize>, warm: &[f32], grow: f32, px: usize) {
    let ctx = ctx.get_or_insert_with(|| {
        let c = Context::default();
        setup(&c);
        c
    });
    let area = Rect::from_min_size(Pos2::ZERO, Vec2::splat(px as f32 / k));
    let mut raw = RawInput { screen_rect: Some(area), ..Default::default() };
    raw.viewports.entry(ViewportId::ROOT).or_default().native_pixels_per_point = Some(k);
    let out = ctx.run(raw, |ctx| {
        all.iter().for_each(|c| need_letters(ctx, &c.name));
        draw(&ctx.layer_painter(LayerId::background()), area.center(), head, all, hot, warm, grow);
    });
    raster.update(&out.textures_delta);
    let prims = ctx.tessellate(out.shapes, k);
    raster.paint(&prims, k, (px, px), Color32::TRANSPARENT, canvas);
    raster.free(&out.textures_delta);
}

/// Draws a wheel with one slice chosen, for looking at it.
#[cfg(debug_assertions)]
pub fn picture(app: &App, kind: &str, hot: Option<usize>) -> Option<Canvas> {
    let w = app.lock().prefs.carklar.iter().find(|w| w.tur == kind)?.clone();
    let all = choices(app, &w);
    let warm: Vec<f32> = (0..all.len()).map(|i| if hot == Some(i) { 1.0 } else { 0.0 }).collect();
    let (mut ctx, mut raster, mut canvas) = (None, Raster::default(), Canvas::default());
    for _ in 0..2 {
        paint(&mut ctx, &mut raster, &mut canvas, 1.0, title(&w), &all, hot.filter(|h| *h < all.len()), &warm, 1.0, 2 * REACH as usize);
    }
    Some(canvas)
}

// ---- in the window ----

/// The wheels in the settings: their keys and what is on them. `key_box` lets the user press a new key.
pub fn settings(u: &mut Ui, ui: &mut egui::Ui, mut key_box: impl FnMut(&mut Ui, &mut egui::Ui, &str, &str) -> Option<String>) {
    h2(ui, t("Çarklar", "Wheels"));
    muted(ui, t(
        "Tuşu basılı tut, imleci bir dilime götür, bırak. Her seçim oyuna en çok bir satır yazar; ortada bırakmak ya da Esc vazgeçer.",
        "Hold the key, move to a slice, let go. A choice writes one line into the game at most; letting go in the middle or Esc cancels.",
    ));
    let old = u.d.prefs.carklar.clone();
    // Texts are written to the disk once they are finished.
    let draft = Id::new("cark taslak");
    let mut all = ui.data(|d| d.get_temp::<Vec<Wheel>>(draft)).unwrap_or_else(|| old.clone());
    let before = all.clone();
    let mut typing = false;
    let open = Id::new("acik cark");
    let mut shown: Option<usize> = ui.data(|d| d.get_temp(open)).unwrap_or(None);
    for (i, w) in all.iter_mut().enumerate() {
        ui.push_id(("cark", i), |ui| {
            ui.painter().hline(ui.available_rect_before_wrap().x_range(), ui.cursor().top(), Stroke::new(1.0_f32, LINE));
            ui.add_space(6.0);
            let found = choices(&u.app, w);
            let head = title(w);
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing.x = 10.0;
                if let Some(k) = key_box(u, ui, &tf!("{head} çarkı", "{head} wheel"), &w.tus) {
                    w.tus = k;
                }
                text(ui, head, 15.0, INK);
                muted(ui, tf!("{} dilim", "{} slices", found.len()));
                let on = shown == Some(i);
                if link(ui, if on { t("Kapat", "Close") } else { t("Düzenle", "Edit") }).clicked() {
                    shown = if on { None } else { Some(i) };
                }
            });
            if shown == Some(i) {
                typing |= edit(u, ui, w, &found);
            } else {
                chips(ui, |ui| {
                    ui.spacing_mut().item_spacing.x = 14.0;
                    for c in &found {
                        let (r, _) = ui.allocate_exact_size(vec2(17.0, 18.0), Sense::hover());
                        glyph(ui.painter(), c.glyph, r.center(), 16.0, c.colour);
                        ui.add_space(-9.0);
                        text(ui, &c.name, SMALL, INK2);
                    }
                    if found.is_empty() {
                        muted(ui, if w.tur == "arama" { t("Regex sayfasında kaydettiğin aramalar burada çıkar.", "Searches you save on the regex page show up here.") } else { t("Boş", "Empty") });
                    }
                });
            }
        });
    }
    ui.data_mut(|d| d.insert_temp(open, shown));
    ui.add_space(4.0);
    row(ui, |ui| {
        if all.len() < 8 && btn(ui, t("Çark ekle", "Add a wheel")).clicked() {
            all.push(Wheel { tur: "karisik".into(), tus: String::new(), dilim: vec![] });
            ui.data_mut(|d| d.insert_temp(open, Some(all.len() - 1)));
        }
        if all != wheels() && link(ui, t("Baştaki hâline döndür", "Back to the first ones")).clicked() {
            all = wheels();
        }
    });
    all.retain(|w| w.tur != "sil");
    if typing {
        ui.data_mut(|d| d.insert_temp(draft, all));
    } else {
        ui.data_mut(|d| d.remove::<Vec<Wheel>>(draft));
        if all != old && (all != before || before != old) {
            u.set(|p| p.carklar = all);
        }
    }
}

/// The slices of one wheel; `true` while a text is being typed.
fn edit(u: &Ui, ui: &mut egui::Ui, w: &mut Wheel, found: &[Choice]) -> bool {
    let mut typing = false;
    let auto = w.dilim.is_empty() && matches!(w.tur.as_str(), "arama" | "not");
    if auto {
        muted(ui, t("Kayıtlı ne varsa kendiliğinden listeler. Bir dilim eklersen yalnızca seçtiklerin kalır.", "Lists everything saved by itself. Add a slice and only your choice stays."));
    }
    let (mut gone, mut up) = (None, None);
    let n = w.dilim.len();
    for (i, s) in w.dilim.iter_mut().enumerate() {
        ui.push_id(i, |ui| {
            row(ui, |ui| {
                let (r, _) = ui.allocate_exact_size(vec2(22.0, 24.0), Sense::hover());
                glyph(ui.painter(), sign(&s.is), r.center(), 19.0, colour(&s.is));
                let hint = label(&Slice { ad: String::new(), is: s.is.clone() });
                let r = field(ui, &mut s.ad, &hint, 150.0);
                typing |= r.has_focus();
                match &mut s.is {
                    Act::Sohbet(x) | Act::Arama(x) => typing |= field(ui, x, t("Yazılacak satır", "The line to write"), 230.0).has_focus(),
                    a => {
                        let what = match a {
                            Act::Not(_) => t("not", "note"),
                            Act::Sayfa(_) => t("sayfa", "page"),
                            _ => t("oyun içi panel", "in-game panel"),
                        };
                        muted(ui, what);
                    }
                }
                if i > 0 && link(ui, t("Yukarı", "Up")).clicked() {
                    up = Some(i);
                }
                if link(ui, t("Sil", "Remove")).clicked() {
                    gone = Some(i);
                }
            });
        });
    }
    if let Some(i) = up {
        w.dilim.swap(i, i - 1);
    }
    if let Some(i) = gone {
        w.dilim.remove(i);
    }
    if n < MOST {
        chips(ui, |ui| {
            let mut add = |s: Slice| w.dilim.push(s);
            if btn(ui, t("+ Sohbet satırı", "+ Chat line")).clicked() {
                add(Slice { ad: t("Yeni", "New").into(), is: Act::Sohbet("/hideout".into()) });
            }
            let mut more: Vec<(Option<Slice>, String)> = vec![(None, t("+ Arama", "+ Search").into())];
            more.extend(u.kept.searches.iter().map(|s| (Some(Slice { ad: s.ad.clone(), is: Act::Arama(s.metin.clone()) }), s.ad.clone())));
            more.push((Some(Slice { ad: t("Yeni arama", "New search").into(), is: Act::Arama("rarity".into()) }), t("Yeni yaz…", "Write one…").into()));
            pick(ui, "arama ekle", more, &mut add);
            let mut more: Vec<(Option<Slice>, String)> = vec![(None, t("+ Not ya da panel", "+ Note or panel").into())];
            more.extend(pins::all().into_iter().map(|n| (Some(Slice { ad: String::new(), is: Act::Not(n.id) }), n.title())));
            more.extend(hud::all().into_iter().filter(|p| !p.after()).map(|p| (Some(Slice { ad: String::new(), is: Act::Panel(p.id().into()) }), p.title())));
            pick(ui, "not ekle", more, &mut add);
            let mut more: Vec<(Option<Slice>, String)> = vec![(None, t("+ Sayfa", "+ Page").into())];
            more.extend(View::ALL.into_iter().map(|v| (Some(Slice { ad: String::new(), is: Act::Sayfa(v.id().into()) }), v.title().into())));
            pick(ui, "sayfa ekle", more, &mut add);
            if auto && !found.is_empty() && link(ui, t("Listeyi buraya al", "Take over the list")).clicked() {
                found.iter().for_each(|c| add(Slice { ad: c.name.clone(), is: c.act.clone() }));
            }
        });
    } else {
        muted(ui, tf!("Bir çarka en çok {MOST} dilim sığar.", "A wheel holds {MOST} slices at most."));
    }
    if !matches!(w.tur.as_str(), "komut" | "arama" | "not" | "sayfa") && link(ui, t("Bu çarkı sil", "Remove this wheel")).clicked() {
        w.tur = "sil".into();
    }
    typing
}

/// A list that adds what is chosen; its first entry is only its name.
fn pick(ui: &mut egui::Ui, id: &str, list: Vec<(Option<Slice>, String)>, add: &mut impl FnMut(Slice)) {
    let list: Vec<(Option<Slice>, &str)> = list.iter().map(|(s, n)| (s.clone(), n.as_str())).collect();
    let mut v = None;
    if combo(ui, id, &list, &mut v) {
        if let Some(s) = v {
            add(s);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn slices_go_clockwise_from_the_top() {
        let at = |x: f32, y: f32, n| slice_at(vec2(x, y), 40.0, n);
        assert_eq!((at(0.0, -100.0, 4), at(100.0, 0.0, 4), at(0.0, 100.0, 4), at(-100.0, 0.0, 4)), (Some(0), Some(1), Some(2), Some(3)));
        // Just left of the top still belongs to the first one.
        assert_eq!((at(-10.0, -100.0, 8), at(10.0, -100.0, 8), at(-100.0, -100.0, 8)), (Some(0), Some(0), Some(7)));
        assert_eq!((at(10.0, 10.0, 8), at(100.0, 0.0, 0), at(5.0, 900.0, 1)), (None, None, Some(0)));
    }

    #[test]
    fn the_middle_of_every_slice_is_its_own() {
        for n in 1..=MOST {
            for i in 0..n {
                assert_eq!(slice_at(Vec2::angled(angle(i, n)) * 90.0, 40.0, n), Some(i), "{i}/{n}");
            }
        }
    }

    #[test]
    fn first_wheels_work() {
        let all = wheels();
        let mut keys: Vec<&str> = all.iter().map(|w| w.tus.as_str()).collect();
        assert!(keys.iter().all(|k| window::parse_key(k).is_ok()));
        keys.dedup();
        assert!(keys.len() == all.len() && all.iter().all(|w| w.dilim.len() <= MOST));
        for s in all.iter().flat_map(|w| &w.dilim) {
            assert!(!label(s).is_empty() && label(s) != "–", "{s:?}");
        }
    }
}
