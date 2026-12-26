//! The tree of tiles and the threads that evaluate it.

use egui::{Pos2, Rect};
use num_complex::Complex64 as C64;
use std::collections::{HashMap, HashSet, VecDeque};
use std::ops::RangeInclusive;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use super::cheb::{basis, cheb, fill, spread, tail, value, MORE, N, P, PP, TESTS};

/// Tile points, tests, and points in place of hidden ones.
const SLOTS: usize = PP + TESTS + MORE;
use crate::scene3d::{Lens, V3};

/// Computes the field at many points; NaN inside bodies.
pub type Eval = dyn Fn(&[[f64; 3]]) -> Vec<C64> + Send + Sync;
/// Quick test for a point inside a body.
pub type Inside = dyn Fn([f64; 3]) -> bool + Send + Sync;

/// Time one call of the field should take.
const CALL: f64 = 0.02;
/// Most tiles kept.
const MOST: usize = 24_000;
/// Finest level under the first tiles.
const DEEPEST: u8 = 16;
/// Steps a side of the search for bodies in a tile.
const LOOK: usize = 33;
/// First tiles are at most this many wavelengths wide: half of it is what a tile can just show with
/// an error below 1 %.
const FIRST: f64 = 2.9;
const MOST_FIRST: f64 = 24.0;

/// A parallelogram in space: `origin + u·across + v·up`, u and v from 0 to 1.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Patch {
    pub origin: [f64; 3],
    pub across: [f64; 3],
    pub up: [f64; 3],
}

impl Patch {
    pub fn at(&self, u: f64, v: f64) -> [f64; 3] {
        std::array::from_fn(|k| self.origin[k] + u * self.across[k] + v * self.up[k])
    }

    fn sides(&self) -> [f64; 2] {
        [self.across, self.up].map(|a| a.iter().map(|x| x * x).sum::<f64>().sqrt())
    }
}

/// What to draw and how to compute it.
#[derive(Clone)]
pub struct Field {
    pub eval: Arc<Eval>,
    /// Saves work at edges and draws them sharp. Without it, tiles shrink around the NaN points.
    pub inside: Option<Arc<Inside>>,
    /// Shortest wavelength, metres; 0 if there is none. Skips levels too coarse to show a wave.
    pub wavelength: f64,
    /// Where most of the sound comes from. Its phase e^(−jk·distance) is taken out before
    /// interpolation and put back in the picture: far fewer points if the waves do spread from there.
    pub about: Option<[f64; 3]>,
    /// Threads that call `eval` at the same time.
    pub threads: usize,
    /// Points per call; within it, a call is kept near 20 ms.
    pub batch: RangeInclusive<usize>,
}

impl Field {
    /// Computed on the processor, by up to eight threads.
    pub fn new(eval: impl Fn(&[[f64; 3]]) -> Vec<C64> + Send + Sync + 'static) -> Self {
        let cores = std::thread::available_parallelism().map_or(2, |n| n.get());
        Self {
            eval: Arc::new(eval),
            inside: None,
            wavelength: 0.0,
            about: None,
            threads: (cores / 2).clamp(1, 8),
            batch: 16..=4096,
        }
    }

    /// Computed on the graphics card: one thread, large calls.
    pub fn card(eval: impl Fn(&[[f64; 3]]) -> Vec<C64> + Send + Sync + 'static) -> Self {
        Self {
            threads: 1,
            batch: 4096..=65_536,
            ..Self::new(eval)
        }
    }

    pub fn inside(mut self, f: impl Fn([f64; 3]) -> bool + Send + Sync + 'static) -> Self {
        self.inside = Some(Arc::new(f));
        self
    }

    pub fn wavelength(mut self, metres: f64) -> Self {
        self.wavelength = metres;
        self
    }

    /// Waves spread from `centre`; needs the wavelength.
    pub fn about(mut self, centre: [f64; 3]) -> Self {
        self.about = Some(centre);
        self
    }

    pub(super) fn carrier(&self) -> Option<Carrier> {
        let turns = 1.0 / self.wavelength;
        let centre = self.about.filter(|_| turns.is_finite())?;
        Some(Carrier { centre, turns })
    }
}

/// The phase of a wave from one point.
#[derive(Clone, Copy, Debug)]
pub struct Carrier {
    pub centre: [f64; 3],
    /// Turns per metre.
    pub turns: f64,
}

