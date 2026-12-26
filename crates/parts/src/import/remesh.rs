//! Even triangles on a given closed surface, sharp edges kept: long edges are split, short ones
//! closed, badly placed ones turned, and corners slide on the surface (after Botsch and Kobbelt,
//! "A remeshing approach to multiresolution modeling", 2004). Every step keeps the surface closed.

use super::wrap::{nearest, Raw};
use crate::{add, cross, dot, norm, scale, sub, Mesh, V3};
use std::hash::{BuildHasherDefault, Hasher};

type HashMap<K, V> = std::collections::HashMap<K, V, BuildHasherDefault<Mix>>;
type HashSet<K> = std::collections::HashSet<K, BuildHasherDefault<Mix>>;

/// A quick hash for small whole numbers; nobody chooses the keys to do harm here.
#[derive(Default)]
struct Mix(u64);

impl Hasher for Mix {
    fn write(&mut self, bytes: &[u8]) {
        for c in bytes.chunks(4) {
            let mut b = [0; 4];
            b[..c.len()].copy_from_slice(c);
            self.write_u32(u32::from_le_bytes(b));
        }
    }
    fn write_u32(&mut self, v: u32) {
        self.0 = (self.0.rotate_left(5) ^ u64::from(v)).wrapping_mul(0x517c_c1b7_2722_0a95);
    }
    fn write_i32(&mut self, v: i32) {
        self.write_u32(v as u32);
    }
    fn write_usize(&mut self, v: usize) {
        self.write_u32(v as u32);
    }
    fn finish(&self) -> u64 {
        self.0 ^ self.0 >> 29
    }
}

const DEAD: u32 = u32::MAX;
/// Faces that meet at more than this make a sharp edge (cosine of 35°).
const SHARP: f64 = 0.82;

fn pair(a: u32, b: u32) -> (u32, u32) {
    (a.min(b), a.max(b))
}

fn spin(a: V3, b: V3, c: V3) -> V3 {
    cross(sub(b, a), sub(c, a))
}

fn unit(v: V3) -> V3 {
    scale(v, 1.0 / norm(v).max(1e-300))
}

/// Sine of the smallest angle, near enough: 0 flat, 0.87 even.
fn shape(a: V3, b: V3, c: V3) -> f64 {
    let e = [norm(sub(b, a)), norm(sub(c, b)), norm(sub(a, c))];
    let twice = norm(spin(a, b, c));
    // sine at the corner opposite to the shortest side
    let mut e = e;
    e.sort_by(f64::total_cmp);
    twice / (e[1] * e[2]).max(1e-300)
}

/// The first surface, to slide on.
struct Ground {
    cell: f64,
    p: Vec<V3>,
    t: Vec<[u32; 3]>,
    faces: HashMap<[i32; 3], Vec<u32>>,
    lines: HashMap<[i32; 3], Vec<(u32, u32)>>,
}

impl Ground {
    fn empty(cell: f64) -> Self {
        Self {
            cell,
            p: Vec::new(),
            t: Vec::new(),
            faces: HashMap::default(),
            lines: HashMap::default(),
        }
    }

    fn key(&self, p: V3) -> [i32; 3] {
        p.map(|v| (v / self.cell).floor() as i32)
    }

    fn cells(&self, pts: &[V3]) -> Vec<[i32; 3]> {
        let k: Vec<[i32; 3]> = pts.iter().map(|&p| self.key(p)).collect();
        let lo = [0, 1, 2].map(|a| k.iter().map(|k| k[a]).min().unwrap_or(0));
        let hi = [0, 1, 2].map(|a| k.iter().map(|k| k[a]).max().unwrap_or(0));
        let mut out = Vec::new();
        for z in lo[2]..=hi[2] {
            for y in lo[1]..=hi[1] {
                for x in lo[0]..=hi[0] {
                    out.push([x, y, z]);
                }
            }
        }
        out
    }

    fn near<T: Copy>(&self, map: &HashMap<[i32; 3], Vec<T>>, p: V3, m: i32) -> Vec<T> {
        let k = self.key(p);
        let mut out = Vec::new();
        for z in -m..=m {
            for y in -m..=m {
                for x in -m..=m {
                    let at = [k[0] + x, k[1] + y, k[2] + z];
                    out.extend(map.get(&at).into_iter().flatten().copied());
                }
            }
        }
        out
    }

