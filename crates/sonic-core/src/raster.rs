//! Fields on many points at once, over all processor cores.
//!
//! Every value is a sum over the elements, so its cost does not depend on the
//! frequency. What a high frequency needs is more samples: where a dot of a
//! picture holds several waves, one sample says nothing, and the mean power of
//! some spread over the dot is taken.

use std::num::NonZero;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread::JoinHandle;

use crate::disc::{turned, Disc, BLOCK};
use crate::{Beam, C32, V3};

/// All elements of an array, seen from one point after another.
#[derive(Clone, Debug)]
pub struct Crowd {
    disc: Disc,
    /// Places in blocks; the last is filled up with copies of the last element.
    x: Vec<[f64; BLOCK]>,
    y: Vec<[f64; BLOCK]>,
}

impl Crowd {
    pub fn new(beam: &Beam) -> Self {
        let blocks = |c: usize| {
            let part = |p: &[V3]| std::array::from_fn(|i| p[i.min(p.len() - 1)][c]);
            beam.elements.chunks(BLOCK).map(part).collect()
        };
        Self {
            disc: beam.disc(),
            x: blocks(0),
            y: blocks(1),
        }
    }

    fn each(&self, p: V3, mut take: impl FnMut(usize, &[f32; BLOCK], &[f32; BLOCK])) {
        let (mut re, mut im) = ([0.0; BLOCK], [0.0; BLOCK]);
        for (b, (x, y)) in self.x.iter().zip(&self.y).enumerate() {
            let side2 = std::array::from_fn(|i| (p[0] - x[i]).powi(2) + (p[1] - y[i]).powi(2));
            self.disc.waves(&side2, &[p[2]; BLOCK], &mut re, &mut im);
            take(b * BLOCK, &re, &im);
        }
    }

    /// Pressure under these weights, one for each element.
    pub fn at(&self, weights: &[[f32; 2]], p: V3) -> [f32; 2] {
        let mut sum = [0.0f32; 2];
        self.each(p, |start, re, im| {
            for ((w, r), i) in weights[start..].iter().zip(re).zip(im) {
                sum[0] += w[0] * r - w[1] * i;
                sum[1] += w[0] * i + w[1] * r;
            }
        });
        sum
    }

    /// Pressure if all arrived in phase.
    pub fn in_phase(&self, weights: &[[f32; 2]], p: V3) -> f32 {
        // no `hypot`: a library call for each element
        let size = |a: f32, b: f32| (a * a + b * b).sqrt();
        let mut sum = 0.0;
        self.each(p, |start, re, im| {
            for ((w, r), i) in weights[start..].iter().zip(re).zip(im) {
                sum += size(w[0], w[1]) * size(*r, *i);
            }
        });
        sum
    }

    /// One element's wave at a row of points, unit source strength.
    pub fn one(&self, n: usize, points: &[V3], re: &mut [f32], im: &mut [f32]) {
        let [x, y] = [&self.x, &self.y].map(|c| c[n / BLOCK][n % BLOCK]);
        let (mut r, mut m) = ([0.0; BLOCK], [0.0; BLOCK]);
        let out = re.chunks_mut(BLOCK).zip(im.chunks_mut(BLOCK));
        for (p, (re, im)) in points.chunks(BLOCK).zip(out) {
            let at = |i: usize| p[i.min(p.len() - 1)];
            let side2 = std::array::from_fn(|i| (at(i)[0] - x).powi(2) + (at(i)[1] - y).powi(2));
            let high = std::array::from_fn(|i| at(i)[2]);
            self.disc.waves(&side2, &high, &mut r, &mut m);
            re.copy_from_slice(&r[..re.len()]);
            im.copy_from_slice(&m[..im.len()]);
        }
    }
}

/// Add up all elements at up to `BLOCK` points.
fn sum(beam: &Beam, disc: &Disc, at: &[[f64; BLOCK]; 3]) -> [[f32; BLOCK]; 2] {
    let (mut a, mut b) = ([0.0f32; BLOCK], [0.0f32; BLOCK]);
    let (mut re, mut im) = ([0.0; BLOCK], [0.0; BLOCK]);
    let [x, y, z] = at;
    for (e, w) in beam.elements.iter().zip(&beam.weights) {
        let w = [w.re as f32, w.im as f32];
        if w == [0.0; 2] {
            continue;
        }
        let side2 = std::array::from_fn(|i| (x[i] - e[0]).powi(2) + (y[i] - e[1]).powi(2));
        disc.waves(&side2, z, &mut re, &mut im);
        for i in 0..BLOCK {
            a[i] += w[0] * re[i] - w[1] * im[i];
            b[i] += w[0] * im[i] + w[1] * re[i];
        }
    }
    [a, b]
}

