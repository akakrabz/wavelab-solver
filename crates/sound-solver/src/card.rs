//! Heavy work on an NVIDIA card: the factorisation, and sound at many points ([`waves`]), through libraries loaded while the program runs.
//!
//! The matrix stays in main memory. A window of columns, as many as the card has room for, is loaded,
//! brought up to date with all finished columns (left-looking), then factorised (right-looking): the
//! processor eliminates a narrow block, the card updates everything right of it. The next block is
//! updated first and sent back, so that both work at the same time (look-ahead, as in MAGMA: Tomov,
//! Dongarra and Baboulin 2010). Matrices larger than the card's memory work too.
//!
//! Signatures and constants follow cuda.h (13.5), cublas_v2.h (13.11) and nvrtc.h (13.5).

use crate::dense::{flops, swap_rows, update_flops, Tuning, Watch, Work};
use crate::system::Options;
use crate::Stop;
use libloading::Library;
use num_complex::{Complex32, Complex64};
use rayon::prelude::*;
use std::ffi::{c_char, c_int, c_uint, c_void, CStr};
use std::ops::Deref;
use std::path::PathBuf;
use std::ptr::{null, null_mut};
use std::sync::Mutex;
use std::time::{Duration, Instant};

pub(crate) type Ptr = *mut c_void;
pub(crate) type Dev = u64; // CUdeviceptr

/// Bytes per number.
pub(crate) const SIZE: usize = size_of::<Complex32>();
/// Card memory left for the desktop and other programs at least, bytes. Half of what is free stays free
/// anyway: that costs only 2 % (RTX 3060, 25 000 unknowns: 8.77 s with 4 GB, 8.63 s with 5 GB).
pub(crate) const SPARE: usize = 768 << 20;
/// Copying to and from the card with everything around it, bytes per second (measured, see `predict`).
const BUS: f64 = 5e9;
/// Seconds per column that the card waits for the processor (measured).
const WAIT: f64 = 10e-6;
/// Longest single piece of work on the card, seconds, so that the desktop stays smooth.
const SLICE: f64 = 0.02;

/// Loads each named function once and keeps the plain pointer; the library stays open beside them.
macro_rules! api {
    ($name:ident { $($field:ident = $symbol:literal : fn($($arg:ty),*);)* }) => {
        struct $name { $($field: unsafe extern "C" fn($($arg),*) -> c_int,)* _lib: Library }
        impl $name {
            fn load(lib: Library) -> Result<Self, String> {
                // SAFETY: the signatures are copied from NVIDIA's headers, and `_lib` outlives the pointers.
                unsafe {
                    $(let $field = *lib.get::<unsafe extern "C" fn($($arg),*) -> c_int>($symbol)
                        .map_err(|e| format!("{} is missing a function: {e}", stringify!($name)))?;)*
                    Ok(Self { $($field,)* _lib: lib })
                }
            }
        }
    };
}

api!(Cuda {
    init = b"cuInit\0": fn(c_uint);
    device_count = b"cuDeviceGetCount\0": fn(*mut c_int);
    device_get = b"cuDeviceGet\0": fn(*mut c_int, c_int);
    device_name = b"cuDeviceGetName\0": fn(*mut c_char, c_int, c_int);
    ctx_retain = b"cuDevicePrimaryCtxRetain\0": fn(*mut Ptr, c_int);
    ctx_release = b"cuDevicePrimaryCtxRelease_v2\0": fn(c_int);
    ctx_set = b"cuCtxSetCurrent\0": fn(Ptr);
    ctx_sync = b"cuCtxSynchronize\0": fn();
    mem_info = b"cuMemGetInfo_v2\0": fn(*mut usize, *mut usize);
    mem_alloc = b"cuMemAlloc_v2\0": fn(*mut Dev, usize);
    mem_free = b"cuMemFree_v2\0": fn(Dev);
    host_alloc = b"cuMemAllocHost_v2\0": fn(*mut Ptr, usize);
    host_free = b"cuMemFreeHost\0": fn(Ptr);
    to_device = b"cuMemcpyHtoDAsync_v2\0": fn(Dev, *const c_void, usize, Ptr);
    to_host = b"cuMemcpyDtoHAsync_v2\0": fn(*mut c_void, Dev, usize, Ptr);
    to_device_now = b"cuMemcpyHtoD_v2\0": fn(Dev, *const c_void, usize);
    to_host_now = b"cuMemcpyDtoH_v2\0": fn(*mut c_void, Dev, usize);
    set = b"cuMemsetD32Async\0": fn(Dev, c_uint, usize, Ptr);
    module_load = b"cuModuleLoadData\0": fn(*mut Ptr, *const c_void);
    module_function = b"cuModuleGetFunction\0": fn(*mut Ptr, Ptr, *const c_char);
    module_unload = b"cuModuleUnload\0": fn(Ptr);
    launch = b"cuLaunchKernel\0": fn(Ptr, c_uint, c_uint, c_uint, c_uint, c_uint, c_uint, c_uint, Ptr, *mut *const c_void, *mut Ptr);
    event_create = b"cuEventCreate\0": fn(*mut Ptr, c_uint);
    event_record = b"cuEventRecord\0": fn(Ptr, Ptr);
    event_query = b"cuEventQuery\0": fn(Ptr);
    event_destroy = b"cuEventDestroy_v2\0": fn(Ptr);
});

