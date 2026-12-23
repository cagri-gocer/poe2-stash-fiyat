//! Loot filtresi: piyasa fiyatlarına göre ne gizleniyor, ne boşuna gösteriliyor; değiştirme ve geri alma.

use super::images;
use super::kit::*;
use super::market::lines;
use super::Ui;
use crate::actions::{self, Audit, Judged};
use crate::filter::{judge, Drop as Fallen, Level, Look, Rule, Verdict, BEAMS};
use crate::lang::t as tr;
use egui::*;
use std::collections::HashSet;

#[derive(Clone, Copy, Default, PartialEq)]
pub enum List {
    /// Hidden although valuable.
    #[default]
    Hidden,
    /// Shown although cheap.
    Cheap,
    /// Changed by the user here.
    Mine,
    All,
}

#[derive(Default)]
pub struct Page {
    /// Name of the filter being looked at; `None` is the one chosen in the game.
    pub file: Option<String>,
    pub list: List,
    q: String,
    /// The game does not know the last change yet.
    changed: bool,
    /// The earlier copies are unfolded.
    copies: bool,
    /// Price tier the page is narrowed to.
    tier: Option<usize>,
    /// Leaves out what the filter hides, as the game does.
    real: bool,
    /// The thing in the workshop below the ground.
    picked: Option<Bench>,
    /// Last frame the page was drawn in; the filter is read anew when it opens.
    seen: u64,
}

/// One thing being worked on.
struct Bench {
    base: String,
    /// What would be written; not in the file before it is saved.
    rule: Rule,
    stack: Option<f64>,
    quality: Option<f64>,
}

const LISTS: [(List, &str, &str); 4] = [
    (List::Hidden, "Gizlenen ama değerli", "Filtren bunları yerde göstermiyor."),
    (List::Cheap, "Gösterilen ama ucuz", "Tanesi eşiğinin altında kalanlar."),
    (List::Mine, "Değiştirdiklerim", "Filtrenin başına yazılan kuralların."),
    (List::All, "Hepsi", "Eşya ara ve filtrenin ne yaptığını gör."),
];

fn list_name(l: List) -> (&'static str, &'static str) {
    let (_, title, hint) = LISTS[l as usize];
    match l {
        List::Hidden => (tr(title, "Hidden but valuable"), tr(hint, "Your filter does not show these on the ground.")),
        List::Cheap => (tr(title, "Shown but cheap"), tr(hint, "One of these is worth less than your limit.")),
        List::Mine => (tr(title, "Changed by me"), tr(hint, "Your rules at the top of the filter.")),
        List::All => (tr(title, "All"), tr(hint, "Search an item and see what the filter does.")),
    }
}

/// Price tiers by the least value in exalted, best first.
fn tiers(exalted: f64) -> [(f64, String); 5] {
    let tenth = fixed(0.1, 1);
    [(exalted, "≥ 1 div".into()), (exalted / 10.0, format!("≥ {tenth} div")), (1.0, "≥ 1 ex".into()), (0.1, format!("≥ {tenth} ex")), (0.0, tr("daha ucuz", "cheaper").into())]
}

fn tier_of(e: &Judged, exalted: f64) -> usize {
    tiers(exalted).iter().position(|t| e.divine * exalted >= t.0).unwrap_or(4)
}

fn unique(e: &Judged) -> bool {
    e.cat == "unique"
}

/// Whether something belongs into a list; prices in exalted.
fn belongs(a: &Audit, e: &Judged, list: List, exalted: f64, low: f64, high: f64) -> bool {
    let ex = e.divine * exalted;
    match list {
        List::Hidden => e.known && !e.verdict.shown && ex >= high,
        List::Cheap => e.known && e.verdict.shown && ex < low && !unique(e),
        List::Mine => a.rules.contains_key(&e.name) && !unique(e),
        List::All => true,
    }
}

/// "200 184 148 255" as the filter writes it.
fn colour(v: &Verdict, key: &str, first: [u8; 4]) -> Color32 {
    let read = |s: &String| {
        let n: Vec<u8> = s.split_whitespace().filter_map(|n| n.parse().ok()).collect();
        (n.len() >= 3).then(|| [n[0], n[1], n[2], n.get(3).copied().unwrap_or(255)])
    };
    let [r, g, b, a] = v.style.get(key).and_then(read).unwrap_or(first);
    Color32::from_rgba_unmultiplied(r, g, b, a)
}

/// The label on the ground, in the colours and size of the filter, with the verdict below.
fn ground(ui: &mut egui::Ui, e: &Judged, height: f32) {
    let v = &e.verdict;
    let sub = format!("{}{}", if v.shown { tr("gösterir", "shows") } else { tr("gizler", "hides") }, v.line.map_or(tr(", kural yok", ", no rule").into(), |l| tf!(", satır {l}", ", line {l}")));
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::hover());
    let p = ui.painter();
    let below = p.layout_no_wrap(sub, body(SMALL), INK2);
    let mut p2 = p.clone();
    let size = v.style.get("SetFontSize").and_then(|s| s.parse::<f32>().ok()).unwrap_or(32.0) * 0.42;
    let ink = colour(v, "SetTextColor", [200, 184, 148, 255]);
    let mut job = text::LayoutJob::simple_singleline(e.name.clone(), body(size.clamp(11.0, 20.0)), ink);
    job.wrap = text::TextWrapping { max_rows: 1, break_anywhere: true, ..text::TextWrapping::from_wrap_mode_and_width(TextWrapMode::Truncate, r.width().min(260.0) - 20.0) };
    if !v.shown {
        p2.multiply_opacity(0.45);
        job.sections.iter_mut().for_each(|s| s.format.strikethrough = Stroke::new(1.0_f32, ink));
    }
    let g = if e.known { p.layout_job(job) } else { p.layout_no_wrap(tr("sınıfı bilinmiyor", "class unknown").into(), body(SMALL), INK2) };
    let label = g.size() + if e.known { vec2(18.0, 3.0) } else { Vec2::ZERO };
    let top = r.center().y - (label.y + 3.0 + below.size().y) / 2.0;
    let b = Rect::from_min_size(pos2(r.left(), top), label);
    if e.known {
        p2.rect(b, 0.0, colour(v, "SetBackgroundColor", [0, 0, 0, 200]), Stroke::new(1.0_f32, colour(v, "SetBorderColor", [0, 0, 0, 0])), StrokeKind::Inside);
    }
    p2.galley(b.center() - g.size() / 2.0, g, INK);
    p.galley(pos2(r.left(), b.bottom() + 3.0), below, INK2);
}

