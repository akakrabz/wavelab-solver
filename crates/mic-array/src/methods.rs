//! Weights, Capon's method and matching pursuit.

use crate::beam::Steering;
use crate::{Frame, C64};
use parts::{dot, V3};
use serde::{Deserialize, Serialize};
use std::f64::consts::PI;

/// Weights over the array. Softer ends lower the array's own side lobes and widen the beam.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Taper {
    #[default]
    Even,
    Hann,
    Hamming,
    /// All side lobes this many dB down, 15 to 80. Needs an evenly spaced line.
    Chebyshev(f64),
}

/// Numbers of the microphones in their order along the axis.
pub(crate) fn along(places: &[V3], frame: &Frame) -> Vec<usize> {
    let mut order: Vec<usize> = (0..places.len()).collect();
    let at = |i: usize| dot(places[i], frame.axis);
    order.sort_by(|&i, &j| at(i).total_cmp(&at(j)));
    order
}

/// The order along the line if the steps are even within 5 %.
pub(crate) fn even_line(places: &[V3], frame: &Frame) -> Result<Vec<usize>, String> {
    let order = along(places, frame);
    let at = |i: usize| dot(places[order[i]], frame.axis);
    let last = places.len() - 1;
    let step = (at(last) - at(0)) / last as f64;
    let even = (0..last).all(|i| (at(i + 1) - at(i) - step).abs() <= 0.05 * step);
    if !frame.line || step <= 0.0 || !even {
        return Err("needs an evenly spaced line of microphones".into());
    }
    Ok(order)
}

pub(crate) fn weights(taper: Taper, places: &[V3], frame: &Frame) -> Result<Vec<f64>, String> {
    let n = places.len() as f64;
    // −1 to 1 over the array, with half a step of room at both ends
    let across = |axis: V3| -> Vec<f64> {
        let at: Vec<f64> = places.iter().map(|p| dot(*p, axis)).collect();
        let low = at.iter().copied().fold(f64::INFINITY, f64::min);
        let high = at.iter().copied().fold(f64::NEG_INFINITY, f64::max);
        let count = if frame.line { n } else { n.sqrt().max(2.0) };
        let half = 0.5 * (high - low) * count / (count - 1.0);
        let one = |v: &f64| (v - 0.5 * (low + high)) / half.max(1e-12);
        at.iter().map(one).collect()
    };
    let raised = |edge: f64| {
        let shape = |t: f64| edge + (1.0 - edge) * (0.5 * PI * t).cos().powi(2);
        let mut w: Vec<f64> = across(frame.axis).into_iter().map(shape).collect();
        if !frame.line {
            for (w, t) in w.iter_mut().zip(across(frame.side)) {
                *w *= shape(t);
            }
        }
        w
    };
    let mut w = match taper {
        Taper::Even => vec![1.0; places.len()],
        Taper::Hann => raised(0.0),
        Taper::Hamming => raised(0.08),
        Taper::Chebyshev(down) => {
            if !(15.0..=80.0).contains(&down) {
                return Err("Chebyshev weights take 15 to 80 dB".into());
            }
            let order =
                even_line(places, frame).map_err(|e| format!("this choice of weights {e}"))?;
            let mut w = vec![0.0; places.len()];
            for (v, i) in chebyshev(places.len(), down).into_iter().zip(order) {
                w[i] = v;
            }
            w
        }
    };
    let sum: f64 = w.iter().sum();
    w.iter_mut().for_each(|v| *v /= sum);
    Ok(w)
}

/// Dolph's weights: the array factor is T(n−1) of x0·cos(ψ/2), sampled at n values of ψ and taken
/// back by a discrete Fourier sum. C. L. Dolph, Proc. IRE 34 (1946) 335.
fn chebyshev(n: usize, down: f64) -> Vec<f64> {
    let m = n as f64 - 1.0;
    let x0 = (10f64.powf(down / 20.0).acosh() / m).cosh();
    let t = |x: f64| {
        if x.abs() <= 1.0 {
            (m * x.acos()).cos()
        } else {
            let sign = if x < 0.0 && n.is_multiple_of(2) {
                -1.0
            } else {
                1.0
            };
            sign * (m * x.abs().acosh()).cosh()
        }
    };
    let one = |i: usize| -> f64 {
        let place = i as f64 - 0.5 * m;
        (0..n)
            .map(|k| {
                let psi = 2.0 * PI * k as f64 / n as f64;
                t(x0 * (0.5 * psi).cos()) * (place * psi).cos()
            })
            .sum()
    };
    (0..n).map(one).collect()
}