type Texts = *const *const c_char;
api!(Compiler {
    create = b"nvrtcCreateProgram\0": fn(*mut Ptr, *const c_char, *const c_char, c_int, Texts, Texts);
    compile = b"nvrtcCompileProgram\0": fn(Ptr, c_int, Texts);
    log_size = b"nvrtcGetProgramLogSize\0": fn(Ptr, *mut usize);
    log = b"nvrtcGetProgramLog\0": fn(Ptr, *mut c_char);
    ptx_size = b"nvrtcGetPTXSize\0": fn(Ptr, *mut usize);
    ptx = b"nvrtcGetPTX\0": fn(Ptr, *mut c_char);
    destroy = b"nvrtcDestroyProgram\0": fn(*mut Ptr);
});

type Scalar = *const Complex32;
api!(Blas {
    create = b"cublasCreate_v2\0": fn(*mut Ptr);
    destroy = b"cublasDestroy_v2\0": fn(Ptr);
    gemm = b"cublasCgemm_v2\0": fn(Ptr, c_int, c_int, c_int, c_int, c_int, Scalar, Dev, c_int, Dev, c_int, Scalar, Dev, c_int);
    trsm = b"cublasCtrsm_v2\0": fn(Ptr, c_int, c_int, c_int, c_int, c_int, c_int, Scalar, Dev, c_int, Dev, c_int);
    swap = b"cublasCswap_v2\0": fn(Ptr, c_int, Dev, c_int, Dev, c_int);
});

const STREAM: Ptr = null_mut(); // the context's own stream: work runs in the order it was queued
const NOT_READY: c_int = 600;
const LEFT: c_int = 0;
const LOWER: c_int = 0;
const PLAIN: c_int = 0;
const UNIT: c_int = 1;

fn cuda_ok(what: &str, code: c_int) -> Result<(), String> {
    match code {
        0 => Ok(()),
        2 => Err(format!("{what}: the card ran out of memory")),
        c => Err(format!("{what}: CUDA error {c}")),
    }
}
fn blas_ok(what: &str, code: c_int) -> Result<(), String> {
    match code {
        0 => Ok(()),
        3 => Err(format!("{what}: the card ran out of memory")),
        c => Err(format!("{what}: cuBLAS error {c}")),
    }
}

/// NVIDIA's libraries: the folder asked for, or where `benchmark setup` puts them, or the system's.
fn folder(options: &Options) -> Option<PathBuf> {
    let set = |name: &str| std::env::var_os(name).filter(|v| !v.is_empty());
    if let Some(d) = &options.libs {
        return Some(d.clone());
    }
    if let Some(d) = set("WAVELAB_CUDA_LIBS") {
        return Some(d.into());
    }
    let cache = set("XDG_CACHE_HOME")
        .map(PathBuf::from)
        .or_else(|| set("HOME").map(|h| PathBuf::from(h).join(".cache")))?
        .join("wavelab-solver/cuda13-cudss1.0.0");
    cache.join("complete").exists().then_some(cache)
}

fn open(dir: Option<PathBuf>, names: &[&str]) -> Result<Library, String> {
    let mut last = String::new();
    for name in names {
        let path = dir
            .as_ref()
            .map_or_else(|| (*name).into(), |d| d.join(name));
        // SAFETY: loading NVIDIA's own libraries; their start-up code is what any CUDA program runs.
        match unsafe { Library::new(&path) } {
            Ok(lib) => return Ok(lib),
            Err(e) => last = e.to_string(),
        }
    }
    Err(format!("could not load {}: {last}", names[0]))
}

/// An open card. Used from the thread that opened it.
pub(crate) struct Driver {
    cuda: Cuda,
    device: c_int,
    name: String,
}

/// An open card with cuBLAS.
pub(crate) struct Card {
    blas: Blas,
    handle: Ptr,
    driver: Driver,
    /// Complex products and sums, operations per second.
    pub speed: f64,
}

impl Driver {
    pub fn open() -> Result<Self, String> {
        let cuda = Cuda::load(
            open(None, &["libcuda.so.1"]).map_err(|e| format!("no NVIDIA driver found ({e})"))?,
        )?;
        let mut driver = Self {
            cuda,
            device: -1,
            name: String::new(),
        };
        // SAFETY: every pointer is to a live local of the type the call writes.
        unsafe {
            let c = &driver.cuda;
            cuda_ok("starting the driver", (c.init)(0))?;
            let (mut count, mut device, mut ctx) = (0, 0, null_mut());
            cuda_ok("looking for a card", (c.device_count)(&mut count))?;
            if count == 0 {
                return Err("the driver found no NVIDIA card".into());
            }
            cuda_ok("opening the card", (c.device_get)(&mut device, 0))?;
            let mut name = [0 as c_char; 128];
            cuda_ok(
                "reading its name",
                (c.device_name)(name.as_mut_ptr(), 127, device),
            )?;
            cuda_ok("opening the card", (c.ctx_retain)(&mut ctx, device))?;
            driver.name = CStr::from_ptr(name.as_ptr()).to_string_lossy().into_owned();
            driver.device = device;
            cuda_ok("opening the card", (driver.cuda.ctx_set)(ctx))?;
        }
        Ok(driver)
    }

    /// Free memory in bytes.
    pub fn free(&self) -> Result<usize, String> {
        let (mut free, mut total) = (0, 0);
        // SAFETY: both pointers are to live locals.
        let code = unsafe { (self.cuda.mem_info)(&mut free, &mut total) };
        cuda_ok("reading free memory", code).map(|()| free)
    }

