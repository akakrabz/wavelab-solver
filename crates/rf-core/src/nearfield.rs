//! Exact E and H of assumed currents.
//!
//! Near and far field, `e^{jωt}`, SI units.
//! No mutual coupling between array elements.

use crate::waves::{pack, total, Pack, Wave, LANES};
use crate::{cos_sin_turns, Antenna, Element, C0, C64, ETA0};
use std::f64::consts::{PI, TAU};

/// Complex vector `[x, y, z]`, a phasor.
pub type CVec3 = [C64; 3];

const ZERO: C64 = C64 { re: 0.0, im: 0.0 };
const J: C64 = C64 { re: 0.0, im: 1.0 };

/// Position and orientation in the world.
///
/// `world = rotation · local + position`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pose {
    /// Metres.
    pub position: [f64; 3],
    /// Row-major; columns are local axes.
    pub rotation: [[f64; 3]; 3],
}

impl Pose {
    /// `Rz(azimuth)·Ry(tilt)·Rz(roll)`, radians.
    ///
    /// Local z ends at polar angle `tilt`,
    /// azimuth `azimuth` from world x.
    pub fn from_angles(position: [f64; 3], tilt: f64, azimuth: f64, roll: f64) -> Self {
        let rz = |a: f64| {
            let (s, c) = a.sin_cos();
            [[c, -s, 0.0], [s, c, 0.0], [0.0, 0.0, 1.0]]
        };
        let (s, c) = tilt.sin_cos();
        let ry = [[c, 0.0, s], [0.0, 1.0, 0.0], [-s, 0.0, c]];
        Self {
            position,
            rotation: mat_mul(&mat_mul(&rz(azimuth), &ry), &rz(roll)),
        }
    }

    /// World point into the local frame.
    pub fn to_local(&self, p: [f64; 3]) -> [f64; 3] {
        let d = sub(p, self.position);
        let m = &self.rotation;
        // transpose times d
        [0, 1, 2].map(|j| m[0][j] * d[0] + m[1][j] * d[1] + m[2][j] * d[2])
    }

    /// Local point into the world frame.
    pub fn to_world(&self, q: [f64; 3]) -> [f64; 3] {
        add(rotate(&self.rotation, q), self.position)
    }

    /// Local direction into world, real.
    pub fn dir_to_world(&self, v: [f64; 3]) -> [f64; 3] {
        rotate(&self.rotation, v)
    }
}

/// An antenna placed in space and driven.
///
/// Element n carries `I₀·aₙ·e^{jnα}`, `Σaₙ = 1`
/// (`LinearArray::weights`). Dipoles: `I₀` is
/// the current maximum, `I₀·sin(k(L/2−|z|))`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Emitter {
    pub antenna: Antenna,
    /// `I₀`, amperes, a phasor.
    pub current: C64,
    /// Hertzian length ℓ/λ; others ignore it.
    pub short_len_wl: f64,
    pub freq_hz: f64,
    pub pose: Pose,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Kind {
    Iso,
    Hertz,
    /// `cos kh`, h the half length.
    Dipole {
        cos_kh: f64,
    },
}

/// An emitter, prepared for fast evaluation.
///
/// Build when inputs change; reuse per frame.
#[derive(Clone, Debug)]
pub struct NearField {
    kind: Kind,
    k: f64,
    /// 1/λ: phase in turns per metre.
    turns: f64,
    pose: Pose,
    items: Vec<Wave>,
    /// Hertzian: elements. Dipole: ends and feeds.
    waves: Pack,
    /// Half length of each wire, metres.
    half: f64,
}

impl NearField {
    pub fn new(em: &Emitter) -> Self {
        let lambda = C0 / em.freq_hz;
        let k = TAU / lambda;
        let arr = &em.antenna.array;
        let (kind, half) = match em.antenna.element {
            Element::Isotropic => (Kind::Iso, 0.0),
            Element::Hertzian => (Kind::Hertz, 0.5 * em.short_len_wl * lambda),
            wire => {
                let len_wl = wire.wire_wl().unwrap_or_default();
                let (cos_kh, _) = cos_sin_turns(0.5 * len_wl);
                (Kind::Dipole { cos_kh }, 0.5 * len_wl * lambda)
            }
        };
        // per-kind constant, times element current
        let unit = match kind {
            Kind::Iso => C64::new(1.0, 0.0),
            Kind::Hertz => J * k * (2.0 * half) / (4.0 * PI),
            Kind::Dipole { .. } => J / (4.0 * PI),
        };
        let items: Vec<Wave> = arr
            .weights()
            .iter()
            .zip(arr.positions())
            .enumerate()
            .map(|(i, (w, p))| {
                let at = arr.axis.along(p * lambda);
                let current = em.current * C64::from_polar(*w, i as f64 * arr.phase);
                Wave {
                    at,
                    coef: unit * current,
                }
            })
            .collect();
        let waves = match kind {
            Kind::Dipole { cos_kh } => pack(&dipole_waves(&items, half, cos_kh)),
            _ => pack(&items),
        };
        Self {
            kind,
            k,
            turns: 1.0 / lambda,
            pose: em.pose,
            items,
            waves,
            half,
        }
    }

