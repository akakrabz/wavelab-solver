//! One shape at one frequency, factorised, ready for any number of sources.

mod blend;

use crate::card;
use crate::dense::{Dense, Factor};
use crate::emit::{self, Sheet};
use crate::matrix::{self, Shape, Times};
use crate::near::Near;
use crate::panel::{Disc, Panel};
use crate::rules::gauss;
use crate::source::{airy, Known, What};
use crate::{Progress, Stop, C64};
use num_complex::Complex32;
use parts::{add, dot, norm, scale, sub, Mesh, V3};
use rayon::prelude::*;
use std::f64::consts::PI;
use std::path::PathBuf;
use std::sync::{Arc, OnceLock};

pub use blend::Blend;

const ZERO: C64 = C64::new(0.0, 0.0);
const J: C64 = C64::new(0.0, 1.0);

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Air {
    /// Speed of sound, m/s.
    pub c: f64,
    /// Density, kg/m³.
    pub rho: f64,
}

impl Default for Air {
    fn default() -> Self {
        Self {
            c: 343.2,
            rho: 1.204,
        }
    }
}

/// What makes the sound.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Source {
    /// A round piston in the surface, `velocity` in m/s along `facing`.
    Piston {
        at: V3,
        facing: V3,
        radius: f64,
        velocity: C64,
    },
    /// A small pulsating source of volume velocity `flow`, m³/s, in the air or on the surface. On the
    /// surface it must lie in a flat face: at an edge or a corner of the mesh of a round body its power
    /// comes out up to 10 % too high.
    Point { at: V3, flow: C64 },
    /// Arrives from the direction `from` (unit vector), `pressure` at the origin.
    Plane { from: V3, pressure: C64 },
}

/// Where the matrix is factorised.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Method {
    /// The card if it is there and worth it.
    #[default]
    Auto,
    Processor,
    Card,
}

#[derive(Clone, Debug, Default)]
pub struct Options {
    pub method: Method,
    /// Folder with NVIDIA's libraries, if not the usual one.
    pub libs: Option<PathBuf>,
}

/// Total pressure on the surface, at the mesh nodes.
///
/// Right to about (kh)²/12 of the pressure for edges h: 3 % at 9 points per wavelength. [`System::field`]
/// at the same places is about twice as good, [`System::far`] ten times.
#[derive(Clone, Debug, PartialEq)]
pub struct Surface {
    pub source: Source,
    pub p: Vec<C64>,
}

/// The factorised problem.
pub struct System {
    pub mesh: Arc<Mesh>,
    pub air: Air,
    pub frequency: f64,
    shape: Shape,
    factor: Factor,
    near: Near,
    options: Options,
    note: Option<String>,
    /// Why the processor worked out the sources.
    late: OnceLock<String>,
    times: Times,
}

/// Bytes that a mesh of so many nodes needs: one full matrix in single precision, and what 8,000 nodes
/// and 16 sources took besides (0.60 GB in all, 0.51 GB of it the matrix) with some room. The near pairs of
/// two triangles per node, and the buffers for the card.
pub fn memory(nodes: usize) -> usize {
    8 * nodes * nodes / 50 * 51 + 2 * nodes * Near::BYTES + (384 << 20)
}

fn enough(nodes: usize, free: usize) -> Result<(), String> {
    let need = memory(nodes);
    if need <= free {
        return Ok(());
    }
    let gb = |b: usize| b as f64 / 1e9;
    Err(format!(
        "{nodes} surface points need {:.1} GB of memory, and {:.1} GB are free. Use a coarser mesh or a \
         lower frequency.",
        gb(need),
        gb(free)
    ))
}

/// What the machine can still give, in bytes. `None` where it does not say.
pub(crate) fn free_memory() -> Option<usize> {
    let text = std::fs::read_to_string("/proc/meminfo").ok()?;
    let line = text.lines().find(|l| l.starts_with("MemAvailable:"))?;
    let kb: usize = line.split_whitespace().nth(1)?.parse().ok()?;
    Some(kb * 1024)
}

