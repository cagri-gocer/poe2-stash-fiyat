//! Hideout'un görüntüsü: her nesnenin ışığı ayrı katmandır, canlı veriye göre açılıp kısılır.
//! Modeller ve katmanlar Blender'dan gelir: `sanat/hideout.py`.

use super::View;
use egui::*;
use image::imageops::{resize, FilterType};
use image::RgbImage;
use std::sync::mpsc::{channel, Receiver};
use std::sync::OnceLock;

macro_rules! layers {
    ($($n:literal),*) => { [$(($n, include_bytes!(concat!("../../data/sahne/", $n, ".jpg")) as &[u8])),*] };
}
const LAYERS: [(&str, &[u8]); 13] = layers!("ay", "stash", "harita", "fiyat", "ara", "piyasa", "ticaret", "kayit", "regex", "modlar", "filtre", "rehber", "notlar");
const HEADS: [(&str, &[u8]); 12] =
    layers!("bas-stash", "bas-harita", "bas-fiyat", "bas-ara", "bas-piyasa", "bas-ticaret", "bas-kayit", "bas-regex", "bas-modlar", "bas-filtre", "bas-rehber", "bas-notlar");

/// Name, left and top of the layer, middle of the thing, its foot, its head, its radius.
type Spot = (&'static str, usize, usize, [f32; 2], f32, f32, f32);
const SPOTS: &[Spot] = include!("../../data/sahne/yerler.rs");

/// The size the layers were made in.
const FULL: (usize, usize) = (1500, 1170);
pub const ASPECT: f32 = FULL.0 as f32 / FULL.1 as f32;
pub const LAMPS: usize = SPOTS.len() - 1;

/// Where a page's thing stands in the picture.
pub struct Place {
    pub lamp: usize,
    pub at: Vec2,
    pub foot: f32,
    pub head: f32,
    pub r: f32,
}

pub fn place(v: View) -> Option<Place> {
    let i = SPOTS.iter().position(|s| s.0 == v.id())?;
    let s = &SPOTS[i];
    Some(Place { lamp: i.checked_sub(1)?, at: vec2(s.3[0], s.3[1]), foot: s.4, head: s.5, r: s.6 })
}

/// The colour of a page: the light of its thing.
pub fn accent(v: View) -> Color32 {
    let c = |r, g, b| Color32::from_rgb(r, g, b);
    match v {
        View::Maps => c(0x6f, 0xd6, 0xf2),
        View::Search => c(0xc0, 0x9a, 0xff),
        View::Market => c(0x86, 0xe0, 0x90),
        View::Trades => c(0xff, 0xa8, 0x66),
        View::Clips => c(0xa9, 0xcb, 0xff),
        View::Regex => c(0x66, 0xdf, 0xbe),
        View::Mods => c(0xff, 0x92, 0x5c),
        View::Filter => c(0xff, 0x7f, 0x86),
        _ => c(0xff, 0xd0, 0x82),
    }
}

/// The layers at the size they are shown.
struct Fitted {
    w: usize,
    h: usize,
    /// Left, top, width and the pixels.
    layers: Vec<(usize, usize, usize, Vec<u8>)>,
}

fn fit(w: usize, h: usize) -> Fitted {
    let (kx, ky) = (w as f32 / FULL.0 as f32, h as f32 / FULL.1 as f32);
    let one = |i: usize| {
        let img = image::load_from_memory(LAYERS[i].1).map(|i| i.to_rgb8()).unwrap_or_else(|_| RgbImage::new(1, 1));
        let (x0, y0) = ((SPOTS[i].1 as f32 * kx) as usize, (SPOTS[i].2 as f32 * ky) as usize);
        let (nw, nh) = ((img.width() as f32 * kx) as usize, (img.height() as f32 * ky) as usize);
        let (nw, nh) = (nw.min(w - x0.min(w)).max(1), nh.min(h - y0.min(h)).max(1));
        let small = if (nw as u32, nh as u32) == img.dimensions() { img } else { resize(&img, nw as u32, nh as u32, FilterType::Triangle) };
        let mut px = small.into_raw();
        // A lamp's faint outermost light must not end in a straight line.
        let soft = 60.0 * kx;
        let near = |v: usize, n: usize| ((v.min(n - 1 - v)) as f32 / soft).min(1.0);
        if i > 0 {
            for (n, c) in px.chunks_exact_mut(3).enumerate() {
                let k = near(n % nw, nw).min(near(n / nw, nh));
                if k < 1.0 {
                    c.iter_mut().for_each(|v| *v = (*v as f32 * k) as u8);
                }
            }
        }
        (x0, y0, nw, px)
    };
    let layers = std::thread::scope(|s| {
        let jobs: Vec<_> = (0..LAYERS.len()).map(|i| s.spawn(move || one(i))).collect();
        jobs.into_iter().filter_map(|j| j.join().ok()).collect()
    });
    Fitted { w, h, layers }
}

/// Linear light in 1/4096 to what the screen shows, over the page's own black.
fn tone() -> &'static [u8] {
    static T: OnceLock<Vec<u8>> = OnceLock::new();
    T.get_or_init(|| {
        (0..32768)
            .map(|i| {
                let v = i as f32 / 4096.0 * 1.25;
                let v = (v * (2.51 * v + 0.03)) / (v * (2.43 * v + 0.59) + 0.14);
                (v.clamp(0.0, 1.0).powf(1.0 / 2.2) * 255.0 + 0.5) as u8
            })
            .collect()
    })
}

