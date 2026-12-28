//! The wave of one round element, small or many wavelengths wide.
//!
//! Three formulas, each at the same cost at any frequency:
//! - far away: spherical wave × directivity;
//! - closer, many waves across: the plane wave in front of the face and the waves from the
//!   nearest and the farthest point of its rim, joined at the edge of the shadow (a uniform
//!   asymptotic form of Rayleigh's integral);
//! - closer, near the axis: the integral round the rim, which has few waves there.
//!
//! Points come in blocks and the loops are plain, so that compilers use wide registers.

use std::f64::consts::{LN_2, PI, TAU};

use crate::field::{HANKEL, SERIES};
use crate::C64;

/// Points worked out at once.
pub const BLOCK: usize = 64;

/// Elements up to this size (circumference in wavelengths) have no near field worth the name.
pub(crate) const SMALL: f64 = 4.0;

/// k·a²/2r above which the far formula is not enough.
const NEAR: f64 = 0.1;

/// Waves, in radians, from the axis to where the rim's two points stand apart.
const APART: f64 = 6.0;

/// Steps of the rim integral from the nearest point to the farthest.
const STEPS: usize = 12;

/// Fresnel's integral at the edge of a shadow, e^(jx²)·erfc(√j·x), in powers of
/// (2 − x)/(2 + x). Error below 6e-7 for all x ≥ 0.
const EDGE: [[f64; 2]; 15] = [
    [2.140479039596e-01, -1.712461167778e-01],
    [4.516122288659e-01, -2.332279147988e-01],
    [4.225039793216e-01, 4.519245527913e-02],
    [1.878004745881e-01, 2.980785957913e-01],
    [-1.581794878195e-01, 2.567114698692e-01],
    [-2.541512881018e-01, -6.364781601891e-02],
    [1.000912073329e-02, -2.323395212218e-01],
    [1.955680690862e-01, -1.496844173598e-02],
    [2.454232125863e-02, 1.730158826875e-01],
    [-1.234205815977e-01, 2.225464182465e-02],
    [-1.894894282964e-02, -1.077535194236e-01],
    [5.370047506931e-02, -1.057911364282e-02],
    [7.235491809739e-03, 4.544161058247e-02],
    [-1.110976377847e-02, 2.090082109261e-03],
    [-1.210385715342e-03, -9.022419634933e-03],
];

/// Adding and removing this rounds to a whole number, whose last bits then stand in the sum.
const ROUND: f64 = 6_755_399_441_055_744.0;

/// e^(−j2πt).
#[inline(always)]
pub(crate) fn turned(t: f64) -> [f64; 2] {
    let h = (t - ((t + ROUND) - ROUND)) * PI;
    // of half the angle, within ±π/2
    let q = h * h;
    let mut s = -1.0 / 1_307_674_368_000.0;
    for c in [
        1.0 / 6_227_020_800.0,
        -1.0 / 39_916_800.0,
        1.0 / 362_880.0,
        -1.0 / 5040.0,
        1.0 / 120.0,
        -1.0 / 6.0,
        1.0,
    ] {
        s = s * q + c;
    }
    let s = s * h;
    let mut c = 1.0 / 20_922_789_888_000.0;
    for d in [
        -1.0 / 87_178_291_200.0,
        1.0 / 479_001_600.0,
        -1.0 / 3_628_800.0,
        1.0 / 40_320.0,
        -1.0 / 720.0,
        1.0 / 24.0,
        -0.5,
        1.0,
    ] {
        c = c * q + d;
    }
    [1.0 - 2.0 * s * s, -2.0 * s * c]
}

/// Nepers after which a wave counts as gone: 520 dB.
const GONE: f64 = 60.0;

/// e^(−x) for x ≥ 0; nothing past `GONE`, as processors are slow with the tiniest numbers.
#[inline(always)]
fn fade(x: f64) -> f64 {
    let gone = x > GONE;
    let x = if gone { GONE } else { x };
    let n = x * (1.0 / LN_2) + ROUND;
    let f = (n - ROUND) * LN_2 - x;
    let mut e = 1.0 / 40_320.0;
    for c in [
        1.0 / 5040.0,
        1.0 / 720.0,
        1.0 / 120.0,
        1.0 / 24.0,
        1.0 / 6.0,
        0.5,
        1.0,
        1.0,
    ] {
        e = e * f + c;
    }
    // the exponent's bits, without a conversion that has no wide form
    let e = e * f64::from_bits(1023u64.wrapping_sub(n.to_bits()) << 52);
    if gone {
        0.0
    } else {
        e
    }
}