impl System {
    pub fn build(
        mesh: Arc<Mesh>,
        air: Air,
        frequency: f64,
        options: &Options,
        progress: &(dyn Fn(Progress) + Sync),
        stop: &Stop,
    ) -> Result<Self, String> {
        stop.check()?;
        mesh.check()?;
        let positive = |v: f64| v > 0.0 && v.is_finite();
        if !(positive(frequency) && positive(air.c) && positive(air.rho)) {
            return Err("frequency, speed of sound and density must be above 0".into());
        }
        let n = mesh.nodes.len();
        if let Some(free) = free_memory() {
            enough(n, free)?;
        }
        let k = 2.0 * PI * frequency / air.c;
        let shape = Shape::new(&mesh, k);
        let filled = matrix::assemble(&shape, k, options, progress, stop)?;
        let factor = Dense { n, a: filled.a }.factor(options, progress, stop)?;
        let notes: Vec<&str> = filled
            .note
            .iter()
            .map(String::as_str)
            .chain(factor.note())
            .collect();
        let note = (!notes.is_empty()).then(|| notes.join(". "));
        Ok(Self {
            mesh,
            air,
            frequency,
            shape,
            factor,
            near: filled.near,
            options: options.clone(),
            note,
            late: OnceLock::new(),
            times: filled.times,
        })
    }

    pub fn wavenumber(&self) -> f64 {
        2.0 * PI * self.frequency / self.air.c
    }

    /// The card did the factorisation.
    pub fn on_card(&self) -> bool {
        self.factor.on_card()
    }

    /// Why the processor did something although the card looked worth it, in one line.
    pub fn note(&self) -> Option<&str> {
        self.note.as_deref().or(self.late.get().map(String::as_str))
    }

    /// Time to fill the matrix.
    #[doc(hidden)]
    pub fn times(&self) -> Times {
        self.times
    }

    /// ωρ.
    fn wrho(&self) -> f64 {
        2.0 * PI * self.frequency * self.air.rho
    }

    /// The sound of `source` alone, without any body.
    pub fn free(&self, source: &Source, x: V3) -> C64 {
        let k = self.wavenumber();
        let what = match *source {
            Source::Plane { from, pressure } => What::Plane { from, pressure },
            Source::Point { at, flow } => What::Points(vec![(at, J * self.wrho() * flow)]),
            Source::Piston {
                at,
                facing,
                radius,
                velocity,
            } => What::Piston {
                disc: Disc {
                    at,
                    normal: facing,
                    radius,
                },
                drive: J * self.wrho() * velocity,
            },
        };
        Known {
            what,
            k,
            split: false,
        }
        .value(x)
    }

    /// The triangle nearest to x, the nearest point on it, and how far that is.
    fn nearest(&self, x: V3) -> (usize, V3, f64) {
        let mut best = (0, x, f64::MAX);
        for (t, p) in self.shape.panels.iter().enumerate() {
            if norm(sub(p.centre, x)) - p.radius < best.2 {
                let foot = p.nearest(x).0;
                let gap = norm(sub(foot, x));
                if gap < best.2 {
                    best = (t, foot, gap);
                }
            }
        }
        best
    }

    fn is_inside(&self, x: V3) -> bool {
        let (t, _, gap) = self.nearest(x);
        if gap < 1e-6 * self.shape.panels[t].radius {
            return false;
        }
        let sum: f64 = self.shape.panels.iter().map(|p| p.solid_angle(x)).sum();
        sum < -2.0 * PI
    }

    /// Whether each point is inside a body; not if it is on the surface.
    pub fn inside(&self, points: &[V3]) -> Vec<bool> {
        points.par_iter().map(|&x| self.is_inside(x)).collect()
    }

