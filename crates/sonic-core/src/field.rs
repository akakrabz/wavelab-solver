//! Steady-state pressure of a driven array.

use std::f64::consts::{PI, TAU};

use crate::disc::{Disc, BLOCK, SMALL};
use crate::{norm, sub, ArraySpec, Drive, Medium, C32, C64, V3};

/// Series terms of 2J₁(x)/x in x²/4.
pub(crate) const SERIES: [f64; 32] = {
    let mut c = [1.0; 32];
    let mut k = 1;
    while k < 32 {
        c[k] = -c[k - 1] / (k * (k + 1)) as f64;
        k += 1;
    }
    c
};

/// Hankel's large-x terms for J₁.
pub(crate) const HANKEL: [f64; 18] = {
    let mut a = [1.0; 18];
    let mut k = 1;
    while k < 18 {
        let odd = (2 * k - 1) as f64;
        a[k] = a[k - 1] * (4.0 - odd * odd) / (8.0 * k as f64);
        k += 1;
    }
    a
};

/// Far-field directivity of a baffled piston.
///
/// 2J₁(x)/x with x = ka·sin θ.
pub fn piston(x: f64) -> f64 {
    piston_sq(0.25 * x * x)
}

/// The same from y = x²/4.
fn piston_sq(y: f64) -> f64 {
    let terms = match y {
        _ if y < 1.0 => 8,
        _ if y < 4.0 => 12,
        _ if y < 36.0 => 32,
        _ => {
            let x = 2.0 * y.sqrt();
            return 2.0 * j1_large(x) / x;
        }
    };
    // even and odd terms side by side
    let (yy, mut even, mut odd) = (y * y, 0.0, 0.0);
    for c in SERIES[..terms].as_chunks::<2>().0.iter().rev() {
        even = even * yy + c[0];
        odd = odd * yy + c[1];
    }
    even + y * odd
}

fn j1_large(x: f64) -> f64 {
    let v = 1.0 / x;
    let w = -v * v;
    let (mut p, mut q) = (0.0, 0.0);
    for k in (0..HANKEL.len() / 2).rev() {
        p = p * w + HANKEL[2 * k];
        q = q * w + HANKEL[2 * k + 1];
    }
    let (s, c) = (x - 0.75 * PI).sin_cos();
    (2.0 / (PI * x)).sqrt() * (p * c - q * v * s)
}

/// Exact baffled piston, unit source strength: what the fast formulas are tested against.
///
/// Rayleigh integral reduced to the rim.
/// `rel` is measured from its centre.
#[cfg(test)]
pub(crate) fn piston_exact(k: f64, alpha: f64, radius: f64, rel: V3) -> C64 {
    if rel[2] < 0.0 {
        return C64::new(0.0, 0.0);
    }
    let (a, z, off) = (radius, rel[2], rel[0].hypot(rel[1]));
    // e^(−γR): absorption and phase
    let g = C64::new(alpha, k);
    let axial = (-g * z).exp();
    // sharpness of the rim integrand
    let near = ((off - a).hypot(z) / a).max(1e-3);
    let n = 24 + (2.0 * k * a) as usize + (8.0 / near).min(2000.0) as usize;
    let mut sum = C64::new(0.0, 0.0);
    for i in 0..=n {
        let cos = (PI * i as f64 / n as f64).cos();
        // squared distance rim to axis point
        let d2 = a * a + off * off - 2.0 * a * off * cos;
        if d2 <= 1e-18 * a * a {
            continue;
        }
        let turn = a * (a - off * cos) / d2;
        let ends = if i == 0 || i == n { 0.5 } else { 1.0 };
        sum += (axial - (-g * (z * z + d2).sqrt()).exp()) * (turn * ends);
    }
    // disc mean of e^(−γR)/R
    sum * (TAU / n as f64) / (g * PI * a * a)
}

/// Ready-to-evaluate array and drive.
///
/// Model: spherical wave × piston directivity; near a wide element its own near field.
#[derive(Clone, Debug)]
pub struct Beam {
    pub elements: Vec<V3>,
    /// Source strengths, Pa·m, with phase.
    pub weights: Vec<C64>,
    pub k: f64,
    /// Absorption, Np/m.
    pub alpha: f64,
    pub ka: f64,
}

