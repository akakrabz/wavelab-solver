//! The graphics card, through libraries loaded while the program runs.
//!
//! Nothing here is needed to build or start the program: no CUDA toolkit, no NVIDIA card. The driver
//! provides `libcuda`; cuBLAS and cuDSS come from the folder in [`Options::libs`](crate::Options) or the
//! system. Signatures and constants follow cuda.h (13.5), cublas_v2.h (13.11) and cudss.h (1.0).

use crate::fem::Matrix;
use libloading::Library;
use std::ffi::{c_char, c_int, c_uint, c_void, CStr};
use std::path::Path;
use std::ptr::{null, null_mut};
use std::sync::atomic::AtomicI32;
use std::time::Instant;

type Ptr = *mut c_void;
type Dev = u64; // CUdeviceptr

pub const REAL32: c_int = 0; // CUDA_R_32F
pub const REAL64: c_int = 1; // CUDA_R_64F
pub const INT32: c_int = 10; // CUDA_R_32I

pub const DATA_INFO: c_int = 0;
pub const DATA_LU_NNZ: c_int = 1;
pub const DATA_NPIVOTS: c_int = 2;
pub const DATA_MEMORY_ESTIMATES: c_int = 13;
pub const DATA_USER_HOST_INTERRUPT: c_int = 23;
pub const DATA_FLOPS: c_int = 26;
pub const PHASE_ANALYSIS: c_int = 3;
pub const PHASE_FACTORIZATION: c_int = 4;
pub const PHASE_REFACTORIZATION: c_int = 8;
pub const PHASE_SOLVE: c_int = 1008;
pub const MTYPE_SYMMETRIC: c_int = 1;
pub const MVIEW_UPPER: c_int = 2;
pub const BASE_ZERO: c_int = 0;
pub const LAYOUT_COL_MAJOR: c_int = 0;

