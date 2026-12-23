//! Pencereyi açmadan deneme: bir dosyadaki adımları yapar, istenince ekran görüntüsü kaydeder.
//! Yalnızca geliştirme sürümünde bulunur.
//!
//! `poe2-hermes dene <adımlar.txt>`; her satır bir adım:
//!   sahne <json>          kayıtlı veriyi yükle (site ve oyun olmadan dolu ekranlar)
//!   canli                 siteye bağlanan iş parçacıklarını başlat
//!   boyut <en> <boy> [ölçek]
//!   git <sayfa>           agac stash fiyat ara piyasa ticaret harita kayit filtre regex modlar rehber notlar ayarlar
//!   dil tr | en
//!   bekle <saniye>
//!   bas <yazı>            yazısı bununla başlayan ilk şeye tıkla
//!   uzerine <yazı>        fareyi üzerine götür
//!   tikla <x> <y>
//!   yaz <metin> | tus <ad> | teker <miktar> | yapistir <dosya>
//!   resim <png>
//!   panel <ad>[:kucuk] <png> [adım > adım ...]   oyun üstü paneli kullan, sonunda resmini al
//!       adım: basılacak yazının başı | yaz:<metin> | tus:<Enter|Escape|Backspace> | teker:<yazı>:<çentik>
//!       hepsi aynı açık panelde sırayla yapılır; "canli" denmedikçe aramalar siteye gitmez, yükleniyor kalır
//!   liste                 basılabilecek her şeyi yaz
//!   gez                   bu sayfadaki her şeye sırayla bas, hataları yaz

use super::kit;
use super::raster::{Canvas, Raster};
use super::{Ui, View};
use crate::app::App;
use anyhow::{bail, Context, Result};
use egui::*;
use crate::app::unix_now;
use std::sync::Arc;

struct Trial {
    ui: Ui,
    raster: Raster,
    canvas: Canvas,
    size: (usize, usize),
    scale: f32,
    time: f64,
    events: Vec<Event>,
    copied: Option<String>,
    slowest: (f32, f32),
}

type Names = Vec<(String, Rect, bool)>;

impl Trial {
    /// Pixels per point: a larger writing leaves less room, as in the real window.
    fn points(&self) -> f32 {
        self.scale * self.ui.d.prefs.olcek.clamp(0.75, 2.0)
    }

    /// Draws one frame `dt` seconds after the last.
    fn frame(&mut self, dt: f64) {
        self.time += dt;
        let size = vec2(self.size.0 as f32, self.size.1 as f32) / self.points();
        let mut raw = RawInput { screen_rect: Some(Rect::from_min_size(Pos2::ZERO, size)), time: Some(self.time), focused: true, events: std::mem::take(&mut self.events), ..Default::default() };
        raw.viewports.entry(ViewportId::ROOT).or_default().native_pixels_per_point = Some(self.scale);
        let t = std::time::Instant::now();
        self.ui.refresh();
        let out = self.ui.frame(raw);
        for c in &out.platform_output.commands {
            if let OutputCommand::CopyText(t) = c {
                self.copied = Some(t.clone());
            }
        }
        self.raster.update(&out.textures_delta);
        let prims = self.ui.ctx.tessellate(out.shapes, out.pixels_per_point);
        let built = t.elapsed().as_secs_f32() * 1000.0;
        self.raster.paint(&prims, out.pixels_per_point, self.size, kit::VOID, &mut self.canvas);
        let all = t.elapsed().as_secs_f32() * 1000.0;
        self.slowest = (self.slowest.0.max(built), self.slowest.1.max(all));
        self.raster.free(&out.textures_delta);
    }

    fn settle(&mut self) {
        (0..12).for_each(|_| self.frame(0.05));
    }

    fn names(&self) -> Names {
        self.ui.ctx.data(|d| d.get_temp::<Names>(Id::new("adlar"))).unwrap_or_default()
    }

    fn click(&mut self, at: Pos2) {
        self.events.push(Event::PointerMoved(at));
        self.frame(0.02);
        for pressed in [true, false] {
            self.events.push(Event::PointerButton { pos: at, button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE });
            self.frame(0.02);
        }
        self.frame(0.05);
    }

    /// The place of a named thing; scrolls down the page until it is there.
    fn find(&mut self, label: &str) -> Result<Pos2> {
        let screen = Rect::from_min_size(Pos2::ZERO, vec2(self.size.0 as f32, self.size.1 as f32) / self.points());
        for turn in 0..60 {
            let hit = self.names().into_iter().find(|n| n.0.starts_with(label) && n.1.is_positive() && screen.contains(n.1.center()));
            if let Some(n) = hit {
                return Ok(n.1.center());
            }
            let to = if turn == 0 { 100_000.0 } else { -500.0 };
            self.wheel(to);
        }
        bail!("\"{label}\" bulunamadı")
    }

