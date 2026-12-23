//! Fiyat bak: tek eşyanın değeri, benzer ilanlar ve düzenlenebilir arama.

use super::kit::*;
use super::{ago, images, Live, Ui, View};
use crate::actions;
use crate::check::{self, Check, Listing, Options, Preset, Row, Trust};
use crate::filter::{Level, Verdict};
use crate::item::{Mod, Rarity};
use crate::lang::t;
use crate::price::Price;
use crate::render::Rates;
use egui::epaint::{Mesh, PathShape, RectShape, Vertex, WHITE_UV};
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

const CORRUPT: [(&str, &str, &str); 3] = [("", "Fark etmez", "Either"), ("hayir", "Hayır", "No"), ("evet", "Evet", "Yes")];
/// How a listing can be bought, as the site names it.
pub const SALE: [(&str, &str, &str); 5] = [
    ("securable", "Anında satın al", "Instant buyout"),
    ("available", "Anında ya da yüz yüze", "Instant or in person"),
    ("onlineleague", "Yüz yüze, ligde çevrimiçi", "In person, online in league"),
    ("online", "Yüz yüze, çevrimiçi", "In person, online"),
    ("any", "Hepsi", "Any"),
];

/// A list to choose from in the language shown.
pub fn choices(list: &[(&'static str, &'static str, &'static str)]) -> Vec<(String, &'static str)> {
    list.iter().map(|(v, tr, en)| (v.to_string(), t(tr, en))).collect()
}

/// The price to go by: listings when there are enough of them, else the market.
fn best(c: &Check) -> Option<Price> {
    c.best()
}

/// What offers are measured in: as the price shown, or as the middle one of them.
pub fn measure(c: &Check, exalted: f64) -> Measure {
    let mut all: Vec<f64> = c.listings.iter().filter_map(|l| l.divine).collect();
    all.sort_by(f64::total_cmp);
    Measure::of(c.best().map(|b| b.divine).or(all.get(all.len() / 2).copied()).unwrap_or(1.0), exalted)
}

/// Whether it is sold by the piece.
pub fn stackable(c: &Check) -> bool {
    c.bulk.is_some() || c.item.rarity == Rarity::Currency
}

/// One piece in the easiest unit.
pub fn single(c: &Check, divine: f64, exalted: f64) -> String {
    if stackable(c) || c.item.stack > 1 {
        return apiece(divine, exalted);
    }
    let (n, unit) = total(divine, 1, false, exalted);
    format!("{n} {unit}")
}

/// How far to trust the estimate. The word is about the guess, not about the price.
pub fn trust(c: &Check) -> (&'static str, Color32) {
    if c.by_market() {
        return (t("poe.ninja kuru", "poe.ninja rate"), INK2);
    }
    match c.span().map(|s| s.trust) {
        Some(Trust::High) => (t("güven: yüksek", "confidence: high"), GOOD),
        Some(Trust::Some) => (t("güven: orta", "confidence: medium"), MOLTEN),
        Some(Trust::Low) => (t("güven: düşük", "confidence: low"), AMBER),
        None if c.market.is_some() => (t("piyasa fiyatı", "market price"), INK2),
        None => ("", INK2),
    }
}

/// "çoğu 30–61 ex"; for what is sold by the piece who asks it, and that it is for one.
pub fn range(c: &Check, exalted: f64) -> Option<String> {
    let s = c.span()?;
    let k = if s.low >= 1.0 || exalted <= 0.0 { 1.0 } else { exalted };
    let unit = if k == 1.0 { "div" } else { "ex" };
    let about = |v: f64| if v >= 10.0 { whole(v) } else { num(v) };
    let between = |a: String, b: String| if a == b { a } else { format!("{a}–{b}") };
    let (low, high) = (s.low * k, s.high * k);
    Some(if !stackable(c) && c.item.stack <= 1 {
        tf!("çoğu {} {unit}", "most {} {unit}", between(about(low), about(high)))
    } else if low >= 0.1 && c.by_market() && c.best().is_some_and(|b| s.high < b.divine * 0.7) {
        // The big number is what the in-game exchange pays, not what these sellers want.
        tf!("Satıcıların çoğu yalnızca {} {unit} istiyor (tanesi)", "Most sellers ask only {} {unit} each", between(about(low), about(high)))
    } else if low >= 0.1 {
        tf!("Satıcıların çoğu {} {unit} istiyor (tanesi)", "Most sellers ask {} {unit} each", between(about(low), about(high)))
    } else {
        let count = |v: f64| if v >= 10.0 { whole(v) } else { fixed(v, 1) };
        tf!("Satıcıların çoğu 1 {unit}'e {} tane veriyor", "Most sellers give {} for 1 {unit}", between(count(1.0 / high), count(1.0 / low)))
    })
}

/// "çabuk satmak için 24 ex": the price for who will not wait, where it differs from the one asked otherwise.
pub fn rush(c: &Check, rates: Rates) -> Option<String> {
    let price = match c.quick_note(rates) {
        Some(n) => format!("{} {}", whole(n.amount as f64), coin(n.currency)),
        // Worth less than any note can say, or sold in stacks.
        None if c.note(rates, true).is_none() => single(c, c.quick().filter(|q| c.best().is_none_or(|b| q.0 < b.divine))?.0, rates.exalted),
        None => return None,
    };
    Some(tf!("çabuk satmak için {price}", "{price} to sell fast"))
}

fn coin(currency: &str) -> &'static str {
    if currency == "divine" { "div" } else { "ex" }
}

/// The big number with its unit: what to ask for an item, the rate of one piece for what comes in stacks.
pub fn asking(c: &Check, rates: Rates) -> Option<(String, &'static str)> {
    let best = c.best()?.divine;
    if stackable(c) || c.item.stack > 1 {
        return Some(total(best, 1, true, rates.exalted));
    }
    // The same number as in the note.
    Some(c.note(rates, true).map_or_else(|| total(best, 1, false, rates.exalted), |n| (whole(n.amount as f64), coin(n.currency))))
}

/// What the big number leaves to say: the whole stack, and the sum in another coin.
pub fn beside(c: &Check, rates: Rates, unit: &str) -> Vec<String> {
    let Some(b) = c.best() else { return vec![] };
    let stack = c.item.stack.max(1);
    let all = sums(b.divine * stack as f64, rates.exalted, rates.chaos);
    if stack > 1 {
        let first = all.first().cloned().unwrap_or_else(|| t("1 ex'ten az", "less than 1 ex").into());
        return vec![tf!("{} tanesi {first}", "{} for {first}", whole(stack as f64))];
    }
    // What costs a part of an exalted is traded by the exalted.
    let ex = b.divine * rates.exalted;
    if stackable(c) && ex < 1.0 && Measure::of(b.divine, rates.exalted) == Measure::Ex {
        return vec![tf!("1 ex'e {} tane", "{} for 1 ex", num(1.0 / ex))];
    }
    all.into_iter().find(|s| !s.ends_with(&format!(" {unit}"))).into_iter().collect()
}

/// Whether the big number has to say that it is for one piece.
pub fn one_of_many(c: &Check, exalted: f64) -> bool {
    let Some(b) = c.best().filter(|b| Measure::of(b.divine, exalted) != Measure::PerEx) else { return false };
    c.item.stack > 1 || stackable(c) && b.divine * exalted < 1.0
}

/// What to do with a copied note.
pub fn how() -> &'static str {
    t("Stash'te eşyaya sağ tıkla, not alanına yapıştır", "Right-click the item in your stash and paste it as its note")
}

