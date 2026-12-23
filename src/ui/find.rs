//! Hızlı arama: sayfalar, fiyatlar, kendi eşyaların, makrolar ve para hesabı.

use std::collections::HashMap;
use super::kit::*;
use super::{images, Ui, View};
use crate::actions;
use crate::data;
use crate::lang::t;
use crate::price::Market;
use egui::*;

#[derive(Default)]
pub struct Find {
    pub open: bool,
    text: String,
    index: Vec<Hit>,
    hits: Vec<usize>,
    picked: usize,
    /// The picked line has to be scrolled into view.
    follow: bool,
    fresh: bool,
}

#[derive(Clone)]
enum Do {
    Page(View),
    /// A part of the settings, and other words for it.
    Setting(&'static str, &'static str),
    Count(String),
    Reload,
    Macro(usize),
    Copy(String),
    /// Tab, column and row, and the item's key.
    Item(String, u32, u32, String),
    Recent(u64),
    Market(String),
    Mods(String),
}

struct Hit {
    text: String,
    key: String,
    right: String,
    /// Sign of a page or address of a picture.
    icon: String,
    weight: f32,
    what: Do,
}

const UNITS: [(&str, &str); 11] = [
    ("d", "divine"),
    ("div", "divine"),
    ("divine", "divine"),
    ("e", "exalted"),
    ("ex", "exalted"),
    ("exa", "exalted"),
    ("exalted", "exalted"),
    ("c", "chaos"),
    ("chaos", "chaos"),
    ("exalt", "exalted"),
    ("exalts", "exalted"),
];

/// Adds up amounts such as "2,5 div + 300 ex - 4 chaos" in divines; `None` if the text is something else.
fn tally(text: &str, exalted: f64, chaos: f64, market: Option<&Market>) -> Option<f64> {
    let text = text.trim().replace('−', "-");
    let mut parts: Vec<(f64, String)> = vec![(1.0, String::new())];
    for c in text.chars() {
        match c {
            '+' | '-' if parts.last()?.1.trim().is_empty() => parts.last_mut()?.0 = if c == '-' { -1.0 } else { 1.0 },
            '+' | '-' => parts.push((if c == '-' { -1.0 } else { 1.0 }, String::new())),
            c => parts.last_mut()?.1.push(c),
        }
    }
    let mut sum = 0.0;
    for (sign, p) in parts {
        let p = p.trim();
        let end = p.find(|c: char| !c.is_ascii_digit() && c != ',' && c != '.').unwrap_or(p.len());
        let n = crate::data::typed_number(&p[..end])?;
        let name = p[end..].trim().to_lowercase();
        let name = name.strip_prefix("x ").or(name.strip_prefix('×')).unwrap_or(&name).trim();
        let each = match UNITS.iter().find(|u| u.0 == name).map(|u| u.1) {
            Some("divine") => 1.0,
            Some("exalted") => 1.0 / exalted,
            Some(_) => 1.0 / chaos,
            None => {
                let plain = || market.into_iter().flat_map(|m| &m.entries).filter(|e| e.base.is_none());
                plain().find(|e| e.name.to_lowercase() == name).or_else(|| (name.len() > 3).then(|| plain().find(|e| e.name.to_lowercase().starts_with(name))).flatten())?.divine
            }
        };
        if !each.is_finite() || each <= 0.0 {
            return None;
        }
        sum += sign * n * each;
    }
    Some(sum)
}

/// Lower case for searching; the Turkish dotted İ is found by a plain i.
fn lower(s: &str) -> String {
    s.to_lowercase().replace('\u{307}', "")
}

