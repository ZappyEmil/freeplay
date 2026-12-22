//! Draws egui's triangles with the CPU.
//!
//! Freeplay exists to leave room for a game, so it should not take video memory itself. The
//! window changes about once a second and is mostly flat shapes and text, which a CPU handles in
//! a few milliseconds. The canvas is split into bands, and only bands whose content changed since
//! the last frame are drawn again.

use std::collections::HashMap;
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};

use egui::epaint::{ClippedPrimitive, ImageData, Mesh, Primitive, Vertex, textures::TextureFilter};
use egui::{Color32, TextureId, TexturesDelta};

const BAND: usize = 32;

struct Texture {
    w: usize,
    h: usize,
    px: Vec<Color32>,
    linear: bool,
}

/// One rectangle or triangle to draw, pointing into the mesh it came from.
#[derive(Clone, Copy)]
struct Item {
    prim: u32,
    first: u32,
    kind: Kind,
}

#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Triangle,
    /// Two triangles forming an upright rectangle in a single colour. Text and boxes are these.
    Rect,
    Clear,
}

#[derive(Default)]
pub struct Canvas {
    pub w: usize,
    pub h: usize,
    /// 0x00RRGGBB, top row first.
    pub px: Vec<u32>,
    bands: Vec<u64>,
    textures: HashMap<TextureId, Texture>,
}

#[derive(Clone, Copy)]
struct Clip {
    x0: i32,
    y0: i32,
    x1: i32,
    y1: i32,
}

impl Canvas {
    pub fn resize(&mut self, w: usize, h: usize) {
        if (self.w, self.h) != (w, h) {
            (self.w, self.h) = (w, h);
            self.px = vec![0; w * h];
            self.bands = vec![0; h.div_ceil(BAND)];
        }
    }

    pub fn load(&mut self, delta: &TexturesDelta) {
        for (id, changes) in &delta.set {
            for d in changes {
                let ImageData::Color(img) = &d.image;
                let [w, h] = img.resolution();
                match (d.pos, self.textures.get_mut(id)) {
                    (Some([x, y]), Some(t)) => {
                        for row in 0..h.min(t.h.saturating_sub(y)) {
                            let n = w.min(t.w.saturating_sub(x));
                            t.px[(y + row) * t.w + x..][..n].copy_from_slice(&img.pixels()[row * w..][..n]);
                        }
                    }
                    _ => {
                        let linear = d.options.magnification == TextureFilter::Linear;
                        self.textures.insert(*id, Texture { w, h, px: img.pixels().to_vec(), linear });
                    }
                }
            }
        }
    }

    /// Last step of a frame: textures may still be in use until it is drawn.
    pub fn unload(&mut self, delta: &mut TexturesDelta) {
        for id in &delta.free {
            self.textures.remove(id);
        }
        delta.clear();
    }

