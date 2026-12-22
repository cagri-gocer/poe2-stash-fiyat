//! Notların kendisi: pencere ile oyun içi paneller aynı listeyi paylaşır (cache/notlar.json).
//! Her not oyunun üstüne iğnelenebilir; istenirse yalnızca seçilen yerlerde görünür.

use super::hud::{self, World};
use super::kit::*;
use super::{images, kept};
use crate::log::Zone;
use egui::text::{LayoutJob, TextFormat};
use egui::*;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard};

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Note {
    pub id: u64,
    pub ad: String,
    pub klasor: String,
    pub metin: String,
    /// A picture instead of a text: its path.
    pub resim: Option<String>,
    /// Where it shows in the game: "perde 3", "harita", "hideout", "town" or part of an area's name. Empty: everywhere.
    pub yer: Vec<String>,
}

impl Note {
    /// Its name, or the first words of what is written.
    pub fn title(&self) -> String {
        if !self.ad.trim().is_empty() {
            return self.ad.trim().into();
        }
        let first = self.metin.lines().map(|l| l.trim_start_matches(['#', '-', '*', ' ']).trim()).find(|l| !l.is_empty());
        first.map_or(crate::lang::t("Adsız not", "Untitled note").into(), |l| l.chars().take(32).collect())
    }

    pub fn shows_in(&self, zone: Option<&Zone>) -> bool {
        self.yer.is_empty() || zone.is_some_and(|z| self.yer.iter().any(|p| matches(p, z)))
    }
}

fn matches(place: &str, z: &Zone) -> bool {
    let p = place.trim().to_lowercase();
    let act = |w: &str| p.strip_prefix(w).and_then(|n| n.trim().parse::<u8>().ok());
    if let Some(a) = act("perde").or(act("act")) {
        return z.code.starts_with(&format!("G{a}_"));
    }
    match p.as_str() {
        "" => false,
        "harita" | "map" | "maps" => z.kind == "m" || (z.kind == "o" && z.level >= 65),
        "hideout" => z.kind == "h",
        "town" | "kasaba" => z.kind == "t",
        _ => z.name.to_lowercase().contains(&p),
    }
}

#[derive(Default)]
struct Store {
    file: Option<PathBuf>,
    all: Vec<Note>,
    /// Rises with every change, so the window and the panels notice.
    version: u64,
    /// The last write failed.
    failed: bool,
}

static STORE: Mutex<Store> = Mutex::new(Store { file: None, all: vec![], version: 0, failed: false });

fn store() -> MutexGuard<'static, Store> {
    STORE.lock().unwrap_or_else(|e| e.into_inner())
}

impl Store {
    /// The notes in `cache`. The one note of earlier versions becomes the first of them.
    fn read(cache: &Path) -> Store {
        let file = cache.join("notlar.json");
        let all: Vec<Note> = match std::fs::read(&file) {
            Ok(b) => match serde_json::from_slice(&b) {
                Ok(all) => all,
                Err(_) => {
                    // Damaged: it is put aside rather than written over.
                    let _ = std::fs::rename(&file, cache.join(format!("notlar-bozuk-{}.json", crate::app::unix_now())));
                    vec![]
                }
            },
            Err(_) => {
                let old = kept::Kept::load(&cache.join("sayfa.json")).note;
                if old.trim().is_empty() { vec![] } else { vec![Note { id: 1, ad: crate::lang::t("Notlarım", "My notes").into(), metin: old, ..Default::default() }] }
            }
        };
        Store { file: Some(file), all, version: 1, failed: false }
    }

    fn write(&self) -> std::io::Result<()> {
        let Some(file) = &self.file else { return Ok(()) };
        let next = file.with_extension("yeni");
        std::fs::write(&next, serde_json::to_vec_pretty(&self.all)?)?;
        std::fs::rename(next, file)
    }

    fn change<R>(&mut self, f: impl FnOnce(&mut Vec<Note>) -> R) -> R {
        let r = f(&mut self.all);
        self.version += 1;
        self.failed = self.write().is_err();
        r
    }
}

