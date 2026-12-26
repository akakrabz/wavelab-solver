//! Full complex matrices: factorise once, solve for many right-hand sides.
//!
//! P·A = L·U with row pivoting, by block columns (Golub and Van Loan, Matrix Computations, 3.4), in
//! place. While a factorisation runs, the matrix holds finished columns on the left; the ones on the
//! right are either up to date (processor) or still untouched (card), so that the processor can go on
//! where a card gives up.

use crate::card::{Card, Times};
use crate::system::{Method, Options};
use crate::{Progress, Step, Stop};
use faer::linalg::matmul::matmul;
use faer::linalg::triangular_solve::{
    solve_unit_lower_triangular_in_place, solve_upper_triangular_in_place,
};
use faer::prelude::{Reborrow, ReborrowMut};
use faer::{Accum, MatMut, MatRef, Par};
use num_complex::Complex32;
use rayon::prelude::*;
use rayon::{ThreadPool, ThreadPoolBuilder};
use std::sync::{Mutex, OnceLock, TryLockError};
use std::time::{Duration, Instant};

const ONE: Complex32 = Complex32::new(1.0, 0.0);
/// Columns per block on the processor.
const BLOCK: usize = 256;
/// Seconds to load NVIDIA's libraries and open the card (0.35 measured on an RTX 3060), with reserve.
const OPENING: f64 = 0.6;
/// Below this width a block is factorised column by column.
const LEAF: usize = 16;

/// A full matrix, column after column.
pub struct Dense {
    pub n: usize,
    pub a: Vec<Complex32>,
}

/// L (unit diagonal, not stored) and U in place of the matrix, and the row swaps.
pub struct Factor {
    n: usize,
    lu: Vec<Complex32>,
    /// Row `i` was exchanged with row `swaps[i]`, in this order.
    swaps: Vec<u32>,
    times: Option<Times>,
    note: Option<String>,
}

impl Dense {
    /// Factorise in place, on the processor or the card.
    ///
    /// `Method::Auto` compares two predicted times, each from a speed measured on this machine, see
    /// [`predict`]. If the processor needs less than [`OPENING`] seconds it does the work, because
    /// opening the card alone takes that long. Otherwise the card is opened and timed, and the shorter
    /// prediction wins. If the card fails, at any point, the processor goes on from there and
    /// [`Factor::note`] says why. `Method::Card` returns the error instead.
    ///
    /// One factorisation runs at a time; others wait.
    pub fn factor(
        self,
        options: &Options,
        progress: &(dyn Fn(Progress) + Sync),
        stop: &Stop,
    ) -> Result<Factor, String> {
        self.factor_tuned(&Tuning::default(), options, progress, stop)
    }

    /// [`Dense::factor`] with settings for measurements.
    #[doc(hidden)]
    pub fn factor_tuned(
        self,
        tuning: &Tuning,
        options: &Options,
        progress: &(dyn Fn(Progress) + Sync),
        stop: &Stop,
    ) -> Result<Factor, String> {
        static BUSY: Mutex<()> = Mutex::new(());
        let _one = loop {
            stop.check()?;
            match BUSY.try_lock() {
                Ok(one) => break one,
                Err(TryLockError::Poisoned(p)) => break p.into_inner(),
                Err(TryLockError::WouldBlock) => std::thread::sleep(Duration::from_millis(20)),
            }
        };
        match tuning.threads {
            None => pool().install(|| self.run(tuning, options, progress, stop)),
            Some(count) => threads(count).install(|| self.run(tuning, options, progress, stop)),
        }
    }

