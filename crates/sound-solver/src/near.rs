//! Pairs of triangles that are close to each other or touch: found once, integrated once in double
//! precision, used for the matrix and for given fluxes.

use crate::matrix::{Block, Shape, L};
use crate::pair::{entries, mass, Local, Pairs};
use crate::{Stop, C64};
use num_complex::Complex32;
use rayon::prelude::*;
use std::sync::Mutex;

/// What two triangles do to each other, for one direction.
type Entries = [[Complex32; 3]; 3];

/// −V + (j/k)(½ + K′) of all near pairs, tested with every hat function.
#[derive(Default)]
pub struct Near {
    /// Receiving and sending triangle.
    pub pairs: Vec<[u32; 2]>,
    sent: Vec<Entries>,
}

/// Pairs integrated between two looks at the stop signal.
const TOGETHER: usize = 32;

/// Both directions count, but every pair is in the list once.
pub fn list(shape: &Shape) -> Vec<[u32; 2]> {
    let one = |to: &Block| {
        let mut found = Vec::new();
        for from in shape.blocks.iter().filter(|b| !to.apart(b)) {
            for &t in &from.triangles {
                for (s, slot) in to.lanes.iter().enumerate() {
                    let (mask, all) = to.far(slot, &shape.panels[t as usize], from);
                    if all {
                        continue;
                    }
                    let near = to.triangles[s * L..].iter().zip(mask);
                    found.extend(
                        near.filter(|&(&r, m)| m == 0.0 && r <= t)
                            .map(|(&r, _)| [r, t]),
                    );
                }
            }
        }
        found
    };
    shape.blocks.par_iter().flat_map_iter(one).collect()
}

/// Integrate the pairs of `list` and add them to the matrix.
pub fn integrate(
    shape: &Shape,
    k: f64,
    list: &[[u32; 2]],
    columns: &[Mutex<&mut [Complex32]>],
    done: &(dyn Fn(usize) + Sync),
    stop: &Stop,
) -> Result<Near, String> {
    profiling::scope!("matrix: near pairs");
    let pairs = Pairs::new(k);
    let add = |s: u32, t: u32, e: [[C64; 3]; 3]| {
        for (j, &column) in shape.corners[t as usize].iter().enumerate() {
            let mut c = columns[column as usize]
                .lock()
                .unwrap_or_else(|e| e.into_inner());
            for (i, &row) in shape.corners[s as usize].iter().enumerate() {
                c[row as usize] += Complex32::new(e[i][j].re as f32, e[i][j].im as f32);
            }
        }
    };
    let parts: Vec<Near> = list
        .par_chunks(TOGETHER)
        .map(|part| {
            stop.check()?;
            let mut near = Near::default();
            for &[s, t] in part {
                let (p, q) = (&shape.panels[s as usize], &shape.panels[t as usize]);
                let (si, ti) = (shape.corners[s as usize], shape.corners[t as usize]);
                let (there, back) = pairs.both(p, q, si, ti);
                let mut e = entries(p, q, &there, k);
                let mut sent = send(&there, k);
                if s == t {
                    for i in 0..3 {
                        for j in 0..3 {
                            let half = 0.5 * mass(p.area, i, j);
                            e[i][j] += half;
                            sent[i][j] += C64::new(0.0, half / k);
                        }
                    }
                } else {
                    add(t, s, entries(q, p, &back, k));
                    near.push(t, s, send(&back, k));
                }
                add(s, t, e);
                near.push(s, t, sent);
            }
            done(part.len());
            Ok(near)
        })
        .collect::<Result<_, String>>()?;
    let mut all = Near::default();
    let count = parts.iter().map(|p| p.pairs.len()).sum();
    all.pairs.reserve_exact(count);
    all.sent.reserve_exact(count);
    for part in parts {
        all.pairs.extend(part.pairs);
        all.sent.extend(part.sent);
    }
    Ok(all)
}

/// −G + (j/k) ∂G/∂n_x.
fn send(l: &Local, k: f64) -> [[C64; 3]; 3] {
    std::array::from_fn(|i| {
        std::array::from_fn(|j| {
            let h = l.turned[i][j];
            C64::new(-h.im, h.re) / k - l.single[i][j]
        })
    })
}

impl Near {
    fn push(&mut self, s: u32, t: u32, e: [[C64; 3]; 3]) {
        self.pairs.push([s, t]);
        self.sent
            .push(e.map(|row| row.map(|v| Complex32::new(v.re as f32, v.im as f32))));
    }

    /// Bytes per triangle of an even mesh, about: 46 pairs.
    pub const BYTES: usize = 46 * (size_of::<[u32; 2]>() + size_of::<Entries>());

    /// Adds what one flux sends over near pairs. `out` has a number per node.
    pub fn apply(&self, shape: &Shape, flux: &[[C64; 3]], out: &mut [C64]) {
        for (&[s, t], e) in self.pairs.iter().zip(&self.sent) {
            let g = flux[t as usize];
            for (i, &row) in shape.corners[s as usize].iter().enumerate() {
                let mut sum = C64::new(0.0, 0.0);
                for (e, g) in e[i].iter().zip(g) {
                    sum += C64::new(f64::from(e.re), f64::from(e.im)) * g;
                }
                out[row as usize] += sum;
            }
        }
    }
}
