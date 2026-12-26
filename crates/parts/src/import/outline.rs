//! Joins loose lines and arcs to closed loops. Plane points, millimetres, y up.

use std::collections::HashMap;
use std::f64::consts::PI;

pub type P2 = [f64; 2];

/// Arcs become chords at most this far from them.
pub const FLAT: f64 = 5e-4;

/// Ends further apart than this are never joined.
const REACH: f64 = 1.0;

pub fn far(a: P2, b: P2) -> f64 {
    (a[0] - b[0]).hypot(a[1] - b[1])
}

/// One drawn piece.
#[derive(Clone, Debug, PartialEq)]
pub struct Curve {
    pub points: Vec<P2>,
    pub closed: bool,
    /// Centre and radius, if it is a circle.
    pub circle: Option<(P2, f64)>,
}

impl Curve {
    pub fn open(points: Vec<P2>) -> Self {
        Self {
            points,
            closed: false,
            circle: None,
        }
    }

    pub fn loops(points: Vec<P2>) -> Self {
        Self {
            points,
            closed: true,
            circle: None,
        }
    }

    pub fn circle(c: P2, r: f64) -> Self {
        let n = steps(r, 2.0 * PI).max(8);
        let at = |i: usize| {
            let a = 2.0 * PI * i as f64 / n as f64;
            [c[0] + r * a.cos(), c[1] + r * a.sin()]
        };
        Self {
            points: (0..n).map(at).collect(),
            closed: true,
            circle: Some((c, r)),
        }
    }

    /// Through three points, or the straight way if they lie on one line.
    pub fn arc(a: P2, mid: P2, b: P2) -> Self {
        let (ux, uy) = (mid[0] - a[0], mid[1] - a[1]);
        let (vx, vy) = (b[0] - a[0], b[1] - a[1]);
        let d = 2.0 * (ux * vy - uy * vx);
        let (u2, v2) = (ux * ux + uy * uy, vx * vx + vy * vy);
        if far(a, b) < 1e-6 && far(a, mid) > 1e-6 {
            let c = [0.5 * (a[0] + mid[0]), 0.5 * (a[1] + mid[1])];
            return Self::circle(c, 0.5 * far(a, mid));
        }
        let c = [
            a[0] + (vy * u2 - uy * v2) / d,
            a[1] + (ux * v2 - vx * u2) / d,
        ];
        let r = far(a, c);
        if d.abs() < 1e-9 || !r.is_finite() || r > 1e5 {
            return Self::open(vec![a, b]);
        }
        let angle = |p: P2| (p[1] - c[1]).atan2(p[0] - c[0]);
        let from = angle(a);
        let turn = |p: P2| (angle(p) - from).rem_euclid(2.0 * PI);
        let sweep = if turn(mid) <= turn(b) {
            turn(b)
        } else {
            turn(b) - 2.0 * PI
        };
        Self::sweep(c, a, sweep, Some(b))
    }

    /// From `a` about `c` by an angle, counter-clockwise if positive.
    pub fn sweep(c: P2, a: P2, angle: f64, end: Option<P2>) -> Self {
        let r = far(a, c);
        let from = (a[1] - c[1]).atan2(a[0] - c[0]);
        let n = steps(r, angle);
        let at = |i: usize| {
            let w = from + angle * i as f64 / n as f64;
            [c[0] + r * w.cos(), c[1] + r * w.sin()]
        };
        let mut points: Vec<P2> = (0..=n).map(at).collect();
        points[0] = a;
        if let (Some(e), Some(last)) = (end, points.last_mut()) {
            *last = e;
        }
        Self::open(points)
    }

    /// Bézier curve with four control points.
    pub fn bezier(p: [P2; 4]) -> Self {
        let at = |i: usize| {
            let t = i as f64 / 24.0;
            let s = 1.0 - t;
            let w = [s * s * s, 3.0 * s * s * t, 3.0 * s * t * t, t * t * t];
            [0, 1].map(|k| (0..4).map(|j| w[j] * p[j][k]).sum())
        };
        Self::open((0..=24).map(at).collect())
    }
}

