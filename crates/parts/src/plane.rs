//! Fills a flat region with well-shaped triangles that keep the given border.
//!
//! Frontal Delaunay: points are placed so that they make even triangles with the finished ones,
//! from the border inwards (S. Rebay, J. Comput. Phys. 106, 1993), then smoothed.

use robust::{incircle, orient2d, Coord};
use spade::{ConstrainedDelaunayTriangulation, Point2, Triangulation};
use std::collections::{BinaryHeap, HashMap, VecDeque};

pub type P2 = [f64; 2];

const NONE: u32 = u32::MAX;
/// Edges aim at this part of the longest that is allowed.
pub const AIM: f64 = 0.88;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Trouble {
    TooMany,
    /// The border touches or crosses itself.
    Crossed,
}

pub struct Filled {
    /// New points, numbered after those of the border.
    pub inner: Vec<P2>,
    /// Counter-clockwise.
    pub triangles: Vec<[u32; 3]>,
    /// The groups of loops each triangle lies inside of, one bit each.
    pub inside: Vec<u8>,
}

/// Closed loops of points, by number, each with the bit of its group. Loops may share points and
/// edges but not cross between them. An odd number of loops of a group round a place is inside it.
pub struct Border {
    pub points: Vec<P2>,
    pub loops: Vec<(Vec<u32>, u8)>,
}

pub fn left(a: P2, b: P2, c: P2) -> f64 {
    let at = |p: P2| Coord { x: p[0], y: p[1] };
    orient2d(at(a), at(b), at(c))
}

fn in_circle(a: P2, b: P2, c: P2, d: P2) -> f64 {
    let at = |p: P2| Coord { x: p[0], y: p[1] };
    incircle(at(a), at(b), at(c), at(d))
}

pub fn away(a: P2, b: P2) -> f64 {
    (a[0] - b[0]).hypot(a[1] - b[1])
}

/// 1 for an equal-sided triangle, 0 for a flat one, negative for one inside out.
fn evenness(a: P2, b: P2, c: P2) -> f64 {
    let area = (b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0]);
    let sq = |p: P2, q: P2| (p[0] - q[0]).powi(2) + (p[1] - q[1]).powi(2);
    2.0 * 3f64.sqrt() * area / (sq(a, b) + sq(b, c) + sq(c, a))
}

/// A triangle in the queue, worst first.
#[derive(PartialEq)]
struct Next {
    bad: f64,
    t: u32,
    corners: [u32; 3],
}
impl Eq for Next {}
impl PartialOrd for Next {
    fn partial_cmp(&self, o: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(o))
    }
}
impl Ord for Next {
    fn cmp(&self, o: &Self) -> std::cmp::Ordering {
        self.bad.total_cmp(&o.bad).then(o.t.cmp(&self.t))
    }
}

struct Net<'a> {
    size: &'a dyn Fn(P2) -> f64,
    p: Vec<P2>,
    /// Longest edge allowed at each point.
    h: Vec<f64>,
    t: Vec<[u32; 3]>,
    /// Neighbour across the edge from corner k to k + 1.
    n: Vec<[u32; 3]>,
    /// Any one triangle at each point.
    at: Vec<u32>,
    border: usize,
    inside: Vec<u8>,
    mark: Vec<u32>,
    round: u32,
    /// Size of each triangle against the aim, kept while the front advances.
    spread: Vec<f64>,
    hole: Vec<u32>,
    rim: Vec<(u32, u32, u32)>,
}

/// Fill the regions inside the loops that `keep` picks by their groups. `size` is the longest edge
/// allowed at a place; at most `room` triangles.
pub fn fill(
    border: &Border,
    keep: &dyn Fn(u8) -> bool,
    size: &dyn Fn(P2) -> f64,
    room: usize,
) -> Result<Filled, Trouble> {
    let mut net = Net::start(border, keep, size)?;
    if net.t.len() > room {
        return Err(Trouble::TooMany);
    }
    net.advance(room)?;
    net.mend(room, false)?;
    net.calm(5);
    if net.mend(room, true)? {
        net.calm(2);
        net.mend(room, true)?;
        // Without swaps, which could make an edge longer again.
        for _ in 0..2 {
            net.smooth(&vec![true; net.p.len()]);
        }
    }
    Ok(Filled {
        inner: net.p.split_off(net.border),
        triangles: net.t,
        inside: net.inside,
    })
}

