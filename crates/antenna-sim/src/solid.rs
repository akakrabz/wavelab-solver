//! 3-D pattern surface, painter only.

use egui::{
    pos2, vec2, Align2, Color32, FontId, Mesh, Painter, Pos2, Rect, Sense, Shape, Stroke, Ui,
};
use lab_ui::plot::arrow;
use lab_ui::render::plate;
use lab_ui::scene3d::{v3, zero_line, Light, Shadow, V3};
use lab_ui::{fmt, Palette};
use rf_core::{Antenna, ArrayAxis, Element, Symmetry};
use std::f64::consts::{PI, TAU};
use std::rc::Rc;

use crate::state::{AntennaState, Scale, Solved};

/// Ground under the pattern.
const GROUND: f32 = -1.12;

/// Pattern sampled on a sphere grid.
///
/// The grid's pole is the array axis.
pub struct Surface {
    /// Rings from pole to pole.
    rings: usize,
    /// Points around each ring.
    around: usize,
    dir: Vec<V3>,
    /// Field relative to the maximum.
    level: Vec<f32>,
}

impl Surface {
    pub fn new(sol: &Solved) -> Self {
        let ant = &sol.ant;
        let arr = &ant.array;
        // evenly in angle, for round caps
        let mut polar: Vec<f64> = (0..=60).map(|k| PI * k as f64 / 60.0).collect();
        let pole_x = arr.n > 1 && arr.axis == ArrayAxis::X;
        if arr.n > 1 {
            // evenly in cos γ: same per lobe
            let lobes = arr.n as f64 * arr.kd() / PI;
            let extra = ((6.0 * lobes) as usize).clamp(24, 420);
            polar.extend((1..extra).map(|k| (1.0 - 2.0 * k as f64 / extra as f64).acos()));
            polar.sort_by(f64::total_cmp);
            polar.dedup_by(|a, b| (*a - *b).abs() < 1e-3);
        }
        let around = if ant.symmetry() == Symmetry::Sphere {
            48
        } else {
            72
        };
        let mut dir = Vec::with_capacity(polar.len() * around);
        let mut level = Vec::with_capacity(polar.len() * around);
        for a in &polar {
            for j in 0..around {
                let b = TAU * j as f64 / around as f64;
                let (s, c) = a.sin_cos();
                let v = if pole_x {
                    [c, s * b.cos(), s * b.sin()]
                } else {
                    [s * b.cos(), s * b.sin(), c]
                };
                dir.push(V3::from_f64(v));
                level.push(sol.level_along(v) as f32);
            }
        }
        Self {
            rings: polar.len(),
            around,
            dir,
            level,
        }
    }

    /// Every quad of the grid.
    fn cells(&self) -> impl Iterator<Item = [usize; 4]> {
        let n = self.around;
        (0..self.rings - 1).flat_map(move |i| {
            (0..n).map(move |j| {
                let k = (j + 1) % n;
                [i * n + j, (i + 1) * n + j, (i + 1) * n + k, i * n + k]
            })
        })
    }
}

impl AntennaState {
    /// The surface grid, rebuilt on change.
    fn surface_for(&mut self, sol: &Solved) -> Rc<Surface> {
        match &self.surface {
            Some((ant, s)) if *ant == sol.ant => s.clone(),
            _ => {
                let s = Rc::new(Surface::new(sol));
                self.surface = Some((sol.ant, s.clone()));
                s
            }
        }
    }
}

/// Orthographic camera looking at the origin.
struct Camera {
    right: V3,
    up: V3,
    /// From the origin toward the eye.
    eye: V3,
    center: Pos2,
    /// Pixels per unit length.
    zoom: f32,
}

impl Camera {
    fn new(yaw: f32, pitch: f32, center: Pos2, zoom: f32) -> Self {
        let (sy, cy) = yaw.sin_cos();
        let (sp, cp) = pitch.sin_cos();
        Self {
            right: v3(-sy, cy, 0.0),
            up: v3(-sp * cy, -sp * sy, cp),
            eye: v3(cp * cy, cp * sy, sp),
            center,
            zoom,
        }
    }

