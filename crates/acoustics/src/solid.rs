//! Board, cans, blocks and bodies as they look, and what the mouse is over.

use egui::{Color32, Pos2};
use lab_ui::scene3d::{v3, Camera, Light, V3};
use lab_ui::theme::mix;
use lab_ui::Palette;
use parts::{Part, Port, Scene, Shape};
use std::f32::consts::TAU;

use crate::setup::{ground, seen, VIEW};
use crate::stage::Stage;

/// Longest side of one painted piece, millimetres: small ones sort well.
const PIECE: f32 = 9.0;
/// Sides of a painted can.
const ROUND: usize = 44;

/// Colours of things.
pub struct Paints {
    pub mask: Color32,
    pub silk: Color32,
    pub gold: Color32,
    pub hole: Color32,
    pub edge: Color32,
    sleeve: Color32,
    stripe: Color32,
    metal: Color32,
    case: Color32,
    body: Color32,
}

impl Paints {
    pub fn new(pal: &Palette) -> Self {
        let c = |r, g, b| pal.tint(Color32::from_rgb(r, g, b));
        if pal.dark {
            Self {
                mask: c(22, 92, 66),
                silk: c(196, 210, 202),
                gold: c(222, 178, 84),
                hole: c(10, 12, 12),
                edge: c(150, 138, 92),
                sleeve: c(58, 74, 118),
                stripe: c(176, 184, 200),
                metal: c(186, 192, 202),
                case: c(74, 79, 92),
                body: c(128, 120, 134),
            }
        } else {
            Self {
                mask: c(38, 124, 88),
                silk: c(236, 244, 238),
                gold: c(206, 158, 62),
                hole: c(18, 22, 22),
                edge: c(186, 172, 118),
                sleeve: c(52, 70, 122),
                stripe: c(206, 212, 226),
                metal: c(206, 210, 218),
                case: c(82, 86, 98),
                body: c(140, 132, 146),
            }
        }
    }
}

/// Lower and upper end of a part, millimetres.
pub fn heights(scene: &Scene, p: &Part) -> [f32; 2] {
    let t = scene.thickness() as f32 * VIEW;
    let lift = p.lift as f32 * VIEW;
    let up = match &p.shape {
        Shape::Board { thickness, .. } => return [-(*thickness as f32) * VIEW, 0.0],
        Shape::Block { height, .. } | Shape::Can { height, .. } => *height as f32 * VIEW,
        Shape::Body { surface, scale, .. } => {
            let top = surface.nodes.iter().map(|q| q[2]).fold(0.0, f64::max);
            (top * scale) as f32 * VIEW
        }
    };
    if p.bottom {
        [-t - lift - up, -t - lift]
    } else {
        [lift, lift + up]
    }
}

/// Corners of the board's outline, counter-clockwise, metres.
pub fn outline(p: &Part) -> Vec<[f64; 2]> {
    let Shape::Board {
        width,
        depth,
        corner,
        outline,
        ..
    } = &p.shape
    else {
        return Vec::new();
    };
    let at = |x: f64, y: f64| [p.x + x, p.y + y];
    if !outline.is_empty() {
        return outline
            .iter()
            .map(|q| at(q[0] * width, q[1] * depth))
            .collect();
    }
    let r = corner.min(0.5 * width).min(0.5 * depth);
    let steps = if r > 0.0 { 8 } else { 0 };
    let mut out = Vec::new();
    for (k, (sx, sy)) in [(1.0, 1.0), (-1.0, 1.0), (-1.0, -1.0), (1.0, -1.0)]
        .into_iter()
        .enumerate()
    {
        let (cx, cy) = (sx * (0.5 * width - r), sy * (0.5 * depth - r));
        for i in 0..=steps {
            let a = (k as f64 + i as f64 / f64::from(steps.max(1))) * std::f64::consts::FRAC_PI_2;
            out.push(at(cx + r * a.cos(), cy + r * a.sin()));
        }
        if steps == 0 {
            // one corner, not two of the same
            out.truncate(k + 1);
            out[k] = at(cx, cy);
        }
    }
    out
}