    /// False for isotropic: no polarisation, scalar only.
    pub fn has_vectors(&self) -> bool {
        self.kind != Kind::Iso
    }

    /// E (V/m), H (A/m) at a point.
    ///
    /// `None` for isotropic sources.
    pub fn eh(&self, p: [f64; 3]) -> Option<(CVec3, CVec3)> {
        self.has_vectors().then(|| self.eval_world::<true>(p))
    }

    /// E, optionally H, at many points.
    ///
    /// Returns false (untouched) for isotropic.
    pub fn fill(&self, points: &[[f64; 3]], e: &mut [CVec3], h: Option<&mut [CVec3]>) -> bool {
        if !self.has_vectors() {
            return false;
        }
        match h {
            Some(h) => {
                for ((p, e), h) in points.iter().zip(e).zip(h) {
                    (*e, *h) = self.eval_world::<true>(*p);
                }
            }
            None => {
                for (p, e) in points.iter().zip(e) {
                    *e = self.eval_world::<false>(*p).0;
                }
            }
        }
        true
    }

    #[inline]
    fn eval_world<const H: bool>(&self, p: [f64; 3]) -> (CVec3, CVec3) {
        let q = self.pose.to_local(p);
        let (e, h) = match self.kind {
            Kind::Hertz if self.waves.used == 1 => self.hertz::<1, H>(q),
            Kind::Hertz => self.hertz::<LANES, H>(q),
            Kind::Dipole { cos_kh } if self.near_axis(q) => self.dipole_exact(q, cos_kh),
            Kind::Dipole { .. } if self.waves.used == 2 => self.dipole::<2, H>(q),
            Kind::Dipole { .. } => self.dipole::<LANES, H>(q),
            Kind::Iso => ([ZERO; 3], [ZERO; 3]),
        };
        let m = &self.pose.rotation;
        (rotate_c(m, e), if H { rotate_c(m, h) } else { [ZERO; 3] })
    }

    /// Hertzian along z; weights `jkIℓ/4π`.
    ///
    /// `v = 1/kr`, `p = W·e^{−jkr}/r`,
    /// `A = p(1−v²−jv)`, `C = p(1−jv)`,
    /// `A+B = p(1−3v²−3jv)`.
    #[inline]
    fn hertz<const N: usize, const H: bool>(&self, q: [f64; 3]) -> (CVec3, CVec3) {
        let ik = 1.0 / self.k;
        let (y, y2) = (q[1], q[1] * q[1]);
        let mut e = [[0.0; LANES]; 6];
        let mut h = [[0.0; LANES]; 4];
        for w in &self.waves.fours {
            for l in 0..N {
                let (dx, dz) = (q[0] - w.x[l], q[2] - w.z[l]);
                let r = (dx * dx + y2 + dz * dz).sqrt();
                let inv = 1.0 / r;
                let (c, s) = cos_sin_turns(r * self.turns);
                let pr = (w.re[l] * c + w.im[l] * s) * inv;
                let pi = (w.im[l] * c - w.re[l] * s) * inv;
                let v = inv * ik;
                let v2 = v * v;
                // E = (A+B)(ẑ·r̂)r̂ − Aẑ
                let zn = dz * inv * inv;
                let sr = (pr * (1.0 - 3.0 * v2) + 3.0 * pi * v) * zn;
                let si = (pi * (1.0 - 3.0 * v2) - 3.0 * pr * v) * zn;
                e[0][l] += sr * dx;
                e[1][l] += si * dx;
                e[2][l] += sr;
                e[3][l] += si;
                e[4][l] += sr * dz - (pr * (1.0 - v2) + pi * v);
                e[5][l] += si * dz - (pi * (1.0 - v2) - pr * v);
                if H {
                    // H = C(ẑ × r̂)
                    let cr = (pr + pi * v) * inv;
                    let ci = (pi - pr * v) * inv;
                    h[0][l] += cr;
                    h[1][l] += ci;
                    h[2][l] += cr * dx;
                    h[3][l] += ci * dx;
                }
            }
        }
        (
            [
                ETA0 * total(e[0], e[1]),
                ETA0 * y * total(e[2], e[3]),
                ETA0 * total(e[4], e[5]),
            ],
            [-y * total(h[0], h[1]), total(h[2], h[3]), ZERO],
        )
    }

