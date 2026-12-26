//! One tile's polynomial: Chebyshev points, interpolation, error estimate.
//!
//! Points x_j = −cos(πj/N) hold the corners and edges, so tiles of one size share their edges, and
//! the polynomial on an edge depends on that edge's points alone.
//! Trefethen, Approximation Theory and Approximation Practice, chapters 2 to 5.

use num_complex::Complex64 as C64;
use std::sync::OnceLock;

/// Degree a side.
pub const N: usize = 8;
/// Points a side.
pub const P: usize = N + 1;
/// Points of a tile.
pub const PP: usize = P * P;
/// Extra points that test the polynomial.
pub const TESTS: usize = 8;
/// Most points in the air of a tile cut by a body, in place of those inside it.
pub const MORE: usize = 48;

/// Where the tests lie: near the largest interpolation errors, never on a node.
const SPOTS: [[f64; 2]; TESTS] = {
    let (a, b, c, d) = (0.195, 0.56, 0.83, 0.68);
    [
        [a, b],
        [-b, a],
        [-a, -b],
        [b, -a],
        [c, d],
        [-d, c],
        [-c, -d],
        [d, -c],
    ]
};

pub struct Cheb {
    /// Points in 0…1, rising.
    pub t: [f64; P],
    /// Values to coefficients, one direction.
    coef: [[f64; P]; P],
    /// Test points in 0…1.
    pub spots: [[f64; 2]; TESTS],
    /// Σ w c² as a form of the values, one direction; for filling gaps.
    rough: [[f64; P]; P],
}

pub fn cheb() -> &'static Cheb {
    static ONE: OnceLock<Cheb> = OnceLock::new();
    ONE.get_or_init(|| {
        let pi = std::f64::consts::PI;
        let half = |j: usize| if j == 0 || j == N { 0.5 } else { 1.0 };
        let x = |j: usize| -(pi * j as f64 / N as f64).cos();
        let mut t: [f64; P] = std::array::from_fn(|j| 0.5 + 0.5 * x(j));
        (t[0], t[N / 2], t[N]) = (0.0, 0.5, 1.0);
        // discrete cosine transform; T_m(x_j) = cos(m·acos x_j)
        let coef: [[f64; P]; P] = std::array::from_fn(|m| {
            std::array::from_fn(|j| {
                let c = (pi * (m * (N - j)) as f64 / N as f64).cos();
                2.0 / N as f64 * half(m) * half(j) * c
            })
        });
        let spots = SPOTS.map(|s| s.map(|x| 0.5 + 0.5 * x));
        let rough = std::array::from_fn(|a| {
            std::array::from_fn(|b| {
                (0..P)
                    .map(|m| 4f64.powi(m as i32) * coef[m][a] * coef[m][b])
                    .sum()
            })
        });
        Cheb {
            t,
            coef,
            spots,
            rough,
        }
    })
}

/// Weights of the points for the value at `t` in 0…1.
///
/// Barycentric formula: Berrut and Trefethen, SIAM Review 46 (2004), eq. 4.2 and 5.4.
pub fn basis(t: f64) -> [f32; P] {
    let points = &cheb().t;
    let mut w = [0.0; P];
    let mut sum = 0.0;
    for (j, w) in w.iter_mut().enumerate() {
        let d = t - points[j];
        if d.abs() < 1e-13 {
            return std::array::from_fn(|i| if i == j { 1.0 } else { 0.0 });
        }
        let end = if j == 0 || j == N { 0.5 } else { 1.0 };
        *w = if j % 2 == 0 { end } else { -end } / d;
        sum += *w;
    }
    w.map(|w| (w / sum) as f32)
}

/// Value of a tile at `u`, `v` in 0…1.
pub fn value(f: &[C64; PP], u: f64, v: f64) -> C64 {
    let (a, b) = (basis(u), basis(v));
    let mut s = C64::new(0.0, 0.0);
    for (row, b) in f.as_chunks::<P>().0.iter().zip(b) {
        let r: C64 = row.iter().zip(a).map(|(f, a)| f * a as f64).sum();
        s += r * b as f64;
    }
    s
}

