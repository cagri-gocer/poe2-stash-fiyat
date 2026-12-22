//! Oyunun üstündeki arama paneli: fiyat tuşuna basınca eşyanın özellikleri, en az/en çok değerleri
//! ve satıştaki benzerleri trade sitesindeki gibi burada çıkar.

use super::check::{self as page, choices, cut, grade, old, together, SALE};
use super::hud::{self, World};
use super::kit::*;
use crate::actions;
use crate::app::App;
use crate::check::{self, Check, Listing, Options, Preset, Row, Trust};
use crate::item::Rarity;
use crate::lang::t;
use crate::render::Rates;
use crate::search::{self, StatText};
use egui::*;
use std::sync::Arc;

#[derive(Default)]
pub struct Lookup {
    app: Option<Arc<App>>,
    draft: Option<Draft>,
    stats: Vec<StatText>,
    adding: String,
    /// The listing shown with all its modifiers.
    open: Option<usize>,
}

/// The search as it is being edited; starts anew when the program's own changes.
struct Draft {
    id: u64,
    from: (Vec<Row>, Options),
    rows: Vec<Row>,
    options: Options,
}

/// Whether the price key opens this panel rather than the small card.
pub fn wanted() -> bool {
    hud::place(&Lookup::default()).on
}

const CORRUPT: [(&str, &str, &str); 3] = [("", "Corrupted: fark etmez", "Corrupted: any"), ("hayir", "Corrupted değil", "Not corrupted"), ("evet", "Yalnız corrupted", "Only corrupted")];

/// The easiest unit to read a value in.
fn cost(divine: Option<f64>, r: Rates) -> String {
    match divine {
        None => "–".into(),
        Some(v) if v >= 1.0 || r.exalted <= 0.0 => format!("{} div", num(v)),
        Some(v) => format!("{} ex", num(v * r.exalted)),
    }
}

impl hud::Panel for Lookup {
    fn id(&self) -> &'static str {
        "arama"
    }
    fn title(&self) -> String {
        t("Fiyat ve ilanlar", "Price and listings").into()
    }
    fn first(&self) -> hud::Place {
        // Between the stash and the inventory, covering neither.
        hud::Place { x: 0.5, y: 0.03, scale: 1.25, ..Default::default() }
    }
    fn width(&self, small: bool) -> f32 {
        if small { 400.0 } else { 610.0 }
    }
    fn dismissed(&mut self) -> bool {
        if let Some(a) = &self.app {
            a.lock().lookup = false;
        }
        true
    }

    fn key(&mut self, w: &World) -> Option<u64> {
        self.app.get_or_insert_with(|| w.app.clone());
        let s = w.app.lock();
        s.lookup.then(|| hud::hash((s.version, s.check.as_ref().map(|c| (c.id, c.busy, c.listings.len())), &s.activity, crate::lang::en())))
    }

    fn draw(&mut self, ui: &mut Ui, w: &World, small: bool) {
        let (c, waiting, rates, doing) = {
            let s = w.app.lock();
            (s.check.clone(), s.waiting_item().map(|i| (i.label().to_string(), i.rarity)), s.rates(), s.activity.clone())
        };
        ui.spacing_mut().item_spacing.y = 6.0;
        let Some(c) = c else {
            if let Some((name, r)) = waiting {
                text(ui, name, 17.0, rarity(r));
            }
            muted(ui, doing.unwrap_or(t("Eşyaya bakılıyor…", "Looking at the item…").into()));
            return;
        };
        let from = (c.rows.clone(), c.options.clone());
        if self.draft.as_ref().is_none_or(|x| x.id != c.id || x.from != from) {
            if self.draft.as_ref().is_none_or(|x| x.id != c.id) {
                self.adding.clear();
            }
            self.open = None;
            self.draft = Some(Draft { id: c.id, rows: c.rows.clone(), options: c.options.clone(), from });
        }
        head(ui, &c, rates);
        if small {
            state(ui, &c, doing);
            return;
        }
        let mut search = presets(ui, w, &c);
        search |= self.filters(ui, w, &c);
        search |= self.options(ui, &c);
        if search && !c.busy {
            if let Some(x) = &self.draft {
                w.app.check_again(x.rows.clone(), x.options.clone());
            }
        }
        state(ui, &c, doing);
        self.listings(ui, w, &c, rates);
        foot(ui, w, &c);
    }
}

