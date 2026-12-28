//! Steady pressure maps and beam cuts.

use std::f64::consts::{FRAC_PI_2, FRAC_PI_4, PI, TAU};
use std::fmt::Write as _;
use std::ops::{Add, Mul, RangeInclusive, Sub};

use egui::{
    pos2, vec2, Align2, Color32, ColorImage, CursorIcon, FontId, Mesh, Painter, Pos2, Rect,
    Response, Sense, Shape, Stroke, StrokeKind, TextureHandle, TextureOptions, Ui, UiBuilder,
};
use lab_ui::drag::Scale;
use lab_ui::knobs::{under, Slider};
use lab_ui::plot::tick_label;
use lab_ui::settings::{Fields, Flag, Num, OneOf, Or};
use lab_ui::theme::mix;
use lab_ui::{fit, fmt, solid, NumberBox, Palette, Plot, Reads};
use sonic_core::metrics::{loudest_side_lobe, top_between, top_of_lobe};
use sonic_core::raster::{self, Crowd, Grid, Job};
use sonic_core::{
    db, norm, piston, spl_db, Beam, Drive, Law, Layout, Medium, Propagator, Scan, C32, V3,
};

use super::{num, on, View, ViewCtx, SILENT};
use crate::panels::{self, level_db, level_unit, mm};
use crate::settings::hold;
use crate::setup::Config;

const CONTRAST: RangeInclusive<f32> = 1.0..=20.0;
/// Decibels in the maps.
const RANGE_DB: RangeInclusive<f32> = 15.0..=60.0;

/// Element × cell products per map update.
const BUDGET: usize = 3_000_000;
/// Same, when transfers change every frame.
const BUDGET_DRAG: usize = 700_000;
/// IRPA 1984 public guideline, 25–100 kHz.
const PUBLIC_DB: f64 = 100.0;
/// Loud beams are followed this far, metres.
const FAR_M: f64 = 100.0;
/// Uniform row's first side lobe.
const ROW_LOBE_DB: f64 = -13.3;

/// An amplitude ratio in dB, not below −120.
fn ratio_db(ratio: f64) -> f64 {
    db(ratio.max(1e-6))
}

/// The unit vector with these cosines along x and y.
fn lift([u, v]: [f64; 2]) -> V3 {
    [u, v, (1.0 - u * u - v * v).max(0.0).sqrt()]
}

/// Where a condition that holds at `yes` and not at `no` ends.
fn end_of(holds: impl Fn(f64) -> bool, mut yes: f64, mut no: f64) -> f64 {
    for _ in 0..16 {
        let mid = 0.5 * (yes + no);
        if holds(mid) {
            yes = mid;
        } else {
            no = mid;
        }
    }
    0.5 * (yes + no)
}

// ---- fast element model ----

/// `Beam` for single points, in single precision.
struct Kernel {
    crowd: Crowd,
    weights: Vec<[f32; 2]>,
}

impl Kernel {
    fn new(beam: &Beam) -> Self {
        let weights = beam.weights.iter();
        Self {
            crowd: Crowd::new(beam),
            weights: weights.map(|w| [w.re as f32, w.im as f32]).collect(),
        }
    }

    /// Pressure amplitude.
    fn level(&self, p: V3) -> f64 {
        let [re, im] = self.crowd.at(&self.weights, p);
        re.hypot(im) as f64
    }

    /// Pressure if all arrived in phase.
    fn limit(&self, p: V3) -> f64 {
        self.crowd.in_phase(&self.weights, p) as f64
    }

    /// The first element's level, unit source strength.
    fn first(&self, p: V3) -> f64 {
        let (mut re, mut im) = ([0.0], [0.0]);
        self.crowd.one(0, &[p], &mut re, &mut im);
        re[0].hypot(im[0]) as f64
    }
}

// ---- smooth enlargement ----

/// Catmull–Rom weights, coarse to fine axis.
#[derive(Default)]
struct Spline {
    from: usize,
    /// First of four padded samples; weights.
    at: Vec<(usize, [f32; 4])>,
}

impl Spline {
    /// True if the sizes are new.
    fn set(&mut self, from: usize, to: usize) -> bool {
        if self.from == from && self.at.len() == to {
            return false;
        }
        self.from = from;
        self.at = (0..to)
            .map(|i| {
                let u = (i as f32 + 0.5) * from as f32 / to as f32 - 0.5;
                let b = u.floor().clamp(0.0, from as f32 - 2.0);
                let t = u - b;
                let (t2, t3) = (t * t, t * t * t);
                let w = [
                    0.5 * (-t + 2.0 * t2 - t3),
                    0.5 * (2.0 - 5.0 * t2 + 3.0 * t3),
                    0.5 * (t + 4.0 * t2 - 3.0 * t3),
                    0.5 * (t3 - t2),
                ];
                // padding shifts indices by one
                (b as usize, w)
            })
            .collect();
        true
    }
}

/// Enlarge `src` (rows of `sx.from`).
fn enlarge<T>(src: &[T], sx: &Spline, sy: &Spline, tmp: &mut Vec<T>, out: &mut Vec<T>)
where
    T: Copy + Default + Add<Output = T> + Sub<Output = T> + Mul<f32, Output = T>,
{
    let (n, m, w) = (sx.from, sy.from, sx.at.len());
    // straight-line continuation at the edges
    let beyond = |edge: T, next: T| edge * 2.0 - next;
    tmp.clear();
    tmp.resize((m + 2) * w, T::default());
    let mut pad = vec![T::default(); n + 2];
    for (row, dst) in src.chunks_exact(n).zip(tmp[w..].chunks_exact_mut(w)) {
        pad[1..=n].copy_from_slice(row);
        pad[0] = beyond(row[0], row[1]);
        pad[n + 1] = beyond(row[n - 1], row[n - 2]);
        for (d, (b, k)) in dst.iter_mut().zip(&sx.at) {
            let p = &pad[*b..*b + 4];
            *d = p[0] * k[0] + p[1] * k[1] + p[2] * k[2] + p[3] * k[3];
        }
    }
    for i in 0..w {
        tmp[i] = beyond(tmp[w + i], tmp[2 * w + i]);
        tmp[(m + 1) * w + i] = beyond(tmp[m * w + i], tmp[(m - 1) * w + i]);
    }
    out.clear();
    out.reserve(w * sy.at.len());
    for (b, k) in &sy.at {
        let row = |i: usize| &tmp[(b + i) * w..(b + i + 1) * w];
        let (r0, r1, r2, r3) = (row(0), row(1), row(2), row(3));
        out.extend(
            r0.iter()
                .zip(r1)
                .zip(r2.iter().zip(r3))
                .map(|((a, b), (c, d))| *a * k[0] + *b * k[1] + *c * k[2] + *d * k[3]),
        );
    }
}

// ---- one map ----

/// Rectangle in x–z or x–y.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Plane {
    /// True: x–z at this y.
    side: bool,
    /// The fixed coordinate.
    level: f64,
    a: (f64, f64),
    b: (f64, f64),
}

impl Plane {
    fn size(&self) -> [f64; 2] {
        [self.a.1 - self.a.0, self.b.1 - self.b.0]
    }

    /// The point in space at these two coordinates.
    fn at(&self, a: f64, b: f64) -> V3 {
        match self.side {
            true => [a, self.level, b],
            false => [a, b, self.level],
        }
    }

    /// A point's two coordinates in the plane.
    fn flat(&self, p: V3) -> [f64; 2] {
        [p[0], if self.side { p[2] } else { p[1] }]
    }

    /// A point's distance from the plane.
    fn off(&self, p: V3) -> f64 {
        (if self.side { p[1] } else { p[2] } - self.level).abs()
    }
}

/// Middle of part `i` of `n` equal ones.
fn middle(i: usize, n: usize, r: (f64, f64)) -> f64 {
    r.0 + (i as f64 + 0.5) / n as f64 * (r.1 - r.0)
}

/// e^(j2π·rate·x) in the middles of `n` equal parts.
fn turns(n: usize, r: (f64, f64), rate: f64) -> Vec<C32> {
    let turn = |i| {
        let (s, c) = (TAU * rate * middle(i, n, r)).sin_cos();
        C32::new(c as f32, s as f32)
    };
    (0..n).map(turn).collect()
}

/// One picture alone in the view.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Solo {
    Map,
    Plane,
    Face,
    Pattern,
    Along,
}

impl Solo {
    const ALL: [(Solo, &'static str); 5] = [
        (Solo::Map, "map"),
        (Solo::Plane, "plane"),
        (Solo::Face, "array"),
        (Solo::Pattern, "pattern"),
        (Solo::Along, "along"),
    ];
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Mode {
    /// Instantaneous pressure, animated.
    #[default]
    Wave,
    /// dB below the focus.
    Relative,
    /// Absolute dB.
    Absolute,
}

/// How values become colours.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Paint {
    /// Full colour at ±`top` pascal.
    Wave { top: f32, cycles: f64 },
    /// `top` at one end, `range` dB.
    Level { top: f32, range: f32 },
}

/// Pressure on a plane, with texture.
///
/// Summed on few cells, then enlarged: without the wave of the beam itself the pressure is
/// smooth. With more waves than the cells can carry, every dot is worked out instead.
#[derive(Default)]
struct Sheet {
    built: Option<(u64, Plane)>,
    dots: Option<Dots>,
    /// Counts the changes of `power`.
    version: u64,
    /// Level that only a few dots exceed, Pa; dots only.
    high: f64,
    /// Element × cell products allowed.
    budget: usize,
    /// Cells per wavelength, fewest axis.
    density: f64,
    transfers: Propagator,
    /// Drive that the cells were summed for.
    summed: Option<u64>,
    /// The wave taken out before enlarging, cycles per metre.
    tilt: [f64; 2],
    sx: Spline,
    sy: Spline,
    cells: Vec<C32>,
    tmp: Vec<C32>,
    /// Pressure without that wave, fine grid.
    fine: Vec<C32>,
    /// |p|², fine grid.
    power: Vec<f32>,
    painted: Option<(Paint, u64, u64)>,
    texture: Option<TextureHandle>,
}

/// Dots worked out one by one: first a few samples, then all in the background.
struct Dots {
    /// Geometry, drive, plane and size they are for.
    key: (u64, u64, Plane, [usize; 2]),
    job: Option<Job>,
    /// Every sample is in.
    complete: bool,
    /// The dots are finer than the waves, and the field is known.
    waves: bool,
    /// |p|² by the first samples.
    rough: Vec<f32>,
}

/// Cells per wavelength that can still follow the phase.
const FEWEST: f64 = 1.6;

/// Dots of the first picture per dot of the last one, each way.
const ROUGH: usize = 4;

/// Dots on the plane; at least two each way, for `enlarge`.
fn grid(plane: &Plane, [nu, nv]: [usize; 2]) -> Grid {
    let [w, h] = plane.size();
    Grid {
        origin: plane.at(plane.a.0, plane.b.0),
        u: [w, 0.0, 0.0],
        v: match plane.side {
            true => [0.0, 0.0, h],
            false => [0.0, h, 0.0],
        },
        nu: nu.max(2),
        nv: nv.max(2),
    }
}

impl Sheet {
    /// Work the dots out, or take over what the threads have done.
    fn sample(&mut self, ctx: &ViewCtx, plane: Plane, texels: [usize; 2]) {
        let key = (ctx.geometry_gen, ctx.drive_gen, plane, texels);
        if self.dots.as_ref().is_none_or(|d| d.key != key) {
            // the old threads stop first
            self.dots = None;
            self.built = Some((ctx.geometry_gen, plane));
            self.tilt = [0.0; 2];
            let rough = self.rough(&ctx.solved.beam, &plane, texels);
            self.power.clone_from(&rough);
            self.dots = Some(Dots {
                key,
                job: None,
                complete: false,
                waves: false,
                rough,
            });
            self.finish_dots(ctx, &plane, texels);
        }
        if !moving(ctx) && self.refine(&ctx.solved.beam, grid(&plane, texels)) {
            self.finish_dots(ctx, &plane, texels);
        }
    }

    /// |p|² by a few samples, enlarged.
    fn rough(&mut self, beam: &Beam, plane: &Plane, texels: [usize; 2]) -> Vec<f32> {
        let g = grid(plane, texels.map(|n| n.div_ceil(ROUGH)));
        self.sx.set(g.nu, texels[0]);
        self.sy.set(g.nv, texels[1]);
        self.enlarged(&raster::power(beam, &g, 2))
    }

    /// Cells of |p|² enlarged.
    fn enlarged(&self, cells: &[f32]) -> Vec<f32> {
        let mut out = Vec::new();
        enlarge(cells, &self.sx, &self.sy, &mut Vec::new(), &mut out);
        // the curve between them can dip below zero
        out.iter_mut().for_each(|p| *p = p.max(0.0));
        out
    }

    /// Start the threads, or take what they have done since; true if there is news.
    fn refine(&mut self, beam: &Beam, g: Grid) -> bool {
        let Some(d) = self.dots.as_mut().filter(|d| !d.complete) else {
            return false;
        };
        let samples = g.samples(beam.wavelength());
        let job = d.job.get_or_insert_with(|| Job::start(beam, g, samples));
        let Some(news) = job.take() else {
            return false;
        };
        let over = job.over();
        let rows = self.power.chunks_exact_mut(g.nu);
        let sums = news.power.chunks_exact(g.nu);
        let from = d.rough.chunks_exact(g.nu).zip(sums).zip(&news.taken);
        for (out, ((rough, sum), n)) in rows.zip(from) {
            // the rough picture counts as one sample until there are enough
            let first = f32::from(usize::from(*n) < samples);
            let share = 1.0 / (f32::from(*n) + first);
            for ((o, a), b) in out.iter_mut().zip(rough).zip(sum) {
                *o = share * (first * a + b);
            }
        }
        if over {
            d.job = None;
            d.complete = true;
            d.waves = !news.field.is_empty();
            self.fine = news.field;
        }
        true
    }

    /// The dots have changed.
    fn finish_dots(&mut self, ctx: &ViewCtx, plane: &Plane, texels: [usize; 2]) {
        self.find_high();
        self.lift_foci(ctx, plane, texels);
        self.version += 1;
    }

    /// Find the level that only one dot in 500 exceeds.
    fn find_high(&mut self) {
        let mut all = self.power.clone();
        let at = all.len() - 1 - all.len() / 500;
        let (_, high, _) = all.select_nth_unstable_by(at, f32::total_cmp);
        self.high = f64::from(*high).sqrt();
    }

    /// Show a focus that is smaller than a dot at its own level.
    fn lift_foci(&mut self, ctx: &ViewCtx, plane: &Plane, [nx, ny]: [usize; 2]) {
        let index = |v: f64, r: (f64, f64), n: usize| {
            let t = (v - r.0) / (r.1 - r.0) * n as f64;
            (t >= 0.0 && t < n as f64).then_some(t as usize)
        };
        for f in foci(&ctx.solved.law) {
            if plane.off(f) >= ctx.solved.wavelength {
                continue;
            }
            let [a, b] = plane.flat(f);
            if let Some((i, j)) = index(a, plane.a, nx).zip(index(b, plane.b, ny)) {
                let own = ctx.solved.beam.pressure(f).norm_sqr() as f32;
                let dot = &mut self.power[j * nx + i];
                *dot = dot.max(own);
            }
        }
    }

    /// Threads are at work on it.
    fn busy(&self) -> bool {
        self.dots.as_ref().is_some_and(|d| d.job.is_some())
    }

    /// The pressure itself can be drawn, not only its level.
    fn shows_waves(&self) -> bool {
        self.dots.as_ref().is_none_or(|d| d.waves)
    }

    /// Cells along each axis for so many products, and cells per wavelength along the worse one.
    fn cells(beam: &Beam, plane: &Plane, detail: f64, budget: usize) -> ([usize; 2], f64) {
        let [w, h] = plane.size().map(|x| x / beam.wavelength());
        // cells per wavelength when affordable
        let want = if plane.side { [5.6, 4.2] } else { [3.8, 3.8] };
        let nx = (want[0] * detail * w).max(72.0);
        let ny = (want[1] * detail * h).max(72.0);
        let share = if plane.side { 0.8 } else { 0.2 };
        let most = share * budget as f64 / beam.elements.len() as f64;
        let cut = (most / (nx * ny)).sqrt().min(1.0);
        let [nx, ny] = [nx, ny].map(|n| (n * cut).max(8.0));
        ([nx as usize, ny as usize], (nx / w).min(ny / h))
    }

