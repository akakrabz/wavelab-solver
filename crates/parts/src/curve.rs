//! Outlines in the plane: straight lines, arcs and fine polylines, by arc length.

use crate::plane::{away, left, P2};
use std::f64::consts::PI;

/// No more than this turn from one node to the next: 12 nodes on a full circle at least.
pub const TURN: f64 = PI / 6.0;
/// A bend sharper than this is an edge of the body, not part of a tessellated curve.
const SHARP: f64 = 25.0 * PI / 180.0;

#[derive(Clone, Debug)]
pub enum Piece {
    Line(P2, P2),
    /// Counter-clockwise from the first angle to the second.
    Arc {
        centre: P2,
        radius: f64,
        from: f64,
        to: f64,
    },
    /// Points with the arc length up to each.
    Poly(Vec<(P2, f64)>),
}

pub fn to_line(a: P2, b: P2, p: P2) -> f64 {
    let d = [b[0] - a[0], b[1] - a[1]];
    let l2 = d[0] * d[0] + d[1] * d[1];
    let s = if l2 > 0.0 {
        (((p[0] - a[0]) * d[0] + (p[1] - a[1]) * d[1]) / l2).clamp(0.0, 1.0)
    } else {
        0.0
    };
    away([a[0] + s * d[0], a[1] + s * d[1]], p)
}

impl Piece {
    fn poly(points: &[P2]) -> Self {
        let mut s = 0.0;
        let mut out = vec![(points[0], 0.0)];
        for w in points.windows(2) {
            s += away(w[0], w[1]);
            out.push((w[1], s));
        }
        Self::Poly(out)
    }

    pub fn length(&self) -> f64 {
        match self {
            Self::Line(a, b) => away(*a, *b),
            Self::Arc {
                radius, from, to, ..
            } => radius * (to - from),
            Self::Poly(p) => p.last().map_or(0.0, |l| l.1),
        }
    }

    pub fn at(&self, s: f64) -> P2 {
        let between = |a: P2, b: P2, f: f64| [a[0] + f * (b[0] - a[0]), a[1] + f * (b[1] - a[1])];
        match self {
            Self::Line(a, b) => between(*a, *b, s / away(*a, *b)),
            Self::Arc {
                centre,
                radius,
                from,
                ..
            } => {
                let t = from + s / radius;
                [centre[0] + radius * t.cos(), centre[1] + radius * t.sin()]
            }
            Self::Poly(p) => {
                let i = p.partition_point(|q| q.1 < s).clamp(1, p.len() - 1);
                let ((a, sa), (b, sb)) = (p[i - 1], p[i]);
                between(a, b, (s - sa) / (sb - sa))
            }
        }
    }

    pub fn away(&self, p: P2) -> f64 {
        match self {
            Self::Line(a, b) => to_line(*a, *b, p),
            Self::Arc {
                centre,
                radius,
                from,
                to,
            } => {
                let d = [p[0] - centre[0], p[1] - centre[1]];
                let turn = (d[1].atan2(d[0]) - from).rem_euclid(2.0 * PI);
                if turn <= to - from {
                    (d[0].hypot(d[1]) - radius).abs()
                } else {
                    away(self.at(0.0), p).min(away(self.at(self.length()), p))
                }
            }
            Self::Poly(q) => {
                let one = |w: &[(P2, f64)]| to_line(w[0].0, w[1].0, p);
                q.windows(2).map(one).fold(f64::INFINITY, f64::min)
            }
        }
    }

    /// Arc length of the nearest place to p, and the distance to it.
    fn locate(&self, p: P2) -> (f64, f64) {
        let on = |a: P2, b: P2| {
            let l = away(a, b);
            let s = ((p[0] - a[0]) * (b[0] - a[0]) + (p[1] - a[1]) * (b[1] - a[1])) / l;
            s.clamp(0.0, l)
        };
        match self {
            Self::Line(a, b) => (on(*a, *b), self.away(p)),
            Self::Arc {
                centre,
                radius,
                from,
                to,
            } => {
                let t = (p[1] - centre[1]).atan2(p[0] - centre[0]);
                let mut t = (t - from).rem_euclid(2.0 * PI);
                if t > to - from {
                    // Past one of the ends: the nearer one.
                    t = if t - (to - from) < 2.0 * PI - t {
                        to - from
                    } else {
                        0.0
                    };
                }
                (t * radius, self.away(p))
            }
            Self::Poly(q) => {
                let mut best = (0.0, f64::INFINITY);
                for w in q.windows(2) {
                    let d = to_line(w[0].0, w[1].0, p);
                    if d < best.1 {
                        best = (w[0].1 + on(w[0].0, w[1].0), d);
                    }
                }
                best
            }
        }
    }

