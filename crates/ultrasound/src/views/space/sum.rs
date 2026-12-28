//! Fast sums over the elements.
//!
//! Model of `sonic_core::Beam`, tabulated for small elements.
//! Values carry e^(+jk|p|): slow envelopes.

use sonic_core::raster::{self, Crowd};
use sonic_core::{Beam, C64};

/// Complex number, single precision.
pub(super) type C = [f32; 2];
/// Point, metres.
pub(super) type P = [f32; 3];

/// |v|²
#[inline]
pub(super) fn power(v: C) -> f32 {
    v[0] * v[0] + v[1] * v[1]
}

/// Distance from the array centre.
#[inline]
pub(super) fn len(p: &P) -> f32 {
    (p[0] * p[0] + p[1] * p[1] + p[2] * p[2]).sqrt()
}

/// Steps of the sine table.
const TURN: usize = 1024;
/// Absorption table: steps per neper, range.
const DECAY: (usize, usize) = (128, 80);
/// Points summed together, fits L1.
const BLOCK: usize = 1024;

/// One array, ready for many points.
#[derive(Clone, Debug, Default)]
pub(super) struct Kernel {
    els: Vec<P>,
    weights: Vec<C>,
    /// Cycles per metre, 1/λ.
    per_m: f64,
    alpha: f32,
    /// 2J₁(x)/x against sin²θ.
    piston: Vec<f32>,
    /// Elements with a near field of their own: no tables.
    wide: Option<Crowd>,
    turn: Vec<C>,
    /// e^(−x), no library call.
    decay: Vec<f32>,
}

/// Linear look-up at `u` steps.
///
/// By way of `i32`: that conversion vectorises.
#[inline(always)]
fn pick(table: &[f32], u: f32) -> f32 {
    let i = u as i32 as usize;
    let (a, b) = (table[i], table[i + 1]);
    a + (b - a) * (u - i as i32 as f32)
}

impl Kernel {
    pub fn new(beam: &Beam) -> Self {
        let ka = beam.ka;
        let wide = (beam.disc().near_field() > 0.0).then(|| Crowd::new(beam));
        let n = 256;
        let piston = (0..n + 2)
            .map(|i| sonic_core::piston(ka * (i as f64 / n as f64).sqrt()) as f32)
            .collect();
        let turn = (0..TURN + 2)
            .map(|i| {
                let a = std::f64::consts::TAU * i as f64 / TURN as f64;
                [a.cos() as f32, a.sin() as f32]
            })
            .collect();
        let decay = (0..DECAY.0 * DECAY.1 + 2)
            .map(|i| (-(i as f64) / DECAY.0 as f64).exp() as f32)
            .collect();
        let mut me = Self {
            decay,
            els: beam.elements.iter().map(|e| e.map(|x| x as f32)).collect(),
            weights: Vec::new(),
            per_m: beam.k / std::f64::consts::TAU,
            alpha: beam.alpha as f32,
            piston,
            wide,
            turn,
        };
        me.set_weights(&beam.weights);
        me
    }

    pub fn set_weights(&mut self, w: &[C64]) {
        self.weights.clear();
        self.weights
            .extend(w.iter().map(|c| [c.re as f32, c.im as f32]));
    }

    fn len(&self) -> usize {
        self.els.len()
    }

    /// Transfer × e^(jk·r0), unit strength.
    #[inline(always)]
    fn one(&self, e: &P, p: &P, r0: f32) -> C {
        let (dx, dy, dz) = (p[0] - e[0], p[1] - e[1], p[2] - e[2]);
        if dz < 0.0 {
            return [0.0; 2];
        }
        let rho2 = dx * dx + dy * dy;
        let r = (rho2 + dz * dz).sqrt().max(1e-9);
        let inv = 1.0 / r;
        let q = rho2 * inv * inv;
        let u = q.min(1.0) * (self.piston.len() - 2) as f32;
        let far = (self.alpha * r * DECAY.0 as f32).min((DECAY.0 * DECAY.1) as f32);
        let g = pick(&self.piston, u) * pick(&self.decay, far) * inv;
        let x = (r - r0) * self.per_m as f32;
        let x = x - (x as i32) as f32;
        let x = if x < 0.0 { x + 1.0 } else { x } * TURN as f32;
        let j = x as i32 as usize;
        let f = x - j as i32 as f32;
        let (a, b) = (self.turn[j], self.turn[j + 1]);
        [
            g * (a[0] + (b[0] - a[0]) * f),
            -g * (a[1] + (b[1] - a[1]) * f),
        ]
    }