/// The narrow sides of the board.
pub fn rim(stage: &mut Stage, p: &Part, paints: &Paints, light: &Light) {
    let Shape::Board { thickness, .. } = p.shape else {
        return;
    };
    let low = -(thickness as f32) * VIEW;
    let all = outline(p);
    for (i, a) in all.iter().enumerate() {
        let b = all[(i + 1) % all.len()];
        let [a, b] = [*a, b].map(|q| seen([q[0], q[1], 0.0]));
        let along = b - a;
        let n = v3(along.y, -along.x, 0.0).norm();
        if along.len() < 1e-6 || !stage.faces(a, n) {
            continue;
        }
        let c = light.shade(paints.edge, n, 0.0);
        let pieces = (along.len() / PIECE).ceil().max(1.0) as usize;
        for k in 0..pieces {
            let [p, q] = [k, k + 1].map(|k| a.lerp(b, k as f32 / pieces as f32));
            let down = |v: V3| V3 { z: low, ..v };
            stage.face(&[down(p), down(q), q, p], &[c; 4]);
        }
    }
}

/// A part in the colours of its kind. `lit`: chosen or under the mouse.
pub fn part(
    stage: &mut Stage,
    scene: &Scene,
    p: &Part,
    paints: &Paints,
    light: &Light,
    lit: Option<Color32>,
) {
    let [lo, hi] = heights(scene, p);
    match &p.shape {
        Shape::Board { .. } => {}
        Shape::Can { diameter, .. } => {
            let r = 0.5 * *diameter as f32 * VIEW;
            can(
                stage,
                seen([p.x, p.y, 0.0]),
                r,
                [lo, hi],
                p.bottom,
                paints,
                light,
            );
        }
        Shape::Block { width, depth, .. } => {
            let half = [0.5 * *width as f32 * VIEW, 0.5 * *depth as f32 * VIEW];
            block(stage, p, half, [lo, hi], paints.case, light);
        }
        Shape::Body { surface, scale, .. } => {
            for t in 0..surface.triangles.len() {
                let q = surface.corners(t).map(|c| place(scene, p, c, *scale));
                let n = (q[1] - q[0]).cross(q[2] - q[0]).norm();
                if stage.faces(q[0], n) {
                    stage.face(&q, &[light.shade(paints.body, n, 0.12); 3]);
                }
            }
        }
    }
    if let Some(c) = lit {
        frame(stage, p, [lo, hi], c);
    }
}

/// A point of a body in the scene.
fn place(scene: &Scene, p: &Part, q: parts::V3, scale: f64) -> V3 {
    let [x, y, z] = q.map(|v| v * scale);
    // on the lower face it is turned over about its x axis
    let (y, z) = if p.bottom { (-y, -z) } else { (y, z) };
    let (s, c) = p.turn.sin_cos();
    let base = if p.bottom {
        -scene.thickness() - p.lift
    } else {
        p.lift
    };
    seen([p.x + x * c - y * s, p.y + x * s + y * c, base + z])
}

fn can(
    stage: &mut Stage,
    at: V3,
    r: f32,
    [lo, hi]: [f32; 2],
    bottom: bool,
    paints: &Paints,
    light: &Light,
) {
    let spot = |a: f32, r: f32, z: f32| v3(at.x + r * a.cos(), at.y + r * a.sin(), z);
    let angle = |i: usize| i as f32 / ROUND as f32 * TAU;
    let rows = ((hi - lo) / PIECE).ceil().max(1.0) as usize;
    for i in 0..ROUND {
        let (a, b) = (angle(i), angle(i + 1));
        let mid = 0.5 * (a + b);
        let n = v3(mid.cos(), mid.sin(), 0.0);
        if !stage.faces(spot(mid, r, 0.5 * (lo + hi)), n) {
            continue;
        }
        // the band that marks the minus lead
        let own = if (mid - 0.62 * TAU).abs() < 0.3 {
            paints.stripe
        } else {
            paints.sleeve
        };
        let c = [a, b].map(|a| light.shade(own, v3(a.cos(), a.sin(), 0.0), 0.35));
        for k in 0..rows {
            let z = [k, k + 1].map(|k| lo + (hi - lo) * k as f32 / rows as f32);
            let q = [
                spot(a, r, z[0]),
                spot(b, r, z[0]),
                spot(b, r, z[1]),
                spot(a, r, z[1]),
            ];
            stage.face(&q, &[c[0], c[1], c[1], c[0]]);
        }
    }
    for (z, up) in [(hi, V3::Z), (lo, -V3::Z)] {
        let centre = v3(at.x, at.y, z);
        if !stage.faces(centre, up) {
            continue;
        }
        // bare metal at the far end
        let far = (up.z > 0.0) != bottom;
        let inner = if far { 0.86 * r } else { 0.0 };
        let (metal, sleeve) = (
            light.shade(paints.metal, up, 0.25),
            light.shade(paints.sleeve, up, 0.1),
        );
        for i in 0..ROUND {
            let (a, b) = (angle(i), angle(i + 1));
            let (p, q) = (spot(a, r, z), spot(b, r, z));
            if inner > 0.0 {
                let (s, t) = (spot(a, inner, z), spot(b, inner, z));
                stage.face(&[s, p, q, t], &[sleeve; 4]);
                stage.face(&[centre, s, t], &[metal; 3]);
            } else {
                stage.face(&[centre, p, q], &[sleeve; 3]);
            }
        }
        if far {
            // the score that lets go under pressure
            let c = mix(metal, Color32::BLACK, 0.28);
            for a in [0.4, 0.4 + 0.25 * TAU] {
                stage.line(
                    spot(a, 0.62 * r, z),
                    spot(a + 0.5 * TAU, 0.62 * r, z),
                    1.2,
                    c,
                );
            }
        }
    }
}