/// What the page wants done after it is drawn.
enum Do {
    Level(Vec<String>, Option<Level>),
    Rule(String, Rule),
    Copy,
    Restore(String),
    Choose(String),
}

pub fn show(u: &mut Ui, ui: &mut egui::Ui) {
    if u.market.is_none() {
        section(ui, |ui| empty(ui, tr("Piyasa verisi yükleniyor, denetim ondan sonra başlar.", "Market prices are loading, the check starts after that.")));
        return;
    }
    let now = ui.ctx().cumulative_pass_nr();
    if now > u.filter.seen + 1 {
        // The file may have been changed by the game or another program meanwhile.
        u.ask_audit(u.filter.file.clone());
    }
    u.filter.seen = now;
    let a = match &u.audit {
        Some(Ok(a)) => a.clone(),
        Some(Err(e)) => {
            let e = e.clone();
            return again(u, ui, &e);
        }
        None => {
            section(ui, |ui| empty(ui, tr("Filtre denetleniyor…", "Checking the filter…")));
            return;
        }
    };
    if a.files.is_empty() {
        return again(u, ui, tr("Filtre bulunamadı. Filtre dosyaları Belgeler > My Games > Path of Exile 2 klasöründe olmalı.", "No filter found. Filter files belong in Documents > My Games > Path of Exile 2."));
    }
    let mut wish = None;
    section(ui, |ui| scene(u, ui, &a));
    if u.filter.picked.is_some() {
        section(ui, |ui| bench(u, ui, &a, &mut wish));
    }
    section(ui, |ui| about(u, ui, &a, &mut wish));
    if !a.backups.is_empty() && !a.online {
        section(ui, |ui| copies(u, ui, &a, &mut wish));
    }
    list(ui, |ui| table(u, ui, &a, &mut wish));
    if let Some(w) = wish {
        act(u, &a, w);
    }
}

/// A problem with the files, and a way to look again.
fn again(u: &mut Ui, ui: &mut egui::Ui, why: &str) {
    section(ui, |ui| {
        empty(ui, why);
        ui.vertical_centered(|ui| {
            if btn(ui, tr("Yeniden bak", "Look again")).clicked() {
                u.audit = None;
                u.ask_audit(None);
                u.filter.file = None;
            }
        });
        ui.add_space(12.0);
    });
}

fn act(u: &mut Ui, a: &Audit, w: Do) {
    let mut file = Some(a.chosen.clone());
    let ok = match w {
        Do::Level(names, level) => {
            let r = actions::filter_level(&u.app, &a.chosen, &names, level);
            u.run(r)
        }
        Do::Rule(base, rule) => {
            let r = actions::filter_rule(&u.app, &a.chosen, &base, rule);
            u.run(r)
        }
        Do::Restore(copy) => {
            let r = actions::filter_restore(&u.app, &a.chosen, &copy);
            u.run(r)
        }
        Do::Copy => match actions::filter_copy(&a.chosen) {
            Ok(name) => {
                u.app.lock().say(tf!("{name} oluşturuldu. Oyunun ayarlarından bu filtreyi seç.", "{name} was made. Choose this filter in the game's options."));
                file = Some(name);
                u.audit = None;
                u.run(Ok(()));
                false
            }
            Err(e) => u.run(Err(e)),
        },
        Do::Choose(name) => {
            file = Some(name);
            u.audit = None;
            u.filter.changed = false;
            false
        }
    };
    if ok {
        // The workshop shows what the file says now.
        u.filter.picked = None;
    }
    u.filter.changed |= ok;
    u.filter.file = file.clone();
    u.ask_audit(file);
}

// ---- the ground ----

/// Everything a label on the ground needs.
struct Label {
    galley: std::sync::Arc<Galley>,
    size: Vec2,
}

fn words(p: &Painter, v: &Verdict, what: &str, most: f32) -> Label {
    let size = v.style.get("SetFontSize").and_then(|s| s.parse::<f32>().ok()).unwrap_or(32.0) * 0.44;
    let ink = colour(v, "SetTextColor", [200, 184, 148, 255]);
    let mut job = text::LayoutJob::simple_singleline(what.into(), body(size.clamp(10.0, 20.0)), ink);
    job.wrap = text::TextWrapping::truncate_at_width(most);
    let galley = p.layout_job(job);
    Label { size: galley.size() + vec2(18.0, 6.0), galley }
}

/// The colour of a beam by its name in the filter language.
fn beam(name: &str) -> Option<Color32> {
    let c = [0xff4a3d, 0x54e06a, 0x4d8dff, 0xa8703c, 0xf4f4f4, 0xffe04a, 0x4fe6ea, 0x9a9a9a, 0xff9a3a, 0xff7ad0, 0xb06cff];
    BEAMS.iter().position(|b| name.split(' ').next() == Some(b)).map(|i| hex(c[i]))
}

