//! Ana ekrandaki hideout'u ve sayfa başlıklarını yontar: her şey burada matematikle tanımlı,
//! hazır görsel kullanılmaz. Her nesnenin ışığı ayrı bir katmana yazılır; program bunları canlı
//! veriye göre açıp kısar.
//!
//! `cargo run --release --example sahne [-- <klasör> [önizleme genişliği]]`

use image::{codecs::jpeg::JpegEncoder, ExtendedColorType};
use std::ops::{Add, Mul, Neg, Sub};
use std::sync::atomic::{AtomicUsize, Ordering};

#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct V(f32, f32, f32);
impl Add for V {
    type Output = V;
    fn add(self, o: V) -> V {
        V(self.0 + o.0, self.1 + o.1, self.2 + o.2)
    }
}
impl Sub for V {
    type Output = V;
    fn sub(self, o: V) -> V {
        V(self.0 - o.0, self.1 - o.1, self.2 - o.2)
    }
}
impl Mul<f32> for V {
    type Output = V;
    fn mul(self, k: f32) -> V {
        V(self.0 * k, self.1 * k, self.2 * k)
    }
}
impl Mul<V> for V {
    type Output = V;
    fn mul(self, o: V) -> V {
        V(self.0 * o.0, self.1 * o.1, self.2 * o.2)
    }
}
impl Neg for V {
    type Output = V;
    fn neg(self) -> V {
        V(-self.0, -self.1, -self.2)
    }
}
impl V {
    fn dot(self, o: V) -> f32 {
        self.0 * o.0 + self.1 * o.1 + self.2 * o.2
    }
    fn len(self) -> f32 {
        self.dot(self).sqrt()
    }
    fn unit(self) -> V {
        self * (1.0 / self.len().max(1e-9))
    }
    fn cross(self, o: V) -> V {
        V(self.1 * o.2 - self.2 * o.1, self.2 * o.0 - self.0 * o.2, self.0 * o.1 - self.1 * o.0)
    }
    /// Turned around the upright axis.
    fn ry(self, a: f32) -> V {
        let (s, c) = a.sin_cos();
        V(self.0 * c + self.2 * s, self.1, self.2 * c - self.0 * s)
    }
    fn rx(self, a: f32) -> V {
        let (s, c) = a.sin_cos();
        V(self.0, self.1 * c - self.2 * s, self.1 * s + self.2 * c)
    }
    fn rz(self, a: f32) -> V {
        let (s, c) = a.sin_cos();
        V(self.0 * c - self.1 * s, self.0 * s + self.1 * c, self.2)
    }
}

// ---- shapes ----

fn boxy(p: V, b: V, r: f32) -> f32 {
    let q = V(p.0.abs() - b.0 + r, p.1.abs() - b.1 + r, p.2.abs() - b.2 + r);
    V(q.0.max(0.0), q.1.max(0.0), q.2.max(0.0)).len() + q.0.max(q.1).max(q.2).min(0.0) - r
}
/// Upright cylinder: radius, half height, rounding.
fn cyl(p: V, r: f32, h: f32, e: f32) -> f32 {
    let (a, b) = (p.0.hypot(p.2) - r + e, p.1.abs() - h + e);
    a.max(b).min(0.0) + a.max(0.0).hypot(b.max(0.0)) - e
}
/// Upright cone piece from radius `r0` at the bottom to `r1` at the top.
fn cone(p: V, r0: f32, r1: f32, h: f32, e: f32) -> f32 {
    let t = ((p.1 + h) / (2.0 * h)).clamp(0.0, 1.0);
    cyl(p, r0 + (r1 - r0) * t, h, e) * 0.8
}
fn rod(p: V, a: V, b: V, r: f32) -> f32 {
    let (pa, ba) = (p - a, b - a);
    (pa - ba * (pa.dot(ba) / ba.dot(ba)).clamp(0.0, 1.0)).len() - r
}
/// Ring lying flat.
fn ring(p: V, r: f32, w: f32) -> f32 {
    (p.0.hypot(p.2) - r).hypot(p.1) - w
}
fn ball(p: V, r: f32) -> f32 {
    p.len() - r
}
fn hash(x: f32, y: f32, z: f32) -> f32 {
    let mut h = (x as i32 as u32).wrapping_mul(374761393) ^ (y as i32 as u32).wrapping_mul(668265263) ^ (z as i32 as u32).wrapping_mul(2147483647);
    h = (h ^ (h >> 13)).wrapping_mul(1274126177);
    h ^= h >> 16;
    (h & 0xffffff) as f32 / 16777215.0
}
fn noise(p: V) -> f32 {
    let (i, f) = (V(p.0.floor(), p.1.floor(), p.2.floor()), V(p.0 - p.0.floor(), p.1 - p.1.floor(), p.2 - p.2.floor()));
    let s = |t: f32| t * t * (3.0 - 2.0 * t);
    let (u, v, w) = (s(f.0), s(f.1), s(f.2));
    let c = |a: f32, b: f32, d: f32| hash(i.0 + a, i.1 + b, i.2 + d);
    let l = |a: f32, b: f32, t: f32| a + (b - a) * t;
    l(
        l(l(c(0., 0., 0.), c(1., 0., 0.), u), l(c(0., 1., 0.), c(1., 1., 0.), u), v),
        l(l(c(0., 0., 1.), c(1., 0., 1.), u), l(c(0., 1., 1.), c(1., 1., 1.), u), v),
        w,
    )
}
fn fbm(p: V, n: u32) -> f32 {
    (0..n).fold((0.0, 0.5, p), |(s, a, p), _| (s + a * noise(p), a * 0.5, p * 2.03 + V(1.7, 9.2, 3.1))).0
}

// ---- what things are made of ----

#[derive(Clone, Copy, PartialEq, Debug)]
enum M {
    Floor,
    Stone,
    Dark,
    Wood,
    Gold,
    Iron,
    Paper,
    Wax,
    Book,
    /// Shines by itself in the light colour of object `n`.
    Glow(usize),
}

struct Hit {
    d: f32,
    m: M,
}
impl Hit {
    fn add(&mut self, d: f32, m: M) {
        if d < self.d {
            *self = Hit { d, m };
        }
    }
}

