//! The full matrix, and the same operators applied to a known flux without storing them.
//!
//! Total pressure p outside a rigid body, normal n into the air, q = ∂p/∂n, on the surface:
//!   ½p = p_inc + Kp − Vq   and its normal derivative   ½q = q_inc + Wp − K′q,
//! V, K, K′, W with the kernels G, ∂G/∂n_y, ∂G/∂n_x, ∂²G/∂n_x∂n_y, G = e^(−jkr)/(4πr). The first alone
//! fails at the resonances of the inside, so add α times the second (Burton and Miller, Proc. R. Soc.
//! A 323, 1971):
//!   (½ − K − αW) p = p_inc + α·q_inc − Vq − α(½ + K′) q.
//! α = −j/k for e^(+jωt): on a flat wall W → −jk/2 for sound along the normal, which makes the bracket
//! 1; with +j/k it would be 0. Tested against hat functions φᵢ, and W by parts (Maue; Nédélec):
//!   ∫φᵢ Wφⱼ = −∫∫ G (curl φᵢ·curl φⱼ − k² φᵢφⱼ n_x·n_y).

use crate::fill;
use crate::near::{self, Near};
use crate::panel::Panel;
use crate::rules::{sin_cos_f32, Point, SIX, THREE};
use crate::system::{Method, Options};
use crate::{Progress, Step, Stop, C64};
use num_complex::Complex32;
use parts::{norm, sub, Mesh, V3};
use rayon::prelude::*;
use std::f64::consts::PI;
use std::sync::{Mutex, OnceLock};
use std::time::Instant;

/// Triangles worked on at once.
pub(crate) const L: usize = 16;
/// Triangles per block.
const BLOCK: usize = 128;
/// Pairs whose centres are farther apart than this many times the sum of their radii take the fast
/// single-precision way: 1e-4 of G and 2e-3 of ∂G/∂n_y wrong at the limit with six points, as the tests of
/// `pair.rs` check. The second number is for three points, 2e-3 and 2e-2 wrong there.
pub(crate) const FAR: [f64; 2] = [1.5, 3.0];
/// Triangles whose radius is below this many radians of phase need three points only.
pub(crate) const SMALL: f64 = 0.35;

pub(crate) type Lanes = [f32; L];
pub(crate) const NONE: Lanes = [0.0; L];

/// Neighbouring triangles with the same number of points, ready for vector instructions.
pub(crate) struct Block {
    pub triangles: Vec<u32>,
    pub centre: V3,
    pub radius: f64,
    /// Largest radius of a triangle.
    pub largest: f64,
    pub points: usize,
    pub lanes: Vec<Slot>,
}

/// `L` triangles. Points are relative to the centre of the block.
pub(crate) struct Slot {
    pub x: [[Lanes; 3]; 6],
    /// Weight times area times hat function.
    pub hat: [[Lanes; 3]; 6],
    pub weight: [Lanes; 6],
    pub normal: [Lanes; 3],
    /// Edges over twice the area.
    pub curl: [[Lanes; 3]; 3],
    pub centre: [Lanes; 3],
    pub radius: Lanes,
    /// The centres again, not relative, and the radii.
    place: [[f64; L]; 3],
    reach: [f64; L],
    /// 1 where there is a triangle.
    pub real: Lanes,
}

pub(crate) struct Shape {
    pub panels: Vec<Panel>,
    /// Nodes of every triangle.
    pub corners: Vec<[u32; 3]>,
    /// How many there are.
    pub nodes: usize,
    pub blocks: Vec<Block>,
    /// Distance of the farthest node from the origin.
    pub reach: f64,
}

fn rule(points: usize) -> &'static [Point] {
    if points == 3 {
        &THREE
    } else {
        &SIX
    }
}

