//! Stash: hangi sekmenin sayılacağı, sekmenin oyundaki hâli, toplamlar ve eşya listesi.

use super::check::{box_glow, cut, grid, item_card, mods, together};
use super::kit::*;
use super::{images, Live, Ui};
use crate::actions;
use crate::app::{unix_now, Scope, Worth};
use crate::layout::TabKind;
use crate::report::{Entry, Known};
use egui::*;
use std::cmp::Ordering;
use std::collections::{BTreeMap, BTreeSet};

#[derive(Default)]
pub struct Page {
    /// The account field got the keyboard once by itself.
    asked: bool,
    /// Key of the item shown beside the grid.
    pub chosen: Option<String>,
    query: String,
    group: String,
    least: Least,
    sort: Sort,
    /// Keys of the list rows that are folded out.
    open: BTreeSet<String>,
    /// "My tab is not in the list" is folded out.
    help: bool,
    account: String,
    /// Height of the panel with the grid, which the one beside it matches.
    board: f32,
}

#[derive(Clone, Copy, Default, PartialEq)]
enum Least {
    #[default]
    Any,
    Exalted,
    Chaos,
    Divine,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Field {
    Name,
    Group,
    Tab,
    Stack,
    Unit,
    Exalted,
    Chaos,
    Divine,
    Source,
}

#[derive(Clone, Copy)]
struct Sort {
    col: Field,
    down: bool,
}

impl Default for Sort {
    fn default() -> Sort {
        Sort { col: Field::Divine, down: true }
    }
}

impl Field {
    fn title(self) -> &'static str {
        ["Eşya", "Tür", "Sekme", "Adet", "Birim (e)", "Exalted", "Chaos", "Divine", "Kaynak"][self as usize]
    }

    fn number(self) -> bool {
        !matches!(self, Field::Name | Field::Group | Field::Tab)
    }

    fn width(self) -> W {
        match self {
            Field::Name => W::Part(2.4),
            Field::Group | Field::Tab => W::Part(1.0),
            Field::Stack => W::Pt(46.0),
            Field::Source => W::Pt(58.0),
            _ => W::Pt(66.0),
        }
    }

    /// What fits: the rest is told in the folded out row.
    fn shown(wide: f32, all: bool) -> Vec<Field> {
        use Field::*;
        let list: &[Field] = match wide {
            w if w >= 720.0 => &[Name, Group, Tab, Stack, Unit, Exalted, Chaos, Divine, Source],
            w if w >= 560.0 => &[Name, Tab, Stack, Exalted, Chaos, Divine],
            _ => &[Name, Stack, Exalted, Divine],
        };
        list.iter().copied().filter(|c| all || *c != Tab).collect()
    }
}

/// Sorted by a column; things without a price always come last.
fn order(a: &Entry, b: &Entry, s: Sort) -> Ordering {
    let turn = |o: Ordering| if s.down { o.reverse() } else { o };
    let by = |a: Option<f64>, b: Option<f64>| match (a, b) {
        (Some(a), Some(b)) => turn(a.total_cmp(&b)),
        _ => b.is_some().cmp(&a.is_some()),
    };
    match s.col {
        Field::Name => turn(a.text.cmp(&b.text)),
        Field::Group => turn(a.group.cmp(b.group)),
        Field::Tab => turn(a.tab.cmp(&b.tab)),
        Field::Stack => turn(a.stack.cmp(&b.stack)),
        Field::Unit => by(a.unit, b.unit),
        Field::Source => by(a.unit.map(|_| a.samples as f64), b.unit.map(|_| b.samples as f64)),
        _ => by(a.total, b.total),
    }
}

fn worth<'a>(items: impl IntoIterator<Item = &'a Entry>) -> f64 {
    items.into_iter().filter_map(|i| i.total).sum()
}

fn waiting<'a>(items: impl IntoIterator<Item = &'a Entry>) -> usize {
    items.into_iter().filter(|i| i.known == Known::Waiting).count()
}

/// How bright an item is lit: 0 to 3.
fn light(total: Option<f64>, exalted: f64, chaos: f64) -> u8 {
    match total {
        Some(v) if v >= 1.0 => 3,
        Some(v) if v * chaos >= 5.0 => 2,
        Some(v) if v * exalted >= 5.0 => 1,
        _ => 0,
    }
}

fn kind_name(k: TabKind) -> &'static str {
    match k {
        TabKind::Normal => "12x12",
        TabKind::Quad => "quad",
        TabKind::Special => "özel",
    }
}

