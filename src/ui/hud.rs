//! Oyun içi paneller: oyunun üstünde duran, tıklanabilen küçük pencereler. Odağı oyundan almazlar;
//! başlığından sürüklenir, iğnelenince tıklamalar arkasına, oyuna geçer.
//!
//! Yeni panel: `Panel`'i uygula ve `all()` listesine ekle.

use super::kit::*;
use super::raster::{Canvas, Raster};
use crate::app::App;
use crate::lang::t;
use crate::layout::Screen;
use crate::window::{self, Overlay, PanelEvent};
use egui::*;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

/// How a panel is shown; kept between runs.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Place {
    pub on: bool,
    /// Share of the free space left of and above the panel, 0 to 1.
    pub x: f32,
    pub y: f32,
    /// Fixed: clicks go through to the game, except on the pin itself.
    pub pin: bool,
    pub opacity: f32,
    /// Only the most important, in little space.
    pub small: bool,
    pub scale: f32,
    /// Parts of the price panel that are folded away until the player wants them.
    pub mods: bool,
    pub filters: bool,
}

impl Default for Place {
    fn default() -> Place {
        Place { on: true, x: 1.0, y: 0.3, pin: false, opacity: 1.0, small: false, scale: 1.0, mods: false, filters: false }
    }
}

#[derive(Default)]
struct Places {
    file: Option<PathBuf>,
    all: BTreeMap<String, Place>,
}

static PLACES: Mutex<Places> = Mutex::new(Places { file: None, all: BTreeMap::new() });

fn places() -> MutexGuard<'static, Places> {
    PLACES.lock().unwrap_or_else(|e| e.into_inner())
}

/// Reads the saved places; the window and the game loop share them afterwards.
pub fn load(file: PathBuf) {
    let all = std::fs::read(&file).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
    *places() = Places { file: Some(file), all };
}

/// How the panel `p` is shown right now.
pub fn place(p: &dyn Panel) -> Place {
    places().all.get(p.id()).cloned().unwrap_or_else(|| p.first())
}

/// Changes and saves how a panel is shown; from the window as well.
pub fn change(p: &dyn Panel, f: impl FnOnce(&mut Place)) {
    let mut all = places();
    let mut at = all.all.get(p.id()).cloned().unwrap_or_else(|| p.first());
    f(&mut at);
    all.all.insert(p.id().into(), at);
    if let (Some(file), Ok(b)) = (&all.file, serde_json::to_vec_pretty(&all.all)) {
        if let Err(e) = std::fs::write(file, b) {
            eprintln!("{}", tf!("Panel yerleri kaydedilemedi: {e}", "The places of the panels could not be saved: {e}"));
        }
    }
}

/// What a panel can use while it is drawn.
pub struct World {
    pub app: Arc<App>,
    busy: Arc<AtomicBool>,
}

impl World {
    pub fn new(app: Arc<App>, busy: Arc<AtomicBool>) -> World {
        World { app, busy }
    }

    /// Runs slow work (writing into the game) off the message loop, one piece at a time;
    /// tells the player if it did not work.
    pub fn aside(&self, work: impl FnOnce(&App) -> Result<(), String> + Send + 'static) {
        if !self.busy.swap(true, Ordering::SeqCst) {
            let (app, busy) = (self.app.clone(), self.busy.clone());
            std::thread::spawn(move || {
                if let Err(e) = work(&app) {
                    app.lock().tell(&e);
                }
                busy.store(false, Ordering::SeqCst);
            });
        }
    }
}

pub trait Panel {
    /// Name in the saved places and for the trial driver.
    fn id(&self) -> &'static str;
    fn title(&self) -> String;
    /// Something of the panel's own in its first line, in the room behind the title.
    fn beside(&mut self, _: &mut egui::Ui, _: &World) {}
    /// How it is shown before the player changes anything.
    fn first(&self) -> Place {
        Place::default()
    }
    /// Width in points at 1440p.
    fn width(&self, small: bool) -> f32;
    /// Shows the panel although it is switched off, for as long as this is `true`.
    fn forced(&mut self, _: &World) -> bool {
        false
    }
    /// Closing a panel that opened by itself; `true` if that was all there was to do.
    fn dismissed(&mut self) -> bool {
        false
    }
    /// Belongs on the screen after the game was closed, not into the game.
    fn after(&self) -> bool {
        false
    }
    /// `None` while there is nothing to show; else a number that changes whenever the picture has to.
    fn key(&mut self, w: &World) -> Option<u64>;
    fn draw(&mut self, ui: &mut egui::Ui, w: &World, small: bool);
}