struct Thing {
    name: &'static str,
    at: V,
    turn: f32,
    /// Everything of it fits in a ball of this size around `at + (0, up, 0)`.
    up: f32,
    size: f32,
    lamp: V,
    light: V,
    /// How far its light carries.
    reach: f32,
    shape: fn(V, usize, &mut Hit),
}

fn chest(p: V, n: usize, h: &mut Hit) {
    let b = p - V(0.0, 0.42, 0.0);
    let body = boxy(b, V(0.98, 0.42, 0.6), 0.05).max(-boxy(b - V(0.0, 0.2, 0.0), V(0.88, 0.42, 0.5), 0.03));
    let planks = ((b.1 * 7.0).fract() - 0.5).abs() * 0.02;
    h.add(body + 0.012 - planks.min(0.012), M::Wood);
    for x in [-0.72f32, 0.0, 0.72] {
        let band = boxy(b - V(x, 0.0, 0.0), V(0.09, 0.45, 0.64), 0.02).max(-boxy(b - V(0.0, 0.2, 0.0), V(2.0, 0.5, 0.5), 0.0));
        h.add(band, M::Gold);
    }
    h.add(boxy(b - V(0.0, 0.1, -0.64), V(0.17, 0.2, 0.05), 0.03), M::Gold);
    // The lid leans back, a half round.
    let l = (p - V(0.0, 0.86, 0.6)).rx(1.12);
    let q = l - V(0.0, 0.0, -0.6);
    let round = V(0.0, q.1, q.2).len() - 0.6;
    let shell = round.max(-(V(0.0, q.1, q.2).len() - 0.52)).max(-q.1).max(q.0.abs() - 0.98);
    let ends = round.max(-q.1).max((q.0.abs() - 0.94).abs() - 0.04);
    h.add(shell.min(ends), M::Wood);
    for x in [-0.72f32, 0.0, 0.72] {
        h.add((round - 0.03).max(-(round + 0.02)).max(-q.1).max((q.0 - x).abs() - 0.09), M::Gold);
    }
    // Treasure.
    let heap = p - V(0.0, 0.5, 0.0);
    let bulge = 0.2 * (1.0 - (heap.0 / 0.9).powi(2)).max(0.0) * (1.0 - (heap.2 / 0.55).powi(2)).max(0.0);
    let lumps = noise(p * 13.0) * 0.07;
    let gold = (heap.1 - bulge - lumps - 0.06).max(heap.0.abs() - 0.86).max(heap.2.abs() - 0.49) * 0.6;
    h.add(gold, M::Gold);
    for i in 0..9 {
        let (a, b) = (hash(i as f32, 3.0, 1.0), hash(i as f32, 7.0, 2.0));
        let c = V((a - 0.5) * 1.5, 0.76 + 0.1 * (1.0 - ((a - 0.5) * 2.0).abs()), (b - 0.5) * 0.75);
        h.add(ball(p - c, 0.085), if i % 3 == 0 { M::Glow(n) } else { M::Gold });
    }
}

fn device(p: V, n: usize, h: &mut Hit) {
    for (r, y) in [(1.75, 0.1), (1.4, 0.28), (1.05, 0.46)] {
        h.add(cyl(p - V(0.0, y, 0.0), r, 0.1, 0.03), M::Stone);
    }
    h.add(ring(p - V(0.0, 0.57, 0.0), 0.86, 0.035), M::Gold);
    h.add(ring(p - V(0.0, 0.39, 0.0), 1.24, 0.02), M::Glow(n));
    // Portal: a tall lit oval in a broken stone frame.
    let q = p - V(0.0, 1.75, 0.35);
    let oval = ((q.0 / 0.72).hypot(q.1 / 1.12) - 1.0) * 0.72;
    let swirl = 0.03 * (q.1.atan2(q.0) * 3.0 + q.0.hypot(q.1) * 9.0).sin();
    h.add((oval + 0.05).max((q.2 + swirl).abs() - 0.02) * 0.7, M::Glow(n));
    let a = q.1.atan2(q.0);
    let seg = ((a * 13.0 / std::f32::consts::TAU).fract().abs() - 0.5).abs() * 0.35;
    let frame = (oval - 0.12).abs().max(q.2.abs()) - 0.13 + (0.03 - seg).max(0.0);
    h.add(frame.max(-q.1 - 1.05) * 0.75, M::Dark);
    for i in 0..6 {
        let t = i as f32 / 6.0 * std::f32::consts::TAU + 0.52;
        let c = p - V(t.sin() * 1.55, 0.42, -t.cos() * 1.55);
        h.add(cone(c, 0.15, 0.09, 0.34, 0.02), M::Dark);
        h.add(ball(c - V(0.0, 0.42, 0.0), 0.085), M::Glow(n));
    }
}

fn scales(p: V, n: usize, h: &mut Hit) {
    h.add(boxy(p - V(0.0, 0.72, 0.0), V(0.95, 0.06, 0.55), 0.03), M::Wood);
    let q = V(p.0.abs(), p.1, p.2.abs());
    h.add(rod(q, V(0.8, 0.0, 0.42), V(0.76, 0.7, 0.38), 0.06), M::Wood);
    h.add(rod(q, V(0.78, 0.25, 0.0), V(0.0, 0.25, 0.0), 0.035), M::Wood);
    let s = p - V(0.0, 0.78, 0.0);
    h.add(cone(s - V(0.0, 0.05, 0.0), 0.27, 0.16, 0.06, 0.02), M::Gold);
    h.add(rod(s, V(0.0, 0.0, 0.0), V(0.0, 1.05, 0.0), 0.032), M::Gold);
    h.add(ball(s - V(0.0, 1.12, 0.0), 0.075), M::Glow(n));
    let (l, r) = (V(-0.62, 0.86, 0.0), V(0.62, 1.06, 0.0));
    h.add(rod(s, l, r, 0.027), M::Gold);
    for (e, load) in [(l, true), (r, false)] {
        let pan = e - V(0.0, 0.55, 0.0);
        for k in 0..3 {
            let a = k as f32 * 2.094;
            h.add(rod(s, e, pan + V(a.sin() * 0.25, 0.0, a.cos() * 0.25), 0.007), M::Iron);
        }
        let c = s - pan;
        h.add(ball(c - V(0.0, 0.16, 0.0), 0.33).max(-ball(c - V(0.0, 0.18, 0.0), 0.32)).max(c.1 - 0.02), M::Gold);
        if load {
            for i in 0..5 {
                let t = i as f32 * 1.25;
                h.add(ball(c - V(t.sin() * 0.11, -0.02, t.cos() * 0.11), 0.075), M::Gold);
            }
        } else {
            h.add(boxy((c - V(0.0, 0.03, 0.0)).ry(0.6), V(0.07, 0.11, 0.07), 0.05), M::Glow(n));
        }
    }
}

