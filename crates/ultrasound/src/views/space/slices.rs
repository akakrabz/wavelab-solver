//! Three crossed pressure maps.

use egui::{Color32, ColorImage, TextureHandle, TextureOptions, Ui};
use lab_ui::scene3d::{Camera, ColourBar};
use lab_ui::theme::mix;
use lab_ui::tiles::{self, Field, Patch, Scale, Tiles};
use lab_ui::Palette;
use sonic_core::C64;
use std::f32::consts::TAU;
use std::sync::Arc;

use super::bounds::Bounds;
use super::stage::{Sheet, Stage};
use super::sum::{len, Adaptive, Detail, Kernel, C, P};

/// What the slices show.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Quantity {
    /// Instantaneous pressure, animated.
    #[default]
    Wave,
    /// Pressure amplitude in dB.
    Level,
}

/// Colour lookup size.
const LUT: usize = 1024;
/// Signed values reach this × peak.
const OVER: f32 = 1.25;
/// Fewest pixels per wavelength for waves.
const FINE: f32 = 4.6;

/// In-plane axes of a normal.
pub fn spans(normal: usize) -> (usize, usize) {
    match normal {
        0 => (1, 2),
        1 => (0, 2),
        _ => (0, 1),
    }
}

/// One plane's sample grid.
#[derive(Clone, Copy, Debug)]
pub struct Plane {
    pub normal: usize,
    at: f32,
    lo: [f32; 2],
    hi: [f32; 2],
    pub n: [usize; 2],
    /// First point in the shared list.
    start: usize,
}

impl Plane {
    fn point(&self, u: f32, v: f32) -> P {
        let (a, b) = spans(self.normal);
        let mut p = [0.0; 3];
        p[self.normal] = self.at;
        p[a] = self.lo[0] + (self.hi[0] - self.lo[0]) * u;
        p[b] = self.lo[1] + (self.hi[1] - self.lo[1]) * v;
        p
    }

    fn size(&self) -> [f32; 2] {
        [self.hi[0] - self.lo[0], self.hi[1] - self.lo[1]]
    }
}

pub type Planes = [Option<Plane>; 3];

/// Planes through the target.
///
/// The model fails touching the faces.
fn planes(b: &Bounds, on: [bool; 3], floor: f64) -> Planes {
    [0, 1, 2].map(|normal| {
        on[normal].then(|| {
            let (u, v) = spans(normal);
            let (mut lo, hi) = (b.lo(), b.hi());
            lo[2] = floor.min(0.05 * b.top);
            Plane {
                normal,
                at: b.cut[normal].clamp(lo[normal], hi[normal]) as f32,
                lo: [lo[u] as f32, lo[v] as f32],
                hi: [hi[u] as f32, hi[v] as f32],
                n: [2, 2],
                start: 0,
            }
        })
    })
}

/// Sample points for a level of detail.
pub fn layout(b: &Bounds, on: [bool; 3], floor: f64, els: usize, d: Detail) -> (Planes, Vec<P>) {
    let n = els.max(1);
    let total = match d {
        Detail::Moving => (320_000 / n).clamp(3500, 9000),
        Detail::Live => (850_000 / n).clamp(7500, 21_000),
        Detail::Still => (6_000_000 / n).clamp(27_000, 90_000),
    } as f32;
    let mut set = planes(b, on, floor);
    // envelopes vary slowest along z
    let slow = |normal: usize| if normal == 2 { 1.0 } else { 1.6 };
    let area: f32 = set
        .iter()
        .flatten()
        .map(|p| p.size()[0] * p.size()[1] / slow(p.normal))
        .sum();
    let h = (area / total).sqrt().max(1e-9);
    let mut pts = Vec::with_capacity(total as usize * 5 / 4);
    for p in set.iter_mut().flatten() {
        let s = p.size();
        p.n = [s[0] / h, s[1] / (h * slow(p.normal))].map(|x| (x as usize + 1).clamp(9, 400));
        p.start = pts.len();
        let [nu, nv] = p.n;
        for j in 0..nv {
            for i in 0..nu {
                pts.push(p.point(i as f32 / (nu - 1) as f32, j as f32 / (nv - 1) as f32));
            }
        }
    }
    (set, pts)
}

