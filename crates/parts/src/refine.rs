//! Smaller triangles where they are asked for.
//!
//! A marked triangle becomes four. Its neighbours are cut so that the surface stays closed, always
//! through their longest edge first, which keeps the angles from shrinking round after round
//! (M.-C. Rivara, Int. J. Numer. Meth. Eng. 20, 1984). Diagonals are swapped where that helps.

use crate::curve::Piece;
use crate::mesher::{plate, solids, Plate, Solid, LIMIT};
use crate::plane::P2;
use crate::{add, cross, dot, norm, scale, sub, Mesh, Scene, V3};
use std::collections::HashMap;
use std::f64::consts::PI;

/// The mesh with every marked triangle split. `scene` must be the one it was made from.
pub fn refine(scene: &Scene, mesh: &Mesh, marked: &[bool]) -> Result<Mesh, String> {
    refine_from(scene, mesh, marked, LIMIT).map(|r| r.0)
}

/// The same with at most `limit` triangles, and for every node of the new mesh the two old nodes
/// it lies halfway between. Old nodes keep their number and name themselves twice, so a solution is
/// carried over as `new[i] = (old[a] + old[b]) / 2`.
pub fn refine_from(
    scene: &Scene,
    mesh: &Mesh,
    marked: &[bool],
    limit: usize,
) -> Result<(Mesh, Vec<[u32; 2]>), String> {
    if marked.len() != mesh.triangles.len() {
        return Err(format!(
            "{} marks for a mesh of {} triangles",
            marked.len(),
            mesh.triangles.len()
        ));
    }
    if mesh.part.iter().any(|&p| p as usize >= scene.parts.len()) {
        return Err("the mesh does not belong to this scene: mesh it again".into());
    }
    let plate = plate(scene)?;
    let round: Vec<Solid> = solids(scene, plate.as_ref())?
        .into_iter()
        .filter(|s| s.round.is_some())
        .collect();
    let radii = radii(mesh, &round)?;

    let edges = Edges::of(mesh);
    let cut = edges.cut(marked);

    let mut out = Mesh {
        nodes: mesh.nodes.clone(),
        ..Mesh::default()
    };
    let mut from: Vec<[u32; 2]> = (0..mesh.nodes.len() as u32).map(|i| [i, i]).collect();
    let mut middle = vec![u32::MAX; edges.ends.len()];
    let more: usize = (0..edges.ends.len()).filter(|&e| cut[e]).count();
    // Each cut edge splits the two triangles beside it once.
    if mesh.triangles.len() + 2 * more > limit {
        return Err(format!(
            "refining needs {} triangles, more than the limit of {limit}: mark fewer of them",
            mesh.triangles.len() + 2 * more
        ));
    }
    for (e, &[a, b]) in edges.ends.iter().enumerate() {
        if !cut[e] {
            continue;
        }
        let (p, q) = (mesh.nodes[a as usize], mesh.nodes[b as usize]);
        let mut m = scale(add(p, q), 0.5);
        for &t in &edges.beside[e] {
            if t == u32::MAX || mesh.normal(t as usize)[2].abs() > 0.5 {
                continue;
            }
            let part = mesh.part[t as usize] as usize;
            if let Some(i) = round.iter().position(|s| s.part == part) {
                m = onto_can(m, &round[i], radii[i]);
            } else if let Some(plate) = plate.as_ref().filter(|p| p.part == part) {
                m = onto_rim(m, p, q, plate);
            }
        }
        middle[e] = out.nodes.len() as u32;
        out.nodes.push(m);
        from.push([a, b]);
    }
    for (t, ids) in mesh.triangles.iter().enumerate() {
        let own = edges.of[t];
        let k = edges.longest[t] as usize;
        let mid = |i: usize| {
            let e = own[(k + i) % 3] as usize;
            cut[e].then(|| middle[e])
        };
        let [a, b, c] = [ids[k], ids[(k + 1) % 3], ids[(k + 2) % 3]];
        let start = out.triangles.len();
        match mid(0) {
            None => out.triangles.push(*ids),
            Some(m) => {
                match mid(1) {
                    None => out.triangles.push([m, b, c]),
                    Some(p) => out.triangles.extend([[m, b, p], [m, p, c]]),
                }
                match mid(2) {
                    None => out.triangles.push([a, m, c]),
                    Some(q) => out.triangles.extend([[a, m, q], [m, c, q]]),
                }
            }
        }
        let made = out.triangles.len() - start;
        out.part.extend(std::iter::repeat_n(mesh.part[t], made));
    }
    swap_diagonals(&mut out);
    for s in round.iter().filter(|s| s.over.is_none()) {
        right_volume(&mut out, s);
    }
    out.check()?;
    Ok((out, from))
}

