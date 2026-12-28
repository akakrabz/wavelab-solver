//! Makes room between parts: real boards have bodies that touch or overlap, the mesher needs air.

use crate::plane::P2;
use crate::{Part, Scene, Shape};

const MM: f64 = 1e-3;
/// Least gap between two parts. Narrower ones need tiny triangles and mean nothing to sound.
const GAP: f64 = 0.3 * MM;
/// Parts that overlap by less than this are trimmed, not switched off.
const DEEP: f64 = 0.6 * MM;

/// What was changed.
#[derive(Default)]
pub struct Changes {
    /// Trimmed parts, and by how much at most, metres.
    pub trimmed: Vec<String>,
    pub most: f64,
    /// Switched off, and the part in the way.
    pub off: Vec<(String, String)>,
    /// Switched off because a sound hole opens there.
    pub over_port: Vec<(String, String)>,
}

fn half(p: &Part) -> Option<P2> {
    match p.shape {
        Shape::Block { width, depth, .. } => Some([0.5 * width, 0.5 * depth]),
        Shape::Can { diameter, .. } => Some([0.5 * diameter; 2]),
        _ => None,
    }
}

fn is_can(p: &Part) -> bool {
    matches!(p.shape, Shape::Can { .. })
}

fn volume(p: &Part) -> f64 {
    let Some([a, b]) = half(p) else { return 0.0 };
    match p.shape {
        Shape::Block { height, .. } | Shape::Can { height, .. } => 4.0 * a * b * height,
        _ => 0.0,
    }
}

/// How far a part reaches along a direction.
fn reach(p: &Part, u: P2) -> f64 {
    let [a, b] = half(p).unwrap_or([0.0; 2]);
    if is_can(p) {
        return a;
    }
    let (s, c) = p.turn.sin_cos();
    a * (u[0] * c + u[1] * s).abs() + b * (u[1] * c - u[0] * s).abs()
}

/// The widest gap between two convex outlines over the directions that count (separating axes),
/// below zero if they overlap, and its direction from `a` to `b`.
fn between(a: &Part, b: &Part) -> (f64, P2) {
    let d = [b.x - a.x, b.y - a.y];
    let mut ways: Vec<P2> = Vec::new();
    for p in [a, b] {
        if !is_can(p) {
            let (s, c) = p.turn.sin_cos();
            ways.extend([[c, s], [-s, c]]);
        }
    }
    // a round part and a corner: the line between them
    for (round, other) in [(a, b), (b, a)] {
        if is_can(round) {
            let [w, h] = half(other).unwrap_or([0.0; 2]);
            let (s, c) = other.turn.sin_cos();
            let r = [round.x - other.x, round.y - other.y];
            let q = [r[0] * c + r[1] * s, r[1] * c - r[0] * s];
            let q = if is_can(other) {
                q
            } else {
                [q[0] - q[0].clamp(-w, w), q[1] - q[1].clamp(-h, h)]
            };
            let l = q[0].hypot(q[1]);
            if l > 1e-9 {
                ways.push([(q[0] * c - q[1] * s) / l, (q[0] * s + q[1] * c) / l]);
            }
        }
    }
    if ways.is_empty() {
        ways.push([1.0, 0.0]);
    }
    let mut best = (f64::MIN, [1.0, 0.0]);
    for u in ways {
        let along = d[0] * u[0] + d[1] * u[1];
        let u = if along < 0.0 { [-u[0], -u[1]] } else { u };
        let gap = along.abs() - reach(a, u) - reach(b, u);
        if gap > best.0 {
            best = (gap, u);
        }
    }
    best
}