    /// Straight above or below a wire?
    fn near_axis(&self, q: [f64; 3]) -> bool {
        let lim = AXIS_LIMIT / self.k;
        let l2 = lim * lim;
        let y2 = q[1] * q[1];
        y2 < l2
            && self.items.iter().any(|it| {
                let dx = q[0] - it.at[0];
                dx * dx + y2 < l2
            })
    }

    /// Sinusoidal dipoles along z.
    ///
    /// From ends and feeds, `p = W·e^{−jkR}`:
    /// `Ez = −ηΣp/R`, `Eρ = ηΣ p·z/(Rρ)`,
    /// `Hφ = Σp/ρ`; weights `jI/4π`.
    #[inline]
    fn dipole<const N: usize, const H: bool>(&self, q: [f64; 3]) -> (CVec3, CVec3) {
        let (y, y2) = (q[1], q[1] * q[1]);
        let mut e = [[0.0; LANES]; 6];
        let mut h = [[0.0; LANES]; 4];
        for w in &self.waves.fours {
            for l in 0..N {
                let (dx, dz) = (q[0] - w.x[l], q[2] - w.z[l]);
                let rho2 = dx * dx + y2;
                let r = (rho2 + dz * dz).sqrt();
                // one division for 1/R, 1/ρ²
                let both = 1.0 / (r * rho2);
                let (c, s) = cos_sin_turns(r * self.turns);
                let pr = w.re[l] * c + w.im[l] * s;
                let pi = w.im[l] * c - w.re[l] * s;
                let inv = both * rho2;
                e[4][l] -= pr * inv;
                e[5][l] -= pi * inv;
                let t = dz * both;
                e[0][l] += pr * t * dx;
                e[1][l] += pi * t * dx;
                e[2][l] += pr * t;
                e[3][l] += pi * t;
                if H {
                    let t = both * r;
                    h[0][l] += pr * t;
                    h[1][l] += pi * t;
                    h[2][l] += pr * t * dx;
                    h[3][l] += pi * t * dx;
                }
            }
        }
        (
            [
                ETA0 * total(e[0], e[1]),
                ETA0 * y * total(e[2], e[3]),
                ETA0 * total(e[4], e[5]),
            ],
            [-y * total(h[0], h[1]), total(h[2], h[3]), ZERO],
        )
    }

    /// Same, element by element, any point.
    ///
    /// Slower; needed close to a wire's axis.
    fn dipole_exact(&self, q: [f64; 3], cos_kh: f64) -> (CVec3, CVec3) {
        let (k, hl) = (self.k, self.half);
        let (mut e, mut h) = ([ZERO; 3], [ZERO; 3]);
        for it in &self.items {
            let d = sub(q, it.at);
            let rho2 = d[0] * d[0] + d[1] * d[1];
            let (z1, z2, z0) = (d[2] - hl, d[2] + hl, d[2]);
            let r1 = (rho2 + z1 * z1).sqrt();
            let r2 = (rho2 + z2 * z2).sqrt();
            let r0 = (rho2 + z0 * z0).sqrt();
            // e^{−jkR}, then divided by R
            let w0 = -2.0 * cos_kh;
            let p1 = C64::from_polar(1.0, -k * r1);
            let p2 = C64::from_polar(1.0, -k * r2);
            let p0 = C64::from_polar(1.0, -k * r0);
            let (g1, g2, g0) = (p1 / r1, p2 / r2, p0 / r0);
            let sum = g1 + g2 + w0 * g0;
            // past an end, close to the axis
            let rmin = r1.min(r2);
            let lim = AXIS_LIMIT * rmin.min(1.0 / k);
            let (bh, be) = if d[2].abs() > hl && rho2 < lim * lim {
                // bracket/ρ² limits as ρ → 0
                let t = |z: f64, r: f64, g: C64| z * (-(J * k + 1.0 / r)) * g / r;
                let bh = -0.5 * J * k * sum;
                let be = 0.5 * (t(z1, r1, g1) + t(z2, r2, g2) + w0 * t(z0, r0, g0));
                (bh, be)
            } else {
                let inv = 1.0 / rho2;
                let bh = (p1 + p2 + w0 * p0) * inv;
                let be = (z1 * g1 + z2 * g2 + w0 * z0 * g0) * inv;
                (bh, be)
            };
            // Eρ·ρ̂ = (Eq·x, Eq·y)
            let eq = ETA0 * it.coef * be;
            e[0] += eq * d[0];
            e[1] += eq * d[1];
            e[2] -= ETA0 * it.coef * sum;
            // Hφ·φ̂ = Hq·(−y, x)
            let hq = it.coef * bh;
            h[0] -= hq * d[1];
            h[1] += hq * d[0];
        }
        (e, h)
    }
}