    /// e^(jk|p|).
    fn carrier(&self, p: &P) -> C {
        let turns = p.iter().map(|x| f64::from(*x).powi(2)).sum::<f64>().sqrt() * self.per_m;
        let (s, c) = (std::f64::consts::TAU * turns.fract()).sin_cos();
        [c as f32, s as f32]
    }

    /// Every element's part at some points, added to `cache` one element after another.
    fn parts(&self, points: &[P], cache: &mut Vec<C>) {
        let Some(all) = &self.wide else {
            for e in &self.els {
                cache.extend(points.iter().map(|p| self.one(e, p, len(p))));
            }
            return;
        };
        let at: Vec<_> = points.iter().map(|p| p.map(f64::from)).collect();
        let turns: Vec<C> = points.iter().map(|p| self.carrier(p)).collect();
        let (mut re, mut im) = (vec![0.0; at.len()], vec![0.0; at.len()]);
        for n in 0..self.len() {
            all.one(n, &at, &mut re, &mut im);
            let parts = re.iter().zip(&im).zip(&turns);
            cache.extend(parts.map(|((a, b), [c, s])| [a * c - b * s, a * s + b * c]));
        }
    }

    /// Envelope p·e^(jk|p|), Pa.
    pub fn at(&self, p: &P) -> C {
        if let Some(all) = &self.wide {
            let [re, im] = all.at(&self.weights, p.map(f64::from));
            let [c, s] = self.carrier(p);
            return [re * c - im * s, re * s + im * c];
        }
        let r0 = len(p);
        let mut s = [0.0f32; 2];
        for (e, w) in self.els.iter().zip(&self.weights) {
            let t = self.one(e, p, r0);
            s[0] += w[0] * t[0] - w[1] * t[1];
            s[1] += w[0] * t[1] + w[1] * t[0];
        }
        s
    }

    /// Climb |p| from `start` inside a box.
    ///
    /// Returns the place and |p|².
    pub fn climb(&self, start: P, step: P, lo: &P, hi: &P) -> (P, f32) {
        let mag = |p: &P| power(self.at(p));
        let clamp = |p: P| [0, 1, 2].map(|i| p[i].clamp(lo[i], hi[i].max(lo[i])));
        let mut p = clamp(start);
        let mut best = mag(&p);
        let mut h = 1.0f32;
        for _ in 0..12 {
            let mut moved = false;
            for a in 0..3 {
                for s in [-h, h] {
                    let mut q = p;
                    q[a] += s * step[a];
                    let q = clamp(q);
                    let m = mag(&q);
                    if m > best {
                        (p, best, moved) = (q, m, true);
                    }
                }
            }
            if !moved {
                h *= 0.5;
            }
        }
        (p, best)
    }
}

/// Envelope values on a list of points.
#[derive(Clone, Debug, Default)]
pub(super) struct Field {
    pub pts: Vec<P>,
    pub val: Vec<C>,
    /// Transfers: blocks of points, per element.
    cache: Vec<C>,
}

impl Field {
    fn set_points(&mut self, pts: Vec<P>) {
        self.val.clear();
        self.val.resize(pts.len(), [0.0; 2]);
        self.pts = pts;
        self.cache.clear();
    }

    /// Sum without a cache, `from..to`.
    fn direct(&mut self, k: &Kernel, from: usize, to: usize) {
        let (out, points) = (&mut self.val[from..to], &self.pts[from..to]);
        let work = |start: usize, out: &mut [C]| {
            for (v, p) in out.iter_mut().zip(&points[start..]) {
                *v = k.at(p);
            }
        };
        if k.wide.is_some() && out.len() > 64 {
            // each part of these takes longer
            raster::share(out, 64, work);
        } else {
            work(0, out);
        }
    }

    /// Store every element's transfer.
    fn build(&mut self, k: &Kernel) {
        self.cache.clear();
        self.cache.reserve(self.pts.len() * k.len());
        for block in self.pts.chunks(BLOCK) {
            k.parts(block, &mut self.cache);
        }
    }

