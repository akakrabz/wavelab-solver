//! The part of the sound that is known in closed form.

use crate::panel::{Disc, Panel};
use crate::rules::{Point, SIX, TWELVE};
use crate::C64;
use parts::{add, dot, norm, scale, sub, V3};
use std::f64::consts::PI;

const ZERO: C64 = C64::new(0.0, 0.0);
const J: C64 = C64::new(0.0, 1.0);

/// Sound of a source as if nothing else were there, except the plane it sits on.
///
/// A source in a flat face acts like a free one of twice the strength at the same place: its own field
/// has no slope across that face. What is left of the pressure is smooth, so linear elements follow it.
#[derive(Clone, Debug)]
pub struct Known {
    pub what: What,
    pub k: f64,
    /// The body is solved for the rest only, driven by the flux −∂(known)/∂n. Otherwise for all of
    /// the pressure.
    pub split: bool,
}

#[derive(Clone, Debug)]
pub enum What {
    Plane {
        from: V3,
        pressure: C64,
    },
    /// jωρ times the volume velocity at each place.
    Points(Vec<(V3, C64)>),
    /// jωρ times the velocity.
    Piston {
        disc: Disc,
        drive: C64,
    },
}

impl Known {
    /// No closer than this to a point source, metres in units of the wavelength.
    fn floor(&self) -> f64 {
        1e-2 * 2.0 * PI / self.k
    }

    pub fn value(&self, x: V3) -> C64 {
        match &self.what {
            What::Plane { from, pressure } => {
                pressure * C64::from_polar(1.0, self.k * dot(*from, x))
            }
            What::Points(all) => all
                .iter()
                .map(|(at, drive)| {
                    let r = norm(sub(x, *at)).max(self.floor());
                    drive * C64::from_polar(1.0 / (4.0 * PI * r), -self.k * r)
                })
                .sum(),
            What::Piston { disc, drive } => drive * disc.potential(x, self.k).0,
        }
    }

    pub fn slope(&self, x: V3) -> [C64; 3] {
        match &self.what {
            What::Plane { from, .. } => {
                let v = J * self.k * self.value(x);
                from.map(|c| v * c)
            }
            What::Points(all) => {
                let mut out = [ZERO; 3];
                for (at, drive) in all {
                    let d = sub(x, *at);
                    let r = norm(d).max(self.floor());
                    let g = drive * C64::from_polar(1.0 / (4.0 * PI * r), -self.k * r);
                    let s = -g * C64::new(1.0, self.k * r) / (r * r);
                    for (o, d) in out.iter_mut().zip(d) {
                        *o += s * d;
                    }
                }
                out
            }
            What::Piston { disc, drive } => disc.potential(x, self.k).1.map(|v| v * drive),
        }
    }

    /// p → F·e^(−jkr)/r; nothing for a plane wave.
    pub fn far(&self, to: V3) -> C64 {
        let wave = |at: V3| C64::from_polar(1.0 / (4.0 * PI), self.k * dot(to, at));
        match &self.what {
            What::Plane { .. } => ZERO,
            What::Points(all) => all.iter().map(|(at, drive)| drive * wave(*at)).sum(),
            What::Piston { disc, drive } => {
                let side = sub(to, scale(disc.normal, dot(to, disc.normal)));
                let area = PI * disc.radius * disc.radius;
                drive * area * airy(self.k * disc.radius * norm(side)) * wave(disc.at)
            }
        }
    }

    /// How loud the source is, to compare errors of different ones. Not 0.
    pub fn strength(&self) -> f64 {
        let all = match &self.what {
            What::Plane { pressure, .. } => pressure.norm() / self.k,
            What::Points(all) => {
                all.iter().map(|(_, drive)| drive.norm()).sum::<f64>() / (4.0 * PI)
            }
            What::Piston { disc, drive } => drive.norm() * disc.radius * disc.radius / 4.0,
        };
        all.max(f64::MIN_POSITIVE.sqrt())
    }

