//! Points and weights for integrals over lines and triangles, and a sine that vectorises.

use std::f64::consts::PI;

/// Gauss–Legendre on 0 to 1: Newton's method on P_n.
pub fn gauss(n: usize) -> Vec<(f64, f64)> {
    let mut out: Vec<(f64, f64)> = (0..n)
        .map(|i| {
            let mut x = (PI * (i as f64 + 0.75) / (n as f64 + 0.5)).cos();
            let mut slope = 1.0;
            for _ in 0..100 {
                let (mut a, mut b) = (1.0, x);
                for m in 2..=n {
                    let m = m as f64;
                    (a, b) = (b, ((2.0 * m - 1.0) * x * b - (m - 1.0) * a) / m);
                }
                slope = n as f64 * (x * b - a) / (x * x - 1.0);
                let step = b / slope;
                x -= step;
                if step.abs() < 1e-15 {
                    break;
                }
            }
            (0.5 * (1.0 - x), 1.0 / ((1.0 - x * x) * slope * slope))
        })
        .collect();
    out.sort_by(|a, b| a.0.total_cmp(&b.0));
    out
}

/// A point of a triangle by its barycentric coordinates, and its share of the area.
pub type Point = ([f64; 3], f64);

/// Symmetric rules (Dunavant, Int. J. Numer. Meth. Eng. 21, 1985), exact for polynomials of degree 2.
pub const THREE: [Point; 3] = {
    let (a, b, w) = (1.0 / 6.0, 2.0 / 3.0, 1.0 / 3.0);
    [([b, a, a], w), ([a, b, a], w), ([a, a, b], w)]
};

/// Degree 4.
pub const SIX: [Point; 6] = {
    let (a, u) = (0.445948490915965, 0.223381589678011);
    let (b, v) = (0.091576213509771, 0.109951743655322);
    let (c, d) = (1.0 - 2.0 * a, 1.0 - 2.0 * b);
    [
        ([c, a, a], u),
        ([a, c, a], u),
        ([a, a, c], u),
        ([d, b, b], v),
        ([b, d, b], v),
        ([b, b, d], v),
    ]
};

/// Degree 6.
pub const TWELVE: [Point; 12] = {
    let (a, u) = (0.249286745170910, 0.116786275726379);
    let (b, v) = (0.063089014491502, 0.050844906370207);
    let (e, f, w) = (0.310352451033785, 0.053145049844816, 0.082851075618374);
    let (c, d, g) = (1.0 - 2.0 * a, 1.0 - 2.0 * b, 1.0 - e - f);
    [
        ([c, a, a], u),
        ([a, c, a], u),
        ([a, a, c], u),
        ([d, b, b], v),
        ([b, d, b], v),
        ([b, b, d], v),
        ([e, f, g], w),
        ([f, g, e], w),
        ([g, e, f], w),
        ([f, e, g], w),
        ([e, g, f], w),
        ([g, f, e], w),
    ]
};

/// sin and cos for |x| up to about 10⁵, good to 1e-15. Plain arithmetic, so that loops vectorise.
/// Reduced by multiples of π/2 (Cody and Waite), polynomials from fdlibm.
#[inline(always)]
#[allow(clippy::excessive_precision)]
pub fn sin_cos(x: f64) -> (f64, f64) {
    const MAGIC: f64 = 6755399441055744.0; // 1.5·2⁵²: rounds to a whole number in the low bits
    let shifted = x * std::f64::consts::FRAC_2_PI + MAGIC;
    let turns = shifted.to_bits();
    let n = shifted - MAGIC;
    let r = x - n * 1.57079632673412561417;
    let r = r - n * 6.07710050650619224932e-11;
    let z = r * r;
    let s = r + r
        * z
        * (-1.66666666666666324348e-1
            + z * (8.33333333332248946124e-3
                + z * (-1.98412698298579493134e-4
                    + z * (2.75573137070700676789e-6
                        + z * (-2.50507602534068634195e-8 + z * 1.58969099521155010221e-10)))));
    let c = 1.0 - 0.5 * z
        + z * z
            * (4.16666666666666019037e-2
                + z * (-1.38888888888741095749e-3
                    + z * (2.48015872894767294178e-5
                        + z * (-2.75573143513906633035e-7
                            + z * (2.08757232129817482790e-9 - z * 1.13596475577881948265e-11)))));
    let swap = (turns & 1).wrapping_neg();
    let (sb, cb) = (s.to_bits(), c.to_bits());
    let sin = (sb & !swap) | (cb & swap);
    let cos = (cb & !swap) | (sb & swap);
    let minus_sin = (turns & 2) << 62;
    let minus_cos = (turns.wrapping_add(1) & 2) << 62;
    (
        f64::from_bits(sin ^ minus_sin),
        f64::from_bits(cos ^ minus_cos),
    )
}