/// Chords for an arc.
fn steps(r: f64, angle: f64) -> usize {
    let one = 2.0 * (1.0 - (FLAT / r.max(FLAT)).min(0.5)).acos();
    ((angle.abs() / one).ceil() as usize).clamp(1, 2000)
}

/// Twice the area is positive for counter-clockwise loops.
pub fn area(p: &[P2]) -> f64 {
    let n = p.len();
    let cross = |i: usize| p[i][0] * p[(i + 1) % n][1] - p[(i + 1) % n][0] * p[i][1];
    0.5 * (0..n).map(cross).sum::<f64>()
}

pub fn inside(p: &[P2], q: P2) -> bool {
    let n = p.len();
    let mut odd = false;
    for i in 0..n {
        let (a, b) = (p[i], p[(i + 1) % n]);
        if (a[1] > q[1]) != (b[1] > q[1])
            && q[0] < a[0] + (q[1] - a[1]) / (b[1] - a[1]) * (b[0] - a[0])
        {
            odd = !odd;
        }
    }
    odd
}

/// Smallest and largest x and y.
pub fn bounds<'a>(points: impl IntoIterator<Item = &'a P2>) -> Option<(P2, P2)> {
    let mut out: Option<(P2, P2)> = None;
    for p in points {
        let (lo, hi) = out.get_or_insert((*p, *p));
        for k in 0..2 {
            lo[k] = lo[k].min(p[k]);
            hi[k] = hi[k].max(p[k]);
        }
    }
    out
}

pub struct Joined {
    /// Counter-clockwise, largest first.
    pub loops: Vec<Curve>,
    /// Pieces that did not close.
    pub loose: Vec<Curve>,
    /// The widest gap that was closed.
    pub gap: f64,
}

pub fn join(pieces: Vec<Curve>) -> Joined {
    let mut loops = Vec::new();
    let mut open: Vec<Curve> = Vec::new();
    for c in pieces {
        let (Some(&a), Some(&b)) = (c.points.first(), c.points.last()) else {
            continue;
        };
        if c.closed {
            loops.push(c);
        } else if c.points.len() > 3 && far(a, b) < 1e-6 {
            loops.push(Curve::loops(c.points[1..].to_vec()));
        } else if far(a, b) > 1e-6 || c.points.len() > 2 {
            let mid = |c: &Curve| c.points[c.points.len() / 2];
            let twice = open.iter().rev().take(2000).any(|o| {
                let (p, q) = (o.points[0], o.points[o.points.len() - 1]);
                let same = far(p, a).max(far(q, b)).min(far(p, b).max(far(q, a))) < 1e-3;
                same && o.points.len() == c.points.len() && far(mid(o), mid(&c)) < 1e-3
                    || same && c.points.len() == 2 && o.points.len() == 2
            });
            if !twice {
                open.push(c);
            }
        }
    }

    // ends by place: piece and which end
    let cell = |p: P2| ((p[0] / REACH).floor() as i64, (p[1] / REACH).floor() as i64);
    let mut ends: HashMap<(i64, i64), Vec<(usize, bool)>> = HashMap::new();
    for (i, c) in open.iter().enumerate() {
        ends.entry(cell(c.points[0])).or_default().push((i, false));
        let last = c.points[c.points.len() - 1];
        ends.entry(cell(last)).or_default().push((i, true));
    }
    let mut used = vec![false; open.len()];
    let nearest = |p: P2, used: &[bool]| {
        let (x, y) = cell(p);
        let mut best: Option<(f64, usize, bool)> = None;
        for dx in -1..=1 {
            for dy in -1..=1 {
                let key = (x.saturating_add(dx), y.saturating_add(dy));
                for &(i, last) in ends.get(&key).into_iter().flatten() {
                    let c = &open[i].points;
                    let d = far(p, if last { c[c.len() - 1] } else { c[0] });
                    if !used[i] && d <= REACH && best.is_none_or(|b| d < b.0) {
                        best = Some((d, i, last));
                    }
                }
            }
        }
        best
    };
    let mut loose = Vec::new();
    let mut widest: f64 = 0.0;
    for first in 0..open.len() {
        if used[first] {
            continue;
        }
        used[first] = true;
        let mut chain = open[first].points.clone();
        let mut gap: f64 = 0.0;
        let closed = loop {
            let (start, end) = (chain[0], chain[chain.len() - 1]);
            let home = far(start, end);
            let next = nearest(end, &used);
            if chain.len() > 2 && home <= REACH && next.is_none_or(|n| home <= n.0) {
                gap = gap.max(home);
                break true;
            }
            let Some((d, i, last)) = next else {
                break false;
            };
            gap = gap.max(d);
            used[i] = true;
            let more = &open[i].points;
            // drop the doubled corner
            let skip = usize::from(d < 1e-3);
            if last {
                chain.extend(more.iter().rev().skip(skip));
            } else {
                chain.extend(more.iter().skip(skip));
            }
        };
        if closed {
            widest = widest.max(gap);
            if far(chain[0], chain[chain.len() - 1]) < 1e-3 {
                chain.pop();
            }
            loops.push(Curve::loops(chain));
        } else {
            loose.push(Curve::open(chain));
        }
    }
    loops.retain(|c| c.points.len() > 2 && area(&c.points).abs() > 1e-4);
    for c in &mut loops {
        if area(&c.points) < 0.0 {
            c.points.reverse();
        }
    }
    loops.sort_by(|a, b| area(&b.points).total_cmp(&area(&a.points)));
    Joined {
        loops,
        loose,
        gap: widest,
    }
}