impl Carrier {
    /// e^(−jkr) at `p`.
    pub fn at(&self, p: [f64; 3]) -> C64 {
        let r = (0..3).map(|k| (p[k] - self.centre[k]).powi(2)).sum::<f64>();
        C64::from_polar(
            1.0,
            -std::f64::consts::TAU * (r.sqrt() * self.turns).fract(),
        )
    }
}

/// The colour scale: says which errors can be seen.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Scale {
    /// Full colour at |p| = `top`.
    Linear { top: f64 },
    /// `range` decibels below `top`.
    Decibel { top: f64, range: f64 },
}

impl Scale {
    /// One of 256 colour steps, as a change of p where |p| = `size`.
    pub fn step(&self, size: f64) -> f64 {
        match *self {
            // −top…top; what is beyond is cut off
            Scale::Linear { top } => top.max(size) / 128.0,
            Scale::Decibel { top, range } => {
                let floor = top * 10f64.powf(-range / 20.0);
                size.max(floor) * (range / 256.0) * std::f64::consts::LN_10 / 20.0
            }
        }
    }
}

/// How the rectangle lies on the screen.
///
/// `dense`: picture elements per point.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum View {
    /// u to the right, v up or down: screen points of u = v = 0 and u = v = 1.
    Flat {
        zero: Pos2,
        one: Pos2,
        clip: Rect,
        dense: f32,
    },
    Space {
        lens: Lens,
        clip: Rect,
        dense: f32,
    },
}

impl View {
    pub fn dense(&self) -> f32 {
        match self {
            View::Flat { dense, .. } | View::Space { dense, .. } => *dense,
        }
    }

    /// Screen place; none behind the eye.
    pub fn place(&self, patch: &Patch, u: f64, v: f64) -> Option<Pos2> {
        match self {
            View::Flat { zero, one, .. } => {
                let d = *one - *zero;
                Some(*zero + egui::vec2(u as f32 * d.x, v as f32 * d.y))
            }
            View::Space { lens, .. } => {
                let q = lens.view(V3::from_f64(patch.at(u, v)));
                (q.z >= lens.near).then(|| lens.screen(q))
            }
        }
    }

    fn clip(&self) -> Rect {
        match self {
            View::Flat { clip, .. } | View::Space { clip, .. } => *clip,
        }
    }

    /// Longest width and height in picture elements; none if out of sight.
    pub fn size(&self, patch: &Patch, [u0, v0, u1, v1]: [f64; 4]) -> Option<[f32; 2]> {
        let at = [(u0, v0), (u1, v0), (u1, v1), (u0, v1)].map(|(u, v)| self.place(patch, u, v));
        let clip = self.clip();
        let d = self.dense();
        let seen = at.iter().flatten().count();
        if seen == 0 {
            return None;
        }
        let [Some(a), Some(b), Some(c), Some(e)] = at else {
            // partly behind the eye: as large as can be
            return Some([d * clip.width(), d * clip.height()]);
        };
        let r = Rect::from_points(&[a, b, c, e]);
        clip.intersects(r).then(|| {
            [
                d * a.distance(b).max(e.distance(c)),
                d * a.distance(e).max(b.distance(c)),
            ]
        })
    }
}

/// Place of a tile: level, column, row.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Key {
    pub level: u8,
    pub i: u32,
    pub j: u32,
}

impl Key {
    pub fn children(self) -> [Key; 4] {
        [0, 1, 2, 3].map(|n| Key {
            level: self.level + 1,
            i: 2 * self.i + n % 2,
            j: 2 * self.j + n / 2,
        })
    }

    pub fn up(self, levels: u8) -> Key {
        Key {
            level: self.level - levels,
            i: self.i >> levels,
            j: self.j >> levels,
        }
    }

    /// u0, v0, u1, v1.
    pub fn span(self, first: [u32; 2]) -> [f64; 4] {
        let k = (1u64 << self.level) as f64;
        let [w, h] = first.map(|n| n as f64 * k);
        let (i, j) = (self.i as f64, self.j as f64);
        [i / w, j / h, (i + 1.0) / w, (j + 1.0) / h]
    }
}

/// How bodies lie in a tile.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Cover {
    Free,
    Cut,
    Hidden,
}