/// The same in single precision, good to 1e-7 for |x| up to about 5,000.
#[inline(always)]
#[allow(clippy::excessive_precision)]
pub fn sin_cos_f32(x: f32) -> (f32, f32) {
    const MAGIC: f32 = 12582912.0; // 1.5·2²³
    let shifted = x * std::f32::consts::FRAC_2_PI + MAGIC;
    let turns = shifted.to_bits();
    let n = shifted - MAGIC;
    // π/2 in three pieces, the first two short enough that n times them is exact (Cephes)
    let r = x - n * 1.5703125;
    let r = r - n * 4.837512969970703e-4;
    let r = r - n * 7.549789948768648e-8;
    let z = r * r;
    let s = r + r * z * (-1.6666654611e-1 + z * (8.3321608736e-3 - z * 1.9515295891e-4));
    let c = 1.0 - 0.5 * z
        + z * z * (4.166664568298827e-2 + z * (-1.388731625493765e-3 + z * 2.443315711809948e-5));
    let swap = (turns & 1).wrapping_neg();
    let (sb, cb) = (s.to_bits(), c.to_bits());
    let sin = (sb & !swap) | (cb & swap);
    let cos = (cb & !swap) | (sb & swap);
    let minus_sin = (turns & 2) << 30;
    let minus_cos = (turns.wrapping_add(1) & 2) << 30;
    (
        f32::from_bits(sin ^ minus_sin),
        f32::from_bits(cos ^ minus_cos),
    )
}

/// Whether the processor has AVX2 and FMA. Code for them is compiled beside the plain one.
pub fn has_wide() -> bool {
    #[cfg(target_arch = "x86_64")]
    return is_x86_feature_detected!("avx2") && is_x86_feature_detected!("fma");
    #[cfg(not(target_arch = "x86_64"))]
    false
}

/// sin(x)/x.
pub fn sinc(x: f64) -> f64 {
    if x.abs() < 1e-3 {
        1.0 - x * x / 6.0
    } else {
        x.sin() / x
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rules_are_exact_to_their_degree() {
        // over a triangle of area 1, the mean of a^i b^j c^k is 2 i! j! k!/(i + j + k + 2)!
        let fact = |n: i32| (1..=n).product::<i32>() as f64;
        let check = |rule: &[Point], degree: i32| {
            for i in 0..=degree {
                for j in 0..=degree - i {
                    let k = degree - i - j;
                    let want = 2.0 * fact(i) * fact(j) * fact(k) / fact(degree + 2);
                    let got: f64 = rule
                        .iter()
                        .map(|(b, w)| w * b[0].powi(i) * b[1].powi(j) * b[2].powi(k))
                        .sum();
                    assert!((got - want).abs() < 1e-13, "{degree} {i} {j}: {got} {want}");
                }
            }
        };
        check(&THREE, 2);
        check(&SIX, 4);
        check(&TWELVE, 6);
        let got: f64 = gauss(5).iter().map(|(x, w)| w * x.powi(9)).sum();
        assert!((got - 0.1).abs() < 1e-14);
    }

    #[test]
    fn sines_agree_with_the_library() {
        for i in -20_000..20_000 {
            let x = f64::from(i) * 0.0317;
            let (s, c) = sin_cos(x);
            assert!((s - x.sin()).abs() + (c - x.cos()).abs() < 1e-14, "{x}");
            let y = x as f32;
            let (s, c) = sin_cos_f32(y);
            let y = f64::from(y);
            assert!((f64::from(s) - y.sin()).abs() < 2e-7, "{y}");
            assert!((f64::from(c) - y.cos()).abs() < 2e-7, "{y}");
        }
    }
}