pub fn show(u: &mut Ui, ui: &mut egui::Ui) {
    let d = u.d.clone();
    if d.account.is_empty() {
        return first_steps(u, ui, true);
    }
    pick(u, ui, &d);
    let none = d.tabs.tabs.iter().all(|t| t.count == 0);
    if none && !d.loading && d.read_at.is_some() {
        first_steps(u, ui, false);
    }
    if d.scope == Scope::Nothing {
        if !d.items.is_empty() {
            empty(ui, "Saymak için yukarıdan bir sekme seç.");
        }
        return history(ui, &d);
    }
    let all = d.scope == Scope::All;
    let scoped: Vec<&Entry> = d.items.iter().filter(|i| all || i.tab == d.current).collect();
    let q = u.stash.query.trim().to_lowercase();
    let least = match u.stash.least {
        Least::Any => 0.0,
        Least::Exalted => 1.0 / d.exalted,
        Least::Chaos => 1.0 / d.chaos,
        Least::Divine => 1.0,
    };
    if !u.stash.group.is_empty() && !scoped.iter().any(|i| i.group == u.stash.group) {
        u.stash.group.clear();
    }
    let group = &u.stash.group;
    let fits = |i: &Entry| (q.is_empty() || i.text.contains(&q)) && (group.is_empty() || i.group == *group) && (least <= 0.0 || i.total.unwrap_or(0.0) >= least);
    let mut items: Vec<&Entry> = scoped.iter().copied().filter(|i| fits(i)).collect();

    let chosen = u.stash.chosen.clone().and_then(|k| scoped.iter().copied().find(|i| i.key == k));
    let side_by_side = ui.available_width() >= 620.0;
    let height = if side_by_side { u.stash.board } else { 0.0 };
    columns(ui, &[1.35, 1.0], 620.0, |ui, n| {
        let top = ui.cursor().top();
        if n == 0 {
            let match_: BTreeSet<&str> = items.iter().map(|i| i.key.as_str()).collect();
            section(ui, |ui| board(u, ui, &d, &scoped, &match_));
            let h = ui.min_rect().bottom() - top;
            if (h - u.stash.board).abs() > 0.5 {
                u.stash.board = h;
                ui.ctx().request_repaint();
            }
        } else {
            section(ui, |ui| {
                ui.set_min_height((height - 34.0).max(0.0));
                match chosen {
                    Some(i) => picked(u, ui, &d, i),
                    None => sums(ui, &d, &items),
                }
            });
        }
    });
    history(ui, &d);
    items.sort_by(|a, b| order(a, b, u.stash.sort));
    goods(u, ui, &d, &scoped, &items, all);
}

// ---- the first time ----

/// How to get from nothing to a counted stash. Also shown when the site knows no public tab.
fn first_steps(u: &mut Ui, ui: &mut egui::Ui, ask: bool) {
    section(ui, |ui| {
        h2(ui, if ask { "Üç adımda stash'ini say" } else { "Sekmen neden görünmüyor?" });
        let steps = [
            ("Sekmeni public yap", "Oyunda saymak istediğin stash sekmesini public yap ama fiyat yazma. Fiyat yazmadıkça eşyaların satışa çıkmaz, yalnızca sitede görünür."),
            ("Hesap adını yaz", "Isim#1234 biçiminde. Public sekmelerini bulmak için gerekiyor ve yalnızca pathofexile.com'a gönderilir."),
            ("Sekmeyi seç ve say", "Sekmelerin burada listelenir, birine tıklayınca fiyatlar gelmeye başlar. Yeni public yaptığın sekmenin siteye düşmesi birkaç dakika sürebilir."),
        ];
        ui.add_space(4.0);
        for (n, (title, more)) in steps.into_iter().enumerate() {
            let top = ui.cursor().min;
            let now = n == usize::from(ask);
            let r = Frame::new().inner_margin(Margin { left: 46, right: 0, top: 4, bottom: 10 }).show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.spacing_mut().item_spacing.y = 3.0;
                text(ui, title, 15.0, if now { MOLTEN } else { INK });
                text(ui, more, BODY, INK2);
                if n == 1 && ask {
                    ui.add_space(5.0);
                    account(u, ui);
                }
            });
            let c = top + vec2(16.0, 18.0);
            if n < 2 {
                ui.painter().vline(c.x, c.y + 14.0..=r.response.rect.bottom() + 11.0, Stroke::new(2.0_f32, if ask && n == 0 { AMBER } else { LINE }));
            }
            if now {
                glow(ui.painter(), c, 14.0, 0.6);
            }
            ui.painter().circle(c, 14.0, if now { Color32::from_rgb(29, 26, 16) } else { VOID }, Stroke::new(1.5_f32, if now { MOLTEN } else { AXIS }));
            ui.painter().text(c, Align2::CENTER_CENTER, n + 1, body(14.0), if now { MOLTEN } else { INK2 });
        }
    });
}

fn account(u: &mut Ui, ui: &mut egui::Ui) {
    let mut save = false;
    let name = row(ui, |ui| {
        let f = field(ui, &mut u.stash.account, "Isim#1234", 230.0);
        // The first thing to do here, so typing can start at once.
        if !std::mem::replace(&mut u.stash.asked, true) {
            f.request_focus();
        }
        save = f.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
        save |= main_btn(ui, "Kaydet").clicked();
        f
    });
    if save {
        let r = actions::set_account(&u.app, &u.stash.account);
        if !u.run(r) {
            name.request_focus();
        }
    }
}

// ---- tabs ----