/// Which side of the bodies each place of a tile lies on.
///
/// A thin plate parts the air: above and below get a polynomial each, and the tile need not
/// shrink to the plate's thickness.
pub struct Sides {
    /// 0, 1, …; inside a body that of the nearest air.
    map: Box<[u8; LOOK * LOOK]>,
}

impl Sides {
    /// `air`: cells outside bodies. None if they are all connected.
    fn new(air: &[bool; LOOK * LOOK]) -> Option<(Self, usize)> {
        const NONE: u8 = u8::MAX;
        let mut map = Box::new([NONE; LOOK * LOOK]);
        let beside = |k: usize| {
            let (x, y) = (k % LOOK, k / LOOK);
            [
                (x > 0).then(|| k - 1),
                (x + 1 < LOOK).then_some(k + 1),
                (y > 0).then(|| k - LOOK),
                (y + 1 < LOOK).then_some(k + LOOK),
            ]
        };
        let mut n = 0u8;
        for start in 0..map.len() {
            if !air[start] || map[start] != NONE {
                continue;
            }
            if n >= 6 {
                return None;
            }
            map[start] = n;
            let mut stack = vec![start];
            while let Some(k) = stack.pop() {
                for b in beside(k).into_iter().flatten() {
                    if air[b] && map[b] == NONE {
                        map[b] = n;
                        stack.push(b);
                    }
                }
            }
            n += 1;
        }
        if n < 2 {
            return None;
        }
        // grow into the bodies, one cell a round
        let mut front: Vec<usize> = (0..map.len()).filter(|k| map[*k] != NONE).collect();
        while !front.is_empty() {
            let mut next = Vec::new();
            for k in front {
                for b in beside(k).into_iter().flatten() {
                    if map[b] == NONE {
                        map[b] = map[k];
                        next.push(b);
                    }
                }
            }
            front = next;
        }
        Some((Self { map }, n as usize))
    }

    /// `u`, `v` in 0…1 of the tile.
    pub fn at(&self, u: f64, v: f64) -> usize {
        let cell = |x: f64| ((x * LOOK as f64) as usize).min(LOOK - 1);
        self.map[cell(v) * LOOK + cell(u)] as usize
    }
}

/// Values at a tile's points for one polynomial.
#[derive(Clone, PartialEq)]
pub struct Sheet {
    /// Smooth guesses where the field has no value or the point lies on another side.
    pub v: [C64; PP],
    /// Bit i: a true value at point i.
    pub known: u128,
}

impl Sheet {
    /// The polynomial at `t` on the side that faces a neighbour's `side`.
    pub fn on_edge(&self, side: usize, t: f64) -> C64 {
        let far = side % 2 == 1;
        let w = basis(t);
        (0..P)
            .map(|m| self.v[slot(side, m, !far)] * w[m] as f64)
            .sum()
    }
}

/// An evaluated tile.
pub struct Tile {
    /// One, or one for each side.
    pub sheets: Vec<Sheet>,
    pub sides: Option<Sides>,
    pub cover: Cover,
    /// Error and size of the field at the test points.
    tests: [[f32; 2]; TESTS],
    /// Error by the coefficients, and root mean square, of each sheet.
    tails: Vec<[f32; 2]>,
}

