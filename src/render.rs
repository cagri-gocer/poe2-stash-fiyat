//! Katmanın çizimi: her eşyanın alt ve üst kenarına fiyatlar; birim harfle yazılır (e, c, d).

use crate::item::Rarity;
use crate::lang::t;
use crate::config::View;
use crate::layout::{self, Grid, Page, Screen};
use crate::price::Price;
use ab_glyph::{point, Font, FontVec, PxScale, ScaleFont};
use anyhow::{Context, Result};
use tiny_skia::{Color, Paint, Pixmap, Rect, Transform};

const WHITE: [u8; 3] = [245, 240, 228];
const GREY: [u8; 3] = [165, 160, 150];
const RED: [u8; 3] = [240, 110, 95];
const GOLD: [u8; 3] = [255, 208, 90];

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Cur {
    Exalted,
    Chaos,
    Divine,
}

impl Cur {
    fn letter(self) -> &'static str {
        ["e", "c", "d"][self as usize]
    }

    fn colour(self) -> [u8; 3] {
        [[255, 214, 120], [255, 160, 92], [225, 235, 255]][self as usize]
    }
}

#[derive(Clone, Copy, Debug)]
pub enum Label {
    Pending,
    Priced(Price),
    NoListing,
    Failed,
    /// Looks cheap, so the site was not asked.
    Skipped,
}

#[derive(Clone, Copy, Default)]
pub struct Rates {
    pub exalted: f64,
    pub chaos: f64,
}

impl Rates {
    fn of(&self, divine: f64, c: Cur) -> f64 {
        divine * [self.exalted, self.chaos, 1.0][c as usize]
    }

    /// The single most readable unit for a value.
    fn best(&self, divine: f64) -> Cur {
        if divine >= 1.0 {
            Cur::Divine
        } else if divine * self.chaos >= 1.0 && self.chaos < self.exalted {
            Cur::Chaos
        } else {
            Cur::Exalted
        }
    }
}

pub fn amount(v: f64) -> String {
    match v {
        v if v >= 9_950.0 => format!("{:.0}k", v / 1000.0),
        v if v >= 999.5 => format!("{:.1}k", v / 1000.0),
        v if v >= 9.95 => format!("{v:.0}"),
        v if v >= 0.995 => format!("{v:.1}").trim_end_matches(".0").to_string(),
        v if v >= 0.005 => format!("{v:.2}"),
        _ => "<0.01".into(),
    }
}

pub struct Renderer {
    font: FontVec,
}

/// Coloured piece of text.
pub type Span = (String, [u8; 3]);

impl Renderer {
    pub fn new() -> Result<Renderer> {
        let windir = std::env::var("WINDIR").unwrap_or_else(|_| "C:\\Windows".into());
        let font = ["seguisb.ttf", "segoeui.ttf", "arial.ttf"]
            .iter()
            .find_map(|f| std::fs::read(format!("{windir}\\Fonts\\{f}")).ok())
            .context(crate::lang::t("Segoe UI / Arial yazı tipi bulunamadı", "The Segoe UI / Arial font was not found"))?;
        Ok(Renderer { font: FontVec::try_from_vec(font)? })
    }

    fn text_width(&self, text: &str, px: f32) -> f32 {
        let f = self.font.as_scaled(PxScale::from(px));
        text.chars().map(|c| f.h_advance(f.glyph_id(c))).sum()
    }

    fn text(&self, pm: &mut Pixmap, text: &str, x: f32, y: f32, px: f32, rgb: [u8; 3]) {
        let f = self.font.as_scaled(PxScale::from(px));
        let (w, h) = (pm.width() as i32, pm.height() as i32);
        let mut pen = x;
        for c in text.chars() {
            let id = f.glyph_id(c);
            let glyph = id.with_scale_and_position(PxScale::from(px), point(pen, y + f.ascent()));
            pen += f.h_advance(id);
            let Some(outline) = self.font.outline_glyph(glyph) else { continue };
            let b = outline.px_bounds();
            let data = pm.data_mut();
            outline.draw(|gx, gy, cov| {
                let (px, py) = (b.min.x as i32 + gx as i32, b.min.y as i32 + gy as i32);
                if px < 0 || py < 0 || px >= w || py >= h {
                    return;
                }
                let i = ((py * w + px) * 4) as usize;
                let a = cov.clamp(0.0, 1.0);
                for k in 0..3 {
                    data[i + k] = (rgb[k] as f32 * a + data[i + k] as f32 * (1.0 - a)) as u8;
                }
                data[i + 3] = (255.0 * a + data[i + 3] as f32 * (1.0 - a)) as u8;
            });
        }
    }

