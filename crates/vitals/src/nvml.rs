//! NVIDIA's management library, loaded while the program runs if there is one.
//!
//! Signatures, structures and constants follow nvml.h 13. Functions that an older library lacks are
//! `None`. Nothing here panics or prints.

use libloading::Library;
use std::collections::HashMap;
use std::ffi::{c_char, c_int, c_uint, c_ulonglong, c_void, CStr, CString, OsStr};
use std::ptr::null_mut;

/// An error is an `nvmlReturn_t`.
pub type Answer<T> = Result<T, c_int>;

const NOT_FOUND: c_int = 6;
const INSUFFICIENT_SIZE: c_int = 7;
const LIBRARY_NOT_FOUND: c_int = 12;
const FUNCTION_NOT_FOUND: c_int = 13;
const TEMPERATURE_GPU: c_int = 0;

type Handle = *mut c_void;

macro_rules! api {
    ($name:ident { $($field:ident = $symbol:literal : fn($($arg:ty),*);)* }) => {
        struct $name { $($field: Option<unsafe extern "C" fn($($arg),*) -> c_int>,)* _lib: Library }
        impl $name {
            fn load(lib: Library) -> Self {
                // SAFETY: the signatures are copied from nvml.h, and `_lib` outlives the pointers.
                unsafe {
                    $(let $field = lib.get::<unsafe extern "C" fn($($arg),*) -> c_int>($symbol).ok().map(|f| *f);)*
                    Self { $($field,)* _lib: lib }
                }
            }
        }
    };
}

