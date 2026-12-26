//! The part in sight as picture elements: phasors first, colours each time the phase moves.

use egui::{pos2, Color32, ColorImage, Rect, TextureHandle, TextureId, TextureOptions};
use num_complex::Complex64 as C64;
use std::sync::Arc;

use super::cheb::{basis, cheb, P, PP};
use super::work::{Carrier, Patch, View};

/// Most picture elements of one slice.
const MOST: f64 = 1.6e6;
/// Cells a side in the search for the part in sight.
const CELLS: usize = 8;

/// How phasors become colours; the list runs from the lowest value to the highest.
#[derive(Clone, Copy, Debug)]
pub enum Tone<'a> {
    /// Re(p·e^(jφ)) from −`top` to `top`; `phase` φ in radians.
    Wave {
        lut: &'a [Color32],
        top: f64,
        phase: f64,
    },
    /// |p| from 0 to `top`.
    Size { lut: &'a [Color32], top: f64 },
    /// |p| from `range` decibels below `top` to `top`.
    Level {
        lut: &'a [Color32],
        top: f64,
        range: f64,
    },
}

/// Everything that decides the colours.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Stamp {
    kind: u8,
    numbers: [f64; 2],
    lut: u64,
}

impl Tone<'_> {
    fn stamp(&self) -> Stamp {
        let (kind, numbers, lut) = match *self {
            Tone::Wave { lut, top, phase } => (0, [top, phase], lut),
            Tone::Size { lut, top } => (1, [top, 0.0], lut),
            Tone::Level { lut, top, range } => (2, [top, range], lut),
        };
        // FNV-1a over the colours
        let lut = lut.iter().fold(0xcbf2_9ce4_8422_2325, |h: u64, c| {
            (h ^ u64::from(u32::from_le_bytes(c.to_array()))).wrapping_mul(0x0100_0000_01b3)
        });
        Stamp { kind, numbers, lut }
    }
}

/// Columns and rows, half open.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Area {
    x: [usize; 2],
    y: [usize; 2],
}

impl Area {
    fn join(self, o: Area) -> Area {
        Area {
            x: [self.x[0].min(o.x[0]), self.x[1].max(o.x[1])],
            y: [self.y[0].min(o.y[0]), self.y[1].max(o.y[1])],
        }
    }

    fn is_empty(&self) -> bool {
        self.x[0] >= self.x[1] || self.y[0] >= self.y[1]
    }
}

#[derive(Default)]
pub struct Canvas {
    /// Part of the rectangle covered: u0, v0, u1, v1.
    window: [f64; 4],
    /// Width and height in picture elements.
    size: [usize; 2],
    re: Vec<f32>,
    im: Vec<f32>,
    /// Opacity; empty while nothing is hidden.
    mask: Vec<u8>,
    /// Changed since the last colouring.
    dirty: Option<Area>,
    fitted: Option<(View, Patch)>,
    texture: Option<TextureHandle>,
    painted: Option<Stamp>,
    /// Reused once uploaded.
    image: Arc<ColorImage>,
}

impl Canvas {
    pub fn texture(&self) -> Option<TextureId> {
        self.painted?;
        self.texture.as_ref().map(|t| t.id())
    }

    /// Another picture comes.
    pub fn stale(&mut self) {
        self.fitted = None;
        self.mask.clear();
    }

    /// Cover what is in sight as densely as the screen; true if all must be drawn again.
    pub fn fit(&mut self, view: &View, patch: &Patch, most_side: usize) -> bool {
        if self.fitted == Some((*view, *patch)) {
            return false;
        }
        self.fitted = Some((*view, *patch));
        let Some((seen, dense)) = in_sight(view, patch) else {
            return false;
        };
        let have = [0, 1].map(|k| {
            let span = self.window[k + 2] - self.window[k];
            self.size[k] as f64 / span.max(1e-30)
        });
        let covers = (0..2).all(|k| self.window[k] <= seen[k] && self.window[k + 2] >= seen[k + 2]);
        let whole = self.window == [0.0, 0.0, 1.0, 1.0];
        let area = |w: &[f64; 4]| (w[2] - w[0]) * (w[3] - w[1]);
        let roomy = !whole && area(&self.window) > 6.0 * area(&seen);
        // the cap may ask for less than the screen has
        let window = pad(seen);
        let size = texels(&window, dense, most_side);
        let want = [0, 1].map(|k| size[k] as f64 / (window[k + 2] - window[k]));
        let near = (0..2).all(|k| (0.8..1.6).contains(&(have[k] / want[k])));
        if covers && near && !roomy && self.size[0] > 0 {
            return false;
        }
        self.window = window;
        self.size = size;
        let n = size[0] * size[1];
        self.re.clear();
        self.re.resize(n, 0.0);
        self.im.clear();
        self.im.resize(n, 0.0);
        self.mask.clear();
        self.dirty = None;
        true
    }