/// The beam that rises from a label, if its rule has one. Drawn before all labels.
fn beam_at(p: &Painter, r: Rect, v: &Verdict) {
    if let Some(c) = v.style.get("PlayEffect").and_then(|e| beam(e)).filter(|_| v.shown) {
        let clip = p.clip_rect().top();
        let top = (r.top() - 130.0).max(clip);
        let mut m = Mesh::default();
        for (y, a) in [(r.top(), 0.75), (top, 0.0)] {
            for (dx, k) in [(-7.0, 0.0), (0.0, 1.0), (7.0, 0.0)] {
                m.colored_vertex(pos2(r.center().x + dx, y), fade(c, a * k));
            }
        }
        for i in 0..2 {
            m.add_triangle(i, i + 1, i + 3);
            m.add_triangle(i + 1, i + 4, i + 3);
        }
        p.add(m);
        halo(p, r.center(), 0.0, r.width() * 0.55, fade(c, 0.22));
    }
}

/// The label as the game would draw it: box, words and a note if it rings.
fn drop_at(ui: &egui::Ui, r: Rect, l: &Label, v: &Verdict, hot: bool) {
    let mut p = ui.painter().clone();
    if !v.shown {
        p.multiply_opacity(if hot { 0.85 } else { 0.5 });
    }
    p.rect(r, 0.0, colour(v, "SetBackgroundColor", [0, 0, 0, 200]), Stroke::new(1.0_f32, colour(v, "SetBorderColor", [0, 0, 0, 0])), StrokeKind::Inside);
    p.galley(r.center() - l.galley.size() / 2.0, l.galley.clone(), INK);
    if hot {
        p.rect_stroke(r.expand(3.0), 1.0, Stroke::new(1.5_f32, MOLTEN), StrokeKind::Outside);
    }
    if v.shown && sound(v).is_some() {
        note(&p, pos2(r.right() + 1.0, r.top() - 1.0), MOLTEN);
    }
}

/// Number of the game's alert a rule plays.
fn sound(v: &Verdict) -> Option<&str> {
    ["PlayAlertSound", "PlayAlertSoundPositional"].iter().find_map(|k| v.style.get(*k)).and_then(|s| s.split(' ').next()).filter(|n| *n != "0" && *n != "None")
}

fn note(p: &Painter, c: Pos2, col: Color32) {
    p.circle_filled(c, 7.0, DEEP);
    p.circle_filled(c + vec2(-1.5, 2.5), 2.2, col);
    p.line_segment([c + vec2(0.4, 2.5), c + vec2(0.4, -4.0)], Stroke::new(1.3_f32, col));
    p.line_segment([c + vec2(0.4, -4.0), c + vec2(3.6, -2.4)], Stroke::new(1.3_f32, col));
}

/// Places labels around the middle without covering each other; `None` finds no room.
fn scatter(size: Vec2, all: &[Vec2]) -> Vec<Option<Rect>> {
    let mut out: Vec<Option<Rect>> = vec![];
    let whole = Rect::from_min_size(Pos2::ZERO, size).shrink(12.0);
    // Where the hero stands.
    let hero = Rect::from_center_size((size / 2.0).to_pos2(), vec2(40.0, 40.0));
    for (n, s) in all.iter().enumerate() {
        let start = n as f32 * 2.4;
        let found = (0..420).find_map(|i| {
            let (a, d) = (start + i as f32 * 0.37, 26.0 + i as f32 * 1.25);
            let r = Rect::from_center_size(pos2(size.x / 2.0 + a.cos() * d * 1.7, size.y / 2.0 + a.sin() * d * 0.62), *s);
            let free = whole.contains_rect(r) && !r.intersects(hero) && out.iter().flatten().all(|o| !o.expand2(vec2(9.0, 8.0)).intersects(r));
            free.then_some(r)
        });
        out.push(found);
    }
    out
}

/// The floor of a dungeon in the light of the hero.
fn floor(p: &Painter, r: Rect, accent: Color32) {
    p.rect_filled(r, 0.0, DEEP);
    let p = p.with_clip_rect(r);
    halo(&p, r.center(), 0.0, r.width() * 0.46, Color32::from_rgb(52, 40, 32));
    // Flagstones seen from above at a slant, as in the game.
    let (w, h) = (92.0, 46.0);
    let n = (r.width() / w) as i32 + 3;
    for i in -n..=n {
        let x = r.center().x + i as f32 * w;
        let run = r.height() / h * w / 2.0;
        for s in [-1.0, 1.0] {
            p.line_segment([pos2(x - s * run / 2.0, r.top()), pos2(x + s * run / 2.0, r.bottom())], Stroke::new(1.0_f32, Color32::from_black_alpha(110)));
        }
    }
    let c = r.center();
    p.add(Shape::ellipse_stroke(c, vec2(19.0, 9.0), Stroke::new(1.5_f32, fade(accent, 0.9))));
    p.add(Shape::ellipse_filled(c, vec2(9.0, 4.0), fade(accent, 0.5)));
}