/// ρ/R, kρ below which brackets cancel.
const AXIS_LIMIT: f64 = 1e-4;

/// Ends and feeds of every dipole.
///
/// Weights 1, 1, `−2·cos(kh)`; zeros skipped.
/// Ends that touch become one wave.
fn dipole_waves(items: &[Wave], half: f64, cos_kh: f64) -> Vec<Wave> {
    let mut list: Vec<Wave> = Vec::with_capacity(3 * items.len());
    let feed = if cos_kh.abs() < 1e-12 {
        0.0
    } else {
        -2.0 * cos_kh
    };
    for it in items {
        for (dz, w) in [(-half, 1.0), (0.0, feed), (half, 1.0)] {
            if w == 0.0 {
                continue;
            }
            let at = [it.at[0], it.at[1], it.at[2] + dz];
            let coef = it.coef * w;
            let twin = list
                .iter_mut()
                .find(|o| norm3(sub(o.at, at)) < 1e-12 * half);
            match twin {
                Some(o) => o.coef += coef,
                None => list.push(Wave { at, coef }),
            }
        }
    }
    list
}

/// Time-average Poynting vector `½Re(E × H*)`, W/m².
pub fn poynting(e: &CVec3, h: &CVec3) -> [f64; 3] {
    let hc = h.map(|v| v.conj());
    let c = cross_c(e, &hc);
    c.map(|v| 0.5 * v.re)
}

/// Instantaneous `Re(V·e^{jωt})`; `wt = ωt`.
pub fn instant(v: &CVec3, wt: f64) -> [f64; 3] {
    let rot = C64::from_polar(1.0, wt);
    v.map(|c| (c * rot).re)
}

/// Phasor magnitude `√Σ|vᵢ|²` (peak, not rms).
pub fn magnitude(v: &CVec3) -> f64 {
    v.iter().map(|c| c.norm_sqr()).sum::<f64>().sqrt()
}

/// Polarisation ellipse traced by `Re(V·e^{jωt})`.
///
/// `V(t) = major·cos(ωt−phase) + minor·sin(ωt−phase)`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Ellipse {
    /// Semi-major axis vector.
    pub major: [f64; 3],
    /// Semi-minor axis vector, orthogonal.
    pub minor: [f64; 3],
    /// ωt at which V points along major.
    pub phase: f64,
}

/// Ellipse axes of a phasor vector.
pub fn ellipse(v: &CVec3) -> Ellipse {
    let vv: C64 = v.iter().map(|c| c * c).sum();
    // rotate so V·V is real
    let tau = -0.5 * vv.arg();
    let rot = C64::from_polar(1.0, tau);
    let w = v.map(|c| c * rot);
    Ellipse {
        major: w.map(|c| c.re),
        minor: w.map(|c| -c.im),
        phase: tau,
    }
}