    fn wheel(&mut self, y: f32) {
        let mid = pos2(self.size.0 as f32 * 0.6, self.size.1 as f32 * 0.6) / self.points();
        self.events.push(Event::PointerMoved(mid));
        self.events.push(Event::MouseWheel { unit: MouseWheelUnit::Point, delta: vec2(0.0, y), modifiers: Modifiers::NONE });
        (0..12).for_each(|_| self.frame(0.05));
    }

    fn save(&self, path: &str) -> Result<()> {
        let rgb: Vec<u8> = self.canvas.px.iter().flat_map(|p| [(p >> 16) as u8, (p >> 8) as u8, *p as u8]).collect();
        image::save_buffer(path, &rgb, self.canvas.w as u32, self.canvas.h as u32, image::ColorType::Rgb8)?;
        Ok(())
    }

    /// Presses everything on the page, coming back to it whenever a press led away.
    fn crawl(&mut self, page: View) {
        let mut done: Vec<String> = vec![];
        let mut pressed = 0;
        for turn in 0..400 {
            if self.ui.view != page {
                self.ui.go(page);
                self.settle();
            }
            self.ui.find.open = false;
            let low = |n: &(String, Rect, bool)| (n.0.clone(), n.1, n.2);
            let next = self.names().iter().map(low).find(|n| {
                let key = format!("{}@{}", n.0, n.1.left() as i32);
                n.2 && n.1.is_positive() && !done.contains(&key) && !n.0.starts_with("menü") && n.0 != "PoE 2 Hermes" && n.0 != "Ara ya da hesapla"
            });
            let Some((label, r, _)) = next else {
                if turn == 0 || self.names().is_empty() {
                    break;
                }
                let before = self.names().iter().map(|n| n.1.top() as i32).max();
                self.wheel(-600.0);
                if self.names().iter().map(|n| n.1.top() as i32).max() == before {
                    break;
                }
                continue;
            };
            done.push(format!("{label}@{}", r.left() as i32));
            self.ui.error = None;
            self.click(r.center());
            self.frame(0.05);
            pressed += 1;
            if let Some(e) = &self.ui.error {
                println!("  {label:?}: {e}");
            }
            // Close a list that opened and leave a field that was entered.
            self.events.push(key(Key::Escape, Modifiers::NONE));
            self.frame(0.05);
        }
        println!("{}: {pressed} şeye basıldı", page.id());
    }

