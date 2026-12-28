//! Faces and lines around a board and a slice, painted in the right order.
//!
//! Two planes divide the scene: the face of the board that one sees, and the slice. A face that
//! goes through the slice is cut there, so nothing shows through what hides it.

use egui::epaint::Vertex;
use egui::{pos2, Color32, Mesh, Painter, Shape, TextureId};
use lab_ui::render::{Fog, Sun};
use lab_ui::scene3d::{Camera, Scene, V3};
use std::sync::Arc;

/// Most corners of a face after a cut.
const CORNERS: usize = 10;

/// A plane n·v = d.
#[derive(Clone, Copy, Debug)]
pub struct Plane {
    pub n: V3,
    pub d: f32,
}

impl Plane {
    fn over(&self, p: V3) -> f32 {
        self.n.dot(p) - self.d
    }
}

#[derive(Clone, Copy)]
struct Face {
    p: [V3; CORNERS],
    c: [Color32; CORNERS],
    n: usize,
}

#[derive(Clone, Copy)]
struct Line {
    a: V3,
    b: V3,
    width: f32,
    color: Color32,
}

#[derive(Default)]
struct Bin {
    faces: Vec<Face>,
    lines: Vec<Line>,
}

/// Collects a frame; [`Stage::paint`] shows it.
pub struct Stage {
    pub cam: Camera,
    eye: V3,
    /// Toward the eye if it is infinitely far.
    back: V3,
    flat: bool,
    /// The board's upper face is the one in view.
    pub above: bool,
    /// Height of the face in view.
    level: f32,
    slice: Option<Plane>,
    /// Beyond and before the board's face, each beyond and before the slice.
    bins: [Bin; 4],
}

impl Stage {
    /// `bottom`: height of the board's lower face.
    pub fn new(cam: Camera, bottom: f32, slice: Option<Plane>) -> Self {
        let eye = cam.eye();
        let flat = cam.near().is_none();
        let above = if flat {
            cam.back().z >= 0.0
        } else {
            eye.z > 0.5 * bottom
        };
        let slice = slice.map(|s| {
            let side = if flat {
                s.n.dot(cam.back())
            } else {
                s.over(eye)
            };
            // the eye is on the positive side
            if side < 0.0 {
                Plane { n: -s.n, d: -s.d }
            } else {
                s
            }
        });
        Self {
            cam,
            eye,
            back: cam.back(),
            flat,
            above,
            level: if above { 0.0 } else { bottom },
            slice,
            bins: Default::default(),
        }
    }

    /// The outside of a face is turned to the eye.
    pub fn faces(&self, at: V3, normal: V3) -> bool {
        let to = if self.flat { self.back } else { self.eye - at };
        normal.dot(to) > 0.0
    }

    /// 0 beyond the board's face, 2 before it.
    fn side(&self, z: f32) -> usize {
        let over = if self.above {
            z - self.level
        } else {
            self.level - z
        };
        if over >= -1e-3 {
            2
        } else {
            0
        }
    }

    /// A flat convex face, corners in order.
    pub fn face(&mut self, p: &[V3], c: &[Color32]) {
        let n = p.len().min(c.len()).min(CORNERS - 2);
        if n < 3 {
            return;
        }
        let mut face = Face {
            p: [V3::ZERO; CORNERS],
            c: [Color32::TRANSPARENT; CORNERS],
            n,
        };
        face.p[..n].copy_from_slice(&p[..n]);
        face.c[..n].copy_from_slice(&c[..n]);
        let mid = p[..n].iter().fold(V3::ZERO, |m, q| m + *q) * (1.0 / n as f32);
        let side = self.side(mid.z);
        let Some(s) = self.slice else {
            self.bins[side].faces.push(face);
            return;
        };
        let over: Vec<f32> = p[..n].iter().map(|q| s.over(*q)).collect();
        let thin = 1e-4 * (1.0 + s.d.abs());
        if over.iter().all(|x| *x >= -thin) {
            self.bins[side + 1].faces.push(face);
        } else if over.iter().all(|x| *x <= thin) {
            self.bins[side].faces.push(face);
        } else {
            for (k, sign) in [(0, -1.0), (1, 1.0)] {
                let part = clip(&face, &over, sign);
                if part.n >= 3 {
                    self.bins[side + k].faces.push(part);
                }
            }
        }
    }

    pub fn line(&mut self, a: V3, b: V3, width: f32, color: Color32) {
        let side = self.side(0.5 * (a.z + b.z));
        let line = |a, b| Line { a, b, width, color };
        let Some(s) = self.slice else {
            self.bins[side].lines.push(line(a, b));
            return;
        };
        let (x, y) = (s.over(a), s.over(b));
        let near = |x: f32| usize::from(x >= 0.0);
        if x * y < -1e-6 {
            let m = a.lerp(b, x / (x - y));
            self.bins[side + near(x)].lines.push(line(a, m));
            self.bins[side + near(y)].lines.push(line(m, b));
        } else {
            self.bins[side + near(x + y)].lines.push(line(a, b));
        }
    }

