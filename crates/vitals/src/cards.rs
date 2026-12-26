//! Graphics cards: which there are, and how much of them this program uses.

use crate::nvml::{Nvml, Problem};
use crate::parse::{self, Client};
use crate::{Gpu, Root};
use std::collections::HashMap;
use std::fmt::Write;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

const NVIDIA: u16 = 0x10de;
const AMD: u16 = 0x1002;

/// Between looks at the cards, since each costs them time.
pub const PAUSE: Duration = Duration::from_millis(950);
/// The same for a card that could sleep and is not ours; also how long the library stays open unasked.
pub const LONG_PAUSE: Duration = Duration::from_secs(10);
/// So many looks in vain before that.
const ENOUGH: u32 = 10;

/// A graphics card on the PCI bus.
#[derive(Debug, Default)]
pub struct Card {
    /// Such as `0000:01:00.0`.
    pub slot: String,
    vendor: u16,
    device: u16,
    driver: String,
    /// Names in `/dev/dri`.
    nodes: Vec<String>,
}

impl Card {
    fn file(&self, name: &str) -> String {
        format!("sys/bus/pci/devices/{}/{name}", self.slot)
    }

    fn number(&self, root: &Root, name: &str) -> Option<u64> {
        root.text(&self.file(name))?.trim().parse().ok()
    }

    fn asleep(&self, root: &Root) -> bool {
        root.text(&self.file("power/runtime_status"))
            .is_some_and(|s| s.trim() == "suspended")
    }

    /// Distributions allow every card to sleep, but few NVIDIA cards can.
    fn may_sleep(&self, root: &Root) -> bool {
        let allowed = root.text(&self.file("power/control"));
        let power = root.text(&format!("proc/driver/nvidia/gpus/{}/power", self.slot));
        let able = power
            .as_deref()
            .and_then(|text| parse::field(text, "Runtime D3 status"));
        let unable = able.is_some_and(|s| s.starts_with("Not") || s.starts_with("Disabled"));
        allowed.is_some_and(|s| s.trim() == "auto") && !unable
    }

    /// Run by NVIDIA's own driver, not nouveau.
    fn has_nvml(&self) -> bool {
        self.driver == "nvidia"
    }

    fn name(&self, root: &Root, pci_ids: &str) -> String {
        if self.vendor == AMD {
            let revision = root.text(&self.file("revision")).unwrap_or_default();
            let revision = u8::from_str_radix(revision.trim().trim_start_matches("0x"), 16);
            let ids = root.text("usr/share/libdrm/amdgpu.ids").unwrap_or_default();
            if let Some(name) = revision
                .ok()
                .and_then(|r| parse::amd_name(&ids, self.device, r))
            {
                return name;
            }
        }
        if self.has_nvml() {
            let about = root.text(&format!(
                "proc/driver/nvidia/gpus/{}/information",
                self.slot
            ));
            if let Some(name) = about
                .as_deref()
                .and_then(|text| parse::field(text, "Model"))
            {
                return name.to_owned();
            }
        }
        parse::card_name(pci_ids, self.vendor, self.device)
    }

    /// The first sensor of a kind, such as `temp` and `_input`.
    fn sensor(&self, root: &Root, kind: &str, ends: &[&str]) -> Option<f32> {
        root.list(&self.file("hwmon")).iter().find_map(|folder| {
            let number =
                |i, end: &&str| self.number(root, &format!("hwmon/{folder}/{kind}{i}{end}"));
            (1..=4)
                .find_map(|i| ends.iter().find_map(|end| number(i, end)))
                .map(|n| n as f32)
        })
    }

    /// What the kernel tells, without waking the card.
    fn seen_by_kernel(&self, root: &Root, pci_ids: &str) -> Gpu {
        let version = root
            .text(&format!("sys/module/{}/version", self.driver))
            .unwrap_or_default();
        let awake = !self.asleep(root);
        Gpu {
            name: self.name(root, pci_ids),
            driver: format!("{} {}", self.driver, version.trim())
                .trim()
                .to_owned(),
            memory: self.number(root, "mem_info_vram_total").unwrap_or(0),
            memory_used: self.number(root, "mem_info_vram_used").unwrap_or(0),
            busy: self
                .number(root, "gpu_busy_percent")
                .filter(|_| awake)
                .map(|n| n.min(100) as f32),
            temperature: awake
                .then(|| self.sensor(root, "temp", &["_input"]))
                .flatten()
                .map(|t| t / 1e3),
            power: awake
                .then(|| self.sensor(root, "power", &["_average", "_input"]))
                .flatten()
                .map(|p| p / 1e6),
        }
    }
}