impl Beam {
    pub fn new(spec: &ArraySpec, medium: &Medium, drive: &Drive) -> Self {
        let k = TAU / medium.wavelength(spec.freq_hz);
        let drives = drive.amp.iter().zip(&drive.phase);
        Self {
            elements: spec.positions(),
            weights: drives
                .map(|(a, p)| C64::from_polar(a * spec.source_pa_m, *p))
                .collect(),
            k,
            alpha: medium.alpha_np(spec.freq_hz),
            ka: k * spec.radius,
        }
    }

    /// Element radius, metres.
    pub fn radius(&self) -> f64 {
        self.ka / self.k
    }

    pub fn wavelength(&self) -> f64 {
        TAU / self.k
    }

    /// One of the elements, all alike.
    pub fn disc(&self) -> Disc {
        Disc::new(self.k, self.alpha, self.radius())
    }

    /// Diameter of the enclosing circle.
    pub fn aperture(&self) -> f64 {
        let far = |p: &V3| p[0].hypot(p[1]);
        2.0 * (self.elements.iter().map(far).fold(0.0, f64::max) + self.radius())
    }

    /// One element's transfer, unit source strength.
    pub(crate) fn transfer(&self, n: usize, p: V3) -> C64 {
        let d = sub(p, self.elements[n]);
        if d[2] < 0.0 {
            // baffled: nothing behind
            return C64::new(0.0, 0.0);
        }
        let side = d[0] * d[0] + d[1] * d[1];
        if let Some(near) = self.disc().near(side, d[2]) {
            return near;
        }
        let rr = (side + d[2] * d[2]).max(1e-18);
        let r = rr.sqrt();
        let shape = piston_sq(0.25 * self.ka * self.ka * side / rr);
        C64::from_polar(shape * (-self.alpha * r).exp() / r, -self.k * r)
    }

    fn driven(&self) -> impl Iterator<Item = (usize, &C64)> {
        let on = |(_, w): &(usize, &C64)| w.norm_sqr() > 0.0;
        self.weights.iter().enumerate().filter(on)
    }

    /// Complex pressure amplitude, Pa.
    pub fn pressure(&self, p: V3) -> C64 {
        self.driven().map(|(n, w)| w * self.transfer(n, p)).sum()
    }

    /// Far-field strength towards `u`, Pa·m.
    ///
    /// Unit vector; absorption left out.
    pub fn far(&self, u: V3) -> C64 {
        if u[2] < 0.0 {
            return C64::new(0.0, 0.0);
        }
        let sum: C64 = self
            .driven()
            .map(|(n, w)| {
                let e = self.elements[n];
                w * C64::from_polar(1.0, self.k * (e[0] * u[0] + e[1] * u[1]))
            })
            .sum();
        sum * piston(self.ka * u[0].hypot(u[1]))
    }
}

/// Points per tile of a propagator.
const TILE: usize = 1024;

/// Terms of the short series.
const SHORT: usize = 12;

/// Piston directivity against sin²θ, small elements.
fn directivity(ka: f64) -> [f32; SHORT] {
    let y = 0.25 * ka * ka;
    std::array::from_fn(|i| (SERIES[i] * y.powi(i as i32)) as f32)
}

/// Every element's transfer to every point.
///
/// New geometry: rebuild. New drive: re-sum.
#[derive(Clone, Debug, Default)]
pub struct Propagator {
    points: usize,
    elements: usize,
    /// Tile → element → real then imaginary.
    data: Vec<f32>,
}

impl Propagator {
    /// Work out the transfers to these points, keeping the memory.
    pub fn set_points(&mut self, beam: &Beam, points: &[V3]) {
        self.points = points.len();
        self.elements = beam.elements.len();
        let tiles = points.len().div_ceil(TILE);
        self.data.resize(tiles * self.elements * 2 * TILE, 0.0);
        if self.data.is_empty() {
            return;
        }
        let shape = directivity(beam.ka);
        let disc = beam.disc();
        let mut xyz = [[0.0; TILE]; 3];
        for (part, tile) in points
            .chunks(TILE)
            .zip(self.data.chunks_exact_mut(self.elements * 2 * TILE))
        {
            let mut far = 0.0f64;
            for i in 0..TILE {
                // pad with the last point
                let p = part[i.min(part.len() - 1)];
                far = far.max(norm(p));
                for (line, c) in xyz.iter_mut().zip(p) {
                    line[i] = c;
                }
            }
            let blocks = tile.as_chunks_mut::<{ 2 * TILE }>().0;
            for (e, block) in beam.elements.iter().zip(blocks) {
                let (re, im) = block.split_at_mut(TILE);
                let re = re.try_into().expect("tile");
                let im = im.try_into().expect("tile");
                if beam.ka <= SMALL {
                    fill(beam, &shape, &xyz, *e, far + norm(*e), re, im);
                } else {
                    fill_wide(&disc, &xyz, *e, re, im);
                }
            }
        }
    }