/// Name, base and the price with how far to trust it.
fn head(ui: &mut Ui, c: &Check, r: Rates) {
    let i = &c.item;
    let title = i.label();
    let mut line: Vec<String> = vec![];
    if i.base != title {
        line.push(i.base.clone());
    }
    if i.item_level > 0 {
        line.push(tf!("seviye {}", "item level {}", i.item_level));
    }
    if i.corrupted {
        line.push("corrupted".into());
    }
    let (at, _) = ui.allocate_exact_size(vec2(ui.available_width(), 46.0), Sense::hover());
    let p = ui.painter();
    let worth = c.best().map(|b| b.divine * i.stack.max(1) as f64);
    let big = p.layout_no_wrap(if c.busy && worth.is_none() { "…".into() } else { cost(worth, r) }, display(24.0), MOLTEN);
    let left = big.size().x;
    p.galley(pos2(at.right() - left, at.top() - 2.0), big, MOLTEN);
    let known: Vec<f64> = c.listings.iter().take(10).filter_map(|l| l.divine).collect();
    let (word, ink) = match check::span(known, c.loosened).map(|s| s.trust) {
        Some(Trust::High) => (t("güvenilir", "reliable"), GOOD),
        Some(Trust::Some) => (t("idare eder", "fair"), MOLTEN),
        Some(Trust::Low) => (t("zayıf tahmin", "weak guess"), AMBER),
        None if c.market.is_some() => (t("piyasa fiyatı", "market price"), INK2),
        None => ("", INK2),
    };
    let other = worth.filter(|_| r.exalted > 0.0).map_or(String::new(), |v| {
        if v >= 1.0 { format!("{} ex · {} c", num(v * r.exalted), num(v * r.chaos)) } else { format!("{} div · {} c", num(v), num(v * r.chaos)) }
    });
    let a = p.text(pos2(at.right(), at.top() + 28.0), Align2::RIGHT_TOP, word, body(13.0), ink);
    let b = p.text(pos2(a.left() - if word.is_empty() { 0.0 } else { 8.0 }, at.top() + 28.0), Align2::RIGHT_TOP, other, body(13.0), INK);
    let room = at.width() - left.max(at.right() - b.left()) - 14.0;
    cut(ui, at.min, room, title, 18.0, rarity(i.rarity));
    cut(ui, at.min + vec2(0.0, 26.0), room, &line.join(" · "), 13.0, INK2);
    for m in &c.warnings {
        text(ui, tf!("İstemediğin mod: {m}", "Unwanted modifier: {m}"), 13.5, BAD);
    }
}

fn presets(ui: &mut Ui, w: &World, c: &Check) -> bool {
    if c.first.is_empty() && !c.item.priced_by_mods() {
        return false;
    }
    let mut chosen = None;
    chips(ui, |ui| {
        ui.spacing_mut().item_spacing.x = 6.0;
        for p in Preset::ALL {
            if p == Preset::Taban && check::kind_of(&c.item).category.is_none() {
                continue;
            }
            if pill(ui, p.name(), p == c.options.onayar).on_hover_text(p.about()).clicked() {
                chosen = Some(p);
            }
        }
    });
    if let Some(p) = chosen.filter(|_| !c.busy) {
        let share = w.app.lock().prefs.fiyat_pay;
        let (rows, options) = check::apply(&c.item, &c.first, p, share);
        w.app.check_again(rows, options);
    }
    false
}

/// A bound that is typed or turned with the wheel. `true`: Enter was pressed.
fn bound(ui: &mut Ui, id: impl std::hash::Hash, v: &mut Option<f64>, base: Option<f64>, on: &mut bool) -> bool {
    let f = number(ui, id, v, 58.0);
    if f.changed() {
        *on = true;
    }
    let notches = |i: &InputState| -> f32 {
        i.events.iter().map(|e| if let Event::MouseWheel { delta, .. } = e { delta.y } else { 0.0 }).sum()
    };
    let turned = if f.contains_pointer() { ui.input(notches) } else { 0.0 };
    if turned != 0.0 {
        if let Some(now) = v.or(base) {
            let times = (turned.abs().round() as usize).max(1);
            *v = Some((0..times).fold(now, |v, _| turn(v, turned > 0.0)));
            *on = true;
        }
        ui.input_mut(|i| (i.raw_scroll_delta, i.smooth_scroll_delta) = (Vec2::ZERO, Vec2::ZERO));
    }
    f.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter))
}

/// One notch of the wheel: about a twentieth, whole steps for all but small fractions.
fn turn(v: f64, up: bool) -> f64 {
    let step = if v.fract() != 0.0 && v.abs() < 10.0 { 0.1 } else { (v.abs() / 20.0).round().max(1.0) };
    let new = if up { v + step } else { v - step };
    (new * 100.0).round() / 100.0
}

