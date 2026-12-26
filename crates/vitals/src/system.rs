//! Fills in [`System`].

use crate::{cards, parse, Root, System};
use std::collections::BTreeSet;

impl System {
    /// Ask the computer. May take some milliseconds, or a second to wake a sleeping NVIDIA card.
    pub fn read() -> Self {
        Self::at(&Root::default(), &|name| std::env::var(name).ok())
    }

    pub(crate) fn at(root: &Root, variable: &dyn Fn(&str) -> Option<String>) -> Self {
        let text = |path: &str| root.text(path).unwrap_or_default();
        let cpuinfo = text("proc/cpuinfo");
        let cpus = Cpus::read(root, &cpuinfo);
        let [memory, memory_free, swap, swap_free] = parse::memory(&text("proc/meminfo"));
        let (quota, most_memory) = group_limits(root);
        let allowed =
            parse::field(&text("proc/self/status"), "Cpus_allowed_list").map(parse::number_list);
        let allowed = allowed
            .map(|list| list.intersection(&cpus.threads).count())
            .filter(|n| *n > 0);
        let threads = cpus.threads.len();
        let limit = allowed
            .map(|n| n as f32)
            .into_iter()
            .chain(quota)
            .reduce(f32::min);
        Self {
            os: ["etc/os-release", "usr/lib/os-release"]
                .iter()
                .find_map(|path| root.text(path))
                .map_or_else(|| "Linux".into(), |text| parse::os_name(&text)),
            kernel: text("proc/sys/kernel/osrelease").trim().to_owned(),
            desktop: parse::desktop(variable, plasma_version(root)),
            cpu: parse::cpu_name(&cpuinfo),
            cores: cpus.cores,
            efficient_cores: cpus.efficient,
            threads,
            thread_limit: limit.filter(|n| *n < threads as f32),
            memory,
            memory_free,
            memory_limit: most_memory.filter(|n| *n < memory),
            swap,
            swap_free,
            gpus: cards::describe(root),
        }
    }
}

struct Cpus {
    threads: BTreeSet<usize>,
    cores: usize,
    efficient: usize,
}

impl Cpus {
    fn read(root: &Root, cpuinfo: &str) -> Self {
        let list = |path: &str| {
            root.text(path)
                .map(|t| parse::number_list(&t))
                .unwrap_or_default()
        };
        let mut threads = list("sys/devices/system/cpu/online");
        if threads.is_empty() {
            threads = (0..cpuinfo
                .lines()
                .filter(|line| line.starts_with("processor"))
                .count())
                .collect();
        }
        // threads of one core name the same siblings
        let core = |cpu: &usize| {
            let folder = format!("sys/devices/system/cpu/cpu{cpu}/topology");
            ["core_cpus_list", "thread_siblings_list"]
                .iter()
                .find_map(|f| root.text(&format!("{folder}/{f}")))
        };
        let cores =
            |cpus: &BTreeSet<usize>| cpus.iter().filter_map(core).collect::<BTreeSet<_>>().len();
        // Intel's hybrid processors; the last is the small group on some laptops
        let small = &list("sys/devices/cpu_atom/cpus") | &list("sys/devices/cpu_lowpower/cpus");
        let efficient = cores(&(&small & &threads));
        let cores = [
            cores(&threads),
            parse::cpuinfo_cores(cpuinfo),
            threads.len(),
        ];
        let cores = cores.into_iter().find(|n| *n > 0).unwrap_or(0);
        Self {
            threads,
            cores,
            efficient: if efficient < cores { efficient } else { 0 },
        }
    }
}

/// Threads and bytes of memory that the control groups of this process allow.
fn group_limits(root: &Root) -> (Option<f32>, Option<u64>) {
    let (mut threads, mut memory) = (Vec::new(), Vec::new());
    let number = |path: String| root.text(&path)?.trim().parse::<i64>().ok();
    for (controllers, path) in parse::groups(&root.text("proc/self/cgroup").unwrap_or_default()) {
        let has = |name| controllers.split(',').any(|c| c == name);
        let base = match controllers {
            "" => "sys/fs/cgroup",
            _ if has("memory") => "sys/fs/cgroup/memory",
            _ if has("cpu") => "sys/fs/cgroup/cpu",
            _ => continue,
        };
        // a group above may be tighter; inside a container only the topmost may exist
        for folder in std::path::Path::new(path).ancestors() {
            let folder = format!(
                "{base}/{}",
                folder.display().to_string().trim_start_matches('/')
            );
            if folder.contains("..") {
                continue;
            }
            threads.extend(
                root.text(&format!("{folder}/cpu.max"))
                    .as_deref()
                    .and_then(parse::quota),
            );
            memory.extend(number(format!("{folder}/memory.max")));
            memory.extend(number(format!("{folder}/memory.limit_in_bytes")));
            let quota = number(format!("{folder}/cpu.cfs_quota_us")).filter(|q| *q > 0);
            let period = number(format!("{folder}/cpu.cfs_period_us")).filter(|p| *p > 0);
            threads.extend(quota.zip(period).map(|(q, p)| q as f32 / p as f32));
        }
    }
    let memory = memory
        .into_iter()
        .filter_map(|n| u64::try_from(n).ok())
        .min();
    (threads.into_iter().reduce(f32::min), memory)
}

/// Plasma writes its version into the files that the login screen lists.
fn plasma_version(root: &Root) -> Option<String> {
    let files = [
        "wayland-sessions/plasma",
        "xsessions/plasmax11",
        "wayland-sessions/plasmawayland",
        "xsessions/plasma",
    ];
    let read = |file| root.text(&format!("usr/share/{file}.desktop"));
    files
        .iter()
        .filter_map(read)
        .find_map(|text| parse::setting(&text, "X-KDE-PluginInfo-Version"))
}

#[cfg(test)]
#[path = "system_tests.rs"]
mod tests;