fn scene(u: &mut Ui, ui: &mut egui::Ui, a: &Audit) {
    let ex = u.d.exalted;
    between(ui, 520.0, |ui, side| {
        if side == 0 {
            h2(ui, tr("Yerde ne görürsün?", "What will you see on the ground?"));
        } else {
            let mut all = !u.filter.real;
            if check(ui, &mut all, tr("Gizlenenleri soluk göster", "Show hidden ones faintly")).changed() {
                u.filter.real = !all;
            }
        }
    });
    // Tiers: how many of each the filter shows.
    chips(ui, |ui| {
        muted(ui, tr("Görünen / toplam", "Shown / all"));
        for (i, (_, label)) in tiers(ex).iter().enumerate() {
            let of = a.items.iter().filter(|e| e.known && !unique(e) && tier_of(e, ex) == i);
            let (shown, count) = of.fold((0, 0), |(s, n), e| (s + e.verdict.shown as usize, n + 1));
            if count == 0 {
                continue;
            }
            let on = u.filter.tier == Some(i);
            let r = pill(ui, &format!("{label}   {shown}/{count}"), on);
            if r.on_hover_text(tf!("{count} eşyanın {shown} tanesini gösterir", "shows {shown} of {count} items")).clicked() {
                u.filter.tier = (!on).then_some(i);
            }
        }
    });
    // Even steps through the prices, so the ground looks like a real mix.
    let real = u.filter.real;
    let mut pool: Vec<&Judged> = a.items.iter().filter(|e| e.known && !unique(e) && u.filter.tier.is_none_or(|t| tier_of(e, ex) == t) && (!real || e.verdict.shown)).collect();
    pool.sort_by(|x, y| y.divine.total_cmp(&x.divine));
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 350.0), Sense::hover());
    let many = if r.width() < 600.0 { 15 } else { 30 };
    let step = (pool.len() as f32 / many as f32).max(1.0);
    let mut some: Vec<&Judged> = (0..many).filter_map(|i| pool.get((i as f32 * step) as usize).copied()).collect();
    if let Some(e) = u.filter.picked.as_ref().and_then(|b| pool.iter().find(|e| e.name == b.base)) {
        // What is in the workshop always lies there.
        some.retain(|o| o.name != e.name);
        some.insert(0, e);
    }
    floor(ui.painter(), r, super::art::accent(super::View::Filter));
    if some.is_empty() {
        ui.painter().text(r.center() + vec2(0.0, 40.0), Align2::CENTER_CENTER, tr("Yerde bir şey görünmüyor.", "Nothing shows on the ground."), body(BODY), INK2);
        return;
    }
    let labels: Vec<Label> = some.iter().map(|e| words(ui.painter(), &e.verdict, &e.name, 210.0)).collect();
    let places = scatter(r.size(), &labels.iter().map(|l| l.size).collect::<Vec<_>>());
    let mut hit = None;
    let clip = ui.clip_rect();
    ui.set_clip_rect(clip.intersect(r));
    for (e, at) in some.iter().zip(&places) {
        if let Some(at) = at {
            beam_at(ui.painter(), at.translate(r.min.to_vec2()), &e.verdict);
        }
    }
    for ((e, l), at) in some.iter().zip(&labels).zip(&places) {
        let Some(at) = at.map(|b| b.translate(r.min.to_vec2())) else { continue };
        let resp = ui.interact(at, ui.id().with(("yerde", &e.name)), Sense::click());
        name(ui, &resp, &format!("yerde {}", e.name));
        let on = u.filter.picked.as_ref().is_some_and(|b| b.base == e.name);
        drop_at(ui, at, l, &e.verdict, on || resp.hovered() || resp.has_focus());
        let resp = hand(resp).on_hover_ui_at_pointer(|ui| {
            ui.spacing_mut().item_spacing.y = 3.0;
            row(ui, |ui| {
                if !e.image.is_empty() {
                    images::icon(ui, &e.image, 30.0);
                }
                text(ui, &e.name, 15.0, INK);
            });
            text(ui, apiece(e.divine, u.d.exalted), BODY, MOLTEN);
            muted(ui, format!("{} · {}", if e.verdict.shown { tr("gösterir", "shows") } else { tr("gizler", "hides") }, rule(&e.verdict)));
            if let Some(n) = sound(&e.verdict) {
                muted(ui, tf!("Ses {n}", "Sound {n}"));
            }
        });
        if resp.clicked() {
            hit = Some(*e);
        }
    }
    ui.set_clip_rect(clip);
    muted(ui, tr("Etiketler filtrenin renkleri ve boyutuyla çizilir; ışık huzmesi ve nota işareti varsa onlar da. Birine bas, aşağıda kuralını değiştir.", "Labels are drawn in the colours and size of the filter, with its beam and a note if it rings. Press one to change its rule below."));
    if let Some(e) = hit {
        pick(u, a, e);
    }
}

// ---- the workshop ----

/// Looks to begin with: words, ground and edge.
const READY: [(&str, &str, [[u8; 3]; 3]); 6] = [
    ("Altın", "Gold", [[20, 16, 8], [240, 200, 90], [255, 255, 255]]),
    ("Kan", "Blood", [[255, 255, 255], [150, 20, 20], [255, 120, 100]]),
    ("Zümrüt", "Emerald", [[10, 30, 16], [90, 220, 130], [230, 255, 235]]),
    ("Buz", "Ice", [[10, 24, 40], [130, 210, 250], [255, 255, 255]]),
    ("Gece", "Night", [[214, 190, 255], [36, 18, 58], [170, 110, 255]]),
    ("Sade", "Plain", [[245, 235, 200], [40, 34, 20], [200, 170, 90]]),
];

/// The verdict of a look alone, for drawing it.
fn as_verdict(l: &Look, shown: bool) -> Verdict {
    let c = |[r, g, b]: [u8; 3]| format!("{r} {g} {b} 255");
    let mut style = std::collections::BTreeMap::from([
        ("SetFontSize".to_string(), l.size.to_string()),
        ("SetTextColor".into(), c(l.text)),
        ("SetBackgroundColor".into(), c(l.back)),
        ("SetBorderColor".into(), c(l.edge)),
    ]);
    if l.sound > 0 {
        style.insert("PlayAlertSound".into(), l.sound.to_string());
    }
    if !l.beam.is_empty() {
        style.insert("PlayEffect".into(), l.beam.clone());
    }
    Verdict { shown, line: None, note: String::new(), style, own: None }
}

fn beam_name(b: &str) -> &str {
    let turkish = ["Kırmızı", "Yeşil", "Mavi", "Kahverengi", "Beyaz", "Sarı", "Camgöbeği", "Gri", "Turuncu", "Pembe", "Mor"];
    BEAMS.iter().position(|x| *x == b).map_or(b, |i| tr(turkish[i], BEAMS[i]))
}