    /// Split a source into the part that is known and how to get the rest.
    fn known(&self, source: &Source) -> Result<Known, String> {
        let k = self.wavenumber();
        let finite = |v: V3| v.iter().all(|c| c.is_finite());
        match *source {
            Source::Plane { from, pressure } => {
                let long = norm(from);
                if !(finite(from) && long > 0.0) {
                    return Err("a plane wave needs a direction".into());
                }
                let from = scale(from, 1.0 / long);
                Ok(Known {
                    what: What::Plane { from, pressure },
                    k,
                    split: false,
                })
            }
            Source::Piston {
                at,
                facing,
                radius,
                velocity,
            } => {
                if !(finite(at) && finite(facing) && norm(facing) > 0.0 && radius > 0.0) {
                    return Err("a piston needs a place, a direction and a radius above 0".into());
                }
                let facing = scale(facing, 1.0 / norm(facing));
                let (t, foot, gap) = self.nearest(at);
                let p = &self.shape.panels[t];
                let place = || {
                    format!(
                        "at {:.2}, {:.2}, {:.2} mm",
                        at[0] * 1e3,
                        at[1] * 1e3,
                        at[2] * 1e3
                    )
                };
                if gap > 0.1 * radius || dot(facing, p.normal) < 0.99 {
                    return Err(format!(
                        "the piston {} is not in a face of a body, or faces into it",
                        place()
                    ));
                }
                let normal = p.normal;
                let disc = Disc {
                    at: foot,
                    normal,
                    radius,
                };
                let (side, up) = disc.axes();
                let over = (0..12).any(|i| {
                    let (s, c) = (PI * f64::from(i) / 6.0).sin_cos();
                    let rim = add(foot, scale(add(scale(side, c), scale(up, s)), radius));
                    self.nearest(rim).2 > 0.1 * radius
                });
                if over {
                    return Err(format!(
                        "the piston {} reaches over the edge of its face",
                        place()
                    ));
                }
                Ok(Known {
                    what: What::Piston {
                        disc,
                        drive: 2.0 * J * self.wrho() * velocity,
                    },
                    k,
                    split: true,
                })
            }
            Source::Point { at, flow } => {
                if !finite(at) {
                    return Err("a point source needs a place".into());
                }
                let drive = J * self.wrho() * flow;
                let (t, foot, gap) = self.nearest(at);
                let p = &self.shape.panels[t];
                let points = |all, split| {
                    Ok(Known {
                        what: What::Points(all),
                        k,
                        split,
                    })
                };
                if gap < 1e-3 * p.radius {
                    return points(vec![(foot, 2.0 * drive)], true);
                }
                if self.is_inside(at) {
                    return Err(format!(
                        "the source at {:.2}, {:.2}, {:.2} mm is inside a body",
                        at[0] * 1e3,
                        at[1] * 1e3,
                        at[2] * 1e3
                    ));
                }
                if gap < 2.0 * p.radius {
                    // so close that the mesh cannot follow the pressure below it: add the mirror image
                    let image = sub(scale(foot, 2.0), at);
                    if self.is_inside(image) && self.nearest(image).2 > 0.5 * gap {
                        return points(vec![(at, drive), (image, drive)], true);
                    }
                }
                points(vec![(at, drive)], false)
            }
        }
    }

    /// ∫ φᵢ (p_inc + α ∂p_inc/∂n), α = −j/k.
    fn load(&self, known: &Known) -> Vec<C64> {
        let over = J / known.k;
        let one = |p: &Panel| known.weigh(p, |v, dn| v - over * dn);
        let parts: Vec<[C64; 3]> = self.shape.panels.par_iter().map(one).collect();
        let mut out = vec![ZERO; self.mesh.nodes.len()];
        for (t, part) in self.mesh.triangles.iter().zip(parts) {
            for i in 0..3 {
                out[t[i] as usize] += part[i];
            }
        }
        out
    }