impl Shape {
    pub fn new(mesh: &Mesh, k: f64) -> Self {
        let panels: Vec<Panel> = (0..mesh.triangles.len())
            .map(|t| Panel::new(mesh.corners(t)))
            .collect();
        let mut blocks = Vec::new();
        for small in [true, false] {
            let mut all: Vec<u32> = (0..panels.len() as u32)
                .filter(|&t| (k * panels[t as usize].radius < SMALL) == small)
                .collect();
            split(&mut all, &panels, BLOCK, &mut |part| {
                // neighbours together also within the block: the card takes `L` at a time
                split(part, &panels, L, &mut |_| ());
                blocks.push(Block::new(part, &panels, if small { 3 } else { 6 }));
            });
        }
        Self {
            corners: mesh.triangles.clone(),
            nodes: mesh.nodes.len(),
            reach: mesh.nodes.iter().map(|&x| norm(x)).fold(0.0, f64::max),
            panels,
            blocks,
        }
    }

    fn row(&self, t: u32, i: usize) -> usize {
        self.corners[t as usize][i] as usize
    }
}

/// Halve along the longest side until the parts have at most `size` triangles.
fn split(all: &mut [u32], panels: &[Panel], size: usize, done: &mut dyn FnMut(&mut [u32])) {
    if all.is_empty() {
        return;
    }
    if all.len() <= size {
        done(all);
        return;
    }
    let (mut low, mut high) = ([f64::MAX; 3], [f64::MIN; 3]);
    for &t in all.iter() {
        for a in 0..3 {
            low[a] = low[a].min(panels[t as usize].centre[a]);
            high[a] = high[a].max(panels[t as usize].centre[a]);
        }
    }
    let long = sub(high, low);
    let axis = (0..3)
        .max_by(|&a, &b| long[a].total_cmp(&long[b]))
        .unwrap_or(0);
    let half = (all.len() / 2).next_multiple_of(L).min(all.len() - 1);
    all.select_nth_unstable_by(half, |&a, &b| {
        panels[a as usize].centre[axis].total_cmp(&panels[b as usize].centre[axis])
    });
    let (a, b) = all.split_at_mut(half);
    split(a, panels, size, done);
    split(b, panels, size, done);
}

impl Block {
    fn new(triangles: &[u32], panels: &[Panel], points: usize) -> Self {
        let mut centre = [0.0; 3];
        for &t in triangles {
            centre = parts::add(centre, panels[t as usize].centre);
        }
        let centre = parts::scale(centre, 1.0 / triangles.len() as f64);
        let mut radius = 0.0f64;
        let mut largest = 0.0f64;
        let lanes = triangles
            .chunks(L)
            .map(|chunk| {
                let mut s = Slot {
                    x: [[NONE; 3]; 6],
                    hat: [[NONE; 3]; 6],
                    weight: [NONE; 6],
                    normal: [NONE; 3],
                    curl: [[NONE; 3]; 3],
                    centre: [NONE; 3],
                    radius: NONE,
                    place: [[0.0; L]; 3],
                    reach: [0.0; L],
                    real: NONE,
                };
                for (m, &t) in chunk.iter().enumerate() {
                    let p = &panels[t as usize];
                    radius = radius.max(norm(sub(p.centre, centre)) + p.radius);
                    largest = largest.max(p.radius);
                    s.real[m] = 1.0;
                    s.radius[m] = p.radius as f32;
                    s.reach[m] = p.radius;
                    let middle = sub(p.centre, centre);
                    for a in 0..3 {
                        s.place[a][m] = p.centre[a];
                        s.normal[a][m] = p.normal[a] as f32;
                        s.centre[a][m] = middle[a] as f32;
                        for i in 0..3 {
                            s.curl[i][a][m] = (0.5 * p.edges[i][a] / p.area) as f32;
                        }
                    }
                    for (q, (b, w)) in rule(points).iter().enumerate() {
                        let x = sub(p.at(b), centre);
                        s.weight[q][m] = (w * p.area) as f32;
                        for a in 0..3 {
                            s.x[q][a][m] = x[a] as f32;
                            s.hat[q][a][m] = (w * p.area * b[a]) as f32;
                        }
                    }
                }
                s
            })
            .collect();
        Self {
            triangles: triangles.to_vec(),
            centre,
            radius,
            largest,
            points,
            lanes,
        }
    }

