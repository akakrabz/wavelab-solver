//! Potentials of one flat triangle or disc at any point, however close.
//!
//! With x₀ the foot of x on the plane, z its height and ρ = y − x₀, ρ dρ = R dR turns every integral
//! of e^(−jkR)/R over the panel into one along its rim (for discs: Schoch, Akust. Z. 6, 1941). The
//! static parts are done in closed form (Wilton et al., IEEE Trans. Antennas Propag. 32, 1984), the
//! smooth rest by Gauss's rule.

use crate::rules::{sin_cos, sinc};
use crate::C64;
use parts::{add, cross, dot, norm, scale, sub, V3};
use std::f64::consts::PI;

const J: C64 = C64::new(0.0, 1.0);

/// Four points on −1 to 1.
const LINE: [(f64, f64); 4] = [
    (-0.861136311594053, 0.347854845137454),
    (-0.339981043584856, 0.652145154862546),
    (0.339981043584856, 0.652145154862546),
    (0.861136311594053, 0.347854845137454),
];

/// One triangle with what its integrals need.
#[derive(Clone, Copy, Debug)]
pub struct Panel {
    pub corners: [V3; 3],
    pub normal: V3,
    pub area: f64,
    pub centre: V3,
    /// From the centre to the farthest corner.
    pub radius: f64,
    /// `edges[i]` runs from corner i+1 to corner i+2. The surface curl of the hat function i is
    /// −edges[i]/(2·area), its gradient normal × edges[i]/(2·area).
    pub edges: [V3; 3],
}

impl Panel {
    pub fn new(corners: [V3; 3]) -> Self {
        let [a, b, c] = corners;
        let spin = cross(sub(b, a), sub(c, a));
        let size = norm(spin);
        let centre = scale(add(add(a, b), c), 1.0 / 3.0);
        Self {
            corners,
            normal: scale(spin, 1.0 / size),
            area: 0.5 * size,
            centre,
            radius: corners
                .map(|q| norm(sub(q, centre)))
                .into_iter()
                .fold(0.0, f64::max),
            edges: [sub(c, b), sub(a, c), sub(b, a)],
        }
    }

    pub fn at(&self, b: &[f64; 3]) -> V3 {
        let [p, q, r] = self.corners;
        std::array::from_fn(|i| b[0] * p[i] + b[1] * q[i] + b[2] * r[i])
    }

    pub fn slope(&self, i: usize) -> V3 {
        scale(cross(self.normal, self.edges[i]), 0.5 / self.area)
    }

    /// Four halves: triangles between the corners and the middles of the edges, with the barycentric
    /// coordinates of their corners.
    pub fn quarters() -> [[[f64; 3]; 3]; 4] {
        let (a, b, c) = ([1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]);
        let (ab, bc, ca) = ([0.5, 0.5, 0.0], [0.0, 0.5, 0.5], [0.5, 0.0, 0.5]);
        [[a, ab, ca], [ab, b, bc], [ca, bc, c], [ab, bc, ca]]
    }

