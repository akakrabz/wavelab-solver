//! Ready-made scene pieces and screen overlays.

use egui::{pos2, vec2, Align2, Color32, FontId, Mesh, Painter, Pos2, Rect, Shape, Stroke};
use std::f32::consts::TAU;

use super::camera::Lens;
use super::{v3, Camera, Scene, V3};
use crate::fmt;
use crate::render::Sun;
use crate::Palette;

/// Axis colours x, y, z.
fn axis_colours(dark: bool) -> [Color32; 3] {
    if dark {
        [
            Color32::from_rgb(236, 104, 84),
            Color32::from_rgb(96, 200, 120),
            Color32::from_rgb(90, 160, 245),
        ]
    } else {
        [
            Color32::from_rgb(200, 60, 40),
            Color32::from_rgb(30, 140, 70),
            Color32::from_rgb(30, 90, 200),
        ]
    }
}

/// One light, ready to shade many normals.
///
/// Follows the camera unless the sun is fixed.
#[derive(Clone, Copy, Debug)]
pub struct Light {
    /// Toward the light.
    l: V3,
    /// Between light and viewer.
    half: V3,
    back: V3,
    sun: Sun,
    tint: [f32; 3],
}

/// Lamp direction: right, up, toward viewer.
const LAMP: V3 = v3(-0.45, 0.62, 0.6);

impl Light {
    pub fn new(cam: &Camera, sun: &Sun) -> Self {
        Self::with_lamp(cam, sun, LAMP)
    }

    /// `lamp`: right, up, back, used while following.
    pub fn with_lamp(cam: &Camera, sun: &Sun, lamp: V3) -> Self {
        Self::facing(cam.right(), cam.up(), cam.back(), sun, lamp)
    }

    /// For views with their own camera axes.
    pub fn facing(right: V3, up: V3, back: V3, sun: &Sun, lamp: V3) -> Self {
        let l = if sun.follow {
            (right * lamp.x + up * lamp.y + back * lamp.z).norm()
        } else {
            sun.dir()
        };
        Self {
            l,
            half: (l + back).norm(),
            back,
            sun: *sun,
            tint: sun.tint(),
        }
    }

    /// Diffuse and specular shade for normal `n`.
    #[inline]
    pub fn shade(&self, color: Color32, n: V3, spec: f32) -> Color32 {
        self.paint(color, n, [0.32, 0.68, spec])
    }

    /// Same with own ambient, diffuse, specular shares.
    #[inline]
    pub fn paint(&self, color: Color32, n: V3, own: [f32; 3]) -> Color32 {
        let [ambient, diffuse, spec] = own;
        let k = self.level(n, ambient, diffuse);
        let a = color.a() as f32 / 255.0;
        let shine = 255.0 * a * (spec * self.shine(n, 28) + self.rim(n));
        let f = |x: u8, t: f32| (x as f32 * (k[0] * t + k[1]) + shine * t + 0.5) as u8;
        let [r, g, b] = self.tint;
        Color32::from_rgba_premultiplied(
            f(color.r(), r),
            f(color.g(), g),
            f(color.b(), b),
            color.a(),
        )
    }

    /// Direct and ambient light on `n`.
    ///
    /// For a shader built with these shares.
    #[inline]
    pub fn level(&self, n: V3, ambient: f32, diffuse: f32) -> [f32; 2] {
        let mut sky = self.sun.ambient_like(ambient);
        if !self.sun.follow {
            // undersides see less sky
            sky *= 0.86 + 0.14 * n.z;
        }
        let direct = self.sun.diffuse_like(ambient, diffuse);
        [direct * n.dot(self.l).max(0.0), sky]
    }

    /// Highlight on `n`, usual exponent `own`.
    #[inline]
    pub fn shine(&self, n: V3, own: i32) -> f32 {
        let h = n.dot(self.half).max(0.0);
        let p = if self.sun.gloss == Sun::GLOSS {
            h.powi(own)
        } else {
            h.powf(self.sun.gloss_like(own as f32))
        };
        p * self.sun.specular
    }

    /// Extra light where `n` turns away.
    #[inline]
    pub fn rim(&self, n: V3) -> f32 {
        if self.sun.rim <= 0.0 {
            return 0.0;
        }
        0.5 * self.sun.rim * (1.0 - n.dot(self.back).abs()).max(0.0).powi(3)
    }

    /// Colour of the direct light.
    pub fn tint(&self) -> [f32; 3] {
        self.tint
    }
}

