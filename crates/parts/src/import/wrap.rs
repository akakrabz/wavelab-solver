//! A closed surface round any heap of triangles.
//!
//! 1. The distance to the triangles is found on a grid.
//! 2. Air is everything a ball of radius `gap / 2` can reach from outside. Each free grid point
//!    carries a free ball as large as its distance; what none of them covers is solid. So gaps
//!    narrower than `gap` close, and the sense of the triangles does not matter.
//! 3. Dual contouring draws the border: one corner per grid cell, placed where the planes that cut
//!    the cell's edges meet, so edges stay sharp (Ju et al., "Dual contouring of Hermite data",
//!    2002). Grid points are filled up first until no two solid ones touch by a corner only: then
//!    the border is a proper closed surface.
//! 4. `remesh` makes even triangles of the wanted size.

use super::remesh;
use super::stl::Triangle;
use crate::{add, cross, dot, norm, scale, sub, Mesh, V3};
use std::collections::HashMap;

/// Most grid points: 5 bytes each for the distances and 1 for the state.
const MOST: f64 = 3e7;

const AIR: u8 = 0;
const SOLID: u8 = 1;
/// Solid only because a sheet without thickness passes near.
const SHEET: u8 = 2;

/// How to wrap.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Wrap {
    /// Edges of the result, about, metres.
    pub size: f64,
    /// Gaps and holes narrower than this are closed.
    pub gap: f64,
    /// Separate pieces smaller than this across are left out.
    pub crumbs: f64,
}

impl Wrap {
    pub fn new(size: f64) -> Self {
        Self {
            size,
            gap: 0.75 * size,
            crumbs: 0.75 * size,
        }
    }
}

struct Grid {
    n: [usize; 3],
    low: V3,
    h: f64,
}

impl Grid {
    fn id(&self, i: [usize; 3]) -> usize {
        i[0] + self.n[0] * (i[1] + self.n[1] * i[2])
    }
    fn at(&self, id: usize) -> [usize; 3] {
        let (x, y) = (id % self.n[0], id / self.n[0]);
        [x, y % self.n[1], y / self.n[1]]
    }
    fn point(&self, i: [usize; 3]) -> V3 {
        [0, 1, 2].map(|k| self.low[k] + self.h * i[k] as f64)
    }
    fn len(&self) -> usize {
        self.n.iter().product()
    }
    fn step(&self, axis: usize) -> usize {
        [1, self.n[0], self.n[0] * self.n[1]][axis]
    }
}

/// The point of a triangle next to `p` (Ericson, "Real-time collision detection", 5.1.5).
pub fn nearest(t: &Triangle, p: V3) -> V3 {
    let [a, b, c] = *t;
    let (ab, ac, ap) = (sub(b, a), sub(c, a), sub(p, a));
    let (d1, d2) = (dot(ab, ap), dot(ac, ap));
    if d1 <= 0.0 && d2 <= 0.0 {
        return a;
    }
    let bp = sub(p, b);
    let (d3, d4) = (dot(ab, bp), dot(ac, bp));
    if d3 >= 0.0 && d4 <= d3 {
        return b;
    }
    let vc = d1 * d4 - d3 * d2;
    if vc <= 0.0 && d1 >= 0.0 && d3 <= 0.0 {
        return add(a, scale(ab, d1 / (d1 - d3)));
    }
    let cp = sub(p, c);
    let (d5, d6) = (dot(ab, cp), dot(ac, cp));
    if d6 >= 0.0 && d5 <= d6 {
        return c;
    }
    let vb = d5 * d2 - d1 * d6;
    if vb <= 0.0 && d2 >= 0.0 && d6 <= 0.0 {
        return add(a, scale(ac, d2 / (d2 - d6)));
    }
    let va = d3 * d6 - d5 * d4;
    if va <= 0.0 && d4 >= d3 && d5 >= d6 {
        let w = (d4 - d3) / ((d4 - d3) + (d5 - d6));
        return add(b, scale(sub(c, b), w));
    }
    let k = 1.0 / (va + vb + vc);
    add(a, add(scale(ab, vb * k), scale(ac, vc * k)))
}

fn normal(t: &Triangle) -> V3 {
    cross(sub(t[1], t[0]), sub(t[2], t[0]))
}