    fn project(&self, p: V3) -> Pos2 {
        self.center + vec2(p.dot(self.right), -p.dot(self.up)) * self.zoom
    }
}

/// Eye elevation, radians.
pub(crate) const PITCH: std::ops::RangeInclusive<f32> = -1.5..=1.5;

/// Draw the surface; drags rotate it.
pub fn draw(ui: &mut Ui, st: &mut AntennaState, sol: &Solved, rect: Rect) {
    let pal = Palette::of(ui);
    let painter = ui.painter_at(rect);
    plate(&painter, rect, 2.0, &pal);
    let resp = ui
        .interact(rect, ui.scope_id().with("antenna_solid"), Sense::drag())
        .on_hover_cursor(egui::CursorIcon::Grab);
    if resp.dragged() {
        let d = resp.drag_delta();
        st.yaw -= 0.01 * d.x;
        st.pitch = (st.pitch + 0.01 * d.y).clamp(*PITCH.start(), *PITCH.end());
    }
    let surf = st.surface_for(sol);
    let side = rect.width().min(rect.height());
    let center = rect.center() + vec2(0.0, 6.0);
    let cam = Camera::new(st.yaw, st.pitch, center, 0.36 * side);
    let (scale, floor) = (st.scale, st.floor_db);
    let map = move |v: f32| scale.map(v as f64, floor) as f32;

    let radius: Vec<f32> = surf.level.iter().map(|v| map(*v)).collect();
    let pts: Vec<V3> = surf.dir.iter().zip(&radius).map(|(d, r)| *d * *r).collect();

    // seen from below, no ground
    if cam.eye.z > 0.05 {
        if pal.look.floor {
            ground(&painter, &cam, &pal);
        }
        if pal.look.casts() {
            shadow(ui, &painter, st, &surf, &pts, &cam, &pal);
        }
    }
    painter.add(Shape::mesh(mesh(&surf, &radius, &pts, &cam, &pal)));

    // radius of the surface along a direction
    let reach = |p: V3| -> f32 {
        let len = p.len().max(1e-9) as f64;
        map(sol.level_along(p.to_f64().map(|v| v / len)) as f32)
    };
    // seen unless the surface is in front, from step `first` on and by more than `spare`
    let clear = |p: V3, first: usize, spare: f32| -> bool {
        (first..=48).all(|k| {
            let q = p + cam.eye * (0.03 * k as f32);
            let len = q.len();
            len > 1.0 || len >= reach(q) - spare
        })
    };
    if pal.look.edges > 0.0 || pal.look.rings {
        // the surface drawn has flat faces, a little inside the pattern
        ink(&painter, &surf, &pts, &cam, &pal, &|p| clear(p, 4, 0.03));
    }
    axes(&painter, &cam, &pal, &reach, &|p| clear(p, 1, 0.0));
    elements(&painter, &cam, &sol.ant, &pal);
    legend(&painter, st, rect, &pal);
    if !pal.look.quiet {
        captions(&painter, st.scale, rect, &pal);
    }
}

/// The three axes where they are outside the surface and not hidden by it.
fn axes(
    painter: &Painter,
    cam: &Camera,
    pal: &Palette,
    reach: &dyn Fn(V3) -> f32,
    seen: &dyn Fn(V3) -> bool,
) {
    let (tail, tip, steps) = (-0.45f32, 1.24f32, 64);
    let along = |k: f32| tail + (tip - tail) * k / steps as f32;
    for (e, name) in [(V3::X, "x"), (V3::Y, "y"), (V3::Z, "z")] {
        for k in 0..steps {
            let (a, b) = (e * along(k as f32), e * along((k + 1) as f32));
            let mid = (a + b) * 0.5;
            if mid.len() >= reach(mid) && seen(mid) {
                let stroke = if along(k as f32 + 0.5) > 0.0 {
                    Stroke::new(1.2, pal.frame)
                } else {
                    Stroke::new(1.0, pal.grid)
                };
                painter.line_segment([cam.project(a), cam.project(b)], stroke);
            }
        }
        let end = cam.project(e * tip);
        if seen(e * tip) {
            let from = cam.project(e * (tip - 0.1));
            arrow(painter, from, end, Stroke::new(1.2, pal.frame));
        }
        let at = end + (end - cam.center).normalized() * 11.0;
        // patch: the label may cross the surface
        painter.circle_filled(at, 8.0, Palette::fade(pal.bg, 0.7));
        let font = FontId::proportional(13.0);
        painter.text(at, Align2::CENTER_CENTER, name, font, pal.ink);
    }
}