    /// The next point of the surface whose side looks about the same way as `n`.
    fn face(&self, p: V3, n: V3) -> Option<V3> {
        for m in [1, 2] {
            let mut best: Option<(f64, V3)> = None;
            for t in self.near(&self.faces, p, m) {
                let c = self.t[t as usize].map(|i| self.p[i as usize]);
                if dot(spin(c[0], c[1], c[2]), n) <= 0.0 {
                    continue;
                }
                let q = nearest(&c, p);
                let d = norm(sub(p, q));
                if best.is_none_or(|b| d < b.0) {
                    best = Some((d, q));
                }
            }
            // nothing in a further cell can be nearer than one cell
            if let Some((d, q)) = best {
                if d <= self.cell * f64::from(m) || m == 2 {
                    return Some(q);
                }
            }
        }
        None
    }

    fn line(&self, p: V3) -> Option<V3> {
        let mut best: Option<(f64, V3)> = None;
        for (a, b) in self.near(&self.lines, p, 1) {
            let (a, b) = (self.p[a as usize], self.p[b as usize]);
            let d = sub(b, a);
            let t = (dot(sub(p, a), d) / dot(d, d).max(1e-300)).clamp(0.0, 1.0);
            let q = add(a, scale(d, t));
            let d = norm(sub(p, q));
            if best.is_none_or(|b| d < b.0) {
                best = Some((d, q));
            }
        }
        best.map(|b| b.1)
    }
}

struct Net {
    p: Vec<V3>,
    t: Vec<[u32; 3]>,
    /// Triangles at each corner.
    of: Vec<Vec<u32>>,
    sharp: HashSet<(u32, u32)>,
    /// Sharp edges at each corner; 0 free, 2 on a line, more or `FIXED`: stays.
    lines: Vec<u8>,
    ground: Ground,
    long: f64,
    short: f64,
}

const FIXED: u8 = 100;

pub fn even(raw: &Raw, size: f64, h: f64) -> Mesh {
    let mesh = raw.mesh();
    let mut net = Net::new(mesh, size, h);
    for round in 0..8 {
        if round > 0 {
            net.split(1.0);
        }
        net.close(round == 0);
        net.turn(false);
        net.slide();
    }
    net.clean();
    net.mesh()
}

impl Net {
    fn new(m: Mesh, size: f64, h: f64) -> Self {
        let mut of = vec![Vec::new(); m.nodes.len()];
        for (i, t) in m.triangles.iter().enumerate() {
            for &v in t {
                of[v as usize].push(i as u32);
            }
        }
        // edges end up between 0.72 and 1.2 times the wanted size
        let mean = 0.9 * size;
        let mut net = Net {
            lines: vec![0; m.nodes.len()],
            p: m.nodes,
            t: m.triangles,
            of,
            sharp: HashSet::default(),
            ground: Ground::empty(2.0 * h),
            long: mean * 4.0 / 3.0,
            short: mean * 4.0 / 5.0,
        };
        for _ in 0..3 {
            net.weld(0.2 * h);
            net.turn(true);
        }
        net.find_lines(size, h);
        net
    }

    /// Joins corners that lie almost on each other.
    fn weld(&mut self, short: f64) {
        for (_, a, b) in self.edges() {
            if self.length((a, b)) < short && self.joined(a, b).is_some() {
                let mid = scale(add(self.at(a), self.at(b)), 0.5);
                self.merge(a, b, mid);
            }
        }
    }

