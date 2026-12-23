//! Stash: hangi sekmenin sayılacağı, sekmenin oyundaki hâli, toplamlar ve eşya listesi.

use super::check::{box_glow, cut, grid, item_card, mods, together};
use super::kit::*;
use super::{images, Live, Ui};
use crate::actions;
use crate::app::{unix_now, Scope, Worth};
use crate::layout::TabKind;
use crate::lang::t as tr;
use crate::report::{group_name, Entry, Known};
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
    /// Tab whose history is drawn; empty for all together.
    line: String,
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

impl Least {
    fn text(self) -> &'static str {
        match self {
            Least::Any => tr("Hepsi", "All"),
            Least::Exalted => "≥ 1 exalted",
            Least::Chaos => "≥ 1 chaos",
            Least::Divine => "≥ 1 divine",
        }
    }
}

impl Field {
    fn title(self) -> &'static str {
        let (turkish, english) = [
            ("Eşya", "Item"),
            ("Tür", "Kind"),
            ("Sekme", "Tab"),
            ("Adet", "Count"),
            ("Birim (e)", "Each (e)"),
            ("Exalted", "Exalted"),
            ("Chaos", "Chaos"),
            ("Divine", "Divine"),
            ("Kaynak", "Source"),
        ][self as usize];
        tr(turkish, english)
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

/// What they are worth together, as far as they are counted.
fn sum(items: &[&Entry], d: &Live) -> String {
    let v = price(Some(worth(items.iter().copied())), d);
    match waiting(items.iter().copied()) + skipped(items) {
        0 => v,
        n if n == items.len() => "–".into(),
        _ => tf!("en az {v}", "at least {v}"),
    }
}

/// Those known to be worth at least `least` divines; all without a limit.
fn above<'a>(items: &[&'a Entry], least: f64) -> Vec<&'a Entry> {
    items.iter().copied().filter(|i| least <= 0.0 || i.total.is_some_and(|t| t >= least)).collect()
}

/// Priced, without a listing to compare with, and not known yet.
fn progress(items: &[&Entry]) -> [usize; 3] {
    let priced = items.iter().filter(|i| i.total.is_some()).count();
    let none = items.iter().filter(|i| i.total.is_none() && i.known == Known::NoListing).count();
    [priced, none, items.len() - priced - none]
}

fn waiting<'a>(items: impl IntoIterator<Item = &'a Entry>) -> usize {
    items.into_iter().filter(|i| i.known == Known::Waiting).count()
}

/// Those the site was not asked about because they look cheap.
fn skipped(items: &[&Entry]) -> usize {
    items.iter().filter(|i| i.known == Known::Skipped).count()
}

/// Looks one of them up after all, or before the rest.
fn after_all(u: &mut Ui, ui: &mut egui::Ui, d: &Live, i: &Entry) {
    if i.known == Known::Waiting && (d.scope == Scope::All || i.tab == d.current) && btn(ui, tr("Önce bunu say", "Count this next")).clicked() {
        u.app.count_next(i.tab, i.n);
        u.app.lock().say(tf!("Sırada: {}", "Next: {}", i.name));
        u.run(Ok(()));
    }
    if i.known == Known::Skipped && btn(ui, tr("Yine de ara", "Look it up anyway")).on_hover_text(tr("Tier'ları düşük olduğu için siteye sorulmadı", "Its tiers are low, so the site was not asked")).clicked() {
        u.app.price_skipped(Some((i.tab, i.n)));
        u.run(Ok(()));
    }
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
        TabKind::Special => tr("özel", "special"),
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
            empty(ui, tr("Saymak için yukarıdan bir sekme seç.", "Choose a tab above to count it."));
        }
        return history(u, ui, &d);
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
    let asked = |i: &Entry| (q.is_empty() || i.text.contains(&q)) && (group.is_empty() || i.group == *group);
    // What a limit is held against: an item without a price is not below it, only unknown.
    let near: Vec<&Entry> = scoped.iter().copied().filter(|i| asked(i)).collect();
    let mut items = above(&near, least);

    let chosen = u.stash.chosen.clone().and_then(|k| scoped.iter().copied().find(|i| i.key == k));
    let side_by_side = ui.available_width() >= 620.0;
    let height = if side_by_side { u.stash.board } else { 0.0 };
    columns(ui, &[1.35, 1.0], 620.0, |ui, n| {
        let top = ui.cursor().top();
        if n == 0 {
            let match_: BTreeSet<&str> = items.iter().map(|i| i.key.as_str()).collect();
            section(ui, |ui| {
                filters(u, ui, &scoped);
                board(u, ui, &d, &scoped, &match_);
            });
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
                    None => sums(u, ui, &d, &items, &near),
                }
            });
        }
    });
    history(u, ui, &d);
    items.sort_by(|a, b| order(a, b, u.stash.sort));
    goods(u, ui, &d, &items, all);
}

// ---- the first time ----