    /// Draws the whole overlay for one tab at panel size.
    #[allow(clippy::too_many_arguments)]
    pub fn draw(
        &self,
        screen: &Screen,
        grid: &Grid,
        page: &Page,
        rates: Rates,
        view: View,
        status: &str,
        label: impl Fn(&crate::item::Item) -> Label,
    ) -> Option<Pixmap> {
        let panel = screen.canvas(grid);
        let mut pm = Pixmap::new(panel.w.max(1) as u32, panel.h.max(1) as u32)?;
        let k = screen.h as f32 / 1440.0;
        for p in &page.items {
            let Some(r) = layout::rect(screen, grid, page.kind, p.pos) else { continue };
            let counted = p.item.stack > 1 || p.item.rarity == Rarity::Currency;
            self.item(&mut pm, r, k, rates, view, label(&p.item), p.item.stack, counted);
        }
        let px = 17.0 * k;
        let w = self.text_width(status, px) + 16.0 * k;
        fill(&mut pm, [4.0 * k, 4.0 * k, w.min(panel.w as f32 - 8.0 * k), 25.0 * k], [0, 0, 0], 215);
        self.text(&mut pm, status, 12.0 * k, 4.0 * k, px, WHITE);
        Some(pm)
    }

    #[allow(clippy::too_many_arguments)]
    #[allow(clippy::too_many_arguments)]
    fn item(
        &self,
        pm: &mut Pixmap,
        r: [f32; 4],
        k: f32,
        rates: Rates,
        view: View,
        label: Label,
        stack: u32,
        counted: bool,
    ) {
        // Quad cells are half size and only have room for one number.
        let small = r[2] < 50.0 * k;
        let row = if small { 15.0 } else { 19.0 } * k;
        let price = match label {
            Label::Priced(p) => p,
            Label::Pending => return self.strip(pm, r, k, row, &[("…".into(), GREY)], false),
            Label::Skipped => return self.strip(pm, r, k, row, &[("?".into(), GREY)], false),
            Label::NoListing => return self.strip(pm, r, k, row, &[(crate::lang::t("ilan yok", "no offers").into(), GREY)], false),
            Label::Failed => return self.strip(pm, r, k, row, &[(crate::lang::t("hata", "error").into(), RED)], false),
        };
        let total = price.divine * stack as f64;
        let approx = if price.approx() { "~" } else { "" };
        let span = |c: Cur| (format!("{approx}{}{}", amount(rates.of(total, c)), c.letter()), c.colour());

        // A frame around every item shows which prices belong together.
        let (t, colour, alpha) = if total >= 1.0 { (1.5, GOLD, 200) } else { (1.0, GREY, 110) };
        let t = (t * k).max(1.0);
        let [x, y, w, h] = r;
        for edge in [[x, y, w, t], [x, y + h - t, w, t], [x, y, t, h], [x + w - t, y, t, h]] {
            fill(pm, edge, colour, alpha);
        }
        if small || view == View::Tek {
            self.strip(pm, r, k, row, &[span(rates.best(total))], false);
        } else {
            // The game prints the stack size in the top left corner; keep it readable.
            let count = if counted { (6.0 + 11.0 * stack.to_string().len() as f32) * k } else { 0.0 };
            let beside = [r[0] + count, r[1], r[2] - count, r[3]];
            self.strip(pm, beside, k, row, &[span(Cur::Divine)], true);
            self.strip(pm, r, k, row, &[span(Cur::Exalted), span(Cur::Chaos)], false);
        }
    }

