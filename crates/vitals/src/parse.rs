//! Text from `/proc`, `/sys` and lists of names, without reading any file.

use std::collections::{BTreeSet, HashMap};

/// The value of `key: value` or `key<tab>: value`.
pub fn field<'a>(text: &'a str, key: &str) -> Option<&'a str> {
    text.lines().find_map(|line| {
        let (name, value) = line.split_once(':')?;
        (name.trim_end() == key).then(|| value.trim())
    })
}

/// Bytes from a line such as `VmHWM:  1668 kB`.
pub fn kilobytes(text: &str, key: &str) -> Option<u64> {
    let number = field(text, key)?.split_whitespace().next()?;
    number.parse::<u64>().ok()?.checked_mul(1024)
}

/// Total, available, swap and free swap, in bytes.
pub fn memory(meminfo: &str) -> [u64; 4] {
    let get = |key| kilobytes(meminfo, key);
    let loose = || {
        // kernels before 3.14 do not say what is available
        ["MemFree", "Buffers", "Cached"]
            .iter()
            .filter_map(|key| get(key))
            .sum()
    };
    [
        get("MemTotal").unwrap_or(0),
        get("MemAvailable").unwrap_or_else(loose),
        get("SwapTotal").unwrap_or(0),
        get("SwapFree").unwrap_or(0),
    ]
}

/// `KEY=value` of os-release and desktop files, without quotes.
pub fn setting(text: &str, key: &str) -> Option<String> {
    let value = text
        .lines()
        .find_map(|line| line.trim().strip_prefix(key)?.strip_prefix('='))?
        .trim();
    let quoted = |q: char| value.len() > 1 && value.starts_with(q) && value.ends_with(q);
    if !quoted('"') && !quoted('\'') {
        return Some(value.to_owned()).filter(|v| !v.is_empty());
    }
    let (mut out, mut escaped) = (String::new(), false);
    for c in value[1..value.len() - 1].chars() {
        if c == '\\' && !escaped {
            escaped = true;
        } else {
            out.push(c);
            escaped = false;
        }
    }
    Some(out).filter(|v| !v.is_empty())
}

pub fn os_name(os_release: &str) -> String {
    let get = |key| setting(os_release, key);
    get("PRETTY_NAME")
        .or_else(|| Some([get("NAME")?, get("VERSION_ID").unwrap_or_default()].join(" ")))
        .unwrap_or_default()
        .trim()
        .to_owned()
}

/// `Intel(R) Core(TM) i7-9700K CPU @ 3.60GHz` is `Intel Core i7-9700K`.
pub fn cpu_name(cpuinfo: &str) -> String {
    let mut name = field(cpuinfo, "model name").unwrap_or("").to_owned();
    for mark in ["(R)", "(TM)", "(r)", "(tm)"] {
        name = name.replace(mark, "");
    }
    // the clock rate and the built-in graphics are not the name
    for tail in ["@", " w/ ", " with Radeon"] {
        name.truncate(name.find(tail).unwrap_or(name.len()));
    }
    let keep = |word: &&str| !["CPU", "Processor"].contains(word) && !word.ends_with("-Core");
    name.split_whitespace()
        .filter(keep)
        .collect::<Vec<_>>()
        .join(" ")
}

/// Physical cores according to `/proc/cpuinfo`; 0 if it does not say.
pub fn cpuinfo_cores(cpuinfo: &str) -> usize {
    let core = |cpu| Some((field(cpu, "physical id")?, field(cpu, "core id")?));
    cpuinfo
        .split("\n\n")
        .filter_map(core)
        .collect::<BTreeSet<_>>()
        .len()
}

/// `0-3,8` as numbers.
pub fn number_list(text: &str) -> BTreeSet<usize> {
    let range = |part: &str| {
        let (first, last) = part.split_once('-').unwrap_or((part, part));
        let (first, last) = (first.trim().parse().ok()?, last.trim().parse().ok()?);
        // no computer has more, and a broken file must not fill the memory
        (last < 1 << 16).then_some(first..=last)
    };
    text.split(',').filter_map(range).flatten().collect()
}

/// Threads allowed by `cpu.max`: `150000 100000` is 1.5.
pub fn quota(cpu_max: &str) -> Option<f32> {
    let mut words = cpu_max
        .split_whitespace()
        .map(|word| word.parse::<f32>().ok());
    let (quota, period) = (words.next()??, words.next()??);
    (quota > 0.0 && period > 0.0).then_some(quota / period)
}

/// The lines of `/proc/PID/cgroup` as controllers and path.
pub fn groups(cgroup: &str) -> Vec<(&str, &str)> {
    cgroup
        .lines()
        .filter_map(|line| line.split_once(':')?.1.split_once(':'))
        .collect()
}

/// Work of the whole computer, in clock ticks since it started.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Ticks {
    pub busy: u64,
    pub all: u64,
    pub threads: usize,
}