/// Joins triangles that share a corner and drops the small heaps.
fn without_crumbs(t: &[Triangle], size: f64) -> Vec<Triangle> {
    let mut ids: HashMap<[i64; 3], usize> = HashMap::new();
    let mut up: Vec<usize> = Vec::new();
    fn root(up: &mut [usize], mut i: usize) -> usize {
        while up[i] != i {
            up[i] = up[up[i]];
            i = up[i];
        }
        i
    }
    let mut first = Vec::with_capacity(t.len());
    for tri in t {
        let c = tri.map(|p| {
            // corners within 1 µm are the same
            let key = p.map(|v| (v * 1e6).round() as i64);
            *ids.entry(key).or_insert_with(|| {
                up.push(up.len());
                up.len() - 1
            })
        });
        let a = root(&mut up, c[0]);
        for &o in &c[1..] {
            let b = root(&mut up, o);
            up[b] = a;
        }
        first.push(c[0]);
    }
    let mut span: HashMap<usize, (V3, V3)> = HashMap::new();
    let mut home = Vec::with_capacity(t.len());
    for (tri, &f) in t.iter().zip(&first) {
        let r = root(&mut up, f);
        home.push(r);
        let (lo, hi) = span.entry(r).or_insert((tri[0], tri[0]));
        for p in tri {
            for k in 0..3 {
                lo[k] = lo[k].min(p[k]);
                hi[k] = hi[k].max(p[k]);
            }
        }
    }
    let large = |r: &usize| span.get(r).is_some_and(|(a, b)| norm(sub(*b, *a)) >= size);
    let keep = t.iter().zip(&home).filter(|(_, r)| large(r));
    keep.map(|(t, _)| *t).collect()
}

/// Calls `f` for pieces of a triangle no longer than `long`.
fn pieces(t: Triangle, long: f64, f: &mut impl FnMut(&Triangle)) {
    let mut todo = vec![t];
    while let Some(t) = todo.pop() {
        let e = [0, 1, 2].map(|k| norm(sub(t[(k + 1) % 3], t[k])));
        let k = (0..3).max_by(|&a, &b| e[a].total_cmp(&e[b])).unwrap_or(0);
        if e[k] <= long {
            f(&t);
            continue;
        }
        let (a, b, c) = (t[k], t[(k + 1) % 3], t[(k + 2) % 3]);
        let m = scale(add(a, b), 0.5);
        todo.push([a, m, c]);
        todo.push([m, b, c]);
    }
}

/// See [`super::wrap`].
pub fn wrap(triangles: &[Triangle], how: &Wrap) -> Result<Mesh, String> {
    let size = how.size;
    if !(size.is_finite() && size > 0.0 && how.gap.is_finite() && how.gap > 0.0) {
        return Err("the edge length and the gap must be above zero".into());
    }
    let sound = |t: &&Triangle| t.iter().flatten().all(|v| v.is_finite());
    let all: Vec<Triangle> = triangles.iter().filter(sound).copied().collect();
    let kept = without_crumbs(&all, how.crumbs);
    if kept.is_empty() {
        return Err(match all.len() {
            0 => "there are no triangles to wrap".into(),
            _ => format!(
                "every piece of the model is smaller than {:.2} mm: take a smaller edge length",
                how.crumbs * 1e3
            ),
        });
    }

    let mut h = (0.25 * size).min(how.gap / 3.0);
    let (mut lo, mut hi) = (kept[0][0], kept[0][0]);
    for p in kept.iter().flatten() {
        for k in 0..3 {
            lo[k] = lo[k].min(p[k]);
            hi[k] = hi[k].max(p[k]);
        }
    }
    let count = |h: f64| -> f64 {
        let margin = how.gap + 6.0 * h;
        (0..3).map(|k| (hi[k] - lo[k] + margin) / h + 2.0).product()
    };
    while count(h) > MOST {
        h *= 1.1;
    }
    if h > 0.5 * size {
        return Err(format!(
            "the model is {:.0} mm across, too large for edges of {:.2} mm: take {:.2} mm or more",
            norm(sub(hi, lo)) * 1e3,
            size * 1e3,
            2.0 * h * 1e3
        ));
    }
    let r = (0.5 * how.gap).max(1.5 * h);
    let margin = r + 3.0 * h;
    // off the round numbers, so that flat faces do not lie on grid points
    let low = [0.41, 0.37, 0.33];
    let grid = Grid {
        n: [0, 1, 2].map(|k| ((hi[k] - lo[k] + 2.0 * margin) / h).ceil() as usize + 2),
        low: [0, 1, 2].map(|k| lo[k] - margin - low[k] * h),
        h,
    };
    let mut state = Field::new(&grid, &kept, r);
    let faces = Faces::new(&kept, 0.9 * r);
    state.sheets(&grid, 0.75 * size);
    state.fill_corners(&grid);
    let raw = state.contour(&grid, &kept, &faces)?;
    let mut mesh = remesh::even(&raw, size, h);
    if mesh.check().is_err() {
        // never seen; the raw surface is closed at least
        mesh = raw.mesh();
    }
    mesh.check()?;
    Ok(mesh)
}

struct Field {
    /// Distance to the triangles, up to a little over the ball's radius, then infinite.
    away: Vec<f32>,
    /// Below zero in air: how deep a point lies in the best free ball.
    deep: Vec<f32>,
    state: Vec<u8>,
}