    /// Nearest point of the triangle, and its barycentric coordinates.
    pub fn nearest(&self, x: V3) -> (V3, [f64; 3]) {
        // Ericson, Real-Time Collision Detection, 5.1.5
        let [a, b, c] = self.corners;
        let (ab, ac, ap) = (sub(b, a), sub(c, a), sub(x, a));
        let (d1, d2) = (dot(ab, ap), dot(ac, ap));
        let on = |w: [f64; 3]| (self.at(&w), w);
        if d1 <= 0.0 && d2 <= 0.0 {
            return on([1.0, 0.0, 0.0]);
        }
        let bp = sub(x, b);
        let (d3, d4) = (dot(ab, bp), dot(ac, bp));
        if d3 >= 0.0 && d4 <= d3 {
            return on([0.0, 1.0, 0.0]);
        }
        let vc = d1 * d4 - d3 * d2;
        if vc <= 0.0 && d1 >= 0.0 && d3 <= 0.0 {
            let v = d1 / (d1 - d3);
            return on([1.0 - v, v, 0.0]);
        }
        let cp = sub(x, c);
        let (d5, d6) = (dot(ab, cp), dot(ac, cp));
        if d6 >= 0.0 && d5 <= d6 {
            return on([0.0, 0.0, 1.0]);
        }
        let vb = d5 * d2 - d1 * d6;
        if vb <= 0.0 && d2 >= 0.0 && d6 <= 0.0 {
            let w = d2 / (d2 - d6);
            return on([1.0 - w, 0.0, w]);
        }
        let va = d3 * d6 - d5 * d4;
        if va <= 0.0 && d4 - d3 >= 0.0 && d5 - d6 >= 0.0 {
            let w = (d4 - d3) / ((d4 - d3) + (d5 - d6));
            return on([0.0, 1.0 - w, w]);
        }
        let s = 1.0 / (va + vb + vc);
        on([va * s, vb * s, vc * s])
    }

    /// Solid angle seen from x, positive in front of the triangle: 4π in all if x is inside a closed
    /// surface, with a minus sign. Van Oosterom and Strackee, IEEE Trans. Biomed. Eng. 30, 1983.
    pub fn solid_angle(&self, x: V3) -> f64 {
        let [a, b, c] = self.corners.map(|q| sub(q, x));
        let (la, lb, lc) = (norm(a), norm(b), norm(c));
        let over = dot(a, cross(b, c));
        let under = la * lb * lc + dot(a, b) * lc + dot(b, c) * la + dot(c, a) * lb;
        -2.0 * over.atan2(under)
    }

    /// ∫ G φᵢ dS and ∫ ∂G/∂n_y φᵢ dS at x, G = e^(−jkR)/(4πR), for the three hat functions.
    pub fn potentials(&self, x: V3, k: f64) -> ([C64; 3], [C64; 3]) {
        let height = dot(sub(x, self.corners[0]), self.normal);
        let foot = sub(x, scale(self.normal, height));
        let z = height.abs();
        let mut rim = Rim::default();
        // static parts of ∫e^(−jkR)/R, ∫∂/∂n, ∫ρ e^(−jkR)/R and ∫ρ ∂/∂n
        let (mut s0, mut d0) = (0.0, 0.0);
        let (mut s1, mut d1) = ([0.0; 3], [0.0; 3]);
        let mut outs = [[0.0; 3]; 3];
        for i in 0..3 {
            let start = sub(self.corners[(i + 1) % 3], foot);
            let end = sub(self.corners[(i + 2) % 3], foot);
            let length = norm(self.edges[i]);
            let along = scale(self.edges[i], 1.0 / length);
            let out = cross(along, self.normal);
            outs[i] = out;
            let p0 = dot(start, out);
            let (l1, l2) = (dot(start, along), dot(end, along));
            let near2 = (p0 * p0 + z * z).max(1e-24 * length * length);
            let (r1, r2) = ((near2 + l1 * l1).sqrt(), (near2 + l2 * l2).sqrt());
            // ∫dl/R, ∫R dl, ∫p₀/(R(R+z)) dl, ∫p₀/(R+z) dl
            let log = if l1 >= 0.0 {
                ((r2 + l2) / (r1 + l1)).ln()
            } else if l2 <= 0.0 {
                ((r1 - l1) / (r2 - l2)).ln()
            } else {
                ((r2 + l2) * (r1 - l1) / near2).ln()
            };
            let lift = 0.5 * (l2 * r2 - l1 * r1 + near2 * log);
            let turn = |l: f64, r: f64| (p0 * l).atan2(near2 + z * r);
            let angle = turn(l2, r2) - turn(l1, r1);
            s0 += p0 * log - z * angle;
            d0 += angle;
            for a in 0..3 {
                s1[a] += out[a] * lift;
                d1[a] -= out[a] * height * log;
            }
            // the rest, split at the foot where R has a kink when it is short
            let cut = 0.0f64.clamp(l1, l2);
            for (part, (from, to)) in [(l1, cut), (cut, l2)].into_iter().enumerate() {
                let half = 0.5 * (to - from);
                for (q, (t, w)) in LINE.into_iter().enumerate() {
                    let m = 4 * part + q;
                    rim.l[i][m] = 0.5 * (from + to) + half * t;
                    rim.w[i][m] = w * half;
                    rim.p[i][m] = p0;
                    rim.c[i][m] = near2;
                }
            }
        }
        let rest = rim.rest(z, k);
        let side = if height > 0.0 {
            1.0
        } else if height < 0.0 {
            -1.0
        } else {
            0.0
        };
        let s0 = rest.single + s0;
        let d0 = (rest.double + d0) * side;
        let mut s1 = s1.map(|v| C64::new(v, 0.0));
        let mut d1 = d1.map(|v| C64::new(v, 0.0));
        for i in 0..3 {
            for a in 0..3 {
                s1[a] += outs[i][a] * rest.single_1[i];
                d1[a] -= outs[i][a] * height * rest.double_1[i];
            }
        }
        let mut single = [C64::new(0.0, 0.0); 3];
        let mut double = [C64::new(0.0, 0.0); 3];
        for i in 0..3 {
            let slope = self.slope(i);
            let here = 1.0 + dot(sub(foot, self.corners[i]), slope);
            let along = |v: &[C64; 3]| v[0] * slope[0] + v[1] * slope[1] + v[2] * slope[2];
            single[i] = (here * s0 + along(&s1)) / (4.0 * PI);
            double[i] = (here * d0 + along(&d1)) / (4.0 * PI);
        }
        (single, double)
    }
}

