//! NVIDIA's management library, loaded while the program runs if there is one.
//!
//! Signatures, structures and constants follow nvml.h 13. Functions that an older library lacks are
//! `None`. Nothing here panics or prints.

use libloading::Library;
use std::collections::HashMap;
use std::ffi::{c_char, c_int, c_uint, c_ulonglong, c_void, CStr, CString, OsStr};
use std::ptr::null_mut;

pub type Device = *mut c_void;

const NOT_FOUND: c_int = 6;
const INSUFFICIENT_SIZE: c_int = 7;
const FUNCTION_NOT_FOUND: c_int = 13;
const TEMPERATURE_GPU: c_int = 0;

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
    device = b"nvmlDeviceGetHandleByPciBusId_v2\0": fn(*const c_char, *mut Device);
    name = b"nvmlDeviceGetName\0": fn(Device, *mut c_char, c_uint);
    memory_v2 = b"nvmlDeviceGetMemoryInfo_v2\0": fn(Device, *mut MemoryV2);
    memory_v1 = b"nvmlDeviceGetMemoryInfo\0": fn(Device, *mut Memory);
    busy = b"nvmlDeviceGetUtilizationRates\0": fn(Device, *mut Utilization);
    temperature = b"nvmlDeviceGetTemperature\0": fn(Device, c_int, *mut c_uint);
    power = b"nvmlDeviceGetPowerUsage\0": fn(Device, *mut c_uint);
    compute_v3 = b"nvmlDeviceGetComputeRunningProcesses_v3\0": fn(Device, *mut c_uint, *mut Process);
    compute_v2 = b"nvmlDeviceGetComputeRunningProcesses_v2\0": fn(Device, *mut c_uint, *mut Process);
    compute_v1 = b"nvmlDeviceGetComputeRunningProcesses\0": fn(Device, *mut c_uint, *mut ProcessV1);
    graphics_v3 = b"nvmlDeviceGetGraphicsRunningProcesses_v3\0": fn(Device, *mut c_uint, *mut Process);
    graphics_v2 = b"nvmlDeviceGetGraphicsRunningProcesses_v2\0": fn(Device, *mut c_uint, *mut Process);
    graphics_v1 = b"nvmlDeviceGetGraphicsRunningProcesses\0": fn(Device, *mut c_uint, *mut ProcessV1);
    samples = b"nvmlDeviceGetProcessUtilization\0": fn(Device, *mut Sample, *mut c_uint, c_ulonglong);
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
struct MemoryV2 {
    version: c_uint,
    total: c_ulonglong,
    reserved: c_ulonglong,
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

/// Why there is no answer.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Problem {
    NoLibrary,
    NoFunction,
    /// `nvmlReturn_t`
    Code(c_int),
}

impl std::fmt::Display for Problem {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let why = match self {
            Self::NoLibrary => "library not found",
            Self::NoFunction | Self::Code(FUNCTION_NOT_FOUND) => "too old for this question",
            Self::Code(3) => "not supported by this card",
            Self::Code(4) => "no permission",
            Self::Code(9) => "driver not loaded",
            Self::Code(15) => "card lost",
            Self::Code(18) => "library and driver differ in version, restart the computer",
            Self::Code(code) => return write!(f, "error {code}"),
        };
        f.write_str(why)
    }
}

fn check(code: c_int) -> Result<(), Problem> {
    if code == 0 {
        Ok(())
    } else {
        Err(Problem::Code(code))
    }
}

pub struct Nvml(Api);

impl Nvml {
    pub fn open(library: &OsStr) -> Result<Self, Problem> {
        // SAFETY: the driver's own library; its start-up code is what nvidia-smi runs.
        let api = Api::load(unsafe { Library::new(library) }.map_err(|_| Problem::NoLibrary)?);
        // SAFETY: no arguments.
        check(unsafe { api.init.ok_or(Problem::NoFunction)?() })?;
        Ok(Self(api))
    }

    pub fn driver(&self) -> Result<String, Problem> {
        let call = self.0.driver.ok_or(Problem::NoFunction)?;
        // SAFETY: the function writes at most the length it is given.
        text(|to, length| unsafe { call(to, length) })
    }

    /// The card at a PCI address such as `0000:01:00.0`. Wakes it if it sleeps.
    pub fn device(&self, slot: &str) -> Result<Device, Problem> {
        let call = self.0.device.ok_or(Problem::NoFunction)?;
        let slot = CString::new(slot).map_err(|_| Problem::Code(NOT_FOUND))?;
        let mut device = null_mut();
        // SAFETY: a C string and a pointer to a live local.
        check(unsafe { call(slot.as_ptr(), &mut device) })?;
        Ok(device)
    }

    pub fn name(&self, device: Device) -> Result<String, Problem> {
        let call = self.0.name.ok_or(Problem::NoFunction)?;
        // SAFETY: as in `driver`; `device` came from `Self::device`, here and below.
        text(|to, length| unsafe { call(device, to, length) })
    }