    /// Draws a frame. Returns the changed rows as (first, count) runs.
    pub fn paint(&mut self, prims: &[ClippedPrimitive], ppp: f32, back: Color32) -> Vec<(usize, usize)> {
        if self.w == 0 || self.h == 0 {
            return vec![];
        }
        let n = self.bands.len();
        let mut bins: Vec<Vec<Item>> = vec![vec![]; n];
        let mut hash = vec![0x9E37_79B9_7F4A_7C15u64; n];
        let mut clips = Vec::with_capacity(prims.len());
        for (pi, p) in prims.iter().enumerate() {
            let c = Clip {
                x0: ((p.clip_rect.min.x * ppp).round() as i32).clamp(0, self.w as i32),
                y0: ((p.clip_rect.min.y * ppp).round() as i32).clamp(0, self.h as i32),
                x1: ((p.clip_rect.max.x * ppp).round() as i32).clamp(0, self.w as i32),
                y1: ((p.clip_rect.max.y * ppp).round() as i32).clamp(0, self.h as i32),
            };
            clips.push(c);
            if c.x0 >= c.x1 || c.y0 >= c.y1 {
                continue;
            }
            let seed = mix(mix(c.x0 as u64 | (c.x1 as u64) << 32, c.y0 as u64), c.y1 as u64);
            let mut add = |item: Item, lo: f32, hi: f32, h: u64| {
                let a = ((lo * ppp).floor() as i32).max(c.y0);
                let b = ((hi * ppp).ceil() as i32).min(c.y1);
                if a < b {
                    for k in a as usize / BAND..=(b as usize - 1) / BAND {
                        bins[k].push(item);
                        hash[k] = mix(hash[k], h);
                    }
                }
            };
            match &p.primitive {
                Primitive::Mesh(m) => {
                    let tex = match m.texture_id {
                        TextureId::Managed(i) => i,
                        TextureId::User(i) => i | 1 << 63,
                    };
                    let mut i = 0;
                    while i + 3 <= m.indices.len() {
                        let quad = as_rect(m, i);
                        let len = if quad { 6 } else { 3 };
                        let (mut lo, mut hi, mut h) = (f32::MAX, f32::MIN, mix(seed, tex));
                        for k in &m.indices[i..i + len] {
                            let v = &m.vertices[*k as usize];
                            lo = lo.min(v.pos.y);
                            hi = hi.max(v.pos.y);
                            h = mix(h, v.pos.x.to_bits() as u64 | (v.pos.y.to_bits() as u64) << 32);
                            h = mix(h, v.uv.x.to_bits() as u64 | (v.uv.y.to_bits() as u64) << 32);
                            h = mix(h, u32::from_le_bytes(v.color.to_array()) as u64);
                        }
                        let kind = if quad { Kind::Rect } else { Kind::Triangle };
                        add(Item { prim: pi as u32, first: i as u32, kind }, lo, hi, h);
                        i += len;
                    }
                }
                Primitive::Clear(r) => {
                    add(Item { prim: pi as u32, first: 0, kind: Kind::Clear }, r.min.y, r.max.y, mix(seed, 1));
                }
                Primitive::Callback(_) => {}
            }
        }
        let dirty: Vec<usize> = (0..n).filter(|k| hash[*k] != self.bands[*k]).collect();
        self.bands = hash;
        if dirty.is_empty() {
            return vec![];
        }

        let (w, textures) = (self.w, &self.textures);
        let back = pack(back);
        let mut jobs: Vec<Option<&mut [u32]>> = self.px.chunks_mut(w * BAND).map(Some).collect();
        let work: Vec<(usize, Mutex<Option<&mut [u32]>>)> = dirty.iter().map(|k| (*k, Mutex::new(jobs[*k].take()))).collect();
        let next = AtomicUsize::new(0);
        let run = || {
            while let Some((k, slot)) = work.get(next.fetch_add(1, Relaxed)) {
                let rows = slot.lock().unwrap().take().unwrap();
                rows.fill(back);
                let mut band = Band { px: rows, w, top: (k * BAND) as i32 };
                for it in &bins[*k] {
                    band.draw(it, &prims[it.prim as usize].primitive, clips[it.prim as usize], ppp, textures);
                }
            }
        };
        // The once-a-second update touches a few bands. Starting threads costs more than drawing those,
        // so they are only used when most of the window changes.
        let threads = if dirty.len() < 14 { 1 } else { std::thread::available_parallelism().map_or(2, |n| n.get() / 2).clamp(1, 6) };
        std::thread::scope(|s| {
            for _ in 1..threads {
                s.spawn(run);
            }
            run();
        });

        let mut out: Vec<(usize, usize)> = vec![];
        for k in dirty {
            let (y, h) = (k * BAND, BAND.min(self.h - k * BAND));
            match out.last_mut() {
                Some(l) if l.0 + l.1 == y => l.1 += h,
                _ => out.push((y, h)),
            }
        }
        out
    }

    pub fn rgba(&self) -> Vec<u8> {
        self.px.iter().flat_map(|p| [(p >> 16) as u8, (p >> 8) as u8, *p as u8, 255]).collect()
    }
}