/// Looks of a ticked wire box.
#[derive(Clone, Debug)]
pub struct BoxStyle {
    pub edge: Color32,
    pub width: f32,
    pub ink: Color32,
    pub halo: Option<Color32>,
    /// Tick spacing, world units.
    pub step: f32,
    /// Axis titles, e.g. "x / λ".
    pub names: [String; 3],
    pub label_size: f32,
    /// Labels drawn over everything.
    pub labels_on_top: bool,
}

/// The numbers n for which `n * step` lies from `lo` to `hi`.
fn ticks(lo: f32, hi: f32, step: f32) -> std::ops::RangeInclusive<i32> {
    (lo / step).ceil() as i32..=((hi + 1e-4) / step).floor() as i32
}

/// Wire box, ticks on front edges.
pub fn wire_box(scene: &mut Scene, min: V3, max: V3, style: &BoxStyle) {
    // bits of a corner: max.x, max.y, max.z
    let corner = |i: usize| {
        v3(
            if i & 1 == 0 { min.x } else { max.x },
            if i & 2 == 0 { min.y } else { max.y },
            if i & 4 == 0 { min.z } else { max.z },
        )
    };
    let piece = style.step.max(1e-3);
    let centre = (min + max) * 0.5;
    let lens = *scene.lens();
    for (axis, dir) in [V3::X, V3::Y, V3::Z].into_iter().enumerate() {
        let bit = 1 << axis;
        let edges = (0..8)
            .filter(|i| i & bit == 0)
            .map(|i| [corner(i), corner(i | bit)]);
        for [lo, hi] in edges.clone() {
            seg_line(scene, lo, hi, piece, style.width, style.edge);
        }
        // the lowest on the screen, or the one farthest left
        let seen = edges.filter_map(|edge| {
            let v = lens.view((edge[0] + edge[1]) * 0.5);
            let p = lens.screen(v);
            let score = if axis == 2 { -p.x } else { p.y } - 1e-3 * v.z;
            (v.z >= lens.near).then_some((score, edge))
        });
        let best = seen.reduce(|a, b| if b.0 > a.0 { b } else { a });
        let Some((_, [lo, hi])) = best else {
            continue;
        };
        let mid = (lo + hi) * 0.5;
        let out = (mid - centre).norm();
        let (a, b) = (lo.dot(dir), hi.dot(dir));
        // seen end-on, the numbers would lie on each other
        let every = label_step(&lens, [lo, hi], dir * piece, 1.2 * style.label_size);
        if every as f32 * piece > 0.5 * (b - a) {
            continue;
        }
        for n in ticks(a, b, piece) {
            let t = n as f32 * piece;
            let p = lo + dir * (t - a);
            scene.line(p, p + out * (0.14 * piece), style.width, style.edge);
            if n % every == 0 {
                scene.label_ex(
                    p + out * (0.42 * piece),
                    fmt::fixed(t.into(), usize::from(piece < 0.999)),
                    style.label_size,
                    style.ink,
                    Align2::CENTER_CENTER,
                    None,
                    style.labels_on_top,
                );
            }
        }
        scene.label_ex(
            mid + out * (0.95 * piece) + dir * (0.5 * piece),
            style.names[axis].clone(),
            style.label_size + 1.0,
            style.ink,
            Align2::CENTER_CENTER,
            style.halo,
            style.labels_on_top,
        );
    }
}

/// Of how many ticks `step` apart along an edge one gets its number, so that they stay `room`
/// points apart.
fn label_step(lens: &Lens, [lo, hi]: [V3; 2], step: V3, room: f32) -> i32 {
    let gap = |p: V3, d: V3| {
        let (a, b) = (lens.view(p), lens.view(p + d));
        // behind the camera: no number is drawn there
        let seen = a.z >= lens.near && b.z >= lens.near;
        seen.then(|| (lens.screen(b) - lens.screen(a)).length())
    };
    let gaps = [gap(lo, step), gap(hi, -step)];
    let least = gaps.into_iter().flatten().fold(f32::INFINITY, f32::min);
    (room / least.max(1e-3)).ceil().clamp(1.0, 1e6) as i32
}

/// Line in short pieces, for depth sorting.
pub fn seg_line(scene: &mut Scene, a: V3, b: V3, piece: f32, width: f32, color: Color32) {
    let n = ((b - a).len() / piece).ceil().clamp(1.0, 256.0) as usize;
    for i in 0..n {
        let (t0, t1) = (i as f32 / n as f32, (i + 1) as f32 / n as f32);
        scene.line(a.lerp(b, t0), a.lerp(b, t1), width, color);
    }
}