    /// Bytes in total, and those that are not free: used, or kept by the driver for itself.
    pub fn memory(&self, device: Device) -> Result<(u64, u64), Problem> {
        if let Some(call) = self.0.memory_v2 {
            let version = size_of::<MemoryV2>() as c_uint | 2 << 24;
            let mut m = MemoryV2 {
                version,
                ..Default::default()
            };
            // SAFETY: a live structure that names its own version.
            if unsafe { call(device, &mut m) } == 0 {
                // `used` leaves out what the driver keeps
                return Ok((m.total, m.total.saturating_sub(m.free)));
            }
        }
        let mut m = Memory::default();
        // SAFETY: a live structure of the type the call writes, here and below.
        check(unsafe { self.0.memory_v1.ok_or(Problem::NoFunction)?(device, &mut m) })?;
        Ok((m.total, m.total.saturating_sub(m.free)))
    }

    /// Percent of the time that something ran on the card.
    pub fn busy(&self, device: Device) -> Result<f32, Problem> {
        let mut u = Utilization::default();
        check(unsafe { self.0.busy.ok_or(Problem::NoFunction)?(device, &mut u) })?;
        Ok(u.gpu.min(100) as f32)
    }

    pub fn temperature(&self, device: Device) -> Result<f32, Problem> {
        let mut t = 0;
        check(unsafe {
            self.0.temperature.ok_or(Problem::NoFunction)?(device, TEMPERATURE_GPU, &mut t)
        })?;
        Ok(t as f32)
    }

    /// Watts.
    pub fn power(&self, device: Device) -> Result<f32, Problem> {
        let mut milliwatts = 0;
        check(unsafe { self.0.power.ok_or(Problem::NoFunction)?(device, &mut milliwatts) })?;
        Ok(milliwatts as f32 / 1000.0)
    }

    /// Bytes on the card by process number, for graphics and computing together.
    pub fn processes(&self, device: Device) -> Result<HashMap<u32, Option<u64>>, Problem> {
        let api = &self.0;
        let compute = newest(device, [api.compute_v3, api.compute_v2], api.compute_v1);
        let graphics = newest(device, [api.graphics_v3, api.graphics_v2], api.graphics_v1);
        let lists = match (compute, graphics) {
            (Err(problem), Err(_)) => return Err(problem),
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

    /// Percent of the card by process number, without idle ones.
    ///
    /// `after` is in microseconds of the wall clock.
    pub fn busy_processes(&self, device: Device, after: u64) -> Result<HashMap<u32, f32>, Problem> {
        let call = self.0.samples.ok_or(Problem::NoFunction)?;
        let (mut samples, mut done) = (Vec::<Sample>::new(), false);
        // more may arrive between asking how many and reading them
        for _ in 0..3 {
            let mut count = samples.len() as c_uint;
            let to = if samples.is_empty() {
                null_mut()
            } else {
                samples.as_mut_ptr()
            };
            // SAFETY: `to` has room for `count` samples, or is null to ask for the count.
            let code = unsafe { call(device, to, &mut count, after) };
            let count = count as usize;
            match code {
                NOT_FOUND => return Ok(HashMap::new()),
                0 if count <= samples.len() => {
                    samples.truncate(count);
                    done = true;
                    break;
                }
                0 | INSUFFICIENT_SIZE => samples = vec![Sample::default(); count.min(MOST) + 4],
                code => return Err(Problem::Code(code)),
            }
        }
        if !done {
            return Err(Problem::Code(INSUFFICIENT_SIZE));
        }
        // drivers leave some entries unset or full of nonsense
        samples.retain(|s| s.pid != 0 && s.sm <= 100 && s.time > after);
        samples.sort_by_key(|s| s.time);
        Ok(samples.iter().map(|s| (s.pid, s.sm as f32)).collect())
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

/// No card has as many processes; a wrong count must not fill the memory.
const MOST: usize = 1 << 16;

type List<T> = Option<unsafe extern "C" fn(Device, *mut c_uint, *mut T) -> c_int>;

/// Asks the newest function that both the library and the driver have.
fn newest(
    device: Device,
    new: [List<Process>; 2],
    old: List<ProcessV1>,
) -> Result<Vec<Entry>, Problem> {
    for call in new.into_iter().flatten() {
        match list(device, call) {
            Err(Problem::Code(FUNCTION_NOT_FOUND)) => continue,
            answer => return answer,
        }
    }
    list(device, old.ok_or(Problem::NoFunction)?)
}

fn list<T: Copy + Default + Into<Entry>>(
    device: Device,
    call: unsafe extern "C" fn(Device, *mut c_uint, *mut T) -> c_int,
) -> Result<Vec<Entry>, Problem> {
    let mut size = 32;
    for _ in 0..3 {
        // twice the room, since drivers 530 to 535 write longer entries than nvml.h says
        let mut entries = vec![T::default(); 2 * size];
        let mut count = size as c_uint;
        // SAFETY: there is room for more than `count` entries.
        match unsafe { call(device, &mut count, entries.as_mut_ptr()) } {
            0 => {
                entries.truncate(size.min(count as usize));
                return Ok(entries.into_iter().map(Into::into).collect());
            }
            INSUFFICIENT_SIZE => size = (count as usize).clamp(size, MOST) + 8,
            code => return Err(Problem::Code(code)),
        }
    }
    Err(Problem::Code(INSUFFICIENT_SIZE))
}

fn text(call: impl FnOnce(*mut c_char, c_uint) -> c_int) -> Result<String, Problem> {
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