/// Pixel grid of one plane.
#[derive(Default)]
struct Sheen {
    size: [usize; 2],
    /// e^(−jk|p|) per pixel.
    carrier: Vec<C>,
    texture: Option<TextureHandle>,
}

#[derive(PartialEq, Clone, Copy)]
struct Shown {
    phase: f32,
    version: u64,
    look: u64,
}

/// Looks that change the colours.
#[derive(Clone, Copy, Debug)]
pub struct Tone {
    pub quantity: Quantity,
    pub opacity: f32,
    pub range_db: f32,
}

#[derive(Default)]
pub struct Slices {
    pub data: Adaptive<Planes>,
    sheen: [Sheen; 3],
    /// Levels below peak, dB, per point.
    db: Vec<f32>,
    lut: Vec<Color32>,
    look: u64,
    version: u64,
    geo: Option<(u64, bool, u32)>,
    painted: Option<Shown>,
    /// Peak that means full scale.
    peak: f32,
    px_per_wave: f32,
    /// Finer maps for when nothing moves, one a plane.
    still: [Tiles; 3],
    /// They are asked for.
    resting: bool,
    /// They are complete: on show instead of `data`.
    rested: bool,
}

impl Slices {
    /// New values arrived.
    pub fn touch(&mut self, peak: f32) {
        self.version += 1;
        self.peak = peak.max(1e-30);
    }

    /// Waves finer than pixels show amplitude.
    pub fn shown_quantity(&self, tone: &Tone) -> Quantity {
        if self.px_per_wave < FINE {
            Quantity::Level
        } else {
            tone.quantity
        }
    }

    /// Pixel grids and carriers for a geometry.
    ///
    /// `detail`: pixels per usual pixel.
    fn fit(&mut self, geo: u64, wave: f32, quick: bool, detail: f32) {
        let key = Some((geo, quick, detail.to_bits()));
        if self.geo == key {
            return;
        }
        self.geo = key;
        self.painted = None;
        let Some((set, _)) = self.data.shown() else {
            return;
        };
        // same verdict for quick and fine maps
        let most_px = 352.0 * detail;
        self.px_per_wave = f32::INFINITY;
        for (p, s) in set.iter().zip(&mut self.sheen) {
            let Some(p) = p else {
                continue;
            };
            let size = p.size();
            let long = size[0].max(size[1]);
            self.px_per_wave = self.px_per_wave.min(most_px / long * wave);
            let most = if quick {
                (FINE * long / wave).clamp(224.0, most_px)
            } else {
                most_px
            };
            let per_m = (10.0 * detail / wave).clamp(192.0 / long, most / long);
            s.size = size.map(|x| ((x * per_m) as usize).max(24));
            let [w, h] = s.size;
            s.carrier.clear();
            s.carrier.reserve(w * h);
            for j in 0..h {
                for i in 0..w {
                    let q = p.point((i as f32 + 0.5) / w as f32, (j as f32 + 0.5) / h as f32);
                    let x = len(&q) / wave;
                    let (sin, cos) = (TAU * (x - x.floor())).sin_cos();
                    s.carrier.push([cos, -sin]);
                }
            }
        }
    }

    fn colours(&mut self, tone: &Tone, pal: &Palette) {
        let q = self.shown_quantity(tone);
        let how = (tone.opacity.to_bits() as u64) << 1 | u64::from(q == Quantity::Wave);
        let look = pal.key().rotate_left(33) ^ how;
        if self.look == look && !self.lut.is_empty() {
            return;
        }
        self.look = look;
        self.lut = (0..LUT)
            .map(|i| {
                let x = i as f32 / (LUT - 1) as f32;
                match q {
                    Quantity::Wave => signed(OVER * (2.0 * x - 1.0), tone.opacity, pal),
                    Quantity::Level => level(x, tone.opacity, pal),
                }
            })
            .collect();
    }

    /// The sound changed: the finer maps are of no use.
    pub fn moved(&mut self) {
        if std::mem::take(&mut self.resting) {
            self.still.iter_mut().for_each(Tiles::clear);
        }
        self.rested = false;
    }