fn pick(u: &mut Ui, ui: &mut egui::Ui, d: &Live) {
    let tabs: Vec<usize> = (0..d.tabs.tabs.len()).filter(|i| d.tabs.tabs[*i].count > 0).collect();
    section(ui, |ui| {
        let busy = d.loading.then(|| d.activity.clone().unwrap_or("Okunuyor…".into()));
        let read = d.read_at.map(|t| {
            let local = to_local(t);
            format!("{} itibarıyla", if unix_now().saturating_sub(t) > 43200 { when(local) } else { hour(local) })
        });
        let line: Vec<String> = busy.clone().filter(|_| !tabs.is_empty()).into_iter().chain(read).collect();
        between(ui, 520.0, |ui, side| {
            if side == 0 {
                h2(ui, "Hangi sekmeyi sayayım?");
                return;
            }
            if ui.add_enabled_ui(!d.loading, |ui| btn(ui, "Siteden yenile")).inner.clicked() {
                u.app.list_tabs();
                u.run(Ok(()));
            }
            muted(ui, line.join(" · "));
        });
        ui.add_space(4.0);
        if tabs.is_empty() {
            let t = match (&busy, d.read_at) {
                (Some(b), _) => if d.activity.is_some() { b } else { "Sekmelerin siteden okunuyor…" },
                (_, None) => "Sekmeler henüz okunamadı.",
                _ => "Sitede gösterilecek public sekme bulunamadı.",
            };
            text(ui, t, BODY, INK2);
        } else {
            cards(u, ui, d, &tabs);
        }
        if !d.hidden.is_empty() {
            ui.add_space(4.0);
            row(ui, |ui| {
                muted(ui, "Gizli sekmeler:");
                for t in &d.hidden {
                    if link(ui, &format!("{} ({} eşya), göster", t.name, t.count)).clicked() {
                        u.app.hide_tab(&t.name, false);
                        u.run(Ok(()));
                    }
                }
            });
        }
        if link(ui, if u.stash.help { "Sekmem listede yok, kapat" } else { "Sekmem listede yok" }).clicked() {
            u.stash.help = !u.stash.help;
        }
        if u.stash.help {
            muted(ui, "Liste pathofexile.com trade sitesinden gelir. Sekmenin oyunda public olması ve içinde eşya olması gerekir; boş sekme görünmez. Yeni public yaptığın ya da değiştirdiğin sekmenin siteye düşmesi birkaç dakika, bazen daha uzun sürer. Aynı adlı iki sekme tek sekme gibi görünür.");
        }
        if d.scope != Scope::Nothing {
            tools(u, ui, d);
        }
    });
}

/// The tabs as in the game's stash, one more for all of them.
fn cards(u: &mut Ui, ui: &mut egui::Ui, d: &Live, tabs: &[usize]) {
    let more = usize::from(tabs.len() > 1);
    let (gap, high) = (4.0, 70.0);
    let full = ui.available_width();
    let per = (((full + gap) / (150.0 + gap)) as usize).max(1);
    let w = ((full + gap) / per as f32 - gap).min(168.0);
    let mut hit: Option<Option<usize>> = None;
    for (line, part) in (0..tabs.len() + more).collect::<Vec<_>>().chunks(per).enumerate() {
        let (r, _) = ui.allocate_exact_size(vec2(full, high), Sense::hover());
        for (i, n) in part.iter().enumerate() {
            let tab = tabs.get(*n).copied();
            let c = Rect::from_min_size(r.min + vec2(i as f32 * (w + gap), 0.0), vec2(w, high - 1.0));
            let items: Vec<&Entry> = d.items.iter().filter(|i| tab.is_none_or(|t| i.tab == t)).collect();
            let (title, info, on) = match tab {
                Some(t) => {
                    let p = &d.tabs.tabs[t];
                    let kind = if p.public { kind_name(p.kind) } else { "tek tek okunan" };
                    (p.name.as_str(), format!("{} eşya · {kind}", p.count), d.scope == Scope::Tab && d.current == t)
                }
                None => ("Hepsi", format!("{} eşya · {} sekme", items.len(), tabs.len()), d.scope == Scope::All),
            };
            let (left, all) = (waiting(items.iter().copied()), items.len());
            let state = match left {
                0 => format!("{} divine", num(worth(items.iter().copied()))),
                _ if on => format!("Sayılıyor: {} / {all}", all - left),
                _ if left < all => format!("{} / {all} sayıldı", all - left),
                _ => "Sayılmadı".into(),
            };
            let resp = ui.interact(c, ui.id().with(("sekme", line, i)), Sense::click());
            name(ui, &resp, &format!("sekme {title}"));
            let round = CornerRadius { nw: 5, ne: 5, sw: 0, se: 0 };
            let fill = if on || resp.hovered() { RAISED } else { TILE };
            ui.painter().rect(c, round, fill, Stroke::new(1.0_f32, if on { AXIS } else { LINE }), StrokeKind::Inside);
            if on {
                ui.painter().rect_filled(Rect::from_min_size(c.min, vec2(w, 3.0)), CornerRadius { nw: 5, ne: 5, sw: 0, se: 0 }, MOLTEN);
            }
            need_letters(ui.ctx(), title);
            let at = c.min + vec2(12.0, 8.0);
            cut(ui, at, w - 24.0, title, 15.0, INK);
            cut(ui, at + vec2(0.0, 21.0), w - 24.0, &info, SMALL, INK2);
            cut(ui, at + vec2(0.0, 38.0), w - 24.0, &state, BODY, if left > 0 { INK2 } else { MOLTEN });
            focus_ring(ui, &resp, c, 4.0);
            if hand(resp).clicked() {
                hit = Some(tab);
            }
        }
        // The rule under the tabs runs to the edges of the panel.
        ui.painter().rect_filled(Rect::from_min_max(pos2(r.left() - 16.0, r.bottom() - 2.0), pos2(r.right() + 16.0, r.bottom())), 0.0, AXIS);
    }
    if let Some(tab) = hit {
        u.stash.chosen = None;
        u.app.select(tab.map(|t| d.tabs.tabs[t].name.as_str()));
        u.run(Ok(()));
    }
}