/// Title and hint, the short ones where the long have no room.
fn captions(painter: &Painter, scale: Scale, rect: Rect, pal: &Palette) {
    let r = match scale {
        Scale::Field => "r = |F(θ, φ)| / max",
        Scale::Power => "r = |F(θ, φ)|² / max",
        Scale::Db => "r = dB above the floor",
    };
    let line = |texts: [&str; 2], size: f32, color, room: f32| {
        let set = |t: &str| painter.layout_no_wrap(t.to_owned(), FontId::proportional(size), color);
        let long = set(texts[0]);
        if long.size().x <= room {
            long
        } else {
            set(texts[1])
        }
    };
    // the name of z is in the middle
    let room = 0.5 * rect.width() - 20.0;
    let title = line([&format!("3-D pattern  ·  {r}"), r], 12.0, pal.ink, room);
    painter.galley(rect.left_top() + vec2(6.0, 4.0), title, pal.ink);
    let hint = [
        "drag to rotate  ·  elements at the origin are not to scale",
        "drag to rotate",
    ];
    let hint = line(hint, 11.0, pal.weak, rect.width() - 12.0);
    let at = rect.left_bottom() + vec2(6.0, -4.0 - hint.size().y);
    painter.galley(at, hint, pal.weak);
}

/// Normals of the points, outward, from the faces around them.
fn normals(surf: &Surface, pts: &[V3]) -> Vec<V3> {
    let mut sum = vec![V3::ZERO; pts.len()];
    for q in surf.cells() {
        let [a, b, c, d] = q.map(|i| pts[i]);
        let n = (c - a).cross(d - b);
        let n = if n.dot(surf.dir[q[0]]) < 0.0 { -n } else { n };
        for i in q {
            sum[i] += n;
        }
    }
    // each pole is one point
    let n = surf.around;
    for pole in [0, pts.len() - n] {
        let ring = &mut sum[pole..pole + n];
        let whole = ring.iter().fold(V3::ZERO, |s, v| s + *v);
        ring.fill(whole);
    }
    sum
}

/// Visible quads, far ones first.
fn mesh(surf: &Surface, radius: &[f32], pts: &[V3], cam: &Camera, pal: &Palette) -> Mesh {
    // light from upper left, near the eye
    let lamp = v3(-0.48, 0.62, 0.62);
    let sun = &pal.look.sun;
    let light = Light::facing(cam.right, cam.up, cam.eye, sun, lamp);
    let spec = if sun.follow { 0.0 } else { 0.3 };
    let normal = normals(surf, pts);
    let ink: Vec<Color32> = normal
        .iter()
        .zip(radius)
        .map(|(n, r)| light.paint(pal.level(*r), n.norm(), [0.6, 0.4, spec]))
        .collect();
    let mut quads: Vec<(f32, [usize; 4])> = Vec::new();
    for cell in surf.cells() {
        let [a, b, c, d] = cell.map(|q| pts[q]);
        let mid = (a + b + c + d) * 0.25;
        let face = (c - a).cross(d - b);
        // outward: away from the origin
        if face.dot(cam.eye) * face.dot(mid) > 0.0 {
            quads.push((mid.dot(cam.eye), cell));
        }
    }
    quads.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut mesh = Mesh::default();
    mesh.reserve_vertices(4 * quads.len());
    mesh.reserve_triangles(2 * quads.len());
    for (_, cell) in quads {
        let base = mesh.vertices.len() as u32;
        for q in cell {
            mesh.colored_vertex(cam.project(pts[q]), ink[q]);
        }
        mesh.add_triangle(base, base + 1, base + 2);
        mesh.add_triangle(base, base + 2, base + 3);
    }
    mesh
}