pub fn list(root: &Root) -> Vec<Card> {
    let card = |slot: String| {
        let hex = |text: &str| u16::from_str_radix(text, 16).ok();
        let folder = format!("sys/bus/pci/devices/{slot}");
        if !root.text(&format!("{folder}/class"))?.starts_with("0x03") {
            return None;
        }
        let about = root.text(&format!("{folder}/uevent"))?;
        let (vendor, device) = parse::setting(&about, "PCI_ID")?
            .split_once(':')
            .map(|(v, d)| (hex(v), hex(d)))?;
        Some(Card {
            vendor: vendor?,
            device: device?,
            driver: parse::setting(&about, "DRIVER").unwrap_or_default(),
            nodes: root.list(&format!("{folder}/drm")),
            slot,
        })
    };
    let cards: Vec<Card> = root
        .list("sys/bus/pci/devices")
        .into_iter()
        .filter_map(card)
        .collect();
    if !cards.is_empty() {
        return cards;
    }
    // some sandboxes hide /sys but not the driver
    root.list("proc/driver/nvidia/gpus")
        .into_iter()
        .map(|slot| Card {
            slot,
            vendor: NVIDIA,
            driver: "nvidia".into(),
            ..Card::default()
        })
        .collect()
}

/// Every card with all that its driver tells. Wakes a sleeping NVIDIA card.
pub fn describe(root: &Root) -> Vec<Gpu> {
    let cards = list(root);
    if cards.is_empty() {
        return Vec::new();
    }
    let lists = ["usr/share/hwdata/pci.ids", "usr/share/misc/pci.ids"];
    let pci_ids = lists
        .iter()
        .find_map(|path| root.text(path))
        .unwrap_or_default();
    let nvml = cards
        .iter()
        .any(Card::has_nvml)
        .then(|| Nvml::open(&root.nvml).ok())
        .flatten();
    let tell = |card: &Card| {
        let mut gpu = card.seen_by_kernel(root, &pci_ids);
        let Some(nvml) = nvml.as_ref().filter(|_| card.has_nvml()) else {
            return gpu;
        };
        if let Ok(version) = nvml.driver() {
            gpu.driver = format!("nvidia {version}");
        }
        let Ok(device) = nvml.device(&card.slot) else {
            return gpu;
        };
        gpu.name = nvml.name(device).unwrap_or(gpu.name);
        (gpu.memory, gpu.memory_used) = nvml.memory(device).unwrap_or_default();
        gpu.busy = nvml.busy(device).ok();
        gpu.temperature = nvml.temperature(device).ok();
        gpu.power = nvml.power(device).ok();
        gpu
    };
    cards.iter().map(tell).collect()
}

/// A moment ago, in microseconds of the wall clock.
///
/// Longer than the driver's samples, at most a second each.
fn lately() -> u64 {
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default();
    (now.as_micros() as u64).saturating_sub(1_500_000)
}

/// What a set of processes uses on all cards.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Share {
    pub memory: Option<u64>,
    /// Percent of the busiest card.
    pub busy: Option<f32>,
}

impl Share {
    fn add(&mut self, memory: Option<u64>, busy: Option<f32>) {
        self.memory = memory.map(|m| m + self.memory.unwrap_or(0)).or(self.memory);
        self.busy = busy
            .map(|b| b.max(self.busy.unwrap_or(0.0)).min(100.0))
            .or(self.busy);
    }
}