impl Field {
    fn new(g: &Grid, t: &[Triangle], r: f64) -> Self {
        let h = g.h;
        let reach = r + 2.0 * h;
        let mut away = vec![f32::INFINITY; g.len()];
        for tri in t {
            pieces(*tri, 5.0 * h, &mut |p| {
                let n = normal(p);
                let long = norm(n);
                let n = if long > 0.0 {
                    scale(n, 1.0 / long)
                } else {
                    [0.0; 3]
                };
                let side = |k: usize, up: bool| {
                    let v = p.map(|c| c[k]);
                    let (a, b) = (
                        v[0].min(v[1]).min(v[2]) - reach,
                        v[0].max(v[1]).max(v[2]) + reach,
                    );
                    let q = ((if up { b } else { a }) - g.low[k]) / h;
                    (q.max(0.0) as usize).min(g.n[k] - 1)
                };
                for z in side(2, false)..=side(2, true) {
                    for y in side(1, false)..=side(1, true) {
                        for x in side(0, false)..=side(0, true) {
                            let i = [x, y, z];
                            let q = g.point(i);
                            let d = &mut away[g.id(i)];
                            let best = f64::from(*d).min(reach);
                            if dot(n, sub(q, p[0])).abs() < best {
                                let v = norm(sub(q, nearest(p, q)));
                                if v < best {
                                    *d = v as f32;
                                }
                            }
                        }
                    }
                }
            });
        }

        // air: grid points with a free ball of radius r, joined to the outside
        let free = r as f32;
        let mut reached = vec![false; g.len()];
        reached[0] = true;
        let mut todo = vec![0];
        while let Some(id) = todo.pop() {
            let i = g.at(id);
            for k in 0..3 {
                let s = g.step(k);
                let ways = [(i[k] > 0, id.wrapping_sub(s)), (i[k] + 1 < g.n[k], id + s)];
                for (ok, j) in ways {
                    if ok && !reached[j] && away[j] >= free {
                        reached[j] = true;
                        todo.push(j);
                    }
                }
            }
        }

        // balls as offsets on the grid
        let m = (reach / h).ceil() as i64;
        let mut balls: Vec<([i64; 3], f32)> = Vec::new();
        for z in -m..=m {
            for y in -m..=m {
                for x in -m..=m {
                    let d = h * ((x * x + y * y + z * z) as f64).sqrt();
                    if d <= reach {
                        balls.push(([x, y, z], d as f32));
                    }
                }
            }
        }
        let mut deep = vec![0f32; g.len()];
        let mut state = vec![SOLID; g.len()];
        let far = reach as f32;
        for id in 0..g.len() {
            if reached[id] {
                deep[id] = -away[id].min(far);
                state[id] = AIR;
                continue;
            }
            let i = g.at(id);
            let mut best = free;
            for (o, d) in &balls {
                let j = [0, 1, 2].map(|k| i[k] as i64 + o[k]);
                if (0..3).any(|k| j[k] < 0 || j[k] >= g.n[k] as i64) {
                    continue;
                }
                let j = g.id(j.map(|v| v as usize));
                if reached[j] {
                    best = best.min(d - away[j].min(far));
                }
            }
            deep[id] = best;
            if best < -1e-4 * h as f32 {
                state[id] = AIR;
            }
        }
        Self { away, deep, state }
    }

    /// Fills grid points at sheets that enclose nothing, unless they are as thin as a wire.
    fn sheets(&mut self, g: &Grid, wide: f64) {
        let near = (0.505 * g.h) as f32;
        let around = |id: usize, m: usize| {
            let i = g.at(id);
            let lo = i.map(|v| v.saturating_sub(m));
            let hi = [0, 1, 2].map(|k| (i[k] + m).min(g.n[k] - 1));
            (lo[2]..=hi[2]).flat_map(move |z| {
                (lo[1]..=hi[1]).flat_map(move |y| (lo[0]..=hi[0]).map(move |x| g.id([x, y, z])))
            })
        };
        // thick places have a grid point well inside
        let thick = |s: &Self, id: usize| {
            around(id, 2).any(|j| s.state[j] == SOLID && s.away[j] >= 0.5 * near)
        };
        let new: Vec<usize> = (0..g.len())
            .filter(|&id| self.state[id] == AIR && self.away[id] < near && !thick(self, id))
            .collect();
        for &id in &new {
            self.state[id] = SHEET;
        }
        let mut seen: HashMap<usize, ()> = HashMap::new();
        for &id in &new {
            if seen.contains_key(&id) {
                continue;
            }
            seen.insert(id, ());
            let mut heap = vec![id];
            let mut k = 0;
            while k < heap.len() {
                for j in around(heap[k], 1) {
                    if self.state[j] == SHEET && seen.insert(j, ()).is_none() {
                        heap.push(j);
                    }
                }
                k += 1;
            }
            // the middle one of its three spans tells a sheet from a wire
            let p: Vec<V3> = heap.iter().map(|&j| g.point(g.at(j))).collect();
            let mut span = [0, 1, 2].map(|k| {
                let v = || p.iter().map(|q| q[k]);
                v().fold(f64::MIN, f64::max) - v().fold(f64::MAX, f64::min)
            });
            span.sort_by(f64::total_cmp);
            if span[1] < wide {
                for j in heap {
                    self.state[j] = AIR;
                }
            }
        }
    }