/// Loads each named function once and keeps the plain pointer; the library stays open beside them.
macro_rules! api {
    ($(#[$doc:meta])* $name:ident { $($field:ident = $symbol:literal : fn($($arg:ty),*);)* }) => {
        $(#[$doc])*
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
    driver_version = b"cuDriverGetVersion\0": fn(*mut c_int);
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
    to_device = b"cuMemcpyHtoD_v2\0": fn(Dev, *const c_void, usize);
    to_host = b"cuMemcpyDtoH_v2\0": fn(*mut c_void, Dev, usize);
    on_device = b"cuMemcpyDtoD_v2\0": fn(Dev, Dev, usize);
});

api!(Blas {
    create = b"cublasCreate_v2\0": fn(*mut Ptr);
    destroy = b"cublasDestroy_v2\0": fn(Ptr);
    sgemm = b"cublasSgemm_v2\0": fn(Ptr, c_int, c_int, c_int, c_int, c_int, *const f32, Dev, c_int, Dev, c_int, *const f32, Dev, c_int);
    dgemm = b"cublasDgemm_v2\0": fn(Ptr, c_int, c_int, c_int, c_int, c_int, *const f64, Dev, c_int, Dev, c_int, *const f64, Dev, c_int);
});

api!(Dss {
    property = b"cudssGetProperty\0": fn(c_int, *mut c_int);
    create = b"cudssCreate\0": fn(*mut Ptr);
    destroy = b"cudssDestroy\0": fn(Ptr);
    config_create = b"cudssConfigCreate\0": fn(*mut Ptr);
    config_destroy = b"cudssConfigDestroy\0": fn(Ptr);
    data_create = b"cudssDataCreate\0": fn(Ptr, *mut Ptr);
    data_destroy = b"cudssDataDestroy\0": fn(Ptr, Ptr);
    data_set = b"cudssDataSet\0": fn(Ptr, Ptr, c_int, *const c_void, usize);
    data_get = b"cudssDataGet\0": fn(Ptr, Ptr, c_int, *mut c_void, usize, *mut usize);
    matrix_dense = b"cudssMatrixCreateDn\0": fn(*mut Ptr, i64, i64, i64, Dev, c_int, c_int);
    matrix_csr = b"cudssMatrixCreateCsr\0": fn(*mut Ptr, i64, i64, i64, Dev, Dev, Dev, Dev, c_int, c_int, c_int, c_int, c_int, c_int);
    matrix_destroy = b"cudssMatrixDestroy\0": fn(Ptr);
    execute = b"cudssExecute\0": fn(Ptr, c_int, Ptr, Ptr, Ptr, Ptr, Ptr);
});

fn cuda_ok(what: &str, code: c_int) -> Result<(), String> {
    match code {
        0 => Ok(()),
        2 => Err(format!("{what}: the card ran out of memory")),
        c => Err(format!("{what}: CUDA error {c}")),
    }
}
fn dss_ok(what: &str, code: c_int) -> Result<(), String> {
    let why = match code {
        0 => return Ok(()),
        1 => "not initialised",
        2 => "not enough memory",
        3 => "invalid value",
        4 => "not supported",
        5 => "execution failed",
        6 => "internal error",
        7 => "refinement did not converge",
        _ => "unknown error",
    };
    Err(format!("cuDSS {what}: {why} (status {code})"))
}

fn open(dir: Option<&Path>, names: &[&str]) -> Result<Library, String> {
    let mut last = String::new();
    for name in names {
        let path = dir.map_or_else(|| (*name).into(), |d| d.join(name));
        // SAFETY: loading NVIDIA's own libraries; their start-up code is what any CUDA program runs.
        match unsafe { Library::new(&path) } {
            Ok(lib) => return Ok(lib),
            Err(e) => last = e.to_string(),
        }
    }
    Err(format!("could not load {}: {last}", names[0]))
}

pub struct Gpu {
    cuda: Cuda,
    blas: Blas,
    dss: Dss,
    device: c_int,
    pub name: String,
    pub cuda_version: String,
    pub cudss_version: String,
    pub memory_total: usize,
}

impl Gpu {
    pub fn open(libs: Option<&Path>) -> Result<Self, String> {
        let cuda = Cuda::load(
            open(None, &["libcuda.so.1"]).map_err(|e| format!("no NVIDIA driver found ({e})"))?,
        )?;
        let blas = Blas::load(open(libs, &["libcublas.so.13", "libcublas.so.12"])?)?;
        let dss = Dss::load(open(libs, &["libcudss.so.1"])?)?;
        // SAFETY: every pointer is to a live local of the type the call writes.
        unsafe {
            cuda_ok("starting the driver", (cuda.init)(0))?;
            let (mut count, mut device, mut version, mut ctx) = (0, 0, 0, null_mut());
            cuda_ok("looking for a card", (cuda.device_count)(&mut count))?;
            if count == 0 {
                return Err("the driver found no NVIDIA card".into());
            }
            let mut v = [0 as c_int; 3];
            for (i, v) in v.iter_mut().enumerate() {
                dss_ok("version", (dss.property)(i as c_int, v))?;
            }
            if v[0] != 1 {
                return Err(format!(
                    "this program needs cuDSS 1.x, but found {}.{}.{}",
                    v[0], v[1], v[2]
                ));
            }
            cuda_ok("opening the card", (cuda.device_get)(&mut device, 0))?;
            let mut name = [0 as c_char; 128];
            cuda_ok(
                "reading the card's name",
                (cuda.device_name)(name.as_mut_ptr(), 127, device),
            )?;
            cuda_ok(
                "reading the driver version",
                (cuda.driver_version)(&mut version),
            )?;
            cuda_ok("opening the card", (cuda.ctx_retain)(&mut ctx, device))?;
            let mut gpu = Self {
                cuda,
                blas,
                dss,
                device,
                name: CStr::from_ptr(name.as_ptr()).to_string_lossy().into_owned(),
                cuda_version: format!("{}.{}", version / 1000, version % 1000 / 10),
                cudss_version: format!("{}.{}.{}", v[0], v[1], v[2]),
                memory_total: 0,
            };
            cuda_ok("opening the card", (gpu.cuda.ctx_set)(ctx))?;
            gpu.memory_total = gpu.memory()?.1;
            Ok(gpu)
        }
    }

    /// Free and total memory in bytes. The desktop uses some of it too.
    pub fn memory(&self) -> Result<(usize, usize), String> {
        let (mut free, mut total) = (0, 0);
        // SAFETY: both pointers are to live locals.
        cuda_ok("reading free memory", unsafe {
            (self.cuda.mem_info)(&mut free, &mut total)
        })?;
        Ok((free, total))
    }

    fn sync(&self) -> Result<(), String> {
        // SAFETY: no arguments; the context is current on this thread.
        cuda_ok("waiting for the card", unsafe { (self.cuda.ctx_sync)() })
    }

    fn alloc(&self, bytes: usize) -> Result<Buffer<'_>, String> {
        let mut ptr = 0;
        // SAFETY: `ptr` is a live local; the buffer frees it.
        cuda_ok("reserving memory", unsafe {
            (self.cuda.mem_alloc)(&mut ptr, bytes)
        })?;
        Ok(Buffer {
            gpu: self,
            ptr,
            bytes,
        })
    }

    fn upload<T: Copy>(&self, data: &[T]) -> Result<Buffer<'_>, String> {
        let buffer = self.alloc(std::mem::size_of_val(data))?;
        // SAFETY: both sides hold exactly `bytes` bytes.
        cuda_ok("copying to the card", unsafe {
            (self.cuda.to_device)(buffer.ptr, data.as_ptr().cast(), buffer.bytes)
        })?;
        Ok(buffer)
    }

    /// Seconds for `f` and everything it started on the card.
    fn time(&self, f: impl FnOnce() -> Result<(), String>) -> Result<f64, String> {
        self.sync()?;
        let clock = Instant::now();
        f()?;
        self.sync()?;
        Ok(clock.elapsed().as_secs_f64())
    }

    /// Billions of operations per second when multiplying full matrices, single and double precision.
    pub fn multiply_speed(&self) -> Result<(f64, f64), String> {
        let mut handle = null_mut();
        // SAFETY: `handle` is a live local.
        blas_ok(unsafe { (self.blas.create)(&mut handle) })?;
        let result = (|| {
            // single precision is fast enough to need the larger matrix
            let (n, m) = (4096usize, 2048usize);
            let (a, c) = (self.upload(&vec![0.5f32; n * n])?, self.alloc(4 * n * n)?);
            let k = n as c_int;
            // SAFETY: a and c hold n x n floats; the scalars live through the call.
            let single = self.best(20, || {
                blas_ok(unsafe {
                    (self.blas.sgemm)(
                        handle, 0, 0, k, k, k, &1.0, a.ptr, k, a.ptr, k, &0.0, c.ptr, k,
                    )
                })
            })?;
            let (a, c) = (self.upload(&vec![0.5f64; m * m])?, self.alloc(8 * m * m)?);
            let k = m as c_int;
            // SAFETY: as above, with m x m doubles.
            let double = self.best(4, || {
                blas_ok(unsafe {
                    (self.blas.dgemm)(
                        handle, 0, 0, k, k, k, &1.0, a.ptr, k, a.ptr, k, &0.0, c.ptr, k,
                    )
                })
            })?;
            let speed = |n: usize, t: f64| 2.0 * (n as f64).powi(3) / t / 1e9;
            Ok((speed(n, single), speed(m, double)))
        })();
        // SAFETY: created above, destroyed once.
        unsafe { (self.blas.destroy)(handle) };
        result
    }

    /// Billions of bytes per second read and written inside the card's memory.
    pub fn memory_speed(&self) -> Result<f64, String> {
        let bytes = 256 << 20;
        let (a, b) = (self.alloc(bytes)?, self.alloc(bytes)?);
        // SAFETY: both buffers hold `bytes` bytes.
        let t = self.best(20, || {
            cuda_ok("copying", unsafe {
                (self.cuda.on_device)(b.ptr, a.ptr, bytes)
            })
        })?;
        Ok(2.0 * bytes as f64 / t / 1e9)
    }

    /// Fastest of `times` runs, after one that warms up.
    fn best(&self, times: usize, f: impl Fn() -> Result<(), String>) -> Result<f64, String> {
        self.time(&f)?;
        (0..times).try_fold(f64::INFINITY, |t, _| Ok(t.min(self.time(&f)?)))
    }

    /// Replace what a buffer holds.
    fn write<T: Copy>(&self, buffer: &Buffer, data: &[T]) -> Result<(), String> {
        assert_eq!(buffer.bytes, std::mem::size_of_val(data));
        // SAFETY: both sides hold exactly `bytes` bytes.
        cuda_ok("copying to the card", unsafe {
            (self.cuda.to_device)(buffer.ptr, data.as_ptr().cast(), buffer.bytes)
        })
    }

    fn read<T: Real>(&self, buffer: &Buffer) -> Result<Vec<T>, String> {
        let mut out = vec![T::default(); buffer.bytes / std::mem::size_of::<T>()];
        // SAFETY: `out` holds `bytes` bytes, and any bit pattern is a valid number.
        cuda_ok("copying from the card", unsafe {
            (self.cuda.to_host)(out.as_mut_ptr().cast(), buffer.ptr, buffer.bytes)
        })?;
        Ok(out)
    }

    /// Factor and solve one matrix with cuDSS in the precision of `T`. The answer is repaired in double
    /// precision afterwards, up to `repairs` times; that part is not timed.
    /// Setting `stop` to 1 from another thread ends the call early.
    pub fn solve<T: Real>(
        &self,
        a: &Matrix,
        b: &[f64],
        solves: usize,
        repairs: usize,
        reserve: usize,
        stop: &AtomicI32,
    ) -> Result<GpuRun, Failure> {
        let n = a.n as i64;
        let row = self.upload(&a.row_ptr)?;
        let col = self.upload(&a.col_idx)?;
        let val = self.upload(&T::from_doubles(&a.values))?;
        let rhs = self.upload(&T::from_doubles(b))?;
        let sol = self.alloc(rhs.bytes)?;
        let mut s = Session {
            gpu: self,
            handle: null_mut(),
            config: null_mut(),
            data: null_mut(),
            a: null_mut(),
            x: null_mut(),
            b: null_mut(),
        };
        let d = &self.dss;
        // SAFETY: handles are created before use and destroyed by `Session`; the device buffers above and
        // `stop` outlive it (dropped after it, or borrowed for longer); sizes match the types in cudss.h.
        unsafe {
            dss_ok("start", (d.create)(&mut s.handle))?;
            dss_ok("start", (d.config_create)(&mut s.config))?;
            dss_ok("start", (d.data_create)(s.handle, &mut s.data))?;
            dss_ok(
                "matrix",
                (d.matrix_csr)(
                    &mut s.a,
                    n,
                    n,
                    a.values.len() as i64,
                    row.ptr,
                    0,
                    col.ptr,
                    val.ptr,
                    INT32,
                    INT32,
                    T::CUDA,
                    MTYPE_SYMMETRIC,
                    MVIEW_UPPER,
                    BASE_ZERO,
                ),
            )?;
            dss_ok(
                "vector",
                (d.matrix_dense)(&mut s.x, n, 1, n, sol.ptr, T::CUDA, LAYOUT_COL_MAJOR),
            )?;
            dss_ok(
                "vector",
                (d.matrix_dense)(&mut s.b, n, 1, n, rhs.ptr, T::CUDA, LAYOUT_COL_MAJOR),
            )?;
            let flag: *const c_void = stop.as_ptr().cast_const().cast();
            dss_ok(
                "stop button",
                (d.data_set)(s.handle, s.data, DATA_USER_HOST_INTERRUPT, flag, 4),
            )?;
        }
        let analysis_s = self.time(|| s.run("analysis", PHASE_ANALYSIS))?;

        // Ask before filling the card: the desktop needs memory too.
        let mut estimate = [0i64; 16];
        s.get(DATA_MEMORY_ESTIMATES, &mut estimate)?;
        let (free, need) = (self.memory()?.0, estimate[1].max(0) as usize);
        if need + reserve > free {
            return Err(Failure::TooBig { need, free });
        }
        // The first factorisation also compiles kernels and reserves memory. A frequency sweep pays
        // that once, so time the ones after it.
        s.run("factorisation", PHASE_FACTORIZATION)?;
        s.check()?;
        let mut factor_s = f64::INFINITY;
        for _ in 0..2 {
            factor_s = factor_s.min(self.time(|| s.run("factorisation", PHASE_REFACTORIZATION))?);
        }
        s.check()?;
        s.run("solve", PHASE_SOLVE)?;
        let solve_s = self.time(|| (0..solves).try_for_each(|_| s.run("solve", PHASE_SOLVE)))?
            / solves as f64;
        s.check()?;

        let (mut entries, mut flops, mut pivots) = ([0i64], [0i64], [0i32]);
        s.get(DATA_LU_NNZ, &mut entries)?;
        s.get(DATA_FLOPS, &mut flops)?;
        s.get(DATA_NPIVOTS, &mut pivots)?;

        let mut x: Vec<f64> = self.read::<T>(&sol)?.into_iter().map(Into::into).collect();
        for _ in 0..repairs {
            let r: Vec<f64> = a.mul(&x).iter().zip(b).map(|(ax, b)| b - ax).collect();
            self.write(&rhs, &T::from_doubles(&r))?;
            s.run("solve", PHASE_SOLVE)?;
            s.check()?;
            x.iter_mut()
                .zip(self.read::<T>(&sol)?)
                .for_each(|(x, d)| *x += d.into());
        }
        Ok(GpuRun {
            analysis_s,
            factor_s,
            solve_s,
            residual: a.residual(&x, b),
            factor_entries: entries[0] as f64,
            flops: flops[0] as f64,
            peak_bytes: need,
            perturbed_pivots: pivots[0].max(0) as usize,
        })
    }
}

