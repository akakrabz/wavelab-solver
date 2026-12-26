//! How long an edge may be at each place.

use crate::curve::{Chain, Loop, Piece, TURN};
use crate::mesher::{Detail, Spot};
use crate::plane::{Trouble, AIM, P2};
use crate::{add, dot, norm, scale, sub, V3};
use std::collections::HashMap;

/// Edges at most `size` at a place or along a line, growing with the distance from it.
enum Keep {
    /// A loop at one height.
    Ring {
        ring: Loop,
        z: f64,
        size: f64,
    },
    Line {
        a: V3,
        b: V3,
        size: f64,
    },
}

pub struct Sizes {
    size: f64,
    slope: f64,
    spots: Vec<Spot>,
    lines: Vec<Keep>,
    points: Vec<(V3, f64)>,
    cells: HashMap<[i32; 3], Vec<u32>>,
    cell: f64,
    /// The board's outline and thickness. Sound and sizes go round its edge, not through it.
    plate: Option<(Loop, f64)>,
}

impl Sizes {
    pub fn new(detail: &Detail, plate: Option<(Loop, f64)>) -> Self {
        let slope = (detail.growth - 1.0).clamp(0.05, 1.0);
        Self {
            size: detail.size,
            slope,
            spots: detail.spots.clone(),
            lines: Vec::new(),
            points: Vec::new(),
            cells: HashMap::new(),
            cell: detail.size / slope,
            plate,
        }
    }

    pub fn ring(&mut self, ring: &Loop, z: f64, size: f64) {
        if size < self.size {
            let ring = ring.clone();
            self.lines.push(Keep::Ring { ring, z, size });
        }
    }

    pub fn line(&mut self, a: V3, b: V3, size: f64) {
        if size < self.size {
            self.lines.push(Keep::Line { a, b, size });
        }
    }

    pub fn point(&mut self, at: V3, size: f64) {
        if size >= self.size || self.near(at) <= size {
            return;
        }
        let reach = (self.size - size) / self.slope;
        let id = self.points.len() as u32;
        self.points.push((at, size));
        let cell = |x: f64| (x / self.cell).floor() as i32;
        let (low, high) = (at.map(|x| cell(x - reach)), at.map(|x| cell(x + reach)));
        for i in low[0]..=high[0] {
            for j in low[1]..=high[1] {
                for k in low[2]..=high[2] {
                    self.cells.entry([i, j, k]).or_default().push(id);
                }
            }
        }
    }

    /// From the points alone.
    fn near(&self, x: V3) -> f64 {
        let key = x.map(|x| (x / self.cell).floor() as i32);
        let mut h = self.size;
        for &i in self.cells.get(&key).into_iter().flatten() {
            let (at, size) = self.points[i as usize];
            h = h.min(size + self.slope * norm(sub(x, at)));
        }
        h
    }

    pub fn at(&self, x: V3) -> f64 {
        let mut h = self.near(x);
        let p = [x[0], x[1]];
        for l in &self.lines {
            match l {
                Keep::Ring { ring, z, size } => {
                    let dz = x[2] - z;
                    let to = |flat: f64| size + self.slope * flat.hypot(dz);
                    if to(ring.at_least(p)) < h {
                        h = h.min(to(ring.away(p)));
                    }
                }
                Keep::Line { a, b, size } => {
                    let d = sub(*b, *a);
                    let s = (dot(sub(x, *a), d) / dot(d, d)).clamp(0.0, 1.0);
                    let to = norm(sub(x, add(*a, scale(d, s))));
                    h = h.min(size + self.slope * to);
                }
            }
        }
        for s in &self.spots {
            let to = |d: f64| s.size + self.slope * (d - s.radius).max(0.0);
            let straight = norm(sub(x, s.at));
            if to(straight) < h {
                h = h.min(to(self.round(x, s.at, straight)));
            }
        }
        h
    }

    /// Distance over the surface, at least, if the board lies between.
    fn round(&self, x: V3, spot: V3, straight: f64) -> f64 {
        let Some((outline, t)) = &self.plate else {
            return straight;
        };
        if (x[2] > -t / 2.0) == (spot[2] > -t / 2.0) {
            return straight;
        }
        let rim = |q: V3| outline.away([q[0], q[1]]);
        straight.max(rim(x) + rim(spot) + t)
    }

    /// Nodes along a chain at height z, as arc lengths from 0 to its length, with one at each of
    /// `cuts`, which are in order. `most` bounds the count.
    pub fn along(
        &self,
        chain: &Chain,
        z: f64,
        cuts: &[f64],
        most: usize,
    ) -> Result<Vec<f64>, Trouble> {
        let mut out = vec![0.0];
        let mut start = 0.0;
        for piece in &chain.pieces {
            let end = start + piece.length();
            let mut from = start;
            let inner = cuts.iter().copied().filter(|&c| c > start && c < end);
            for to in inner.chain([end]) {
                let least = match piece {
                    Piece::Arc { radius, .. } => ((to - from) / radius / TURN - 1e-9).ceil(),
                    _ => 1.0,
                };
                let at = |s: f64| {
                    let p = piece.at(from - start + s);
                    self.at([p[0], p[1], z])
                };
                self.divide(to - from, least, &at, most, |s| out.push(from + s))?;
                if let Some(l) = out.last_mut() {
                    *l = to;
                }
                from = to;
            }
            start = end;
        }
        Ok(out)
    }

    /// Nodes on an upright line between two heights, without its ends, at most `long` apart.
    pub fn upright_nodes(
        &self,
        p: P2,
        z: [f64; 2],
        long: f64,
        most: usize,
    ) -> Result<Vec<f64>, Trouble> {
        let l = (z[1] - z[0]).abs();
        let up = (z[1] - z[0]).signum();
        let mut out = Vec::new();
        let at = |s: f64| self.at([p[0], p[1], z[0] + up * s]).min(long);
        self.divide(l, 1.0, &at, most, |s| out.push(z[0] + up * s))?;
        out.pop();
        Ok(out)
    }

    /// Cut a length into parts that are each as long as the sizes there allow: equal steps of the
    /// integral of ds/h.
    fn divide(
        &self,
        l: f64,
        least: f64,
        size: &dyn Fn(f64) -> f64,
        most: usize,
        mut put: impl FnMut(f64),
    ) -> Result<(), Trouble> {
        let mut table = vec![(0.0, 0.0)];
        let (mut s, mut sum) = (0.0, 0.0);
        let mut h = size(0.0);
        while s < l {
            let step = (0.25 * h).min(l - s);
            let step = if l - s - step < 0.05 * h { l - s } else { step };
            let next = size(s + step);
            // The smaller of the two ends keeps every part within its size.
            sum += step / (AIM * h.min(next).max(1e-3 * step));
            s = if step == l - s { l } else { s + step };
            h = next;
            table.push((s, sum));
            if table.len() > 8 * most {
                return Err(Trouble::TooMany);
            }
        }
        let n = (AIM * sum - 1e-6)
            .ceil()
            .max(sum.round())
            .max(least)
            .max(1.0) as usize;
        let mut i = 1;
        for k in 1..n {
            let want = sum * k as f64 / n as f64;
            while table[i].1 < want {
                i += 1;
            }
            let ((s0, i0), (s1, i1)) = (table[i - 1], table[i]);
            put(s0 + (s1 - s0) * (want - i0) / (i1 - i0));
        }
        put(l);
        Ok(())
    }
}