/// 2J₁(x)/x from x², in one form for all x that compilers can widen.
#[inline(always)]
fn directivity(xx: f64) -> f64 {
    let y = 0.25 * xx;
    // both are worked out; far off its range each is nonsense, not an error
    let z = if y < 16.0 { y } else { 16.0 };
    let mut near = SERIES[22];
    let mut i = 22;
    while i > 0 {
        i -= 1;
        near = near * z + SERIES[i];
    }
    let x = if xx > 64.0 { xx } else { 64.0 }.sqrt();
    let v = 1.0 / x;
    let w = -v * v;
    let p = ((HANKEL[6] * w + HANKEL[4]) * w + HANKEL[2]) * w + HANKEL[0];
    let q = ((HANKEL[7] * w + HANKEL[5]) * w + HANKEL[3]) * w + HANKEL[1];
    // e^(−j(x − 3π/4))
    let [c, s] = turned(x * (1.0 / TAU) - 0.375);
    let far = 2.0 * v * (2.0 / PI * v).sqrt() * (p * c + q * v * s);
    if y < 16.0 {
        near
    } else {
        far
    }
}

/// One round element in its medium.
#[derive(Clone, Copy, Debug)]
pub struct Disc {
    k: f64,
    /// Absorption, Np/m.
    alpha: f64,
    a: f64,
}

/// What one lane of a block gives: the value, and the waves between the rim's two points.
type Lane = ([f64; 2], f64);

impl Disc {
    pub fn new(k: f64, alpha: f64, radius: f64) -> Self {
        Self {
            k,
            alpha,
            a: radius,
        }
    }

    fn small(&self) -> bool {
        self.k * self.a <= SMALL
    }

    /// Closer than this the far formula is not enough; 0 for small elements.
    pub fn near_field(&self) -> f64 {
        if self.small() {
            0.0
        } else {
            0.5 * self.k * self.a * self.a / NEAR
        }
    }

    /// Pressure per unit source strength at one point; `None` where the far formula holds.
    ///
    /// `side2`: squared distance from the axis; `z`: height above the face.
    pub(crate) fn near(&self, side2: f64, z: f64) -> Option<C64> {
        if side2 + z * z >= self.near_field().powi(2) {
            return None;
        }
        let ([re, im], apart) = self.wide(side2, z);
        if apart >= APART {
            return Some(C64::new(re, im));
        }
        let steps = ring().iter().enumerate();
        let plane = self.plane(z);
        let [re, im] = steps.fold([0.0; 2], |sum, (n, c)| {
            let v = self.rim(side2, z, plane, *c);
            let share = share(n);
            [sum[0] + share * v[0], sum[1] + share * v[1]]
        });
        let [re, im] = self.per_area(re, im);
        Some(C64::new(re, im))
    }

    #[inline(always)]
    fn far(&self, side2: f64, z: f64) -> [f64; 2] {
        let rr = side2 + z * z;
        let rr = if rr > 1e-18 { rr } else { 1e-18 };
        let r = rr.sqrt();
        let inv = 1.0 / r;
        let ka = self.k * self.a;
        let g = directivity(ka * ka * side2 * inv * inv) * inv * fade(self.alpha * r);
        let [c, s] = turned(r * self.k * (1.0 / TAU));
        [g * c, g * s]
    }

    /// Plane wave, nearest and farthest point of the rim.
    #[inline(always)]
    fn wide(&self, side2: f64, z: f64) -> Lane {
        let Self { k, alpha, a } = *self;
        let turns = k * (1.0 / TAU);
        let rho = side2.sqrt();
        let zz = z * z;
        let r1 = (zz + (rho - a) * (rho - a)).sqrt();
        let r2 = (zz + (rho + a) * (rho + a)).sqrt();
        let sum = r1 + r2;
        // half the difference of the phases from the two points
        let b = 2.0 * k * a * rho / sum;
        let floor = if b > 1e-3 { b } else { 1e-3 };
        let s = 1.0 / (TAU * floor).sqrt();
        let (w1, w2) = ((2.0 * r1 / sum).sqrt(), (2.0 * r2 / sum).sqrt());
        // which side of the shadow's edge, and how far from it
        let (light, side) = if rho <= a { (1.0, 0.5) } else { (0.0, -0.5) };
        let off = (rho - a).abs();
        let off = if off > 1e-9 * a { off } else { 1e-9 * a };
        let depth = if r1 + z > off { r1 + z } else { off };
        let x = off * (k / depth).sqrt();
        let u = (2.0 - x) / (2.0 + x);
        let (mut fr, mut fi) = (0.0, 0.0);
        for c in EDGE.iter().rev() {
            fr = fr * u + c[0];
            fi = fi * u + c[1];
        }
        let edge = 0.5 * w1 * s + side * ((rho + a) * w1 * s - (depth / (PI * k)).sqrt()) / off;
        // over √2: the eighth of a turn at a stationary point
        const EIGHTH: f64 = std::f64::consts::FRAC_1_SQRT_2;
        let (n1, n2) = (side * fr + EIGHTH * edge, side * fi - EIGHTH * edge);
        let far = EIGHTH * w2 * s * a / (a + rho);
        let [c0, s0] = turned(z * turns);
        let [c1, s1] = turned(r1 * turns);
        let [c2, s2] = turned(r2 * turns);
        let (g0, g1, g2) = (
            light * fade(alpha * z),
            fade(alpha * r1),
            far * fade(alpha * r2),
        );
        let re = g0 * c0 - g1 * (c1 * n1 - s1 * n2) - g2 * (c2 - s2);
        let im = g0 * s0 - g1 * (c1 * n2 + s1 * n1) - g2 * (c2 + s2);
        (self.per_area(re, im), b)
    }