    /// Once nothing changes: finer maps, computed aside. True while they are on their way.
    ///
    /// `key`: number of the array and its drive; `cam`: the view, viewport set.
    #[allow(clippy::too_many_arguments)]
    pub fn rest(
        &mut self,
        ui: &Ui,
        key: u64,
        kernel: &Kernel,
        b: &Bounds,
        wave: f64,
        cam: &Camera,
        tone: &Tone,
    ) -> bool {
        let Some((set, _)) = self.data.shown().filter(|_| self.data.at_rest()) else {
            return true;
        };
        self.resting = true;
        let q = self.shown_quantity(tone);
        let top = self.peak as f64;
        let scale = match q {
            Quantity::Wave => Scale::Linear {
                top: OVER as f64 * top,
            },
            Quantity::Level => Scale::Decibel {
                top,
                range: tone.range_db as f64,
            },
        };
        let mut shared = None;
        let mut busy = false;
        for (p, t) in set.iter().zip(&mut self.still) {
            let Some(p) = p else {
                t.clear();
                continue;
            };
            // world units, as the camera has them
            let at = |u: f32, v: f32| p.point(u, v).map(|x| x as f64 * b.per_m);
            let o = at(0.0, 0.0);
            let side = |q: [f64; 3]| [0, 1, 2].map(|i| q[i] - o[i]);
            let patch = Patch {
                origin: o,
                across: side(at(1.0, 0.0)),
                up: side(at(0.0, 1.0)),
            };
            let (per_m, turns) = (b.per_m, 1.0 / (wave * b.per_m));
            t.set(ui.ctx(), key, patch, || {
                let kernel: Arc<Kernel> = shared
                    .get_or_insert_with(|| Arc::new(kernel.clone()))
                    .clone();
                let field = Field::new(move |pts| {
                    let one = |p: &[f64; 3]| {
                        let v = kernel.at(&p.map(|x| (x / per_m) as f32));
                        let r = p.iter().map(|x| x * x).sum::<f64>().sqrt() * turns;
                        C64::new(v[0] as f64, v[1] as f64)
                            * C64::from_polar(1.0, -std::f64::consts::TAU * r.fract())
                    };
                    pts.iter().map(one).collect()
                });
                Field {
                    // three planes share the processor
                    threads: field.threads.div_ceil(2),
                    ..field.wavelength(wave * per_m).about([0.0; 3])
                }
            });
            t.update(ui.ctx(), t.in_space(ui, cam), scale);
            let c = t.counts();
            busy |= c.busy || c.old || c.tiles == 0;
        }
        self.rested |= !busy;
        busy
    }

    /// Samples taken for what is on show, and whether finer ones are to come.
    pub fn samples(&self) -> Option<(usize, bool)> {
        if self.rested {
            return Some((self.still.iter().map(|t| t.counts().points).sum(), true));
        }
        let (_, f) = self.data.shown()?;
        Some((f.pts.len(), self.data.is_fine()))
    }

