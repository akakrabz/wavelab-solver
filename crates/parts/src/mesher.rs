//! From a scene to a closed surface mesh.

use crate::clash::{clash, covers};
use crate::curve::{turned, Loop, Place, TURN};
use crate::plane::{away, fill, Border, Trouble, P2};
use crate::size::Sizes;
use crate::{Mesh, Part, Port, Scene, Shape, V3};
use std::collections::HashMap;
use std::f64::consts::PI;

/// Most triangles, unless `Detail::limit` says otherwise.
pub const LIMIT: usize = 200_000;
/// A part with less air than this under it stands on the board.
const STANDS: f64 = 0.05e-3;
/// Bodies from files keep at least this much air under them, so that they stay separate.
const HAIR: f64 = 0.1e-3;
/// Least room between parts, and from a part to the edge of the board.
const ROOM: f64 = 0.02e-3;
/// The side of a block that lies this close to the edge of the board is taken as flush with it.
const FLUSH: f64 = 0.05e-3;
/// Crossings of outlines closer to a corner than this are at the corner.
const SAME: f64 = 2e-6;
/// Beyond this no part is widened into its neighbour.
const NEAR: f64 = 5e-3;

/// How fine the mesh is.
#[derive(Clone, Debug, PartialEq)]
pub struct Detail {
    /// Longest edge anywhere, metres.
    pub size: f64,
    /// Finer around these.
    pub spots: Vec<Spot>,
    /// How much longer an edge may be than its neighbour, 1.2 to 2.
    pub growth: f64,
    /// Longest edge at the sharp outer edges of the board and its parts, where sound varies
    /// fastest. None for `size`.
    pub edges: Option<f64>,
    /// Give up beyond this many triangles.
    pub limit: usize,
}

/// Edges at most `size` long within `radius` of `at`, growing outside of it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Spot {
    pub at: V3,
    pub radius: f64,
    pub size: f64,
}

impl Detail {
    pub fn even(size: f64) -> Self {
        Self {
            size,
            spots: Vec::new(),
            growth: 1.4,
            edges: None,
            limit: LIMIT,
        }
    }

    /// Finer at every port of the scene: edges of `size` out to its radius.
    pub fn at_ports(mut self, scene: &Scene, size: f64) -> Self {
        self.spots.extend(scene.ports.iter().map(|p| Spot {
            at: scene.place(p).0,
            radius: p.radius,
            size,
        }));
        self
    }

    fn check(&self) -> Result<(), String> {
        let good = |v: f64| v.is_finite() && v > 0.0;
        if !good(self.size) || self.edges.is_some_and(|e| !good(e)) {
            return Err("the size of the triangles must be more than 0".into());
        }
        if self.spots.iter().any(|s| !good(s.size)) {
            return Err("the size of the triangles at a fine spot must be more than 0".into());
        }
        if !(self.growth.is_finite() && self.growth > 1.0) {
            return Err("the growth of the triangles must be more than 1, such as 1.4".into());
        }
        Ok(())
    }
}

/// An upright solid with the same outline at every height.
pub struct Solid {
    pub part: usize,
    foot: Loop,
    /// Radius and centre of a round one.
    pub round: Option<(f64, P2)>,
    /// Heights of the end near the board and of the far one.
    pub z: [f64; 2],
    stands: bool,
    /// Where its outline meets that of the board, if it stands over the edge or flush with it:
    /// places on its own outline and on the board's.
    pub over: Option<Vec<(Place, Place)>>,
    /// Air round it on the face it stands on.
    room: f64,
}

impl Solid {
    pub fn centre(&self) -> P2 {
        self.round.map_or([0.0; 2], |r| r.1)
    }
}

pub struct Plate {
    pub part: usize,
    pub outline: Loop,
    thickness: f64,
}

fn mm(x: f64) -> String {
    let digits = if x.abs() < 0.0995e-3 { 3 } else { 2 };
    format!("{:.digits$} mm", x * 1e3)
}