/// Corners of a block's footprint, counter-clockwise.
fn footprint(p: &Part, half: [f32; 2]) -> [V3; 4] {
    let (s, c) = (p.turn as f32).sin_cos();
    let at = seen([p.x, p.y, 0.0]);
    [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)].map(|(u, v)| {
        let (x, y) = (u * half[0], v * half[1]);
        at + v3(x * c - y * s, x * s + y * c, 0.0)
    })
}

fn block(
    stage: &mut Stage,
    p: &Part,
    half: [f32; 2],
    [lo, hi]: [f32; 2],
    own: Color32,
    light: &Light,
) {
    let foot = footprint(p, half);
    let at = |i: usize, z: f32| V3 { z, ..foot[i % 4] };
    let mut faces: Vec<[V3; 4]> = (0..4)
        .map(|i| [at(i, lo), at(i + 1, lo), at(i + 1, hi), at(i, hi)])
        .collect();
    faces.push([at(0, hi), at(1, hi), at(2, hi), at(3, hi)]);
    faces.push([at(3, lo), at(2, lo), at(1, lo), at(0, lo)]);
    let line = mix(own, Color32::WHITE, 0.22);
    for q in faces {
        let n = (q[1] - q[0]).cross(q[3] - q[0]).norm();
        if !stage.faces(q[0], n) {
            continue;
        }
        let c = light.shade(own, n, 0.12);
        let [m, k] = [(q[1] - q[0]).len(), (q[3] - q[0]).len()]
            .map(|l| (l / PIECE).ceil().clamp(1.0, 40.0) as usize);
        let spot = |i: usize, j: usize| {
            let (s, t) = (i as f32 / m as f32, j as f32 / k as f32);
            q[0].lerp(q[1], s).lerp(q[3].lerp(q[2], s), t)
        };
        for j in 0..k {
            for i in 0..m {
                let piece = [
                    spot(i, j),
                    spot(i + 1, j),
                    spot(i + 1, j + 1),
                    spot(i, j + 1),
                ];
                stage.face(&piece, &[c; 4]);
            }
        }
        for i in 0..4 {
            pieces(stage, q[i], q[(i + 1) % 4], 1.0, line);
        }
    }
}

/// A line in short pieces, so that each sorts well.
pub fn pieces(stage: &mut Stage, a: V3, b: V3, width: f32, c: Color32) {
    let n = ((b - a).len() / PIECE).ceil().clamp(1.0, 60.0) as usize;
    for k in 0..n {
        let [p, q] = [k, k + 1].map(|k| a.lerp(b, k as f32 / n as f32));
        stage.line(p, q, width, c);
    }
}

/// Only the lines around a part.
pub fn outline_only(stage: &mut Stage, scene: &Scene, p: &Part, c: Color32) {
    frame(stage, p, heights(scene, p), c);
}