/// Reads the notes once; later calls change nothing.
pub fn load(cache: &Path) {
    let mut s = store();
    if s.file.is_none() {
        *s = Store::read(cache);
    }
}

pub fn version() -> u64 {
    store().version
}

pub fn all() -> Vec<Note> {
    store().all.clone()
}

pub fn get(id: u64) -> Option<Note> {
    store().all.iter().find(|n| n.id == id).cloned()
}

/// `false` if the notes could not be written to the disk.
pub fn change(f: impl FnOnce(&mut Vec<Note>)) -> bool {
    let mut s = store();
    s.change(f);
    !s.failed
}

/// Adds a note and gives its number.
pub fn add(mut n: Note) -> u64 {
    store().change(|all| {
        // Never a number that was used before: panels remember their place by it.
        n.id = all.iter().map(|n| n.id).max().unwrap_or(0).max(crate::app::unix_now()) + 1;
        let id = n.id;
        all.push(n);
        id
    })
}

// ---- light markdown ----

#[derive(Clone, Debug, PartialEq)]
pub enum Part {
    Text(String),
    Bold(String),
    /// Label and address.
    Link(String, String),
}

#[derive(Clone, Debug, PartialEq)]
pub enum Block {
    /// Size 1 to 3.
    Head(u8, Vec<Part>),
    /// Depth and the line; a box with its state and line number if it can be ticked.
    Item(usize, Option<(usize, bool)>, Vec<Part>),
    Line(Vec<Part>),
    Image(String),
    Rule,
    Gap,
}

fn address(s: &str) -> bool {
    (s.starts_with("https://") || s.starts_with("http://")) && !s.chars().any(|c| c.is_whitespace() || c.is_control() || c == '"')
}

pub fn parts(mut s: &str) -> Vec<Part> {
    let mut out: Vec<Part> = vec![];
    let mut plain = String::new();
    while let Some(c) = s.chars().next() {
        let (found, len) = if let Some((inner, _)) = s.strip_prefix("**").and_then(|r| r.split_once("**")).filter(|r| !r.0.is_empty()) {
            (Some(Part::Bold(inner.into())), inner.len() + 4)
        } else if let Some((label, rest)) = s.strip_prefix('[').and_then(|r| r.split_once("](")) {
            match rest.split_once(')').filter(|(a, _)| address(a) && !label.contains(['[', ']'])) {
                Some((a, _)) => (Some(Part::Link(label.into(), a.into())), label.len() + a.len() + 4),
                None => (None, 1),
            }
        } else if s.starts_with("https://") || s.starts_with("http://") {
            let a = s.split(char::is_whitespace).next().unwrap_or("").trim_end_matches(['.', ',', ')', ';']);
            if a.len() > 10 && address(a) { (Some(Part::Link(a.into(), a.into())), a.len()) } else { (None, 1) }
        } else {
            (None, c.len_utf8())
        };
        match found {
            Some(p) => {
                if !plain.is_empty() {
                    out.push(Part::Text(std::mem::take(&mut plain)));
                }
                out.push(p);
            }
            None => plain.push_str(&s[..len]),
        }
        s = &s[len..];
    }
    if !plain.is_empty() {
        out.push(Part::Text(plain));
    }
    out
}

pub fn blocks(text: &str) -> Vec<Block> {
    let mut out = vec![];
    for (n, line) in text.lines().enumerate() {
        let bare = line.trim_start();
        let depth = (line.len() - bare.len()) / 2;
        let bare = bare.trim_end();
        let hashes = bare.chars().take_while(|c| *c == '#').count();
        out.push(if bare.is_empty() {
            Block::Gap
        } else if (1..=6).contains(&hashes) && bare[hashes..].starts_with(' ') {
            Block::Head(hashes.min(3) as u8, parts(bare[hashes..].trim()))
        } else if bare.len() >= 3 && (bare.chars().all(|c| c == '-') || bare.chars().all(|c| c == '*')) {
            Block::Rule
        } else if let Some(p) = bare.strip_prefix("![").and_then(|r| r.split_once("](")).and_then(|r| r.1.strip_suffix(')')) {
            Block::Image(p.into())
        } else if let Some(r) = bare.strip_prefix("- ").or(bare.strip_prefix("* ")).or(bare.strip_prefix("+ ")) {
            let done = [("[ ]", false), ("[x]", true), ("[X]", true)].iter().find_map(|(m, on)| Some((r.strip_prefix(m)?, *on)));
            match done {
                Some((r, on)) => Block::Item(depth, Some((n, on)), parts(r.trim())),
                None => Block::Item(depth, None, parts(r.trim())),
            }
        } else {
            Block::Line(parts(bare))
        });
    }
    out
}