    fn run(
        self,
        tuning: &Tuning,
        options: &Options,
        progress: &(dyn Fn(Progress) + Sync),
        stop: &Stop,
    ) -> Result<Factor, String> {
        stop.check()?;
        let mut work = Work::new(self)?;
        let watch = Watch::new(work.n, progress, stop);
        let (mut note, mut times) = (None, None);
        let on_processor = Work::predict(work.n);
        match options.method {
            Method::Card => times = Some(Card::open(options)?.factor(&mut work, tuning, &watch)?),
            Method::Auto if on_processor > OPENING => {
                let tried = Card::open(options).and_then(|card| {
                    let worth = card.predict(work.n) < on_processor;
                    let run = worth.then(|| card.factor(&mut work, tuning, &watch));
                    run.transpose()
                });
                match tried {
                    Ok(done) => times = done,
                    Err(why) if stop.stopped() || work.singular.is_some() => return Err(why),
                    Err(why) if work.done() == 0 => {
                        note = Some(format!("Factorised on the processor: {why}"));
                    }
                    Err(why) => {
                        let part = 100 * work.done() / work.n;
                        note = Some(format!(
                            "The card gave up after {part} % of the columns, the processor did the rest: {why}"
                        ));
                    }
                }
            }
            Method::Auto | Method::Processor => (),
        }
        if times.is_none() {
            work.finish(tuning.block.unwrap_or(BLOCK), &watch)?;
        }
        work.settle();
        watch.end();
        Ok(Factor {
            n: work.n,
            lu: work.a,
            swaps: work.swaps,
            times,
            note,
        })
    }
}

/// Seconds to factorise `n` unknowns: on the processor, and on the card once it is open.
pub fn predict(n: usize, options: &Options) -> (f64, Result<f64, String>) {
    pool().install(|| {
        let card = Card::open(options).map(|card| card.predict(n));
        (Work::predict(n), card)
    })
}

/// For measurements: columns per block, card memory in bytes at most, processor threads.
#[doc(hidden)]
#[derive(Clone, Copy, Debug, Default)]
pub struct Tuning {
    pub block: Option<usize>,
    pub memory: Option<usize>,
    pub threads: Option<usize>,
}

impl Factor {
    pub fn unknowns(&self) -> usize {
        self.n
    }

    /// Replace each of the `columns` right-hand sides in `b`, one after the other, by its solution.
    pub fn solve(&self, b: &mut [Complex32], columns: usize) {
        let n = self.n;
        assert_eq!(b.len(), n * columns, "{columns} columns of {n} numbers");
        if b.is_empty() {
            return;
        }
        pool().install(|| {
            swap_rows(b, n, &self.swaps, 0);
            let lu = MatRef::from_column_major_slice(&self.lu, n, n);
            let mut b = MatMut::from_column_major_slice_mut(b, n, columns);
            solve_unit_lower_triangular_in_place(lu, b.rb_mut(), all());
            solve_upper_triangular_in_place(lu, b, all());
        });
    }

    /// The graphics card did the work.
    pub fn on_card(&self) -> bool {
        self.times.is_some()
    }

    #[doc(hidden)]
    pub fn times(&self) -> Option<Times> {
        self.times
    }

    /// Why the card was not used although it looked worth it, in one line.
    pub fn note(&self) -> Option<&str> {
        self.note.as_deref()
    }
}

/// A factorisation under way.
pub(crate) struct Work {
    pub n: usize,
    pub a: Vec<Complex32>,
    /// One entry per finished column.
    pub swaps: Vec<u32>,
    /// Finished blocks: first column, end, and how many of the row swaps they have seen.
    blocks: Vec<(usize, usize, usize)>,
    pub singular: Option<usize>,
}

impl Work {
    fn new(matrix: Dense) -> Result<Self, String> {
        let Dense { n, a } = matrix;
        if n == 0 || a.len() != n * n {
            return Err(format!(
                "a full matrix of {n} unknowns needs {} numbers, not {}",
                n * n,
                a.len()
            ));
        }
        if let Some(at) = a
            .par_iter()
            .position_any(|z| !(z.re.is_finite() && z.im.is_finite()))
        {
            return Err(format!(
                "the matrix has a number that is not finite, in row {} of column {}",
                at % n + 1,
                at / n + 1
            ));
        }
        Ok(Self {
            n,
            a,
            swaps: Vec::with_capacity(n),
            blocks: Vec::new(),
            singular: None,
        })
    }