impl Tile {
    fn new(key: Key, draft: &Draft, first: [u32; 2], patch: &Patch, f: &Field) -> Self {
        let all = &draft.v;
        let mut known = 0u128;
        for (i, c) in all[..PP].iter().enumerate() {
            known |= u128::from(c.re.is_finite() && c.im.is_finite()) << i;
        }
        let whole = (1u128 << PP) - 1;
        let mut cover = match known {
            0 => Cover::Hidden,
            k if k == whole => Cover::Free,
            _ => Cover::Cut,
        };
        let mut parted = None;
        if let Some(inside) = &f.inside {
            let [u0, v0, u1, v1] = key.span(first);
            let n = LOOK as f64;
            let air: [bool; LOOK * LOOK] = std::array::from_fn(|k| {
                let (a, b) = ((k % LOOK) as f64 + 0.5, (k / LOOK) as f64 + 0.5);
                !inside(patch.at(u0 + (u1 - u0) * a / n, v0 + (v1 - v0) * b / n))
            });
            cover = if air.iter().all(|a| *a) {
                cover
            } else if known == 0 && !air.contains(&true) {
                Cover::Hidden
            } else {
                Cover::Cut
            };
            if cover == Cover::Cut {
                parted = Sides::new(&air);
                // a border on a body's face: its points show the air of the tile beyond
                let t = &cheb().t;
                for i in 0..PP {
                    let [a, b] = [t[i % P], t[i / P]].map(|x| x + 1e-6 * (0.5 - x));
                    if inside(patch.at(u0 + (u1 - u0) * a, v0 + (v1 - v0) * b)) {
                        known &= !(1 << i);
                    }
                }
            }
        }
        let mut tile = Self {
            sheets: Vec::new(),
            sides: None,
            cover,
            tests: [[f32::NAN; 2]; TESTS],
            tails: Vec::new(),
        };
        if known == 0 {
            return tile;
        }
        let c = cheb();
        let count = parted.as_ref().map_or(1, |p| p.1);
        let side = |u: f64, v: f64| parted.as_ref().map_or(0, |(s, _)| s.at(u, v));
        for n in 0..count {
            let mut sheet = Sheet {
                v: std::array::from_fn(|i| all[i]),
                known: 0,
            };
            let more: Vec<_> = (TESTS..TESTS + MORE)
                .map(|k| (draft.spots[k], all[PP + k]))
                .filter(|([u, v], c)| c.re.is_finite() && c.im.is_finite() && side(*u, *v) == n)
                .collect();
            for i in 0..PP {
                let mine = side(c.t[i % P], c.t[i / P]) == n;
                sheet.known |= known & u128::from(mine) << i;
            }
            let on = |i: usize| sheet.known >> i & 1 == 1;
            let held: Vec<f64> = (0..PP)
                .filter(|i| on(*i))
                .map(|i| all[i].norm_sqr())
                .collect();
            if held.is_empty() {
                // too thin a strip to hold a point
                sheet.v = [C64::new(0.0, 0.0); PP];
            } else {
                fill(&mut sheet.v, on, &more);
            }
            let size = (held.iter().sum::<f64>() / held.len().max(1) as f64).sqrt();
            tile.tails.push([tail(&sheet.v) as f32, size as f32]);
            for (k, [u, v]) in draft.spots[..TESTS].iter().enumerate() {
                if side(*u, *v) == n {
                    let c = all[PP + k];
                    let miss = (c - value(&sheet.v, *u, *v)).norm();
                    tile.tests[k] = [miss as f32, c.norm() as f32];
                }
            }
            tile.sheets.push(sheet);
        }
        tile.sides = parted.map(|p| p.0);
        tile
    }

    /// The sheet at a place of the tile.
    pub fn side(&self, u: f64, v: f64) -> usize {
        self.sides.as_ref().map_or(0, |s| s.at(u, v))
    }

    /// Error in steps of the colour scale.
    pub fn error(&self, scale: &Scale, sharp: bool) -> f64 {
        const UNKNOWN: f64 = 64.0;
        if self.cover == Cover::Hidden {
            return 0.0;
        }
        if self.cover == Cover::Cut && !sharp || self.sheets.iter().any(|s| s.known == 0) {
            return UNKNOWN;
        }
        let seen = self.tests.iter().filter(|t| t[1].is_finite());
        let mut n = 0;
        let worst = seen
            .map(|[d, size]| {
                n += 1;
                *d as f64 / scale.step(*size as f64)
            })
            .fold(0.0, f64::max);
        if n < 3 {
            return UNKNOWN;
        }
        // the tests may miss what the coefficients show
        let hint = |[tail, size]: &[f32; 2]| 0.35 * *tail as f64 / scale.step(*size as f64);
        self.tails.iter().map(hint).fold(worst, f64::max)
    }
}

/// All tiles, the split ones too.
#[derive(Clone, Default)]
pub struct Tree {
    /// Columns and rows of the coarsest tiles.
    pub first: [u32; 2],
    pub tiles: HashMap<Key, Arc<Tile>>,
    pub split: HashSet<Key>,
}

impl Tree {
    pub fn leaf(&self, k: Key) -> bool {
        self.tiles.contains_key(&k) && !self.split.contains(&k)
    }

