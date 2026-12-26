//! ∫∫ over two triangles that are close to each other or touch, in double precision.

use crate::panel::Panel;
use crate::rules::{gauss, sin_cos, Point, SIX, THREE, TWELVE};
use crate::C64;
use parts::{dot, norm, sub, V3};
use std::f64::consts::PI;

const ZERO: C64 = C64::new(0.0, 0.0);
/// Points handled at a time.
const L: usize = 8;

/// `[i][j]` = ∫_S φᵢ(x) ∫_T kernel(x, y) φⱼ(y): kernel G for `single`, ∂G/∂n_y for `double`,
/// ∂G/∂n_x for `turned`.
#[derive(Clone, Copy, Debug)]
pub struct Local {
    pub single: [[C64; 3]; 3],
    pub double: [[C64; 3]; 3],
    pub turned: [[C64; 3]; 3],
}

impl Local {
    const EMPTY: Self = Self {
        single: [[ZERO; 3]; 3],
        double: [[ZERO; 3]; 3],
        turned: [[ZERO; 3]; 3],
    };

    /// With sender and receiver exchanged.
    fn back(&self) -> Self {
        Self {
            single: turned(&self.single),
            double: turned(&self.turned),
            turned: turned(&self.double),
        }
    }
}

fn turned(a: &[[C64; 3]; 3]) -> [[C64; 3]; 3] {
    std::array::from_fn(|i| std::array::from_fn(|j| a[j][i]))
}

/// A point on each triangle, and the share of area times area.
type Double = ([f64; 3], [f64; 3], f64);

/// Rules for all kinds of pairs; made once.
pub struct Pairs {
    k: f64,
    same: Vec<Double>,
    edge: Vec<Double>,
    corner: Vec<Double>,
}

impl Pairs {
    pub fn new(k: f64) -> Self {
        Self::with(k, 4, 4)
    }

    /// Relative coordinates that cancel the singularity: Sauter and Schwab, Boundary Element Methods,
    /// 5.2. `radial` and `around` are the points per direction.
    pub fn with(k: f64, radial: usize, around: usize) -> Self {
        let xi = gauss(radial);
        let eta = gauss(around);
        let (mut same, mut edge, mut corner) = (vec![], vec![], vec![]);
        // their triangle is 0 < x₂ < x₁ < 1; both triangles together have the measure 1/4
        let hats = |s: f64, p: (f64, f64)| [1.0 - s * p.0, s * (p.0 - p.1), s * p.1];
        for &(s, ws) in &xi {
            for &(a, wa) in &eta {
                for &(b, wb) in &eta {
                    for &(c, wc) in &eta {
                        let w = 4.0 * s.powi(3) * ws * wa * wb * wc;
                        let both = |out: &mut Vec<Double>, p, q, w| {
                            out.push((hats(s, p), hats(s, q), w));
                            out.push((hats(s, q), hats(s, p), w));
                        };
                        let v = w * a * a * b;
                        both(
                            &mut same,
                            (1.0, 1.0 - a + a * b),
                            (1.0 - a * b * c, 1.0 - a),
                            v,
                        );
                        both(
                            &mut same,
                            (1.0, a * (1.0 - b + b * c)),
                            (1.0 - a * b, a * (1.0 - b)),
                            v,
                        );
                        both(
                            &mut same,
                            (1.0 - a * b * c, a * (1.0 - b * c)),
                            (1.0, a * (1.0 - b)),
                            v,
                        );

                        let mut one = |p, q, w| edge.push((hats(s, p), hats(s, q), w));
                        one((1.0, a * c), (1.0 - a * b, a * (1.0 - b)), w * a * a);
                        one((1.0, a), (1.0 - a * b * c, a * b * (1.0 - c)), v);
                        one((1.0 - a * b, a * (1.0 - b)), (1.0, a * b * c), v);
                        one((1.0 - a * b * c, a * b * (1.0 - c)), (1.0, a), v);
                        one((1.0 - a * b * c, a * (1.0 - b * c)), (1.0, a * b), v);

                        both(&mut corner, (1.0, a), (b, b * c), w * b);
                    }
                }
            }
        }
        Self {
            k,
            same,
            edge,
            corner,
        }
    }