fn sub(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn norm3(a: [f64; 3]) -> f64 {
    (a[0] * a[0] + a[1] * a[1] + a[2] * a[2]).sqrt()
}

fn rotate(m: &[[f64; 3]; 3], v: [f64; 3]) -> [f64; 3] {
    m.map(|r| r[0] * v[0] + r[1] * v[1] + r[2] * v[2])
}

fn rotate_c(m: &[[f64; 3]; 3], v: CVec3) -> CVec3 {
    m.map(|r| v[0] * r[0] + v[1] * r[1] + v[2] * r[2])
}

fn mat_mul(a: &[[f64; 3]; 3], b: &[[f64; 3]; 3]) -> [[f64; 3]; 3] {
    let mut m = [[0.0; 3]; 3];
    for (i, row) in m.iter_mut().enumerate() {
        for (j, v) in row.iter_mut().enumerate() {
            *v = (0..3).map(|k| a[i][k] * b[k][j]).sum();
        }
    }
    m
}

fn add(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}

fn cross_c(a: &CVec3, b: &CVec3) -> CVec3 {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{gauss_legendre, ArrayAxis, LinearArray, Taper};

    const DEG: f64 = PI / 180.0;

    /// One element at the origin, 1 A; λ = 1 m.
    fn single(element: Element) -> Emitter {
        Emitter {
            antenna: Antenna::single(element),
            current: c(1.0),
            short_len_wl: 0.01,
            freq_hz: C0,
            pose: Pose::from_angles([0.0; 3], 0.0, 0.0, 0.0),
        }
    }

    fn c(re: f64) -> C64 {
        C64::new(re, 0.0)
    }

    fn dipole(len_wl: f64) -> Emitter {
        single(Element::Dipole { len_wl })
    }

    fn rel(a: &CVec3, b: &CVec3) -> f64 {
        magnitude(&[0, 1, 2].map(|i| a[i] - b[i])) / magnitude(b)
    }

    /// Textbook spherical form, moment `M` along z.
    fn hertz_ref(m: C64, k: f64, d: [f64; 3]) -> (CVec3, CVec3) {
        let r = norm3(d);
        let th = (d[2] / r).acos();
        let ph = d[1].atan2(d[0]);
        let (st, ct) = th.sin_cos();
        let (sp, cp) = ph.sin_cos();
        let kr = k * r;
        let g = C64::from_polar(1.0, -kr);
        let inv = 1.0 / (J * kr);
        let er = ETA0 * m * ct / (TAU * r * r) * (1.0 + inv) * g;
        let et = J * ETA0 * k * m * st / (4.0 * PI * r) * (1.0 + inv - 1.0 / (kr * kr)) * g;
        let hp = J * k * m * st / (4.0 * PI * r) * (1.0 + inv) * g;
        let rh = [st * cp, st * sp, ct];
        let thh = [ct * cp, ct * sp, -st];
        let phh = [-sp, cp, 0.0];
        let e = [0, 1, 2].map(|i| er * rh[i] + et * thh[i]);
        let h = [0, 1, 2].map(|i| hp * phh[i]);
        (e, h)
    }

    /// Sinusoidal current as many Hertzian elements.
    fn brute(len_wl: f64, p: [f64; 3]) -> (CVec3, CVec3) {
        let k = TAU;
        let hl = 0.5 * len_wl;
        let n = 2000;
        let step = hl / n as f64;
        let mut e = [ZERO; 3];
        let mut h = [ZERO; 3];
        // Simpson on each half: kink at 0
        for side in [-1.0, 1.0] {
            for i in 0..=n {
                let zp = side * i as f64 * step;
                let w = if i == 0 || i == n {
                    1.0
                } else if i % 2 == 1 {
                    4.0
                } else {
                    2.0
                } * step
                    / 3.0;
                let cur = (k * (hl - zp.abs())).sin();
                let (de, dh) = hertz_ref(c(w * cur), k, [p[0], p[1], p[2] - zp]);
                for j in 0..3 {
                    e[j] += de[j];
                    h[j] += dh[j];
                }
            }
        }
        (e, h)
    }

    #[test]
    fn ellipse_and_poynting_vector() {
        // circular: E = x̂ − jŷ
        let v = [c(1.0), -J, ZERO];
        let el = ellipse(&v);
        assert!((norm3(el.minor) - norm3(el.major)).abs() < 1e-12);
        // linear, phase 40°
        let v = [C64::from_polar(2.0, 0.7), C64::from_polar(1.0, 0.7), ZERO];
        let el = ellipse(&v);
        assert!(norm3(el.minor) < 1e-12);
        assert!((norm3(el.major) - 5f64.sqrt()).abs() < 1e-12);
        // general: V(t) matches the ellipse form
        let v = [C64::new(1.0, 0.3), C64::new(-0.2, 0.8), C64::new(0.5, -0.4)];
        let el = ellipse(&v);
        let dot = |a: [f64; 3], b: [f64; 3]| a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
        assert!(dot(el.major, el.minor).abs() < 1e-12);
        assert!(norm3(el.major) >= norm3(el.minor));
        for i in 0..12 {
            let wt = i as f64 * 0.5;
            let t = instant(&v, wt);
            let (s, cs) = (wt - el.phase).sin_cos();
            let f = [0, 1, 2].map(|j| el.major[j] * cs + el.minor[j] * s);
            assert!(norm3(sub(t, f)) < 1e-12);
        }
        // plane wave: S = |E|²/2η along z
        let e = [c(3.0), ZERO, ZERO];
        let h = [ZERO, c(3.0 / ETA0), ZERO];
        let s = poynting(&e, &h);
        assert!((s[2] - 4.5 / ETA0).abs() < 1e-15 && s[0] == 0.0);
    }
    /// Many points at once give what one gives, and isotropic sources have no vectors.
    #[test]
    fn fill_is_eh_at_every_point() {
        let pts = points(9, 2.0);
        let (mut e, mut only, mut h) = ([[ZERO; 3]; 9], [[ZERO; 3]; 9], [[ZERO; 3]; 9]);
        for em in emitters() {
            let nf = NearField::new(&em);
            assert!(nf.fill(&pts, &mut e, Some(&mut h)) && nf.fill(&pts, &mut only, None));
            for (i, p) in pts.iter().enumerate() {
                assert_eq!(nf.eh(*p), Some((e[i], h[i])));
            }
            assert_eq!(e, only);
        }
        let iso = NearField::new(&single(Element::Isotropic));
        assert!(iso.eh(pts[0]).is_none() && !iso.fill(&pts, &mut e, None));
    }

    #[test]
    fn hertzian_matches_textbook() {
        let em = single(Element::Hertzian);
        let nf = NearField::new(&em);
        let m = c(em.short_len_wl);
        for p in [[0.3, 0.1, 0.2], [-0.05, 0.2, -0.4], [3.0, -2.0, 1.0]] {
            let (e, h) = nf.eh(p).unwrap();
            let (er, hr) = hertz_ref(m, TAU, p);
            assert!(rel(&e, &er) < 1e-13 && rel(&h, &hr) < 1e-13);
        }
        // kr = 1, θ = 90°: η₀/√2
        let p = [1.0 / TAU, 0.0, 0.0];
        let (e, h) = nf.eh(p).unwrap();
        let z = (e[2] / h[1]).norm();
        assert!((z - ETA0 / 2f64.sqrt()).abs() < 1e-9 * ETA0);
        assert!((z - 266.384).abs() < 0.01);
        // far field: jηkIℓ e^{−jkr} sinθ/(4πr)
        let (r, th) = (1e5, 60.0 * DEG);
        let (e, _) = nf.eh([r * th.sin(), 0.0, r * th.cos()]).unwrap();
        let et = e[0] * th.cos() - e[2] * th.sin();
        let want = J * ETA0 * TAU * m * C64::from_polar(th.sin() / (4.0 * PI * r), -TAU * r);
        assert!((et - want).norm() < 2.0 / (TAU * r) * want.norm());
    }

    #[test]
    fn closed_form_matches_hertzian_sum() {
        let pts = [
            [0.05, 0.0, 0.1],
            [0.1, 0.0, 0.0],
            [0.2, 0.1, 0.3],
            [0.0, 0.15, -0.55],
            [0.3, -0.2, -0.6],
            [0.7, 0.0, 0.62],
            [2.0, 1.0, 3.0],
            [30.0, -10.0, 20.0],
        ];
        for len in [0.5, 1.0, 1.25] {
            let nf = NearField::new(&dipole(len));
            for p in pts {
                let (e, h) = nf.eh(p).unwrap();
                let (eb, hb) = brute(len, p);
                let (de, dh) = (rel(&e, &eb), rel(&h, &hb));
                assert!(de < 1e-6 && dh < 1e-6, "L={len} p={p:?}: {de:e} {dh:e}");
            }
        }
    }

    /// `∇ × V` by 4th-order central differences.
    fn curl(f: &impl Fn([f64; 3]) -> CVec3, p: [f64; 3], d: f64) -> CVec3 {
        let der = |axis: usize, comp: usize| {
            let at = |s: f64| {
                let mut q = p;
                q[axis] += s * d;
                f(q)[comp]
            };
            (8.0 * (at(1.0) - at(-1.0)) - (at(2.0) - at(-2.0))) / (12.0 * d)
        };
        [
            der(1, 2) - der(2, 1),
            der(2, 0) - der(0, 2),
            der(0, 1) - der(1, 0),
        ]
    }

    fn emitters() -> Vec<Emitter> {
        let mut v = vec![single(Element::Hertzian)];
        v.extend([0.5, 1.0, 1.25].map(dipole));
        let mut arr = dipole(0.5);
        arr.antenna.array = LinearArray {
            n: 4,
            spacing_wl: 0.6,
            phase: 50.0 * DEG,
            axis: ArrayAxis::X,
            taper: Taper::Binomial,
        };
        arr.current = C64::from_polar(2.0, 0.7);
        arr.pose = Pose::from_angles([0.2, -0.1, 0.3], 40.0 * DEG, 70.0 * DEG, 20.0 * DEG);
        v.push(arr);
        v
    }

    /// Distance to the nearest wire.
    fn wire_dist(nf: &NearField, p: [f64; 3]) -> f64 {
        let q = nf.pose.to_local(p);
        let to = |it: &Wave| {
            let d = sub(q, it.at);
            norm3([d[0], d[1], (d[2].abs() - nf.half).max(0.0)])
        };
        nf.items.iter().map(to).fold(f64::INFINITY, f64::min)
    }

    /// Tiny LCG: reproducible random points.
    fn points(n: usize, span: f64) -> Vec<[f64; 3]> {
        let mut s: u64 = 0x2545_f491_4f6c_dd1d;
        let mut next = || {
            s = s.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1);
            ((s >> 11) as f64 / (1u64 << 53) as f64 - 0.5) * 2.0 * span
        };
        (0..n).map(|_| [next(), next(), next()]).collect()
    }

    #[test]
    fn maxwell_curl_equations() {
        let k = TAU;
        for em in emitters() {
            let nf = NearField::new(&em);
            let fe = |p| nf.eh(p).unwrap().0;
            let fh = |p| nf.eh(p).unwrap().1;
            let mut n = 0;
            for p in points(60, 1.5) {
                // well clear of the wires
                if wire_dist(&nf, p) < 0.05 {
                    continue;
                }
                n += 1;
                let (e, h) = nf.eh(p).unwrap();
                let ce = curl(&fe, p, 1e-4);
                let ch = curl(&fh, p, 1e-4);
                let want_e = h.map(|v| -J * k * ETA0 * v);
                let want_h = e.map(|v| J * k / ETA0 * v);
                let (a, b) = (rel(&ce, &want_e), rel(&ch, &want_h));
                assert!(a < 1e-6 && b < 1e-6, "{p:?}: {a:e} {b:e}");
            }
            assert!(n > 30);
        }
    }

    /// Real power out through a sphere.
    fn flux(nf: &NearField, r: f64) -> f64 {
        let m = 16;
        let mut sum = 0.0;
        for (u, w) in gauss_legendre(240) {
            let st = (1.0 - u * u).sqrt();
            for j in 0..m {
                let ph = TAU * j as f64 / m as f64;
                let n = [st * ph.cos(), st * ph.sin(), u];
                let (e, h) = nf.eh(n.map(|v| r * v)).unwrap();
                // ½Re(E × H*)·n
                let s = |a: usize, b: usize| 0.5 * (e[a] * h[b].conj() - e[b] * h[a].conj()).re;
                sum += w * (s(1, 2) * n[0] + s(2, 0) * n[1] + s(0, 1) * n[2]);
            }
        }
        sum * TAU / m as f64 * r * r
    }

    #[test]
    fn power_is_conserved_through_spheres() {
        let em = dipole(0.5);
        // ½·|I|²·R with 1 A
        let want = 0.5 * em.antenna.element.resistance().unwrap().at_max;
        let nf = NearField::new(&em);
        for rad in [0.3, 1.0, 10.0] {
            let p = flux(&nf, rad);
            assert!((p - want).abs() < 1e-7 * want, "r={rad}: {p} vs {want}");
        }
        let mut em = single(Element::Hertzian);
        em.current = c(2.0);
        let want = 0.5 * 4.0 * crate::hertzian_resistance(em.short_len_wl);
        let nf = NearField::new(&em);
        for rad in [0.3, 1.0, 10.0] {
            let p = flux(&nf, rad);
            assert!((p - want).abs() < 1e-9 * want, "r={rad}: {p} vs {want}");
        }
    }

    #[test]
    fn far_field_matches_the_pattern() {
        let r = 1000.0;
        for len in [0.5, 0.3, 1.0, 1.25, 1.5] {
            let el = Element::Dipole { len_wl: len };
            let nf = NearField::new(&dipole(len));
            for i in 1..36 {
                let th = i as f64 * 5.0 * DEG;
                let (e, _) = nf.eh([r * th.sin(), 0.0, r * th.cos()]).unwrap();
                let et = (e[0] * th.cos() - e[2] * th.sin()).norm();
                let got = et * TAU * r / ETA0;
                assert!((got - el.field(th).abs()).abs() < 1e-3, "L={len} θ={i}");
                if len == 0.5 {
                    let f = ((PI / 2.0 * th.cos()).cos() / th.sin()).abs();
                    assert!((got - f).abs() < 1e-3);
                }
            }
        }
    }

    #[test]
    fn array_is_element_times_af() {
        let r = 1000.0;
        for axis in [ArrayAxis::Z, ArrayAxis::X] {
            for el in [Element::Dipole { len_wl: 0.5 }, Element::Hertzian] {
                let mut em = single(el);
                em.antenna.array = LinearArray {
                    n: 8,
                    spacing_wl: 0.5,
                    phase: 60.0 * DEG,
                    axis,
                    taper: Taper::Uniform,
                };
                let nf = NearField::new(&em);
                // element field per unit pattern
                let scale = match el {
                    Element::Hertzian => ETA0 * TAU * em.short_len_wl / (4.0 * PI * r),
                    _ => ETA0 / (TAU * r),
                };
                for i in 1..18 {
                    for j in 0..12 {
                        let d = crate::Direction::new(i as f64 * 10.0 * DEG, j as f64 * 30.0 * DEG);
                        let u = d.unit();
                        let (e, _) = nf.eh(u.map(|v| r * v)).unwrap();
                        let got = magnitude(&e) / scale;
                        let want = em.antenna.pattern(d);
                        assert!((got - want).abs() < 1e-3, "{axis:?} {el:?} {d:?}");
                    }
                }
            }
        }
    }

    #[test]
    fn pose_moves_and_turns_the_field() {
        let base = emitters();
        for em0 in &base[..4] {
            let mut em = *em0;
            em.pose = Pose::from_angles([0.4, -0.3, 0.2], 35.0 * DEG, 120.0 * DEG, 15.0 * DEG);
            let (a, b) = (NearField::new(em0), NearField::new(&em));
            for q in points(10, 2.0) {
                if wire_dist(&a, q) < 0.01 {
                    continue;
                }
                let (e0, h0) = a.eh(q).unwrap();
                let m = &em.pose.rotation;
                let turned = rotate_c(m, q.map(c));
                let p = [0, 1, 2].map(|i| turned[i].re + em.pose.position[i]);
                let (e1, h1) = b.eh(p).unwrap();
                assert!(rel(&e1, &rotate_c(m, e0)) < 1e-12);
                assert!(rel(&h1, &rotate_c(m, h0)) < 1e-12);
            }
        }
        // tilt 90° toward x: x-directed dipole
        let mut em = single(Element::Hertzian);
        em.pose = Pose::from_angles([0.0; 3], 90.0 * DEG, 0.0, 0.0);
        let nf = NearField::new(&em);
        for p in points(10, 2.0) {
            let (e, h) = nf.eh(p).unwrap();
            // relabel axes: local (y, z, x)
            let (el, hl) = hertz_ref(c(em.short_len_wl), TAU, [p[1], p[2], p[0]]);
            let back = |v: CVec3| [v[2], v[0], v[1]];
            assert!(rel(&e, &back(el)) < 1e-12 && rel(&h, &back(hl)) < 1e-12);
        }
    }

    #[test]
    fn centre_fed_symmetry() {
        for len in [0.5, 1.0, 1.25] {
            let nf = NearField::new(&dipole(len));
            for p in points(20, 1.5) {
                if wire_dist(&nf, p) < 0.01 {
                    continue;
                }
                let (a, _) = nf.eh(p).unwrap();
                let (b, _) = nf.eh([p[0], p[1], -p[2]]).unwrap();
                let s = magnitude(&a);
                assert!((a[2] - b[2]).norm() < 1e-12 * s);
                assert!((a[0] + b[0]).norm() < 1e-12 * s);
                assert!((a[1] + b[1]).norm() < 1e-12 * s);
            }
        }
    }

    #[test]
    fn axis_past_the_ends_is_smooth() {
        for len in [0.5, 1.0, 1.25] {
            let nf = NearField::new(&dipole(len));
            let z = 0.5 * len + 0.3;
            // series side vs exact side
            let (e1, h1) = nf.eh([1e-9, 0.0, z]).unwrap();
            let (e2, h2) = nf.eh([1e-4, 0.0, z]).unwrap();
            assert!((e1[2] - e2[2]).norm() < 1e-5 * e2[2].norm());
            let (s1, s2) = (e1[0] / 1e-9, e2[0] / 1e-4);
            assert!((s1 - s2).norm() < 1e-5 * s2.norm());
            let (t1, t2) = (h1[1] / 1e-9, h2[1] / 1e-4);
            assert!((t1 - t2).norm() < 1e-5 * t2.norm());
            let (e0, h0) = nf.eh([0.0, 0.0, z]).unwrap();
            assert!(e0.iter().all(|v| v.is_finite()) && magnitude(&h0) == 0.0);
        }
    }

    #[test]
    fn packed_sum_matches_element_by_element() {
        let mut list = emitters();
        // touching ends share one wave
        let mut z = dipole(0.5);
        z.antenna.array = LinearArray {
            n: 5,
            spacing_wl: 0.5,
            phase: 1.1,
            axis: ArrayAxis::Z,
            taper: Taper::Uniform,
        };
        assert_eq!(NearField::new(&z).waves.fours.len(), 2);
        list.push(z);
        for em in list {
            let mut nf = NearField::new(&em);
            let Kind::Dipole { cos_kh } = nf.kind else {
                continue;
            };
            // in the frame of the antenna itself
            nf.pose = single(Element::Isotropic).pose;
            for q in points(200, 2.0) {
                if wire_dist(&nf, q) < 0.01 {
                    continue;
                }
                let (e, h) = nf.dipole::<LANES, true>(q);
                let (er, hr) = nf.dipole_exact(q, cos_kh);
                assert!(rel(&e, &er) < 1e-11 && rel(&h, &hr) < 1e-11, "{q:?}");
                let only = nf.dipole::<LANES, false>(q).0;
                assert_eq!(e, only);
            }
        }
    }
}