    /// 1 for every triangle of `slot` that is far from `t`, else 0; and whether all of them are.
    ///
    /// The only place where this is decided, for the processor, the card and the near pairs. It gives the
    /// same answer with the two triangles exchanged.
    pub fn far(&self, slot: &Slot, t: &Panel, from: &Block) -> (Lanes, bool) {
        let limit = self.limit(from);
        let mut mask = NONE;
        let mut all = true;
        for m in 0..L {
            let [x, y, z] = [0, 1, 2].map(|a| slot.place[a][m] - t.centre[a]);
            let reach = limit * (slot.reach[m] + t.radius);
            let far = x * x + y * y + z * z > reach * reach;
            mask[m] = if far { slot.real[m] } else { 0.0 };
            all &= far || slot.real[m] == 0.0;
        }
        (mask, all)
    }

    fn limit(&self, other: &Block) -> f64 {
        FAR[usize::from(self.points.min(other.points) == 3)]
    }

    /// No triangle here can be near one of `other`.
    pub fn apart(&self, other: &Block) -> bool {
        let gap = norm(sub(self.centre, other.centre)) - self.radius - other.radius;
        gap > self.limit(other) * (self.largest + other.largest)
    }
}

/// One point that sends, relative to the centre of the receiving block.
struct Sender {
    y: [f32; 3],
    hat: [f32; 3],
    weight: f32,
}

fn senders(p: &Panel, points: usize, from: V3, scale: f64) -> ([Sender; 6], usize) {
    let r = rule(points);
    let one = |q: usize| {
        let (b, w) = r[q.min(r.len() - 1)];
        Sender {
            y: sub(p.at(&b), from).map(|v| v as f32),
            hat: b.map(|h| (scale * w * p.area * h) as f32),
            weight: (scale * w * p.area) as f32,
        }
    };
    (std::array::from_fn(one), r.len())
}

#[inline(always)]
pub(crate) fn fused<const FMA: bool>(a: f32, b: f32, c: f32) -> f32 {
    if FMA {
        a.mul_add(b, c)
    } else {
        a * b + c
    }
}

/// e^(−jkr)/r and what its derivatives need, for `L` receivers and one sender.
pub(crate) struct Wave {
    pub re: Lanes,
    pub im: Lanes,
    pub kr: Lanes,
    pub over2: Lanes,
    pub d: [Lanes; 3],
}

#[inline(always)]
pub(crate) fn wave<const FMA: bool>(x: &[Lanes; 3], y: &[f32; 3], k: f32) -> Wave {
    let mut w = Wave {
        re: NONE,
        im: NONE,
        kr: NONE,
        over2: NONE,
        d: [NONE; 3],
    };
    for m in 0..L {
        let (a, b, c) = (x[0][m] - y[0], x[1][m] - y[1], x[2][m] - y[2]);
        // the floor keeps masked lanes finite
        let r2 = fused::<FMA>(a, a, fused::<FMA>(b, b, c * c)).max(1e-20);
        let over = 1.0 / r2.sqrt();
        let kr = k * r2 * over;
        let (sin, cos) = sin_cos_f32(kr);
        w.re[m] = cos * over;
        w.im[m] = -sin * over;
        w.kr[m] = kr;
        w.over2[m] = over * over;
        w.d[0][m] = a;
        w.d[1][m] = b;
        w.d[2][m] = c;
    }
    w
}

/// Real and imaginary parts for one column, three corners and `L` triangles.
type Part = [[Lanes; 2]; 3];