    fn step(&mut self, line: &str) -> Result<()> {
        let (word, rest) = line.split_once(' ').unwrap_or((line, ""));
        let rest = rest.trim();
        match word {
            "sahne" => {
                let v = serde_json::from_slice(&std::fs::read(rest).with_context(|| rest.to_string())?)?;
                self.ui.app.scene(&v);
                {
                    let mut s = self.ui.app.lock();
                    s.leagues = serde_json::from_value(v["ligler"].clone()).unwrap_or_default();
                    s.left = v["kalan"].as_u64().map(|n| crate::app::Left { items: n as usize, until: unix_now() + n * 105 });
                    // So many of the items looked at are news.
                    let new = v["taze"].as_u64().unwrap_or(0) as usize;
                    s.recent.iter_mut().rev().take(new).for_each(|r| r.short.at = unix_now());
                }
                if let Some(c) = &mut self.ui.app.lock().check {
                    // How old the answer is.
                    let v = &v["bakis"];
                    c.loading = v["yukleniyor"].as_bool().unwrap_or(false);
                    c.seen = c.seen.saturating_sub(v["yas"].as_u64().unwrap_or(0));
                }
                self.settle();
                self.ui.go(View::Tree);
                self.settle();
            }
            "canli" => {
                let app = self.ui.app.clone();
                std::thread::spawn(move || app.worker());
                self.ui.app.list_tabs();
            }
            // The recorder: without a game it waits, and shows the clips in its folder.
            "kayit" => {
                let app = self.ui.app.clone();
                std::thread::spawn(move || crate::replay::run(&app));
                std::thread::sleep(std::time::Duration::from_millis(300));
            }
            "gunluk" => {
                let app = self.ui.app.clone();
                std::thread::spawn(move || app.watch_log());
            }
            "boyut" => {
                let n: Vec<f32> = rest.split_whitespace().filter_map(|x| x.parse().ok()).collect();
                self.size = (n[0] as usize, n[1] as usize);
                self.scale = n.get(2).copied().unwrap_or(1.0);
                self.settle();
            }
            "dil" => crate::lang::choose(if rest == "en" { crate::lang::Lang::En } else { crate::lang::Lang::Tr }),
            "git" => {
                let v = View::ALL.into_iter().find(|v| v.id() == rest).with_context(|| format!("sayfa yok: {rest}"))?;
                self.ui.go(v);
                self.settle();
            }
            "bekle" => {
                let end = std::time::Instant::now() + std::time::Duration::from_secs_f32(rest.parse()?);
                while std::time::Instant::now() < end {
                    std::thread::sleep(std::time::Duration::from_millis(100));
                    self.frame(0.1);
                }
            }
            "bas" => {
                let at = self.find(rest)?;
                self.click(at);
                self.settle();
            }
            "uzerine" => {
                let at = self.find(rest)?;
                self.events.push(Event::PointerMoved(at));
                self.settle();
            }
            "tikla" => {
                let n: Vec<f32> = rest.split_whitespace().filter_map(|x| x.parse().ok()).collect();
                self.click(pos2(n[0], n[1]));
                self.settle();
            }
            "yaz" => {
                self.events.push(Event::Text(rest.into()));
                self.settle();
            }
            "yapistir" => {
                self.events.push(Event::Paste(std::fs::read_to_string(rest)?));
                self.settle();
            }
            "tus" => {
                let (ctrl, name) = rest.strip_prefix("Ctrl+").map_or((false, rest), |r| (true, r));
                let k = Key::from_name(name).with_context(|| format!("tuş yok: {rest}"))?;
                self.events.push(key(k, if ctrl { Modifiers::COMMAND } else { Modifiers::NONE }));
                self.settle();
            }
            "teker" => self.wheel(rest.parse()?),
            "resim" => {
                self.settle();
                self.save(rest)?;
            }
            "panel" => {
                let mut w = rest.splitn(3, ' ');
                let (id, file) = (w.next().unwrap_or(""), w.next().unwrap_or("panel.png"));
                let c = super::hud::picture(&self.ui.app, id, w.next())?;
                // Over a middle grey, so what is see-through shows.
                let rgb: Vec<u8> = c.px.iter().flat_map(|p| [16, 8, 0].map(|s| ((p >> s & 0xff) + (255 - (p >> 24)) * 90 / 255) as u8)).collect();
                image::save_buffer(file, &rgb, c.w as u32, c.h as u32, image::ColorType::Rgb8)?;
            }
            // cark <tür> <png> [dilim]
            "cark" => {
                let w: Vec<&str> = rest.split(' ').collect();
                let c = super::wheel::picture(&self.ui.app, w[0], w.get(2).and_then(|n| n.parse().ok())).with_context(|| format!("çark yok: {}", w[0]))?;
                let rgb: Vec<u8> = c.px.iter().flat_map(|p| [16, 8, 0].map(|s| ((p >> s & 0xff) + (255 - (p >> 24)) * 90 / 255) as u8)).collect();
                image::save_buffer(w.get(1).context("png?")?, &rgb, c.w as u32, c.h as u32, image::ColorType::Rgb8)?;
            }
            "liste" => self.names().iter().for_each(|n| println!("  {:?} {:?}{}", n.0, n.1, if n.2 { "" } else { " (kapalı)" })),
            "gez" => self.crawl(self.ui.view),
            _ => bail!("bilinmeyen adım: {line}"),
        }
        Ok(())
    }
}

fn key(key: Key, modifiers: Modifiers) -> Event {
    Event::Key { key, physical_key: None, pressed: true, repeat: false, modifiers }
}

pub fn run(app: Arc<App>, script: &str) -> Result<()> {
    let mut t = Trial {
        ui: Ui::new(app),
        raster: Raster::default(),
        canvas: Canvas::default(),
        size: (1100, 1209),
        scale: 1.0,
        time: 0.0,
        events: vec![],
        copied: None,
        slowest: (0.0, 0.0),
    };
    t.settle();
    let steps = std::fs::read_to_string(script).with_context(|| script.to_string())?;
    let mut bad = 0;
    for line in steps.lines().map(str::trim).filter(|l| !l.is_empty() && !l.starts_with('#')) {
        t.ui.error = None;
        t.slowest = (0.0, 0.0);
        if let Err(e) = t.step(line) {
            println!("HATA {line}: {e:#}");
            bad += 1;
        }
        let after = [t.ui.error.clone().map(|e| format!("uyarı: {e}")), t.copied.take().map(|c| format!("panoya: {c}"))];
        println!("{line} [{:.0}/{:.0} ms] {}", t.slowest.0, t.slowest.1, after.into_iter().flatten().collect::<Vec<_>>().join(" | "));
    }
    if bad > 0 {
        bail!("{bad} adım yapılamadı");
    }
    Ok(())
}