    /// Takes the surface as it is for the ground, with its sharp edges.
    fn find_lines(&mut self, size: f64, h: f64) {
        let mut ground = Ground::empty(2.0 * h);
        ground.p = self.p.clone();
        ground.t = self.t.iter().filter(|t| t[0] != DEAD).copied().collect();
        let mut sides: HashMap<(u32, u32), Vec<V3>> = HashMap::default();
        for (i, t) in ground.t.iter().enumerate() {
            let c = t.map(|i| self.at(i));
            for k in ground.cells(&c) {
                ground.faces.entry(k).or_default().push(i as u32);
            }
            // slivers have no direction worth the name
            if shape(c[0], c[1], c[2]) > 0.02 {
                let n = unit(spin(c[0], c[1], c[2]));
                for k in 0..3 {
                    let e = sides.entry(pair(t[k], t[(k + 1) % 3])).or_default();
                    e.push(n);
                }
            }
        }
        let bent = |n: &Vec<V3>| n.len() == 2 && dot(n[0], n[1]) < SHARP;
        let sharp = sides.iter().filter(|(_, n)| bent(n)).map(|(e, _)| *e);
        self.sharp = clean_lines(sharp.collect(), &self.p, size, h);
        for &(a, b) in &self.sharp {
            for k in ground.cells(&[self.at(a), self.at(b)]) {
                ground.lines.entry(k).or_default().push((a, b));
            }
        }
        self.lines = corners(&self.sharp, &self.p, h);
        self.ground = ground;
    }

    fn at(&self, i: u32) -> V3 {
        self.p[i as usize]
    }

    fn corners(&self, t: u32) -> [V3; 3] {
        self.t[t as usize].map(|i| self.at(i))
    }

    fn length(&self, e: (u32, u32)) -> f64 {
        norm(sub(self.at(e.0), self.at(e.1)))
    }

    fn edges(&self) -> Vec<(f64, u32, u32)> {
        let mut out = Vec::new();
        for t in self.t.iter().filter(|t| t[0] != DEAD) {
            for k in 0..3 {
                let (a, b) = (t[k], t[(k + 1) % 3]);
                if a < b {
                    out.push((self.length((a, b)), a, b));
                }
            }
        }
        out
    }

    /// The corners next to one, each once, in order of their number.
    fn around(&self, a: u32) -> Vec<u32> {
        let all = self.of[a as usize].iter().flat_map(|&t| self.t[t as usize]);
        let mut out: Vec<u32> = all.filter(|&v| v != a).collect();
        out.sort_unstable();
        out.dedup();
        out
    }

    fn linked(&self, a: u32, b: u32) -> bool {
        let mut all = self.of[a as usize].iter();
        all.any(|&t| self.t[t as usize].contains(&b))
    }

    /// The two triangles at an edge and the corner opposite in each.
    fn beside(&self, a: u32, b: u32) -> Option<[(u32, u32); 2]> {
        let mut out = [(DEAD, DEAD); 2];
        let mut n = 0;
        for &t in &self.of[a as usize] {
            let c = self.t[t as usize];
            if c.contains(&b) {
                if n == 2 {
                    return None;
                }
                out[n] = (t, c.into_iter().find(|&v| v != a && v != b)?);
                n += 1;
            }
        }
        (n == 2).then_some(out)
    }

    /// Halves edges longer than `over` times the limit.
    fn split(&mut self, over: f64) {
        let mut todo = self.edges();
        todo.retain(|e| e.0 > over * self.long);
        todo.sort_by(|a, b| b.0.total_cmp(&a.0));
        while let Some((_, a, b)) = todo.pop() {
            if self.length((a, b)) <= over * self.long {
                continue;
            }
            let Some(two) = self.beside(a, b) else {
                continue;
            };
            let m = self.p.len() as u32;
            let mut mid = scale(add(self.at(a), self.at(b)), 0.5);
            let on_line = self.sharp.remove(&pair(a, b));
            if on_line {
                mid = self
                    .ground
                    .line(mid)
                    .filter(|q| self.fair(*q, mid))
                    .unwrap_or(mid);
                self.sharp.extend([pair(a, m), pair(m, b)]);
            } else {
                let n = add(unit(self.spin(two[0].0)), unit(self.spin(two[1].0)));
                let q = self.ground.face(mid, n);
                mid = q.filter(|q| self.fair(*q, mid)).unwrap_or(mid);
            }
            self.p.push(mid);
            self.of.push(Vec::new());
            self.lines.push(if on_line { 2 } else { 0 });
            for (t, c) in two {
                // (a, b, c) becomes (a, m, c) and (m, b, c)
                let new = self.t.len() as u32;
                let old = self.t[t as usize];
                self.t[t as usize] = old.map(|v| if v == b { m } else { v });
                self.t.push(old.map(|v| if v == a { m } else { v }));
                self.of[m as usize].extend([t, new]);
                let list = &mut self.of[b as usize];
                list.retain(|&x| x != t);
                list.push(new);
                self.of[c as usize].push(new);
            }
        }
    }