/// Fading grid under the pattern.
fn ground(painter: &Painter, cam: &Camera, pal: &Palette) {
    let (n, step) = (6, 0.4f32);
    for i in -n..=n {
        for j in -n..n {
            let [a, s, t] = [i, j, j + 1].map(|k| k as f32 * step);
            let r = a.hypot(0.5 * (s + t)) / (n as f32 * step);
            let line = Stroke::new(0.8, Palette::fade(pal.frame, 0.5 * (1.0 - r * r).max(0.0)));
            let at = |x: f32, y: f32| cam.project(v3(x, y, GROUND));
            painter.line_segment([at(a, s), at(a, t)], line);
            painter.line_segment([at(s, a), at(t, a)], line);
        }
    }
}

/// Shadow of the pattern on the ground.
fn shadow(
    ui: &Ui,
    painter: &Painter,
    st: &mut AntennaState,
    surf: &Surface,
    pts: &[V3],
    cam: &Camera,
    pal: &Palette,
) {
    let look = &pal.look;
    // some of the points tell one shape from another
    let some = pts.iter().step_by(7).flat_map(|p| [p.x, p.y, p.z]);
    let shape = some.fold(0, |k: u64, x| k.rotate_left(5) ^ u64::from(x.to_bits()));
    let key = shape.wrapping_mul(0x9e37_79b9_7f4a_7c15) ^ look.sun_key();
    st.shade.update(ui, key, Color32::BLACK, || {
        let mut s = Shadow::new(look.sun.dir(), GROUND, pts.iter().copied(), 0.25, 3.5)?;
        for q in surf.cells() {
            s.face(&q.map(|i| pts[i]), 1.0);
        }
        s.done(0.75 * look.shadow, 0.05);
        Some(s)
    });
    if let Some((tex, q)) = st.shade.quad() {
        // orthographic: one quad is exact
        let mut m = Mesh::with_texture(tex);
        for (p, uv) in q
            .iter()
            .zip([(0.0, 0.0), (1.0, 0.0), (1.0, 1.0), (0.0, 1.0)])
        {
            m.vertices.push(egui::epaint::Vertex {
                pos: cam.project(*p),
                uv: pos2(uv.0, uv.1),
                color: Color32::WHITE,
            });
        }
        m.add_triangle(0, 1, 2);
        m.add_triangle(0, 2, 3);
        painter.add(Shape::mesh(m));
    }
}

/// Outline and height rings, where they are `seen`.
fn ink(
    painter: &Painter,
    surf: &Surface,
    pts: &[V3],
    cam: &Camera,
    pal: &Palette,
    seen: &dyn Fn(V3) -> bool,
) {
    let normal = normals(surf, pts);
    let edge = Stroke::new(pal.look.edges, Palette::fade(pal.ink, 0.75));
    let ring = Stroke::new(pal.look.edges.max(0.8), Palette::fade(pal.ink, 0.35));
    let line = |[a, b]: [V3; 2], s: Stroke| {
        if seen((a + b) * 0.5) {
            painter.line_segment([cam.project(a), cam.project(b)], s);
        }
    };
    for q in surf.cells() {
        let p = q.map(|i| pts[i]);
        let face = q.map(|i| normal[i].dot(cam.eye));
        if pal.look.edges > 0.0 {
            if let Some(l) = zero_line(p, face) {
                line(l, edge);
            }
        }
        // rings on the near side only
        if pal.look.rings && face.iter().all(|f| *f > 0.0) {
            for k in -9..=9 {
                if let Some(l) = zero_line(p, p.map(|p| p.z - 0.1 * k as f32)) {
                    line(l, ring);
                }
            }
        }
    }
}