/// The corner radius if the loop is an upright rectangle with four equal round corners (or none).
pub fn rounded_rectangle(p: &[P2]) -> Option<f64> {
    let (lo, hi) = bounds(p)?;
    let (w, h) = (hi[0] - lo[0], hi[1] - lo[1]);
    // four corners of radius r cut (4 − π) r² off
    let r = ((w * h - area(p)).max(0.0) / (4.0 - PI)).sqrt();
    let r = if r < 0.1 {
        0.0
    } else {
        (r * 100.0).round() / 100.0
    };
    if r > 0.5 * w.min(h) * 1.001 {
        return None;
    }
    let off = |q: &P2| {
        let x = (q[0] - 0.5 * (lo[0] + hi[0])).abs() - 0.5 * w + r;
        let y = (q[1] - 0.5 * (lo[1] + hi[1])).abs() - 0.5 * h + r;
        (x.max(0.0).hypot(y.max(0.0)) + x.max(y).min(0.0) - r).abs()
    };
    p.iter().all(|q| off(q) < 0.06).then_some(r)
}

/// Fewer points, none of the dropped ones further than `off` from what stays (Douglas-Peucker).
pub fn simplify(p: &[P2], off: f64) -> Vec<P2> {
    let n = p.len();
    if n < 4 {
        return p.to_vec();
    }
    let far_one = |a: usize| {
        let d = |i: &usize| far(p[a], p[*i]);
        (0..n).max_by(|i, j| d(i).total_cmp(&d(j))).unwrap_or(0)
    };
    let a = far_one(0);
    let b = far_one(a);
    let (a, b) = (a.min(b), a.max(b));
    if a == b {
        return p.to_vec();
    }
    let mut keep = vec![false; n];
    keep[a] = true;
    keep[b] = true;
    let mut todo = vec![(a, b), (b, a + n)];
    while let Some((i, j)) = todo.pop() {
        let (s, e) = (p[i % n], p[j % n]);
        let long = far(s, e);
        let away = |k: &usize| {
            let q = p[k % n];
            if long < 1e-9 {
                return far(q, s);
            }
            let along = ((q[0] - s[0]) * (e[0] - s[0]) + (q[1] - s[1]) * (e[1] - s[1])) / long;
            let side = ((q[0] - s[0]) * (e[1] - s[1]) - (q[1] - s[1]) * (e[0] - s[0])) / long;
            side.hypot((along - long).max(-along).max(0.0))
        };
        let worst = (i + 1..j).max_by(|x, y| away(x).total_cmp(&away(y)));
        if let Some(k) = worst.filter(|k| away(k) > off) {
            keep[k % n] = true;
            todo.extend([(i, k), (k, j)]);
        }
    }
    (0..n).filter(|&i| keep[i]).map(|i| p[i]).collect()
}