    /// The pair both ways: `s` receives and `t` sends, then the other way round. `si` and `ti` are the
    /// corner numbers of the two triangles, to see where they touch.
    pub fn both(&self, s: &Panel, t: &Panel, si: [u32; 3], ti: [u32; 3]) -> (Local, Local) {
        let mut touch = [(0, 0); 3];
        let mut n = 0;
        for (a, i) in si.iter().enumerate() {
            for (b, j) in ti.iter().enumerate() {
                if i == j {
                    touch[n] = (a, b);
                    n += 1;
                }
            }
        }
        // shared corners first, in the same order on both sides
        let turn = |n: usize, side: fn((usize, usize)) -> usize| {
            let mut p = [0, 1, 2];
            match n {
                1 => {
                    let a = side(touch[0]);
                    p = [a, (a + 1) % 3, (a + 2) % 3];
                }
                2 => {
                    let (a, b) = (side(touch[0]), side(touch[1]));
                    p = [a, b, 3 - a - b];
                }
                _ => {}
            }
            p
        };
        let rule = match n {
            0 => return self.apart(s, t),
            1 => &self.corner,
            2 => &self.edge,
            _ => &self.same,
        };
        let (p, q) = (
            turn(n, |x| x.0),
            if n == 3 { [0, 1, 2] } else { turn(n, |x| x.1) },
        );
        let mut out = Local::EMPTY;
        let mut lane = Lane::new(s, t, self.k);
        for (a, b, w) in rule {
            let (mut u, mut v) = ([0.0; 3], [0.0; 3]);
            for i in 0..3 {
                u[p[i]] = a[i];
                v[q[i]] = b[i];
            }
            lane.push(u, v, *w, &mut out);
        }
        lane.flush(&mut out);
        (out, out.back())
    }

    /// Triangles that do not touch.
    fn apart(&self, s: &Panel, t: &Panel) -> (Local, Local) {
        let gap = norm(sub(s.centre, t.centre)) / (s.radius + t.radius);
        let mut out = Local::EMPTY;
        if gap > NEAR {
            let rule: &[Point] = if gap > 1.5 { &SIX } else { &TWELVE };
            let mut lane = Lane::new(s, t, self.k);
            for (a, u) in rule {
                for (b, v) in rule {
                    lane.push(*a, *b, u * v, &mut out);
                }
            }
            lane.flush(&mut out);
            return (out, out.back());
        }
        let whole = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];
        self.outer(s, whole, t, 0, &mut out);
        let mut back = Local::EMPTY;
        self.outer(t, whole, s, 0, &mut back);
        out.turned = turned(&back.double);
        back.turned = turned(&out.double);
        (out, back)
    }

    /// The inner integral is exact at every point; the outer one is over pieces of `s` that are small
    /// against their distance from `t`.
    fn outer(&self, s: &Panel, part: [[f64; 3]; 3], t: &Panel, depth: usize, out: &mut Local) {
        let corners = part.map(|b| s.at(&b));
        let middle: V3 = std::array::from_fn(|a| corners.iter().map(|c| c[a]).sum::<f64>() / 3.0);
        let radius = corners
            .map(|c| norm(sub(c, middle)))
            .into_iter()
            .fold(0.0, f64::max);
        let gap = norm(sub(t.nearest(middle).0, middle));
        let mix = |b: &[f64; 3], of: &[[f64; 3]; 3]| -> [f64; 3] {
            std::array::from_fn(|i| (0..3).map(|j| b[j] * of[j][i]).sum())
        };
        if gap < 1.6 * radius && depth < 12 {
            for q in Panel::quarters() {
                self.outer(s, q.map(|b| mix(&b, &part)), t, depth + 1, out);
            }
            return;
        }
        let rule: &[Point] = match gap / radius {
            g if g > 8.0 => &THREE,
            g if g > 3.5 => &SIX,
            _ => &TWELVE,
        };
        let area = s.area * 0.25f64.powi(depth as i32);
        for (b, w) in rule {
            let b = mix(b, &part);
            let (single, double) = t.potentials(s.at(&b), self.k);
            for i in 0..3 {
                for j in 0..3 {
                    out.single[i][j] += w * area * b[i] * single[j];
                    out.double[i][j] += w * area * b[i] * double[j];
                }
            }
        }
    }
}

/// Closer than this many radii the inner integral is done exactly.
const NEAR: f64 = 1.0;

/// Collects point pairs and works on several at once.
struct Lane<'a> {
    s: &'a Panel,
    t: &'a Panel,
    k: f64,
    n: usize,
    d: [[f64; L]; 3],
    u: [[f64; L]; 3],
    v: [[f64; L]; 3],
    w: [f64; L],
}

impl<'a> Lane<'a> {
    fn new(s: &'a Panel, t: &'a Panel, k: f64) -> Self {
        Self {
            s,
            t,
            k,
            n: 0,
            d: [[1.0; L]; 3],
            u: [[0.0; L]; 3],
            v: [[0.0; L]; 3],
            w: [0.0; L],
        }
    }

