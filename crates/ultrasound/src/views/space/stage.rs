//! Exact back-to-front order around three planes.
//!
//! The planes cut space into eight zones.
//! Each zone is sorted by itself.

use egui::epaint::{Vertex, WHITE_UV};
use egui::{pos2, vec2, Color32, Mesh, Painter, Shape};
use lab_ui::render::Fog;
use lab_ui::scene3d::{Camera, Lens, Scene, V3};

/// Vertex with its colour.
pub(super) type Vert = (V3, Color32);

/// Most vertices of a split polygon.
const MAX: usize = 8;

#[derive(Clone, Copy)]
struct Item {
    depth: f32,
    i0: u32,
    ni: u32,
}

/// Depth-sorted triangles sharing vertices.
pub(super) struct Pile {
    lens: Lens,
    fog: Fog,
    verts: Vec<Vertex>,
    idx: Vec<u32>,
    items: Vec<Item>,
    /// Pulls new items toward the eye.
    pub depth_bias: f32,
}

impl Pile {
    fn new(lens: Lens) -> Self {
        Self {
            lens,
            fog: Fog::default(),
            verts: Vec::new(),
            idx: Vec::new(),
            items: Vec::new(),
            depth_bias: 0.0,
        }
    }

    fn clear(&mut self, lens: Lens, fog: Fog) {
        (self.lens, self.fog) = (lens, fog);
        self.verts.clear();
        self.idx.clear();
        self.items.clear();
        self.depth_bias = 0.0;
    }

    /// Add a vertex; its index and depth.
    fn vertex(&mut self, v: Vert) -> (u32, f32) {
        let p = self.lens.view(v.0);
        self.verts.push(Vertex {
            pos: self.lens.screen(p),
            uv: WHITE_UV,
            color: self.fog.over(v.1, p.z),
        });
        (self.verts.len() as u32 - 1, p.z)
    }

    fn item(&mut self, depth: f32, idx: &[u32]) {
        self.items.push(Item {
            depth: depth - self.depth_bias,
            i0: self.idx.len() as u32,
            ni: idx.len() as u32,
        });
        self.idx.extend_from_slice(idx);
    }

    /// Triangle; dropped when behind the eye.
    pub fn triangle(&mut self, p: [V3; 3], c: [Color32; 3]) {
        let v = [0, 1, 2].map(|i| self.vertex((p[i], c[i])));
        if v.iter().all(|v| v.1 >= self.lens.near) {
            self.item(v.iter().map(|v| v.1).sum::<f32>() / 3.0, &v.map(|v| v.0));
        }
    }

    /// Convex quad; dropped when behind the eye.
    pub fn quad(&mut self, p: [V3; 4], c: [Color32; 4]) {
        let v = [0, 1, 2, 3].map(|i| self.vertex((p[i], c[i])));
        self.shared(v);
    }

    /// Quad of vertices added before.
    fn shared(&mut self, v: [(u32, f32); 4]) {
        if v.iter().all(|v| v.1 >= self.lens.near) {
            let [a, b, c, d] = v.map(|v| v.0);
            let depth = 0.25 * (v[0].1 + v[1].1 + v[2].1 + v[3].1);
            self.item(depth, &[a, b, c, a, c, d]);
        }
    }

