//! What a surface with known pressure and flux sends to points and far away.

use crate::card::Patch;
use crate::matrix::{fused, wave, Lanes, Shape, Slot, L, NONE};
use crate::panel::Panel;
use crate::rules::{sin_cos_f32, SIX};
use crate::source::Known;
use crate::C64;
use num_complex::Complex32;
use parts::{add, dot, norm, scale, sub, V3};
use std::f64::consts::PI;

const ZERO: C64 = C64::new(0.0, 0.0);

/// Pressure and flux at the corners of a triangle.
pub type Corners = ([C64; 3], [C64; 3]);

/// The sound on all triangles, and the parts of it that come on top in closed form, with their weights.
pub struct Sheet {
    known: Vec<(C64, Known)>,
    corners: Vec<Corners>,
    /// The same at the points of every slot, times weight, area and 1/4π.
    lit: Vec<Vec<Lit>>,
}

struct Lit {
    p: [[Lanes; 2]; 6],
    q: [[Lanes; 2]; 6],
}

impl Sheet {
    pub fn new(shape: &Shape, known: Vec<(C64, Known)>, corners: Vec<Corners>) -> Self {
        let lit = shape
            .blocks
            .iter()
            .map(|b| {
                let slots = b.lanes.iter().enumerate();
                slots
                    .map(|(s, slot)| {
                        let mut lit = Lit {
                            p: [[NONE; 2]; 6],
                            q: [[NONE; 2]; 6],
                        };
                        for (m, &t) in b.triangles[s * L..].iter().take(L).enumerate() {
                            let (p, q) = &corners[t as usize];
                            for a in 0..b.points {
                                let mix = |v: &[C64; 3]| -> C64 {
                                    (0..3)
                                        .map(|i| v[i] * f64::from(slot.hat[a][i][m]))
                                        .sum::<C64>()
                                        / (4.0 * PI)
                                };
                                let (p, q) = (mix(p), mix(q));
                                lit.p[a][0][m] = p.re as f32;
                                lit.p[a][1][m] = p.im as f32;
                                lit.q[a][0][m] = q.re as f32;
                                lit.q[a][1][m] = q.im as f32;
                            }
                        }
                        lit
                    })
                    .collect()
            })
            .collect();
        Self {
            known,
            corners,
            lit,
        }
    }

    /// The parts that come on top, at x.
    pub fn known(&self, x: V3) -> C64 {
        self.known.iter().map(|(w, s)| w * s.value(x)).sum()
    }
}

/// Far field of several sheets of one shape in one direction: (1/4π) ∫ (jk d·n p − ∂p/∂n) e^(jk d·y).
pub fn far(shape: &Shape, sheets: &[Sheet], k: f64, to: V3) -> Vec<C64> {
    let known = |s: &Sheet| s.known.iter().map(|(w, s)| w * s.far(to)).sum();
    let mut out: Vec<C64> = sheets.iter().map(known).collect();
    let d = to.map(|v| v as f32);
    for (b, block) in shape.blocks.iter().enumerate() {
        let turn = C64::from_polar(1.0, k * dot(to, block.centre));
        for (s, slot) in block.lanes.iter().enumerate() {
            let mut waves = [[NONE; 3]; 6];
            phases(slot, block.points, d, k as f32, &mut waves);
            for (out, sheet) in out.iter_mut().zip(sheets) {
                let mut sum = [0.0; 2];
                gather(&waves, block.points, &sheet.lit[b][s], &mut sum);
                *out += turn * C64::new(sum[0], sum[1]);
            }
        }
    }
    out
}

/// cos and sin of the phase, and jk d·n.
#[inline(always)]
fn phases_in<const FMA: bool>(
    slot: &Slot,
    points: usize,
    d: [f32; 3],
    k: f32,
    out: &mut [[Lanes; 3]; 6],
) {
    for a in 0..points {
        let x = &slot.x[a];
        for m in 0..L {
            let path = fused::<FMA>(d[0], x[0][m], fused::<FMA>(d[1], x[1][m], d[2] * x[2][m]));
            let (s, c) = sin_cos_f32(k * path);
            let n = &slot.normal;
            out[a][0][m] = c;
            out[a][1][m] = s;
            out[a][2][m] = k * (d[0] * n[0][m] + d[1] * n[1][m] + d[2] * n[2][m]);
        }
    }
}