    /// Seconds that the processor needs, from the speed of one product, measured once.
    fn predict(n: usize) -> f64 {
        static SPEED: OnceLock<f64> = OnceLock::new();
        let speed = SPEED.get_or_init(|| {
            let (n, width) = (1024, BLOCK);
            let (a, b) = (vec![ONE; n * width], vec![ONE; n * width]);
            let mut c = vec![ONE; n * n];
            let mut best = f64::INFINITY;
            for _ in 0..4 {
                let clock = Instant::now();
                matmul(
                    MatMut::from_column_major_slice_mut(&mut c, n, n),
                    Accum::Add,
                    MatRef::from_column_major_slice(&a, n, width),
                    MatRef::from_column_major_slice(&b, width, n),
                    -ONE,
                    all(),
                );
                best = best.min(clock.elapsed().as_secs_f64());
            }
            8.0 * (n * n * width) as f64 / best
        });
        // a factorisation reaches 0.64 of the speed of a product (i7-11700K, 5000 and 10 000 unknowns)
        flops(n) / (0.64 * speed)
    }

    pub fn done(&self) -> usize {
        self.swaps.len()
    }

    /// The rest on the processor, right-looking. The columns not finished yet are untouched.
    fn finish(&mut self, wide: usize, watch: &Watch) -> Result<(), String> {
        self.settle();
        if self.done() > 0 {
            self.update(0, watch)?;
        }
        while self.done() < self.n {
            watch.stop.check()?;
            let from = self.done();
            self.block((self.n - from).min(wide))?;
            watch.add(4.0 * (self.n - from) as f64 * ((self.done() - from) as f64).powi(2));
            self.update(from, watch)?;
        }
        Ok(())
    }

    /// Factorise the next `width` columns, which are up to date.
    pub fn block(&mut self, width: usize) -> Result<(), String> {
        let (n, from) = (self.n, self.done());
        let to = from + width;
        let columns = &mut self.a[from * n..to * n];
        let part =
            MatMut::from_column_major_slice_mut(columns, n, width).subrows_mut(from, n - from);
        let mut swaps = vec![0; width];
        if let Err(column) = eliminate(part, &mut swaps) {
            self.singular = Some(from + column);
            return Err(format!(
                "the matrix is singular, or its numbers are too large: no pivot in column {} of {n}",
                from + column + 1
            ));
        }
        self.swaps.extend(swaps.iter().map(|s| s + from as u32));
        self.blocks.push((from, to, to));
        Ok(())
    }

    /// Bring everything right of the finished columns up to date with columns `from..done`.
    fn update(&mut self, from: usize, watch: &Watch) -> Result<(), String> {
        let (n, to) = (self.n, self.done());
        let (width, below) = (to - from, n - to);
        let (left, mut right) = self.a.split_at_mut(to * n);
        let left = MatRef::from_column_major_slice(left, n, to);
        let top = left.submatrix(from, from, width, width);
        let low = left.submatrix(to, from, below, width);
        let each = update_flops(below, width);
        let mut columns = 256;
        while !right.is_empty() {
            watch.stop.check()?;
            let clock = Instant::now();
            let count = columns.min(right.len() / n);
            let (now, rest) = right.split_at_mut(count * n);
            swap_rows(now, n, &self.swaps[from..to], from);
            let now = MatMut::from_column_major_slice_mut(now, n, count);
            let (mut u, mut rest_of) = now.subrows_mut(from, n - from).split_at_row_mut(width);
            solve_unit_lower_triangular_in_place(top, u.rb_mut(), all());
            matmul(rest_of.rb_mut(), Accum::Add, low, u.rb(), -ONE, all());
            right = rest;
            watch.add(each * count as f64);
            // a fifth of a second per step, so that Stop is quick on any machine
            let fit = 0.2 / clock.elapsed().as_secs_f64().max(1e-6) * count as f64;
            columns = (fit as usize).clamp(16, 4096);
        }
        Ok(())
    }

    /// Give the finished columns the row swaps that came after them.
    pub fn settle(&mut self) {
        let (n, done) = (self.n, self.done());
        for (from, to, seen) in &mut self.blocks {
            swap_rows(
                &mut self.a[*from * n..*to * n],
                n,
                &self.swaps[*seen..],
                *seen,
            );
            *seen = done;
        }
        if done > 0 {
            self.blocks = vec![(0, done, done)];
        }
    }
}

/// Operations to factorise: n³/3 products with a sum, 8 real operations each.
pub(crate) fn flops(n: usize) -> f64 {
    8.0 / 3.0 * (n as f64).powi(3)
}

/// Operations to update one column with `width` finished ones: a triangular solve and a product.
pub(crate) fn update_flops(below: usize, width: usize) -> f64 {
    4.0 * (width as f64).powi(2) + 8.0 * below as f64 * width as f64
}