fn bench(u: &mut Ui, ui: &mut egui::Ui, a: &Audit, wish: &mut Option<Do>) {
    let Some(b) = &mut u.filter.picked else { return };
    let base = b.base.clone();
    let mut close = false;
    between(ui, 420.0, |ui, side| {
        if side == 0 {
            h2(ui, base.clone());
        } else if link(ui, tr("Kapat", "Close")).clicked() {
            close = true;
        }
    });
    let test = Fallen { stack: b.stack.unwrap_or(1.0).max(1.0), quality: b.quality.unwrap_or(0.0), ..Fallen::of_base(&base, false) };
    let before = judge(&a.blocks, &test);
    let hides = b.rule.level == Level::Gizle;
    // Our section stands first, so our rule decides wherever it applies.
    let applies = match hides {
        true => (b.rule.stack == 0 || test.stack < b.rule.stack as f64) && (b.rule.quality == 0 || test.quality < b.rule.quality as f64),
        false => test.stack >= b.rule.stack as f64 && test.quality >= b.rule.quality as f64,
    };
    let first = Look::first(&b.rule, &base, &a.blocks);
    let look = b.rule.look.clone().unwrap_or_else(|| first.clone());
    columns(ui, &[1.0, 1.25], 640.0, |ui, side| {
        if side == 0 {
            let after = if applies { as_verdict(&look, !hides) } else { before.clone() };
            for (title, v) in [("Şimdi", &before), ("Kaydedince", &after)] {
                // Without our own rule the rest of the filter would decide; that is only known after saving.
                let unsure = title == "Kaydedince" && !applies && a.rules.contains_key(&base);
                let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 104.0), Sense::hover());
                floor(ui.painter(), r, Color32::TRANSPARENT);
                ui.painter().text(r.left_top() + vec2(10.0, 8.0), Align2::LEFT_TOP, if title == "Şimdi" { tr("Şimdi", "Now") } else { tr("Kaydedince", "After saving") }, body(SMALL), INK2);
                let what = if test.stack > 1.0 { format!("{}x {base}", whole(test.stack)) } else { base.clone() };
                if unsure {
                    ui.painter().text(r.center(), Align2::CENTER_CENTER, tr("filtrenin kendi kuralı karar verir", "the filter's own rule decides"), body(BODY), INK2);
                    continue;
                }
                let l = words(ui.painter(), v, &what, r.width() - 50.0);
                let clip = ui.clip_rect();
                ui.set_clip_rect(clip.intersect(r));
                let at = Rect::from_center_size(r.center() + vec2(0.0, 12.0), l.size);
                beam_at(ui.painter(), at, v);
                drop_at(ui, at, &l, v, false);
                ui.set_clip_rect(clip);
                let state = if v.shown { tr("görünür", "shown") } else { tr("gizli", "hidden") };
                ui.painter().text(r.right_top() + vec2(-10.0, 8.0), Align2::RIGHT_TOP, state, body(SMALL), if v.shown { GOOD } else { BAD });
            }
            row(ui, |ui| {
                muted(ui, tr("Dene: adet", "Try: stack"));
                number(ui, "dene adet", &mut b.stack, 58.0);
                muted(ui, tr("kalite", "quality"));
                number(ui, "dene kalite", &mut b.quality, 58.0);
            });
            muted(ui, rule(&before));
            return;
        }
        if a.online {
            text(ui, tr("Bu filtre siteden takip ediliyor. Kural yazmak için aşağıdan düzenlenebilir kopyasını çıkar.", "This filter is followed from the site. Make an editable copy below to write rules."), BODY, AMBER);
            return;
        }
        row(ui, |ui| {
            for (l, label) in [(Level::Vurgula, tr("Vurgula", "Highlight")), (Level::Goster, tr("Göster", "Show")), (Level::Gizle, tr("Gizle", "Hide"))] {
                if mark(ui, label, b.rule.level == l, l != Level::Gizle).clicked() {
                    b.rule.level = l;
                }
            }
        });
        let hides = b.rule.level == Level::Gizle;
        row(ui, |ui| {
            say(ui, if hides { tr("Yalnızca adet şundan azsa", "Only if the stack is below") } else { tr("Yalnızca adet en az", "Only for stacks of at least") });
            threshold(ui, "eşik adet", &mut b.rule.stack, 5000.0);
            say(ui, if hides { tr("ve kalite şundan azsa", "and the quality below") } else { tr("ve kalite en az", "and quality of at least") });
            threshold(ui, "eşik kalite", &mut b.rule.quality, 100.0);
        });
        muted(ui, tr("Boş bırakırsan sınır yok. Sınırın dışında kalanlara filtrenin kendi kuralı karar verir.", "Empty means no limit. The filter's own rules decide about everything outside it."));
        if !hides {
            looks(ui, &mut b.rule, first.clone());
        }
        row(ui, |ui| {
            if main_btn(ui, tr("Filtreye yaz", "Write to the filter")).clicked() {
                *wish = Some(Do::Rule(base.clone(), b.rule.clone()));
            }
            if a.rules.contains_key(&base) && btn(ui, tr("Kuralımı kaldır", "Remove my rule")).clicked() {
                *wish = Some(Do::Level(vec![base.clone()], None));
            }
        });
    });
    if close {
        u.filter.picked = None;
    }
}

fn threshold(ui: &mut egui::Ui, id: &str, v: &mut u32, most: f64) {
    let mut n = Some(*v as f64).filter(|v| *v > 0.0);
    if number(ui, id, &mut n, 62.0).changed() {
        *v = n.unwrap_or(0.0).clamp(0.0, most) as u32;
    }
}