/// Adds the pairs of `slot` with one triangle: `out[j]` for its three corners.
#[inline(always)]
#[allow(clippy::too_many_arguments)]
fn far_entries<const FMA: bool>(
    slot: &Slot,
    receive: usize,
    send: &[Sender],
    normal: [f32; 3],
    curl: [[f32; 3]; 3],
    k: f32,
    mask: &Lanes,
    out: [&mut Part; 3],
) {
    let mut local = [[[NONE; 2]; 3]; 3]; // [j][i]
    let mut whole = [NONE; 2];
    let mut facing = NONE;
    for m in 0..L {
        facing[m] = k
            * (normal[0] * slot.normal[0][m]
                + normal[1] * slot.normal[1][m]
                + normal[2] * slot.normal[2][m]);
    }
    for a in 0..receive {
        let mut by_hat = [[NONE; 2]; 3];
        let mut sum = [NONE; 2];
        for y in send {
            let w = wave::<FMA>(&slot.x[a], &y.y, k);
            for m in 0..L {
                let dn = normal[0] * w.d[0][m] + normal[1] * w.d[1][m] + normal[2] * w.d[2][m];
                let t = dn * w.over2[m];
                let (g, h, kr, f) = (w.re[m], w.im[m], w.kr[m], facing[m]);
                // −∂G/∂n_y + jk n·n′ G
                let re = -fused::<FMA>(t, fused::<FMA>(-kr, h, g), f * h);
                let im = fused::<FMA>(-t, fused::<FMA>(kr, g, h), f * g);
                for j in 0..3 {
                    by_hat[j][0][m] = fused::<FMA>(y.hat[j], re, by_hat[j][0][m]);
                    by_hat[j][1][m] = fused::<FMA>(y.hat[j], im, by_hat[j][1][m]);
                }
                sum[0][m] = fused::<FMA>(y.weight, g, sum[0][m]);
                sum[1][m] = fused::<FMA>(y.weight, h, sum[1][m]);
            }
        }
        for c in 0..2 {
            for m in 0..L {
                whole[c][m] = fused::<FMA>(slot.weight[a][m], sum[c][m], whole[c][m]);
            }
            for j in 0..3 {
                for i in 0..3 {
                    for m in 0..L {
                        local[j][i][c][m] =
                            fused::<FMA>(slot.hat[a][i][m], by_hat[j][c][m], local[j][i][c][m]);
                    }
                }
            }
        }
    }
    let over = 1.0 / k;
    for (j, out) in out.into_iter().enumerate() {
        for i in 0..3 {
            for m in 0..L {
                let c = &slot.curl[i];
                let e = over * (c[0][m] * curl[j][0] + c[1][m] * curl[j][1] + c[2][m] * curl[j][2]);
                // −(j/k) curl·curl ∫∫G
                out[i][0][m] += mask[m] * fused::<FMA>(e, whole[1][m], local[j][i][0][m]);
                out[i][1][m] += mask[m] * fused::<FMA>(-e, whole[0][m], local[j][i][1][m]);
            }
        }
    }
}

/// Adds −V + (j/k)K′ of `loads` (one flux per source at each sending point) at the receiving points.
#[inline(always)]
fn far_flux<const FMA: bool>(
    slot: &Slot,
    receive: usize,
    send: &[Sender],
    loads: &[[[f32; 2]; 6]],
    k: f32,
    mask: &Lanes,
    out: &mut [[[Lanes; 2]; 6]],
) {
    for a in 0..receive {
        for (q, y) in send.iter().enumerate() {
            let w = wave::<FMA>(&slot.x[a], &y.y, k);
            let (mut re, mut im) = (NONE, NONE);
            for m in 0..L {
                let dn = slot.normal[0][m] * w.d[0][m]
                    + slot.normal[1][m] * w.d[1][m]
                    + slot.normal[2][m] * w.d[2][m];
                // ∂G/∂n_x = −n_x·(x − y)(1 + jkr) G/r²
                let t = -dn * w.over2[m] / k * mask[m];
                let (g, h, kr) = (w.re[m], w.im[m], w.kr[m]);
                re[m] = -fused::<FMA>(t, fused::<FMA>(kr, g, h), g * mask[m]);
                im[m] = fused::<FMA>(t, fused::<FMA>(-kr, h, g), -h * mask[m]);
            }
            for (load, out) in loads.iter().zip(out.iter_mut()) {
                let [u, v] = load[q];
                for m in 0..L {
                    out[a][0][m] = fused::<FMA>(u, re[m], fused::<FMA>(-v, im[m], out[a][0][m]));
                    out[a][1][m] = fused::<FMA>(u, im[m], fused::<FMA>(v, re[m], out[a][1][m]));
                }
            }
        }
    }
}