/// Progress in even steps, and the stop signal.
pub(crate) struct Watch<'a> {
    pub stop: &'a Stop,
    progress: &'a (dyn Fn(Progress) + Sync),
    total: f64,
    done: Mutex<(f64, f32)>,
}

impl<'a> Watch<'a> {
    fn new(n: usize, progress: &'a (dyn Fn(Progress) + Sync), stop: &'a Stop) -> Self {
        let watch = Self {
            stop,
            progress,
            total: flops(n),
            done: Mutex::new((0.0, 0.0)),
        };
        watch.tell(0.0);
        watch
    }
    fn tell(&self, done: f32) {
        (self.progress)(Progress {
            step: Step::Factor,
            done,
        });
    }
    pub fn add(&self, flops: f64) {
        let mut at = self.done.lock().unwrap_or_else(|e| e.into_inner());
        at.0 += flops;
        let part = ((at.0 / self.total) as f32).min(1.0);
        if part >= at.1 + 0.005 {
            at.1 = part;
            self.tell(part);
        }
    }
    fn end(&self) {
        self.tell(1.0);
    }
}

/// Threads for full matrices: one per core. The second thread of a core only disturbs the first here
/// (i7-11700K, 10 000 unknowns: 6.5 s with 16 threads, 4.2 s with 8).
pub(crate) fn pool() -> &'static ThreadPool {
    static POOL: OnceLock<ThreadPool> = OnceLock::new();
    POOL.get_or_init(|| threads(cores()))
}

fn threads(count: usize) -> ThreadPool {
    let name = |i| format!("matrix-{i}");
    let pool = ThreadPoolBuilder::new()
        .num_threads(count)
        .thread_name(name);
    pool.build().expect("the system gives no more threads")
}

/// Processor cores that this program may use.
fn cores() -> usize {
    let logical = std::thread::available_parallelism().map_or(1, |n| n.get());
    let info = std::fs::read_to_string("/proc/cpuinfo").unwrap_or_default();
    count_cores(&info).map_or(logical, |cores| cores.min(logical))
}

/// Different pairs of processor and core in /proc/cpuinfo; `None` if it does not name them.
fn count_cores(info: &str) -> Option<usize> {
    let mut found = std::collections::BTreeSet::new();
    for one in info.split("\n\n") {
        let field = |name: &str| {
            let line = one.lines().find(|l| l.starts_with(name))?;
            line.split_once(':').map(|(_, v)| v.trim().to_owned())
        };
        found.extend(field("physical id").zip(field("core id")));
    }
    Some(found.len()).filter(|&n| n > 0)
}

/// All threads of the pool that runs this.
fn all() -> Par {
    Par::rayon(0)
}

/// Exchange row `first + i` with row `swaps[i]`, for i = 0, 1, … in every column of `n` numbers.
pub(crate) fn swap_rows(columns: &mut [Complex32], n: usize, swaps: &[u32], first: usize) {
    if swaps.is_empty() {
        return;
    }
    let least = (20_000 / swaps.len()).max(1);
    columns
        .par_chunks_mut(n)
        .with_min_len(least)
        .for_each(|column| {
            for (i, &with) in swaps.iter().enumerate() {
                column.swap(first + i, with as usize);
            }
        });
}

/// LU of a tall block, recursive in the width (Toledo 1997). `Err` is the column without a pivot.
fn eliminate(mut a: MatMut<'_, Complex32>, swaps: &mut [u32]) -> Result<(), usize> {
    let width = a.ncols();
    if width <= LEAF {
        return leaf(a, swaps);
    }
    let half = (width / 2).next_multiple_of(LEAF).min(width - 1);
    eliminate(a.rb_mut().subcols_mut(0, half), &mut swaps[..half])?;
    let (left, mut right) = a.rb_mut().split_at_col_mut(half);
    exchange(right.rb_mut(), &swaps[..half], 0);
    let (top, low) = left.rb().split_at_row(half);
    let (mut u, mut rest) = right.split_at_row_mut(half);
    solve_unit_lower_triangular_in_place(top, u.rb_mut(), all());
    matmul(rest.rb_mut(), Accum::Add, low, u.rb(), -ONE, all());
    eliminate(rest, &mut swaps[half..]).map_err(|c| c + half)?;
    swaps[half..].iter_mut().for_each(|s| *s += half as u32);
    exchange(a.subcols_mut(0, half), &swaps[half..], half);
    Ok(())
}