/// Threads for one job.
fn crew() -> usize {
    std::thread::available_parallelism().map_or(1, NonZero::get)
}

/// Fill `out` in pieces of `piece`, on all cores. `work` gets the place of a piece's first item.
pub fn share<T: Send>(out: &mut [T], piece: usize, work: impl Fn(usize, &mut [T]) + Sync) {
    let parts = Mutex::new(out.chunks_mut(piece).enumerate());
    let next = || parts.lock().unwrap_or_else(PoisonError::into_inner).next();
    let run = || {
        profiling::scope!("one thread of many");
        while let Some((i, part)) = next() {
            work(i * piece, part);
        }
    };
    std::thread::scope(|s| {
        for _ in 1..crew() {
            s.spawn(run);
        }
        run();
    });
}

/// Pressure at each point, Pa.
pub fn pressures(beam: &Beam, points: &[V3]) -> Vec<C32> {
    profiling::scope!("sound at points");
    let disc = beam.disc();
    let mut out = vec![C32::default(); points.len()];
    share(&mut out, BLOCK, |start, out| {
        let at = |i: usize| points[start + i.min(out.len() - 1)];
        let place = std::array::from_fn(|c| std::array::from_fn(|i| at(i)[c]));
        let [re, im] = sum(beam, &disc, &place);
        for ((o, r), i) in out.iter_mut().zip(re).zip(im) {
            *o = C32::new(r, i);
        }
    });
    out
}

/// Far-field strengths towards unit vectors, Pa·m, as `Beam::far`.
pub fn strengths(beam: &Beam, towards: &[V3]) -> Vec<C32> {
    profiling::scope!("far field");
    let turns = beam.k / std::f64::consts::TAU;
    let mut out = vec![C32::default(); towards.len()];
    share(&mut out, BLOCK, |start, out| {
        let last = out.len() - 1;
        let at = |i: usize| towards[start + i.min(last)];
        let u: [f64; BLOCK] = std::array::from_fn(|i| at(i)[0]);
        let v: [f64; BLOCK] = std::array::from_fn(|i| at(i)[1]);
        let (mut a, mut b) = ([0.0f64; BLOCK], [0.0f64; BLOCK]);
        for (e, w) in beam.elements.iter().zip(&beam.weights) {
            for i in 0..BLOCK {
                let [c, s] = turned(-turns * (e[0] * u[i] + e[1] * v[i]));
                a[i] += w.re * c - w.im * s;
                b[i] += w.re * s + w.im * c;
            }
        }
        for (i, o) in out.iter_mut().enumerate() {
            let front = if at(i)[2] < 0.0 { 0.0 } else { 1.0 };
            let g = front * crate::piston(beam.ka * u[i].hypot(v[i]));
            *o = C32::new((g * a[i]) as f32, (g * b[i]) as f32);
        }
    });
    out
}

/// Dots of a flat picture; dot (i, j) is centred at `origin + u·(i+½)/nu + v·(j+½)/nv`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Grid {
    pub origin: V3,
    pub u: V3,
    pub v: V3,
    pub nu: usize,
    pub nv: usize,
}

/// Where in dot (i, j) sample `n` goes, each way within ±½.
///
/// Successive samples fill the dot evenly; neighbours start elsewhere, so that no pattern shows.
fn within(i: usize, j: usize, n: usize) -> [f64; 2] {
    let mix = |seed: u64| {
        let mut h = (i as u64) << 32 ^ j as u64 ^ seed;
        h = (h ^ h >> 31).wrapping_mul(0x9e37_79b9_7f4a_7c15);
        h = (h ^ h >> 29).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        (h >> 11) as f64 / (1u64 << 53) as f64
    };
    // the plane's golden ratio
    let step = [0.754_877_666_246_693, 0.569_840_290_998_053];
    [0, 1].map(|c| (mix(c as u64 * 0x5851_f42d) + n as f64 * step[c]).fract() - 0.5)
}