    #[inline]
    fn push(&mut self, u: [f64; 3], v: [f64; 3], w: f64, out: &mut Local) {
        // differences from a common corner would lose digits only below 1e-10 of the size
        let d = sub(self.s.at(&u), self.t.at(&v));
        for a in 0..3 {
            self.d[a][self.n] = d[a];
            self.u[a][self.n] = u[a];
            self.v[a][self.n] = v[a];
        }
        self.w[self.n] = w;
        self.n += 1;
        if self.n == L {
            self.flush(out);
        }
    }

    fn flush(&mut self, out: &mut Local) {
        self.w[self.n..].fill(0.0);
        #[cfg(target_arch = "x86_64")]
        if std::arch::is_x86_feature_detected!("avx2") && std::arch::is_x86_feature_detected!("fma")
        {
            // SAFETY: the processor has these instructions
            unsafe { self.work_wide(out) };
            self.n = 0;
            return;
        }
        self.work(out);
        self.n = 0;
    }

    #[cfg(target_arch = "x86_64")]
    #[target_feature(enable = "avx2,fma")]
    fn work_wide(&self, out: &mut Local) {
        self.work(out);
    }

    #[inline(always)]
    fn work(&self, out: &mut Local) {
        let (n, o) = (self.t.normal, self.s.normal);
        let scale = self.s.area * self.t.area / (4.0 * PI);
        let (mut gr, mut gi, mut hr, mut hi) = ([0.0; L], [0.0; L], [0.0; L], [0.0; L]);
        let (mut fr, mut fi) = ([0.0; L], [0.0; L]);
        for m in 0..L {
            let (x, y, z) = (self.d[0][m], self.d[1][m], self.d[2][m]);
            let r = (x * x + y * y + z * z).sqrt();
            let over = 1.0 / r;
            let kr = self.k * r;
            let (s, c) = sin_cos(kr);
            let w = self.w[m] * scale * over;
            // ∂G/∂n_y = n·(x − y)·(1 + jkr)·e^(−jkr)/(4πr³)
            let t = (n[0] * x + n[1] * y + n[2] * z) * over * over * w;
            gr[m] = w * c;
            gi[m] = -w * s;
            hr[m] = t * (c + kr * s);
            hi[m] = t * (kr * c - s);
            let t = -(o[0] * x + o[1] * y + o[2] * z) * over * over * w;
            fr[m] = t * (c + kr * s);
            fi[m] = t * (kr * c - s);
        }
        for i in 0..3 {
            for j in 0..3 {
                let mut sum = [0.0; 6];
                for m in 0..L {
                    let f = self.u[i][m] * self.v[j][m];
                    sum[0] += f * gr[m];
                    sum[1] += f * gi[m];
                    sum[2] += f * hr[m];
                    sum[3] += f * hi[m];
                    sum[4] += f * fr[m];
                    sum[5] += f * fi[m];
                }
                out.single[i][j] += C64::new(sum[0], sum[1]);
                out.double[i][j] += C64::new(sum[2], sum[3]);
                out.turned[i][j] += C64::new(sum[4], sum[5]);
            }
        }
    }
}

/// ∫ φᵢ φⱼ over a triangle.
pub fn mass(area: f64, i: usize, j: usize) -> f64 {
    area / if i == j { 6.0 } else { 12.0 }
}