    /// A step to the surface that is not a jump to another part of it.
    fn fair(&self, q: V3, p: V3) -> bool {
        norm(sub(q, p)) < 0.35 * self.long
    }

    fn spin(&self, t: u32) -> V3 {
        let c = self.corners(t);
        spin(c[0], c[1], c[2])
    }

    /// Whether the triangles in `list` stay the right way round and sound if `v` goes to `to`.
    fn holds(&self, list: &[u32], v: u32, to: V3, without: u32, limit: f64, thin: f64) -> bool {
        list.iter().all(|&t| {
            let c = self.t[t as usize];
            if c.contains(&without) {
                return true;
            }
            let old = c.map(|i| self.at(i));
            let new = c.map(|i| if i == v { to } else { self.at(i) });
            let (a, b) = (spin(old[0], old[1], old[2]), spin(new[0], new[1], new[2]));
            let (s, w) = (shape(old[0], old[1], old[2]), shape(new[0], new[1], new[2]));
            // a flat old one has no say in the direction
            (s < 0.02 || dot(unit(a), unit(b)) > limit) && (w > thin || w > s)
        })
    }

    /// `rough` skips the search for the best place, which the later rounds make up for.
    fn close(&mut self, rough: bool) {
        for _ in 0..12 {
            let mut todo = self.edges();
            todo.retain(|e| e.0 < self.short);
            todo.sort_by(|a, b| {
                (a.0, a.1, a.2)
                    .partial_cmp(&(b.0, b.1, b.2))
                    .unwrap_or(std::cmp::Ordering::Equal)
            });
            let mut done = 0;
            for (_, a, b) in todo {
                if self.of[a as usize].is_empty() || self.of[b as usize].is_empty() {
                    continue;
                }
                if self.length((a, b)) < self.short
                    && (self.shut(a, b, 1.0, rough) || self.shut(b, a, 1.0, rough))
                {
                    done += 1;
                }
            }
            if done == 0 {
                break;
            }
        }
    }

    /// Moves `a` into `b` if the surface allows it.
    fn shut(&mut self, a: u32, b: u32, reach: f64, rough: bool) -> bool {
        let (la, lb) = (self.lines[a as usize], self.lines[b as usize]);
        let sharp = self.sharp.contains(&pair(a, b));
        if la > 2 || la == 1 || (la == 2 && !sharp) {
            return false;
        }
        let Some(sides) = self.joined(a, b) else {
            return false;
        };
        let (na, nb) = (self.around(a), self.around(b));
        if la == 2 && sides.iter().any(|&s| self.sharp.contains(&pair(a, s))) {
            return false;
        }
        let mid = scale(add(self.at(a), self.at(b)), 0.5);
        let to = match (la, lb) {
            _ if rough => None,
            (0, 0) => {
                let n = self.of[a as usize].iter().map(|&t| self.spin(t));
                let n = n.fold([0.0; 3], add);
                self.ground.face(mid, n).filter(|q| self.fair(*q, mid))
            }
            (2, 2) => self.ground.line(mid).filter(|q| self.fair(*q, mid)),
            _ => None,
        };
        let mut goals = vec![self.at(b)];
        goals.splice(0..0, to);
        let far = |v: &[u32], q: V3| {
            v.iter()
                .any(|&v| v != a && v != b && norm(sub(self.at(v), q)) > reach * self.long)
        };
        let fits = |q: &V3| {
            let moves = *q != self.at(b);
            !far(&na, *q)
                && (!moves || !far(&nb, *q))
                && self.holds(&self.of[a as usize], a, *q, b, 0.7, 0.12)
                && (!moves || self.holds(&self.of[b as usize], b, *q, a, 0.7, 0.12))
        };
        let Some(to) = goals.into_iter().find(fits) else {
            return false;
        };
        self.sharp.remove(&pair(a, b));
        if la == 2 {
            for v in na {
                if self.sharp.remove(&pair(a, v)) {
                    self.sharp.insert(pair(b, v));
                }
            }
        }
        self.merge(a, b, to);
        true
    }