pub fn ticks(proc_stat: &str) -> Option<Ticks> {
    let mut lines = proc_stat.lines();
    let first = lines.next()?.strip_prefix("cpu ")?;
    // guest time, the last two numbers, is already in the first two
    let n: Vec<u64> = first
        .split_whitespace()
        .take(8)
        .map_while(|n| n.parse().ok())
        .collect();
    let all = n.iter().sum::<u64>();
    let idle = n.get(3)? + n.get(4).unwrap_or(&0);
    let threads = lines.take_while(|line| line.starts_with("cpu")).count();
    Some(Ticks {
        busy: all - idle,
        all,
        threads,
    })
}

/// The parts of `/proc/PID/stat` used here. Times are in clock ticks.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Stat {
    pub pid: u32,
    pub parent: u32,
    pub session: u32,
    /// Ended, but its parent has not asked how yet.
    pub ended: bool,
    pub own: u64,
    /// Of children that ended and were waited for.
    pub waited: u64,
    pub threads: usize,
    /// Since the computer started; with the number it names a process for good.
    pub start: u64,
    pub pages: u64,
}

impl Stat {
    pub fn parse(text: &str) -> Option<Self> {
        // the name may hold spaces and brackets
        let (pid, rest) = text.split_once('(')?;
        let rest: Vec<&str> = rest.rsplit_once(')')?.1.split_whitespace().collect();
        let number = |i: usize| rest.get(i)?.parse::<i64>().ok().map(|n| n.max(0) as u64);
        Some(Self {
            pid: pid.trim().parse().ok()?,
            parent: number(1)? as u32,
            session: number(3)? as u32,
            ended: matches!(rest.first(), Some(&("Z" | "X" | "x"))),
            own: number(11)? + number(12)?,
            waited: number(13)? + number(14)?,
            threads: number(17)? as usize,
            start: number(19)?,
            pages: number(21)?,
        })
    }
}

/// Bytes read from and written to disks, from `/proc/PID/io`.
pub fn disk(io: &str) -> [u64; 2] {
    ["read_bytes", "write_bytes"]
        .map(|key| field(io, key).and_then(|n| n.parse().ok()).unwrap_or(0))
}

/// One open graphics device, from `/proc/PID/fdinfo/N`; see the kernel's `drm-usage-stats`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Client {
    pub device: String,
    pub id: u64,
    /// Bytes on the card; none if the driver does not say or the card has no memory of its own.
    pub memory: Option<u64>,
    pub engines: HashMap<String, Engine>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Engine {
    pub nanoseconds: Option<u64>,
    pub cycles: Option<u64>,
    /// Clock that `cycles` is a part of.
    pub clock: Option<u64>,
    /// How many alike engines share the name.
    pub count: u64,
}

impl Default for Engine {
    fn default() -> Self {
        Self {
            nanoseconds: None,
            cycles: None,
            clock: None,
            count: 1,
        }
    }
}

impl Client {
    pub fn parse(fdinfo: &str) -> Option<Self> {
        let mut client = Self::default();
        let (mut known, mut regions) = (false, HashMap::<&str, (u8, u64)>::new());
        for line in fdinfo.lines() {
            let Some((key, value)) = line.split_once(':') else {
                continue;
            };
            let (key, mut words) = (key.trim(), value.split_whitespace());
            let Some(first) = words.next() else { continue };
            if key == "drm-pdev" {
                client.device = first.to_owned();
            }
            let Ok(n) = first.parse::<u64>() else {
                continue;
            };
            let engines = &mut client.engines;
            if key == "drm-client-id" {
                (known, client.id) = (true, n);
            } else if let Some(name) = key.strip_prefix("drm-engine-capacity-") {
                engines.entry(name.into()).or_default().count = n.max(1);
            } else if let Some(name) = key.strip_prefix("drm-engine-") {
                engines.entry(name.into()).or_default().nanoseconds = Some(n);
            } else if let Some(name) = key.strip_prefix("drm-total-cycles-") {
                engines.entry(name.into()).or_default().clock = Some(n);
            } else if let Some(name) = key.strip_prefix("drm-cycles-") {
                engines.entry(name.into()).or_default().cycles = Some(n);
            } else {
                // the same region under up to three names, the most exact last
                let names = ["drm-total-", "drm-memory-", "drm-resident-"];
                let found = names
                    .iter()
                    .zip(1..)
                    .find_map(|(p, rank)| Some((rank, key.strip_prefix(p)?)));
                let Some((rank, region)) = found else {
                    continue;
                };
                // amdgpu and xe say vram, i915 local; anything else is the computer's own memory
                if !region.starts_with("vram") && !region.starts_with("local") {
                    continue;
                }
                let unit = match words.next() {
                    Some("KiB") => 1 << 10,
                    Some("MiB") => 1 << 20,
                    Some("GiB") => 1 << 30,
                    _ => 1,
                };
                let best = regions.entry(region).or_default();
                if rank > best.0 {
                    *best = (rank, n.saturating_mul(unit));
                }
            }
        }
        client.memory = (!regions.is_empty()).then(|| regions.values().map(|r| r.1).sum());
        known.then_some(client)
    }