impl<'a> Net<'a> {
    fn start(
        border: &Border,
        keep: &dyn Fn(u8) -> bool,
        size: &'a dyn Fn(P2) -> f64,
    ) -> Result<Self, Trouble> {
        let mut cdt = ConstrainedDelaunayTriangulation::<Point2<f64>>::new();
        let mut handles = Vec::new();
        let p = border.points.clone();
        for q in &p {
            let one = cdt.insert(Point2::new(q[0], q[1]));
            let one = one.map_err(|_| Trouble::Crossed)?;
            if one.index() != handles.len() {
                return Err(Trouble::Crossed);
            }
            handles.push(one);
        }
        // Which groups an edge is the border of.
        let mut sides: HashMap<(usize, usize), u8> = HashMap::new();
        for (ids, group) in &border.loops {
            for (i, &a) in ids.iter().enumerate() {
                let (a, b) = (a as usize, ids[(i + 1) % ids.len()] as usize);
                let (from, to) = (handles[a], handles[b]);
                if a == b || !cdt.can_add_constraint(from, to) {
                    return Err(Trouble::Crossed);
                }
                cdt.add_constraint(from, to);
                if !cdt.exists_constraint(from, to) {
                    return Err(Trouble::Crossed);
                }
                *sides.entry((a.min(b), a.max(b))).or_default() ^= group;
            }
        }

        // From the outer face inwards: each border line changes sides.
        let across = |e: spade::handles::DirectedEdgeHandle<_, _, _, _>| {
            let (a, b) = (e.from().fix().index(), e.to().fix().index());
            sides.get(&(a.min(b), a.max(b))).copied()
        };
        let outer = cdt.outer_face().fix();
        let mut inside: Vec<Option<u8>> = vec![None; cdt.num_all_faces()];
        inside[outer.index()] = Some(0);
        let mut queue = VecDeque::new();
        for e in cdt.directed_edges() {
            if e.face().fix() == outer {
                let f = e.rev().face().fix();
                if inside[f.index()].is_none() {
                    inside[f.index()] = Some(across(e).unwrap_or(0));
                    queue.push_back(f);
                }
            }
        }
        while let Some(f) = queue.pop_front() {
            let here = inside[f.index()].unwrap_or(0);
            let Some(face) = cdt.face(f).as_inner() else {
                continue;
            };
            for e in face.adjacent_edges() {
                let g = e.rev().face().fix();
                if inside[g.index()].is_none() {
                    inside[g.index()] = Some(here ^ across(e).unwrap_or(0));
                    queue.push_back(g);
                }
            }
        }
        let groups = |f: usize| inside[f].unwrap_or(0);
        let mut number = vec![NONE; cdt.num_all_faces()];
        let mut count = 0;
        for f in cdt.inner_faces() {
            if keep(groups(f.fix().index())) {
                number[f.fix().index()] = count;
                count += 1;
            }
        }
        let mut t = Vec::new();
        let mut n = Vec::new();
        let mut own = Vec::new();
        for f in cdt.inner_faces() {
            if number[f.fix().index()] != NONE {
                let edges = f.adjacent_edges();
                t.push(edges.map(|e| e.from().fix().index() as u32));
                n.push(edges.map(|e| match across(e) {
                    Some(_) => NONE,
                    None => number[e.rev().face().fix().index()],
                }));
                own.push(groups(f.fix().index()));
            }
        }
        let h = p.iter().map(|&q| size(q)).collect();
        let mut net = Self {
            size,
            h,
            at: vec![NONE; p.len()],
            border: p.len(),
            inside: own,
            mark: vec![0; t.len()],
            round: 0,
            spread: Vec::new(),
            hole: Vec::new(),
            rim: Vec::new(),
            p,
            t,
            n,
        };
        for i in 0..net.t.len() {
            net.hang(i as u32);
            net.spread.push(net.spread(i as u32));
        }
        Ok(net)
    }