fn orb(p: V, n: usize, h: &mut Hit) {
    h.add(cone(p - V(0.0, 0.1, 0.0), 0.62, 0.5, 0.1, 0.03), M::Stone);
    h.add(cone(p - V(0.0, 0.52, 0.0), 0.3, 0.2, 0.36, 0.03), M::Dark);
    h.add(ring(p - V(0.0, 0.92, 0.0), 0.27, 0.05), M::Gold);
    for k in 0..3 {
        let a = k as f32 * 2.094 + 0.4;
        let d = V(a.sin(), 0.0, a.cos());
        h.add(rod(p, d * 0.28 + V(0.0, 0.9, 0.0), d * 0.46 + V(0.0, 1.25, 0.0), 0.035), M::Gold);
    }
    h.add(ball(p - V(0.0, 1.33, 0.0), 0.43), M::Glow(n));
    let t = (p - V(0.0, 1.33, 0.0)).rz(0.42);
    h.add(ring(t, 0.62, 0.022), M::Gold);
}

fn coins(p: V, n: usize, h: &mut Hit) {
    h.add(cyl(p - V(0.0, 0.08, 0.0), 1.02, 0.08, 0.03), M::Stone);
    // Towers like the bars of a chart.
    for (i, (x, z, count)) in [(-0.62, 0.12, 4), (-0.22, 0.3, 8), (0.2, 0.3, 6), (0.6, 0.1, 13), (-0.38, -0.36, 3), (0.12, -0.38, 5)].into_iter().enumerate() {
        let (r, th) = (0.185, 0.085);
        let top = 0.16 + count as f32 * th;
        let k = (((p.1 - 0.16) / th).floor()).clamp(0.0, count as f32 - 1.0);
        for k in [k - 1.0, k, k + 1.0] {
            if k < 0.0 || k >= count as f32 {
                continue;
            }
            let j = V((hash(k, i as f32, 1.0) - 0.5) * 0.05, 0.0, (hash(k, i as f32, 2.0) - 0.5) * 0.05);
            h.add(cyl(p - V(x, 0.16 + (k + 0.5) * th, z) - j, r, th * 0.46, 0.014), M::Gold);
        }
        if count > 10 {
            h.add(ball(p - V(x, top + 0.12, z), 0.12), M::Glow(n));
        }
    }
    for i in 0..7 {
        let t = i as f32 * 2.4;
        let c = V(t.sin() * 0.83, 0.18, t.cos() * 0.8);
        h.add(cyl((p - c).rx(0.12), 0.15, 0.025, 0.01), M::Gold);
    }
}

fn board(p: V, n: usize, h: &mut Hit) {
    for x in [-0.98f32, 0.98] {
        h.add(boxy(p - V(x, 1.05, 0.0), V(0.075, 1.05, 0.075), 0.03), M::Wood);
        h.add(ball(p - V(x, 2.15, 0.0), 0.1), M::Glow(n));
    }
    let b = p - V(0.0, 1.35, 0.0);
    let gap = ((b.1 * 3.4).fract() - 0.5).abs();
    h.add(boxy(b, V(0.92, 0.6, 0.04), 0.02) + (0.03 - gap * 0.4).max(0.0) * 0.4, M::Wood);
    h.add(boxy(p - V(0.0, 2.02, 0.0), V(1.14, 0.05, 0.16), 0.02), M::Wood);
    for (i, (x, y, w, t)) in [(-0.58, 0.2, 0.2, 0.08), (-0.1, 0.26, 0.17, -0.06), (0.42, 0.18, 0.24, 0.05), (-0.4, -0.3, 0.22, -0.1), (0.12, -0.24, 0.18, 0.12), (0.62, -0.32, 0.17, -0.04)].into_iter().enumerate() {
        let q = (b - V(x, y, -0.06)).rz(t);
        let curl = (q.0 * 3.0).powi(2) * 0.02;
        h.add(boxy(q + V(0.0, 0.0, curl), V(w, w * 1.15, 0.012), 0.004) * 0.9, M::Paper);
        h.add(cyl((q - V(0.0, if i % 2 == 0 { w * 0.95 } else { -w * 0.6 }, -0.03)).rx(1.57), 0.045, 0.014, 0.01), M::Wax);
    }
}

fn mirror(p: V, n: usize, h: &mut Hit) {
    let q = p - V(0.0, 1.3, 0.0);
    let oval = ((q.0 / 0.6).hypot(q.1 / 1.02) - 1.0) * 0.6;
    h.add((oval + 0.02).max(q.2.abs() - 0.03) * 0.8, M::Glow(n));
    let edge = oval.abs().hypot(q.2) - 0.075 + 0.02 * (q.1.atan2(q.0) * 18.0).sin();
    h.add(edge * 0.7, M::Gold);
    for x in [-0.78f32, 0.78] {
        h.add(rod(p, V(x, 0.05, 0.0), V(x, 1.5, 0.0), 0.05), M::Iron);
        h.add(ball(p - V(x, 1.58, 0.0), 0.085), M::Gold);
        h.add(rod(p, V(x, 0.06, -0.35), V(x, 0.06, 0.35), 0.055), M::Iron);
        h.add(rod(p, V(x, 1.3, 0.0), V(x * 0.8, 1.3, 0.0), 0.03), M::Iron);
    }
}