/// A number for `Panel::key` out of whatever decides the picture.
pub fn hash(v: impl std::hash::Hash) -> u64 {
    use std::hash::{DefaultHasher, Hasher};
    let mut h = DefaultHasher::new();
    v.hash(&mut h);
    h.finish()
}

/// The panels the program brings, in the order the settings list them. Pinned notes come on top (`pins`).
pub fn all() -> Vec<Box<dyn Panel>> {
    vec![Box::new(super::lookup::Lookup::default()), Box::new(super::offers::Offers::default()), Box::new(super::maps::Recap::default()), Box::new(super::guide::Road::default()), Box::new(super::maps::Farewell::default())]
}

const TALLEST: f32 = 1000.0;
/// How often a panel is asked whether it has something new.
const LOOK: Duration = Duration::from_millis(250);

/// One panel: its content, its egui and its window.
struct Shown {
    panel: Box<dyn Panel>,
    ctx: Option<Context>,
    raster: Raster,
    canvas: Canvas,
    /// Height of the last picture in points.
    high: f32,
    /// The most that has been since the panel came up.
    tallest: f32,
    window: Option<Overlay>,
    events: Vec<Event>,
    /// What the last picture was made of.
    made: Option<(u64, Place, f32, bool)>,
    /// When egui wants the next frame.
    again: Option<Instant>,
    at: Screen,
    /// The pin's place in the picture, in pixels.
    pin: Rect,
    /// Cursor to corner distance while it is dragged.
    drag: Option<(i32, i32)>,
    inside: bool,
    through: bool,
    /// Where its upper edge stays while the player folds parts of it, and the place it was at then.
    held: Option<(f32, i32)>,
    born: Instant,
    key: Option<u64>,
    asked: Option<Instant>,
    on: bool,
    /// A field of the panel has the keyboard instead of the game.
    typing: bool,
}

/// What a key means to a text field.
fn typed(vk: u16, ctrl: bool, shift: bool) -> Option<Event> {
    let key = match vk {
        0x08 => Key::Backspace,
        0x09 => Key::Tab,
        0x0d => Key::Enter,
        0x1b => Key::Escape,
        0x23 => Key::End,
        0x24 => Key::Home,
        0x25 => Key::ArrowLeft,
        0x27 => Key::ArrowRight,
        0x2e => Key::Delete,
        0x41 if ctrl => Key::A,
        0x56 if ctrl => return crate::capture::read_text().map(Event::Paste),
        _ => return None,
    };
    Some(Event::Key { key, physical_key: None, pressed: true, repeat: false, modifiers: Modifiers { ctrl, command: ctrl, shift, ..Modifiers::NONE } })
}

/// What pressing the head of a panel does.
#[derive(Default)]
struct Head {
    drag: bool,
    pin: bool,
    small: bool,
    close: bool,
}

impl Shown {
    fn new(panel: Box<dyn Panel>) -> Shown {
        Shown {
            panel,
            ctx: None,
            raster: Raster::default(),
            canvas: Canvas::default(),
            high: 0.0,
            tallest: 0.0,
            window: None,
            events: vec![],
            made: None,
            again: None,
            at: Screen { x: 0, y: 0, w: 0, h: 0 },
            pin: Rect::NOTHING,
            drag: None,
            inside: false,
            through: false,
            held: None,
            born: Instant::now(),
            key: None,
            asked: None,
            on: false,
            typing: false,
        }
    }