    /// Pressure at every point, Pa.
    pub fn sum(&self, weights: &[C64], out: &mut Vec<C32>) {
        out.resize(self.points, C32::default());
        if self.data.is_empty() {
            return;
        }
        // silent elements cost nothing
        let on: Vec<(usize, [f32; 2])> = weights
            .iter()
            .take(self.elements)
            .enumerate()
            .filter(|(_, w)| w.norm_sqr() > 0.0)
            .map(|(n, w)| (n * 2 * TILE, [w.re as f32, w.im as f32]))
            .collect();
        let tiles = self.data.chunks_exact(self.elements * 2 * TILE);
        for (out, tile) in out.chunks_mut(TILE).zip(tiles) {
            let (mut re, mut im) = ([0.0f32; TILE], [0.0f32; TILE]);
            let (fours, rest) = on.as_chunks::<4>();
            for q in fours {
                add(&mut re, &mut im, q.map(|w| part(tile, w)));
            }
            for w in rest {
                add(&mut re, &mut im, [part(tile, *w)]);
            }
            for ((o, r), i) in out.iter_mut().zip(re).zip(im) {
                *o = C32::new(r, i);
            }
        }
    }
}

/// One element's tile and its weight.
type Part<'a> = (&'a [f32; TILE], &'a [f32; TILE], [f32; 2]);

#[inline(always)]
fn part(tile: &[f32], (at, w): (usize, [f32; 2])) -> Part<'_> {
    let get = |from: usize| tile[from..from + TILE].try_into().expect("tile");
    (get(at), get(at + TILE), w)
}

/// Add `N` weighted elements to a tile.
#[inline(always)]
fn add<const N: usize>(re: &mut [f32; TILE], im: &mut [f32; TILE], parts: [Part; N]) {
    for i in 0..TILE {
        let (mut a, mut b) = (re[i], im[i]);
        for (r, m, w) in &parts {
            a += r[i] * w[0] - m[i] * w[1];
            b += r[i] * w[1] + m[i] * w[0];
        }
        re[i] = a;
        im[i] = b;
    }
}

/// One element's transfer to one tile, for an element of any width.
fn fill_wide(
    disc: &Disc,
    xyz: &[[f64; TILE]; 3],
    e: V3,
    re: &mut [f32; TILE],
    im: &mut [f32; TILE],
) {
    let [x, y, z] = xyz;
    let parts = re.as_chunks_mut::<BLOCK>().0.iter_mut();
    for (b, (re, im)) in parts.zip(im.as_chunks_mut::<BLOCK>().0).enumerate() {
        let (mut side2, mut high) = ([0.0; BLOCK], [0.0; BLOCK]);
        for i in 0..BLOCK {
            let at = b * BLOCK + i;
            let (dx, dy) = (x[at] - e[0], y[at] - e[1]);
            side2[i] = dx * dx + dy * dy;
            high[i] = z[at] - e[2];
        }
        disc.waves(&side2, &high, re, im);
    }
}