    pub fn sync(&self) -> Result<(), String> {
        // SAFETY: no arguments; the context is current on this thread.
        cuda_ok("waiting for the card", unsafe { (self.cuda.ctx_sync)() })
    }

    /// Room for `count` numbers on the card.
    pub fn alloc(&self, count: usize) -> Result<OnCard<'_>, String> {
        let mut at = 0;
        // SAFETY: `at` is a live local; `OnCard` frees it.
        let code = unsafe { (self.cuda.mem_alloc)(&mut at, count * SIZE) };
        cuda_ok("reserving memory", code).map(|()| OnCard { card: self, at })
    }

    /// A copy of `data` on the card.
    pub fn place<T: Copy>(&self, data: &[T]) -> Result<OnCard<'_>, String> {
        let bytes = size_of_val(data);
        let room = self.alloc(bytes.div_ceil(SIZE).max(1))?;
        // SAFETY: both sides hold `bytes` bytes; the call returns when the copy is done.
        let code = unsafe { (self.cuda.to_device_now)(room.at, data.as_ptr().cast(), bytes) };
        cuda_ok("copying to the card", code).map(|()| room)
    }

    /// Main memory that the card reads and writes by itself.
    pub fn pinned(&self, count: usize) -> Result<Pinned<'_>, String> {
        let mark = self.mark()?;
        let mut at = null_mut();
        // SAFETY: `at` is a live local; `Pinned` frees what was made. Zero bytes are valid numbers.
        unsafe {
            let code = (self.cuda.host_alloc)(&mut at, count * SIZE);
            cuda_ok("reserving main memory for transfers", code)?;
            at.cast::<u8>().write_bytes(0, count * SIZE);
        }
        Ok(Pinned {
            at: at.cast(),
            count,
            mark,
        })
    }

    pub fn mark(&self) -> Result<Mark<'_>, String> {
        let mut event = null_mut();
        // SAFETY: `event` is a live local; `Mark` frees it.
        let code = unsafe { (self.cuda.event_create)(&mut event, 0) };
        cuda_ok("making an event", code).map(|()| Mark { card: self, event })
    }

    /// Queue: start a kernel with `grid` blocks of `threads` threads.
    ///
    /// # Safety
    /// `arguments` point to values of the types that the kernel takes, in its order, and what it reads and
    /// writes lives until the card is done.
    pub unsafe fn launch(
        &self,
        kernel: Ptr,
        grid: [usize; 2],
        threads: usize,
        arguments: &mut [*const c_void],
    ) -> Result<(), String> {
        let [x, y] = grid.map(|v| v as c_uint);
        let list = arguments.as_mut_ptr();
        // SAFETY: the caller's promise; the driver copies the arguments before it returns.
        let code = unsafe {
            (self.cuda.launch)(
                kernel,
                x,
                y,
                1,
                threads as c_uint,
                1,
                1,
                0,
                STREAM,
                list,
                null_mut(),
            )
        };
        cuda_ok("starting work on the card", code)
    }
}

impl Deref for Card {
    type Target = Driver;
    fn deref(&self) -> &Driver {
        &self.driver
    }
}

impl Card {
    pub fn open(options: &Options) -> Result<Self, String> {
        let driver = Driver::open()?;
        let blas = open(folder(options), &["libcublas.so.13", "libcublas.so.12"])
            .map_err(|e| format!("NVIDIA's cuBLAS is missing, `benchmark setup` gets it ({e})"))?;
        let mut card = Self {
            blas: Blas::load(blas)?,
            handle: null_mut(),
            driver,
            speed: 0.0,
        };
        // SAFETY: the handle is a live field.
        blas_ok("starting cuBLAS", unsafe {
            (card.blas.create)(&mut card.handle)
        })?;
        card.speed = card.measure()?;
        Ok(card)
    }

    /// Speed of the product that does nearly all the work, on a small case.
    fn measure(&self) -> Result<f64, String> {
        let (n, width) = (4096, 256);
        let (a, b) = (self.alloc(n * width)?, self.alloc(n * width)?);
        let c = self.alloc(n * n)?;
        let mut best = f64::INFINITY;
        // the first one also loads the code
        for _ in 0..3 {
            let clock = Instant::now();
            self.product([n, n, width], (a.at, n), (b.at, width), (c.at, n))?;
            self.sync()?;
            best = best.min(clock.elapsed().as_secs_f64());
        }
        Ok(8.0 * (n * n * width) as f64 / best)
    }

    /// Seconds for `n` unknowns: the card at full speed, the matrix there and back, and the blocks that
    /// it has to wait for.
    pub fn predict(&self, n: usize) -> f64 {
        flops(n) / self.speed + 2.0 * (n * n * SIZE) as f64 / BUS + n as f64 * WAIT
    }

    /// C −= A·B, with C rows × columns and the third size between; each matrix with its column step.
    fn product(
        &self,
        [rows, columns, between]: [usize; 3],
        a: (Dev, usize),
        b: (Dev, usize),
        c: (Dev, usize),
    ) -> Result<(), String> {
        if rows == 0 || columns == 0 {
            return Ok(());
        }
        let (minus, one) = (Complex32::new(-1.0, 0.0), Complex32::new(1.0, 0.0));
        let i = |v: usize| v as c_int;
        // SAFETY: callers pass blocks inside live allocations; the scalars are read before the return.
        blas_ok("multiplying", unsafe {
            (self.blas.gemm)(
                self.handle,
                PLAIN,
                PLAIN,
                i(rows),
                i(columns),
                i(between),
                &minus,
                a.0,
                i(a.1),
                b.0,
                i(b.1),
                &one,
                c.0,
                i(c.1),
            )
        })
    }