impl Fitted {
    /// Adds the layers up; `light` is the strength of the moon and of every lamp.
    fn mix(&self, light: &[f32; LAMPS + 1]) -> ColorImage {
        let gain: Vec<[u32; 256]> = light.iter().map(|k| std::array::from_fn(|v| ((v as f32 / 255.0).powi(2) * 4.0 * k * 4096.0) as u32)).collect();
        let tone = tone();
        let floor = super::kit::VOID.to_array();
        let mut out = vec![Color32::BLACK; self.w * self.h];
        let rows = self.h.div_ceil(4);
        std::thread::scope(|s| {
            for (part, px) in out.chunks_mut(rows * self.w).enumerate() {
                let gain = &gain;
                s.spawn(move || {
                    let mut sum = vec![0u32; self.w * 3];
                    for (dy, row) in px.chunks_mut(self.w).enumerate() {
                        let y = part * rows + dy;
                        sum.fill(0);
                        for ((x0, y0, w, data), gain) in self.layers.iter().zip(gain) {
                            let Some(src) = y.checked_sub(*y0).and_then(|y| data.get(y * w * 3..(y + 1) * w * 3)) else { continue };
                            sum[x0 * 3..].iter_mut().zip(src).for_each(|(a, b)| *a += gain[*b as usize]);
                        }
                        for (p, c) in row.iter_mut().zip(sum.chunks_exact(3)) {
                            let t = |i: usize| tone[(c[i] as usize).min(32767)].max(floor[i]);
                            *p = Color32::from_rgb(t(0), t(1), t(2));
                        }
                    }
                });
            }
        });
        ColorImage::new([self.w, self.h], out)
    }
}

/// The lit hideout as a texture that follows the wanted lights.
#[derive(Default)]
pub struct Scene {
    fitted: Option<Fitted>,
    coming: Option<((usize, usize), Receiver<Fitted>)>,
    /// The size of the last frame: a picture is made only for one that stays.
    asked: (usize, usize),
    texture: Option<TextureHandle>,
    now: [f32; LAMPS + 1],
    /// When each lamp was lit the first time, so they are lit one after the other.
    born: Option<f64>,
    last: f64,
}

impl Scene {
    /// The size to make the layers in now, if any. The first frame after the zoom has changed is laid out on
    /// a screen many times too large; a picture of that size takes minutes, so it is not begun, and one on
    /// the way for another size is given up.
    fn needed(&mut self, size: (usize, usize)) -> Option<(usize, usize)> {
        let stays = std::mem::replace(&mut self.asked, size) == size;
        let have = self.fitted.as_ref().map(|f| (f.w, f.h)) == Some(size);
        let comes = self.coming.as_ref().is_some_and(|c| c.0 == size);
        (stays && !have && !comes).then_some(size)
    }