/// One small element's transfer to one tile.
///
/// Separate plain loops, so compilers vectorise.
fn fill(
    beam: &Beam,
    shape: &[f32; SHORT],
    xyz: &[[f64; TILE]; 3],
    e: V3,
    far: f64,
    re: &mut [f32; TILE],
    im: &mut [f32; TILE],
) {
    // adding and removing this rounds
    const ROUND: f64 = 6_755_399_441_055_744.0;
    let turns = beam.k / TAU;
    // e^x = (e^(x/2^m))^(2^m), small argument
    let mut halvings = 0;
    while beam.alpha * far > 0.0625 * (1u64 << halvings) as f64 && halvings < 40 {
        halvings += 1;
    }
    let decay = -beam.alpha / (1u64 << halvings) as f64;

    let mut sin2 = [0.0f32; TILE];
    let mut frac = [0.0f32; TILE];
    let mut loss = [0.0f64; TILE];
    let mut gain = [0.0f32; TILE];
    let [x, y, z] = xyz;
    for i in 0..TILE {
        let (dx, dy, dz) = (x[i] - e[0], y[i] - e[1], z[i] - e[2]);
        let side = dx * dx + dy * dy;
        let r = (side + dz * dz).sqrt();
        let r = if r > 1e-9 { r } else { 1e-9 };
        let inv = 1.0 / r;
        let front = if dz < 0.0 { 0.0 } else { inv };
        sin2[i] = (side * inv * inv) as f32;
        gain[i] = front as f32;
        let t = r * turns;
        frac[i] = (t - ((t + ROUND) - ROUND)) as f32;
        let d = decay * r;
        loss[i] = 1.0 + d * (1.0 + d * (0.5 + d * (1.0 / 6.0 + d * (1.0 / 24.0 + d / 120.0))));
    }
    for _ in 0..halvings {
        for l in &mut loss {
            // processors are slow with the tiniest numbers
            *l = if *l > 1e-30 { *l * *l } else { 0.0 };
        }
    }
    for i in 0..TILE {
        gain[i] *= loss[i] as f32;
    }
    for i in 0..TILE {
        let mut v = shape[SHORT - 1];
        for t in (0..SHORT - 1).rev() {
            v = v * sin2[i] + shape[t];
        }
        gain[i] *= v;
    }
    for i in 0..TILE {
        // half angle within ±π/2
        let h = frac[i] * std::f32::consts::PI;
        let q = h * h;
        let s = h
            * (1.0
                + q * (-1.0 / 6.0
                    + q * (1.0 / 120.0
                        + q * (-1.0 / 5040.0
                            + q * (1.0 / 362_880.0 + q * (-1.0 / 39_916_800.0))))));
        let c = 1.0
            + q * (-0.5
                + q * (1.0 / 24.0
                    + q * (-1.0 / 720.0
                        + q * (1.0 / 40_320.0
                            + q * (-1.0 / 3_628_800.0 + q * (1.0 / 479_001_600.0))))));
        re[i] = gain[i] * (1.0 - 2.0 * s * s);
        im[i] = gain[i] * (-2.0 * s * c);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{unit, Law, Layout};

    /// J₁ by its integral, periodic trapezoid.
    fn j1_integral(x: f64) -> f64 {
        let n = 64 + 2 * x.abs() as usize;
        let h = PI / n as f64;
        let f = |i: usize| {
            let t = i as f64 * h;
            (t - x * t.sin()).cos()
        };
        (0.5 * (f(0) + f(n)) + (1..n).map(f).sum::<f64>()) / n as f64
    }

    #[test]
    fn j1_error_bound() {
        let mut worst = 0.0f64;
        for i in -4000..=4000 {
            let x = i as f64 * 0.025;
            worst = worst.max((0.5 * x * piston(x) - j1_integral(x)).abs());
        }
        assert!(worst < 1e-9, "{worst:e}");
        for (x, d) in [
            (0.0, 1.0),
            (1.0, 0.880101),
            (2.0, 0.576725),
            (3.0, 0.226039),
        ] {
            assert!((piston(x) - d).abs() < 1e-6);
        }
        assert!(piston(3.831_706).abs() < 1e-7);
        assert!((piston(5.1356) + 0.13228).abs() < 1e-5);
    }

    #[test]
    fn fast_directivity_error_bound() {
        for ka in [0.3, 3.3, SMALL] {
            let t = directivity(ka);
            for i in 0..=5000 {
                let s2 = i as f64 / 5000.0;
                let v = t.iter().rev().fold(0.0, |v, c| v * s2 as f32 + c);
                let e = (v as f64 - piston(ka * s2.sqrt())).abs();
                assert!(e < 3e-6, "ka {ka}, {s2}: {e:e}");
            }
        }
    }

    /// Largest error against the direct sum, over the largest level.
    fn worst(b: &Beam, prop: &Propagator, pts: &[V3]) -> f64 {
        let mut out = Vec::new();
        prop.sum(&b.weights, &mut out);
        assert_eq!(out.len(), pts.len());
        let direct: Vec<C64> = pts.iter().map(|p| b.pressure(*p)).collect();
        let peak = direct.iter().map(|p| p.norm()).fold(0.0, f64::max);
        let err = |(d, o): (&C64, &C32)| (d - C64::new(o.re as f64, o.im as f64)).norm();
        direct.iter().zip(&out).map(err).fold(0.0, f64::max) / peak
    }

    #[test]
    fn propagator_equals_direct_sum() {
        let focus = Law::Focus {
            at: [0.02, 0.01, 0.1],
        };
        let twin = Law::Twin {
            at: [0.0, 0.0, 0.1],
        };
        let mut beams = vec![default_beam(focus), default_beam(twin)];
        // lossy, large ka, odd count, dead element
        let spec = ArraySpec {
            layout: Layout::Hex { rings: 3 },
            pitch: 5e-3,
            radius: 2.4e-3,
            freq_hz: 3e6,
            source_pa_m: 50.0,
        };
        let at = [0.0, 0.0, 0.05];
        let k = TAU / Medium::Tissue.wavelength(3e6);
        let d = Law::Focus { at }.drive(&spec.positions(), k).without(&[5]);
        beams.push(Beam::new(&spec, &Medium::Tissue, &d));
        // a plane that passes behind the array
        let pts: Vec<V3> = (0..41 * 37)
            .map(|i| {
                let (s, t) = ((i % 41) as f64 / 40.0, (i / 41) as f64 / 36.0);
                [0.1 * s - 0.05, 0.003 + 0.01 * t, 0.2 * t - 0.01]
            })
            .collect();
        for b in &beams {
            let mut prop = Propagator::default();
            prop.set_points(b, &pts);
            let e = worst(b, &prop, &pts);
            assert!(e < 1e-5, "{e:e}");
        }
    }

    #[test]
    fn propagator_edge_sizes() {
        let b = default_beam(Law::Flat);
        let mut prop = Propagator::default();
        let mut out = vec![C32::new(1.0, 0.0); 3];
        prop.set_points(&b, &[]);
        prop.sum(&b.weights, &mut out);
        assert!(out.is_empty());
        let pts: Vec<V3> = (0..TILE + 1)
            .map(|i| [0.0, 0.0, 0.05 + 1e-4 * i as f64])
            .collect();
        for n in [TILE + 1, 7] {
            prop.set_points(&b, &pts[..n]);
            assert!(worst(&b, &prop, &pts[..n]) < 1e-5);
        }
    }

    #[test]
    fn single_piston_far_field() {
        let spec = ArraySpec {
            layout: Layout::Line { n: 1 },
            ..Default::default()
        };
        let flat = Law::Flat.drive(&spec.positions(), 1.0);
        let b = Beam::new(&spec, &Medium::default(), &flat);
        let r = 2.0;
        let on = b.pressure([0.0, 0.0, r]).norm();
        let want = 2.7 / r * 10f64.powf(-1.3182 * r / 20.0);
        assert!((on / want - 1.0).abs() < 1e-4, "{on} {want}");
        // half amplitude at ka·sin θ = 2.2151
        let u = unit((2.2151 / b.ka).asin(), 0.7);
        let off = b.pressure([r * u[0], r * u[1], r * u[2]]).norm();
        assert!((off / on - 0.5).abs() < 1e-4);
        assert_eq!(b.pressure([0.0, 0.0, -0.1]).norm(), 0.0);
        assert!((b.far(u).norm() / 2.7 - 0.5).abs() < 1e-4);
    }

    #[test]
    fn exact_piston_on_axis() {
        // p = 2ρcv₀·|sin(k/2·(√(z²+a²) − z))|
        let k = 732.27;
        for a in [4.5e-3, 20e-3, 60e-3] {
            for z in [0.0, 1e-3, 5e-3, 20e-3, 0.1, 1.0] {
                let p = piston_exact(k, 0.0, a, [0.0, 0.0, z]).norm();
                // unit strength: ρcv₀ = 2/(ka²)
                let want = 4.0 / (k * a * a) * (0.5 * k * (z.hypot(a) - z)).sin().abs();
                assert!((p - want).abs() < 1e-9 / a, "a {a}, z {z}: {p} {want}");
            }
        }
    }

    /// Rayleigh integral by brute disc subdivision.
    fn disc_sum(k: f64, alpha: f64, a: f64, p: V3) -> C64 {
        let (nr, nt) = (400, 400);
        let mut sum = C64::new(0.0, 0.0);
        for i in 0..nr {
            // equal-area rings
            let r = a * ((i as f64 + 0.5) / nr as f64).sqrt();
            for j in 0..nt {
                let t = TAU * (j as f64 + 0.5) / nt as f64;
                let d = norm(sub(p, [r * t.cos(), r * t.sin(), 0.0]));
                sum += C64::from_polar((-alpha * d).exp() / d, -k * d);
            }
        }
        sum / (nr * nt) as f64
    }

    #[test]
    fn exact_piston_matches_disc_subdivision() {
        let (k, a, alpha) = (732.27, 12e-3, 20.0);
        for p in [
            [3e-3, 0.0, 4e-3],
            [11.5e-3, 2e-3, 3e-3],
            [8e-3, -8.944e-3, 6e-3],
            [0.03, 0.01, 2e-3],
            [0.02, 0.0, 0.08],
        ] {
            let (x, y) = (piston_exact(k, alpha, a, p), disc_sum(k, alpha, a, p));
            assert!((x - y).norm() < 1e-4 * y.norm(), "{p:?}: {x} {y}");
        }
    }

    /// Elements of 1 λ have no near field worth the name: 1 m away, and at the default focus.
    #[test]
    fn small_elements_need_only_the_far_formula() {
        let at = [0.0, 0.0, 0.1];
        let b = default_beam(Law::Focus { at });
        let exact = |n: usize, p: V3| piston_exact(b.k, b.alpha, b.radius(), sub(p, b.elements[n]));
        for deg in [0.0f64, 30.0, 60.0, 85.0] {
            let p = unit(deg.to_radians(), 0.0);
            let e = (b.transfer(0, p) - exact(0, p)).norm() / exact(0, p).norm();
            assert!(e < 0.01, "{deg}: {e}");
        }
        let all: C64 = (0..64).map(|n| b.weights[n] * exact(n, at)).sum();
        let e = (b.pressure(at) - all).norm() / all.norm();
        assert!(e < 0.05, "{e}");
    }

    fn default_beam(law: Law) -> Beam {
        let (spec, medium) = (ArraySpec::default(), Medium::default());
        let k = TAU / medium.wavelength(spec.freq_hz);
        Beam::new(&spec, &medium, &law.drive(&spec.positions(), k))
    }

    #[test]
    fn two_sources_interfere() {
        // in phase; null at path difference λ/2
        let spec = ArraySpec {
            layout: Layout::Line { n: 2 },
            pitch: 0.05,
            ..Default::default()
        };
        let b = Beam::new(
            &spec,
            &Medium::default(),
            &Law::Flat.drive(&spec.positions(), 1.0),
        );
        let lam = b.wavelength();
        // hyperbola R₁−R₂ = nλ/2
        for (n, null) in [(1, true), (2, false), (3, true), (4, false)] {
            let (a, c) = (n as f64 * lam / 4.0, 0.025f64);
            let bb = c * c - a * a;
            let z = 0.6f64;
            let x = a * (1.0 + z * z / bb).sqrt();
            let p = [x, 0.0, z];
            let (one, two) = (b.transfer(0, p).norm(), b.transfer(1, p).norm());
            let want = if null { (one - two).abs() } else { one + two };
            let got = b.pressure(p).norm() / 2.7;
            assert!((got - want).abs() < 1e-6 * (one + two), "{n}");
            assert!(!null || want < 0.05 * (one + two));
        }
    }

    /// Every element at 2.7 Pa·m, with the phases of the law.
    fn drive(b: &mut Beam, law: Law) {
        let phases = law.drive(&b.elements, b.k).phase;
        b.weights = phases.iter().map(|p| C64::from_polar(2.7, *p)).collect();
    }

    /// 24 elements on a circle.
    fn ring(law: Law) -> Beam {
        let mut b = default_beam(Law::Flat);
        b.elements = (0..24)
            .map(|i| {
                let u = unit(PI / 2.0, TAU * i as f64 / 24.0);
                [0.04 * u[0], 0.04 * u[1], 0.0]
            })
            .collect();
        drive(&mut b, law);
        b
    }

    #[test]
    fn focus_gain_is_the_element_count() {
        // ring: equal distances
        let at = [0.0, 0.0, 0.1];
        let b = ring(Law::Focus { at });
        let one = 2.7 * b.transfer(0, at).norm();
        assert!((b.pressure(at).norm() / one - 24.0).abs() < 1e-9);
    }

    /// The level at the focus and the −6 dB width across it.
    #[test]
    fn focus_reference_sums() {
        // independent NumPy sums, λ = 8.580 mm
        let mut b = default_beam(Law::Flat);
        b.k = 732.27;
        b.ka = b.k * 4.5e-3;
        b.alpha = 0.15177;
        for (z, want, width_mm) in [
            (0.1, 1431.7, 14.33),
            (0.2, 799.3, 26.68),
            (0.3, 538.6, 39.43),
        ] {
            let at = [0.0, 0.0, z];
            drive(&mut b, Law::Focus { at });
            let p = b.pressure(at).norm();
            assert!((p / want - 1.0).abs() < 2e-4, "{z}: {p} {want}");
            let side = b.pressure([0.5e-3 * width_mm, 0.0, z]).norm();
            assert!((side / p - 0.5).abs() < 2e-3, "{z}: {side} of {p}");
        }
    }

    /// PTB's scan of 16 × 16 such elements, focused 0.2 m ahead, has maxima near 200 mm aside.
    #[test]
    fn published_grating_lobe_in_the_focal_plane() {
        let mut b = default_beam(Law::Flat);
        b.elements = Layout::Grid { nx: 16, ny: 16 }.positions(0.01);
        let at = [0.0, 0.0, 0.2];
        drive(&mut b, Law::Focus { at });
        let level = |mm: i32| b.pressure([1e-3 * f64::from(mm), 0.0, 0.2]).norm();
        let top = (180..230).max_by(|x, y| level(*x).total_cmp(&level(*y)));
        assert!((203..=209).contains(&top.unwrap()), "{top:?}");
    }

    #[test]
    fn symmetric_drive_gives_symmetric_field() {
        let b = default_beam(Law::Focus {
            at: [0.0, 0.0, 0.1],
        });
        let p = b.pressure([0.013, 0.007, 0.08]);
        for q in [
            [-0.013, 0.007, 0.08],
            [0.013, -0.007, 0.08],
            [0.007, 0.013, 0.08],
        ] {
            assert!((b.pressure(q) - p).norm() < 1e-9 * p.norm());
        }
    }

    #[test]
    fn trap_signatures() {
        let at = [0.0, 0.0, 0.1];
        let peak = default_beam(Law::Focus { at }).pressure(at).norm();
        for law in [
            Law::Twin { at },
            Law::Vortex { at, charge: 1 },
            Law::Vortex { at, charge: 2 },
            Law::Bottle { at },
        ] {
            let mid = default_beam(law).pressure(at).norm() / peak;
            // whole rings balance the bottle roughly
            let limit = if matches!(law, Law::Bottle { .. }) {
                0.1
            } else {
                1e-9
            };
            assert!(mid < limit, "{law:?}: {mid}");
        }
        // twin: opposite signs across x = 0
        let b = default_beam(Law::Twin { at });
        let (l, r) = (
            b.pressure([-0.005, 0.0, 0.1]),
            b.pressure([0.005, 0.0, 0.1]),
        );
        assert!((l + r).norm() < 1e-9 * l.norm() && l.norm() > 0.4 * peak);
        // bottle: louder above and below
        let b = default_beam(Law::Bottle { at });
        for z in [0.08, 0.125] {
            assert!(b.pressure([0.0, 0.0, z]).norm() > 0.2 * peak, "{z}");
        }
    }

    #[test]
    fn vortex_phase_winds_by_its_charge() {
        let at = [0.0, 0.0, 0.1];
        let vortex = |charge| Law::Vortex { at, charge };
        let mut cases: Vec<(i32, Beam)> =
            [-3, -2, -1, 1, 2, 3].map(|c| (c, ring(vortex(c)))).into();
        // square grid: charge 1 only stays pure
        cases.extend([-1, 1].map(|c| (c, default_beam(vortex(c)))));
        for (charge, b) in cases {
            let ring = |i: usize| {
                let t = TAU * i as f64 / 360.0;
                b.pressure([0.004 * t.cos(), 0.004 * t.sin(), 0.1])
            };
            let twist: f64 = (0..360).map(|i| (ring(i + 1) / ring(i)).arg()).sum();
            assert!((twist - TAU * charge as f64).abs() < 1e-6, "{charge}");
        }
    }
}