api!(Api {
    init = b"nvmlInit_v2\0": fn();
    shutdown = b"nvmlShutdown\0": fn();
    driver = b"nvmlSystemGetDriverVersion\0": fn(*mut c_char, c_uint);
    device = b"nvmlDeviceGetHandleByPciBusId_v2\0": fn(*const c_char, *mut Handle);
    name = b"nvmlDeviceGetName\0": fn(Handle, *mut c_char, c_uint);
    memory = b"nvmlDeviceGetMemoryInfo\0": fn(Handle, *mut Memory);
    busy = b"nvmlDeviceGetUtilizationRates\0": fn(Handle, *mut Utilization);
    temperature = b"nvmlDeviceGetTemperature\0": fn(Handle, c_int, *mut c_uint);
    power = b"nvmlDeviceGetPowerUsage\0": fn(Handle, *mut c_uint);
    compute_v3 = b"nvmlDeviceGetComputeRunningProcesses_v3\0": fn(Handle, *mut c_uint, *mut Process);
    compute_v2 = b"nvmlDeviceGetComputeRunningProcesses_v2\0": fn(Handle, *mut c_uint, *mut Process);
    compute_v1 = b"nvmlDeviceGetComputeRunningProcesses\0": fn(Handle, *mut c_uint, *mut ProcessV1);
    graphics_v3 = b"nvmlDeviceGetGraphicsRunningProcesses_v3\0": fn(Handle, *mut c_uint, *mut Process);
    graphics_v2 = b"nvmlDeviceGetGraphicsRunningProcesses_v2\0": fn(Handle, *mut c_uint, *mut Process);
    graphics_v1 = b"nvmlDeviceGetGraphicsRunningProcesses\0": fn(Handle, *mut c_uint, *mut ProcessV1);
    samples = b"nvmlDeviceGetProcessUtilization\0": fn(Handle, *mut Sample, *mut c_uint, c_ulonglong);
});

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct Memory {
    total: c_ulonglong,
    free: c_ulonglong,
    used: c_ulonglong,
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct Utilization {
    gpu: c_uint,
    memory: c_uint,
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct ProcessV1 {
    pid: c_uint,
    memory: c_ulonglong,
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct Process {
    pid: c_uint,
    memory: c_ulonglong,
    gpu_instance: c_uint,
    compute_instance: c_uint,
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct Sample {
    pid: c_uint,
    time: c_ulonglong,
    sm: c_uint,
    memory: c_uint,
    encoder: c_uint,
    decoder: c_uint,
}

/// Process number and bytes on the card, if the driver knows them.
type Entry = (u32, Option<u64>);

impl From<Process> for Entry {
    fn from(p: Process) -> Self {
        (p.pid, (p.memory != u64::MAX).then_some(p.memory))
    }
}
impl From<ProcessV1> for Entry {
    fn from(p: ProcessV1) -> Self {
        (p.pid, (p.memory != u64::MAX).then_some(p.memory))
    }
}

fn check(code: c_int) -> Answer<()> {
    match code {
        0 => Ok(()),
        code => Err(code),
    }
}

/// The library, started.
pub struct Nvml(Api);

impl Nvml {
    pub fn open(library: &OsStr) -> Answer<Self> {
        // SAFETY: the driver's own library; its start-up code is what nvidia-smi runs.
        let library = unsafe { Library::new(library) }.map_err(|_| LIBRARY_NOT_FOUND)?;
        let api = Api::load(library);
        // SAFETY: no arguments.
        check(unsafe { api.init.ok_or(FUNCTION_NOT_FOUND)?() })?;
        Ok(Self(api))
    }

    /// The driver's version.
    pub fn driver(&self) -> Answer<String> {
        let call = self.0.driver.ok_or(FUNCTION_NOT_FOUND)?;
        // SAFETY: the function writes at most the length it is given.
        text(|to, length| unsafe { call(to, length) })
    }

    /// The card at a PCI address such as `0000:01:00.0`. Wakes it if it sleeps.
    pub fn device(&self, slot: &str) -> Answer<Device<'_>> {
        let call = self.0.device.ok_or(FUNCTION_NOT_FOUND)?;
        let slot = CString::new(slot).map_err(|_| NOT_FOUND)?;
        let mut handle = null_mut();
        // SAFETY: a C string and a pointer to a live local.
        check(unsafe { call(slot.as_ptr(), &mut handle) })?;
        let api = &self.0;
        Ok(Device { api, handle })
    }
}

impl Drop for Nvml {
    fn drop(&mut self) {
        if let Some(shutdown) = self.0.shutdown {
            // SAFETY: paired with the successful start in `open`.
            unsafe { shutdown() };
        }
    }
}

/// A card of the started library.
///
/// `handle` came from `api`, which is why the calls below may be given it.
pub struct Device<'a> {
    api: &'a Api,
    handle: Handle,
}

impl Device<'_> {
    pub fn name(&self) -> Answer<String> {
        let call = self.api.name.ok_or(FUNCTION_NOT_FOUND)?;
        // SAFETY: the function writes at most the length it is given.
        text(|to, length| unsafe { call(self.handle, to, length) })
    }

    /// Bytes in total, and those that are not free: used, or kept by the driver for itself.
    pub fn memory(&self) -> Answer<(u64, u64)> {
        let call = self.api.memory.ok_or(FUNCTION_NOT_FOUND)?;
        let mut m = Memory::default();
        // SAFETY: a live structure of the type that the call writes.
        check(unsafe { call(self.handle, &mut m) })?;
        Ok((m.total, m.total.saturating_sub(m.free)))
    }

    /// Percent of the time that something ran on the card.
    pub fn busy(&self) -> Answer<f32> {
        let call = self.api.busy.ok_or(FUNCTION_NOT_FOUND)?;
        let mut u = Utilization::default();
        // SAFETY: a live structure of the type that the call writes.
        check(unsafe { call(self.handle, &mut u) })?;
        Ok(u.gpu.min(100) as f32)
    }

    /// °C
    pub fn temperature(&self) -> Answer<f32> {
        let call = self.api.temperature.ok_or(FUNCTION_NOT_FOUND)?;
        let mut t = 0;
        // SAFETY: a live number of the type that the call writes.
        check(unsafe { call(self.handle, TEMPERATURE_GPU, &mut t) })?;
        Ok(t as f32)
    }

    /// Watts.
    pub fn power(&self) -> Answer<f32> {
        let call = self.api.power.ok_or(FUNCTION_NOT_FOUND)?;
        let mut milliwatts = 0;
        // SAFETY: a live number of the type that the call writes.
        check(unsafe { call(self.handle, &mut milliwatts) })?;
        Ok(milliwatts as f32 / 1000.0)
    }

    /// Bytes on the card by process number, for graphics and computing together.
    pub fn processes(&self) -> Answer<HashMap<u32, Option<u64>>> {
        let api = self.api;
        let compute = self.newest([api.compute_v3, api.compute_v2], api.compute_v1);
        let graphics = self.newest([api.graphics_v3, api.graphics_v2], api.graphics_v1);
        let lists = match (compute, graphics) {
            (Err(code), Err(_)) => return Err(code),
            (a, b) => [a.unwrap_or_default(), b.unwrap_or_default()],
        };
        // a process in both lists has the same total in both
        let mut found = HashMap::new();
        for (pid, memory) in lists.into_iter().flatten() {
            let known = found.entry(pid).or_insert(memory);
            *known = memory.max(*known);
        }
        Ok(found)
    }

    /// Asks the newest function that both the library and the driver have.
    fn newest(&self, new: [List<Process>; 2], old: List<ProcessV1>) -> Answer<Vec<Entry>> {
        for call in new {
            match self.list(call) {
                Err(FUNCTION_NOT_FOUND) => continue,
                answer => return answer,
            }
        }
        self.list(old)
    }

    fn list<T: Copy + Default + Into<Entry>>(&self, call: List<T>) -> Answer<Vec<Entry>> {
        let call = call.ok_or(FUNCTION_NOT_FOUND)?;
        let mut size = 32;
        for _ in 0..3 {
            // twice the room, since drivers 530 to 535 write longer entries than nvml.h says
            let mut entries = vec![T::default(); 2 * size];
            let mut count = size as c_uint;
            // SAFETY: there is room for more than `count` entries.
            match unsafe { call(self.handle, &mut count, entries.as_mut_ptr()) } {
                0 => {
                    entries.truncate(size.min(count as usize));
                    return Ok(entries.into_iter().map(Into::into).collect());
                }
                INSUFFICIENT_SIZE => size = (count as usize).clamp(size, MOST) + 8,
                code => return Err(code),
            }
        }
        Err(INSUFFICIENT_SIZE)
    }

    /// Percent of the card by process number, without idle ones.
    ///
    /// `after` is in microseconds of the wall clock.
    pub fn busy_processes(&self, after: u64) -> Answer<HashMap<u32, f32>> {
        let call = self.api.samples.ok_or(FUNCTION_NOT_FOUND)?;
        let mut samples = Vec::<Sample>::new();
        // more may arrive between asking how many and reading them
        for _ in 0..3 {
            let mut count = samples.len() as c_uint;
            let to = if samples.is_empty() {
                null_mut()
            } else {
                samples.as_mut_ptr()
            };
            // SAFETY: `to` has room for `count` samples, or is null to ask for the count.
            let code = unsafe { call(self.handle, to, &mut count, after) };
            let count = count as usize;
            match code {
                NOT_FOUND => return Ok(HashMap::new()),
                0 if count <= samples.len() => {
                    samples.truncate(count);
                    // drivers leave some entries unset or full of nonsense
                    samples.retain(|s| s.pid != 0 && s.sm <= 100 && s.time > after);
                    samples.sort_by_key(|s| s.time);
                    return Ok(samples.iter().map(|s| (s.pid, s.sm as f32)).collect());
                }
                0 | INSUFFICIENT_SIZE => samples = vec![Sample::default(); count.min(MOST) + 4],
                code => return Err(code),
            }
        }
        Err(INSUFFICIENT_SIZE)
    }
}

/// No card has as many processes; a wrong count must not fill the memory.
const MOST: usize = 1 << 16;

type List<T> = Option<unsafe extern "C" fn(Handle, *mut c_uint, *mut T) -> c_int>;

fn text(call: impl FnOnce(*mut c_char, c_uint) -> c_int) -> Answer<String> {
    let mut buffer = [0 as c_char; 128];
    // one less, so that the text always ends
    check(call(buffer.as_mut_ptr(), buffer.len() as c_uint - 1))?;
    // SAFETY: the last byte is still zero.
    Ok(unsafe { CStr::from_ptr(buffer.as_ptr()) }
        .to_string_lossy()
        .into_owned())
}

#[cfg(test)]
#[path = "nvml_tests.rs"]
pub mod tests;