/// The outer surface of everything in the scene that is on: one closed surface for the board and
/// what stands on it, and one for each part with air under it.
///
/// Curved walls: all nodes of a can lie on one cylinder, a little wider than the true one, so that
/// its volume is exactly right. Round corners of the board have their nodes on the true arc.
pub fn mesh(scene: &Scene, detail: &Detail) -> Result<Mesh, String> {
    detail.check()?;
    check_sizes(scene)?;
    let plate = plate(scene)?;
    let mut solids = solids(scene, plate.as_ref())?;
    check_room(scene, &mut solids)?;
    check_ports(scene, plate.as_ref(), &solids)?;

    let sizes = sizes(detail, plate.as_ref(), &solids);
    let mut work = Work {
        scene,
        detail,
        sizes: &sizes,
        wider: 1.0,
        most: f64::INFINITY,
        out: Mesh::default(),
    };
    let mut feet = Vec::new();
    for s in &solids {
        feet.push(work.solid(s)?);
    }
    if let Some(p) = &plate {
        work.plate(p, &solids, &feet)?;
    }
    let mut bodies = Vec::new();
    for (i, p) in scene.parts.iter().enumerate().filter(|(_, p)| p.on) {
        if let Shape::Body { .. } = p.shape {
            let start = work.out.triangles.len();
            work.body(i, p, plate.as_ref())?;
            bodies.push(start..work.out.triangles.len());
        }
    }
    for own in bodies {
        check_body(scene, plate.is_some(), &work.out, own)?;
    }
    if work.out.triangles.is_empty() {
        return Err("there is no part to mesh".into());
    }
    work.out.check()?;
    Ok(work.out)
}

fn check_sizes(scene: &Scene) -> Result<(), String> {
    for p in scene.parts.iter().filter(|p| p.on) {
        for (name, value) in p.clone().sizes() {
            let v = *value;
            let whole = format!("{}.{name}", p.name);
            if !v.is_finite() {
                return Err(format!("{whole} is not a number"));
            }
            let free = matches!(name, "x" | "y" | "turn");
            let zero = matches!(name, "lift" | "corner");
            if v < 0.0 && !free || v == 0.0 && !free && !zero {
                let least = if zero { "0 or more" } else { "more than 0" };
                let shown = if name == "scale" {
                    format!("{v}")
                } else {
                    mm(v)
                };
                return Err(format!("{whole} is {shown}: it must be {least}"));
            }
        }
    }
    for p in &scene.ports {
        if !(p.x.is_finite() && p.y.is_finite() && p.radius.is_finite()) {
            return Err(format!("the place of port {} is not a number", p.name));
        }
        if p.radius <= 0.0 {
            return Err(format!("{}.radius must be more than 0", p.name));
        }
    }
    Ok(())
}

pub fn plate(scene: &Scene) -> Result<Option<Plate>, String> {
    let mut found: Option<Plate> = None;
    for (part, p) in scene.parts.iter().enumerate().filter(|(_, p)| p.on) {
        let Shape::Board {
            width,
            depth,
            thickness,
            corner,
            ref outline,
        } = p.shape
        else {
            continue;
        };
        if let Some(f) = &found {
            let first = &scene.parts[f.part].name;
            return Err(format!(
                "{first} and {} are both boards: switch one off",
                p.name
            ));
        }
        let outline = if outline.is_empty() {
            let most = 0.5 * width.min(depth);
            if corner > most * (1.0 + 1e-9) {
                return Err(format!(
                    "{}.corner is {}: at most half the shorter side, {}, fits",
                    p.name,
                    mm(corner),
                    mm(most)
                ));
            }
            // A radius that no triangle could show is left out.
            let corner = if corner < 1e-3 * most {
                0.0
            } else {
                corner.min(most)
            };
            Loop::rectangle([p.x, p.y], width, depth, corner, p.turn)
        } else {
            if outline.iter().flatten().any(|v| !v.is_finite()) {
                return Err(format!("the outline of {} is not a number", p.name));
            }
            let place = |q: &P2| {
                let q = turned([q[0] * width, q[1] * depth], p.turn);
                [q[0] + p.x, q[1] + p.y]
            };
            let points: Vec<P2> = outline.iter().map(place).collect();
            let free = Loop::free(&points).map_err(|e| format!("the outline of {} {e}", p.name))?;
            if free.tangled() {
                return Err(format!("the outline of {} crosses itself", p.name));
            }
            free
        };
        found = Some(Plate {
            part,
            outline,
            thickness,
        });
    }
    Ok(found)
}