    /// Corners between only three triangles make slivers and stop others from closing: where they
    /// stand out little, one triangle takes the place of the three.
    fn drop_threes(&mut self) -> bool {
        let mut done = false;
        for v in 0..self.p.len() as u32 {
            let list = self.of[v as usize].clone();
            let [t, u, w] = list[..] else { continue };
            // the ring round v in the order of its triangles
            let next = |t: u32| {
                let c = self.t[t as usize];
                let k = c.iter().position(|&x| x == v).unwrap_or(0);
                (c[(k + 1) % 3], c[(k + 2) % 3])
            };
            let (a, b) = next(t);
            let on = if next(u).0 == b { next(u) } else { next(w) };
            let c = on.1;
            if on.0 != b || c == a || [a, b, c].iter().any(|&x| self.of[x as usize].len() < 5) {
                continue;
            }
            let p = [a, b, c].map(|i| self.at(i));
            let n = spin(p[0], p[1], p[2]);
            let high = dot(sub(self.at(v), p[0]), unit(n)).abs();
            let old = add(add(self.spin(t), self.spin(u)), self.spin(w));
            // no triangle with these corners may be there already
            let there = self.of[a as usize].iter().any(|&t| {
                let c0 = self.t[t as usize];
                c0.contains(&b) && c0.contains(&c)
            });
            let fair = shape(p[0], p[1], p[2]) > 0.12;
            if there || !fair || high > 0.12 * self.long || dot(n, old) <= 0.0 {
                continue;
            }
            self.t[t as usize] = [a, b, c];
            for x in [u, w] {
                self.t[x as usize] = [DEAD; 3];
            }
            for x in [a, b, c] {
                self.of[x as usize].retain(|k| !list.contains(k));
                self.of[x as usize].push(t);
                self.sharp.remove(&pair(x, v));
            }
            self.of[v as usize].clear();
            self.recount(&[a, b, c]);
            done = true;
        }
        done
    }

    /// Flat triangles whose corner lies almost on the side opposite: that side turns to the corner,
    /// sharp or not, since hardly anything moves.
    fn cut_caps(&mut self) -> bool {
        let mut done = false;
        for t in 0..self.t.len() {
            let tri = self.t[t];
            if tri[0] == DEAD {
                continue;
            }
            let p = tri.map(|i| self.at(i));
            let side = [0, 1, 2].map(|k| norm(sub(p[(k + 1) % 3], p[k])));
            let k = (0..3)
                .max_by(|&i, &j| side[i].total_cmp(&side[j]))
                .unwrap_or(0);
            let (a, b, c) = (tri[k], tri[(k + 1) % 3], tri[(k + 2) % 3]);
            let high = norm(spin(p[0], p[1], p[2])) / side[k].max(1e-300);
            let least = side[(k + 1) % 3].min(side[(k + 2) % 3]);
            // a needle with one very short side closes that side instead
            if high > 0.12 * side[k] || high > 0.1 * self.long || least < 0.2 * side[k] {
                continue;
            }
            let Some(two) = self.beside(a, b) else {
                continue;
            };
            let Some(&(u, d)) = two.iter().find(|x| x.0 != t as u32) else {
                continue;
            };
            if c == d || self.linked(c, d) || self.of[a as usize].len() < 4 {
                continue;
            }
            if self.of[b as usize].len() < 4 {
                continue;
            }
            let [pa, pb, pc, pd] = [a, b, c, d].map(|v| self.at(v));
            let old = unit(spin(pb, pa, pd));
            let new = [(pa, pd, pc), (pd, pb, pc)];
            let better = shape(p[0], p[1], p[2]).min(shape(pb, pa, pd));
            if new
                .iter()
                .any(|n| dot(unit(spin(n.0, n.1, n.2)), old) < 0.8 || shape(n.0, n.1, n.2) < better)
            {
                continue;
            }
            if self.sharp.remove(&pair(a, b)) {
                self.sharp.extend([pair(a, c), pair(c, b)]);
            }
            self.t[t] = [a, d, c];
            self.t[u as usize] = [d, b, c];
            self.of[a as usize].retain(|&x| x != u);
            self.of[b as usize].retain(|&x| x != t as u32);
            self.of[c as usize].push(u);
            self.of[d as usize].push(t as u32);
            self.recount(&[a, b, c]);
            done = true;
        }
        done
    }