    /// Solid points must touch by faces: fills until no square or cube has opposite corners only.
    fn fill_corners(&mut self, g: &Grid) {
        let cube: Vec<usize> = (0..8usize)
            .map(|c| (0..3).map(|k| (c >> k & 1) * g.step(k)).sum())
            .collect();
        let mut again: Vec<usize> = (0..g.len()).filter(|&id| self.state[id] != AIR).collect();
        while !again.is_empty() {
            let mut cells: Vec<usize> = Vec::new();
            for id in again.drain(..) {
                let i = g.at(id);
                for (c, shift) in cube.iter().enumerate() {
                    let fits = (0..3).all(|k| {
                        let back = c >> k & 1;
                        i[k] >= back && i[k] - back + 1 < g.n[k]
                    });
                    if fits {
                        cells.push(id - shift);
                    }
                }
            }
            cells.sort_unstable();
            cells.dedup();
            for cell in cells {
                while let Some(c) = self.bad(cell, &cube) {
                    self.state[cell + cube[c]] = SOLID;
                    again.push(cell + cube[c]);
                }
            }
        }
    }

    /// The corner of a cell to fill, if solid ones touch by an edge or a corner only.
    fn bad(&self, cell: usize, cube: &[usize]) -> Option<usize> {
        let full = |c: usize| self.state[cell + cube[c]] != AIR;
        let deepest = |c: &[usize]| {
            let by = |a: &&usize, b: &&usize| {
                self.deep[cell + cube[**a]].total_cmp(&self.deep[cell + cube[**b]])
            };
            c.iter().max_by(by).copied()
        };
        for k in 0..3 {
            let (u, v) = (1 << ((k + 1) % 3), 1 << ((k + 2) % 3));
            for base in [0, 1 << k] {
                let c = [base, base | u, base | u | v, base | v];
                let f = c.map(full);
                if f[0] == f[2] && f[1] == f[3] && f[0] != f[1] {
                    let empty = if f[0] { [c[1], c[3]] } else { [c[0], c[2]] };
                    return deepest(&empty);
                }
            }
        }
        let n = (0..8).filter(|&c| full(c)).count();
        for c in 0..4 {
            let same = full(c) == full(7 - c);
            if same && (n == 2 && full(c) || n == 6 && !full(c)) {
                let empty: Vec<usize> = (0..8).filter(|&c| !full(c)).collect();
                return deepest(&empty);
            }
        }
        None
    }

    /// The border between solid and air.
    fn contour(&self, g: &Grid, t: &[Triangle], faces: &Faces) -> Result<Raw, String> {
        // edges with one end in the air: share of the way from the lower end, and the plane there
        let mut cuts: HashMap<(usize, u8), Cut> = HashMap::new();
        for id in 0..g.len() {
            let i = g.at(id);
            for k in 0..3 {
                if i[k] + 1 < g.n[k] {
                    let j = id + g.step(k);
                    if (self.state[id] == AIR) != (self.state[j] == AIR) {
                        cuts.insert((id, k as u8), Cut::none());
                    }
                }
            }
        }
        if cuts.is_empty() {
            return Err("the model is too thin for this edge length: take a smaller one".into());
        }
        for tri in t {
            pieces(*tri, 40.0 * g.h, &mut |p| self.cross(g, p, &mut cuts));
        }
        let mut keys: Vec<(usize, u8)> = cuts.keys().copied().collect();
        keys.sort_unstable();
        for key in &keys {
            if let Some(c) = cuts.get_mut(key) {
                self.settle(g, *key, c);
            }
        }

        // a corner for every cell that has a cut edge
        let mut corner: HashMap<usize, u32> = HashMap::new();
        let mut raw = Raw::default();
        let mut planes: Vec<Vec<(V3, V3)>> = Vec::new();
        let mut bridged: Vec<bool> = Vec::new();
        let mut lows: Vec<usize> = Vec::new();
        for &(id, k) in &keys {
            let k = usize::from(k);
            let (u, v) = ((k + 1) % 3, (k + 2) % 3);
            let i = g.at(id);
            if i[u] == 0 || i[v] == 0 {
                return Err("the model reaches the edge of its grid".into());
            }
            let c = &cuts[&(id, k as u8)];
            let mut p = g.point(i);
            p[k] += c.share * g.h;
            let (su, sv) = (g.step(u), g.step(v));
            let sheet = self.state[id].max(self.state[id + g.step(k)]) == SHEET;
            let loose = !c.hit && !sheet;
            let ring = [id, id - su, id - su - sv, id - sv].map(|cell| {
                let n = *corner.entry(cell).or_insert_with(|| {
                    planes.push(Vec::new());
                    bridged.push(false);
                    lows.push(cell);
                    planes.len() as u32 - 1
                });
                planes[n as usize].push((p, c.normal));
                bridged[n as usize] |= loose;
                n
            });
            // seen from the air the ring runs counter-clockwise
            let ring = if self.state[id] == AIR {
                [ring[3], ring[2], ring[1], ring[0]]
            } else {
                ring
            };
            raw.quads.push(ring);
        }
        for ((planes, cell), loose) in planes.iter().zip(lows).zip(bridged) {
            let p = meet(planes, g.point(g.at(cell)), g.h);
            raw.nodes.push(if loose {
                let air = planes.iter().fold([0.0; 3], |s, p| add(s, p.1));
                faces.fit(p, air)
            } else {
                p
            });
        }
        Ok(raw)
    }