/// Two copies of a function, one for processors with AVX2 and FMA.
macro_rules! wide {
    ($name:ident, $wide:ident, $inner:ident, ($($arg:ident: $type:ty),*)) => {
        #[cfg(target_arch = "x86_64")]
        #[target_feature(enable = "avx2,fma")]
        #[allow(clippy::too_many_arguments)]
        fn $wide($($arg: $type),*) {
            $inner::<true>($($arg),*)
        }
        #[allow(clippy::too_many_arguments)]
        fn $name($($arg: $type),*) {
            #[cfg(target_arch = "x86_64")]
            if $crate::rules::has_wide() {
                // SAFETY: the processor has AVX2 and FMA
                return unsafe { $wide($($arg),*) };
            }
            $inner::<false>($($arg),*)
        }
    };
}
pub(crate) use wide;
wide!(entries_far, entries_wide, far_entries, (slot: &Slot, receive: usize, send: &[Sender],
    normal: [f32; 3], curl: [[f32; 3]; 3], k: f32, mask: &Lanes, out: [&mut Part; 3]));
wide!(flux_far, flux_wide, far_flux, (slot: &Slot, receive: usize, send: &[Sender],
    loads: &[[[f32; 2]; 6]], k: f32, mask: &Lanes, out: &mut [[[Lanes; 2]; 6]]));

/// The matrix, and what is kept from making it.
pub(crate) struct Filled {
    /// ½M − K + (j/k)W, column after column.
    pub a: Vec<Complex32>,
    pub near: Near,
    /// Why the processor did some of it although the card looked worth it.
    pub note: Option<String>,
}

/// Progress of near and far pairs, which run at the same time.
struct Meter<'a> {
    tell: &'a (dyn Fn(Progress) + Sync),
    /// Work done and in all: near, far.
    done: Mutex<([f64; 2], f32)>,
    all: [f64; 2],
    /// Both share the processor, so their work adds up; else the slower one counts.
    shared: bool,
}

impl Meter<'_> {
    fn add(&self, kind: usize, work: f64) {
        let mut at = self.done.lock().unwrap_or_else(|e| e.into_inner());
        at.0[kind] += work;
        let part = |i: usize| at.0[i] / self.all[i].max(1.0);
        let done = if self.shared {
            (at.0[0] + at.0[1]) / (self.all[0] + self.all[1]).max(1.0)
        } else {
            part(0).min(part(1))
        } as f32;
        let end = (0..2).all(|i| at.0[i] >= self.all[i]);
        let done = if end { 1.0 } else { done.min(0.99) };
        if done >= at.1 + 0.005 || (end && at.1 < 1.0) {
            at.1 = done;
            (self.tell)(Progress {
                step: Step::Matrix,
                done,
            });
        }
    }
}

/// A near pair takes as long as so many far ones.
const NEAR: f64 = 60.0;

/// Whether the card is to do the far pairs of `senders` triangles, and the seconds after which it is slower
/// than the processor. `sources`: for the fluxes of so many, 0 for the matrix.
fn choose(shape: &Shape, k: f64, options: &Options, senders: f64, sources: usize) -> (bool, f64) {
    match options.method {
        Method::Processor => (false, f64::INFINITY),
        Method::Card => (true, f64::INFINITY),
        Method::Auto => {
            let limit = on_processor(shape, senders, sources);
            let columns = if sources == 0 { shape.nodes } else { 0 };
            let worth = fill::worth(limit, senders, shape.panels.len() as f64, columns);
            (worth && fill::fine(shape, k).is_ok(), limit)
        }
    }
}