    /// Bring the textures up to date.
    #[allow(clippy::too_many_arguments)]
    pub fn paint(
        &mut self,
        ui: &Ui,
        geo: u64,
        wave: f32,
        quick: bool,
        tone: &Tone,
        turns: f64,
        pal: &Palette,
    ) {
        self.fit(geo, wave, quick, pal.look.detail);
        self.colours(tone, pal);
        let q = self.shown_quantity(tone);
        if self.rested {
            let (lut, top) = (&self.lut[..], self.peak as f64);
            let tone = match q {
                Quantity::Wave => tiles::Tone::Wave {
                    lut,
                    top: OVER as f64 * top,
                    phase: turns.rem_euclid(1.0) * std::f64::consts::TAU,
                },
                Quantity::Level => tiles::Tone::Level {
                    lut,
                    top,
                    range: tone.range_db as f64,
                },
            };
            self.still.iter_mut().for_each(|t| t.paint(ui.ctx(), &tone));
            return;
        }
        let phase = if q == Quantity::Wave {
            (turns.rem_euclid(1.0)) as f32 * TAU
        } else {
            tone.range_db
        };
        let key = Shown {
            phase,
            version: self.version,
            look: self.look,
        };
        if self.painted == Some(key) {
            return;
        }
        let Some((set, field)) = self.data.shown() else {
            return;
        };
        if q == Quantity::Level {
            let k = 1.0 / (self.peak * self.peak);
            self.db.clear();
            self.db.extend(field.val.iter().map(|v| {
                let m = (v[0] * v[0] + v[1] * v[1]) * k;
                10.0 * m.max(1e-12).log10()
            }));
        }
        let (sin, cos) = phase.sin_cos();
        let spin = [cos / self.peak, sin / self.peak];
        for (p, s) in set.iter().zip(&mut self.sheen) {
            let Some(p) = p else {
                continue;
            };
            let img = match q {
                Quantity::Wave => wave_image(p, &field.val[p.start..], s, spin, &self.lut),
                Quantity::Level => level_image(p, &self.db[p.start..], s, tone.range_db, &self.lut),
            };
            match &mut s.texture {
                Some(t) => t.set(img, TextureOptions::LINEAR),
                None => {
                    s.texture = Some(ui.ctx().load_texture(
                        "ultrasound_slice",
                        img,
                        TextureOptions::LINEAR,
                    ));
                }
            }
        }
        self.painted = Some(key);
    }

    /// Meshes for the stage, by normal.
    pub fn sheets(&self, stage: &Stage, b: &Bounds) -> [Sheet; 3] {
        let empty = || Sheet {
            parts: [None, None, None, None],
        };
        let mut out = [empty(), empty(), empty()];
        let Some((set, _)) = self.data.shown() else {
            return out;
        };
        for ((p, s), still) in set.iter().zip(&self.sheen).zip(&self.still) {
            let still = self.rested.then_some(still);
            let tex = match still {
                Some(t) => t.texture(),
                None => s.texture.as_ref().map(|t| t.id()),
            };
            let (Some(p), Some(tex)) = (p, tex) else {
                continue;
            };
            let (a, c) = spans(p.normal);
            let split = [a, c].map(|i| b.cut[i] as f32);
            let size = p.size();
            for (part, slot) in out[p.normal].parts.iter_mut().enumerate() {
                // each side of the crossing line
                let range = |i: usize| {
                    let mid = split[i].clamp(p.lo[i], p.hi[i]);
                    if part >> i & 1 == 0 {
                        (p.lo[i], mid)
                    } else {
                        (mid, p.hi[i])
                    }
                };
                let (ru, rv) = (range(0), range(1));
                let cells =
                    |r: (f32, f32), i: usize| (14.0 * (r.1 - r.0) / size[i]).ceil() as usize;
                let n = [cells(ru, 0), cells(rv, 1)];
                if n[0] == 0 || n[1] == 0 {
                    continue;
                }
                *slot = stage.sheet_part(tex, n, |u, v| {
                    let u = (ru.0 + (ru.1 - ru.0) * u - p.lo[0]) / size[0];
                    let v = (rv.0 + (rv.1 - rv.0) * v - p.lo[1]) / size[1];
                    let uv = still.map_or([u, v], |t| t.texture_place(u, v));
                    (b.world(p.point(u, v).map(|x| x as f64)), uv)
                });
            }
        }
        out
    }

    /// Thin borders and crossing lines.
    pub fn outline(&self, stage: &mut Stage, b: &Bounds, pal: &Palette) {
        let Some((set, _)) = self.data.shown() else {
            return;
        };
        let c = Palette::fade(pal.weak, if pal.dark { 0.35 } else { 0.5 });
        for p in set.iter().flatten() {
            let w = [(0.0, 0.0), (1.0, 0.0), (1.0, 1.0), (0.0, 1.0)]
                .map(|(u, v)| b.world(p.point(u, v).map(|x| x as f64)));
            for i in 0..4 {
                stage.line(w[i], w[(i + 1) % 4], 1.0, c);
            }
        }
    }