    /// Refresh whatever is out of date.
    fn update(&mut self, ctx: &ViewCtx, plane: Plane, texels: [usize; 2]) {
        let beam = &ctx.solved.beam;
        // cells per usual cell
        let detail = ctx.pal.look.detail.clamp(1.0, 2.0);
        let full = (BUDGET as f32 * detail * detail) as usize;
        let detail = f64::from(detail);
        if Self::cells(beam, &plane, detail, full).1 < FEWEST {
            self.sample(ctx, plane, texels);
            return;
        }
        if self.dots.take().is_some() {
            self.built = None;
        }
        let key = (ctx.geometry_gen, plane);
        let hurried = self.budget != full && !ctx.interacting;
        if self.built != Some(key) || hurried {
            self.budget = if ctx.interacting { BUDGET_DRAG } else { full };
            self.build(beam, &plane, detail, texels);
            self.built = Some(key);
        } else if self.sx.set(self.sx.from, texels[0]) | self.sy.set(self.sy.from, texels[1]) {
            self.summed = None;
        }
        if self.summed != Some(ctx.drive_gen) {
            self.sum(ctx, &plane);
            self.summed = Some(ctx.drive_gen);
            self.version += 1;
        }
    }

    /// Every element's part in every cell.
    fn build(&mut self, beam: &Beam, plane: &Plane, detail: f64, texels: [usize; 2]) {
        let ([nx, ny], density) = Self::cells(beam, plane, detail, self.budget);
        let at = |c: usize| {
            let x = middle(c % nx, nx, plane.a);
            plane.at(x, middle(c / nx, ny, plane.b))
        };
        let points: Vec<V3> = (0..nx * ny).map(at).collect();
        self.transfers.set_points(beam, &points);
        self.density = density;
        self.sx.set(nx, texels[0]);
        self.sy.set(ny, texels[1]);
        self.summed = None;
    }

    /// The pressure under this drive, enlarged.
    fn sum(&mut self, ctx: &ViewCtx, plane: &Plane) {
        let beam = &ctx.solved.beam;
        self.transfers.sum(&beam.weights, &mut self.cells);
        if self.density < FEWEST {
            // too few cells to follow the phase: between them only the level holds
            let cells: Vec<f32> = self.cells.iter().map(C32::norm_sqr).collect();
            self.power = self.enlarged(&cells);
        }
        self.level_out(plane, ctx.solved.law.direction(), beam.wavelength());
        let (tmp, fine) = (&mut self.tmp, &mut self.fine);
        enlarge(&self.cells, &self.sx, &self.sy, tmp, fine);
        if self.density >= FEWEST {
            self.power.clear();
            self.power.extend(self.fine.iter().map(C32::norm_sqr));
        }
    }

    /// Take the beam's own wave out of the cells.
    fn level_out(&mut self, plane: &Plane, beam: V3, wavelength: f64) {
        self.tilt = plane.flat(beam).map(|c| c / wavelength);
        let nx = self.sx.from;
        let columns = turns(nx, plane.a, self.tilt[0]);
        let rows = turns(self.sy.from, plane.b, self.tilt[1]);
        for (cells, row) in self.cells.chunks_exact_mut(nx).zip(rows) {
            for (p, column) in cells.iter_mut().zip(&columns) {
                *p *= row * column;
            }
        }
    }

    /// Texels along x and up.
    fn texels(&self) -> [usize; 2] {
        [self.sx.at.len(), self.sy.at.len()]
    }

    /// Where a texel's middle lies on the plane.
    fn cell(&self, plane: &Plane, i: usize, j: usize) -> (f64, f64) {
        let [nx, ny] = self.texels();
        (middle(i, nx, plane.a), middle(j, ny, plane.b))
    }

    fn paint(&mut self, ui: &Ui, name: &str, pal: &Palette, how: Paint) {
        let key = (how, pal.key(), self.version);
        let Some((_, plane)) = self.built.filter(|_| self.painted != Some(key)) else {
            return;
        };
        let px = match how {
            Paint::Wave { top, cycles } => self.wave_colours(&plane, pal, top, cycles),
            Paint::Level { top, range } => self.level_colours(pal, top, range),
        };
        let img = ColorImage::new(self.texels(), px);
        match &mut self.texture {
            Some(t) => t.set(img, TextureOptions::LINEAR),
            None => {
                self.texture = Some(ui.ctx().load_texture(name, img, TextureOptions::LINEAR));
            }
        }
        self.painted = Some(key);
    }

    /// The pressure at one instant.
    fn wave_colours(&self, plane: &Plane, pal: &Palette, top: f32, cycles: f64) -> Vec<Color32> {
        let lut: Vec<Color32> = (0..256)
            .map(|i| pal.diverging((i as f32 - 128.0) / 127.0))
            .collect();
        let [nx, ny] = self.texels();
        let (s, c) = (TAU * cycles).sin_cos();
        let now = C32::new(c as f32, s as f32) * (127.0 / top.max(1e-30));
        // the wave taken out returns here
        let columns = turns(nx, plane.a, -self.tilt[0]);
        let rows = turns(ny, plane.b, -self.tilt[1]);
        let mut px = Vec::with_capacity(nx * ny);
        for (fine, row) in self.fine.chunks_exact(nx).zip(rows) {
            let turn = now * row;
            px.extend(fine.iter().zip(&columns).map(|(p, column)| {
                let v = (p * (turn * column)).re;
                lut[((v + 128.5) as i32).clamp(0, 255) as usize]
            }));
        }
        px
    }

    /// The level, `range` dB down from `top`.
    fn level_colours(&self, pal: &Palette, top: f32, range: f32) -> Vec<Color32> {
        // float bits index the logarithm
        let step = 1u32 << 17;
        let n = (range / 3.0103 * 64.0) as u32 + 64;
        let base = 1.0f32.to_bits() - n * step;
        let lut: Vec<Color32> = (0..=n)
            .map(|i| {
                let v = f32::from_bits(base + i * step + step / 2);
                let db = 10.0 * v.log10();
                if db < -range {
                    pal.bg
                } else {
                    pal.level(1.0 + db / range)
                }
            })
            .collect();
        let gain = 1.0 / (top * top).max(1e-30);
        let colour = |p: &f32| {
            let bits = (p * gain).min(1.0).to_bits();
            lut[(bits.saturating_sub(base) >> 17) as usize]
        };
        self.power.iter().map(colour).collect()
    }

    /// Texture onto the plot's data area.
    fn show(&self, plot: &Plot, scale: f64) {
        let (Some(t), Some((_, p))) = (&self.texture, self.built) else {
            return;
        };
        let rect = Rect::from_min_max(
            plot.pos(p.a.0 * scale, p.b.1 * scale),
            plot.pos(p.a.1 * scale, p.b.0 * scale),
        );
        // row 0 is the lowest
        let uv = Rect::from_min_max(pos2(0.0, 1.0), pos2(1.0, 0.0));
        plot.clipped().image(t.id(), rect, uv, Color32::WHITE);
    }

    /// Texels within `reach` of a point.
    fn window(&self, plane: &Plane, at: [f64; 2], reach: f64) -> Vec<usize> {
        let [nx, ny] = self.texels();
        let span = |n: usize, r: (f64, f64), c: f64| {
            let to = |v: f64| ((v - r.0) / (r.1 - r.0) * n as f64).clamp(0.0, n as f64) as usize;
            to(c - reach)..(to(c + reach) + 1).min(n)
        };
        let mut out = Vec::new();
        for j in span(ny, plane.b, at[1]) {
            for i in span(nx, plane.a, at[0]) {
                let (a, b) = self.cell(plane, i, j);
                if (a - at[0]).hypot(b - at[1]) <= reach {
                    out.push(j * nx + i);
                }
            }
        }
        out
    }

    /// Whether a focus this wide has some texels, and all its samples.
    fn can_outline(&self, plane: &Plane, spot: f64) -> bool {
        let Some(d) = &self.dots else {
            return true;
        };
        let ([w, h], [nx, ny]) = (plane.size(), self.texels());
        d.complete && spot > 2.0 * (w / nx as f64).max(h / ny as f64)
    }

    /// Outline of |p| > `level` around points.
    ///
    /// Only regions reached from the points.
    fn outline(&self, plane: &Plane, seeds: &[[f64; 2]], reach: f64, level: f64) -> Vec<Segment> {
        let [nx, ny] = self.texels();
        let cut = (level * level) as f32;
        let mut seen = vec![false; nx * ny];
        let mut inside = Vec::new();
        let near = seeds.iter().flat_map(|s| self.window(plane, *s, reach));
        let mut todo: Vec<usize> = near.collect();
        while let Some(c) = todo.pop() {
            if seen[c] || self.power[c] <= cut {
                continue;
            }
            seen[c] = true;
            inside.push(c);
            let (i, j) = (c % nx, c / nx);
            if i > 0 {
                todo.push(c - 1);
            }
            if i + 1 < nx {
                todo.push(c + 1);
            }
            if j > 0 {
                todo.push(c - nx);
            }
            if j + 1 < ny {
                todo.push(c + nx);
            }
        }
        if self.dots.is_some() && inside.len() > nx * ny / 5 {
            // no focus: the elements send their own beams past it
            return Vec::new();
        }
        // squares touching the region, each once
        let mut done = vec![false; nx * ny];
        let mut out = Vec::new();
        for c in inside {
            let (i, j) = (c % nx, c / nx);
            for (i, j) in [
                (i, j),
                (i.wrapping_sub(1), j),
                (i, j.wrapping_sub(1)),
                (i.wrapping_sub(1), j.wrapping_sub(1)),
            ] {
                if i >= nx - 1 || j >= ny - 1 || std::mem::replace(&mut done[j * nx + i], true) {
                    continue;
                }
                self.square(plane, i, j, level, &mut out);
            }
        }
        out
    }

    /// Marching square between four cells.
    fn square(&self, plane: &Plane, i: usize, j: usize, level: f64, out: &mut Vec<Segment>) {
        let nx = self.sx.at.len();
        let at = [(i, j), (i + 1, j), (i + 1, j + 1), (i, j + 1)];
        let v = at.map(|(i, j)| (self.power[j * nx + i] as f64).sqrt() - level);
        let p = at.map(|(i, j)| self.cell(plane, i, j));
        let mut hits = Vec::with_capacity(4);
        for e in 0..4 {
            let f = (e + 1) % 4;
            if (v[e] > 0.0) != (v[f] > 0.0) {
                let t = v[e] / (v[e] - v[f]);
                hits.push((
                    p[e].0 + t * (p[f].0 - p[e].0),
                    p[e].1 + t * (p[f].1 - p[e].1),
                ));
            }
        }
        out.extend_from_slice(hits.as_chunks().0);
    }
}

/// A piece of an outline, metres on its plane.
type Segment = [(f64, f64); 2];

// ---- level against angle ----

/// Where a cut is taken.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Aim {
    /// Radius of the arc in x–z.
    r: f64,
    /// Its fixed y.
    y: f64,
    /// Far away instead, at this y cosine.
    far: Option<f64>,
}

impl Aim {
    fn new(at: V3, far: bool) -> Self {
        Self {
            r: at[0].hypot(at[2]),
            y: at[1],
            far: far.then(|| at[1] / norm(at).max(1e-9)),
        }
    }

    /// Place of an angle on the arc, or its unit vector.
    fn place(&self, angle: f64) -> V3 {
        let (s, c) = (angle.sin(), angle.cos().max(0.0));
        match self.far {
            Some(v) => {
                let flat = (1.0 - v * v).max(0.0).sqrt();
                [flat * s, v, flat * c]
            }
            None => [self.r * s, self.y, self.r * c],
        }
    }

    /// Level at one angle, in full precision.
    fn level(&self, beam: &Beam, angle: f64) -> f64 {
        let p = self.place(angle);
        match self.far {
            Some(_) => beam.far(p).norm(),
            None => beam.pressure(p).norm(),
        }
    }

    /// Levels at many angles.
    fn levels(&self, beam: &Beam, angles: &[f64]) -> Vec<f64> {
        let places: Vec<V3> = angles.iter().map(|a| self.place(*a)).collect();
        let all = match self.far {
            Some(_) => raster::strengths(beam, &places),
            None => raster::pressures(beam, &places),
        };
        all.iter().map(|p| p.norm() as f64).collect()
    }

    /// The same if all elements arrived in phase.
    fn limits(&self, beam: &Beam, angles: &[f64]) -> Vec<f64> {
        let all: f64 = beam.weights.iter().map(|w| w.norm()).sum();
        let k = Kernel::new(beam);
        let limit = |angle: &f64| match (self.far, self.place(*angle)) {
            (Some(_), u) => all * piston(beam.ka * u[0].hypot(u[1])).abs(),
            (None, p) => k.limit(p),
        };
        let mut out = vec![0.0; angles.len()];
        raster::share(&mut out, 64, |start, out| {
            for (o, a) in out.iter_mut().zip(&angles[start..]) {
                *o = limit(a);
            }
        });
        out
    }
}

/// Cut through the beam in x–z.
#[derive(Default)]
struct Cut {
    /// Drive, place and number of points it was worked out for.
    key: Option<(u64, Aim, usize)>,
    /// Radians from the array axis.
    angles: Vec<f64>,
    /// Pressure relative to the wanted beam.
    db: Vec<f64>,
    /// All elements in phase, same scale, at `CUT_POINTS` angles.
    limit_db: Vec<f64>,
    fine: Fine,
}

/// The cut's figures, found between its points: a beam can be as narrow as their distance.
#[derive(Clone, Copy, Default)]
struct Fine {
    /// Angle of the beam's peak, radians.
    peak: f64,
    /// Full width at half pressure, radians.
    width: Option<f64>,
    /// Worst other lobe of this cut: angle and dB re the beam.
    side: Option<(f64, f64)>,
}

impl Fine {
    fn rows(&self) -> Vec<Row> {
        let peak = fmt::fixed(self.peak.to_degrees(), 2);
        let width = self.width.map(|w| fmt::fixed(w.to_degrees(), 1));
        let width = width.map_or("not reached".into(), |w| format!("{w}°"));
        vec![
            ("Pattern peak at", format!("{peak}°")),
            ("−6 dB beam width", width),
        ]
    }
}

/// Refine what the coarse values `v` at `angles` show. `f` is the level at an angle.
fn fine_cut(f: impl Fn(f64) -> f64, angles: &[f64], v: &[f64], peak: usize) -> Fine {
    if v[peak] <= 0.0 {
        return Fine::default();
    }
    let last = v.len() - 1;
    let around = |i: usize| {
        let (at, level) = top_between(&f, angles[i.max(1) - 1], angles[(i + 1).min(last)]);
        let own = f(angles[i]);
        if level > own {
            (at, level)
        } else {
            (angles[i], own)
        }
    };
    let (at, top) = around(peak);
    let edge = |step: isize| {
        let mut i = peak;
        loop {
            let j = i.checked_add_signed(step).filter(|j| *j <= last)?;
            if v[j] < 0.5 * top {
                let from = if i == peak { at } else { angles[i] };
                return Some(end_of(|a| f(a) >= 0.5 * top, from, angles[j]));
            }
            i = j;
        }
    };
    let width = edge(1).zip(edge(-1)).map(|(hi, lo)| hi - lo);
    // the coarse points may rank close lobes wrongly
    let (lo, hi) = main_lobe(v, peak);
    let mut lobes: Vec<usize> = (0..lo)
        .chain(hi + 1..v.len())
        .filter(|&i| (i == 0 || v[i] >= v[i - 1]) && (i == last || v[i] >= v[i + 1]))
        .collect();
    lobes.sort_by(|a, b| v[*b].total_cmp(&v[*a]));
    lobes.truncate(6);
    let lobes: Vec<(f64, f64)> = lobes.into_iter().map(around).collect();
    let loudest = lobes.iter().map(|l| l.1).fold(0.0, f64::max);
    // of equal ones the one on the right, as `loudest_side_lobe` does
    let equal = lobes.into_iter().filter(|l| l.1 >= 0.995 * loudest);
    let side = equal
        .max_by(|a, b| a.0.total_cmp(&b.0))
        .map(|(angle, level)| (angle, ratio_db(level / top)));
    Fine {
        peak: at,
        width,
        side,
    }
}

const CUT_POINTS: usize = 721;

/// Element × angle products for a pattern with more lobes than that can show.
const CUT_BUDGET: usize = 10_000_000;
/// Same, while the beam moves.
const CUT_BUDGET_DRAG: usize = 2_000_000;

/// Angles from −90° to 90°.
fn angles(n: usize) -> Vec<f64> {
    (0..n)
        .map(|i| FRAC_PI_2 * (2.0 * i as f64 / (n - 1) as f64 - 1.0))
        .collect()
}