/// Watches the share of the cards that some processes use.
pub struct Watch {
    root: Root,
    cards: Vec<Card>,
    /// None until an NVIDIA card is awake; slow to start, so kept until [`Watch::rest`].
    nvml: Option<Result<Nvml, Problem>>,
    clients: HashMap<(String, u64), Client>,
    pids: Vec<u32>,
    asked: Option<Instant>,
    last: Share,
    nvidia_asked: Option<Instant>,
    nvidia: Share,
    /// Looks that found nothing of ours on a card that could sleep.
    vain: u32,
}

impl Watch {
    pub fn new(root: Root) -> Self {
        Self {
            cards: list(&root),
            root,
            nvml: None,
            clients: HashMap::new(),
            pids: Vec::new(),
            asked: None,
            last: Share::default(),
            nvidia_asked: None,
            nvidia: Share::default(),
            vain: 0,
        }
    }

    pub fn read(&mut self, pids: &[u32]) -> Share {
        let past = self.asked.map(|t| t.elapsed());
        if self.cards.is_empty() || past.is_some_and(|t| t < PAUSE) {
            return self.last;
        }
        self.asked = Some(Instant::now());
        if self.pids != pids {
            // a new process may be about to use the card
            (self.pids, self.vain) = (pids.to_vec(), 0);
        }
        let rest =
            self.vain >= ENOUGH && self.nvidia_asked.is_some_and(|t| t.elapsed() < LONG_PAUSE);
        if !rest {
            self.nvidia_asked = self.asked;
            self.nvidia = self.read_nvidia(pids);
        }
        self.last = self.nvidia;
        let (memory, busy) = self.read_kernel(pids, past.map(|t| t.as_secs_f64()));
        self.last.add(memory, busy);
        self.last
    }

    /// Nobody asks any more: close NVIDIA's library, which can keep a laptop's card awake.
    pub fn rest(&mut self) {
        self.nvml = None;
    }

    fn read_nvidia(&mut self, pids: &[u32]) -> Share {
        let mut share = Share::default();
        let root = &self.root;
        let awake: Vec<&Card> = self
            .cards
            .iter()
            .filter(|c| c.has_nvml() && !c.asleep(root))
            .collect();
        if awake.is_empty() {
            return share;
        }
        let Ok(nvml) = self.nvml.get_or_insert_with(|| Nvml::open(&root.nvml)) else {
            return share;
        };
        let mut used = false;
        for card in &awake {
            let Ok(device) = nvml.device(&card.slot) else {
                continue;
            };
            let Ok(processes) = nvml.processes(device) else {
                continue;
            };
            let ours: Vec<_> = pids.iter().filter_map(|pid| processes.get(pid)).collect();
            used |= !ours.is_empty();
            // unknown if the driver hides the memory of one of ours
            let memory = ours.iter().copied().copied().sum();
            let busy = nvml.busy_processes(device, lately()).ok();
            let busy = busy.map(|b| pids.iter().filter_map(|pid| b.get(pid)).sum());
            share.add(memory, busy);
        }
        let resting = !used && awake.iter().any(|card| card.may_sleep(root));
        self.vain = if resting { self.vain + 1 } else { 0 };
        if self.vain >= ENOUGH {
            // some cards stay awake as long as the library is open
            self.nvml = None;
        }
        share
    }

    /// AMD, Intel and other cards whose driver counts in the kernel.
    fn read_kernel(&mut self, pids: &[u32], seconds: Option<f64>) -> (Option<u64>, Option<f32>) {
        let root = &self.root;
        let nodes: Vec<&String> = self
            .cards
            .iter()
            .filter(|c| !c.has_nvml() && !c.asleep(root))
            .flat_map(|c| &c.nodes)
            .collect();
        let mut clients = HashMap::new();
        for pid in pids.iter().filter(|_| !nodes.is_empty()) {
            for fd in root.list(&format!("proc/{pid}/fd")) {
                let target = root
                    .link(&format!("proc/{pid}/fd/{fd}"))
                    .unwrap_or_default();
                if !target
                    .strip_prefix("/dev/dri/")
                    .is_some_and(|name| nodes.iter().any(|n| *n == name))
                {
                    continue;
                }
                let about = root.text(&format!("proc/{pid}/fdinfo/{fd}"));
                // one open device can have several numbers, in several processes
                if let Some(client) = about.as_deref().and_then(Client::parse) {
                    clients
                        .entry((client.device.clone(), client.id))
                        .or_insert(client);
                }
            }
        }
        let used = add_up(&clients, &self.clients, seconds);
        self.clients = clients
            .into_iter()
            .map(|(key, now)| match self.clients.get(&key) {
                Some(before) => (key, now.never_less_than(before)),
                None => (key, now),
            })
            .collect();
        used
    }
}

