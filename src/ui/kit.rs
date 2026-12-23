//! Pencerenin ortak parçaları: renkler, yazı tipleri, düğmeler, bölümler, tablolar, simgeler.

use super::Live;
use crate::lang::{en, t};
use crate::item::{Mod, Rarity};
use crate::log::days;
use egui::epaint::{Mesh, PathShape, PathStroke, Vertex, WHITE_UV};
use egui::text::{LayoutJob, TextFormat};
use egui::*;
use std::collections::HashMap;
use std::sync::OnceLock;

pub const fn hex(c: u32) -> Color32 {
    Color32::from_rgb((c >> 16) as u8, (c >> 8) as u8, c as u8)
}
pub const VOID: Color32 = hex(0x060708);
pub const PANEL: Color32 = hex(0x0e1011);
pub const TILE: Color32 = hex(0x090b0c);
pub const RAISED: Color32 = hex(0x1a1d1f);
/// Behind item cards and codes.
pub const DEEP: Color32 = hex(0x040505);
pub const LINE: Color32 = hex(0x24272a);
pub const AXIS: Color32 = hex(0x454a4c);
/// Edge of everything that can be pressed or typed into; 3:1 against every surface.
pub const EDGE: Color32 = hex(0x70767a);
pub const VERDIGRIS: Color32 = hex(0x7fb5a8);
pub const INK: Color32 = hex(0xeee9dd);
pub const INK2: Color32 = hex(0xc6c2b6);
pub const MOLTEN: Color32 = hex(0xffd892);
pub const AMBER: Color32 = hex(0xf0b45c);
pub const GOOD: Color32 = hex(0x7fdc9c);
pub const BAD: Color32 = hex(0xff8073);
/// Text on a golden button.
pub const COAL: Color32 = hex(0x1b1405);
/// Modifier lines.
pub const MODS: Color32 = hex(0xa5a8ff);

pub const BODY: f32 = 14.0;
pub const SMALL: f32 = 13.0;
/// The least there is, for the signs beside a modifier.
pub const TINY: f32 = 12.5;
/// How much is left of what is out of date or does not count: still 4.5:1 for the dim text.
pub const PALE: f32 = 0.75;

/// A colour made see-through; `a` from 0 to 1.
pub fn fade(c: Color32, a: f32) -> Color32 {
    c.gamma_multiply(a)
}

pub fn rarity(r: Rarity) -> Color32 {
    match r {
        Rarity::Normal => hex(0xd0d3cf),
        Rarity::Magic => hex(0x9a9cff),
        Rarity::Rare => hex(0xf7ef7d),
        Rarity::Unique => hex(0xdd8748),
        Rarity::Gem => hex(0x3cc4ba),
        Rarity::Currency => hex(0xcdbf9d),
        Rarity::Other => INK,
    }
}

// ---- numbers and times ----

/// A number written the way the chosen language does, with at most `decimals` places.
pub fn fixed(v: f64, decimals: usize) -> String {
    let (group, point) = if en() { (',', '.') } else { ('.', ',') };
    let t = format!("{:.*}", decimals, v.abs());
    let (whole, part) = t.split_once('.').unwrap_or((&t, ""));
    let part = part.trim_end_matches('0');
    let mut out = String::new();
    for (i, c) in whole.chars().enumerate() {
        if i > 0 && (whole.len() - i) % 3 == 0 {
            out.push(group);
        }
        out.push(c);
    }
    if !part.is_empty() {
        out = format!("{out}{point}{part}");
    }
    if v < 0.0 && out.chars().any(|c| ('1'..='9').contains(&c)) { format!("-{out}") } else { out }
}

pub fn whole(v: f64) -> String {
    fixed(v, 0)
}

/// As many places as the size of the number deserves.
pub fn num(v: f64) -> String {
    match v.abs() {
        a if a > 0.0 && a < 0.005 => t("<0,01", "<0.01").into(),
        a if a >= 100.0 => fixed(v, 0),
        a if a >= 10.0 => fixed(v, 1),
        _ => fixed(v, 2),
    }
}

/// `num`, or a dash.
pub fn opt(v: Option<f64>) -> String {
    v.map_or("–".into(), num)
}

/// A price below one as whole numbers: pieces, and what they cost together.
fn share(v: f64) -> (f64, f64) {
    for p in 1..=20 {
        let (p, a) = (p as f64, (p as f64 * v).round());
        if a >= 1.0 && (a / (p * v) - 1.0).abs() <= 0.03 {
            return (p, a);
        }
    }
    ((1.0 / v).round(), 1.0)
}

fn pieces(p: f64, a: f64) -> String {
    tf!("{} tanesi {}", "{} for {}", whole(p), whole(a))
}

/// What one piece costs, never as a fraction of a coin: "4,99 ex", or "58 tanesi 1 div".
pub fn each(v: f64, unit: &str) -> String {
    if !(v > 0.0 && v < 1.0) {
        return format!("{} {unit}", num(v));
    }
    match share(v) {
        (1.0, a) => format!("{} {unit}", whole(a)),
        (p, a) => format!("{} {unit}", pieces(p, a)),
    }
}

/// The same for an offer of `amount` for `lot` pieces, to the coin.
pub fn rate(amount: f64, lot: f64, unit: &str) -> String {
    let v = amount / lot.max(1.0);
    if v >= 1.0 || amount.fract() != 0.0 || lot.fract() != 0.0 || amount < 1.0 {
        return each(v, unit);
    }
    let (mut a, mut b) = (amount as u64, lot as u64);
    while b > 0 {
        (a, b) = (b, a % b);
    }
    format!("{} {unit}", pieces(lot / a as f64, amount / a as f64))
}

/// A number small values do not vanish from: at least three digits that count.
pub fn exact(v: f64) -> String {
    if v > 0.0 && v < 0.1 { fixed(v, (2.0 - v.log10().floor()).min(9.0) as usize) } else { num(v) }
}

/// The one measure all offers for a stackable are read in, so that they can be told apart without dividing.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Measure {
    Div,
    Ex,
    /// Pieces for one exalted, where one piece costs next to nothing.
    PerEx,
}

impl Measure {
    /// The one that suits prices (divine) around this one.
    pub fn of(divine: f64, exalted: f64) -> Measure {
        match divine * exalted {
            _ if divine >= 1.0 || exalted <= 0.0 => Measure::Div,
            v if v >= 0.1 => Measure::Ex,
            _ => Measure::PerEx,
        }
    }

    pub fn head(self) -> &'static str {
        if self == Measure::PerEx { t("1 ex'e", "For 1 ex") } else { t("Tanesi", "Each") }
    }

    /// For a column headed so.
    pub fn say(self, divine: f64, exalted: f64) -> String {
        match self {
            Measure::Div => format!("{} div", exact(divine)),
            // Offers for something cheap lie close together.
            Measure::Ex if divine * exalted < 1.0 => format!("{} ex", fixed(divine * exalted, 3)),
            Measure::Ex => format!("{} ex", num(divine * exalted)),
            Measure::PerEx => num(1.0 / (divine * exalted).max(1e-9)),
        }
    }
}

/// One piece of a currency in the easiest unit, from its value in divine.
pub fn apiece(divine: f64, exalted: f64) -> String {
    match divine * exalted {
        _ if divine >= 1.0 || exalted <= 0.0 => each(divine, "div"),
        v if (0.1..1.0).contains(&v) => format!("{} ex", num(v)),
        v => each(v, "ex"),
    }
}

/// A sum in the units it is worth at least one of.
pub fn sums(divine: f64, exalted: f64, chaos: f64) -> Vec<String> {
    [(divine, "div"), (divine * exalted, "ex"), (divine * chaos, "c")].iter().filter(|(v, _)| *v >= 1.0).map(|(v, u)| format!("{} {u}", num(*v))).collect()
}

/// A market price in all three currencies.
pub fn rates(divine: f64, exalted: f64, chaos: f64, single: bool) -> String {
    if single {
        return sums(divine, exalted, chaos).join(" · ");
    }
    [each(divine * exalted, "ex"), each(divine, "div"), each(divine * chaos, "chaos")].join(" · ")
}

