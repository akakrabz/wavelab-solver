//! Triangles far from each other on the card, for the matrix and for given fluxes. Kernels in `far.cu`.
//!
//! The matrix is made in slices of columns. While the card works on one, the processor adds the one
//! before to the matrix in main memory, where the near pairs arrive at the same time. A slice belongs to
//! some blocks of triangles that send; nodes on their rim are in two slices, and the parts add up. So the
//! card needs little memory, whatever the size of the matrix.

use crate::card::{compile, Dev, Driver, Mark, Module, OnCard, Ptr, SIZE, SPARE};
use crate::matrix::{Shape, L};
use crate::system::Options;
use crate::{Stop, C64};
use num_complex::Complex32;
use std::ffi::{c_int, c_void, CStr};
use std::sync::{Mutex, MutexGuard, TryLockError};
use std::time::{Duration, Instant};

const SOURCE: &CStr =
    match CStr::from_bytes_with_nul(concat!(include_str!("far.cu"), "\0").as_bytes()) {
        Ok(text) => text,
        Err(_) => panic!("a zero in far.cu"),
    };

#[cfg(not(test))]
fn source() -> &'static CStr {
    SOURCE
}
/// Tests can try other kernels without a new build.
#[cfg(test)]
fn source() -> &'static CStr {
    static OTHER: std::sync::OnceLock<Option<std::ffi::CString>> = std::sync::OnceLock::new();
    let read = || {
        let text = std::fs::read(std::env::var_os("KERNELS")?).ok()?;
        std::ffi::CString::new(text).ok()
    };
    OTHER.get_or_init(read).as_deref().unwrap_or(SOURCE)
}

/// Sending triangles that the card takes together, and all other sizes as in `far.cu`.
const CLUSTER: usize = 2 * L;
const fn size(triangles: usize) -> usize {
    1 + 3 * triangles + (3 * triangles + 1) + 3 * triangles + 1
}
const SEND: usize = size(CLUSTER) + 2;
/// Fluxes at a time.
const SOURCES: usize = 16;

/// Longest single piece of work on the card, seconds, so that the desktop stays smooth.
const PIECE: f64 = 0.02;
/// Bytes of matrix in a slice.
const SLICE: usize = 128 << 20;

/// Tests can ask for small slices, and for the card where it is not worth it.
#[cfg(test)]
fn wish(name: &str) -> Option<usize> {
    std::env::var(name).ok()?.parse().ok()
}
#[cfg(not(test))]
fn wish(_: &str) -> Option<usize> {
    None
}

/// Whether the card is worth it: the processor would need `time` seconds; `senders` triangles send to
/// `all` triangles, and the matrix has `n` columns (0: no matrix).
pub(crate) fn worth(time: f64, senders: f64, all: f64, n: usize) -> bool {
    wish("FORCE").is_some() || time > OPENING + PAIR * senders * all + (n * n * SIZE) as f64 / BUS
}
/// Seconds to open the card and compile the kernels, with reserve (RTX 3060: 0.2 to 0.8).
const OPENING: f64 = 0.6;
/// Seconds for two triangles with six points each, and bytes per second into the matrix (RTX 3060).
/// Another card is timed at the start, see `Pace`.
const PAIR: f64 = 0.7e-9;
const BUS: f64 = 5e9;

/// The kernels take the phase relative to that between the centres, with a sine that is good up to 2
/// radians. Points of a triangle are at most 0.73 radii from its centre.
pub(crate) fn fine(shape: &Shape, k: f64) -> Result<(), String> {
    let largest = shape.blocks.iter().map(|b| b.largest).fold(0.0, f64::max);
    if 2.0 * 0.73 * k * largest < 2.0 {
        Ok(())
    } else {
        Err(
            "the triangles are too large for the card, fewer than about three per wavelength"
                .into(),
        )
    }
}

/// Room on the card, if other programs keep enough.
fn reserve(driver: &Driver, count: usize) -> Result<OnCard<'_>, String> {
    let free = driver.free()?;
    if free < count * SIZE + SPARE {
        return Err(format!(
            "the card has only {:.1} GB free",
            free as f64 / 1e9
        ));
    }
    driver.alloc(count)
}

/// One user of the card at a time; the others wait.
fn alone(stop: &Stop) -> Result<MutexGuard<'static, ()>, String> {
    static BUSY: Mutex<()> = Mutex::new(());
    loop {
        stop.check()?;
        match BUSY.try_lock() {
            Ok(one) => return Ok(one),
            Err(TryLockError::Poisoned(p)) => return Ok(p.into_inner()),
            Err(TryLockError::WouldBlock) => std::thread::sleep(Duration::from_millis(5)),
        }
    }
}