/// The button that copies the note for the stash, or why there is none. `fresh`: the price belongs to the search on show.
pub fn note_btn(ui: &mut egui::Ui, c: &Check, rates: Rates, fresh: bool, golden: bool) {
    let Some(n) = c.note(rates, true) else {
        if c.item.stack <= 1 && fresh && c.best().is_some_and(|b| b.divine * rates.exalted < check::LEAST_NOTE) {
            muted(ui, t("tek tanesi 1 exalted etmiyor", "one is worth less than 1 exalted"));
        }
        return;
    };
    if !fresh {
        ui.add_enabled_ui(false, |ui| link(ui, t("Yeni fiyat bekleniyor", "Waiting for the new price")));
        return;
    }
    let quick = c.quick_note(rates);
    let sum = if n.pieces > 1 { tf!("{} tanesi {} {}", "{} for {} {}", n.pieces, n.amount, n.currency) } else { format!("{} {}", n.amount, n.currency) };
    let how = how();
    let r = copy_btn(ui, &tf!("Notu kopyala: {sum}", "Copy note: {sum}"), &n.text, golden);
    tip(r, &[n.text.clone(), how.into()]);
    if let Some(q) = quick {
        let r = copy_btn(ui, &tf!("Çabuk satış: {} {}", "Fast sale: {} {}", q.amount, q.currency), &q.text, false);
        let less = c.best().zip(c.quick()).map_or(0.0, |(b, q)| (1.0 - q.0 / b.divine) * 100.0);
        tip(r, &[q.text.clone(), how.into(), tf!("En ucuz inandırıcı ilanın fiyatı: tahminin {} altında", "The price of the cheapest listing that looks real: {} below the estimate", percent(less))]);
    }
}

/// How many listings there are and how many came.
pub fn came(c: &Check) -> String {
    let total = if c.total >= 10000 { t("10.000+", "10,000+").into() } else { whole(c.total as f64) };
    let n = c.listings.len();
    if n as u64 >= c.total { tf!("{n} ilan", "{n} listings") } else { tf!("{total} ilandan {n} tanesi geldi", "{n} of {total} listings") }
}

/// The same with how many of them the estimate rests on.
pub fn basis(c: &Check) -> String {
    let came = came(c);
    match c.counted().iter().filter(|x| **x).count() {
        used if used > 0 && estimated(c) => tf!("{came}, tahmin {used} ilana dayanıyor", "{came}, estimate based on {used}"),
        _ => came,
    }
}

/// Whether the price shown was worked out from the listings.
pub fn estimated(c: &Check) -> bool {
    c.estimate.is_some() && c.best() == c.estimate && !c.by_market()
}