    /// Counts the sharp edges at some corners again. A fixed corner stays one while a line ends or
    /// branches there.
    fn recount(&mut self, corners: &[u32]) {
        for &v in corners {
            let list = self.around(v);
            let n = list.iter().filter(|&&w| self.sharp.contains(&pair(v, w)));
            let old = &mut self.lines[v as usize];
            *old = match n.count() {
                0 => 0,
                2 if *old != FIXED => 2,
                _ => FIXED,
            };
        }
    }

    /// Closes a very short edge between corners that should stay: they are doubled ones.
    fn force(&mut self, a: u32, b: u32) -> bool {
        if self.length((a, b)) > 0.3 * self.long || self.joined(a, b).is_none() {
            return false;
        }
        let to = self.at(b);
        let near = self.around(a);
        let far = |v: &u32| norm(sub(self.at(*v), to)) > 1.12 * self.long;
        let tiny = self.length((a, b)) < 0.1 * self.long;
        let (limit, thin) = if tiny { (0.0, 0.05) } else { (0.5, 0.12) };
        if near.iter().any(far) || !self.holds(&self.of[a as usize], a, to, b, limit, thin) {
            return false;
        }
        self.sharp.remove(&pair(a, b));
        for &v in &near {
            if v != b && self.sharp.remove(&pair(a, v)) {
                self.sharp.insert(pair(b, v));
            }
        }
        self.merge(a, b, to);
        // the pair is one corner now, which may be a plain place on a line
        self.lines[b as usize] = 0;
        self.recount(&near);
        true
    }

    /// The corners opposite to an edge, if closing it leaves a proper surface: its ends must have
    /// no other corner in common.
    fn joined(&self, a: u32, b: u32) -> Option<[u32; 2]> {
        let two = self.beside(a, b)?;
        let nb = self.around(b);
        let mut both = self.around(a);
        both.retain(|v| nb.binary_search(v).is_ok());
        let sides = [two[0].1, two[1].1];
        let plain = both.len() == 2 && sides.iter().all(|s| both.contains(s));
        // a corner between three triangles would be left with two
        let enough = sides.iter().all(|&s| self.of[s as usize].len() > 3);
        (plain && enough).then_some(sides)
    }

    /// Puts `a` and `b` together at `to`; the two triangles between them go.
    fn merge(&mut self, a: u32, b: u32, to: V3) {
        self.p[b as usize] = to;
        for t in std::mem::take(&mut self.of[a as usize]) {
            let c = self.t[t as usize];
            if c.contains(&b) {
                for v in c {
                    if v != a {
                        self.of[v as usize].retain(|&x| x != t);
                    }
                }
                self.t[t as usize] = [DEAD; 3];
            } else {
                self.t[t as usize] = c.map(|v| if v == a { b } else { v });
                self.of[b as usize].push(t);
            }
        }
    }

    /// Closes the shortest side of slivers, a little longer edges allowed.
    fn clean(&mut self) {
        for _ in 0..10 {
            self.turn(false);
            let mut done = self.drop_threes() | self.cut_caps();
            for t in 0..self.t.len() {
                let c = self.t[t];
                if c[0] == DEAD {
                    continue;
                }
                let [p, q, r] = c.map(|i| self.at(i));
                if shape(p, q, r) > 0.45 {
                    continue;
                }
                let k = (0..3)
                    .min_by(|&i, &j| {
                        let l = |k: usize| self.length((c[k], c[(k + 1) % 3]));
                        l(i).total_cmp(&l(j))
                    })
                    .unwrap_or(0);
                let (a, b) = (c[k], c[(k + 1) % 3]);
                done |= self.shut(a, b, 1.12, false)
                    || self.shut(b, a, 1.12, false)
                    || self.force(a, b)
                    || self.force(b, a);
            }
            self.slide();
            if !done {
                break;
            }
        }
        // sliding may have stretched some
        self.split(1.1);
        self.turn(false);
    }