/// The triangles as the card wants them.
struct Tables {
    slots: usize,
    clusters: usize,
    triangles: Vec<[f32; 4]>,
    /// Of the block, for every slot.
    centres: Vec<[f64; 3]>,
    receive: Vec<u32>,
    send: Vec<u32>,
    /// 0 if all pairs of a cluster (rows) and a slot are far, else 1 + the number of its mask.
    index: Vec<u32>,
    masks: Vec<[u32; L]>,
    /// First cluster of every block, and the end.
    starts: Vec<usize>,
}

impl Tables {
    /// `near` has every near pair once or twice, in any direction.
    fn new(shape: &Shape, near: &[[u32; 2]]) -> Self {
        let mut t = Self {
            slots: 0,
            clusters: 0,
            triangles: Vec::new(),
            centres: Vec::new(),
            receive: Vec::new(),
            send: Vec::new(),
            index: Vec::new(),
            masks: Vec::new(),
            starts: Vec::new(),
        };
        // place of every triangle, counted with the gaps at the ends of slots
        let mut places = vec![0; shape.panels.len()];
        // for every slot, the cluster it is in and the first triangle of that
        let mut starts = Vec::new();
        for block in &shape.blocks {
            t.starts.push(t.clusters);
            let (first_slot, first_cluster) = (t.slots, t.clusters);
            let six = u32::from(block.points == 6);
            for (c, part) in block.triangles.chunks(CLUSTER).enumerate() {
                t.send.extend(gather::<CLUSTER>(shape, part, [9, 1]));
                let first = t.slots * L + c * CLUSTER;
                t.send.extend([six, first as u32, part.len() as u32]);
                t.clusters += 1;
            }
            for part in block.triangles.chunks(L) {
                t.receive.extend(gather::<L>(shape, part, [9 * CLUSTER, 3]));
                t.receive.push(six);
                t.centres.push(block.centre);
                t.slots += 1;
                let within = (t.slots - first_slot - 1) / 2;
                starts.push((first_cluster + within, (first_slot + 2 * within) * L));
                for m in 0..L {
                    let Some(&i) = part.get(m) else {
                        t.triangles.extend([[0.0; 4]; 4]);
                        continue;
                    };
                    places[i as usize] = t.triangles.len() / 4;
                    let p = &shape.panels[i as usize];
                    let c = p.corners.map(|x| parts::sub(x, block.centre));
                    let sum = parts::add(parts::add(c[0], c[1]), c[2]);
                    let four = |v: [f64; 3], w: f64| [v[0], v[1], v[2], w].map(|v| v as f32);
                    for a in 0..3 {
                        t.triangles.push(four(c[a], p.normal[a]));
                    }
                    t.triangles.push(four(sum, p.area));
                }
            }
        }
        t.starts.push(t.clusters);

        t.index = vec![0; t.clusters * t.slots];
        for &[a, b] in near {
            for (to, from) in [(a, b), (b, a)] {
                let (to, from) = (places[to as usize], places[from as usize]);
                let first = starts[from / L];
                let index = &mut t.index[first.0 * t.slots + to / L];
                if *index == 0 {
                    t.masks.push([!0; L]);
                    *index = t.masks.len() as u32;
                }
                t.masks[*index as usize - 1][to % L] &= !(1 << (from - first.1));
            }
        }
        t
    }
}

/// The nodes of some triangles: how many, which, where the corners of each start in the list, and that
/// list. A corner is its share in the place among the 9 numbers of every pair of triangles: `step` for
/// each triangle, and for each corner of it.
fn gather<const N: usize>(shape: &Shape, part: &[u32], step: [usize; 2]) -> Vec<u32> {
    let mut corners: Vec<(u32, u32)> = Vec::with_capacity(3 * N);
    for (m, &t) in part.iter().enumerate() {
        let nodes = shape.corners[t as usize];
        corners.extend((0..3).map(|i| (nodes[i], (step[0] * m + step[1] * i) as u32)));
    }
    corners.sort_unstable();
    let mut out = vec![0; size(N) - 1];
    let (starts, list) = (1 + 3 * N, 2 + 6 * N);
    let mut count = 0;
    for (at, &(node, corner)) in corners.iter().enumerate() {
        if at == 0 || corners[at - 1].0 != node {
            out[1 + count] = node;
            out[starts + count] = at as u32;
            count += 1;
        }
        out[list + at] = corner;
    }
    out[starts + count] = corners.len() as u32;
    out[0] = count as u32;
    out
}