impl Lookup {
    /// The lines of the search and a field for adding one.
    fn filters(&mut self, ui: &mut Ui, w: &World, c: &Check) -> bool {
        let Some(x) = &mut self.draft else { return false };
        let mut search = false;
        let mut drop = None;
        if !x.rows.is_empty() {
            let (at, _) = ui.allocate_exact_size(vec2(ui.available_width(), 13.0), Sense::hover());
            for (from, label) in [(104.0, t("en az", "min")), (40.0, t("en çok", "max"))] {
                ui.painter().text(pos2(at.right() - from - 3.0, at.center().y), Align2::CENTER_CENTER, label, body(SMALL), INK2);
            }
            let tall = ui.ctx().content_rect().height() * 0.32;
            ScrollArea::vertical().id_salt("satirlar").max_height(tall).show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 2.0;
                for (n, r) in x.rows.iter_mut().enumerate() {
                    search |= line(ui, (c.id, n), r, &mut drop, n);
                }
            });
        }
        if let Some(n) = drop {
            x.rows.remove(n);
        }
        if c.item.rarity == Rarity::Currency {
            return search;
        }
        let r = field(ui, &mut self.adding, t("Mod ekle (İngilizce): \"maximum life\", \"fire resist\"…", "Add a modifier: \"maximum life\", \"fire resist\"…"), 0.0);
        if self.adding.trim().len() < 2 {
            return search;
        }
        if self.stats.is_empty() {
            let list = std::fs::read(w.app.cfg.cache("modlar.json")).ok().and_then(|b| serde_json::from_slice(&b).ok());
            self.stats = search::stat_texts(&list.unwrap_or_default());
        }
        let found = search::find_stats(&self.stats, &self.adding, 6);
        if found.is_empty() {
            muted(ui, t("Böyle bir mod yok", "No such modifier"));
        }
        let mut chosen = (r.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter))).then_some(0);
        for (n, s) in found.iter().enumerate() {
            let (at, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 22.0), Sense::click());
            name(ui, &resp, &s.text);
            if resp.hovered() || n == 0 {
                ui.painter().rect_filled(at, 2.0, TILE);
            }
            let kind = search::stat_kind(&s.id);
            ui.painter().text(at.right_center() - vec2(8.0, 0.0), Align2::RIGHT_CENTER, kind, body(SMALL), INK2);
            cut(ui, at.min + vec2(8.0, 2.0), at.width() - 90.0, &s.text, BODY, MODS);
            if hand(resp).clicked() {
                chosen = Some(n);
            }
        }
        if let Some(s) = chosen.and_then(|n| found.get(n)) {
            match x.rows.iter_mut().find(|r| r.id == s.id) {
                Some(r) => r.on = true,
                None => x.rows.push(Row { id: s.id.clone(), text: s.text.clone(), kind: ADDED.into(), tier: None, roll: None, value: None, min: None, max: None, on: true }),
            }
            self.adding.clear();
        }
        search
    }

    fn options(&mut self, ui: &mut Ui, c: &Check) -> bool {
        let Some(x) = &mut self.draft else { return false };
        let mut search = false;
        row(ui, |ui| {
            let o = &mut x.options;
            combo(ui, ("satış", c.id), &choices(&SALE), &mut o.durum);
            combo(ui, ("corrupted", c.id), &choices(&CORRUPT), &mut o.corrupted);
            if c.item.rarity != Rarity::Unique && check::kind_of(&c.item).category.is_some() {
                check(ui, &mut o.taban, &tf!("Yalnız {}", "Only {}", c.item.base)).on_hover_text(t("Kapatırsan aynı türdeki bütün tabanlarda arar", "Switched off it searches every base of this kind"));
            }
            let chosen = x.rows.iter().filter(|r| r.on && !r.id.starts_with("alan:")).count();
            if chosen > 1 {
                together(ui, "en az", |ui| {
                    say(ui, t("En az", "At least"));
                    let (mut v, mut on) = (Some(o.en_az.unwrap_or(chosen).min(chosen) as f64), false);
                    search |= bound(ui, ("en az", c.id), &mut v, None, &mut on);
                    if on {
                        o.en_az = v.filter(|v| *v >= 1.0).map(|v| (v as usize).min(chosen));
                    }
                    say(ui, t("mod tutsun", "match"));
                });
            }
            together(ui, "ara", |ui| {
                let label = if c.listings.is_empty() && c.link.is_none() { t("İlanları getir", "Show listings") } else { t("Ara", "Search") };
                search |= ui.add_enabled_ui(!c.busy, |ui| main_btn(ui, label)).inner.clicked();
            });
        });
        search
    }

    fn listings(&mut self, ui: &mut Ui, w: &World, c: &Check, r: Rates) {
        let tall = ui.ctx().content_rect().height() * 0.34;
        // Room for the lists of choices above, which open downwards.
        ui.scope(|ui| {
            ui.set_min_height(150.0);
            ScrollArea::vertical().id_salt(("ilanlar", c.id)).max_height(tall).show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.spacing_mut().item_spacing.y = 2.0;
                for (n, l) in c.listings.iter().enumerate() {
                    if listing(ui, n, l, r, self.open == Some(n)) {
                        self.open = if self.open == Some(n) { None } else { Some(n) };
                    }
                    if self.open == Some(n) {
                        details(ui, w, c, l);
                    }
                }
            });
        });
    }
}

