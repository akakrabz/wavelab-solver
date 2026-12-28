//! Weights, Capon's method and the correction for bodies.

use crate::beam::Steering;
use crate::{Frame, C64};
use parts::{dot, V3};
use std::f64::consts::PI;

/// Weights over the array. Softer ends lower the array's own side lobes and widen the beam.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Taper {
    #[default]
    Even,
    Hann,
    Hamming,
    /// All side lobes this many dB down, 15 to 80. Needs an evenly spaced line.
    Chebyshev(f64),
}

/// Numbers of the microphones in their order along the line, if the steps are even within 5 %.
fn even_line(places: &[V3], frame: &Frame) -> Result<Vec<usize>, String> {
    let along = |i: usize| dot(places[i], frame.axis);
    let mut order: Vec<usize> = (0..places.len()).collect();
    order.sort_by(|&i, &j| along(i).total_cmp(&along(j)));
    let at = |i: usize| along(order[i]);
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
/// microphone and |v|² = number of microphones. J. Capon, Proc. IEEE 57 (1969) 1408.
pub(crate) struct Capon {
    /// L of R = L·Lᴴ, row by row.
    factor: Vec<C64>,
}

impl Capon {
    pub fn new(x: &[C64], noise: f64) -> Result<Self, String> {
        let n = x.len();
        let power = norm_sqr(x) / n as f64;
        let mut r: Vec<C64> = x
            .iter()
            .flat_map(|a| x.iter().map(move |b| a * b.conj() / power))
            .collect();
        for i in 0..n {
            r[i * n + i] += noise;
        }
        cholesky(&mut r, n).ok_or("the sharp mode needs more noise: take a smaller loading")?;
        Ok(Self { factor: r })
    }

    /// Towards the steering vector `a`, of any length: vᴴR⁻¹v = |L⁻¹v|².
    pub fn power(&self, a: &[C64]) -> f64 {
        let n = a.len();
        let mut y: Vec<C64> = Vec::with_capacity(n);
        for (i, v) in a.iter().enumerate() {
            let row = &self.factor[i * n..=i * n + i];
            let done: C64 = row.iter().zip(&y).map(|(l, y)| l * y).sum();
            y.push((v - done) / row[i]);
        }
        norm_sqr(a) / (n as f64 * norm_sqr(&y))
    }
}

/// |v|²
fn norm_sqr(v: &[C64]) -> f64 {
    v.iter().map(|c| c.norm_sqr()).sum()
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