/// Grid in the plane z = `z`.
pub fn ground_grid(
    scene: &mut Scene,
    z: f32,
    min: [f32; 2],
    max: [f32; 2],
    step: f32,
    color: Color32,
) {
    let step = step.max(1e-3);
    for n in ticks(min[0], max[0], step) {
        let x = n as f32 * step;
        seg_line(scene, v3(x, min[1], z), v3(x, max[1], z), step, 1.0, color);
    }
    for n in ticks(min[1], max[1], step) {
        let y = n as f32 * step;
        seg_line(scene, v3(min[0], y, z), v3(max[0], y, z), step, 1.0, color);
    }
}

/// Lit capped tube from `a` to `b`.
pub fn rod(scene: &mut Scene, a: V3, b: V3, radius: f32, color: Color32) {
    tube(scene, [a, b], [radius, radius], color);
}

/// Shaft and cone head.
pub fn arrow(scene: &mut Scene, from: V3, to: V3, radius: f32, color: Color32) {
    let len = (to - from).len();
    if len < 1e-6 {
        return;
    }
    let dir = (to - from) * (1.0 / len);
    let head = (7.0 * radius).min(0.4 * len);
    let neck = to - dir * head;
    tube(scene, [from, neck], [radius, radius], color);
    tube(scene, [neck, to], [2.4 * radius, 0.0], color);
}

/// Sides of a tube.
const SIDES: usize = 14;

/// Capped frustum from `a` with radius `ra` to `b` with `rb`.
///
/// Visible side only, one item.
fn tube(scene: &mut Scene, [a, b]: [V3; 2], [ra, rb]: [f32; 2], color: Color32) {
    let axis = b - a;
    let len = axis.len();
    if len < 1e-6 || color == Color32::TRANSPARENT {
        return;
    }
    let w = axis * (1.0 / len);
    let u = w.any_perp();
    let v = w.cross(u);
    let lens = *scene.lens();
    let light = Light::new(scene.camera(), &scene.sun);
    // slope term tilts cone normals
    let slope = (ra - rb) / len;
    // unit circle by repeated rotation
    let (ds, dc) = (TAU / SIDES as f32).sin_cos();
    let mut ring = [V3::ZERO; SIDES];
    let (mut s, mut c) = (0.0f32, 1.0f32);
    for r in &mut ring {
        *r = u * c + v * s;
        (s, c) = (s * dc + c * ds, c * dc - s * ds);
    }
    let centre = a.lerp(b, 0.5);
    let seen: [bool; SIDES] = std::array::from_fn(|i| {
        let r = (ring[i] + ring[(i + 1) % SIDES]).norm();
        let mid = centre + r * (0.5 * (ra + rb));
        (r + w * slope).dot(lens.toward_eye(mid)) > 0.0
    });
    let mut pts: Vec<(V3, Color32)> = Vec::with_capacity(48);
    let mut tris: Vec<[u16; 3]> = Vec::with_capacity(48);
    // ring vertices beside a visible side
    let mut at = [u16::MAX; SIDES];
    for i in 0..SIDES {
        if seen[i] || seen[(i + SIDES - 1) % SIDES] {
            at[i] = pts.len() as u16;
            let col = light.shade(color, (ring[i] + w * slope).norm(), 0.55);
            pts.push((a + ring[i] * ra, col));
            pts.push((b + ring[i] * rb, col));
        }
    }
    for i in 0..SIDES {
        if seen[i] {
            let (p, q) = (at[i], at[(i + 1) % SIDES]);
            tris.push([p, q, q + 1]);
            tris.push([p, q + 1, p + 1]);
        }
    }
    for (c, r, n) in [(a, ra, -w), (b, rb, w)] {
        if r <= 0.0 || n.dot(lens.toward_eye(c)) <= 0.0 {
            continue;
        }
        let col = light.shade(color, n, 0.3);
        let first = pts.len() as u16;
        pts.extend(ring.iter().map(|e| (c + *e * r, col)));
        tris.extend((1..SIDES as u16 - 1).map(|k| [first, first + k, first + k + 1]));
    }
    if pts.is_empty() {
        return;
    }
    let mut mid = V3::ZERO;
    let mut clipped = false;
    let mut flat: Vec<(Pos2, Color32)> = Vec::with_capacity(pts.len() + 4);
    for (p, col) in &pts {
        let v = lens.view(*p);
        clipped |= v.z < lens.near;
        mid += v;
        flat.push((lens.screen(v), *col));
    }
    if clipped {
        for t in tris {
            let t = t.map(|i| pts[i as usize]);
            scene.triangle(t.map(|v| v.0), t.map(|v| v.1));
        }
        return;
    }
    let mid = mid * (1.0 / pts.len() as f32);
    // soft outline along both silhouettes
    for i in 0..SIDES {
        let before = seen[(i + SIDES - 1) % SIDES];
        if before == seen[i] {
            continue;
        }
        let k = at[i] as usize;
        // one ring step into the visible side
        let j = if seen[i] {
            (i + 1) % SIDES
        } else {
            (i + SIDES - 1) % SIDES
        };
        let inner = flat[at[j] as usize].0;
        let (p, q) = (flat[k], flat[k + 1]);
        let along = q.0 - p.0;
        let n = vec2(-along.y, along.x);
        let l = n.length();
        if l < 1e-3 {
            continue;
        }
        let n = if n.dot(inner - p.0) > 0.0 { -n } else { n } / l;
        let first = flat.len() as u16;
        flat.push((p.0 + n, Color32::TRANSPARENT));
        flat.push((q.0 + n, Color32::TRANSPARENT));
        let k = k as u16;
        tris.push([k, k + 1, first + 1]);
        tris.push([k, first + 1, first]);
    }
    scene.body(&flat, &tris, mid);
}