    fn hang(&mut self, t: u32) {
        for v in self.t[t as usize] {
            self.at[v as usize] = t;
        }
    }

    fn corners(&self, t: u32) -> [P2; 3] {
        self.t[t as usize].map(|i| self.p[i as usize])
    }

    /// Longest edge allowed in a triangle: the mean over its corners.
    fn allowed(&self, t: u32) -> f64 {
        let [a, b, c] = self.t[t as usize].map(|i| self.h[i as usize]);
        (a + b + c) / 3.0
    }

    /// Centre of the circle through the corners, and its radius.
    fn circle(&self, t: u32) -> (P2, f64) {
        let [a, b, c] = self.corners(t);
        let (bx, by, cx, cy) = (b[0] - a[0], b[1] - a[1], c[0] - a[0], c[1] - a[1]);
        let d = 2.0 * (bx * cy - by * cx);
        let (b2, c2) = (bx * bx + by * by, cx * cx + cy * cy);
        let (x, y) = ((cy * b2 - by * c2) / d, (bx * c2 - cx * b2) / d);
        ([a[0] + x, a[1] + y], x.hypot(y))
    }

    /// Size of a triangle against the aim, 1 if an even one is just right.
    fn spread(&self, t: u32) -> f64 {
        self.circle(t).1 * 3f64.sqrt() / (AIM * self.allowed(t))
    }

    fn next(&self, bad: f64, t: u32) -> Next {
        Next {
            bad,
            t,
            corners: self.t[t as usize],
        }
    }