fn mix(h: u64, v: u64) -> u64 {
    let x = (h ^ v).wrapping_mul(0x9E37_79B9_7F4A_7C15);
    x ^ x >> 29
}

fn pack(c: Color32) -> u32 {
    (c.r() as u32) << 16 | (c.g() as u32) << 8 | c.b() as u32
}

/// `src` is premultiplied. Blending happens in gamma space, as egui expects.
#[inline(always)]
fn blend(dst: &mut u32, src: [u32; 4]) {
    let [r, g, b, a] = src;
    if a == 255 {
        *dst = r << 16 | g << 8 | b;
        return;
    }
    let k = 255 - a;
    let rb = (*dst & 0x00FF_00FF) * k + 0x0080_0080;
    let rb = (rb + ((rb >> 8) & 0x00FF_00FF)) >> 8 & 0x00FF_00FF;
    let gg = (*dst >> 8 & 0xFF) * k + 0x80;
    let gg = (gg + (gg >> 8)) >> 8;
    let (r, g, b) = ((rb >> 16) + r, gg + g, (rb & 0xFF) + b);
    *dst = r.min(255) << 16 | g.min(255) << 8 | b.min(255);
}

#[inline(always)]
fn times(a: Color32, b: [u32; 4]) -> [u32; 4] {
    let f = |x: u8, y: u32| (x as u32 * y + 127) / 255;
    [f(a.r(), b[0]), f(a.g(), b[1]), f(a.b(), b[2]), f(a.a(), b[3])]
}

fn rgba(c: Color32) -> [u32; 4] {
    c.to_array().map(u32::from)
}

/// egui writes rectangles and glyphs as six indices over four corners.
fn as_rect(m: &Mesh, i: usize) -> bool {
    let Some(ix) = m.indices.get(i..i + 6) else { return false };
    let v = |k: usize| &m.vertices[ix[k] as usize];
    // Pattern: a b c, c b d
    if ix[2] != ix[3] || ix[1] != ix[4] {
        return false;
    }
    let (a, b, c, d) = (v(0), v(1), v(2), v(5));
    let upright = a.pos.y == b.pos.y && c.pos.y == d.pos.y && a.pos.x == c.pos.x && b.pos.x == d.pos.x;
    let mapped = a.uv.y == b.uv.y && c.uv.y == d.uv.y && a.uv.x == c.uv.x && b.uv.x == d.uv.x;
    upright && mapped && a.color == b.color && b.color == c.color && c.color == d.color
}

struct Band<'a> {
    px: &'a mut [u32],
    w: usize,
    top: i32,
}