/// Work in pieces that are short for the desktop, at most four of them ahead.
struct Pace<'a> {
    driver: &'a Driver,
    marks: Vec<Mark<'a>>,
    turn: usize,
    piece: f64,
    /// Pieces still to be timed one by one.
    tries: usize,
    /// Units in all, and the seconds that the processor would need for them.
    all: f64,
    limit: f64,
}

impl<'a> Pace<'a> {
    fn new(driver: &'a Driver, piece: usize, all: usize, limit: f64) -> Result<Self, String> {
        Ok(Self {
            driver,
            marks: (0..4).map(|_| driver.mark()).collect::<Result<_, _>>()?,
            turn: 0,
            piece: piece as f64,
            tries: 6,
            all: all as f64,
            // FORCE=2: even if it is slower
            limit: if wish("FORCE") == Some(2) {
                f64::INFINITY
            } else {
                limit
            },
        })
    }

    /// Queue `total` units; `launch` gets the first one and how many.
    fn run(
        &mut self,
        total: usize,
        stop: &Stop,
        launch: &dyn Fn(usize, usize) -> Result<(), String>,
    ) -> Result<(), String> {
        let mut first = 0;
        while first < total {
            stop.check()?;
            let count = (self.piece as usize).clamp(1, total - first);
            if self.tries == 0 {
                let mark = &self.marks[self.turn % self.marks.len()];
                self.turn += 1;
                mark.wait(stop)?;
                launch(first, count)?;
                mark.set()?;
            } else {
                self.driver.sync()?;
                let clock = Instant::now();
                launch(first, count)?;
                self.driver.sync()?;
                let time = clock.elapsed().as_secs_f64().max(1e-6);
                self.tries -= 1;
                if time > 0.5 * PIECE {
                    self.tries = 0;
                }
                self.piece = (count as f64 * (PIECE / time).min(4.0)).max(1.0);
                let whole = time / count as f64 * self.all;
                if self.tries == 0 && whole > self.limit {
                    return Err(format!(
                        "the card is slower here, {whole:.1} s instead of {:.1} s",
                        self.limit
                    ));
                }
            }
            first += count;
        }
        Ok(())
    }
}

/// Everything both kernels read.
struct Placed<'a> {
    triangles: OnCard<'a>,
    centres: OnCard<'a>,
    receive: OnCard<'a>,
    send: OnCard<'a>,
    index: OnCard<'a>,
    masks: OnCard<'a>,
}

impl<'a> Placed<'a> {
    fn new(driver: &'a Driver, t: &Tables) -> Result<Self, String> {
        Ok(Self {
            triangles: driver.place(&t.triangles)?,
            centres: driver.place(&t.centres)?,
            receive: driver.place(&t.receive)?,
            send: driver.place(&t.send)?,
            index: driver.place(&t.index)?,
            masks: driver.place(&t.masks)?,
        })
    }
    fn arguments(&self) -> [*const c_void; 6] {
        [
            &self.triangles,
            &self.centres,
            &self.receive,
            &self.send,
            &self.index,
            &self.masks,
        ]
        .map(|p| (&raw const p.at).cast())
    }
}

/// Blocks `from..to` and their nodes, in the order of the columns of the slice.
struct Slice {
    clusters: (usize, usize),
    /// Blocks up to here are done after this slice.
    blocks: usize,
    nodes: Vec<u32>,
}

/// Cut the matrix into slices of at most `most` columns, if the blocks are small enough. The nodes in
/// `send` become columns of the slice.
fn slices(tables: &mut Tables, n: usize, most: usize) -> Vec<Slice> {
    let mut all: Vec<Slice> = Vec::new();
    let mut seen = vec![(usize::MAX, 0u32); n]; // slice, column
    let mut now = Slice {
        clusters: (0, 0),
        blocks: 0,
        nodes: Vec::new(),
    };
    for block in 0..tables.starts.len() - 1 {
        let (first, end) = (tables.starts[block], tables.starts[block + 1]);
        let list = |c: usize| c * SEND + 1..c * SEND + 1 + tables.send[c * SEND] as usize;
        let ranges: Vec<_> = (first..end).map(list).collect();
        let corners = ranges.iter().map(|r| r.len()).sum::<usize>();
        if now.nodes.len() + corners > most && !now.nodes.is_empty() {
            let next = Slice {
                clusters: (first, first),
                blocks: block,
                nodes: Vec::new(),
            };
            all.push(std::mem::replace(&mut now, next));
        }
        for at in ranges.into_iter().flatten() {
            let node = tables.send[at];
            let entry = &mut seen[node as usize];
            if entry.0 != all.len() {
                *entry = (all.len(), now.nodes.len() as u32);
                now.nodes.push(node);
            }
            tables.send[at] = entry.1;
        }
        now.clusters.1 = end;
        now.blocks = block + 1;
    }
    all.push(now);
    all
}