impl Grid {
    /// Pressure in row `j`: at the dots' centres, or at sample `n` of each.
    fn row(&self, beam: &Beam, disc: &Disc, j: usize, sample: Option<usize>, out: &mut [C32]) {
        for (b, out) in out.chunks_mut(BLOCK).enumerate() {
            let mut at = [[0.0; BLOCK]; 3];
            for l in 0..BLOCK {
                let i = b * BLOCK + l.min(out.len() - 1);
                let [di, dj] = sample.map_or([0.0; 2], |n| within(i, j, n));
                let s = (i as f64 + 0.5 + di) / self.nu as f64;
                let t = (j as f64 + 0.5 + dj) / self.nv as f64;
                for (c, line) in at.iter_mut().enumerate() {
                    line[l] = self.origin[c] + s * self.u[c] + t * self.v[c];
                }
            }
            let [re, im] = sum(beam, disc, &at);
            for ((o, r), i) in out.iter_mut().zip(re).zip(im) {
                *o = C32::new(r, i);
            }
        }
    }

    /// Longer side of a dot, metres.
    pub fn dot(&self) -> f64 {
        (crate::norm(self.u) / self.nu as f64).max(crate::norm(self.v) / self.nv as f64)
    }

    /// Samples a dot needs: one if it holds less than a quarter of a wave.
    pub fn samples(&self, wavelength: f64) -> usize {
        if self.dot() <= 0.25 * wavelength {
            1
        } else {
            4
        }
    }
}

/// Mean of |p|² in every dot, by `samples` of each. Returns when done.
pub fn power(beam: &Beam, grid: &Grid, samples: usize) -> Vec<f32> {
    profiling::scope!("beam map");
    let disc = beam.disc();
    let mut out = vec![0.0; grid.nu * grid.nv];
    share(&mut out, grid.nu.max(1), |start, out| {
        let mut row = vec![C32::default(); out.len()];
        for n in 0..samples {
            grid.row(beam, &disc, start / grid.nu, Some(n), &mut row);
            for (o, p) in out.iter_mut().zip(&row) {
                *o += p.norm_sqr() / samples as f32;
            }
        }
    });
    out
}

/// What a job has worked out so far.
#[derive(Clone, Debug, Default)]
pub struct Progress {
    /// Sum of |p|² over the samples taken of each dot.
    pub power: Vec<f32>,
    /// Samples taken of the dots of each row.
    pub taken: Vec<u16>,
    /// Pressure at the dots' centres, if one sample is enough.
    pub field: Vec<C32>,
}

struct Shared {
    stop: AtomicBool,
    /// Next row of the next sample.
    next: AtomicUsize,
    done: AtomicUsize,
    progress: Mutex<Progress>,
}

/// A picture worked out in the background. Dropping it stops the work.
pub struct Job {
    shared: Arc<Shared>,
    threads: Vec<JoinHandle<()>>,
    /// Rows times samples.
    all: usize,
    seen: usize,
}

impl Job {
    pub fn start(beam: &Beam, grid: Grid, samples: usize) -> Self {
        let shared = Arc::new(Shared {
            stop: AtomicBool::new(false),
            next: AtomicUsize::new(0),
            done: AtomicUsize::new(0),
            progress: Mutex::new(Progress {
                power: vec![0.0; grid.nu * grid.nv],
                taken: vec![0; grid.nv],
                field: match samples {
                    1 => vec![C32::default(); grid.nu * grid.nv],
                    _ => Vec::new(),
                },
            }),
        });
        let all = grid.nv * samples;
        // the window keeps a core, if there are some
        let threads = (0..(crew() - 1).max(2)).filter_map(|_| {
            let (shared, beam) = (shared.clone(), beam.clone());
            let work = move || shared.work(&beam, &grid, samples);
            let name = "ultrasound".to_owned();
            std::thread::Builder::new().name(name).spawn(work).ok()
        });
        Self {
            threads: threads.collect(),
            shared,
            all,
            seen: 0,
        }
    }

    /// The state now, if it has changed since the last call.
    pub fn take(&mut self) -> Option<Progress> {
        let done = self.shared.done.load(Ordering::Acquire);
        (done != self.seen).then(|| {
            self.seen = done;
            self.shared.lock().clone()
        })
    }