    pub fn colour_bar(&self, tone: &Tone, peak: &str, floor: &str, bg: Color32) -> ColourBar {
        let q = self.shown_quantity(tone);
        // as seen over the background
        let solid = |c: Color32| {
            let k = 1.0 - c.a() as f32 / 255.0;
            let f = |x: u8, y: u8| (x as f32 + k * y as f32).min(255.0) as u8;
            Color32::from_rgb(f(c.r(), bg.r()), f(c.g(), bg.g()), f(c.b(), bg.b()))
        };
        let stops = (0..25)
            .map(|i| {
                let x = i as f32 / 24.0;
                let x = match q {
                    Quantity::Wave => 0.5 + (x - 0.5) / OVER,
                    Quantity::Level => x,
                };
                let c = self.lut.get((x * (LUT - 1) as f32) as usize);
                solid(*c.unwrap_or(&Color32::GRAY))
            })
            .collect();
        match q {
            Quantity::Wave => ColourBar {
                title: "p(t)".into(),
                lo: format!("−{peak}"),
                hi: format!("+{peak}"),
                mid: Some("0".into()),
                stops,
            },
            Quantity::Level => ColourBar {
                title: "|p|".into(),
                lo: floor.into(),
                hi: peak.into(),
                mid: Some(format!("−{:.0} dB", 0.5 * tone.range_db)),
                stops,
            },
        }
    }

    /// Side lengths of the pixel maps.
    pub fn pixels(&self) -> Option<[usize; 2]> {
        let still = self.still.iter().map(Tiles::texture_size);
        let quick = self.sheen.iter().map(|s| s.size);
        still
            .filter(|_| self.rested)
            .chain(quick.filter(|_| !self.rested))
            .max_by_key(|s| s[0] * s[1])
            .filter(|s| s[0] > 0)
    }
}

/// Two hues, clear at zero.
fn signed(v: f32, opacity: f32, pal: &Palette) -> Color32 {
    let m = v.abs().min(1.0);
    let base = if v < 0.0 { pal.e } else { pal.h };
    // lift weak lobes, keep the order
    let a = m.powf(0.72);
    let tip = if pal.dark {
        Color32::from_rgb(255, 248, 230)
    } else {
        Color32::from_rgb(30, 20, 40)
    };
    let c = mix(base, tip, 0.55 * ((m - 0.55) / 0.45).clamp(0.0, 1.0));
    ink(c, a * opacity, pal.dark)
}

/// Level map, clear at the floor.
fn level(t: f32, opacity: f32, pal: &Palette) -> Color32 {
    ink(pal.level(t), t.powf(1.8) * opacity, pal.dark)
}

/// Premultiplied; glows a little when dark.
pub fn ink(c: Color32, a: f32, dark: bool) -> Color32 {
    let a = a.clamp(0.0, 1.0);
    let f = |x: u8| (x as f32 * a).round() as u8;
    let cover = if dark { 0.8 * a } else { a };
    Color32::from_rgba_premultiplied(f(c.r()), f(c.g()), f(c.b()), (cover * 255.0) as u8)
}

/// Grid neighbour and weight of a pixel.
fn between(i: usize, pixels: usize, nodes: usize) -> (usize, f32) {
    let x = (i as f32 + 0.5) / pixels as f32 * (nodes - 1) as f32;
    let k = (x as usize).min(nodes - 2);
    (k, x - k as f32)
}

fn wave_image(p: &Plane, val: &[C], s: &Sheen, spin: C, lut: &[Color32]) -> ColorImage {
    let ([nu, nv], [w, h]) = (p.n, s.size);
    let across: Vec<(usize, f32)> = (0..w).map(|i| between(i, w, nu)).collect();
    let mid = 0.5 * (LUT - 1) as f32;
    let gain = mid / OVER;
    let top = (LUT - 1) as f32;
    let mut row = vec![[0.0f32; 2]; nu];
    let mut px = Vec::with_capacity(w * h);
    for (j, carrier) in s.carrier.chunks(w).enumerate() {
        let (k, f) = between(j, h, nv);
        let (a, b) = (&val[k * nu..(k + 1) * nu], &val[(k + 1) * nu..(k + 2) * nu]);
        for ((r, a), b) in row.iter_mut().zip(a).zip(b) {
            let z = [a[0] + (b[0] - a[0]) * f, a[1] + (b[1] - a[1]) * f];
            *r = [
                gain * (z[0] * spin[0] - z[1] * spin[1]),
                gain * (z[0] * spin[1] + z[1] * spin[0]),
            ];
        }
        px.extend(across.iter().zip(carrier).map(|((i, f), c)| {
            let (a, b) = (row[*i], row[*i + 1]);
            let re = a[0] + (b[0] - a[0]) * f;
            let im = a[1] + (b[1] - a[1]) * f;
            let v = mid + re * c[0] - im * c[1];
            lut[v.clamp(0.0, top) as usize]
        }));
    }
    ColorImage::new([w, h], px)
}