    /// Soft-edged line of pixel width.
    pub fn line(&mut self, a: V3, b: V3, width: f32, color: Color32) {
        let (mut va, mut vb) = (self.lens.view(a), self.lens.view(b));
        let near = self.lens.near;
        if va.z < near && vb.z < near {
            return;
        }
        if va.z < near {
            va = vb.lerp(va, (vb.z - near) / (vb.z - va.z));
        } else if vb.z < near {
            vb = va.lerp(vb, (va.z - near) / (va.z - vb.z));
        }
        let (pa, pb) = (self.lens.screen(va), self.lens.screen(vb));
        let d = pb - pa;
        let len = d.length();
        if !len.is_finite() || len < 1e-3 {
            return;
        }
        let n = vec2(-d.y, d.x) / len;
        // thin lines fade instead
        let color = self.fog.over(color, 0.5 * (va.z + vb.z));
        let color = color.gamma_multiply(width.clamp(0.0, 1.0));
        let half = 0.5 * width.max(1.0) - 0.5;
        let k = self.verts.len() as u32;
        let clear = Color32::TRANSPARENT;
        for (off, c) in [
            (-half - 1.0, clear),
            (-half, color),
            (half, color),
            (half + 1.0, clear),
        ] {
            for p in [pa, pb] {
                self.verts.push(Vertex {
                    pos: p + n * off,
                    uv: WHITE_UV,
                    color: c,
                });
            }
        }
        const STRIP: [u32; 18] = [0, 1, 3, 0, 3, 2, 2, 3, 5, 2, 5, 4, 4, 5, 7, 4, 7, 6];
        self.item(0.5 * (va.z + vb.z), &STRIP.map(|i| i + k));
    }

    /// Paint far to near; empties the pile.
    fn paint(&mut self, painter: &Painter) {
        if self.items.is_empty() {
            return;
        }
        self.items
            .sort_unstable_by(|a, b| b.depth.total_cmp(&a.depth).then(a.i0.cmp(&b.i0)));
        let mut mesh = Mesh {
            vertices: std::mem::take(&mut self.verts),
            ..Mesh::default()
        };
        mesh.indices.reserve(self.idx.len());
        for i in &self.items {
            let i0 = i.i0 as usize;
            mesh.indices
                .extend_from_slice(&self.idx[i0..i0 + i.ni as usize]);
        }
        painter.add(Shape::mesh(mesh));
    }
}

/// What a frame draws, sorted into the zones.
pub(super) struct Stage {
    cam: Camera,
    lens: Lens,
    fog: Fog,
    /// Where the three planes cross, world.
    cut: V3,
    /// Bits: x, y, z above the cut.
    zones: [Pile; 8],
    /// Lines on the ground.
    pub floor: Pile,
    /// Array and board, z ≤ 0.
    pub under: Pile,
    pub back: Pile,
    pub front: Pile,
    /// Text, on top of everything.
    pub labels: Scene,
}

/// Coordinate `a` of a point.
pub(super) fn get(p: V3, a: usize) -> f32 {
    [p.x, p.y, p.z][a]
}

/// A plane in four parts, split where the others cross it: bit 0 first axis high.
pub(super) type Sheet = [Option<Mesh>; 4];

impl Stage {
    pub fn new(cam: Camera) -> Self {
        let lens = cam.lens();
        Self {
            cam,
            lens,
            fog: Fog::default(),
            cut: V3::ZERO,
            zones: std::array::from_fn(|_| Pile::new(lens)),
            floor: Pile::new(lens),
            under: Pile::new(lens),
            back: Pile::new(lens),
            front: Pile::new(lens),
            labels: Scene::new(cam),
        }
    }

    pub fn clear(&mut self, cam: Camera, cut: V3, fog: Fog) {
        (self.cam, self.lens, self.fog, self.cut) = (cam, cam.lens(), fog, cut);
        for s in self
            .zones
            .iter_mut()
            .chain([&mut self.floor, &mut self.under])
            .chain([&mut self.back, &mut self.front])
        {
            s.clear(self.lens, fog);
        }
        self.labels.clear(cam);
    }

    pub fn camera(&self) -> &Camera {
        &self.cam
    }

    /// Smooth mesh: vertices drawn once.
    pub fn mesh(&mut self, verts: &[Vert], quads: &[[u32; 4]]) {
        let own: Vec<(usize, (u32, f32))> = verts
            .iter()
            .map(|v| {
                let z = self.index(v.0);
                (z, self.zones[z].vertex(*v))
            })
            .collect();
        for q in quads {
            let v = q.map(|i| own[i as usize]);
            if v.iter().all(|k| k.0 == v[0].0) {
                self.zones[v[0].0].shared(v.map(|v| v.1));
            } else {
                self.quad(q.map(|i| verts[i as usize]));
            }
        }
    }