impl Band<'_> {
    fn draw(&mut self, it: &Item, p: &Primitive, clip: Clip, ppp: f32, textures: &HashMap<TextureId, Texture>) {
        let rows = (self.px.len() / self.w) as i32;
        let clip = Clip { y0: clip.y0.max(self.top), y1: clip.y1.min(self.top + rows), ..clip };
        match p {
            Primitive::Mesh(m) => {
                let Some(t) = textures.get(&m.texture_id) else { return };
                let v = |k: u32| &m.vertices[m.indices[(it.first + k) as usize] as usize];
                if it.kind == Kind::Rect {
                    self.rect(v(0), v(5), clip, ppp, t);
                } else {
                    self.triangle([v(0), v(1), v(2)], clip, ppp, t);
                }
            }
            Primitive::Clear(r) => {
                let (x0, x1) = (span(r.min.x * ppp, clip.x0, clip.x1), span(r.max.x * ppp, clip.x0, clip.x1));
                let (y0, y1) = (span(r.min.y * ppp, clip.y0, clip.y1), span(r.max.y * ppp, clip.y0, clip.y1));
                for y in y0..y1 {
                    self.row(y, x0, x1).fill(0);
                }
            }
            Primitive::Callback(_) => {}
        }
    }

    fn row(&mut self, y: i32, x0: i32, x1: i32) -> &mut [u32] {
        let o = (y - self.top) as usize * self.w;
        &mut self.px[o + x0 as usize..o + x1.max(x0) as usize]
    }

    fn rect(&mut self, a: &Vertex, d: &Vertex, clip: Clip, ppp: f32, t: &Texture) {
        let (a, d) = if a.pos.x <= d.pos.x { (a, d) } else { (d, a) };
        let (ya, yd) = (a.pos.y.min(d.pos.y) * ppp, a.pos.y.max(d.pos.y) * ppp);
        let (x0, x1) = (span(a.pos.x * ppp, clip.x0, clip.x1), span(d.pos.x * ppp, clip.x0, clip.x1));
        let (y0, y1) = (span(ya, clip.y0, clip.y1), span(yd, clip.y0, clip.y1));
        if x0 >= x1 || y0 >= y1 {
            return;
        }
        let tint = rgba(a.color);
        if a.uv == d.uv {
            let c = times(t.at(a.uv.x * t.w as f32, a.uv.y * t.h as f32), tint);
            for y in y0..y1 {
                let row = self.row(y, x0, x1);
                if c[3] == 255 {
                    row.fill(c[0] << 16 | c[1] << 8 | c[2]);
                } else if c != [0; 4] {
                    row.iter_mut().for_each(|p| blend(p, c));
                }
            }
            return;
        }
        // Texels per pixel, and the texel under the centre of the first pixel.
        let du = (d.uv.x - a.uv.x) * t.w as f32 / ((d.pos.x - a.pos.x) * ppp);
        let dv = (d.uv.y - a.uv.y) * t.h as f32 / ((d.pos.y - a.pos.y) * ppp);
        let u0 = a.uv.x * t.w as f32 + (x0 as f32 + 0.5 - a.pos.x * ppp) * du;
        let v0 = a.uv.y * t.h as f32 + (y0 as f32 + 0.5 - a.pos.y * ppp) * dv;
        let exact = !t.linear || (du - 1.0).abs() < 0.02 && (dv - 1.0).abs() < 0.02;
        for y in y0..y1 {
            let v = v0 + (y - y0) as f32 * dv;
            let row = self.row(y, x0, x1);
            for (i, p) in row.iter_mut().enumerate() {
                let u = u0 + i as f32 * du;
                let s = if exact { t.at(u, v) } else { t.smooth(u, v, du.abs().max(dv.abs())) };
                if s != Color32::TRANSPARENT {
                    blend(p, times(s, tint));
                }
            }
        }
    }

    fn triangle(&mut self, v: [&Vertex; 3], clip: Clip, ppp: f32, t: &Texture) {
        let p = v.map(|v| [v.pos.x * ppp, v.pos.y * ppp]);
        let det = (p[1][0] - p[0][0]) * (p[2][1] - p[0][1]) - (p[2][0] - p[0][0]) * (p[1][1] - p[0][1]);
        if det.abs() < 1e-6 || !det.is_finite() {
            return;
        }
        let lo = p[0][1].min(p[1][1]).min(p[2][1]);
        let hi = p[0][1].max(p[1][1]).max(p[2][1]);
        let (y0, y1) = (span(lo, clip.y0, clip.y1), span(hi, clip.y0, clip.y1));
        let same = v[0].uv == v[1].uv && v[1].uv == v[2].uv;
        let texel = rgba(t.at(v[0].uv.x * t.w as f32, v[0].uv.y * t.h as f32));
        let flat = v[0].color == v[1].color && v[1].color == v[2].color;
        // Each value is a plane over the pixels: value at the first corner plus a slope per axis.
        let plane = |a: f32, b: f32, c: f32| {
            let dx = ((b - a) * (p[2][1] - p[0][1]) - (c - a) * (p[1][1] - p[0][1])) / det;
            let dy = ((c - a) * (p[1][0] - p[0][0]) - (b - a) * (p[2][0] - p[0][0])) / det;
            (a, dx, dy)
        };
        let col = v.map(|v| v.color.to_array().map(f32::from));
        let ch: [(f32, f32, f32); 4] = std::array::from_fn(|i| plane(col[0][i], col[1][i], col[2][i]));
        let uu = plane(v[0].uv.x, v[1].uv.x, v[2].uv.x);
        let vv = plane(v[0].uv.y, v[1].uv.y, v[2].uv.y);
        let solid = flat.then(|| rgba(v[0].color));
        for y in y0..y1 {
            let yc = y as f32 + 0.5;
            let (mut l, mut r) = (f32::MAX, f32::MIN);
            for (a, b) in [(0, 1), (1, 2), (2, 0)] {
                // Always from the upper corner, so neighbours sharing an edge agree on every pixel.
                let (a, b) = if (p[a][1], p[a][0]) <= (p[b][1], p[b][0]) { (p[a], p[b]) } else { (p[b], p[a]) };
                if a[1] <= yc && yc < b[1] {
                    let x = a[0] + (b[0] - a[0]) * ((yc - a[1]) / (b[1] - a[1]));
                    l = l.min(x);
                    r = r.max(x);
                }
            }
            if l > r {
                continue;
            }
            let (x0, x1) = (span(l, clip.x0, clip.x1), span(r, clip.x0, clip.x1));
            if x0 >= x1 {
                continue;
            }
            let (ox, oy) = (x0 as f32 + 0.5 - p[0][0], yc - p[0][1]);
            let row = self.row(y, x0, x1);
            if let (true, Some(c)) = (same, solid) {
                let c = if texel == [255; 4] { c } else { times(Color32::from_rgba_premultiplied(texel[0] as u8, texel[1] as u8, texel[2] as u8, texel[3] as u8), c) };
                row.iter_mut().for_each(|p| blend(p, c));
                continue;
            }
            for (i, px) in row.iter_mut().enumerate() {
                let x = ox + i as f32;
                let at = |k: (f32, f32, f32)| k.0 + x * k.1 + oy * k.2;
                let c = ch.map(|k| (at(k) + 0.5).clamp(0.0, 255.0) as u32);
                if same {
                    blend(px, c);
                } else {
                    let s = t.smooth(at(uu) * t.w as f32, at(vv) * t.h as f32, 1.0);
                    blend(px, times(s, c));
                }
            }
        }
    }
}