    /// Surface pressures for many sources, one solve each.
    pub fn solve(&self, sources: &[Source], stop: &Stop) -> Result<Vec<Surface>, String> {
        stop.check()?;
        let n = self.mesh.nodes.len();
        let known: Vec<Known> = sources
            .iter()
            .map(|s| self.known(s))
            .collect::<Result<_, _>>()?;
        let split: Vec<&Known> = known.iter().filter(|k| k.split).collect();
        let flux: Vec<Vec<[C64; 3]>> = split
            .iter()
            .map(|k| stop.check().map(|()| self.flux(k)))
            .collect::<Result<_, _>>()?;
        let k = self.wavenumber();
        let (driven, note) = matrix::apply(&self.shape, k, &flux, &self.near, &self.options, stop)?;
        if let Some(note) = note {
            let _ = self.late.set(note);
        }
        let mut driven = driven.into_iter();
        let mut b: Vec<Complex32> = Vec::with_capacity(n * sources.len());
        // scaled to about 1, since single precision has little room at the ends
        let mut sizes = Vec::new();
        for k in &known {
            let load: Vec<C64> = if k.split {
                driven.by_ref().take(n).collect()
            } else {
                self.load(k)
            };
            let size = load.iter().map(|v| v.norm()).fold(0.0, f64::max);
            let size = if size > 0.0 { size } else { 1.0 };
            sizes.push(size);
            b.extend(load.iter().map(|v| {
                let v = v / size;
                Complex32::new(v.re as f32, v.im as f32)
            }));
        }
        stop.check()?;
        self.factor.solve(&mut b, sources.len());
        stop.check()?;
        let finish = |(((source, known), size), x): (((&Source, &Known), &f64), &[Complex32])| {
            let p = x.iter().zip(&self.mesh.nodes).map(|(v, &at)| {
                let v = C64::new(f64::from(v.re), f64::from(v.im)) * size;
                if known.split {
                    v + known.value(at)
                } else {
                    v
                }
            });
            Surface {
                source: *source,
                p: p.collect(),
            }
        };
        let columns = b.par_chunks(n.max(1));
        Ok(sources
            .par_iter()
            .zip(&known)
            .zip(&sizes)
            .zip(columns)
            .map(finish)
            .collect())
    }

    fn flux(&self, known: &Known) -> Vec<[C64; 3]> {
        self.shape
            .panels
            .par_iter()
            .map(|p| known.flux(p))
            .collect()
    }

    /// What the surface sends.
    fn sheet(&self, on: &Surface) -> Option<Sheet> {
        let known = self.known(&on.source).ok()?;
        if on.p.len() != self.mesh.nodes.len() {
            return None;
        }
        let rest: Vec<C64> = if known.split {
            let one = |(p, &x): (&C64, &V3)| p - known.value(x);
            on.p.par_iter().zip(&self.mesh.nodes).map(one).collect()
        } else {
            on.p.clone()
        };
        let flux = if known.split {
            self.flux(&known)
        } else {
            vec![[ZERO; 3]; self.mesh.triangles.len()]
        };
        let corners = self.mesh.triangles.iter().zip(flux);
        let all = corners
            .map(|(t, g)| (t.map(|i| rest[i as usize]), g))
            .collect();
        Some(Sheet::new(&self.shape, known, all))
    }

    /// Total pressure in the air at `points`: p(x) = known(x) + ∫ (p ∂G/∂n − G ∂p/∂n) dS, with exact
    /// integrals over the triangles close to x. 0 at points inside a body, see [`System::inside`]; on
    /// the surface, the value just outside.
    pub fn field(&self, on: &Surface, points: &[V3]) -> Vec<C64> {
        self.field_until(on, points, &Stop::default())
            .unwrap_or_else(|_| vec![ZERO; points.len()])
    }

    /// The same, and it can be stopped. Many points go to the card if there is one.
    pub fn field_until(
        &self,
        on: &Surface,
        points: &[V3],
        stop: &Stop,
    ) -> Result<Vec<C64>, String> {
        let sheet = self
            .sheet(on)
            .ok_or("this sound does not belong to this surface")?;
        let k = self.wavenumber();
        let whole = |rest: Option<C64>, x: V3| match rest {
            Some(p) => p + sheet.known.value(x),
            None => ZERO,
        };
        let count = points.len().saturating_mul(self.shape.panels.len());
        // farther away the phase loses digits in single precision
        let close = points.iter().all(|&x| k * norm(x) < 2000.0);
        if self.options.method != Method::Processor && count > card::WAVES_FROM && close {
            let patches = emit::patches(&self.shape, &sheet);
            let far = card::waves(&self.options, k, &patches, points, stop);
            stop.check()?;
            if let Ok(far) = far {
                let one = |(&x, far): (&V3, (C64, f64))| {
                    whole(emit::complete(&self.shape, &sheet, k, x, far), x)
                };
                return Ok(points.par_iter().zip(far).map(one).collect());
            }
        }
        points
            .par_iter()
            .map(|&x| {
                stop.check()?;
                Ok(whole(emit::at(&self.shape, &sheet, k, x), x))
            })
            .collect()
    }