    /// Moves the lights towards `want` and draws the picture into `r`.
    pub fn paint(&mut self, ui: &Ui, p: &Painter, r: Rect, want: &[f32; LAMPS + 1]) {
        let k = ui.ctx().pixels_per_point();
        let size = ((r.width() * k) as usize, (r.height() * k) as usize);
        if size.0 < 16 || size.1 < 16 {
            return;
        }
        if let Some((_, rx)) = &self.coming {
            if let Ok(f) = rx.try_recv() {
                (self.fitted, self.texture, self.coming) = (Some(f), None, None);
            }
        }
        if self.asked != size {
            ui.ctx().request_repaint();
        }
        if let Some(size) = self.needed(size) {
            let (tx, rx) = channel();
            let ctx = ui.ctx().clone();
            std::thread::spawn(move || {
                let _ = tx.send(fit(size.0, size.1));
                ctx.request_repaint();
            });
            self.coming = Some((size, rx));
        }
        let Some(f) = &self.fitted else { return };
        let t = ui.input(|i| i.time);
        let born = *self.born.get_or_insert(t);
        let dt = (t - self.last).clamp(0.0, 0.1) as f32;
        self.last = t;
        let (mut moving, mut changed) = (false, self.texture.is_none());
        for (i, (now, want)) in self.now.iter_mut().zip(want).enumerate() {
            // From the front to the back, a moment apart.
            let wait = born + i as f64 * 0.07;
            if t < wait && !crate::window::calm() {
                moving = true;
                continue;
            }
            let by = (want - *now) * if crate::window::calm() { 1.0 } else { (dt * 9.0).min(1.0) };
            if (want - *now).abs() > 0.012 {
                *now += by;
                (moving, changed) = (true, true);
            } else if *now != *want {
                *now = *want;
                changed = true;
            }
        }
        if changed {
            let img = f.mix(&self.now);
            match &mut self.texture {
                Some(t) => t.set(img, TextureOptions::LINEAR),
                None => self.texture = Some(ui.ctx().load_texture("hideout", img, TextureOptions::LINEAR)),
            }
        }
        if moving {
            ui.ctx().request_repaint();
        }
        if let Some(t) = &self.texture {
            let min = ((r.min.to_vec2() * k).round() / k).to_pos2();
            p.image(t.id(), Rect::from_min_size(min, r.size()), Rect::from_min_max(Pos2::ZERO, pos2(1.0, 1.0)), Color32::WHITE);
        }
    }
}

// ---- close looks, for the pages ----

fn head(v: View) -> Option<&'static RgbImage> {
    static ALL: [OnceLock<Option<RgbImage>>; HEADS.len()] = [const { OnceLock::new() }; HEADS.len()];
    let i = HEADS.iter().position(|h| &h.0[4..] == v.id())?;
    ALL[i].get_or_init(|| image::load_from_memory(HEADS[i].1).ok().map(|i| i.to_rgb8())).as_ref()
}

fn cached(ctx: &Context, id: Id, size: (u32, u32), make: impl FnOnce() -> Option<ColorImage>) -> Option<TextureHandle> {
    type Kept = Option<((u32, u32), TextureHandle)>;
    if let Some((_, t)) = ctx.data(|d| d.get_temp::<Kept>(id)).flatten().filter(|t| t.0 == size) {
        return Some(t);
    }
    let t = ctx.load_texture(format!("{id:?}"), make()?, TextureOptions::LINEAR);
    ctx.data_mut(|d| d.insert_temp::<Kept>(id, Some((size, t.clone()))));
    Some(t)
}

/// The page's thing at the right end of `r`, fading into the dark towards the left.
pub fn banner(ui: &Ui, v: View, r: Rect) {
    let k = ui.ctx().pixels_per_point();
    let high = r.height();
    let wide = (high * 1160.0 / 260.0).min(r.width() * 1.6);
    let px = ((wide * k) as u32, (high * k) as u32);
    let made = cached(ui.ctx(), Id::new("sayfa basi"), (px.0 * 100 + v as u32, px.1), || {
        let small = resize(head(v)?, px.0.max(1), px.1.max(1), FilterType::Triangle);
        let floor = super::kit::VOID.to_array();
        // The floor of the room runs out into the dark instead of being cut off.
        let soft = |v: u32, n: u32, part: f32| {
            let t = ((n - v) as f32 / (n as f32 * part)).min(1.0);
            t * t * (3.0 - 2.0 * t)
        };
        let (w, h) = small.dimensions();
        let px = small.enumerate_pixels().map(|(x, y, p)| {
            let k = soft(x, w, 0.07) * soft(y, h, 0.38);
            let c = |i: usize| ((p[i] as f32 * k) as u8).max(floor[i]);
            Color32::from_rgb(c(0), c(1), c(2))
        });
        Some(ColorImage::new([small.width() as usize, small.height() as usize], px.collect()))
    });
    if let Some(t) = made {
        let at = Rect::from_min_max(pos2(r.right() - wide, r.top()), r.max);
        ui.painter().with_clip_rect(r).image(t.id(), at, Rect::from_min_max(Pos2::ZERO, pos2(1.0, 1.0)), Color32::WHITE);
    }
}