    /// Percent of each engine used since `before`, `seconds` ago.
    pub fn busy_since<'a>(
        &'a self,
        before: &'a Self,
        seconds: f64,
    ) -> impl Iterator<Item = (&'a str, f64)> {
        let grown = |now: Option<u64>, old: Option<u64>| Some(now?.saturating_sub(old?) as f64);
        self.engines.iter().filter_map(move |(name, now)| {
            let old = before.engines.get(name).cloned().unwrap_or(Engine {
                nanoseconds: Some(0),
                cycles: Some(0),
                ..Engine::default()
            });
            let part = match grown(now.nanoseconds, old.nanoseconds) {
                Some(ns) => ns / 1e9 / seconds,
                None => grown(now.cycles, old.cycles)? / grown(now.clock, old.clock)?,
            };
            part.is_finite()
                .then_some((name.as_str(), 100.0 * part / now.count as f64))
        })
    }

    /// Drivers may report less than before for a moment; the kernel asks to keep the larger number.
    pub fn never_less_than(mut self, before: &Self) -> Self {
        for (name, now) in &mut self.engines {
            if let Some(old) = before.engines.get(name) {
                now.nanoseconds = now.nanoseconds.max(old.nanoseconds);
                now.cycles = now.cycles.max(old.cycles);
            }
        }
        self
    }
}

fn vendor_name(vendor: u16) -> Option<&'static str> {
    Some(match vendor {
        0x10de => "NVIDIA",
        0x1002 => "AMD",
        0x8086 => "Intel",
        _ => return None,
    })
}

/// A card's name from `pci.ids`, or its numbers if the list does not have it.
pub fn card_name(pci_ids: &str, vendor: u16, device: u16) -> String {
    let heading = |id: u16| format!("{id:04x}  ");
    let mut lines = pci_ids.lines();
    let maker = lines.find_map(|line| line.strip_prefix(&heading(vendor)));
    let model = maker.and_then(|_| {
        lines
            .take_while(|line| line.starts_with(['\t', '#']))
            .find_map(|line| line.strip_prefix('\t')?.strip_prefix(&heading(device)))
    });
    // the name people know is in brackets: `GA106 [GeForce RTX 3060]`
    let known = |name: &str| match (name.find('['), name.rfind(']')) {
        (Some(open), Some(close)) if open < close => name[open + 1..close].trim().to_owned(),
        _ => name.trim().to_owned(),
    };
    match (vendor_name(vendor).or(maker), model) {
        (Some(maker), Some(model)) => format!("{maker} {}", known(model)),
        (Some(maker), None) => format!("{maker} graphics {vendor:04x}:{device:04x}"),
        _ => format!("Graphics {vendor:04x}:{device:04x}"),
    }
}

/// The exact name from libdrm's `amdgpu.ids`, which also knows the revision.
pub fn amd_name(amdgpu_ids: &str, device: u16, revision: u8) -> Option<String> {
    amdgpu_ids.lines().find_map(|line| {
        let mut parts = line.splitn(3, ',').map(str::trim);
        let (d, r, name) = (parts.next()?, parts.next()?, parts.next()?);
        let same =
            u16::from_str_radix(d, 16) == Ok(device) && u8::from_str_radix(r, 16) == Ok(revision);
        same.then(|| name.replace("(TM)", "").replace("(tm)", ""))
    })
}

/// `KDE Plasma 6.5, Wayland`, from the session's variables and Plasma's version if known.
pub fn desktop(variable: &dyn Fn(&str) -> Option<String>, plasma: Option<String>) -> String {
    let get = |name| variable(name).filter(|value| !value.is_empty());
    let names = get("XDG_CURRENT_DESKTOP")
        .or_else(|| get("XDG_SESSION_DESKTOP"))
        .or_else(|| get("DESKTOP_SESSION"));
    let names = names.unwrap_or_default();
    // distributions put their own name first: `ubuntu:GNOME`
    let own = |name: &&str| {
        !["ubuntu", "pop", "zorin", "endless"].contains(&name.to_lowercase().as_str())
    };
    let name = names.split(':').find(own).unwrap_or(&names);
    let name = match name.trim_start_matches("X-") {
        "KDE" | "plasma" => {
            let short = |v: String| v.split('.').take(2).collect::<Vec<_>>().join(".");
            match plasma.map(short).or_else(|| get("KDE_SESSION_VERSION")) {
                Some(version) => format!("KDE Plasma {version}"),
                None => "KDE".into(),
            }
        }
        "XFCE" => "Xfce".into(),
        "sway" => "Sway".into(),
        other => other.to_owned(),
    };
    let kind = match get("XDG_SESSION_TYPE").as_deref() {
        Some("wayland") => "Wayland",
        Some("x11") => "X11",
        _ if get("WAYLAND_DISPLAY").is_some() => "Wayland",
        _ if get("DISPLAY").is_some() => "X11",
        _ => "",
    };
    [name.as_str(), kind]
        .iter()
        .filter(|part| !part.is_empty())
        .copied()
        .collect::<Vec<_>>()
        .join(", ")
}

#[cfg(test)]
#[path = "parse_tests.rs"]
mod tests;