    /// Full-width band flush with the item's top or bottom edge. Several spans share one line,
    /// shrinking a little if needed; if they still do not fit they are stacked.
    fn strip(&self, pm: &mut Pixmap, r: [f32; 4], k: f32, row: f32, spans: &[Span], top: bool) {
        let (pad, gap) = (2.0 * k, 5.0 * k);
        let room = r[2] - 2.0 * pad;
        let width = |px: f32, s: &[Span]| {
            s.iter().map(|(t, _)| self.text_width(t, px)).sum::<f32>() + gap * (s.len() as f32 - 1.0)
        };
        let fit = |s: &[Span]| row.min(row * room / width(row, s));
        let mut lines = vec![spans];
        if spans.len() > 1 && fit(spans) < row * 0.72 {
            lines = spans.chunks(1).collect();
        }
        let h = row * lines.len() as f32;
        let mut y = if top { r[1] } else { r[1] + r[3] - h };
        fill(pm, [r[0], y, r[2], h], [8, 6, 4], 205);
        for line in lines {
            let px = fit(line);
            let mut x = r[0] + (r[2] - width(px, line)) / 2.0;
            for (text, colour) in line {
                self.text(pm, text, x, y + (row - px * 1.22) / 2.0, px, *colour);
                x += self.text_width(text, px) + gap;
            }
            y += row;
        }
    }
}

/// One line of a card: text on the left, more on the right.
pub struct Line {
    pub left: Vec<Span>,
    pub right: Vec<Span>,
    pub size: f32,
    /// Draw a thin rule above this line.
    pub rule: bool,
}

impl Line {
    pub fn new(text: impl Into<String>, colour: [u8; 3], size: f32) -> Line {
        Line { left: vec![(text.into(), colour)], right: vec![], size, rule: false }
    }

    fn and(mut self, text: impl Into<String>, colour: [u8; 3]) -> Line {
        self.right.push((text.into(), colour));
        self
    }

    fn ruled(self) -> Line {
        Line { rule: true, ..self }
    }
}

pub fn rarity_colour(r: Rarity) -> [u8; 3] {
    match r {
        Rarity::Magic => [136, 136, 255],
        Rarity::Rare => [255, 255, 119],
        Rarity::Unique => [214, 124, 60],
        Rarity::Gem => [47, 179, 171],
        Rarity::Currency => [200, 184, 148],
        _ => [220, 220, 220],
    }
}

/// Contents of the strip: running map, pace of this sitting and the divine rate.
pub fn map_strip(map: Option<(&str, i64)>, (maps, secs): (usize, i64), exalted: f64) -> Vec<Span> {
    let mut out = match map {
        Some((name, s)) => vec![(format!("{name}  "), WHITE), (format!("{}:{:02}", s / 60, s % 60), GOLD)],
        None => vec![(crate::lang::t("haritada değilsin", "not in a map").into(), GREY)],
    };
    if maps > 0 {
        out.push((tf!("    {maps} harita", "    {maps} maps"), WHITE));
        // The pace means little before a few minutes have passed.
        if secs > 300 {
            out.push((tf!("  {:.0}/saat", "  {:.0}/hour", maps as f64 * 3600.0 / secs as f64), GREY));
        }
    }
    if exalted > 0.0 {
        out.push((format!("    1 div = {exalted:.0} ex"), GREY));
    }
    out
}