/// What the polynomial leaves out, judged by how its coefficients fall.
///
/// The next pair of coefficients follows the last two pairs as a geometric series.
pub fn tail(f: &[C64; PP]) -> f64 {
    let c = &cheb().coef;
    let mut half = [C64::new(0.0, 0.0); PP];
    for (row, out) in f.as_chunks::<P>().0.iter().zip(half.as_chunks_mut::<P>().0) {
        for (c, out) in c.iter().zip(out) {
            *out = row.iter().zip(c).map(|(f, c)| f * c).sum();
        }
    }
    // strength of each degree, across and up
    let mut size = [[0.0f64; P]; 2];
    for (n, c) in c.iter().enumerate() {
        for m in 0..P {
            let v: C64 = (0..P).map(|j| half[j * P + m] * c[j]).sum();
            let v = v.norm_sqr();
            size[0][m] += v;
            size[1][n] += v;
        }
    }
    size.iter()
        .map(|s| {
            let last = s[N].max(s[N - 1]).sqrt();
            let before = s[N - 2].max(s[N - 3]).sqrt();
            last * (last / before.max(1e-300)).min(1.0)
        })
        .sum()
}

/// Give the points without a value one that keeps the polynomial smooth and near `more`, samples
/// at other places u, v.
///
/// Least Σ 4^(m+n)·|c_mn|² + W·Σ|p(u, v) − sample|² with the known values held: a linear system for
/// the unknown ones.
pub fn fill(f: &mut [C64; PP], known: impl Fn(usize) -> bool, more: &[([f64; 2], C64)]) {
    const W: f64 = 1e7;
    let gaps: Vec<usize> = (0..PP).filter(|i| !known(*i)).collect();
    let n = gaps.len();
    if n == 0 || n == PP {
        return;
    }
    let r = &cheb().rough;
    let q = |a: usize, b: usize| r[a % P][b % P] * r[a / P][b / P];
    // weights of all points at each other place
    let rows: Vec<[f64; PP]> = more
        .iter()
        .map(|([u, v], _)| {
            let (a, b) = (basis(*u), basis(*v));
            std::array::from_fn(|i| a[i % P] as f64 * b[i / P] as f64)
        })
        .collect();
    // what the known values leave open there
    let open: Vec<C64> = rows
        .iter()
        .zip(more)
        .map(|(row, (_, s))| {
            let have: C64 = (0..PP).filter(|i| known(*i)).map(|i| f[i] * row[i]).sum();
            s - have
        })
        .collect();
    // Cholesky factor, row by row
    let mut l = vec![0.0; n * n];
    let mut x = vec![C64::new(0.0, 0.0); n];
    for i in 0..n {
        let g = gaps[i];
        for j in 0..=i {
            let mut s = q(g, gaps[j]) + W * rows.iter().map(|r| r[g] * r[gaps[j]]).sum::<f64>();
            for k in 0..j {
                s -= l[i * n + k] * l[j * n + k];
            }
            l[i * n + j] = if i == j {
                s.max(1e-14 * q(g, g)).sqrt()
            } else {
                s / l[j * n + j]
            };
        }
        let mut b: C64 = (0..PP).filter(|b| known(*b)).map(|b| -f[b] * q(g, b)).sum();
        b += rows
            .iter()
            .zip(&open)
            .map(|(r, o)| o * (W * r[g]))
            .sum::<C64>();
        for k in 0..i {
            b -= x[k] * l[i * n + k];
        }
        x[i] = b / l[i * n + i];
    }
    for i in (0..n).rev() {
        let mut b = x[i];
        for k in i + 1..n {
            b -= x[k] * l[k * n + i];
        }
        x[i] = b / l[i * n + i];
    }
    for (i, x) in gaps.iter().zip(x) {
        f[*i] = x;
    }
}