    /// Picture elements whose centres lie in `span`.
    fn area(&self, span: [f64; 4]) -> Option<Area> {
        let edge = |k: usize, x: f64| {
            let w = self.window[k + 2] - self.window[k];
            let at = (x - self.window[k]) / w * self.size[k] as f64 - 0.5;
            (at.ceil().max(0.0) as usize).min(self.size[k])
        };
        let a = Area {
            x: [edge(0, span[0]), edge(0, span[2])],
            y: [edge(1, span[1]), edge(1, span[3])],
        };
        (!a.is_empty()).then_some(a)
    }

    /// Place of a picture element's centre inside `span`, 0…1; `shift` 0.5 is the centre.
    fn inner(&self, k: usize, span: &[f64; 4], i: usize, shift: f64) -> f64 {
        let w = self.window[k + 2] - self.window[k];
        let x = self.window[k] + (i as f64 + shift) / self.size[k] as f64 * w;
        (x - span[k]) / (span[k + 2] - span[k])
    }

    fn touch(&mut self, a: Area) {
        self.dirty = Some(self.dirty.map_or(a, |d| d.join(a)));
    }

    /// Evaluate a tile's polynomial at its picture elements; if `some`, only where `on(u, v)`.
    pub fn tile(
        &mut self,
        span: [f64; 4],
        v: &[C64; PP],
        on: impl Fn(f64, f64) -> bool,
        some: bool,
    ) {
        let Some(a) = self.area(span) else {
            return;
        };
        let w = a.x[1] - a.x[0];
        // across first, for the nine rows of points
        let mut re = vec![0.0f32; P * w];
        let mut im = vec![0.0f32; P * w];
        for c in 0..w {
            let b = basis(self.inner(0, &span, a.x[0] + c, 0.5));
            for r in 0..P {
                let (mut x, mut y) = (0.0, 0.0);
                for (b, v) in b.iter().zip(&v[r * P..]) {
                    x += b * v.re as f32;
                    y += b * v.im as f32;
                }
                re[r * w + c] = x;
                im[r * w + c] = y;
            }
        }
        let columns: Vec<f64> = (0..w)
            .map(|c| self.inner(0, &span, a.x[0] + c, 0.5))
            .collect();
        let mut line = vec![0.0f32; w];
        for y in a.y[0]..a.y[1] {
            let t = self.inner(1, &span, y, 0.5);
            let b = basis(t);
            let at = y * self.size[0] + a.x[0];
            for (from, to) in [(&re, &mut self.re), (&im, &mut self.im)] {
                let r: [&[f32]; P] = std::array::from_fn(|k| &from[k * w..(k + 1) * w]);
                let to = &mut to[at..at + w];
                let out = if some { &mut line[..] } else { &mut *to };
                for (x, t) in out.iter_mut().enumerate() {
                    // written out: one pass over the row
                    let low = b[0] * r[0][x] + b[1] * r[1][x] + b[2] * r[2][x] + b[3] * r[3][x];
                    let high = b[4] * r[4][x] + b[5] * r[5][x] + b[6] * r[6][x] + b[7] * r[7][x];
                    *t = low + high + b[8] * r[8][x];
                }
                if some {
                    for ((to, new), u) in to.iter_mut().zip(&line).zip(&columns) {
                        if on(*u, t) {
                            *to = *new;
                        }
                    }
                }
            }
        }
        self.touch(a);
    }