impl Cut {
    /// Angles that show every lobe, if there is time for so many.
    fn points(ctx: &ViewCtx) -> usize {
        let beam = &ctx.solved.beam;
        // lobes are λ/D wide
        let lobes = 2.0 * beam.aperture() / beam.wavelength();
        let budget = if moving(ctx) {
            CUT_BUDGET_DRAG
        } else {
            CUT_BUDGET
        };
        let most = budget / beam.elements.len();
        ((8.0 * lobes) as usize).min(most).max(CUT_POINTS) | 1
    }

    /// `wanted`: the beam's angle; none: strongest.
    fn update(&mut self, ctx: &ViewCtx, aim: Aim, wanted: Option<f64>) {
        let n = Self::points(ctx);
        let key = (ctx.drive_gen, aim, n);
        if self.key == Some(key) {
            return;
        }
        self.key = Some(key);
        self.angles = angles(n);
        let beam = &ctx.solved.beam;
        let p = aim.levels(beam, &self.angles);
        let start = wanted.map(|a| ((a / PI + 0.5) * (n - 1) as f64).round().max(0.0) as usize);
        let peak = main_peak(&p, start);
        // where nothing arrives there is no pattern
        let top = match p[peak] {
            pa if pa < SILENT => f64::MAX,
            pa => pa,
        };
        let scaled = |v: &[f64]| v.iter().map(|v| ratio_db(v / top)).collect();
        self.db = scaled(&p);
        self.limit_db = scaled(&aim.limits(beam, &angles(CUT_POINTS)));
        self.fine = fine_cut(|a| aim.level(beam, a), &self.angles, &p, peak);
    }

    /// Degrees and level nearest to `deg`.
    fn at(&self, deg: f64) -> Option<(f64, f64)> {
        let last = self.angles.len().checked_sub(1)?;
        let u = (deg / 180.0 + 0.5) * last as f64;
        let i = (u.round().max(0.0) as usize).min(last);
        Some((self.angles[i].to_degrees(), self.db[i]))
    }
}

/// The peak uphill of `start`; without one the strongest.
fn main_peak(v: &[f64], start: Option<usize>) -> usize {
    let strongest = || (0..v.len()).max_by(|a, b| v[*a].total_cmp(&v[*b]));
    let start = start.filter(|s| *s < v.len()).or_else(strongest);
    let mut peak = start.unwrap_or(0);
    while peak + 1 < v.len() && v[peak + 1] > v[peak] {
        peak += 1;
    }
    while peak > 0 && v[peak - 1] > v[peak] {
        peak -= 1;
    }
    peak
}

/// First minima on both sides of the peak.
fn main_lobe(v: &[f64], peak: usize) -> (usize, usize) {
    let (mut lo, mut hi) = (peak, peak);
    while lo > 0 && v[lo - 1] <= v[lo] {
        lo -= 1;
    }
    while hi + 1 < v.len() && v[hi + 1] <= v[hi] {
        hi += 1;
    }
    (lo, hi)
}

// ---- figures of merit ----

/// Distances where |p| halves, from 0.
struct Span {
    peak_at: f64,
    peak: f64,
    lo: Option<f64>,
    hi: Option<f64>,
}

impl Span {
    fn width(&self) -> Option<f64> {
        Some(self.hi? - self.lo?)
    }
}

/// Climb to the peak, then walk down to half of it.
///
/// `step`: how far to go from a place without missing a dip.
fn half_span(f: impl Fn(f64) -> f64, step: impl Fn(f64) -> f64, lo: f64, hi: f64) -> Span {
    let (mut s, mut v) = (0.0, f(0.0));
    for dir in [1.0, -1.0] {
        loop {
            let t = s + dir * step(s);
            let u = f(t);
            if t < lo || t > hi || u <= v {
                break;
            }
            (s, v) = (t, u);
        }
    }
    let loud = |s: f64| f(s) >= 0.5 * v;
    let side = |dir: f64| {
        let mut a = s;
        loop {
            let b = a + dir * step(a);
            if b < lo || b > hi {
                return None;
            }
            if !loud(b) {
                return Some(end_of(loud, a, b));
            }
            a = b;
        }
    };
    Span {
        peak_at: s,
        peak: v,
        lo: side(-1.0),
        hi: side(1.0),
    }
}

/// The worst lobe beside the beam.
#[derive(Clone, Copy, Debug)]
struct Lobe {
    /// Against the beam.
    db: f64,
    /// Unit vector.
    to: V3,
    /// A repeat of the beam, by its place.
    grating: bool,
}

impl Lobe {
    /// Angle from the axis, and the plane it lies in.
    ///
    /// Signed in the planes of the axes, as in the pattern; else with an azimuth.
    fn place(&self) -> (f64, String) {
        let [x, y, z] = self.to;
        let tilt = x.hypot(y).atan2(z);
        if y.abs() < 0.02 {
            (tilt.copysign(x), "in the x–z plane".into())
        } else if x.abs() < 0.02 {
            (tilt.copysign(y), "in the y–z plane".into())
        } else {
            let round = fmt::fixed(y.atan2(x).to_degrees(), 0);
            (tilt, format!("azimuth {round}°"))
        }
    }
}

/// Worst lobe of `beam` beside the one it is meant to have, direction and dB.
///
/// `far`: far away, else at the target's range.
fn worst_lobe(beam: &Beam, at: V3, far: bool) -> Option<(V3, f64)> {
    let r = norm(at).max(1e-6);
    loudest_side_lobe(beam, (!far).then_some(r), at.map(|v| v / r))
}

/// The same while the beam moves: the pattern shown and the repeats of the beam, no search.
fn worst_known(ctx: &ViewCtx, cut: &Cut, at: V3, far: bool) -> Option<(V3, f64)> {
    let beam = &ctx.solved.beam;
    let r = norm(at).max(1e-6);
    let range = (!far).then_some(r);
    let cell = 0.6 * beam.wavelength() / beam.aperture();
    let [x, y, _] = at.map(|v| v / r);
    let top = top_of_lobe(beam, range, [x, y], cell).1;
    let shown = cut.fine.side.map(|(a, db)| {
        let flat = (1.0 - y * y).max(0.0).sqrt();
        ([flat * a.sin(), y, flat * a.cos()], db)
    });
    let mut near: Vec<_> = repeats(ctx).iter().map(|l| l.u).collect();
    // wide elements send little to the sides: the first ones are the loudest
    near.sort_by(|a, b| a[0].hypot(a[1]).total_cmp(&b[0].hypot(b[1])));
    let known = near.into_iter().take(24).map(|u| {
        let (u, level) = top_of_lobe(beam, range, u, cell);
        (lift(u), ratio_db(level / top))
    });
    match (shown, known.max_by(|a, b| a.1.total_cmp(&b.1))) {
        // of equal ones, the one that is shown
        (Some(a), Some(b)) if b.1 > a.1 + 0.05 => Some(b),
        (a, b) => a.or(b),
    }
}

/// y of the side view.
///
/// Follows raster lines; else fixed, so cached.
fn side_y(ctx: &ViewCtx) -> f64 {
    let law = match ctx.cfg.scan {
        Scan::Raster { .. } => &ctx.solved.law,
        _ => &ctx.cfg.law,
    };
    law.target().map_or(0.0, |p| p[1])
}

/// Where the beam is judged.
///
/// Without target: near-field end, below 60 λ.
fn aim(cfg: &Config, law: &Law, lambda: f64) -> V3 {
    law.target().unwrap_or_else(|| {
        let r = panels::near_field(cfg)
            .max(0.8 * cfg.spec.aperture())
            .min(60.0 * lambda)
            .max(3.0 * lambda);
        law.direction().map(|c| c * r)
    })
}

/// Points the law serves.
fn foci(law: &Law) -> Vec<V3> {
    match *law {
        Law::TwoFoci { a, b } => vec![a, b],
        _ => law.target().into_iter().collect(),
    }
}

/// Expected −6 dB spot width.
fn spot(cfg: &Config, at: V3, lambda: f64) -> f64 {
    let [x, y] = panels::board(cfg);
    1.2 * lambda * (norm(at) / x.max(y)).max(0.4)
}

/// Numbers for the readout.
#[derive(Clone, Debug)]
struct Facts {
    /// Where the beam is judged.
    at: V3,
    /// True if the law has a target.
    focal: bool,
    /// Law puts a null on target.
    dark: bool,
    pa: f64,
    /// Strongest level near the target.
    near_pa: f64,
    /// Where that is, x from the target.
    beside: f64,
    /// Against one element, same distance.
    gain: f64,
    width: [Option<f64>; 2],
    /// −6 dB limits along the beam.
    depth: [Option<f64>; 2],
    /// Worst other lobe, in any direction.
    side: Option<Lobe>,
    steer_db: f64,
    /// Level change, worst lobe without steps; NaN while it is not known.
    steps: Option<(f64, Option<f64>)>,
    /// Air: 100 dB SPL reaches this far.
    loud_to: Option<f64>,
}

impl Facts {
    /// `far`: lobes are looked for far away, else at the target's range.
    fn new(ctx: &ViewCtx, cut: &Cut, far: bool) -> Self {
        let (cfg, sol) = (ctx.cfg, ctx.solved);
        let (beam, lambda) = (&sol.beam, sol.wavelength);
        let k = Kernel::new(beam);
        let at = aim(cfg, &sol.law, lambda);
        let dark = sol.law.is_trap();
        let r = norm(at).max(1e-6);
        let u = at.map(|v| v / r);
        let ahead = |s: f64| k.level(u.map(|v| v * s));
        let pa = k.level(at);

        let size = spot(cfg, at, lambda);
        let across = |axis: usize| {
            let level = |s: f64| {
                let mut p = at;
                p[axis] += s;
                k.level(p)
            };
            half_span(level, |_| size / 14.0, -40.0 * size, 40.0 * size)
        };
        let (sx, sy) = (across(0), across(1));
        // ripples along the beam get shorter towards the array, as (z/D)²
        let step = |s: f64| {
            let z = r + s;
            let slope = (z / cfg.spec.aperture()).max(0.4);
            // with ripples past counting, the first dip of some depth has to do
            (7.0 * lambda * slope * slope / 40.0)
                .min(z / 30.0)
                .max(r / 1000.0)
        };
        let least = -r + 0.5 * lambda.min(r);
        let sz = half_span(|s| ahead(r + s), step, least, 6.0 * r);
        let beside = if dark { sx.peak_at } else { 0.0 };

        // several wanted lobes: none is worst
        let single = !dark && foci(&sol.law).len() < 2;
        // so many lobes that a search on a grid would only meet some of them
        let countless = 6.0 * cfg.spec.aperture() > 241.0 * lambda;
        // a search takes longer than a frame
        let quick = moving(ctx) || countless;
        let worst = match (single, quick) {
            (false, _) => None,
            (true, true) => worst_known(ctx, cut, at, far),
            (true, false) => worst_lobe(beam, at, far),
        };
        // close focusing shifts grating lobes
        let blur = 0.07 + 0.15 * (cfg.spec.aperture() / r).min(1.0);
        let steps = (cfg.phase_steps > 1).then(|| {
            let exact = Drive {
                amp: sol.drive.amp.clone(),
                ..sol.law.drive(&beam.elements, beam.k)
            };
            let exact = Beam::new(&cfg.spec, &cfg.medium, &exact);
            // null laws: compare at the bright side
            let place = [at[0] + beside, at[1], at[2]];
            let lobe = match (single, quick) {
                (false, _) => None,
                (true, true) => Some(f64::NAN),
                (true, false) => worst_lobe(&exact, at, far).map(|w| w.1),
            };
            (db(k.level(place) / exact.pressure(place).norm()), lobe)
        });
        let air = matches!(cfg.medium, Medium::Air { .. });
        let [x, y, _] = beam.elements[0];
        let one = cfg.spec.source_pa_m * k.first([x, y, r]);
        Self {
            at,
            focal: sol.law.target().is_some(),
            dark,
            pa,
            near_pa: if dark { sx.peak.max(sy.peak) } else { pa },
            beside,
            gain: pa / one.max(1e-30),
            width: if dark {
                [None; 2]
            } else {
                [sx.width(), sy.width()]
            },
            depth: [sz.lo, sz.hi].map(|s| Some(s? + r)),
            side: worst.map(|(to, db)| Lobe {
                db,
                to,
                grating: is_repeat(ctx, to, blur),
            }),
            steer_db: db(k.limit(at) / k.limit([0.0, 0.0, r])),
            steps,
            loud_to: air.then(|| last_loud(|s| spl_db(ahead(s)))).flatten(),
        }
    }

    /// Distance and pressure along the ray through the target.
    fn profile(&self, ctx: &ViewCtx) -> Vec<(f64, f64)> {
        let (beam, lambda) = (&ctx.solved.beam, ctx.solved.wavelength);
        let r = norm(self.at).max(1e-6);
        let u = self.at.map(|v| v / r);
        let end = 2.2 * r;
        let start = (0.5 * lambda).min(0.05 * r);
        // ripples are about 7λ(z/D)² long: enough points from a fifth of the way on
        let ripples = beam.aperture().powi(2) / (7.0 * lambda * 0.2 * r);
        let most = if moving(ctx) { 600.0 } else { 6000.0 };
        let n = fit((8.0 * ripples) as f32, 240.0, most) as usize;
        let away: Vec<f64> = (0..=n)
            .map(|i| start + (end - start) * i as f64 / n as f64)
            .collect();
        let points: Vec<V3> = away
            .iter()
            .map(|s| [u[0] * s + self.beside, u[1] * s, u[2] * s])
            .collect();
        let level = raster::pressures(beam, &points);
        let level = level.iter().map(|p| p.norm() as f64);
        away.into_iter().zip(level).collect()
    }

    /// Level where the beam is judged.
    fn level_rows(&self, m: &Medium) -> Vec<Row> {
        let level = |pa: f64| format!("{} {}", fmt::fixed(level_db(m, pa), 1), level_unit(m));
        let peak = |pa: f64| format!("{} peak", fmt::si(pa, "Pa"));
        if self.dark {
            let quiet = self.pa < 1e-4 * self.near_pa;
            let at = if quiet {
                "silent".into()
            } else {
                level(self.pa)
            };
            return vec![
                ("Beside the null", level(self.near_pa)),
                ("", peak(self.near_pa)),
                ("At the target", at),
            ];
        }
        let times = fmt::automatic(|| fmt::sig(self.gain, 3));
        let gain = format!("×{times} ({})", decibels(db(self.gain)));
        vec![
            ("Level there", level(self.pa)),
            ("", peak(self.pa)),
            ("Over one element", gain),
        ]
    }

    /// Size of the focus.
    fn focus_rows(&self) -> Vec<Row> {
        let width = |v: Option<f64>| v.map_or("not reached".into(), mm);
        let depth = match self.depth.map(|d| d.map(mm)) {
            [Some(a), Some(b)] => {
                // one unit is enough if it is the same
                let a = match b.ends_with(" mm") {
                    true => a.trim_end_matches(" mm"),
                    false => &a,
                };
                format!("{a} to {b}")
            }
            [Some(a), None] => format!("from {a}"),
            [None, Some(b)] => format!("up to {b}"),
            [None, None] => "no limit".into(),
        };
        vec![
            ("−6 dB width in x", width(self.width[0])),
            ("−6 dB width in y", width(self.width[1])),
            ("Depth of field", depth),
        ]
    }

    /// The worst lobe, and what steering costs.
    fn lobe_rows(&self) -> Vec<Row> {
        let degrees = |a: f64| fmt::fixed(a.to_degrees(), 0);
        let mut out = Vec::new();
        if let Some(l) = &self.side {
            let kind = match l.grating {
                true => "Worst grating lobe",
                false => "Worst side lobe",
            };
            let (a, plane) = l.place();
            out.push((kind, format!("{} at {}°", decibels(l.db), degrees(a))));
            out.push(("", plane));
        }
        let tilt = self.at[0].hypot(self.at[1]).atan2(self.at[2]);
        let loss = decibels(-self.steer_db);
        out.push(("Steering loss", format!("{loss} at {}°", degrees(tilt))));
        out
    }
}