/// Far pairs of the matrix. `done` hears how many blocks of senders are in `columns`, the first ones; after
/// an error the rest is untouched. A card that needs more than `limit` seconds gives up at once.
#[allow(clippy::too_many_arguments)]
pub(crate) fn matrix(
    shape: &Shape,
    k: f64,
    near: &[[u32; 2]],
    limit: f64,
    options: &Options,
    columns: &[Mutex<&mut [Complex32]>],
    stop: &Stop,
    done: &mut dyn FnMut(usize),
) -> Result<(), String> {
    fine(shape, k)?;
    let n = shape.nodes;
    let mut tables = Tables::new(shape, near);
    let slices = slices(&mut tables, n, wish("SLICE").unwrap_or(SLICE) / (n * SIZE));
    let _one = alone(stop)?;
    let code = compile(options, source())?;
    stop.check()?;
    let driver = Driver::open()?;
    let module = Module::load(&driver, code)?;
    let kernel = module.kernel(c"matrix")?;
    let most = slices.iter().map(|s| s.nodes.len()).max().unwrap_or(0);
    let room = reserve(&driver, n * most)?;
    let placed = Placed::new(&driver, &tables)?;
    let mut buffers = [driver.pinned(n * most)?, driver.pinned(n * most)?];
    let mut pace = Pace::new(&driver, 2, tables.clusters, limit)?;
    let launch = launch_matrix(&driver, kernel, &placed, &tables, k, n, &room);
    let mut run = || {
        for (turn, slice) in slices.iter().enumerate() {
            let buffer = &mut buffers[turn % 2];
            if turn >= 2 {
                buffer.wait(stop)?;
                let before = &slices[turn - 2];
                add(buffer.numbers(), &before.nodes, n, columns);
                done(before.blocks);
            }
            room.clear(n * slice.nodes.len())?;
            let (first, end) = slice.clusters;
            pace.run(end - first, stop, &|from, count| {
                launch(first + from, count)
            })?;
            buffers[turn % 2].read(room.at, n * slice.nodes.len())?;
        }
        for turn in slices.len().saturating_sub(2)..slices.len() {
            let buffer = &mut buffers[turn % 2];
            buffer.wait(stop)?;
            add(buffer.numbers(), &slices[turn].nodes, n, columns);
            done(slices[turn].blocks);
        }
        Ok(())
    };
    let result = run();
    // the memory must not go before the card is done with it
    let end = driver.sync();
    result.and(end)
}

/// Queues the matrix kernel for some clusters: the first one and how many. `room` has a column of `n`
/// numbers for every node that they send from. The caller syncs before any of the memory goes.
fn launch_matrix<'a>(
    driver: &'a Driver,
    kernel: Ptr,
    placed: &'a Placed,
    tables: &'a Tables,
    k: f64,
    n: usize,
    room: &'a OnCard,
) -> impl Fn(usize, usize) -> Result<(), String> + 'a {
    let (slots, k, rows) = (tables.slots as c_int, k as f32, n as c_int);
    move |from, count| {
        let from = from as c_int;
        let [a, b, c, d, e, f] = placed.arguments();
        let mut arguments = [
            a,
            b,
            c,
            d,
            e,
            f,
            (&raw const slots).cast(),
            (&raw const from).cast(),
            (&raw const k).cast(),
            (&raw const rows).cast(),
            (&raw const room.at).cast(),
        ];
        // SAFETY: the parameters of `matrix` in far.cu, in their order.
        unsafe { driver.launch(kernel, [tables.slots, count], L * CLUSTER, &mut arguments) }
    }
}