/// A number type that cuDSS can factor in.
pub trait Real: Copy + Default + Into<f64> {
    const CUDA: c_int;
    fn from_doubles(v: &[f64]) -> Vec<Self>;
}
impl Real for f64 {
    const CUDA: c_int = REAL64;
    fn from_doubles(v: &[f64]) -> Vec<Self> {
        v.to_vec()
    }
}
impl Real for f32 {
    const CUDA: c_int = REAL32;
    fn from_doubles(v: &[f64]) -> Vec<Self> {
        v.iter().map(|&v| v as f32).collect()
    }
}

impl Drop for Gpu {
    fn drop(&mut self) {
        // SAFETY: retained once in `open`.
        unsafe { (self.cuda.ctx_release)(self.device) };
    }
}

fn blas_ok(code: c_int) -> Result<(), String> {
    if code == 0 {
        Ok(())
    } else {
        Err(format!("cuBLAS error {code}"))
    }
}

pub enum Failure {
    TooBig { need: usize, free: usize },
    Other(String),
}
impl From<String> for Failure {
    fn from(s: String) -> Self {
        Self::Other(s)
    }
}

pub struct GpuRun {
    pub analysis_s: f64,
    pub factor_s: f64,
    pub solve_s: f64,
    pub residual: f64,
    pub factor_entries: f64,
    pub flops: f64,
    pub peak_bytes: usize,
    pub perturbed_pivots: usize,
}