/// How to get from nothing to a counted stash. Also shown when the site knows no public tab.
fn first_steps(u: &mut Ui, ui: &mut egui::Ui, ask: bool) {
    section(ui, |ui| {
        h2(ui, if ask { tr("Üç adımda stash'ini say", "Count your stash in three steps") } else { tr("Sekmen neden görünmüyor?", "Why is your tab not here?") });
        let steps = [
            (tr("Sekmeni public yap", "Make your tab public"), tr("Oyunda saymak istediğin stash sekmesini public yap ama fiyat yazma. Fiyat yazmadıkça eşyaların satışa çıkmaz, yalnızca sitede görünür.", "In the game make the stash tab public, but set no price. Without a price your items are not for sale, they are only visible on the site.")),
            (tr("Hesap adını yaz", "Enter your account name"), tr("Isim#1234 biçiminde. Public sekmelerini bulmak için gerekiyor ve yalnızca pathofexile.com'a gönderilir.", "Like Name#1234. It is needed to find your public tabs and is sent to pathofexile.com only.")),
            (tr("Sekmeyi seç ve say", "Choose the tab and count"), tr("Sekmelerin burada listelenir, birine tıklayınca fiyatlar gelmeye başlar. Yeni public yaptığın sekmenin siteye düşmesi birkaç dakika sürebilir.", "Your tabs are listed here; click one and the prices start to come in. A tab you just made public can take a few minutes to reach the site.")),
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
        let f = field(ui, &mut u.stash.account, tr("Isim#1234", "Name#1234"), 230.0);
        // The first thing to do here, so typing can start at once.
        if !std::mem::replace(&mut u.stash.asked, true) {
            f.request_focus();
        }
        save = f.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
        save |= main_btn(ui, tr("Kaydet", "Save")).clicked();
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
        let busy = d.loading.then(|| d.activity.clone().unwrap_or(tr("Okunuyor…", "Reading…").into()));
        let read = d.read_at.map(|t| {
            let local = to_local(t);
            tf!("{} itibarıyla", "as of {}", if unix_now().saturating_sub(t) > 43200 { when(local) } else { hour(local) })
        });
        let line: Vec<String> = busy.clone().filter(|_| !tabs.is_empty()).into_iter().chain(read).collect();
        between(ui, 520.0, |ui, side| {
            if side == 0 {
                h2(ui, tr("Hangi sekmeyi sayayım?", "Which tab shall I count?"));
                return;
            }
            if ui.add_enabled_ui(!d.loading, |ui| btn(ui, tr("Siteden yenile", "Refresh from the site"))).inner.clicked() {
                u.app.list_tabs();
                u.run(Ok(()));
            }
            muted(ui, line.join(" · "));
        });
        ui.add_space(4.0);
        if tabs.is_empty() {
            let t = match (&busy, d.read_at) {
                (Some(b), _) => if d.activity.is_some() { b } else { tr("Sekmelerin siteden okunuyor…", "Reading your tabs from the site…") },
                (_, None) => tr("Sekmeler henüz okunamadı.", "The tabs could not be read yet."),
                _ => tr("Sitede gösterilecek public sekme bulunamadı.", "No public tab was found on the site."),
            };
            text(ui, t, BODY, INK2);
        } else {
            cards(u, ui, d, &tabs);
        }
        if !d.hidden.is_empty() {
            ui.add_space(4.0);
            row(ui, |ui| {
                muted(ui, tr("Gizli sekmeler:", "Hidden tabs:"));
                for t in &d.hidden {
                    if link(ui, &tf!("{} ({} eşya), göster", "{} ({} items), show", t.name, t.count)).clicked() {
                        u.app.hide_tab(&t.name, false);
                        u.run(Ok(()));
                    }
                }
            });
        }
        if link(ui, if u.stash.help { tr("Sekmem listede yok, kapat", "My tab is missing, close") } else { tr("Sekmem listede yok", "My tab is missing") }).clicked() {
            u.stash.help = !u.stash.help;
        }
        if u.stash.help {
            muted(ui, tr("Liste pathofexile.com trade sitesinden gelir. Sekmenin oyunda public olması ve içinde eşya olması gerekir; boş sekme görünmez. Yeni public yaptığın ya da değiştirdiğin sekmenin siteye düşmesi birkaç dakika, bazen daha uzun sürer. Aynı adlı iki sekme tek sekme gibi görünür.", "The list comes from the pathofexile.com trade site. The tab has to be public in the game and hold items; empty tabs do not show. A tab you just made public or changed takes a few minutes, sometimes longer, to reach the site. Two tabs with the same name look like one."));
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
                    let kind = if p.public { kind_name(p.kind) } else { tr("tek tek okunan", "read one by one") };
                    (p.name.as_str(), tf!("{} eşya · {kind}", "{} items · {kind}", p.count), d.scope == Scope::Tab && d.current == t)
                }
                None => (tr("Hepsi", "All"), tf!("{} eşya · {} sekme", "{} items · {} tabs", items.len(), tabs.len()), d.scope == Scope::All),
            };
            let (left, all) = (waiting(items.iter().copied()), items.len() - skipped(&items));
            let state = match left {
                0 => sum(&items, d),
                _ if on => tf!("Sayılıyor: {} / {all}", "Counting: {} / {all}", all - left),
                _ if left < all => tf!("{} / {all} sayıldı", "{} / {all} counted", all - left),
                _ => tr("Sayılmadı", "Not counted").into(),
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
    let cheap = skipped(&items);
    let (all, left) = (items.len() - cheap, waiting(items.iter().copied()));
    let mut kinds: BTreeMap<&str, usize> = BTreeMap::new();
    items.iter().filter(|i| i.known == Known::Waiting).for_each(|i| *kinds.entry(i.group).or_default() += 1);
    let what = if one { &page.name } else { tr("Tüm sekmeler", "All tabs") };
    let state = if left > 0 {
        let done = tf!("{what}: {} / {all} eşya fiyatlandı", "{what}: {} / {all} items priced", all - left);
        // Said by the worker once it knows how busy the site is; until then by what an item usually takes.
        let secs = d.left.map_or(crate::app::usual_time(left).as_secs(), |l| l.until.saturating_sub(crate::app::unix_now()));
        let mins = secs.div_ceil(60).max(1);
        let long = if mins < 90 { tf!("{mins} dakika", "{mins} minutes") } else { tf!("{} saat", "{} hours", num((mins as f64 / 6.0).round() / 10.0)) };
        tf!("{done} · tahminen {long} kaldı", "{done} · about {long} left")
    } else { tf!("{what}: tamamlandı", "{what}: done") };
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
        if kinds.len() > 1 || !d.first.is_empty() {
            let names: Vec<(String, String)> = std::iter::once((String::new(), tr("değerli olabilecekler", "what may be dear").to_string()))
                .chain(kinds.iter().map(|(g, n)| (g.to_string(), format!("{} ({n})", group_name(g)))))
                .chain((!d.first.is_empty() && !kinds.contains_key(d.first.as_str())).then(|| (d.first.clone(), group_name(&d.first).to_string())))
                .collect();
            let list: Vec<(String, &str)> = names.iter().map(|(g, t)| (g.clone(), t.as_str())).collect();
            let mut first = d.first.clone();
            row(ui, |ui| {
                say(ui, tr("Önce say:", "Count first:"));
                if combo(ui, "önce say", &list, &mut first) {
                    u.app.count_first(&first);
                    u.run(Ok(()));
                }
                muted(ui, tr("Toplam ve “Önce bunları sat” sayım sürerken dolar", "The total and “Sell these first” fill while it counts"));
            });
        }
        if left > 5 {
            let rest = tr("Sayım kendiliğinden sürer, bu sırada oyunda fiyat bakabilirsin.", "Counting goes on by itself; you can check prices in the game meanwhile.");
            let line = match d.left {
                Some(l) => {
                    tf!("Saat {} gibi biter, {} farklı eşya aranacak. {rest}", "Done near {}, {} different items to look up. {rest}", hour(to_local(l.until)), l.items)
                }
                None => tf!("Site az soru kabul ettiği için eşya başına yaklaşık 1 dakika sürer. {rest}", "The site accepts few questions, so it takes about a minute per item. {rest}"),
            };
            muted(ui, line);
        }
    }
    if cheap > 0 {
        row(ui, |ui| {
            muted(ui, tf!("{cheap} eşya aranmadı: tier'ları düşük, muhtemelen ucuz", "{cheap} items were not looked up: low tiers, probably cheap"));
            if link(ui, tr("Yine de ara", "Look them up anyway")).on_hover_text(tr("Sayım o kadar uzar", "The count takes that much longer")).clicked() {
                // In a single tab only its own; the rest was not asked for.
                let own: Vec<(usize, usize)> = d.items.iter().filter(|i| i.known == Known::Skipped && i.tab == d.current).map(|i| (i.tab, i.n)).collect();
                if one {
                    own.into_iter().for_each(|i| u.app.price_skipped(Some(i)));
                } else {
                    u.app.price_skipped(None);
                }
                u.run(Ok(()));
            }
        });
    }
    if one {
        ui.add_space(2.0);
        row(ui, |ui| {
            let mut on = d.visible;
            if check(ui, &mut on, tr("Fiyatları oyunda göster", "Show prices in the game")).changed() {
                actions::show(&u.app, on);
                u.run(Ok(()));
            }
            let (mut kind, mut folder, mut set) = (page.kind, page.folder, false);
            together(ui, "düzen yazısı", |ui| {
                say(ui, tr("Düzen", "Layout"));
                set |= combo(ui, "düzen", &[(TabKind::Normal, "Normal (12x12)"), (TabKind::Quad, "Quad (24x24)"), (TabKind::Special, tr("Özel (currency vb.)", "Special (currency etc.)"))], &mut kind);
            });
            set |= check(ui, &mut folder, tr("Sekme bir klasörün içinde", "The tab is inside a folder")).on_hover_text(tr("Fiyatlar oyunda eşyaların biraz yukarısında kalıyorsa işaretle", "Tick this if the prices sit a little above the items in the game")).changed();
            if set {
                u.app.set_layout(kind, folder);
                u.run(Ok(()));
            }
            if page.public && link(ui, tr("Bu sekmeyi gizle", "Hide this tab")).clicked() {
                u.app.hide_tab(&page.name, true);
                u.run(Ok(()));
            }
        });
    }
    let hint = if !one {
        tr("Fiyatları oyunda eşyaların üzerinde görmek için tek bir sekme seç.", "Choose a single tab to see its prices over the items in the game.")
    } else if page.kind == TabKind::Special && page.public {
        tr("Özel sekmelerde eşyaların oyundaki yeri bilinmediği için fiyatlar yalnızca aşağıdaki listede.", "In special tabs the place of the items is not known, so the prices are only in the list below.")
    } else if !d.game {
        tr("Path of Exile 2 açık değil. Açınca fiyatlar stash'in üzerinde görünür.", "Path of Exile 2 is not running. Once it is, the prices show over your stash.")
    } else {
        tr("Oyunda stash'i açıp bu sekmeye geç, fiyatlar eşyaların üzerinde görünür. Başka sekmeye geçince buradan da onu seç.", "Open the stash in the game and go to this tab; the prices show over the items. When you switch tabs there, choose it here as well.")
    };
    muted(ui, hint);
}

// ---- the grid ----

/// The tabs as they look in the game, lit by value.
fn board(u: &mut Ui, ui: &mut egui::Ui, d: &Live, scoped: &[&Entry], fits: &BTreeSet<&str>) {
    legend(ui, d);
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
                    let line = format!("{}: {}", t.name, sum(&own, d));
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
                    ui.painter().rect_filled(r, 0.0, DEEP);
                    // The inside of the chest is lit from its middle.
                    halo(&ui.painter().with_clip_rect(r), r.center(), 0.0, r.width() * 0.62, fade(MOLTEN, 0.09));
                    for i in 1..k {
                        let at = i as f32 * step;
                        ui.painter().vline(r.left() + at, r.y_range(), Stroke::new(1.0_f32, LINE));
                        ui.painter().hline(r.x_range(), r.top() + at, Stroke::new(1.0_f32, LINE));
                    }
                    fittings(ui, r);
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
                    cell(u, ui, d, i, r, fits.contains(i.key.as_str()));
                }
            });
        });
    }
}