/// Queues the flux kernel for a part of `list`: where it starts and how many clusters. The caller syncs
/// before any of the memory goes.
#[allow(clippy::too_many_arguments)]
fn launch_flux<'a>(
    driver: &'a Driver,
    kernel: Ptr,
    placed: &'a Placed,
    tables: &'a Tables,
    k: f64,
    list: &'a OnCard,
    given: &'a OnCard,
    sums: &'a OnCard,
) -> impl Fn(usize, usize) -> Result<(), String> + 'a {
    let (slots, k) = (tables.slots as c_int, k as f32);
    move |from, count| {
        let (from, count) = (from as c_int, count as c_int);
        let [a, b, c, d, e, f] = placed.arguments();
        let mut arguments = [
            a,
            b,
            c,
            d,
            e,
            f,
            (&raw const slots).cast(),
            (&raw const list.at).cast(),
            (&raw const from).cast(),
            (&raw const count).cast(),
            (&raw const k).cast(),
            (&raw const given.at).cast(),
            (&raw const sums.at).cast(),
        ];
        // SAFETY: the parameters of `flux` in far.cu, in their order.
        unsafe { driver.launch(kernel, [tables.slots, 1], L * CLUSTER, &mut arguments) }
    }
}

/// Add columns of a slice to those of the matrix. Threads of its own, because those of the pool are busy
/// with near pairs.
fn add(from: &[Complex32], nodes: &[u32], n: usize, columns: &[Mutex<&mut [Complex32]>]) {
    let threads = std::thread::available_parallelism().map_or(1, |t| t.get().min(4));
    let step = nodes.len().div_ceil(threads).max(1);
    std::thread::scope(|s| {
        for (part, nodes) in from.chunks(step * n).zip(nodes.chunks(step)) {
            s.spawn(move || {
                for (from, &node) in part.chunks(n).zip(nodes) {
                    let mut to = columns[node as usize]
                        .lock()
                        .unwrap_or_else(|e| e.into_inner());
                    to.iter_mut().zip(from).for_each(|(a, b)| *a += b);
                }
            });
        }
    });
}

/// Far pairs for given fluxes, added to `out`, one column per source. Only triangles in `live` send.
#[allow(clippy::too_many_arguments)]
pub(crate) fn flux(
    shape: &Shape,
    k: f64,
    near: &[[u32; 2]],
    limit: f64,
    options: &Options,
    flux: &[Vec<[C64; 3]>],
    live: &[bool],
    out: &mut [C64],
    stop: &Stop,
) -> Result<(), String> {
    fine(shape, k)?;
    let n = shape.nodes;
    let tables = Tables::new(shape, near);
    let triangles = tables.slots * L;
    // clusters with something to send
    let mut list: Vec<c_int> = Vec::new();
    let mut at = 0;
    for block in &shape.blocks {
        for part in block.triangles.chunks(CLUSTER) {
            if part.iter().any(|&t| live[t as usize]) {
                list.push(at);
            }
            at += 1;
        }
    }
    let _one = alone(stop)?;
    let code = compile(options, source())?;
    stop.check()?;
    let driver = Driver::open()?;
    let module = Module::load(&driver, code)?;
    let kernel = module.kernel(c"flux")?;
    let placed = Placed::new(&driver, &tables)?;
    let order = driver.place(&list)?;
    let count = 3 * triangles * SOURCES;
    // a double-precision complex number is as long as two single ones
    let sums = reserve(&driver, 2 * count)?;
    for (flux, out) in flux.chunks(SOURCES).zip(out.chunks_mut(SOURCES * n)) {
        // about 1, since single precision has little room at the ends
        let sizes: Vec<f64> = flux
            .iter()
            .map(|g| {
                let top = g.iter().flatten().map(|v| v.norm()).fold(0.0, f64::max);
                if top > 0.0 {
                    top
                } else {
                    1.0
                }
            })
            .collect();
        let mut given = vec![Complex32::new(0.0, 0.0); count];
        let mut slot = 0;
        for block in &shape.blocks {
            for (m, &t) in block.triangles.iter().enumerate() {
                for i in 0..3 {
                    let at = (3 * (slot * L + m) + i) * SOURCES;
                    for (c, (g, size)) in flux.iter().zip(&sizes).enumerate() {
                        let v = g[t as usize][i] / size;
                        given[at + c] = Complex32::new(v.re as f32, v.im as f32);
                    }
                }
            }
            slot += block.lanes.len();
        }
        let given = driver.place(&given)?;
        sums.clear(2 * count)?;
        let mut pace = Pace::new(&driver, 4, list.len(), limit)?;
        let launch = launch_flux(&driver, kernel, &placed, &tables, k, &order, &given, &sums);
        let result = pace.run(list.len(), stop, &launch);
        let end = driver.sync();
        result.and(end)?;
        let mut found = vec![[0.0f64; 2]; count];
        sums.read(&mut found)?;
        let mut slot = 0;
        for block in &shape.blocks {
            for (m, &t) in block.triangles.iter().enumerate() {
                for i in 0..3 {
                    let at = (3 * (slot * L + m) + i) * SOURCES;
                    for (c, size) in sizes.iter().enumerate() {
                        let [re, im] = found[at + c];
                        out[c * n + shape.row(t, i)] += C64::new(re, im) * size;
                    }
                }
            }
            slot += block.lanes.len();
        }
    }
    Ok(())
}