    pub fn leaves(&self) -> impl Iterator<Item = Key> + '_ {
        let up = |k: &Key| k.level == 0 || self.split.contains(&k.up(1));
        let mine = move |k: &&Key| !self.split.contains(k) && up(k);
        self.tiles.keys().filter(mine).copied()
    }

    /// Same-size neighbour on side 0…3: left, right, low v, high v.
    pub fn beside(&self, k: Key, side: usize) -> Option<Key> {
        let most = self.first.map(|n| (n as u64) << k.level);
        let (mut i, mut j) = (k.i as i64, k.j as i64);
        match side {
            0 => i -= 1,
            1 => i += 1,
            2 => j -= 1,
            _ => j += 1,
        }
        let ok = i >= 0 && j >= 0 && (i as u64) < most[0] && (j as u64) < most[1];
        ok.then_some(Key {
            level: k.level,
            i: i as u32,
            j: j as u32,
        })
    }

    /// Smaller tiles that touch the sides of `k`.
    pub fn finer_around(&self, k: Key, out: &mut Vec<Key>) {
        (0..4).for_each(|side| self.finer_beside(k, side, out));
    }

    fn finer_beside(&self, k: Key, side: usize, out: &mut Vec<Key>) {
        let mut stack: Vec<Key> = self.beside(k, side).into_iter().collect();
        while let Some(b) = stack.pop() {
            if self.split.contains(&b) {
                // children on the side toward k
                let c = b.children();
                let pick = [[1, 3], [0, 2], [2, 3], [0, 1]][side];
                stack.extend(pick.map(|n| c[n]));
            } else if b.level > k.level {
                out.push(b);
            }
        }
    }

    /// Larger tile on that side.
    pub fn coarser(&self, k: Key, side: usize) -> Option<Key> {
        let b = self.beside(k, side)?;
        if self.tiles.contains_key(&b) && (b.level == 0 || self.split.contains(&b.up(1))) {
            return None;
        }
        (1..=k.level).map(|n| b.up(n)).find(|b| self.leaf(*b))
    }
}

/// Point `n` of a tile's side: across for sides 0 and 1; `far` is the high end.
pub fn slot(side: usize, n: usize, far: bool) -> usize {
    match (side < 2, far) {
        (true, true) => n * P + N,
        (true, false) => n * P,
        (false, true) => N * P + n,
        (false, false) => n,
    }
}

/// Where the points of `small`'s side lie along the larger tile `big` beyond it, 0…1.
pub fn along(small: Key, big: Key, side: usize) -> [f64; P] {
    let steps = (1u64 << (small.level - big.level)) as f64;
    let (mine, its) = if side < 2 {
        (small.j, big.j)
    } else {
        (small.i, big.i)
    };
    let from = mine as f64 - its as f64 * steps;
    cheb().t.map(|t| (from + t) / steps)
}

/// Place `t` on the side of a tile that faces a neighbour's `side`.
pub fn facing(side: usize, t: f64) -> [f64; 2] {
    let edge = if side % 2 == 1 { 0.0 } else { 1.0 };
    if side < 2 {
        [edge, t]
    } else {
        [t, edge]
    }
}

/// Points of a tile still on their way.
struct Draft {
    v: [C64; SLOTS],
    /// Where the tests and the others are, 0…1.
    spots: [[f64; 2]; TESTS + MORE],
    missing: usize,
}

/// Numbers for the person and for tests.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Counts {
    /// Points the field was computed at, for the slice on show or on its way.
    pub points: usize,
    pub calls: usize,
    /// Tiles on show and their finest level.
    pub tiles: usize,
    pub finest: usize,
    /// Still being computed.
    pub busy: bool,
    /// The picture belongs to an earlier field or slice.
    pub old: bool,
}

#[derive(Default)]
pub(super) struct Work {
    pub epoch: u64,
    job: Option<(Field, Patch)>,
    pub tree: Tree,
    /// Tiles whose children are asked for or there.
    opened: HashSet<Key>,
    /// Error and size where smaller neighbours have samples on a tile's side.
    borders: HashMap<Key, Vec<[f32; 2]>>,
    drafts: HashMap<Key, Draft>,
    /// First tiles not there yet.
    pub waiting: usize,
    /// Points by number: value, and who wants it.
    got: Vec<Option<C64>>,
    wants: Vec<Vec<(Key, u8)>>,
    /// Points on tile edges, shared by neighbours.
    edges: HashMap<(u8, u32, u32), u32>,
    queue: VecDeque<(u32, [f64; 3])>,
    /// Tiles to split, most important last.
    todo: Vec<(f32, Key)>,
    view: Option<(View, Scale, f32)>,
    /// Tiles split since the last look.
    pub news: Vec<Key>,
    /// Calls under way.
    flying: usize,
    per_point: Option<f64>,
    pub points: usize,
    pub calls: usize,
    /// A call of the field failed.
    pub failed: bool,
    ctx: Option<egui::Context>,
    stop: bool,
}