struct Edges {
    ends: Vec<[u32; 2]>,
    /// The two triangles at each edge.
    beside: Vec<[u32; 2]>,
    /// The three edges of each triangle, from corner k to k + 1.
    of: Vec<[u32; 3]>,
    longest: Vec<u8>,
}

impl Edges {
    fn of(mesh: &Mesh) -> Self {
        let mut known: HashMap<(u32, u32), u32> = HashMap::with_capacity(2 * mesh.triangles.len());
        let mut out = Self {
            ends: Vec::new(),
            beside: Vec::new(),
            of: Vec::new(),
            longest: Vec::new(),
        };
        for (t, ids) in mesh.triangles.iter().enumerate() {
            let own = [0, 1, 2].map(|k| {
                let (a, b) = (ids[k], ids[(k + 1) % 3]);
                let e = *known.entry((a.min(b), a.max(b))).or_insert_with(|| {
                    out.ends.push([a.min(b), a.max(b)]);
                    out.beside.push([u32::MAX; 2]);
                    out.ends.len() as u32 - 1
                });
                let two = &mut out.beside[e as usize];
                two[usize::from(two[0] != u32::MAX)] = t as u32;
                e
            });
            let long = |e: u32| {
                let [a, b] = out.ends[e as usize].map(|i| mesh.nodes[i as usize]);
                norm(sub(a, b))
            };
            // Equal edges need the same answer from both sides, so the number decides.
            let better = |&i: &usize, &j: &usize| {
                let (x, y) = (long(own[i]), long(own[j]));
                x.total_cmp(&y).then(own[j].cmp(&own[i]))
            };
            let k = (0..3).max_by(|i, j| better(i, j)).unwrap_or(0);
            out.longest.push(k as u8);
            out.of.push(own);
        }
        out
    }

    /// All edges of the marked triangles, and the longest one of every triangle that has any.
    fn cut(&self, marked: &[bool]) -> Vec<bool> {
        let mut cut = vec![false; self.ends.len()];
        let mut stack = Vec::new();
        for t in (0..marked.len()).filter(|&t| marked[t]) {
            for e in self.of[t] {
                if !std::mem::replace(&mut cut[e as usize], true) {
                    stack.push(e);
                }
            }
        }
        while let Some(e) = stack.pop() {
            for t in self.beside[e as usize] {
                if t == u32::MAX {
                    continue;
                }
                let e = self.of[t as usize][self.longest[t as usize] as usize];
                if !std::mem::replace(&mut cut[e as usize], true) {
                    stack.push(e);
                }
            }
        }
        cut
    }
}

fn from_axis(p: V3, centre: P2) -> f64 {
    (p[0] - centre[0]).hypot(p[1] - centre[1])
}

/// The radius the nodes of each can lie on, which is a little more than the true one.
fn radii(mesh: &Mesh, round: &[Solid]) -> Result<Vec<f64>, String> {
    let mut low = vec![f64::INFINITY; round.len()];
    let mut high = vec![0.0f64; round.len()];
    for (t, ids) in mesh.triangles.iter().enumerate() {
        let Some(i) = round.iter().position(|s| s.part == mesh.part[t] as usize) else {
            continue;
        };
        if mesh.normal(t)[2].abs() > 0.5 {
            continue;
        }
        for v in ids {
            let r = from_axis(mesh.nodes[*v as usize], round[i].centre());
            low[i] = low[i].min(r);
            high[i] = high[i].max(r);
        }
    }
    for i in 0..round.len() {
        if !(high[i] > 0.0 && high[i] - low[i] < 1e-6 * high[i]) {
            return Err("the mesh does not belong to this scene: mesh it again".into());
        }
    }
    Ok(high)
}

fn onto_can(m: V3, s: &Solid, radius: f64) -> V3 {
    let c = s.centre();
    let f = radius / from_axis(m, c);
    [c[0] + f * (m[0] - c[0]), c[1] + f * (m[1] - c[1]), m[2]]
}