/// First pixel whose centre is at or after `v`, kept inside the clip range.
#[inline]
fn span(v: f32, lo: i32, hi: i32) -> i32 {
    ((v - 0.5).ceil() as i32).clamp(lo, hi.max(lo))
}

impl Texture {
    #[inline(always)]
    fn at(&self, u: f32, v: f32) -> Color32 {
        let x = (u.max(0.0) as usize).min(self.w - 1);
        let y = (v.max(0.0) as usize).min(self.h - 1);
        self.px[y * self.w + x]
    }

    /// Bilinear when enlarging. When shrinking, averages the texels a pixel covers.
    fn smooth(&self, u: f32, v: f32, step: f32) -> Color32 {
        let n = (step.ceil() as i32).clamp(1, 8);
        let mut sum = [0.0f32; 4];
        for j in 0..n {
            for i in 0..n {
                let o = |k: i32| ((k as f32 + 0.5) / n as f32 - 0.5) * if n > 1 { step } else { 0.0 };
                let (x, y) = (u + o(i) - 0.5, v + o(j) - 0.5);
                let (fx, fy) = (x - x.floor(), y - y.floor());
                for (dx, dy, k) in [(0.0, 0.0, (1.0 - fx) * (1.0 - fy)), (1.0, 0.0, fx * (1.0 - fy)), (0.0, 1.0, (1.0 - fx) * fy), (1.0, 1.0, fx * fy)] {
                    let c = self.at(x.floor() + dx, y.floor() + dy).to_array();
                    for q in 0..4 {
                        sum[q] += c[q] as f32 * k;
                    }
                }
            }
        }
        let k = 1.0 / (n * n) as f32;
        let [r, g, b, a] = sum.map(|s| (s * k + 0.5).min(255.0) as u8);
        Color32::from_rgba_premultiplied(r, g, b, a)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{Rect, pos2};

    fn canvas(w: usize, h: usize) -> Canvas {
        let mut c = Canvas::default();
        c.resize(w, h);
        c.textures.insert(TextureId::default(), Texture { w: 1, h: 1, px: vec![Color32::WHITE], linear: true });
        c
    }
    fn prim(m: Mesh, r: Rect) -> ClippedPrimitive {
        ClippedPrimitive { clip_rect: r, primitive: Primitive::Mesh(m) }
    }
    fn tri(p: [[f32; 2]; 3], c: Color32) -> Mesh {
        let mut m = Mesh::default();
        for v in p {
            m.colored_vertex(pos2(v[0], v[1]), c);
        }
        m.add_triangle(0, 1, 2);
        m
    }

    #[test]
    fn neighbouring_triangles_neither_overlap_nor_leave_gaps() {
        // Half-transparent, so a pixel drawn twice or not at all shows up.
        let c = Color32::from_rgba_premultiplied(100, 0, 0, 128);
        let (a, b, d, e) = ([1.3, 0.7], [57.9, 4.2], [3.1, 60.6], [61.0, 58.8]);
        let mut m = tri([a, b, d], c);
        m.append(tri([b, e, d], c));
        let mut k = canvas(64, 64);
        k.paint(&[prim(m, Rect::EVERYTHING)], 1.0, Color32::BLACK);
        let inside: Vec<u32> = (10..50).flat_map(|y| (10..50).map(move |x| (x, y))).map(|(x, y)| k.px[y * 64 + x]).collect();
        assert!(inside.iter().all(|p| *p == inside[0] && *p == 100 << 16), "{:x?}", &inside[..4]);
    }

    #[test]
    fn rectangles_respect_clip_and_scale() {
        let mut m = Mesh::default();
        m.add_colored_rect(Rect::from_min_max(pos2(2.0, 2.0), pos2(20.0, 20.0)), Color32::WHITE);
        let mut k = canvas(64, 64);
        k.paint(&[prim(m, Rect::from_min_max(pos2(4.0, 4.0), pos2(10.0, 12.0)))], 2.0, Color32::BLACK);
        assert_eq!(k.px.iter().filter(|p| **p == 0xFFFFFF).count(), 12 * 16);
        assert_eq!(k.px[8 * 64 + 8], 0xFFFFFF);
        assert_eq!(k.px[7 * 64 + 8], 0);
    }

    #[test]
    fn only_changed_bands_are_drawn() {
        let r = |y: f32| {
            let mut m = Mesh::default();
            m.add_colored_rect(Rect::from_min_max(pos2(0.0, y), pos2(9.0, y + 5.0)), Color32::WHITE);
            prim(m, Rect::EVERYTHING)
        };
        let mut k = canvas(32, BAND * 4);
        assert_eq!(k.paint(&[r(0.0), r(100.0)], 1.0, Color32::BLACK), vec![(0, BAND * 4)]);
        assert!(k.paint(&[r(0.0), r(100.0)], 1.0, Color32::BLACK).is_empty());
        assert_eq!(k.paint(&[r(0.0), r(101.0)], 1.0, Color32::BLACK), vec![(BAND * 3, BAND)]);
    }

    #[test]
    fn odd_shapes_do_not_panic() {
        let mut k = canvas(16, 16);
        let huge = tri([[-1e9, -1e9], [1e9, 3.0], [4.0, 1e9]], Color32::RED);
        let flat = tri([[1.0, 1.0], [5.0, 5.0], [9.0, 9.0]], Color32::RED);
        let nan = tri([[f32::NAN, 1.0], [5.0, 5.0], [9.0, 2.0]], Color32::RED);
        k.paint(&[prim(huge, Rect::EVERYTHING), prim(flat, Rect::EVERYTHING), prim(nan, Rect::NOTHING)], 1.5, Color32::BLACK);
    }
}