fn level_image(p: &Plane, db: &[f32], s: &Sheen, range: f32, lut: &[Color32]) -> ColorImage {
    let ([nu, nv], [w, h]) = (p.n, s.size);
    let across: Vec<(usize, f32)> = (0..w).map(|i| between(i, w, nu)).collect();
    let top = (LUT - 1) as f32;
    let gain = top / range;
    let mut row = vec![0.0f32; nu];
    let mut px = Vec::with_capacity(w * h);
    for j in 0..h {
        let (k, f) = between(j, h, nv);
        let (a, b) = (&db[k * nu..(k + 1) * nu], &db[(k + 1) * nu..(k + 2) * nu]);
        for ((r, a), b) in row.iter_mut().zip(a).zip(b) {
            *r = top + gain * (a + (b - a) * f);
        }
        px.extend(across.iter().map(|(i, f)| {
            let v = row[*i] + (row[*i + 1] - row[*i]) * f;
            lut[v.clamp(0.0, top) as usize]
        }));
    }
    ColorImage::new([w, h], px)
}

#[cfg(test)]
mod tests {
    use super::super::sum::Kernel;
    use super::*;
    use crate::setup::Config;
    use sonic_core::{Beam, Law};

    /// Pixels equal the core model.
    #[test]
    fn slices_match_direct_evaluation() {
        let cfg = Config {
            law: Law::Vortex {
                at: [0.01, 0.005, 0.1],
                charge: 1,
            },
            ..Config::default()
        };
        let wave = cfg.medium.wavelength(cfg.spec.freq_hz);
        let k = std::f64::consts::TAU / wave;
        let drive = cfg.law.drive(&cfg.spec.positions(), k);
        let beam = Beam::new(&cfg.spec, &cfg.medium, &drive);
        let kernel = Kernel::new(&beam);
        let b = Bounds::new(&cfg, wave);
        let mut s = Slices::default();
        let lay = |d| layout(&b, [true; 3], 2e-3, 64, d);
        s.data.update(1, 1, &kernel, lay, 0);
        while !s.data.is_fine() {
            s.data.update(1, 1, &kernel, lay, 4_000_000);
        }
        let peak = beam.pressure([0.018, 0.005, 0.1]).norm();
        s.touch(peak as f32);
        s.fit(1, wave as f32, false, 1.0);
        // identity map: value is the index
        let ramp: Vec<Color32> = (0..LUT)
            .map(|i| Color32::from_rgba_premultiplied((i >> 8) as u8, i as u8, 0, 0))
            .collect();
        let value = |c: Color32| {
            let i = (c.r() as f32) * 256.0 + c.g() as f32;
            OVER * (2.0 * i / (LUT - 1) as f32 - 1.0)
        };
        let phase = 0.7f32;
        let (sin, cos) = phase.sin_cos();
        let (set, field) = s.data.shown().unwrap();
        for p in set.iter().flatten() {
            let sheen = &s.sheen[p.normal];
            let spin = [cos / s.peak, sin / s.peak];
            let img = wave_image(p, &field.val[p.start..], sheen, spin, &ramp);
            let [w, h] = sheen.size;
            for (fu, fv) in [(0.5, 0.6), (0.62, 0.55), (0.3, 0.8), (0.4, 0.45)] {
                let (i, j) = ((fu * w as f32) as usize, (fv * h as f32) as usize);
                let at = p.point((i as f32 + 0.5) / w as f32, (j as f32 + 0.5) / h as f32);
                let want = beam.pressure(at.map(|x| x as f64))
                    * sonic_core::C64::from_polar(1.0 / peak, phase as f64);
                let got = value(img.pixels[j * w + i]) as f64;
                assert!(
                    (got - want.re).abs() < 0.02,
                    "normal {} at {at:?}: {got} vs {}",
                    p.normal,
                    want.re
                );
            }
        }
    }