    /// Places where the curve bends, with the longest edge that still follows it.
    fn bends(&self, out: &mut Vec<(P2, f64)>) {
        match self {
            Self::Line(..) => {}
            Self::Arc { radius, .. } => {
                let f = radius * TURN;
                let n = (2.0 * self.length() / f).ceil().max(1.0);
                for i in 0..=n as usize {
                    out.push((self.at(self.length() * i as f64 / n), f));
                }
            }
            Self::Poly(p) => {
                for w in p.windows(3) {
                    let b = turn(w[0].0, w[1].0, w[2].0).abs();
                    let reach = 0.5 * (w[2].1 - w[0].1);
                    if b > 1e-3 {
                        out.push((w[1].0, reach * TURN / b));
                    }
                }
            }
        }
    }
}

/// Where two pieces meet, as arc lengths on each. `near` is the distance up to which an end of a
/// line counts as on it. Lines along each other do not count.
fn meet(a: &Piece, b: &Piece, near: f64) -> Vec<(f64, f64)> {
    let lines = |p: &Piece| -> Option<Vec<(Piece, f64)>> {
        let Piece::Poly(q) = p else { return None };
        let one = |w: &[(P2, f64)]| (Piece::Line(w[0].0, w[1].0), w[0].1);
        Some(q.windows(2).map(one).collect())
    };
    if let Some(l) = lines(a) {
        let one = |(p, s): (Piece, f64)| meet(&p, b, near).into_iter().map(move |q| (q.0 + s, q.1));
        return l.into_iter().flat_map(one).collect();
    }
    if let Some(l) = lines(b) {
        let one = |(p, s): (Piece, f64)| meet(a, &p, near).into_iter().map(move |q| (q.0, q.1 + s));
        return l.into_iter().flat_map(one).collect();
    }
    let places: Vec<P2> = match (a, b) {
        (Piece::Line(p, q), Piece::Line(r, s)) => {
            let (d, e) = ([q[0] - p[0], q[1] - p[1]], [s[0] - r[0], s[1] - r[1]]);
            let det = d[0] * e[1] - d[1] * e[0];
            if det.abs() < 1e-6 * away(*p, *q) * away(*r, *s) {
                Vec::new()
            } else {
                let t = ((r[0] - p[0]) * e[1] - (r[1] - p[1]) * e[0]) / det;
                vec![[p[0] + t * d[0], p[1] + t * d[1]]]
            }
        }
        (Piece::Line(p, q), Piece::Arc { centre, radius, .. })
        | (Piece::Arc { centre, radius, .. }, Piece::Line(p, q)) => {
            let l = away(*p, *q);
            let d = [(q[0] - p[0]) / l, (q[1] - p[1]) / l];
            let to = [centre[0] - p[0], centre[1] - p[1]];
            let along = to[0] * d[0] + to[1] * d[1];
            let off = to[0] * d[1] - to[1] * d[0];
            let half = radius * radius - off * off;
            if half <= 0.0 {
                Vec::new()
            } else {
                let at = |s: f64| [p[0] + s * d[0], p[1] + s * d[1]];
                vec![at(along - half.sqrt()), at(along + half.sqrt())]
            }
        }
        (
            Piece::Arc {
                centre: c,
                radius: r,
                ..
            },
            Piece::Arc {
                centre: e,
                radius: s,
                ..
            },
        ) => {
            let l = away(*c, *e);
            let along = (l * l + r * r - s * s) / (2.0 * l);
            let half = r * r - along * along;
            if l == 0.0 || half <= 0.0 {
                Vec::new()
            } else {
                let d = [(e[0] - c[0]) / l, (e[1] - c[1]) / l];
                let half = half.sqrt();
                let at = |h: f64| {
                    [
                        c[0] + along * d[0] - h * d[1],
                        c[1] + along * d[1] + h * d[0],
                    ]
                };
                vec![at(half), at(-half)]
            }
        }
        _ => Vec::new(),
    };
    let both = |x: P2| {
        let ((s, d), (t, e)) = (a.locate(x), b.locate(x));
        (d <= near && e <= near).then_some((s, t))
    };
    places.into_iter().filter_map(both).collect()
}

/// A place on a loop: which chain, and how far along it.
#[derive(Clone, Copy, Debug)]
pub struct Place {
    pub chain: usize,
    pub s: f64,
}