    /// Queue: bring `columns` columns at `to` up to date with the block `l`.
    ///
    /// The columns have `n` rows; `l` holds rows `from..n` of `width` finished columns.
    fn update(&self, n: usize, l: &Block, to: Dev, columns: usize) -> Result<(), String> {
        let (rows, width) = (n - l.from, l.width);
        let below = rows - width;
        let fit = self.speed * SLICE / update_flops(below, width);
        let step = (fit as usize).max(64).next_multiple_of(64);
        let one = Complex32::new(1.0, 0.0);
        let mut at = 0;
        while at < columns {
            let count = step.min(columns - at);
            let u = to + ((at * n + l.from) * SIZE) as Dev;
            // SAFETY: the block and the columns lie inside live allocations.
            blas_ok("solving a triangle", unsafe {
                (self.blas.trsm)(
                    self.handle,
                    LEFT,
                    LOWER,
                    PLAIN,
                    UNIT,
                    width as c_int,
                    count as c_int,
                    &one,
                    l.at,
                    rows as c_int,
                    u,
                    n as c_int,
                )
            })?;
            let low = (l.at + (width * SIZE) as Dev, rows);
            let rest = (u + (width * SIZE) as Dev, n);
            self.product([below, count, width], low, (u, n), rest)?;
            at += count;
        }
        Ok(())
    }

    /// Queue: exchange rows in `columns` columns of `n` numbers at `to`.
    fn swap(
        &self,
        n: usize,
        swaps: &[u32],
        first: usize,
        to: Dev,
        columns: usize,
    ) -> Result<(), String> {
        for (i, &with) in swaps.iter().enumerate() {
            let (i, with) = (first + i, with as usize);
            if i != with {
                let row = |r: usize| to + (r * SIZE) as Dev;
                // SAFETY: both rows lie inside the columns.
                blas_ok("exchanging rows", unsafe {
                    (self.blas.swap)(
                        self.handle,
                        columns as c_int,
                        row(i),
                        n as c_int,
                        row(with),
                        n as c_int,
                    )
                })?;
            }
        }
        Ok(())
    }

    /// Factorise what `work` has not finished.
    ///
    /// On an error `work` holds its finished columns and the untouched rest.
    pub fn factor(&self, work: &mut Work, tuning: &Tuning, watch: &Watch) -> Result<Times, String> {
        let n = work.n;
        let wide = tuning.block.unwrap_or(block(n)).clamp(1, n);
        let buffers = [self.pinned(n * wide)?, self.pinned(n * wide)?];
        let l = self.alloc(n * wide)?;
        let free = self.free()?;
        let room = (free / 2).min(free.saturating_sub(SPARE));
        let room = tuning.memory.map_or(room, |limit| limit.min(room));
        let mut window = (room / (n * SIZE)).min(n);
        let device = loop {
            if window < (2 * wide).min(n) {
                return Err(format!(
                    "{} has only {:.1} GB free",
                    self.name,
                    self.free()? as f64 / 1e9
                ));
            }
            match self.alloc(n * window) {
                Ok(d) => break d,
                // free memory may lie in pieces
                Err(_) => window = window * 4 / 5,
            }
        };
        let mut times = Times {
            window,
            ..Times::default()
        };
        let mut run = Run {
            card: self,
            work,
            watch,
            buffers,
            l,
            device,
            wide,
            pending: 0.0,
            times: &mut times,
        };
        let mut result = Ok(());
        while result.is_ok() && run.work.done() < n {
            result = run.window(window);
        }
        // the buffers must not go before the card is done with them
        let end = self.sync();
        drop(run);
        result.and(end).map(|()| times)
    }
}

/// Columns the processor eliminates at a time. The time hardly depends on it (RTX 3060 and i7-11700K,
/// 25 000 unknowns: 8.54 s with 192 columns, 8.51 s with 256, 8.65 s with 384).
fn block(n: usize) -> usize {
    if n < 16_000 {
        192
    } else {
        256
    }
}

/// Where the time went, seconds of the calling thread.
#[derive(Clone, Copy, Debug, Default)]
pub struct Times {
    /// Columns on the card at a time.
    pub window: usize,
    pub load: f64,
    pub catch_up: f64,
    /// The processor eliminates.
    pub blocks: f64,
    /// The processor copies.
    pub copies: f64,
    /// The card gets its orders.
    pub queue: f64,
    /// The processor has nothing to do.
    pub wait: f64,
}

/// Finished columns on the card, rows `from..n`, packed.
struct Block {
    at: Dev,
    from: usize,
    width: usize,
}