    /// New drive, same geometry.
    fn resum(&mut self, k: &Kernel) {
        let blocks = self.cache.chunks(BLOCK * k.len());
        for (out, block) in self.val.chunks_mut(BLOCK).zip(blocks) {
            let m = out.len();
            out.fill([0.0; 2]);
            for (t, w) in block.chunks(m).zip(&k.weights) {
                for (o, t) in out.iter_mut().zip(t) {
                    o[0] += w[0] * t[0] - w[1] * t[1];
                    o[1] += w[0] * t[1] + w[1] * t[0];
                }
            }
        }
    }
}

/// How finely to sample.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Detail {
    /// Geometry changes now: coarse, uncached.
    Moving,
    /// Only the drive changes: cached.
    Live,
    /// Nothing changes: fine, over some frames.
    Still,
}

/// Samples that sharpen when left alone.
#[derive(Clone, Debug, Default)]
pub(super) struct Adaptive<G> {
    quick: Field,
    quick_grid: Option<G>,
    fine: Field,
    fine_grid: Option<G>,
    /// Fine points done so far.
    next: usize,
    refined: bool,
    quiet: u8,
    geo: Option<u64>,
    drive: u64,
}

impl<G> Adaptive<G> {
    /// Bring up to date; true: new data.
    ///
    /// `quota`: evaluations allowed for refining; with 0 it is left to others.
    pub fn update(
        &mut self,
        geo: u64,
        drive: u64,
        k: &Kernel,
        lay: impl Fn(Detail) -> (G, Vec<P>),
        quota: usize,
    ) -> bool {
        if self.geo != Some(geo) {
            let (g, pts) = lay(Detail::Moving);
            self.quick.set_points(pts);
            self.quick.direct(k, 0, self.quick.pts.len());
            self.quick_grid = Some(g);
            self.geo = Some(geo);
        } else if self.drive != drive {
            if self.quick.cache.is_empty() {
                let (g, pts) = lay(Detail::Live);
                self.quick.set_points(pts);
                self.quick.build(k);
                self.quick_grid = Some(g);
            }
            self.quick.resum(k);
        } else {
            return self.refine(k, lay, quota);
        }
        self.drive = drive;
        self.refined = false;
        self.next = 0;
        self.quiet = 0;
        self.fine_grid = None;
        true
    }

    fn refine(&mut self, k: &Kernel, lay: impl Fn(Detail) -> (G, Vec<P>), quota: usize) -> bool {
        self.quiet = self.quiet.saturating_add(1);
        if self.refined || !self.at_rest() || quota == 0 {
            return false;
        }
        if self.fine_grid.is_none() {
            let (g, pts) = lay(Detail::Still);
            self.fine.set_points(pts);
            self.fine_grid = Some(g);
        }
        let n = self.fine.pts.len();
        let to = (self.next + (quota / k.len().max(1)).max(64)).min(n);
        self.fine.direct(k, self.next, to);
        self.next = to;
        self.refined = to == n;
        self.refined
    }

    /// Nothing changed for some frames.
    pub fn at_rest(&self) -> bool {
        self.quiet >= 3
    }

    /// Work left to do.
    pub fn busy(&self) -> bool {
        !self.refined
    }

    pub fn is_fine(&self) -> bool {
        self.refined
    }