fn obelisk(p: V, n: usize, h: &mut Hit) {
    h.add(boxy(p - V(0.0, 0.12, 0.0), V(0.72, 0.12, 0.72), 0.03), M::Stone);
    let t = ((p.1 - 0.2) / 2.5).clamp(0.0, 1.0);
    let w = 0.48 - 0.16 * t;
    let q = p - V(0.0, 1.35, 0.0);
    let body = boxy(q, V(w, 1.15, w), 0.03) * 0.85;
    let tip = ((p.0.abs().max(p.2.abs())) * 0.8 + (p.1 - 2.9) * 0.55).max(2.45 - p.1);
    // Carved signs on the two sides one can see.
    let mut cut = f32::MAX;
    for (i, y) in [0.75f32, 1.2, 1.65, 2.1].into_iter().enumerate() {
        for (a, b) in [(p.0, p.2), (p.2, p.0)] {
            let g = V(a, p.1 - y, 0.0);
            let s = match i % 4 {
                0 => rod(g, V(-0.12, -0.12, 0.0), V(0.12, 0.12, 0.0), 0.022).min(rod(g, V(-0.12, 0.12, 0.0), V(0.0, 0.0, 0.0), 0.022)),
                1 => (g.0.hypot(g.1) - 0.12).abs() - 0.022,
                2 => rod(g, V(0.0, -0.14, 0.0), V(0.0, 0.14, 0.0), 0.022).min(rod(g, V(-0.1, 0.05, 0.0), V(0.1, 0.05, 0.0), 0.022)),
                _ => rod(g, V(-0.1, -0.12, 0.0), V(0.0, 0.13, 0.0), 0.022).min(rod(g, V(0.1, -0.12, 0.0), V(0.0, 0.13, 0.0), 0.022)),
            };
            cut = cut.min(s.max(-b - w - 0.05).max(b + w - 0.05));
        }
    }
    h.add(body.min(tip).max(-cut), M::Dark);
    h.add(cut.max(body + 0.025), M::Glow(n));
}

fn anvil(p: V, n: usize, h: &mut Hit) {
    h.add(cyl(p - V(0.0, 0.24, 0.0), 0.42, 0.24, 0.04), M::Wood);
    h.add(ring(p - V(0.0, 0.36, 0.0), 0.42, 0.03), M::Iron);
    let q = p - V(0.0, 0.48, 0.0);
    h.add(boxy(q - V(0.0, 0.07, 0.0), V(0.32, 0.07, 0.2), 0.02), M::Iron);
    h.add(boxy(q - V(0.0, 0.2, 0.0), V(0.17, 0.12, 0.12), 0.03), M::Iron);
    h.add(boxy(q - V(0.05, 0.38, 0.0), V(0.42, 0.09, 0.18), 0.02), M::Iron);
    let horn = (q - V(-0.36, 0.4, 0.0)).rz(1.5708);
    h.add(cone(horn - V(0.0, 0.2, 0.0), 0.13, 0.02, 0.24, 0.015), M::Iron);
    // A glowing blade and the hammer.
    let b = (q - V(0.1, 0.49, 0.0)).ry(0.5);
    h.add(boxy(b, V(0.44, 0.014, 0.055), 0.01), M::Glow(n));
    let k = (q - V(0.28, 0.62, -0.12)).rz(-0.5).ry(0.9);
    h.add(boxy(k, V(0.08, 0.075, 0.15), 0.02), M::Iron);
    h.add(rod(k, V(0.0, 0.0, 0.0), V(0.62, 0.0, 0.0), 0.03), M::Wood);
}

fn loot(p: V, n: usize, h: &mut Hit) {
    let heap = p.1 - 0.24 * (1.0 - (p.0.hypot(p.2) / 0.85).powi(2)).max(0.0) - 0.05 * noise(p * 8.0);
    h.add(heap.max(p.0.hypot(p.2) - 0.85) * 0.6, M::Gold);
    // The beam that marks a good drop.
    h.add((p.0.hypot(p.2) - 0.035).max(p.1 - 3.4).max(-p.1), M::Glow(n));
    // Sword, shield and ring lying on it.
    let s = (p - V(-0.3, 0.42, -0.1)).rz(0.55).ry(0.4);
    h.add(boxy(s, V(0.045, 0.52, 0.014), 0.012), M::Iron);
    h.add(boxy(s - V(0.0, -0.36, 0.0), V(0.16, 0.03, 0.035), 0.015), M::Gold);
    let d = (p - V(0.42, 0.3, -0.2)).rx(-1.05).ry(0.3);
    h.add(cyl(d, 0.33, 0.035, 0.03).min(ball(d + V(0.0, 0.05, 0.0), 0.13)), M::Iron);
    h.add(ring(d, 0.32, 0.03), M::Gold);
    h.add(ring((p - V(0.05, 0.32, -0.52)).rx(0.9), 0.12, 0.028), M::Gold);
}

fn sign(p: V, n: usize, h: &mut Hit) {
    h.add(boxy(p - V(0.0, 1.15, 0.0), V(0.07, 1.15, 0.07), 0.025), M::Wood);
    for (y, a, l) in [(1.95f32, 0.25f32, 0.62), (1.5, -0.35, 0.55), (1.08, 0.5, 0.46)] {
        let q = (p - V(0.0, y, -0.08)).ry(a);
        let side = if a > 0.0 { 1.0 } else { -1.0 };
        let q = V(q.0 * side - 0.2, q.1, q.2);
        let arrow = boxy(q, V(l, 0.14, 0.03), 0.01).max((q.0 - l + 0.16) * 0.7 + q.1.abs() * 0.75 - 0.04);
        h.add(arrow, M::Wood);
    }
    for i in 0..6 {
        let t = i as f32 * 1.05;
        h.add(ball(p - V(t.sin() * 0.3, 0.05, t.cos() * 0.3), 0.15 + 0.03 * (i % 3) as f32), M::Stone);
    }
    let l = p - V(-0.36, 1.75, -0.06);
    h.add(rod(p, V(0.0, 2.02, 0.0), V(-0.36, 2.02, -0.06), 0.022), M::Iron);
    h.add(rod(l, V(0.0, 0.26, 0.0), V(0.0, 0.12, 0.0), 0.012), M::Iron);
    h.add(cyl(l, 0.075, 0.09, 0.03), M::Glow(n));
    h.add(cone(l - V(0.0, 0.13, 0.0), 0.12, 0.03, 0.04, 0.01).min(cyl(l + V(0.0, 0.12, 0.0), 0.11, 0.02, 0.01)), M::Iron);
}