/// Lines around a chosen part.
fn frame(stage: &mut Stage, p: &Part, [lo, hi]: [f32; 2], c: Color32) {
    let ring: Vec<V3> = match &p.shape {
        Shape::Can { diameter, .. } => {
            let (r, at) = (0.5 * *diameter as f32 * VIEW + 0.05, seen([p.x, p.y, 0.0]));
            let spot = |i: usize| {
                let a = i as f32 / ROUND as f32 * TAU;
                at + v3(r * a.cos(), r * a.sin(), 0.0)
            };
            (0..ROUND).map(spot).collect()
        }
        Shape::Block { width, depth, .. } => {
            let half = [width, depth].map(|w| 0.5 * *w as f32 * VIEW + 0.05);
            footprint(p, half).into()
        }
        Shape::Body { surface, scale, .. } => {
            let half = [0, 1].map(|k| {
                let far = surface.nodes.iter().map(|q| q[k].abs()).fold(0.0, f64::max);
                (far * scale) as f32 * VIEW
            });
            footprint(p, half).into()
        }
        Shape::Board { .. } => return,
    };
    for z in [lo, hi] {
        for (i, a) in ring.iter().enumerate() {
            let b = ring[(i + 1) % ring.len()];
            pieces(stage, V3 { z, ..*a }, V3 { z, ..b }, 2.0, c);
        }
    }
    if ring.len() == 4 {
        for a in ring {
            pieces(stage, V3 { z: lo, ..a }, V3 { z: hi, ..a }, 2.0, c);
        }
    }
}

/// A ray from the eye through a point of the screen.
#[derive(Clone, Copy, Debug)]
pub struct Ray {
    from: V3,
    to: V3,
}

impl Ray {
    pub fn new(cam: &Camera, at: Pos2) -> Self {
        let lens = cam.lens();
        let d = at - lens.centre;
        // pixels per unit one unit away
        let s = lens.scale(1.0);
        let off = lens.right * (d.x / s) + lens.up * (-d.y / s);
        if cam.near().is_none() {
            Self {
                from: lens.eye + off,
                to: lens.forward,
            }
        } else {
            Self {
                from: lens.eye,
                to: lens.forward + off,
            }
        }
    }

    /// Where it meets the height `z`, before the eye.
    pub fn meets(&self, z: f32) -> Option<V3> {
        let t = (z - self.from.z) / self.to.z;
        (t.is_finite() && t > 0.0).then(|| self.from + self.to * t)
    }

    /// How far it goes until it meets a box that stands on the board, turned by `turn`.
    fn box_at(&self, at: V3, turn: f32, half: [f32; 2], [lo, hi]: [f32; 2]) -> Option<f32> {
        let (s, c) = turn.sin_cos();
        let back = |v: V3| v3(v.x * c + v.y * s, v.y * c - v.x * s, v.z);
        let (o, d) = (back(self.from - at), back(self.to));
        let (mut near, mut far) = (0.0f32, f32::INFINITY);
        for (o, d, lo, hi) in [
            (o.x, d.x, -half[0], half[0]),
            (o.y, d.y, -half[1], half[1]),
            (o.z, d.z, lo, hi),
        ] {
            if d.abs() < 1e-9 {
                if o < lo || o > hi {
                    return None;
                }
                continue;
            }
            let (a, b) = ((lo - o) / d, (hi - o) / d);
            near = near.max(a.min(b));
            far = far.min(a.max(b));
        }
        (near <= far).then_some(near)
    }

    fn round_at(&self, at: V3, r: f32, [lo, hi]: [f32; 2]) -> Option<f32> {
        let o = self.from - at;
        let (a, b) = (
            self.to.x * self.to.x + self.to.y * self.to.y,
            o.x * self.to.x + o.y * self.to.y,
        );
        let c = o.x * o.x + o.y * o.y - r * r;
        let side = (b * b - a * c >= 0.0 && a > 1e-12).then(|| (-b - (b * b - a * c).sqrt()) / a);
        let side = side.filter(|t| {
            let z = self.from.z + self.to.z * t;
            *t > 0.0 && z >= lo && z <= hi
        });
        let lids = [lo, hi].into_iter().filter_map(|z| {
            let t = (z - self.from.z) / self.to.z;
            let p = self.from + self.to * t;
            (t > 0.0 && (p.x - at.x).hypot(p.y - at.y) <= r).then_some(t)
        });
        lids.chain(side).min_by(f32::total_cmp)
    }

