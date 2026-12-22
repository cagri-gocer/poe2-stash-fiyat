//! Arayüzün çizicisi: egui'nin üçgenlerini işlemcide piksele çevirir. Ekran kartı kullanılmaz,
//! böylece oyundan güç çalınmaz ve sürücüye bağlı bir sorun çıkmaz.

use egui::epaint::{ClippedPrimitive, Primitive, Vertex};
use egui::{Color32, ImageData, Mesh, Rect, TextureId, TexturesDelta};
use std::collections::HashMap;

struct Texture {
    w: usize,
    h: usize,
    px: Vec<Color32>,
}

impl Texture {
    fn at(&self, x: i32, y: i32) -> Color32 {
        let (x, y) = (x.clamp(0, self.w as i32 - 1) as usize, y.clamp(0, self.h as i32 - 1) as usize);
        self.px[y * self.w + x]
    }

    /// Blend of the four texels around a point given in texels.
    fn smooth(&self, u: f32, v: f32) -> Color32 {
        let (u, v) = (u - 0.5, v - 0.5);
        let (x, y) = (u.floor(), v.floor());
        let (fx, fy) = (((u - x) * 256.0) as u32, ((v - y) * 256.0) as u32);
        let (x, y) = (x as i32, y as i32);
        let four = [self.at(x, y), self.at(x + 1, y), self.at(x, y + 1), self.at(x + 1, y + 1)].map(|c| c.to_array());
        let mix = |i: usize| {
            let c = |n: usize| four[n][i] as u32;
            let (top, bottom) = (c(0) * (256 - fx) + c(1) * fx, c(2) * (256 - fx) + c(3) * fx);
            ((top * (256 - fy) + bottom * fy) >> 16) as u8
        };
        Color32::from_rgba_premultiplied(mix(0), mix(1), mix(2), mix(3))
    }
}

#[derive(Default)]
pub struct Raster {
    textures: HashMap<TextureId, Texture>,
}

/// The finished picture, one 0xAARRGGBB per pixel as Windows wants it, colours premultiplied.
#[derive(Default)]
pub struct Canvas {
    pub w: usize,
    pub h: usize,
    pub px: Vec<u32>,
}

/// A few rows of the canvas, drawn by one thread.
struct Band<'a> {
    w: usize,
    y0: i32,
    y1: i32,
    px: &'a mut [u32],
}

fn pack(c: Color32) -> u32 {
    let [r, g, b, a] = c.to_array();
    (a as u32) << 24 | (r as u32) << 16 | (g as u32) << 8 | b as u32
}

/// `src` is premultiplied, as all of egui's colours are.
fn blend(dst: u32, src: u32, alpha: u32) -> u32 {
    let k = 255 - alpha;
    let k = k + (k >> 7);
    let rb = (((dst & 0xff00ff) * k) >> 8) & 0xff00ff;
    let ag = ((dst >> 8 & 0xff00ff) * k) & 0xff00ff00;
    src + (rb | ag)
}

fn tint(a: Color32, b: Color32) -> Color32 {
    if a == Color32::WHITE {
        return b;
    }
    let (a, b) = (a.to_array(), b.to_array());
    let m = |i: usize| ((a[i] as u32 * b[i] as u32 + 127) / 255) as u8;
    Color32::from_rgba_premultiplied(m(0), m(1), m(2), m(3))
}

