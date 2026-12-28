//! What both tests measure with.

use parts::V3;
use sound_solver::{Source, Stop, Surface, System, C64};
use std::f64::consts::PI;

pub fn one(s: &System, source: Source) -> Surface {
    s.solve(&[source], &Stop::default()).unwrap().remove(0)
}

pub fn far(s: &System, on: &Surface, to: &[V3]) -> Vec<C64> {
    s.far_many(&[on], to).remove(0)
}

/// Evenly over the sphere (Fibonacci).
pub fn directions(n: usize) -> Vec<V3> {
    (0..n)
        .map(|i| {
            let z = 1.0 - (2.0 * i as f64 + 1.0) / n as f64;
            let a = i as f64 * 2.399963229728653;
            let r = (1.0 - z * z).sqrt();
            [r * a.cos(), r * a.sin(), z]
        })
        .collect()
}

pub fn rms(got: &[C64], want: &[C64]) -> f64 {
    let off: f64 = got.iter().zip(want).map(|(a, b)| (a - b).norm_sqr()).sum();
    (off / want.iter().map(|b| b.norm_sqr()).sum::<f64>()).sqrt()
}

/// Power through a large sphere: ∫ |F|²/(2ρc) over all directions.
pub fn power_far(s: &System, on: &Surface) -> f64 {
    let sent = far(s, on, &directions(2000));
    let mean = sent.iter().map(|f| f.norm_sqr()).sum::<f64>() / 2000.0;
    mean * 4.0 * PI / (2.0 * s.air.rho * s.air.c)
}