pub(crate) fn assemble(
    shape: &Shape,
    k: f64,
    options: &Options,
    progress: &(dyn Fn(Progress) + Sync),
    stop: &Stop,
) -> Result<Filled, String> {
    profiling::scope!("matrix");
    let n = shape.nodes;
    // written by all threads: `vec!` takes 0.3 to 0.7 s for 19,000 points
    let mut a: Vec<Complex32> = rayon::iter::repeat_n(Complex32::default(), n * n).collect();
    let columns: Vec<Mutex<&mut [Complex32]>> = a.chunks_mut(n).map(Mutex::new).collect();
    let list = near::list(shape);
    stop.check()?;
    let triangles = shape.panels.len() as f64;
    let (use_card, limit) = choose(shape, k, options, triangles, 0);
    let meter = Meter {
        tell: progress,
        done: Mutex::default(),
        all: [NEAR * list.len() as f64, triangles * triangles],
        shared: !use_card,
    };
    let near = || {
        let done = |pairs: usize| meter.add(0, NEAR * pairs as f64);
        near::integrate(shape, k, &list, &columns, &done, stop)
    };
    let work = |b: &Block| triangles * b.triangles.len() as f64;
    let mut note = None;
    // blocks whose columns the card has done
    let mut finished = 0;
    let near = if use_card {
        let mut found = Ok(Near::default());
        let mut tried = Ok(());
        rayon::in_place_scope(|s| {
            s.spawn(|_| found = near());
            tried = fill::matrix(
                shape,
                k,
                &list,
                limit,
                options,
                &columns,
                stop,
                &mut |blocks| {
                    shape.blocks[finished..blocks]
                        .iter()
                        .for_each(|b| meter.add(1, work(b)));
                    finished = blocks;
                },
            );
        });
        match tried {
            Ok(()) => (),
            Err(why) if stop.stopped() || options.method == Method::Card => return Err(why),
            Err(why) if finished == 0 => {
                note = Some(format!("The processor filled the matrix: {why}"));
            }
            Err(why) => {
                let part = 100 * finished / shape.blocks.len();
                note = Some(format!(
                    "The card gave up after {part} % of the matrix, the processor did the rest: {why}"
                ));
            }
        }
        found?
    } else {
        near()?
    };
    shape.blocks[finished..]
        .par_iter()
        .try_for_each(|from| -> Result<(), String> {
            far_columns(shape, k, from, &columns, stop)?;
            meter.add(1, work(from));
            Ok(())
        })?;
    drop(columns);
    Ok(Filled { a, near, note })
}

/// Everything that one block sends to triangles far away, on the processor.
fn far_columns(
    shape: &Shape,
    k: f64,
    from: &Block,
    columns: &[Mutex<&mut [Complex32]>],
    stop: &Stop,
) -> Result<(), String> {
    profiling::scope!("matrix: far pairs");
    // the nodes this block touches
    let mut touched: Vec<u32> = from
        .triangles
        .iter()
        .flat_map(|&t| shape.corners[t as usize])
        .collect();
    touched.sort_unstable();
    touched.dedup();
    let place = |i: u32| touched.binary_search(&i).unwrap_or(0);
    let local: Vec<[usize; 3]> = from
        .triangles
        .iter()
        .map(|&t| shape.corners[t as usize].map(place))
        .collect();
    let mut buffer: Vec<Part> = Vec::new();
    for to in &shape.blocks {
        stop.check()?;
        let slots = to.lanes.len();
        buffer.clear();
        buffer.resize(touched.len() * slots, [[NONE; 2]; 3]);
        let clear = to.apart(from);
        for (&t, local) in from.triangles.iter().zip(&local) {
            let p = &shape.panels[t as usize];
            let (send, count) = senders(p, from.points, to.centre, 1.0 / (4.0 * PI));
            let normal = p.normal.map(|v| v as f32);
            let curl = p.edges.map(|e| e.map(|v| (0.5 * v / p.area) as f32));
            for (s, slot) in to.lanes.iter().enumerate() {
                let mask = if clear {
                    slot.real
                } else {
                    to.far(slot, p, from).0
                };
                let [a, b, c] = local.map(|c| c * slots + s);
                // three different nodes, so three different places
                let Ok(out) = buffer.get_disjoint_mut([a, b, c]) else {
                    continue;
                };
                entries_far(
                    slot,
                    to.points,
                    &send[..count],
                    normal,
                    curl,
                    k as f32,
                    &mask,
                    out,
                );
            }
        }
        for (c, &column) in touched.iter().enumerate() {
            let mut col = columns[column as usize]
                .lock()
                .unwrap_or_else(|e| e.into_inner());
            for (s, &t) in to.triangles.iter().enumerate() {
                let part = &buffer[c * slots + s / L];
                for i in 0..3 {
                    col[shape.row(t, i)] += Complex32::new(part[i][0][s % L], part[i][1][s % L]);
                }
            }
        }
    }
    Ok(())
}