impl Band<'_> {
    fn span(&mut self, y: i32, x0: i32, x1: i32, c: Color32) {
        if x1 <= x0 || c.a() == 0 {
            return;
        }
        let row = (y - self.y0) as usize * self.w;
        let run = &mut self.px[row + x0 as usize..row + x1 as usize];
        let (s, a) = (pack(c), c.a() as u32);
        if a == 255 {
            run.fill(s);
        } else {
            run.iter_mut().for_each(|p| *p = blend(*p, s, a));
        }
    }

    fn put(&mut self, x: i32, y: i32, c: Color32) {
        let p = &mut self.px[(y - self.y0) as usize * self.w + x as usize];
        *p = blend(*p, pack(c), c.a() as u32);
    }

    fn mesh(&mut self, m: &Mesh, tex: &Texture, clip: Rect, k: f32) {
        let clip = [
            (clip.min.x * k).round().max(0.0) as i32,
            (clip.min.y * k).round().max(self.y0 as f32) as i32,
            (clip.max.x * k).round().clamp(0.0, self.w as f32) as i32,
            (clip.max.y * k).round().clamp(0.0, self.y1 as f32) as i32,
        ];
        if clip[0] >= clip[2] || clip[1] >= clip[3] {
            return;
        }
        let at = |i: u32| {
            let v = m.vertices[i as usize];
            Vertex { pos: (v.pos.to_vec2() * k).to_pos2(), ..v }
        };
        let mut i = 0;
        while i + 2 < m.indices.len() {
            let (a, b, c) = (at(m.indices[i]), at(m.indices[i + 1]), at(m.indices[i + 2]));
            // Letters and pictures come as two triangles that make an upright rectangle.
            if let Some(&[d0, d1, d2]) = m.indices.get(i + 3..i + 6) {
                let same = d0 == m.indices[i + 2] && d1 == m.indices[i + 1];
                if same && a.color == b.color && a.color == c.color && a.pos.y == b.pos.y && a.pos.x == c.pos.x {
                    let d = at(d2);
                    if d.color == a.color && d.pos.x == b.pos.x && d.pos.y == c.pos.y && a.pos.x <= d.pos.x && a.pos.y <= d.pos.y {
                        self.rect(&a, &d, tex, clip);
                        i += 6;
                        continue;
                    }
                }
            }
            self.triangle([a, b, c], tex, clip);
            i += 3;
        }
    }

    fn rect(&mut self, a: &Vertex, d: &Vertex, tex: &Texture, clip: [i32; 4]) {
        let edge = |v: f32| (v - 0.5).ceil() as i32;
        let (x0, x1) = (edge(a.pos.x).max(clip[0]), edge(d.pos.x).min(clip[2]));
        let (y0, y1) = (edge(a.pos.y).max(clip[1]), edge(d.pos.y).min(clip[3]));
        if x0 >= x1 || y0 >= y1 {
            return;
        }
        if a.uv == d.uv {
            let c = tint(a.color, tex.at((a.uv.x * tex.w as f32) as i32, (a.uv.y * tex.h as f32) as i32));
            (y0..y1).for_each(|y| self.span(y, x0, x1, c));
            return;
        }
        let (tw, th) = (tex.w as f32, tex.h as f32);
        let du = (d.uv.x - a.uv.x) * tw / (d.pos.x - a.pos.x);
        let dv = (d.uv.y - a.uv.y) * th / (d.pos.y - a.pos.y);
        let exact = (du - 1.0).abs() < 0.01 && (dv - 1.0).abs() < 0.01;
        for y in y0..y1 {
            let v = a.uv.y * th + (y as f32 + 0.5 - a.pos.y) * dv;
            for x in x0..x1 {
                let u = a.uv.x * tw + (x as f32 + 0.5 - a.pos.x) * du;
                let t = if exact { tex.at(u as i32, v as i32) } else { tex.smooth(u, v) };
                if t.a() != 0 {
                    self.put(x, y, tint(a.color, t));
                }
            }
        }
    }

    fn triangle(&mut self, v: [Vertex; 3], tex: &Texture, clip: [i32; 4]) {
        let p = v.map(|v| v.pos);
        let area = (p[1].x - p[0].x) * (p[2].y - p[0].y) - (p[2].x - p[0].x) * (p[1].y - p[0].y);
        if area.abs() < 1e-7 || !area.is_finite() {
            return;
        }
        let top = p[0].y.min(p[1].y).min(p[2].y);
        let bottom = p[0].y.max(p[1].y).max(p[2].y);
        let (y0, y1) = (((top - 0.5).ceil() as i32).max(clip[1]), ((bottom - 0.5).ceil() as i32).min(clip[3]));
        if y0 >= y1 {
            return;
        }
        // Edges always run downwards, so two triangles sharing one agree to the last bit where it is.
        let edges = [(0, 1), (1, 2), (2, 0)].map(|(a, b)| {
            let (a, b) = (p[a], p[b]);
            if (a.y, a.x) <= (b.y, b.x) { (a, b) } else { (b, a) }
        });
        let flat_uv = v[0].uv == v[1].uv && v[0].uv == v[2].uv;
        let flat = v[0].color == v[1].color && v[0].color == v[2].color;
        let texel = tex.at((v[0].uv.x * tex.w as f32) as i32, (v[0].uv.y * tex.h as f32) as i32);
        let slope = |f: [f32; 3]| {
            let (a, b) = (f[1] - f[0], f[2] - f[0]);
            let dx = (a * (p[2].y - p[0].y) - b * (p[1].y - p[0].y)) / area;
            let dy = (b * (p[1].x - p[0].x) - a * (p[2].x - p[0].x)) / area;
            (f[0], dx, dy)
        };
        let paint = v.map(|v| v.color.to_array());
        let shade: [(f32, f32, f32); 4] = std::array::from_fn(|c| slope([paint[0][c] as f32, paint[1][c] as f32, paint[2][c] as f32]));
        let (su, sv) = (slope(v.map(|v| v.uv.x * tex.w as f32)), slope(v.map(|v| v.uv.y * tex.h as f32)));
        for y in y0..y1 {
            let py = y as f32 + 0.5;
            let (mut l, mut r) = (f32::MAX, f32::MIN);
            for (a, b) in edges {
                if a.y <= py && py < b.y {
                    let x = a.x + (py - a.y) * (b.x - a.x) / (b.y - a.y);
                    (l, r) = (l.min(x), r.max(x));
                }
            }
            if l > r {
                continue;
            }
            let (x0, x1) = (((l - 0.5).ceil() as i32).max(clip[0]), ((r - 0.5).ceil() as i32).min(clip[2]));
            if flat && flat_uv {
                self.span(y, x0, x1, tint(v[0].color, texel));
                continue;
            }
            for x in x0..x1 {
                let (ox, oy) = (x as f32 + 0.5 - p[0].x, py - p[0].y);
                let get = |(f, dx, dy): (f32, f32, f32)| f + dx * ox + dy * oy;
                let c = if flat {
                    v[0].color
                } else {
                    let a = get(shade[3]).clamp(0.0, 255.0);
                    let c = |i: usize| (get(shade[i]).clamp(0.0, a) + 0.5) as u8;
                    Color32::from_rgba_premultiplied(c(0), c(1), c(2), (a + 0.5) as u8)
                };
                let t = if flat_uv { texel } else { tex.smooth(get(su), get(sv)) };
                self.put(x, y, tint(c, t));
            }
        }
    }
}