    /// The zone holding a point.
    pub fn zone(&mut self, p: V3) -> &mut Pile {
        &mut self.zones[self.index(p)]
    }

    fn index(&self, p: V3) -> usize {
        (0..3).fold(0, |s, a| {
            s | (usize::from(get(p, a) >= get(self.cut, a)) << a)
        })
    }

    /// Pull what follows toward the eye.
    pub fn bias(&mut self, by: f32) {
        for z in &mut self.zones {
            z.depth_bias = by;
        }
    }

    /// Line, split where it crosses planes.
    pub fn line(&mut self, a: V3, b: V3, width: f32, color: Color32) {
        let mut t = [0.0, 1.0, 1.0, 1.0, 1.0];
        let mut n = 1;
        for k in 0..3 {
            let (da, db) = (get(a, k) - get(self.cut, k), get(b, k) - get(self.cut, k));
            if (da < 0.0) != (db < 0.0) {
                t[n] = da / (da - db);
                n += 1;
            }
        }
        t[..n].sort_unstable_by(f32::total_cmp);
        t[n] = 1.0;
        for w in t[..=n].windows(2) {
            let (p, q) = (a.lerp(b, w[0]), a.lerp(b, w[1]));
            self.zone((p + q) * 0.5).line(p, q, width, color);
        }
    }

    /// Dashes of length `dash`.
    pub fn dashed(&mut self, a: V3, b: V3, dash: f32, width: f32, color: Color32) {
        let n = ((b - a).len() / dash).ceil().clamp(1.0, 200.0) as usize;
        for i in (0..n).step_by(2) {
            let t = |i: usize| i as f32 / n as f32;
            self.line(a.lerp(b, t(i)), a.lerp(b, t(i + 1)), width, color);
        }
    }

    /// Flat quad, cut exactly by the planes.
    pub fn quad(&mut self, q: [Vert; 4]) {
        let z = q.map(|v| self.index(v.0));
        if z[1..].iter().all(|k| *k == z[0]) {
            self.zones[z[0]].quad(q.map(|v| v.0), q.map(|v| v.1));
            return;
        }
        let mut poly = [q[0]; MAX];
        poly[..4].copy_from_slice(&q);
        self.split(&poly, 4, 0, 0);
    }

    fn split(&mut self, poly: &[Vert; MAX], n: usize, axis: usize, zone: usize) {
        if axis == 3 {
            let s = &mut self.zones[zone];
            for i in 1..n - 1 {
                let v = [poly[0], poly[i], poly[i + 1]];
                s.triangle(v.map(|v| v.0), v.map(|v| v.1));
            }
            return;
        }
        let c = get(self.cut, axis);
        for high in [false, true] {
            let mut out = *poly;
            let mut m = 0;
            for i in 0..n {
                let (a, b) = (poly[i], poly[(i + 1) % n]);
                let (da, db) = (get(a.0, axis) - c, get(b.0, axis) - c);
                if (da >= 0.0) == high && m < MAX {
                    out[m] = a;
                    m += 1;
                }
                if (da >= 0.0) != (db >= 0.0) && m < MAX {
                    let t = da / (da - db);
                    out[m] = (a.0.lerp(b.0, t), a.1.lerp_to_gamma(b.1, t));
                    m += 1;
                }
            }
            if m >= 3 {
                self.split(&out, m, axis + 1, zone | (usize::from(high) << axis));
            }
        }
    }

    /// Paint all; sheets in normal order.
    pub fn paint(&mut self, painter: &Painter, mut sheets: [Sheet; 3]) {
        let eye = self.lens.eye;
        let above = eye.z > 0.0;
        if above {
            self.floor.paint(painter);
            self.under.paint(painter);
        }
        self.back.paint(painter);
        let near = [0, 1, 2].map(|a| usize::from(get(eye, a) >= get(self.cut, a)));
        let put = |s: &mut Sheet, i: usize| {
            if let Some(m) = s[i].take() {
                painter.add(Shape::mesh(m));
            }
        };
        for x in [1 - near[0], near[0]] {
            for y in [1 - near[1], near[1]] {
                for z in [1 - near[2], near[2]] {
                    self.zones[x | y << 1 | z << 2].paint(painter);
                    if z != near[2] {
                        put(&mut sheets[2], x | y << 1);
                    }
                }
                if y != near[1] {
                    put(&mut sheets[1], x);
                    put(&mut sheets[1], x | 2);
                }
            }
            if x != near[0] {
                for i in 0..4 {
                    put(&mut sheets[0], i);
                }
            }
        }
        if !above {
            self.under.paint(painter);
        }
        self.front.paint(painter);
        self.labels.paint(painter);
    }