    /// Everything has been taken.
    pub fn over(&self) -> bool {
        self.seen >= self.all || self.threads.is_empty()
    }
}

impl Drop for Job {
    fn drop(&mut self) {
        self.shared.stop.store(true, Ordering::Relaxed);
        // no waiting: each thread ends after its row
    }
}

impl Shared {
    fn lock(&self) -> std::sync::MutexGuard<'_, Progress> {
        self.progress.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn work(&self, beam: &Beam, grid: &Grid, samples: usize) {
        profiling::scope!("beam map");
        let (disc, n) = (beam.disc(), grid.nu);
        let mut row = vec![C32::default(); n];
        // rows far apart come after each other: the whole picture sharpens at once
        let stride = (1..)
            .map(|i| (0.618 * grid.nv as f64) as usize + i)
            .find(|s| gcd(*s, grid.nv) == 1)
            .unwrap_or(1);
        while !self.stop.load(Ordering::Relaxed) {
            let i = self.next.fetch_add(1, Ordering::Relaxed);
            if i >= grid.nv * samples {
                return;
            }
            let (sample, j) = (i / grid.nv, i % grid.nv * stride % grid.nv);
            let sample = (samples > 1).then_some(sample);
            grid.row(beam, &disc, j, sample, &mut row);
            let mut p = self.lock();
            p.taken[j] += 1;
            for (o, p) in p.power[j * n..(j + 1) * n].iter_mut().zip(&row) {
                *o += p.norm_sqr();
            }
            if sample.is_none() {
                p.field[j * n..(j + 1) * n].copy_from_slice(&row);
            }
            drop(p);
            self.done.fetch_add(1, Ordering::Release);
        }
    }
}