/// Seconds that all cores need for the far pairs of `sending` triangles with all others: the matrix, or
/// the fluxes of some sources. From the speed of one core, measured once.
fn on_processor(shape: &Shape, sending: f64, sources: usize) -> f64 {
    static SPEED: OnceLock<f64> = OnceLock::new();
    let Some(block) = shape.blocks.last() else {
        return 0.0;
    };
    let points: f64 = shape
        .blocks
        .iter()
        .map(|b| (b.points * b.triangles.len()) as f64)
        .sum();
    let each = points / shape.panels.len() as f64;
    let speed = SPEED.get_or_init(|| {
        let p = &shape.panels[block.triangles[0] as usize];
        let (send, count) = senders(p, block.points, block.centre, 1.0);
        let mut out = [[[NONE; 2]; 3]; 3];
        let mut best = f64::INFINITY;
        for _ in 0..5 {
            let clock = Instant::now();
            for i in 0..64 {
                let slot = &block.lanes[i % block.lanes.len()];
                let [a, b, c] = &mut out;
                entries_far(
                    slot,
                    block.points,
                    &send[..count],
                    [0.0, 0.0, 1.0],
                    [[1.0; 3]; 3],
                    1.0,
                    &slot.real,
                    [a, b, c],
                );
            }
            best = best.min(clock.elapsed().as_secs_f64());
        }
        std::hint::black_box(&out);
        best / (64 * L * block.points * count) as f64
    });
    let cores = crate::dense::pool().current_num_threads() as f64;
    let kind = if sources == 0 {
        1.0
    } else {
        FLUX[0] + FLUX[1] * sources as f64
    };
    sending * each * points * speed * kind / cores
}

/// Time for fluxes over that for the matrix: for any number, and for each source.
const FLUX: [f64; 2] = [0.6, 0.05];

/// −Vg + (j/k)(½ + K′)g tested with every hat function, for a flux g given at the corners of each
/// triangle. `flux[source][triangle]`; the result is one column per source. Second, why the processor did
/// it although the card looked worth it.
pub(crate) fn apply(
    shape: &Shape,
    k: f64,
    flux: &[Vec<[C64; 3]>],
    near: &Near,
    options: &Options,
    stop: &Stop,
) -> Result<(Vec<C64>, Option<String>), String> {
    let (n, many) = (shape.nodes, flux.len());
    let zero = C64::new(0.0, 0.0);
    let mut out = vec![zero; n * many];
    // rounding leaves a trace of flux in the plane of a source: that is not worth the work
    let traces: Vec<f64> = flux
        .iter()
        .map(|g| 1e-12 * g.iter().flatten().map(|v| v.norm()).fold(0.0, f64::max))
        .collect();
    let sends = |t: usize| {
        let loud = |(g, trace): (&Vec<[C64; 3]>, &f64)| g[t].iter().any(|v| v.norm() > *trace);
        flux.iter().zip(&traces).any(loud)
    };
    let live: Vec<bool> = (0..shape.panels.len()).map(sends).collect();
    let senders = live.iter().filter(|&&l| l).count();
    if senders == 0 {
        return Ok((out, None));
    }
    let (use_card, limit) = choose(shape, k, options, senders as f64, many);
    let mut note = None;
    let mut done = false;
    if use_card {
        match fill::flux(
            shape,
            k,
            &near.pairs,
            limit,
            options,
            flux,
            &live,
            &mut out,
            stop,
        ) {
            Ok(()) => done = true,
            Err(why) if stop.stopped() || options.method == Method::Card => return Err(why),
            Err(why) => {
                out.fill(zero);
                note = Some(format!("The processor worked out the sources: {why}"));
            }
        }
    }
    if !done {
        far_fluxes(shape, k, flux, &live, &mut out, stop)?;
    }
    out.par_chunks_mut(n).zip(flux).try_for_each(|(out, g)| {
        stop.check()?;
        near.apply(shape, g, out);
        Ok::<(), String>(())
    })?;
    Ok((out, note))
}