/// Colours, size, sound and beam of a rule.
fn looks(ui: &mut egui::Ui, rule: &mut Rule, first: Look) {
    let mut l = rule.look.clone().unwrap_or_else(|| first.clone());
    text(ui, tr("Görünüşü", "Its look"), 13.0, INK2);
    row(ui, |ui| {
        ui.spacing_mut().item_spacing = vec2(8.0, 8.0);
        for (turkish, english, [words, back, edge]) in READY {
            let c = |c: [u8; 3]| Color32::from_rgb(c[0], c[1], c[2]);
            let on = (l.text, l.back, l.edge) == (words, back, edge);
            let label = tr(turkish, english);
            let g = ui.painter().layout_no_wrap(label.into(), body(13.5), c(words));
            let (r, resp) = ui.allocate_exact_size(g.size() + vec2(20.0, 8.0), Sense::click());
            name(ui, &resp, label);
            ui.painter().rect(r, 0.0, c(back), Stroke::new(1.0_f32, c(edge)), StrokeKind::Inside);
            ui.painter().galley(r.center() - g.size() / 2.0, g, c(words));
            if on {
                ui.painter().rect_stroke(r.expand(2.5), 1.0, Stroke::new(1.5_f32, MOLTEN), StrokeKind::Outside);
            }
            focus_ring(ui, &resp, r, 2.0);
            if hand(resp).clicked() {
                (l.text, l.back, l.edge) = (words, back, edge);
            }
        }
    });
    row(ui, |ui| {
        ui.spacing_mut().item_spacing.x = 8.0;
        for (label, c) in [(tr("Yazı", "Text"), &mut l.text), (tr("Zemin", "Ground"), &mut l.back), (tr("Kenar", "Edge"), &mut l.edge)] {
            muted(ui, label);
            let r = ui.color_edit_button_srgb(c);
            name(ui, &r, &format!("renk {label}"));
        }
        muted(ui, tr("Boyut (18-45)", "Size (18-45)"));
        let mut size = Some(l.size as f64);
        if number(ui, "boyut", &mut size, 50.0).changed() {
            l.size = size.unwrap_or(40.0).clamp(18.0, 45.0) as u32;
        }
    });
    row(ui, |ui| {
        ui.spacing_mut().item_spacing.x = 8.0;
        muted(ui, tr("Ses", "Sound"));
        let names: Vec<String> = (0..=16).map(|n| if n == 0 { tr("sessiz", "silent").into() } else { tf!("ses {n}", "sound {n}") }).collect();
        let all: Vec<(u32, &str)> = names.iter().enumerate().map(|(i, n)| (i as u32, n.as_str())).collect();
        combo(ui, "kural sesi", &all, &mut l.sound);
        muted(ui, tr("Işık huzmesi", "Beam"));
        let all: Vec<(String, &str)> = std::iter::once((String::new(), tr("yok", "none"))).chain(BEAMS.iter().map(|b| (b.to_string(), beam_name(b)))).collect();
        combo(ui, "kural ışığı", &all, &mut l.beam);
    });
    rule.look = (l != first).then_some(l);
}

fn about(u: &mut Ui, ui: &mut egui::Ui, a: &Audit, wish: &mut Option<Do>) {
    let labels: Vec<(String, String)> = a
        .files
        .iter()
        .map(|f| (f.name.clone(), format!("{}{}{}", f.name, if f.active { tr(" (oyunda seçili)", " (used in the game)") } else { "" }, if f.online { " (online)" } else { "" })))
        .collect();
    let choices: Vec<(String, &str)> = labels.iter().map(|(n, l)| (n.clone(), l.as_str())).collect();
    between(ui, 560.0, |ui, side| {
        if side == 0 {
            h2(ui, tr("Dosya ve sınırlar", "File and limits"));
            return;
        }
        let mut file = a.chosen.clone();
        if combo(ui, "filtre dosyası", &choices, &mut file) {
            *wish = Some(Do::Choose(file));
        }
    });
    muted(
        ui,
        tr("Filtren piyasa fiyatlarıyla karşılaştırılır (tek adet, alan seviyesi 80). Değişiklikler dosyanın başına ayrı bir bölüm olarak yazılır, filtrenin kendisi değişmez; ilk hali cache/filtre-yedek klasöründe saklanır.", "Your filter is compared with market prices (one piece, area level 80). Changes are written as a section of their own at the top of the file, the filter itself stays as it is; the first version is kept in cache/filtre-yedek."),
    );
    let active = a.files.iter().any(|f| f.active && f.name == a.chosen && f.online == a.online);
    if a.online {
        row(ui, |ui| {
            say(ui, tr("Bu filtre siteden takip ediliyor, oyun üzerine yazar. Değiştirmek için kopyasını çıkar.", "This filter is followed from the site and the game overwrites it. Make a copy to change it."));
            if btn(ui, tr("Düzenlenebilir kopya oluştur", "Make an editable copy")).clicked() {
                *wish = Some(Do::Copy);
            }
        });
    } else if !active {
        text(ui, tr("Oyunda bu filtre seçili değil. Değişikliklerin görünmesi için oyunun ayarlarından bu filtreyi seç.", "The game is not using this filter. Choose it in the game's options to see your changes."), 13.5, AMBER);
    }
    let old = u.kept.limits.clone();
    row(ui, |ui| {
        ui.spacing_mut().item_spacing.x = 22.0;
        for (label, id, v) in [(tr("Değerli say: en az", "Valuable: at least"), "değerli", &mut u.kept.limits.high), (tr("Ucuz say: en çok", "Cheap: at most"), "ucuz", &mut u.kept.limits.low)] {
            // Measured first, so that the group moves to the next line as a whole.
            let wide = ui.painter().layout_no_wrap(label.into(), body(BODY), INK).size().x + 70.0 + 16.0 + 54.0;
            ui.allocate_ui_with_layout(vec2(wide, 28.0), Layout::left_to_right(Align::Center), |ui| {
                ui.set_min_width(wide);
                ui.spacing_mut().item_spacing.x = 8.0;
                say(ui, label);
                let mut n = Some(*v);
                if number(ui, id, &mut n, 70.0).changed() {
                    *v = n.unwrap_or(0.0).max(0.0);
                }
                muted(ui, "exalted");
            });
        }
        if u.filter.changed && active {
            let r = ui.add_enabled(u.d.game, |ui: &mut egui::Ui| main_btn(ui, tr("Oyunda yenile", "Reload in the game")));
            let hint = tr("Oyuna /reloaditemfilter yazar", "Types /reloaditemfilter into the game");
            if r.on_hover_text(hint).on_disabled_hover_text(tf!("{hint}\nOyun açıkken çalışır", "{hint}\nWorks while the game is running")).clicked() {
                u.chat("/reloaditemfilter");
            }
        }
    });
    if u.kept.limits != old {
        u.save();
    }
    if let Some((what, v)) = &a.checked {
        need_letters(ui.ctx(), what);
        row(ui, |ui| {
            muted(ui, tr("Son baktığın eşya", "Last item you checked"));
            say(ui, what);
            badge(ui, if v.shown { tr("gösterir", "shows") } else { tr("gizler", "hides") }, v.shown);
            muted(ui, rule(v));
        });
    }
}