    fn part(&self, scene: &Scene, p: &Part) -> Option<f32> {
        let z = heights(scene, p);
        let at = seen([p.x, p.y, 0.0]);
        let half = |w: f64| 0.5 * w as f32 * VIEW;
        match &p.shape {
            Shape::Board { width, depth, .. } => {
                self.box_at(at, 0.0, [half(*width), half(*depth)], z)
            }
            Shape::Can { diameter, .. } => self.round_at(at, half(*diameter), z),
            Shape::Block { width, depth, .. } => {
                self.box_at(at, p.turn as f32, [half(*width), half(*depth)], z)
            }
            Shape::Body { surface, scale, .. } => {
                let far = |k: usize| surface.nodes.iter().map(|q| q[k].abs()).fold(0.0, f64::max);
                let half = [0, 1].map(|k| (far(k) * scale) as f32 * VIEW);
                self.box_at(at, p.turn as f32, half, z)
            }
        }
    }

    pub fn at(&self, t: f32) -> V3 {
        self.from + self.to * t
    }
}

/// What a ray meets first.
#[derive(Clone, Debug, PartialEq)]
pub struct Hit {
    pub name: String,
    pub at: V3,
}

/// Microphone or part under a point of the screen.
pub fn hit(scene: &Scene, cam: &Camera, at: Pos2) -> Option<Hit> {
    let ray = Ray::new(cam, at);
    let parts = scene.parts.iter().filter(|p| p.on);
    let first = parts.filter_map(|p| Some((ray.part(scene, p)?, p)));
    let first = first.min_by(|a, b| a.0.total_cmp(&b.0));
    let board = first
        .as_ref()
        .is_none_or(|(_, p)| matches!(p.shape, Shape::Board { .. }));
    if board {
        let above = ray.from.z > 0.0;
        let port = |p: &Port| {
            let q = seen(scene.place(p).0);
            let (s, _) = cam.project(q).filter(|_| p.bottom != above)?;
            let far = (s - at).length();
            let size = p.radius as f32 * VIEW * cam.lens().scale(cam.to_view(q).z);
            (far < size.max(8.0)).then_some((far, p.name.clone(), q))
        };
        let near = scene.ports.iter().filter_map(port);
        if let Some((_, name, at)) = near.min_by(|a, b| a.0.total_cmp(&b.0)) {
            return Some(Hit { name, at });
        }
    }
    let (t, p) = first.filter(|_| !board)?;
    Some(Hit {
        name: p.name.clone(),
        at: ray.at(t),
    })
}

/// Clamp a place to the board, on tenths of a millimetre.
pub fn on_board(scene: &Scene, at: [f64; 2]) -> [f64; 2] {
    let Some((mid, size)) = ground(scene) else {
        return at;
    };
    [0, 1].map(|k| {
        let x = at[k].clamp(mid[k] - 0.5 * size[k], mid[k] + 0.5 * size[k]);
        let tenths = (x * 1e4).round();
        // 0.0123, not 0.012300000000000002
        tenths / 1e4
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::setup::camera;
    use egui::Rect;

    #[test]
    fn the_mouse_finds_parts_and_microphones() {
        let scene = Scene::bat16();
        let mut cam = camera(&scene);
        cam.set_viewport(Rect::from_min_size(Pos2::ZERO, egui::vec2(900.0, 700.0)));
        for (name, z) in [("c1", 20.0), ("c3", 12.0), ("m1", 0.0), ("m16", 0.0)] {
            let at = |n: &str| scene.get(&format!("{name}.{n}")).unwrap();
            let p = seen([at("x"), at("y"), 0.0]) + V3::Z * z;
            let (q, _) = cam.project(p).unwrap();
            let found = hit(&scene, &cam, q).unwrap();
            assert_eq!(found.name, name);
        }
        let (q, _) = cam.project(seen([-0.05, 0.01, 0.0])).unwrap();
        assert_eq!(hit(&scene, &cam, q), None, "bare board");
        assert_eq!(hit(&scene, &cam, egui::pos2(2.0, 2.0)), None);
        // the ray goes back to where the point came from
        let p = Ray::new(&cam, q).meets(0.0).unwrap();
        assert!((p - v3(-50.0, 10.0, 0.0)).len() < 0.02, "{p:?}");
    }

    #[test]
    fn a_square_board_has_four_corners() {
        let mut s = Scene::bat16();
        assert_eq!(outline(&s.parts[0]).len(), 36);
        s.set("board.corner", 0.0);
        let o = outline(&s.parts[0]);
        assert_eq!(o.len(), 4);
        let area: f64 = (0..4)
            .map(|i| o[i][0] * o[(i + 1) % 4][1] - o[(i + 1) % 4][0] * o[i][1])
            .sum();
        assert!(
            (0.5 * area - 0.13 * 0.085).abs() < 1e-12,
            "counter-clockwise"
        );
    }
}