/// How the counting goes and how the open tab is drawn over the game.
fn tools(u: &mut Ui, ui: &mut egui::Ui, d: &Live) {
    let one = d.scope == Scope::Tab;
    let Some(page) = d.tabs.tabs.get(d.current) else { return };
    let items: Vec<&Entry> = d.items.iter().filter(|i| !one || i.tab == d.current).collect();
    let (all, left) = (items.len(), waiting(items));
    let what = if one { &page.name } else { "Tüm sekmeler" };
    let state = if left > 0 { format!("{what}: {} / {all} eşya fiyatlandı", all - left) } else { format!("{what}: tamamlandı") };
    ui.add_space(6.0);
    match d.activity.as_ref().filter(|_| left > 0) {
        None => {
            text(ui, &state, 15.0, INK);
        }
        Some(a) => between(ui, 560.0, |ui, side| {
            if side == 0 { text(ui, &state, 15.0, INK) } else { muted(ui, a) };
        }),
    }
    if left > 0 {
        let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 5.0), Sense::hover());
        let r = r.shrink2(vec2(0.0, 1.0));
        ui.painter().rect_filled(r, 0.0, LINE);
        let done = Rect::from_min_size(r.min, vec2(r.width() * (all - left) as f32 / all as f32, r.height()));
        if done.width() > 0.0 {
            box_glow(ui.painter(), done.shrink(2.0));
            ui.painter().rect_filled(done, 0.0, MOLTEN);
        }
        if left > 5 && d.activity.is_some() {
            muted(ui, "Site az soru kabul ettiği için eşya başına yaklaşık 2 dakika sürer. Sayım kendiliğinden devam eder, bu sırada oyunda fiyat bakabilirsin.");
        }
    }
    if one {
        ui.add_space(2.0);
        row(ui, |ui| {
            let mut on = d.visible;
            if check(ui, &mut on, "Fiyatları oyunda göster").changed() {
                actions::show(&u.app, on);
                u.run(Ok(()));
            }
            let (mut kind, mut folder, mut set) = (page.kind, page.folder, false);
            together(ui, "düzen yazısı", |ui| {
                say(ui, "Düzen");
                set |= combo(ui, "düzen", &[(TabKind::Normal, "Normal (12x12)"), (TabKind::Quad, "Quad (24x24)"), (TabKind::Special, "Özel (currency vb.)")], &mut kind);
            });
            set |= check(ui, &mut folder, "Sekme bir klasörün içinde").on_hover_text("Fiyatlar oyunda eşyaların biraz yukarısında kalıyorsa işaretle").changed();
            if set {
                u.app.set_layout(kind, folder);
                u.run(Ok(()));
            }
            if page.public && link(ui, "Bu sekmeyi gizle").clicked() {
                u.app.hide_tab(&page.name, true);
                u.run(Ok(()));
            }
        });
    }
    let hint = if !one {
        "Fiyatları oyunda eşyaların üzerinde görmek için tek bir sekme seç."
    } else if page.kind == TabKind::Special && page.public {
        "Özel sekmelerde eşyaların oyundaki yeri bilinmediği için fiyatlar yalnızca aşağıdaki listede."
    } else if !d.game {
        "Path of Exile 2 açık değil. Açınca fiyatlar stash'in üzerinde görünür."
    } else {
        "Oyunda stash'i açıp bu sekmeye geç, fiyatlar eşyaların üzerinde görünür. Başka sekmeye geçince buradan da onu seç."
    };
    muted(ui, hint);
}

// ---- the grid ----

/// The tabs as they look in the game, lit by value.
fn board(u: &mut Ui, ui: &mut egui::Ui, d: &Live, scoped: &[&Entry], fits: &BTreeSet<&str>) {
    let tabs: Vec<usize> = if d.scope == Scope::All { (0..d.tabs.tabs.len()).filter(|t| d.tabs.tabs[*t].count > 0).collect() } else { vec![d.current] };
    let many = tabs.len() > 1;
    let per = if many { ((ui.available_width() + 14.0) / 244.0).max(1.0) as usize } else { 1 }.min(tabs.len()).max(1);
    ui.spacing_mut().item_spacing.y = 14.0;
    for (n, line) in tabs.chunks(per).enumerate() {
        ui.push_id(n, |ui| {
            columns(ui, &vec![1.0; per], 0.0, |ui, i| {
                let Some(tab) = line.get(i) else { return };
                let t = &d.tabs.tabs[*tab];
                let own: Vec<&Entry> = scoped.iter().copied().filter(|i| i.tab == *tab).collect();
                ui.spacing_mut().item_spacing.y = 5.0;
                if many {
                    let line = format!("{}: {} divine", t.name, num(worth(own.iter().copied())));
                    let w = ui.available_width();
                    let (r, _) = ui.allocate_exact_size(vec2(w, 17.0), Sense::hover());
                    cut(ui, r.min, w, &line, SMALL, INK2);
                }
                let (placed, mut loose): (Vec<&Entry>, Vec<&Entry>) = own.into_iter().partition(|i| i.place.is_some() && t.kind != TabKind::Special);
                let mut cells: Vec<(&Entry, Rect)> = vec![];
                if !placed.is_empty() {
                    let k = t.kind.cells().max(1);
                    let (r, _) = ui.allocate_exact_size(Vec2::splat(ui.available_width()), Sense::hover());
                    let step = r.width() / k as f32;
                    ui.painter().rect_filled(r, 0.0, Color32::from_rgb(6, 12, 13));
                    for i in 1..k {
                        let at = i as f32 * step;
                        ui.painter().vline(r.left() + at, r.y_range(), Stroke::new(1.0_f32, LINE));
                        ui.painter().hline(r.x_range(), r.top() + at, Stroke::new(1.0_f32, LINE));
                    }
                    ui.painter().rect_stroke(r, 0.0, Stroke::new(1.0_f32, AXIS), StrokeKind::Inside);
                    cells.extend(placed.into_iter().filter_map(|i| {
                        let [x, y, w, h] = i.place?.map(|v| v as f32);
                        Some((i, Rect::from_min_size(r.min + vec2(x - 1.0, y - 1.0) * step, vec2(w, h) * step)))
                    }));
                }
                if !loose.is_empty() {
                    loose.sort_by(|a, b| b.total.unwrap_or(-1.0).total_cmp(&a.total.unwrap_or(-1.0)));
                    let places = grid(ui, loose.len(), 54.0, |w| w, 3.0);
                    cells.extend(loose.into_iter().zip(places));
                }
                // The bright ones shine over their neighbours, the chosen one is framed above all.
                cells.sort_by_key(|(i, _)| (u.stash.chosen.as_deref() == Some(&i.key), light(i.total, d.exalted, d.chaos) == 3));
                for (i, r) in cells {
                    cell(u, ui, d, i, r, fits.contains(i.key.as_str()), many);
                }
            });
        });
    }
}