/// The chest's brass around the grid.
fn fittings(ui: &egui::Ui, r: Rect) {
    let p = ui.painter();
    p.rect_stroke(r, 0.0, Stroke::new(1.0_f32, AMBER), StrokeKind::Outside);
    p.rect_stroke(r.expand(3.0), 1.0, Stroke::new(1.0_f32, fade(AMBER, 0.35)), StrokeKind::Outside);
    let long = (r.width() * 0.07).clamp(9.0, 24.0);
    for (at, dx, dy) in [(r.left_top(), 1.0, 1.0), (r.right_top(), -1.0, 1.0), (r.left_bottom(), 1.0, -1.0), (r.right_bottom(), -1.0, -1.0)] {
        let c = at - vec2(dx, dy) * 3.0;
        p.add(Shape::line(vec![c + vec2(dx * long, 0.0), c, c + vec2(0.0, dy * long)], Stroke::new(3.0_f32, AMBER)));
        p.circle_filled(c, 3.0, MOLTEN);
    }
}

/// 0 for next to nothing up to 1 for ten divines, even steps for equal ratios.
fn heat(total: Option<f64>, exalted: f64) -> f32 {
    let Some(v) = total.filter(|v| *v > 0.0) else { return 0.0 };
    let (lo, hi) = ((0.2 / exalted).ln(), 10.0f64.ln());
    ((v.ln() - lo) / (hi - lo)).clamp(0.0, 1.0) as f32
}