/// Lit ball: shaded disc facing the viewer.
pub fn sphere(scene: &mut Scene, c: V3, r: f32, color: Color32) {
    let lens = *scene.lens();
    let v = lens.view(c);
    if v.z < lens.near || r <= 0.0 || color == Color32::TRANSPARENT {
        return;
    }
    let (at, px) = (lens.screen(v), r * lens.scale(v.z));
    let light = Light::new(scene.camera(), &scene.sun);
    let n = (6.0 + 1.6 * px).clamp(8.0, 40.0) as u16;
    // rings inside the edge, by the sine of the angle between normal and viewer
    let rings: &[f32] = if px < 5.0 {
        &[0.6]
    } else {
        &[0.35, 0.65, 0.88]
    };
    let all = (rings.len() + 2) * usize::from(n);
    let mut pts = Vec::with_capacity(1 + all);
    let mut tris: Vec<[u16; 3]> = Vec::with_capacity(2 * all);
    pts.push((at, light.shade(color, -lens.forward, 0.6)));
    let (ds, dc) = (TAU / f32::from(n)).sin_cos();
    // the edge fades over one point: half inside, half outside
    let edge = [((px - 0.5).max(0.0), Some(1.0)), (px + 0.5, None)];
    let inner = rings.iter().map(|x| (x * px, Some(*x)));
    for (m, (dist, tilt)) in (0..).zip(inner.chain(edge)) {
        let (mut s, mut c) = (0.0f32, 1.0f32);
        for j in 0..n {
            let shade = |x: f32| {
                let out = (lens.right * c + lens.up * s) * x;
                light.shade(color, out - lens.forward * (1.0 - x * x).sqrt(), 0.6)
            };
            let col = tilt.map_or(Color32::TRANSPARENT, shade);
            pts.push((at + vec2(c, -s) * dist, col));
            (s, c) = (s * dc + c * ds, c * dc - s * ds);
            let (p, q) = (1 + m * n + j, 1 + m * n + (j + 1) % n);
            if m == 0 {
                tris.push([0, p, q]);
            } else {
                tris.push([p - n, p, q]);
                tris.push([p - n, q, q - n]);
            }
        }
    }
    // sorted where it is nearest
    let front = v3(v.x, v.y, (v.z - r).max(lens.near));
    scene.body(&pts, &tris, front);
}

/// Where `f` crosses zero on a quad.
///
/// Outlines: `f` is how much it faces us.
pub fn zero_line(p: [V3; 4], f: [f32; 4]) -> Option<[V3; 2]> {
    let mut ends = [V3::ZERO; 2];
    let mut n = 0;
    for i in 0..4 {
        let j = (i + 1) % 4;
        if (f[i] < 0.0) != (f[j] < 0.0) && n < 2 {
            ends[n] = p[i].lerp(p[j], f[i] / (f[i] - f[j]));
            n += 1;
        }
    }
    (n == 2).then_some(ends)
}

/// Colour map with labelled ends.
#[derive(Clone, Debug, Default)]
pub struct ColourBar {
    pub title: String,
    pub lo: String,
    pub hi: String,
    pub mid: Option<String>,
    /// Low to high.
    pub stops: Vec<Color32>,
}