const _: () = assert!(size_of::<Dev>() == 8);

#[cfg(test)]
mod tests {
    use super::*;
    use crate::matrix;
    use crate::near::Near;
    use crate::system::Method;
    use parts::{Detail, Scene};

    fn options(method: Method) -> Options {
        Options {
            method,
            ..Options::default()
        }
    }

    /// Fluxes that vary over the surface, half of the triangles silent.
    fn fluxes(shape: &Shape, many: usize) -> Vec<Vec<[C64; 3]>> {
        let one = |c: usize| {
            let turn = |p: &crate::panel::Panel, i: usize| {
                let x = p.corners[i];
                let phase = (300.0 + 40.0 * c as f64) * x[0] - 500.0 * x[1];
                C64::from_polar(1e5 * (1.0 + c as f64), phase)
            };
            let zero = [C64::new(0.0, 0.0); 3];
            let each = shape.panels.iter();
            each.map(|p| {
                if p.normal[2] > 0.9 {
                    zero
                } else {
                    [0, 1, 2].map(|i| turn(p, i))
                }
            })
            .collect()
        };
        (0..many).map(one).collect()
    }

    /// The matrix and the fluxes both ways: worst difference of an entry over the largest entry; of a row
    /// sum over the largest row sum, where a lot cancels; and of the fluxes over their largest value.
    fn compare(scene: &Scene, detail: &Detail, many: usize) -> Option<[f64; 3]> {
        let mesh = parts::mesh(scene, detail).unwrap();
        let k = 732.0;
        let shape = Shape::new(&mesh, k);
        let (n, stop) = (shape.nodes, Stop::default());
        let points: Vec<_> = shape.blocks.iter().map(|b| b.points).collect();
        let clock = Instant::now();
        let card = matrix::assemble(&shape, k, &options(Method::Card), &|_| {}, &stop);
        let card = match card {
            Ok(card) => card,
            Err(why) => {
                assert!(why.len() > 20 && !why.contains('\n'), "{why}");
                println!("no card: {why}");
                return None;
            }
        };
        println!(
            "{n} points, blocks with 3 / 6 points: {} / {}, card {:.2?} {:.2?}",
            points.iter().filter(|&&p| p == 3).count(),
            points.iter().filter(|&&p| p == 6).count(),
            clock.elapsed(),
            card.times,
        );
        let clock = Instant::now();
        let own = matrix::assemble(&shape, k, &options(Method::Processor), &|_| {}, &stop).unwrap();
        println!("processor {:.2?} {:.2?}", clock.elapsed(), own.times);
        let wide = |z: Complex32| C64::new(z.re.into(), z.im.into());
        let largest = own.a.iter().map(|z| wide(*z).norm()).fold(0.0, f64::max);
        let pairs = own.a.iter().zip(&card.a);
        let entry = pairs.map(|(a, b)| wide(a - b).norm()).fold(0.0, f64::max);
        let rows = |a: &[Complex32]| {
            let mut sums = vec![C64::new(0.0, 0.0); n];
            for column in a.chunks(n) {
                sums.iter_mut()
                    .zip(column)
                    .for_each(|(s, &z)| *s += wide(z));
            }
            sums
        };
        let off = |a: &[C64], b: &[C64]| {
            let top = a.iter().map(|z| z.norm()).fold(0.0, f64::max);
            let off = a.iter().zip(b).map(|(a, b)| (a - b).norm());
            off.fold(0.0, f64::max) / top
        };
        let row = off(&rows(&own.a), &rows(&card.a));
        let flux = fluxes(&shape, many);
        if wish("FORCE").is_some() {
            let auto = options(Method::Auto);
            let again = matrix::assemble(&shape, k, &auto, &|_| {}, &stop).unwrap();
            let pairs = own.a.iter().zip(&again.a);
            let entry = pairs.map(|(a, b)| wide(a - b).norm()).fold(0.0, f64::max);
            println!("automatic: {:.1e}, {:?}", entry / largest, again.note);
            assert!(entry < 1e-6 * largest);
        }
        let run = |method, near: &Near| {
            let clock = Instant::now();
            let (out, note) =
                matrix::apply(&shape, k, &flux, near, &options(method), &stop).unwrap();
            assert!(note.is_none());
            println!("{many} fluxes {method:?} {:.2?}", clock.elapsed());
            out
        };
        let (a, b) = (
            run(Method::Processor, &own.near),
            run(Method::Card, &card.near),
        );
        let worst = [entry / largest, row, off(&a, &b)];
        println!(
            "differences: entry {:.1e}, row sum {:.1e}, flux {:.1e}",
            worst[0], worst[1], worst[2]
        );
        Some(worst)
    }