/// The part of [`apply`] for triangles far from each other, on the processor.
fn far_fluxes(
    shape: &Shape,
    k: f64,
    flux: &[Vec<[C64; 3]>],
    live: &[bool],
    out: &mut [C64],
    stop: &Stop,
) -> Result<(), String> {
    let (n, many) = (shape.nodes, flux.len());
    let zero = C64::new(0.0, 0.0);
    let live: Vec<Vec<u32>> = shape
        .blocks
        .iter()
        .map(|b| {
            let all = b.triangles.iter().copied();
            all.filter(|&t| live[t as usize]).collect()
        })
        .collect();
    let blocks: Vec<Vec<[C64; 3]>> = shape
        .blocks
        .par_iter()
        .map(|to| -> Result<Vec<[C64; 3]>, String> {
            let slots = to.lanes.len();
            let mut sums = vec![[[NONE; 2]; 6]; slots * many];
            let mut rest = vec![[zero; 3]; to.triangles.len() * many];
            let mut loads = vec![[[0f32; 2]; 6]; many];
            for (from, live) in shape.blocks.iter().zip(&live) {
                stop.check()?;
                let clear = to.apart(from);
                for &t in live {
                    let p = &shape.panels[t as usize];
                    let (send, count) = senders(p, from.points, to.centre, 1.0 / (4.0 * PI));
                    for (load, g) in loads.iter_mut().zip(flux) {
                        let g = g[t as usize];
                        for (load, y) in load.iter_mut().zip(&send) {
                            let v: C64 = (0..3).map(|j| g[j] * f64::from(y.hat[j])).sum();
                            *load = [v.re as f32, v.im as f32];
                        }
                    }
                    for (s, slot) in to.lanes.iter().enumerate() {
                        let mask = if clear {
                            slot.real
                        } else {
                            to.far(slot, p, from).0
                        };
                        let out = &mut sums[s * many..(s + 1) * many];
                        flux_far(
                            slot,
                            to.points,
                            &send[..count],
                            &loads,
                            k as f32,
                            &mask,
                            out,
                        );
                    }
                }
            }
            for at in 0..to.triangles.len() {
                let slot = &to.lanes[at / L];
                let m = at % L;
                for c in 0..many {
                    let sum = &sums[(at / L) * many + c];
                    for q in 0..to.points {
                        let v = C64::new(f64::from(sum[q][0][m]), f64::from(sum[q][1][m]));
                        for i in 0..3 {
                            rest[at * many + c][i] += v * f64::from(slot.hat[q][i][m]);
                        }
                    }
                }
            }
            Ok(rest)
        })
        .collect::<Result<_, _>>()?;
    for (block, part) in shape.blocks.iter().zip(blocks) {
        for (at, &t) in block.triangles.iter().enumerate() {
            for c in 0..many {
                for i in 0..3 {
                    out[c * n + shape.row(t, i)] += part[at * many + c][i];
                }
            }
        }
    }
    Ok(())
}