/// Change of direction at b, radians, positive to the left.
fn turn(a: P2, b: P2, c: P2) -> f64 {
    let (u, v) = ([b[0] - a[0], b[1] - a[1]], [c[0] - b[0], c[1] - b[1]]);
    (u[0] * v[1] - u[1] * v[0]).atan2(u[0] * v[0] + u[1] * v[1])
}

/// Pieces that follow each other without a sharp bend. Its nodes include every end of a piece.
#[derive(Clone, Debug, Default)]
pub struct Chain {
    pub pieces: Vec<Piece>,
}

impl Chain {
    pub fn length(&self) -> f64 {
        self.pieces.iter().map(Piece::length).sum()
    }

    pub fn at(&self, mut s: f64) -> P2 {
        let last = self.pieces.len() - 1;
        for (i, p) in self.pieces.iter().enumerate() {
            let l = p.length();
            if s <= l || i == last {
                return p.at(s.min(l));
            }
            s -= l;
        }
        [0.0; 2]
    }
}

/// A closed outline, counter-clockwise.
#[derive(Clone, Debug, Default)]
pub struct Loop {
    /// With a sharp corner between them; a single chain without any corner closes on itself.
    pub chains: Vec<Chain>,
    pub sharp: bool,
    /// The same outline as a polygon, for telling inside from outside.
    pub polygon: Vec<P2>,
    pub low: P2,
    pub high: P2,
}

pub fn turned(p: P2, by: f64) -> P2 {
    let (s, c) = by.sin_cos();
    [c * p[0] - s * p[1], s * p[0] + c * p[1]]
}

/// Positive if they run counter-clockwise.
pub fn area(points: &[P2]) -> f64 {
    let n = points.len();
    let one = |i: usize| {
        let (a, b) = (points[i], points[(i + 1) % n]);
        a[0] * b[1] - a[1] * b[0]
    };
    0.5 * (0..n).map(one).sum::<f64>()
}

/// Even-odd rule.
pub fn inside(polygon: &[P2], p: P2) -> bool {
    let n = polygon.len();
    let mut odd = false;
    for i in 0..n {
        let (a, b) = (polygon[i], polygon[(i + 1) % n]);
        if (a[1] > p[1]) != (b[1] > p[1])
            && p[0] < a[0] + (p[1] - a[1]) / (b[1] - a[1]) * (b[0] - a[0])
        {
            odd = !odd;
        }
    }
    odd
}

impl Loop {
    fn new(chains: Vec<Chain>, sharp: bool) -> Self {
        let mut polygon = Vec::new();
        for p in chains.iter().flat_map(|c| &c.pieces) {
            match p {
                Piece::Line(a, _) => polygon.push(*a),
                Piece::Arc { from, to, .. } => {
                    let n = ((to - from) / 0.02).ceil().max(1.0) as usize;
                    polygon.extend((0..n).map(|i| p.at(p.length() * i as f64 / n as f64)));
                }
                Piece::Poly(q) => polygon.extend(q[..q.len() - 1].iter().map(|q| q.0)),
            }
        }
        let mut low = [f64::INFINITY; 2];
        let mut high = [f64::NEG_INFINITY; 2];
        for p in &polygon {
            for k in 0..2 {
                low[k] = low[k].min(p[k]);
                high[k] = high[k].max(p[k]);
            }
        }
        Self {
            chains,
            sharp,
            polygon,
            low,
            high,
        }
    }

    pub fn circle(centre: P2, radius: f64) -> Self {
        let arc = Piece::Arc {
            centre,
            radius,
            from: 0.0,
            to: 2.0 * PI,
        };
        Self::new(vec![Chain { pieces: vec![arc] }], false)
    }

    /// Centred on `at`, turned, with round corners if `corner` is not 0.
    pub fn rectangle(at: P2, width: f64, depth: f64, corner: f64, turn: f64) -> Self {
        let put = |x: f64, y: f64| {
            let p = turned([x, y], turn);
            [at[0] + p[0], at[1] + p[1]]
        };
        let (x, y, r) = (width / 2.0, depth / 2.0, corner);
        if r <= 0.0 {
            let c = [put(-x, -y), put(x, -y), put(x, y), put(-x, y)];
            let side = |i: usize| Chain {
                pieces: vec![Piece::Line(c[i], c[(i + 1) % 4])],
            };
            return Self::new((0..4).map(side).collect(), true);
        }
        let mut pieces = Vec::new();
        let sides = [
            ([-x + r, -y], [x - r, -y], [x - r, -y + r]),
            ([x, -y + r], [x, y - r], [x - r, y - r]),
            ([x - r, y], [-x + r, y], [-x + r, y - r]),
            ([-x, y - r], [-x, -y + r], [-x + r, -y + r]),
        ];
        for (i, (a, b, c)) in sides.into_iter().enumerate() {
            if away(a, b) > 1e-9 * (width + depth) {
                pieces.push(Piece::Line(put(a[0], a[1]), put(b[0], b[1])));
            }
            let from = turn + (i as f64 - 1.0) * PI / 2.0;
            pieces.push(Piece::Arc {
                centre: put(c[0], c[1]),
                radius: r,
                from,
                to: from + PI / 2.0,
            });
        }
        Self::new(vec![Chain { pieces }], false)
    }