/// Places in 0…1 that fill a square evenly.
///
/// R2 sequence: M. Roberts, The unreasonable effectiveness of quasirandom sequences (2018).
pub fn spread(k: usize) -> [f64; 2] {
    [0.754_877_67, 0.569_840_29].map(|a| (0.5 + a * k as f64) % 1.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample(f: impl Fn(f64, f64) -> C64) -> [C64; PP] {
        let t = &cheb().t;
        std::array::from_fn(|i| f(t[i % P], t[i / P]))
    }

    /// Largest error on a dense grid.
    fn worst(v: &[C64; PP], f: impl Fn(f64, f64) -> C64) -> f64 {
        (0..41 * 41)
            .map(|i| {
                let (u, w) = ((i % 41) as f64 / 40.0, (i / 41) as f64 / 40.0);
                (value(v, u, w) - f(u, w)).norm()
            })
            .fold(0.0, f64::max)
    }

    #[test]
    fn polynomials_are_exact() {
        let f = |u: f64, v: f64| C64::new(u.powi(8) - 3.0 * v.powi(5) * u, v.powi(8));
        let s = sample(f);
        assert!(worst(&s, f) < 1e-6, "{}", worst(&s, f));
        assert!(tail(&sample(|_, _| C64::new(2.0, 1.0))) < 1e-12);
    }

    /// The estimate and the tests follow the true error of plane waves.
    #[test]
    fn error_estimate_is_honest() {
        for waves in [0.5, 0.8, 1.1, 1.4, 1.8, 2.5] {
            for turn in [0.0f64, 0.4, 0.785] {
                let (s, c) = turn.sin_cos();
                let k = std::f64::consts::TAU * waves;
                let f = |u: f64, v: f64| C64::from_polar(1.0, -k * (u * c + v * s) + 0.3);
                let v = sample(f);
                let true_error = worst(&v, f);
                let seen = (0..TESTS)
                    .map(|i| {
                        let [a, b] = cheb().spots[i];
                        (value(&v, a, b) - f(a, b)).norm()
                    })
                    .fold(0.0, f64::max);
                assert!(
                    true_error < 2.2 * seen + 1e-6 && seen <= true_error * 1.05 + 1e-6,
                    "{waves} λ, {turn}: true {true_error:.2e}, seen {seen:.2e}"
                );
                let t = tail(&v);
                assert!(
                    t > 0.25 * true_error - 1e-6 && t < 12.0 * true_error + 1e-6,
                    "{waves} λ, {turn}: true {true_error:.2e}, tail {t:.2e}"
                );
            }
        }
    }

    /// A wave cut by a wall, error up to the wall itself.
    #[test]
    fn gaps_are_filled_smoothly() {
        for waves in [0.7, 1.4] {
            for wall in [0.2, 0.3, 0.5, 0.72, 0.9] {
                let f = |u: f64, v: f64| {
                    let turn = std::f64::consts::TAU * waves;
                    C64::from_polar(1.0 / (1.0 + 0.4 * u), -turn * (0.8 * u + 0.6 * v))
                };
                let t = &cheb().t;
                let known = |i: usize| t[i % P] < wall;
                let gaps = (0..PP).filter(|i| !known(*i)).count();
                let more: Vec<_> = (1..)
                    .map(spread)
                    .filter(|s| s[0] < wall)
                    .map(|s| (s, f(s[0], s[1])))
                    .take(gaps.min(MORE))
                    .collect();
                let error = |more: &[([f64; 2], C64)]| {
                    let mut cut = sample(f);
                    for (i, c) in cut.iter_mut().enumerate() {
                        if !known(i) {
                            *c = C64::new(f64::NAN, 0.0);
                        }
                    }
                    fill(&mut cut, known, more);
                    (0..900)
                        .map(|i| [(i % 30) as f64 / 29.0 * wall, (i / 30) as f64 / 29.0])
                        .map(|[u, v]| (value(&cut, u, v) - f(u, v)).norm())
                        .fold(0.0, f64::max)
                };
                let (with, without) = (error(&more), error(&[]));
                println!("{waves} λ, wall at {wall}: {with:.1e}, nodes alone {without:.1e}");
                // half a tile of 1.4 λ is hard at its corners: there the tests must ask for more
                let most = if waves < 1.0 { 0.02 } else { 0.15 };
                assert!(with < most, "{waves} λ, {wall}: {with}");
                assert!(
                    with < 0.35 * without,
                    "{waves} λ, {wall}: {with}, {without}"
                );
            }
        }
    }
}