struct Run<'a, 'b> {
    card: &'a Card,
    work: &'a mut Work,
    watch: &'a Watch<'b>,
    buffers: [Pinned<'a>; 2],
    l: OnCard<'a>,
    device: OnCard<'a>,
    wide: usize,
    /// Operations queued but not reported.
    pending: f64,
    times: &'a mut Times,
}

fn lap(clock: &mut Instant, into: &mut f64) {
    *into += clock.elapsed().as_secs_f64();
    *clock = Instant::now();
}

impl Run<'_, '_> {
    /// Finish the next `room` columns, or what is left.
    fn window(&mut self, room: usize) -> Result<(), String> {
        let (n, first) = (self.work.n, self.work.done());
        let end = (first + room).min(n);
        let mut clock = Instant::now();
        self.load(first, end)?;
        lap(&mut clock, &mut self.times.load);
        self.catch_up(first, end)?;
        lap(&mut clock, &mut self.times.catch_up);

        let place =
            |column: usize, device: &OnCard| device.at + ((column - first) * n * SIZE) as Dev;
        let mut width = self.wide.min(end - first);
        self.buffers[0].read(place(first, &self.device), n * width)?;
        loop {
            self.buffers[0].wait(self.watch.stop)?;
            self.watch.add(std::mem::take(&mut self.pending));
            lap(&mut clock, &mut self.times.wait);
            let from = self.work.done();
            let columns = from * n..(from + width) * n;
            copy(
                &mut self.work.a[columns.clone()],
                self.buffers[0].numbers(),
                n,
                0,
            );
            lap(&mut clock, &mut self.times.copies);
            self.work.block(width)?;
            lap(&mut clock, &mut self.times.blocks);
            self.watch
                .add(4.0 * (n - from) as f64 * (width as f64).powi(2));
            let next = from + width;
            if next == end {
                break;
            }
            self.watch.stop.check()?;
            let l = self.send(from, width, 1)?;
            lap(&mut clock, &mut self.times.copies);
            let swaps = &self.work.swaps[from..next];
            let (to, left) = (place(next, &self.device), end - next);
            self.card.swap(n, swaps, from, to, left)?;
            let ahead = self.wide.min(left);
            self.card.update(n, &l, to, ahead)?;
            self.buffers[0].read(to, n * ahead)?;
            self.card
                .update(n, &l, to + (ahead * n * SIZE) as Dev, left - ahead)?;
            self.pending = update_flops(n - next, width) * left as f64;
            width = ahead;
            lap(&mut clock, &mut self.times.queue);
        }
        self.work.settle();
        lap(&mut clock, &mut self.times.copies);
        Ok(())
    }

    /// Untouched columns to the card, with all row swaps so far.
    fn load(&mut self, first: usize, end: usize) -> Result<(), String> {
        let n = self.work.n;
        for (turn, from) in (first..end).step_by(self.wide).enumerate() {
            let to = (from + self.wide).min(end);
            let buffer = &mut self.buffers[turn % 2];
            buffer.wait(self.watch.stop)?;
            let part = &mut buffer.numbers()[..(to - from) * n];
            copy(part, &self.work.a[from * n..to * n], n, 0);
            swap_rows(part, n, &self.work.swaps, 0);
            buffer.write(
                self.device.at + ((from - first) * n * SIZE) as Dev,
                (to - from) * n,
            )?;
        }
        self.buffers
            .iter()
            .try_for_each(|b| b.wait(self.watch.stop))
    }

    /// Bring the loaded columns up to date with the finished ones, which come from main memory.
    fn catch_up(&mut self, first: usize, end: usize) -> Result<(), String> {
        let n = self.work.n;
        for (turn, from) in (0..first).step_by(self.wide).enumerate() {
            let width = self.wide.min(first - from);
            self.buffers[turn % 2].wait(self.watch.stop)?;
            let l = self.send(from, width, turn % 2)?;
            self.card.update(n, &l, self.device.at, end - first)?;
            self.watch
                .add(update_flops(n - from - width, width) * (end - first) as f64);
        }
        self.buffers
            .iter()
            .try_for_each(|b| b.wait(self.watch.stop))
    }

    /// Queue: rows `from..n` of finished columns to the card.
    fn send(&mut self, from: usize, width: usize, buffer: usize) -> Result<Block, String> {
        let n = self.work.n;
        let buffer = &mut self.buffers[buffer];
        let rows = n - from;
        let source = &self.work.a[from * n..(from + width) * n];
        copy(&mut buffer.numbers()[..rows * width], source, rows, from);
        buffer.write(self.l.at, rows * width)?;
        let at = self.l.at;
        Ok(Block { at, from, width })
    }
}

/// Copy columns; `to` has `rows` numbers in each, `from` has `skip` more at the start.
fn copy(to: &mut [Complex32], from: &[Complex32], rows: usize, skip: usize) {
    to.par_chunks_mut(rows)
        .zip(from.par_chunks(rows + skip))
        .with_min_len((1 << 16) / rows + 1)
        .for_each(|(to, from)| to.copy_from_slice(&from[skip..]));
}

pub(crate) struct OnCard<'a> {
    card: &'a Driver,
    pub at: Dev,
}
impl OnCard<'_> {
    /// Queue: set the first `count` numbers to zero. The caller has reserved that many.
    pub fn clear(&self, count: usize) -> Result<(), String> {
        // SAFETY: two words per number, and `alloc` reserved them.
        let code = unsafe { (self.card.cuda.set)(self.at, 0, 2 * count, STREAM) };
        cuda_ok("clearing memory on the card", code)
    }
    /// Copy the start of this memory into `to`, after all work queued so far.
    pub fn read<T: Copy>(&self, to: &mut [T]) -> Result<(), String> {
        let bytes = size_of_val(to);
        self.card.sync()?;
        // SAFETY: the caller reads what it has reserved; the call returns when the copy is done.
        let code = unsafe { (self.card.cuda.to_host_now)(to.as_mut_ptr().cast(), self.at, bytes) };
        cuda_ok("copying from the card", code)
    }
}
impl Drop for OnCard<'_> {
    fn drop(&mut self) {
        // SAFETY: allocated by `alloc`, freed once.
        unsafe { (self.card.cuda.mem_free)(self.at) };
    }
}