/// The text with the box in line `n` turned over.
pub fn tick(text: &str, n: usize) -> String {
    let mut lines: Vec<String> = text.split('\n').map(String::from).collect();
    if let Some(l) = lines.get_mut(n) {
        if l.contains("[ ]") {
            *l = l.replacen("[ ]", "[x]", 1);
        } else {
            *l = l.replacen("[x]", "[ ]", 1).replacen("[X]", "[ ]", 1);
        }
    }
    lines.join("\n")
}

fn job(parts: &[Part], size: f32, ink: Color32) -> LayoutJob {
    let mut j = LayoutJob::default();
    for p in parts {
        let (s, c) = match p {
            Part::Text(s) => (s, ink),
            Part::Bold(s) => (s, MOLTEN),
            Part::Link(s, _) => (s, VERDIGRIS),
        };
        j.append(s, 0.0, TextFormat::simple(body(size), c));
    }
    j
}

/// One line of text; links in it can be pressed.
fn words(ui: &mut Ui, parts: &[Part], size: f32, ink: Color32) {
    if !parts.iter().any(|p| matches!(p, Part::Link(..))) {
        ui.add(Label::new(job(parts, size, ink)).wrap());
        return;
    }
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = vec2(0.0, 2.0);
        ui.spacing_mut().interact_size.y = 0.0;
        for p in parts {
            match p {
                Part::Link(label, to) => {
                    let r = ui.add(Label::new(RichText::new(label).font(body(size)).color(VERDIGRIS).underline()).wrap().sense(Sense::click()));
                    name(ui, &r, label);
                    if hand(r).on_hover_text(to).clicked() {
                        crate::window::open(to);
                    }
                }
                p => {
                    ui.add(Label::new(job(std::slice::from_ref(p), size, ink)).wrap());
                }
            }
        }
    });
}

/// Draws a note's text. Gives the line of a box that was pressed.
pub fn markdown(ui: &mut Ui, text: &str, size: f32) -> Option<usize> {
    need_letters(ui.ctx(), text);
    let mut hit = None;
    ui.spacing_mut().item_spacing.y = 4.0;
    ui.spacing_mut().interact_size.y = 18.0;
    for b in blocks(text) {
        match b {
            Block::Head(n, p) => {
                let mut j = job(&p, size, INK);
                j.sections.iter_mut().for_each(|s| s.format.font_id = display(size + [8.0, 5.0, 2.5][n as usize - 1]));
                ui.add(Label::new(j).wrap());
            }
            Block::Item(depth, tickable, p) => {
                let left = 10.0 + 16.0 * depth.min(6) as f32;
                match tickable {
                    Some((n, on)) => {
                        ui.horizontal(|ui| {
                            ui.add_space(16.0 * depth.min(6) as f32);
                            let mut now = on;
                            let label: String = p.iter().map(|p| match p { Part::Text(s) | Part::Bold(s) | Part::Link(s, _) => s.as_str() }).collect();
                            if check_job(ui, &mut now, &label, job(&p, size, if on { INK2 } else { INK })).changed() {
                                hit = Some(n);
                            }
                        });
                    }
                    None => {
                        ui.horizontal_top(|ui| {
                            ui.spacing_mut().item_spacing.x = 0.0;
                            ui.add_space(left);
                            let at = pos2(ui.cursor().left() - 5.0, ui.cursor().top() + size * 0.62);
                            ui.painter().circle_filled(at, 2.0, AMBER);
                            ui.add_space(5.0);
                            ui.vertical(|ui| words(ui, &p, size, INK));
                        });
                    }
                }
            }
            Block::Line(p) => words(ui, &p, size, INK),
            Block::Image(path) => picture(ui, &path),
            Block::Rule => {
                let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 7.0), Sense::hover());
                ui.painter().hline(r.x_range(), r.center().y, Stroke::new(1.0_f32, AXIS));
            }
            Block::Gap => ui.add_space(size * 0.35),
        }
    }
    hit
}