    /// Where the grid's edges pass through one triangle.
    fn cross(&self, g: &Grid, t: &Triangle, cuts: &mut HashMap<(usize, u8), Cut>) {
        let n = normal(t);
        let long = norm(n);
        if long <= 0.0 {
            return;
        }
        let n = scale(n, 1.0 / long);
        for k in 0..3 {
            if n[k].abs() < 1e-9 {
                continue;
            }
            let (u, v) = ((k + 1) % 3, (k + 2) % 3);
            let q = t.map(|p| [0, 1, 2].map(|a| (p[a] - g.low[a]) / g.h));
            let range = |a: usize| {
                let w = q.map(|p| p[a]);
                let lo = w[0].min(w[1]).min(w[2]).ceil().max(0.0) as usize;
                let hi = w[0].max(w[1]).max(w[2]).floor().max(0.0) as usize;
                lo..=hi.min(g.n[a] - 1)
            };
            let side = |a: V3, b: V3, x: f64, y: f64| {
                (b[u] - a[u]) * (y - a[v]) - (b[v] - a[v]) * (x - a[u])
            };
            let whole = side(q[0], q[1], q[2][u], q[2][v]);
            if whole.abs() < 1e-12 {
                continue;
            }
            for iu in range(u) {
                for iv in range(v) {
                    let (x, y) = (iu as f64, iv as f64);
                    let w = [
                        side(q[1], q[2], x, y) / whole,
                        side(q[2], q[0], x, y) / whole,
                        side(q[0], q[1], x, y) / whole,
                    ];
                    if w.iter().any(|&w| w < -1e-6) {
                        continue;
                    }
                    let at: f64 = (0..3).map(|c| w[c] * q[c][k]).sum();
                    let low = at.floor();
                    if low < 0.0 || low as usize + 1 >= g.n[k] {
                        continue;
                    }
                    let mut i = [0; 3];
                    (i[k], i[u], i[v]) = (low as usize, iu, iv);
                    let id = g.id(i);
                    let Some(c) = cuts.get_mut(&(id, k as u8)) else {
                        continue;
                    };
                    let share = at - low;
                    // the one next to the air counts
                    let air_low = self.state[id] == AIR;
                    let closer = if air_low {
                        share < c.share
                    } else {
                        share > c.share
                    };
                    if !c.hit || closer {
                        let out = if (n[k] > 0.0) == air_low { -1.0 } else { 1.0 };
                        *c = Cut {
                            share,
                            normal: scale(n, out),
                            hit: true,
                        };
                    }
                }
            }
        }
    }

    /// Finishes an edge: sheets get some thickness, bridged gaps the border of the free balls.
    fn settle(&self, g: &Grid, (id, k): (usize, u8), c: &mut Cut) {
        let k = usize::from(k);
        let j = id + g.step(k);
        let (air, full) = if self.state[id] == AIR {
            (id, j)
        } else {
            (j, id)
        };
        let from_air = if self.state[full] == SHEET {
            let near = 0.505 * g.h;
            let a = f64::from(self.away[air]).min(2.0 * g.h);
            let b = f64::from(self.away[full]);
            let b = if c.hit { -b } else { b };
            if !c.hit {
                c.normal = self.slope(g, &self.away, air);
            }
            ((a - near) / (a - b).max(1e-3 * g.h)).clamp(0.02, 0.98)
        } else if c.hit {
            return;
        } else {
            c.normal = scale(self.slope(g, &self.deep, air), -1.0);
            let (a, b) = (f64::from(-self.deep[air]), f64::from(self.deep[full]));
            (a.max(0.0) / (a.max(0.0) + b.max(0.0)).max(1e-3 * g.h)).clamp(0.02, 0.98)
        };
        if norm(c.normal) < 0.5 {
            c.normal = [0.0; 3];
            c.normal[k] = if air == j { 1.0 } else { -1.0 };
        }
        c.share = if air == id { from_air } else { 1.0 - from_air };
    }

    /// Unit slope of a field at a grid point.
    fn slope(&self, g: &Grid, field: &[f32], id: usize) -> V3 {
        let i = g.at(id);
        let top = (3.0 * g.h) as f32;
        let v = |j: usize| f64::from(field[j].clamp(-top, top));
        let d = [0, 1, 2].map(|k| {
            let s = g.step(k);
            let up = if i[k] + 1 < g.n[k] { id + s } else { id };
            let down = if i[k] > 0 { id - s } else { id };
            v(up) - v(down)
        });
        let n = norm(d);
        if n < 1e-3 * g.h {
            [0.0; 3]
        } else {
            scale(d, 1.0 / n)
        }
    }
}

#[derive(Clone, Copy)]
struct Cut {
    share: f64,
    normal: V3,
    hit: bool,
}

impl Cut {
    fn none() -> Self {
        Self {
            share: 0.5,
            normal: [0.0; 3],
            hit: false,
        }
    }
}