    fn hide(&mut self) {
        if let Some(w) = &mut self.window {
            w.hide();
        }
        // The window tells nothing of the mouse once it is gone: no tip may wait for the next item.
        if self.inside {
            self.events.push(Event::PointerGone);
        }
        (self.made, self.drag, self.inside, self.held) = (None, None, false, None);
        self.tallest = 0.0;
        self.stop_typing();
        if std::mem::take(&mut self.typing) {
            window::focus_game();
        }
    }

    fn stop_typing(&self) {
        if let Some(c) = &self.ctx {
            c.memory_mut(|m| m.stop_text_input());
        }
    }

    /// Draws the panel into the canvas, which gets exactly its size. `k`: pixels per point.
    fn paint(&mut self, world: &World, at: &Place, k: f32) -> Head {
        let ctx = self.ctx.get_or_insert_with(|| {
            let c = Context::default();
            setup(&c);
            // A second pass over the same press would do everything twice.
            c.options_mut(|o| o.max_passes = std::num::NonZeroUsize::MIN);
            super::images::Images::install(&c, world.app.cfg.cache("simge"), true);
            c
        });
        let width = self.panel.width(at.small).round();
        let room = Rect::from_min_size(Pos2::ZERO, vec2(width, TALLEST));
        // Tips and lists open where the picture ends as at the edge of a screen: they turn upwards.
        let seen = if self.high > 0.0 { room.with_max_y(self.high) } else { room };
        let mut raw = RawInput {
            screen_rect: Some(seen),
            time: Some(self.born.elapsed().as_secs_f64()),
            focused: true,
            events: std::mem::take(&mut self.events),
            ..Default::default()
        };
        raw.viewports.entry(ViewportId::ROOT).or_default().native_pixels_per_point = Some(k);
        let (mut head, mut size, mut pin) = (Head::default(), vec2(width, 10.0), Rect::NOTHING);
        let (panel, inside) = (&mut self.panel, self.inside);
        let out = ctx.run(raw, |ctx| {
            ctx.data_mut(|d| d.remove::<Vec<(String, Rect, bool)>>(Id::new("adlar")));
            let area = Area::new(Id::new("panel")).fixed_pos(Pos2::ZERO).constrain_to(room).constrain(false).fade_in(false).show(ctx, |ui| {
                ui.set_width(width);
                ui.set_max_width(width);
                ui.set_max_height(TALLEST);
                ui.spacing_mut().item_spacing = vec2(8.0, 5.0);
                let margin = Margin { left: 12, right: 10, top: 7, bottom: 10 };
                plaque(ui, margin, fade(VOID, 0.93), Some(if at.pin { AXIS } else { MOLTEN }), |ui| {
                    let room;
                    (head, pin, room) = top(ui, &panel.title(), at, inside);
                    let line = Layout::left_to_right(Align::Center);
                    panel.beside(&mut ui.new_child(UiBuilder::new().id_salt("yanında").max_rect(room).layout(line)), world);
                    panel.draw(ui, world, at.small);
                });
            });
            size = area.response.rect.size();
        });
        for c in &out.platform_output.commands {
            if let OutputCommand::CopyText(t) = c {
                if crate::actions::trial() {
                    println!("panoya: {t}");
                } else {
                    crate::capture::write_text(t);
                }
            }
        }
        self.high = size.y.min(TALLEST);
        self.tallest = self.tallest.max(self.high);
        let wait = out.viewport_output.get(&ViewportId::ROOT).map_or(Duration::MAX, |v| v.repaint_delay);
        self.again = Instant::now().checked_add(wait);
        self.raster.update(&out.textures_delta);
        let px = ((width * k).ceil() as usize, (size.y.min(TALLEST) * k).ceil().max(1.0) as usize);
        let prims = ctx.tessellate(out.shapes, k);
        self.raster.paint(&prims, k, px, Color32::TRANSPARENT, &mut self.canvas);
        self.raster.free(&out.textures_delta);
        self.pin = Rect::from_min_max((pin.min.to_vec2() * k).to_pos2(), (pin.max.to_vec2() * k).to_pos2());
        head
    }

