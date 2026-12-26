//! Do closed surfaces cut into each other, or does one lie inside another?

use crate::{add, cross, dot, norm, scale, sub, Mesh, V3};
use std::f64::consts::PI;
use std::ops::Range;

#[derive(Clone, Copy)]
struct Bounds {
    low: V3,
    high: V3,
}

impl Bounds {
    fn of(points: impl IntoIterator<Item = V3>) -> Self {
        let mut out = Self {
            low: [f64::INFINITY; 3],
            high: [f64::NEG_INFINITY; 3],
        };
        for p in points {
            for k in 0..3 {
                out.low[k] = out.low[k].min(p[k]);
                out.high[k] = out.high[k].max(p[k]);
            }
        }
        out
    }

    fn meets(&self, o: &Self) -> bool {
        (0..3).all(|k| self.low[k] <= o.high[k] && o.low[k] <= self.high[k])
    }
}

/// Does the line from p to q pass through the triangle?
fn pierces(p: V3, q: V3, [a, b, c]: [V3; 3]) -> bool {
    let side = |x: V3, u: V3, v: V3, w: V3| dot(sub(x, u), cross(sub(v, u), sub(w, u)));
    if side(p, a, b, c) * side(q, a, b, c) >= 0.0 {
        return false;
    }
    let s = [
        side(a, p, q, b).signum(),
        side(b, p, q, c).signum(),
        side(c, p, q, a).signum(),
    ];
    s[0] == s[1] && s[1] == s[2]
}

fn cross_each_other(a: [V3; 3], b: [V3; 3]) -> bool {
    (0..3).any(|k| pierces(a[k], a[(k + 1) % 3], b) || pierces(b[k], b[(k + 1) % 3], a))
}

/// How often the triangles go round p: 1 inside a closed surface, 0 outside. Solid angles after
/// A. van Oosterom and J. Strackee, IEEE Trans. Biomed. Eng. 30, 1983.
fn winding(mesh: &Mesh, own: impl Iterator<Item = usize>, p: V3) -> f64 {
    let one = |t: usize| {
        let [a, b, c] = mesh.corners(t).map(|q| sub(q, p));
        let (la, lb, lc) = (norm(a), norm(b), norm(c));
        let below = la * lb * lc + dot(a, b) * lc + dot(b, c) * la + dot(c, a) * lb;
        2.0 * dot(a, cross(b, c)).atan2(below)
    };
    own.map(one).sum::<f64>() / (4.0 * PI)
}

/// The first pair of parts that share space, if the triangles `body` are one closed surface and all
/// the others are closed too.
pub fn clash(mesh: &Mesh, body: Range<usize>) -> Option<(u16, u16)> {
    let me = mesh.part[body.start];
    let whole = Bounds::of(body.clone().flat_map(|t| mesh.corners(t)));
    let others = (0..mesh.triangles.len()).filter(|t| !body.contains(t));
    let list = |ts: &mut dyn Iterator<Item = usize>| {
        let mut out: Vec<(Bounds, usize)> = ts
            .map(|t| (Bounds::of(mesh.corners(t)), t))
            .filter(|b| b.0.meets(&whole))
            .collect();
        out.sort_by(|a, b| a.0.low[0].total_cmp(&b.0.low[0]));
        out
    };
    let far = list(&mut others.clone());
    if far.is_empty() && others.clone().next().is_none() {
        return None;
    }
    // Sweep along x: `open` holds the other triangles that reach the present place.
    let mut open: Vec<usize> = Vec::new();
    let mut next = 0;
    for (b, t) in list(&mut body.clone()) {
        while next < far.len() && far[next].0.low[0] <= b.high[0] {
            open.push(next);
            next += 1;
        }
        open.retain(|&i| far[i].0.high[0] >= b.low[0]);
        for &i in &open {
            let (other, o) = far[i];
            if b.meets(&other) && cross_each_other(mesh.corners(t), mesh.corners(o)) {
                return Some((me, mesh.part[o]));
            }
        }
    }
    let corner = mesh.corners(body.start)[0];
    if winding(mesh, others.clone(), corner) > 0.5 {
        let near = others.min_by(|&s, &t| {
            let d = |t: usize| norm(sub(centre(mesh, t), corner));
            d(s).total_cmp(&d(t))
        });
        return near.map(|t| (me, mesh.part[t]));
    }
    // Something else wholly inside this one: one look per part is enough.
    let mut seen = Vec::new();
    for (_, t) in far {
        let part = mesh.part[t];
        if !seen.contains(&part) {
            seen.push(part);
            if winding(mesh, body.clone(), mesh.corners(t)[0]) > 0.5 {
                return Some((me, part));
            }
        }
    }
    None
}

fn centre(mesh: &Mesh, t: usize) -> V3 {
    let [a, b, c] = mesh.corners(t);
    scale(add(add(a, b), c), 1.0 / 3.0)
}

/// Is there a triangle of these straight over (or under) `p`, at most `reach` away?
pub fn covers(mesh: &Mesh, own: Range<usize>, p: V3, up: f64, reach: f64) -> bool {
    let q = [p[0], p[1], p[2] + up * reach];
    own.into_iter().any(|t| pierces(p, q, mesh.corners(t)))
}