/// Kind of a line the player added; only these can be removed again.
const ADDED: &str = "eklenen";

fn line(ui: &mut Ui, id: (u64, usize), r: &mut Row, drop: &mut Option<usize>, n: usize) -> bool {
    let mut enter = false;
    let bounded = r.value.is_some() || r.kind == ADDED && r.text.contains('#');
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 6.0;
        let room = ui.available_width() - if bounded { 142.0 } else { 14.0 } - if r.kind == ADDED { 22.0 } else { 0.0 };
        ui.allocate_ui_with_layout(vec2(room, 26.0), Layout::left_to_right(Align::Center), |ui| {
            ui.set_width(room);
            check(ui, &mut r.on, "");
            if let Some(tier) = &r.tier {
                text(ui, tier, SMALL, grade(tier));
            }
            let kind = match r.kind.as_str() {
                "explicit" | "ozellik" | ADDED => String::new(),
                "toplam" => t("toplam", "total").into(),
                k => k.to_string(),
            };
            let ink = if r.on { INK } else { INK2 };
            let left = ui.available_width() - if kind.is_empty() { 0.0 } else { 62.0 };
            let (at, resp) = ui.allocate_exact_size(vec2(left, 22.0), Sense::click());
            name(ui, &resp, &r.text);
            cut(ui, at.min + vec2(0.0, 2.0), left, &r.text, BODY, ink);
            if !kind.is_empty() {
                muted(ui, kind);
            }
            if hand(resp).on_hover_text(&r.text).clicked() {
                r.on = !r.on;
            }
        });
        if bounded {
            let base = r.value;
            enter |= bound(ui, ("az", id), &mut r.min, base, &mut r.on);
            enter |= bound(ui, ("cok", id), &mut r.max, base, &mut r.on);
        }
        if r.kind == ADDED && link(ui, "×").clicked() {
            *drop = Some(n);
        }
    });
    enter
}

/// What the site answered, or why it did not.
fn state(ui: &mut Ui, c: &Check, doing: Option<String>) {
    if c.busy {
        text(ui, doing.unwrap_or(t("İlanlar aranıyor…", "Searching the listings…").into()), 13.0, MOLTEN);
    } else if let Some(e) = &c.error {
        text(ui, e, 13.0, BAD);
    } else if c.link.is_none() && c.listings.is_empty() {
        muted(ui, t("Fiyat poe.ninja'dan. İlanlar için düğmeye bas.", "Price from poe.ninja. Press the button for listings."));
    } else if c.listings.is_empty() && c.rows.is_empty() {
        muted(ui, t("Trade sitesinde ilanı yok. Bunlar daha çok oyundaki Currency Exchange'de satılır.", "No listings on the trade site. These mostly sell on the in-game Currency Exchange."));
    } else if c.listings.is_empty() {
        text(ui, t("Benzeri satışta yok. Bazı satırları kapat ya da değerleri düşür.", "Nothing similar for sale. Switch off some lines or lower the values."), 13.0, AMBER);
    } else {
        let total = if c.total >= 10000 { t("10.000+", "10,000+").into() } else { whole(c.total as f64) };
        let more = if c.loosened { t(" · birebiri az, daha gevşek arandı", " · few exact ones, searched more loosely") } else { "" };
        muted(ui, tf!("{total} ilan, en ucuz {} tanesi{more}", "{total} listings, the cheapest {}{more}", c.listings.len()));
    }
}