/// What the colours of the cells mean.
fn legend(ui: &mut egui::Ui, d: &Live) {
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 16.0), Sense::hover());
    let p = ui.painter();
    let left = p.text(r.left_center(), Align2::LEFT_CENTER, "0,2 ex".replace(',', tr(",", ".")), body(SMALL), INK2);
    let bar = Rect::from_min_max(pos2(left.right() + 8.0, r.center().y - 4.0), pos2((left.right() + 168.0).min(r.right() - 60.0), r.center().y + 4.0));
    let n = 32;
    for i in 0..n {
        let x = |i: usize| bar.left() + bar.width() * i as f32 / n as f32;
        p.rect_filled(Rect::from_min_max(pos2(x(i), bar.top()), pos2(x(i + 1), bar.bottom())), 0.0, ember(i as f32 / (n - 1) as f32));
    }
    let one = heat(Some(1.0), d.exalted);
    p.vline(bar.left() + bar.width() * one, bar.y_range(), Stroke::new(1.0_f32, INK));
    p.text(pos2(bar.right() + 8.0, r.center().y), Align2::LEFT_CENTER, tr("10 div, çizgi 1 div", "10 div, line at 1 div"), body(SMALL), INK2);
}

/// From cold iron to molten gold.
fn ember(h: f32) -> Color32 {
    let stops = [[16.0, 20.0, 22.0], [70.0, 42.0, 22.0], [150.0, 84.0, 26.0], [232.0, 168.0, 72.0]];
    let at = h.clamp(0.0, 1.0) * 3.0;
    let (i, f) = ((at as usize).min(2), at - (at as usize).min(2) as f32);
    let c = |k: usize| (stops[i][k] + (stops[i + 1][k] - stops[i][k]) * f) as u8;
    Color32::from_rgb(c(0), c(1), c(2))
}