    /// Turns edges so that the smaller angles grow.
    fn turn(&mut self, flat_only: bool) {
        for _ in 0..4 {
            let mut done = 0;
            for (_, a, b) in self.edges() {
                if self.sharp.contains(&pair(a, b)) {
                    continue;
                }
                let Some([(s, c), (t, d)]) = self.beside(a, b) else {
                    continue;
                };
                if c == d {
                    continue;
                }
                // s runs a → b → c; if not, the names swap
                let tri = self.t[s as usize];
                let k = tri.iter().position(|&v| v == a).unwrap_or(0);
                let (a, b) = if tri[(k + 1) % 3] == b {
                    (a, b)
                } else {
                    (b, a)
                };
                let [pa, pb, pc, pd] = [a, b, c, d].map(|v| self.at(v));
                let old = shape(pa, pb, pc).min(shape(pb, pa, pd));
                let new = shape(pa, pd, pc).min(shape(pd, pb, pc));
                if new <= old * 1.02 + 1e-6 || self.linked(c, d) {
                    continue;
                }
                let (n1, n2) = (unit(spin(pa, pb, pc)), unit(spin(pb, pa, pd)));
                let (m1, m2) = (unit(spin(pa, pd, pc)), unit(spin(pd, pb, pc)));
                let flat = old < 0.02;
                if flat_only && !flat {
                    continue;
                }
                let mean = unit(add(n1, n2));
                if dot(m1, m2) < 0.7 || (!flat && (dot(m1, mean) < 0.7 || dot(m2, mean) < 0.7)) {
                    continue;
                }
                self.t[s as usize] = [a, d, c];
                self.t[t as usize] = [d, b, c];
                self.of[a as usize].retain(|&x| x != t);
                self.of[b as usize].retain(|&x| x != s);
                self.of[c as usize].push(t);
                self.of[d as usize].push(s);
                done += 1;
            }
            if done == 0 {
                break;
            }
        }
    }

    fn slide(&mut self) {
        for v in 0..self.p.len() as u32 {
            let list = &self.of[v as usize];
            if list.is_empty() || !matches!(self.lines[v as usize], 0 | 2) {
                continue;
            }
            let p = self.at(v);
            let goal = if self.lines[v as usize] == 2 {
                let near = self.around(v);
                let on = near.iter().filter(|&&w| self.sharp.contains(&pair(v, w)));
                let ends: Vec<V3> = on.map(|&w| self.at(w)).collect();
                let [a, b] = ends[..] else { continue };
                self.ground.line(add(scale(p, 0.4), scale(add(a, b), 0.3)))
            } else {
                // middle of the triangles around, the large ones pull more
                let (mut sum, mut n, mut all) = ([0.0; 3], [0.0; 3], 0.0);
                for &t in list {
                    let c = self.corners(t);
                    let s = spin(c[0], c[1], c[2]);
                    let w = norm(s);
                    let mid = scale(add(add(c[0], c[1]), c[2]), 1.0 / 3.0);
                    sum = add(sum, scale(mid, w));
                    n = add(n, s);
                    all += w;
                }
                if all <= 0.0 || norm(n) <= 0.0 {
                    continue;
                }
                let n = unit(n);
                let step = sub(scale(sum, 1.0 / all), p);
                let step = sub(step, scale(n, dot(n, step)));
                self.ground.face(add(p, scale(step, 0.8)), n)
            };
            if let Some(q) = goal.filter(|q| self.fair(*q, p)) {
                if self.holds(&self.of[v as usize], v, q, DEAD, 0.7, 0.12) {
                    self.p[v as usize] = q;
                }
            }
        }
    }