/// The big number and its unit for `stack` pieces worth `divine` together.
pub fn total(divine: f64, stack: u32, stackable: bool, exalted: f64) -> (String, &'static str) {
    let ex = divine * exalted;
    match ex {
        _ if divine >= 1.0 || exalted <= 0.0 => (num(divine), "div"),
        v if v >= 1.0 => (num(v), "ex"),
        v if stackable && stack <= 1 && v > 0.0 => match Measure::of(divine, exalted) {
            Measure::PerEx => (tf!("{} tanesi 1", "{} for 1", num(1.0 / v)), "ex"),
            _ => (num(v), "ex"),
        },
        _ if stackable => ("<1".into(), "ex"),
        v if v < 0.1 => (t("<0,1", "<0.1").into(), "ex"),
        v => (num(v), "ex"),
    }
}

/// A line of the market list: currency by the piece, uniques as they are.
pub fn market_price(e: &crate::price::Entry, d: &Live) -> String {
    if e.base.is_none() { apiece(e.divine, d.exalted) } else { price(Some(e.divine), d) }
}

/// The stand-in for the last whisperer, in the language shown. The program keeps `{son}`.
pub fn stand_in(line: &str) -> String {
    line.replace("{son}", t("{son}", "{last}"))
}

/// The easiest unit to read a value in.
pub fn price(divine: Option<f64>, d: &Live) -> String {
    match divine {
        None => "–".into(),
        Some(v) if v >= 1.0 => format!("{} div", num(v)),
        Some(v) => format!("{} ex", num(v * d.exalted)),
    }
}

/// "5 dk", from seconds.
pub fn since(s: u64) -> String {
    match s {
        0..60 => t("şimdi", "now").into(),
        60..3600 => tf!("{} dk", "{} min", s / 60),
        3600..86400 => tf!("{} sa", "{} h", s / 3600),
        _ => tf!("{} gün", "{} d", s / 86400),
    }
}

/// "1:02:33" or "4:05", from seconds.
pub fn clock(s: i64) -> String {
    let (h, m, s) = (s / 3600, s % 3600 / 60, s % 60);
    if h > 0 { format!("{h}:{m:02}:{s:02}") } else { format!("{m}:{s:02}") }
}

/// Unix time to the clock on the wall, in seconds since 1970.
pub fn to_local(unix: u64) -> i64 {
    let ahead = crate::window::local_time() - crate::app::unix_now() as i64;
    unix as i64 + (ahead as f64 / 900.0).round() as i64 * 900
}

/// Day, month from 1 and year of a local time.
pub fn day_of(local: i64) -> (i64, usize, i64) {
    let d = local.div_euclid(86400);
    let mut y = 1970 + d.div_euclid(366);
    while days(y + 1, 1, 1) <= d {
        y += 1;
    }
    let mut m = 1;
    while m < 12 && days(y, m + 1, 1) <= d {
        m += 1;
    }
    (d - days(y, m, 1) + 1, m as usize, y)
}

pub const MONTHS: [&str; 12] = ["Oca", "Şub", "Mar", "Nis", "May", "Haz", "Tem", "Ağu", "Eyl", "Eki", "Kas", "Ara"];

const MONTHS_EN: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];

/// Short name of month 1 to 12.
pub fn month(m: usize) -> &'static str {
    t(MONTHS[m - 1], MONTHS_EN[m - 1])
}

/// "14:05"
pub fn hour(local: i64) -> String {
    format!("{:02}:{:02}", local.rem_euclid(86400) / 3600, local.rem_euclid(3600) / 60)
}

/// "21 Ara"
pub fn day(local: i64) -> String {
    let (d, m, _) = day_of(local);
    format!("{d} {}", month(m))
}

/// "21 Ara 14:05"
pub fn when(local: i64) -> String {
    format!("{} {}", day(local), hour(local))
}

// ---- fonts and style ----

fn read_font(name: &str) -> Option<FontData> {
    let dir = std::env::var("WINDIR").unwrap_or("C:\\Windows".into());
    std::fs::read(format!("{dir}\\Fonts\\{name}")).ok().map(FontData::from_owned)
}

/// Whether the text needs the large East Asian fonts.
fn far(c: char) -> bool {
    matches!(c as u32, 0x0e00..=0x0e7f | 0x1100..=0x11ff | 0x2e80..=0x9fff | 0xac00..=0xd7ff | 0xf900..=0xfaff | 0xff00..=0xffef)
}

/// Loads fonts from Windows. `wide` adds the East Asian ones, which weigh tens of megabytes.
fn set_fonts(ctx: &Context, wide: bool) {
    let mut f = FontDefinitions::empty();
    let mut add = |file: &str| -> Option<String> {
        if !f.font_data.contains_key(file) {
            // These two sit high in their line; moved so words stand level with the signs beside them.
            let down = match file {
                "bahnschrift.ttf" => 0.09,
                "pala.ttf" => 0.12,
                _ => 0.0,
            };
            f.font_data.insert(file.into(), read_font(file)?.tweak(FontTweak { y_offset_factor: down, ..Default::default() }).into());
        }
        Some(file.into())
    };
    let mut list = |names: &[&str]| -> Vec<String> { names.iter().filter_map(|n| add(n)).collect() };
    let mut rest = vec!["segoeui.ttf", "seguisym.ttf", "tahoma.ttf"];
    if wide {
        rest.extend(["malgun.ttf", "msyh.ttc", "simsun.ttc", "LeelawUI.ttf"]);
    }
    let with = |first: &[&'static str]| [first, &rest[..]].concat();
    let body = list(&with(&["bahnschrift.ttf"]));
    let display = list(&with(&["pala.ttf", "cambria.ttc"]));
    let mono = list(&with(&["consola.ttf"]));
    f.families.insert(FontFamily::Proportional, body);
    f.families.insert(FontFamily::Monospace, mono);
    f.families.insert(FontFamily::Name("display".into()), display);
    ctx.set_fonts(f);
}

/// Loads the East Asian fonts the first time a player's name or a note needs them.
pub fn need_letters(ctx: &Context, text: &str) {
    let id = Id::new("genis yazi");
    if text.chars().any(far) && !ctx.data(|d| d.get_temp::<bool>(id).unwrap_or(false)) {
        ctx.data_mut(|d| d.insert_temp(id, true));
        set_fonts(ctx, true);
        ctx.request_repaint();
    }
}

pub fn body(size: f32) -> FontId {
    FontId::proportional(size)
}

/// The serif for headings and big numbers.
pub fn display(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("display".into()))
}

pub fn setup(ctx: &Context) {
    set_fonts(ctx, false);
    ctx.set_theme(Theme::Dark);
    ctx.style_mut_of(Theme::Dark, |s| {
        s.text_styles = [
            (TextStyle::Body, body(BODY)),
            (TextStyle::Button, body(13.5)),
            (TextStyle::Small, body(SMALL)),
            (TextStyle::Heading, display(19.0)),
            (TextStyle::Monospace, FontId::monospace(14.0)),
        ]
        .into();
        s.spacing.item_spacing = vec2(10.0, 7.0);
        s.spacing.button_padding = vec2(11.0, 5.0);
        s.spacing.interact_size = vec2(20.0, 27.0);
        s.spacing.combo_width = 60.0;
        s.spacing.combo_height = 420.0;
        s.spacing.scroll = style::ScrollStyle { bar_width: 8.0, floating: true, floating_allocated_width: 10.0, ..style::ScrollStyle::floating() };
        s.interaction.tooltip_delay = 0.05;
        s.interaction.show_tooltips_only_when_still = false;
        s.interaction.selectable_labels = false;
        s.animation_time = if crate::window::calm() { 0.0 } else { 0.1 };
        s.url_in_tooltip = false;
        let v = &mut s.visuals;
        v.override_text_color = None;
        v.panel_fill = VOID;
        v.window_fill = hex(0x0b0c0d);
        v.window_stroke = Stroke::new(1.0_f32, AXIS);
        v.window_corner_radius = 3.into();
        v.menu_corner_radius = 3.into();
        v.popup_shadow = epaint::Shadow { offset: [0, 6], blur: 24, spread: 0, color: Color32::from_black_alpha(150) };
        v.window_shadow = v.popup_shadow;
        v.extreme_bg_color = TILE;
        v.text_edit_bg_color = Some(TILE);
        v.selection.bg_fill = hex(0x4a3a17);
        v.selection.stroke = Stroke::new(1.0_f32, MOLTEN);
        v.text_cursor.stroke = Stroke::new(1.5_f32, MOLTEN);
        v.weak_text_color = Some(INK2);
        v.hyperlink_color = MOLTEN;
        let w = |fill: Color32, line: Color32, text: Color32| style::WidgetVisuals {
            bg_fill: fill,
            weak_bg_fill: fill,
            bg_stroke: Stroke::new(1.0_f32, line),
            corner_radius: 3.into(),
            fg_stroke: Stroke::new(1.0_f32, text),
            expansion: 0.0,
        };
        v.widgets.noninteractive = w(PANEL, LINE, INK);
        v.widgets.inactive = w(RAISED, EDGE, INK);
        v.widgets.hovered = w(RAISED, VERDIGRIS, INK);
        v.widgets.active = w(RAISED, MOLTEN, INK);
        v.widgets.open = w(RAISED, VERDIGRIS, INK);
    });
}