struct Buffer<'a> {
    gpu: &'a Gpu,
    ptr: Dev,
    bytes: usize,
}
impl Drop for Buffer<'_> {
    fn drop(&mut self) {
        // SAFETY: allocated by `alloc`, freed once.
        unsafe { (self.gpu.cuda.mem_free)(self.ptr) };
    }
}

/// One cuDSS solver with its matrix and vectors.
struct Session<'a> {
    gpu: &'a Gpu,
    handle: Ptr,
    config: Ptr,
    data: Ptr,
    a: Ptr,
    x: Ptr,
    b: Ptr,
}
impl Session<'_> {
    fn get<T>(&self, what: c_int, out: &mut [T]) -> Result<(), String> {
        let mut written = 0;
        // SAFETY: `out` has the size passed on; callers use the element type that cuDSS documents.
        dss_ok("result", unsafe {
            (self.gpu.dss.data_get)(
                self.handle,
                self.data,
                what,
                out.as_mut_ptr().cast(),
                std::mem::size_of_val(out),
                &mut written,
            )
        })
    }
    fn run(&self, what: &str, phase: c_int) -> Result<(), String> {
        // SAFETY: all handles are live.
        dss_ok(what, unsafe {
            (self.gpu.dss.execute)(
                self.handle,
                phase,
                self.config,
                self.data,
                self.a,
                self.x,
                self.b,
            )
        })
    }
    /// Errors that the card reports only after the call has returned.
    fn check(&self) -> Result<(), String> {
        self.gpu.sync()?;
        let mut info = [0 as c_int];
        self.get(DATA_INFO, &mut info)?;
        if info[0] == 0 {
            Ok(())
        } else {
            Err(format!(
                "cuDSS reported a problem on the card (info {})",
                info[0]
            ))
        }
    }
}
impl Drop for Session<'_> {
    fn drop(&mut self) {
        let d = &self.gpu.dss;
        // SAFETY: each non-null handle was created by cuDSS and is destroyed once.
        unsafe {
            for m in [self.a, self.x, self.b] {
                if !m.is_null() {
                    (d.matrix_destroy)(m);
                }
            }
            if !self.data.is_null() {
                (d.data_set)(self.handle, self.data, DATA_USER_HOST_INTERRUPT, null(), 4);
                (d.data_destroy)(self.handle, self.data);
            }
            if !self.config.is_null() {
                (d.config_destroy)(self.config);
            }
            if !self.handle.is_null() {
                (d.destroy)(self.handle);
            }
        }
    }
}