    /// How near x is to the source.
    fn away(&self, x: V3) -> f64 {
        match &self.what {
            What::Plane { .. } => f64::MAX,
            What::Points(all) => all
                .iter()
                .map(|(at, _)| norm(sub(x, *at)))
                .fold(f64::MAX, f64::min),
            What::Piston { disc, .. } => {
                let d = sub(x, disc.at);
                let height = dot(d, disc.normal);
                let side = norm(sub(d, scale(disc.normal, height)));
                height.hypot((side - disc.radius).max(0.0))
            }
        }
    }

    /// ∫ φᵢ f over a triangle, in smaller pieces near the source; `f` gets the known pressure and its
    /// slope along the normal.
    pub fn weigh(&self, p: &Panel, f: impl Fn(C64, C64) -> C64) -> [C64; 3] {
        let mut sum = [ZERO; 3];
        let whole = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];
        let mut todo = vec![(whole, 0)];
        while let Some((part, depth)) = todo.pop() {
            let mix = |b: &[f64; 3]| -> [f64; 3] {
                std::array::from_fn(|i| (0..3).map(|j| b[j] * part[j][i]).sum())
            };
            let r = p.radius * 0.5f64.powi(depth);
            let away = self.away(p.at(&mix(&[1.0 / 3.0; 3])));
            if depth < 9 && away < 2.5 * r {
                todo.extend(Panel::quarters().map(|q| (q.map(|b| mix(&b)), depth + 1)));
                continue;
            }
            let rule: &[Point] = if away > 8.0 * r && self.k * r < 0.5 {
                &SIX
            } else {
                &TWELVE
            };
            for (b, w) in rule {
                let b = mix(b);
                let x = p.at(&b);
                let g = self.slope(x);
                let dn = g[0] * p.normal[0] + g[1] * p.normal[1] + g[2] * p.normal[2];
                let v = f(self.value(x), dn) * w * p.area * 0.25f64.powi(depth);
                for i in 0..3 {
                    sum[i] += v * b[i];
                }
            }
        }
        sum
    }

    /// −∂(known)/∂n on a triangle: the linear function with the same mean and first moments, so that no
    /// flux is lost where it changes fast. Exactly zero on the face the source sits in.
    pub fn flux(&self, p: &Panel) -> [C64; 3] {
        let level = |at: V3| dot(sub(at, p.corners[0]), p.normal).abs() < 1e-6 * p.radius;
        let flat = match &self.what {
            What::Plane { .. } => false,
            What::Points(all) => {
                // a source on this face, or a source and its mirror image
                all.iter().all(|(at, _)| level(*at))
                    || all.len() == 2 && {
                        let (a, b) = (all[0].0, all[1].0);
                        let across = sub(a, b);
                        level(scale(add(a, b), 0.5))
                            && dot(across, p.normal).abs() > (1.0 - 1e-9) * norm(across)
                    }
            }
            What::Piston { disc, .. } => level(disc.at) && dot(disc.normal, p.normal) > 1.0 - 1e-9,
        };
        if flat {
            return [ZERO; 3];
        }
        // the inverse of the mass matrix area/12·(1 + δᵢⱼ) is 3/area·(4δᵢⱼ − 1)
        let m = self.weigh(p, |_, dn| -dn);
        let all = m[0] + m[1] + m[2];
        m.map(|v| (4.0 * v - all) * 3.0 / p.area)
    }
}

/// 2 J₁(x)/x = (1/π) ∫ sin²ψ cos(x cos ψ) dψ over a full turn.
pub fn airy(x: f64) -> f64 {
    let n = 12 + 2 * x.abs().ceil() as usize;
    let term = |i: usize| {
        let (s, c) = (PI * (i as f64 + 0.5) / n as f64).sin_cos();
        s * s * (x * c).cos()
    };
    2.0 / n as f64 * (0..n).map(term).sum::<f64>()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn airy_function() {
        // J₁ from Abramowitz and Stegun, table 9.1
        for (x, j1) in [
            (1.0, 0.4400505857),
            (5.0, -0.3275791376),
            (10.0, 0.0434727462),
        ] {
            assert!((airy(x) - 2.0 * j1 / x).abs() < 1e-9, "{x}");
        }
        assert!((airy(0.0) - 1.0).abs() < 1e-14);
    }
}