/// The page's thing as a small round picture. `false` if the page has none.
pub fn medal(ui: &Ui, p: &Painter, v: View, c: Pos2, r: f32, bright: f32) -> bool {
    let k = ui.ctx().pixels_per_point();
    let px = (r * 2.0 * k).round() as u32;
    let made = cached(ui.ctx(), Id::new(("nisan", v)), (px, px), || {
        // The thing stands at the same place in every picture.
        let cut = image::imageops::crop_imm(head(v)?, 855, 6, 248, 248).to_image();
        let small = resize(&cut, px, px, FilterType::Triangle);
        let mid = px as f32 / 2.0;
        let px4 = small.enumerate_pixels().map(|(x, y, p)| {
            let d = (x as f32 + 0.5 - mid).hypot(y as f32 + 0.5 - mid);
            let a = (mid - d + 0.5).clamp(0.0, 1.0);
            Color32::from_rgb(p[0], p[1], p[2]).gamma_multiply(a)
        });
        Some(ColorImage::new([px as usize, px as usize], px4.collect()))
    });
    let Some(t) = made else { return false };
    let min = (((c - Vec2::splat(r)).to_vec2() * k).round() / k).to_pos2();
    let tint = Color32::from_gray((bright.clamp(0.0, 1.0) * 255.0) as u8);
    p.image(t.id(), Rect::from_min_size(min, Vec2::splat(px as f32 / k)), Rect::from_min_max(Pos2::ZERO, pos2(1.0, 1.0)), tint);
    true
}

/// Starts opening the pictures early, so the first page does not wait.
pub fn warm() {
    std::thread::spawn(|| View::ALL.into_iter().for_each(|v| _ = head(v)));
}


#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_page_has_its_thing() {
        for (i, s) in SPOTS.iter().enumerate() {
            assert_eq!(s.0, LAYERS[i].0);
        }
        for v in View::ALL.into_iter().filter(|v| !matches!(v, View::Tree | View::Settings)) {
            assert!(place(v).is_some() && head(v).is_some(), "{v:?}");
        }
    }

    #[test]
    fn a_size_seen_for_one_frame_holds_nothing_up() {
        let mut s = Scene::default();
        // What egui lays out in its first frame at 150%, then the window.
        assert_eq!((s.needed((9999, 7799)), s.needed((1300, 1014)), s.needed((1300, 1014))), (None, None, Some((1300, 1014))));
        // One on the way is waited for, unless the window is another one by now.
        s.coming = Some(((1300, 1014), channel().1));
        assert_eq!((s.needed((1300, 1014)), s.needed((1100, 858)), s.needed((1100, 858))), (None, None, Some((1100, 858))));
        (s.coming, s.fitted) = (None, Some(Fitted { w: 1100, h: 858, layers: vec![] }));
        assert_eq!(s.needed((1100, 858)), None);
    }

    #[test]
    fn lamps_brighten_only_their_corner() {
        let f = fit(300, 234);
        let mut l = [0.0; LAMPS + 1];
        let dark = f.mix(&l);
        assert!(dark.pixels.iter().all(|p| *p == super::super::kit::VOID));
        let p = place(View::Stash).unwrap();
        l[p.lamp + 1] = 1.0;
        let lit = f.mix(&l);
        let at = |x: f32, y: f32| lit.pixels[(y * 234.0) as usize * 300 + (x * 300.0) as usize];
        assert!(at(p.at.x, p.at.y).r() > 60 && at(0.02, 0.05) == super::super::kit::VOID);
    }
}