    /// 2/(γa²) times a value, γ = α + jk.
    #[inline(always)]
    fn per_area(&self, re: f64, im: f64) -> [f64; 2] {
        let Self { k, alpha, a } = *self;
        let g = 2.0 / (a * a * (alpha * alpha + k * k));
        [g * (re * alpha + im * k), g * (im * alpha - re * k)]
    }

    /// The plane wave in front of the face.
    #[inline(always)]
    fn plane(&self, z: f64) -> [f64; 2] {
        let [c, s] = turned(z * self.k * (1.0 / TAU));
        let g = fade(self.alpha * z);
        [g * c, g * s]
    }

    /// One step of the integral round the rim; `c`: cosine of its angle.
    #[inline(always)]
    fn rim(&self, side2: f64, z: f64, plane: [f64; 2], c: f64) -> [f64; 2] {
        let Self { k, alpha, a } = *self;
        let turns = k * (1.0 / TAU);
        let rho = side2.sqrt();
        let d2 = a * a + side2 - 2.0 * a * rho * c;
        let d2 = if d2 > 1e-18 * a * a {
            d2
        } else {
            1e-18 * a * a
        };
        let r = (z * z + d2).sqrt();
        let turn = a * (a - rho * c) / d2;
        let [c1, s1] = turned(r * turns);
        let g1 = fade(alpha * r);
        [turn * (plane[0] - g1 * c1), turn * (plane[1] - g1 * s1)]
    }

    /// Pressure per unit source strength, real and imaginary parts.
    ///
    /// `side2`: squared distances from the axis; `z`: heights above the face.
    pub fn waves(
        &self,
        side2: &[f64; BLOCK],
        z: &[f64; BLOCK],
        re: &mut [f32; BLOCK],
        im: &mut [f32; BLOCK],
    ) {
        #[cfg(target_arch = "x86_64")]
        {
            #[target_feature(enable = "avx2,fma")]
            fn wide(
                d: &Disc,
                side2: &[f64; BLOCK],
                z: &[f64; BLOCK],
                re: &mut [f32; BLOCK],
                im: &mut [f32; BLOCK],
            ) {
                d.waves_plain(side2, z, re, im);
            }
            if is_x86_feature_detected!("avx2") && is_x86_feature_detected!("fma") {
                // SAFETY: the processor has AVX2 and FMA.
                return unsafe { wide(self, side2, z, re, im) };
            }
        }
        self.waves_plain(side2, z, re, im);
    }

    /// The integral round the rim at some points.
    #[inline(always)]
    fn rims(&self, side2: &[f64; PACK], z: &[f64; PACK]) -> [[f64; PACK]; 2] {
        let (mut pr, mut pi) = ([0.0; PACK], [0.0; PACK]);
        for i in 0..PACK {
            [pr[i], pi[i]] = self.plane(z[i]);
        }
        let (mut a, mut b) = ([0.0; PACK], [0.0; PACK]);
        for (n, cos) in ring().iter().enumerate() {
            let share = share(n);
            for i in 0..PACK {
                let v = self.rim(side2[i], z[i], [pr[i], pi[i]], *cos);
                a[i] += share * v[0];
                b[i] += share * v[1];
            }
        }
        for i in 0..PACK {
            [a[i], b[i]] = self.per_area(a[i], b[i]);
        }
        [a, b]
    }