fn cell(u: &mut Ui, ui: &mut egui::Ui, d: &Live, i: &Entry, r: Rect, fits: bool) {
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
    let h = heat(i.total, d.exalted);
    let fill = if h > 0.0 { ember(h * 0.8) } else { fade(INK2, 0.07) };
    let line = if bright > 0 { ember((h + 0.25).min(1.0)) } else { Color32::TRANSPARENT };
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
    // In a quad tab there is no room for digits; light and tooltip tell the value. Where there is
    // little, only what is known is written.
    if r.width() >= 30.0 || r.width() >= 17.0 && i.total.is_some() {
        let (t, c) = match i.total {
            None => (match i.known { Known::Waiting => "…", Known::Skipped => "?", _ => "–" }.into(), INK2),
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
    let resp = hand(resp).on_hover_ui_at_pointer(|ui| {
        ui.set_width(270.0);
        hover_card(ui, d, i);
    });
    if resp.clicked() {
        u.stash.chosen = (!on).then(|| i.key.clone());
    }
}

/// The item under the mouse: what it is and what it is worth.
fn hover_card(ui: &mut egui::Ui, d: &Live, i: &Entry) {
    ui.spacing_mut().item_spacing.y = 3.0;
    ui.vertical_centered(|ui| {
        ui.label(RichText::new(&i.name).font(display(17.0)).color(rarity(i.rarity)));
        if i.base != i.name {
            text(ui, &i.base, 13.0, INK2);
        }
        if i.stack > 1 {
            muted(ui, tf!("{} adet", "{} pieces", whole(i.stack as f64)));
        }
        i.mods.iter().take(8).for_each(|m| mod_line(ui, m));
        ui.add_space(4.0);
        match i.total {
            Some(v) => {
                let big = if v >= 1.0 { format!("{} div", num(v)) } else { format!("{} ex", num(v * d.exalted)) };
                ui.label(RichText::new(big).font(display(22.0)).color(MOLTEN));
                let line = super::kit::sums(v, d.exalted, d.chaos);
                if line.len() > 1 {
                    muted(ui, line.join(" · "));
                }
                muted(ui, source(i));
            }
            None => {
                muted(ui, i.known.text());
            }
        }
    });
}

// ---- beside the grid ----

/// `near`: the items before the limit on their worth.
fn sums(u: &mut Ui, ui: &mut egui::Ui, d: &Live, items: &[&Entry], near: &[&Entry]) {
    ui.spacing_mut().item_spacing.y = 8.0;
    let [priced, none, unknown] = progress(near);
    let limit = u.stash.least;
    if limit == Least::Any {
        h2(ui, tr("Toplam değer", "Total worth"));
    } else {
        h2(ui, tf!("{} olanlar: {} eşya", "{}: {} items", limit.text(), items.len()));
        if unknown > 0 {
            text(ui, tf!("{unknown} eşyanın fiyatı henüz bilinmiyor", "{unknown} items have no known price yet"), 13.5, AMBER);
        }
    }
    let left = waiting(items.iter().copied());
    let cheap = skipped(items);
    if left + cheap > 0 && left + cheap < items.len() && limit == Least::Any {
        let line = match (left, cheap) {
            (0, _) => tf!("en az bu kadar, {cheap} eşya aranmadı", "at least this much, {cheap} items were not looked up"),
            (_, 0) => tf!("en az bu kadar, {left} eşya daha sayılacak", "at least this much, {left} items are still to be counted"),
            _ => tf!("en az bu kadar: {left} eşya sayılacak, {cheap} aranmadı", "at least this much: {left} items to count, {cheap} not looked up"),
        };
        text(ui, line, 13.5, AMBER);
    }
    ui.add_space(4.0);
    let total = worth(items.iter().copied());
    let none_yet = left + cheap == items.len() && !items.is_empty();
    let tile = |k: f64| if none_yet { "–".into() } else { num(total * k) };
    tiles(ui, true, &[(tile(1.0), "Divine"), (tile(d.exalted), "Exalted"), (tile(d.chaos), "Chaos")]);
    // Half a count is less than the last one, which is no loss.
    if let Some((by, at)) = gain(d).filter(|_| left == 0) {
        let c = if by > 0.0 { GOOD } else { BAD };
        let (by, at) = (format!("{}{}", if by > 0.0 { "+" } else { "−" }, num(by.abs())), when(to_local(at)));
        text(ui, tf!("Tüm stash: {} sayımından beri {} divine", "Whole stash: {1} divine since {0}", at, by), 13.5, c);
    }
    ui.add_space(6.0);
    let top = items.iter().filter(|i| i.total.is_some()).max_by(|a, b| a.total.unwrap_or(0.0).total_cmp(&b.total.unwrap_or(0.0)));
    fact(ui, tr("Fiyatlanan eşya", "Items priced"), &format!("{} / {}", whole(priced as f64), whole(near.len() as f64)));
    if none > 0 {
        fact(ui, tr("Benzer ilan yok", "No similar listing"), &whole(none as f64));
    }
    if cheap > 0 {
        fact(ui, tr("Aranmadı, ucuz görünüyor", "Not looked up, looks cheap"), &whole(cheap as f64));
    }
    fact(ui, tr("En değerli", "Most valuable"), &top.map_or("–".into(), |t| format!("{} ({})", t.name, price(t.total, d))));
    sell(u, ui, d, items);
    ui.add_space(10.0);
    text(ui, tr("Türe göre değer", "Worth by kind"), 13.0, INK2);
    let mut groups: BTreeMap<&str, f64> = BTreeMap::new();
    items.iter().filter_map(|i| Some((i.group, i.total?))).for_each(|(g, v)| *groups.entry(g).or_default() += v);
    let mut groups: Vec<(&str, f64)> = groups.into_iter().collect();
    groups.sort_by(|a, b| b.1.total_cmp(&a.1));
    if groups.is_empty() {
        text(ui, tr("Henüz fiyatlanan eşya yok", "No item priced yet"), BODY, INK2);
        return;
    }
    let max = groups[0].1.max(f64::MIN_POSITIVE);
    let wide = |s: &str| ui.painter().layout_no_wrap(s.into(), body(BODY), INK).size().x;
    let (a, b) = groups.iter().fold((0.0f32, 0.0f32), |(a, b), (g, v)| (a.max(wide(group_name(g))), b.max(wide(&price(Some(*v), d)))));
    ui.spacing_mut().item_spacing.y = 4.0;
    for (g, v) in groups {
        let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 20.0), Sense::hover());
        let p = ui.painter();
        p.text(r.left_center(), Align2::LEFT_CENTER, group_name(g), body(BODY), INK);
        p.text(r.right_center(), Align2::RIGHT_CENTER, price(Some(v), d), body(BODY), INK);
        let track = Rect::from_min_max(pos2(r.left() + a + 10.0, r.center().y - 5.0), pos2(r.right() - b - 10.0, r.center().y + 5.0));
        p.vline(track.left(), track.y_range(), Stroke::new(1.0_f32, AXIS));
        let w = (track.width() * (v / max) as f32).max(2.0);
        let round = CornerRadius { ne: 3, se: 3, ..CornerRadius::ZERO };
        p.rect_filled(Rect::from_min_size(track.min, vec2(w, 10.0)), round, if resp.hovered() { INK2 } else { VERDIGRIS });
        let share = if total > 0.0 { v / total * 100.0 } else { 0.0 };
        tip(resp, &[group_name(g).into(), price(Some(v), d), tf!("toplamın %{} kadarı", "{}% of the total", whole(share))]);
    }
}

/// How much the whole stash gained between the last two counts, and when the earlier one was.
fn gain(d: &Live) -> Option<(f64, u64)> {
    let before = d.worth.iter().rev().filter(|w| w.league == d.league).nth(1)?;
    let [.., old, new] = crate::pace::counts(&d.worth, &d.league)[..] else { return None };
    let by = new.1 - old.1;
    (d.scope == Scope::All && by.abs() >= 0.05).then_some((by, before.at))
}

/// The few things that hold most of the worth. Those priced by one or two listings come after the others.
fn first_to_sell<'a>(items: &[&'a Entry], chaos: f64) -> Vec<&'a Entry> {
    let mut best: Vec<&Entry> = items.iter().copied().filter(|i| i.total.is_some_and(|t| t * chaos >= 1.0)).collect();
    best.sort_by(|a, b| order(a, b, Sort::default()));
    best.truncate(5);
    best.sort_by_key(|i| i.samples < 3);
    best
}