fn desk(p: V, n: usize, h: &mut Hit) {
    let top = p - V(0.0, 1.02, 0.0);
    let t = top.rx(-0.28);
    h.add(boxy(t, V(0.72, 0.05, 0.5), 0.02), M::Wood);
    h.add(boxy(p - V(0.0, 0.5, 0.05), V(0.14, 0.5, 0.14), 0.03), M::Wood);
    h.add(boxy(p - V(0.0, 0.06, 0.05), V(0.5, 0.06, 0.4), 0.03), M::Wood);
    // An open book: two pages that bulge.
    let q = t - V(0.0, 0.08, -0.02);
    let x = q.0.abs();
    let bulge = 0.07 * (x * 7.5).min(1.0) * (1.0 - (x / 0.5).powi(4)).max(0.0);
    h.add((q.1 - bulge).max(-q.1 - 0.02).max(x - 0.46).max(q.2.abs() - 0.3) * 0.7, M::Paper);
    h.add(boxy(q + V(0.0, 0.025, 0.0), V(0.5, 0.012, 0.34), 0.01), M::Book);
    let c = p - V(0.58, 1.2, 0.24);
    h.add(cyl(c, 0.065, 0.14, 0.015), M::Paper);
    h.add(ball(V(c.0, (c.1 - 0.21) * 0.55, c.2), 0.036), M::Glow(n));
    let k = p - V(-0.6, 1.14, 0.26);
    h.add(cyl(k, 0.07, 0.09, 0.03), M::Iron);
    h.add(rod(k, V(0.0, 0.05, 0.0), V(-0.16, 0.5, 0.05), 0.014), M::Paper);
}

const GOLDEN: V = V(1.0, 0.62, 0.22);
const THINGS: usize = 12;

fn things() -> [Thing; THINGS] {
    let t = |name, at: V, turn, up, size, lamp, light, reach, shape| Thing { name, at, turn, up, size, lamp, light, reach, shape };
    [
        t("stash", V(0.0, 0.0, -1.75), 0.0, 0.8, 1.45, V(0.0, 1.25, -0.25), GOLDEN * 5.0, 3.4, chest as fn(V, usize, &mut Hit)),
        t("harita", V(0.0, 0.0, 3.0), 0.0, 1.45, 2.45, V(0.0, 1.8, -0.35), V(0.16, 0.75, 0.95) * 7.0, 4.6, device),
        t("fiyat", V(3.2, 0.0, -2.25), 0.22, 1.0, 1.4, V(0.1, 2.2, -0.75), V(1.0, 0.72, 0.36) * 3.2, 2.7, scales),
        t("ara", V(5.35, 0.0, 0.0), 0.0, 0.9, 1.25, V(0.0, 1.45, -0.75), V(0.56, 0.32, 1.0) * 4.4, 3.0, orb),
        t("piyasa", V(-3.2, 0.0, -2.2), 0.1, 0.75, 1.35, V(0.1, 1.75, -0.7), V(0.42, 1.0, 0.45) * 2.8, 2.7, coins),
        t("ticaret", V(-5.35, 0.0, 0.15), -0.42, 1.15, 1.7, V(0.0, 2.3, -0.95), V(1.0, 0.5, 0.2) * 4.6, 3.2, board),
        t("kayit", V(3.5, 0.0, 3.35), 0.38, 1.25, 1.65, V(0.0, 1.5, -0.8), V(0.5, 0.75, 1.0) * 3.8, 3.0, mirror),
        t("regex", V(-3.5, 0.0, 3.4), -0.55, 1.45, 1.75, V(0.0, 1.6, -1.05), V(0.2, 0.95, 0.72) * 3.8, 3.0, obelisk),
        t("modlar", V(2.35, 0.0, 0.65), 0.3, 0.6, 1.1, V(0.05, 1.4, -0.35), V(1.0, 0.34, 0.1) * 3.4, 2.5, anvil),
        t("filtre", V(-2.35, 0.0, 0.65), 0.0, 1.7, 2.0, V(0.0, 1.0, -0.5), V(1.0, 0.24, 0.3) * 3.0, 2.6, loot),
        t("rehber", V(-6.0, 0.0, -2.9), -0.2, 1.1, 1.5, V(-0.36, 1.7, -0.35), V(1.0, 0.66, 0.3) * 2.8, 2.6, sign),
        t("notlar", V(6.0, 0.0, -2.9), 0.32, 0.75, 1.25, V(0.45, 1.65, -0.15), V(1.0, 0.68, 0.34) * 2.6, 2.6, desk),
    ]
}

/// The round stone platform the hideout stands on.
fn floor(p: V) -> f32 {
    let r = p.0.hypot(p.2 * 1.18);
    let ragged = 7.7 + 0.5 * (noise(V(p.0 * 0.9, 0.0, p.2 * 0.9)) - 0.5) + 0.25 * (noise(V(p.0 * 3.0, 2.0, p.2 * 3.0)) - 0.5);
    let rings = [0.0, 1.35, 2.6, 3.9, 5.2, 6.4, 9.0];
    let i = rings.iter().rposition(|x| *x <= r).unwrap_or(0).min(5);
    let (a, b) = (rings[i], rings[i + 1]);
    let n = [1.0, 9.0, 14.0, 20.0, 26.0, 32.0][i];
    let t = (p.0.atan2(p.2) / std::f32::consts::TAU + 0.5) * n + if i % 2 == 0 { 0.5 } else { 0.0 };
    let across = if i == 0 { 1.0 } else { ((t.fract() - 0.5).abs() * -1.0 + 0.5) * r * std::f32::consts::TAU / n };
    let seam = (r - a).min(b - r).min(across).max(0.0);
    let sunk = 0.045 * hash(t.floor(), i as f32, 4.0) * (seam / 0.07).min(1.0);
    let groove = 0.06 * (1.0 - (seam / 0.045).min(1.0));
    let top = p.1 + groove + sunk + 0.02 * fbm(p * 5.0, 3);
    let under = -p.1 - 0.9 - 1.6 * (1.0 - r / 8.0).clamp(0.0, 1.0) - 0.6 * noise(V(p.0, 0.0, p.2) * 1.4);
    top.max(r - ragged).max(under) * 0.72
}

