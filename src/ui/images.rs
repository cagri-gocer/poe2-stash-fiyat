//! Eşya simgeleri ve notlardaki resimler: arka planda indirilir, diske saklanır,
//! çizileceği boya küçültülür.

use egui::*;
use image::imageops::{resize, FilterType};
use image::RgbaImage;
use std::collections::{HashMap, HashSet};
use std::io::Read;
use std::path::PathBuf;
use std::sync::mpsc::{channel, Sender};
use std::sync::{Arc, Mutex};

enum Slot {
    Waiting,
    Failed,
    Ready(Arc<RgbaImage>),
}

#[derive(Default)]
struct Inner {
    slots: HashMap<String, Slot>,
    /// Pictures at the size they are drawn, with the frame that last used them.
    sized: HashMap<(String, u32, u32), (TextureHandle, u64)>,
    /// Sizes being made off the drawing thread.
    making: HashSet<(String, u32, u32)>,
}

enum Job {
    Load(String),
    Shrink(Arc<RgbaImage>, (String, u32, u32)),
}

pub struct Images {
    inner: Arc<Mutex<Inner>>,
    ask: Mutex<Sender<Job>>,
}

/// Pictures with more pixels than this are resized off the drawing thread.
const HEAVY: u32 = 300_000;

/// Larger pictures than this are not opened.
const MAX_BYTES: u64 = 40 << 20;

impl Images {
    /// `cache` keeps downloaded pictures; `online` allows downloading more.
    pub fn install(ctx: &Context, cache: PathBuf, online: bool) {
        let (ask, jobs) = channel::<Job>();
        let jobs = Arc::new(Mutex::new(jobs));
        let inner = Arc::new(Mutex::new(Inner::default()));
        for _ in 0..4 {
            let (jobs, inner, cache, ctx) = (jobs.clone(), inner.clone(), cache.clone(), ctx.clone());
            std::thread::spawn(move || loop {
                let job = jobs.lock().unwrap_or_else(|e| e.into_inner()).recv();
                match job {
                    Err(_) => return,
                    Ok(Job::Load(key)) => {
                        let slot = load(&key, &cache, online).map_or(Slot::Failed, |i| Slot::Ready(Arc::new(i)));
                        inner.lock().unwrap_or_else(|e| e.into_inner()).slots.insert(key, slot);
                    }
                    Ok(Job::Shrink(img, id)) => {
                        let t = fitted(&ctx, &img, &id);
                        let mut all = inner.lock().unwrap_or_else(|e| e.into_inner());
                        // Forgotten meanwhile: the file may have changed.
                        if all.making.remove(&id) {
                            all.sized.insert(id, (t, ctx.cumulative_pass_nr()));
                        }
                    }
                }
                ctx.request_repaint();
            });
        }
        let me = Arc::new(Images { inner, ask: Mutex::new(ask) });
        ctx.data_mut(|d| d.insert_temp(Id::new("resimler"), me));
    }

    fn picture(&self, key: &str) -> Option<Arc<RgbaImage>> {
        let mut all = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        match all.slots.get(key) {
            Some(Slot::Ready(i)) => Some(i.clone()),
            Some(_) => None,
            None => {
                all.slots.insert(key.into(), Slot::Waiting);
                let _ = self.ask.lock().unwrap_or_else(|e| e.into_inner()).send(Job::Load(key.into()));
                None
            }
        }
    }

    fn texture(&self, ctx: &Context, key: &str, w: u32, h: u32) -> Option<TextureHandle> {
        let frame = ctx.cumulative_pass_nr();
        let id = (key.to_string(), w, h);
        if let Some(t) = self.inner.lock().unwrap_or_else(|e| e.into_inner()).sized.get_mut(&id) {
            t.1 = frame;
            return Some(t.0.clone());
        }
        let img = self.picture(key)?;
        if img.width() * img.height() + w * h > HEAVY {
            let mut all = self.inner.lock().unwrap_or_else(|e| e.into_inner());
            if all.making.insert(id.clone()) {
                let _ = self.ask.lock().unwrap_or_else(|e| e.into_inner()).send(Job::Shrink(img, id));
            }
            // Until then another size of it will do.
            return all.sized.iter_mut().find(|(i, _)| i.0 == key).map(|(_, t)| {
                t.1 = frame;
                t.0.clone()
            });
        }
        let t = fitted(ctx, &img, &id);
        let mut all = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        if all.sized.len() > 800 {
            all.sized.retain(|_, t| t.1 + 1 >= frame);
        }
        all.sized.insert(id, (t.clone(), frame));
        Some(t)
    }
}