    #[inline(always)]
    fn waves_plain(
        &self,
        side2: &[f64; BLOCK],
        z: &[f64; BLOCK],
        re: &mut [f32; BLOCK],
        im: &mut [f32; BLOCK],
    ) {
        let limit = self.near_field() * self.near_field();
        let mut rr = [0.0; BLOCK];
        for i in 0..BLOCK {
            rr[i] = side2[i] + z[i] * z[i];
        }
        let near = rr.iter().filter(|rr| **rr < limit).count();
        let (mut a, mut b) = ([0.0; BLOCK], [0.0; BLOCK]);
        if near < BLOCK {
            for i in 0..BLOCK {
                [a[i], b[i]] = self.far(side2[i], z[i]);
            }
        }
        if near > 0 {
            // one loop, one task: that is what compilers can widen
            let (mut c, mut d, mut apart) = ([0.0; BLOCK], [0.0; BLOCK], [0.0; BLOCK]);
            for i in 0..BLOCK {
                ([c[i], d[i]], apart[i]) = self.wide(side2[i], z[i]);
            }
            for i in 0..BLOCK {
                a[i] = if rr[i] < limit { c[i] } else { a[i] };
                b[i] = if rr[i] < limit { d[i] } else { b[i] };
                apart[i] = if rr[i] < limit { apart[i] } else { APART };
            }
            // few points lie near an axis: only those go round the rim
            let (mut few, mut n) = ([0; BLOCK], 0);
            for (i, w) in apart.iter().enumerate() {
                few[n] = i;
                n += usize::from(*w < APART);
            }
            for few in few[..n].chunks(PACK) {
                let at = |i: usize| few[i.min(few.len() - 1)];
                let (mut near, mut high) = ([0.0; PACK], [0.0; PACK]);
                for i in 0..PACK {
                    (near[i], high[i]) = (side2[at(i)], z[at(i)]);
                }
                let [re, im] = self.rims(&near, &high);
                for (i, to) in few.iter().enumerate() {
                    (a[*to], b[*to]) = (re[i], im[i]);
                }
            }
        }
        for i in 0..BLOCK {
            // baffled: nothing behind
            re[i] = if z[i] < 0.0 { 0.0 } else { a[i] as f32 };
            im[i] = if z[i] < 0.0 { 0.0 } else { b[i] as f32 };
        }
    }
}

/// Points that go round the rim together.
const PACK: usize = 8;

/// Weight of a step round the rim.
fn share(step: usize) -> f64 {
    let ends = step == 0 || step == STEPS;
    (if ends { 0.5 } else { 1.0 }) / STEPS as f64
}