fn cell(u: &mut Ui, ui: &mut egui::Ui, d: &Live, i: &Entry, r: Rect, fits: bool, small: bool) {
    if !ui.is_rect_visible(r) {
        return;
    }
    let resp = ui.interact(r, ui.id().with(("goz", i.tab, i.n)), Sense::click());
    name(ui, &resp, &format!("göz {}", i.name));
    let r = r.shrink(0.5);
    let bright = light(i.total, d.exalted, d.chaos);
    let on = u.stash.chosen.as_deref() == Some(&i.key);
    if !fits {
        ui.set_opacity(0.18);
    }
    let (fill, line) = match bright {
        3 => (Color32::from_rgb(74, 57, 31), MOLTEN),
        2 => (fade(AMBER, 0.13), fade(AMBER, 0.75)),
        1 => (fade(VERDIGRIS, 0.09), fade(AMBER, 0.35)),
        _ => (fade(VERDIGRIS, 0.09), Color32::TRANSPARENT),
    };
    if bright == 3 {
        box_glow(ui.painter(), r);
    }
    let line = if resp.hovered() { INK } else { line };
    ui.painter().rect(r, 0.0, fill, Stroke::new(1.0_f32, line), StrokeKind::Inside);
    if !images::paint(ui, &i.icon, r.shrink2(r.size() * 0.04)) {
        let job = egui::text::LayoutJob::simple(i.name.clone(), body(11.0), INK2, (r.width() - 4.0).max(8.0));
        let g = ui.painter().layout_job(job);
        let at = r.center() - g.size().min(r.size() - Vec2::splat(4.0)) / 2.0;
        ui.painter().with_clip_rect(r.intersect(ui.clip_rect())).galley(at, g, INK2);
    }
    // In a quad tab there is no room for digits; light and tooltip tell the value.
    if !small && r.width() >= 30.0 {
        let (t, c) = match i.total {
            None => (if i.known == Known::Waiting { "…" } else { "–" }.into(), INK2),
            Some(v) if v >= 1.0 => (format!("{}d", num(v)), MOLTEN),
            Some(v) => (format!("{}e", num(v * d.exalted)), INK),
        };
        let mut size = (r.width() * 0.26).clamp(9.0, 13.0);
        let mut g = ui.painter().layout_no_wrap(t.clone(), body(size), c);
        while g.size().x > r.width() && size > 7.0 {
            size -= 1.0;
            g = ui.painter().layout_no_wrap(t.clone(), body(size), c);
        }
        let b = Rect::from_min_max(pos2(r.left() + 1.0, r.bottom() - g.size().y - 1.0), r.max - vec2(1.0, 1.0));
        ui.painter().rect_filled(b, 0.0, Color32::from_rgba_unmultiplied(5, 10, 11, 199));
        ui.painter().galley(b.center() - g.size() / 2.0, g, c);
    }
    ui.set_opacity(1.0);
    if on {
        ui.painter().rect_stroke(r, 0.0, Stroke::new(2.0_f32, INK), StrokeKind::Outside);
    }
    focus_ring(ui, &resp, r, 0.0);
    let value = i.total.map_or(i.known.text().into(), |v| format!("{} div · {} ex · {} c", num(v), num(v * d.exalted), num(v * d.chaos)));
    let base = if i.base == i.name { String::new() } else { i.base.clone() };
    let count = if i.stack > 1 { format!("{} adet", whole(i.stack as f64)) } else { String::new() };
    if hand(tip(resp, &[i.name.clone(), base, count, value])).clicked() {
        u.stash.chosen = (!on).then(|| i.key.clone());
    }
}

// ---- beside the grid ----