fn exchange(a: MatMut<'_, Complex32>, swaps: &[u32], first: usize) {
    for column in slices(a) {
        for (i, &with) in swaps.iter().enumerate() {
            column.swap(first + i, with as usize);
        }
    }
}

fn slices(a: MatMut<'_, Complex32>) -> Vec<&mut [Complex32]> {
    a.col_iter_mut()
        .map(|c| {
            let c = c.try_as_col_major_mut().expect("columns are contiguous");
            c.as_slice_mut()
        })
        .collect()
}

/// A few columns, left-looking: each is brought up to date and searched for its pivot in one pass.
fn leaf(a: MatMut<'_, Complex32>, swaps: &mut [u32]) -> Result<(), usize> {
    /// Rows per task.
    const ROWS: usize = 2048;
    let mut columns = slices(a);
    // the column before is divided by its pivot in the same pass
    let mut scale = ONE;
    for j in 0..columns.len() {
        let (before, rest) = columns.split_at_mut(j);
        let x = &mut *rest[0];
        for k in 0..j {
            let u = x[k];
            for i in k + 1..j {
                x[i] -= before[k][i] * u;
            }
        }
        let (head, x) = x.split_at_mut(j);
        let (last, before) = match before.split_last_mut() {
            Some((last, before)) => (&mut last[j..], before),
            None => (&mut [][..], before),
        };
        let one = |t: usize, last: &mut [Complex32], x: &mut [Complex32]| {
            let at = t * ROWS;
            let rows = j + at..j + at + x.len();
            let earlier = before.iter().map(|c| &c[rows.clone()]);
            let (size, row) = pass(earlier, last, scale, head, x);
            (size, at + row)
        };
        let larger = |a: (f32, usize), b: (f32, usize)| {
            if b.0 > a.0 || (b.0 == a.0 && b.1 < a.1) {
                b
            } else {
                a
            }
        };
        let (size, row) = if j == 0 {
            x.par_chunks_mut(ROWS)
                .enumerate()
                .map(|(t, x)| one(t, &mut [], x))
                .reduce(|| (0.0, 0), larger)
        } else {
            x.par_chunks_mut(ROWS)
                .zip(last.par_chunks_mut(ROWS))
                .enumerate()
                .map(|(t, (x, last))| one(t, last, x))
                .reduce(|| (0.0, 0), larger)
        };
        if !(size > 0.0 && size.is_finite()) {
            return Err(j);
        }
        swaps[j] = (j + row) as u32;
        if row > 0 {
            columns.iter_mut().for_each(|c| c.swap(j, j + row));
        }
        scale = ONE / columns[j][j];
    }
    let end = columns.len();
    if let Some(last) = columns.last_mut() {
        last[end..].par_chunks_mut(8 * ROWS).for_each(|x| {
            x.iter_mut().for_each(|x| *x *= scale);
        });
    }
    Ok(())
}

/// `last` ·= scale; `x` −= Σ earlier·head; the largest |re| + |im| in `x` and its row.
fn pass<'a>(
    earlier: impl Iterator<Item = &'a [Complex32]>,
    last: &mut [Complex32],
    scale: Complex32,
    head: &[Complex32],
    x: &mut [Complex32],
) -> (f32, usize) {
    #[cfg(target_arch = "x86_64")]
    {
        #[target_feature(enable = "avx2")]
        fn wide<'a>(
            earlier: impl Iterator<Item = &'a [Complex32]>,
            last: &mut [Complex32],
            scale: Complex32,
            head: &[Complex32],
            x: &mut [Complex32],
        ) -> (f32, usize) {
            pass_plain(earlier, last, scale, head, x)
        }
        if is_x86_feature_detected!("avx2") {
            // SAFETY: the processor has AVX2.
            return unsafe { wide(earlier, last, scale, head, x) };
        }
    }
    pass_plain(earlier, last, scale, head, x)
}