    /// Textured rectangle as a fine mesh.
    ///
    /// `at(u, v)`: world point and texture place.
    pub fn sheet_part(
        &self,
        tex: egui::TextureId,
        cells: [usize; 2],
        at: impl Fn(f32, f32) -> (V3, [f32; 2]),
    ) -> Option<Mesh> {
        let [nu, nv] = cells;
        let mut m = Mesh::with_texture(tex);
        let mut ok = Vec::with_capacity((nu + 1) * (nv + 1));
        for j in 0..=nv {
            for i in 0..=nu {
                let (p, uv) = at(i as f32 / nu as f32, j as f32 / nv as f32);
                let v = self.lens.view(p);
                ok.push(v.z >= self.lens.near);
                m.vertices.push(egui::epaint::Vertex {
                    pos: self.lens.screen(v),
                    uv: pos2(uv[0], uv[1]),
                    // textures fade, what is behind shows
                    color: Color32::WHITE.gamma_multiply(1.0 - self.fog.at(v.z)),
                });
            }
        }
        let w = nu + 1;
        for j in 0..nv {
            for i in 0..nu {
                let k = j * w + i;
                let c = [k, k + 1, k + w + 1, k + w];
                // cells behind the eye are dropped
                if c.iter().all(|i| ok[*i]) {
                    let c = c.map(|i| i as u32);
                    m.add_triangle(c[0], c[1], c[2]);
                    m.add_triangle(c[0], c[2], c[3]);
                }
            }
        }
        (!m.indices.is_empty()).then_some(m)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use lab_ui::scene3d::v3;

    /// Pieces waiting in the zones.
    fn items(s: &Stage) -> usize {
        s.zones.iter().map(|z| z.items.len()).sum()
    }

    #[test]
    fn pieces_land_in_their_zones() {
        let cam = Camera::new(V3::ZERO, 0.3, 0.4, 20.0);
        let mut s = Stage::new(cam);
        s.clear(cam, v3(0.0, 0.0, 1.0), Fog::default());
        s.line(v3(-1.0, -1.0, 0.0), v3(1.0, 1.0, 0.0), 1.0, Color32::RED);
        assert_eq!(s.zones[0].items.len(), 1);
        assert_eq!(s.zones[3].items.len(), 1);
        // square across the x and y planes
        let c = Color32::WHITE;
        s.clear(cam, v3(0.0, 0.0, 1.0), Fog::default());
        s.quad([
            (v3(-1.0, -1.0, 0.0), c),
            (v3(1.0, -1.0, 0.0), c),
            (v3(1.0, 1.0, 0.0), c),
            (v3(-1.0, 1.0, 0.0), c),
        ]);
        for (z, zone) in s.zones[..4].iter().enumerate() {
            assert_eq!(zone.items.len(), 2, "two triangles in zone {z}");
        }
        assert_eq!(items(&s), 8);
        // the same square as a shared mesh
        let v = [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)];
        let v = v.map(|(x, y)| (v3(x, y, 0.0), c));
        s.clear(cam, v3(0.0, 0.0, 1.0), Fog::default());
        s.mesh(&v, &[[0, 1, 2, 3]]);
        assert_eq!(items(&s), 8);
        s.clear(cam, v3(5.0, 5.0, 5.0), Fog::default());
        s.mesh(&v, &[[0, 1, 2, 3]]);
        assert_eq!((items(&s), s.zones[0].verts.len()), (1, 4));
    }
}