#[inline(always)]
fn gather_in<const FMA: bool>(
    waves: &[[Lanes; 3]; 6],
    points: usize,
    lit: &Lit,
    out: &mut [f64; 2],
) {
    let mut sum = [NONE; 2];
    for a in 0..points {
        let ([c, s, n], [pr, pi], [qr, qi]) = (&waves[a], &lit.p[a], &lit.q[a]);
        for m in 0..L {
            let re = -fused::<FMA>(n[m], pi[m], qr[m]);
            let im = fused::<FMA>(n[m], pr[m], -qi[m]);
            sum[0][m] = fused::<FMA>(re, c[m], fused::<FMA>(-im, s[m], sum[0][m]));
            sum[1][m] = fused::<FMA>(re, s[m], fused::<FMA>(im, c[m], sum[1][m]));
        }
    }
    for (o, s) in out.iter_mut().zip(sum) {
        *o += f64::from(s.iter().sum::<f32>());
    }
}

/// Adds p ∂G/∂n_y − G ∂p/∂n of the triangles in `mask` at `x`, and ∂(1/4πr)/∂n_y for the solid angle.
/// If `r0` = |x| is not 0, the phase counts from there: r − r₀ = (y² − 2x·y)/(r + r₀) keeps its digits
/// however far away x is.
#[inline(always)]
#[allow(clippy::too_many_arguments)]
fn near_in<const FMA: bool>(
    slot: &Slot,
    points: usize,
    lit: &Lit,
    x: [f32; 3],
    k: f32,
    r0: f32,
    mask: &Lanes,
    out: &mut [f64; 3],
) {
    let mut sum = [NONE; 3];
    for a in 0..points {
        let y = &slot.x[a];
        let mut w = wave::<FMA>(y, &x, k);
        if r0 > 0.0 {
            for m in 0..L {
                let path = fused::<FMA>(
                    y[0][m],
                    y[0][m] - 2.0 * x[0],
                    fused::<FMA>(
                        y[1][m],
                        y[1][m] - 2.0 * x[1],
                        y[2][m] * (y[2][m] - 2.0 * x[2]),
                    ),
                );
                let over = w.over2[m].sqrt();
                let (s, c) = sin_cos_f32(k * path / (1.0 / over + r0));
                w.re[m] = c * over;
                w.im[m] = -s * over;
            }
        }
        let ([pr, pi], [qr, qi]) = (&lit.p[a], &lit.q[a]);
        for m in 0..L {
            let dn = slot.normal[0][m] * w.d[0][m]
                + slot.normal[1][m] * w.d[1][m]
                + slot.normal[2][m] * w.d[2][m];
            let t = -dn * w.over2[m] * mask[m];
            let (g, h, kr) = (w.re[m], w.im[m], w.kr[m]);
            let (hr, hi) = (t * fused::<FMA>(-kr, h, g), t * fused::<FMA>(kr, g, h));
            let (g, h) = (g * mask[m], h * mask[m]);
            sum[0][m] += pr[m] * hr - pi[m] * hi - qr[m] * g + qi[m] * h;
            sum[1][m] += pr[m] * hi + pi[m] * hr - qr[m] * h - qi[m] * g;
            sum[2][m] += t * w.over2[m].sqrt() * slot.weight[a][m];
        }
    }
    for (o, s) in out.iter_mut().zip(sum) {
        *o += f64::from(s.iter().sum::<f32>());
    }
}

crate::matrix::wide!(phases, phases_wide, phases_in, (slot: &Slot, points: usize, d: [f32; 3], k: f32,
    out: &mut [[Lanes; 3]; 6]));
crate::matrix::wide!(gather, gather_wide, gather_in, (waves: &[[Lanes; 3]; 6], points: usize, lit: &Lit,
    out: &mut [f64; 2]));
crate::matrix::wide!(near, near_wide, near_in, (slot: &Slot, points: usize, lit: &Lit, x: [f32; 3], k: f32,
    r0: f32, mask: &Lanes, out: &mut [f64; 3]));