    /// Far field F in the unit directions `to`: p → F·e^(−jkr)/r at distance r from the origin.
    ///
    /// For a plane wave, only what the bodies scatter.
    pub fn far(&self, on: &Surface, to: &[V3]) -> Vec<C64> {
        self.far_many(&[on], to).pop().unwrap_or_default()
    }

    /// The same for many sources, one list each. Faster than one after the other.
    pub fn far_many(&self, on: &[&Surface], to: &[V3]) -> Vec<Vec<C64>> {
        let sheets: Option<Vec<Sheet>> = on.par_iter().map(|s| self.sheet(s)).collect();
        let Some(sheets) = sheets else {
            return vec![vec![ZERO; to.len()]; on.len()];
        };
        let k = self.wavenumber();
        let rows: Vec<Vec<C64>> = to
            .par_iter()
            .map(|&d| emit::far(&self.shape, &sheets, k, d))
            .collect();
        (0..on.len())
            .map(|s| rows.iter().map(|r| r[s]).collect())
            .collect()
    }

    /// Power that the source gives to the air, watts: ½ Re ∫ p v* over it. 0 for a plane wave.
    pub fn power(&self, on: &Surface) -> f64 {
        let Some(sheet) = self.sheet(on) else {
            return 0.0;
        };
        let (known, k) = (&sheet.known, self.wavenumber());
        let rest = |x: V3| emit::at(&self.shape, &sheet, k, x).unwrap_or(ZERO);
        match on.source {
            Source::Plane { .. } => 0.0,
            Source::Piston { velocity, .. } => {
                let What::Piston { disc, .. } = &known.what else {
                    return 0.0;
                };
                // the mean of the rest over the disc, a ring of points per Gauss point of r²
                let wide = k * disc.radius;
                let (rings, sectors) = (2 + (0.5 * wide) as usize, 4 + 2 * wide.ceil() as usize);
                let (u, v) = disc.axes();
                let mut spots = Vec::with_capacity(rings * sectors);
                for (r2, w) in gauss(rings) {
                    for i in 0..sectors {
                        let (s, c) = (2.0 * PI * i as f64 / sectors as f64).sin_cos();
                        let out = scale(add(scale(u, c), scale(v, s)), disc.radius * r2.sqrt());
                        spots.push((add(disc.at, out), w / sectors as f64));
                    }
                }
                let mean: C64 = spots.par_iter().map(|&(x, w)| w * rest(x)).sum();
                // a piston in an endless wall: ½ρc·area·v²·(1 − 2J₁(2ka)/(2ka)) (Rayleigh)
                let area = PI * disc.radius * disc.radius;
                let zc = self.air.rho * self.air.c;
                let own = zc * velocity.norm_sqr() * (1.0 - airy(2.0 * k * disc.radius));
                0.5 * area * (own + (mean * velocity.conj()).re)
            }
            Source::Point { at, flow } => {
                let What::Points(all) = &known.what else {
                    return 0.0;
                };
                // the part of jωρQe^(−jkr)/(4πr) in step with Q at r = 0 is ωρkQ/(4π)
                let mut p = rest(at) * flow.conj();
                for (from, drive) in all {
                    let r = norm(sub(at, *from));
                    let own = drive * flow.conj() / (4.0 * PI);
                    p += if r < 1e-9 {
                        own * C64::new(0.0, -k)
                    } else {
                        own * C64::from_polar(1.0 / r, -k * r)
                    };
                }
                0.5 * p.re
            }
        }
    }