#[derive(Default)]
pub(super) struct Shared {
    work: Mutex<Work>,
    wake: Condvar,
}

impl Shared {
    pub fn lock(&self) -> MutexGuard<'_, Work> {
        self.work.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub fn wake(&self) {
        self.wake.notify_all();
    }

    pub fn stop(&self) {
        let mut w = self.lock();
        w.stop = true;
        w.forget();
        drop(w);
        self.wake();
    }

    /// Wait for a change, at most `limit`.
    pub fn wait(&self, limit: Duration) {
        let w = self.lock();
        if w.busy() {
            drop(self.wake.wait_timeout(w, limit));
        }
    }

    /// A thread's life. `me`: threads beyond the field's number sleep.
    pub fn run(&self, me: usize) {
        let mut w = self.lock();
        loop {
            if w.stop {
                return;
            }
            let Some((field, epoch, ids, at)) = w.take(me) else {
                w = self.wake.wait(w).unwrap_or_else(PoisonError::into_inner);
                continue;
            };
            drop(w);
            let t = Instant::now();
            let mut out = catch_unwind(AssertUnwindSafe(|| (field.eval)(&at))).ok();
            let took = t.elapsed().as_secs_f64();
            if let (Some(c), Some(out)) = (field.carrier(), &mut out) {
                for (v, p) in out.iter_mut().zip(&at) {
                    *v *= c.at(*p).conj();
                }
            }
            w = self.lock();
            w.store(epoch, &ids, out, took);
            if let Some(ctx) = &w.ctx {
                ctx.request_repaint();
            }
            self.wake();
        }
    }
}

impl Work {
    pub fn busy(&self) -> bool {
        self.flying > 0 || !self.queue.is_empty() || !self.todo.is_empty()
    }

    /// The first tiles are all there.
    pub fn ready(&self) -> bool {
        self.job.is_some() && self.waiting == 0
    }

    pub fn patch(&self) -> Option<&Patch> {
        self.job.as_ref().map(|(_, p)| p)
    }

    pub fn field(&self) -> Option<&Field> {
        self.job.as_ref().map(|(f, _)| f)
    }

    /// Drop everything; answers under way count no more.
    pub fn forget(&mut self) {
        let old = std::mem::take(self);
        *self = Self {
            epoch: old.epoch + 1,
            view: old.view,
            ctx: old.ctx,
            stop: old.stop,
            ..Self::default()
        };
    }

    pub fn start(&mut self, ctx: Option<&egui::Context>, patch: Patch, field: Field) {
        self.forget();
        self.ctx = ctx.cloned();
        let sides = patch.sides().map(|s| s.max(1e-30));
        let short = sides[0].min(sides[1]);
        let mut n = sides.map(|s| (s / short).round().clamp(1.0, MOST_FIRST));
        // what is left without the carrier has no known length
        if field.wavelength > 0.0 && field.carrier().is_none() {
            let most = FIRST * field.wavelength;
            n = std::array::from_fn(|k| n[k].max((sides[k] / most).ceil()).min(MOST_FIRST));
        }
        // a card wants many points at once
        let least = 0.5 * *field.batch.start() as f64;
        let now = n[0] * n[1] * PP as f64;
        if now < least {
            let k = (least / now).sqrt();
            n = n.map(|n| (n * k).ceil().min(MOST_FIRST));
        }
        self.tree.first = n.map(|n| n as u32);
        self.job = Some((field, patch));
        let [w, h] = self.tree.first;
        self.waiting = (w * h) as usize;
        for j in 0..h {
            for i in 0..w {
                self.open(Key { level: 0, i, j });
            }
        }
    }