/// The short answer to a price check.
/// What the item itself tells, before anyone was asked for a price.
fn item_lines(i: &crate::item::Item) -> Vec<Line> {
    let mut out = vec![Line::new(i.label(), rarity_colour(i.rarity), 21.0)];
    if i.label() != i.base {
        out.push(Line::new(i.base.clone(), GREY, 15.0));
    }
    if i.item_level > 0 {
        out[0].right.push((format!("ilvl {}", i.item_level), GREY));
    }
    if let Some([p, e, ch]) = i.dps() {
        out.push(Line::new(format!("{:.0} DPS", p + e + ch), WHITE, 16.0).and(tf!("fiziksel {p:.0} · elemental {e:.0}", "physical {p:.0} · elemental {e:.0}"), GREY));
    }
    for m in i.mods.iter().filter(|m| m.tier.is_some()).take(8) {
        let tier = m.tier.as_deref().unwrap_or("");
        let colour = match tier.get(1..) {
            Some("1") => GOLD,
            Some("2" | "3") => [170, 220, 150],
            _ => GREY,
        };
        let mut l = Line::new(format!("{tier}  "), colour, 15.0);
        l.left.push((m.text.clone(), WHITE));
        if let Some(q) = m.roll {
            l = l.and(tf!("%{:.0}", "{:.0}%", q * 100.0), if q >= 0.8 { [170, 220, 150] } else { GREY });
        }
        out.push(l);
    }
    out
}

/// The card from the key press until the price search takes over; `doing` is what the program is busy with.
pub fn waiting_card(i: &crate::item::Item, doing: Option<&str>) -> Vec<Line> {
    let mut out = item_lines(i);
    out.push(Line::new(t("Fiyatına bakılacak…", "Price coming up…"), GREY, 18.0).ruled());
    out.extend(doing.map(|d| Line::new(d, GREY, 15.0)));
    out
}

pub fn check_card(c: &crate::check::Check, r: Rates, key: &str, doing: Option<&str>) -> Vec<Line> {
    let i = &c.item;
    let mut out = item_lines(i);
    // The warning is what decides whether to open a map, so it stands right under the name.
    let at = out.iter().position(|l| !l.left[0].0.is_empty() && l.size < 21.0).unwrap_or(out.len()).min(1 + usize::from(i.label() != i.base));
    if !c.warnings.is_empty() {
        let warn = c.warnings.iter().map(|w| Line::new(tf!("İSTEMİYORSUN  {w}", "UNWANTED  {w}"), RED, 17.0));
        out.splice(at..at, warn.collect::<Vec<_>>());
    } else if c.watched {
        out.insert(at, Line::new(t("Temiz: istemediğin mod yok", "Clean: no unwanted modifier"), [150, 226, 170], 16.0));
    }
    match c.best() {
        Some(p) => {
            let one = p.divine * i.stack as f64;
            let approx = if p.approx() { "~" } else { "" };
            out.push(
                Line::new(format!("{approx}{} div", amount(one)), GOLD, 26.0)
                    .and(format!("{} ex · {} c", amount(one * r.exalted), amount(one * r.chaos)), WHITE)
                    .ruled(),
            );
            if i.stack > 1 {
                out.push(Line::new(tf!("{} adet, tanesi {} ex", "{} pieces, {} ex each", i.stack, amount(p.divine * r.exalted)), GREY, 15.0));
            }
        }
        None if c.busy => {
            out.push(Line::new(t("Benzer ilanlar aranıyor…", "Looking for similar listings…"), GREY, 18.0).ruled());
            out.extend(doing.map(|d| Line::new(d, GREY, 15.0)));
        }
        None => out.push(Line::new(c.error.clone().unwrap_or(t("Benzer ilan bulunamadı", "Nothing similar for sale").into()), RED, 16.0).ruled()),
    }
    if let Some(x) = c.span() {
        use crate::check::Trust;
        let (word, colour) = match x.trust {
            Trust::High => (t("güvenilir", "reliable"), [150, 226, 170]),
            Trust::Some => (t("idare eder", "fair"), GOLD),
            Trust::Low => (t("zayıf tahmin", "weak guess"), [255, 176, 120]),
        };
        let range = tf!("{} – {} ex · {} ilandan {}", "{} – {} ex · {3} of {2} listings", amount(x.low * r.exalted), amount(x.high * r.exalted), c.total, x.used);
        out.push(Line::new(range, GREY, 15.0).and(word, colour));
        if c.loosened {
            out.push(Line::new(t("Tam benzeri yok, daha gevşek arandı", "No exact match, searched more loosely"), GREY, 15.0));
        }
    } else if c.market.is_some() && !c.busy {
        out.push(Line::new(t("piyasa fiyatı (poe.ninja)", "market price (poe.ninja)"), GREY, 15.0));
    }
    if let Some(f) = c.filter.as_ref().filter(|f| !f.sonuc.shown) {
        out.push(Line::new(tf!("Filtren bunu gizliyor ({})", "Your filter hides this ({})", f.dosya), [255, 176, 120], 15.0));
    }
    out.push(Line::new(tf!("Ayrıntılar pencerede ({key})", "Details in the window ({key})"), [120, 115, 105], 13.0));
    out
}