    /// Put the carrier back: times e^(−jkr).
    pub fn modulate(&mut self, span: [f64; 4], patch: &Patch, c: &Carrier) {
        let Some(a) = self.area(span) else {
            return;
        };
        let (win, size) = (self.window, self.size);
        let at =
            |k: usize, i: usize| win[k] + (i as f64 + 0.5) / size[k] as f64 * (win[k + 2] - win[k]);
        let u = [at(0, a.x[0]), at(0, a.x[0] + 1)];
        for y in a.y[0]..a.y[1] {
            // in wavelengths: r² = c0 + c1·n + c2·n² along the row
            let v = at(1, y);
            let p = patch.at(u[0], v);
            let q = patch.at(u[1], v);
            let d: [f64; 3] = std::array::from_fn(|k| (p[k] - c.centre[k]) * c.turns);
            let e: [f64; 3] = std::array::from_fn(|k| (q[k] - p[k]) * c.turns);
            let dot = |a: &[f64; 3], b: &[f64; 3]| (a[0] * b[0] + a[1] * b[1] + a[2] * b[2]) as f32;
            let (c0, c1, c2) = (dot(&d, &d), 2.0 * dot(&d, &e), dot(&e, &e));
            let row = y * self.size[0] + a.x[0]..y * self.size[0] + a.x[1];
            let (re, im) = (&mut self.re[row.clone()], &mut self.im[row]);
            for (n, (x, y)) in re.iter_mut().zip(im).enumerate() {
                let n = n as i32 as f32;
                let r = (c0 + n * (c1 + n * c2)).max(0.0).sqrt();
                let [cos, sin] = turn(r);
                (*x, *y) = (*x * cos + *y * sin, *y * cos - *x * sin);
            }
        }
    }

    pub fn clear_mask(&mut self, span: [f64; 4]) {
        if !self.mask.is_empty() {
            self.each(span, |_, _| 255);
        }
    }

    pub fn hide(&mut self, span: [f64; 4]) {
        self.each(span, |_, _| 0);
    }

    fn each(&mut self, span: [f64; 4], f: impl Fn(usize, usize) -> u8) {
        let Some(a) = self.area(span) else {
            return;
        };
        self.mask.resize(self.size[0] * self.size[1], 255);
        for y in a.y[0]..a.y[1] {
            let row = &mut self.mask[y * self.size[0]..][a.x[0]..a.x[1]];
            for (x, m) in row.iter_mut().enumerate() {
                *m = f(a.x[0] + x, y);
            }
        }
        self.touch(a);
    }

    /// Hide what `inside(u, v)` says, its edge smoothed over one picture element.
    pub fn cut(&mut self, span: [f64; 4], inside: impl Fn(f64, f64) -> bool) {
        let Some(a) = self.area(span) else {
            return;
        };
        let (win, size) = (self.window, self.size);
        let at = |k: usize, x: f64| win[k] + x / size[k] as f64 * (win[k + 2] - win[k]);
        let hit = |x: f64, y: f64| inside(at(0, x), at(1, y));
        // corners first; only where they differ look closer
        let w = a.x[1] - a.x[0] + 1;
        let row = |y: usize| -> Vec<bool> {
            (0..w).map(|x| hit((a.x[0] + x) as f64, y as f64)).collect()
        };
        let mut rows = Vec::with_capacity(a.y[1] - a.y[0] + 1);
        rows.extend((a.y[0]..=a.y[1]).map(row));
        self.each(span, |x, y| {
            let (c, r) = (x - a.x[0], y - a.y[0]);
            let n = [
                rows[r][c],
                rows[r][c + 1],
                rows[r + 1][c],
                rows[r + 1][c + 1],
            ]
            .iter()
            .filter(|h| **h)
            .count();
            match n {
                0 => 255,
                4 => 0,
                _ => {
                    let part = |k: usize| (k as f64 + 0.5) / 4.0;
                    let free = (0..16)
                        .filter(|k| !hit(x as f64 + part(k % 4), y as f64 + part(k / 4)))
                        .count();
                    (free * 255 / 16) as u8
                }
            }
        });
    }