impl Raster {
    /// Takes over new and changed pictures.
    pub fn update(&mut self, d: &TexturesDelta) {
        for (id, delta) in &d.set {
            let ImageData::Color(img) = &delta.image;
            let [w, h] = img.size;
            match delta.pos {
                None => {
                    self.textures.insert(*id, Texture { w, h, px: img.pixels.clone() });
                }
                Some([x, y]) => {
                    if let Some(t) = self.textures.get_mut(id) {
                        for row in 0..h {
                            let to = (y + row) * t.w + x;
                            t.px[to..to + w].copy_from_slice(&img.pixels[row * w..(row + 1) * w]);
                        }
                    }
                }
            }
        }
    }

    pub fn free(&mut self, d: &TexturesDelta) {
        for id in &d.free {
            self.textures.remove(id);
        }
    }

    pub fn paint(&self, prims: &[ClippedPrimitive], k: f32, (w, h): (usize, usize), back: Color32, out: &mut Canvas) {
        (out.w, out.h) = (w, h);
        out.px.clear();
        out.px.resize(w * h, pack(back));
        if w == 0 || h == 0 {
            return;
        }
        let n = std::thread::available_parallelism().map_or(1, |n| n.get() / 2).clamp(1, 4);
        let rows = h.div_ceil(n);
        std::thread::scope(|s| {
            for (i, px) in out.px.chunks_mut(rows * w).enumerate() {
                let y0 = (i * rows) as i32;
                let mut band = Band { w, y0, y1: y0 + (px.len() / w) as i32, px };
                s.spawn(move || {
                    for p in prims {
                        if let Primitive::Mesh(m) = &p.primitive {
                            if let Some(t) = self.textures.get(&m.texture_id) {
                                band.mesh(m, t, p.clip_rect, k);
                            }
                        }
                    }
                });
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{pos2, vec2};

    /// Draws with egui's own shapes and gives back the picture.
    fn draw(f: impl Fn(&egui::Painter)) -> Canvas {
        let ctx = egui::Context::default();
        let input = egui::RawInput { screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(40.0, 40.0))), ..Default::default() };
        let out = ctx.run(input, |ctx| f(&ctx.layer_painter(egui::LayerId::background())));
        let mut r = Raster::default();
        r.update(&out.textures_delta);
        let mut c = Canvas::default();
        r.paint(&ctx.tessellate(out.shapes, 1.0), 1.0, (40, 40), Color32::BLACK, &mut c);
        c
    }

    #[test]
    fn fills_and_blends() {
        let c = draw(|p| {
            p.rect_filled(Rect::from_min_max(pos2(5.0, 5.0), pos2(35.0, 35.0)), 0.0, Color32::from_rgb(200, 100, 50));
            p.rect_filled(Rect::from_min_max(pos2(20.0, 0.0), pos2(40.0, 40.0)), 0.0, Color32::from_black_alpha(128));
        });
        let at = |x: usize, y: usize| c.px[y * 40 + x];
        assert_eq!(at(2, 2), 0xff000000);
        assert_eq!(at(10, 10), 0xffc86432);
        let dim = at(30, 10);
        assert!((dim >> 16 & 0xff).abs_diff(100) <= 2 && (dim & 0xff).abs_diff(25) <= 2, "{dim:x}");
    }

    #[test]
    fn circles_have_no_seams() {
        // A see-through disc shows any pixel that was painted twice or not at all.
        let c = draw(|p| {
            p.circle_filled(pos2(20.0, 20.0), 15.0, Color32::from_white_alpha(100));
        });
        for y in 12..28 {
            for x in 12..28 {
                assert_eq!(c.px[y * 40 + x], 0xff646464, "{x},{y}");
            }
        }
    }
}