fn index(u: &Ui) -> Vec<Hit> {
    let d = &u.d;
    let mut all: Vec<Hit> = vec![];
    let mut add = |text: String, right: String, icon: &str, weight: f32, what: Do| {
        let more = if let Do::Setting(_, words) = &what { lower(&format!(" {words}")) } else { String::new() };
        all.push(Hit { key: lower(&text) + &more, text, right, icon: icon.into(), weight, what });
    };
    for v in View::ALL {
        add(v.title().into(), t("sayfa", "page").into(), v.id(), 3.0, Do::Page(v));
    }
    for (id, title, words) in super::settings::parts() {
        add(title.into(), t("ayar", "setting").into(), "ayarlar", 2.5, Do::Setting(id, words));
    }
    for x in d.tabs.tabs.iter().filter(|x| x.count > 0) {
        add(tf!("{} sekmesini say", "Count tab {}", x.name), tf!("{} eşya", "{} items", x.count), "stash", 2.0, Do::Count(x.name.clone()));
    }
    if !d.account.is_empty() {
        add(t("Sekmeleri siteden yenile", "Read the tabs again").into(), String::new(), "stash", 1.0, Do::Reload);
    }
    if d.game {
        for (i, m) in d.prefs.makrolar.iter().enumerate() {
            add(m.ad.clone(), stand_in(&m.metin), "ticaret", 2.0, Do::Macro(i));
        }
    }
    for a in &u.kept.searches {
        add(a.ad.clone(), t("aramayı kopyala", "copy search").into(), "regex", 2.0, Do::Copy(a.metin.clone()));
    }
    for i in &d.items {
        let Some([x, y, ..]) = i.place else { continue };
        let tab = &d.tabs.tabs[i.tab].name;
        let cost = i.total.map_or(String::new(), |t| format!(" · {}", price(Some(t), d)));
        let icon = if i.icon.is_empty() { "stash" } else { &i.icon };
        add(i.name.clone(), tf!("{tab}, {x}. sütun {y}. satır{cost}", "{tab}, column {x} row {y}{cost}"), icon, 1.0, Do::Item(tab.clone(), x, y, i.key.clone()));
    }
    for r in &d.recent {
        let cost = r.divine.map_or(String::new(), |t| format!(" · {}", price(Some(t), d)));
        add(r.name.clone(), tf!("son bakılan{cost}", "looked at{cost}"), if r.icon.is_empty() { "fiyat" } else { &r.icon }, 1.0, Do::Recent(r.id));
    }
    // A unique can exist on two bases with very different prices.
    let mut names: HashMap<&str, usize> = HashMap::new();
    for e in u.market.iter().flat_map(|m| &m.entries) {
        *names.entry(&e.name).or_default() += 1;
    }
    for e in u.market.iter().flat_map(|m| &m.entries) {
        let twin = names[e.name.as_str()] > 1;
        let shown = e.base.as_ref().filter(|b| twin && !b.is_empty()).map_or(e.name.clone(), |b| format!("{}, {b}", e.name));
        add(shown, market_price(e, d), if e.image.is_empty() { "piyasa" } else { &e.image }, 0.0, Do::Market(e.name.clone()));
    }
    for g in data::tables().groups.keys() {
        add(tf!("{g} modları", "{g} mods"), t("mod listesi", "mod list").into(), "modlar", 0.0, Do::Mods(g.clone()));
    }
    all
}

fn search(f: &mut Find) {
    let text = lower(f.text.trim());
    let words: Vec<&str> = text.split_whitespace().collect();
    let all = f.index.iter().enumerate();
    f.hits = match words.first() {
        None => all.filter(|(_, h)| h.weight >= 2.0).map(|(i, _)| i).collect(),
        Some(first) => {
            let score = |h: &Hit| {
                let place = if h.key.starts_with(first) { 4.0 } else if h.key.contains(&format!(" {first}")) { 1.0 } else { 0.0 };
                h.weight + place - h.text.len() as f32 / 60.0
            };
            let mut v: Vec<(f32, usize)> = all.filter(|(_, h)| words.iter().all(|w| h.key.contains(w))).map(|(i, h)| (score(h), i)).collect();
            v.sort_by(|a, b| b.0.total_cmp(&a.0));
            v.into_iter().map(|x| x.1).collect()
        }
    };
    f.hits.truncate(40);
    f.picked = 0;
}

pub fn open(u: &mut Ui, first: &str) {
    u.find = Find { open: true, text: first.into(), index: index(u), fresh: true, follow: true, ..Default::default() };
    search(&mut u.find);
    u.ctx.request_repaint();
}