/// One listing in a line; `true` when pressed.
fn listing(ui: &mut Ui, n: usize, l: &Listing, r: Rates, open: bool) -> bool {
    need_letters(ui.ctx(), &l.seller);
    let (at, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 25.0), Sense::click());
    name(ui, &resp, &format!("ilan {n}"));
    if !ui.is_rect_visible(at) {
        return resp.clicked();
    }
    let lit = resp.hovered() || open;
    ui.painter().rect_filled(at, 2.0, if lit { hex(0x22333a) } else { TILE });
    let x = |part: f32| at.left() + 8.0 + (at.width() - 16.0) * part;
    let y = at.top() + 3.5;
    let put = |from: f32, to: f32, s: &str, c: Color32| cut(ui, pos2(x(from), y), x(to) - x(from) - 6.0, s, 13.5, c);
    put(0.0, 0.25, &format!("{} {}", num(l.amount), l.currency), MOLTEN);
    let same = matches!(l.currency.as_str(), "divine") || l.currency == "exalted" && l.divine.is_some_and(|v| v < 1.0);
    if !same {
        put(0.25, 0.39, &format!("≈ {}", cost(l.divine, r)), INK2);
    }
    if l.ilvl > 0 {
        put(0.39, 0.49, &tf!("sv {}", "lv {}", l.ilvl), INK2);
    }
    put(0.49, 0.64, &old(l.age), INK2);
    put(0.64, 0.86, &l.seller, INK);
    let (word, ink) = match (l.instant, l.online) {
        (true, _) => (t("anında", "instant"), GOOD),
        (_, true) => (t("çevrimiçi", "online"), INK),
        _ => (t("çevrimdışı", "offline"), INK2),
    };
    put(0.86, 1.02, word, ink);
    hand(resp).clicked()
}

fn details(ui: &mut Ui, w: &World, c: &Check, l: &Listing) {
    Frame::new().fill(DEEP).inner_margin(Margin::symmetric(12, 8)).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.spacing_mut().item_spacing.y = 3.0;
        page::traits(ui, l, true);
        ui.add_space(3.0);
        row(ui, |ui| {
            if !l.instant && !l.whisper.is_empty() {
                if btn(ui, t("Mesaj at", "Whisper")).on_hover_text(&l.whisper).clicked() {
                    let line = l.whisper.clone();
                    w.aside(move |_| crate::chat::send(&line, crate::chat::Into::Chat));
                }
                copy_btn(ui, t("Mesajı kopyala", "Copy whisper"), &l.whisper, false);
            }
            if let Some(link) = &c.link {
                if btn(ui, t("Sitede al", "Buy on the site")).on_hover_text(t("Arama tarayıcında açılır; \"Travel to Hideout\" oradadır", "The search opens in your browser, with \"Travel to Hideout\"")).clicked() {
                    site(w, link);
                }
            }
        });
    });
}

fn site(w: &World, address: &str) {
    if let Err(e) = actions::open_site(address) {
        w.app.lock().tell(&e);
    }
}

fn foot(ui: &mut Ui, w: &World, c: &Check) {
    let rates = w.app.lock().rates();
    row(ui, |ui| {
        ui.spacing_mut().item_spacing.x = 14.0;
        if let Some(l) = &c.link {
            if link(ui, t("Trade sitesinde aç", "Open on the trade site")).clicked() {
                site(w, l);
            }
        }
        if link(ui, "poe2db").clicked() {
            site(w, &c.item.wiki());
        }
        if let Some(note) = c.best().and_then(|b| check::note(b.divine, rates, true)) {
            copy_btn(ui, &tf!("Kopyala: {note}", "Copy: {note}"), &note, false).on_hover_text(t("Stash'te eşyanın not alanına yapıştır", "Paste it into the item's note in your stash"));
        }
        if link(ui, t("Pencerede aç", "Open in the window")).clicked() {
            w.app.lock().lookup = false;
            super::shell::front();
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_wheel_turns_bounds() {
        assert_eq!((turn(100.0, true), turn(100.0, false)), (105.0, 95.0));
        assert_eq!((turn(3.0, true), turn(1.5, false)), (4.0, 1.4));
        assert_eq!(turn(0.0, false), -1.0);
    }

    #[test]
    fn values_have_a_unit() {
        let r = Rates { exalted: 300.0, chaos: 30.0 };
        assert_eq!(cost(Some(2.0), r), "2 div");
        assert_eq!(cost(Some(0.1), r), "30 ex");
        assert_eq!(cost(None, r), "–");
    }
}