/// The deciding rule in words.
fn rule(v: &Verdict) -> String {
    // Our own blocks were written in the language of their day.
    let own = v.own.map(|l| match l {
        Level::Vurgula => tr("PoE 2 Hermes: vurgula", "PoE 2 Hermes: highlight"),
        Level::Goster => tr("PoE 2 Hermes: göster", "PoE 2 Hermes: show"),
        Level::Gizle => tr("PoE 2 Hermes: gizle", "PoE 2 Hermes: hide"),
    });
    match v.line {
        Some(l) if own.is_some() => tf!("satır {l} · {}", "line {l} · {}", own.unwrap_or_default()),
        Some(l) if v.note.is_empty() => tf!("satır {l}", "line {l}"),
        Some(l) => tf!("satır {l} · {}", "line {l} · {}", v.note),
        None => tr("hiçbir kural tutmuyor", "no rule matches").into(),
    }
}

fn copies(u: &mut Ui, ui: &mut egui::Ui, a: &Audit, wish: &mut Option<Do>) {
    let open = &mut u.filter.copies;
    let label = tf!("Eski hallerine dön ({})", "Go back to an earlier version ({})", a.backups.len());
    let g = ui.painter().layout_no_wrap(label.clone(), body(BODY), INK);
    let (r, resp) = ui.allocate_exact_size(vec2(g.size().x + 22.0, 22.0), Sense::click());
    name(ui, &resp, &label);
    let (at, c) = (pos2(r.left() + 6.0, r.center().y), if resp.hovered() { MOLTEN } else { VERDIGRIS });
    let corners = if *open { [(-4.5, -2.5), (4.5, -2.5), (0.0, 3.5)] } else { [(-2.5, -4.5), (3.5, 0.0), (-2.5, 4.5)] };
    ui.painter().add(Shape::convex_polygon(corners.iter().map(|(x, y)| at + vec2(*x, *y)).collect(), c, Stroke::NONE));
    ui.painter().galley(pos2(r.left() + 20.0, r.center().y - g.size().y / 2.0), g, INK);
    focus_ring(ui, &resp, r, 2.0);
    if hand(resp).clicked() {
        *open = !*open;
    }
    if !*open {
        return;
    }
    muted(ui, tr("Program filtreyi değiştirmeden önceki halini saklar. Geri dönünce şimdiki hali de burada kalır.", "The filter is kept as it was before each change. When you go back, the present version stays here too."));
    ui.spacing_mut().item_spacing.y = 0.0;
    for (file, at) in &a.backups {
        let at = to_local(*at);
        zone(ui, |ui, side| {
            if side == 0 {
                say(ui, format!("{} {}, {}", day(at), day_of(at).2, hour(at)));
            } else if link(ui, tr("Bu hale dön", "Go back to this")).clicked() {
                *wish = Some(Do::Restore(file.clone()));
            }
        });
    }
}