    /// From a free polygon. Runs of small bends are taken for a curve that was cut into pieces.
    pub fn free(points: &[P2]) -> Result<Self, String> {
        let mut p: Vec<P2> = Vec::new();
        let span = points
            .iter()
            .fold(0.0, |m: f64, q| m.max(away(points[0], *q)));
        for q in points {
            if p.last().is_none_or(|l| away(*l, *q) > 1e-7 * span) {
                p.push(*q);
            }
        }
        while p.len() > 1 && away(p[0], p[p.len() - 1]) <= 1e-7 * span {
            p.pop();
        }
        if p.len() < 3 || area(&p).abs() < 1e-9 * span * span {
            return Err("needs at least three corners that are not in one line".into());
        }
        if area(&p) < 0.0 {
            p.reverse();
        }
        let n = p.len();
        let bend = |i: usize| turn(p[(i + n - 1) % n], p[i], p[(i + 1) % n]);
        let sharp: Vec<usize> = (0..n).filter(|&i| bend(i).abs() > SHARP).collect();
        let run = |from: usize, to: usize| {
            let points: Vec<P2> = (from..=to).map(|i| p[i % n]).collect();
            let piece = match points[..] {
                [a, b] => Piece::Line(a, b),
                _ => Piece::poly(&points),
            };
            Chain {
                pieces: vec![piece],
            }
        };
        if sharp.is_empty() {
            return Ok(Self::new(vec![run(0, n)], false));
        }
        let m = sharp.len();
        let one = |i: usize| {
            let next = sharp[(i + 1) % m] + if i + 1 == m { n } else { 0 };
            run(sharp[i], next)
        };
        Ok(Self::new((0..m).map(one).collect(), true))
    }

    pub fn pieces(&self) -> impl Iterator<Item = &Piece> {
        self.chains.iter().flat_map(|c| &c.pieces)
    }

    pub fn away(&self, p: P2) -> f64 {
        self.pieces()
            .map(|q| q.away(p))
            .fold(f64::INFINITY, f64::min)
    }

    /// Never more than the distance, and quick.
    pub fn at_least(&self, p: P2) -> f64 {
        let out = |k: usize| (self.low[k] - p[k]).max(p[k] - self.high[k]).max(0.0);
        out(0).hypot(out(1))
    }

    pub fn holds(&self, p: P2) -> bool {
        inside(&self.polygon, p)
    }

    /// Distance to the outline, negative inside.
    pub fn depth(&self, p: P2) -> f64 {
        let d = self.away(p);
        if self.holds(p) {
            -d
        } else {
            d
        }
    }

    /// Room between two outlines that lie outside each other; how deep they overlap if negative.
    pub fn gap(&self, other: &Self) -> f64 {
        let one = |a: &Self, b: &Self| {
            a.polygon
                .iter()
                .map(|&p| b.depth(p))
                .fold(f64::INFINITY, f64::min)
        };
        let mut gap = one(self, other).min(one(other, self));
        if gap > 0.0 && self.crosses(other) {
            gap = -gap;
        }
        gap
    }

    /// Every place where two outlines meet. The first is this one's.
    pub fn meetings(&self, other: &Self, near: f64) -> Vec<(Place, Place)> {
        let mut out: Vec<(Place, Place)> = Vec::new();
        let list = |l: &Self| {
            let mut all = Vec::new();
            for (chain, c) in l.chains.iter().enumerate() {
                let mut s = 0.0;
                for p in &c.pieces {
                    all.push((Place { chain, s }, p.clone()));
                    s += p.length();
                }
            }
            all
        };
        let others = list(other);
        for (at, p) in list(self) {
            for (to, q) in &others {
                for (s, t) in meet(&p, q, near) {
                    let one = self.snap(at.chain, at.s + s, near);
                    let two = other.snap(to.chain, to.s + t, near);
                    let x = self.chains[one.chain].at(one.s);
                    let known = |m: &(Place, Place)| {
                        away(self.chains[m.0.chain].at(m.0.s), x) <= 2.0 * near
                    };
                    if !out.iter().any(known) {
                        out.push((one, two));
                    }
                }
            }
        }
        out
    }