    /// Hide around the points without a value.
    pub fn cut_by_points(&mut self, span: [f64; 4], known: u128) {
        let t = &cheb().t;
        let cell = |x: f64| {
            let k = t[1..P - 1].iter().filter(|t| **t <= x).count();
            (k, ((x - t[k]) / (t[k + 1] - t[k])).clamp(0.0, 1.0))
        };
        let on = |a: usize, b: usize| (known >> (b * P + a) & 1) as f64;
        let Some(a) = self.area(span) else {
            return;
        };
        let across: Vec<_> = (a.x[0]..a.x[1])
            .map(|x| cell(self.inner(0, &span, x, 0.5)))
            .collect();
        let up: Vec<_> = (a.y[0]..a.y[1])
            .map(|y| cell(self.inner(1, &span, y, 0.5)))
            .collect();
        // one picture element wide, however far apart the points are
        let sharp = (0.125 * (a.x[1] - a.x[0]) as f64).max(1.0);
        self.each(span, |x, y| {
            let ((i, f), (j, g)) = (across[x - a.x[0]], up[y - a.y[0]]);
            let low = on(i, j) * (1.0 - f) + on(i + 1, j) * f;
            let high = on(i, j + 1) * (1.0 - f) + on(i + 1, j + 1) * f;
            let v = low * (1.0 - g) + high * g;
            (255.0 * ((v - 0.5) * sharp + 0.5).clamp(0.0, 1.0)) as u8
        });
    }

    /// Colour what has changed and hand it to the graphics card.
    pub fn paint(&mut self, ctx: &egui::Context, name: &str, tone: &Tone) {
        let [w, h] = self.size;
        if w * h == 0 {
            return;
        }
        let stamp = tone.stamp();
        let all = Area {
            x: [0, w],
            y: [0, h],
        };
        let fits = self.texture.as_ref().is_some_and(|t| t.size() == self.size);
        let same = self.painted == Some(stamp) && fits;
        let area = match self.dirty {
            None if same => return,
            Some(d) if same => d,
            _ => all,
        };
        let options = TextureOptions::LINEAR;
        // last upload done: the same buffer again
        let mut img = std::mem::take(&mut self.image);
        if Arc::get_mut(&mut img).is_none() {
            img = Arc::default();
        }
        if let Some(img) = Arc::get_mut(&mut img) {
            self.colour(tone, area, img);
        }
        self.image = img.clone();
        match &mut self.texture {
            Some(t) if fits => t.set_partial([area.x[0], area.y[0]], img, options),
            Some(t) => t.set(img, options),
            None => self.texture = Some(ctx.load_texture(name, img, options)),
        }
        self.painted = Some(stamp);
        self.dirty = None;
    }

    fn colour(&self, tone: &Tone, a: Area, out: &mut ColorImage) {
        let (w, h) = (a.x[1] - a.x[0], a.y[1] - a.y[0]);
        out.size = [w, h];
        out.source_size = egui::vec2(w as f32, h as f32);
        out.pixels.clear();
        out.pixels.reserve(w * h);
        let rows = (a.y[0]..a.y[1]).map(|y| {
            let r = y * self.size[0] + a.x[0]..y * self.size[0] + a.x[1];
            (&self.re[r.clone()], &self.im[r])
        });
        match *tone {
            Tone::Wave { lut, top, phase } => {
                let half = 0.5 * (lut.len().max(1) - 1) as f64;
                let (s, c) = phase.sin_cos();
                let k = half / top.max(1e-300);
                let (c, s, mid) = ((c * k) as f32, (s * k) as f32, half as f32 + 0.5);
                for (re, im) in rows {
                    pick(lut, re, im, |x, y| mid + x * c - y * s, &mut out.pixels);
                }
            }
            Tone::Size { lut, top } => {
                let k = ((lut.len().max(1) - 1) as f64 / top.max(1e-300)) as f32;
                for (re, im) in rows {
                    let size = |x: f32, y: f32| 0.5 + k * (x * x + y * y).sqrt();
                    pick(lut, re, im, size, &mut out.pixels);
                }
            }
            Tone::Level { lut, top, range } => {
                let steps = Decibels::new(lut, range);
                let k = (1.0 / top.max(1e-300)) as f32;
                for (re, im) in rows {
                    out.pixels.extend(re.iter().zip(im).map(|(x, y)| {
                        let (x, y) = (x * k, y * k);
                        steps.colour(x * x + y * y)
                    }));
                }
            }
        }
        if !self.mask.is_empty() {
            for (y, row) in out.pixels.chunks_exact_mut(w).enumerate() {
                let m = &self.mask[(a.y[0] + y) * self.size[0] + a.x[0]..][..w];
                for (c, m) in row.iter_mut().zip(m) {
                    if *m == 0 {
                        *c = Color32::TRANSPARENT;
                    } else if *m < 255 {
                        let f = |x: u8| (x as u32 * *m as u32 / 255) as u8;
                        *c = Color32::from_rgba_premultiplied(
                            f(c.r()),
                            f(c.g()),
                            f(c.b()),
                            f(c.a()),
                        );
                    }
                }
            }
        }
    }