fn table(u: &mut Ui, ui: &mut egui::Ui, a: &Audit, wish: &mut Option<Do>) {
    let (ex, lim) = (u.d.exalted, u.kept.limits.clone());
    let of = |l: List| a.items.iter().filter(move |e| belongs(a, e, l, ex, lim.low, lim.high));
    let mut found: Vec<&Judged> = vec![];
    pad(ui, |ui| {
        let p = &mut u.filter;
        chips(ui, |ui| {
            for (l, ..) in LISTS {
                let title = list_name(l).0;
                if pill(ui, &format!("{title} ({})", whole(of(l).count() as f64)), p.list == l).clicked() {
                    p.list = l;
                }
            }
        });
        let q = p.q.trim().to_lowercase();
        found = of(p.list).filter(|e| p.tier.is_none_or(|t| tier_of(e, ex) == t)).filter(|e| q.is_empty() || e.name.to_lowercase().contains(&q)).collect();
        // The dearest matters most, among cheap things the cheapest.
        found.sort_by(|x, y| if p.list == List::Cheap { x.divine.total_cmp(&y.divine) } else { y.divine.total_cmp(&x.divine) });
        // A base can stand in the list for its unique; only what has its own price is changed at once.
        let bases: HashSet<&str> = found.iter().filter(|e| !unique(e)).map(|e| e.name.as_str()).collect();
        let bulk = match p.list {
            _ if a.online || bases.is_empty() => None,
            List::Hidden => Some((tf!("Listedekilerin hepsini göster ({})", "Show everything in the list ({})", bases.len()), Some(Level::Goster))),
            List::Cheap => Some((tf!("Listedekilerin hepsini gizle ({})", "Hide everything in the list ({})", bases.len()), Some(Level::Gizle))),
            List::Mine => Some((tf!("Kurallarımın hepsini kaldır ({})", "Remove all my rules ({})", bases.len()), None)),
            List::All => None,
        };
        let hint = list_name(p.list).1;
        row(ui, |ui| {
            field(ui, &mut p.q, tr("Eşya ara", "Search item"), 230.0);
            if let Some((label, level)) = &bulk {
                if btn(ui, label).clicked() {
                    *wish = Some(Do::Level(bases.iter().map(|b| b.to_string()).collect(), *level));
                }
            }
            muted(ui, hint);
        });
    });
    if found.is_empty() {
        let none = if u.filter.list == List::Hidden && u.filter.q.trim().is_empty() { tr("Bu eşiğin üzerinde gizlenen eşya yok.", "Nothing above this limit is hidden.") } else { tr("Liste boş.", "The list is empty.") };
        return empty(ui, none);
    }
    // Without room the look on the ground and the switches share a column.
    let wide = ui.available_width() > 700.0;
    let (t, names, high) = if wide {
        (Table::new(ui, &[(W::Part(1.0), false), (W::Pt(66.0), true), (W::Part(0.85), false), (W::Pt(184.0), false)]), &[tr("Eşya", "Item"), "Exalted", tr("Yerde görünüşü", "On the ground"), tr("Değiştir", "Change")][..], 50.0)
    } else {
        (Table::new(ui, &[(W::Part(1.0), false), (W::Pt(62.0), true), (W::Pt(200.0), false)]), &[tr("Eşya", "Item"), "Exalted", tr(tr("Görünüşü", "Its look"), "Look")][..], 82.0)
    };
    t.head(ui, names);
    let mut open = None;
    for e in found {
        let line = t.row(ui, high, true, |ui, i| match i {
            0 => {
                ui.spacing_mut().item_spacing.x = 9.0;
                if !e.image.is_empty() {
                    images::icon(ui, &e.image, 28.0);
                }
                let r = lines(ui, &e.name, INK, &e.best.as_ref().map_or(String::new(), |b| tf!("en değerlisi {b}", "best is {b}")));
                tip(r, &[e.name.clone(), e.best.as_ref().map_or(String::new(), |b| tf!("En değerli unique: {b}", "Best unique: {b}")), rule(&e.verdict)]);
            }
            1 => drop(say(ui, exact(e.divine * ex))),
            2 if wide => ground(ui, e, high),
            2 => {
                ui.vertical(|ui| {
                    ui.spacing_mut().item_spacing.y = 2.0;
                    ground(ui, e, 48.0);
                    levels(ui, a, e, wish);
                });
            }
            _ => levels(ui, a, e, wish),
        });
        name(ui, &line, &format!("incele {}", e.name));
        if line.clicked() {
            open = Some(e);
        }
    }
    if let Some(e) = open {
        pick(u, a, e);
    }
}

/// Puts a thing into the workshop.
fn pick(u: &mut Ui, a: &Audit, e: &Judged) {
    let first = if e.verdict.shown { Level::Goster } else { Level::Gizle };
    let rule = a.rules.get(&e.name).cloned().unwrap_or(first.into());
    u.filter.picked = Some(Bench { base: e.name.clone(), rule, stack: Some(1.0), quality: Some(0.0) });
}

/// The three switches of one base type; pressing the lit one removes the rule.
fn levels(ui: &mut egui::Ui, a: &Audit, e: &Judged, wish: &mut Option<Do>) {
    if unique(e) {
        muted(ui, tr("unique, yalnızca bilgi", "unique, for information"));
        return;
    }
    if a.online {
        return;
    }
    let now = a.rules.get(&e.name).map(|r| r.level);
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 6.0;
        for (l, label) in [(Level::Vurgula, tr("Vurgula", "Highlight")), (Level::Goster, tr("Göster", "Show")), (Level::Gizle, tr("Gizle", "Hide"))] {
            if mark(ui, label, now == Some(l), l != Level::Gizle).clicked() {
                *wish = Some(Do::Level(vec![e.name.clone()], (now != Some(l)).then_some(l)));
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn verdict(shown: bool, style: &[(&str, &str)]) -> Verdict {
        Verdict { shown, line: None, note: String::new(), style: style.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect(), own: None }
    }

    #[test]
    fn sorts_things_into_lists() {
        let item = |name: &str, cat, divine, shown, known| Judged { name: name.into(), cat, divine, image: String::new(), best: None, verdict: verdict(shown, &[]), known };
        let mut a = Audit::default();
        a.rules.insert("Mine".into(), Level::Gizle.into());
        let is = |e: &Judged, l| belongs(&a, e, l, 300.0, 0.2, 5.0);
        assert!(is(&item("Dear", "Currency", 1.0, false, true), List::Hidden));
        assert!(is(&item("Dear", "unique", 1.0, false, true), List::Hidden));
        // Not judged fairly, or already shown.
        assert!(!is(&item("Dear", "Currency", 1.0, false, false), List::Hidden));
        assert!(!is(&item("Dear", "Currency", 1.0, true, true), List::Hidden));
        assert!(is(&item("Cheap", "Currency", 0.0001, true, true), List::Cheap));
        assert!(!is(&item("Cheap", "unique", 0.0001, true, true), List::Cheap));
        assert!(is(&item("Mine", "Currency", 1.0, true, true), List::Mine) && !is(&item("Mine", "unique", 1.0, true, true), List::Mine));
    }

    #[test]
    fn labels_never_overlap() {
        let all: Vec<Vec2> = (0..30).map(|i| vec2(90.0 + (i % 5) as f32 * 25.0, 22.0)).collect();
        let at = scatter(vec2(900.0, 350.0), &all);
        assert!(at.iter().flatten().count() > 20);
        for (i, a) in at.iter().enumerate() {
            assert!(at.iter().skip(i + 1).flatten().all(|b| a.is_none_or(|a| !a.intersects(*b))));
        }
    }

    #[test]
    fn reads_colours() {
        let v = verdict(true, &[("a", "1 2 3"), ("b", "1 2 3 0"), ("c", "x")]);
        assert_eq!(colour(&v, "a", [0; 4]), Color32::from_rgb(1, 2, 3));
        assert_eq!(colour(&v, "b", [0; 4]), Color32::TRANSPARENT);
        assert_eq!(colour(&v, "c", [9, 9, 9, 255]), Color32::from_rgb(9, 9, 9));
    }
}