/// A picture from the disk as wide as there is room.
pub fn picture(ui: &mut Ui, path: &str) {
    let key = format!("file:{path}");
    let wide = ui.available_width();
    let size = images::size(ui.ctx(), &key);
    let high = size.map_or(60.0, |s| s.y * (wide / s.x).min(2.0)).round();
    let (r, _) = ui.allocate_exact_size(vec2(wide, high), Sense::hover());
    if !images::paint(ui, &key, r) && size.is_none() {
        ui.painter().rect_stroke(r, 0.0, Stroke::new(1.0_f32, LINE), StrokeKind::Inside);
        ui.painter().text(r.center(), Align2::CENTER_CENTER, path.rsplit(['\\', '/']).next().unwrap_or(path), body(SMALL), INK2);
    }
}

// ---- over the game ----

/// The fixed name of a note's panel. Names live as long as the program; there are only as many as notes.
fn panel_id(id: u64) -> &'static str {
    static NAMES: Mutex<Option<HashMap<u64, &'static str>>> = Mutex::new(None);
    let mut all = NAMES.lock().unwrap_or_else(|e| e.into_inner());
    all.get_or_insert_default().entry(id).or_insert_with(|| Box::leak(format!("not-{id}").into_boxed_str()))
}

/// One note over the game.
pub struct Pin {
    id: u64,
    note: Note,
}

impl Pin {
    pub fn of(note: Note) -> Pin {
        Pin { id: note.id, note }
    }
}

/// Room for the text of a pinned note; longer ones are scrolled.
const TALL: f32 = 560.0;

impl hud::Panel for Pin {
    fn id(&self) -> &'static str {
        panel_id(self.id)
    }
    fn title(&self) -> String {
        self.note.title()
    }
    fn first(&self) -> hud::Place {
        hud::Place { on: false, x: 0.985, y: 0.12 + (self.id % 5) as f32 * 0.09, ..Default::default() }
    }
    fn width(&self, small: bool) -> f32 {
        match (self.note.resim.is_some(), small) {
            (true, true) => 240.0,
            (true, false) => 440.0,
            (_, true) => 220.0,
            _ => 310.0,
        }
    }
    fn key(&mut self, w: &World) -> Option<u64> {
        self.note = get(self.id)?;
        let shown = self.note.yer.is_empty() || self.note.shows_in(w.app.log().zone.as_ref());
        shown.then(|| hud::hash((&self.note.ad, &self.note.metin, &self.note.resim)))
    }
    fn draw(&mut self, ui: &mut Ui, _: &World, small: bool) {
        need_letters(ui.ctx(), &self.note.ad);
        if let Some(p) = &self.note.resim {
            return picture(ui, p);
        }
        let mut hit = None;
        ScrollArea::vertical().max_height(TALL).min_scrolled_height(TALL).show(ui, |ui| {
            hit = markdown(ui, &self.note.metin, if small { 12.0 } else { 14.0 });
        });
        if let Some(n) = hit {
            let id = self.id;
            change(|all| all.iter_mut().filter(|x| x.id == id).for_each(|x| x.metin = tick(&x.metin, n)));
        }
    }
}