pub fn show(u: &mut Ui, ctx: &Context) {
    ctx.data_mut(|d| d.insert_temp(Id::new("bul açık"), u.find.open));
    if !u.find.open {
        return;
    }
    let screen = ctx.content_rect();
    let shade = Area::new(Id::new("perde")).order(Order::Middle).fixed_pos(screen.min).show(ctx, |ui| {
        let r = ui.allocate_response(screen.size(), Sense::click());
        ui.painter().rect_filled(screen, 0.0, Color32::from_rgba_unmultiplied(4, 9, 10, 178));
        r.clicked()
    });
    let keys = ctx.input_mut(|i| {
        let mut k = |k: Key| i.consume_key(Modifiers::NONE, k);
        (k(Key::ArrowDown), k(Key::ArrowUp), k(Key::Enter), k(Key::Escape))
    });
    if keys.3 || shade.inner {
        u.find.open = false;
        ctx.request_repaint();
        return;
    }
    let n = u.find.hits.len();
    if n > 0 && (keys.0 || keys.1) {
        u.find.picked = (u.find.picked + if keys.0 { 1 } else { n - 1 }) % n;
        u.find.follow = true;
    }
    let mut chosen = (keys.2 && n > 0).then_some(u.find.picked);
    let d = u.d.clone();
    // "5 div in ex": the amount alone, with the currency asked for in front.
    let (amount, to) = crate::price::asked(&u.find.text);
    let sum = tally(&amount, d.exalted, d.chaos, u.market.as_deref()).filter(|_| d.ready);
    let w = (screen.width() - 32.0).min(640.0);
    let at = pos2(screen.center().x - w / 2.0, screen.top() + screen.height() * 0.11);
    let f = &mut u.find;
    Area::new(Id::new("bul")).order(Order::Foreground).fixed_pos(at).show(ctx, |ui| {
        // An area offers only the height it had before, which would cut a longer list.
        ui.set_max_height(screen.bottom() - at.y);
        let look = Frame::new().fill(TILE).stroke(Stroke::new(1.0_f32, VERDIGRIS)).corner_radius(6).shadow(epaint::Shadow { offset: [0, 18], blur: 60, spread: 0, color: Color32::from_black_alpha(180) });
        look.show(ui, |ui| {
            ui.set_width(w);
            ui.spacing_mut().item_spacing.y = 0.0;
            let hint = RichText::new(t("Eşya, sayfa, makro ya da 2 div + 300 ex", "Item, page, macro or 2 div + 300 ex")).font(display(20.0)).color(INK2);
            let r = ui.add(TextEdit::singleline(&mut f.text).id(Id::new("bul yazı")).frame(false).font(display(20.0)).hint_text(hint).margin(Margin::symmetric(18, 14)).desired_width(w - 36.0));
            name(ui, &r, "arama kutusu");
            if std::mem::take(&mut f.fresh) {
                // The letter that opened the search is already typed; go on after it.
                r.request_focus();
                let mut s = text_edit::TextEditState::default();
                s.cursor.set_char_range(Some(text::CCursorRange::one(text::CCursor::new(f.text.chars().count()))));
                s.store(ui.ctx(), r.id);
            }
            if !r.has_focus() {
                r.request_focus();
            }
            if r.changed() {
                search(f);
                f.follow = true;
            }
            ui.painter().hline(ui.max_rect().x_range(), r.rect.bottom(), Stroke::new(1.0_f32, AXIS));
            if let Some(v) = sum {
                Frame::new().inner_margin(Margin::symmetric(18, 12)).show(ui, |ui| {
                    row(ui, |ui| {
                        let mut all = [("divine", 1.0), ("exalted", d.exalted), ("chaos", d.chaos)];
                        all.sort_by_key(|(unit, _)| Some(*unit) != to);
                        for (unit, k) in all {
                            ui.label(RichText::new(num(v * k)).font(display(25.0)).color(MOLTEN));
                            text(ui, unit, BODY, INK);
                        }
                    });
                });
            }
            if f.hits.is_empty() && sum.is_none() {
                empty(ui, t("Bir şey bulunamadı. Hesap için \"2 div + 300 ex\" gibi yaz.", "Nothing found. To calculate, write something like \"2 div + 300 ex\"."));
            }
            let high = (screen.height() * 0.56).min(460.0);
            ScrollArea::vertical().max_height(high).auto_shrink([false, true]).show(ui, |ui| {
                ui.add_space(6.0);
                for (i, h) in f.hits.iter().map(|h| &f.index[*h]).enumerate() {
                    let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 38.0), Sense::click());
                    name(ui, &resp, &format!("sonuç {}", h.text));
                    if resp.hovered() && ui.input(|i| i.pointer.delta() != Vec2::ZERO) {
                        f.picked = i;
                    }
                    if f.picked == i && f.follow {
                        ui.scroll_to_rect(r, None);
                    }
                    if resp.clicked() {
                        chosen = Some(i);
                    }
                    if !ui.is_rect_visible(r) {
                        continue;
                    }
                    let r = r.shrink2(vec2(6.0, 0.0));
                    if f.picked == i {
                        ui.painter().rect_filled(r, 4.0, RAISED);
                        ui.painter().rect_filled(Rect::from_min_size(r.min, vec2(3.0, r.height())), 0.0, MOLTEN);
                    }
                    let pic = Rect::from_center_size(pos2(r.left() + 26.0, r.center().y), Vec2::splat(26.0));
                    if h.icon.starts_with("https:") {
                        images::paint(ui, &h.icon, pic);
                    } else {
                        glyph(ui.painter(), &h.icon, pic.center(), 20.0, VERDIGRIS);
                    }
                    let right = ui.painter().layout_no_wrap(h.right.chars().take(60).collect(), body(SMALL), INK2);
                    let x = r.right() - 12.0 - right.size().x;
                    ui.painter().galley(pos2(x, r.center().y - right.size().y / 2.0), right, INK2);
                    let left = Rect::from_min_max(pos2(r.left() + 52.0, r.top()), pos2(x - 10.0, r.bottom()));
                    ui.painter().with_clip_rect(left.intersect(ui.clip_rect())).text(left.left_center(), Align2::LEFT_CENTER, &h.text, body(BODY), INK);
                    hand(resp);
                }
                ui.add_space(6.0);
            });
            f.follow = false;
        });
    });
    let Some(what) = chosen.and_then(|i| f.hits.get(i)).map(|h| f.index[*h].what.clone()) else { return };
    f.open = false;
    act(u, ctx, what);
}