impl Renderer {
    /// A box just large enough for its lines.
    pub fn card(&self, lines: &[Line], k: f32) -> Option<Pixmap> {
        let width = |s: &[Span], px: f32| s.iter().map(|(t, _)| self.text_width(t, px)).sum::<f32>();
        let (pad, gap) = (14.0 * k, 24.0 * k);
        let room = 620.0 * k;
        // A long modifier shrinks rather than widening the card without end.
        let size = |l: &Line| {
            let px = l.size * k;
            let w = width(&l.left, px) + if l.right.is_empty() { 0.0 } else { gap + width(&l.right, px) };
            px * (room / w).min(1.0)
        };
        let full = |l: &Line| width(&l.left, size(l)) + if l.right.is_empty() { 0.0 } else { gap + width(&l.right, size(l)) };
        let w = lines.iter().map(full).fold(240.0 * k, f32::max) + 2.0 * pad;
        let row = |l: &Line| l.size * k * 1.36 + if l.rule { 12.0 * k } else { 0.0 };
        let h = lines.iter().map(row).sum::<f32>() + 2.0 * pad * 0.8;
        let mut pm = Pixmap::new(w.ceil() as u32, h.ceil() as u32)?;
        let edge = (1.5 * k).max(1.0);
        fill(&mut pm, [0.0, 0.0, w.ceil(), h.ceil()], [96, 152, 139], 255);
        fill(&mut pm, [edge, edge, w.ceil() - 2.0 * edge, h.ceil() - 2.0 * edge], [9, 19, 20], 255);
        let mut y = pad * 0.8;
        for l in lines {
            if l.rule {
                fill(&mut pm, [pad, y + 5.0 * k, w - 2.0 * pad, edge], [46, 78, 74], 255);
                y += 12.0 * k;
            }
            let px = size(l);
            let mut x = pad;
            for (t, c) in &l.left {
                self.text(&mut pm, t, x, y, px, *c);
                x += self.text_width(t, px);
            }
            let mut x = w - pad - width(&l.right, px);
            for (t, c) in &l.right {
                self.text(&mut pm, t, x, y, px, *c);
                x += self.text_width(t, px);
            }
            y += l.size * k * 1.36;
        }
        Some(pm)
    }

    /// One line of facts over the game.
    pub fn hud(&self, spans: &[Span], k: f32) -> Option<Pixmap> {
        let (px, pad, h) = (17.0 * k, 14.0 * k, (28.0 * k).ceil());
        let w = (spans.iter().map(|(t, _)| self.text_width(t, px)).sum::<f32>() + 2.0 * pad).ceil();
        let mut pm = Pixmap::new(w as u32, h as u32)?;
        fill(&mut pm, [0.0, 0.0, w, h], [9, 19, 20], 205);
        fill(&mut pm, [0.0, h - (1.5 * k).max(1.0), w, (1.5 * k).max(1.0)], [96, 152, 139], 255);
        let mut x = pad;
        for (t, c) in spans {
            self.text(&mut pm, t, x, 2.0 * k, px, *c);
            x += self.text_width(t, px);
        }
        Some(pm)
    }