pub fn solids(scene: &Scene, plate: Option<&Plate>) -> Result<Vec<Solid>, String> {
    let mut out = Vec::new();
    let t = plate.map_or(0.0, |p| p.thickness);
    for (part, p) in scene.parts.iter().enumerate().filter(|(_, p)| p.on) {
        let at = [p.x, p.y];
        let (foot, round, height) = match p.shape {
            Shape::Block {
                width,
                depth,
                height,
            } => (Loop::rectangle(at, width, depth, 0.0, p.turn), None, height),
            Shape::Can { diameter, height } => {
                let r = diameter / 2.0;
                (Loop::circle(at, r), Some((r, at)), height)
            }
            _ => continue,
        };
        let stands = plate.is_some() && p.lift < STANDS;
        let lift = if stands { 0.0 } else { p.lift };
        let z = if p.bottom {
            [-t - lift, -t - lift - height]
        } else {
            [lift, lift + height]
        };
        let mut solid = Solid {
            part,
            foot,
            round,
            z,
            stands,
            over: None,
            room: f64::INFINITY,
        };
        if let (true, Some(plate)) = (stands, plate) {
            settle(&mut solid, &plate.outline).map_err(|()| {
                let board = &scene.parts[plate.part].name;
                format!(
                    "{} just touches the edge of {board}: move it by {}",
                    p.name,
                    mm(2.0 * FLUSH)
                )
            })?;
        }
        out.push(solid);
    }
    Ok(out)
}

/// How a part stands on the board: inside its outline, over the edge or beside it. Fails if they
/// only touch.
fn settle(s: &mut Solid, outline: &Loop) -> Result<(), ()> {
    let margin = outline.margin(&s.foot);
    s.room = margin;
    if margin >= FLUSH {
        return Ok(());
    }
    if s.round.is_none() {
        if let Some(f) = s.foot.flush(outline, FLUSH) {
            s.foot = f;
        }
    }
    let meet = s.foot.meetings(outline, SAME);
    if meet.is_empty() {
        if outline.holds(s.foot.polygon[0]) {
            return if margin >= ROOM { Ok(()) } else { Err(()) };
        }
        if s.foot.margin(outline) >= ROOM {
            // The board ends all round under the part.
            s.over = Some(meet);
            return Ok(());
        }
        s.stands = false;
        s.room = s.foot.gap(outline);
        return if s.room >= ROOM { Ok(()) } else { Err(()) };
    }
    if s.round.is_some() && margin > -ROOM {
        return Err(());
    }
    // They must share more than a line.
    let at = |m: &(Place, Place)| s.foot.chains[m.0.chain].at(m.0.s);
    let within = |a: &Loop, p: P2| a.depth(p) < -ROOM;
    let share = s.foot.polygon.iter().any(|&p| within(outline, p))
        || outline.polygon.iter().any(|&p| within(&s.foot, p))
        || meet.iter().any(|a| {
            meet.iter().any(|b| {
                let (a, b) = (at(a), at(b));
                let mid = [0.5 * (a[0] + b[0]), 0.5 * (a[1] + b[1])];
                within(outline, mid) && within(&s.foot, mid)
            })
        });
    if !share || meet.len() < 2 {
        return Err(());
    }
    s.room = f64::INFINITY;
    s.over = Some(meet);
    Ok(())
}

/// Every solid must have air round it, apart from the face it stands on.
fn check_room(scene: &Scene, solids: &mut [Solid]) -> Result<(), String> {
    let name = |s: &Solid| &scene.parts[s.part].name;
    let mut room: Vec<f64> = solids.iter().map(|s| s.room).collect();
    for (i, a) in solids.iter().enumerate() {
        for (j, b) in solids.iter().enumerate().skip(i + 1) {
            let [a0, a1] = [a.z[0].min(a.z[1]), a.z[0].max(a.z[1])];
            let [b0, b1] = [b.z[0].min(b.z[1]), b.z[0].max(b.z[1])];
            let over = (b0 - a1).max(a0 - b1);
            let clear = a.foot.clear(&b.foot);
            if over >= STANDS || clear >= NEAR {
                continue;
            }
            let gap = a.foot.gap(&b.foot);
            if gap < 0.0 && over < 0.0 {
                return Err(format!(
                    "{} and {} overlap by {}: move one of them",
                    name(a),
                    name(b),
                    mm((-gap).min(-over))
                ));
            }
            if gap < ROOM {
                return Err(format!(
                    "{} and {} touch: keep {} between them",
                    name(a),
                    name(b),
                    mm(if over >= 0.0 { STANDS } else { ROOM })
                ));
            }
            room[i] = room[i].min(gap);
            room[j] = room[j].min(gap);
        }
    }
    for (s, room) in solids.iter_mut().zip(room) {
        s.room = room;
    }
    Ok(())
}