/// The given triangles by place, to put the surface into inner corners, where the ball that finds
/// the air does not reach, and level with the rims of the gaps that it bridges.
struct Faces {
    reach: f64,
    map: HashMap<[i32; 3], Vec<(Triangle, V3)>>,
}

impl Faces {
    fn new(t: &[Triangle], reach: f64) -> Self {
        let mut map: HashMap<[i32; 3], Vec<(Triangle, V3)>> = HashMap::new();
        for tri in t {
            let n = normal(tri);
            if norm(n) <= 0.0 {
                continue;
            }
            let n = scale(n, 1.0 / norm(n));
            pieces(*tri, 3.0 * reach, &mut |p| {
                let k = |f: fn(f64, f64) -> f64| {
                    [0, 1, 2].map(|a| (f(f(p[0][a], p[1][a]), p[2][a]) / reach).floor() as i32)
                };
                let (lo, hi) = (k(f64::min), k(f64::max));
                for z in lo[2]..=hi[2] {
                    for y in lo[1]..=hi[1] {
                        for x in lo[0]..=hi[0] {
                            map.entry([x, y, z]).or_default().push((*p, n));
                        }
                    }
                }
            });
        }
        Self { reach, map }
    }

    /// Moves a point to where the planes of the faces it sees nearby meet. `air` points outwards.
    fn fit(&self, p: V3, air: V3) -> V3 {
        let k = p.map(|v| (v / self.reach).floor() as i32);
        let mut near: Vec<(f64, V3, V3)> = Vec::new();
        for z in -1..=1 {
            for y in -1..=1 {
                for x in -1..=1 {
                    let faces = self.map.get(&[k[0] + x, k[1] + y, k[2] + z]);
                    for (t, n) in faces.into_iter().flatten() {
                        let q = nearest(t, p);
                        let to = sub(p, q);
                        let d = norm(to);
                        // on the face itself the outside decides which way it looks
                        let close = d < 0.02 * self.reach;
                        let c = if close { dot(*n, air) } else { dot(*n, to) / d };
                        // faces seen edge on say nothing
                        if d <= self.reach && (close || c.abs() > 0.8) {
                            near.push((d, q, scale(*n, c.signum())));
                        }
                    }
                }
            }
        }
        near.sort_by(|a, b| a.0.total_cmp(&b.0));
        let mut planes: Vec<(V3, V3)> = Vec::new();
        for (_, q, n) in near {
            // hidden behind a nearer one
            let behind = |(o, m): &(V3, V3)| dot(*m, sub(q, *o)) < -0.05 * self.reach;
            if planes.iter().any(behind) {
                continue;
            }
            // two walls that face each other: a bridged gap, not a corner
            if planes.iter().any(|(_, m)| dot(*m, n) < -0.3) {
                return p;
            }
            if !planes.iter().any(|(_, m)| dot(*m, n) > 0.97) {
                planes.push((q, n));
            }
        }
        if planes.is_empty() {
            return p;
        }
        let to = meet_near(&planes, p, 0.1);
        if norm(sub(to, p)) <= 1.1 * self.reach {
            to
        } else {
            p
        }
    }
}

/// The surface as squares, one corner per cell.
#[derive(Default)]
pub struct Raw {
    pub nodes: Vec<V3>,
    pub quads: Vec<[u32; 4]>,
}

impl Raw {
    pub fn mesh(&self) -> Mesh {
        let mut triangles = Vec::with_capacity(self.quads.len() * 2);
        for q in &self.quads {
            let p = q.map(|i| self.nodes[i as usize]);
            let bend = |a: usize| {
                let n = |i: usize, j: usize, k: usize| {
                    let n = cross(sub(p[j], p[i]), sub(p[k], p[i]));
                    scale(n, 1.0 / norm(n).max(1e-30))
                };
                let (b, c, d) = ((a + 1) % 4, (a + 2) % 4, (a + 3) % 4);
                dot(n(a, b, c), n(a, c, d))
            };
            // cut along the diagonal that bends less
            if bend(0) >= bend(1) {
                triangles.extend([[q[0], q[1], q[2]], [q[0], q[2], q[3]]]);
            } else {
                triangles.extend([[q[1], q[2], q[3]], [q[1], q[3], q[0]]]);
            }
        }
        Mesh {
            nodes: self.nodes.clone(),
            part: vec![0; triangles.len()],
            triangles,
        }
    }
}

/// The point with the least sum of squared distances to the planes, inside its cell.
fn meet(planes: &[(V3, V3)], low: V3, h: f64) -> V3 {
    let n = planes.len() as f64;
    let mid = scale(planes.iter().fold([0.0; 3], |s, p| add(s, p.0)), 1.0 / n);
    let p = meet_near(planes, mid, 0.05);
    [0, 1, 2].map(|k| p[k].clamp(low[k], low[k] + h))
}

