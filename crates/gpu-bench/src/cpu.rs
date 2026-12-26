//! The same factorisation on the processor: a multifrontal sparse LDL^T on all cores.
//!
//! The nested-dissection tree gives independent halves, so different cores work on different parts
//! of the block; the large dense fronts near the top are split into tiles. This is how the CPU
//! solvers that Palace can use (MUMPS, STRUMPACK, SuperLU) get their speed. Like them it works in
//! double precision. It does not reorder pivots, so check the residual.

use crate::fem::{Problem, Region};
use faer::linalg::matmul::matmul;
use faer::linalg::triangular_solve::solve_unit_lower_triangular_in_place;
use faer::{Accum, MatMut, MatRef, Par};
use rayon::prelude::*;
use std::time::Instant;

/// Regions with fewer unknowns are handled as one dense block.
const LEAF: usize = 96;
/// Columns eliminated at a time, and the tile size for updates.
const PANEL: usize = 96;
const TILE: usize = 192;

pub struct CpuRun {
    pub analysis_s: f64,
    pub factor_s: f64,
    pub solve_s: f64,
    pub residual: f64,
    pub factor_entries: f64,
    pub flops: f64,
}

pub fn threads() -> usize {
    rayon::current_num_threads()
}

/// Factor and solve; `solves` solves are timed after one that warms up.
pub fn run(problem: &Problem, b: &[f64], solves: usize) -> Result<CpuRun, String> {
    let n = problem.matrix.n;
    let clock = Instant::now();
    let columns = Columns::new(problem);
    let plan = Plan::new(&problem.tree, &columns);
    let analysis_s = clock.elapsed().as_secs_f64();
    let (factor_entries, flops) = count(&columns);

    let mut factor_s = f64::INFINITY;
    let mut factor = None;
    for _ in 0..2 {
        drop(factor.take()); // do not hold two factors at once
        let clock = Instant::now();
        let (f, _) = factorise(&plan, &columns)?;
        factor_s = factor_s.min(clock.elapsed().as_secs_f64());
        factor = Some(f);
    }
    let factor = factor.expect("the loop ran");

    let mut x = vec![0f64; n];
    let mut solve_s = 0.0;
    for i in 0..=solves {
        x.iter_mut()
            .zip(&problem.order)
            .for_each(|(x, &old)| *x = b[old]);
        let clock = Instant::now();
        forward(&plan, &factor, &mut x);
        backward(&plan, &factor, &mut x, &[]);
        if i > 0 {
            solve_s += clock.elapsed().as_secs_f64() / solves as f64;
        }
    }
    let mut out = vec![0f64; n];
    problem
        .order
        .iter()
        .zip(&x)
        .for_each(|(&old, &v)| out[old] = v);
    Ok(CpuRun {
        analysis_s,
        factor_s,
        solve_s,
        residual: problem.matrix.residual(&out, b),
        factor_entries,
        flops,
    })
}

/// Lower triangle by columns, in elimination order.
struct Columns {
    ptr: Vec<usize>,
    row: Vec<u32>,
    value: Vec<f64>,
}
impl Columns {
    fn new(problem: &Problem) -> Self {
        let a = &problem.matrix;
        let mut place = vec![0u32; a.n];
        problem
            .order
            .iter()
            .enumerate()
            .for_each(|(new, &old)| place[old] = new as u32);
        let each = |f: &mut dyn FnMut(usize, u32, f64)| {
            for i in 0..a.n {
                for p in a.row_ptr[i] as usize..a.row_ptr[i + 1] as usize {
                    let (r, c) = (place[i], place[a.col_idx[p] as usize]);
                    f(r.min(c) as usize, r.max(c), a.values[p]);
                }
            }
        };
        let mut ptr = vec![0usize; a.n + 1];
        each(&mut |c, _, _| ptr[c + 1] += 1);
        (0..a.n).for_each(|i| ptr[i + 1] += ptr[i]);
        let mut next = ptr.clone();
        let (mut row, mut value) = (vec![0u32; ptr[a.n]], vec![0f64; ptr[a.n]]);
        each(&mut |c, r, v| {
            (row[next[c]], value[next[c]]) = (r, v);
            next[c] += 1;
        });
        Self { ptr, row, value }
    }
}