// ---- text ----

pub fn text(ui: &mut Ui, s: impl Into<String>, size: f32, c: Color32) -> Response {
    ui.label(RichText::new(s).font(body(size)).color(c))
}
/// Ordinary text.
pub fn say(ui: &mut Ui, s: impl Into<String>) -> Response {
    text(ui, s, BODY, INK)
}
/// Small and dim: explanations, units.
pub fn muted(ui: &mut Ui, s: impl Into<String>) -> Response {
    text(ui, s, SMALL, INK2)
}
/// Heading of a section.
pub fn h2(ui: &mut Ui, s: impl Into<String>) -> Response {
    ui.label(RichText::new(s).font(display(19.0)).color(INK))
}
/// Pieces of text in different colours that wrap as one paragraph.
pub fn mixed(ui: &mut Ui, parts: &[(&str, f32, Color32)]) -> Response {
    let mut job = LayoutJob::default();
    for (s, size, c) in parts {
        job.append(s, 0.0, TextFormat { font_id: body(*size), color: *c, valign: Align::Center, ..Default::default() });
    }
    ui.label(job)
}

/// One modifier line: tier, text and how good the roll is.
pub fn mod_line(ui: &mut Ui, m: &Mod) {
    let roll = m.roll.map_or(String::new(), |r| format!("  {}", percent(r * 100.0)));
    let tier = m.tier.as_ref().map_or(String::new(), |t| format!("{t}  "));
    let grade = m.tier.as_deref().and_then(|t| t.get(1..)).and_then(|t| t.parse().ok()).unwrap_or(9);
    mixed(ui, &[(&tier, SMALL, [MOLTEN, GOOD, GOOD, INK2][(grade as usize).clamp(1, 4) - 1]), (&m.text, 13.5, MODS), (&roll, SMALL, INK2)]);
}

/// A box in the corner of the eye: "çaldı", "yanında", "gizler".
pub fn badge(ui: &mut Ui, s: &str, good: bool) -> Response {
    let (fill, line, c) = if good { (hex(0x0e2016), hex(0x2c5a3d), GOOD) } else { (hex(0x2b1210), hex(0x6b2f29), hex(0xffb4aa)) };
    let g = ui.painter().layout_no_wrap(s.into(), body(TINY), c);
    let (r, resp) = ui.allocate_exact_size(g.size() + vec2(14.0, 4.0), Sense::hover());
    ui.painter().rect(r, 2.0, fill, Stroke::new(1.0_f32, line), StrokeKind::Inside);
    ui.painter().galley(r.center() - g.size() / 2.0, g, c);
    resp
}

// ---- things to press ----

struct Look {
    fill: Color32,
    line: Color32,
    ink: Color32,
}

/// Remembers what a widget says, so the trial driver can press it by name.
pub fn name(ui: &Ui, r: &Response, label: &str) {
    if cfg!(debug_assertions) {
        let entry = (label.to_string(), r.interact_rect, r.enabled());
        ui.ctx().data_mut(|d| d.get_temp_mut_or_default::<Vec<(String, Rect, bool)>>(Id::new("adlar")).push(entry));
    }
    let (on, label) = (r.enabled(), label.to_string());
    r.widget_info(|| WidgetInfo::labeled(WidgetType::Button, on, label.clone()));
}

fn press(ui: &mut Ui, label: &str, size: f32, pad: Vec2, radius: f32, look: impl Fn(bool) -> Look) -> Response {
    let g = ui.painter().layout_no_wrap(label.into(), body(size), Color32::PLACEHOLDER);
    let g = said(ui, label, g, size);
    let (r, resp) = ui.allocate_exact_size(vec2(g.1, g.0.size().y) + pad * 2.0, Sense::click());
    let g = g.0;
    name(ui, &resp, label);
    if ui.is_rect_visible(r) {
        let l = look(resp.hovered());
        let r = if resp.is_pointer_button_down_on() { r.translate(vec2(0.0, 1.0)) } else { r };
        ui.painter().rect(r, radius, l.fill, Stroke::new(1.0_f32, l.line), StrokeKind::Inside);
        ui.painter().galley(r.center() - g.size() / 2.0, g, l.ink);
        focus_ring(ui, &resp, r, radius);
    }
    hand(resp)
}

/// The pointing hand over things that can be pressed.
pub fn hand(r: Response) -> Response {
    if r.enabled() { r.on_hover_cursor(CursorIcon::PointingHand) } else { r }
}

pub fn focus_ring(ui: &Ui, resp: &Response, r: Rect, radius: f32) {
    if resp.has_focus() {
        ui.painter().rect_stroke(r.expand(2.0), radius + 2.0, Stroke::new(2.0_f32, MOLTEN), StrokeKind::Outside);
    }
}

pub fn btn(ui: &mut Ui, label: &str) -> Response {
    press(ui, label, 13.5, vec2(11.0, 5.0), 3.0, |h| Look { fill: RAISED, line: if h { VERDIGRIS } else { EDGE }, ink: INK })
}
/// The one golden button of a section.
pub fn main_btn(ui: &mut Ui, label: &str) -> Response {
    press(ui, label, 13.5, vec2(11.0, 5.0), 3.0, |h| {
        let c = if h { hex(0xffe6b8) } else { MOLTEN };
        Look { fill: c, line: c, ink: COAL }
    })
}
/// One of several choices. The chosen one is lit but not filled: solid gold is for the main button.
pub fn pill(ui: &mut Ui, label: &str, on: bool) -> Response {
    press(ui, label, 13.0, vec2(11.0, 3.0), 13.0, |h| match on {
        true => Look { fill: hex(0x2c2412), line: MOLTEN, ink: MOLTEN },
        false => Look { fill: Color32::TRANSPARENT, line: if h { VERDIGRIS } else { EDGE }, ink: if h { INK } else { INK2 } },
    })
}
/// A switch in a list row: green when `good`, else red.
pub fn mark(ui: &mut Ui, label: &str, on: bool, good: bool) -> Response {
    press(ui, label, SMALL, vec2(9.0, 2.5), 3.0, |h| match (on, good) {
        (true, true) => Look { fill: hex(0x173a24), line: GOOD, ink: hex(0xb6f3c7) },
        (true, false) => Look { fill: hex(0x4b1f1a), line: BAD, ink: hex(0xffb4aa) },
        _ => Look { fill: Color32::TRANSPARENT, line: EDGE, ink: if h { INK } else { INK2 } },
    })
}
/// Underlined small text.
pub fn link(ui: &mut Ui, label: &str) -> Response {
    let g = ui.painter().layout_no_wrap(label.into(), body(SMALL), Color32::PLACEHOLDER);
    let (g, wide) = said(ui, label, g, SMALL);
    let (r, resp) = ui.allocate_exact_size(vec2(wide, g.size().y + 6.0), Sense::click());
    name(ui, &resp, label);
    let c = if g.text() != label { GOOD } else if resp.hovered() { MOLTEN } else { INK2 };
    let at = r.left_top() + vec2(0.0, 3.0);
    ui.painter().hline(r.x_range(), at.y + g.size().y, Stroke::new(1.0_f32, if resp.hovered() { MOLTEN } else { AXIS }));
    ui.painter().galley(at, g, c);
    focus_ring(ui, &resp, r, 2.0);
    hand(resp)
}