/// The radiators, schematically, on top.
fn elements(painter: &Painter, cam: &Camera, ant: &Antenna, pal: &Palette) {
    let n = ant.array.n;
    let along = V3::from_f64(ant.array.axis.along(1.0));
    // longer rows for more elements
    let span = if n > 1 {
        (0.1 + 0.012 * n as f32).min(0.48)
    } else {
        0.0
    };
    let wire = ant.element != Element::Isotropic;
    let hook = matches!(ant.element, Element::JPole { .. });
    // collinear wires must not overlap
    let half = if ant.array.axis == ArrayAxis::Z && n > 1 {
        let part = if hook { 0.55 } else { 0.8 };
        (part * span / n as f32).min(0.05)
    } else {
        0.05
    };
    for i in 0..n {
        let u = if n > 1 {
            span * (2.0 * i as f32 / (n - 1) as f32 - 1.0)
        } else {
            0.0
        };
        let c = along * u;
        if wire {
            let at = |x: f32, z: f32| cam.project(c + v3(x, 0.0, z));
            let path = if hook {
                // the section, half as long as the wire above it
                let (x, low) = (0.24 * half, -2.0 * half);
                vec![at(0.0, half), at(0.0, low), at(x, low), at(x, -half)]
            } else {
                vec![at(0.0, half), at(0.0, -half)]
            };
            painter.line(path.clone(), Stroke::new(3.4, pal.bg));
            painter.line(path, Stroke::new(1.5, pal.ink));
        } else {
            let p = cam.project(c);
            painter.circle_filled(p, 3.4, pal.bg);
            painter.circle_filled(p, 2.2, pal.ink);
        }
    }
}

/// Colour bar for the levels.
fn legend(painter: &Painter, st: &AntennaState, rect: Rect, pal: &Palette) {
    let h = (0.34 * rect.height()).clamp(70.0, 150.0);
    let bar = Rect::from_min_size(pos2(rect.right() - 22.0, rect.top() + 26.0), vec2(10.0, h));
    let steps = 32;
    for k in 0..steps {
        let t = 1.0 - (k as f32 + 0.5) / steps as f32;
        let y0 = bar.top() + h * k as f32 / steps as f32;
        let cell = Rect::from_min_max(
            pos2(bar.left(), y0),
            pos2(bar.right(), y0 + h / steps as f32 + 0.5),
        );
        painter.rect_filled(cell, 0.0, pal.level(t));
    }
    let (top, bottom) = match st.scale {
        Scale::Db => (
            "0 dB".to_owned(),
            format!("{} dB", fmt::fixed(st.floor_db, 0)),
        ),
        _ => ("1".to_owned(), "0".to_owned()),
    };
    let font = FontId::proportional(11.0);
    painter.text(
        bar.left_top() - vec2(5.0, 0.0),
        Align2::RIGHT_TOP,
        top,
        font.clone(),
        pal.weak,
    );
    painter.text(
        bar.left_bottom() - vec2(5.0, 0.0),
        Align2::RIGHT_BOTTOM,
        bottom,
        font,
        pal.weak,
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn camera_is_right_handed() {
        let cam = Camera::new(0.62, 0.42, pos2(0.0, 0.0), 1.0);
        assert!((cam.right.cross(cam.up) - cam.eye).len() < 1e-6);
        // z points up the screen
        assert!(cam.project(V3::Z).y < 0.0);
        // y points right
        assert!(cam.project(V3::Y).x > 0.0);
    }

    #[test]
    fn surface_follows_the_pattern() {
        let mut st = AntennaState::default();
        let sol = st.solved();
        let surf = st.surface_for(&sol);
        assert_eq!(surf.dir.len(), surf.rings * surf.around);
        // half-wave dipole: null on z, peak sideways
        assert!(surf.level[0] < 1e-6);
        let mid = (surf.rings / 2) * surf.around;
        assert!((surf.level[mid] - 1.0).abs() < 1e-6);
        let again = st.surface_for(&sol);
        assert!(Rc::ptr_eq(&surf, &again));
    }

    /// An isotropic row has the same levels along its axis, whichever way it lies.
    #[test]
    fn the_shadow_turns_with_the_array() {
        let ctx = egui::Context::default();
        lab_ui::Look::Noon.style().store(&ctx);
        let mut st = AntennaState {
            kind: crate::ElementKind::Isotropic,
            n: 4,
            view: crate::View::Solid,
            ..Default::default()
        };
        let mut cast = |axis| {
            st.axis = axis;
            let input = egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(900.0, 700.0))),
                ..Default::default()
            };
            let out = ctx.run_ui(input, |ui| crate::show(ui, &mut st));
            out.drop_without_applying_deltas();
            st.shade.quad().expect("a sun that casts shadows").1
        };
        assert_ne!(cast(ArrayAxis::X), cast(ArrayAxis::Z));
    }
}