/// One dense front: which unknowns it eliminates and which later ones it touches.
struct Plan {
    /// First unknown of the whole subtree.
    start: usize,
    first: usize,
    pivots: usize,
    /// All rows of the front in order; the first `pivots` are `first..first + pivots`.
    rows: Vec<u32>,
    children: Vec<Plan>,
    /// For each child: where its remaining rows sit in `rows`.
    maps: Vec<Vec<u32>>,
}
impl Plan {
    fn new(region: &Region, a: &Columns) -> Self {
        let dense = region.end - region.start <= LEAF || region.halves.is_empty();
        let children: Vec<Plan> = if dense {
            vec![]
        } else {
            region
                .halves
                .par_iter()
                .filter(|h| h.end > h.start)
                .map(|h| Self::new(h, a))
                .collect()
        };
        let (first, end) = (if dense { region.start } else { region.cut }, region.end);
        let mut rows: Vec<u32> = (first as u32..end as u32).collect();
        rows.extend(
            a.row[a.ptr[first]..a.ptr[end]]
                .iter()
                .filter(|&&r| r as usize >= end),
        );
        children
            .iter()
            .for_each(|c| rows.extend(c.rows[c.pivots..].iter().filter(|&&r| r as usize >= end)));
        rows.sort_unstable();
        rows.dedup();
        let maps = children
            .iter()
            .map(|c| {
                c.rows[c.pivots..]
                    .iter()
                    .map(|r| {
                        rows.binary_search(r)
                            .expect("a child's rows are in its parent")
                            as u32
                    })
                    .collect()
            })
            .collect();
        Self {
            start: region.start,
            first,
            pivots: end - first,
            rows,
            children,
            maps,
        }
    }
    /// Is the subtree big enough to hand to another core?
    fn split(&self) -> bool {
        self.children.len() == 2 && self.first + self.pivots - self.start > 2000
    }
}

/// `rows x pivots`, by columns: unit lower triangle below, D on the diagonal.
struct Factor {
    block: Vec<f64>,
    children: Vec<Factor>,
}

/// Factor a subtree. Also returns what it adds to the rows after its pivots, a full square by columns
/// of which only the lower triangle counts.
fn factorise(p: &Plan, a: &Columns) -> Result<(Factor, Vec<f64>), String> {
    let done: Vec<(Factor, Vec<f64>)> = if p.split() {
        let (x, y) = rayon::join(
            || factorise(&p.children[0], a),
            || factorise(&p.children[1], a),
        );
        vec![x?, y?]
    } else {
        p.children
            .iter()
            .map(|c| factorise(c, a))
            .collect::<Result<_, _>>()?
    };
    let m = p.rows.len();
    let mut front = vec![0f64; m * m];
    for c in 0..p.pivots {
        for e in a.ptr[p.first + c]..a.ptr[p.first + c + 1] {
            let r = a.row[e] as usize - p.first;
            let r = if r < p.pivots {
                r
            } else {
                p.rows
                    .binary_search(&a.row[e])
                    .expect("the plan covers the matrix")
            };
            front[c * m + r] += a.value[e];
        }
    }
    let mut children = Vec::with_capacity(done.len());
    for ((factor, update), map) in done.into_iter().zip(&p.maps) {
        let k = map.len();
        let add = |(c, column): (usize, &mut [f64])| {
            // which child column lands here, if any
            if let Ok(j) = map.binary_search(&(c as u32)) {
                for i in j..k {
                    column[map[i] as usize] += update[j * k + i];
                }
            }
        };
        if k > 1000 {
            front.par_chunks_mut(m).enumerate().for_each(add);
        } else {
            front.chunks_mut(m).enumerate().for_each(add);
        }
        children.push(factor);
    }
    eliminate(&mut front, m, p.pivots)
        .map_err(|i| format!("CPU factorisation: pivot {} is zero", p.first + i))?;
    let rest = m - p.pivots;
    let mut update = vec![0f64; rest * rest];
    update
        .par_chunks_mut(rest.max(1))
        .with_min_len(64)
        .enumerate()
        .for_each(|(j, column)| {
            let from = (p.pivots + j) * m + p.pivots;
            column[j..].copy_from_slice(&front[from + j..from + rest]);
        });
    front.truncate(m * p.pivots);
    front.shrink_to_fit();
    Ok((
        Factor {
            block: front,
            children,
        },
        update,
    ))
}