/// A panel for every note there is.
pub fn panels() -> Vec<Box<dyn hud::Panel>> {
    all().into_iter().map(|n| Box::new(Pin::of(n)) as Box<dyn hud::Panel>).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn markdown_is_read() {
        let b = blocks("# Plan\n\n- al **5 ex** altına\n  - [x] kemer\n- [ ] yüzük\n---\nbak https://poe2db.tw/us, sonra [wiki](https://www.poe2wiki.net/)\n![x](C:\\a b.png)\n#etiket 2 * 3");
        let t = |s: &str| Part::Text(s.into());
        assert_eq!(b[0], Block::Head(1, vec![t("Plan")]));
        assert_eq!(b[1], Block::Gap);
        assert_eq!(b[2], Block::Item(0, None, vec![t("al "), Part::Bold("5 ex".into()), t(" altına")]));
        assert_eq!(b[3], Block::Item(1, Some((3, true)), vec![t("kemer")]));
        assert_eq!(b[4], Block::Item(0, Some((4, false)), vec![t("yüzük")]));
        assert_eq!(b[5], Block::Rule);
        let link = |a: &str, b: &str| Part::Link(a.into(), b.into());
        assert_eq!(b[6], Block::Line(vec![t("bak "), link("https://poe2db.tw/us", "https://poe2db.tw/us"), t(", sonra "), link("wiki", "https://www.poe2wiki.net/")]));
        assert_eq!(b[7], Block::Image("C:\\a b.png".into()));
        assert_eq!(b[8], Block::Line(vec![t("#etiket 2 * 3")]));
    }

    #[test]
    fn odd_text_stays_text() {
        for s in ["**", "****", "[a](file:///c)", "[a]", "[şu](", "ü**ö", "https://"] {
            assert_eq!(parts(s), [Part::Text(s.into())], "{s}");
        }
        assert!(blocks("").is_empty());
    }

    #[test]
    fn boxes_are_ticked() {
        let s = "a\n- [ ] b\n- [x] c";
        assert_eq!(tick(s, 1), "a\n- [x] b\n- [x] c");
        assert_eq!(tick(s, 2), "a\n- [ ] b\n- [ ] c");
        assert_eq!((tick(s, 0), tick(s, 9)), (s.into(), s.into()));
    }

    #[test]
    fn the_old_note_is_kept() {
        let d = std::env::temp_dir().join(format!("stash-fiyat-notlar-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        std::fs::write(d.join("sayfa.json"), r#"{"not":"eski\nnotum","odul":["G1_2"]}"#).unwrap();
        let mut s = Store::read(&d);
        assert!(s.all.len() == 1 && s.all[0].metin == "eski\nnotum");
        s.change(|a| a[0].metin.push_str(" ek"));
        assert_eq!(Store::read(&d).all, s.all);
        // Deleting every note must not bring the old one back.
        s.change(|a| a.clear());
        assert!(Store::read(&d).all.is_empty());
        assert!(std::fs::read_to_string(d.join("sayfa.json")).unwrap().contains("eski"));
        // A damaged file is put aside.
        std::fs::write(d.join("notlar.json"), "{bozuk").unwrap();
        assert!(Store::read(&d).all.is_empty());
        assert!(std::fs::read_dir(&d).unwrap().flatten().any(|f| f.file_name().to_string_lossy().starts_with("notlar-bozuk")));
        std::fs::remove_dir_all(d).unwrap();
    }

    #[test]
    fn notes_follow_the_zone() {
        let z = |code: &str, name: &str, kind: &str, level| Zone { code: code.into(), name: name.into(), kind: kind.into(), level, since: 0 };
        let n = |p: &str| Note { yer: vec![p.into()], ..Default::default() };
        let (camp, map, home) = (z("G3_1", "Sandswept Marsh", "c", 33), z("MapHive", "Hive", "m", 80), z("HideoutX", "Felled Hideout", "h", 65));
        assert!(n("perde 3").shows_in(Some(&camp)) && n("act 3").shows_in(Some(&camp)) && !n("perde 1").shows_in(Some(&camp)));
        assert!(n("harita").shows_in(Some(&map)) && n("hive").shows_in(Some(&map)) && !n("harita").shows_in(Some(&home)) && n("hideout").shows_in(Some(&home)));
        assert!(!n("harita").shows_in(None) && Note::default().shows_in(None));
    }
}