fn check_ports(scene: &Scene, plate: Option<&Plate>, solids: &[Solid]) -> Result<(), String> {
    let Some(plate) = plate else { return Ok(()) };
    let board = &scene.parts[plate.part].name;
    for port in &scene.ports {
        let Port { name, radius, .. } = port;
        let at = [port.x, port.y];
        let out = plate.outline.depth(at) + radius;
        if out > 0.0 {
            return Err(format!(
                "port {name} is {} over the edge of {board}: move it, or resize {board}",
                mm(out)
            ));
        }
        for s in solids.iter().filter(|s| s.stands) {
            let part = &scene.parts[s.part];
            if part.bottom == port.bottom && s.foot.depth(at) < *radius {
                return Err(format!(
                    "port {name} is under {}: move one of them",
                    part.name
                ));
            }
        }
    }
    Ok(())
}

fn check_body(
    scene: &Scene,
    board: bool,
    mesh: &Mesh,
    own: std::ops::Range<usize>,
) -> Result<(), String> {
    if let Some((a, b)) = clash(mesh, own.clone()) {
        let name = |i: u16| &scene.parts[i as usize].name;
        return Err(format!(
            "{} and {} cut into each other: move one of them, or lift it",
            name(a),
            name(b)
        ));
    }
    let part = &scene.parts[mesh.part[own.start] as usize];
    for port in scene
        .ports
        .iter()
        .filter(|p| board && p.bottom == part.bottom)
    {
        let (at, facing) = scene.place(port);
        if covers(mesh, own.clone(), at, facing[2], 3.0 * HAIR) {
            return Err(format!(
                "port {} is under {}: move one of them",
                port.name, part.name
            ));
        }
    }
    Ok(())
}

fn sizes(detail: &Detail, plate: Option<&Plate>, solids: &[Solid]) -> Sizes {
    let mut out = Sizes::new(detail, plate.map(|p| (p.outline.clone(), p.thickness)));
    let edges = detail.edges.unwrap_or(detail.size);
    // A strip of width w gets edges of at most 2w, so that no angle in it is below 26 degrees.
    if let Some(p) = plate {
        let bends = p.outline.bends();
        let corners = p.outline.corners();
        for z in [0.0, -p.thickness] {
            out.ring(&p.outline, z, edges.min(2.0 * p.thickness));
            for &(at, size) in &bends {
                out.point([at[0], at[1], z], size);
            }
        }
        for c in corners {
            out.line([c[0], c[1], 0.0], [c[0], c[1], -p.thickness], edges);
        }
        necks(&mut out, p, detail.size);
        for bottom in [false, true] {
            let z = if bottom { -p.thickness } else { 0.0 };
            let mut loops = vec![&p.outline];
            let here = |s: &&Solid| s.stands && (s.z[1] < s.z[0]) == bottom;
            loops.extend(solids.iter().filter(here).map(|s| &s.foot));
            let mut cross = Vec::new();
            for s in solids.iter().filter(here) {
                for (m, _) in s.over.iter().flatten() {
                    cross.push(s.foot.chains[m.chain].at(m.s));
                }
            }
            // Next to a crossing the outlines may have a corner or another crossing.
            for &x in &cross {
                let ends = loops.iter().flat_map(|l| l.corners());
                let far = ends.chain(cross.iter().copied()).map(|p| away(p, x));
                let far = far.filter(|&d| d > SAME).fold(f64::INFINITY, f64::min);
                out.point([x[0], x[1], z], far);
            }
            gaps(&mut out, &loops, &cross, z, detail.size);
        }
    }
    for s in solids {
        let height = (s.z[1] - s.z[0]).abs();
        if let Some((r, _)) = s.round {
            let narrow = (2.0 * height).min(r * TURN).min(narrowest(r, s.room));
            for (z, sharp) in [(s.z[0], !s.stands || s.over.is_some()), (s.z[1], true)] {
                let edge = if sharp { edges } else { detail.size };
                out.ring(&s.foot, z, edge.min(narrow));
            }
            continue;
        }
        let c = s.foot.corners();
        let long = |i: usize| s.foot.chains[i % 4].length();
        for i in 0..4 {
            let (a, b) = (c[i], c[(i + 1) % 4]);
            for (z, sharp) in [(s.z[0], !s.stands || s.over.is_some()), (s.z[1], true)] {
                let edge = if sharp { edges } else { detail.size };
                let narrow = 2.0 * height.min(long(i + 1));
                out.line([a[0], a[1], z], [b[0], b[1], z], edge.min(narrow));
            }
            let narrow = 2.0 * long(i).min(long(i + 1));
            out.line(
                [a[0], a[1], s.z[0]],
                [a[0], a[1], s.z[1]],
                edges.min(narrow),
            );
        }
    }
    out
}

/// Longest edge on a can of radius r with a neighbour at distance `room`. Sectors of angle a have
/// the area of the true ones on a radius wider by a²/12: no more than a sixth of the room.
fn narrowest(r: f64, room: f64) -> f64 {
    (2.0 * room * r).sqrt()
}