    fn tick(&mut self, world: &World, screen: &Screen, k: f32) {
        let at = place(&*self.panel);
        // Asking what there is to show costs more than looking at the mouse.
        if self.asked.is_none_or(|t| t.elapsed() > LOOK) || at.on != self.on {
            (self.asked, self.on) = (Some(Instant::now()), at.on);
            self.key = if at.on || self.panel.forced(world) { self.panel.key(world) } else { None };
        }
        let key = self.key;
        let Some(key) = key else { return self.hide() };
        if self.window.is_none() {
            self.window = Overlay::panel().ok();
        }
        let Some(hwnd) = self.window.as_ref().map(|w| w.id()) else { return };
        let k = within(k * at.scale.clamp(0.6, 2.0), self.tallest, screen.h as f32);

        // A click into the game ends the typing.
        if self.typing && !self.window.as_ref().is_some_and(|w| w.has_keys()) {
            self.typing = false;
            self.stop_typing();
        }
        // The mouse, from the panel's own window.
        let (cx, cy) = window::cursor();
        let local = pos2((cx - self.at.x) as f32, (cy - self.at.y) as f32);
        let point = |x: i32, y: i32| pos2(x as f32 / k, y as f32 / k);
        for e in window::take_panel_events(hwnd) {
            self.events.push(match e {
                PanelEvent::Move(x, y) => Event::PointerMoved(point(x, y)),
                PanelEvent::Button(x, y, pressed) => Event::PointerButton { pos: point(x, y), button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE },
                PanelEvent::Char(c) => Event::Text(c.into()),
                PanelEvent::Key(vk, ctrl, shift) => match typed(vk, ctrl, shift) {
                    Some(e) => e,
                    None => continue,
                },
                PanelEvent::Wheel(y) => Event::MouseWheel { unit: MouseWheelUnit::Line, delta: vec2(0.0, y), modifiers: Modifiers::NONE },
            });
        }
        let over = self.made.is_some() && Rect::from_min_size(Pos2::ZERO, vec2(self.at.w as f32, self.at.h as f32)).contains(local);
        if self.inside && !over && self.drag.is_none() {
            self.events.push(Event::PointerGone);
        }
        let entered = self.inside != over;
        self.inside = over || self.drag.is_some();
        // A fixed panel lets the game have every click but the one that frees it.
        let through = at.pin && !self.pin.expand(4.0).contains(local);
        if through != self.through || self.made.is_none() {
            self.through = through;
            self.window.iter().for_each(|w| w.set_through(through));
        }

        let want = (key, at.clone(), k, self.inside);
        let due = self.again.is_some_and(|t| t <= Instant::now());
        let same = self.made.as_ref() == Some(&want);
        if same && !due && !entered && self.events.is_empty() && self.drag.is_none() {
            return self.settle(screen, &at);
        }
        let mut head = Head::default();
        if !same || due || entered || !self.events.is_empty() {
            self.again = None;
            // Presses and what they change show in the same picture.
            head = self.paint(world, &at, k);
            self.made = Some(want);
            let typing = self.ctx.as_ref().is_some_and(|c| c.wants_keyboard_input());
            if typing != std::mem::replace(&mut self.typing, typing) {
                match &self.window {
                    Some(w) if typing => w.take_keys(),
                    _ => _ = window::focus_game(),
                }
            }
            if self.inside {
                self.asked = None; // a press may have changed what there is to show
            }
        }
        if head.pin {
            change(&*self.panel, |p| p.pin = !p.pin);
        } else if head.small {
            change(&*self.panel, |p| p.small = !p.small);
        } else if head.close && !self.panel.dismissed() {
            change(&*self.panel, |p| p.on = false);
        }
        if head.drag && self.drag.is_none() {
            self.drag = Some((cx - self.at.x, cy - self.at.y));
        }
        if let Some((dx, dy)) = self.drag {
            let (fw, fh) = (screen.w - self.at.w, screen.h - self.at.h);
            let part = |v: i32, free: i32| if free > 0 { (v as f32 / free as f32).clamp(0.0, 1.0) } else { 0.0 };
            let to = (part(cx - dx - screen.x, fw), part(cy - dy - screen.y, fh));
            if !window::button_down() {
                self.drag = None;
                change(&*self.panel, |p| (p.x, p.y) = to);
            }
            (self.at.x, self.at.y) = (screen.x + (to.0 * fw as f32) as i32, screen.y + (to.1 * fh as f32) as i32);
        }
        self.show(screen, &at);
    }