/// Eliminate the first `pivots` columns of an `m x m` lower triangle stored by columns.
fn eliminate(f: &mut [f64], m: usize, pivots: usize) -> Result<(), usize> {
    let mut scaled = Vec::new(); // L D for the rows below the panel
    for k in (0..pivots).step_by(PANEL) {
        let w = PANEL.min(pivots - k);
        let below = m - k - w;
        let (panel, trailing) = f[k * m..].split_at_mut(w * m);

        // the square on the diagonal, one column after the other
        for j in 0..w {
            for i in 0..j {
                let t = panel[i * m + k + j] * panel[i * m + k + i];
                let (left, right) = panel.split_at_mut(j * m);
                for r in j..w {
                    right[k + r] -= t * left[i * m + k + r];
                }
            }
            let d = panel[j * m + k + j];
            if d == 0.0 || !d.is_finite() {
                return Err(k + j);
            }
            for r in j + 1..w {
                panel[j * m + k + r] /= d;
            }
        }
        if below == 0 {
            continue;
        }

        // the rows below: solve X (L D)^T = A. `scaled` holds them as columns, so each core takes some.
        scaled.clear();
        scaled.resize(below * w, 0.0);
        let square: Vec<f64> = (0..w)
            .flat_map(|c| panel[c * m + k..c * m + k + w].to_vec())
            .collect();
        let l = MatRef::from_column_major_slice(&square, w, w);
        {
            let panel = &*panel;
            scaled
                .par_chunks_mut(w * 128)
                .enumerate()
                .for_each(|(chunk, rows)| {
                    let first = k + w + chunk * 128;
                    let count = rows.len() / w;
                    for (r, row) in rows.chunks_mut(w).enumerate() {
                        row.iter_mut()
                            .enumerate()
                            .for_each(|(c, v)| *v = panel[c * m + first + r]);
                    }
                    solve_unit_lower_triangular_in_place(
                        l,
                        MatMut::from_column_major_slice_mut(rows, w, count),
                        Par::Seq,
                    );
                });
        }
        panel
            .par_chunks_mut(m)
            .with_min_len(8)
            .enumerate()
            .for_each(|(c, column)| {
                let d = column[k + c];
                for r in 0..below {
                    column[k + w + r] = scaled[r * w + c] / d;
                }
            });

        // everything to the right, tile by tile: A -= L (L D)^T
        let panel = &*panel;
        let left = MatRef::from_column_major_slice(panel, m, w);
        let scaled = &scaled;
        trailing
            .par_chunks_mut(m * TILE)
            .enumerate()
            .for_each(|(t, columns)| {
                let (c0, width) = (t * TILE, columns.len() / m);
                let top = k + w + c0;
                let right =
                    MatRef::from_column_major_slice(&scaled[c0 * w..(c0 + width) * w], w, width);
                let target = MatMut::from_column_major_slice_mut(columns, m, width)
                    .subrows_mut(top, m - top);
                target
                    .par_row_chunks_mut(TILE)
                    .enumerate()
                    .for_each(|(i, tile)| {
                        let rows = tile.nrows();
                        matmul(
                            tile,
                            Accum::Add,
                            left.subrows(top + i * TILE, rows),
                            right,
                            -1.0,
                            Par::Seq,
                        );
                    });
            });
    }
    Ok(())
}

/// Forward substitution. `x` starts at the subtree's first unknown; returns what to add to later rows.
fn forward(p: &Plan, f: &Factor, x: &mut [f64]) -> Vec<f64> {
    let m = p.rows.len();
    let mut carry = vec![0f64; m];
    let (inner, own) = x.split_at_mut(p.first - p.start);
    let from_children: Vec<Vec<f64>> = if p.split() {
        let (a, b) = inner.split_at_mut(p.children[1].start - p.start);
        let (a, b) = rayon::join(
            || forward(&p.children[0], &f.children[0], a),
            || forward(&p.children[1], &f.children[1], b),
        );
        vec![a, b]
    } else {
        p.children
            .iter()
            .zip(&f.children)
            .map(|(c, f)| forward(c, f, &mut inner[c.start - p.start..]))
            .collect()
    };
    for (values, map) in from_children.iter().zip(&p.maps) {
        values
            .iter()
            .zip(map)
            .for_each(|(v, &r)| carry[r as usize] += v);
    }
    for j in 0..p.pivots {
        own[j] += carry[j];
        let (v, column) = (own[j], &f.block[j * m..(j + 1) * m]);
        carry[j + 1..]
            .iter_mut()
            .zip(&column[j + 1..])
            .for_each(|(c, l)| *c -= v * l);
    }
    carry.split_off(p.pivots)
}

