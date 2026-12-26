//! Test matrices: first-order edge elements on a board-shaped block.
//!
//! This is the matrix a multigrid field solver such as Palace hands to its direct solver: the
//! coarsest, first-order version of the curl-curl problem, real and symmetric, `K - k^2 M`.

/// Upper triangle of a symmetric matrix, stored by rows with zero-based indices.
pub struct Matrix {
    pub n: usize,
    pub row_ptr: Vec<i32>,
    pub col_idx: Vec<i32>,
    pub values: Vec<f64>,
}

impl Matrix {
    /// `y = A x`
    pub fn mul(&self, x: &[f64]) -> Vec<f64> {
        let mut y = vec![0.0; self.n];
        for i in 0..self.n {
            let mut sum = 0.0;
            for p in self.row_ptr[i] as usize..self.row_ptr[i + 1] as usize {
                let (j, v) = (self.col_idx[p] as usize, self.values[p]);
                sum += v * x[j];
                if j != i {
                    y[j] += v * x[i];
                }
            }
            y[i] += sum;
        }
        y
    }

    /// `|b - A x| / |b|`, or infinity when `x` holds something that is not a number.
    pub fn residual(&self, x: &[f64], b: &[f64]) -> f64 {
        let (mut r, mut s) = (0.0, 0.0);
        for (ax, b) in self.mul(x).iter().zip(b) {
            r += (b - ax) * (b - ax);
            s += b * b;
        }
        let q = (r / s).sqrt();
        if q.is_finite() {
            q
        } else {
            f64::INFINITY
        }
    }
}

pub struct Problem {
    pub matrix: Matrix,
    /// Nested-dissection order: `order[new] = old`.
    pub order: Vec<usize>,
    /// How the order splits the block into independent halves.
    pub tree: Region,
}

/// One region of the block, as positions in the elimination order. The unknowns `cut..end` separate
/// the halves, which fill `start..cut` and do not touch each other.
pub struct Region {
    pub start: usize,
    pub cut: usize,
    pub end: usize,
    pub halves: Vec<Region>,
}

/// Edge directions as bit sets, x = 1, y = 2, z = 4.
const DIR: [usize; 7] = [1, 2, 4, 3, 5, 6, 7];
/// Six tetrahedra per cube, each a path along the axes from corner 000 to corner 111.
const PATHS: [[usize; 3]; 6] = [
    [0, 1, 2],
    [0, 2, 1],
    [1, 0, 2],
    [1, 2, 0],
    [2, 0, 1],
    [2, 1, 0],
];
const PAIRS: [(usize, usize); 6] = [(0, 1), (0, 2), (0, 3), (1, 2), (1, 3), (2, 3)];