fn sell(u: &mut Ui, ui: &mut egui::Ui, d: &Live, items: &[&Entry]) {
    let best = first_to_sell(items, d.chaos);
    if best.is_empty() {
        return;
    }
    let total = worth(items.iter().copied());
    let share = worth(best.iter().copied()) / total * 100.0;
    ui.add_space(10.0);
    let line = match waiting(items.iter().copied()) {
        0 => tf!("Önce bunları sat: değerin %{} kadarı", "Sell these first: {}% of the worth", whole(share)),
        _ => tr("Önce bunları sat: şimdiye kadar sayılanlardan", "Sell these first: of what is counted so far").into(),
    };
    text(ui, line, 13.0, INK2);
    let tabs = d.scope == Scope::All;
    ui.spacing_mut().item_spacing.y = 2.0;
    for i in best {
        let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), if tabs { 36.0 } else { 30.0 }), Sense::click());
        name(ui, &resp, &format!("sat {}", i.name));
        let p = ui.painter();
        if resp.hovered() {
            p.rect_filled(r.expand2(vec2(5.0, 0.0)), 2.0, RAISED);
        }
        images::paint(ui, &i.icon, Rect::from_center_size(pos2(r.left() + 13.0, r.center().y), Vec2::splat(26.0)));
        let v = i.total.unwrap_or(0.0);
        let mut at = p.text(r.right_center(), Align2::RIGHT_CENTER, price(Some(v), d), body(BODY), MOLTEN);
        // Whoever sells after one or two listings should know it.
        let few = i.samples < 3;
        if few {
            at = p.text(pos2(at.left() - 10.0, r.center().y), Align2::RIGHT_CENTER, if i.samples == 1 { tr("1 ilan", "1 listing").into() } else { tf!("{} ilan", "{} listings", i.samples) }, body(SMALL), AMBER);
        }
        let up = if tabs { 17.0 } else { 9.0 };
        cut(ui, pos2(r.left() + 34.0, r.center().y - up), at.left() - r.left() - 44.0, &i.name, BODY, rarity(i.rarity));
        if tabs {
            cut(ui, pos2(r.left() + 34.0, r.center().y + 1.0), at.left() - r.left() - 44.0, &d.tabs.tabs[i.tab].name, SMALL, INK2);
        }
        focus_ring(ui, &resp, r, 2.0);
        let resp = hand(resp);
        let resp = if few { resp.on_hover_text(source(i)) } else { resp };
        if resp.clicked() {
            u.stash.chosen = Some(i.key.clone());
        }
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
        Known::Priced if i.rough => tf!("poe.ninja fiyatı, {} ilan, yaklaşık; ilanlardan görmek için eşyaya fiyat tuşuyla bak", "poe.ninja price, {} listings, approximate; use the price key on the item for real listings", i.samples),
        Known::Priced if i.samples >= 99 => tr("Piyasa fiyatı", "Market price").into(),
        Known::Priced => tf!("{} ilanın ortalaması{}", "average of {} listings{}", i.samples, if i.samples < 3 { tr(", kaba tahmin", ", a rough guess") } else { "" }),
        k => k.text().into(),
    }
}