    /// Frames one place of a stash tab.
    pub fn frame(&self, screen: &Screen, grid: &Grid, r: [f32; 4], text: &str) -> Option<Pixmap> {
        let panel = screen.canvas(grid);
        let mut pm = Pixmap::new(panel.w.max(1) as u32, panel.h.max(1) as u32)?;
        let k = screen.h as f32 / 1440.0;
        let t = 4.0 * k;
        let [x, y, w, h] = r;
        for e in [[x - t, y - t, w + 2.0 * t, t], [x - t, y + h, w + 2.0 * t, t], [x - t, y, t, h], [x + w, y, t, h]] {
            fill(&mut pm, e, [90, 230, 110], 255);
        }
        let px = 17.0 * k;
        fill(&mut pm, [4.0 * k, 4.0 * k, (self.text_width(text, px) + 16.0 * k).min(panel.w as f32 - 8.0 * k), 25.0 * k], [0, 0, 0], 215);
        self.text(&mut pm, text, 12.0 * k, 4.0 * k, px, [150, 240, 160]);
        Some(pm)
    }
}

fn fill(pm: &mut Pixmap, [x, y, w, h]: [f32; 4], [r, g, b]: [u8; 3], a: u8) {
    // Only the part on the canvas: the drawing library does not like what reaches over its edge.
    let (right, bottom) = ((x + w).min(pm.width() as f32), (y + h).min(pm.height() as f32));
    let (x, y) = (x.max(0.0), y.max(0.0));
    let (w, h) = (right - x, bottom - y);
    if w <= 0.0 || h <= 0.0 {
        return;
    }
    if let Some(rect) = Rect::from_xywh(x, y, w, h) {
        let mut paint = Paint::default();
        paint.set_color(Color::from_rgba8(r, g, b, a));
        pm.fill_rect(rect, &paint, Transform::identity(), None);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn frame_and_message() {
        let r = Renderer::new().unwrap();
        let screen = Screen { x: 0, y: 0, w: 2560, h: 1440 };
        let pm = r.frame(&screen, &screen.grid(false, &Default::default()), [300.0, 400.0, 53.0, 106.0], "Pre2 · 5. sütun, 9. satır").unwrap();
        // The border is drawn around the item, never over it.
        assert!(pm.pixel(298, 450).unwrap().alpha() == 255 && pm.pixel(320, 450).unwrap().alpha() == 0);
        let lines: Vec<Line> = ["Ayşe almak istiyor", "Çığ"].iter().map(|t| Line::new(t.to_string(), [255, 255, 255], 18.0)).collect();
        let (small, big) = (r.card(&lines, 0.75).unwrap(), r.card(&lines, 1.0).unwrap());
        assert!(small.width() < big.width() && big.pixel(big.width() / 2, 3).unwrap().alpha() > 0);
        if let Some(d) = std::env::var_os("STASH_PNG").map(std::path::PathBuf::from) {
            pm.save_png(d.join("cerceve.png")).unwrap();
            big.save_png(d.join("bildirim.png")).unwrap();
            r.hud(&map_strip(Some(("Forge", 83)), (12, 1790), 304.0), 1.0).unwrap().save_png(d.join("serit.png")).unwrap();
        }
    }

    #[test]
    fn shapes_may_reach_over_the_edge() {
        let mut pm = Pixmap::new(40, 40).unwrap();
        for v in [-60.3, -7.6, -0.4, 0.0, 33.7, 39.9, 55.0] {
            for s in [0.2, 1.0, 7.7, 200.0] {
                fill(&mut pm, [v, 3.3, s, 5.5], [255; 3], 255);
                fill(&mut pm, [3.3, v, 5.5, s], [255; 3], 255);
                fill(&mut pm, [v, v, s, s], [255; 3], 255);
            }
        }
        assert_eq!(pm.pixel(39, 39).unwrap().alpha(), 255);
    }

    #[test]
    fn amounts() {
        for (v, s) in [(0.001, "<0.01"), (0.034, "0.03"), (1.0, "1"), (1.25, "1.2"), (12.4, "12"), (1234.0, "1.2k"), (20190.0, "20k")] {
            assert_eq!(amount(v), s, "{v}");
        }
    }

    #[test]
    fn best_unit() {
        let r = Rates { exalted: 200.0, chaos: 30.0 };
        assert_eq!(r.best(2.0), Cur::Divine);
        assert_eq!(r.best(0.1), Cur::Chaos);
        assert_eq!(r.best(0.01), Cur::Exalted);
    }
}