/// Capon's spectrum 1/(vᴴR⁻¹v) with R = x·xᴴ + noise·1 for one echo, x scaled to power 1 per
/// microphone and |v|² = number of microphones. J. Capon, Proc. IEEE 57 (1969) 1408; averaging over
/// subarrays, forwards and backwards: Shan, Wax, Kailath, IEEE Trans. ASSP 33 (1985) 806.
pub(crate) struct Capon {
    /// Microphones of a subarray, in order along the line.
    order: Vec<usize>,
    /// L of R = L·Lᴴ, row by row.
    factor: Vec<C64>,
}

impl Capon {
    pub fn new(x: &[C64], noise: f64, smooth: usize, order: &[usize]) -> Result<Self, String> {
        let n = x.len();
        let size = if smooth == 0 { n } else { smooth.min(n) };
        let power = x.iter().map(|v| v.norm_sqr()).sum::<f64>() / n as f64;
        let mut r = vec![C64::new(0.0, 0.0); size * size];
        let shifts = n - size + 1;
        let turns = if smooth == 0 { 1 } else { 2 };
        let share = 1.0 / (power * (shifts * turns) as f64);
        for s in 0..shifts {
            for back in 0..turns {
                let at = |i: usize| match back {
                    0 => x[order[s + i]],
                    _ => x[order[s + size - 1 - i]].conj(),
                };
                for i in 0..size {
                    for j in 0..size {
                        r[i * size + j] += at(i) * at(j).conj() * share;
                    }
                }
            }
        }
        for i in 0..size {
            r[i * size + i] += noise;
        }
        cholesky(&mut r, size).ok_or("the sharp mode needs more noise: take a smaller loading")?;
        Ok(Self {
            order: order[..size].to_vec(),
            factor: r,
        })
    }

    /// Towards the steering vector `a`, of any length: vᴴR⁻¹v = |L⁻¹v|².
    pub fn power(&self, a: &[C64]) -> f64 {
        let size = self.order.len();
        let mut y: Vec<C64> = Vec::with_capacity(size);
        let mut length = 0.0;
        for (i, m) in self.order.iter().enumerate() {
            let row = &self.factor[i * size..=i * size + i];
            let done: C64 = row.iter().zip(&y).map(|(l, y)| l * y).sum();
            y.push((a[*m] - done) / row[i]);
            length += a[*m].norm_sqr();
        }
        length / (size as f64 * y.iter().map(|v| v.norm_sqr()).sum::<f64>())
    }
}

/// Turns a Hermitian matrix into L of L·Lᴴ, below and on the diagonal. None if it has no such.
fn cholesky(r: &mut [C64], size: usize) -> Option<()> {
    for j in 0..size {
        let done: f64 = (0..j).map(|k| r[j * size + k].norm_sqr()).sum();
        let d = r[j * size + j].re - done;
        if d.is_nan() || d <= 0.0 {
            return None;
        }
        let d = d.sqrt();
        r[j * size + j] = C64::new(d, 0.0);
        for i in j + 1..size {
            let done: C64 = (0..j)
                .map(|k| r[i * size + k] * r[j * size + k].conj())
                .sum();
            r[i * size + j] = (r[i * size + j] - done) / d;
        }
    }
    Some(())
}