    /// Paint from far to near. `sheet` puts in the slice beyond (false) or before (true) the
    /// board's face, `face` paints that face itself.
    pub fn paint(
        self,
        painter: &Painter,
        scene: &mut Scene,
        light: (Sun, Fog),
        sheet: impl Fn(&mut Scene, bool),
        face: impl FnOnce(&Painter),
    ) {
        let show = |bin: &Bin, scene: &mut Scene| {
            scene.clear(self.cam);
            (scene.sun, scene.fog) = light;
            put(bin, scene);
            scene.paint(painter);
        };
        let cut = |scene: &mut Scene, before| {
            scene.clear(self.cam);
            sheet(scene, before);
            scene.paint(painter);
        };
        let [a, b, c, d] = &self.bins;
        show(a, scene);
        cut(scene, false);
        show(b, scene);
        face(painter);
        show(c, scene);
        cut(scene, true);
        show(d, scene);
    }
}

fn put(bin: &Bin, scene: &mut Scene) {
    for f in &bin.faces {
        if f.n == 4 {
            let (p, c) = (&f.p, &f.c);
            scene.quad([p[0], p[1], p[2], p[3]], [c[0], c[1], c[2], c[3]]);
            continue;
        }
        for k in 1..f.n - 1 {
            let (p, c) = (&f.p, &f.c);
            scene.triangle([p[0], p[k], p[k + 1]], [c[0], c[k], c[k + 1]]);
        }
    }
    // in front of the faces they lie on
    scene.depth_bias = 0.6;
    for l in &bin.lines {
        scene.line(l.a, l.b, l.width, l.color);
    }
    scene.depth_bias = 0.0;
}

/// The part of a face on one side of a plane; `over`: height of each corner over it.
fn clip(f: &Face, over: &[f32], sign: f32) -> Face {
    let mut out = Face { n: 0, ..*f };
    let mut add = |p: V3, c: Color32| {
        if out.n < CORNERS {
            (out.p[out.n], out.c[out.n]) = (p, c);
            out.n += 1;
        }
    };
    for i in 0..f.n {
        let j = (i + 1) % f.n;
        let (x, y) = (sign * over[i], sign * over[j]);
        if x >= 0.0 {
            add(f.p[i], f.c[i]);
        }
        if x * y < 0.0 {
            let t = x / (x - y);
            add(f.p[i].lerp(f.p[j], t), blend(f.c[i], f.c[j], t));
        }
    }
    out
}

/// Like `lab_ui::theme::mix`, for colours that are not opaque.
fn blend(a: Color32, b: Color32, t: f32) -> Color32 {
    let f = |x: u8, y: u8| (f32::from(x) + (f32::from(y) - f32::from(x)) * t + 0.5) as u8;
    let (a, b) = (a.to_array(), b.to_array());
    Color32::from_rgba_premultiplied(f(a[0], b[0]), f(a[1], b[1]), f(a[2], b[2]), f(a[3], b[3]))
}

/// A picture on a flat piece of the scene, right in perspective, with its corners at `p`: that of
/// the first pixel, the end of the first row, and on round.
pub fn picture(painter: &Painter, cam: &Camera, (tex, tint): (TextureId, Color32), p: [V3; 4]) {
    // cells along each side
    let n = 24;
    let lens = cam.lens();
    let q = p.map(|p| lens.view(p));
    let mut mesh = Mesh::with_texture(tex);
    let mut near = Vec::with_capacity((n + 1) * (n + 1));
    for j in 0..=n {
        for i in 0..=n {
            let (s, t) = (i as f32 / n as f32, j as f32 / n as f32);
            let v = q[0].lerp(q[1], s).lerp(q[3].lerp(q[2], s), t);
            near.push(v.z < lens.near);
            mesh.vertices.push(Vertex {
                pos: lens.screen(v),
                uv: pos2(s, t),
                color: tint,
            });
        }
    }
    let w = n + 1;
    for j in 0..n {
        for i in 0..n {
            let k = j * w + i;
            let cell = [k, k + 1, k + w + 1, k + w];
            if cell.iter().any(|i| near[*i]) {
                continue;
            }
            let [a, b, c, d] = cell.map(|i| i as u32);
            mesh.indices.extend([a, b, c, a, c, d]);
        }
    }
    painter.add(Shape::Mesh(Arc::new(mesh)));
}

#[cfg(test)]
mod tests {
    use super::*;
    use lab_ui::scene3d::v3;

    #[test]
    fn a_face_through_the_slice_is_cut_in_two() {
        let mut cam = Camera::new(V3::ZERO, 0.0, 0.5, 100.0);
        cam.set_viewport(egui::Rect::from_min_size(
            egui::Pos2::ZERO,
            egui::vec2(400.0, 300.0),
        ));
        let slice = Plane { n: V3::X, d: 1.0 };
        let mut s = Stage::new(cam, -1.6, Some(slice));
        assert!(s.above);
        let c = [Color32::WHITE; 4];
        let quad = |z: f32| {
            [
                v3(-4.0, 0.0, z),
                v3(4.0, 0.0, z),
                v3(4.0, 2.0, z),
                v3(-4.0, 2.0, z),
            ]
        };
        s.face(&quad(3.0), &c);
        s.face(&quad(-3.0), &c);
        let n = |k: usize| s.bins[k].faces.len();
        assert_eq!([n(0), n(1), n(2), n(3)], [1, 1, 1, 1]);
        // the eye is at large x: beyond the slice is x below 1
        let f = &s.bins[2].faces[0];
        assert!(f.p[..f.n].iter().all(|p| p.x <= 1.0 + 1e-5));
        let g = &s.bins[3].faces[0];
        assert!(g.p[..g.n].iter().all(|p| p.x >= 1.0 - 1e-5));
    }
}