struct World {
    all: [Thing; THINGS],
    /// Leaves the others out, for a close look.
    only: Option<usize>,
}

impl World {
    fn local(t: &Thing, p: V) -> V {
        (p - t.at).ry(-t.turn)
    }

    fn at(&self, p: V) -> Hit {
        let mut h = Hit { d: floor(p), m: M::Floor };
        for (n, t) in self.all.iter().enumerate().filter(|(n, _)| self.only.is_none_or(|o| o == *n)) {
            let away = (p - t.at - V(0.0, t.up, 0.0)).len() - t.size;
            if away > 0.6 {
                h.d = h.d.min(away.max(0.3));
                continue;
            }
            (t.shape)(World::local(t, p), n, &mut h);
        }
        h
    }

    fn march(&self, o: V, d: V, far: f32) -> Option<(f32, M)> {
        let mut t = 0.0;
        for _ in 0..260 {
            let h = self.at(o + d * t);
            if h.d < 0.0009 * t.max(1.0) {
                return Some((t, h.m));
            }
            t += h.d;
            if t > far {
                break;
            }
        }
        None
    }

    fn normal(&self, p: V) -> V {
        let e = 0.0016;
        let f = |v: V| self.at(p + v).d;
        let ks = [V(e, -e, -e), V(-e, -e, e), V(-e, e, -e), V(e, e, e)];
        ks.into_iter().fold(V(0.0, 0.0, 0.0), |s, k| s + k * f(k)).unit()
    }

    /// How much of a light of some size reaches the point.
    fn shadow(&self, p: V, l: V, far: f32, soft: f32) -> f32 {
        let (mut t, mut s) = (0.03, 1.0f32);
        for _ in 0..70 {
            let h = self.at(p + l * t);
            // Things that shine do not throw shadows.
            let d = if matches!(h.m, M::Glow(_)) { h.d.abs().max(0.05) } else { h.d };
            s = s.min(soft * d / t + 0.02);
            t += d.clamp(0.012, 0.35);
            if s < 0.0 || t > far {
                break;
            }
        }
        let s = s.clamp(0.0, 1.0);
        s * s * (3.0 - 2.0 * s)
    }

    fn occluded(&self, p: V, n: V) -> f32 {
        let sum: f32 = (1..=5).map(|i| i as f32 * 0.075).map(|h| (h - self.at(p + n * h).d) * (0.8f32).powf(h * 13.0)).sum();
        (1.0 - 1.9 * sum).clamp(0.0, 1.0)
    }
}

struct Stuff {
    colour: V,
    rough: f32,
    metal: f32,
}

fn stuff(m: M, p: V) -> Stuff {
    let s = |colour: V, rough, metal| Stuff { colour, rough, metal };
    match m {
        M::Floor => {
            let a = fbm(p * 2.3, 4);
            let moss = ((fbm(p * 0.8 + V(5.0, 0.0, 2.0), 3) - 0.42) * 6.0).clamp(0.0, 1.0) * 0.45;
            let c = V(0.20, 0.195, 0.19) * (0.35 + a);
            s(c * (1.0 - moss) + V(0.08, 0.13, 0.075) * moss, 0.62, 0.0)
        }
        M::Stone => s(V(0.42, 0.40, 0.37) * (0.5 + fbm(p * 3.0, 4)), 0.7, 0.0),
        M::Dark => s(V(0.17, 0.18, 0.20) * (0.5 + fbm(p * 4.0, 4)), 0.42, 0.0),
        M::Wood => {
            let g = fbm(V(p.0 * 3.0, p.1 * 20.0, p.2 * 9.0), 3);
            s(V(0.34, 0.185, 0.09) * (0.45 + g), 0.6, 0.0)
        }
        M::Gold => s(V(1.0, 0.68, 0.27) * (0.72 + 0.4 * noise(p * 9.0)), 0.30, 1.0),
        M::Iron => s(V(0.42, 0.44, 0.48) * (0.6 + 0.6 * fbm(p * 7.0, 3)), 0.34, 1.0),
        M::Paper => s(V(0.80, 0.68, 0.48) * (0.75 + 0.4 * fbm(p * 6.0, 3)), 0.8, 0.0),
        M::Wax => s(V(0.62, 0.05, 0.05), 0.3, 0.0),
        M::Book => s(V(0.30, 0.05, 0.08), 0.5, 0.0),
        M::Glow(_) => s(V(0.6, 0.6, 0.6), 0.15, 0.0),
    }
}

/// Light coming back towards the eye for a light from `l` of strength `e`.
fn shine(s: &Stuff, n: V, v: V, l: V, e: V) -> V {
    let nl = n.dot(l).max(0.0);
    if nl <= 0.0 {
        return V::default();
    }
    let h = (v + l).unit();
    let (nh, vh, nv) = (n.dot(h).max(0.0), v.dot(h).max(0.0), n.dot(v).max(0.05));
    let a = s.rough * s.rough;
    let d = a * a / (std::f32::consts::PI * (nh * nh * (a * a - 1.0) + 1.0).powi(2));
    let k = (s.rough + 1.0).powi(2) / 8.0;
    let g = (nl / (nl * (1.0 - k) + k)) * (nv / (nv * (1.0 - k) + k));
    let f0 = V(0.04, 0.04, 0.04) * (1.0 - s.metal) + s.colour * s.metal;
    let fr = f0 + (V(1.0, 1.0, 1.0) - f0) * (1.0 - vh).powi(5);
    let spec = fr * (d * g / (4.0 * nl * nv));
    let diff = s.colour * ((1.0 - s.metal) / std::f32::consts::PI);
    (diff + V(spec.0.min(6.0), spec.1.min(6.0), spec.2.min(6.0))) * e * nl
}

struct Eye {
    at: V,
    right: V,
    up: V,
    ahead: V,
    zoom: f32,
    /// Moves the picture's middle, in half heights.
    shift: (f32, f32),
}