/// A link that deletes only when pressed a second time within a few seconds.
pub fn erase(ui: &mut Ui) -> bool {
    let id = ui.next_auto_id().with("sil");
    let now = ui.input(|i| i.time);
    let asked = ui.data(|d| d.get_temp::<f64>(id)).is_some_and(|t| now - t < 4.0);
    if !link(ui, if asked { t("Emin misin? Sil", "Sure? Delete") } else { t("Sil", "Delete") }).clicked() {
        return false;
    }
    if asked {
        ui.data_mut(|d| d.remove::<f64>(id));
    } else {
        ui.data_mut(|d| d.insert_temp(id, now));
        ui.ctx().request_repaint_after(std::time::Duration::from_millis(4100));
    }
    asked
}

pub fn check(ui: &mut Ui, on: &mut bool, label: &str) -> Response {
    check_job(ui, on, label, LayoutJob::simple(label.into(), body(BODY), INK, 0.0))
}

/// A check box whose words come in several colours; `label` is its plain name.
pub fn check_job(ui: &mut Ui, on: &mut bool, label: &str, mut job: LayoutJob) -> Response {
    job.wrap.max_width = (ui.available_width() - 24.0).max(80.0);
    let g = ui.painter().layout_job(job);
    let gap = if label.is_empty() { 0.0 } else { 8.0 };
    let (r, mut resp) = ui.allocate_exact_size(vec2(16.0 + gap + g.size().x, g.size().y.max(18.0)), Sense::click());
    name(ui, &resp, label);
    if resp.clicked() {
        *on = !*on;
        resp.mark_changed();
    }
    let b = Rect::from_min_size(pos2(r.left(), r.top() + 1.0), Vec2::splat(16.0));
    let line = if *on { MOLTEN } else if resp.hovered() { VERDIGRIS } else { EDGE };
    ui.painter().rect(b, 3.0, if *on { MOLTEN } else { TILE }, Stroke::new(1.0_f32, line), StrokeKind::Inside);
    if *on {
        let p = |x: f32, y: f32| b.min + vec2(x, y);
        ui.painter().add(PathShape::line(vec![p(3.8, 8.3), p(6.8, 11.3), p(12.3, 4.9)], Stroke::new(2.0_f32, COAL)));
    }
    ui.painter().galley(pos2(b.right() + gap, r.center().y - g.size().y / 2.0), g, INK);
    focus_ring(ui, &resp, r, 2.0);
    hand(resp)
}

/// Choice from a list of values and their names. `true` if another one was picked.
pub fn combo<T: PartialEq + Clone>(ui: &mut Ui, id: impl std::hash::Hash, list: &[(T, &str)], value: &mut T) -> bool {
    let now = list.iter().find(|(v, _)| v == value).map_or("", |(_, t)| *t);
    let mut changed = false;
    // A box does not go to the next line by itself where one is full.
    if ui.layout().main_wrap() {
        let wide = ui.painter().layout_no_wrap(now.into(), TextStyle::Button.resolve(ui.style()), INK).size().x + 42.0;
        if ui.available_size_before_wrap().x < wide {
            ui.end_row();
        }
    }
    let r = ComboBox::from_id_salt(id).selected_text(now).show_ui(ui, |ui| {
        ui.style_mut().wrap_mode = Some(TextWrapMode::Extend);
        for (v, t) in list {
            let r = ui.selectable_label(v == value, *t);
            name(ui, &r, t);
            if r.clicked() && v != value {
                *value = v.clone();
                changed = true;
            }
        }
    });
    name(ui, &r.response, now);
    // A list whose box was scrolled away belongs to nothing any more.
    if r.inner.is_some() && !ui.is_rect_visible(r.response.rect) {
        Popup::close_all(ui.ctx());
    }
    changed
}

/// One line to type in. `width` 0 takes what is left.
pub fn field(ui: &mut Ui, value: &mut String, hint: &str, width: f32) -> Response {
    let width = if width > 0.0 { width.min(ui.available_width()) } else { ui.available_width() };
    let r = ui.add(TextEdit::singleline(value).hint_text(RichText::new(hint).color(INK2)).font(body(13.5)).margin(Margin::symmetric(10, 5)).desired_width(width - 20.0));
    name(ui, &r, hint);
    r
}

/// A number typed by hand; accepts a comma or a point, empty means none. `true` when it changed.
pub fn number(ui: &mut Ui, id: impl std::hash::Hash, value: &mut Option<f64>, width: f32) -> Response {
    let r = number_as(ui, id, value, width, "", false);
    name(ui, &r, "sayı");
    r
}

/// `quiet`: without its box until the mouse or the keyboard comes. `hint` stands in for an empty one.
pub fn number_as(ui: &mut Ui, id: impl std::hash::Hash, value: &mut Option<f64>, width: f32, hint: &str, quiet: bool) -> Response {
    let id = ui.make_persistent_id(id);
    let shown = value.map_or(String::new(), |v| crate::data::number_text(v, t(",", ".")));
    let mut t = ui.data(|d| d.get_temp::<String>(id)).unwrap_or(shown);
    let quiet = quiet && !ui.memory(|m| m.has_focus(id)) && !ui.ctx().read_response(id).is_some_and(|r| r.hovered());
    let ink = if quiet { INK2 } else { INK };
    let edit = TextEdit::singleline(&mut t).id(id).text_color(ink).hint_text(RichText::new(hint).font(body(13.5)).color(fade(INK2, 0.85)));
    let edit = if quiet { edit.background_color(Color32::TRANSPARENT) } else { edit };
    let old = ui.visuals().widgets.inactive.bg_stroke;
    if quiet {
        ui.visuals_mut().widgets.inactive.bg_stroke = Stroke::NONE;
    }
    let mut r = ui.add(edit.font(body(13.5)).margin(Margin::symmetric(7, 4)).horizontal_align(Align::Max).desired_width(width - 14.0));
    ui.visuals_mut().widgets.inactive.bg_stroke = old;
    if quiet && !(hint.is_empty() && value.is_none()) {
        // A thin line is all that says it can be changed.
        ui.painter().hline(r.rect.x_range().shrink(6.0), r.rect.bottom() - 4.0, Stroke::new(1.0_f32, AXIS));
    }
    let typed = r.changed();
    if r.has_focus() || r.lost_focus() {
        ui.data_mut(|d| d.insert_temp(id, t.clone()));
    }
    if r.gained_focus() {
        if let Some(mut s) = TextEdit::load_state(ui.ctx(), id) {
            s.cursor.set_char_range(Some(text::CCursorRange::two(text::CCursor::new(0), text::CCursor::new(t.chars().count()))));
            s.store(ui.ctx(), id);
        }
    }
    if !r.has_focus() {
        ui.data_mut(|d| d.remove::<String>(id));
    }
    r.flags.set(response::Flags::CHANGED, false);
    // The old number stays until a new one can be read, so say that this is none.
    let bad = !t.trim().is_empty() && crate::data::typed_number(&t).is_none() && r.has_focus();
    if bad {
        ui.painter().rect_stroke(r.rect, 3.0, Stroke::new(1.5_f32, BAD), StrokeKind::Inside);
    }
    ui.data_mut(|d| d.insert_temp(r.id.with("sayı değil"), bad));
    if r.lost_focus() && !t.trim().is_empty() && crate::data::typed_number(&t).is_none() {
        let now = ui.input(|i| i.time);
        ui.data_mut(|d| d.insert_temp(Id::new("okunmayan"), (r.id, t.trim().to_string(), now)));
    }
    if typed {
        let new = crate::data::typed_number(&t);
        if new != *value && (new.is_some() || t.trim().is_empty()) {
            *value = new;
            r.mark_changed();
        }
    }
    r
}