/// Name and value in the readout.
type Row = (&'static str, String);

/// A level difference for the readout.
fn decibels(v: f64) -> String {
    format!("{} dB", fmt::fixed(v, 1))
}

/// Farthest distance above the public limit, searched inwards from `FAR_M`.
fn last_loud(level: impl Fn(f64) -> f64) -> Option<f64> {
    let loud = |s: f64| level(s) > PUBLIC_DB;
    let mut away = (0..100).map(|i| FAR_M / 1.08f64.powi(i));
    let near = away.find(|s| loud(*s))?;
    if near == FAR_M {
        return Some(near);
    }
    Some(end_of(loud, near, 1.08 * near))
}

/// The beam goes on every frame: no time for a search of all directions.
fn moving(ctx: &ViewCtx) -> bool {
    ctx.interacting || ctx.playing && ctx.cfg.scan != Scan::Off
}

/// Where the lattice of the elements repeats the beam.
fn repeats(ctx: &ViewCtx) -> Vec<panels::Lobe> {
    let u0 = panels::heading(&ctx.solved.law);
    let pitch = panels::live_pitch(ctx.cfg);
    panels::lobes(&ctx.cfg.spec.layout, pitch, ctx.solved.wavelength, u0)
}

/// Whether a lobe lies within `blur` radians of a repeat of the beam.
fn is_repeat(ctx: &ViewCtx, to: V3, blur: f64) -> bool {
    // a row repeats its cone, whatever the direction across
    let row = matches!(ctx.cfg.spec.layout, Layout::Line { .. });
    repeats(ctx).iter().any(|l| {
        if row {
            return (l.u[0].asin() - to[0].asin()).abs() < blur;
        }
        let u = lift(l.u);
        let cos = u[0] * to[0] + u[1] * to[1] + u[2] * to[2];
        cos.min(1.0).acos() < blur
    })
}

/// Grating lobes in the x–z cut.
///
/// Number and angle; main beam is 0.
fn grating(ctx: &ViewCtx) -> Vec<(i32, f64)> {
    let u0 = panels::heading(&ctx.solved.law);
    let mut list: Vec<f64> = repeats(ctx)
        .iter()
        .filter(|l| (l.u[1] - u0[1]).abs() < 1e-9)
        .map(|l| l.u[0])
        .collect();
    list.sort_by(f64::total_cmp);
    let below = list.iter().filter(|u| **u < u0[0]).count() as i32;
    // tilt inside the plane y = const
    let flat = (1.0 - u0[1] * u0[1]).max(1e-9).sqrt();
    list.iter()
        .zip(-below..)
        .map(|(u, i)| {
            let order = if i < 0 { i } else { i + 1 };
            (order, (u / flat).clamp(-1.0, 1.0).asin())
        })
        .collect()
}

/// The same as lines in a picture: none if they would hide it.
fn grating_lines(ctx: &ViewCtx) -> Vec<(i32, f64)> {
    let mut all = grating(ctx);
    if all.len() > 10 {
        all.clear();
    }
    all
}

/// Next round number up.
fn nice_up(x: f64) -> f64 {
    let mag = 10f64.powf(x.max(1e-12).log10().floor());
    let round = [1.0, 1.2, 1.5, 2.0, 2.5, 3.0, 4.0, 5.0, 6.0, 8.0];
    let fits = round.into_iter().find(|m| m * mag >= x * 0.999);
    fits.unwrap_or(10.0) * mag
}

/// Axis factor and unit for a span.
fn unit(span: f64) -> (f64, &'static str) {
    if span < 1e-3 {
        (1e6, "µm")
    } else if span < 0.6 {
        (1e3, "mm")
    } else if span < 5.0 {
        (1e2, "cm")
    } else {
        (1.0, "m")
    }
}

// ---- the view ----

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Pane {
    /// Target plane, or pattern.
    #[default]
    First,
    /// Array face, or along the beam.
    Second,
}

pub struct BeamView {
    /// Point the user aimed at.
    request: Option<V3>,
    /// Element the user clicked.
    toggle: Option<usize>,
    mode: Mode,
    range_db: f32,
    contrast: f32,
    /// Map only the neighbourhood of focus.
    close_up: bool,
    outline: bool,
    directions: bool,
    near_line: bool,
    far_cut: bool,
    /// Face seen from the wiring side.
    back: bool,
    side_pane: Pane,
    low_pane: Pane,
    /// One picture fills the view.
    solo: Option<Solo>,
    /// Map height, metres; none: automatic.
    reach: Option<f64>,
    /// Pascal at full colour; none: automatic.
    full: Option<f64>,
    /// Wave scale as ±1, not pascal.
    unitless: bool,
    main: Sheet,
    flat: Sheet,
    cut: Cut,
    /// Distance and pressure along the beam.
    profile: Vec<(f64, f64)>,
    contour: Vec<Segment>,
    spot_contour: Vec<Segment>,
    facts: Option<Facts>,
    /// What the figures were worked out for: drive, far away, moving.
    solved: Option<(u64, bool, bool)>,
    /// Pictures that the outlines were drawn round.
    traced: Option<(u64, u64)>,
    dragging: bool,
    /// Main frame aspect, height over width.
    aspect: f64,
}

impl Default for BeamView {
    fn default() -> Self {
        Self {
            request: None,
            toggle: None,
            mode: Mode::Wave,
            range_db: 40.0,
            contrast: 2.0,
            close_up: false,
            outline: true,
            directions: true,
            near_line: true,
            far_cut: false,
            back: false,
            side_pane: Pane::First,
            low_pane: Pane::First,
            solo: None,
            reach: None,
            full: None,
            unitless: false,
            main: Sheet::default(),
            flat: Sheet::default(),
            cut: Cut::default(),
            profile: Vec::new(),
            contour: Vec::new(),
            spot_contour: Vec::new(),
            facts: None,
            solved: None,
            traced: None,
            dragging: false,
            aspect: 1.0,
        }
    }
}

/// Element strip under the map, relative height.
const STRIP: f64 = 0.055;

impl BeamView {
    /// Carry out clicks made in the view.
    pub fn apply(&mut self, cfg: &mut Config) {
        if let Some(p) = self.request.take() {
            cfg.law = match cfg.law {
                // flat has no aim: start focusing
                Law::Flat => Law::Focus { at: p },
                law => law.aimed_at(p),
            };
            hold(cfg);
        }
        if let Some(i) = self.toggle.take() {
            match cfg.dead.iter().position(|d| *d == i) {
                Some(k) => {
                    cfg.dead.remove(k);
                }
                None => cfg.dead.push(i),
            }
            cfg.dead.sort_unstable();
        }
    }

    /// Planes for the two maps.
    fn planes(&self, ctx: &ViewCtx) -> (Plane, Plane) {
        let (cfg, lambda) = (ctx.cfg, ctx.solved.wavelength);
        let still = aim(cfg, &cfg.law, lambda);
        // everywhere the target goes
        let mut points = foci(&cfg.law);
        points.push(still);
        points.extend(panels::laws_met(cfg).flat_map(|law| foci(&law)));
        let far = |axis: usize| points.iter().map(|p| p[axis].abs()).fold(0.0, f64::max);
        let [bx, by] = panels::board(cfg);
        let (x, y) = ((1.05 * far(0)).max(0.5 * bx), (1.05 * far(1)).max(0.5 * by));
        let (a, b) = if self.close_up && cfg.law.target().is_some() {
            let f = (still[2] / bx.max(by)).max(0.5);
            let half = nice_up((4.5 * lambda * f * f).max(2.0 * spot(cfg, still, lambda)));
            let wide = half / self.aspect;
            let low = (still[2] - half).max(0.0);
            ((still[0] - wide, still[0] + wide), (low, low + 2.0 * half))
        } else {
            let h = (1.6 * far(2)).max(2.25 * x * self.aspect).max(4.0 * lambda);
            let h = self.reach.unwrap_or_else(|| nice_up(h));
            // strip below holds the elements
            let half = 0.5 * h * (1.0 + STRIP) / self.aspect;
            ((-half, half), (0.0, h))
        };
        let main = Plane {
            side: true,
            level: side_y(ctx),
            a,
            b,
        };
        let half = nice_up((1.12 * x.max(y)).max(1.5 * lambda));
        let flat = Plane {
            side: false,
            level: still[2].max(0.05 * lambda),
            a: (-half, half),
            b: (-half, half),
        };
        (main, flat)
    }

    /// Recompute what the drive change touched.
    ///
    /// Texels of the side view, and of the target plane if it is on show.
    fn solve(&mut self, ctx: &ViewCtx, side: [usize; 2], across: Option<[usize; 2]>) {
        let (main, flat) = self.planes(ctx);
        let held = |new: Plane, sheet: &Sheet| match sheet.built {
            // under the pointer that aims, a map that moves would run away
            Some((_, old)) if self.dragging => Plane {
                level: new.level,
                ..old
            },
            _ => new,
        };
        let (main, flat) = (held(main, &self.main), held(flat, &self.flat));
        self.main.update(ctx, main, side);
        if let Some(texels) = across {
            self.flat.update(ctx, flat, texels);
        }
        let law = &ctx.solved.law;
        let now = aim(ctx.cfg, law, ctx.solved.wavelength);
        let far = self.far_cut || law.target().is_none();
        let wanted = (!law.is_trap()).then(|| now[0].atan2(now[2]));
        self.cut.update(ctx, Aim::new(now, far), wanted);
        let key = (ctx.drive_gen, far, moving(ctx));
        if self.solved != Some(key) {
            self.solved = Some(key);
            let facts = Facts::new(ctx, &self.cut, far);
            self.profile = facts.profile(ctx);
            self.facts = Some(facts);
        }
    }

    /// Outline the focus on both maps, at half the best level near the target.
    fn trace(&mut self, ctx: &ViewCtx) {
        let key = (self.main.version, self.flat.version);
        let Some(facts) = self.facts.as_ref().filter(|_| self.traced != Some(key)) else {
            return;
        };
        self.traced = Some(key);
        let points = foci(&ctx.solved.law);
        let reach = 0.9 * spot(ctx.cfg, facts.at, ctx.solved.wavelength);
        let outline = |sheet: &Sheet| {
            let (_, plane) = sheet.built.filter(|(_, p)| sheet.can_outline(p, reach))?;
            let near = points.iter().filter(|p| plane.off(**p) < reach);
            let seeds: Vec<[f64; 2]> = near.map(|p| plane.flat(*p)).collect();
            Some(sheet.outline(&plane, &seeds, reach, 0.5 * facts.near_pa))
        };
        self.contour = outline(&self.main).unwrap_or_default();
        self.spot_contour = outline(&self.flat).unwrap_or_default();
    }
}

// ---- drawing ----

/// Where each picture goes.
struct Places {
    main: Rect,
    flat: Option<Rect>,
    face: Option<Rect>,
    cut: Option<Rect>,
    profile: Option<Rect>,
    /// Tab strips, small windows only.
    side_tabs: Option<Rect>,
    low_tabs: Option<Rect>,
}

const HEAD: f32 = 18.0;

impl Places {
    /// Only this picture; the map is always solved.
    fn alone(all: Rect, solo: Solo) -> Self {
        let one = |s: Solo| (s == solo).then_some(all);
        Self {
            main: all,
            flat: one(Solo::Plane),
            face: one(Solo::Face),
            cut: one(Solo::Pattern),
            profile: one(Solo::Along),
            side_tabs: None,
            low_tabs: None,
        }
    }

    fn new(all: Rect, side: Pane, low: Pane) -> Self {
        let gap = 6.0;
        let (w, h) = (all.width(), all.height());
        let right = fit((0.36 * w).min(360.0), 170.0, 0.5 * w);
        let bottom = fit((0.3 * h).min(260.0), 140.0, 0.5 * h);
        let x = all.right() - right;
        let y = all.bottom() - bottom;
        let main = Rect::from_min_max(all.min, pos2(x - gap, y - gap));
        // in a narrow view the heading of the map takes the whole width
        let top = all.top() + if w < 590.0 { HEAD } else { 0.0 };
        let column = Rect::from_min_max(pos2(x, top), pos2(all.right(), y - gap));
        let (above, below) = column.split_top_bottom_at_y(column.center().y);
        if w >= 690.0 && h >= 600.0 {
            let corner = pos2(x - gap, all.bottom());
            return Self {
                main,
                flat: Some(above),
                face: Some(below),
                cut: Some(Rect::from_min_max(pos2(all.left(), y), corner)),
                profile: Some(Rect::from_min_max(pos2(x, y), all.max)),
                side_tabs: None,
                low_tabs: None,
            };
        }
        let one = |on: bool, r: Rect| on.then_some(r);
        let strip = Rect::from_min_max(pos2(all.left(), y), pos2(all.right(), y + 20.0));
        let wide = Rect::from_min_max(pos2(all.left(), y + 20.0), all.max);
        let (flat, face, side_tabs) = if column.height() >= 330.0 {
            (Some(above), Some(below), None)
        } else {
            let (tabs, body) = column.split_top_bottom_at_y(column.top() + 20.0);
            let (first, second) = (side == Pane::First, side == Pane::Second);
            (one(first, body), one(second, body), Some(tabs))
        };
        Self {
            main,
            flat,
            face,
            cut: one(low == Pane::First, wide),
            profile: one(low == Pane::Second, wide),
            side_tabs,
            low_tabs: Some(strip),
        }
    }
}

/// Data area below a heading line.
fn frame_in(pane: Rect, left: f32, right: f32) -> Rect {
    solid(Rect::from_min_max(
        pos2(pane.left() + left, pane.top() + HEAD),
        pos2(pane.right() - right, pane.bottom() - 34.0),
    ))
}

/// Largest square, top centre.
fn square_in(r: Rect) -> Rect {
    let s = r.width().min(r.height()).max(10.0);
    Rect::from_min_size(pos2(r.center().x - 0.5 * s, r.top()), vec2(s, s))
}

/// Heading above a picture.
///
/// Quiet pictures name only the vertical axis.
fn head(plot: &Plot, text: &str, axis: &str) {
    let (shift, text, size) = match plot.pal.look.quiet {
        true => (vec2(-30.0, -5.0), axis, 11.0),
        false => (vec2(0.0, -4.0), text, 12.0),
    };
    plot.painter().text(
        plot.frame.left_top() + shift,
        Align2::LEFT_BOTTOM,
        text,
        FontId::proportional(size),
        plot.pal.ink,
    );
}

fn tabs(ui: &mut Ui, rect: Rect, id: &str, now: &mut Pane, names: [&str; 2]) {
    let mut ui = ui.new_child(UiBuilder::new().id_salt(id).max_rect(rect));
    ui.horizontal(|ui| {
        ui.selectable_value(now, Pane::First, names[0]);
        ui.selectable_value(now, Pane::Second, names[1]);
    });
}

/// Colours along a rectangle, as mesh.
fn gradient(r: Rect, upright: bool, color: impl Fn(f32) -> Color32) -> Shape {
    let n = 48u32;
    let mut mesh = Mesh::default();
    for i in 0..=n {
        let t = i as f32 / n as f32;
        let c = color(t);
        let (a, b) = if upright {
            let y = r.bottom() - t * r.height();
            (pos2(r.left(), y), pos2(r.right(), y))
        } else {
            let x = r.left() + t * r.width();
            (pos2(x, r.top()), pos2(x, r.bottom()))
        };
        mesh.colored_vertex(a, c);
        mesh.colored_vertex(b, c);
        if i < n {
            let a = 2 * i;
            mesh.add_triangle(a, a + 1, a + 2);
            mesh.add_triangle(a + 1, a + 3, a + 2);
        }
    }
    Shape::mesh(mesh)
}

/// Vertical colour scale beside a plot.
fn scale_bar(plot: &Plot, color: impl Fn(f32) -> Color32, ticks: &[(f32, String)]) {
    let r = Rect::from_min_size(
        plot.frame.right_top() + vec2(6.0, 0.0),
        vec2(8.0, plot.frame.height()),
    );
    let p = plot.painter();
    p.add(gradient(r, true, color));
    let edge = Stroke::new(1.0, plot.pal.frame);
    p.rect_stroke(r, 0.0, edge, StrokeKind::Outside);
    for (t, text) in ticks {
        // end labels stay inside
        let y = fit(r.bottom() - t * r.height(), r.top() + 6.0, r.bottom() - 6.0);
        p.text(
            pos2(r.right() + 4.0, y),
            Align2::LEFT_CENTER,
            text,
            FontId::proportional(10.5),
            plot.pal.weak,
        );
    }
}

/// Ticks of a dB scale.
fn db_ticks(top: f64, range: f64) -> Vec<(f32, String)> {
    let step = if range > 45.0 { 20.0 } else { 10.0 };
    (0..)
        .map(|i| i as f64 * step)
        .take_while(|d| *d <= range + 0.1)
        .map(|d| (1.0 - (d / range) as f32, fmt::fixed(top - d, 0)))
        .collect()
}

/// Colour of a phase, full turn 0…1.
///
/// Constant lightness: no phase looks stronger.
fn cyclic(t: f64, pal: &Palette) -> Color32 {
    let (l, c) = if pal.dark {
        (0.75, 0.125)
    } else {
        (0.68, 0.14)
    };
    let h = TAU * (t + 0.08);
    let (a, b) = (c * h.cos(), c * h.sin());
    // OKLab to linear sRGB
    let lp = (l + 0.396_337_8 * a + 0.215_803_8 * b).powi(3);
    let mp = (l - 0.105_561_3 * a - 0.063_854_2 * b).powi(3);
    let sp = (l - 0.089_484_2 * a - 1.291_485_5 * b).powi(3);
    let rgb = [
        4.076_741_7 * lp - 3.307_711_6 * mp + 0.230_969_9 * sp,
        -1.268_438 * lp + 2.609_757_4 * mp - 0.341_319_4 * sp,
        -0.004_196 * lp - 0.703_418_6 * mp + 1.707_614_7 * sp,
    ];
    let [r, g, b] = rgb.map(|v: f64| {
        let v = v.clamp(0.0, 1.0);
        let v = if v <= 0.003_130_8 {
            12.92 * v
        } else {
            1.055 * v.powf(1.0 / 2.4) - 0.055
        };
        (255.0 * v).round() as u8
    });
    Color32::from_rgb(r, g, b)
}

/// Cross with a halo.
fn cross(p: &Painter, at: Pos2, r: f32, pal: &Palette) {
    for s in [
        Stroke::new(4.0, Palette::fade(pal.bg, 0.8)),
        Stroke::new(1.8, pal.mark),
    ] {
        p.line_segment([at - vec2(r, 0.0), at + vec2(r, 0.0)], s);
        p.line_segment([at - vec2(0.0, r), at + vec2(0.0, r)], s);
    }
}

fn contour_lines(plot: &Plot, f: f64, lines: &[Segment]) {
    let p = plot.clipped();
    for s in [
        Stroke::new(3.2, Palette::fade(plot.pal.bg, 0.55)),
        Stroke::new(1.4, plot.pal.ink),
    ] {
        for [a, b] in lines {
            p.line_segment([plot.pos(a.0 * f, a.1 * f), plot.pos(b.0 * f, b.1 * f)], s);
        }
    }
}

/// Texels for a picture of this size.
///
/// `detail`: pixels per usual pixel.
fn texels(size: egui::Vec2, waves_high: f64, detail: f32) -> [usize; 2] {
    let size = size * detail;
    let w = (size.x / 1.6).clamp(16.0, 640.0 * detail);
    let least = (size.y / 1.6).max(16.0);
    // fine waves need rows
    let h = (4.5 * waves_high as f32).clamp(least, size.y.max(least));
    [w as usize, h.min(900.0 * detail) as usize]
}

/// Delay equal to a phase lead.
///
/// Always within one period.
fn delay_s(phase: f64, freq_hz: f64) -> f64 {
    (-phase).rem_euclid(TAU) / (TAU * freq_hz)
}

/// Phase as a whole number of steps.
fn step_of(phase: f64, steps: usize) -> usize {
    (phase / TAU * steps as f64).round() as usize % steps
}

/// Drive per element, comma separated.
fn drive_table(cfg: &Config, drive: &Drive) -> String {
    let steps = cfg.phase_steps;
    let mut out = String::from("index,x_mm,y_mm,amplitude,phase_lead_deg,delay_us");
    if steps > 1 {
        let _ = write!(out, ",phase_step_of_{steps}");
    }
    out.push('\n');
    for (i, p) in cfg.spec.positions().iter().enumerate() {
        let ph = drive.phase[i];
        let _ = write!(
            out,
            "{i},{:.4},{:.4},{:.3},{:.2},{:.4}",
            // adding 0.0 drops a minus zero
            p[0] * 1e3 + 0.0,
            p[1] * 1e3 + 0.0,
            drive.amp[i],
            ph.to_degrees(),
            delay_s(ph, cfg.spec.freq_hz) * 1e6,
        );
        if steps > 1 {
            let _ = write!(out, ",{}", step_of(ph, steps));
        }
        out.push('\n');
    }
    out
}

impl BeamView {
    /// Full-colour pressure of the maps.
    fn top(&self, ctx: &ViewCtx) -> f64 {
        if let Some(p) = self.full {
            return p;
        }
        let f = self.facts.as_ref();
        let p = f.map_or(1.0, |f| if f.focal { f.near_pa } else { 1.2 * f.pa });
        let mut p = p.max(1e-12);
        if self.main.dots.is_some() && !self.shows_waves() {
            // wide elements can be louder beside the target than on it
            p = p.max(self.main.high);
        }
        if self.mode == Mode::Absolute {
            // whole 5 dB: steady during scans
            let db = level_db(&ctx.cfg.medium, p);
            p * 10f64.powf(((db / 5.0).ceil() * 5.0 - db) / 20.0)
        } else {
            p
        }
    }

    /// The side view shows the pressure itself, as asked.
    fn shows_waves(&self) -> bool {
        self.mode == Mode::Wave && self.main.shows_waves()
    }

    fn level_paint(&self, ctx: &ViewCtx) -> Paint {
        Paint::Level {
            top: self.top(ctx) as f32,
            range: self.range_db,
        }
    }

    fn level_bar(&self, plot: &Plot, ctx: &ViewCtx) {
        let top = match self.mode {
            Mode::Absolute => level_db(&ctx.cfg.medium, self.top(ctx)),
            _ => 0.0,
        };
        let pal = plot.pal;
        scale_bar(plot, |t| pal.level(t), &db_ticks(top, self.range_db as f64));
    }

    fn wave_bar(&self, plot: &Plot, ctx: &ViewCtx) {
        let top = self.top(ctx) / self.contrast as f64;
        let (k, prefix) = fmt::si_scale(top);
        let (high, low) = if self.unitless {
            ("+1".to_owned(), "−1".to_owned())
        } else {
            let text = fmt::automatic(|| fmt::sig(top / k, 2));
            (format!("{text} {prefix}Pa"), format!("−{text}"))
        };
        let pal = plot.pal;
        let ticks = [(1.0, high), (0.5, "0".into()), (0.0, low)];
        scale_bar(plot, |t| pal.diverging(2.0 * t - 1.0), &ticks);
    }

    /// Side view: the main picture.
    fn draw_main(&mut self, ui: &Ui, ctx: &ViewCtx, frame: Rect) -> Response {
        let id = ui.scope_id().with("beam_main");
        let Some((_, plane)) = self.main.built else {
            return ui.interact(frame, id, Sense::hover());
        };
        let pal = ctx.pal;
        let [w, h] = plane.size();
        let (f, name) = unit(w.max(h));
        // elements sit below z = 0
        let strip = if self.close_up { 0.0 } else { STRIP * h };
        let x = (plane.a.0 * f, plane.a.1 * f);
        let plot = Plot::new(ui, frame, x, ((plane.b.0 - strip) * f, plane.b.1 * f));
        plot.background();
        plot.x_axis(&format!("x, {name}"), tick_label);
        plot.y_axis("");
        let wave = self.shows_waves();
        let how = match wave {
            true => Paint::Wave {
                top: self.top(ctx) as f32 / self.contrast,
                cycles: ctx.t.rem_euclid(1.0),
            },
            false => self.level_paint(ctx),
        };
        self.main.paint(ui, "ultrasound_side", &pal, how);
        self.main.show(&plot, f);

        let y = fmt::place(plane.level * f, 3);
        let what = match self.mode {
            Mode::Absolute => format!("Level, {}", level_unit(&ctx.cfg.medium)),
            _ if wave => "Pressure now".to_owned(),
            _ if self.off_focus() => "Level below the strongest, dB".to_owned(),
            _ if ctx.cfg.law.target().is_none() => "Level, dB".to_owned(),
            _ => "Level below the focus, dB".to_owned(),
        };
        let mut title = format!("{what}; side view z against x, y = {y} {name}");
        let font = FontId::proportional(12.0);
        let text = ui.painter().layout_no_wrap(title.clone(), font, pal.ink);
        if frame.left() + text.size().x > ui.max_rect().right() {
            title = format!("{what}; z against x");
        }
        head(&plot, &title, &format!("z, {name}"));
        if wave {
            self.wave_bar(&plot, ctx);
        } else {
            self.level_bar(&plot, ctx);
        }

        if strip > 0.0 {
            draw_row(&plot, ctx, plane.level, f, strip);
        }
        if self.directions {
            draw_directions(&plot, ctx, &plane, f);
        }
        let near = panels::near_field(ctx.cfg);
        if self.near_line && near > plane.b.0 && near < plane.b.1 {
            plot.hline_dashed(near * f, Stroke::new(1.0, pal.weak));
            // cut off it would say nothing, and the panel names the line
            if frame.width() > 90.0 {
                let at = plot.pos(plane.a.0 * f, near * f) + vec2(6.0, -3.0);
                plot.boxed_text(at, Align2::LEFT_BOTTOM, "near field ends", pal.weak);
            }
        }
        self.draw_marks(&plot, ctx, &plane, f, &self.contour);
        if let Some(text) = self.excuse(ctx, wave) {
            let at = frame.right_top() + vec2(-6.0, 5.0);
            plot.boxed_text(at, Align2::RIGHT_TOP, &text, pal.mark);
        }
        plot.border();

        let r = ui
            .interact(frame, id, Sense::click_and_drag())
            .on_hover_cursor(CursorIcon::Crosshair);
        // a raster's centre stays in its y
        let y = ctx.cfg.law.target().map_or(0.0, |p| p[1]);
        self.aim_with(ui, ctx, &plot, &r, y - plane.level, |q| {
            [
                (plot.x_at(q.x) / f).clamp(plane.a.0, plane.a.1),
                plane.level,
                (plot.y_at(q.y) / f).clamp(0.01 * h, plane.b.1),
            ]
        });
        r
    }

    /// Outline of the focus, way of the scan and the targets.
    fn draw_marks(&self, plot: &Plot, ctx: &ViewCtx, plane: &Plane, f: f64, outline: &[Segment]) {
        if self.outline {
            contour_lines(plot, f, outline);
        }
        draw_path(plot, ctx, plane, f);
        let r = if plane.side { 7.0 } else { 5.0 };
        for at in foci(&ctx.solved.law) {
            let [a, b] = plane.flat(at);
            cross(plot.clipped(), plot.pos(a * f, b * f), r, &plot.pal);
        }
    }

    /// The map is much louder elsewhere than on the target.
    fn off_focus(&self) -> bool {
        let near = self.facts.as_ref().map_or(0.0, |f| f.near_pa);
        self.main.dots.is_some() && self.main.high > 1.2 * near
    }

    /// Why the picture does not show what was asked for.
    fn excuse(&self, ctx: &ViewCtx, wave: bool) -> Option<String> {
        let c = ctx.cfg;
        let loss = c.medium.alpha_db(c.spec.freq_hz);
        let silent = self.facts.as_ref().filter(|f| f.near_pa < SILENT);
        if silent.is_some_and(|f| loss * norm(f.at) > 200.0) {
            let (name, freq) = (c.medium.name(), fmt::si(c.spec.freq_hz, "Hz"));
            let per_mm = fmt::automatic(|| fmt::sig(1e-3 * loss, 2));
            return Some(format!(
                "Nothing reaches the target: {name} takes {per_mm} dB per mm at {freq}"
            ));
        }
        let near = !self.close_up && c.law.target().is_some();
        let help = if near { ": close-up shows them" } else { "" };
        (self.mode == Mode::Wave && !wave)
            .then(|| format!("Waves finer than the dots, level shown{help}"))
    }

    /// Hover reading; press or drag aims.
    fn aim_with(
        &mut self,
        ui: &Ui,
        ctx: &ViewCtx,
        plot: &Plot,
        r: &Response,
        shift_y: f64,
        at: impl Fn(Pos2) -> V3,
    ) {
        let pressed = r.is_pointer_button_down_on() || r.clicked();
        if let Some(q) = r.interact_pointer_pos().filter(|_| pressed) {
            let mut aim = at(q);
            let (across, down) = (at(q + vec2(1.0, 0.0)), at(q + vec2(0.0, 1.0)));
            for (i, axis) in ["x", "y", "z"].into_iter().enumerate() {
                let per_px = (across[i] - aim[i]).abs().max((down[i] - aim[i]).abs());
                if per_px > 0.0 {
                    // no beam aims at the board itself
                    let least = ctx.solved.wavelength.min(1e-3);
                    let least = if axis == "z" { least } else { -100.0 };
                    let fine = 1e-4f64.min(0.1 * ctx.solved.wavelength);
                    let scale = Scale::new(least, 100.0, false, fine, 100.0);
                    aim[i] = under(ui, r, axis, aim[i], per_px, &scale);
                }
            }
            let [x, y, z] = aim;
            self.request = Some([x, y + shift_y, z]);
            ui.ctx().request_repaint();
        }
        if let Some(q) = r.hover_pos() {
            let p = at(q);
            let pa = ctx.solved.beam.pressure(p).norm();
            let m = &ctx.cfg.medium;
            let (db, pa) = (fmt::fixed(level_db(m, pa), 1), fmt::si(pa, "Pa"));
            let text = if plot.frame.width() > 300.0 {
                let ([x, y, z], unit) = (p.map(mm), level_unit(m));
                format!("x {x}, y {y}, z {z}: {db} {unit}, {pa}")
            } else {
                format!("{db} dB, {pa}")
            };
            let corner = plot.frame.left_top() + vec2(6.0, 5.0);
            plot.boxed_text(corner, Align2::LEFT_TOP, &text, plot.pal.ink);
        }
    }

    /// What lands on the target plane.
    fn draw_flat(&mut self, ui: &Ui, ctx: &ViewCtx, frame: Rect) -> Response {
        let id = ui.scope_id().with("beam_flat");
        let Some((_, plane)) = self.flat.built else {
            return ui.interact(frame, id, Sense::hover());
        };
        let (f, name) = unit(plane.size()[0]);
        let r = (plane.a.0 * f, plane.a.1 * f);
        let plot = Plot::new(ui, frame, r, r);
        plot.background();
        plot.x_axis(&format!("x, {name}"), tick_label);
        plot.y_axis("");
        let how = self.level_paint(ctx);
        self.flat.paint(ui, "ultrasound_plane", &ctx.pal, how);
        self.flat.show(&plot, f);
        let title = format!("Plane z = {} {name}, dB", fmt::place(plane.level * f, 3));
        head(&plot, &title, &format!("y, {name}"));
        self.level_bar(&plot, ctx);
        if self.directions {
            draw_repeats(&plot, ctx, plane.level * f);
        }
        self.draw_marks(&plot, ctx, &plane, f, &self.spot_contour);
        plot.border();
        let r = ui
            .interact(frame, id, Sense::click_and_drag())
            .on_hover_cursor(CursorIcon::Crosshair);
        self.aim_with(ui, ctx, &plot, &r, 0.0, |q| {
            [
                (plot.x_at(q.x) / f).clamp(plane.a.0, plane.a.1),
                (plot.y_at(q.y) / f).clamp(plane.b.0, plane.b.1),
                plane.level,
            ]
        });
        r
    }

    /// The board, element by element.
    fn draw_face(&mut self, ui: &mut Ui, ctx: &ViewCtx, pane: Rect) {
        let pal = &ctx.pal;
        let radius = ctx.cfg.spec.radius;
        let elements = &ctx.solved.beam.elements;
        let drive = &ctx.solved.drive;
        let painter = ui.painter_at(pane);
        let title = match self.back {
            true => "Array from behind (wiring side)",
            false => "Array from the front",
        };
        painter.text(
            pane.left_top() + vec2(2.0, HEAD - 4.0),
            Align2::LEFT_BOTTOM,
            title,
            FontId::proportional(12.0),
            pal.ink,
        );
        let body = Rect::from_min_max(pane.min + vec2(2.0, HEAD), pane.max - vec2(2.0, 28.0));
        let far = |axis: usize| elements.iter().map(|p| p[axis].abs()).fold(0.0, f64::max);
        let half = [far(0) + radius, far(1) + radius];
        // points per metre
        let k = ((body.width() as f64 - 8.0) / (2.0 * half[0]))
            .min((body.height() as f64 - 8.0) / (2.0 * half[1]))
            .max(1e-9);
        let mirror = if self.back { -1.0 } else { 1.0 };
        let c = body.center();
        let at = |p: &V3| pos2(c.x + (mirror * p[0] * k) as f32, c.y - (p[1] * k) as f32);
        let [w, h] = half.map(|x| (2.0 * x * k) as f32 + 8.0);
        let board = Rect::from_center_size(c, vec2(w, h));
        let edge = Stroke::new(1.0, pal.frame);
        painter.rect(board, 4.0, pal.bg, edge, StrokeKind::Inside);

        let r = (radius * k) as f32;
        for (i, p) in elements.iter().enumerate() {
            let amp = drive.amp[i].clamp(0.0, 1.0) as f32;
            draw_element(&painter, at(p), r.max(1.2), amp, drive.phase[i], pal);
            if amp > 0.0 && r >= 9.0 {
                let font = FontId::proportional((0.7 * r).clamp(8.0, 12.0));
                painter.text(at(p), Align2::CENTER_CENTER, i.to_string(), font, DIAL);
            }
        }
        phase_key(&painter, pane, board.width(), pal);

        let resp = ui.interact(pane, ui.scope_id().with("beam_face"), Sense::click());
        let nearest = resp.hover_pos().and_then(|q| {
            let away = elements.iter().map(|p| at(p).distance(q)).enumerate();
            away.min_by(|a, b| a.1.total_cmp(&b.1))
        });
        if let Some((i, _)) = nearest.filter(|(_, d)| *d <= r.max(5.0)) {
            let ring = Stroke::new(2.0, pal.mark);
            painter.circle_stroke(at(&elements[i]), r.max(4.0) + 1.5, ring);
            ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
            if resp.clicked() {
                self.toggle = Some(i);
                ui.ctx().request_repaint();
            }
            resp.on_hover_ui_at_pointer(|ui| element_tip(ui, ctx, i));
        }
    }

    /// Level against angle.
    fn draw_cut(&self, ui: &Ui, ctx: &ViewCtx, frame: Rect) {
        let pal = ctx.pal;
        let c = &self.cut;
        // grating lobes can beat the beam
        let top = c.db.iter().copied().fold(0.0, f64::max) + 3.0;
        let plot = Plot::new(ui, frame, (-90.0, 90.0), (-40.0, top));
        plot.background();
        plot.x_axis("angle from the array axis, x–z plane", |v, s| {
            format!("{}°", tick_label(v, s))
        });
        plot.y_axis("");
        let title = match c.key {
            Some((_, Aim { r, far: None, .. }, _)) => {
                format!("Beam pattern at {} range, dB", mm(r))
            }
            _ => "Beam pattern far away, dB".to_owned(),
        };
        head(&plot, &title, "dB");
        let degrees = |a: &f64| a.to_degrees();
        // one element has no neighbour to be compared with
        let several = ctx.cfg.spec.layout.len() > 1;
        if several {
            plot.hline_dashed(ROW_LOBE_DB, Stroke::new(1.0, pal.reference));
            plot.dashed(
                (angles(CUT_POINTS).iter().map(degrees)).zip(c.limit_db.iter().copied()),
                Stroke::new(1.3, pal.reference),
            );
        }
        for (order, a) in grating_lines(ctx) {
            let a = a.to_degrees();
            plot.vline_dashed(a, Stroke::new(1.0, pal.bwd));
            let at = pos2(plot.x_px(a), frame.top() + 3.0);
            plot.boxed_text(at, Align2::CENTER_TOP, &signed(order), pal.bwd);
        }
        let curve = c.angles.iter().map(degrees).zip(c.db.iter().copied());
        let columns = columns(&plot);
        let width = if c.angles.len() > 4 * columns {
            1.0
        } else {
            1.7
        };
        plot.line(thinned(curve.collect(), columns), Stroke::new(width, pal.e));
        let marked = self.facts.as_ref().is_some_and(|f| f.side.is_some());
        if let Some((a, db)) = c.fine.side.filter(|_| marked) {
            plot.dot(a.to_degrees(), db, 3.5, pal.mark);
        }
        if several {
            let at = plot.pos(-88.0, ROW_LOBE_DB) + vec2(0.0, 3.0);
            plot.boxed_text(at, Align2::LEFT_TOP, "−13 dB: even row", pal.weak);
            if frame.width() > 330.0 {
                plot.painter().text(
                    frame.right_top() + vec2(0.0, -4.0),
                    Align2::RIGHT_BOTTOM,
                    "dashed: all elements in phase",
                    FontId::proportional(10.5),
                    pal.weak,
                );
            }
        }
        plot.border();
        let resp = ui.interact(frame, ui.scope_id().with("beam_cut"), Sense::hover());
        if let Some((a, v)) = resp.hover_pos().and_then(|q| c.at(plot.x_at(q.x))) {
            plot.vline(a, Stroke::new(1.0, pal.weak));
            let text = format!("{}°: {} dB", fmt::fixed(a, 1), fmt::fixed(v, 1));
            reading(&plot, a, v, &text);
        }
    }

    /// Level along the beam.
    fn draw_profile(&self, ui: &Ui, ctx: &ViewCtx, frame: Rect) {
        let (Some(facts), [first, .., last]) = (&self.facts, &self.profile[..]) else {
            return;
        };
        let pal = ctx.pal;
        let m = &ctx.cfg.medium;
        let (start, end) = (first.0, last.0);
        let (f, name) = unit(end);
        let top = self.profile.iter().map(|p| p.1).fold(1e-12, f64::max);
        let top = (level_db(m, top) / 5.0).ceil() * 5.0;
        let plot = Plot::new(ui, frame, (0.0, end * f), (top - 35.0, top + 3.0));
        plot.background();
        plot.x_axis(&format!("distance, {name}"), tick_label);
        plot.y_axis("");
        let place = if facts.dark { " beside the null" } else { "" };
        let unit = level_unit(m);
        head(&plot, &format!("Along the beam{place}, {unit}"), unit);
        if facts.focal && !facts.dark && facts.pa > SILENT {
            let lo = facts.depth[0].unwrap_or(0.0);
            let hi = facts.depth[1].unwrap_or(end);
            plot.shade(lo * f, hi * f, Palette::fade(pal.fwd, 0.16));
        }
        if self.near_line {
            let n = panels::near_field(ctx.cfg);
            plot.vline_dashed(n * f, Stroke::new(1.0, pal.weak));
        }
        if facts.focal {
            plot.vline(norm(facts.at) * f, Stroke::new(1.0, pal.mark));
        }
        let curve = self.profile.iter().map(|p| (p.0 * f, level_db(m, p.1)));
        let curve = thinned(curve.collect(), columns(&plot));
        plot.line(curve, Stroke::new(1.7, pal.e));
        plot.border();
        let resp = ui.interact(frame, ui.scope_id().with("beam_profile"), Sense::hover());
        if let Some(q) = resp.hover_pos() {
            let n = (self.profile.len() - 1) as f64;
            let t = (plot.x_at(q.x) / f - start) / (end - start);
            let (s, p) = self.profile[(t * n).round().clamp(0.0, n) as usize];
            let db = level_db(m, p);
            let text = format!("{}: {} dB", mm(s), fmt::fixed(db, 1));
            reading(&plot, s * f, db, &text);
        }
    }
}

/// A dot on a curve, and its values in the corner.
fn reading(plot: &Plot, x: f64, y: f64, text: &str) {
    plot.dot(x, y, 3.0, plot.pal.ink);
    let corner = plot.frame.left_bottom() + vec2(6.0, -5.0);
    plot.boxed_text(corner, Align2::LEFT_BOTTOM, text, plot.pal.ink);
}

/// Parts of a curve worth telling apart.
fn columns(plot: &Plot) -> usize {
    ((plot.frame.width() * plot.pal.look.detail.max(1.0)) as usize).max(1)
}

/// A curve of many points as the least and the most of each of `columns` parts.
///
/// Drawn as a line it covers all that the curve covers.
fn thinned(all: Vec<(f64, f64)>, columns: usize) -> Vec<(f64, f64)> {
    if all.len() <= 4 * columns {
        return all;
    }
    let part = |p: &[(f64, f64)]| {
        let least = (0..p.len()).min_by(|a, b| p[*a].1.total_cmp(&p[*b].1));
        let most = (0..p.len()).max_by(|a, b| p[*a].1.total_cmp(&p[*b].1));
        let (a, b) = (least.unwrap_or(0), most.unwrap_or(0));
        [p[a.min(b)], p[a.max(b)]]
    };
    let size = all.len().div_ceil(columns);
    all.chunks(size).flat_map(part).collect()
}

/// Ink on the coloured elements.
const DIAL: Color32 = Color32::from_gray(18);

/// One element: its phase as a colour and as a hand, or a cross if it is off.
fn draw_element(p: &Painter, at: Pos2, r: f32, amp: f32, phase: f64, pal: &Palette) {
    if amp <= 0.0 {
        let st = Stroke::new(1.2, pal.weak);
        p.circle_stroke(at, r - 0.5, st);
        if r > 3.0 {
            let v = 0.55 * r;
            p.line_segment([at - vec2(v, v), at + vec2(v, v)], st);
            p.line_segment([at - vec2(v, -v), at + vec2(v, -v)], st);
        }
        return;
    }
    let color = cyclic(phase / TAU, pal);
    p.circle_filled(at, r, mix(pal.bg, color, 0.25 + 0.75 * amp));
    if r >= 5.0 {
        // phase lead, counter-clockwise
        let (s, c) = (phase as f32).sin_cos();
        let u = vec2(c, -s);
        let hand = [at + u * (0.6 * r), at + u * (0.95 * r)];
        p.line_segment(hand, Stroke::new(1.6, DIAL));
    }
}

/// What element `i` does.
fn element_tip(ui: &mut Ui, ctx: &ViewCtx, i: usize) {
    let [x, y, _] = ctx.solved.beam.elements[i].map(mm);
    let (amp, phase) = (ctx.solved.drive.amp[i], ctx.solved.drive.phase[i]);
    ui.strong(format!("Element {i}"));
    ui.label(format!("x {x}, y {y}"));
    if amp <= 0.0 {
        ui.weak("Off. Click: switch on");
        return;
    }
    let lead = fmt::fixed(phase.to_degrees(), 1);
    ui.label(format!("Phase lead {lead}°"));
    let late = fmt::si(delay_s(phase, ctx.cfg.spec.freq_hz), "s");
    ui.label(format!("Delay {late}"));
    let steps = ctx.cfg.phase_steps;
    if steps > 1 {
        ui.label(format!("Step {} of {steps}", step_of(phase, steps)));
    }
    ui.weak("Click: switch off");
}

/// Colours of the phases, below the board.
fn phase_key(p: &Painter, pane: Rect, board: f32, pal: &Palette) {
    let key = Rect::from_center_size(
        pos2(pane.center().x, pane.bottom() - 18.0),
        vec2(fit(board, 110.0, pane.width() - 4.0), 7.0),
    );
    p.add(gradient(key, false, |t| cyclic(t as f64, pal)));
    for (x, text, anchor) in [
        (key.left(), "0°", Align2::LEFT_TOP),
        (key.center().x, "phase lead", Align2::CENTER_TOP),
        (key.right(), "360°", Align2::RIGHT_TOP),
    ] {
        let at = pos2(x, key.bottom() + 1.0);
        p.text(at, anchor, text, FontId::proportional(10.5), pal.weak);
    }
}

/// Row nearest the plane, coloured by phase.
fn draw_row(plot: &Plot, ctx: &ViewCtx, y: f64, f: f64, strip: f64) {
    let s = &ctx.cfg.spec;
    let e = &ctx.solved.beam.elements;
    let d = &ctx.solved.drive;
    let near = e.iter().map(|p| (p[1] - y).abs()).fold(f64::MAX, f64::min);
    let all = matches!(s.layout, Layout::Spiral { .. });
    let p = plot.clipped();
    plot.hline(0.0, Stroke::new(1.0, ctx.pal.frame));
    for (i, q) in e.iter().enumerate() {
        if !all && (q[1] - y).abs() > near + 0.3 * s.pitch {
            continue;
        }
        let a = plot.pos((q[0] - s.radius) * f, 0.0);
        let b = plot.pos((q[0] + s.radius) * f, -0.7 * strip * f);
        let r = Rect::from_two_pos(a + vec2(0.4, 2.0), b - vec2(0.4, 0.0));
        if d.amp[i] > 0.0 {
            p.rect_filled(r, 1.0, cyclic(d.phase[i] / TAU, &ctx.pal));
        } else {
            let st = Stroke::new(1.0, ctx.pal.weak);
            p.rect_stroke(r, 1.0, st, StrokeKind::Inside);
        }
    }
}

/// Dashed rays: main beam, grating lobes.
fn draw_directions(plot: &Plot, ctx: &ViewCtx, plane: &Plane, f: f64) {
    let pal = ctx.pal;
    let u = panels::heading(&ctx.solved.law);
    let flat = (1.0 - u[1] * u[1]).max(1e-9).sqrt();
    let mut rays = vec![(0, (u[0] / flat).clamp(-1.0, 1.0).asin())];
    rays.extend(grating_lines(ctx));
    for (order, a) in rays {
        let (s, c) = a.sin_cos();
        if c < 0.02 {
            continue;
        }
        let half = if s > 0.0 { plane.a.1 } else { -plane.a.0 };
        let out = (half / s.abs().max(1e-9)).min(plane.b.1 / c) * f;
        let color = if order == 0 { pal.weak } else { pal.bwd };
        plot.clipped().extend(Shape::dashed_line(
            &[plot.pos(0.0, 0.0), plot.pos(out * s, out * c)],
            Stroke::new(1.2, color),
            6.0,
            5.0,
        ));
        if order != 0 {
            let at = plot.pos(0.93 * out * s, 0.93 * out * c);
            plot.boxed_text(at, Align2::CENTER_CENTER, &signed(order), color);
        }
    }
}

/// Circles where the grating lobes pass a plane at height `z`, in the unit of its axes.
fn draw_repeats(plot: &Plot, ctx: &ViewCtx, z: f64) {
    let place = |l: &panels::Lobe| {
        let [u, v, w] = lift(l.u);
        let out = z / w.max(1e-5);
        plot.pos(out * u, out * v)
    };
    let places = repeats(ctx);
    let places = places.iter().map(place).filter(|p| plot.frame.contains(*p));
    let places: Vec<Pos2> = places.collect();
    // more circles than that hide what they mark
    if places.len() <= 40 {
        for at in places {
            let line = Stroke::new(1.3, ctx.pal.bwd);
            plot.clipped().circle_stroke(at, 9.0, line);
        }
    }
}

/// Path of a scanned target.
fn draw_path(plot: &Plot, ctx: &ViewCtx, plane: &Plane, f: f64) {
    let cfg = ctx.cfg;
    let Some(c) = cfg.law.target().filter(|_| cfg.scan != Scan::Off) else {
        return;
    };
    let show = |s: f64| {
        let [a, b] = plane.flat(cfg.scan.at(c, s.clamp(0.0, 1.0 - 1e-9)));
        (a * f, b * f)
    };
    let pts: Vec<_> = match cfg.scan {
        Scan::Raster { lines, .. } => {
            // both ends of every line
            let n = lines.max(1);
            (0..n)
                .flat_map(|i| [i as f64 + 1e-6, i as f64 + 1.0 - 1e-6])
                .map(|u| show(u / n as f64))
                .collect()
        }
        _ => (0..=48).map(|i| show(i as f64 / 48.0)).collect(),
    };
    plot.line(pts, Stroke::new(1.0, Palette::fade(ctx.pal.mark, 0.6)));
}

/// Number of a grating lobe.
fn signed(order: i32) -> String {
    format!("{order:+}").replace('-', "−")
}

/// Share of the fundamental's saturation pressure.
///
/// ρc³/(√2·π·β·f·F) · G/ln G, rms.
/// G = √(array area / spot area).
fn saturation(f: &Facts, ctx: &ViewCtx) -> Option<f64> {
    let m = &ctx.cfg.medium;
    let beta = m.beta()?;
    let [x, y] = panels::board(ctx.cfg);
    let g = (x * y / (FRAC_PI_4 * f.width[0]? * f.width[1]?)).sqrt();
    if g < 1.5 {
        return None;
    }
    let root = 2f64.sqrt();
    let limit = m.rho() * m.c().powi(3) / (root * PI * beta * ctx.cfg.spec.freq_hz * norm(f.at));
    Some(f.pa / root / (limit * g / g.ln()))
}

/// Rows with names of their own.
fn owned(rows: Vec<Row>) -> impl Iterator<Item = (String, String)> {
    rows.into_iter()
        .map(|(name, value)| (name.to_owned(), value))
}

impl View for BeamView {
    fn title(&self) -> &'static str {
        "Beam"
    }

    fn about(&self) -> &'static str {
        "Pressure map, focus size, side lobes"
    }

    fn key(&self) -> &'static str {
        "beam"
    }

    fn settings(&self, s: &mut Fields, _cfg: &Config) -> Box<dyn View> {
        let modes = [
            (Mode::Wave, "wave"),
            (Mode::Relative, "db"),
            (Mode::Absolute, "absolute-db"),
        ];
        let sides = [(Pane::First, "target-plane"), (Pane::Second, "array")];
        let lows = [(Pane::First, "pattern"), (Pane::Second, "along-the-beam")];
        let full = Or("auto", Num(1e-6..=1e12, "Pa"));
        Box::new(Self {
            mode: s.get("show", self.mode, OneOf(&modes)),
            range_db: s.get("range_db", self.range_db, Num(RANGE_DB, "dB")),
            contrast: s.get("contrast", self.contrast, Num(CONTRAST, "")),
            solo: s.get("picture", self.solo, Or("all", OneOf(&Solo::ALL))),
            close_up: s.get("close_up", self.close_up, Flag),
            outline: s.get("outline", self.outline, Flag),
            directions: s.get("beam_lines", self.directions, Flag),
            near_line: s.get("near_field_end", self.near_line, Flag),
            far_cut: s.get("pattern_far_away", self.far_cut, Flag),
            back: s.get("array_from_behind", self.back, Flag),
            side_pane: s.get("side_picture", self.side_pane, OneOf(&sides)),
            low_pane: s.get("low_picture", self.low_pane, OneOf(&lows)),
            reach: s.get("map_height", self.reach, Or("auto", Num(1e-6..=100.0, "m"))),
            full: s.get("full_colour", self.full, full),
            unitless: s.get("scale_re_peak", self.unitless, Flag),
            ..Self::default()
        })
    }

    fn work_out(&mut self, ctx: &ViewCtx) {
        if self.solved.is_none_or(|k| k.0 != ctx.drive_gen) {
            // the maps are drawn finer later
            self.solve(ctx, [16, 16], None);
        }
    }

    fn controls(&mut self, ui: &mut Ui, ctx: &ViewCtx) {
        ui.horizontal_wrapped(|ui| {
            for (mode, name, about) in [
                (Mode::Wave, "wave", "Pressure at this instant, slowed"),
                (Mode::Relative, "dB", "Steady level, relative"),
                (Mode::Absolute, "absolute dB", "Steady level, real units"),
            ] {
                ui.selectable_value(&mut self.mode, mode, name)
                    .on_hover_text(about);
            }
        });
        if self.mode == Mode::Wave {
            ui.add(
                Slider::new(&mut self.contrast, CONTRAST)
                    .logarithmic(true)
                    .text("contrast")
                    .reads(Reads::new("", CONTRAST).fixed(1)),
            )
            .on_hover_text("Raise to see the weak waves");
        }
        ui.add(
            Slider::new(&mut self.range_db, RANGE_DB)
                .suffix(" dB")
                .text("range")
                .reads(Reads::new("dB", RANGE_DB).step(5.0)),
        );
        ui.horizontal_wrapped(|ui| {
            ui.weak("show");
            ui.selectable_value(&mut self.solo, None, "all");
            for (s, name) in Solo::ALL {
                ui.selectable_value(&mut self.solo, Some(s), name);
            }
        });
        ui.checkbox(&mut self.close_up, "Close-up of the focus");
        ui.checkbox(&mut self.outline, "−6 dB outline");
        ui.checkbox(&mut self.directions, "Beam and grating-lobe lines");
        ui.checkbox(&mut self.near_line, "Near-field end");
        if ctx.cfg.law.target().is_some() {
            ui.checkbox(&mut self.far_cut, "Pattern far away")
                .on_hover_text("Off: pattern at the target's range, where the beam is focused");
        }
        ui.checkbox(&mut self.back, "Array from behind")
            .on_hover_text("Mirrored, as when wiring the board");
        if ui
            .button("Copy drive table")
            .on_hover_text("CSV per element: position, amplitude, phase, delay")
            .clicked()
        {
            ui.ctx().copy_text(drive_table(ctx.cfg, &ctx.solved.drive));
        }
        let hint = "Drag on a map to aim; click an element to switch it.";
        ui.weak(egui::RichText::new(hint).small());
    }

    fn show(&mut self, ui: &mut Ui, ctx: &ViewCtx) {
        let all = ui.available_rect_before_wrap();
        ui.allocate_rect(all, Sense::hover());
        if all.width() < 120.0 || all.height() < 120.0 {
            return;
        }
        let places = match self.solo {
            Some(s) => Places::alone(all, s),
            None => Places::new(all, self.side_pane, self.low_pane),
        };
        if let Some(r) = places.side_tabs {
            let names = ["Target plane", "Array"];
            tabs(ui, r, "beam_side", &mut self.side_pane, names);
        }
        if let Some(r) = places.low_tabs {
            let names = ["Pattern", "Along the beam"];
            tabs(ui, r, "beam_low", &mut self.low_pane, names);
        }
        let main = frame_in(places.main, 34.0, 52.0);
        // the scale beside it: bar and a number such as −40 or 140
        let flat = places.flat.map(|r| square_in(frame_in(r, 34.0, 44.0)));
        self.aspect = (main.height() / main.width()) as f64;
        let high = self.planes(ctx).0.size()[1] / ctx.solved.wavelength;
        let field = vec2(main.width(), main.height() / (1.0 + STRIP as f32));
        let detail = ctx.pal.look.detail;
        let before = self.solved;
        let across = flat.map(|r| texels(r.size(), 0.0, detail));
        self.solve(ctx, texels(field, high, detail), across);
        self.trace(ctx);
        if self.main.busy() || self.flat.busy() {
            let soon = std::time::Duration::from_millis(30);
            ui.ctx().request_repaint_after(soon);
        }
        if before != self.solved {
            // the readout was drawn earlier
            ui.ctx().request_repaint();
        }
        let mut held = false;
        if self.solo.is_none_or(|s| s == Solo::Map) {
            held = self.draw_main(ui, ctx, main).is_pointer_button_down_on();
        }
        if let Some(r) = flat {
            held |= self.draw_flat(ui, ctx, r).is_pointer_button_down_on();
        }
        self.dragging = held;
        if let Some(r) = places.face {
            self.draw_face(ui, ctx, r);
        }
        if let Some(r) = places.cut {
            self.draw_cut(ui, ctx, frame_in(r, 34.0, 8.0));
        }
        if let Some(r) = places.profile {
            self.draw_profile(ui, ctx, frame_in(r, 34.0, 8.0));
        }
    }

    fn readout(&self, ctx: &ViewCtx) -> Vec<(String, String)> {
        let Some(f) = &self.facts else {
            return Vec::new();
        };
        let range = match f.focal {
            true => "Target range",
            false => "Judged at range",
        };
        let mut out = vec![(range.to_owned(), mm(norm(f.at)))];
        if f.pa.max(f.near_pa) < SILENT {
            // every element off, or a law one element cannot do
            out.push(("Level there".into(), "silent".into()));
            return out;
        }
        out.extend(owned(f.level_rows(&ctx.cfg.medium)));
        if !f.dark {
            out.extend(owned(match f.focal {
                true => f.focus_rows(),
                false => self.cut.fine.rows(),
            }));
        }
        out.extend(owned(f.lobe_rows()));
        if let Some((change, lobe)) = f.steps {
            let name = format!("{} phase steps", ctx.cfg.phase_steps);
            out.push((name, format!("{} at target", decibels(change))));
            if let Some(a) = lobe {
                let text = if a.is_nan() {
                    "…".into()
                } else {
                    decibels(a)
                };
                out.push(("Worst lobe if exact".into(), text));
            }
        }
        if let Some(s) = saturation(f, ctx).filter(|s| *s > 0.1) {
            // the linear sum reads high here
            let tail = if s > 0.3 { ", reads high" } else { "" };
            out.push(("Of saturation".into(), format!("{:.0} %{tail}", 100.0 * s)));
        }
        if let Some(s) = f.loud_to {
            let more = if s >= FAR_M { "more than " } else { "" };
            let text = format!("{more}{} m", fmt::sig(s, 2));
            out.push(("Over 100 dB SPL to".into(), text));
        }
        out
    }

    fn set(&mut self, key: &str, value: &str) {
        let within = |v: f64, r: RangeInclusive<f32>| (v as f32).clamp(*r.start(), *r.end());
        match (key, num(value), on(value)) {
            ("show", ..) => match value {
                "wave" => self.mode = Mode::Wave,
                "db" => self.mode = Mode::Relative,
                "spl" => self.mode = Mode::Absolute,
                _ => {}
            },
            ("pane", ..) => {
                self.solo = Solo::ALL.iter().find(|s| s.1 == value).map(|s| s.0);
            }
            ("range", Some(v), _) => self.range_db = within(v, RANGE_DB),
            ("contrast", Some(v), _) => self.contrast = within(v, CONTRAST),
            // millimetres, as on the axes
            ("reach", Some(v), _) if v > 0.0 => self.reach = Some(v * 1e-3),
            ("full", Some(v), _) if v > 0.0 => {
                self.full = Some(v);
                self.contrast = 1.0;
            }
            ("bar", ..) => self.unitless = value == "rel",
            ("outline", _, Some(v)) => self.outline = v,
            ("rays", _, Some(v)) => self.directions = v,
            ("near", _, Some(v)) => self.near_line = v,
            _ => {}
        }
    }

    fn as_any_mut(&mut self) -> &mut dyn std::any::Any {
        self
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::setup::Setup;

    /// 128 elements λ/2 apart, |sin Nx/(N sin x)| with x = (π/2)(sin θ − 0.1), seen every quarter degree.
    ///
    /// Peak at 5.739°, first lobe −13.26 dB; half at sin X = X/2, X = 1.8955, so the width is
    /// 4X/(Nπ cos θ₀) = 1.0857°.
    #[test]
    fn narrow_beams_are_measured_between_the_points() {
        let f = |a: f64| {
            let x = std::f64::consts::FRAC_PI_2 * (a.sin() - 0.1);
            if x == 0.0 {
                1.0
            } else {
                ((128.0 * x).sin() / (128.0 * x.sin())).abs()
            }
        };
        let angles: Vec<f64> = (0..CUT_POINTS)
            .map(|i| (0.25 * i as f64 - 90.0).to_radians())
            .collect();
        let v: Vec<f64> = angles.iter().map(|a| f(*a)).collect();
        let fine = fine_cut(f, &angles, &v, main_peak(&v, None));
        assert!((fine.peak.to_degrees() - 5.739).abs() < 0.002);
        assert!((fine.width.unwrap().to_degrees() - 1.0857).abs() < 0.001);
        let (_, db) = fine.side.unwrap();
        assert!((db + 13.26).abs() < 0.01, "{db}");
    }

    /// Half of 1/(1 + s²) lies at s = ±1; a dip 0.1 wide at s = −0.5 comes first.
    #[test]
    fn half_span_is_exact_and_sees_dips() {
        let f = |s: f64| 1.0 / (1.0 + s * s);
        let x = half_span(f, |_| 0.3, -9.0, 9.0);
        assert!((x.lo.unwrap() + 1.0).abs() < 1e-4 && (x.hi.unwrap() - 1.0).abs() < 1e-4);
        let dip = |s: f64| if (s + 0.5).abs() < 0.05 { 0.0 } else { f(s) };
        let x = half_span(dip, |s| if s < 0.0 { 0.04 } else { 0.3 }, -9.0, 9.0);
        assert!((x.lo.unwrap() + 0.45).abs() < 1e-4, "{:?}", x.lo);
        assert_eq!(half_span(f, |_| 0.3, -0.9, 9.0).lo, None);
    }

    /// 107.5 dB at 1 m and 1/r: 100 dB at 10^(7.5/20) = 2.371 m.
    #[test]
    fn loud_distance_is_not_a_grid_step() {
        let level = |s: f64| 107.5 - 20.0 * s.log10();
        assert!((last_loud(level).unwrap() - 2.3714).abs() < 1e-3);
        assert_eq!(last_loud(|s| 150.0 - 20.0 * s.log10()), Some(FAR_M));
        assert_eq!(last_loud(|_| 90.0), None);
    }

    /// With the pointer down.
    fn dragged(s: &Setup) -> ViewCtx<'_> {
        ViewCtx {
            interacting: true,
            ..s.still()
        }
    }

    fn setup(cfg: Config) -> Setup {
        let mut s = Setup::default();
        s.cfg = cfg;
        s.solve();
        s
    }

    fn view(s: &Setup) -> BeamView {
        let mut v = BeamView::default();
        let ctx = s.still();
        loop {
            v.solve(&ctx, [300, 300], Some([120, 120]));
            if !v.main.busy() && !v.flat.busy() {
                v.trace(&ctx);
                return v;
            }
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
    }

    fn focused(n: usize, z: f64) -> Config {
        let mut c = Config::default();
        c.spec.layout = Layout::Grid { nx: n, ny: n };
        c.spec.source_pa_m = 2.7;
        c.law = Law::Focus { at: [0.0, 0.0, z] };
        c
    }

    fn steered(c: &mut Config, deg: f64) {
        c.law = Law::Steer {
            theta: deg.to_radians(),
            phi: 0.0,
        };
    }

    fn medical() -> Config {
        let mut c = Config::default();
        panels::PARTS[2].fit(&mut c);
        c.spec.layout = Layout::Line { n: 64 };
        c.law = Law::Focus {
            at: [0.005, 0.0, 0.03],
        };
        c
    }

    /// An even array has two equal lobes: the dot marks the one that the readout names.
    #[test]
    fn the_marked_lobe_is_the_named_one() {
        for n in [8, 16] {
            let v = view(&setup(focused(n, 0.0125 * n as f64)));
            let (named, _) = v.facts.unwrap().side.unwrap().place();
            let (marked, _) = v.cut.fine.side.unwrap();
            assert!((named - marked).abs() < 0.01, "{n}: {named} {marked}");
        }
    }

    /// 45° in steel: strongly tilted waves.
    fn weld() -> Config {
        let mut c = Config::default();
        panels::PARTS[3].fit(&mut c);
        c.spec.layout = Layout::Line { n: 64 };
        c.law = Law::Focus {
            at: [0.02, 0.0, 0.02],
        };
        c
    }

    #[test]
    fn tables_match_the_exact_model() {
        for cfg in [Config::default(), medical()] {
            let s = setup(cfg);
            let k = Kernel::new(&s.solved().beam);
            let at = s.solved().law.target().unwrap();
            let top = s.solved().beam.pressure(at).norm();
            for i in 0..200 {
                // scattered points over the map
                let (a, b) = ((i as f64 * 0.618).fract(), (i as f64 * 0.414).fract());
                let p = [
                    at[2] * (2.0 * a - 1.0),
                    0.1 * at[2],
                    at[2] * (0.1 + 1.7 * b),
                ];
                let e = s.solved().beam.pressure(p).norm();
                assert!((k.level(p) - e).abs() < 2e-3 * top, "{p:?}");
            }
        }
    }

    #[test]
    fn few_cells_still_draw_the_true_field() {
        for (cfg, tol) in [
            // share of the peak, whole map
            (Config::default(), 0.03),
            (medical(), 0.04),
            (focused(16, 0.2), 0.07),
            (weld(), 0.06),
        ] {
            let s = setup(cfg);
            let v = view(&s);
            let at = s.solved().law.target().unwrap();
            let top = s.solved().beam.pressure(at).norm();
            for (sheet, low) in [(&v.main, 0.25), (&v.flat, -9.0)] {
                let (_, plane) = sheet.built.unwrap();
                let [nx, ny] = sheet.texels();
                let mut worst = 0.0f64;
                for c in (0..nx * ny).step_by(37) {
                    let (a, b) = sheet.cell(&plane, c % nx, c / nx);
                    if b < low * at[2] {
                        continue;
                    }
                    let e = s.solved().beam.pressure(plane.at(a, b)).norm();
                    worst = worst.max(((sheet.power[c] as f64).sqrt() - e).abs() / top);
                }
                assert!(worst < tol, "side {}: {worst}", plane.side);
            }
        }
    }

    /// 331 parts, too many waves for the cells: the level is still that of the waves.
    #[test]
    fn a_coarse_map_shows_the_true_level() {
        let mut c = focused(8, 0.08);
        c.medium = Medium::Tissue;
        c.spec.layout = Layout::Hex { rings: 10 };
        (c.spec.pitch, c.spec.radius, c.spec.freq_hz) = (4e-3, 1.9e-3, 1e6);
        let s = setup(c);
        let v = view(&s);
        assert!(v.main.dots.is_some());
        let (_, plane) = v.main.built.unwrap();
        let beam = &s.solved().beam;
        let [nx, ny] = v.main.texels();
        // along the beam, where nothing changes fast
        for j in 0..ny {
            let (x, z) = v.main.cell(&plane, nx / 2, j);
            if !(0.065..0.1).contains(&z) {
                continue;
            }
            let want = beam.pressure([x, 0.0, z]).norm();
            let got = (v.main.power[j * nx + nx / 2] as f64).sqrt();
            let off = 20.0 * (got / want).log10();
            assert!(off.abs() < 1.5, "{z}: {off}");
        }
    }

    /// While the pointer moves, cells too few for the waves still carry the level.
    #[test]
    fn a_hurried_map_shows_the_true_level() {
        let s = setup(medical());
        let mut v = BeamView::default();
        v.solve(&dragged(&s), [300, 300], None);
        assert!(v.main.dots.is_none() && v.main.density < FEWEST);
        let (_, plane) = v.main.built.unwrap();
        let beam = &s.solved().beam;
        let at = s.solved().law.target().unwrap();
        let top = beam.pressure(at).norm();
        let near = v.main.window(&plane, plane.flat(at), 2e-3);
        assert!(near.len() > 300, "{}", near.len());
        for c in near {
            let (a, b) = v.main.cell(&plane, c % 300, c / 300);
            let off = f64::from(v.main.power[c]).sqrt() - beam.pressure(plane.at(a, b)).norm();
            assert!(off.abs() < 0.2 * top, "{a} {b}: {}", off / top);
        }
    }

    /// 20 × 20 elements 21 wavelengths wide: 20 MHz in water.
    fn countless() -> Config {
        let mut c = focused(20, 17.2e-3);
        c.medium = Medium::Water { temp_c: 20.0 };
        (c.spec.pitch, c.spec.radius, c.spec.freq_hz) = (1.72e-3, 0.776e-3, 20e6);
        c
    }

    #[test]
    fn more_waves_than_dots_give_the_mean_level() {
        let s = setup(countless());
        let v = view(&s);
        assert!(v.main.dots.is_some() && !v.main.shows_waves());
        let (_, plane) = v.main.built.unwrap();
        let [nx, ny] = v.main.texels();
        let part = 10;
        for (i, j) in [(12, 3), (15, 14), (9, 25), (2, 20), (28, 8)] {
            let mean: f32 = (0..part * part)
                .map(|n| v.main.power[(j * part + n / part) * nx + i * part + n % part])
                .sum::<f32>()
                / (part * part) as f32;
            // the same square with sixteen times the dots
            let at = |r: (f64, f64), i: usize, n: usize| {
                r.0 + (r.1 - r.0) * (i * part) as f64 / n as f64
            };
            let size = |r: (f64, f64), n: usize| (r.1 - r.0) * part as f64 / n as f64;
            let grid = Grid {
                origin: [at(plane.a, i, nx), plane.level, at(plane.b, j, ny)],
                u: [size(plane.a, nx), 0.0, 0.0],
                v: [0.0, 0.0, size(plane.b, ny)],
                nu: 160,
                nv: 160,
            };
            let all = raster::power(&s.solved().beam, &grid, 1);
            let want = all.iter().sum::<f32>() / all.len() as f32;
            let off = 10.0 * (mean / want).log10();
            assert!(off.abs() < 1.0, "{i} {j}: {off} dB");
        }
        // lobes 0.12° wide: the pattern has points for them
        assert!(v.cut.angles.len() > 6000);
        assert!(v.contour.is_empty(), "no focus, no outline");
    }

    #[test]
    fn a_shrunk_array_focuses_again() {
        let mut c = countless();
        panels::shrink(&mut c);
        let v = view(&setup(c.clone()));
        let f = v.facts.unwrap();
        let lambda = c.medium.wavelength(c.spec.freq_hz);
        assert!((c.spec.pitch / lambda - 0.5).abs() < 1e-9);
        assert!(f.width[0].unwrap() < lambda, "{:?}", f.width);
        assert!(
            f.pa > 0.9 * f.near_pa && f.side.unwrap().db < -9.0,
            "{:?}",
            f.side
        );
    }

    #[test]
    fn scales_keep_their_numbers_in_a_narrow_view() {
        let mut s = setup(Config::default());
        for size in [
            [600.0, 400.0],
            [700.0, 420.0],
            [800.0, 533.0],
            [1000.0, 667.0],
        ] {
            for mode in [Mode::Relative, Mode::Absolute] {
                let mut v = BeamView {
                    mode,
                    ..Default::default()
                };
                let words = crate::views::tests::words(&mut v, &mut s, size);
                assert!(words.len() > 20);
                for (text, r) in &words {
                    let inside = r.left() >= -0.5 && r.right() <= size[0] + 0.5;
                    assert!(inside, "{size:?}: {text} {r:?}");
                }
            }
        }
    }

    /// The view of a window of 900x600 with both panels open.
    #[test]
    fn a_narrow_view_keeps_its_words_apart() {
        let mut s = setup(Config::default());
        for (mode, title) in [
            (Mode::Wave, "Pressure now; side view z against x, y = 0 mm"),
            (Mode::Relative, "Level below the focus, dB; z against x"),
        ] {
            let mut v = BeamView {
                mode,
                ..Default::default()
            };
            let words = crate::views::tests::words(&mut v, &mut s, [290.0, 370.0]);
            assert!(words.iter().any(|w| w.0 == title), "{words:?}");
            assert!(words.iter().all(|w| w.0 != "near field ends"));
            let bad = crate::views::tests::collisions(&words);
            assert!(bad.is_empty(), "{bad:?}");
        }
    }

    #[test]
    fn only_waves_can_be_too_many() {
        let said = |mode: Mode, law: Law| {
            let mut c = focused(8, 0.08);
            c.medium = Medium::Tissue;
            c.spec.layout = Layout::Hex { rings: 10 };
            (c.spec.pitch, c.spec.radius, c.spec.freq_hz) = (4e-3, 1.9e-3, 1e6);
            c.law = law;
            let mut v = BeamView {
                mode,
                ..Default::default()
            };
            let words = crate::views::tests::words(&mut v, &mut setup(c), [800.0, 533.0]);
            let found = words.into_iter().find(|w| w.0.starts_with("Waves finer"));
            found.map(|w| w.0)
        };
        let focus = Law::Focus {
            at: [0.0, 0.0, 0.08],
        };
        assert_eq!(said(Mode::Relative, focus), None);
        assert!(said(Mode::Wave, focus).unwrap().contains("close-up"));
        assert!(!said(Mode::Wave, Law::Flat).unwrap().contains("close-up"));
    }

    /// Independent sums: research file, section E.
    #[test]
    fn focus_matches_published_sums() {
        for (n, z, lossless, width) in [
            (8, 0.1, 1454.6, 14.33e-3),
            (8, 0.2, 824.2, 26.68e-3),
            (16, 0.2, 2904.9, 14.32e-3),
        ] {
            let mut c = focused(n, z);
            c.spec.freq_hz = 40e3 * c.medium.c() / 343.21;
            let s = setup(c);
            let v = view(&s);
            let f = v.facts.unwrap();
            // undo absorption along the axis
            let pa = f.pa * (s.solved().beam.alpha * z).exp();
            assert!((pa / lossless - 1.0).abs() < 0.01, "{n} {z}: {pa}");
            for w in f.width {
                assert!((w.unwrap() / width - 1.0).abs() < 0.01, "{w:?}");
            }
            // outline spans the same width
            let x = |g: fn(f64, f64) -> f64, from: f64| {
                v.spot_contour.iter().flatten().map(|p| p.0).fold(from, g)
            };
            let across = x(f64::max, -1.0) - x(f64::min, 1.0);
            assert!((across / width - 1.0).abs() < 0.03, "{across}");
        }
    }

    /// Research file, limits table.
    #[test]
    fn grating_lobes_match_the_table() {
        for (deg, level, at) in [(10.0, -5.9, -43.19), (20.0, -1.9, -31.07)] {
            let mut c = focused(8, 0.1);
            // more columns: lobes at full height
            c.spec.layout = Layout::Grid { nx: 20, ny: 1 };
            steered(&mut c, deg);
            let s = setup(c);
            let f = view(&s).facts.unwrap();
            let lobe = f.side.unwrap();
            assert!(lobe.grating);
            assert!((lobe.db - level).abs() < 0.25, "{deg}: {lobe:?}");
            let (a, plane) = lobe.place();
            assert!((a.to_degrees() - at).abs() < 0.8, "{deg}: {a}");
            assert_eq!(plane, "in the x–z plane");
        }
    }

    /// Sum of the 331 waves apart from this program, 80 mm from the middle of the board: −8.12 dB
    /// at 26.07° in the y–z plane. The x–z plane alone shows −23.3 dB.
    #[test]
    fn the_worst_lobe_need_not_lie_in_the_picture() {
        let mut c = focused(8, 0.08);
        c.medium = Medium::Tissue;
        c.spec.layout = Layout::Hex { rings: 10 };
        (c.spec.pitch, c.spec.radius, c.spec.freq_hz) = (4e-3, 1.9e-3, 1e6);
        let s = setup(c);
        let v = view(&s);
        let lobe = v.facts.as_ref().unwrap().side.unwrap();
        assert!(lobe.grating && (lobe.db + 8.12).abs() < 0.15, "{lobe:?}");
        let (a, plane) = lobe.place();
        assert_eq!(plane, "in the y–z plane");
        assert!((a.to_degrees().abs() - 26.07).abs() < 0.3, "{a}");
        assert!(v.cut.fine.side.unwrap().1 < -20.0);
        // while the pointer drags the beam, without the search
        let quick = worst_known(&dragged(&s), &v.cut, [0.0, 0.0, 0.08], false).unwrap();
        assert!((quick.1 - lobe.db).abs() < 0.2, "{quick:?}");
        let rows = v.readout(&s.still());
        let at = rows.iter().position(|r| r.0 == "Worst grating lobe");
        assert_eq!(rows[at.unwrap() + 1].1, "in the y–z plane");
    }

    #[test]
    fn a_lobe_says_where_it_is() {
        let at = |x: f64, y: f64| {
            let z = (1.0 - x * x - y * y).sqrt();
            let to = [x, y, z];
            let lobe = Lobe {
                db: -7.0,
                to,
                grating: false,
            };
            let (a, plane) = lobe.place();
            (a.to_degrees().round(), plane)
        };
        assert_eq!(at(-0.5, 0.0), (-30.0, "in the x–z plane".into()));
        assert_eq!(at(0.0, 0.5), (30.0, "in the y–z plane".into()));
        assert_eq!(at(-0.4, 0.4), (34.0, "azimuth 135°".into()));
    }

    #[test]
    fn every_other_element_doubles_the_pitch() {
        // bat16: d = λ/2, then λ; beam at 30°
        let mut c = focused(8, 0.1);
        c.spec.layout = Layout::Line { n: 16 };
        c.spec.pitch = 4.29e-3;
        c.spec.radius = 1.3e-3;
        steered(&mut c, 30.0);
        assert!(grating(&setup(c.clone()).still()).is_empty());
        c.dead = (0..16).filter(|i| i % 2 == 1).collect();
        let s = setup(c.clone());
        let list = grating(&s.still());
        assert_eq!(list.len(), 1);
        // sin θ₋₁ = 0.5 − λ/(2d)
        let want = (0.5 - s.solved().wavelength / 8.58e-3).asin();
        assert!((list[0].1 - want).abs() < 1e-6);
        let f = view(&s).facts.unwrap();
        let lobe = f.side.unwrap();
        let (a, _) = lobe.place();
        assert!(lobe.db.abs() < 0.3 && (a - want).abs() < 0.02, "{lobe:?}");
        c.dead = vec![2, 3];
        assert_eq!(panels::live_pitch(&c), 4.29e-3);
    }

    #[test]
    fn even_row_has_thirteen_db_side_lobes() {
        let mut c = medical();
        c.law = Law::Flat;
        let s = setup(c);
        let v = view(&s);
        let f = v.facts.as_ref().unwrap();
        let lobe = f.side.unwrap();
        assert!((lobe.db - ROW_LOBE_DB).abs() < 0.2 && !lobe.grating);
        // −6 dB width 1.207 λ/W
        let w = 1.207 * s.solved().wavelength / (64.0 * s.cfg.spec.pitch);
        assert!((v.cut.fine.width.unwrap() / w - 1.0).abs() < 0.02);
    }

    #[test]
    fn phase_steps_cost_what_theory_says() {
        // average loss sinc(1/M); one focus varies
        for (m, mean) in [(4, -0.91), (8, -0.22), (16, -0.056)] {
            let mut c = focused(16, 0.15);
            c.phase_steps = m;
            let s = setup(c);
            let (db, _) = view(&s).facts.unwrap().steps.unwrap();
            assert!((db - mean).abs() < 0.5 * mean.abs(), "{m}: {db}");
        }
    }

    #[test]
    fn drive_table_lists_every_element() {
        let mut c = Config {
            phase_steps: 16,
            dead: vec![5],
            ..Default::default()
        };
        c.law = Law::Focus {
            at: [0.01, 0.0, 0.1],
        };
        let s = setup(c);
        let t = drive_table(&s.cfg, &s.solved().drive);
        let rows: Vec<Vec<f64>> = t
            .lines()
            .skip(1)
            .map(|l| l.split(',').map(|v| v.parse().unwrap()).collect())
            .collect();
        assert_eq!(rows.len(), 64);
        assert_eq!(rows[5][3], 0.0);
        for r in &rows {
            // step, phase and delay agree
            assert!((r[6] * 22.5 - r[4]).abs() < 0.01, "{r:?}");
            assert!(((r[4] / 360.0 * 25.0 + r[5]) % 25.0).abs() < 0.01, "{r:?}");
            assert!((0.0..16.0).contains(&r[6]));
        }
    }

    #[test]
    fn null_laws_are_judged_beside_the_null() {
        let mut c = focused(8, 0.08);
        c.law = Law::Vortex {
            at: [0.0, 0.0, 0.08],
            charge: 1,
        };
        let s = setup(c);
        let v = view(&s);
        let f = v.facts.as_ref().unwrap();
        assert!(f.dark && f.pa < 1e-4 * f.near_pa && f.beside.abs() > 2e-3);
        assert!(f.side.is_none() && f.width == [None; 2]);
        // the profile passes through the ring
        let top = v.profile.iter().map(|p| p.1).fold(0.0, f64::max);
        assert!(top >= 0.95 * f.near_pa);
    }

    #[test]
    fn clicks_aim_and_switch() {
        let mut v = BeamView::default();
        let mut c = Config {
            law: Law::Flat,
            ..Default::default()
        };
        v.request = Some([0.01, 0.0, 0.2]);
        v.toggle = Some(7);
        v.apply(&mut c);
        assert_eq!(c.law.target(), Some([0.01, 0.0, 0.2]));
        assert_eq!(c.dead, vec![7]);
        v.toggle = Some(7);
        v.apply(&mut c);
        assert!(c.dead.is_empty() && v.request.is_none());
        // far outside the map: held where the settings end
        v.request = Some([-1e5, 0.0, 1e5]);
        v.apply(&mut c);
        assert_eq!(c.law.target(), Some([-1e3, 0.0, 1e3]));
    }

    #[test]
    fn lobes_end_at_minima() {
        let v = [1.0, 3.0, 2.0, 5.0, 9.0, 4.0, 1.0, 2.0, 6.0, 5.0];
        assert_eq!(main_peak(&v, None), 4);
        assert_eq!(main_lobe(&v, 4), (2, 6));
        // aimed at the weaker lobe
        assert_eq!(main_peak(&v, Some(9)), 8);
        assert_eq!(main_lobe(&v, 8), (6, 9));
    }

    #[test]
    fn heights_are_rounded_up() {
        for (x, want) in [(0.161, 0.2), (0.2, 0.2), (0.083, 0.1), (110.0, 120.0)] {
            assert!((nice_up(x) / want - 1.0).abs() < 1e-12, "{x}");
        }
    }

    /// Also when the map is alone on show, and the other was never made.
    #[test]
    fn the_map_stays_under_the_pointer_that_aims() {
        let mut s = setup(focused(8, 0.1));
        let mut v = BeamView::default();
        let mut map = |s: &Setup, dragging: bool| {
            v.dragging = dragging;
            v.solve(&s.still(), [80, 80], None);
            v.main.built.unwrap().1
        };
        let before = map(&s, false);
        s.cfg.law = Law::Focus {
            at: [0.0, 0.0, 0.3],
        };
        s.solve();
        assert_eq!(map(&s, true), before);
        assert!(map(&s, false).b.1 > before.b.1);
    }

    #[test]
    fn a_hurried_map_is_refined_later() {
        let mut c = focused(16, 0.2);
        c.spec.pitch = 5e-3;
        let s = setup(c);
        let mut v = BeamView::default();
        v.solve(&dragged(&s), [200, 200], None);
        let few = v.main.cells.len();
        v.solve(&s.still(), [200, 200], None);
        assert!(v.main.cells.len() > 2 * few);
    }
}