/// Points along the three edges.
#[derive(Default)]
struct Rim {
    l: [[f64; 8]; 3],
    w: [[f64; 8]; 3],
    /// Distance of the edge from the foot of x in the plane, and its square with the height.
    p: [[f64; 8]; 3],
    c: [[f64; 8]; 3],
}

#[derive(Default)]
struct Rest {
    single: C64,
    double: C64,
    single_1: [C64; 3],
    double_1: [C64; 3],
}

impl Rim {
    fn rest(&self, z: f64, k: f64) -> Rest {
        #[cfg(target_arch = "x86_64")]
        if std::arch::is_x86_feature_detected!("avx2") && std::arch::is_x86_feature_detected!("fma")
        {
            // SAFETY: the processor has these instructions
            return unsafe { self.rest_wide(z, k) };
        }
        self.sum(z, k)
    }

    #[cfg(target_arch = "x86_64")]
    #[target_feature(enable = "avx2,fma")]
    fn rest_wide(&self, z: f64, k: f64) -> Rest {
        self.sum(z, k)
    }

    /// With E = e^(−jkR), B = e^(−jkz) and F = (B − E)/(jk(R − z)), per length of the rim:
    /// p₀(F − 1)/(R + z), p₀(B + jkzF − 1)/(R(R + z)), (1 − E)/(jk) − R and (E − 1)/R.
    #[inline(always)]
    fn sum(&self, z: f64, k: f64) -> Rest {
        let mut out = Rest::default();
        let (sin, cos) = (k * z).sin_cos();
        let (br, bi) = (cos, -sin);
        for i in 0..3 {
            let mut t = [[0.0; 8]; 8];
            for m in 0..8 {
                let (l, w, p, c) = (self.l[i][m], self.w[i][m], self.p[i][m], self.c[i][m]);
                let r = (c + l * l).sqrt();
                let (sin, cos) = sin_cos(k * r);
                let (er, ei) = (cos, -sin);
                let up = r + z;
                let kd = k * (c + l * l - z * z) / up;
                let over = 1.0 / kd.max(1e-9);
                let few = kd < 1e-7;
                // (B − E)/j = (Bi − Ei) − j(Br − Er)
                let fr = if few { br } else { (bi - ei) * over };
                let fi = if few { bi } else { (er - br) * over };
                let wp = w * p / up;
                t[0][m] = wp * (fr - 1.0);
                t[1][m] = wp * fi;
                t[2][m] = wp / r * (br - k * z * fi - 1.0);
                t[3][m] = wp / r * (bi + k * z * fr);
                t[4][m] = w * (-ei / k - r);
                t[5][m] = w * (er - 1.0) / k;
                t[6][m] = w * (er - 1.0) / r;
                t[7][m] = w * ei / r;
            }
            let s = t.map(|v| v.iter().sum::<f64>());
            out.single += C64::new(s[0], s[1]);
            out.double += C64::new(s[2], s[3]);
            out.single_1[i] = C64::new(s[4], s[5]);
            out.double_1[i] = C64::new(s[6], s[7]);
        }
        out
    }
}