/// What was typed into a field for a number and could not be read as one, for some seconds after it was
/// left: the old number stands there again.
pub fn unread(ui: &Ui) -> Option<(Id, String)> {
    let (id, text, at) = ui.data(|d| d.get_temp::<(Id, String, f64)>(Id::new("okunmayan")))?;
    let left = at + TOLD - ui.input(|i| i.time);
    ui.ctx().request_repaint_after(std::time::Duration::from_secs_f64(left.max(0.0) + 0.05));
    (left > 0.0).then_some((id, text))
}

/// How long a word on something typed wrongly stays, in seconds.
pub const TOLD: f64 = 6.0;

/// Whether what stands in a field for a number is none.
pub fn no_number(ui: &Ui, r: &Response) -> bool {
    ui.data(|d| d.get_temp(r.id.with("sayı değil"))).unwrap_or(false)
}

/// Puts a text on the clipboard; the button says so for a moment.
pub fn copy_btn(ui: &mut Ui, label: &str, text: &str, golden: bool) -> Response {
    let id = ui.make_persistent_id(("kopya", label, text));
    let now = ui.input(|i| i.time);
    let left = ui.data(|d| d.get_temp::<f64>(id)).map_or(0.0, |t| t + COPIED - now);
    ui.data_mut(|d| d.insert_temp(Id::new("kopyalandı"), left > 0.0));
    let r = if golden { main_btn(ui, label) } else { link(ui, label) };
    ui.data_mut(|d| d.insert_temp(Id::new("kopyalandı"), false));
    if left > 0.0 {
        ui.ctx().request_repaint_after(std::time::Duration::from_secs_f64(left + 0.05));
    }
    if r.clicked() {
        ui.ctx().copy_text(text.into());
        ui.data_mut(|d| d.insert_temp(id, now));
        ui.ctx().request_repaint();
    }
    r
}

/// How long a button says that it copied, in seconds.
const COPIED: f64 = 2.5;

/// What a button says now and how wide it is: as wide as before while it says that it copied,
/// so that nothing beside it moves.
fn said(ui: &Ui, label: &str, own: std::sync::Arc<Galley>, size: f32) -> (std::sync::Arc<Galley>, f32) {
    let wide = own.size().x;
    if label.is_empty() || !ui.data(|d| d.get_temp::<bool>(Id::new("kopyalandı")).unwrap_or(false)) {
        return (own, wide);
    }
    let g = ui.painter().layout_no_wrap(t("Kopyalandı", "Copied").into(), body(size), Color32::PLACEHOLDER);
    let wide = wide.max(g.size().x);
    (g, wide)
}

/// A share as the language writes it: "%50", "50%".
pub fn percent(v: f64) -> String {
    tf!("%{}", "{}%", whole(v))
}

/// A change as the language writes it: "+%5", "−5%".
pub fn change(v: f64) -> String {
    format!("{}{}", if v.round() > 0.0 { "+" } else if v.round() < 0.0 { "−" } else { "" }, percent(v.abs()))
}

/// A small box that follows the hovered thing; the first line stands out.
pub fn tip(r: Response, lines: &[String]) -> Response {
    // Nothing under the search window may talk over it.
    if r.ctx.data(|d| d.get_temp::<bool>(Id::new("bul açık")).unwrap_or(false)) {
        return r;
    }
    r.on_hover_ui(|ui| {
        ui.spacing_mut().item_spacing.y = 2.0;
        ui.set_max_width(330.0);
        for (i, l) in lines.iter().filter(|l| !l.is_empty()).enumerate() {
            text(ui, l, 13.0, if i == 0 { INK } else { INK2 });
        }
    })
}

// ---- boxes ----

/// The outline of a plate with two corners cut off.
fn cut(r: Rect, c: f32) -> Vec<Pos2> {
    let c = c.min(r.height() / 2.0);
    vec![pos2(r.left() + c, r.top()), r.right_top(), pos2(r.right(), r.bottom() - c), pos2(r.right() - c, r.bottom()), r.left_bottom(), pos2(r.left(), r.top() + c)]
}

/// A carved plate behind some content, with a lit edge if a colour is given.
pub fn plaque<R>(ui: &mut Ui, margin: Margin, fill: Color32, edge: Option<Color32>, add: impl FnOnce(&mut Ui) -> R) -> R {
    let back = ui.painter().add(Shape::Noop);
    let out = Frame::new().inner_margin(margin).show(ui, |ui| {
        ui.set_width(ui.available_width());
        // Sections stand apart; inside them things are closer.
        ui.spacing_mut().item_spacing.y = ui.ctx().style().spacing.item_spacing.y;
        add(ui)
    });
    let r = out.response.rect;
    let corner = 11.0;
    if fill == Color32::TRANSPARENT && edge.is_none() {
        return out.inner;
    }
    let line = edge.map_or(LINE, |c| fade(c, 0.5));
    let mut all = vec![PathShape::convex_polygon(cut(r, corner), fill, Stroke::new(1.0_f32, line)).into()];
    if let Some(c) = edge {
        let bright = Stroke::new(2.0_f32, c);
        all.push(PathShape::line(vec![pos2(r.left(), r.top() + corner + 26.0), pos2(r.left(), r.top() + corner), pos2(r.left() + corner, r.top()), pos2(r.left() + corner + 58.0, r.top())], bright).into());
    } else {
        // A hint of light along the upper edge, as on worked metal.
        all.push(Shape::line_segment([pos2(r.left() + corner, r.top()), pos2(r.right(), r.top())], Stroke::new(1.0_f32, AXIS)));
    }
    ui.painter().set(back, Shape::Vec(all));
    out.inner
}

fn frame<R>(ui: &mut Ui, margin: Margin, edge: Option<Color32>, add: impl FnOnce(&mut Ui) -> R) -> R {
    plaque(ui, margin, PANEL, edge, add)
}

/// A panel with room around its content.
pub fn section<R>(ui: &mut Ui, add: impl FnOnce(&mut Ui) -> R) -> R {
    frame(ui, Margin::same(16), None, add)
}
/// A section with a coloured left edge.
pub fn edged<R>(ui: &mut Ui, edge: Color32, add: impl FnOnce(&mut Ui) -> R) -> R {
    frame(ui, Margin::same(16), Some(edge), add)
}
/// A panel whose table reaches the edges; put headings into `pad`.
pub fn list<R>(ui: &mut Ui, add: impl FnOnce(&mut Ui) -> R) -> R {
    frame(ui, Margin::same(1), None, |ui| {
        ui.spacing_mut().item_spacing.y = 0.0;
        add(ui)
    })
}
/// The heading part of a `list`.
pub fn pad<R>(ui: &mut Ui, add: impl FnOnce(&mut Ui) -> R) -> R {
    let gap = ui.ctx().style().spacing.item_spacing.y;
    Frame::new().inner_margin(Margin::symmetric(16, 12)).show(ui, |ui| {
        ui.spacing_mut().item_spacing.y = gap;
        ui.set_width(ui.available_width());
        add(ui)
    })
    .inner
}

/// Text in the middle of an empty place.
pub fn empty(ui: &mut Ui, s: &str) {
    Frame::new().inner_margin(Margin::symmetric(20, 26)).show(ui, |ui| {
        ui.vertical_centered(|ui| text(ui, s, BODY, INK2));
    });
}