/// Smaller triangles where outlines on one face come close to each other.
fn gaps(out: &mut Sizes, loops: &[&Loop], cross: &[P2], z: f64, size: f64) {
    for (i, a) in loops.iter().enumerate() {
        let near: Vec<&Loop> = loops
            .iter()
            .enumerate()
            .filter(|&(j, b)| j != i && a.clear(b) < size)
            .map(|(_, b)| *b)
            .collect();
        if near.is_empty() {
            continue;
        }
        for piece in a.pieces() {
            let l = piece.length();
            let mut s = 0.0;
            loop {
                let p = piece.at(s);
                let mut d = f64::INFINITY;
                for b in &near {
                    if b.at_least(p) < d {
                        d = d.min(b.away(p));
                    }
                }
                // Outlines that cross are close to each other there, which needs nothing.
                let apart = cross.iter().all(|&x| away(x, p) > 3.0 * d);
                if d >= ROOM && apart {
                    out.point([p[0], p[1], z], 1.8 * d);
                }
                if s >= l {
                    break;
                }
                s = (s + (0.5 * d).max(d - 0.5 * size).max(ROOM)).min(l);
            }
        }
    }
}

/// The same where the board itself is narrow.
fn necks(out: &mut Sizes, plate: &Plate, size: f64) {
    let p = &plate.outline.polygon;
    let n = p.len();
    let mut s = vec![0.0];
    for i in 0..n {
        s.push(s[i] + away(p[i], p[(i + 1) % n]));
    }
    let whole = s[n];
    for i in 0..n {
        let long = s[i + 1] - s[i];
        let cuts = (4.0 * long / size).ceil().clamp(1.0, 2000.0);
        for k in 0..cuts as usize {
            let f = k as f64 / cuts;
            let (a, b) = (p[i], p[(i + 1) % n]);
            let x = [a[0] + f * (b[0] - a[0]), a[1] + f * (b[1] - a[1])];
            let here = s[i] + f * long;
            let mut least = f64::INFINITY;
            for j in (0..n).filter(|&j| j != i) {
                let d = crate::curve::to_line(p[j], p[(j + 1) % n], x);
                if d >= least {
                    continue;
                }
                let apart = |t: f64| {
                    let a = (t - here).abs();
                    a.min(whole - a)
                };
                // Next to each other round a corner does not count.
                if apart(s[j]).min(apart(s[j + 1])) > 3.0 * d {
                    least = d;
                }
            }
            for z in [0.0, -plate.thickness] {
                out.point([x[0], x[1], z], 2.0 * least);
            }
        }
    }
}

/// Nodes round an outline at one height: per chain, arc length and number, both ends included.
type Ring = Vec<Vec<(f64, u32)>>;

/// What a ring has to fit in with.
#[derive(Default)]
struct Fixed {
    /// Places that need a node, and the node if it is there already.
    nodes: Vec<(Place, Option<u32>)>,
    /// Chain, start and end of the runs that have all their nodes.
    full: Vec<(usize, f64, f64)>,
}

/// The nodes of a part's ring that the outline of the board has to take over.
fn share(s: &Solid, foot: &Ring, outline: &Loop, fixed: &mut Fixed) {
    let Some(meet) = &s.over else { return };
    for (own, theirs) in meet {
        let node = foot[own.chain].iter().find(|n| n.0 == own.s);
        fixed.nodes.push((*theirs, node.map(|n| n.1)));
    }
    // Where a side is flush with the edge, all of them.
    for (i, chain) in s.foot.chains.iter().enumerate() {
        let next = (i + 1) % s.foot.chains.len();
        let long = chain.length();
        let mut here: Vec<(f64, Place)> = Vec::new();
        for (own, theirs) in meet {
            if own.chain == i {
                here.push((own.s, *theirs));
            }
            if s.foot.sharp && own.chain == next && own.s == 0.0 {
                here.push((long, *theirs));
            }
        }
        here.sort_by(|a, b| a.0.total_cmp(&b.0));
        for w in here.windows(2) {
            let ((from, theirs), (to, _)) = (w[0], w[1]);
            if s.round.is_some() || outline.away(chain.at(0.5 * (from + to))) > SAME {
                continue;
            }
            for &(at, id) in &foot[i] {
                if at > from && at < to {
                    let s = theirs.s + at - from;
                    let chain = theirs.chain;
                    fixed.nodes.push((Place { chain, s }, Some(id)));
                }
            }
            let end = theirs.s + to - from;
            fixed.full.push((theirs.chain, theirs.s, end - SAME));
        }
    }
}