/// A place in the card's queue.
pub(crate) struct Mark<'a> {
    card: &'a Driver,
    event: Ptr,
}
impl Mark<'_> {
    /// Here, behind all that is queued.
    pub fn set(&self) -> Result<(), String> {
        // SAFETY: the event is live.
        let code = unsafe { (self.card.cuda.event_record)(self.event, STREAM) };
        cuda_ok("marking a place in the queue", code)
    }
    /// Until the card has passed it, or stopped.
    pub fn wait(&self, stop: &Stop) -> Result<(), String> {
        loop {
            // SAFETY: the event is live; one that was never set counts as passed.
            match unsafe { (self.card.cuda.event_query)(self.event) } {
                NOT_READY => {
                    stop.check()?;
                    std::thread::sleep(Duration::from_micros(50));
                }
                code => return cuda_ok("working", code),
            }
        }
    }
}
impl Drop for Mark<'_> {
    fn drop(&mut self) {
        // SAFETY: made by `mark`, freed once.
        unsafe { (self.card.cuda.event_destroy)(self.event) };
    }
}

/// A buffer for transfers, and the mark behind the last one.
pub(crate) struct Pinned<'a> {
    at: *mut Complex32,
    count: usize,
    mark: Mark<'a>,
}
impl Pinned<'_> {
    /// Only while no transfer runs, see `wait`.
    pub fn numbers(&mut self) -> &mut [Complex32] {
        // SAFETY: `count` numbers were reserved and set to zero; `self` is borrowed for as long.
        unsafe { std::slice::from_raw_parts_mut(self.at, self.count) }
    }
    /// Queue a copy to the card.
    fn write(&self, to: Dev, count: usize) -> Result<(), String> {
        assert!(count <= self.count);
        // SAFETY: both sides hold `count` numbers and outlive the transfer (`Card::factor` syncs).
        let code =
            unsafe { (self.mark.card.cuda.to_device)(to, self.at.cast(), count * SIZE, STREAM) };
        cuda_ok("copying to the card", code)?;
        self.mark.set()
    }
    /// Queue a copy from the card.
    pub fn read(&self, from: Dev, count: usize) -> Result<(), String> {
        assert!(count <= self.count);
        // SAFETY: as in `write`; `fill::matrix` syncs too.
        let code =
            unsafe { (self.mark.card.cuda.to_host)(self.at.cast(), from, count * SIZE, STREAM) };
        cuda_ok("copying from the card", code)?;
        self.mark.set()
    }
    /// Until the last transfer is over, or stopped.
    pub fn wait(&self, stop: &Stop) -> Result<(), String> {
        self.mark.wait(stop)
    }
}
impl Drop for Pinned<'_> {
    fn drop(&mut self) {
        // SAFETY: made by `pinned`, freed once.
        unsafe { (self.mark.card.cuda.host_free)(self.at.cast()) };
    }
}

impl Drop for Card {
    fn drop(&mut self) {
        if !self.handle.is_null() {
            // SAFETY: made once in `open`; the context goes later, with the driver.
            unsafe { (self.blas.destroy)(self.handle) };
        }
    }
}

impl Drop for Driver {
    fn drop(&mut self) {
        if self.device >= 0 {
            // SAFETY: retained once in `open`, and still current on this thread.
            unsafe {
                (self.cuda.ctx_set)(null_mut());
                (self.cuda.ctx_release)(self.device);
            }
        }
    }
}

/// A small flat piece of a surface that sends sound, with a six-point rule for the integral over it.
#[derive(Clone, Copy, Debug)]
pub struct Patch {
    pub centre: [f64; 3],
    /// Points closer than this to the centre get nothing from this patch: the rule is not good there.
    pub skip: f64,
    pub normal: [f64; 3],
    pub at: [[f64; 3]; 6],
    /// Weight times area of each point, m².
    pub share: [f64; 6],
    /// Pressure at each point, times `share`/4π.
    pub double: [Complex32; 6],
    /// Its slope ∂p/∂n at each point, times `share`/4π.
    pub single: [Complex32; 6],
}

/// Points times patches from which [`waves`] beats the processor: opening the card takes 0.15 s, in which
/// 16 threads do about this many (i7-11700K; 100 000 points and 21 584 patches: 0.40 s against 29 s).
pub const WAVES_FROM: usize = 10_000_000;