    /// Put `x` in, starting the search at triangle `from`. False if there is no room for it: closer
    /// than `gap` times the aim to another point, or too close to the border.
    fn insert(&mut self, x: P2, from: u32, gap: f64) -> bool {
        let mut t = from;
        let mut steps = 0;
        'walk: loop {
            steps += 1;
            if steps > 2000 {
                return false;
            }
            let c = self.corners(t);
            for k in 0..3 {
                let k = (k + steps) % 3;
                if left(c[k], c[(k + 1) % 3], x) < 0.0 {
                    t = self.n[t as usize][k];
                    if t == NONE {
                        return false;
                    }
                    continue 'walk;
                }
            }
            break;
        }
        self.round += 1;
        let mut hole = std::mem::take(&mut self.hole);
        let mut rim = std::mem::take(&mut self.rim);
        hole.clear();
        rim.clear();
        hole.push(t);
        let done = self.fan(x, gap, &mut hole, &mut rim);
        self.hole = hole;
        self.rim = rim;
        done
    }

    fn fan(
        &mut self,
        x: P2,
        gap: f64,
        hole: &mut Vec<u32>,
        rim: &mut Vec<(u32, u32, u32)>,
    ) -> bool {
        self.mark[hole[0] as usize] = self.round;
        let mut i = 0;
        while i < hole.len() {
            let t = hole[i] as usize;
            i += 1;
            for k in 0..3 {
                let o = self.n[t][k];
                let inside = o != NONE
                    && (self.mark[o as usize] == self.round || {
                        let c = self.corners(o);
                        in_circle(c[0], c[1], c[2], x) > 0.0
                    });
                if !inside {
                    rim.push((self.t[t][k], self.t[t][(k + 1) % 3], o));
                } else if self.mark[o as usize] != self.round {
                    self.mark[o as usize] = self.round;
                    hole.push(o);
                }
            }
        }
        if rim.len() != hole.len() + 2 {
            return false;
        }
        let h = (self.size)(x);
        for &(a, b, o) in rim.iter() {
            let (pa, pb) = (self.p[a as usize], self.p[b as usize]);
            let twice = left(pa, pb, x);
            if twice <= 0.0 || away(pa, x) < gap * AIM * h.min(self.h[a as usize]) {
                return false;
            }
            let long = away(pa, pb);
            if o == NONE && twice < 0.55 * gap * long * long.min(h) {
                return false;
            }
        }
        let x_id = self.p.len() as u32;
        self.p.push(x);
        self.h.push(h);
        self.at.push(NONE);
        while hole.len() < rim.len() {
            hole.push(self.t.len() as u32);
            self.t.push([0; 3]);
            self.n.push([NONE; 3]);
            self.mark.push(0);
            self.spread.push(0.0);
            self.inside.push(self.inside[hole[0] as usize]);
        }
        for (i, &(a, b, o)) in rim.iter().enumerate() {
            let me = hole[i];
            let after = rim.iter().position(|r| r.0 == b);
            let before = rim.iter().position(|r| r.1 == a);
            let id = |j: Option<usize>| j.map_or(NONE, |j| hole[j]);
            self.t[me as usize] = [a, b, x_id];
            self.n[me as usize] = [o, id(after), id(before)];
            if o != NONE {
                let o = o as usize;
                for k in 0..3 {
                    if self.t[o][k] == b && self.t[o][(k + 1) % 3] == a {
                        self.n[o][k] = me;
                    }
                }
            }
            self.hang(me);
            self.spread[me as usize] = self.spread(me);
        }
        true
    }

    /// The triangles round a point, counter-clockwise, if it is not on the border.
    fn round(&self, v: u32, out: &mut Vec<u32>) -> bool {
        out.clear();
        let first = self.at[v as usize];
        let mut t = first;
        loop {
            out.push(t);
            let k = self.t[t as usize].iter().position(|&i| i == v);
            let Some(k) = k else { return false };
            t = self.n[t as usize][(k + 2) % 3];
            if t == NONE || out.len() > 1000 {
                return false;
            }
            if t == first {
                return true;
            }
        }
    }

    const DONE: f64 = 1.3;

    /// The edge a finished triangle or the border has in common with this one.
    fn front(&self, t: u32) -> Option<usize> {
        let mut best: Option<(f64, usize)> = None;
        for k in 0..3 {
            let o = self.n[t as usize][k];
            if o == NONE || self.spread[o as usize] <= Self::DONE {
                let c = self.corners(t);
                let long = away(c[k], c[(k + 1) % 3]);
                if best.is_none_or(|b| long < b.0) {
                    best = Some((long, k));
                }
            }
        }
        best.map(|b| b.1)
    }

    fn advance(&mut self, room: usize) -> Result<(), Trouble> {
        let mut queue = BinaryHeap::new();
        for t in 0..self.t.len() as u32 {
            let bad = self.spread[t as usize];
            if bad > Self::DONE && self.front(t).is_some() {
                queue.push(self.next(bad, t));
            }
        }
        let mut near = Vec::new();
        while let Some(top) = queue.pop() {
            let t = top.t;
            if self.t[t as usize] != top.corners {
                continue;
            }
            let Some(k) = self.front(t) else { continue };
            let c = self.corners(t);
            let (a, b) = (c[k], c[(k + 1) % 3]);
            let long = away(a, b);
            let ids = self.t[t as usize];
            let h = 0.5 * AIM * (self.h[ids[k] as usize] + self.h[ids[(k + 1) % 3] as usize]);
            let side = h.clamp(0.7 * long, 1.4 * long);
            let tall = (side * side - 0.25 * long * long).sqrt();
            let normal = [-(b[1] - a[1]) / long, (b[0] - a[0]) / long];
            let mid = [0.5 * (a[0] + b[0]), 0.5 * (a[1] + b[1])];
            // No further than the circle round the triangle, or the point would not belong to it.
            let (centre, r) = self.circle(t);
            let q = (centre[0] - mid[0]) * normal[0] + (centre[1] - mid[1]) * normal[1];
            let tall = tall.min(0.999 * (q + r));
            let x = [mid[0] + tall * normal[0], mid[1] + tall * normal[1]];
            if !self.insert(x, t, 0.65) {
                continue;
            }
            if self.t.len() > room {
                return Err(Trouble::TooMany);
            }
            let v = self.p.len() as u32 - 1;
            if !self.round(v, &mut near) {
                continue;
            }
            for &t in &near {
                let bad = self.spread[t as usize];
                if bad > Self::DONE {
                    if self.front(t).is_some() {
                        queue.push(self.next(bad, t));
                    }
                } else {
                    for o in self.n[t as usize] {
                        if o != NONE && self.spread[o as usize] > Self::DONE {
                            queue.push(self.next(self.spread[o as usize], o));
                        }
                    }
                }
            }
        }
        Ok(())
    }

    /// How far a triangle is from what is asked for; above 1 it should be split.
    fn fault(&self, t: u32, strict: bool) -> f64 {
        let ids = self.t[t as usize];
        let c = self.corners(t);
        let mut worst: f64 = 0.0;
        for k in 0..3 {
            let j = (k + 1) % 3;
            let h = 0.5 * (self.h[ids[k] as usize] + self.h[ids[j] as usize]);
            worst = worst.max(away(c[k], c[j]) / h);
        }
        if strict {
            worst * 1.0001
        } else {
            (worst * AIM / 0.95).max(self.spread(t) / 1.45)
        }
    }

    /// Split what the front has left too large. `strict`: no edge longer than allowed stays.
    /// True if there was anything to do.
    fn mend(&mut self, room: usize, strict: bool) -> Result<bool, Trouble> {
        let start = self.t.len();
        let mut queue = BinaryHeap::new();
        for t in 0..self.t.len() as u32 {
            let bad = self.fault(t, strict);
            if bad > 1.0 {
                queue.push(self.next(bad, t));
            }
        }
        let mut near = Vec::new();
        while let Some(top) = queue.pop() {
            let t = top.t;
            if self.t[t as usize] != top.corners {
                continue;
            }
            let (centre, _) = self.circle(t);
            let mut done = self.insert(centre, t, if strict { 0.5 } else { 0.6 });
            if !done && strict {
                // The middle of the longest edge always has room, unless that edge is the border.
                let c = self.corners(t);
                let long = |k: usize| away(c[k], c[(k + 1) % 3]);
                let k = (0..3).max_by(|&i, &j| long(i).total_cmp(&long(j)));
                let k = k.unwrap_or(0);
                if self.n[t as usize][k] != NONE {
                    let (a, b) = (c[k], c[(k + 1) % 3]);
                    let mid = [0.5 * (a[0] + b[0]), 0.5 * (a[1] + b[1])];
                    done = self.insert(mid, t, 0.2);
                }
            }
            if !done {
                continue;
            }
            if self.t.len() > room {
                return Err(Trouble::TooMany);
            }
            let v = self.p.len() as u32 - 1;
            if self.round(v, &mut near) {
                for &t in &near {
                    let bad = self.fault(t, strict);
                    if bad > 1.0 {
                        queue.push(self.next(bad, t));
                    }
                }
            }
        }
        Ok(self.t.len() > start)
    }

    /// Smooth and flip in turn, only where something still changes.
    fn calm(&mut self, rounds: usize) {
        let mut stir = vec![true; self.p.len()];
        for _ in 0..rounds {
            let moved = self.smooth(&stir);
            if moved.is_empty() {
                break;
            }
            stir.fill(false);
            let mut near = Vec::new();
            let mut stack = Vec::new();
            for v in moved {
                self.round(v, &mut near);
                stack.extend(&near);
                for &t in &near {
                    for i in self.t[t as usize] {
                        stir[i as usize] = true;
                    }
                }
            }
            self.flip_all(stack);
        }
    }

    /// Move each inner point towards the middle of its neighbours where that helps the worst
    /// triangle round it. Which ones moved.
    fn smooth(&mut self, stir: &[bool]) -> Vec<u32> {
        let mut near = Vec::new();
        let mut moved = Vec::new();
        let mut ring: Vec<(P2, P2, f64)> = Vec::new();
        for v in self.border as u32..self.p.len() as u32 {
            if !stir[v as usize] || !self.round(v, &mut near) {
                continue;
            }
            let old = self.p[v as usize];
            let mut sum = [0.0; 3];
            ring.clear();
            for &t in &near {
                let ids = self.t[t as usize];
                let k = ids.iter().position(|&i| i == v).unwrap_or(0);
                let (a, b) = (ids[(k + 1) % 3] as usize, ids[(k + 2) % 3] as usize);
                let h = 0.5 * (self.h[a] + self.h[v as usize]);
                ring.push((self.p[a], self.p[b], h));
                let w = 1.0 / (h * h);
                sum[0] += w * self.p[a][0];
                sum[1] += w * self.p[a][1];
                sum[2] += w;
            }
            let goal = [sum[0] / sum[2], sum[1] / sum[2]];
            let worth = |x: P2| {
                let mut worst = f64::INFINITY;
                for &(a, b, h) in &ring {
                    let over = away(a, x) / h;
                    // Too long is worse than any shape.
                    let long = if over > 1.0 { over } else { 0.0 };
                    worst = worst.min(evenness(a, b, x) - 10.0 * long);
                }
                worst
            };
            let before = worth(old);
            if before > 0.95 {
                continue;
            }
            for part in [1.0, 0.5, 0.25] {
                let x = [
                    old[0] + part * (goal[0] - old[0]),
                    old[1] + part * (goal[1] - old[1]),
                ];
                if worth(x) <= before + 1e-3 || ring.iter().any(|r| left(r.0, r.1, x) <= 0.0) {
                    continue;
                }
                // The size at the new place may be smaller.
                let h = (self.size)(x);
                let now = 0.5 * (h - self.h[v as usize]);
                if ring.iter().all(|r| away(r.0, x) <= r.2 + now) {
                    self.p[v as usize] = x;
                    self.h[v as usize] = h;
                    moved.push(v);
                    break;
                }
            }
        }
        moved
    }

    /// Back to Delaunay after points have moved.
    fn flip_all(&mut self, mut stack: Vec<u32>) {
        let mut left_over = 20 * self.t.len();
        while let Some(t) = stack.pop() {
            for k in 0..3 {
                if left_over > 0 && self.flip(t, k) {
                    left_over -= 1;
                    let o = self.n[t as usize];
                    stack.extend(o.into_iter().filter(|&o| o != NONE));
                    stack.push(t);
                    break;
                }
            }
        }
    }

    /// Swap the diagonal across edge k of t if the other one is better.
    fn flip(&mut self, t: u32, k: usize) -> bool {
        let (t, o) = (t as usize, self.n[t as usize][k]);
        if o == NONE {
            return false;
        }
        let o = o as usize;
        let (a, b, c) = (self.t[t][k], self.t[t][(k + 1) % 3], self.t[t][(k + 2) % 3]);
        let Some(j) = (0..3).find(|&j| self.t[o][j] == b && self.t[o][(j + 1) % 3] == a) else {
            return false;
        };
        let d = self.t[o][(j + 2) % 3];
        let [pa, pb, pc, pd] = [a, b, c, d].map(|i| self.p[i as usize]);
        if in_circle(pa, pb, pc, pd) <= 0.0 || left(pc, pa, pd) <= 0.0 || left(pd, pb, pc) <= 0.0 {
            return false;
        }
        let (bc, ca) = (self.n[t][(k + 1) % 3], self.n[t][(k + 2) % 3]);
        let (ad, db) = (self.n[o][(j + 1) % 3], self.n[o][(j + 2) % 3]);
        self.t[t] = [c, a, d];
        self.n[t] = [ca, ad, o as u32];
        self.t[o] = [d, b, c];
        self.n[o] = [db, bc, t as u32];
        for (far, was, now) in [(ad, o, t), (bc, t, o)] {
            if far != NONE {
                for m in &mut self.n[far as usize] {
                    if *m == was as u32 {
                        *m = now as u32;
                    }
                }
            }
        }
        self.hang(t as u32);
        self.hang(o as u32);
        true
    }
}