fn sums(ui: &mut egui::Ui, d: &Live, items: &[&Entry]) {
    ui.spacing_mut().item_spacing.y = 8.0;
    h2(ui, "Toplam değer");
    ui.add_space(4.0);
    let total = worth(items.iter().copied());
    tiles(ui, true, &[(num(total), "Divine"), (num(total * d.exalted), "Exalted"), (num(total * d.chaos), "Chaos")]);
    ui.add_space(6.0);
    let priced = items.iter().filter(|i| i.total.is_some()).count();
    let none = items.iter().filter(|i| i.known == Known::NoListing).count();
    let top = items.iter().filter(|i| i.total.is_some()).max_by(|a, b| a.total.unwrap_or(0.0).total_cmp(&b.total.unwrap_or(0.0)));
    fact(ui, "Fiyatlanan eşya", &format!("{} / {}", whole(priced as f64), whole(items.len() as f64)));
    if none > 0 {
        fact(ui, "Benzer ilan yok", &whole(none as f64));
    }
    fact(ui, "En değerli", &top.map_or("–".into(), |t| format!("{} ({} d)", t.name, opt(t.total))));
    ui.add_space(10.0);
    text(ui, "Türe göre değer (divine)", 13.0, INK2);
    let mut groups: BTreeMap<&str, f64> = BTreeMap::new();
    items.iter().filter_map(|i| Some((i.group, i.total?))).for_each(|(g, v)| *groups.entry(g).or_default() += v);
    let mut groups: Vec<(&str, f64)> = groups.into_iter().collect();
    groups.sort_by(|a, b| b.1.total_cmp(&a.1));
    if groups.is_empty() {
        text(ui, "Henüz fiyatlanan eşya yok", BODY, INK2);
        return;
    }
    let max = groups[0].1.max(f64::MIN_POSITIVE);
    let wide = |s: &str| ui.painter().layout_no_wrap(s.into(), body(BODY), INK).size().x;
    let (a, b) = groups.iter().fold((0.0f32, 0.0f32), |(a, b), (g, v)| (a.max(wide(g)), b.max(wide(&num(*v)))));
    ui.spacing_mut().item_spacing.y = 4.0;
    for (g, v) in groups {
        let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 20.0), Sense::hover());
        let p = ui.painter();
        p.text(r.left_center(), Align2::LEFT_CENTER, g, body(BODY), INK);
        p.text(r.right_center(), Align2::RIGHT_CENTER, num(v), body(BODY), INK);
        let track = Rect::from_min_max(pos2(r.left() + a + 10.0, r.center().y - 5.0), pos2(r.right() - b - 10.0, r.center().y + 5.0));
        p.vline(track.left(), track.y_range(), Stroke::new(1.0_f32, AXIS));
        let w = (track.width() * (v / max) as f32).max(2.0);
        let round = CornerRadius { ne: 3, se: 3, ..CornerRadius::ZERO };
        p.rect_filled(Rect::from_min_size(track.min, vec2(w, 10.0)), round, if resp.hovered() { INK2 } else { VERDIGRIS });
        let share = if total > 0.0 { v / total * 100.0 } else { 0.0 };
        tip(resp, &[g.into(), format!("{} divine", num(v)), format!("toplamın %{} kadarı", whole(share))]);
    }
}

/// A name on the left and its value on the right.
fn fact(ui: &mut egui::Ui, k: &str, v: &str) {
    let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 18.0), Sense::hover());
    let left = ui.painter().text(r.left_center(), Align2::LEFT_CENTER, k, body(BODY), INK2);
    let mut job = egui::text::LayoutJob::simple_singleline(v.into(), body(BODY), INK);
    job.wrap = egui::text::TextWrapping::truncate_at_width(r.right() - left.right() - 14.0);
    let g = ui.painter().layout_job(job);
    let cut = g.elided;
    ui.painter().galley(pos2(r.right() - g.size().x, r.center().y - g.size().y / 2.0), g, INK);
    if cut {
        resp.on_hover_text(v);
    }
}

fn source(i: &Entry) -> String {
    match i.known {
        Known::Priced if i.samples >= 99 => "Piyasa fiyatı".into(),
        Known::Priced => format!("{} ilanın ortalaması{}", i.samples, if i.samples < 3 { ", kaba tahmin" } else { "" }),
        k => k.text().into(),
    }
}

fn picked(u: &mut Ui, ui: &mut egui::Ui, d: &Live, i: &Entry) {
    ui.spacing_mut().item_spacing.y = 9.0;
    if link(ui, "Toplam değere dön").clicked() {
        u.stash.chosen = None;
    }
    let mut line = vec![];
    if i.ilvl > 0 {
        line.push(format!("eşya seviyesi {}", i.ilvl));
    }
    if i.stack > 1 {
        line.push(format!("{} adet", whole(i.stack as f64)));
    }
    if i.corrupted {
        line.push("corrupted".into());
    }
    item_card(ui, &i.icon, &i.name, &i.base, i.rarity, &line.join(" · "), |ui| mods(ui, &i.mods));
    ui.add_space(5.0);
    let tile = |k: f64| opt(i.total.map(|t| t * k));
    tiles(ui, true, &[(tile(1.0), "Divine"), (tile(d.exalted), "Exalted"), (tile(d.chaos), "Chaos")]);
    muted(ui, source(i));
    let tab = &d.tabs.tabs[i.tab];
    row(ui, |ui| {
        if main_btn(ui, "Benzer ilanlara bak").clicked() {
            look(u, i);
        }
        if let Some([x, y, ..]) = i.place.filter(|_| d.game && tab.kind != TabKind::Special) {
            if btn(ui, "Oyunda göster").clicked() {
                u.point_at(&tab.name, x, y);
            }
        }
    });
}

fn look(u: &mut Ui, i: &Entry) {
    let r = actions::check_listed(&u.app, i.tab, i.n);
    if u.run(r) {
        u.check.waiting = true;
        u.go(super::View::Check);
    }
}

// ---- the list ----