/// What was found, in one paragraph.
fn found(c: &Check, d: &Live) -> String {
    let mut out = vec![];
    // Where it is the price itself, the dial says so.
    if let Some(m) = c.market.filter(|_| !c.by_market()) {
        out.push(tf!("Piyasa (poe.ninja): {}", "Market (poe.ninja): {}", single(c, m.divine, d.exalted)));
    }
    if c.listings.is_empty() {
        if c.market.is_none() {
            out.push(t("Benzer ilan bulunamadı. Geniş aramayı dene ya da aşağıdan bazı satırları kapat.", "Nothing similar for sale. Try the broad search or switch off some lines below.").into());
        }
    } else {
        out.push(basis(c));
    }
    if c.loosened {
        out.push(t("Birebir benzeri az olduğu için daha gevşek arandı", "Few exact matches, so it searched more loosely").into());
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
        edged(ui, super::art::accent(View::Check), |ui| {
            columns(ui, &[1.0, 1.7], 600.0, |ui, i| match i {
                0 => item(u, ui, c),
                _ => scale(u, ui, c, &d),
            });
        });
        section(ui, |ui| conditions(u, ui, c));
        if !c.listings.is_empty() {
            if c.bulk.is_some() { offers(u, ui, &c.listings, measure(c, d.exalted)) } else { listings(u, ui, c) }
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
        h2(ui, if d.check.is_some() { t("Başka bir eşya", "Another item") } else { t("Eşyayı tartıya koy", "Put an item on the scales") });
        let key = if d.prefs.tus_fiyat.is_empty() { t("(tuş atanmadı)", "(no key set)") } else { &d.prefs.tus_fiyat };
        let tail = t(" tuşuna bas: fiyat eşyanın yanında, ayrıntılar burada çıkar. Tuşu Ayarlar'dan değiştirebilirsin.", ": the price appears beside the item, the details here. You can change the key in Settings.");
        mixed(ui, &[(t("Oyunda imleci eşyanın üzerine getirip ", "In the game, point at an item and press "), BODY, INK2), (key, BODY, MOLTEN), (tail, BODY, INK2)]);
        let hint = RichText::new(t("Oyunda eşyanın üzerindeyken Ctrl+C yap, buraya yapıştır", "Press Ctrl+C over an item in the game and paste it here")).color(INK2);
        let w = ui.available_width() - 20.0;
        let r = ui.add(TextEdit::multiline(&mut u.check.paste).hint_text(hint).font(body(13.5)).margin(Margin::symmetric(10, 7)).desired_rows(3).desired_width(w));
        name(ui, &r, "Eşya metni");
        if r.changed() {
            paste = pasted(ui).map(|_| u.check.paste.clone());
        }
        if !u.check.paste.trim().is_empty() && paste.is_none() && btn(ui, t("Fiyatına bak", "Check price")).clicked() {
            paste = Some(u.check.paste.clone());
        }
        if u.check.waiting {
            text(ui, d.activity.clone().unwrap_or(t("Eşyaya bakılıyor…", "Looking at the item…").into()), BODY, MOLTEN);
        } else if !d.ready {
            muted(ui, d.activity.clone().unwrap_or(t("Piyasa verisi yükleniyor…", "Loading market prices…").into()));
        }
        if !d.recent.is_empty() {
            ui.add_space(4.0);
            text(ui, t("Son baktıkların", "Checked lately"), 13.0, INK2);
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
        if hand(resp).on_hover_text(t("Yeniden bak", "Check again")).clicked() {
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
    Frame::new().fill(DEEP).stroke(Stroke::new(1.0_f32, fade(rarity(r), 0.4))).inner_margin(Margin { left: 12, right: 12, top: 4, bottom: 12 }).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.spacing_mut().item_spacing.y = 4.0;
        plate(ui, title, if base == title { "" } else { base }, r);
        ui.vertical_centered(|ui| {
            if let Some(s) = images::size(ui.ctx(), icon).filter(|_| !icon.is_empty()) {
                let k = (96.0 / s.y).min(ui.available_width() / s.x).min(1.0);
                let (at, _) = ui.allocate_exact_size(s * k, Sense::hover());
                images::paint(ui, icon, at);
                ui.add_space(2.0);
            }
            if !line.is_empty() {
                muted(ui, line);
            }
            rest(ui);
        });
    });
}

/// Name and base on a lit band, as over an item in the game.
pub fn plate(ui: &mut egui::Ui, title: &str, base: &str, r: Rarity) {
    let c = rarity(r);
    let w = ui.available_width();
    let lay = |s: &str, f: FontId| {
        let mut job = egui::text::LayoutJob::simple(s.into(), f, c, w - 44.0);
        job.halign = Align::Center;
        job.wrap.max_rows = 2;
        ui.painter().layout_job(job)
    };
    let (a, b) = (lay(title, display(20.0)), lay(base, body(13.5)));
    let two = if base.is_empty() { 0.0 } else { b.size().y };
    let (at, _) = ui.allocate_exact_size(vec2(w, a.size().y + two + 14.0), Sense::hover());
    let p = ui.painter();
    let mut m = Mesh::default();
    let xs = [(at.left() - 11.0, 0.05), (at.center().x, 0.30), (at.right() + 11.0, 0.05)];
    for (i, (x, k)) in xs.into_iter().enumerate() {
        for (y, k) in [(at.top() - 3.0, k), (at.bottom(), k * 0.45)] {
            m.vertices.push(Vertex { pos: pos2(x, y), uv: WHITE_UV, color: fade(c, k) });
        }
        if i > 0 {
            let n = i as u32 * 2;
            m.add_triangle(n - 2, n - 1, n);
            m.add_triangle(n - 1, n + 1, n);
        }
    }
    p.add(m);
    p.hline(at.left() - 11.0..=at.right() + 11.0, at.bottom(), Stroke::new(1.0_f32, fade(c, 0.45)));
    // A small jewel at both ends of the band.
    for x in [at.left() + 3.0, at.right() - 3.0] {
        let o = pos2(x, at.center().y);
        let gem = |k: f32| vec![o + vec2(0.0, -k), o + vec2(k * 0.7, 0.0), o + vec2(0.0, k), o + vec2(-k * 0.7, 0.0)];
        p.add(Shape::convex_polygon(gem(6.0), fade(c, 0.25), Stroke::new(1.0_f32, fade(c, 0.8))));
        p.add(Shape::convex_polygon(gem(2.0), c, Stroke::NONE));
    }
    let y = at.top() + 6.0;
    let high = a.size().y;
    p.galley(pos2(at.center().x, y), a, c);
    if two > 0.0 {
        p.galley(pos2(at.center().x, y + high), b, c);
    }
}

/// Colour of a tier such as "P1".
pub fn grade(tier: &str) -> Color32 {
    match tier.get(1..).and_then(|t| t.parse().ok()).unwrap_or(9u32) {
        1 => MOLTEN,
        2 | 3 => GOOD,
        _ => INK2,
    }
}

/// Modifiers with their tier at the left and how well they rolled at the right.
pub fn graded(ui: &mut egui::Ui, list: &[Mod]) {
    if list.is_empty() {
        return;
    }
    shine(ui);
    for m in list {
        let w = ui.available_width();
        let ink = if m.kind == "explicit" || m.kind.is_empty() { MODS } else { INK2 };
        let tier = m.tier.clone().unwrap_or_default();
        let (left, right) = (if tier.is_empty() { 4.0 } else { 32.0 }, if m.roll.is_some() { 46.0 } else { 4.0 });
        let g = ui.painter().layout(m.text.clone(), body(13.5), ink, w - left - right);
        let (r, resp) = ui.allocate_exact_size(vec2(w, g.size().y + 5.0), Sense::hover());
        let (p, y) = (ui.painter(), r.center().y);
        if !tier.is_empty() {
            let chip = Rect::from_center_size(pos2(r.left() + 13.0, y), vec2(26.0, 17.0));
            p.rect(chip, 2.0, fade(grade(&tier), 0.12), Stroke::new(1.0_f32, fade(grade(&tier), 0.5)), StrokeKind::Inside);
            p.text(chip.center(), Align2::CENTER_CENTER, &tier, body(TINY), grade(&tier));
        }
        p.galley(pos2(r.left() + left, y - g.size().y / 2.0), g, ink);
        if let Some(q) = m.roll {
            let c = if q >= 0.8 { MOLTEN } else if q >= 0.5 { GOOD } else { INK2 };
            p.text(pos2(r.right(), y - 2.0), Align2::RIGHT_CENTER, percent(q * 100.0), body(TINY), c);
            let bar = Rect::from_min_max(pos2(r.right() - 34.0, y + 6.0), pos2(r.right(), y + 8.0));
            p.rect_filled(bar, 0.0, LINE);
            p.rect_filled(Rect::from_min_size(bar.min, vec2(34.0 * q as f32, 2.0)), 0.0, c);
        }
        if !tier.is_empty() || m.roll.is_some() {
            let side = match tier.get(..1) {
                Some("P") => t("Prefix", "Prefix"),
                Some("S") => t("Suffix", "Suffix"),
                _ => "",
            };
            let number = tier.get(1..).unwrap_or("");
            let first = if number.is_empty() { m.kind.clone() } else { tf!("{side}, tier {number} (1 en iyisi)", "{side}, tier {number} (1 is best)") };
            let second = m.roll.map_or(String::new(), |q| tf!("Tier'ı içinde %{} iyi gelmiş", "Rolled {}% within its tier", whole(q * 100.0)));
            tip(resp, &[first, second]);
        }
    }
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
        line.push(tf!("eşya seviyesi {}", "item level {}", i.item_level));
    }
    if i.corrupted {
        line.push("corrupted".into());
    }
    if i.stack > 1 {
        line.push(tf!("{} adet", "{} pieces", whole(i.stack as f64)));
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
            muted(ui, dps.join(" · ")).on_hover_text(t("Trade sitesi gibi %20 kaliteye göre", "At 20% quality, as the trade site counts"));
        }
        graded(ui, &i.mods);
        if !c.warnings.is_empty() {
            boxed(ui, 0x2b1210, 0x6b2f29, |ui| {
                let red = Color32::from_rgb(0xff, 0xb4, 0xaa);
                text(ui, t("İstemediğin mod var", "Has a modifier you do not want"), BODY, red);
                c.warnings.iter().for_each(|w| {
                    text(ui, w, 13.5, red);
                });
            });
        } else if c.watched && !i.mods.is_empty() {
            boxed(ui, 0x0e2016, 0x2c5a3d, |ui| {
                text(ui, t("Temiz: istemediğin mod yok", "Clean: no unwanted modifier"), 13.5, GOOD);
            });
        } else if i.base.starts_with("Waystone") || i.base.contains("Tablet") || i.base.ends_with("Relic") {
            ui.add_space(6.0);
            muted(ui, t("Regex sayfasında istemediğin modları işaretlersen burada ve oyunda uyarırım.", "Mark unwanted modifiers on the Regex page and you are warned here and in the game."));
        }
        if let Some(f) = &c.filter {
            ui.add_space(8.0);
            muted(ui, if f.sonuc.shown { t("Filtren yerde böyle gösteriyor", "Your filter shows it like this") } else { t("Filtren bunu yerde göstermiyor", "Your filter hides this") });
            drop_label(ui, title, &f.sonuc);
            if i.rarity == Rarity::Currency && !f.online {
                let all = [(Level::Vurgula, t("Vurgula", "Highlight")), (Level::Goster, t("Göster", "Show")), (Level::Gizle, t("Gizle", "Hide"))];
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
            if u.check.reload && u.d.game && link(ui, t("Oyunda yenile", "Reload in game")).on_hover_text(t("Oyun filtreyi yeniden okur", "The game reads the filter again")).clicked() {
                u.chat("/reloaditemfilter");
                u.check.reload = false;
            }
        }
        ui.add_space(8.0);
        let page = i.wiki();
        let wiki = page.replace("https://poe2db.tw/us/", "https://www.poe2wiki.net/wiki/");
        let mut links = vec![("poe2db", page), ("Wiki", wiki), ("poe.ninja", "https://poe.ninja/poe2/economy".to_string())];
        if let Some(l) = &c.link {
            links.insert(0, (t("Trade sitesinde aç", "Open on the trade site"), l.clone()));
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

/// The price on its dial, the ready-made searches and what can be done with it.
fn scale(u: &mut Ui, ui: &mut egui::Ui, c: &Check, d: &Live) {
    ui.spacing_mut().item_spacing.y = 9.0;
    if !c.first.is_empty() || c.item.priced_by_mods() {
        presets(u, ui, c);
    }
    let best = best(c).map(|b| b.divine);
    let known: Vec<&Listing> = c.listings.iter().filter(|l| l.divine.is_some_and(|v| v > 0.0)).collect();
    let fresh = u.check.draft.as_ref().is_none_or(|x| c.answers(&x.rows, &x.options));
    ui.scope(|ui| {
        if !fresh {
            // Still readable, but not the answer to what is chosen now.
            ui.set_opacity(PALE);
        }
        dial(ui, c, &known, best, d);
    });
    if !fresh {
        centre(ui, t("Bu fiyat önceki aramanın", "This price is from the previous search").into(), AMBER);
    }
    if c.busy {
        centre(ui, d.activity.clone().unwrap_or(t("Benzer ilanlar aranıyor…", "Looking for similar listings…").into()), INK2);
    } else if let Some(e) = &c.error {
        centre(ui, e.clone(), BAD);
    } else {
        centre(ui, found(c, d), INK2);
    }
    if let (Some((_, true)), true) = (c.quick(), fresh) {
        centre(ui, t("Daha ucuz ilanlar gerçek olmayabilir", "Cheaper listings may be bait").into(), INK2);
    }
    let rates = u.app.lock().rates();
    if best.is_some() {
        ui.add_space(2.0);
        ui.vertical_centered(|ui| {
            row(ui, |ui| {
                let wide = match (c.note(rates, true).is_some() && fresh, c.quick_note(rates).is_some()) {
                    (true, true) => 270.0,
                    (true, false) => 190.0,
                    _ => 65.0,
                };
                ui.add_space((ui.available_width() / 2.0 - wide).max(0.0));
                note_btn(ui, c, rates, fresh, true);
                if let (Some(n), true) = (c.note(rates, false), fresh) {
                    tip(copy_btn(ui, t("Pazarlıklı", "Negotiable"), &n.text, false), std::slice::from_ref(&n.text));
                }
                if fresh {
                    copy_btn(ui, t("Özeti kopyala", "Copy summary"), &c.summary(rates), false);
                }
            });
        });
    }
    course(u, ui, c, d);
}

pub fn centre(ui: &mut egui::Ui, s: String, c: Color32) {
    if !s.is_empty() {
        ui.vertical_centered(|ui| ui.label(RichText::new(s).font(body(13.0)).color(c)));
    }
}

/// What a ready-made search does, and with which switched-off lines it may surprise.
pub fn about(p: Preset, c: &Check) -> String {
    let own = c.first.iter().any(|r| r.id.starts_with("alan:") && !r.id.starts_with("alan:type_filters") && r.on);
    match p {
        Preset::Birebir if own => tf!("{}\nArmour ve DPS gibi sonuç sayılarına bakmaz: onları zaten modlar ve taban belirler", "{}\nLeaves out totals such as Armour or DPS: the modifiers and the base make them already", p.about()),
        _ => p.about().into(),
    }
}

/// Whether this one would search for just what the quick one does, so pressing it is no use.
pub fn needless(p: Preset, c: &Check, share: f64) -> bool {
    p == Preset::Genis && c.options.onayar != p && check::same_as_quick(&c.item, &c.first, p, share)
}

pub fn needless_why() -> &'static str {
    t("Bu eşyada Hızlı ile aynı şeyi arar: eksik kalabilecek mod yok", "The same as Quick for this item: there is no modifier to do without")
}

/// Ready-made searches; the chosen one can be kept for this kind of item.
fn presets(u: &mut Ui, ui: &mut egui::Ui, c: &Check) {
    let now = c.options.onayar;
    let kind = check::family(&c.item);
    let mut share = u.d.prefs.fiyat_pay;
    let mut chosen = None;
    row(ui, |ui| {
        ui.spacing_mut().item_spacing.x = 6.0;
        for p in Preset::ALL {
            if p == Preset::Taban && check::kind_of(&c.item).category.is_none() {
                continue;
            }
            let same = needless(p, c, share);
            let r = ui.add_enabled_ui(!same, |ui| pill(ui, p.name(), p == now)).inner;
            if r.on_hover_text(about(p, c)).on_disabled_hover_text(needless_why()).clicked() && !c.busy {
                chosen = Some(p);
            }
        }
        if matches!(now, Preset::Hizli | Preset::Genis) && c.item.priced_by_mods() {
            together(ui, "pay", |ui| {
                muted(ui, t("pay %", "margin %")).on_hover_text(t("Aranan değerler eşyadakinden bu kadar aşağıda olabilir", "How far below the item's own values a listing may be"));
                let mut v = Some(share);
                let f = number(ui, ("pay", c.id), &mut v, 44.0);
                if f.changed() {
                    share = v.unwrap_or(10.0).clamp(0.0, 90.0);
                }
                if f.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) {
                    chosen = Some(now);
                }
            });
        }
        if u.d.prefs.fiyat_onayar.get(kind).copied().unwrap_or_default() != now {
            let about = t("Bu tür eşyalara her bakışında bununla başlar", "Every check of this kind of item starts with it");
            if link(ui, t("Hep böyle başla", "Always start so")).on_hover_text(about).clicked() {
                u.set(|p| _ = p.fiyat_onayar.insert(kind.into(), now));
            }
        }
    });
    if share != u.d.prefs.fiyat_pay {
        u.set(|p| p.fiyat_pay = share);
    }
    if let Some(p) = chosen {
        let (rows, options) = check::apply(&c.item, &c.first, p, share);
        let options = keep_sale(options, &c.options);
        if rows != c.rows || options != c.options {
            u.app.check_again(rows, options);
            u.run(Ok(()));
        }
    }
}

/// The dial: listings around a logarithmic price arc, the usual span lit, a pointer at the estimate.
fn dial(ui: &mut egui::Ui, c: &Check, list: &[&Listing], est: Option<f64>, d: &Live) {
    let w = ui.available_width();
    let arc = list.len() > 2 || c.busy;
    let r = if arc { (w / 2.0 - 54.0).clamp(90.0, 200.0) } else { 60.0 };
    let v: Vec<f64> = list.iter().filter_map(|l| l.divine).collect();
    let mid = est.filter(|e| *e > 0.0);
    let (lo, hi) = v.iter().copied().chain(mid).fold((f64::INFINITY, 0.0f64), |a, x| (a.0.min(x), a.1.max(x)));
    // A little air at both ends, so the outermost listings do not lie on the edge.
    let (lo, hi) = if lo.is_finite() && hi > 0.0 { (lo / 1.12, hi * 1.12) } else { (0.5, 2.0) };
    let part = |p: f64| ((p / lo).ln() / (hi / lo).ln()).clamp(0.0, 1.0) as f32;
    let dots = stacked(&v.iter().map(|p| part(*p) * std::f32::consts::PI * (r + 15.0)).collect::<Vec<_>>());
    let most = dots.iter().map(|q| q.1).max().unwrap_or(0).min(7) as f32;
    let (area, _) = ui.allocate_exact_size(vec2(w, if arc { r + 34.0 + most * 10.0 } else { 112.0 }), Sense::hover());
    let o = pos2(area.center().x, area.bottom() - if arc { 16.0 } else { 22.0 });
    let at = |f: f32, r: f32| {
        let a = std::f32::consts::PI * (1.0 - f);
        o + vec2(a.cos(), -a.sin()) * r
    };
    let curve = |a: f32, b: f32, r: f32| (0..=48).map(|i| at(a + (b - a) * i as f32 / 48.0, r)).collect::<Vec<_>>();
    let p = ui.painter().clone();
    let tone = super::art::accent(View::Check);
    let span = c.span().filter(|_| arc);
    if arc {
        halo(&p, o, 0.0, r * 0.95, fade(tone, 0.10));
        p.add(PathShape::line(curve(0.0, 1.0, r), Stroke::new(13.0_f32, DEEP)));
        p.add(PathShape::line(curve(0.0, 1.0, r + 7.0), Stroke::new(1.0_f32, AXIS)));
        p.add(PathShape::line(curve(0.0, 1.0, r - 7.0), Stroke::new(1.0_f32, LINE)));
        if let Some(s) = &span {
            let (a, b) = (part(s.low), part(s.high).max(part(s.low) + 0.012));
            for (wide, k) in [(22.0f32, 0.10f32), (16.0, 0.16), (10.0, 0.85)] {
                p.add(PathShape::line(curve(a, b, r), Stroke::new(wide, fade(tone, k))));
            }
        }
        // Round prices along the inside.
        let unit = if hi >= 2.0 { 1.0 } else { d.exalted.max(1.0) };
        let mut last = -1.0;
        for e in -4..7 {
            for m in [1.0, 2.0, 5.0] {
                let n = m * 10f64.powi(e);
                let f = ((n / unit / lo).ln() / (hi / lo).ln()) as f32;
                if !(0.02..=0.98).contains(&f) {
                    continue;
                }
                p.line_segment([at(f, r - 7.0), at(f, r - 14.0)], Stroke::new(1.0_f32, INK2));
                let clear = mid.is_none_or(|e| (part(e) - f).abs() * std::f32::consts::PI * r > 30.0);
                if clear && (f - last) * std::f32::consts::PI * r > 34.0 {
                    p.text(at(f, r - 25.0), Align2::CENTER_CENTER, num(n), body(TINY), INK2);
                    last = f;
                }
            }
        }
    }
    let bulk = c.bulk.is_some();
    for (n, (l, (slot, up))) in list.iter().zip(dots).enumerate().filter(|_| arc) {
        let f = slot as f32 * 11.0 / (std::f32::consts::PI * (r + 15.0));
        let c = at(f, r + 15.0 + up.min(7) as f32 * 10.0);
        let resp = ui.interact(Rect::from_center_size(c, Vec2::splat(11.0)), ui.id().with(("ilan", n)), Sense::hover());
        let size = if resp.hovered() { 5.5 } else { 4.2 };
        let line = if resp.hovered() { INK } else { tone };
        p.circle(c, size, if l.instant { tone } else { PANEL }, Stroke::new(1.5_f32, line));
        let how = if l.instant { t("anında satın alınır", "instant buyout") } else { t("yüz yüze", "in person") };
        tip(resp, &[price(l.divine, d), offer(bulk, l), format!("{how}, {}", old(l.age))]);
    }
    if let Some(e) = mid.filter(|_| arc && !list.is_empty()) {
        let f = part(e);
        let (tip, side) = (at(f, r + 5.0), (at(f, 1.0) - o).rot90() * 6.0);
        let foot = at(f, r * 0.62);
        p.add(Shape::convex_polygon(vec![tip, foot + side * 0.7, at(f, r * 0.57), foot - side * 0.7], INK, Stroke::NONE));
    }
    // The number sits where the hub of a real scale would be.
    let rates = Rates { exalted: d.exalted, chaos: d.chaos };
    let (big, unit) = asking(c, rates).unwrap_or_else(|| (if c.busy { "…".into() } else { "–".into() }, ""));
    let size = if arc { (r * 0.33).clamp(34.0, 58.0) } else { 58.0 };
    let g = p.layout_no_wrap(big, display(size), MOLTEN);
    let u = p.layout_no_wrap(unit.into(), display(size * 0.42), AMBER);
    let x = o.x - (g.size().x + u.size().x + 6.0) / 2.0;
    let y = o.y - 8.0;
    p.galley(pos2(x + g.size().x + 6.0, y - u.size().y - size * 0.10), u, AMBER);
    p.galley(pos2(x, y - g.size().y), g, MOLTEN);
    let mut other = beside(c, rates, unit);
    if one_of_many(c, d.exalted) {
        other.insert(0, t("tanesi", "each").into());
    }
    other.extend(rush(c, rates));
    p.text(pos2(o.x, y - 2.0), Align2::CENTER_TOP, other.join(" · "), body(13.0), INK);
    if let Some(s) = span {
        let (word, colour) = trust(c);
        let line = format!("{} · {word}", range(c, d.exalted).unwrap_or_default());
        let (r, resp) = ui.allocate_exact_size(vec2(w, 18.0), Sense::hover());
        ui.painter().text(r.center(), Align2::CENTER_CENTER, line, body(13.5), colour);
        let why = match s.trust {
            Trust::High => t("Çok ilan var ve fiyatları birbirine yakın", "Many listings with prices close together"),
            Trust::Some => t("Birkaç benzer ilan var, fiyatları biraz dağınık", "Some listings, prices a little apart"),
            Trust::Low => t("Az ilan var ya da fiyatları çok dağınık; kendi gözünle de bak", "Few listings or prices far apart; look for yourself too"),
        };
        tip(resp, &[tf!("{} ilana dayanıyor", "Based on {} listings", s.used), why.into()]);
    }
}

/// How much its market price changed within a week, in percent; none where it hardly did.
pub fn week(m: Option<&crate::price::Market>, c: &Check) -> Option<f64> {
    let known = c.item.label();
    m?.entries.iter().find(|e| e.name == known)?.change.filter(|v| v.abs() >= 1.0)
}

/// How the price moved: on the market within a week, and in one's own earlier checks.
fn course(u: &Ui, ui: &mut egui::Ui, c: &Check, d: &Live) {
    if let Some(m) = &u.market {
        let known = c.item.label();
        let same: Vec<_> = m.entries.iter().filter(|e| e.name == known || e.name.strip_suffix(" (corrupted)") == Some(known)).collect();
        if let Some(e) = same.iter().find(|e| e.name == known).filter(|e| e.spark.iter().flatten().count() > 1) {
            // The days are told against the one before the first.
            let days: Vec<f64> = std::iter::once(0.0).chain(e.spark.iter().flatten().copied()).collect();
            let by = e.change.map_or(String::new(), |c| change(c));
            graph(ui, t("Piyasada 7 gün", "7 days on the market"), &days, &by, if e.change.unwrap_or(0.0) < 0.0 { BAD } else { GOOD });
        }
        if same.len() > 1 {
            muted(ui, t("Çeşitleri", "Variants"));
            for e in same.iter().take(5) {
                sides(ui, Vec2::ZERO, |ui, i| {
                    if i == 0 {
                        let base = e.base.as_deref().filter(|b| *b != known).map_or(String::new(), |b| format!(" · {b}"));
                        say(ui, format!("{}{base}", e.name));
                    } else {
                        text(ui, market_price(e, d), BODY, MOLTEN);
                    }
                });
            }
        }
    }
    if let Some((when, first)) = c.past.first().copied() {
        let all: Vec<f64> = c.past.iter().map(|p| p.1).chain(best(c).map(|b| b.divine)).collect();
        let label = tf!("Kendi bakışların · ilki {}: {}", "Your own checks · first {}: {}", old(Some(ago(when))), single(c, first, d.exalted));
        graph(ui, &label, &all, "", MOLTEN);
    }
}

/// A named small curve across the width.
fn graph(ui: &mut egui::Ui, label: &str, v: &[f64], end: &str, c: Color32) {
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 52.0), Sense::hover());
    let p = ui.painter();
    p.text(r.min, Align2::LEFT_TOP, label, body(SMALL), INK2);
    p.text(r.right_top(), Align2::RIGHT_TOP, end, body(13.0), c);
    let area = Rect::from_min_max(r.min + vec2(2.0, 22.0), r.max - vec2(6.0, 4.0));
    let (lo, hi) = v.iter().fold((f64::MAX, f64::MIN), |a, x| (a.0.min(*x), a.1.max(*x)));
    let y = |x: f64| if hi > lo { area.bottom() - area.height() * ((x - lo) / (hi - lo)) as f32 } else { area.center().y };
    let line: Vec<Pos2> = v.iter().enumerate().map(|(i, x)| pos2(area.left() + area.width() * i as f32 / (v.len() - 1).max(1) as f32, y(*x))).collect();
    p.hline(area.x_range(), area.bottom() + 3.0, Stroke::new(1.0_f32, LINE));
    let last = line[line.len() - 1];
    if line.len() > 1 {
        p.add(PathShape::line(line, Stroke::new(2.0_f32, c)));
    }
    p.circle_filled(last, 3.5, c);
}