struct Work<'a> {
    scene: &'a Scene,
    detail: &'a Detail,
    sizes: &'a Sizes,
    /// At most this much is a round part widened after its faces are filled.
    wider: f64,
    /// Longest edge on the part at hand.
    most: f64,
    out: Mesh,
}

impl Work<'_> {
    fn trouble(&self, part: usize, t: Trouble) -> String {
        let name = &self.scene.parts[part].name;
        match t {
            Trouble::TooMany => {
                let limit = self.detail.limit;
                let mut least = self.detail.edges.unwrap_or(self.detail.size);
                for s in &self.detail.spots {
                    least = least.min(s.size);
                }
                format!(
                    "the mesh needs more than {limit} triangles, reached at {name}: use longer \
                     edges (now {} in the open, {} at the finest)",
                    mm(self.detail.size),
                    mm(least.min(self.detail.size))
                )
            }
            Trouble::Crossed => {
                format!("the outlines on {name} come too close to each other: move the parts apart")
            }
        }
    }

    fn room(&self) -> usize {
        self.detail.limit.saturating_sub(self.out.triangles.len())
    }

    fn node(&mut self, p: V3) -> u32 {
        self.out.nodes.push(p);
        self.out.nodes.len() as u32 - 1
    }

    fn ring(&mut self, part: usize, outline: &Loop, z: f64, fixed: &Fixed) -> Result<Ring, String> {
        let mut out = Vec::new();
        for (i, chain) in outline.chains.iter().enumerate() {
            let here = |f: &&(Place, Option<u32>)| f.0.chain == i;
            let known: Vec<_> = fixed.nodes.iter().filter(here).collect();
            let mut cuts: Vec<f64> = known.iter().map(|f| f.0.s).collect();
            cuts.sort_by(f64::total_cmp);
            let s = self.sizes.along(chain, z, &cuts, self.detail.limit);
            let s = s.map_err(|t| self.trouble(part, t))?;
            let last = s.len() - 1;
            let mut ids = Vec::with_capacity(s.len());
            for &s in &s[..last] {
                let old = known.iter().find(|f| f.0.s == s);
                let id = match old.and_then(|f| f.1) {
                    Some(id) => id,
                    None => {
                        let full = |f: &(usize, f64, f64)| f.0 == i && f.1 < s && s < f.2;
                        if old.is_none() && fixed.full.iter().any(full) {
                            continue;
                        }
                        let p = chain.at(s);
                        self.node([p[0], p[1], z])
                    }
                };
                ids.push((s, id));
            }
            ids.push((s[last], 0));
            out.push(ids);
        }
        for i in 0..out.len() {
            let next = out[(i + 1) % out.len()][0].1;
            if let Some(l) = out[i].last_mut() {
                l.1 = next;
            }
        }
        Ok(out)
    }

    /// The walls between a lower and an upper ring, facing out.
    fn walls(
        &mut self,
        part: usize,
        outline: &Loop,
        z: [f64; 2],
        low: &Ring,
        high: &Ring,
    ) -> Result<(), String> {
        let mut posts = Vec::new();
        for chain in &outline.chains {
            let p = chain.at(0.0);
            let heights = self.sizes.upright_nodes(p, z, self.most, self.detail.limit);
            let heights = heights.map_err(|t| self.trouble(part, t))?;
            let ids: Vec<(f64, u32)> = heights
                .into_iter()
                .map(|z| (z, self.node([p[0], p[1], z])))
                .collect();
            posts.push(ids);
        }
        for (i, chain) in outline.chains.iter().enumerate() {
            let long = chain.length();
            let next = &posts[(i + 1) % posts.len()];
            let mut border: Vec<(P2, u32)> = Vec::new();
            border.extend(low[i].iter().map(|&(s, id)| ([s, z[0]], id)));
            border.extend(next.iter().map(|&(z, id)| ([long, z], id)));
            border.extend(high[i].iter().rev().map(|&(s, id)| ([s, z[1]], id)));
            border.extend(posts[i].iter().rev().map(|&(z, id)| ([0.0, z], id)));
            let place = |q: P2| {
                let p = chain.at(q[0]);
                [p[0], p[1], q[1]]
            };
            self.face(part, &[(border, 1)], &|_, _| Some((part, false)), &place)?;
        }
        Ok(())
    }

    /// Fill a face and hang it on the nodes of its border: loops, each with the bit of its group.
    /// `side` says for the groups a place is inside of, and the place, to which part it belongs and
    /// if it is seen from the other side. None: no surface there.
    fn face(
        &mut self,
        part: usize,
        loops: &[(Vec<(P2, u32)>, u8)],
        side: &dyn Fn(u8, P2) -> Option<(usize, bool)>,
        place: &dyn Fn(P2) -> V3,
    ) -> Result<(), String> {
        let mut border = Border {
            points: Vec::new(),
            loops: Vec::new(),
        };
        let mut ids = Vec::new();
        let mut known = HashMap::new();
        for (nodes, group) in loops {
            let one = nodes.iter().map(|&(p, id)| {
                *known.entry(p.map(f64::to_bits)).or_insert_with(|| {
                    border.points.push(p);
                    ids.push(id);
                    ids.len() as u32 - 1
                })
            });
            let one = one.collect();
            border.loops.push((one, *group));
        }
        let size = |q: P2| self.sizes.at(place(q)).min(self.most) / self.wider;
        let keep = |groups: u8| groups > 0 && side(groups, [f64::NAN; 2]).is_some();
        let filled = fill(&border, &keep, &size, self.room());
        let filled = filled.map_err(|t| self.trouble(part, t))?;
        let mut at = border.points;
        for q in filled.inner {
            ids.push(self.node(place(q)));
            at.push(q);
        }
        for (t, groups) in filled.triangles.into_iter().zip(filled.inside) {
            let c = t.map(|i| at[i as usize]);
            let mid = [0, 1].map(|k| (c[0][k] + c[1][k] + c[2][k]) / 3.0);
            let Some((part, down)) = side(groups, mid) else {
                continue;
            };
            let [a, b, c] = t.map(|i| ids[i as usize]);
            let t = if down { [a, c, b] } else { [a, b, c] };
            self.out.triangles.push(t);
            self.out.part.push(part as u16);
        }
        Ok(())
    }

    fn flat(&self, ring: &Ring) -> Vec<(P2, u32)> {
        let ids = ring.iter().flat_map(|c| &c[..c.len() - 1]);
        ids.map(|&(_, id)| {
            let p = self.out.nodes[id as usize];
            ([p[0], p[1]], id)
        })
        .collect()
    }

    fn cap(&mut self, part: usize, ring: &Ring, z: f64, down: bool) -> Result<(), String> {
        let ring = self.flat(ring);
        self.face(part, &[(ring, 1)], &|_, _| Some((part, down)), &|q| {
            [q[0], q[1], z]
        })
    }

    /// A can or a block. The ring at its near end is returned; it stays open if it stands.
    fn solid(&mut self, s: &Solid) -> Result<Ring, String> {
        let (first_node, first) = (self.out.nodes.len(), self.out.triangles.len());
        if let Some((r, _)) = s.round {
            // At least six nodes round it at every height, more next to a close neighbour.
            self.most = self
                .detail
                .size
                .min(r * 2.0 * TURN)
                .min(narrowest(r, s.room));
            if s.over.is_none() {
                self.wider = 1.0 + (self.most / r).powi(2) / 10.0;
            }
        }
        let meet = s.over.iter().flatten().map(|m| (m.0, None));
        let fixed = Fixed {
            nodes: meet.collect(),
            full: Vec::new(),
        };
        let near = self.ring(s.part, &s.foot, s.z[0], &fixed)?;
        let far = self.ring(s.part, &s.foot, s.z[1], &Fixed::default())?;
        let up = s.z[1] > s.z[0];
        if up {
            self.walls(s.part, &s.foot, s.z, &near, &far)?;
        } else {
            self.walls(s.part, &s.foot, [s.z[1], s.z[0]], &far, &near)?;
        }
        self.cap(s.part, &far, s.z[1], !up)?;
        if !s.stands {
            self.cap(s.part, &near, s.z[0], up)?;
        }
        // Over the edge of the board its nodes stay on the true circle, where the outlines cross.
        if let (Some((r, centre)), None) = (s.round, &s.over) {
            // Heights over the near end, where the open side adds nothing.
            let mut volume = 0.0;
            for t in first..self.out.triangles.len() {
                let [a, b, c] = self.out.corners(t).map(|p| [p[0], p[1], p[2] - s.z[0]]);
                volume += crate::dot(a, crate::cross(b, c)) / 6.0;
            }
            let true_volume = PI * r * r * (s.z[1] - s.z[0]).abs();
            let wider = (true_volume / volume).sqrt();
            for p in &mut self.out.nodes[first_node..] {
                for k in 0..2 {
                    p[k] = centre[k] + wider * (p[k] - centre[k]);
                }
            }
        }
        self.wider = 1.0;
        self.most = f64::INFINITY;
        Ok(near)
    }

    fn plate(&mut self, p: &Plate, solids: &[Solid], feet: &[Ring]) -> Result<(), String> {
        let bottom = -p.thickness;
        let mut rims = Vec::new();
        for (z, down) in [(bottom, true), (0.0, false)] {
            let mut fixed = Fixed::default();
            let here = |s: &&(&Solid, &Ring)| s.0.stands && (s.0.z[1] < s.0.z[0]) == down;
            let all: Vec<_> = solids.iter().zip(feet).collect();
            let all: Vec<_> = all.iter().filter(here).collect();
            for (s, foot) in &all {
                share(s, foot, &p.outline, &mut fixed);
            }
            let rim = self.ring(p.part, &p.outline, z, &fixed)?;
            let mut loops = vec![(self.flat(&rim), 1)];
            loops.extend(all.iter().map(|(_, foot)| (self.flat(foot), 2)));
            // In the outline: the board's face. Under a part but beyond the outline: its lower side.
            let side = |groups: u8, at: P2| match groups {
                1 => Some((p.part, down)),
                2 => {
                    let own = all.iter().min_by(|a, b| {
                        let d = |s: &Solid| s.foot.depth(at);
                        d(a.0).total_cmp(&d(b.0))
                    });
                    own.map(|s| (s.0.part, !down))
                }
                _ => None,
            };
            self.face(p.part, &loops, &side, &|q| [q[0], q[1], z])?;
            rims.push(rim);
        }
        self.walls(p.part, &p.outline, [bottom, 0.0], &rims[0], &rims[1])
    }

    /// A closed surface from a file. Its own z = 0 lies on the face of the board; on the lower face
    /// it is turned over about its x axis first.
    fn body(&mut self, i: usize, p: &Part, plate: Option<&Plate>) -> Result<(), String> {
        let Shape::Body {
            surface,
            file,
            scale,
        } = &p.shape
        else {
            return Ok(());
        };
        if surface.triangles.is_empty() {
            return Err(format!("{} has no surface: load {file} again", p.name));
        }
        surface
            .check()
            .map_err(|e| format!("{} from {file}: {e}", p.name))?;
        if surface.triangles.len() > self.room() {
            return Err(self.trouble(i, Trouble::TooMany));
        }
        let lowest = surface.nodes.iter().fold(f64::INFINITY, |m, q| m.min(q[2])) * scale;
        let mut lift = p.lift;
        if plate.is_some() && lowest + lift < HAIR && lowest + lift > -5.0 * HAIR {
            lift = HAIR - lowest;
        }
        let t = plate.map_or(0.0, |p| p.thickness);
        let start = self.out.nodes.len() as u32;
        for q in &surface.nodes {
            let [x, y, z] = q.map(|v| v * scale);
            let (y, z) = if p.bottom {
                (-y, -z - lift - t)
            } else {
                (y, z + lift)
            };
            let q = turned([x, y], p.turn);
            self.out.nodes.push([q[0] + p.x, q[1] + p.y, z]);
        }
        for t in &surface.triangles {
            self.out.triangles.push(t.map(|v| v + start));
            self.out.part.push(i as u16);
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Smallest angle in degrees, and the share of triangles with one below 20.
    fn angles(m: &Mesh) -> (f64, f64) {
        let all: Vec<f64> = (0..m.triangles.len()).map(|t| m.least_angle(t)).collect();
        let few = all.iter().filter(|a| a.to_degrees() < 20.0).count();
        let least = all.iter().copied().fold(f64::INFINITY, f64::min);
        (least.to_degrees(), few as f64 / all.len() as f64)
    }

    #[test]
    fn bat16_is_closed_and_has_the_right_volume() {
        let start = std::time::Instant::now();
        let m = mesh(&Scene::bat16(), &Detail::even(1e-3)).unwrap();
        let took = start.elapsed();
        let (least, few) = angles(&m);
        let (count, nodes) = (m.triangles.len(), m.nodes.len());
        eprintln!("{count} triangles, {nodes} nodes in {took:?}, angles {least} {few}");
        let board = (0.13 * 0.085 - (4.0 - PI) * 4e-6) * 1.6e-3;
        let cans = 3.0 * PI * 6.25e-3f64.powi(2) * 20e-3;
        assert!((m.volume() / (board + cans) - 1.0).abs() < 1e-4);
        assert!(m.longest() <= 1e-3, "{}", m.longest());
        assert!(least > 20.0 && few == 0.0);
    }
}