fn goods(u: &mut Ui, ui: &mut egui::Ui, d: &Live, scoped: &[&Entry], items: &[&Entry], all: bool) {
    list(ui, |ui| {
        pad(ui, |ui| {
            between(ui, 560.0, |ui, side| {
                if side == 0 {
                    h2(ui, "Eşyalar");
                    return;
                }
                // Given from right to left.
                field(ui, &mut u.stash.query, "Eşya, taban veya mod ara", 190.0);
                let least = [(Least::Any, "Her değer"), (Least::Exalted, "en az 1 exalted"), (Least::Chaos, "en az 1 chaos"), (Least::Divine, "en az 1 divine")];
                combo(ui, "en az", &least, &mut u.stash.least);
                let kinds: BTreeSet<&str> = scoped.iter().map(|i| i.group).collect();
                let kinds: Vec<(String, &str)> = std::iter::once((String::new(), "Tüm türler")).chain(kinds.into_iter().map(|g| (g.to_string(), g))).collect();
                combo(ui, "tür", &kinds, &mut u.stash.group);
            });
        });
        let cols = Field::shown(ui.available_width(), all);
        let t = Table::new(ui, &cols.iter().map(|c| (c.width(), c.number())).collect::<Vec<_>>());
        t.row(ui, 30.0, false, |ui, n| heading(ui, cols[n], &mut u.stash.sort));
        for i in items {
            let open = u.stash.open.contains(&i.key);
            let r = t.filled(ui, 46.0, true, if open { RAISED } else { Color32::TRANSPARENT }, |ui, n| value(ui, d, i, cols[n]));
            name(ui, &r, &format!("satır {}", i.name));
            if r.clicked() {
                if open {
                    u.stash.open.remove(&i.key);
                } else {
                    u.stash.open.insert(i.key.clone());
                }
            }
            if open {
                details(u, ui, d, i, &cols);
            }
        }
        if items.is_empty() {
            empty(ui, "Bu filtreye uyan eşya yok.");
        }
    });
}

fn heading(ui: &mut egui::Ui, c: Field, s: &mut Sort) {
    let on = s.col == c;
    let arrow = if !on { "" } else if s.down { "↓" } else { "↑" };
    // The arrow stands on the far side, so headings of numbers stay flush with their digits.
    let label = if c.number() { format!("{arrow} {}", c.title()) } else { format!("{} {arrow}", c.title()) };
    let r = ui.add(Label::new(RichText::new(label.trim()).font(body(13.0)).color(if on { MOLTEN } else { INK2 })).sense(Sense::click()));
    name(ui, &r, &format!("başlık {}", c.title()));
    focus_ring(ui, &r, r.rect, 2.0);
    if hand(r).clicked() {
        *s = Sort { col: c, down: if on { !s.down } else { c.number() } };
    }
}

fn value(ui: &mut egui::Ui, d: &Live, i: &Entry, c: Field) {
    match c {
        Field::Name => {
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 1.0;
                ui.add_space(5.0);
                text(ui, &i.name, BODY, rarity(i.rarity));
                let r = format!("{:?}", i.rarity);
                muted(ui, if i.base == i.name { r } else { format!("{} · {r}", i.base) });
            });
        }
        Field::Group => {
            say(ui, i.group);
        }
        Field::Tab => {
            say(ui, &d.tabs.tabs[i.tab].name);
        }
        Field::Stack => {
            say(ui, whole(i.stack as f64));
        }
        Field::Unit => {
            say(ui, opt(i.unit.map(|v| v * d.exalted)));
        }
        Field::Exalted if i.total.is_none() => {
            muted(ui, if i.known == Known::Failed { "hata" } else { i.known.text() }).on_hover_text(i.known.text());
        }
        Field::Exalted => {
            say(ui, opt(i.total.map(|v| v * d.exalted)));
        }
        Field::Chaos => {
            say(ui, opt(i.total.map(|v| v * d.chaos)));
        }
        Field::Divine => {
            text(ui, opt(i.total), BODY, if i.total.is_some_and(|v| v >= 1.0) { MOLTEN } else { INK });
        }
        Field::Source => {
            let t = match i.known {
                Known::Priced if i.samples >= 99 => "piyasa".into(),
                Known::Priced => format!("{} ilan", i.samples),
                _ => "–".into(),
            };
            say(ui, t);
        }
    }
}

fn details(u: &mut Ui, ui: &mut egui::Ui, d: &Live, i: &Entry, cols: &[Field]) {
    let has = |c: Field| cols.contains(&c);
    let mut facts = vec![];
    if !has(Field::Group) {
        facts.push(i.group.to_string());
    }
    if !has(Field::Tab) && d.scope == Scope::All {
        facts.push(d.tabs.tabs[i.tab].name.clone());
    }
    if let Some([x, y, ..]) = i.place.filter(|_| d.tabs.tabs[i.tab].kind != TabKind::Special) {
        facts.push(format!("{x}. sütun, {y}. satır"));
    }
    if i.ilvl > 0 {
        facts.push(format!("eşya seviyesi {}", i.ilvl));
    }
    if i.corrupted {
        facts.push("corrupted".into());
    }
    if !has(Field::Source) && i.known != Known::Waiting {
        facts.push(source(i));
    } else if i.known == Known::Priced && i.samples < 3 {
        facts.push("az ilan var, fiyat kaba tahmin".into());
    }
    Frame::new().fill(TILE).inner_margin(Margin { left: 16, right: 16, top: 12, bottom: 14 }).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.spacing_mut().item_spacing.y = 3.0;
        ui.vertical_centered(|ui| {
            text(ui, if facts.is_empty() { "Ek bilgi yok".into() } else { facts.join(" · ") }, BODY, INK2);
            if !i.mods.is_empty() {
                ui.add_space(5.0);
                i.mods.iter().for_each(|m| mod_line(ui, m));
            }
            ui.add_space(7.0);
            if btn(ui, "Benzer ilanlara bak").clicked() {
                look(u, i);
            }
        });
    });
}

// ---- worth over time ----