    /// The covered piece of `part`: its place in the rectangle and in the texture.
    pub fn part(&self, part: [f64; 4]) -> Option<([f64; 4], Rect)> {
        let w = &self.window;
        let r = [
            w[0].max(part[0]),
            w[1].max(part[1]),
            w[2].min(part[2]),
            w[3].min(part[3]),
        ];
        if r[0] >= r[2] || r[1] >= r[3] {
            return None;
        }
        let uv = |u: f64, v: f64| {
            pos2(
                ((u - w[0]) / (w[2] - w[0])) as f32,
                ((v - w[1]) / (w[3] - w[1])) as f32,
            )
        };
        Some((r, Rect::from_min_max(uv(r[0], r[1]), uv(r[2], r[3]))))
    }

    #[cfg(test)]
    pub fn image(&self) -> &ColorImage {
        &self.image
    }

    pub fn place(&self, u: f32, v: f32) -> [f32; 2] {
        let w = self.window.map(|x| x as f32);
        let part = |x: f32, k: usize| (x - w[k]) / (w[k + 2] - w[k]).max(1e-20);
        [part(u, 0), part(v, 1)]
    }

    pub fn size(&self) -> [usize; 2] {
        self.size
    }
}

/// Cosine and sine of `x` turns, x ≥ 0, to 2e-5; no call, so that four run at once.
#[inline(always)]
fn turn(x: f32) -> [f32; 2] {
    // half the angle, within ±π/2, by its series; then doubled
    let f = x - (x + 0.5) as i32 as f32;
    let h = std::f32::consts::PI * f;
    let q = h * h;
    let s = h
        * (1.0
            - q / 6.0 * (1.0 - q / 20.0 * (1.0 - q / 42.0 * (1.0 - q / 72.0 * (1.0 - q / 110.0)))));
    let c =
        1.0 - q / 2.0 * (1.0 - q / 12.0 * (1.0 - q / 30.0 * (1.0 - q / 56.0 * (1.0 - q / 90.0))));
    [1.0 - 2.0 * s * s, 2.0 * s * c]
}

/// Colours by index; the ends hold for what is beyond.
#[inline]
fn pick(
    lut: &[Color32],
    re: &[f32],
    im: &[f32],
    f: impl Fn(f32, f32) -> f32,
    out: &mut Vec<Color32>,
) {
    let Some(last) = lut.len().checked_sub(1) else {
        return;
    };
    let top = last as f32;
    // the indices in blocks: this part runs four at a time
    let mut at = [0i32; 64];
    for (re, im) in re.chunks(64).zip(im.chunks(64)) {
        for ((i, x), y) in at.iter_mut().zip(re).zip(im) {
            let v = f(*x, *y).clamp(0.0, top);
            *i = v as i32;
        }
        out.extend(at[..re.len()].iter().map(|i| lut[(*i as usize).min(last)]));
    }
}

/// Decibels without a logarithm: the bits of a float are nearly one.
///
/// 128 steps per factor 2 of the power: 0.02 dB each.
struct Decibels {
    base: u32,
    lut: Vec<Color32>,
}

impl Decibels {
    const SHIFT: u32 = 16;

    fn new(lut: &[Color32], range: f64) -> Self {
        let one = 1.0f32.to_bits() >> Self::SHIFT;
        let doublings = range / (10.0 * std::f64::consts::LOG10_2);
        let n = ((doublings.clamp(1.0, 120.0).ceil() as u32) + 1) * (1 << (23 - Self::SHIFT));
        let base = one - n;
        let last = lut.len().max(1) - 1;
        let list = (0..=n)
            .map(|i| {
                let mid = ((base + i) << Self::SHIFT) + (1 << (Self::SHIFT - 1));
                let db = 10.0 * f64::from(f32::from_bits(mid)).log10();
                let x = (1.0 + db / range).clamp(0.0, 1.0) * last as f64;
                lut.get((x + 0.5) as usize).copied().unwrap_or_default()
            })
            .collect();
        Self { base, lut: list }
    }