    /// Ask for the points of a tile.
    fn open(&mut self, key: Key) {
        let Some((field, patch)) = &self.job else {
            return;
        };
        let nothing = C64::new(f64::NAN, f64::NAN);
        let c = cheb();
        let mut draft = Draft {
            v: [nothing; SLOTS],
            spots: std::array::from_fn(|k| c.spots.get(k).copied().unwrap_or_default()),
            missing: 0,
        };
        // the same sum for both tiles of an edge
        let k = (1u64 << key.level) as f64;
        let [w, h] = self.tree.first.map(|n| n as f64 * k);
        let place = |[s, t]: [f64; 2]| patch.at((key.i as f64 + s) / w, (key.j as f64 + t) / h);
        let node = |i: usize| [c.t[i % P], c.t[i / P]];
        let hidden = |s: [f64; 2]| field.inside.as_ref().is_some_and(|f| f(place(s)));
        let mut slots = PP + TESTS;
        let gaps = (0..PP).filter(|i| hidden(node(*i))).count();
        if gaps > 0 && gaps < PP || c.spots.iter().any(|s| hidden(*s)) {
            // a body cuts the tile: as many points, all in the air
            let mut spare = (1..96).map(spread).filter(|s| !hidden(*s));
            for spot in &mut draft.spots[..TESTS] {
                if hidden(*spot) {
                    *spot = spare.next().unwrap_or(*spot);
                }
            }
            for (spot, s) in draft.spots[TESTS..].iter_mut().zip(spare.take(gaps)) {
                *spot = s;
                slots += 1;
            }
        }
        for slot in 0..slots {
            let (a, b) = (slot % P, slot / P);
            let edge = slot < PP && (a == 0 || a == N || b == 0 || b == N);
            let name = edge.then(|| {
                let n = N as u32;
                (key.level, key.i * n + a as u32, key.j * n + b as u32)
            });
            if let Some(id) = name.and_then(|n| self.edges.get(&n)) {
                match self.got[*id as usize] {
                    Some(v) => draft.v[slot] = v,
                    None => {
                        self.wants[*id as usize].push((key, slot as u8));
                        draft.missing += 1;
                    }
                }
                continue;
            }
            let spot = if slot < PP {
                node(slot)
            } else {
                draft.spots[slot - PP]
            };
            let at = place(spot);
            let id = self.got.len() as u32;
            if let Some(n) = name {
                self.edges.insert(n, id);
            }
            if hidden(spot) {
                self.got.push(Some(nothing));
                self.wants.push(Vec::new());
                continue;
            }
            self.got.push(None);
            self.wants.push(vec![(key, slot as u8)]);
            self.queue.push_back((id, at));
            draft.missing += 1;
        }
        let done = draft.missing == 0;
        self.drafts.insert(key, draft);
        if done {
            self.close(key);
        }
    }

    /// All points of a tile are there.
    fn close(&mut self, key: Key) {
        let (Some(d), Some((field, patch))) = (self.drafts.remove(&key), &self.job) else {
            return;
        };
        let tile = Tile::new(key, &d, self.tree.first, patch, field);
        self.tree.tiles.insert(key, Arc::new(tile));
        if key.level == 0 {
            self.waiting -= 1;
            self.rank(key);
            return;
        }
        // four at a time
        let parent = key.up(1);
        let four = parent.children();
        if four.iter().all(|k| self.tree.tiles.contains_key(k)) {
            self.tree.split.insert(parent);
            self.news.push(parent);
            self.borders.remove(&parent);
            for k in four {
                self.compare(k);
                self.rank(k);
            }
        }
    }

    /// Hold the samples on a new tile's sides against its larger neighbours, and those of its
    /// smaller neighbours against itself: tests that cost nothing.
    fn compare(&mut self, k: Key) {
        let mut pairs: Vec<(Key, Key, usize)> = (0..4)
            .filter_map(|side| Some((k, self.tree.coarser(k, side)?, side)))
            .collect();
        for side in 0..4 {
            let mut small = Vec::new();
            self.tree.finer_beside(k, side, &mut small);
            // seen from there, this tile lies on the other side
            pairs.extend(small.into_iter().map(|s| (s, k, side ^ 1)));
        }
        for (small, big, side) in pairs {
            let (Some(s), Some(b)) = (self.tree.tiles.get(&small), self.tree.tiles.get(&big))
            else {
                continue;
            };
            let mut found = Vec::new();
            for (n, t) in along(small, big, side).into_iter().enumerate() {
                let [u, v] = facing(side, t);
                let at = slot(side, n, side % 2 == 1);
                let mine = s.sheets.iter().find(|s| s.known >> at & 1 == 1);
                if let (Some(mine), Some(his)) = (mine, b.sheets.get(b.side(u, v))) {
                    let miss = (his.on_edge(side, t) - mine.v[at]).norm();
                    found.push([miss as f32, mine.v[at].norm() as f32]);
                }
            }
            self.borders.entry(big).or_default().extend(found);
            if big != k {
                self.rank(big);
            }
        }
    }