/// Vectors K whose weighted inner product with the pressures is the output of a weighted sum after
/// the matrix M that fits M·a = a₀ best over all looks (a: with bodies, a₀: without):
/// M = Σa₀aᴴ·(Σaaᴴ + δ)⁻¹, K = W⁻¹Mᴴ·W·a₀, scaled to answer 1 to the look's own a. δ, 30 dB below the
/// mean of the diagonal, keeps the noise of the microphones from being raised much.
///
/// The array interpolation of B. Friedlander, Signal Processing 30 (1993) 1, used against bodies.
pub(crate) fn correct(s: &Steering, weights: &[f64]) -> Result<Vec<C64>, String> {
    let n = weights.len();
    let zero = C64::new(0.0, 0.0);
    let (mut own, mut cross) = (vec![zero; n * n], vec![zero; n * n]);
    for (a, a0) in s.known.chunks(n).zip(s.free.chunks(n)) {
        for i in 0..n {
            for j in 0..n {
                own[i * n + j] += a[i] * a[j].conj();
                cross[i * n + j] += a[i] * a0[j].conj();
            }
        }
    }
    let mean = (0..n).map(|i| own[i * n + i].re).sum::<f64>() / n as f64;
    (0..n).for_each(|i| own[i * n + i] += 1e-3 * mean);
    cholesky(&mut own, n).ok_or("the solved patterns are empty")?;
    // Mᴴ = (Σaaᴴ + δ)⁻¹·Σa·a₀ᴴ, column by column
    for j in 0..n {
        for i in 0..n {
            let done: C64 = (0..i).map(|k| own[i * n + k] * cross[k * n + j]).sum();
            cross[i * n + j] = (cross[i * n + j] - done) / own[i * n + i];
        }
        for i in (0..n).rev() {
            let done: C64 = (i + 1..n)
                .map(|k| own[k * n + i].conj() * cross[k * n + j])
                .sum();
            cross[i * n + j] = (cross[i * n + j] - done) / own[i * n + i];
        }
    }
    let mut out = Vec::with_capacity(s.known.len());
    for (a, a0) in s.known.chunks(n).zip(s.free.chunks(n)) {
        let row = |i: usize| -> C64 {
            let sum: C64 = (0..n).map(|j| cross[i * n + j] * a0[j] * weights[j]).sum();
            sum / weights[i].max(1e-12)
        };
        let k: Vec<C64> = (0..n).map(row).collect();
        let itself: C64 = (0..n).map(|i| k[i].conj() * a[i] * weights[i]).sum();
        // the known vectors have length 1, the pressures are taken without their common factor
        let common: C64 = (0..n).map(|i| a0[i].conj() * a[i] * weights[i]).sum();
        out.extend(k.iter().map(|v| v * (common / itself).conj()));
    }
    Ok(out)
}

/// Orthogonal matching pursuit: take the look that explains most of what is left, fit all looks
/// taken so far, repeat. Powers of the fitted amplitudes, 0 elsewhere. Pati, Rezaiifar,
/// Krishnaprasad, Asilomar 1993.
pub(crate) fn pursue(steering: &[C64], x: &[C64], most: usize) -> Vec<f64> {
    let n = x.len();
    let inner = |a: &[C64], b: &[C64]| -> C64 { a.iter().zip(b).map(|(a, b)| a.conj() * b).sum() };
    let looks: Vec<&[C64]> = steering.chunks(n).collect();
    let whole = inner(x, x).re;
    let mut left = x.to_vec();
    // an orthonormal base of the looks taken, and each look in that base
    let mut base: Vec<Vec<C64>> = Vec::new();
    let mut taken: Vec<(usize, Vec<C64>)> = Vec::new();
    while taken.len() < most.clamp(1, n) && inner(&left, &left).re > 1e-10 * whole {
        let fits = |i: &usize| inner(looks[*i], &left).norm_sqr() / inner(looks[*i], looks[*i]).re;
        let best = (0..looks.len()).max_by(|i, j| fits(i).total_cmp(&fits(j)));
        let Some(best) = best else { break };
        let mut e = looks[best].to_vec();
        let mut parts = Vec::new();
        for b in &base {
            let share = inner(b, &e);
            e.iter_mut().zip(b).for_each(|(e, b)| *e -= share * b);
            parts.push(share);
        }
        let length = inner(&e, &e).re.sqrt();
        if length < 1e-6 * inner(looks[best], looks[best]).re.sqrt() {
            break;
        }
        e.iter_mut().for_each(|v| *v /= length);
        parts.push(C64::new(length, 0.0));
        let share = inner(&e, &left);
        left.iter_mut().zip(&e).for_each(|(l, e)| *l -= share * e);
        base.push(e);
        taken.push((best, parts));
    }
    let mut out = vec![0.0; looks.len()];
    let mut amplitude = vec![C64::new(0.0, 0.0); taken.len()];
    for i in (0..taken.len()).rev() {
        let later: C64 = (i + 1..taken.len())
            .map(|j| taken[j].1[i] * amplitude[j])
            .sum();
        amplitude[i] = (inner(&base[i], x) - later) / taken[i].1[i];
        out[taken[i].0] = amplitude[i].norm_sqr();
    }
    out
}