    fn spot(&self, screen: &Screen, at: &Place) -> Screen {
        let (w, h) = (self.canvas.w as i32, self.canvas.h as i32);
        let free = |all: i32, own: i32, part: f32| ((all - own).max(0) as f32 * part.clamp(0.0, 1.0)) as i32;
        let y = match self.held {
            Some((y, top)) if y == at.y => top.min(screen.y + screen.h - h).max(screen.y),
            _ => screen.y + free(screen.h, h, at.y),
        };
        Screen { x: screen.x + free(screen.w, w, at.x), y, w, h }
    }

    fn show(&mut self, screen: &Screen, at: &Place) {
        // Folding a part under the mouse must not move the button away from it.
        if self.inside && self.drag.is_none() && self.at.h > 0 && self.at.h != self.canvas.h as i32 && self.held.is_none_or(|h| h.0 != at.y) {
            self.held = Some((at.y, self.at.y));
        }
        let mut to = self.spot(screen, at);
        if self.drag.is_some() {
            (to.x, to.y) = (self.at.x, self.at.y);
        }
        self.at = to;
        if let Some(w) = &mut self.window {
            w.blit(&self.canvas.px, (self.canvas.w, self.canvas.h), to, at.opacity.clamp(0.2, 1.0));
        }
    }

    /// Follows the game's window when only that moved.
    fn settle(&mut self, screen: &Screen, at: &Place) {
        if self.spot(screen, at) != self.at {
            self.show(screen, at);
        }
    }
}

/// Title and the signs at its right: small, pin, close. Dragging the title moves the panel.
fn top(ui: &mut egui::Ui, title: &str, at: &Place, inside: bool) -> (Head, Rect, Rect) {
    let mut head = Head::default();
    let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 20.0), Sense::drag());
    head.drag = resp.dragged() && !at.pin;
    let g = ui.painter().layout_no_wrap(title.into(), display(15.0), if at.pin { INK2 } else { MOLTEN });
    let room = r.with_min_x(r.left() + g.size().x + 8.0).with_max_x(r.right() - 66.0);
    ui.painter().galley(pos2(r.left(), r.center().y - g.size().y / 2.0), g, MOLTEN);
    let sign = |n: usize, label: &str, draw: &dyn Fn(&Painter, Pos2, Stroke)| {
        let c = pos2(r.right() - 8.0 - 21.0 * n as f32, r.center().y);
        let spot = Rect::from_center_size(c, vec2(20.0, 20.0));
        let resp = ui.interact(spot, ui.id().with(("baslik", n)), Sense::click());
        name(ui, &resp, label);
        // They stay out of the way until the mouse comes.
        let ink = if resp.hovered() { INK } else if inside || n == 1 { INK2 } else { fade(INK2, 0.0) };
        draw(ui.painter(), c, Stroke::new(1.5_f32, ink));
        (resp.clicked(), spot)
    };
    let close = sign(0, "panel kapat", &|p, c, s| {
        p.line_segment([c + vec2(-3.5, -3.5), c + vec2(3.5, 3.5)], s);
        p.line_segment([c + vec2(-3.5, 3.5), c + vec2(3.5, -3.5)], s);
    });
    let fixed = at.pin;
    let pin = sign(1, "panel iğnele", &|p, c, s| {
        // A lock, open or shut.
        p.rect_stroke(Rect::from_center_size(c + vec2(0.0, 2.0), vec2(9.0, 7.0)), 1.0, s, StrokeKind::Middle);
        let x = if fixed { 0.0 } else { 3.0 };
        p.add(Shape::line(vec![c + vec2(-2.5 + x, -1.5), c + vec2(-2.5 + x, -4.5), c + vec2(2.5 + x, -4.5), c + vec2(2.5 + x, if fixed { -1.5 } else { -3.0 })], s));
    });
    let small = at.small;
    let fold = sign(2, "panel küçült", &|p, c, s| {
        p.line_segment([c + vec2(-4.0, 0.0), c + vec2(4.0, 0.0)], s);
        if small {
            p.line_segment([c + vec2(0.0, -4.0), c + vec2(0.0, 4.0)], s);
        }
    });
    (head.pin, head.small, head.close) = (pin.0, fold.0 && !at.pin, close.0 && !at.pin);
    (head, pin.1, room)
}