/// The picture at exactly the size it is drawn.
fn fitted(ctx: &Context, img: &RgbaImage, id: &(String, u32, u32)) -> TextureHandle {
    let (w, h) = (id.1, id.2);
    let small = resize(img, w, h, if w < img.width() { FilterType::Triangle } else { FilterType::CatmullRom });
    ctx.load_texture(&id.0, ColorImage::from_rgba_unmultiplied([w as usize, h as usize], small.as_raw()), TextureOptions::LINEAR)
}

/// Reads the user's own pictures anew when they are drawn next.
pub fn forget_files(ctx: &Context) {
    let Some(me) = installed(ctx) else { return };
    let mut all = me.inner.lock().unwrap_or_else(|e| e.into_inner());
    all.slots.retain(|k, _| !k.starts_with("file:"));
    all.sized.retain(|k, _| !k.0.starts_with("file:"));
    all.making.retain(|k| !k.0.starts_with("file:"));
}

fn load(key: &str, cache: &std::path::Path, online: bool) -> Option<RgbaImage> {
    if let Some(path) = key.strip_prefix("file:") {
        if std::fs::metadata(path).ok()?.len() > MAX_BYTES {
            return None;
        }
        return super::wic::open(path);
    }
    if !key.starts_with("https://") {
        return None;
    }
    // FNV-1a: the same address always gets the same file.
    let name = key.bytes().fold(0xcbf29ce484222325u64, |h, b| (h ^ b as u64).wrapping_mul(0x100000001b3));
    let file = cache.join(format!("{name:016x}"));
    if !file.is_file() {
        if !online {
            return None;
        }
        let r = crate::net::builder().build().get(key).timeout(std::time::Duration::from_secs(20)).call().ok()?;
        let mut b = vec![];
        r.into_reader().take(4 << 20).read_to_end(&mut b).ok()?;
        image::guess_format(&b).ok()?;
        std::fs::create_dir_all(cache).ok()?;
        std::fs::write(&file, &b).ok()?;
    }
    super::wic::open(&file.to_string_lossy())
}

fn installed(ctx: &Context) -> Option<Arc<Images>> {
    ctx.data(|d| d.get_temp::<Arc<Images>>(Id::new("resimler")))
}

/// Width and height of a picture once it is there.
pub fn size(ctx: &Context, key: &str) -> Option<Vec2> {
    installed(ctx)?.picture(key).map(|i| vec2(i.width() as f32, i.height() as f32))
}

/// Draws a picture as large as fits into `r`, keeping its shape. `false` while it is not there.
/// `key` is an address, or `file:` and a path.
pub fn paint(ui: &Ui, key: &str, r: Rect) -> bool {
    let ctx = ui.ctx();
    if key.is_empty() || !ui.is_rect_visible(r) {
        return false;
    }
    let Some(s) = size(ctx, key) else { return false };
    let k = ctx.pixels_per_point();
    let fit = (r.width() / s.x).min(r.height() / s.y);
    let px = (s * fit * k).round().max(Vec2::splat(1.0)).min(Vec2::splat(4096.0));
    let Some(t) = installed(ctx).and_then(|i| i.texture(ctx, key, px.x as u32, px.y as u32)) else { return false };
    let min = ((r.center() - px / k / 2.0).to_vec2() * k).round() / k;
    let uv = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
    let tint = if ui.is_enabled() { Color32::WHITE } else { Color32::from_white_alpha(120) };
    ui.painter().image(t.id(), Rect::from_min_size(min.to_pos2(), px / k), uv, tint);
    true
}

/// A picture in the flow of the page, `size` points large.
pub fn icon(ui: &mut Ui, key: &str, size: f32) -> Response {
    let (r, resp) = ui.allocate_exact_size(Vec2::splat(size), Sense::hover());
    paint(ui, key, r);
    resp
}