/// Entries of the matrix for one pair, without the mass term. See `matrix.rs` for the equation.
pub fn entries(s: &Panel, t: &Panel, l: &Local, k: f64) -> [[C64; 3]; 3] {
    let whole: C64 = l.single.iter().flatten().sum();
    let facing = dot(s.normal, t.normal);
    let curl = whole / (4.0 * s.area * t.area * k);
    std::array::from_fn(|i| {
        std::array::from_fn(|j| {
            let e = facing * k * l.single[i][j] - dot(s.edges[i], t.edges[j]) * curl;
            C64::new(-e.im, e.re) - l.double[i][j]
        })
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn touching_rules_cover_both_triangles_once() {
        let p = Pairs::with(1.0, 5, 5);
        let fact = |n: usize| (1..=n).product::<usize>() as f64;
        let mean = |a: usize, b: usize| 2.0 * fact(a) * fact(b) / fact(a + b + 2);
        for rule in [&p.same, &p.edge, &p.corner] {
            for (a, b, c, d) in [
                (0, 0, 0, 0),
                (1, 0, 0, 2),
                (2, 1, 0, 1),
                (1, 1, 2, 0),
                (0, 3, 1, 1),
            ] {
                let got: f64 = rule
                    .iter()
                    .map(|(u, v, w)| w * u[1].powi(a) * u[2].powi(b) * v[1].powi(c) * v[2].powi(d))
                    .sum();
                let want = mean(a as usize, b as usize) * mean(c as usize, d as usize);
                assert!((got - want).abs() < 1e-12, "{a} {b} {c} {d}: {got} {want}");
            }
        }
    }

    /// Outer integral by fine subdivision towards the other triangle, inner one exact.
    fn slow(s: &Panel, t: &Panel, k: f64) -> Local {
        let mut out = Local::EMPTY;
        fn go(s: &Panel, part: [[f64; 3]; 3], t: &Panel, k: f64, depth: i32, out: &mut Local) {
            let mix = |b: &[f64; 3]| -> [f64; 3] {
                std::array::from_fn(|i| (0..3).map(|j| b[j] * part[j][i]).sum())
            };
            let c = s.at(&mix(&[1.0 / 3.0; 3]));
            let radius = s.radius * 0.5f64.powi(depth);
            // the potential has kinks only at the rim of t
            let rim = (0..3)
                .map(|e| {
                    let (a, b) = (t.corners[(e + 1) % 3], t.edges[e]);
                    let f = (dot(sub(c, a), b) / dot(b, b)).clamp(0.0, 1.0);
                    norm(sub(c, parts::add(a, parts::scale(b, f))))
                })
                .fold(f64::MAX, f64::min);
            if (rim < 2.0 * radius && depth < 8) || depth < 1 {
                for q in Panel::quarters() {
                    go(s, q.map(|b| mix(&b)), t, k, depth + 1, out);
                }
                return;
            }
            for (b, w) in TWELVE {
                let b = mix(&b);
                let (g, h) = t.potentials(s.at(&b), k);
                for i in 0..3 {
                    for j in 0..3 {
                        let w = w * s.area * 0.25f64.powi(depth) * b[i];
                        out.single[i][j] += w * g[j];
                        out.double[i][j] += w * h[j];
                    }
                }
            }
        }
        let whole = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];
        go(s, whole, t, k, 0, &mut out);
        out
    }

    /// Largest error over the largest entry.
    fn worst(a: &[[C64; 3]; 3], b: &[[C64; 3]; 3]) -> f64 {
        let big = b.iter().flatten().map(|v| v.norm()).fold(1e-30, f64::max);
        let off = |(x, y): (&C64, &C64)| (x - y).norm();
        a.iter()
            .flatten()
            .zip(b.iter().flatten())
            .map(off)
            .fold(0.0, f64::max)
            / big
    }

    #[test]
    fn close_and_touching_pairs_agree_with_subdivision() {
        let q: [V3; 9] = [
            [0.0, 0.0, 0.0],
            [1.0, 0.1, 0.0],
            [0.4, 0.9, 0.0],
            [1.3, 1.0, 0.0],
            [1.1, 0.2, -1.0],
            [-0.9, -0.3, 0.0],
            [-0.2, -1.0, 0.0],
            [0.3, -0.8, -0.6],
            [1.2, -0.9, 0.0],
        ];
        let p = Pairs::new(0.8);
        let tri = |i: [u32; 3]| Panel::new(i.map(|a| q[a as usize]));
        let base = [0, 1, 2];
        for (other, goal) in [
            ([0u32, 1, 2], 2e-4),
            ([1, 3, 2], 2e-4),
            ([4, 2, 1], 2e-3), // folded over an edge
            ([0, 5, 6], 2e-4),
            ([0, 7, 8], 1e-3),
            ([1, 8, 4], 1e-3),
        ] {
            let (s, t) = (tri(base), tri(other));
            let got = p.both(&s, &t, base, other).0;
            let want = slow(&s, &t, 0.8);
            let (e, f) = (
                worst(&got.single, &want.single),
                worst(&got.double, &want.double),
            );
            println!("{other:?}: {e:.1e} {f:.1e}");
            assert!(
                e < goal && (f < goal || other == base),
                "{other:?}: {e:.1e} {f:.1e}"
            );
        }
        // ∂G/∂n_x is ∂G/∂n_y with the triangles exchanged
        for t in [tri([4, 2, 1]), tri([8, 7, 5])] {
            let (s, i) = (
                tri(base),
                if t.corners[1] == q[2] {
                    [4, 2, 1]
                } else {
                    [8, 7, 5]
                },
            );
            let (one, two) = (p.both(&s, &t, base, i).0, p.both(&t, &s, i, base).0);
            let back = std::array::from_fn(|a| std::array::from_fn(|b| two.double[b][a]));
            let e = worst(&one.turned, &back);
            println!("turned: {e:.1e}");
            assert!(e < 3e-3);
        }
        // two faces of a thin plate, and pairs that are nearly in touch
        let s = tri(base);
        for (gap, side) in [
            (1.6, 0.0),
            (0.6, 0.2),
            (0.1, 0.3),
            (0.02, 0.0),
            (0.0, 1.05),
            (0.3, 1.9),
            (0.0, 3.0),
        ] {
            let shift = |v: V3| [v[0] + side, v[1] - 0.1 * side, v[2] - gap];
            let t = Panel::new([shift(q[1]), shift(q[0]), shift(q[2])]);
            let got = p.both(&s, &t, base, [10, 11, 12]).0;
            let want = slow(&s, &t, 0.8);
            let e = worst(&got.single, &want.single);
            let f = if gap > 0.0 {
                worst(&got.double, &want.double)
            } else {
                0.0
            };
            println!("gap {gap} side {side}: {e:.1e} {f:.1e}");
            assert!(
                e < 1e-3 && f < 2e-3,
                "gap {gap} side {side}: {e:.1e} {f:.1e}"
            );
        }
    }

    /// Errors by distance, for choosing the limits.
    #[test]
    #[ignore = "prints a table"]
    fn errors_by_distance() {
        let q: [V3; 3] = [[0.0, 0.0, 0.0], [1.0, 0.1, 0.0], [0.4, 0.9, 0.0]];
        let s = Panel::new(q);
        let k = 0.8;
        let try_rule = |s: &Panel, t: &Panel, r: &[Point]| {
            let mut out = Local::EMPTY;
            let mut lane = Lane::new(s, t, k);
            for (a, u) in r {
                for (b, v) in r {
                    lane.push(*a, *b, u * v, &mut out);
                }
            }
            lane.flush(&mut out);
            out
        };
        for gap in [0.8, 1.0, 1.2, 1.5, 2.0, 2.5, 3.0, 4.0, 6.0] {
            let mut worst_of = [[0.0f64; 2]; 3];
            for i in 0..12 {
                let a = PI / 6.0 * f64::from(i);
                for up in [0.0, 0.7, 1.0] {
                    let d = gap * 2.0 * s.radius;
                    let side = d * (1.0f64 - up * up).max(0.0).sqrt();
                    let go = [side * a.cos(), side * a.sin(), -d * up];
                    let tilt = |v: V3| {
                        [
                            v[0] + go[0],
                            v[1] + go[1],
                            v[2] + go[2] + 0.2 * (v[0] - 0.5),
                        ]
                    };
                    let t = Panel::new([tilt(q[1]), tilt(q[0]), tilt(q[2])]);
                    let want = slow(&s, &t, k);
                    for (n, r) in [&THREE[..], &SIX, &TWELVE].into_iter().enumerate() {
                        let got = try_rule(&s, &t, r);
                        worst_of[n][0] = worst_of[n][0].max(worst(&got.single, &want.single));
                        worst_of[n][1] = worst_of[n][1].max(worst(&got.double, &want.double));
                    }
                }
            }
            print!("gap {gap}:");
            for [a, b] in worst_of {
                print!("  {a:.1e} {b:.1e}");
            }
            println!();
        }
        let far: V3 = [1.3, 1.0, 0.0];
        let fold: V3 = [1.1, 0.2, -1.0];
        for (radial, around) in [(3, 3), (4, 3), (3, 4), (4, 4), (4, 5)] {
            let p = Pairs::with(k, radial, around);
            print!("{radial} {around}:");
            for (t, i) in [
                ([q[0], q[1], q[2]], [0, 1, 2]),
                ([q[1], far, q[2]], [1, 3, 2]),
                ([fold, q[2], q[1]], [3, 2, 1]),
                ([q[1], far, fold], [1, 3, 4]),
                ([q[0], [-0.9, -0.3, 0.0], [-0.2, -1.0, 0.0]], [0, 3, 4]),
            ] {
                let t = Panel::new(t);
                let (got, want) = (p.both(&s, &t, [0, 1, 2], i).0, slow(&s, &t, k));
                print!(
                    " {:.1e} {:.1e},",
                    worst(&got.single, &want.single),
                    worst(&got.double, &want.double)
                );
            }
            println!();
        }
    }
}