    /// Left alone, the finer maps take over; they show the same field.
    #[test]
    fn finer_maps_at_rest() {
        let cfg = Config::default();
        let wave = cfg.medium.wavelength(cfg.spec.freq_hz);
        let drive = |x: f64| {
            let law = Law::Focus { at: [x, 0.0, 0.1] };
            law.drive(&cfg.spec.positions(), std::f64::consts::TAU / wave)
        };
        let beam = Beam::new(&cfg.spec, &cfg.medium, &drive(0.0));
        let mut kernel = Kernel::new(&beam);
        let b = Bounds::new(&cfg, wave);
        let mut s = Slices::default();
        let lay = |d| layout(&b, [true, true, false], 2e-3, 64, d);
        let tone = Tone {
            quantity: Quantity::Wave,
            opacity: 1.0,
            range_db: 40.0,
        };
        let pal = Palette::new(true);
        let peak = beam.pressure([0.0, 0.0, 0.1]).norm();
        let ctx = egui::Context::default();
        let mut cam = Camera::new(lab_ui::scene3d::V3::ZERO, -0.6, 0.5, 60.0);
        let rect = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(700.0, 500.0));
        cam.set_viewport(rect);
        cam.target = b.world(b.cut);
        cam.distance = 4.0 * b.world(b.cut).len();
        let frame = |s: &mut Slices, key: u64, k: &Kernel| {
            if s.data.update(1, key, k, lay, 0) {
                s.moved();
                s.touch(peak as f32);
            }
            let input = egui::RawInput {
                screen_rect: Some(rect),
                ..Default::default()
            };
            let out = ctx.run_ui(input, |ui| {
                s.rest(ui, key, k, &b, wave, &cam, &tone);
                s.paint(ui, 1, wave as f32, true, &tone, 0.0, &pal);
            });
            out.drop_without_applying_deltas();
        };
        let begin = std::time::Instant::now();
        while !s.rested {
            frame(&mut s, 1, &kernel);
            std::thread::sleep(std::time::Duration::from_millis(2));
            assert!(begin.elapsed().as_secs() < 60);
        }
        let (n, fine) = s.samples().unwrap();
        assert!(fine && n < 25_000, "{n}");
        let (set, _) = s.data.shown().unwrap();
        let p = set[1].unwrap();
        for (u, v) in [(0.5, 0.6), (0.62, 0.55), (0.3, 0.8), (0.4, 0.45)] {
            let want = beam.pressure(p.point(u, v).map(|x| x as f64)) / peak;
            let got = s.still[1].probe(u as f64, v as f64).unwrap() / peak;
            assert!((got - want).norm() < 0.02, "{u} {v}: {got} {want}");
        }
        assert!(s.still[2].texture().is_none(), "a plane that is off");
        // another drive: the quick maps at once
        kernel.set_weights(&Beam::new(&cfg.spec, &cfg.medium, &drive(0.02)).weights);
        frame(&mut s, 2, &kernel);
        assert!(!s.rested && s.still[1].texture().is_none());
    }

    #[test]
    fn layouts_respect_budgets() {
        let cfg = Config::default();
        let b = Bounds::new(&cfg, 8.6e-3);
        for (els, d, most) in [
            (64, Detail::Live, 19_000),
            (400, Detail::Live, 9_000),
            (64, Detail::Moving, 6_500),
            (400, Detail::Still, 36_000),
        ] {
            let (set, pts) = layout(&b, [true; 3], 2e-3, els, d);
            assert!(pts.len() < most, "{els} {d:?}: {}", pts.len());
            let sum: usize = set.iter().flatten().map(|p| p.n[0] * p.n[1]).sum();
            assert_eq!(sum, pts.len());
        }
        let (_, pts) = layout(&b, [false, true, false], 2e-3, 64, Detail::Live);
        assert!(!pts.is_empty());
    }
}