/// Takes `by` off the side of a part that looks along `u`. False if it cannot spare that.
fn trim(p: &mut Part, u: P2, by: f64) -> bool {
    let (s, c) = p.turn.sin_cos();
    let own = [u[0] * c + u[1] * s, u[1] * c - u[0] * s];
    match &mut p.shape {
        Shape::Block { width, depth, .. } => {
            let k = usize::from(own[1].abs() > own[0].abs());
            // cutting an oblique side takes more
            let by = by / own[k].abs().max(0.5);
            let side = if k == 0 { width } else { depth };
            if by > 0.25 * *side {
                return false;
            }
            *side -= by;
            let shift = -0.5 * by * own[k].signum();
            let v = if k == 0 { [c, s] } else { [-s, c] };
            p.x += shift * v[0];
            p.y += shift * v[1];
            true
        }
        Shape::Can { diameter, .. } => {
            // a can stays where it is
            if 2.0 * by > 0.1 * *diameter {
                return false;
            }
            *diameter -= 2.0 * by;
            true
        }
        _ => false,
    }
}

pub fn make_room(scene: &mut Scene) -> Changes {
    let mut out = Changes::default();
    for port in &scene.ports {
        let spot = Shape::Can {
            diameter: 2.0 * port.radius,
            height: 0.0,
        };
        let spot = Part::new("", spot, port.x, port.y);
        for p in &mut scene.parts {
            if p.on && p.bottom == port.bottom && half(p).is_some() && between(p, &spot).0 < GAP {
                p.on = false;
                out.over_port.push((p.name.clone(), port.name.clone()));
            }
        }
    }
    let mut order: Vec<usize> = (0..scene.parts.len())
        .filter(|&i| scene.parts[i].on && half(&scene.parts[i]).is_some())
        .collect();
    // large ones stay as they are, round ones too if that costs little
    let weight = |p: &Part| volume(p) * if is_can(p) { 4.0 } else { 1.0 };
    order.sort_by(|&a, &b| weight(&scene.parts[b]).total_cmp(&weight(&scene.parts[a])));
    let mut kept: Vec<Part> = Vec::new();
    for i in order {
        let mut p = scene.parts[i].clone();
        let mut cut = 0.0f64;
        let mut tries = 0;
        let in_way = loop {
            let near = kept.iter().filter(|k| k.bottom == p.bottom);
            let worst = near
                .map(|k| (k, between(k, &p)))
                .filter(|(_, (gap, _))| *gap < GAP - 1e-9)
                .min_by(|a, b| a.1 .0.total_cmp(&b.1 .0));
            let Some((k, (gap, u))) = worst else {
                break None;
            };
            tries += 1;
            let by = GAP - gap;
            if gap < -DEEP || tries > 8 || !trim(&mut p, [-u[0], -u[1]], by) {
                break Some(k.name.clone());
            }
            cut = cut.max(by);
        };
        match in_way {
            Some(k) => {
                scene.parts[i].on = false;
                out.off.push((p.name.clone(), k));
            }
            None => {
                if cut > 0.0 {
                    out.trimmed.push(p.name.clone());
                    out.most = out.most.max(cut);
                    scene.parts[i] = p.clone();
                }
                kept.push(p);
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn block(name: &str, x: f64, w: f64, turn: f64) -> Part {
        let shape = Shape::Block {
            width: w * MM,
            depth: 4.0 * MM,
            height: 2.0 * MM,
        };
        let mut p = Part::new(name, shape, x * MM, 0.0);
        p.turn = turn;
        p
    }

    #[test]
    fn touching_parts_get_air_and_buried_ones_go() {
        let can = Shape::Can {
            diameter: 10.0 * MM,
            height: 9.0 * MM,
        };
        let mut s = Scene {
            parts: vec![
                Part::new("c1", can, 0.0, 0.0),
                block("touches", 7.0, 4.0, 0.0),
                block("inside", 2.0, 3.0, 0.3),
                block("free", 20.0, 4.0, 1.0),
            ],
            ports: Vec::new(),
        };
        let c = make_room(&mut s);
        assert_eq!(c.trimmed, ["touches"]);
        assert_eq!(c.off, [("inside".to_string(), "c1".to_string())]);
        assert!((between(&s.parts[0], &s.parts[1]).0 - GAP).abs() < 1e-9);
        // the far side did not move
        assert!(
            (s.get("touches.x").unwrap() + 0.5 * s.get("touches.width").unwrap() - 9.0 * MM).abs()
                < 1e-9
        );
        assert!(s.parts[0].on && s.parts[1].on && !s.parts[2].on && s.parts[3].on);
    }
}