/// Vertical colour bar in `rect`.
pub fn colour_bar(painter: &Painter, rect: Rect, bar: &ColourBar, ink: Color32, weak: Color32) {
    colour_bar_on(painter, rect, bar, [ink, weak, Color32::TRANSPARENT]);
}

/// The same with a patch of colour behind each word, to be read over a picture.
///
/// Colours: title, the rest, patches.
pub fn colour_bar_on(painter: &Painter, rect: Rect, bar: &ColourBar, colours: [Color32; 3]) {
    let [ink, weak, patch] = colours;
    if bar.stops.len() < 2 {
        return;
    }
    let mut mesh = Mesh::default();
    let n = bar.stops.len();
    for (i, c) in bar.stops.iter().enumerate() {
        let y = rect.bottom() - rect.height() * i as f32 / (n - 1) as f32;
        mesh.colored_vertex(pos2(rect.left(), y), *c);
        mesh.colored_vertex(pos2(rect.right(), y), *c);
        if i > 0 {
            let k = 2 * i as u32;
            mesh.add_triangle(k - 2, k - 1, k);
            mesh.add_triangle(k - 1, k + 1, k);
        }
    }
    painter.add(Shape::mesh(mesh));
    painter.rect_stroke(rect, 0.0, Stroke::new(1.0, weak), egui::StrokeKind::Outside);
    let x = rect.left() - 5.0;
    let words = [
        (pos2(x, rect.top()), Align2::RIGHT_TOP, Some(&bar.hi)),
        (pos2(x, rect.bottom()), Align2::RIGHT_BOTTOM, Some(&bar.lo)),
        (
            pos2(x, rect.center().y),
            Align2::RIGHT_CENTER,
            bar.mid.as_ref(),
        ),
    ];
    let title = pos2(rect.right(), rect.top() - 5.0);
    let words = words.map(|(at, anchor, text)| (at, anchor, text, 11.0, weak));
    let title = (title, Align2::RIGHT_BOTTOM, Some(&bar.title), 12.0, ink);
    for (at, anchor, text, size, colour) in words.into_iter().chain([title]) {
        let Some(text) = text.filter(|t| !t.is_empty()) else {
            continue;
        };
        let galley = painter.layout_no_wrap(text.clone(), FontId::proportional(size), colour);
        let r = anchor.anchor_size(at, galley.size());
        if patch.a() > 0 {
            painter.rect_filled(r.expand2(vec2(3.0, 0.0)), 3.0, patch);
        }
        painter.galley(r.min, galley, colour);
    }
}

/// What the mouse does in a view that only turns, in its lower left corner.
pub fn mouse_help(painter: &Painter, rect: Rect, pal: &Palette) {
    let text = if rect.width() > 560.0 {
        "drag: rotate  ·  right-drag or shift-drag: pan  ·  scroll: zoom  ·  double-click: reset"
    } else {
        "drag rotate · right-drag pan · scroll zoom"
    };
    corner_help(painter, rect, pal, text);
}

/// A line of help in the lower left corner of a view.
pub fn corner_help(painter: &Painter, rect: Rect, pal: &Palette, text: &str) {
    let galley = painter.layout_no_wrap(text.into(), FontId::proportional(11.0), pal.weak);
    let at = rect.left_bottom() + vec2(10.0, -8.0 - galley.size().y);
    let back = Rect::from_min_size(at, galley.size()).expand2(vec2(6.0, 3.0));
    painter.rect_filled(back, 4.0, Palette::fade(pal.bg, 0.8));
    painter.galley(at, galley, pal.weak);
}