/// Things side by side that wrap when there is no room.
pub fn row<R>(ui: &mut Ui, add: impl FnOnce(&mut Ui) -> R) -> R {
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = vec2(12.0, 8.0);
        add(ui)
    })
    .inner
}
/// Buttons close together that wrap when there is no room.
pub fn chips<R>(ui: &mut Ui, add: impl FnOnce(&mut Ui) -> R) -> R {
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
        add(ui)
    })
    .inner
}
/// One thing left, the others right (given from right to left); one below the other when `need` does not fit.
/// `add` is called with 0 for the left and 1 for the right side.
pub fn between(ui: &mut Ui, need: f32, mut add: impl FnMut(&mut Ui, usize)) {
    if ui.available_width() < need {
        ui.vertical(|ui| add(ui, 0));
        row(ui, |ui| add(ui, 1));
        return;
    }
    ui.horizontal(|ui| {
        add(ui, 0);
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| add(ui, 1));
    });
}
/// Columns with the given shares of the width, or one below the other when narrower than `need`.
/// `add` is called once per column with its number.
pub fn columns(ui: &mut Ui, shares: &[f32], need: f32, mut add: impl FnMut(&mut Ui, usize)) {
    let gap = 14.0;
    if ui.available_width() < need {
        ui.vertical(|ui| {
            ui.spacing_mut().item_spacing.y = gap;
            (0..shares.len()).for_each(|i| {
                ui.push_id(i, |ui| add(ui, i));
            });
        });
        return;
    }
    let room = ui.available_width() - gap * (shares.len() - 1) as f32;
    let sum: f32 = shares.iter().sum();
    let (mut x, top, mut bottom) = (ui.cursor().left(), ui.cursor().top(), ui.cursor().top());
    for (i, s) in shares.iter().enumerate() {
        let w = room * s / sum;
        let r = Rect::from_min_size(pos2(x, top), vec2(w, f32::INFINITY));
        let mut child = ui.new_child(UiBuilder::new().max_rect(r).layout(Layout::top_down(Align::Min)).id_salt(("sutun", i)));
        child.set_width(w);
        add(&mut child, i);
        bottom = bottom.max(child.min_rect().bottom());
        x += w + gap;
    }
    ui.allocate_rect(Rect::from_min_max(pos2(ui.cursor().left(), top), pos2(x - gap, bottom)), Sense::hover());
}

/// A big number above its name. The first of a row is larger and golden if `lead`.
pub fn tiles(ui: &mut Ui, lead: bool, all: &[(String, &str)]) {
    let per_row = if ui.available_width() < 105.0 * all.len() as f32 { all.len().div_ceil(2) } else { all.len() };
    for (n, part) in all.chunks(per_row).enumerate() {
        let w = ui.available_width() / per_row as f32;
        let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 58.0), Sense::hover());
        for (i, (v, name)) in part.iter().enumerate() {
            let x = r.left() + w * i as f32;
            let first = lead && i == 0 && n == 0;
            let (mut size, c) = if first { (36.0, MOLTEN) } else { (27.0, INK) };
            if i > 0 {
                ui.painter().vline(x, r.shrink(3.0).y_range(), Stroke::new(1.0_f32, LINE));
            }
            let left = x + if i > 0 { 14.0 } else { 0.0 };
            let mut g = ui.painter().layout_no_wrap(v.clone(), display(size), c);
            while g.size().x > w - 18.0 && size > 13.0 {
                size -= 2.0;
                g = ui.painter().layout_no_wrap(v.clone(), display(size), c);
            }
            ui.painter().galley(pos2(left, r.top() + 38.0 - g.size().y), g, c);
            ui.painter().text(pos2(left, r.top() + 40.0), Align2::LEFT_TOP, name, body(SMALL), INK2);
        }
    }
}

// ---- tables ----

/// Width of a column: fixed points, or a share of what is left.
#[derive(Clone, Copy)]
pub enum W {
    Pt(f32),
    Part(f32),
}

/// Column: width and whether it holds numbers (right aligned).
pub type Col = (W, bool);

pub struct Table {
    /// Left edge and width of every cell.
    cells: Vec<(f32, f32)>,
    cols: Vec<Col>,
}

impl Table {
    pub fn new(ui: &Ui, cols: &[Col]) -> Table {
        let (edge, gap) = (16.0, 14.0);
        let fixed: f32 = cols.iter().map(|c| if let W::Pt(w) = c.0 { w } else { 0.0 }).sum();
        let parts: f32 = cols.iter().map(|c| if let W::Part(w) = c.0 { w } else { 0.0 }).sum();
        let left = (ui.available_width() - 2.0 * edge - gap * (cols.len() - 1) as f32 - fixed).max(0.0);
        let mut x = edge;
        let cells = cols
            .iter()
            .map(|c| {
                let w = match c.0 {
                    W::Pt(w) => w,
                    W::Part(p) => left * p / parts,
                };
                let at = (x, w);
                x += w + gap;
                at
            })
            .collect();
        Table { cells, cols: cols.to_vec() }
    }

    /// Names of the columns, not pressable.
    pub fn head(&self, ui: &mut Ui, names: &[&str]) {
        self.row(ui, 30.0, false, |ui, i| {
            text(ui, names[i], 13.0, INK2);
        });
    }

    /// A row of fixed height. Cells outside the visible part of the page are not built.
    pub fn row(&self, ui: &mut Ui, height: f32, press: bool, add: impl FnMut(&mut Ui, usize)) -> Response {
        self.filled(ui, height, press, Color32::TRANSPARENT, add)
    }

    pub fn filled(&self, ui: &mut Ui, height: f32, press: bool, fill: Color32, mut add: impl FnMut(&mut Ui, usize)) -> Response {
        let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), height), if press { Sense::click() } else { Sense::hover() });
        if !ui.is_rect_visible(r) {
            return resp;
        }
        let fill = if press && resp.hovered() { RAISED } else { fill };
        ui.painter().rect_filled(r, 0.0, fill);
        ui.painter().hline(r.x_range(), r.top(), Stroke::new(1.0_f32, LINE));
        for (i, (x, w)) in self.cells.iter().enumerate() {
            let c = Rect::from_min_size(pos2(r.left() + x, r.top()), vec2(*w, height));
            let layout = if self.cols[i].1 { Layout::right_to_left(Align::Center) } else { Layout::left_to_right(Align::Center) };
            let mut cell = ui.new_child(UiBuilder::new().max_rect(c).layout(layout).id_salt((resp.id, i)));
            cell.style_mut().wrap_mode = Some(TextWrapMode::Truncate);
            cell.set_clip_rect(c.expand2(vec2(8.0, 0.0)).intersect(ui.clip_rect()));
            add(&mut cell, i);
        }
        if resp.has_focus() {
            ui.painter().rect_stroke(r.shrink(1.0), 0.0, Stroke::new(2.0_f32, MOLTEN), StrokeKind::Inside);
        }
        if press { hand(resp) } else { resp }
    }

    /// A row as tall as its content, which starts at the top and wraps.
    pub fn tall(&self, ui: &mut Ui, mut add: impl FnMut(&mut Ui, usize)) -> Rect {
        let top = ui.cursor().min;
        let (mut bottom, wide) = (top.y, ui.available_width());
        for (i, (x, w)) in self.cells.iter().enumerate() {
            let c = Rect::from_min_size(pos2(top.x + x, top.y + 7.0), vec2(*w, f32::INFINITY));
            let layout = Layout::top_down(if self.cols[i].1 { Align::Max } else { Align::Min });
            let mut cell = ui.new_child(UiBuilder::new().max_rect(c).layout(layout).id_salt(("uzun", i, ui.next_auto_id())));
            cell.set_width(*w);
            cell.spacing_mut().item_spacing.y = 3.0;
            add(&mut cell, i);
            bottom = bottom.max(cell.min_rect().bottom());
        }
        let r = Rect::from_min_max(top, pos2(top.x + wide, bottom + 7.0));
        ui.painter().hline(r.x_range(), r.top(), Stroke::new(1.0_f32, LINE));
        ui.allocate_rect(r, Sense::hover());
        r
    }
}

/// A line in a plain list: something left and something right, with a rule above.
pub fn zone(ui: &mut Ui, add: impl FnMut(&mut Ui, usize)) {
    let y = ui.cursor().top();
    ui.painter().hline(ui.available_rect_before_wrap().x_range(), y, Stroke::new(1.0_f32, LINE));
    sides(ui, vec2(8.0, 6.0), add);
}

