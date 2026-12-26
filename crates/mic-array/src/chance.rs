//! Random numbers that repeat, and a little statistics.

use std::f64::consts::PI;

/// xoshiro256++ of Blackman and Vigna, filled by splitmix64: the same seed gives the same numbers
/// on every machine.
#[derive(Clone, Debug)]
pub struct Random([u64; 4]);

impl Random {
    pub fn new(seed: u64) -> Self {
        let mut s = seed;
        let mut next = || {
            s = s.wrapping_add(0x9e37_79b9_7f4a_7c15);
            let z = (s ^ (s >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
            let z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
            z ^ (z >> 31)
        };
        Self([next(), next(), next(), next()])
    }

    fn bits(&mut self) -> u64 {
        let s = &mut self.0;
        let out = s[0].wrapping_add(s[3]).rotate_left(23).wrapping_add(s[0]);
        let t = s[1] << 17;
        s[2] ^= s[0];
        s[3] ^= s[1];
        s[1] ^= s[2];
        s[0] ^= s[3];
        s[2] ^= t;
        s[3] = s[3].rotate_left(45);
        out
    }

    /// Even over 0 to 1, 1 left out.
    pub fn even(&mut self) -> f64 {
        (self.bits() >> 11) as f64 / (1u64 << 53) as f64
    }

    /// Mean 0, standard deviation 1 (Box and Muller; the second number is dropped so that every
    /// draw takes the same two steps).
    pub fn normal(&mut self) -> f64 {
        let (a, b) = (1.0 - self.even(), self.even());
        (-2.0 * a.ln()).sqrt() * (2.0 * PI * b).cos()
    }
}

/// `share` from 0 to 100, linear between the values, as NumPy does. NaN without values.
pub fn percentile(values: &[f64], share: f64) -> f64 {
    let mut v: Vec<f64> = values.iter().copied().filter(|v| !v.is_nan()).collect();
    if v.is_empty() {
        return f64::NAN;
    }
    v.sort_by(f64::total_cmp);
    let at = share.clamp(0.0, 100.0) / 100.0 * (v.len() - 1) as f64;
    let (low, part) = (at.floor() as usize, at.fract());
    let high = (low + 1).min(v.len() - 1);
    v[low] + part * (v[high] - v[low])
}

/// Ranks from 0; equal values share their mean rank.
fn ranks(v: &[f64]) -> Vec<f64> {
    let mut order: Vec<usize> = (0..v.len()).collect();
    order.sort_by(|&i, &j| v[i].total_cmp(&v[j]));
    let mut out = vec![0.0; v.len()];
    let mut i = 0;
    while i < order.len() {
        let same = order[i..]
            .iter()
            .take_while(|j| v[**j] == v[order[i]])
            .count();
        for j in &order[i..i + same] {
            out[*j] = i as f64 + 0.5 * (same as f64 - 1.0);
        }
        i += same;
    }
    out
}

/// Spearman's rank correlation, −1 to 1: how surely one grows with the other. 0 if one of them
/// does not change.
pub fn rank_correlation(a: &[f64], b: &[f64]) -> f64 {
    let (a, b) = (ranks(a), ranks(b));
    let middle = (a.len() as f64 - 1.0) / 2.0;
    let sum = |x: &[f64], y: &[f64]| -> f64 {
        x.iter()
            .zip(y)
            .map(|(x, y)| (x - middle) * (y - middle))
            .sum()
    };
    let scale = (sum(&a, &a) * sum(&b, &b)).sqrt();
    if scale > 0.0 {
        sum(&a, &b) / scale
    } else {
        0.0
    }
}

/// Wilson's 95 % interval for a share seen `good` times out of `all`.
pub(crate) fn sure_share(good: usize, all: usize) -> (f64, f64) {
    if all == 0 {
        return (0.0, 1.0);
    }
    let (n, z) = (all as f64, 1.959_964);
    let p = good as f64 / n;
    let middle = p + z * z / (2.0 * n);
    let half = z * (p * (1.0 - p) / n + z * z / (4.0 * n * n)).sqrt();
    let whole = 1.0 + z * z / n;
    (
        ((middle - half) / whole).max(0.0),
        ((middle + half) / whole).min(1.0),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn random_numbers_have_the_right_spread_and_repeat() {
        let mut r = Random::new(7);
        let v: Vec<f64> = (0..20_000).map(|_| r.normal()).collect();
        let mean = v.iter().sum::<f64>() / v.len() as f64;
        let square = v.iter().map(|x| x * x).sum::<f64>() / v.len() as f64;
        assert!(
            mean.abs() < 0.03 && (square - 1.0).abs() < 0.04,
            "{mean} {square}"
        );
        // 95 % lie within 1.96
        let inside = v.iter().filter(|x| x.abs() < 1.96).count() as f64 / v.len() as f64;
        assert!((inside - 0.95).abs() < 0.006, "{inside}");
        let mut again = Random::new(7);
        assert!(v.iter().all(|x| *x == again.normal()));
    }

    #[test]
    fn known_statistics() {
        assert_eq!(percentile(&[4.0, 1.0, 3.0, 2.0], 50.0), 2.5);
        assert_eq!(percentile(&[1.0, 2.0, 3.0, 4.0, 5.0], 5.0), 1.2);
        // d² = 1 + 1 + 0 + 0: 1 − 6·2/(4·15)
        let r = rank_correlation(&[1.0, 2.0, 3.0, 4.0], &[20.0, 10.0, 30.0, 900.0]);
        assert!((r - 0.8).abs() < 1e-12);
        // Wilson for 90 of 100, by hand
        let (low, high) = sure_share(90, 100);
        assert!(
            (low - 0.8256).abs() < 1e-3 && (high - 0.9448).abs() < 1e-3,
            "{low} {high}"
        );
    }
}