/// ∫ G dS over a disc and its gradient at x.
#[derive(Clone, Copy, Debug)]
pub struct Disc {
    pub at: V3,
    pub normal: V3,
    pub radius: f64,
}

impl Disc {
    /// Two directions in its plane, at right angles.
    pub fn axes(&self) -> (V3, V3) {
        let n = self.normal;
        let a = if n[0].abs() < 0.7 {
            [1.0, 0.0, 0.0]
        } else {
            [0.0, 1.0, 0.0]
        };
        let u = cross(n, a);
        let u = scale(u, 1.0 / norm(u));
        (u, cross(n, u))
    }

    pub fn potential(&self, x: V3, k: f64) -> (C64, [C64; 3]) {
        let away = sub(x, self.at);
        let height = dot(away, self.normal);
        let z = height.abs();
        let side = sub(away, scale(self.normal, height));
        let d = norm(side);
        let a = self.radius;
        // the rule with equal steps converges fast unless x is near the rim
        let rim = ((d - a).powi(2) + z * z).sqrt();
        let n = ((40.0 * a / rim.max(0.02 * a)).ceil() as usize + 8).min(2000);
        let mut sum = C64::new(0.0, 0.0);
        let mut dz = C64::new(0.0, 0.0);
        let mut dd = C64::new(0.0, 0.0);
        let base = C64::from_polar(1.0, -k * z);
        for i in 0..n {
            let c = (2.0 * PI * (i as f64 + 0.5) / n as f64).cos();
            let rho2 = a * a + d * d - 2.0 * a * d * c;
            let r = (rho2 + z * z).sqrt().max(1e-12 * a);
            let turn = a * (a - d * c);
            let wave = C64::from_polar(sinc(0.5 * k * (r - z)), -0.5 * k * (r - z));
            sum += turn / (r + z) * base * wave;
            dz -= turn / (r * (r + z)) * base * (1.0 + J * k * z * wave);
            dd -= a * c / r * C64::from_polar(1.0, -k * r);
        }
        let step = 1.0 / (2.0 * n as f64); // 2π/n over 4π
        let up = dz * step * if height >= 0.0 { 1.0 } else { -1.0 };
        let out = if d > 0.0 {
            dd * step / d
        } else {
            C64::new(0.0, 0.0)
        };
        (
            sum * step,
            std::array::from_fn(|i| up * self.normal[i] + out * side[i]),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::rules::TWELVE;

    fn green(x: V3, y: V3, n: V3, k: f64) -> (C64, C64) {
        let d = sub(x, y);
        let r = norm(d);
        let g = C64::from_polar(1.0 / (4.0 * PI * r), -k * r);
        (g, g * dot(n, d) * C64::new(1.0, k * r) / (r * r))
    }

    /// By brute force: split until the piece is small against its distance.
    fn slow(p: &Panel, part: [[f64; 3]; 3], x: V3, k: f64, out: &mut ([C64; 3], [C64; 3])) {
        let piece = Panel::new(part.map(|b| p.at(&b)));
        if piece.radius > 0.2 * norm(sub(piece.centre, x)) && piece.radius > 1e-7 {
            for q in Panel::quarters() {
                let corner = |b: [f64; 3]| {
                    std::array::from_fn(|i| (0..3).map(|j| b[j] * part[j][i]).sum::<f64>())
                };
                slow(p, q.map(corner), x, k, out);
            }
            return;
        }
        for (b, w) in TWELVE {
            let b: [f64; 3] = std::array::from_fn(|i| (0..3).map(|j| b[j] * part[j][i]).sum());
            let (g, h) = green(x, p.at(&b), p.normal, k);
            for i in 0..3 {
                out.0[i] += w * piece.area * b[i] * g;
                out.1[i] += w * piece.area * b[i] * h;
            }
        }
    }

    #[test]
    fn triangle_potentials_agree_with_brute_force() {
        let p = Panel::new([[0.1, 0.0, 0.2], [1.1, 0.2, 0.0], [0.3, 0.9, 0.1]]);
        let near = |b: [f64; 3], h: f64| add(p.at(&b), scale(p.normal, h));
        let whole = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];
        for k in [0.01, 1.0, 1.6] {
            for x in [
                near([0.3, 0.3, 0.4], 0.02),
                near([0.3, 0.3, 0.4], -0.5),
                near([0.9, 0.3, -0.2], 0.05),
                near([-0.6, 0.3, 1.3], -0.3),
                near([0.5, 0.5, 0.0], 0.01),
                near([1.0, 0.0, 0.0], 0.03),
                [2.0, 2.0, 1.0],
            ] {
                let mut want = ([C64::new(0.0, 0.0); 3], [C64::new(0.0, 0.0); 3]);
                slow(&p, whole, x, k, &mut want);
                let got = p.potentials(x, k);
                for i in 0..3 {
                    let e = (got.0[i] - want.0[i]).norm() / want.0[i].norm();
                    let f = (got.1[i] - want.1[i]).norm() / (want.1[i].norm() + 1e-3);
                    assert!(
                        e < 2e-4 && f < 2e-4,
                        "k {k} x {x:?} hat {i}: {e:.1e} {f:.1e}"
                    );
                }
            }
        }
    }

    #[test]
    fn disc_potential_agrees_with_triangles() {
        let disc = Disc {
            at: [0.0, 0.0, 0.0],
            normal: [0.0, 0.0, 1.0],
            radius: 0.5,
        };
        let (n, k) = (2000, 1.3);
        for x in [
            [0.0, 0.0, 0.7],
            [0.3, 0.1, 0.0],
            [0.45, 0.2, -0.1],
            [1.0, 2.0, 0.3],
            [0.6, 0.0, 0.0],
        ] {
            let sum = |x: V3| -> C64 {
                let rim = |i: usize| {
                    let a = 2.0 * PI * i as f64 / n as f64;
                    [0.5 * a.cos(), 0.5 * a.sin(), 0.0]
                };
                (0..n)
                    .map(|i| {
                        let p = Panel::new([disc.at, rim(i), rim(i + 1)]);
                        p.potentials(x, k).0.iter().sum::<C64>()
                    })
                    .sum()
            };
            let (got, slope) = disc.potential(x, k);
            assert!((got - sum(x)).norm() < 1e-5 * got.norm(), "{x:?}");
            for a in 0..3 {
                if x[2] == 0.0 && a == 2 {
                    continue;
                }
                let h = 1e-4;
                let mut to = [x, x];
                to[0][a] -= h;
                to[1][a] += h;
                let want = (disc.potential(to[1], k).0 - disc.potential(to[0], k).0) / (2.0 * h);
                assert!(
                    (slope[a] - want).norm() < 1e-5,
                    "{x:?} {a}: {} {want}",
                    slope[a]
                );
            }
        }
    }
}