/// All panels, driven by the loop over the game.
pub struct Panels {
    all: Vec<Shown>,
    world: World,
    /// Version of the notes the pinned ones were made from.
    pins: u64,
}

impl Panels {
    pub fn new(world: World) -> Panels {
        Panels { all: all().into_iter().map(Shown::new).collect(), world, pins: 0 }
    }

    /// Notes come and go; the panels of the others stay as they are.
    fn sync(&mut self) {
        let v = super::pins::version();
        if v == std::mem::replace(&mut self.pins, v) {
            return;
        }
        let fixed = all().len();
        let mut old: Vec<Shown> = self.all.split_off(fixed);
        for p in super::pins::panels() {
            let same = old.iter().position(|s| s.panel.id() == p.id());
            self.all.push(same.map_or_else(|| Shown::new(p), |i| old.swap_remove(i)));
        }
        // What is left belonged to a deleted note; its window goes with it.
    }

    pub fn tick(&mut self, screen: &Screen, k: f32) {
        self.sync();
        for s in &mut self.all {
            if s.panel.after() { s.hide() } else { s.tick(&self.world, screen, k) }
        }
    }

    /// The game is closed: only what sums it up is left, on the screen itself. `true` while the mouse is on it.
    pub fn farewell(&mut self, screen: &Screen) -> bool {
        for s in &mut self.all {
            if s.panel.after() { s.tick(&self.world, screen, (screen.h as f32 / 1440.0).max(0.75)) } else { s.hide() }
        }
        self.all.iter().any(|s| s.inside)
    }

    pub fn hide(&mut self) {
        self.all.iter_mut().for_each(Shown::hide);
    }

    /// Whether a field of a panel has the keyboard.
    pub fn typing(&self) -> bool {
        self.all.iter().any(|s| s.typing)
    }
}

/// Size, visibility and the like of one panel that is on.
pub fn looks(ui: &mut egui::Ui, at: &mut Place) {
    let pct = |v: f32| tf!("%{:.0}", "{:.0}%", v * 100.0);
    let list = |all: &[f32], now: f32| -> Vec<(f32, String)> {
        let mut v: Vec<f32> = all.to_vec();
        if !v.contains(&now) {
            v.push(now);
        }
        v.into_iter().map(|x| (x, pct(x))).collect()
    };
    ui.spacing_mut().item_spacing.x = 8.0;
    for (label, id, all, v) in [
        (t("boyut", "size"), "boyut", &[0.8, 1.0, 1.2, 1.5, 2.0][..], &mut at.scale),
        (t("görünürlük", "opacity"), "opak", &[0.35, 0.5, 0.7, 0.85, 1.0][..], &mut at.opacity),
    ] {
        muted(ui, label);
        let l = list(all, *v);
        let l: Vec<(f32, &str)> = l.iter().map(|(v, s)| (*v, s.as_str())).collect();
        combo(ui, id, &l, v);
    }
    check(ui, &mut at.small, t("küçük", "compact"));
    check(ui, &mut at.pin, t("kilitli", "locked")).on_hover_text(t("Tıklamalar oyuna geçer; açmak için paneldeki kilide bas", "Clicks go through to the game; press the lock on the panel to free it"));
}

/// Settings of the panels: which are on, their size and how see-through they are.
pub fn settings(ui: &mut egui::Ui) {
    for p in all().into_iter().filter(|p| !p.after()) {
        let mut at = place(&*p);
        let old = at.clone();
        ui.push_id(p.id(), |ui| {
            chips(ui, |ui| {
                check(ui, &mut at.on, &p.title());
                if at.on {
                    looks(ui, &mut at);
                    if link(ui, t("Yerini sıfırla", "Reset place")).clicked() {
                        (at.x, at.y) = (p.first().x, p.first().y);
                    }
                }
            });
        });
        if at != old {
            change(&*p, |x| *x = at);
        }
    }
}