type Clients = HashMap<(String, u64), Client>;

/// Memory of all clients, and percent of the busiest engine of any card.
fn add_up(now: &Clients, before: &Clients, seconds: Option<f64>) -> (Option<u64>, Option<f32>) {
    let memory = now.values().filter_map(|c| c.memory).reduce(|a, b| a + b);
    let mut engines = HashMap::<(&str, &str), f64>::new();
    let nothing = Client::default();
    for (key, client) in now.iter().filter(|_| seconds.is_some_and(|s| s > 0.0)) {
        let old = before.get(key).unwrap_or(&nothing);
        for (name, percent) in client.busy_since(old, seconds.unwrap_or(1.0)) {
            *engines.entry((&client.device, name)).or_default() += percent;
        }
    }
    let busy = engines.into_values().reduce(f64::max);
    (memory, busy.map(|b| b.min(100.0) as f32))
}

/// What each card was asked and how it answered.
pub fn report(root: &Root, pids: &[u32]) -> String {
    let mut out = String::new();
    let cards = list(root);
    if cards.is_empty() {
        out += "No graphics card found.\n";
    }
    for card in &cards {
        let known = |text: String, unknown: &str| match text.trim() {
            "" => unknown.to_owned(),
            text => text.to_owned(),
        };
        let state = root
            .text(&card.file("power/runtime_status"))
            .unwrap_or_default();
        let _ = writeln!(
            out,
            "{} {:04x}:{:04x}, driver {}, {}, {}, {}",
            card.slot,
            card.vendor,
            card.device,
            known(card.driver.clone(), "none"),
            known(state, "power state unknown"),
            if card.may_sleep(root) {
                "may sleep"
            } else {
                "always on"
            },
            known(card.nodes.join(" "), "not in /dev/dri"),
        );
    }
    if !cards.iter().any(|card| card.vendor == NVIDIA) {
        return out;
    }
    let clock = Instant::now();
    let opened = Nvml::open(&root.nvml);
    let mut line = |what: &str, answer: String, clock: Instant| {
        let _ = writeln!(
            out,
            "  {what}: {answer} ({:.2} ms)",
            clock.elapsed().as_secs_f64() * 1e3
        );
    };
    let nvml = match opened {
        Ok(nvml) => nvml,
        Err(problem) => {
            line("NVIDIA library", problem.to_string(), clock);
            return out;
        }
    };
    line("NVIDIA library", "started".into(), clock);
    fn say<T: std::fmt::Debug>(answer: Result<T, Problem>) -> String {
        answer.map_or_else(|problem| problem.to_string(), |value| format!("{value:?}"))
    }
    for card in cards.iter().filter(|card| card.has_nvml()) {
        macro_rules! ask {
            ($what:literal, $answer:expr) => {{
                let clock = Instant::now();
                let answer = say($answer);
                line($what, answer, clock);
            }};
        }
        let clock = Instant::now();
        let device = match nvml.device(&card.slot) {
            Ok(device) => device,
            Err(problem) => {
                line("card", problem.to_string(), clock);
                continue;
            }
        };
        line("card", card.slot.clone(), clock);
        ask!("name", nvml.name(device));
        ask!("driver", nvml.driver());
        ask!("memory, all and not free", nvml.memory(device));
        ask!("busy", nvml.busy(device));
        ask!("temperature", nvml.temperature(device));
        ask!("power", nvml.power(device));
        ask!("processes", nvml.processes(device));
        ask!("busy processes", nvml.busy_processes(device, lately()));
    }
    let _ = writeln!(out, "  this program: {pids:?}");
    out
}

#[cfg(test)]
#[path = "cards_tests.rs"]
mod tests;