    #[inline]
    fn colour(&self, power: f32) -> Color32 {
        let i = (power.to_bits() >> Self::SHIFT).saturating_sub(self.base) as usize;
        self.lut[i.min(self.lut.len() - 1)]
    }
}

/// The part of the rectangle in sight, and picture elements per unit of u and v.
fn in_sight(view: &View, patch: &Patch) -> Option<([f64; 4], [f64; 2])> {
    let mut r = [0.0, 0.0, 1.0, 1.0];
    let mut dense = [0.0f64; 2];
    for _ in 0..12 {
        let step = [0, 1].map(|k| (r[k + 2] - r[k]) / CELLS as f64);
        let mut seen: Option<[f64; 4]> = None;
        dense = [0.0; 2];
        for c in 0..CELLS * CELLS {
            let (i, j) = ((c % CELLS) as f64, (c / CELLS) as f64);
            let cell = [
                r[0] + i * step[0],
                r[1] + j * step[1],
                r[0] + (i + 1.0) * step[0],
                r[1] + (j + 1.0) * step[1],
            ];
            let Some(px) = view.size(patch, cell) else {
                continue;
            };
            for k in 0..2 {
                dense[k] = dense[k].max(px[k] as f64 / step[k]);
            }
            seen = Some(seen.map_or(cell, |s| {
                [
                    s[0].min(cell[0]),
                    s[1].min(cell[1]),
                    s[2].max(cell[2]),
                    s[3].max(cell[3]),
                ]
            }));
        }
        let s = seen?;
        let shrunk = (s[2] - s[0]) * (s[3] - s[1]) < 0.9 * (r[2] - r[0]) * (r[3] - r[1]);
        r = s;
        if !shrunk {
            break;
        }
    }
    Some((r, dense))
}

/// Some room for moving about; the whole if most is in sight.
fn pad(r: [f64; 4]) -> [f64; 4] {
    let (w, h) = (r[2] - r[0], r[3] - r[1]);
    if w * h > 0.5 {
        return [0.0, 0.0, 1.0, 1.0];
    }
    [
        (r[0] - 0.15 * w).max(0.0),
        (r[1] - 0.15 * h).max(0.0),
        (r[2] + 0.15 * w).min(1.0),
        (r[3] + 0.15 * h).min(1.0),
    ]
}

fn texels(w: &[f64; 4], dense: [f64; 2], most_side: usize) -> [usize; 2] {
    let side = most_side.max(16) as f64;
    let s = [0, 1].map(|k| (dense[k] * (w[k + 2] - w[k])).clamp(16.0, side));
    let k = (MOST / (s[0] * s[1])).sqrt().min(1.0);
    s.map(|s| (s * k).ceil().max(16.0) as usize)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn turns() {
        for i in 0..5000 {
            let x = i as f32 * 0.00731;
            let [c, s] = turn(x);
            let (t, d) = (x as f64 * std::f64::consts::TAU).sin_cos();
            assert!(
                (c as f64 - d).abs() < 3e-5 && (s as f64 - t).abs() < 3e-5,
                "{x}"
            );
        }
    }

    #[test]
    fn decibels_by_bits() {
        // each colour is its own index
        let lut: Vec<Color32> = (0..=255).map(|i| Color32::from_rgb(i, 0, 0)).collect();
        for range in [20.0, 40.0, 60.0, 100.0] {
            let d = Decibels::new(&lut, range);
            for i in 0..2000 {
                let db = -1.1 * range * i as f64 / 2000.0;
                let got = d.colour(10f64.powf(db / 10.0) as f32).r() as f64;
                let want = 255.0 * (1.0 + db / range).clamp(0.0, 1.0);
                let slack = 0.51 + 255.0 * 0.02 / range;
                assert!((got - want).abs() <= slack, "{range}, {db}: {got}, {want}");
            }
            assert_eq!(d.colour(0.0).r(), 0);
            assert_eq!(d.colour(7.0).r(), 255);
        }
    }
}