/// Cosines of the steps round the rim.
fn ring() -> &'static [f64; STEPS + 1] {
    static RING: std::sync::OnceLock<[f64; STEPS + 1]> = std::sync::OnceLock::new();
    RING.get_or_init(|| std::array::from_fn(|i| (PI * i as f64 / STEPS as f64).cos()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::field::piston_exact;
    use crate::piston;

    fn one(d: &Disc, rho: f64, z: f64) -> C64 {
        let (mut re, mut im) = ([0.0; BLOCK], [0.0; BLOCK]);
        // its neighbours in the block must not matter
        let mut side2 = [0.0; BLOCK];
        let mut high = [40.0 * d.a; BLOCK];
        for (i, s) in side2.iter_mut().enumerate() {
            *s = (0.3 * i as f64 * d.a).powi(2);
        }
        (side2[17], high[17]) = (rho * rho, z);
        d.waves(&side2, &high, &mut re, &mut im);
        C64::new(re[17] as f64, im[17] as f64)
    }

    #[test]
    fn small_functions() {
        for i in 0..4000 {
            let t = (i as f64 - 1500.0) * 1.377;
            let [c, s] = turned(t);
            let (es, ec) = (-TAU * (t - t.round())).sin_cos();
            assert!((c - ec).abs() < 1e-9 && (s - es).abs() < 1e-9, "{t}");
            let x = i as f64 * 0.0149;
            let f = fade(x);
            assert!((f / (-x).exp() - 1.0).abs() < 1e-9, "{x}: {f}");
            let x = i as f64 * 0.031;
            let d = directivity(x * x) - piston(x);
            assert!(d.abs() < 2e-7, "{x}: {d}");
        }
        assert!(fade(61.0) == 0.0 && fade(1e9) == 0.0);
    }

    /// From 1 to 5000 wavelengths wide, from the face to far beyond the near field.
    #[test]
    fn agrees_with_rayleighs_integral() {
        let a = 1e-3;
        let mut worst = (0.0f64, String::new());
        for ka in [5.0, 12.0, 65.0, 400.0, 1660.0, 15_000.0] {
            let k = ka / a;
            for alpha in [0.0, 0.02 * k, 0.5 / a] {
                let d = Disc::new(k, alpha, a);
                for z in [0.03, 0.2, 1.0, 5.0, 0.1 * ka, ka, 4.0 * ka, 40.0 * ka] {
                    for rho in [0.0, 0.01, 0.3, 0.8, 0.99, 1.0, 1.01, 1.4, 4.0, 30.0] {
                        let (z, rho) = (z * a, rho * a);
                        let exact = piston_exact(k, alpha, a, [rho, 0.0, z]);
                        let got = one(&d, rho, z);
                        // against the wave right in front of the face, or a spherical one
                        let r = z.hypot(rho);
                        let level = (2.0 / (ka * a)).min(1.0 / r) * (-alpha * (z.max(r - a))).exp();
                        if level < 1e-20 {
                            continue;
                        }
                        let e = (got - exact).norm() / level;
                        if e > worst.0 {
                            worst = (e, format!("ka {ka}, alpha {alpha}, z {z}, rho {rho}"));
                        }
                    }
                }
            }
        }
        assert!(worst.0 < 0.06, "{worst:?}");
    }

    /// In front of the face and round it, against the plane wave there: under 1 %, and up to
    /// 3.4 % right over the rim of elements a few wavelengths wide.
    #[test]
    fn close_to_the_face() {
        let a = 1e-3;
        for (ka, most) in [
            (12.0, 0.035),
            (30.0, 0.013),
            (65.0, 0.007),
            (400.0, 0.007),
            (1660.0, 0.007),
            (15_000.0, 0.007),
        ] {
            let mut worst = (0.0f64, String::new());
            let d = Disc::new(ka / a, 0.0, a);
            for i in 0..1500 {
                // spread over 5 radii to the side, and from the face to the end of the near field
                let (p, q) = (
                    (i as f64 * 0.618_034).fract(),
                    (i as f64 * 0.414_214).fract(),
                );
                let (rho, z) = (5.0 * a * p * p, 0.03 * a * (ka / 0.1f64).powf(q));
                let exact = piston_exact(ka / a, 0.0, a, [rho, 0.0, z]);
                let e = (one(&d, rho, z) - exact).norm() * ka * a / 2.0;
                if e > worst.0 {
                    worst = (e, format!("ka {ka}, z {z}, rho {rho}"));
                }
            }
            assert!(worst.0 < most, "{worst:?}");
        }
    }

    /// The three formulas meet without a step.
    #[test]
    fn no_seams() {
        let d = Disc::new(65e3, 5.0, 1e-3);
        for z in [0.4e-3, 5e-3, 0.05, 0.2, 0.32, 0.4] {
            let mut last = one(&d, 0.0, z);
            // smaller steps than any wave across
            for i in 1..6000 {
                let rho = i as f64 * 1e-6;
                let now = one(&d, rho, z);
                let step = (now - last).norm() * 65.0 * 1e-3 / 2.0;
                assert!(step < 0.09, "z {z}, rho {rho}: {step}");
                last = now;
            }
        }
    }

    #[test]
    fn nothing_behind_and_nothing_undefined() {
        let d = Disc::new(1e6, 1e4, 1e-3);
        assert_eq!(one(&d, 1e-3, -1e-3), C64::new(0.0, 0.0));
        for (rho, z) in [
            (0.0, 0.0),
            (1e-3, 0.0),
            (1e-3, 1e-9),
            (0.0, 1e3),
            (1e3, 0.0),
        ] {
            let v = one(&d, rho, z);
            assert!(v.re.is_finite() && v.im.is_finite(), "{rho} {z}: {v}");
        }
    }

    /// cargo test --release -p sonic-core -- --ignored --nocapture speed_of_a_disc
    #[test]
    #[ignore = "a measurement"]
    fn speed_of_a_disc() {
        for (name, z) in [("far", 1.0), ("near", 5e-3), ("rim", 0.2)] {
            let d = Disc::new(65e3, 5.0, 1e-3);
            let side2 = std::array::from_fn(|i| (1e-3 + i as f64 * 5e-5f64).powi(2));
            let high = [z; BLOCK];
            let (mut re, mut im) = ([0.0; BLOCK], [0.0; BLOCK]);
            let start = std::time::Instant::now();
            for _ in 0..20_000 {
                d.waves(std::hint::black_box(&side2), &high, &mut re, &mut im);
                std::hint::black_box((&re, &im));
            }
            let ns = start.elapsed().as_secs_f64() * 1e9 / (20_000 * BLOCK) as f64;
            println!("{name}: {ns:.1} ns a point");
        }
    }
}