    /// Error estimate per triangle, for refining where it is largest. The unit does not matter.
    ///
    /// The slope of the pressure jumps from triangle to triangle. Its distance from the mean slope
    /// around each corner (Zienkiewicz and Zhu, Int. J. Numer. Meth. Eng. 24, 1987) estimates its
    /// error, times √size for the norm that belongs to the hypersingular operator. The mean leaves out
    /// triangles beyond a sharp edge, where the slope may jump. The known part of a source does not
    /// count, and all sources count alike whatever their strength.
    pub fn doubt(&self, on: &[Surface]) -> Vec<f64> {
        let panels = &self.shape.panels;
        let triangles = &self.mesh.triangles;
        let mut around: Vec<Vec<u32>> = vec![Vec::new(); self.mesh.nodes.len()];
        for (t, c) in triangles.iter().enumerate() {
            c.iter().for_each(|&i| around[i as usize].push(t as u32));
        }
        let dot3 = |v: &[C64; 3], n: V3| v[0] * n[0] + v[1] * n[1] + v[2] * n[2];
        let each: Vec<Vec<f64>> = on
            .par_iter()
            .filter_map(|s| {
                let sheet = self.sheet(s)?;
                let size = sheet.known.strength();
                let slopes: Vec<[C64; 3]> = panels
                    .iter()
                    .zip(&sheet.corners)
                    .map(|(p, (w, _))| {
                        let g = [p.slope(0), p.slope(1), p.slope(2)];
                        std::array::from_fn(|a| (0..3).map(|i| w[i] * g[i][a]).sum())
                    })
                    .collect();
                let one = |t: usize| {
                    let p = &panels[t];
                    let off = triangles[t].map(|i| {
                        let mut mean = [ZERO; 3];
                        let mut area = 0.0;
                        for &o in &around[i as usize] {
                            let q = &panels[o as usize];
                            if dot(p.normal, q.normal) > SMOOTH {
                                area += q.area;
                                for a in 0..3 {
                                    mean[a] += q.area * slopes[o as usize][a];
                                }
                            }
                        }
                        let up = dot3(&mean, p.normal) / area;
                        std::array::from_fn(|a| mean[a] / area - up * p.normal[a] - slopes[t][a])
                    });
                    // ∫ of the square of a linear function: area/12·(Σ|eᵢ|² + |Σeᵢ|²)
                    let mut sum = 0.0;
                    for a in 0..3 {
                        let e: [C64; 3] = off.map(|e: [C64; 3]| e[a]);
                        sum += e.iter().map(|v| v.norm_sqr()).sum::<f64>();
                        sum += (e[0] + e[1] + e[2]).norm_sqr();
                    }
                    p.radius * p.area / 12.0 * sum / (size * size)
                };
                Some((0..triangles.len()).map(one).collect())
            })
            .collect();
        (0..triangles.len())
            .map(|t| each.iter().map(|e| e[t]).sum::<f64>().sqrt())
            .collect()
    }
}

/// Cosine of the largest angle between the normals of triangles on one smooth face.
const SMOOTH: f64 = 0.77;

#[cfg(test)]
mod tests {
    use super::*;

    fn driven(s: &System, flux: &[Vec<[C64; 3]>]) -> Vec<C64> {
        let (k, stop) = (s.wavenumber(), Stop::default());
        matrix::apply(&s.shape, k, flux, &s.near, &s.options, &stop)
            .unwrap()
            .0
    }

    /// A tetrahedron with its faces cut in 4ⁿ.
    fn body(n: usize) -> Mesh {
        let a = 0.01;
        let nodes = vec![[a, a, a], [a, -a, -a], [-a, a, -a], [-a, -a, a]];
        let mut m = Mesh {
            nodes,
            triangles: vec![[0, 1, 2], [0, 3, 1], [0, 2, 3], [1, 3, 2]],
            part: vec![],
        };
        for _ in 0..n {
            let mut middle = std::collections::HashMap::new();
            let mut next = vec![];
            for [i, j, l] in m.triangles.clone() {
                let mut mid = |a: u32, b: u32| {
                    *middle.entry((a.min(b), a.max(b))).or_insert_with(|| {
                        let q = scale(add(m.nodes[a as usize], m.nodes[b as usize]), 0.5);
                        m.nodes.push(q);
                        m.nodes.len() as u32 - 1
                    })
                };
                let (x, y, z) = (mid(i, j), mid(j, l), mid(l, i));
                next.extend([[i, x, z], [x, j, y], [z, y, l], [x, y, z]]);
            }
            m.triangles = next;
        }
        m.part = vec![0; m.triangles.len()];
        m
    }