fn gcd(a: usize, b: usize) -> usize {
    if b == 0 {
        a
    } else {
        gcd(b, a % b)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::field::piston_exact;
    use crate::{sub, unit, ArraySpec, Law, Layout, Medium, C64};

    /// 20 × 20 elements of 1.5 mm in water at 20 MHz, as set by the sliders.
    fn wide() -> Beam {
        let spec = ArraySpec {
            layout: Layout::Grid { nx: 20, ny: 20 },
            pitch: 1.72e-3,
            radius: 0.776e-3,
            freq_hz: 20e6,
            source_pa_m: 640.0,
        };
        let medium = Medium::Water { temp_c: 20.0 };
        let k = std::f64::consts::TAU / medium.wavelength(spec.freq_hz);
        let law = Law::Focus {
            at: [0.0, 0.0, 17.2e-3],
        };
        Beam::new(&spec, &medium, &law.drive(&spec.positions(), k))
    }

    #[test]
    fn sums_agree_with_the_exact_elements() {
        let beam = wide();
        let points: Vec<V3> = (0..90)
            .map(|i| {
                let t = i as f64 / 89.0;
                [30e-3 * (t - 0.4), 4e-3 * t, 1e-3 + 40e-3 * t * t]
            })
            .collect();
        let w: Vec<[f32; 2]> = beam
            .weights
            .iter()
            .map(|w| [w.re as f32, w.im as f32])
            .collect();
        let crowd = Crowd::new(&beam);
        let all = pressures(&beam, &points);
        for (p, got) in points.iter().zip(&all) {
            let each = beam.elements.iter().zip(&beam.weights);
            let want: C64 = each
                .map(|(e, w)| w * piston_exact(beam.k, beam.alpha, beam.radius(), sub(*p, *e)))
                .sum();
            // the plane wave in front of one element
            let level = 640.0 * 2.0 / (beam.ka * beam.radius());
            let e = (*got - C32::new(want.re as f32, want.im as f32)).norm() as f64;
            assert!(e < 0.02 * level, "{p:?}: {got} for {want}, level {level}");
            let own = beam.pressure(*p) - want;
            assert!(own.norm() < 0.02 * level, "{p:?}: {own}");
            let [a, b] = crowd.at(&w, *p);
            assert!((C32::new(a, b) - got).norm() < 1e-3 * level as f32);
            assert!(crowd.in_phase(&w, *p) >= got.norm() * 0.999);
        }
        let (mut re, mut im) = (vec![0.0; 90], vec![0.0; 90]);
        crowd.one(133, &points, &mut re, &mut im);
        for (i, p) in points.iter().enumerate() {
            let t = beam.transfer(133, *p);
            let e = (t.re - re[i] as f64).hypot(t.im - im[i] as f64);
            assert!(e < 1e-4 * 2.0 / (beam.ka * beam.radius()), "{e}");
        }
    }

    #[test]
    fn waves_arrive_in_phase_at_the_focus() {
        let (spec, air) = (ArraySpec::default(), Medium::default());
        let at = [0.02, 0.0, 0.1];
        let k = std::f64::consts::TAU / air.wavelength(spec.freq_hz);
        let drive = Law::Focus { at }.drive(&spec.positions(), k);
        let beam = Beam::new(&spec, &air, &drive);
        let w: Vec<[f32; 2]> = beam
            .weights
            .iter()
            .map(|w| [w.re as f32, w.im as f32])
            .collect();
        let crowd = Crowd::new(&beam);
        let ratio = |p: V3| {
            let [a, b] = crowd.at(&w, p);
            a.hypot(b) / crowd.in_phase(&w, p)
        };
        assert!((ratio(at) - 1.0).abs() < 1e-5, "{}", ratio(at));
        assert!(ratio([-0.02, 0.0, 0.1]) < 0.5);
    }

    #[test]
    fn far_strengths() {
        let beam = wide();
        let towards: Vec<V3> = (0..150).map(|i| unit(0.012 * i as f64, 0.4)).collect();
        for (u, got) in towards.iter().zip(strengths(&beam, &towards)) {
            let want = beam.far(*u);
            let e = (want.re - got.re as f64).hypot(want.im - got.im as f64);
            assert!(e < 1e-3 * 640.0 * 20.0, "{u:?}: {got} {want}");
        }
        assert_eq!(strengths(&beam, &[[0.0, 0.0, -1.0]])[0].norm(), 0.0);
    }

    /// Energy is what a plane across the beam receives, however few dots it has.
    #[test]
    fn coarse_dots_keep_the_power() {
        let beam = wide();
        let mean = |nu: usize, samples: usize| {
            let grid = Grid {
                origin: [-6e-3, -6e-3, 17.2e-3],
                u: [12e-3, 0.0, 0.0],
                v: [0.0, 12e-3, 0.0],
                nu,
                nv: nu,
            };
            assert_eq!(grid.samples(beam.wavelength()), samples, "{}", grid.dot());
            let p = power(&beam, &grid, samples);
            p.iter().sum::<f32>() / p.len() as f32
        };
        let (fine, coarse) = (mean(700, 1), mean(90, 4));
        assert!((coarse / fine - 1.0).abs() < 0.05, "{fine} {coarse}");
    }

    #[test]
    fn a_job_ends_and_can_be_dropped() {
        let beam = wide();
        let grid = Grid {
            origin: [-20e-3, 0.0, 0.0],
            u: [40e-3, 0.0, 0.0],
            v: [0.0, 0.0, 30e-3],
            nu: 70,
            nv: 31,
        };
        let mut job = Job::start(&beam, grid, 4);
        let mut last = Progress::default();
        let start = std::time::Instant::now();
        while !job.over() && start.elapsed().as_secs() < 60 {
            last = job.take().unwrap_or(last);
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
        assert!(last.taken.iter().all(|n| *n == 4), "{:?}", last.taken);
        assert!(last.field.is_empty());
        for (sum, once) in last.power.iter().zip(power(&beam, &grid, 4)) {
            assert!((sum / 4.0 - once).abs() <= 1e-3 * once.max(1.0));
        }
        drop(Job::start(
            &beam,
            Grid {
                nu: 4000,
                nv: 4000,
                ..grid
            },
            8,
        ));
    }

    #[test]
    fn samples_stay_in_their_dot_and_spread() {
        for n in 0..8 {
            let [a, b] = within(3, 9, n);
            assert!(a.abs() <= 0.5 && b.abs() <= 0.5);
        }
        let all: Vec<f64> = (0..400).map(|i| within(i, 7, 0)[0]).collect();
        assert!((all.iter().sum::<f64>() / 400.0).abs() < 0.05);
    }
}