/// Something left that wraps in what the right side leaves free, both level with each other.
pub fn sides(ui: &mut Ui, pad: Vec2, mut add: impl FnMut(&mut Ui, usize)) {
    let full = ui.available_rect_before_wrap();
    let full = Rect::from_min_max(full.min + pad, pos2(full.right() - pad.x, f32::INFINITY));
    let id = ui.id().with(("yanlar", ui.next_auto_id()));
    // Sizes of the last frame; the first one is drawn again at once.
    let old = ui.data(|d| d.get_temp::<(Vec2, f32)>(id)).unwrap_or((vec2(120.0, 18.0), 18.0));
    let high = old.0.y.max(old.1);
    let left = Rect::from_min_max(full.min + vec2(0.0, (high - old.1) / 2.0), pos2((full.right() - old.0.x - 12.0).max(full.left() + 60.0), f32::INFINITY));
    let mut l = ui.new_child(UiBuilder::new().max_rect(left).layout(Layout::top_down(Align::Min)).id_salt("sol"));
    add(&mut l, 0);
    let right = Rect::from_min_size(full.min + vec2(0.0, (high - old.0.y) / 2.0), vec2(full.width(), old.0.y));
    let mut r = ui.new_child(UiBuilder::new().max_rect(right).layout(Layout::right_to_left(Align::Center)).id_salt("sag"));
    add(&mut r, 1);
    let new = (r.min_size(), l.min_size().y);
    if (new.0 - old.0).abs().max_elem() > 0.5 || (new.1 - old.1).abs() > 0.5 {
        ui.data_mut(|d| d.insert_temp(id, new));
        ui.ctx().request_discard("sides");
    }
    ui.allocate_rect(Rect::from_min_size(full.min - pad, vec2(full.width(), new.0.y.max(new.1)) + pad * 2.0), Sense::hover());
}

// ---- drawing ----

/// Soft golden light around a round thing; `a` is its strength.
pub fn glow(p: &Painter, at: Pos2, r: f32, a: f32) {
    let ring = |r2: f32, a: f32| halo(p, at, r, r2, Color32::from_rgb(255, 184, 92).gamma_multiply(a));
    ring(r + 7.0, 0.42 * a);
    ring(r + 20.0, 0.20 * a);
}

/// Light that is strongest at `r0` and gone at `r1`.
pub fn halo(p: &Painter, c: Pos2, r0: f32, r1: f32, col: Color32) {
    let n = 48;
    let mut m = Mesh::default();
    for i in 0..n {
        let (s, k) = (i as f32 / n as f32 * std::f32::consts::TAU).sin_cos();
        let steps = [(r0, 1.0), (r0 + (r1 - r0) * 0.35, 0.42), (r1, 0.0)];
        for (r, a) in steps {
            m.vertices.push(Vertex { pos: c + vec2(k, s) * r, uv: WHITE_UV, color: col.gamma_multiply(a) });
        }
        let (a, b) = (i * 3, (i + 1) % n * 3);
        for j in 0..2 {
            m.add_triangle(a + j, a + j + 1, b + j);
            m.add_triangle(b + j, a + j + 1, b + j + 1);
        }
    }
    p.add(m);
}

/// The signs of the pages, drawn in a 24 by 24 box.
const GLYPHS: [(&str, &str); 25] = [
    ("agac", "M12 8a4 4 0 1 0 0 8a4 4 0 1 0 0-8 M12 8V3 M12 16v5 M8.5 10L4 7 M15.5 10L20 7 M8.5 14L4 17 M15.5 14l4.500 3"),
    ("stash", "M4 10h16v9H4z M4 10l2-5h12l2 5 M12 10v4 M10 14h4"),
    ("fiyat", "M10.500 4a6.500 6.500 0 1 0 0 13a6.500 6.500 0 1 0 0-13 M15.200 15.200L20.500 20.500 M10.500 7.500v6 M8.500 9h3a1 1 0 0 1 0 3h-2"),
    ("ara", "M12 4a6 6 0 1 0 0 12a6 6 0 1 0 0-12 M8 20h8 M9.500 16l-1.500 4 M14.500 16l1.500 4 M9 9l2.500-2"),
    ("kayit", "M4 6h16v12H4z M10 9.500l5 2.500-5 2.500z"),
    ("piyasa", "M4 19V5 M4 19h16 M7 15l4-5 3 3 5-7 M15.500 6H19v3.500"),
    ("ticaret", "M4 8.500h14l-3.500-3.500 M20 15.500H6l3.500 3.500"),
    ("harita", "M9 5l6 2.500 5-2.500v12.500l-5 2.500-6-2.500-5 2.500V7.500z M9 5v12.500 M15 7.500V20"),
    ("filtre", "M4 5h16l-6.500 7.500V20l-3-2v-5.500z"),
    ("regex", "M14.500 4.500v9 M10.600 6.700l7.800 4.600 M18.400 6.700l-7.800 4.600 M5 18.500h3"),
    ("modlar", "M5 6.500h14 M5 12h10 M5 17.500h6"),
    ("rehber", "M6 21V4 M6 5h11.500l-3 3.700 3 3.800H6"),
    ("notlar", "M19.500 4C11 5 7 11 5.500 20 M7.500 15.500c6 .5 10.500-4 12-11.500"),
    // What the wheels do.
    ("ev", "M4 12l8-7 8 7 M6.500 10v9h11v-9 M10.500 19v-5h3v5"),
    ("davet", "M10 5a3.500 3.500 0 1 0 0 7a3.500 3.500 0 1 0 0-7 M4 20c0-4 2.500-6 6-6 2 0 3.500 .6 4.500 1.800 M18 13v7 M14.500 16.500h7"),
    ("at", "M10 5a3.500 3.500 0 1 0 0 7a3.500 3.500 0 1 0 0-7 M4 20c0-4 2.500-6 6-6 2 0 3.500 .6 4.500 1.800 M14.500 16.500h7"),
    ("kalp", "M12 19.500L5 12.500c-3-3.500 1.500-9 7-4 5.500-5 10 .5 7 4z"),
    ("saat", "M12 4a8 8 0 1 0 0 16a8 8 0 1 0 0-16 M12 7.500v5l3.500 2"),
    ("ay", "M12 4a8 8 0 1 0 0 16a8 8 0 1 0 0-16 M7.500 12h9"),
    ("kapi", "M13 4H5v16h8 M10 12h10 M16.500 8.500L20 12l-3.500 3.500"),
    ("soz", "M4 5h16v11h-9l-4 4v-4H4z M8 9h8 M8 12h5"),
    ("buyutec", "M10.500 4a6.500 6.500 0 1 0 0 13a6.500 6.500 0 1 0 0-13 M15.200 15.200L20.500 20.500"),
    ("igne", "M9 4h6 M10 4v6l-3 4h10l-3-4V4 M12 14v7"),
    ("resim", "M4 5h16v14H4z M4 16l5-5 4 4 3-3 4 4 M15 9h.500"),
    ("ayarlar", "M4 8h9 M17 8h3 M4 16h3 M11 16h9 M15 6v4 M9 14v4"),
];