    #[test]
    fn too_large_a_matrix_is_refused() {
        assert!(enough(25_000, 6_000_000_000).is_ok());
        let words = enough(60_000, 20_000_000_000).unwrap_err();
        assert!(
            words.contains("30.2 GB") && words.contains("20.0 GB"),
            "{words}"
        );
        assert!(free_memory().is_some_and(|b| b > 0));
    }

    #[test]
    fn both_ways_to_drive_the_body_agree() {
        let air = Air::default();
        let s = System::build(
            Arc::new(body(4)),
            air,
            10e3,
            &Options::default(),
            &|_| {},
            &Stop::default(),
        )
        .unwrap();
        let n = s.mesh.nodes.len();
        // Kv, Vq and so on of sound that is smooth inside: −V∂v/∂n + (j/k)(½ + K′)∂v/∂n + v + … = 0 turns
        // the load of the whole pressure into that of the scattered one
        for source in [
            Source::Plane {
                from: [0.6, 0.0, 0.8],
                pressure: C64::new(1.0, 0.0),
            },
            Source::Point {
                at: [0.02, 0.01, 0.03],
                flow: C64::new(1e-3, 0.0),
            },
        ] {
            let mut known = s.known(&source).unwrap();
            assert!(!known.split);
            let whole = s.solve(&[source], &Stop::default()).unwrap().remove(0);
            known.split = true;
            let load = driven(&s, &[s.flux(&known)]);
            let mut b: Vec<Complex32> = load
                .iter()
                .map(|v| Complex32::new(v.re as f32, v.im as f32))
                .collect();
            s.factor.solve(&mut b, 1);
            let mut off = 0.0;
            let mut all = 0.0;
            for i in 0..n {
                let p =
                    C64::new(f64::from(b[i].re), f64::from(b[i].im)) + known.value(s.mesh.nodes[i]);
                off += (p - whole.p[i]).norm_sqr();
                all += whole.p[i].norm_sqr();
            }
            let off = (off / all).sqrt();
            println!("{n} points: {off:.1e}");
            assert!(off < 0.01, "{off}");
        }
    }

    /// The kernel of `card::waves`, word for word but in double precision.
    fn as_the_card_does(patches: &[card::Patch], k: f64, x: V3) -> (C64, f64) {
        let (mut sum, mut angle) = (ZERO, 0.0);
        for p in patches {
            if norm(sub(x, p.centre)) < p.skip {
                continue;
            }
            for q in 0..6 {
                let d = sub(x, p.at[q]);
                let r = norm(d);
                let slope = dot(d, p.normal) / (r * r);
                let wide = |v: Complex32| C64::new(f64::from(v.re), f64::from(v.im));
                let front = wide(p.double[q]) * slope * C64::new(1.0, k * r) - wide(p.single[q]);
                sum += front * C64::from_polar(1.0 / r, -k * r);
                angle += p.share[q] * slope / r;
            }
        }
        (sum, angle)
    }