/// Corner axis gizmo following the camera.
pub fn gizmo(painter: &Painter, cam: &Camera, centre: Pos2, size: f32, dark: bool, bg: Color32) {
    let cols = axis_colours(dark);
    painter.circle_filled(centre, size * 1.25, bg.gamma_multiply(0.75));
    let [x, y, z] = [V3::X, V3::Y, V3::Z].map(|e| cam.rotate(e));
    let mut tips = [
        (x, 0, true),
        (-x, 0, false),
        (y, 1, true),
        (-y, 1, false),
        (z, 2, true),
        (-z, 2, false),
    ];
    // far first
    tips.sort_by(|a, b| b.0.z.total_cmp(&a.0.z));
    for (r, i, positive) in tips {
        let tip = centre + vec2(r.x, -r.y) * size;
        if positive {
            painter.line_segment([centre, tip], Stroke::new(2.0, cols[i]));
            painter.circle_filled(tip, 7.0, cols[i]);
            painter.text(
                tip,
                Align2::CENTER_CENTER,
                ["x", "y", "z"][i],
                FontId::proportional(10.5),
                Color32::from_gray(15),
            );
        } else {
            painter.circle_stroke(tip, 3.5, Stroke::new(1.2, cols[i].gamma_multiply(0.7)));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ticks_reach_both_ends() {
        assert_eq!(ticks(-2.0, 2.0, 1.0), -2..=2);
        assert_eq!(ticks(-0.9, 0.7, 0.5), -1..=1);
        assert_eq!(ticks(-3.0, 3.0, 0.1), -30..=30);
    }

    #[test]
    fn a_ball_is_one_piece_and_an_arrow_two() {
        let mut cam = Camera::new(V3::ZERO, 0.3, 0.4, 12.0);
        cam.set_viewport(Rect::from_min_size(Pos2::ZERO, vec2(640.0, 480.0)));
        let mut s = Scene::new(cam);
        sphere(&mut s, V3::X, 0.3, Color32::RED);
        assert_eq!(s.len(), 1);
        arrow(&mut s, V3::ZERO, V3::Y * 2.0, 0.05, Color32::WHITE);
        assert_eq!(s.len(), 3);
    }

    /// From the front, y runs into the picture: its numbers would all lie on one spot.
    #[test]
    fn an_axis_seen_end_on_has_no_numbers() {
        let count = |yaw: f32, pitch: f32, step: f32| {
            let mut cam = Camera::new(V3::ZERO, yaw.to_radians(), pitch.to_radians(), 20.0);
            cam.projection = crate::scene3d::Projection::Orthographic;
            cam.set_viewport(Rect::from_min_size(Pos2::ZERO, vec2(800.0, 600.0)));
            let mut s = Scene::new(cam);
            let style = BoxStyle {
                edge: Color32::WHITE,
                width: 1.0,
                ink: Color32::WHITE,
                halo: None,
                step,
                names: ["x".into(), "y".into(), "z".into()],
                label_size: 11.0,
                labels_on_top: false,
            };
            wire_box(&mut s, v3(-3.0, -3.0, -3.0), v3(3.0, 3.0, 3.0), &style);
            s.labels()
        };
        // seven numbers and a name each
        assert_eq!(count(-35.0, 27.0, 1.0), 24);
        assert_eq!(count(-90.0, 0.0, 1.0), 16);
        assert_eq!(count(-90.0, 89.9, 1.0), 16);
        // too close together: only some get one
        let many = count(-35.0, 27.0, 0.1);
        assert!((12..70).contains(&many), "{many}");
    }

    #[test]
    fn a_fixed_sun_lights_world_sides() {
        let mut cam = Camera::new(V3::ZERO, 0.3, 0.4, 12.0);
        let sun = Sun {
            follow: false,
            azimuth: 0.0,
            elevation: 20.0,
            ..Sun::default()
        };
        let grey = Color32::from_gray(120);
        let seen = [0.3, 2.0, -2.5].map(|yaw| {
            cam.yaw = yaw;
            let l = Light::new(&cam, &sun);
            let (day, night) = (l.shade(grey, V3::X, 0.0), l.shade(grey, -V3::X, 0.0));
            assert!(day.r() > 2 * night.r(), "{yaw}");
            day
        });
        assert!(seen.iter().all(|c| *c == seen[0]), "camera does not matter");
    }

    #[test]
    fn zero_lines_cross_a_quad() {
        let p = [V3::ZERO, V3::X, V3::X + V3::Y, V3::Y];
        assert_eq!(zero_line(p, [1.0; 4]), None);
        let [a, b] = zero_line(p, [-1.0, 1.0, 1.0, -1.0]).unwrap();
        assert!((a.x - 0.5).abs() < 1e-6 && (b.x - 0.5).abs() < 1e-6);
    }

    #[test]
    fn rod_draws_only_its_front() {
        let mut cam = Camera::new(V3::ZERO, 0.0, 0.0, 10.0);
        cam.set_viewport(Rect::from_min_size(Pos2::ZERO, vec2(640.0, 480.0)));
        let mut s = Scene::new(cam);
        rod(&mut s, -V3::Z, V3::Z, 0.1, Color32::WHITE);
        // about half of 14 sides, two rims; both ends are turned away
        assert_eq!(s.len(), 1);
        let sides = s.triangles() / 2 - 2;
        assert!((6..=8).contains(&sides), "{sides}");
    }
}