/// Uses a panel without a window: does `steps` one after the other, separated by " > ", and draws what is left.
/// A step is the beginning of a label to press, `yaz:<text>`, `tus:<key>` or `teker:<label>:<notches>`.
#[cfg(debug_assertions)]
pub fn picture(app: &Arc<App>, id: &str, steps: Option<&str>) -> anyhow::Result<Canvas> {
    use anyhow::Context as _;
    // "name:kucuk" shows the compact form, "name:0.94" the size on a 1080p screen at 125%.
    let mut parts = id.split(':');
    let id = parts.next().unwrap_or("");
    let (mut small, mut zoom) = (false, 1.0);
    for p in parts {
        match p.parse() {
            Ok(z) => zoom = z,
            Err(_) => small = true,
        }
    }
    let mut s = Shown::new(all().into_iter().chain(super::pins::panels()).find(|p| p.id() == id).with_context(|| format!("panel yok: {id}"))?);
    if let Some(p) = places().all.get_mut(id) {
        // Every picture starts folded.
        (p.mods, p.filters) = (false, false);
    }
    let at = Place { small: small || place(&*s.panel).small, ..s.panel.first() };
    // A size chosen in the settings shows here too.
    let zoom = zoom * place(&*s.panel).scale / s.panel.first().scale;
    let l = Live { world: World::new(app.clone(), Default::default()), at, zoom };
    s.panel.key(&l.world).context("panelde gösterilecek bir şey yok")?;
    s.inside = steps.is_some();
    l.settle(&mut s);
    for step in steps.into_iter().flat_map(|t| t.split(" > ")).map(str::trim).filter(|t| !t.is_empty()) {
        l.step(&mut s, step).with_context(|| format!("adım \"{step}\""))?;
        l.settle(&mut s);
        if s.panel.key(&l.world).is_none() {
            anyhow::bail!("adım \"{step}\" paneli kapattı");
        }
    }
    Ok(s.canvas)
}

/// The panel being used by the trial.
#[cfg(debug_assertions)]
struct Live {
    world: World,
    at: Place,
    zoom: f32,
}

#[cfg(debug_assertions)]
impl Live {
    fn frame(&self, s: &mut Shown, events: Vec<Event>) -> anyhow::Result<()> {
        // Time is made up, so that nothing has to be waited for.
        s.born = s.born.checked_sub(Duration::from_millis(100)).unwrap_or(s.born);
        s.events = events;
        let head = s.paint(&self.world, &self.at, self.zoom);
        anyhow::ensure!(!head.close, "panel kapandı");
        Ok(())
    }

    /// Things that measure themselves need a few pictures, and what follows a change by itself its pause.
    fn settle(&self, s: &mut Shown) {
        (0..12).for_each(|_| _ = self.frame(s, vec![]));
    }

    fn step(&self, s: &mut Shown, step: &str) -> anyhow::Result<()> {
        use anyhow::Context as _;
        let none = Modifiers::NONE;
        if let Some(text) = step.strip_prefix("yaz:") {
            anyhow::ensure!(s.ctx.as_ref().is_some_and(|c| c.wants_keyboard_input()), "yazılacak bir kutu seçili değil, önce kutuya bas");
            return self.frame(s, vec![Event::Text(text.into())]);
        }
        if let Some(k) = step.strip_prefix("tus:") {
            let key = Key::from_name(k).with_context(|| format!("tuş yok: {k}"))?;
            let e = |pressed| Event::Key { key, physical_key: None, pressed, repeat: false, modifiers: none };
            return self.frame(s, vec![e(true), e(false)]);
        }
        if let Some(rest) = step.strip_prefix("teker:") {
            let (label, n) = rest.rsplit_once(':').context("teker:<yazı>:<çentik>")?;
            let y: f32 = n.trim().parse().with_context(|| format!("çentik sayı olmalı: {n}"))?;
            self.frame(s, vec![Event::PointerMoved(target(s, label)?)])?;
            return self.frame(s, vec![Event::MouseWheel { unit: MouseWheelUnit::Line, delta: vec2(0.0, y), modifiers: none }]);
        }
        let pos = target(s, step)?;
        self.frame(s, vec![Event::PointerMoved(pos)])?;
        for pressed in [true, false] {
            self.frame(s, vec![Event::PointerButton { pos, button: PointerButton::Primary, pressed, modifiers: none }])?;
        }
        Ok(())
    }
}