    /// With NVIDIA's compiler, which needs no card.
    #[test]
    fn the_kernels_compile_or_it_says_why() {
        match compile(&Options::default(), SOURCE) {
            Ok(code) => assert!(code.to_bytes().len() > 3),
            Err(why) => assert!(why.contains("missing") && !why.contains('\n'), "{why}"),
        }
    }

    #[test]
    fn the_card_does_what_the_processor_does_or_says_why() {
        let board = parts::Shape::Board {
            width: 16e-3,
            depth: 12e-3,
            thickness: 1.6e-3,
            corner: 0.0,
            outline: Vec::new(),
        };
        let scene = Scene {
            parts: vec![parts::Part::new("board", board, 0.0, 0.0)],
            ports: Vec::new(),
        };
        // small triangles at the edges, with three points, and large ones, with six
        let detail = Detail {
            edges: Some(0.7e-3),
            ..Detail::even(2.6e-3)
        };
        if let Some([entry, row, flux]) = compare(&scene, &detail, 18) {
            assert!(entry < 1e-6 && row < 2e-5 && flux < 2e-5);
        }
    }

    /// The whole way to the far field with and without the card: largest difference in dB where the sound
    /// is within 30 dB of its maximum; then how fast a run on the card stops.
    #[test]
    #[ignore = "large, for a computer with a card"]
    fn far_field_with_the_card() {
        use crate::{Air, Source, System};
        let scene = Scene::bat16();
        let edge = std::env::var("EDGE").ok().and_then(|e| e.parse().ok());
        let detail = Detail::even(1e-3 * edge.unwrap_or(2.5));
        let mesh = std::sync::Arc::new(parts::mesh(&scene, &detail).unwrap());
        let source = |p| {
            let (at, facing) = scene.place(p);
            let (radius, velocity) = (p.radius, C64::new(1.0, 0.0));
            Source::Piston {
                at,
                facing,
                radius,
                velocity,
            }
        };
        let sources: Vec<Source> = scene.ports.iter().map(source).collect();
        let to: Vec<[f64; 3]> = (0..2000)
            .map(|i| {
                let z: f64 = 1.0 - (2.0 * f64::from(i) + 1.0) / 2000.0;
                let (a, r) = (f64::from(i) * 2.399963229728653, (1.0 - z * z).sqrt());
                [r * a.cos(), r * a.sin(), z]
            })
            .collect();
        let build = |method, stop: &Stop| {
            let mesh = mesh.clone();
            System::build(mesh, Air::default(), 40e3, &options(method), &|_| {}, stop)
        };
        let run = |method| {
            let s = build(method, &Stop::default()).unwrap();
            let on = s.solve(&sources, &Stop::default()).unwrap();
            s.far_many(&on.iter().collect::<Vec<_>>(), &to)
        };
        let (a, b) = (run(Method::Processor), run(Method::Card));
        let mut worst = 0.0f64;
        for (a, b) in a.iter().zip(&b) {
            let top = a.iter().map(|v| v.norm()).fold(0.0, f64::max);
            let loud = a
                .iter()
                .zip(b)
                .filter(|(a, _)| a.norm() > top * 10f64.powf(-1.5));
            worst = loud.fold(worst, |w, (a, b)| {
                w.max((20.0 * (b.norm() / a.norm()).log10()).abs())
            });
        }
        println!("{} points: {worst:.1e} dB", mesh.nodes.len());
        assert!(worst < 0.01);
        for wait in [100, 500, 800] {
            let stop = Stop::default();
            let late = std::thread::scope(|s| {
                let run = s.spawn(|| build(Method::Card, &stop).err().map(|_| Instant::now()));
                std::thread::sleep(Duration::from_millis(wait));
                stop.stop();
                let asked = Instant::now();
                run.join().unwrap().map(|end| end - asked)
            });
            println!("stopped after {wait} ms: ended {late:.2?} later");
        }
    }