    /// The best data there is.
    pub fn shown(&self) -> Option<(&G, &Field)> {
        if self.refined {
            self.fine_grid.as_ref().map(|g| (g, &self.fine))
        } else {
            self.quick_grid.as_ref().map(|g| (g, &self.quick))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sonic_core::{ArraySpec, Law, Layout, Medium};

    fn beam(spec: &ArraySpec, medium: &Medium, law: Law) -> Beam {
        let k = std::f64::consts::TAU / medium.wavelength(spec.freq_hz);
        Beam::new(spec, medium, &law.drive(&spec.positions(), k))
    }

    /// Undo the carrier.
    fn full(v: C, p: &P, k: f64) -> C64 {
        let r = p.iter().map(|x| (*x as f64).powi(2)).sum::<f64>().sqrt();
        C64::new(v[0] as f64, v[1] as f64) * C64::from_polar(1.0, -k * r)
    }

    #[test]
    fn sums_match_the_core_model() {
        let cases = [
            (ArraySpec::default(), Medium::default(), 0.1),
            (
                ArraySpec {
                    layout: Layout::Line { n: 63 },
                    pitch: 0.2567e-3,
                    radius: 0.12e-3,
                    freq_hz: 3.0e6,
                    source_pa_m: 50.0,
                },
                Medium::Tissue,
                0.03,
            ),
            // wide pistons have a near field of their own
            (
                ArraySpec {
                    freq_hz: 500.0e3,
                    ..ArraySpec::default()
                },
                Medium::default(),
                0.1,
            ),
        ];
        for (spec, medium, z) in cases {
            let law = Law::Focus {
                at: [0.1 * z, -0.05 * z, z],
            };
            let b = beam(&spec, &medium, law);
            let k = Kernel::new(&b);
            let z = z as f32;
            let mut f = Field::default();
            f.set_points(
                (0..2500)
                    .map(|i| {
                        let i = i as f32;
                        [
                            0.5 * z * (i * 0.37).sin(),
                            0.5 * z * (i * 0.73).cos(),
                            z * (0.2 + 0.0004 * i),
                        ]
                    })
                    .chain([[0.1 * z, -0.05 * z, z]])
                    .collect(),
            );
            f.direct(&k, 0, f.pts.len());
            let top = b.pressure([0.1 * z as f64, -0.05 * z as f64, z as f64]);
            let mut worst = 0.0f64;
            for (p, v) in f.pts.iter().zip(&f.val).step_by(41) {
                let want = b.pressure(p.map(|x| x as f64));
                worst = worst.max((full(*v, p, b.k) - want).norm() / top.norm());
            }
            assert!(worst < 2e-3, "{:?}: {worst}", spec.layout);
            // cached sum equals the direct one
            let direct = f.val.clone();
            f.build(&k);
            f.resum(&k);
            for (a, b) in direct.iter().zip(&f.val) {
                let d = (a[0] - b[0]).hypot(a[1] - b[1]);
                assert!((d as f64) < 1e-3 * top.norm());
            }
        }
    }

    #[test]
    fn climbing_finds_the_focus() {
        let at = [0.01, 0.0, 0.06];
        let b = beam(&ArraySpec::default(), &Medium::default(), Law::Focus { at });
        let k = Kernel::new(&b);
        let (p, m) = k.climb(
            [0.005, 0.004, 0.066],
            [0.004; 3],
            &[-0.1, -0.1, 0.02],
            &[0.1; 3],
        );
        let there = b.pressure(p.map(|x| x as f64)).norm();
        assert!(((m as f64).sqrt() / there - 1.0).abs() < 1e-3);
        assert!(there >= 0.999 * b.pressure(at).norm());
        assert!((p[0] - 0.01).abs() < 2e-3 && p[1].abs() < 1e-3, "{p:?}");
    }

    #[test]
    fn adaptive_goes_quick_cached_fine() {
        let b = beam(
            &ArraySpec::default(),
            &Medium::default(),
            Law::Focus {
                at: [0.0, 0.0, 0.1],
            },
        );
        let k = Kernel::new(&b);
        let lay = |d: Detail| {
            let n = match d {
                Detail::Moving => 10,
                Detail::Live => 20,
                Detail::Still => 1000,
            };
            (n, vec![[0.0, 0.0, 0.1]; n])
        };
        let mut a = Adaptive::default();
        assert!(a.update(1, 1, &k, lay, 0));
        assert_eq!(*a.shown().unwrap().0, 10);
        assert!(a.update(1, 2, &k, lay, 0));
        assert_eq!(*a.shown().unwrap().0, 20);
        let mut frames = 0;
        while !a.update(1, 2, &k, lay, 64 * 300) {
            frames += 1;
            assert!(frames < 10);
        }
        assert_eq!(*a.shown().unwrap().0, 1000);
        assert!(!a.busy());
        // idle afterwards
        assert!(!a.update(1, 2, &k, lay, 1 << 20));
        assert!(a.update(2, 2, &k, lay, 0));
        assert!(a.busy());
    }
}