/// The middle of the thing with this label, or else of the first that begins with it.
#[cfg(debug_assertions)]
fn target(s: &Shown, label: &str) -> anyhow::Result<Pos2> {
    let names: Vec<(String, Rect, bool)> = s.ctx.as_ref().and_then(|c| c.data(|d| d.get_temp(Id::new("adlar")))).unwrap_or_default();
    let seen = |n: &&(String, Rect, bool)| n.1.is_positive();
    let hit = names.iter().filter(seen).find(|n| n.0 == label).or_else(|| names.iter().filter(seen).find(|n| n.0.starts_with(label)));
    if let Some(n) = hit {
        anyhow::ensure!(n.2, "\"{}\" şu an kapalı, basılamaz", n.0);
        return Ok(n.1.center());
    }
    let mut list: Vec<String> = names.iter().map(|n| if seen(&n) { format!("  {}", n.0) } else { format!("  {} (görünmüyor, listeyi teker ile kaydır)", n.0) }).collect();
    list.dedup();
    anyhow::bail!("\"{label}\" yok. Olanlar:\n{}", list.join("\n"))
}

/// The size of a panel, smaller where its height would not fit on the screen.
fn within(k: f32, high: f32, screen: f32) -> f32 {
    if high > 0.0 { k.min(screen / high) } else { k }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_large_panel_ends_with_the_screen() {
        // 200% on 1080 lines: a panel of 600 points would be 900 high, one of 800 no more than the screen.
        assert_eq!((within(1.5, 0.0, 1080.0), within(1.5, 600.0, 1080.0), within(1.5, 800.0, 1080.0)), (1.5, 1.5, 1.35));
    }

    #[test]
    fn panels_stay_inside_the_game() {
        struct P;
        impl Panel for P {
            fn id(&self) -> &'static str {
                "p"
            }
            fn title(&self) -> String {
                String::new()
            }
            fn width(&self, _: bool) -> f32 {
                100.0
            }
            fn key(&mut self, _: &World) -> Option<u64> {
                None
            }
            fn draw(&mut self, _: &mut egui::Ui, _: &World, _: bool) {}
        }
        let mut s = Shown::new(Box::new(P));
        (s.canvas.w, s.canvas.h) = (300, 200);
        let game = Screen { x: 50, y: 20, w: 1000, h: 800 };
        let at = |x: f32, y: f32| s.spot(&game, &Place { x, y, ..Place::default() });
        assert_eq!((at(0.0, 0.0).x, at(0.0, 0.0).y), (50, 20));
        let half = Place { y: 0.5, ..Place::default() };
        assert_eq!(s.spot(&game, &half).y, 320);
        // Unfolded under the mouse it keeps its upper edge, as far as the game reaches.
        s.held = Some((0.5, 320));
        s.canvas.h = 400;
        assert_eq!(s.spot(&game, &half).y, 320);
        s.canvas.h = 700;
        assert_eq!(s.spot(&game, &half).y, 120);
        s.held = None;
        s.canvas.h = 200;
        let at = |x: f32, y: f32| s.spot(&game, &Place { x, y, ..Place::default() });
        assert_eq!((at(1.0, 1.0).x, at(1.0, 9.0).y), (750, 620));
    }

    #[test]
    fn every_panel_has_its_own_name() {
        let mut ids: Vec<_> = all().iter().map(|p| p.id()).collect();
        ids.sort();
        ids.dedup();
        assert_eq!(ids.len(), all().len());
    }
}