/// Divide by D and substitute backwards. `later` holds the solved values of the rows after the pivots.
fn backward(p: &Plan, f: &Factor, x: &mut [f64], later: &[f64]) {
    let m = p.rows.len();
    let (inner, own) = x.split_at_mut(p.first - p.start);
    let mut all = vec![0f64; m];
    all[p.pivots..].copy_from_slice(later);
    for j in (0..p.pivots).rev() {
        let column = &f.block[j * m..(j + 1) * m];
        let sum: f64 = dot(&column[j + 1..], &all[j + 1..]);
        all[j] = own[j] / column[j] - sum;
        own[j] = all[j];
    }
    let mut jobs: Vec<Vec<f64>> = p
        .maps
        .iter()
        .map(|map| map.iter().map(|&r| all[r as usize]).collect())
        .collect();
    if p.split() {
        let (b, a) = (jobs.pop().unwrap(), jobs.pop().unwrap());
        let (xa, xb) = inner.split_at_mut(p.children[1].start - p.start);
        rayon::join(
            || backward(&p.children[0], &f.children[0], xa, &a),
            || backward(&p.children[1], &f.children[1], xb, &b),
        );
    } else {
        for ((c, f), later) in p.children.iter().zip(&f.children).zip(&jobs) {
            backward(
                c,
                f,
                &mut inner[c.start - p.start..c.first + c.pivots - p.start],
                later,
            );
        }
    }
}

/// Dot product in eight lanes, which the compiler turns into vector instructions.
fn dot(a: &[f64], b: &[f64]) -> f64 {
    let mut lanes = [0f64; 8];
    let ((a8, a_end), (b8, b_end)) = (a.as_chunks::<8>(), b.as_chunks::<8>());
    let tail: f64 = a_end.iter().zip(b_end).map(|(x, y)| x * y).sum();
    for (x, y) in a8.iter().zip(b8) {
        for i in 0..8 {
            lanes[i] += x[i] * y[i];
        }
    }
    lanes.iter().sum::<f64>() + tail
}

/// Entries in the sparse factor and floating-point operations to compute it, without the zeros that
/// the dense fronts carry along.
fn count(a: &Columns) -> (f64, f64) {
    let n = a.ptr.len() - 1;
    // rows of the lower triangle
    let mut ptr = vec![0usize; n + 1];
    a.row.iter().for_each(|&r| ptr[r as usize + 1] += 1);
    (0..n).for_each(|i| ptr[i + 1] += ptr[i]);
    let mut next = ptr.clone();
    let mut col = vec![0u32; ptr[n]];
    for c in 0..n {
        for &r in &a.row[a.ptr[c]..a.ptr[c + 1]] {
            col[next[r as usize]] = c as u32;
            next[r as usize] += 1;
        }
    }
    let none = u32::MAX;
    let (mut parent, mut mark, mut entries) = (vec![none; n], vec![none; n], vec![1u64; n]);
    for i in 0..n {
        mark[i] = i as u32;
        for &c in &col[ptr[i]..ptr[i + 1]] {
            let mut j = c as usize;
            while mark[j] != i as u32 {
                if parent[j] == none {
                    parent[j] = i as u32;
                }
                mark[j] = i as u32;
                entries[j] += 1;
                j = parent[j] as usize;
            }
        }
    }
    entries
        .iter()
        .fold((0.0, 0.0), |(e, f), &c| (e + c as f64, f + (c * c) as f64))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fem;

    #[test]
    fn solves_the_field_matrix() {
        for t in [1, 3, 4] {
            let p = fem::board(t, 20.0);
            let b = fem::right_hand_side(p.matrix.n);
            let r = run(&p, &b, 1).unwrap();
            assert!(r.residual < 1e-9, "board {t}: residual {}", r.residual);
        }
    }

    #[test]
    fn solves_a_front_wider_than_one_panel_and_tile() {
        // a cube has larger fronts than a board
        let p = fem::block([12, 12, 12], 1.0, -0.1);
        let b = fem::right_hand_side(p.matrix.n);
        let r = run(&p, &b, 1).unwrap();
        assert!(r.residual < 1e-10, "residual {}", r.residual);
    }

    #[test]
    fn factor_size_matches_the_fill_pilot() {
        // pilots/fill-in/fill_in.csv: 32 x 32 x 4 and 16 x 16 x 16, first order
        for (cells, entries) in [([32, 32, 4], 4_220_873.0), ([16, 16, 16], 6_225_611.0)] {
            assert_eq!(
                count(&Columns::new(&fem::block(cells, 1.0, -0.1))).0,
                entries
            );
        }
    }

    #[test]
    fn reports_a_singular_matrix() {
        let p = fem::block([2, 2, 2], 0.0, 0.0);
        assert!(run(&p, &vec![1.0; p.matrix.n], 1).is_err());
    }
}