fn picked(u: &mut Ui, ui: &mut egui::Ui, d: &Live, i: &Entry) {
    ui.spacing_mut().item_spacing.y = 9.0;
    if link(ui, tr("Toplam değere dön", "Back to the total")).clicked() {
        u.stash.chosen = None;
    }
    let mut line = vec![];
    if i.ilvl > 0 {
        line.push(tf!("eşya seviyesi {}", "item level {}", i.ilvl));
    }
    if i.stack > 1 {
        line.push(tf!("{} adet", "{} pieces", whole(i.stack as f64)));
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
    let place = i.place.filter(|_| tab.kind != TabKind::Special).map_or(String::new(), |[x, y, ..]| tf!(": {x}. sütun, {y}. satır", ": column {x}, row {y}"));
    say(ui, tf!("Sekme {}{place}", "Tab {}{place}", tab.name));
    row(ui, |ui| {
        after_all(u, ui, d, i);
        if main_btn(ui, tr("Benzer ilanlara bak", "See similar listings")).clicked() {
            look(u, i);
        }
        if let Some([x, y, ..]) = i.place.filter(|_| d.game && tab.kind != TabKind::Special) {
            if btn(ui, tr("Oyunda göster", "Show in the game")).clicked() {
                u.point_at(&tab.name, x, y);
            }
        }
        // How the price of a stack has to be written is not settled yet, see `check::Check::note`.
        let rates = crate::render::Rates { exalted: d.exalted, chaos: d.chaos };
        let worthy = i.unit.filter(|v| i.stack <= 1 && v * d.exalted >= crate::check::LEAST_NOTE);
        if let Some(note) = worthy.and_then(|v| crate::check::note(v, rates, true)) {
            let r = copy_btn(ui, &tf!("{} · notu kopyala", "{} · copy note", note.trim_start_matches("~price ")), &note, false);
            tip(r, &[note.clone(), super::check::how().into()]);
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

/// The shown items as plain text, the dearest first, and how many have no price yet.
fn price_list(items: &[&Entry], d: &Live) -> String {
    let mut priced: Vec<&Entry> = items.iter().copied().filter(|i| i.total.is_some()).collect();
    priced.sort_by(|a, b| order(a, b, Sort::default()));
    let line = |i: &&Entry| {
        let v = i.total.unwrap_or(0.0);
        let price = if v >= 1.0 { format!("{} div", num(v)) } else { format!("{} ex", num(v * d.exalted)) };
        let tab = if d.scope == Scope::All { format!(" · {}", d.tabs.tabs[i.tab].name) } else { String::new() };
        format!("{}{} — {price}{tab}", if i.stack > 1 { format!("{}x ", i.stack) } else { String::new() }, i.name)
    };
    let mut out: Vec<String> = priced.iter().map(line).collect();
    if d.scope == Scope::Tab {
        out.insert(0, format!("{}: {}", d.tabs.tabs[d.current].name, sum(items, d)));
    }
    let [_, none, unknown] = progress(items);
    if unknown > 0 {
        out.push(tf!("({unknown} eşyanın fiyatı bilinmiyor)", "({unknown} items without a known price)"));
    }
    if none > 0 {
        out.push(tf!("({none} eşyanın benzer ilanı yok)", "({none} items without a similar listing)"));
    }
    out.join("\n")
}

fn goods(u: &mut Ui, ui: &mut egui::Ui, d: &Live, items: &[&Entry], all: bool) {
    list(ui, |ui| {
        pad(ui, |ui| {
            between(ui, 560.0, |ui, side| {
                if side == 0 {
                    h2(ui, tr("Eşyalar", "Items"));
                    return;
                }
                if copy_btn(ui, tr("Fiyat listesini kopyala", "Copy price list"), &price_list(items, d), false).on_hover_text(tr("Discord'a ya da foruma yapıştırılacak düz metin", "Plain text to paste into Discord or a forum")).clicked() {
                    u.error = None;
                }
                muted(ui, tf!("{} eşya", "{} items", items.len()));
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
            empty(ui, tr("Bu filtreye uyan eşya yok.", "No item fits this filter."));
        }
    });
}

/// What the grid lights up and the list shows.
fn filters(u: &mut Ui, ui: &mut egui::Ui, scoped: &[&Entry]) {
    chips(ui, |ui| {
        for l in [Least::Any, Least::Exalted, Least::Chaos, Least::Divine] {
            if pill(ui, l.text(), u.stash.least == l).clicked() {
                u.stash.least = l;
            }
        }
        let kinds: BTreeSet<&str> = scoped.iter().map(|i| i.group).collect();
        let kinds: Vec<(String, &str)> = std::iter::once((String::new(), tr("Tüm türler", "All kinds"))).chain(kinds.into_iter().map(|g| (g.to_string(), group_name(g)))).collect();
        combo(ui, "tür", &kinds, &mut u.stash.group);
        field(ui, &mut u.stash.query, tr("Eşya, taban veya mod ara", "Search item, base or mod"), 178.0);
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
            say(ui, group_name(i.group));
        }
        Field::Tab => {
            say(ui, &d.tabs.tabs[i.tab].name);
        }
        Field::Stack => {
            say(ui, whole(i.stack as f64));
        }
        Field::Unit => {
            say(ui, i.unit.map_or("–".into(), |v| if i.stack > 1 { exact(v * d.exalted) } else { num(v * d.exalted) }));
        }
        Field::Exalted if i.total.is_none() => {
            muted(ui, if i.known == Known::Failed { tr("hata", "error") } else { i.known.text() }).on_hover_text(i.known.text());
        }
        Field::Exalted => {
            let v = opt(i.total.map(|v| v * d.exalted));
            say(ui, if i.rough { format!("~{v}") } else { v });
        }
        Field::Chaos => {
            say(ui, opt(i.total.map(|v| v * d.chaos)));
        }
        Field::Divine => {
            let v = i.total.map_or("–".into(), |v| if v > 0.0 && v < 0.1 { tr("<0,1", "<0.1").into() } else { num(v) });
            text(ui, v, BODY, if i.total.is_some_and(|v| v >= 1.0) { MOLTEN } else { INK });
        }
        Field::Source => {
            let t = match i.known {
                Known::Priced if i.rough => tr("~ poe.ninja", "~ poe.ninja").into(),
                Known::Priced if i.samples >= 99 => tr("piyasa", "market").into(),
                Known::Priced => tf!("{} ilan", "{} listings", i.samples),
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
        facts.push(group_name(i.group).to_string());
    }
    if !has(Field::Tab) && d.scope == Scope::All {
        facts.push(d.tabs.tabs[i.tab].name.clone());
    }
    if let Some([x, y, ..]) = i.place.filter(|_| d.tabs.tabs[i.tab].kind != TabKind::Special) {
        facts.push(tf!("{x}. sütun, {y}. satır", "column {x}, row {y}"));
    }
    if i.ilvl > 0 {
        facts.push(tf!("eşya seviyesi {}", "item level {}", i.ilvl));
    }
    if i.corrupted {
        facts.push("corrupted".into());
    }
    if !has(Field::Source) && i.known != Known::Waiting {
        facts.push(source(i));
    } else if i.known == Known::Priced && !i.rough && i.samples < 3 {
        facts.push(tr("az ilan var, fiyat kaba tahmin", "few listings, a rough guess").into());
    }
    Frame::new().fill(TILE).inner_margin(Margin { left: 16, right: 16, top: 12, bottom: 14 }).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.spacing_mut().item_spacing.y = 3.0;
        ui.vertical_centered(|ui| {
            text(ui, if facts.is_empty() { tr("Ek bilgi yok", "Nothing more to tell").into() } else { facts.join(" · ") }, BODY, INK2);
            if !i.mods.is_empty() {
                ui.add_space(5.0);
                i.mods.iter().for_each(|m| mod_line(ui, m));
            }
            ui.add_space(7.0);
            row(ui, |ui| {
                after_all(u, ui, d, i);
                if btn(ui, tr("Benzer ilanlara bak", "See similar listings")).clicked() {
                    look(u, i);
                }
            });
        });
    });
}

// ---- worth over time ----

fn history(u: &mut Ui, ui: &mut egui::Ui, d: &Live) {
    let list: Vec<&Worth> = d.worth.iter().filter(|w| w.league == d.league).collect();
    let Some(b) = list.last() else { return };
    // Tabs the last count knew; a tab that is hidden now is not named again.
    let tabs: Vec<&str> = b.tabs.iter().map(|t| t.0.as_str()).filter(|t| !d.prefs.hides(t)).collect();
    if !tabs.contains(&u.stash.line.as_str()) {
        u.stash.line.clear();
    }
    let line = u.stash.line.clone();
    let value = |w: &Worth| if line.is_empty() { Some(w.divine) } else { w.tabs.iter().find(|t| t.0 == line).map(|t| t.1) };
    let points: Vec<(f64, f64, String)> = list
        .iter()
        .filter_map(|w| {
            let v = value(w)?;
            let at = when(to_local(w.at));
            let info = if line.is_empty() { tf!("{} divine\n{} eşya · {at}", "{} divine\n{} items · {at}", num(v), w.items) } else { format!("{} divine\n{at}", num(v)) };
            Some((w.at as f64, v, info))
        })
        .collect();
    let last = b.at as f64;
    let counting = waiting(&d.items) > 0;
    // The curve is what was counted; growth is only what changed in tabs both counts knew.
    let counts = crate::pace::counts(&d.worth, &d.league);
    let since = |days: f64| {
        let n = list.iter().position(|w| w.at as f64 >= last - days * 86400.0 && value(w).is_some())?;
        let first = points.iter().find(|p| p.0 == list[n].at as f64)?;
        let by = if line.is_empty() { counts.last()?.1 - counts.get(n)?.1 } else { points.last()?.1 - first.1 };
        (first.0 < last).then_some(by)
    };
    section(ui, |ui| {
        between(ui, 520.0, |ui, side| {
            if side == 0 {
                h2(ui, tr("Stash değerinin geçmişi", "Your stash over time"));
            } else if tabs.len() > 1 {
                let all: Vec<(String, &str)> = std::iter::once((String::new(), tr(tr("Tüm sekmeler", "All tabs"), "All tabs"))).chain(tabs.iter().map(|t| (t.to_string(), *t))).collect();
                combo(ui, "geçmiş sekmesi", &all, &mut u.stash.line);
            }
        });
        if points.len() < 2 {
            let now = points.last().map_or(b.divine, |p| p.1);
            text(ui, tf!("{} divine. Bir sonraki sayımdan sonra grafik çizilecek; tüm sekmelerin sayıldıkça buraya eklenir.", "{} divine. The chart starts with the next count; every count of all tabs is added here.", num(now)), BODY, INK2);
            return;
        }
        if counting {
            muted(ui, tf!("Sayım sürüyor. Aşağıdakiler son tam sayımı ({}) öncekilerle karşılaştırır; yarım sayım katılmaz.", "Still counting. This compares the last full count ({}) with earlier ones; the unfinished count is not in it.", when(to_local(b.at))));
        }
        chips(ui, |ui| {
            for (days, before, label) in [(1.0, 0.0, tr("1 gün", "1 day")), (7.0, 1.0, tr("7 gün", "7 days")), (30.0, 7.0, tr("30 gün", "30 days"))] {
                // A longer span with nothing older in it would only repeat the shorter one.
                if points[0].0 >= last - before * 86400.0 {
                    continue;
                }
                let Some(by) = since(days) else { continue };
                let c = signed(by).1;
                mixed(ui, &[(label, SMALL, INK2), ("  ", SMALL, INK2), (&signed(by).0, BODY, c)]);
                ui.add_space(8.0);
            }
            if let Some(p) = crate::pace::session(&counts, &u.maps.visits).filter(|_| line.is_empty()) {
                let (words, c) = signed(p.gain);
                let speed = tf!(" · saatte {}", " · {} per hour", signed(p.hourly()).0);
                let r = mixed(ui, &[(tr("Bu oturum", "This session"), SMALL, INK2), ("  ", SMALL, INK2), (&words, BODY, c), (&speed, SMALL, INK2)]);
                tip(r, &pace_tip());
            }
        });
        line_chart(ui, &points, |x| when(to_local(x as u64)));
    });
}

/// "+2,4 div" and its colour.
pub fn signed(v: f64) -> (String, Color32) {
    let (sign, c) = if v > 0.0 { ("+", GOOD) } else if v < 0.0 { ("−", BAD) } else { ("", INK) };
    (format!("{sign}{} div", num(v.abs())), c)
}

/// What the growth of the stash is and is not.
pub fn pace_tip() -> [String; 2] {
    [
        tr("Stash artışı: bu süredeki ilk ve son sayımın farkı, oynadığın süreye bölünmüş", "Growth of the stash: the last count of this time against its first, by the time played").into(),
        tr("Yalnız sayılan public sekmeler; fiyatlar değişince de oynar", "Only the public tabs that are counted; it moves with the prices too").into(),
    ]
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
    let mut under = Mesh::default();
    for (i, q) in line.iter().enumerate() {
        under.colored_vertex(*q, fade(VERDIGRIS, 0.22));
        under.colored_vertex(pos2(q.x, plot.bottom()), Color32::TRANSPARENT);
        if i > 0 {
            let n = i as u32 * 2;
            under.add_triangle(n - 2, n - 1, n);
            under.add_triangle(n - 1, n + 1, n);
        }
    }
    p.add(under);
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
            group: "Takı",
            stack: 1,
            unit: total,
            total,
            samples: 5,
            rough: false,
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
    fn what_was_not_looked_up_leaves_the_total_open() {
        let (dear, mut poor) = (entry("a", Some(2.0)), entry("b", None));
        poor.known = Known::Skipped;
        assert_eq!((waiting([&dear, &poor]), skipped(&[&dear, &poor])), (0, 1));
    }

    #[test]
    fn a_limit_hides_no_unknown_price() {
        let mut gone = entry("D", None);
        gone.known = Known::NoListing;
        let all = [entry("A", Some(2.0)), entry("B", Some(0.5)), entry("C", None), gone];
        let near: Vec<&Entry> = all.iter().collect();
        assert_eq!((above(&near, 1.0).len(), above(&near, 0.0).len()), (1, 4));
        assert_eq!(progress(&near), [2, 1, 1]);
    }

    #[test]
    fn thin_prices_are_sold_last() {
        let mut one = entry("One", Some(9.0));
        one.samples = 1;
        let all = [one, entry("A", Some(3.0)), entry("B", Some(5.0)), entry("Cheap", Some(0.001)), entry("Not yet", None)];
        let names = |v: &[&Entry]| v.iter().map(|i| i.name.clone()).collect::<Vec<_>>().join(" ");
        assert_eq!(names(&first_to_sell(&all.iter().collect::<Vec<_>>(), 30.0)), "B A One");
        assert_eq!(names(&first_to_sell(&[&all[2]], 30.0)), "B");
    }

    #[test]
    fn heat_rises_with_worth() {
        let h = |v| heat(v, 300.0);
        assert!(h(None) == 0.0 && h(Some(0.0)) == 0.0 && h(Some(50.0)) == 1.0);
        assert!(h(Some(0.01)) < h(Some(0.1)) && h(Some(0.1)) < h(Some(1.0)) && h(Some(1.0)) < 1.0);
    }

    #[test]
    fn dear_items_shine() {
        let l = |v| light(v, 300.0, 30.0);
        assert_eq!([l(None), l(Some(0.01)), l(Some(0.02)), l(Some(0.2)), l(Some(1.0))], [0, 0, 1, 2, 3]);
    }
}