    /// Kernels alone, from other files if `FAR_CU=a.cu:b.cu` says so.
    #[test]
    #[ignore = "for a computer with a card"]
    fn speed_of_the_kernels() {
        let files = std::env::var("FAR_CU").unwrap_or_default();
        let edge = std::env::var("EDGE").ok().and_then(|e| e.parse().ok());
        let mesh = parts::mesh(&Scene::bat16(), &Detail::even(1e-3 * edge.unwrap_or(2.5))).unwrap();
        let shape = Shape::new(&mesh, 732.0);
        let (n, stop) = (shape.nodes, Stop::default());
        let mut tables = Tables::new(&shape, &crate::near::list(&shape));
        let slices = slices(&mut tables, n, SLICE / (n * SIZE));
        let driver = Driver::open().unwrap();
        let placed = Placed::new(&driver, &tables).unwrap();
        let most = slices.iter().map(|s| s.nodes.len()).max().unwrap();
        let room = driver.alloc(n * most).unwrap();
        let given = driver.alloc(3 * tables.slots * L * SOURCES).unwrap();
        let sums = driver.alloc(6 * tables.slots * L * SOURCES).unwrap();
        given.clear(3 * tables.slots * L * SOURCES).unwrap();
        sums.clear(6 * tables.slots * L * SOURCES).unwrap();
        let list: Vec<c_int> = (0..tables.clusters as c_int).collect();
        let list = driver.place(&list).unwrap();
        let tiles = (tables.slots * tables.clusters) as f64;
        println!(
            "{n} points, {} slots, {} clusters",
            tables.slots, tables.clusters
        );
        for file in files.split(':') {
            let code = match std::fs::read(file) {
                Ok(mut text) => {
                    text.push(0);
                    let text = CStr::from_bytes_until_nul(Vec::leak(text)).unwrap();
                    compile(&Options::default(), text).unwrap()
                }
                Err(_) => compile(&Options::default(), SOURCE).unwrap(),
            };
            let module = Module::load(&driver, code).unwrap();
            let mut times = [f64::INFINITY; 2];
            for _ in 0..3 {
                let kernel = module.kernel(c"matrix").unwrap();
                let mut pace = Pace::new(&driver, 8, 0, f64::INFINITY).unwrap();
                driver.sync().unwrap();
                let clock = Instant::now();
                for slice in &slices {
                    let (first, end) = slice.clusters;
                    let launch = launch_matrix(&driver, kernel, &placed, &tables, 732.0, n, &room);
                    pace.run(end - first, &stop, &|from, count| {
                        launch(first + from, count)
                    })
                    .unwrap();
                }
                driver.sync().unwrap();
                times[0] = times[0].min(clock.elapsed().as_secs_f64());
                let kernel = module.kernel(c"flux").unwrap();
                let mut pace = Pace::new(&driver, 8, 0, f64::INFINITY).unwrap();
                let clock = Instant::now();
                let launch = launch_flux(
                    &driver, kernel, &placed, &tables, 732.0, &list, &given, &sums,
                );
                pace.run(tables.clusters, &stop, &launch).unwrap();
                driver.sync().unwrap();
                times[1] = times[1].min(clock.elapsed().as_secs_f64());
            }
            println!(
                "{file}: matrix {:.0} ms, {:.0} ns per tile; flux {:.0} ms, {:.0} ns per tile",
                1e3 * times[0],
                1e9 * times[0] / tiles,
                1e3 * times[1],
                1e9 * times[1] / tiles
            );
        }
    }

    /// `EDGE=1.5` in mm.
    #[test]
    #[ignore = "large, for a computer with a card"]
    fn large_boards_on_the_card() {
        let edge = std::env::var("EDGE").ok().and_then(|e| e.parse().ok());
        let detail = Detail::even(1e-3 * edge.unwrap_or(2.5));
        compare(&Scene::bat16(), &detail, 16);
    }
}