    /// Put a tile on the list if splitting it can be seen.
    fn rank(&mut self, key: Key) {
        if self.opened.contains(&key) {
            return;
        }
        self.todo.retain(|(_, k)| *k != key);
        if let Some(p) = self.weight(key) {
            let at = self.todo.partition_point(|(q, _)| *q < p);
            self.todo.insert(at, (p, key));
        }
    }

    fn weight(&self, key: Key) -> Option<f32> {
        let (view, scale, fine) = self.view.as_ref()?;
        let (field, patch) = self.job.as_ref()?;
        if key.level >= DEEPEST || self.tree.tiles.len() >= MOST {
            return None;
        }
        let own = self
            .tree
            .tiles
            .get(&key)?
            .error(scale, field.inside.is_some());
        let border = self.borders.get(&key).into_iter().flatten();
        let error = border
            .map(|[d, size]| *d as f64 / scale.step(*size as f64))
            .fold(own, f64::max)
            * *fine as f64;
        if error <= 1.0 {
            return None;
        }
        let [w, h] = view.size(patch, key.span(self.tree.first))?;
        // one point per picture element: no finer
        if w.max(h) <= N as f32 {
            return None;
        }
        Some(error.min(64.0) as f32 * w * h)
    }

    /// New view or colour scale: other tiles matter now.
    pub fn look(&mut self, view: View, scale: Scale, fine: f32) {
        let now = Some((view, scale, fine));
        if self.view == now {
            return;
        }
        self.view = now;
        let mut todo: Vec<(f32, Key)> = self
            .tree
            .tiles
            .keys()
            .filter(|k| !self.opened.contains(k))
            .filter(|k| k.level == 0 || self.tree.split.contains(&k.up(1)))
            .filter_map(|k| Some((self.weight(*k)?, *k)))
            .collect();
        todo.sort_unstable_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
        self.todo = todo;
    }

    /// Points for one call of the field.
    #[allow(clippy::type_complexity)]
    fn take(&mut self, me: usize) -> Option<(Field, u64, Vec<u32>, Vec<[f64; 3]>)> {
        let (field, _) = self.job.as_ref()?;
        if me >= field.threads.max(1) {
            return None;
        }
        let (least, most) = (*field.batch.start(), *field.batch.end());
        let field = field.clone();
        let fits = match self.per_point {
            Some(s) => (CALL / s.max(1e-9)) as usize,
            None => 64,
        };
        let n = fits.clamp(least.max(1), most.max(least).max(1));
        // the first picture comes first
        while self.queue.len() < n && self.waiting == 0 {
            let Some((_, key)) = self.todo.pop() else {
                break;
            };
            self.opened.insert(key);
            for k in key.children() {
                self.open(k);
            }
        }
        let n = n.min(self.queue.len());
        if n == 0 {
            return None;
        }
        self.flying += 1;
        let (ids, at) = self.queue.drain(..n).unzip();
        Some((field, self.epoch, ids, at))
    }

    fn store(&mut self, epoch: u64, ids: &[u32], out: Option<Vec<C64>>, took: f64) {
        if epoch != self.epoch {
            return;
        }
        self.flying -= 1;
        self.calls += 1;
        self.points += ids.len();
        let new = took / ids.len() as f64;
        self.per_point = Some(self.per_point.map_or(new, |old| 0.5 * (old + new)));
        self.failed |= out.as_ref().is_none_or(|o| o.len() != ids.len());
        let out = out.unwrap_or_default();
        for (n, id) in ids.iter().enumerate() {
            let v = out.get(n).copied();
            let v = v.unwrap_or(C64::new(f64::NAN, f64::NAN));
            self.got[*id as usize] = Some(v);
            for (key, slot) in std::mem::take(&mut self.wants[*id as usize]) {
                if let Some(d) = self.drafts.get_mut(&key) {
                    d.v[slot as usize] = v;
                    d.missing -= 1;
                    if d.missing == 0 {
                        self.close(key);
                    }
                }
            }
        }
    }
}