fn act(u: &mut Ui, ctx: &Context, what: Do) {
    match what {
        Do::Page(v) => u.go(v),
        Do::Setting(id, _) => {
            super::settings::seek(ctx, id);
            u.go(View::Settings);
        }
        Do::Count(tab) => {
            u.app.select(Some(&tab));
            u.go(View::Stash);
        }
        Do::Reload => {
            u.app.list_tabs();
            u.go(View::Stash);
        }
        Do::Macro(i) => {
            if let Some(m) = u.d.prefs.makrolar.get(i).cloned() {
                u.aside(move |app| actions::run_macro(app, &m));
            }
        }
        Do::Copy(s) => {
            ctx.copy_text(s);
            u.app.lock().say(t("Arama metni kopyalandı", "Search text copied"));
        }
        Do::Item(tab, x, y, _) if u.d.game => u.point_at(&tab, x, y),
        Do::Item(tab, _, _, key) => {
            u.app.select(Some(&tab));
            u.stash.chosen = Some(key);
            u.go(View::Stash);
        }
        Do::Recent(id) => {
            u.app.check_recent(id);
            u.go(View::Check);
        }
        Do::Market(n) => {
            u.market_page.q = n;
            u.go(View::Market);
        }
        Do::Mods(g) => {
            u.kept.mods.group = g;
            u.save();
            u.go(View::Mods);
        }
    }
    u.refresh();
    ctx.request_repaint();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sums() {
        let m = Market::sample("Orb of Annulment", 300.0);
        let t = |s: &str| tally(s, 300.0, 30.0, Some(&m));
        let near = |s: &str, v: f64| assert!(t(s).is_some_and(|x| (x - v).abs() < 1e-9), "{s}: {:?}", t(s));
        near("2,5 div + 300 ex - 15 chaos", 3.0);
        near("150ex", 0.5);
        near("1.000 ex", 1000.0 / 300.0);
        near("1,000 ex + 1.5 div", 1000.0 / 300.0 + 1.5);
        near("-1 d + 2 divine", 1.0);
        near("2 orb of annulment", 2.0 * m.entries[0].divine);
        near("2 orb of ann", 2.0 * m.entries[0].divine);
        for no in ["", "div", "3", "5 elma", "waystone 15"] {
            assert_eq!(t(no), None, "{no}");
        }
    }
}