    /// Onto the end of a piece if there is one so near; the end of a chain is the next one's start.
    fn snap(&self, chain: usize, s: f64, near: f64) -> Place {
        let mut start = 0.0;
        for p in &self.chains[chain].pieces {
            if (s - start).abs() <= near {
                return Place { chain, s: start };
            }
            start += p.length();
        }
        if (s - start).abs() <= near {
            let chain = (chain + 1) % self.chains.len();
            return Place { chain, s: 0.0 };
        }
        Place { chain, s }
    }

    /// A rectangle whose sides that lie within `near` of a straight side of `other`, and along it,
    /// are put right on it, or clear of it if they reach past its end. None if there are none.
    pub fn flush(&self, other: &Self, near: f64) -> Option<Self> {
        let mut c = self.corners();
        let n = c.len();
        let mut any = false;
        for i in 0..n {
            let j = (i + 1) % n;
            for q in other.pieces() {
                let Piece::Line(a, b) = q else { continue };
                let l = away(*a, *b);
                let d = [(b[0] - a[0]) / l, (b[1] - a[1]) / l];
                let on = |p: P2| {
                    let v = [p[0] - a[0], p[1] - a[1]];
                    (v[0] * d[0] + v[1] * d[1], d[0] * v[1] - d[1] * v[0])
                };
                let ((s, u), (t, v)) = (on(c[i]), on(c[j]));
                if u.abs() >= near || v.abs() >= near || s >= t || s >= l || t <= 0.0 {
                    continue;
                }
                any = true;
                if s < -1e-9 || t > l + 1e-9 {
                    // Beyond its end the board may curve away, and no triangle fits between.
                    for i in [i, j] {
                        c[i] = [c[i][0] + 2.0 * near * d[1], c[i][1] - 2.0 * near * d[0]];
                    }
                } else {
                    c[i] = [a[0] + s * d[0], a[1] + s * d[1]];
                    c[j] = [a[0] + t * d[0], a[1] + t * d[1]];
                }
            }
        }
        let side = |i: usize| Chain {
            pieces: vec![Piece::Line(c[i], c[(i + 1) % n])],
        };
        any.then(|| Self::new((0..n).map(side).collect(), true))
    }

    /// Does the outline cross itself?
    pub fn tangled(&self) -> bool {
        let p = &self.polygon;
        let n = p.len();
        (0..n).any(|i| {
            let (a, b) = (p[i], p[(i + 1) % n]);
            (i + 2..n).any(|j| {
                let (c, d) = (p[j], p[(j + 1) % n]);
                let apart = (0..2)
                    .any(|k| a[k].max(b[k]) < c[k].min(d[k]) || c[k].max(d[k]) < a[k].min(b[k]));
                (j + 1) % n != i
                    && !apart
                    && left(a, b, c) * left(a, b, d) <= 0.0
                    && left(c, d, a) * left(c, d, b) <= 0.0
            })
        })
    }

    fn crosses(&self, other: &Self) -> bool {
        let (n, m) = (self.polygon.len(), other.polygon.len());
        for i in 0..n {
            let (a, b) = (self.polygon[i], self.polygon[(i + 1) % n]);
            for j in 0..m {
                let (c, d) = (other.polygon[j], other.polygon[(j + 1) % m]);
                if (left(a, b, c) > 0.0) != (left(a, b, d) > 0.0)
                    && (left(c, d, a) > 0.0) != (left(c, d, b) > 0.0)
                {
                    return true;
                }
            }
        }
        false
    }

    /// Room between this outline and one that should lie inside it; negative if it sticks out, by
    /// that much.
    pub fn margin(&self, inner: &Self) -> f64 {
        let mut least = f64::INFINITY;
        for &p in &inner.polygon {
            least = least.min(-self.depth(p));
        }
        for &p in &self.polygon {
            least = least.min(inner.depth(p));
        }
        if least > 0.0 && self.crosses(inner) {
            least = -least;
        }
        least
    }

    pub fn bends(&self) -> Vec<(P2, f64)> {
        let mut out = Vec::new();
        for p in self.pieces() {
            p.bends(&mut out);
        }
        out
    }

    pub fn corners(&self) -> Vec<P2> {
        if self.sharp {
            self.chains.iter().map(|c| c.at(0.0)).collect()
        } else {
            Vec::new()
        }
    }

    pub fn clear(&self, other: &Self) -> f64 {
        let k = |k: usize| (self.low[k] - other.high[k]).max(other.low[k] - self.high[k]);
        k(0).max(k(1))
    }
}