/// Halfway along the outline, if both ends of the edge lie on the same piece of it.
fn onto_rim(m: V3, p: V3, q: V3, plate: &Plate) -> V3 {
    let (p, q) = ([p[0], p[1]], [q[0], q[1]]);
    for piece in plate.outline.pieces() {
        if matches!(piece, Piece::Line(..)) {
            continue;
        }
        let l = piece.length();
        let ((a, da), (b, db)) = (piece.locate(p), piece.locate(q));
        if da.max(db) > 1e-7 * l {
            continue;
        }
        let closed = crate::plane::away(piece.at(0.0), piece.at(l)) < 1e-9 * l;
        let mut s = 0.5 * (a + b);
        if closed && (a - b).abs() > 0.5 * l {
            s = (s + 0.5 * l).rem_euclid(l);
        }
        let x = piece.at(s);
        return [x[0], x[1], m[2]];
    }
    m
}

/// Finer triangles follow a circle better, so its nodes move inwards to keep the volume.
fn right_volume(mesh: &mut Mesh, s: &Solid) {
    let Some((r, c)) = s.round else { return };
    let mut volume = 0.0;
    let mut own = vec![false; mesh.nodes.len()];
    for t in (0..mesh.triangles.len()).filter(|&t| mesh.part[t] as usize == s.part) {
        for v in mesh.triangles[t] {
            own[v as usize] = true;
        }
        let [a, b, c] = mesh.corners(t).map(|p| [p[0], p[1], p[2] - s.z[0]]);
        volume += dot(a, cross(b, c)) / 6.0;
    }
    let wider = (PI * r * r * (s.z[1] - s.z[0]).abs() / volume).sqrt();
    for (p, _) in mesh.nodes.iter_mut().zip(own).filter(|(_, own)| *own) {
        for k in 0..2 {
            p[k] = c[k] + wider * (p[k] - c[k]);
        }
    }
}

/// Delaunay swaps between neighbours that lie (almost) in one plane.
fn swap_diagonals(mesh: &mut Mesh) {
    let mut across: HashMap<(u32, u32), u32> = HashMap::with_capacity(3 * mesh.triangles.len());
    for (t, ids) in mesh.triangles.iter().enumerate() {
        for k in 0..3 {
            across.insert((ids[k], ids[(k + 1) % 3]), t as u32);
        }
    }
    let mut stack: Vec<u32> = (0..mesh.triangles.len() as u32).collect();
    let mut left = 10 * mesh.triangles.len();
    let flat = 20f64.to_radians().cos();
    while let Some(t) = stack.pop() {
        let t = t as usize;
        for k in 0..3 {
            let ids = mesh.triangles[t];
            let (a, b, c) = (ids[k], ids[(k + 1) % 3], ids[(k + 2) % 3]);
            let Some(&o) = across.get(&(b, a)) else {
                continue;
            };
            let o = o as usize;
            let far = mesh.triangles[o].iter().find(|&&v| v != a && v != b);
            let Some(&d) = far else { continue };
            if mesh.part[o] != mesh.part[t]
                || across.contains_key(&(c, d))
                || across.contains_key(&(d, c))
            {
                continue;
            }
            let [pa, pb, pc, pd] = [a, b, c, d].map(|v| mesh.nodes[v as usize]);
            let angle = |at: V3, p: V3, q: V3| {
                let (u, v) = (sub(p, at), sub(q, at));
                norm(cross(u, v)).atan2(dot(u, v))
            };
            if angle(pc, pa, pb) + angle(pd, pa, pb) <= PI + 1e-6 {
                continue;
            }
            let n = [mesh.normal(t), mesh.normal(o)];
            if dot(n[0], n[1]) < flat {
                continue;
            }
            let new = [[pc, pa, pd], [pd, pb, pc]];
            let up = new.iter().all(|[p, q, r]| {
                let spin = cross(sub(*q, *p), sub(*r, *p));
                dot(spin, n[0]) > 0.9 * norm(spin) && dot(spin, n[1]) > 0.9 * norm(spin)
            });
            if !up || left == 0 {
                continue;
            }
            left -= 1;
            mesh.triangles[t] = [c, a, d];
            mesh.triangles[o] = [d, b, c];
            across.remove(&(a, b));
            across.remove(&(b, a));
            for (t, ids) in [(t, [c, a, d]), (o, [d, b, c])] {
                for k in 0..3 {
                    across.insert((ids[k], ids[(k + 1) % 3]), t as u32);
                }
            }
            stack.extend([t as u32, o as u32]);
            for e in [(a, c), (d, a), (b, d), (c, b)] {
                stack.extend(across.get(&e));
            }
            break;
        }
    }
}