type V3 = [f64; 3];
fn dot(a: V3, b: V3) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
fn cross(a: V3, b: V3) -> V3 {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

/// Curl-curl and mass matrix of one tetrahedron of a unit cube, for the edges in `PAIRS`.
fn element(path: [usize; 3]) -> ([[f64; 6]; 6], [[f64; 6]; 6]) {
    let mut g = [[0.0; 3]; 4]; // gradients of the four corner functions
    g[0][path[0]] = -1.0;
    g[1][path[0]] = 1.0;
    g[1][path[1]] = -1.0;
    g[2][path[1]] = 1.0;
    g[2][path[2]] = -1.0;
    g[3][path[2]] = 1.0;
    let vol = 1.0 / 6.0;
    let same = |a: usize, b: usize| if a == b { 2.0 } else { 1.0 };
    let (mut k, mut m) = ([[0.0; 6]; 6], [[0.0; 6]; 6]);
    for (p, &(i, j)) in PAIRS.iter().enumerate() {
        for (q, &(r, l)) in PAIRS.iter().enumerate() {
            k[p][q] = vol * 4.0 * dot(cross(g[i], g[j]), cross(g[r], g[l]));
            m[p][q] = vol / 20.0
                * (same(i, r) * dot(g[j], g[l])
                    - same(i, l) * dot(g[j], g[r])
                    - same(j, r) * dot(g[i], g[l])
                    + same(j, l) * dot(g[i], g[r]));
        }
    }
    (k, m)
}

/// A block of `8t x 8t x t` unit cubes, like a piece of circuit board.
pub fn board(t: usize, elements_per_wavelength: f64) -> Problem {
    let k = 2.0 * std::f64::consts::PI / elements_per_wavelength;
    block([8 * t, 8 * t, t], 1.0, -k * k)
}

/// `curl * K + mass * M` on a block of unit cubes.
pub fn block(cells: [usize; 3], curl: f64, mass: f64) -> Problem {
    let [nx, ny, nz] = cells;
    let node = |x: usize, y: usize, z: usize| x + (nx + 1) * (y + (ny + 1) * z);
    // number the edges that exist
    let mut id = vec![-1i32; (nx + 1) * (ny + 1) * (nz + 1) * 7];
    let mut ends: Vec<[[u16; 3]; 2]> = Vec::new();
    for z in 0..=nz {
        for y in 0..=ny {
            for x in 0..=nx {
                for (d, &b) in DIR.iter().enumerate() {
                    let (fx, fy, fz) = (x + (b & 1), y + (b >> 1 & 1), z + (b >> 2));
                    if fx <= nx && fy <= ny && fz <= nz {
                        id[node(x, y, z) * 7 + d] = ends.len() as i32;
                        ends.push([
                            [x as u16, y as u16, z as u16],
                            [fx as u16, fy as u16, fz as u16],
                        ]);
                    }
                }
            }
        }
    }
    let n = ends.len();

    let elements: Vec<_> = PATHS
        .iter()
        .map(|&path| {
            let corner = [0, 1 << path[0], 1 << path[0] | 1 << path[1], 7];
            let (k, m) = element(path);
            let edges = PAIRS.map(|(a, b)| {
                (
                    corner[a],
                    DIR.iter()
                        .position(|&d| d == corner[b] - corner[a])
                        .unwrap(),
                )
            });
            let mut e = [[0.0; 6]; 6];
            for p in 0..6 {
                for q in 0..6 {
                    e[p][q] = curl * k[p][q] + mass * m[p][q];
                }
            }
            (edges, e)
        })
        .collect();
    let each = |visit: &mut dyn FnMut(usize, usize, f64)| {
        for z in 0..nz {
            for y in 0..ny {
                for x in 0..nx {
                    for (edges, e) in &elements {
                        let g = edges.map(|(c, d)| {
                            id[node(x + (c & 1), y + (c >> 1 & 1), z + (c >> 2)) * 7 + d] as usize
                        });
                        for p in 0..6 {
                            for q in 0..6 {
                                if g[p] <= g[q] {
                                    visit(g[p], g[q], e[p][q]);
                                }
                            }
                        }
                    }
                }
            }
        }
    };
    // count, fill, then sort each row and add up repeated entries
    let mut start = vec![0usize; n + 1];
    each(&mut |i, _, _| start[i + 1] += 1);
    for i in 0..n {
        start[i + 1] += start[i];
    }
    let mut next = start.clone();
    let mut raw = vec![(0i32, 0f64); start[n]];
    each(&mut |i, j, v| {
        raw[next[i]] = (j as i32, v);
        next[i] += 1;
    });
    let (mut row_ptr, mut col_idx, mut values) = (vec![0i32], Vec::new(), Vec::new());
    for i in 0..n {
        let row = &mut raw[start[i]..start[i + 1]];
        row.sort_unstable_by_key(|e| e.0);
        let first = col_idx.len();
        for &(j, v) in row.iter() {
            if col_idx.len() > first && *col_idx.last().unwrap() == j {
                *values.last_mut().unwrap() += v;
            } else {
                col_idx.push(j);
                values.push(v);
            }
        }
        row_ptr.push(col_idx.len() as i32);
    }

    let mut all: Vec<usize> = (0..n).collect();
    let mut order = Vec::with_capacity(n);
    let tree = dissect(&mut all, &ends, [0; 3], cells.map(|c| c as u16), &mut order);
    Problem {
        matrix: Matrix {
            n,
            row_ptr,
            col_idx,
            values,
        },
        order,
        tree,
    }
}

/// Nested dissection by halving the longest side: both halves first, the cut between them last.
fn dissect(
    set: &mut [usize],
    ends: &[[[u16; 3]; 2]],
    lo: [u16; 3],
    hi: [u16; 3],
    order: &mut Vec<usize>,
) -> Region {
    let start = order.len();
    let side = |a: usize| hi[a] - lo[a];
    let a = (0..3).fold(0, |best, a| if side(a) > side(best) { a } else { best });
    if side(a) <= 1 {
        order.extend_from_slice(set);
        return Region {
            start,
            cut: start,
            end: order.len(),
            halves: vec![],
        };
    }
    let mid = (lo[a] + hi[a]) / 2;
    let part = |e: usize| {
        let (p, q) = (ends[e][0][a], ends[e][1][a]);
        if p == mid && q == mid {
            2
        } else {
            (q > mid) as u8
        }
    };
    set.sort_by_key(|&e| part(e)); // stable: keeps the numbering inside each part
    let left = set.partition_point(|&e| part(e) == 0);
    let both = set.partition_point(|&e| part(e) <= 1);
    let (mut upper, mut lower) = (hi, lo);
    upper[a] = mid;
    lower[a] = mid;
    let halves = vec![
        dissect(&mut set[..left], ends, lo, upper, order),
        dissect(&mut set[left..both], ends, lower, hi, order),
    ];
    let cut = order.len();
    order.extend_from_slice(&set[both..]);
    Region {
        start,
        cut,
        end: order.len(),
        halves,
    }
}

/// A repeatable right-hand side with entries between -1 and 1.
pub fn right_hand_side(n: usize) -> Vec<f64> {
    let mut s = 0x9e37_79b9_7f4a_7c15u64;
    (0..n)
        .map(|_| {
            s ^= s << 13;
            s ^= s >> 7;
            s ^= s << 17;
            (s >> 11) as f64 / (1u64 << 52) as f64 - 1.0
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Edge values of a constant field along x, and of a gradient field.
    fn edge_values(cells: [usize; 3], f: impl Fn([f64; 3], [f64; 3]) -> f64) -> Vec<f64> {
        let [nx, ny, nz] = cells;
        let mut out = Vec::new();
        for z in 0..=nz {
            for y in 0..=ny {
                for x in 0..=nx {
                    for b in DIR {
                        let q = [x + (b & 1), y + (b >> 1 & 1), z + (b >> 2)];
                        if q[0] <= nx && q[1] <= ny && q[2] <= nz {
                            out.push(f([x as f64, y as f64, z as f64], q.map(|v| v as f64)));
                        }
                    }
                }
            }
        }
        out
    }

    #[test]
    fn sizes_match_the_fill_pilot() {
        assert_eq!(block([32, 32, 4], 1.0, 0.0).matrix.n, 32_580);
        assert_eq!(block([16, 16, 16], 1.0, 0.0).matrix.n, 31_024);
    }

    #[test]
    fn gradients_have_no_curl() {
        let cells = [4, 3, 2];
        let k = block(cells, 1.0, 0.0).matrix;
        let phi = |p: [f64; 3]| (0.7 * p[0]).sin() + p[1] * p[2] - 0.3 * p[0] * p[2];
        let g = edge_values(cells, |p, q| phi(q) - phi(p));
        assert!(k.mul(&g).iter().all(|v| v.abs() < 1e-12));
    }

    #[test]
    fn energy_of_simple_fields_is_exact() {
        let cells = [4, 3, 2];
        // E = x-direction, constant: the integral of E^2 is the volume
        let e = edge_values(cells, |p, q| q[0] - p[0]);
        let m = block(cells, 0.0, 1.0).matrix;
        assert!((dot_n(&e, &m.mul(&e)) - 24.0).abs() < 1e-10);
        // E = (-y, x, 0) / 2 has curl (0, 0, 1): the integral of the squared curl is the volume
        let r = edge_values(cells, |p, q| (p[0] * q[1] - p[1] * q[0]) / 2.0);
        let k = block(cells, 1.0, 0.0).matrix;
        assert!((dot_n(&r, &k.mul(&r)) - 24.0).abs() < 1e-10);
    }

    fn dot_n(a: &[f64], b: &[f64]) -> f64 {
        a.iter().zip(b).map(|(a, b)| a * b).sum()
    }

    #[test]
    fn order_uses_every_unknown_once() {
        let p = block([8, 8, 3], 1.0, -0.1);
        let mut seen = vec![false; p.matrix.n];
        p.order
            .iter()
            .for_each(|&i| assert!(!std::mem::replace(&mut seen[i], true)));
        assert!(seen.iter().all(|&s| s));
    }
}