    #[test]
    fn the_way_over_the_card_gives_the_same_field() {
        let mesh = Arc::new(body(4));
        let s = System::build(
            mesh,
            Air::default(),
            40e3,
            &Options::default(),
            &|_| {},
            &Stop::default(),
        )
        .unwrap();
        let source = Source::Point {
            at: [0.02, 0.01, 0.03],
            flow: C64::new(1e-3, 0.0),
        };
        let on = s.solve(&[source], &Stop::default()).unwrap().remove(0);
        let sheet = s.sheet(&on).unwrap();
        let patches = emit::patches(&s.shape, &sheet);
        let k = s.wavenumber();
        let mut points = Vec::new();
        for i in 0..400 {
            let t = f64::from(i);
            points.push([
                0.02 * (1.7 * t).sin(),
                0.02 * (2.3 * t).cos(),
                0.02 * (3.1 * t).sin(),
            ]);
        }
        // some just above, on and just below the surface
        points.extend((0..40).map(|t| {
            let p = &s.shape.panels[7 * t];
            add(p.centre, scale(p.normal, 1e-5 * (t as f64 % 3.0 - 1.0)))
        }));
        let direct = s.field(&on, &points);
        let loud = direct.iter().map(|v| v.norm()).fold(0.0, f64::max);
        let (mut worst, mut inside) = (0.0f64, 0);
        for (&x, &want) in points.iter().zip(&direct) {
            let got = emit::complete(&s.shape, &sheet, k, x, as_the_card_does(&patches, k, x));
            assert_eq!(got.is_none(), s.is_inside(x), "{x:?}");
            inside += usize::from(got.is_none());
            let got = got.map_or(ZERO, |p| p + sheet.known.value(x));
            worst = worst.max((got - want).norm() / loud);
        }
        println!(
            "{inside} of {} points inside, worst difference {worst:.1e}",
            points.len()
        );
        assert!(inside > 10 && worst < 1e-4, "{inside} {worst}");
    }

    /// A source inside a plate has a known field outside, which solves the problem for the flux that it
    /// makes on the surface: an exact answer for a thin plate with sharp edges.
    #[test]
    fn a_source_inside_a_thin_plate_has_a_known_answer() {
        use parts::{Detail, Part, Scene, Shape as Kind, Spot};
        let board = Kind::Board {
            width: 10e-3,
            depth: 8e-3,
            thickness: 1.6e-3,
            corner: 0.0,
            outline: Vec::new(),
        };
        let scene = Scene {
            parts: vec![Part::new("board", board, 0.0, 0.0)],
            ports: Vec::new(),
        };
        let at = [1e-3, 0.5e-3, -0.7e-3];
        for (size, goal) in [(1.4, 0.07), (0.8, 0.025)] {
            let mut detail = Detail::even(size * 1e-3);
            detail.spots.push(Spot {
                at,
                radius: 1.5e-3,
                size: 0.35 * size * 1e-3,
            });
            let mesh = Arc::new(parts::mesh(&scene, &detail).unwrap());
            let s = System::build(
                mesh,
                Air::default(),
                40e3,
                &Options::default(),
                &|_| {},
                &Stop::default(),
            )
            .unwrap();
            let k = s.wavenumber();
            let known = Known {
                what: What::Points(vec![(at, C64::new(1.0, 0.0))]),
                k,
                split: true,
            };
            // the flux of the source, −(−∂/∂n)
            let flux: Vec<[C64; 3]> = s.flux(&known).iter().map(|g| g.map(|v| -v)).collect();
            let load = driven(&s, &[flux]);
            let size_of = load.iter().map(|v| v.norm()).fold(0.0, f64::max);
            let mut b: Vec<Complex32> = load
                .iter()
                .map(|v| Complex32::new((v.re / size_of) as f32, (v.im / size_of) as f32))
                .collect();
            s.factor.solve(&mut b, 1);
            let (mut off, mut all) = ([0.0; 2], [0.0; 2]);
            for (v, &x) in b.iter().zip(&s.mesh.nodes) {
                let want = known.value(x);
                let got = C64::new(f64::from(v.re), f64::from(v.im)) * size_of;
                let side = usize::from(x[2] < -0.8e-3);
                off[side] += (got - want).norm_sqr();
                all[side] += want.norm_sqr();
            }
            let e = [0, 1].map(|i| (off[i] / all[i]).sqrt());
            println!(
                "{} points: {:.1e} on the upper face, {:.1e} on the lower",
                s.mesh.nodes.len(),
                e[0],
                e[1]
            );
            assert!(e[0] < goal && e[1] < goal, "{e:?}");
        }
    }
}