/// Σ (double·∂/∂n − single)·e^(−jkr)/r over all patches at each of `points`, on the card, in single
/// precision. Second, the solid angle of the same patches, −4π in all inside a closed surface.
///
/// The caller adds the patches that were skipped. An error (no card, no libraries, out of memory) means
/// that nothing was computed.
pub fn waves(
    options: &Options,
    k: f64,
    patches: &[Patch],
    points: &[[f64; 3]],
    stop: &Stop,
) -> Result<Vec<(Complex64, f64)>, String> {
    /// Seconds per piece, so that the desktop stays smooth.
    const PIECE: f64 = 0.02;
    /// Points at a time.
    const TOGETHER: usize = 1 << 16;
    let code = compile(options, KERNEL)?;
    stop.check()?;
    let driver = Driver::open()?;
    let four = |v: [f64; 3], w: f64| [v[0] as f32, v[1] as f32, v[2] as f32, w as f32];
    let mut data: Vec<[f32; 4]> = Vec::with_capacity(patches.len() * 14);
    for p in patches {
        data.push(four(p.centre, p.skip * p.skip));
        data.push(four(p.normal, 0.0));
        data.extend((0..6).map(|q| four(p.at[q], p.share[q])));
        data.extend((0..6).map(|q| {
            let (d, s) = (p.double[q], p.single[q]);
            [d.re, d.im, s.re, s.im]
        }));
    }
    let places: Vec<_> = points.iter().map(|&x| four(x, 0.0)).collect();
    let mut out = vec![[0.0f64; 4]; points.len()];
    if points.is_empty() || patches.is_empty() {
        return Ok(vec![Default::default(); points.len()]);
    }
    let sources = driver.place(&data)?;
    let targets = driver.place(&places)?;
    let sums = driver.place(&out)?;
    let module = Module::load(&driver, code)?;
    let kernel = module.kernel(c"waves")?;
    let k = k as f32;
    // all cores of a card get points, so a piece is short by its number of patches
    let mut piece = 256;
    for from in (0..points.len()).step_by(TOGETHER) {
        let now = TOGETHER.min(points.len() - from);
        let (at, to) = (targets.at + 16 * from as Dev, sums.at + 32 * from as Dev);
        let mut first = 0;
        while first < patches.len() {
            stop.check()?;
            let clock = Instant::now();
            let part = piece.min(patches.len() - first);
            let source = sources.at + (14 * 16 * first) as Dev;
            let (count, size) = (part as c_int, now as c_int);
            let mut arguments: [*const c_void; 6] = [
                (&raw const source).cast(),
                (&raw const count).cast(),
                (&raw const at).cast(),
                (&raw const size).cast(),
                (&raw const k).cast(),
                (&raw const to).cast(),
            ];
            // SAFETY: the kernel's parameters in their order; the memory outlives `sync`.
            unsafe { driver.launch(kernel, [now.div_ceil(128), 1], 128, &mut arguments)? };
            driver.sync()?;
            first += part;
            let fit = PIECE / clock.elapsed().as_secs_f64().max(1e-6) * part as f64;
            piece = (fit as usize).clamp(64, 4 * part.max(64));
        }
    }
    sums.read(&mut out)?;
    Ok(out
        .iter()
        .map(|&[re, im, angle, _]| (Complex64::new(re, im), angle))
        .collect())
}

/// One thread per point. Sums over a patch in single precision, over all of them in double.
const KERNEL: &CStr = cr#"
extern "C" __global__ void waves(const float4* patches, int count, const float4* points, int size,
                                 float k, double4* out) {
  int i = blockIdx.x * blockDim.x + threadIdx.x;
  if (i >= size) return;
  float4 x = points[i];
  double re = 0, im = 0, angle = 0;
  for (int p = 0; p < count; p++) {
    const float4* a = patches + 14 * p;
    float4 c = a[0], n = a[1];
    float dx = x.x - c.x, dy = x.y - c.y, dz = x.z - c.z;
    if (dx * dx + dy * dy + dz * dz < c.w) continue;
    float sr = 0, si = 0, sa = 0;
    for (int q = 0; q < 6; q++) {
      float4 y = a[2 + q], s = a[8 + q];
      dx = x.x - y.x; dy = x.y - y.y; dz = x.z - y.z;
      float r2 = dx * dx + dy * dy + dz * dz;
      float inverse = rsqrtf(r2), kr = k * r2 * inverse;
      float slope = (dx * n.x + dy * n.y + dz * n.z) * inverse * inverse;
      // (double * slope * (1 + jkr) - single) * exp(-jkr) / r
      float ar = slope * (s.x - s.y * kr) - s.z, ai = slope * (s.y + s.x * kr) - s.w;
      float sn, cs;
      sincosf(kr, &sn, &cs);
      sr += (ar * cs + ai * sn) * inverse;
      si += (ai * cs - ar * sn) * inverse;
      sa += y.w * slope * inverse;
    }
    re += sr; im += si; angle += sa;
  }
  out[i].x += re; out[i].y += im; out[i].z += angle;
}
"#;