    fn mesh(self) -> Mesh {
        let mut new = vec![DEAD; self.p.len()];
        let mut out = Mesh::default();
        for t in self.t.iter().filter(|t| t[0] != DEAD) {
            out.triangles.push(t.map(|v| {
                let n = &mut new[v as usize];
                if *n == DEAD {
                    *n = out.nodes.len() as u32;
                    out.nodes.push(self.p[v as usize]);
                }
                *n
            }));
        }
        out.part = vec![0; out.triangles.len()];
        out
    }
}

type Edges = HashSet<(u32, u32)>;

fn graph(e: &Edges) -> HashMap<u32, Vec<u32>> {
    let mut g: HashMap<u32, Vec<u32>> = HashMap::default();
    let mut e: Vec<_> = e.iter().collect();
    e.sort_unstable();
    for &(a, b) in e {
        g.entry(a).or_default().push(b);
        g.entry(b).or_default().push(a);
    }
    g
}

/// Drops sharp lines that end in nothing after a short way, and groups too small for the size.
fn clean_lines(mut sharp: Edges, p: &[V3], size: f64, h: f64) -> Edges {
    let at = |i: u32| p[i as usize];
    for _ in 0..3 {
        let g = graph(&sharp);
        let mut ends: Vec<u32> = g
            .iter()
            .filter(|(_, n)| n.len() == 1)
            .map(|(v, _)| *v)
            .collect();
        ends.sort_unstable();
        let before = sharp.len();
        for start in ends {
            let mut way = vec![start];
            let mut long = 0.0;
            let mut last = start;
            let mut now = g[&start][0];
            loop {
                long += norm(sub(at(now), at(last)));
                way.push(now);
                let next = &g[&now];
                if next.len() != 2 || long > 3.0 * h {
                    break;
                }
                (last, now) = (now, if next[0] == last { next[1] } else { next[0] });
            }
            if long <= 3.0 * h {
                for w in way.windows(2) {
                    sharp.remove(&pair(w[0], w[1]));
                }
            }
        }
        if sharp.len() == before {
            break;
        }
    }
    let g = graph(&sharp);
    let mut seen: HashSet<u32> = HashSet::default();
    for &start in g.keys() {
        if !seen.insert(start) {
            continue;
        }
        let mut heap = vec![start];
        let mut k = 0;
        while k < heap.len() {
            for &v in &g[&heap[k]] {
                if seen.insert(v) {
                    heap.push(v);
                }
            }
            k += 1;
        }
        let span = [0, 1, 2].map(|k| {
            let v = || heap.iter().map(|&i| at(i)[k]);
            v().fold(f64::MIN, f64::max) - v().fold(f64::MAX, f64::min)
        });
        if norm(span) < 1.2 * size {
            for &a in &heap {
                for &b in &g[&a] {
                    sharp.remove(&pair(a, b));
                }
            }
        }
    }
    sharp
}

/// Counts the sharp edges at each corner and fixes the ones where a line bends hard.
fn corners(sharp: &Edges, p: &[V3], h: f64) -> Vec<u8> {
    let mut out = vec![0u8; p.len()];
    let g = graph(sharp);
    let at = |i: u32| p[i as usize];
    // the way a line leaves a corner, seen over two grid steps
    let leaves = |v: u32, first: u32| {
        let (mut last, mut now) = (v, first);
        for _ in 0..20 {
            let next = &g[&now];
            if norm(sub(at(now), at(v))) > 2.0 * h || next.len() != 2 {
                break;
            }
            let on = if next[0] == last { next[1] } else { next[0] };
            if on == v {
                break;
            }
            (last, now) = (now, on);
        }
        unit(sub(at(now), at(v)))
    };
    let mut bends: Vec<(f64, u32)> = Vec::new();
    for (&v, n) in &g {
        out[v as usize] = if n.len() == 2 { 2 } else { FIXED };
        if n.len() == 2 {
            let straight = -dot(leaves(v, n[0]), leaves(v, n[1]));
            if straight < 0.71 {
                bends.push((straight, v));
            }
        }
    }
    // the hardest bend of its neighbourhood is the corner
    bends.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    let mut fixed: Vec<V3> = Vec::new();
    for (_, v) in bends {
        if fixed.iter().all(|&q| norm(sub(q, at(v))) > 2.5 * h) {
            fixed.push(at(v));
            out[v as usize] = FIXED;
        }
    }
    out
}