#[inline(always)]
fn pass_plain<'a>(
    earlier: impl Iterator<Item = &'a [Complex32]>,
    last: &mut [Complex32],
    scale: Complex32,
    head: &[Complex32],
    x: &mut [Complex32],
) -> (f32, usize) {
    last.iter_mut().for_each(|l| *l *= scale);
    let mut count = 0;
    for (column, &u) in earlier.zip(head) {
        subtract(x, column, u);
        count += 1;
    }
    if !last.is_empty() {
        subtract(x, last, head[count]);
    }
    // the largest of eight rows at a time, then where it is: this way the compiler can use wide registers
    let size = |z: &Complex32| z.re.abs() + z.im.abs();
    let mut best = (0.0, 0);
    for (i, eight) in x.chunks(8).enumerate() {
        let largest = eight
            .iter()
            .map(size)
            .fold(0.0, |a: f32, b| if b > a || b.is_nan() { b } else { a });
        // a number that is not finite must win, so that it is noticed
        if largest > best.0 || largest.is_nan() {
            let row = eight.iter().position(|z| size(z) == largest);
            best = (largest, 8 * i + row.unwrap_or(0));
        }
    }
    best
}

#[inline(always)]
fn subtract(x: &mut [Complex32], a: &[Complex32], u: Complex32) {
    for (x, a) in x.iter_mut().zip(a) {
        x.re -= a.re * u.re - a.im * u.im;
        x.im -= a.re * u.im + a.im * u.re;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use faer::linalg::solvers::Solve;
    use num_complex::Complex64;

    /// Numbers in −1..1 that are the same every time.
    struct Dice(u64);
    impl Dice {
        fn next(&mut self) -> f32 {
            self.0 ^= self.0 << 13;
            self.0 ^= self.0 >> 7;
            self.0 ^= self.0 << 17;
            (self.0 >> 40) as f32 / (1u64 << 23) as f32 - 1.0
        }
        fn complex(&mut self) -> Complex32 {
            Complex32::new(self.next(), self.next())
        }
        fn matrix(&mut self, n: usize) -> Vec<Complex32> {
            (0..n * n).map(|_| self.complex()).collect()
        }
    }

    fn quiet() -> (Options, impl Fn(Progress) + Sync, Stop) {
        let options = Options {
            method: Method::Processor,
            ..Options::default()
        };
        (options, |_| (), Stop::default())
    }

    fn factor(n: usize, a: Vec<Complex32>) -> Result<Factor, String> {
        let (options, progress, stop) = quiet();
        Dense { n, a }.factor(&options, &progress, &stop)
    }

    /// ‖Ax − b‖ / (‖A‖ ‖x‖ + ‖b‖) in double precision, the backward error in the ∞-norm.
    fn residual(n: usize, a: &[Complex32], x: &[Complex32], b: &[Complex32]) -> f64 {
        let wide = |z: Complex32| Complex64::new(z.re as f64, z.im as f64);
        let mut r: Vec<Complex64> = b.iter().map(|&b| wide(b)).collect();
        let mut rows = vec![0.0; n];
        for (column, &x) in a.chunks(n).zip(x) {
            for ((r, row), &a) in r.iter_mut().zip(&mut rows).zip(column) {
                *r -= wide(a) * wide(x);
                *row += wide(a).norm();
            }
        }
        let top = |v: &mut dyn Iterator<Item = f64>| v.fold(0.0, f64::max);
        let size = top(&mut rows.into_iter()) * top(&mut x.iter().map(|x| wide(*x).norm()))
            + top(&mut b.iter().map(|b| wide(*b).norm()));
        top(&mut r.iter().map(|r| r.norm())) / size
    }

    /// Backward error at most twice that of faer's own solver on the same problem, also in single
    /// precision (which grows with n: 7e-8 at 31 unknowns, 8e-7 at 900).
    fn as_good_as_faer(n: usize, a: &[Complex32], x: &[Complex32], b: &[Complex32]) {
        let y = MatRef::from_column_major_slice(a, n, n)
            .partial_piv_lu()
            .solve(MatRef::from_column_major_slice(b, n, 1));
        let y: Vec<_> = (0..n).map(|i| y[(i, 0)]).collect();
        let (ours, other) = (residual(n, a, x, b), residual(n, a, &y, b));
        assert!(
            ours <= 2.0 * other + 1e-7,
            "n = {n}: {ours:e}, faer {other:e}"
        );
    }

    #[test]
    fn small_and_odd_sizes() {
        let mut dice = Dice(7);
        for n in [
            1, 2, 3, 5, 15, 16, 17, 31, 33, 63, 100, 255, 256, 257, 300, 513, 700,
        ] {
            let a = dice.matrix(n);
            let f = factor(n, a.clone()).unwrap();
            assert!(!f.on_card() && f.note().is_none());
            let columns = 3;
            let b: Vec<_> = (0..n * columns).map(|_| dice.complex()).collect();
            let mut x = b.clone();
            f.solve(&mut x, columns);
            for (x, b) in x.chunks(n).zip(b.chunks(n)) {
                as_good_as_faer(n, &a, x, b);
            }
        }
    }

    #[test]
    fn same_answer_as_faer_in_double_precision() {
        let n = 600;
        let mut dice = Dice(11);
        let a = dice.matrix(n);
        let b: Vec<_> = (0..n).map(|_| dice.complex()).collect();
        let mut x = b.clone();
        factor(n, a.clone()).unwrap().solve(&mut x, 1);
        let wide = |z: Complex32| Complex64::new(z.re as f64, z.im as f64);
        let exact = faer::Mat::from_fn(n, n, |i, j| wide(a[j * n + i]))
            .partial_piv_lu()
            .solve(faer::Mat::from_fn(n, 1, |i, _| wide(b[i])));
        let (mut off, mut size) = (0.0f64, 0.0f64);
        for i in 0..n {
            off = off.max((wide(x[i]) - exact[(i, 0)]).norm());
            size = size.max(exact[(i, 0)].norm());
        }
        // single precision 6e-8 times a condition number of some thousands
        assert!(off / size < 1e-3, "{:e}", off / size);
    }

    #[test]
    fn same_pivots_and_factors_as_faer() {
        let n = 333;
        let a = Dice(3).matrix(n);
        let f = factor(n, a.clone()).unwrap();
        let other = MatRef::from_column_major_slice(&a, n, n).partial_piv_lu();
        let mut rows: Vec<usize> = (0..n).collect();
        for (i, &with) in f.swaps.iter().enumerate() {
            rows.swap(i, with as usize);
        }
        let (order, _) = other.P().arrays();
        assert_eq!(rows, order);
        for j in 0..n {
            for i in 0..=j {
                let (u, v) = (f.lu[j * n + i], other.U()[(i, j)]);
                assert!((u - v).norm() < 1e-3 * (1.0 + v.norm()), "{i} {j}: {u} {v}");
            }
        }
    }

    #[test]
    fn zero_diagonal_needs_pivots() {
        let n = 400;
        let mut dice = Dice(5);
        let mut a = dice.matrix(n);
        for i in 0..n {
            a[i * n + i] = Complex32::default();
        }
        let b: Vec<_> = (0..n).map(|_| dice.complex()).collect();
        let mut x = b.clone();
        factor(n, a.clone()).unwrap().solve(&mut x, 1);
        as_good_as_faer(n, &a, &x, &b);
        // the largest swap there is: a matrix that only reverses the order
        let mut a = vec![Complex32::default(); n * n];
        (0..n).for_each(|i| a[i * n + n - 1 - i] = Complex32::new(0.0, 2.0));
        let mut x = b.clone();
        factor(n, a).unwrap().solve(&mut x, 1);
        for i in 0..n {
            assert_eq!(x[i], b[n - 1 - i] / Complex32::new(0.0, 2.0));
        }
    }

    #[test]
    fn ill_conditioned_matrices_keep_a_small_residual() {
        let n = 500;
        let mut dice = Dice(9);
        // rows and columns that differ by a factor of 10 000, and two nearly equal columns
        let mut a = dice.matrix(n);
        for (j, column) in a.chunks_mut(n).enumerate() {
            for (i, z) in column.iter_mut().enumerate() {
                *z *= 10f32.powf(4.0 * ((i * 7 + j * 3) % 11) as f32 / 10.0 - 2.0);
            }
        }
        for i in 0..n {
            a[n + i] = a[i] * 1.0001;
        }
        let b: Vec<_> = (0..n).map(|_| dice.complex()).collect();
        let mut x = b.clone();
        factor(n, a.clone()).unwrap().solve(&mut x, 1);
        as_good_as_faer(n, &a, &x, &b);
    }

    #[test]
    fn what_cannot_be_solved_says_why() {
        let n = 40;
        let mut a = Dice(2).matrix(n);
        a[17 * n..18 * n].fill(Complex32::default());
        let why = factor(n, a.clone()).err().unwrap();
        assert!(
            why.contains("singular") && why.contains("column 18"),
            "{why}"
        );
        a[5 * n + 3].im = f32::NAN;
        let why = factor(n, a.clone()).err().unwrap();
        assert!(why.contains("row 4 of column 6"), "{why}");
        a.pop();
        assert!(factor(n, a).err().unwrap().contains("1600 numbers"));
    }

    #[test]
    fn a_number_that_is_not_finite_is_never_lost() {
        for at in 0..20 {
            let mut x = vec![ONE; 20];
            x[at].im = f32::NAN;
            assert!(
                pass([].into_iter(), &mut [], ONE, &[], &mut x).0.is_nan(),
                "{at}"
            );
        }
        // overflow on the way ends in an error, not in a wrong answer
        let n = 60;
        let a = Dice(8).matrix(n).iter().map(|z| z * 3e38).collect();
        let why = factor(n, a).err().unwrap();
        assert!(why.contains("too large"), "{why}");
    }

    #[test]
    fn cores_are_counted_once() {
        let one = |cpu, core| {
            format!("processor\t: {cpu}\nphysical id\t: 0\ncore id\t\t: {core}\nflags\t: x\n\n")
        };
        let info: String = (0..16).map(|i| one(i, i % 8)).collect();
        assert_eq!(count_cores(&info), Some(8));
        assert_eq!(count_cores("processor\t: 0\nBogoMIPS\t: 50\n\n"), None);
        assert!(cores() >= 1);
    }

    #[test]
    fn progress_rises_evenly_and_stop_ends_it() {
        let n = 1200;
        let a = Dice(4).matrix(n);
        let seen = Mutex::new(Vec::new());
        let (options, _, stop) = quiet();
        let progress = |p: Progress| seen.lock().unwrap().push(p.done);
        let matrix = Dense { n, a: a.clone() };
        matrix.factor(&options, &progress, &stop).unwrap();
        let seen = seen.into_inner().unwrap();
        assert_eq!((seen[0], seen[seen.len() - 1]), (0.0, 1.0));
        assert!(
            seen.windows(2).all(|w| w[1] >= w[0] && w[1] - w[0] < 0.45),
            "{seen:?}"
        );

        let progress = |p: Progress| {
            if p.done > 0.2 {
                stop.stop();
            }
        };
        let why = Dense { n, a }.factor(&options, &progress, &stop).err();
        assert_eq!(why.as_deref(), Some(Stop::WORDS));
    }

    #[test]
    fn the_processor_takes_over_from_a_card_that_fails() {
        let n = 900;
        let mut dice = Dice(21);
        let a = dice.matrix(n);
        let (_, progress, stop) = quiet();
        let watch = Watch::new(n, &progress, &stop);
        let mut work = Work::new(Dense { n, a: a.clone() }).unwrap();
        // what a card does: finished columns come back, the others stay untouched
        for (from, to) in [(0, 200), (200, 333)] {
            let mut copy = Work::new(Dense { n, a: a.clone() }).unwrap();
            copy.finish(BLOCK, &watch).unwrap();
            assert_eq!(work.done(), from);
            if from > 0 {
                let mut part = Work {
                    n,
                    a: [&work.a[..from * n], &a[from * n..]].concat(),
                    swaps: work.swaps.clone(),
                    blocks: vec![(0, from, from)],
                    singular: None,
                };
                part.update(0, &watch).unwrap();
                work.a[from * n..to * n].copy_from_slice(&part.a[from * n..to * n]);
            }
            work.block(to - from).unwrap();
        }
        work.finish(BLOCK, &watch).unwrap();
        work.settle();
        let f = Factor {
            n,
            lu: work.a,
            swaps: work.swaps,
            times: None,
            note: None,
        };
        let b: Vec<_> = (0..n).map(|_| dice.complex()).collect();
        let mut x = b.clone();
        f.solve(&mut x, 1);
        as_good_as_faer(n, &a, &x, &b);
    }
}