/// A program for any card that CUDA 13 knows, compiled once per run of ours.
pub(crate) fn compile(options: &Options, source: &'static CStr) -> Result<&'static CStr, String> {
    static DONE: Mutex<Vec<(&CStr, &CStr)>> = Mutex::new(Vec::new());
    let mut done = DONE.lock().unwrap_or_else(|e| e.into_inner());
    if let Some((_, code)) = done.iter().find(|(s, _)| *s == source) {
        return Ok(code);
    }
    let library = open(folder(options), &["libnvrtc.so.13", "libnvrtc.so.12"])
        .map_err(|e| format!("NVIDIA's compiler is missing, `benchmark setup` gets it ({e})"))?;
    let rtc = Compiler::load(library)?;
    let mut program = null_mut();
    // SAFETY: strings end in zero, sizes come from the library itself.
    let made = unsafe {
        let start = (rtc.create)(
            &mut program,
            source.as_ptr(),
            c"card.cu".as_ptr(),
            0,
            null(),
            null(),
        );
        if start != 0 {
            return Err(format!("starting NVIDIA's compiler: error {start}"));
        }
        let words = [
            c"--gpu-architecture=compute_75".as_ptr(),
            c"-ftz=true".as_ptr(),
        ];
        let compiled = (rtc.compile)(program, words.len() as c_int, words.as_ptr());
        let mut size = 0;
        let mut text = Vec::new();
        if compiled == 0 && (rtc.ptx_size)(program, &mut size) == 0 {
            text.resize(size, 0u8);
            (rtc.ptx)(program, text.as_mut_ptr().cast());
        } else if (rtc.log_size)(program, &mut size) == 0 {
            text.resize(size, 0u8);
            (rtc.log)(program, text.as_mut_ptr().cast());
        }
        (rtc.destroy)(&mut program);
        let text = CStr::from_bytes_until_nul(&text).unwrap_or(c"").to_owned();
        if compiled == 0 && !text.is_empty() {
            Ok(text)
        } else {
            let log = text
                .to_string_lossy()
                .split_whitespace()
                .collect::<Vec<_>>()
                .join(" ");
            Err(format!(
                "compiling for the card failed (error {compiled}): {log}"
            ))
        }
    }?;
    let made: &'static CStr = Box::leak(made.into_boxed_c_str());
    done.push((source, made));
    Ok(made)
}

pub(crate) struct Module<'a> {
    driver: &'a Driver,
    module: Ptr,
}
impl<'a> Module<'a> {
    pub fn load(driver: &'a Driver, code: &CStr) -> Result<Self, String> {
        let mut module = null_mut();
        // SAFETY: `code` is text that ends in zero; the pointer is to a live local.
        let loaded = unsafe { (driver.cuda.module_load)(&mut module, code.as_ptr().cast()) };
        cuda_ok("loading the kernel", loaded).map(|()| Self { driver, module })
    }
    /// Valid as long as the module.
    pub fn kernel(&self, name: &CStr) -> Result<Ptr, String> {
        let mut found = null_mut();
        // SAFETY: the module is loaded, `name` ends in zero, the pointer is to a live local.
        let code =
            unsafe { (self.driver.cuda.module_function)(&mut found, self.module, name.as_ptr()) };
        cuda_ok("finding the kernel", code).map(|()| found)
    }
}
impl Drop for Module<'_> {
    fn drop(&mut self) {
        // SAFETY: loaded once; nothing runs any more.
        unsafe { (self.driver.cuda.module_unload)(self.module) };
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::dense::Dense;
    use crate::{Method, Stop};

    /// With a card it must be right, without one it must say so in one line.
    #[test]
    fn the_card_works_or_says_why() {
        let n = 500;
        let column =
            |j: usize| (0..n).map(move |i| ((i * 37 + j * 101) % 997) as f32 / 997.0 - 0.5);
        let mut a: Vec<_> = (0..n)
            .flat_map(column)
            .map(|x| Complex32::new(x, x * x))
            .collect();
        (0..n).for_each(|i| a[i * n + (i * 7 + 3) % n].re += 30.0);
        let run = |method, libs| {
            let matrix = Dense { n, a: a.clone() };
            matrix.factor(&Options { method, libs }, &|_| (), &Stop::default())
        };
        let mut right = vec![Complex32::new(1.0, -1.0); n];
        run(Method::Processor, None).unwrap().solve(&mut right, 1);
        match run(Method::Card, None) {
            Ok(f) => {
                assert!(f.on_card());
                let mut x = vec![Complex32::new(1.0, -1.0); n];
                f.solve(&mut x, 1);
                let off = x
                    .iter()
                    .zip(&right)
                    .map(|(a, b)| (a - b).norm())
                    .fold(0.0, f32::max);
                assert!(off < 1e-4, "{off}");
            }
            Err(why) => assert!(why.len() > 20 && !why.contains('\n'), "{why}"),
        }
        let why = run(Method::Card, Some("/no/such/folder".into()))
            .err()
            .unwrap();
        assert!(why.contains("NVIDIA") && !why.contains('\n'), "{why}");
    }

    /// One patch against the formula in double precision, near enough for the slope to matter.
    #[test]
    fn waves_are_right_or_say_why() {
        let k = 732.0;
        let patch = Patch {
            centre: [0.0; 3],
            skip: 0.004,
            normal: [0.0, 0.0, 1.0],
            at: std::array::from_fn(|q| [1e-4 * q as f64, -2e-4 * q as f64, 0.0]),
            share: [1e-8; 6],
            double: std::array::from_fn(|q| Complex32::new(1.0, q as f32)),
            single: std::array::from_fn(|q| Complex32::new(q as f32, -50.0)),
        };
        let points = [[0.01, 0.0, 0.005], [-0.1, 0.05, -0.03], [0.001, 0.0, 0.003]];
        let found = match waves(&Options::default(), k, &[patch], &points, &Stop::default()) {
            Ok(found) => found,
            Err(why) => return assert!(why.len() > 20 && !why.contains('\n'), "{why}"),
        };
        for (x, found) in points[..2].iter().zip(&found) {
            let mut right = Complex64::default();
            for q in 0..6 {
                let d = [0, 1, 2].map(|i| x[i] - patch.at[q][i]);
                let r = d.iter().map(|d| d * d).sum::<f64>().sqrt();
                let wide = |z: Complex32| Complex64::new(z.re.into(), z.im.into());
                let slope = d[2] / (r * r) * Complex64::new(1.0, k * r);
                let wave = Complex64::from_polar(1.0 / r, -k * r);
                right += wave * (wide(patch.double[q]) * slope - wide(patch.single[q]));
            }
            assert!(
                (found.0 - right).norm() < 1e-5 * right.norm(),
                "{} {right}",
                found.0
            );
            assert!(found.1.signum() == x[2].signum());
        }
        // the last point is nearer than `skip`
        assert_eq!(found[2], (Complex64::default(), 0.0));
    }
}