/// The integral over the surface at x, without the known part. `None` inside a body. A point on the
/// surface gets the value just outside.
pub fn at(shape: &Shape, sheet: &Sheet, k: f64, x: V3) -> Option<C64> {
    let (mut sum, mut angle) = (ZERO, 0.0);
    let mut close: Vec<u32> = Vec::new();
    for (b, block) in shape.blocks.iter().enumerate() {
        let from = sub(x, block.centre).map(|v| v as f32);
        // in radii of the triangle: the rule is good to 1e-4 beyond
        let reach = if block.points == 3 { 8.0 } else { REACH as f32 };
        let clear = norm(sub(x, block.centre)) > block.radius + f64::from(reach) * block.largest;
        let r0 = if clear {
            norm(sub(x, block.centre))
        } else {
            0.0
        };
        let mut part = [0.0; 3];
        for (s, slot) in block.lanes.iter().enumerate() {
            let mut mask = slot.real;
            if !clear {
                for m in 0..L {
                    let d: f32 = (0..3).map(|a| (slot.centre[a][m] - from[a]).powi(2)).sum();
                    if d < (reach * slot.radius[m]).powi(2) && slot.real[m] > 0.0 {
                        mask[m] = 0.0;
                        close.push(block.triangles[s * L + m]);
                    }
                }
            }
            near(
                slot,
                block.points,
                &sheet.lit[b][s],
                from,
                k as f32,
                r0 as f32,
                &mask,
                &mut part,
            );
        }
        sum += C64::new(part[0], part[1]) * C64::from_polar(1.0, -k * r0);
        angle += part[2] / (4.0 * PI);
    }
    finish(shape, sheet, k, x, &close, sum, angle)
}

/// Adds the triangles that are close to x, exactly. `None` if x is inside a body, by the solid angle
/// over 4π: −1 there, 0 outside.
fn finish(
    shape: &Shape,
    sheet: &Sheet,
    k: f64,
    mut x: V3,
    close: &[u32],
    mut sum: C64,
    mut angle: f64,
) -> Option<C64> {
    // a point on the surface moves out a little, away from all faces that meet there
    let mut out = [0.0; 3];
    let mut size = f64::MAX;
    for &t in close {
        let p = &shape.panels[t as usize];
        if norm(sub(p.nearest(x), x)) < 1e-6 * p.radius {
            out = add(out, p.normal);
            size = size.min(p.radius);
        }
    }
    if size < f64::MAX {
        x = add(x, scale(out, 1.5e-6 * size / norm(out).max(0.1)));
    }
    for &t in close {
        let p = &shape.panels[t as usize];
        angle += p.solid_angle(x) / (4.0 * PI);
        let (single, double) = p.potentials(x, k);
        let (w, g) = &sheet.corners[t as usize];
        sum += (0..3)
            .map(|i| w[i] * double[i] - g[i] * single[i])
            .fold(ZERO, |a, b| a + b);
    }
    (angle > -0.5).then_some(sum)
}

/// Triangles nearer than this many radii are left out by the six-point rule.
const REACH: f64 = 4.0;

/// Every triangle with six points, in the order of the mesh, for [`crate::card::waves`].
pub fn patches(shape: &Shape, sheet: &Sheet) -> Vec<Patch> {
    let one = |(p, (w, g)): (&Panel, &Corners)| {
        let mix = |v: &[C64; 3], q: usize| {
            let (b, share) = SIX[q];
            let v =
                (0..3).map(|i| v[i] * b[i]).fold(ZERO, |a, b| a + b) * share * p.area / (4.0 * PI);
            Complex32::new(v.re as f32, v.im as f32)
        };
        Patch {
            centre: p.centre,
            skip: REACH * p.radius,
            normal: p.normal,
            at: SIX.map(|(b, _)| p.at(&b)),
            share: SIX.map(|(_, share)| share * p.area),
            double: std::array::from_fn(|q| mix(w, q)),
            single: std::array::from_fn(|q| mix(g, q)),
        }
    };
    shape.panels.iter().zip(&sheet.corners).map(one).collect()
}

/// What [`at`] gives, from the sum over the patches that the card did not skip.
pub fn complete(shape: &Shape, sheet: &Sheet, k: f64, x: V3, far: (C64, f64)) -> Option<C64> {
    let mut close = Vec::new();
    // the card compares in single precision: where that is a close call, do the point here
    let fuzz = 5e-7 * norm(x).max(shape.reach);
    for block in &shape.blocks {
        if norm(sub(x, block.centre)) > block.radius + REACH * block.largest + fuzz {
            continue;
        }
        for &t in &block.triangles {
            let p = &shape.panels[t as usize];
            let gap = norm(sub(x, p.centre)) - REACH * p.radius;
            if gap.abs() < fuzz + 1e-6 * p.radius {
                return at(shape, sheet, k, x);
            }
            if gap < 0.0 {
                close.push(t);
            }
        }
    }
    finish(shape, sheet, k, x, &close, far.0, far.1 / (4.0 * PI))
}