/// The lines of an SVG path, curves broken into short pieces.
fn trace(d: &str) -> Vec<Vec<Vec2>> {
    let mut nums: Vec<f32> = vec![];
    let mut out: Vec<Vec<Vec2>> = vec![];
    let mut at = Vec2::ZERO;
    let mut steps: Vec<(char, Vec<f32>)> = vec![];
    let mut cur = String::new();
    let flush = |cur: &mut String, nums: &mut Vec<f32>| {
        if let Ok(v) = cur.parse() {
            nums.push(v);
        }
        cur.clear();
    };
    let mut cmd = ' ';
    for c in d.chars() {
        if c.is_ascii_alphabetic() {
            flush(&mut cur, &mut nums);
            if cmd != ' ' {
                steps.push((cmd, std::mem::take(&mut nums)));
            }
            cmd = c;
        } else if c == ' ' || c == ',' || (c == '-' && !cur.is_empty()) || (c == '.' && cur.contains('.')) {
            flush(&mut cur, &mut nums);
            if c == '-' || c == '.' {
                cur.push(c);
            }
        } else {
            cur.push(c);
        }
    }
    flush(&mut cur, &mut nums);
    steps.push((cmd, nums));
    for (c, n) in steps {
        let rel = if c.is_ascii_lowercase() { 1.0 } else { 0.0 };
        match c.to_ascii_uppercase() {
            'M' => {
                at = at * rel + vec2(n[0], n[1]);
                out.push(vec![at]);
            }
            'L' => n.chunks(2).for_each(|p| {
                at = at * rel + vec2(p[0], p[1]);
                out.last_mut().unwrap().push(at);
            }),
            'H' | 'V' => {
                if c.eq_ignore_ascii_case(&'h') { at.x = at.x * rel + n[0] } else { at.y = at.y * rel + n[0] }
                out.last_mut().unwrap().push(at);
            }
            'C' => n.chunks(6).for_each(|p| {
                let o = at * rel;
                let [a, b, e] = [0, 2, 4].map(|i| o + vec2(p[i], p[i + 1]));
                for i in 1..=12 {
                    let t = i as f32 / 12.0;
                    let u = 1.0 - t;
                    out.last_mut().unwrap().push(at * (u * u * u) + a * (3.0 * u * u * t) + b * (3.0 * u * t * t) + e * (t * t * t));
                }
                at = e;
            }),
            // Only half circles are used: radius, then the end point.
            'A' => n.chunks(7).for_each(|p| {
                let end = at * rel + vec2(p[5], p[6]);
                let (mid, half) = ((at + end) / 2.0, (at - end) / 2.0);
                let turn = if p[4] == 0.0 { -1.0 } else { 1.0 };
                for i in 1..=16 {
                    let (s, k) = (std::f32::consts::PI * i as f32 / 16.0 * turn).sin_cos();
                    out.last_mut().unwrap().push(mid + vec2(half.x * k - half.y * s, half.x * s + half.y * k));
                }
                at = end;
            }),
            _ => {
                let l = out.last_mut().unwrap();
                l.push(l[0]);
                at = l[0];
            }
        }
    }
    out
}

fn traced(name: &str) -> Option<&'static Vec<Vec<Vec2>>> {
    static ALL: OnceLock<HashMap<&str, Vec<Vec<Vec2>>>> = OnceLock::new();
    ALL.get_or_init(|| GLYPHS.iter().map(|(n, d)| (*n, trace(d))).collect()).get(name)
}

/// Draws the sign of a page into a square around `c`.
pub fn glyph(p: &Painter, name: &str, c: Pos2, size: f32, col: Color32) {
    let k = size / 24.0;
    for l in traced(name).into_iter().flatten() {
        let pts: Vec<Pos2> = l.iter().map(|v| c + (*v - vec2(12.0, 12.0)) * k).collect();
        p.add(PathShape::line(pts, PathStroke::new((1.6 * k).max(1.2), col)));
    }
}

/// The program's own sign as pixels: the lit core of the tree.
pub fn app_icon(size: u32) -> Option<(Vec<u8>, u32)> {
    use tiny_skia::*;
    let mut pm = Pixmap::new(size, size)?;
    let k = size as f32 / 24.0;
    let fill = |pm: &mut Pixmap, r: f32, c: u32| {
        let mut paint = Paint { anti_alias: true, ..Default::default() };
        paint.set_color_rgba8((c >> 16) as u8, (c >> 8) as u8, c as u8, 255);
        if let Some(path) = PathBuilder::from_circle(12.0 * k, 12.0 * k, r * k) {
            pm.fill_path(&path, &paint, FillRule::Winding, Transform::identity(), None);
        }
    };
    fill(&mut pm, 12.0, 0xf0b45c);
    fill(&mut pm, 11.0, 0x140f06);
    let mut b = PathBuilder::new();
    for l in traced("agac")? {
        l.iter().enumerate().for_each(|(i, v)| {
            let v = (*v - vec2(12.0, 12.0)) * 0.78 + vec2(12.0, 12.0);
            if i == 0 { b.move_to(v.x * k, v.y * k) } else { b.line_to(v.x * k, v.y * k) }
        });
    }
    let mut paint = Paint { anti_alias: true, ..Default::default() };
    paint.set_color_rgba8(255, 216, 146, 255);
    pm.stroke_path(&b.finish()?, &paint, &tiny_skia::Stroke { width: 1.9 * k, ..Default::default() }, Transform::identity(), None);
    let px = pm.pixels().iter().flat_map(|p| {
        let c = p.demultiply();
        [c.red(), c.green(), c.blue(), c.alpha()]
    });
    Some((px.collect(), size))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn turkish_numbers() {
        let all = [(0.0, "0"), (0.001, "<0,01"), (0.5, "0,5"), (3.14159, "3,14"), (33.12, "33,1"), (304.4, "304"), (12345.6, "12.346"), (1234567.0, "1.234.567"), (-4.0, "-4")];
        for (v, t) in all {
            assert_eq!(num(v), t);
        }
        assert_eq!((clock(65), clock(3725), since(7200)), ("1:05".into(), "1:02:05".into(), "2 sa".into()));
    }

    #[test]
    fn dates() {
        for (y, m, d) in [(1970, 1, 1), (2024, 2, 29), (2026, 12, 31), (2027, 1, 1)] {
            assert_eq!(day_of(days(y, m, d) * 86400 + 5), (d, m as usize, y));
        }
        assert_eq!(when(days(2026, 12, 21) * 86400 + 14 * 3600 + 300), "21 Ara 14:05");
    }

    #[test]
    fn signs_stay_in_their_box() {
        for (n, d) in GLYPHS {
            let l = trace(d);
            assert!(!l.is_empty() && l.iter().flatten().all(|v| v.x > 1.0 && v.y > 1.0 && v.x < 23.0 && v.y < 23.0), "{n}: {l:?}");
        }
    }

    #[test]
    fn offers_share_one_measure() {
        let ex = |v: f64| v / 300.0;
        assert_eq!([4.55, 0.6, 1.0, 600.0].map(|v| Measure::of(ex(v), 300.0)), [Measure::Ex, Measure::Ex, Measure::Ex, Measure::Div]);
        assert_eq!([(3.0 / 5.0), (20.0 / 33.0), (4.0 / 7.0)].map(|v| Measure::PerEx.say(ex(v), 300.0)), ["1,67", "1,65", "1,75"]);
        assert_eq!([Measure::of(ex(0.09), 300.0), Measure::of(ex(0.1), 300.0)], [Measure::PerEx, Measure::Ex]);
        assert_eq!([Measure::Ex.say(ex(0.5), 300.0), Measure::Ex.say(ex(7.0 / 11.0), 300.0), apiece(ex(0.637), 300.0)], ["0,5 ex", "0,636 ex", "0,64 ex"]);
    }

    #[test]
    fn a_coin_is_never_split() {
        assert_eq!(each(0.0172, "div"), "58 tanesi 1 div");
        assert_eq!(each(0.61, "ex"), "5 tanesi 3 ex");
        assert_eq!((each(0.99, "ex").as_str(), each(4.99, "ex").as_str()), ("1 ex", "4,99 ex"));
        assert_eq!((rate(1.0, 58.0, "divine").as_str(), rate(6.0, 348.0, "divine").as_str()), ("58 tanesi 1 divine", "58 tanesi 1 divine"));
        assert_eq!(rate(499.0, 100.0, "exalted"), "4,99 exalted");
        assert_eq!([exact(1.0 / 303.6), exact(303.6), exact(0.0), exact(0.05)], ["0,00329", "304", "0", "0,05"]);
        assert_eq!((total(0.0001, 1, true, 300.0).0, total(0.0001, 5, true, 300.0).0), ("33,3 tanesi 1".into(), "<1".into()));
        assert_eq!(total(0.002, 1, true, 300.0).0, "0,6");
        assert_eq!(total(0.0001, 1, false, 300.0).0, "<0,1");
        assert_eq!(sums(0.5, 300.0, 30.0), ["150 ex", "15 c"]);
        assert_eq!(stand_in("/invite {son}"), "/invite {son}");
    }
}