impl Eye {
    fn new(at: V, to: V, zoom: f32, shift: (f32, f32)) -> Eye {
        let ahead = (to - at).unit();
        let right = V(0.0, 1.0, 0.0).cross(ahead).unit();
        Eye { at, right, up: ahead.cross(right), ahead, zoom, shift }
    }
    fn ray(&self, x: f32, y: f32) -> V {
        (self.right * (x - self.shift.0) + self.up * (y - self.shift.1) + self.ahead * self.zoom).unit()
    }
    /// Where a point lands: x to the right and y up, in half heights.
    fn see(&self, p: V) -> (f32, f32) {
        let q = p - self.at;
        let z = q.dot(self.ahead);
        (q.dot(self.right) / z * self.zoom + self.shift.0, q.dot(self.up) / z * self.zoom + self.shift.1)
    }
}

/// Layer 0 is the moonlight; layer 1 + n the light of thing n.
type Layers = [V; THINGS + 1];

impl World {
    fn look(&self, o: V, d: V) -> Layers {
        let mut out = [V::default(); THINGS + 1];
        let hit = self.march(o, d, 40.0);
        let end = hit.map_or(26.0, |h| h.0);
        if let Some((t, m)) = hit {
            let p = o + d * t;
            let n = self.normal(p);
            let v = -d;
            let q = p + n * 0.004;
            // Fine grain in the surface.
            let rough = |p: V| fbm(p * 24.0, 2);
            let e = 0.01;
            let base = rough(p);
            let bump = V(rough(p + V(e, 0., 0.)) - base, rough(p + V(0., e, 0.)) - base, rough(p + V(0., 0., e)) - base);
            let strength = match m {
                M::Floor | M::Stone | M::Dark => 0.35,
                M::Wood => 0.25,
                M::Gold | M::Iron => 0.12,
                _ => 0.0,
            };
            let n = (n - bump * (strength / e * 0.05)).unit();
            let s = stuff(m, p);
            let ao = self.occluded(q, n);
            let moon = V(-0.45, 0.8, -0.42).unit();
            let sky = V(0.034, 0.058, 0.074) * (0.5 + 0.5 * n.1);
            let mirror = V(0.05, 0.075, 0.09) * s.metal;
            out[0] = shine(&s, n, v, moon, V(0.42, 0.66, 0.85) * (0.42 * self.shadow(q, moon, 9.0, 9.0))) + s.colour * (sky + mirror) * (ao * 0.8);
            for (i, thing) in self.all.iter().enumerate().filter(|(n, _)| self.only.is_none_or(|o| o == *n)) {
                let lamp = thing.at + thing.lamp.ry(thing.turn);
                let to = lamp - p;
                let r = to.len();
                if r > thing.reach * 1.9 {
                    continue;
                }
                let l = to * (1.0 / r);
                let fall = (1.0 - (r / (thing.reach * 1.9)).powi(4)).max(0.0).powi(2) / (r * r + 0.5);
                let e = thing.light * (fall * 0.8);
                let sh = if n.dot(l) > 0.0 { self.shadow(q, l, r - 0.05, 7.0) } else { 0.0 };
                // A little of the light comes back from the surroundings.
                out[1 + i] = shine(&s, n, v, l, e * (sh * std::f32::consts::PI)) + s.colour * e * (0.07 * ao);
            }
            if let M::Glow(i) = m {
                let c = self.all[i].light;
                let c = c * (1.0 / c.0.max(c.1).max(c.2));
                let facing = n.dot(v).abs();
                let swirl = 0.75 + 0.6 * fbm(p * 3.2 + V(0.0, 0.0, i as f32), 4);
                out[1 + i] = (c * c * (0.25 + 0.55 * facing) + V(1.0, 1.0, 1.0) * (0.10 * facing.powi(4))) * (swirl * swirl);
                out[0] = c * 0.10;
            }
        }
        // Dust in the air around every lamp.
        for (i, thing) in self.all.iter().enumerate().filter(|(n, _)| self.only.is_none_or(|o| o == *n)) {
            let lamp = thing.at + thing.lamp.ry(thing.turn) - V(0.0, 0.25, 0.0);
            let along = (lamp - o).dot(d).clamp(0.0, end);
            let miss = (o + d * along - lamp).len();
            let mist = (-(miss * miss) / (0.30 * thing.reach)).exp() * 0.011;
            out[1 + i] = out[1 + i] + thing.light * mist;
            if thing.name == "filtre" {
                // The beam's own shine.
                let foot = thing.at;
                let (dx, dz) = (d.0, d.2);
                let k = dx * dz * 0.0 + dx * dx + dz * dz;
                let t = (((foot.0 - o.0) * dx + (foot.2 - o.2) * dz) / k.max(1e-6)).clamp(0.0, end + 0.3);
                let q = o + d * t;
                let off = (q.0 - foot.0).hypot(q.2 - foot.2);
                let y = q.1.clamp(0.0, 3.6);
                if q.1 > -0.1 && q.1 < 3.9 {
                    out[1 + i] = out[1 + i] + thing.light * ((-off * off / 0.018).exp() * 0.20 * (1.0 - y / 3.9));
                }
            }
        }
        out
    }
}

/// Runs `f` for every pixel on all cores; four rays each.
fn render(w: &World, eye: &Eye, (wide, high): (usize, usize), rays: usize) -> Vec<Layers> {
    let next = AtomicUsize::new(0);
    let mut out = vec![[V::default(); THINGS + 1]; wide * high];
    let rows: Vec<std::sync::Mutex<&mut [Layers]>> = out.chunks_mut(wide).map(std::sync::Mutex::new).collect();
    // Leave some of the machine to whoever is using it.
    let n = std::thread::available_parallelism().map_or(2, |n| (n.get() * 3 / 4).max(1));
    std::thread::scope(|s| {
        for _ in 0..n {
            s.spawn(|| loop {
                let y = next.fetch_add(1, Ordering::Relaxed);
                let Some(row) = rows.get(y) else { return };
                let mut row = row.lock().unwrap();
                for (x, px) in row.iter_mut().enumerate() {
                    for k in 0..rays {
                        let (ox, oy) = ([0.375, 0.875, 0.125, 0.625][k % 4], [0.125, 0.375, 0.625, 0.875][k % 4]);
                        let u = ((x as f32 + ox) * 2.0 - wide as f32) / high as f32;
                        let v = 1.0 - (y as f32 + oy) * 2.0 / high as f32;
                        let l = w.look(eye.at, eye.ray(u, v));
                        for (a, b) in px.iter_mut().zip(l) {
                            // Bright sparks would shimmer, so each ray counts at most this much.
                            *a = *a + V(b.0.min(4.0), b.1.min(4.0), b.2.min(4.0)) * (1.0 / rays as f32);
                        }
                    }
                }
            });
        }
    });
    drop(rows);
    out
}