/// The search itself, line by line.
fn conditions(u: &mut Ui, ui: &mut egui::Ui, c: &Check) {
    let Some(x) = &mut u.check.draft else { return };
    let mut search = false;
    if !x.rows.is_empty() {
        let table = Table::new(ui, &[(W::Part(1.0), false), (W::Pt(66.0), true), (W::Pt(66.0), true)]);
        ui.scope(|ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            table.head(ui, &[t("Aranacak özellikler", "What to look for"), t("En az", "Min"), t("En çok", "Max")]);
            for (n, r) in x.rows.iter_mut().enumerate() {
                table.tall(ui, |ui, i| match i {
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
        let choice = |ui: &mut egui::Ui, label: &str, list: &[(&'static str, &'static str, &'static str)], v: &mut String| {
            together(ui, label, |ui| {
                say(ui, label);
                combo(ui, (label, c.id), &choices(list), v);
            });
        };
        choice(ui, t("Satış", "Sale"), &SALE, &mut o.durum);
        choice(ui, "Corrupted", &CORRUPT, &mut o.corrupted);
        if c.item.rarity != Rarity::Unique {
            check(ui, &mut o.taban, &tf!("Yalnızca {}", "Only {}", c.item.base)).on_hover_text(t("Kapatırsan aynı türdeki bütün tabanlarda arar", "Switched off it searches every base of this kind"));
        }
        let chosen = x.rows.iter().filter(|r| r.on && !r.id.starts_with("alan:")).count();
        if chosen > 1 {
            together(ui, "en az", |ui| {
                say(ui, t("En az", "At least"));
                let mut v = Some(o.en_az.unwrap_or(chosen) as f64);
                if number(ui, ("en az", c.id), &mut v, 46.0).on_hover_text(t("Seçili modların kaçı ilanda bulunmalı", "How many of the chosen modifiers a listing needs")).changed() {
                    o.en_az = v.filter(|v| *v >= 1.0).map(|v| v as usize);
                }
                say(ui, t("mod tutsun", "modifiers match"));
            });
        }
        together(ui, "ara", |ui| {
            // The same words as in the panel.
            let label = if x.rows != c.rows || *o != c.options { t("Ara", "Search") } else { t("Yenile", "Refresh") };
            search |= ui.add_enabled_ui(!c.busy, |ui| main_btn(ui, label)).inner.clicked();
        });
    });
    if check::problem(&x.rows).is_some() {
        text(ui, over_max(), 13.0, BAD);
        return;
    }
    check::tidy(&x.rows, &mut x.options);
    if search && !c.busy {
        let (rows, options) = (x.rows.clone(), x.options.clone());
        u.app.check_again(rows, options);
        u.run(Ok(()));
    }
}

/// How things are sold has nothing to do with the item, so a ready-made search leaves that as it was.
pub fn keep_sale(o: Options, old: &Options) -> Options {
    let Options { durum, fiyat, sure, sira, ters, odeme, .. } = old.clone();
    Options { durum, fiyat, sure, sira, ters, odeme, ..o }
}

/// Why a search does not start.
pub fn over_max() -> &'static str {
    t("En az, en çoktan büyük: böyle bir ilan olamaz", "Min is above max: nothing can match")
}

/// A line of the search: its switch, tier and text.
fn search_row(ui: &mut egui::Ui, r: &mut Row) {
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 8.0;
        ui.style_mut().wrap_mode = Some(TextWrapMode::Wrap);
        check(ui, &mut r.on, "");
        let ink = if r.on { INK } else { INK2 };
        let tier = r.tier.as_ref().map_or(String::new(), |t| format!("{t}  "));
        let kind = if matches!(r.kind.as_str(), "explicit" | "ozellik") {
            String::new()
        } else {
            format!("  {}", if r.kind == "toplam" { t("toplam", "total") } else { &r.kind })
        };
        let grade = r.tier.as_deref().map_or(INK2, grade);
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

/// "5 dk önce"
pub fn old(age: Option<u64>) -> String {
    match age {
        None => t("yaşı bilinmiyor", "age unknown").into(),
        Some(s) if s < 60 => t("şimdi", "now").into(),
        Some(s) => tf!("{} önce", "{} ago", since(s)),
    }
}

// ---- listings ----

/// What is asked: for a stackable by the piece.
fn offer(bulk: bool, l: &Listing) -> String {
    if bulk { rate(l.amount, l.lot as f64, &l.currency) } else { format!("{} {}", num(l.amount), l.currency) }
}

/// Offers for stackables: by the piece, with what there is and the least that is sold.
fn offers(u: &mut Ui, ui: &mut egui::Ui, all: &[Listing], m: Measure) {
    list(ui, |ui| {
        pad(ui, |ui| h2(ui, t("Satıştakiler", "For sale")));
        let table = Table::new(ui, &[(W::Part(1.4), false), (W::Pt(84.0), true), (W::Pt(64.0), true), (W::Pt(60.0), true), (W::Pt(64.0), true), (W::Part(1.0), false)]);
        table.head(ui, &[t("Teklif", "Offer"), m.head(), t("Stok", "Stock"), t("En az", "Minimum"), t("İlan yaşı", "Age"), t("Satıcı", "Seller")]);
        for l in all {
            need_letters(ui.ctx(), &l.seller);
            table.tall(ui, |ui, i| match i {
                0 => drop(say(ui, offer(true, l))),
                1 => drop(say(ui, l.divine.map_or("–".into(), |v| m.say(v, u.d.exalted)))),
                2 => drop(say(ui, l.stock.map_or("–".into(), |s| whole(s as f64)))),
                3 => drop(say(ui, whole(l.lot as f64))),
                4 => drop(say(ui, l.age.map_or("–".into(), since))),
                _ => {
                    muted(ui, &l.seller);
                    if !l.online {
                        muted(ui, t("çevrimdışı", "offline"));
                    }
                    if !l.whisper.is_empty() && link(ui, t("Mesaj at", "Whisper")).on_hover_text(&l.whisper).clicked() {
                        u.chat(&l.whisper);
                    }
                }
            });
        }
    });
}

fn listings(u: &mut Ui, ui: &mut egui::Ui, c: &Check) {
    let (all, own) = (&c.listings, own_values(c));
    let wide = ui.available_width() > 640.0;
    list(ui, |ui| {
        pad(ui, |ui| h2(ui, t("Benzer ilanlar", "Similar listings")));
        let table = if wide {
            Table::new(ui, &[(W::Pt(96.0), false), (W::Pt(70.0), true), (W::Part(1.0), false), (W::Pt(52.0), true), (W::Pt(64.0), true), (W::Pt(130.0), false)])
        } else {
            Table::new(ui, &[(W::Pt(88.0), false), (W::Part(1.0), false), (W::Pt(108.0), false)])
        };
        table.head(ui, &if wide {
            vec![t("Fiyat", "Price"), t("Değeri", "Worth"), t("Özellikler", "Modifiers"), t("Seviye", "Level"), t("İlan yaşı", "Age"), t("Satıcı", "Seller")]
        } else {
            vec![t("Fiyat", "Price"), t("Özellikler", "Modifiers"), t("Satıcı", "Seller")]
        });
        for l in all {
            need_letters(ui.ctx(), &l.seller);
            table.tall(ui, |ui, i| match if wide { i } else { [0, 2, 5][i] } {
                0 => {
                    say(ui, format!("{} {}", num(l.amount), l.currency));
                    if !wide {
                        muted(ui, price(l.divine, &u.d));
                    }
                }
                1 => {
                    say(ui, price(l.divine, &u.d));
                }
                2 => traits(ui, l, &own, wide),
                3 => {
                    say(ui, if l.ilvl > 0 { l.ilvl.to_string() } else { "–".into() });
                }
                4 => {
                    say(ui, l.age.map_or("–".into(), since));
                }
                _ => {
                    match (l.instant, l.online) {
                        (true, _) => badge(ui, t("anında", "instant"), true),
                        (_, true) => text(ui, t("çevrimiçi", "online"), SMALL, INK),
                        _ => muted(ui, t("çevrimdışı", "offline")),
                    };
                    muted(ui, &l.seller);
                    if !wide {
                        muted(ui, old(l.age));
                    }
                    if !l.instant && !l.whisper.is_empty() && link(ui, t("Mesaj at", "Whisper")).on_hover_text(&l.whisper).clicked() {
                        u.chat(&l.whisper);
                    }
                }
            });
        }
    });
}

/// A modifier's text without its numbers, and their mean.
fn value(text: &str) -> (String, Option<f64>) {
    let (what, n) = crate::data::template(text);
    let mean = (!n.is_empty()).then(|| n.iter().sum::<f64>() / n.len() as f64);
    (what, mean)
}

/// What the item itself has of each modifier.
pub fn own_values(c: &Check) -> std::collections::HashMap<String, f64> {
    let mut all = std::collections::HashMap::new();
    for (what, n) in c.item.mods.iter().map(|m| value(&m.text)) {
        if let Some(n) = n {
            // The same twice, such as an implicit and an explicit one, compares with nothing.
            all.entry(what).and_modify(|v| *v = f64::NAN).or_insert(n);
        }
    }
    all.retain(|_, v| !v.is_nan());
    all
}

/// How much more or less a listing has than the item: "+4", "−12".
fn versus(text: &str, own: &std::collections::HashMap<String, f64>) -> Option<(String, Color32)> {
    let (what, n) = value(text);
    let by = n? - own.get(&what)?;
    match by {
        _ if by.abs() < 0.005 => Some(("=".into(), INK2)),
        _ if by > 0.0 => Some((format!("+{}", num(by)), GOOD)),
        _ => Some((format!("−{}", num(-by)), BAD)),
    }
}

/// Damage or defence of a listed item and its modifiers, each beside what the item itself has.
pub fn traits(ui: &mut egui::Ui, l: &Listing, own: &std::collections::HashMap<String, f64>, wide: bool) {
    let main = ["Damage", "Armour", "Evasion", "Energy Shield", "per Second"];
    let mut line: Vec<String> = l.props.iter().filter(|(k, _)| main.iter().any(|m| k.contains(m))).map(|(k, v)| format!("{k} {v}")).collect();
    if !wide && l.ilvl > 0 {
        line.push(tf!("seviye {}", "level {}", l.ilvl));
    }
    if l.corrupted {
        line.push("corrupted".into());
    }
    if !line.is_empty() {
        muted(ui, line.join(" · "));
    }
    // Lines as close as those without a comparison.
    let tall = std::mem::replace(&mut ui.spacing_mut().interact_size.y, 0.0);
    for (n, (t, tier)) in l.mods.iter().enumerate() {
        let m = Mod { kind: String::new(), text: t.clone(), stat_id: None, tier: tier.clone(), roll: None, range: None };
        let than = versus(t, own);
        if than.is_none() && !l.implicit(n) {
            mod_line(ui, &m);
            continue;
        }
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 8.0;
            mod_line(ui, &m);
            if l.implicit(n) {
                text(ui, "implicit", SMALL, INK2);
            }
            let Some((by, ink)) = than else { return };
            text(ui, by, SMALL, ink).on_hover_text(crate::lang::t("Senin eşyana göre", "Compared with your item"));
        });
    }
    ui.spacing_mut().interact_size.y = tall;
}

/// Golden light around a box.
pub fn box_glow(p: &Painter, r: Rect) {
    p.add(RectShape::filled(r.expand(4.0), 4.0, fade(AMBER, 0.45)).with_blur_width(12.0));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn says_what_most_ask() {
        let bakis = |json: serde_json::Value| {
            let item = crate::item::parse_clipboard("Item Class: Stackable Currency\nRarity: Currency\nRegal Orb\n--------\nStack Size: 1/20\n").unwrap();
            Check::scene(item, &json)
        };
        let l = |v: f64| serde_json::json!({ "amount": 1, "currency": "exalted", "divine": v });
        let c = bakis(serde_json::json!({ "ilanlar": [l(0.1), l(0.1), l(0.12), l(0.13)], "toplam": 4, "tahmin": 0.11 }));
        assert!(range(&c, 300.0).unwrap().starts_with("Satıcıların çoğu 30–"), "{:?}", range(&c, 300.0));
        // Below a tenth the pieces are counted, the coin is not split.
        let c = bakis(serde_json::json!({ "ilanlar": [l(0.0002), l(0.0002), l(0.00022), l(0.00024)], "toplam": 4, "tahmin": 0.0002 }));
        let line = range(&c, 300.0).unwrap();
        assert!(line.starts_with("Satıcıların çoğu 1 ex'e ") && !line.contains("0,"), "{line}");
        assert!(range(&bakis(serde_json::json!({})), 300.0).is_none());
        assert_eq!((single(&c, 0.0002, 300.0), single(&c, 0.002, 300.0)), ("17 tanesi 1 ex".into(), "0,6 ex".into()));
    }

    #[test]
    fn listings_are_compared_with_the_item() {
        let own = [("# to maximum life".to_string(), 92.0)].into();
        assert_eq!(versus("+96 to maximum Life", &own).unwrap().0, "+4");
        assert_eq!(versus("+80 to maximum Life", &own).unwrap().0, "−12");
        assert_eq!(versus("+92 to maximum Life", &own).unwrap().0, "=");
        assert!(versus("+92 to maximum Mana", &own).is_none());
    }

    #[test]
    fn dots_pile_up() {
        assert_eq!(stacked(&[0.0, 3.0, 12.0, 14.0, 40.0]), [(0, 0), (0, 1), (1, 0), (1, 1), (4, 0)]);
    }

    #[test]
    fn listings_beat_the_market_only_when_many() {
        let item = crate::item::parse_clipboard("Item Class: Stackable Currency\nRarity: Currency\nDivine Orb\n--------\nStack Size: 1/10").unwrap();
        let mut c = Check::scene(item, &serde_json::json!({ "piyasa": 1.0 }));
        let e = |samples| Some(Price { divine: 2.0, samples, rough: false });
        assert_eq!(best(&c).map(|p| p.divine), Some(1.0));
        c.estimate = e(3);
        assert_eq!(best(&c).map(|p| p.divine), Some(1.0));
        c.estimate = e(5);
        assert_eq!(best(&c).map(|p| p.divine), Some(2.0));
        (c.estimate, c.market) = (e(1), None);
        assert_eq!(best(&c).map(|p| p.divine), Some(2.0));
    }
}
