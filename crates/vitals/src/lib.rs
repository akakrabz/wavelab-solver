//! What the computer is and how much of it this process uses. Linux only.

mod cards;
#[cfg(test)]
mod fake_root;
mod meter;
mod nvml;
mod parse;
mod show;
mod system;

pub use meter::Meter;
pub use show::{bar, bytes};

use std::ffi::OsString;
use std::path::PathBuf;

/// Seconds that local time is ahead of UTC.
pub fn ahead() -> i32 {
    // SAFETY: both write to a live local, whose zero is a valid value.
    unsafe {
        let now = libc::time(std::ptr::null_mut());
        let mut time: libc::tm = std::mem::zeroed();
        libc::localtime_r(&now, &mut time);
        i32::try_from(time.tm_gmtoff).unwrap_or(0)
    }
}

/// The computer.
#[derive(Clone, Debug, Default)]
pub struct System {
    os: String,
    kernel: String,
    desktop: String,
    cpu: String,
    cores: usize,
    /// How many of `cores` are the small ones of a hybrid processor.
    efficient_cores: usize,
    threads: usize,
    /// Threads that this program may use, if fewer; can be a fraction.
    thread_limit: Option<f32>,
    /// Bytes.
    memory: u64,
    memory_free: u64,
    /// Bytes that this program may use, if fewer.
    memory_limit: Option<u64>,
    swap: u64,
    swap_free: u64,
    gpus: Vec<Gpu>,
}

#[derive(Clone, Debug, Default)]
struct Gpu {
    name: String,
    /// The kernel's name for it, and its version if it has one.
    driver: String,
    /// Bytes; 0 if unknown.
    memory: u64,
    /// All that is not free, with what the driver keeps for itself.
    memory_used: u64,
    /// Percent, if the driver tells.
    busy: Option<f32>,
    /// °C
    temperature: Option<f32>,
    /// Watts.
    power: Option<f32>,
}

/// What this process and all its living descendants use.
#[derive(Clone, Debug, Default)]
pub struct Usage {
    /// Percent of one processor thread since the last reading: 400 is four busy threads.
    pub cpu: f32,
    /// Processor time since the start, seconds. Includes children that ended.
    pub cpu_time: f64,
    /// Seconds since the start.
    pub age: f64,
    /// Bytes in memory now, and the most so far. Shared pages count once, split between their users.
    pub memory: u64,
    pub memory_peak: u64,
    pub threads: usize,
    /// Bytes on graphics cards; none if no driver tells.
    pub gpu_memory: Option<u64>,
    /// Percent of a graphics card.
    pub gpu: Option<f32>,
    /// Bytes read from and written to disks since the start.
    pub read: u64,
    pub written: u64,
    /// Living descendants, and their part of the figures above; the rest is the app itself.
    pub children: usize,
    pub children_cpu: f32,
    pub children_memory: u64,
    /// Whole computer: percent of all threads, and bytes of memory in use.
    pub machine_cpu: f32,
    pub machine_memory: u64,
    /// Whole computer: how much there is.
    pub machine_threads: usize,
    pub machine_memory_total: u64,
}

/// Where to look; tests look elsewhere.
#[derive(Clone, Debug)]
struct Root {
    path: PathBuf,
    nvml: OsString,
}

impl Default for Root {
    fn default() -> Self {
        Self {
            path: "/".into(),
            nvml: "libnvidia-ml.so.1".into(),
        }
    }
}

impl Root {
    /// A whole file; names of programs and cards need not be valid UTF-8.
    fn text(&self, path: &str) -> Option<String> {
        let bytes = std::fs::read(self.path.join(path)).ok()?;
        Some(
            String::from_utf8(bytes)
                .unwrap_or_else(|e| String::from_utf8_lossy(e.as_bytes()).into_owned()),
        )
    }

    /// Names in a folder, sorted.
    fn list(&self, path: &str) -> Vec<String> {
        let entries = std::fs::read_dir(self.path.join(path))
            .into_iter()
            .flatten()
            .flatten();
        let mut names: Vec<_> = entries
            .filter_map(|e| e.file_name().into_string().ok())
            .collect();
        names.sort();
        names
    }

    fn link(&self, path: &str) -> Option<String> {
        std::fs::read_link(self.path.join(path))
            .ok()?
            .into_os_string()
            .into_string()
            .ok()
    }

    fn exists(&self, path: &str) -> bool {
        self.path.join(path).exists()
    }
}