/// Square root coding: 8 bits are enough for the dark parts. 4.0 is the brightest.
fn code(v: f32) -> u8 {
    ((v / 4.0).clamp(0.0, 1.0).sqrt() * 255.0 + 0.5) as u8
}

/// As the program shows it.
fn shown(v: f32) -> u8 {
    let v = v * 1.25;
    let v = (v * (2.51 * v + 0.03)) / (v * (2.43 * v + 0.59) + 0.14);
    (v.clamp(0.0, 1.0).powf(1.0 / 2.2) * 255.0 + 0.5) as u8
}

fn save(path: &str, w: usize, h: usize, px: &[u8], quality: u8) {
    let mut out = vec![];
    JpegEncoder::new_with_quality(&mut out, quality).encode(px, w as u32, h as u32, ExtendedColorType::Rgb8).unwrap();
    println!("{path} {w}x{h} {} KB", out.len() / 1024);
    std::fs::write(path, out).unwrap();
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let dir = args.first().map_or("data/sahne", |s| s);
    let preview: Option<usize> = args.get(1).and_then(|s| s.parse().ok());
    std::fs::create_dir_all(dir).unwrap();
    let world = World { all: things(), only: None };

    // The whole hideout.
    let wide = preview.unwrap_or(1500);
    let high = wide * 780 / 1000;
    let eye = Eye::new(V(0.0, 10.6, -14.2), V(0.0, 0.35, 0.0), 2.62, (0.0, -0.02));
    let t = std::time::Instant::now();
    let all = render(&world, &eye, (wide, high), if preview.is_some() { 1 } else { 4 });
    println!("sahne {:.1} sn", t.elapsed().as_secs_f32());
    let sum: Vec<u8> = all.iter().flat_map(|l| {
        let c = l.iter().enumerate().fold(V::default(), |s, (i, c)| s + *c * if i == 0 { 1.0 } else { 0.8 });
        [shown(c.0), shown(c.1), shown(c.2)]
    }).collect();
    image::save_buffer(format!("{dir}/onizleme.png"), &sum, wide as u32, high as u32, image::ColorType::Rgb8).unwrap();
    if preview.is_none() {
        // Each layer cut down to the part its light reaches.
        let mut index = vec![];
        for i in 0..=THINGS {
            let bright = |x: usize, y: usize| {
                let c = all[y * wide + x][i];
                c.0.max(c.1).max(c.2) > 0.004
            };
            let (mut x0, mut y0, mut x1, mut y1) = (wide, high, 0, 0);
            for y in 0..high {
                for x in 0..wide {
                    if i == 0 || bright(x, y) {
                        (x0, y0, x1, y1) = (x0.min(x), y0.min(y), x1.max(x + 1), y1.max(y + 1));
                    }
                }
            }
            let px: Vec<u8> = (y0..y1).flat_map(|y| (x0..x1).map(move |x| (x, y))).flat_map(|(x, y)| {
                let c = all[y * wide + x][i];
                [code(c.0), code(c.1), code(c.2)]
            }).collect();
            let name = if i == 0 { "ay" } else { world.all[i - 1].name };
            save(&format!("{dir}/{name}.jpg"), x1 - x0, y1 - y0, &px, if i == 0 { 86 } else { 80 });
            // Foot and head of the thing on the picture, for labels and pressing: 0 to 1.
            let spot = |v: V| {
                let (x, y) = eye.see(v);
                [(x * high as f32 / wide as f32 + 1.0) / 2.0, (1.0 - y) / 2.0]
            };
            let (at, foot, head) = match i {
                0 => ([0.5, 0.5], [0.5, 1.0], [0.5, 0.0]),
                _ => {
                    let t = &world.all[i - 1];
                    (spot(t.at + V(0.0, t.up * 0.8, 0.0)), spot(t.at + V(0.0, 0.0, -t.size * 0.55)), spot(t.at + V(0.0, t.up + t.size * 0.55, 0.0)))
                }
            };
            let r = if i == 0 { 0.0 } else { world.all[i - 1].size / 14.0 * 0.62 };
            index.push(format!("    (\"{name}\", {x0}, {y0}, [{:.4}, {:.4}], {:.4}, {:.4}, {r:.4}),", at[0], at[1], foot[1], head[1]));
        }
        std::fs::write(
            format!("{dir}/yerler.rs"),
            format!("// `cargo run --release --example sahne` yazar: ad, katmanın sol üstü, nesnenin ortası, ayağı, tepesi, yarıçapı.\n&[\n{}\n]\n", index.join("\n")),
        )
        .unwrap();
    }

    // A close look at every thing, for the head of its page: the thing right, darkness left.
    let (w, h) = if preview.is_some() { (580, 130) } else { (1160, 260) };
    for (i, t) in world.all.iter().enumerate() {
        let mid = t.at + V(0.0, t.up * 0.86, 0.0);
        let zoom = 6.5;
        let from = mid + V(-0.30, 0.44, -0.85).unit() * (zoom * t.size / 1.02);
        let eye = Eye::new(from, mid, zoom, (3.05, 0.0));
        let world = World { all: things(), only: Some(i) };
        let px = render(&world, &eye, (w, h), if preview.is_some() { 1 } else { 4 });
        let rgb: Vec<u8> = px.iter().enumerate().flat_map(|(k, l)| {
            let u = (k % w) as f32 / w as f32;
            let mask = ((u - 0.42) / 0.34).clamp(0.0, 1.0);
            let mask = mask * mask * (3.0 - 2.0 * mask);
            let c = l.iter().enumerate().fold(V::default(), |s, (n, c)| s + *c * if n == 0 { 1.2 } else { 1.25 });
            [c.0, c.1, c.2].map(|v| shown(v * mask))
        }).collect();
        save(&format!("{dir}/bas-{}.jpg", t.name), w, h, &rgb, 84);
    }
    println!("toplam {:.1} sn", t.elapsed().as_secs_f32());
}