/// True if two sides of the loop cross.
pub fn crosses_itself(p: &[P2]) -> bool {
    let n = p.len();
    let side = |a: P2, b: P2, c: P2| (b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0]);
    for i in 0..n {
        let (a, b) = (p[i], p[(i + 1) % n]);
        for j in i + 2..n {
            if i == 0 && j == n - 1 {
                continue;
            }
            let (c, d) = (p[j], p[(j + 1) % n]);
            if side(a, b, c) * side(a, b, d) < 0.0 && side(c, d, a) * side(c, d, b) < 0.0 {
                return true;
            }
        }
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn loose_pieces_make_a_rounded_rectangle() {
        // 20 x 10, radius 2, pieces out of order, turned round, ends 0.05 off
        let q = 2.0 * (1.0 - 0.5f64.sqrt());
        let mut s = vec![
            Curve::open(vec![[2.0, 0.0], [18.0, 0.0]]),
            Curve::open(vec![[17.95, 10.0], [2.0, 10.0]]),
            Curve::open(vec![[20.0, 2.0], [20.0, 8.0]]),
            Curve::open(vec![[0.0, 2.0], [0.0, 8.0]]),
            Curve::arc([0.0, 2.0], [q, q], [2.0, 0.0]),
            Curve::arc([18.0, 0.0], [20.0 - q, q], [20.0, 2.0]),
            Curve::arc([20.0, 8.0], [20.0 - q, 10.0 - q], [18.0, 10.0]),
            Curve::arc([0.0, 8.0], [q, 10.0 - q], [2.0, 10.0]),
        ];
        s.push(s[0].clone());
        s.push(Curve::circle([5.0, 5.0], 1.0));
        s.push(Curve::open(vec![[30.0, 0.0], [31.5, 0.0]]));
        let j = join(s);
        assert_eq!((j.loops.len(), j.loose.len()), (2, 1));
        assert!((j.gap - 0.05).abs() < 1e-9);
        let a = area(&j.loops[0].points);
        assert!((a - (200.0 - (4.0 - PI) * 4.0)).abs() < 0.5, "{a}");
        let r = rounded_rectangle(&simplify(&j.loops[0].points, 1e-3)).unwrap();
        assert!((r - 2.0).abs() < 0.1, "{r}");
        assert!(inside(&j.loops[0].points, [5.0, 5.0]));
    }

    #[test]
    fn arcs_go_the_way_of_their_middle() {
        let long = Curve::arc([1.0, 0.0], [-1.0, 0.0], [0.0, -1.0]);
        assert!(long.points.iter().any(|p| p[1] > 0.99));
        let back = Curve::arc([1.0, 0.0], [0.5f64.sqrt(), -(0.5f64.sqrt())], [0.0, -1.0]);
        assert!(back.points.iter().all(|p| p[1] < 1e-9));
        let hex = [0, 1, 2, 3, 4, 5].map(|i| {
            let a = f64::from(i) * PI / 3.0;
            [a.cos(), a.sin()]
        });
        assert_eq!(rounded_rectangle(&hex), None);
        let c = Curve::circle([0.0, 0.0], 10.0).points;
        let few = simplify(&c, 0.05);
        assert!(few.len() < 40 && (area(&few) - 100.0 * PI).abs() < 3.0);
        assert!(!crosses_itself(&few));
        assert!(crosses_itself(&[
            [0.0, 0.0],
            [1.0, 1.0],
            [1.0, 0.0],
            [0.0, 1.0]
        ]));
    }
}