fn history(ui: &mut egui::Ui, d: &Live) {
    let list: Vec<&Worth> = d.worth.iter().filter(|w| w.league == d.league).collect();
    let (Some(a), Some(b)) = (list.first(), list.last()) else { return };
    let diff = b.divine - a.divine;
    let info = if list.len() < 2 {
        "Tüm sekmelerin sayıldıkça buraya eklenir".to_string()
    } else {
        format!("İlk kayda göre {}{} divine", if diff >= 0.0 { "+" } else { "−" }, num(diff.abs()))
    };
    section(ui, |ui| {
        between(ui, 520.0, |ui, side| {
            if side == 0 { h2(ui, "Stash değerinin geçmişi") } else { muted(ui, &info) };
        });
        if list.len() < 2 {
            text(ui, format!("{} divine, {} eşya. Bir sonraki sayımdan sonra grafik çizilecek.", num(b.divine), b.items), BODY, INK2);
            return;
        }
        let points: Vec<(f64, f64, String)> = list.iter().map(|w| (w.at as f64, w.divine, format!("{} divine\n{} eşya · {}", num(w.divine), w.items, when(to_local(w.at))))).collect();
        line_chart(ui, &points, |x| when(to_local(x as u64)));
    });
}

/// Values over time with a readout under the cursor: x, y and what the readout says, its first line larger.
pub fn line_chart(ui: &mut egui::Ui, points: &[(f64, f64, String)], day: impl Fn(f64) -> String) {
    let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 170.0), Sense::hover());
    let plot = Rect::from_min_max(r.min + vec2(46.0, 12.0), r.max - vec2(12.0, 24.0));
    let span = |f: fn(&(f64, f64, String)) -> f64| points.iter().map(f).fold((f64::INFINITY, f64::NEG_INFINITY), |(a, b), v| (a.min(v), b.max(v)));
    let ((x0, x1), (y0, y1)) = (span(|p| p.0), span(|p| p.1));
    let pad = [(y1 - y0) * 0.12, y1 * 0.1, 1.0].into_iter().find(|v| *v > 0.0).unwrap_or(1.0);
    let (y0, y1) = ((y0 - pad).max(0.0), y1 + pad);
    let at = |x: f64, y: f64| {
        let wide = if x1 > x0 { x1 - x0 } else { 1.0 };
        pos2(plot.left() + ((x - x0) / wide) as f32 * plot.width(), plot.bottom() - ((y - y0) / (y1 - y0)) as f32 * plot.height())
    };
    let p = ui.painter();
    for f in [0.0, 0.5, 1.0] {
        let v = y0 + (y1 - y0) * f;
        let y = at(x0, v).y;
        p.hline(plot.x_range(), y, Stroke::new(1.0_f32, LINE));
        p.text(pos2(plot.left() - 6.0, y), Align2::RIGHT_CENTER, num(v), body(12.0), INK2);
    }
    p.text(pos2(plot.left(), r.bottom()), Align2::LEFT_BOTTOM, day(x0), body(12.0), INK2);
    p.text(pos2(plot.right(), r.bottom()), Align2::RIGHT_BOTTOM, day(x1), body(12.0), INK2);
    let line: Vec<Pos2> = points.iter().map(|q| at(q.0, q.1)).collect();
    p.add(Shape::line(line.clone(), Stroke::new(2.0_f32, VERDIGRIS)));
    let Some(mouse) = resp.hover_pos() else { return };
    let Some(n) = (0..line.len()).min_by(|a, b| (line[*a].x - mouse.x).abs().total_cmp(&(line[*b].x - mouse.x).abs())) else { return };
    p.vline(line[n].x, plot.y_range(), Stroke::new(1.0_f32, AXIS));
    p.circle(line[n], 5.0, MOLTEN, Stroke::new(2.0_f32, PANEL));
    resp.on_hover_ui_at_pointer(|ui| {
        ui.spacing_mut().item_spacing.y = 2.0;
        for (i, l) in points[n].2.lines().enumerate() {
            text(ui, l, 13.0, if i == 0 { INK } else { INK2 });
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::item::Rarity;

    fn entry(name: &str, total: Option<f64>) -> Entry {
        Entry {
            tab: 0,
            n: 0,
            name: name.into(),
            base: name.into(),
            rarity: Rarity::Rare,
            group: "Yüzük",
            stack: 1,
            unit: total,
            total,
            samples: 5,
            known: if total.is_some() { Known::Priced } else { Known::Waiting },
            place: None,
            ilvl: 0,
            corrupted: false,
            mods: vec![],
            icon: String::new(),
            key: name.into(),
            text: name.to_lowercase(),
        }
    }

    #[test]
    fn unpriced_items_stay_last() {
        let mut all = [entry("B", None), entry("a", Some(1.0)), entry("C", Some(3.0))];
        let mut names = |col, down| {
            all.sort_by(|a, b| order(a, b, Sort { col, down }));
            all.iter().map(|i| i.name.as_str()).collect::<String>()
        };
        assert_eq!([names(Field::Divine, true), names(Field::Divine, false), names(Field::Unit, true)], ["CaB", "aCB", "CaB"]);
        assert_eq!([names(Field::Name, false), names(Field::Name, true)], ["aBC", "CBa"]);
    }

    #[test]
    fn dear_items_shine() {
        let l = |v| light(v, 300.0, 30.0);
        assert_eq!([l(None), l(Some(0.01)), l(Some(0.02)), l(Some(0.2)), l(Some(1.0))], [0, 0, 1, 2, 3]);
    }
}