/// The same without a cell. Only directions that the planes fix well move the point off `mid`.
fn meet_near(planes: &[(V3, V3)], mid: V3, least: f64) -> V3 {
    let mut a = [[0.0; 3]; 3];
    let mut b = [0.0; 3];
    for (p, m) in planes {
        let d = dot(*m, sub(*p, mid));
        for i in 0..3 {
            b[i] += m[i] * d;
            for j in 0..3 {
                a[i][j] += m[i] * m[j];
            }
        }
    }
    let (values, vectors) = eigen(a);
    let most = values.iter().copied().fold(0.0, f64::max);
    let mut p = mid;
    for (l, v) in values.iter().zip(vectors) {
        if *l > least * most && *l > 1e-12 {
            p = add(p, scale(v, dot(v, b) / l));
        }
    }
    p
}

/// Values and unit vectors of a symmetric matrix, by Jacobi's turns.
fn eigen(mut a: [[f64; 3]; 3]) -> ([f64; 3], [V3; 3]) {
    let mut v = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];
    for _ in 0..12 {
        for (p, q) in [(0, 1), (0, 2), (1, 2)] {
            if a[p][q].abs() < 1e-15 {
                continue;
            }
            let w = 0.5 * (a[q][q] - a[p][p]) / a[p][q];
            let t = w.signum() / (w.abs() + (w * w + 1.0).sqrt());
            let t = if w == 0.0 { 1.0 } else { t };
            let c = 1.0 / (t * t + 1.0).sqrt();
            let s = t * c;
            for row in &mut a {
                let (x, y) = (row[p], row[q]);
                (row[p], row[q]) = (c * x - s * y, s * x + c * y);
            }
            for k in 0..3 {
                let (x, y) = (a[p][k], a[q][k]);
                (a[p][k], a[q][k]) = (c * x - s * y, s * x + c * y);
                let (x, y) = (v[p][k], v[q][k]);
                (v[p][k], v[q][k]) = (c * x - s * y, s * x + c * y);
            }
        }
    }
    ([a[0][0], a[1][1], a[2][2]], v)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::f64::consts::PI;

    const MM: f64 = 1e-3;

    fn block(at: V3, size: V3) -> Vec<Triangle> {
        let c = |i: usize| {
            let s = [i & 1, i >> 1 & 1, i >> 2 & 1];
            [0, 1, 2].map(|k| (at[k] + (s[k] as f64 - 0.5) * size[k]) * MM)
        };
        let q = [
            [0, 2, 3, 1],
            [4, 5, 7, 6],
            [0, 1, 5, 4],
            [2, 6, 7, 3],
            [0, 4, 6, 2],
            [1, 3, 7, 5],
        ];
        q.iter()
            .flat_map(|q| {
                let p = q.map(c);
                [[p[0], p[1], p[2]], [p[0], p[2], p[3]]]
            })
            .collect()
    }

    fn can(at: V3, d: f64, high: f64) -> Vec<Triangle> {
        let n = 40;
        let ring = |i: usize, z: f64| {
            let a = 2.0 * PI * i as f64 / n as f64;
            let (r, z) = (0.5 * d, at[2] + z);
            [at[0] + r * a.cos(), at[1] + r * a.sin(), z].map(|v| v * MM)
        };
        let mid = |z: f64| [at[0], at[1], at[2] + z].map(|v| v * MM);
        let one = |i: usize| {
            let (a, b, c, e) = (
                ring(i, 0.0),
                ring(i + 1, 0.0),
                ring(i + 1, high),
                ring(i, high),
            );
            [[a, b, c], [a, c, e], [mid(0.0), b, a], [mid(high), e, c]]
        };
        (0..n).flat_map(one).collect()
    }

    /// Smallest angle in degrees: the worst triangle, and the mean of all.
    fn angles(m: &Mesh) -> (f64, f64) {
        let mut worst = 180.0f64;
        let mut sum = 0.0;
        for t in 0..m.triangles.len() {
            let c = m.corners(t);
            let least = (0..3).map(|k| {
                let (u, v) = (sub(c[(k + 1) % 3], c[k]), sub(c[(k + 2) % 3], c[k]));
                norm(cross(u, v)).atan2(dot(u, v)).to_degrees()
            });
            let least = least.fold(180.0, f64::min);
            worst = worst.min(least);
            sum += least;
        }
        (worst, sum / m.triangles.len() as f64)
    }

    /// Largest distance from the corners and middles of the surface to the triangles.
    fn off(m: &Mesh, t: &[Triangle]) -> f64 {
        let d = |p: V3| {
            let one = |t: &Triangle| norm(sub(p, nearest(t, p)));
            t.iter().map(one).fold(f64::MAX, f64::min)
        };
        let mids = (0..m.triangles.len()).map(|t| {
            let c = m.corners(t);
            scale(add(add(c[0], c[1]), c[2]), 1.0 / 3.0)
        });
        let all = m.nodes.iter().copied().chain(mids);
        all.map(d).fold(0.0, f64::max)
    }

    #[allow(dead_code)]
    fn worst(m: &Mesh, below: f64) {
        for t in 0..m.triangles.len() {
            let c = m.corners(t);
            let e = [0, 1, 2].map(|k| norm(sub(c[(k + 1) % 3], c[k])) / MM);
            let a = 2.0 * m.area(t) / (MM * MM) / {
                let mut e = e;
                e.sort_by(f64::total_cmp);
                e[1] * e[2]
            };
            if a.asin().to_degrees() < below {
                println!(
                    "  {:.1} deg edges {:.2?} at {:.2?}",
                    a.asin().to_degrees(),
                    e,
                    c.map(|p| p.map(|v| v / MM))
                );
            }
        }
    }

    fn report(name: &str, m: &Mesh, t: &[Triangle], volume: f64) {
        let (worst, mean) = angles(m);
        println!(
            "{name}: {} triangles, volume {:+.2} %, longest {:.2} mm, off {:.3} mm, angles {worst:.0} / {mean:.0}",
            m.triangles.len(),
            100.0 * (m.volume() / volume - 1.0),
            m.longest() / MM,
            off(m, t) / MM
        );
    }

    fn board() -> (Vec<Triangle>, f64) {
        let mut t = block([0.0, 0.0, -0.8], [40.0, 30.0, 1.6]);
        // the can reaches into the board, as pins and bodies do in real files
        t.extend(can([4.0, 2.0, -0.4], 12.5, 10.4));
        // a part that hovers 0.15 mm over the board
        t.extend(block([-12.0, -6.0, 1.15], [8.0, 6.0, 2.0]));
        let round = 0.5 * 40.0 * (2.0 * PI / 40.0).sin() * 6.25 * 6.25;
        (t, (1920.0 + round * 10.0 + 48.0 * 2.15) * MM * MM * MM)
    }

    #[test]
    fn a_heap_of_solids_becomes_one_surface() {
        let (t, volume) = board();
        let m = wrap(&t, &Wrap::new(1.5 * MM)).unwrap();
        report("board", &m, &t, volume);
        worst(&m, 20.0);
        assert!((m.volume() / volume - 1.0).abs() < 0.01);
        assert!(m.longest() < 1.35 * 1.5 * MM);
        let (worst, mean) = angles(&m);
        assert!(worst > 15.0 && mean > 42.0, "{worst} {mean}");
        assert!(off(&m, &t) < 0.25 * MM);
    }

    #[test]
    fn holes_and_wrong_sides_do_not_matter() {
        let (t, volume) = board();
        let mut bad = Vec::new();
        for (i, t) in t.iter().enumerate() {
            // every second one the wrong way round, all shrunk by 0.2 mm at their edges
            let mid = scale(add(add(t[0], t[1]), t[2]), 1.0 / 3.0);
            let t = t.map(|p| {
                let d = sub(mid, p);
                add(p, scale(d, (0.2 * MM / norm(d)).min(0.1)))
            });
            bad.push(if i % 2 == 0 { t } else { [t[0], t[2], t[1]] });
        }
        let m = wrap(&bad, &Wrap::new(1.5 * MM)).unwrap();
        report("holes", &m, &bad, volume);
        assert!((m.volume() / volume - 1.0).abs() < 0.03);
    }

    #[test]
    fn a_sheet_gets_a_thickness() {
        let t = [
            [[0.0, 0.0, 0.0], [20.0, 0.0, 3.0], [20.0, 15.0, 3.0]],
            [[0.0, 0.0, 0.0], [20.0, 15.0, 3.0], [0.0, 15.0, 0.0]],
        ];
        let t = t.map(|t| t.map(|p| p.map(|v: f64| v * MM)));
        let m = wrap(&t, &Wrap::new(2.0 * MM)).unwrap();
        let area = 15.0 * (400.0f64 + 9.0).sqrt() * MM * MM;
        let thick = m.volume() / area / MM;
        println!("sheet {} triangles, {thick:.2} mm thick", m.triangles.len());
        assert!((0.2..0.9).contains(&thick), "{thick}");
    }

    /// Triangles strewn at random: an error or a closed surface, never a panic.
    #[test]
    fn any_heap_is_closed_or_refused() {
        let mut seed = 40u64;
        let mut next = || {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            (seed % 10_000) as f64 / 10_000.0
        };
        let mut closed = 0;
        for round in 0..24 {
            let n = 1 + (next() * 60.0) as usize;
            let long = [0.5, 3.0, 20.0][round % 3];
            let t: Vec<Triangle> = (0..n)
                .map(|_| {
                    let at = [next(), next(), next()].map(|v| 20.0 * v);
                    [0, 1, 2].map(|_| at.map(|v| (v + long * (next() - 0.5)) * MM))
                })
                .collect();
            if let Ok(m) = wrap(&t, &Wrap::new(2.5 * MM)) {
                m.check().unwrap();
                closed += 1;
            }
        }
        assert!(closed >= 14, "{closed}");
    }

    #[test]
    fn nothing_and_nonsense_are_errors() {
        let w = Wrap::new(MM);
        assert!(wrap(&[], &w).is_err());
        assert!(wrap(&[[[f64::NAN; 3]; 3]], &w).is_err());
        assert!(wrap(&[[[0.0; 3]; 3]], &w).is_err());
        let huge = block([0.0; 3], [1e6, 1e6, 1e6]);
        assert!(wrap(&huge, &w).unwrap_err().contains("too large"));
        assert!(wrap(&huge, &Wrap::new(0.0)).is_err());
    }
}
