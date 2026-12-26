//! Counters of this process and its children, turned into [`Usage`].

use crate::cards::{Share, Watch, LONG_PAUSE, PAUSE};
use crate::parse::{self, Stat, Ticks};
use crate::{Root, Usage};
use std::collections::HashMap;
use std::sync::mpsc::{channel, Receiver, RecvTimeoutError, Sender};
use std::time::{Duration, Instant};

/// Percentages over less time than this are noise.
const SHORTEST: Duration = Duration::from_millis(100);
/// The longest that a reading waits for the thread.
const PATIENCE: Duration = Duration::from_millis(100);
/// Ticks per second in `/proc`, the same on every PC.
const HZ: f64 = 100.0;

/// A process for good: its number and when it started.
type Id = (u32, u64);

#[derive(Clone, Debug, Default)]
struct Process {
    stat: Stat,
    /// Seconds of processor time.
    own: f64,
    waited: f64,
    disk: [u64; 2],
}

impl Process {
    fn id(&self) -> Id {
        (self.stat.pid, self.stat.start)
    }

    fn read(root: &Root, pid: u32) -> Option<Self> {
        let stat = Stat::parse(&root.text(&format!("proc/{pid}/stat"))?)?;
        Some(Self {
            own: clock(pid).unwrap_or(stat.own as f64 / HZ),
            waited: stat.waited as f64 / HZ,
            // not readable for another user's process
            disk: root
                .text(&format!("proc/{pid}/io"))
                .as_deref()
                .map_or([0; 2], parse::disk),
            stat,
        })
    }
}

/// Processor time in seconds, much finer than in `/proc`.
fn clock(pid: u32) -> Option<f64> {
    // how the kernel numbers these clocks: process, all threads, scheduler time
    let id = (!(pid as libc::clockid_t) << 3) | 2;
    let mut time = libc::timespec {
        tv_sec: 0,
        tv_nsec: 0,
    };
    // SAFETY: writes to a live local; an unknown process is an error code.
    let code = unsafe { libc::clock_gettime(id, &mut time) };
    (code == 0).then_some(time.tv_sec as f64 + time.tv_nsec as f64 / 1e9)
}

/// This process first, then all its living descendants.
///
/// Not the console's terminal and other programs that we let go in a session
/// of their own.
fn tree(root: &Root) -> Vec<Process> {
    let me = std::process::id();
    let mut found: Vec<Process> = Process::read(root, me).into_iter().collect();
    let everyone = (!root.exists(&format!("proc/{me}/task/{me}/children"))).then(|| parents(root));
    let mut next = 0;
    while let Some(parent) = found.get(next).map(|p| p.stat.pid) {
        next += 1;
        let children = match &everyone {
            Some(all) => all
                .iter()
                .filter(|(_, p)| *p == parent)
                .map(|(pid, _)| *pid)
                .collect(),
            None => children(root, parent),
        };
        // a number read a moment ago may belong to someone else by now
        let own = |p: &Process| {
            let let_go = parent == me && p.stat.session == p.stat.pid;
            p.stat.parent == parent && !let_go && !found.iter().any(|f| f.stat.pid == p.stat.pid)
        };
        let new: Vec<_> = children
            .into_iter()
            .filter_map(|pid| Process::read(root, pid))
            .filter(own)
            .collect();
        found.extend(new);
    }
    found
}

/// Each thread lists the children that it started.
fn children(root: &Root, pid: u32) -> Vec<u32> {
    let folder = format!("proc/{pid}/task");
    let threads = root.list(&folder);
    let lists = threads
        .iter()
        .filter_map(|t| root.text(&format!("{folder}/{t}/children")));
    lists
        .flat_map(|text| {
            text.split_whitespace()
                .filter_map(|n| n.parse().ok())
                .collect::<Vec<_>>()
        })
        .collect()
}

/// Every process with its parent, for kernels without lists of children.
fn parents(root: &Root) -> Vec<(u32, u32)> {
    let stat = |pid: String| Stat::parse(&root.text(&format!("proc/{pid}/stat"))?);
    let numbers = root
        .list("proc")
        .into_iter()
        .filter(|name| name.starts_with(|c: char| c.is_ascii_digit()));
    numbers
        .filter_map(stat)
        .map(|s| (s.pid, s.parent))
        .collect()
}

/// All counters at one moment.
#[derive(Clone, Debug)]
struct Scan {
    at: Instant,
    /// Seconds since the computer started.
    uptime: f64,
    processes: Vec<Process>,
    machine: Ticks,
}

impl Scan {
    fn new(root: &Root) -> Self {
        let uptime = root
            .text("proc/uptime")
            .and_then(|t| t.split_whitespace().next()?.parse().ok());
        Self {
            uptime: uptime.unwrap_or(0.0),
            processes: tree(root),
            machine: root
                .text("proc/stat")
                .as_deref()
                .and_then(parse::ticks)
                .unwrap_or_default(),
            at: Instant::now(),
        }
    }

    /// How much a counter grew since `before`, over all processes.
    ///
    /// `value` includes what ended children left to their parent,
    /// so a process that is gone is taken off again.
    fn grown(&self, before: &Self, value: impl Fn(&Process) -> f64) -> f64 {
        let find = |scan: &Self, id: Id| scan.processes.iter().find(|p| p.id() == id).map(&value);
        let new = |p: &Process| match find(before, p.id()) {
            Some(old) => value(p) - old,
            // the last scan may have missed a process that was already there
            None if (p.stat.start + 1) as f64 / HZ < before.uptime => 0.0,
            None => value(p),
        };
        let gone = before
            .processes
            .iter()
            .filter(|p| find(self, p.id()).is_none())
            .map(&value);
        // less than nothing if the parent did not wait for it
        (self.processes.iter().map(new).sum::<f64>() - gone.sum::<f64>()).max(0.0)
    }
}

/// Sums since the start.
#[derive(Clone, Copy, Debug, Default)]
struct Totals {
    /// Processor time of the app itself, then of its children.
    own: f64,
    children: f64,
    disk: [f64; 2],
}

impl Totals {
    fn new(scan: &Scan) -> Self {
        let sum = |value: &dyn Fn(&Process) -> f64| scan.processes.iter().map(value).sum::<f64>();
        let own = scan.processes.first().map_or(0.0, |p| p.own);
        Self {
            own,
            children: sum(&|p| p.own + p.waited) - own,
            disk: [0, 1].map(|i| sum(&|p| p.disk[i] as f64)),
        }
    }

    /// The sums at `now`, if these are the ones at `before`.
    fn at(&self, now: &Scan, before: &Scan) -> Self {
        let me = now.processes.first().map(Process::id);
        let own = |scan: &Scan| scan.processes.first().map_or(0.0, |p| p.own);
        let rest = |p: &Process| p.waited + if Some(p.id()) == me { 0.0 } else { p.own };
        Self {
            own: self.own + (own(now) - own(before)).max(0.0),
            children: self.children + now.grown(before, rest),
            disk: [0, 1].map(|i| self.disk[i] + now.grown(before, |p| p.disk[i] as f64)),
        }
    }
}

/// Memory of one process.
#[derive(Clone, Copy, Debug)]
struct Measured {
    /// What it shares with others and must not count alone.
    shared: i64,
    peak: u64,
    at: Instant,
    took: Duration,
}

impl Measured {
    /// The kernel looks at every page, some 8 ms for each gigabyte.
    fn new(root: &Root, pid: u32) -> Self {
        let at = Instant::now();
        let fair = root.text(&format!("proc/{pid}/smaps_rollup"));
        let fair = fair.and_then(|text| parse::kilobytes(&text, "Pss"));
        let stat = root
            .text(&format!("proc/{pid}/stat"))
            .and_then(|text| Stat::parse(&text));
        // without permission everything counts
        let shared = fair.zip(stat).map_or(0, |(fair, stat)| {
            (stat.pages * page_size()) as i64 - fair as i64
        });
        Self {
            shared,
            peak: 0,
            at,
            took: at.elapsed(),
        }
        .with_peak(root, pid)
    }

    /// The shared part changes little: one percent of the time is enough for it.
    fn again(self, root: &Root, pid: u32) -> Self {
        if self.at.elapsed() < 100 * self.took {
            self.with_peak(root, pid)
        } else {
            Self::new(root, pid)
        }
    }

    fn with_peak(self, root: &Root, pid: u32) -> Self {
        let status = root.text(&format!("proc/{pid}/status")).unwrap_or_default();
        let peak = parse::kilobytes(&status, "VmHWM").unwrap_or(0);
        Self {
            peak: peak.saturating_add_signed(-self.shared.max(0)),
            ..self
        }
    }
}

/// Figures that can take many milliseconds, from a thread of their own.
#[derive(Debug, Default)]
struct Slow {
    at: Option<Instant>,
    memory: HashMap<Id, Measured>,
    cards: Share,
}

struct Worker {
    ask: Sender<()>,
    answer: Receiver<Slow>,
    waiting: bool,
    /// The last answer took too long, so readings do not wait for this one.
    late: bool,
    asked: Option<Instant>,
    answered: Option<Instant>,
}

impl Worker {
    /// Without a question for `idle` it lets the cards rest.
    fn start(root: Root, idle: Duration) -> Option<Self> {
        let (ask, asked) = channel::<()>();
        let (tell, answer) = channel();
        let work = move || {
            let mut watch = Watch::new(root.clone());
            let mut known = HashMap::<Id, Measured>::new();
            let next = |watch: &mut Watch| match asked.recv_timeout(idle) {
                Err(RecvTimeoutError::Timeout) => {
                    watch.rest();
                    asked.recv().is_ok()
                }
                answer => answer.is_ok(),
            };
            // ends when the meter is gone
            while next(&mut watch) {
                let mut processes = tree(&root);
                processes.retain(|p| !p.stat.ended);
                let pids: Vec<_> = processes.iter().map(|p| p.stat.pid).collect();
                let cards = watch.read(&pids);
                let measure = |p: &Process| match known.get(&p.id()) {
                    Some(old) => (p.id(), old.again(&root, p.stat.pid)),
                    None => (p.id(), Measured::new(&root, p.stat.pid)),
                };
                known = processes.iter().map(measure).collect();
                let (at, memory) = (Some(Instant::now()), known.clone());
                if tell.send(Slow { at, memory, cards }).is_err() {
                    break;
                }
            }
        };
        std::thread::Builder::new()
            .name("vitals".into())
            .spawn(work)
            .ok()?;
        Some(Self {
            ask,
            answer,
            waiting: false,
            late: false,
            asked: None,
            answered: None,
        })
    }

    fn ask(&mut self) {
        if !self.waiting && self.ask.send(()).is_ok() {
            (self.waiting, self.asked) = (true, Some(Instant::now()));
        }
    }

    /// An error if the thread is gone.
    fn take(&mut self, patience: Duration) -> Result<Option<Slow>, RecvTimeoutError> {
        match self.answer.recv_timeout(patience) {
            Ok(slow) => {
                (self.waiting, self.late, self.answered) = (false, false, slow.at);
                Ok(Some(slow))
            }
            Err(RecvTimeoutError::Timeout) => Ok(None),
            Err(gone) => Err(gone),
        }
    }

    fn older_than(&self, age: Duration) -> bool {
        self.answered.is_none_or(|t| t.elapsed() >= age)
    }

    /// New figures if there are any; asks for the next ones in time.
    fn refresh(&mut self) -> Result<Option<Slow>, RecvTimeoutError> {
        let slow = self.take(Duration::ZERO)?;
        if self.asked.is_none_or(|t| t.elapsed() >= PAUSE) {
            self.ask();
        }
        // after a pause even an answer that was ready may be old
        if !self.older_than(2 * PAUSE) || self.late {
            return Ok(slow);
        }
        let fresh = self.take(PATIENCE)?;
        self.late = fresh.is_none();
        Ok(fresh.or(slow))
    }
}

fn page_size() -> u64 {
    // SAFETY: only reads a constant of the system.
    u64::try_from(unsafe { libc::sysconf(libc::_SC_PAGESIZE) }).unwrap_or(4096)
}

/// Reads [`Usage`]; keep one, percentages are since its last reading.
///
/// The first reading counts from [`Meter::new`], or from the start of the program if that was less than
/// a tenth of a second ago. Readings closer together than that repeat the last percentages.
/// A thread looks at graphics cards and shared memory once a second while there are readings.
pub struct Meter {
    root: Root,
    page: u64,
    /// Where the next percentages count from, and the sums then.
    before: Scan,
    totals: Totals,
    first: bool,
    last: Usage,
    slow: Slow,
    worker: Option<Worker>,
}

impl Meter {
    pub fn new() -> Self {
        Self::at(Root::default())
    }

    pub(crate) fn at(root: Root) -> Self {
        let mut worker = Worker::start(root.clone(), LONG_PAUSE);
        if let Some(worker) = &mut worker {
            worker.ask();
        }
        let before = Scan::new(&root);
        Self {
            page: page_size(),
            totals: Totals::new(&before),
            before,
            first: true,
            last: Usage::default(),
            slow: Slow::default(),
            worker,
            root,
        }
    }

    /// Takes under a millisecond; after a pause of seconds up to a tenth of a second.
    pub fn read(&mut self) -> Usage {
        self.refresh();
        let now = Scan::new(&self.root);
        let totals = self.totals.at(&now, &self.before);
        let me = now.processes.first().cloned().unwrap_or_default();
        let living: Vec<&Process> = now.processes.iter().filter(|p| !p.stat.ended).collect();
        let children: Vec<&Process> = living
            .iter()
            .copied()
            .filter(|p| p.id() != me.id())
            .collect();
        let memory = |processes: &[&Process]| processes.iter().map(|p| self.memory(p)).sum();

        let mut usage = Usage {
            cpu_time: (totals.own + totals.children).max(self.last.cpu_time),
            children_cpu_time: totals.children.max(self.last.children_cpu_time),
            age: (now.uptime - me.stat.start as f64 / HZ).max(0.0),
            memory: memory(&living),
            children_memory: memory(&children),
            threads: living.iter().map(|p| p.stat.threads).sum(),
            children: children.len(),
            gpu_memory: self.slow.cards.memory,
            gpu: self.slow.cards.busy,
            read: (totals.disk[0] as u64).max(self.last.read),
            written: (totals.disk[1] as u64).max(self.last.written),
            machine_threads: now.machine.threads,
            ..self.last.clone()
        };
        let known = living.iter().map(|p| self.slow.memory.get(&p.id()));
        let peak = known.clone().flatten().map(|m| m.peak).max().unwrap_or(0);
        usage.memory_peak = peak.max(usage.memory).max(self.last.memory_peak);
        let [all, available, ..] = self
            .root
            .text("proc/meminfo")
            .as_deref()
            .map_or([0; 4], parse::memory);
        (usage.machine_memory, usage.machine_memory_total) = (all.saturating_sub(available), all);
        let newcomer = known.clone().any(|m| m.is_none());

        let most = 100.0 * now.machine.threads.max(1) as f64;
        let percent =
            |used: f64, seconds: f64| (100.0 * used / seconds.max(0.1)).clamp(0.0, most) as f32;
        let past = now.at.duration_since(self.before.at);
        if past >= SHORTEST {
            let seconds = past.as_secs_f64();
            let children = totals.children - self.totals.children;
            usage.cpu = percent(totals.own - self.totals.own + children, seconds);
            usage.children_cpu = percent(children, seconds);
            usage.machine_cpu =
                part(now.machine, self.before.machine).unwrap_or(self.last.machine_cpu);
            (self.before, self.totals) = (now, totals);
        } else if self.first {
            usage.cpu = percent(usage.cpu_time, usage.age);
            usage.children_cpu = percent(usage.children_cpu_time, usage.age);
            usage.machine_cpu = part(now.machine, Ticks::default()).unwrap_or(0.0);
        }
        self.first = false;
        self.last = usage.clone();
        if let Some(worker) = self
            .worker
            .as_mut()
            .filter(|w| newcomer && w.older_than(SHORTEST))
        {
            worker.ask();
        }
        usage
    }

    fn refresh(&mut self) {
        match self.worker.as_mut().map(Worker::refresh) {
            Some(Ok(Some(slow))) => self.slow = slow,
            Some(Err(_)) => (self.worker, self.slow) = (None, Slow::default()),
            _ => {}
        }
        if self.worker.as_ref().is_some_and(|w| w.late) {
            self.slow.cards = Share::default();
        }
    }

    /// Bytes that count for a process: all its own and a fair part of what it shares.
    fn memory(&self, process: &Process) -> u64 {
        let all = process.stat.pages * self.page;
        match self.slow.memory.get(&process.id()) {
            Some(measured) => all.saturating_add_signed(-measured.shared),
            None if self.slow.memory.is_empty() => all,
            // just started, so it may still be a copy of its parent
            None => 0,
        }
    }
}

impl Default for Meter {
    fn default() -> Self {
        Self::new()
    }
}

/// Percent of all threads that were busy between two moments.
fn part(now: Ticks, before: Ticks) -> Option<f32> {
    let all = now.all.saturating_sub(before.all);
    // waiting for a disk may count backwards
    let busy = now.busy.saturating_sub(before.busy).min(all);
    (all > 0).then(|| 100.0 * busy as f32 / all as f32)
}

/// What each graphics card was asked and how it answered, to find out why a figure is missing.
pub fn graphics_report() -> String {
    let root = Root::default();
    let pids: Vec<_> = tree(&root).iter().map(|p| p.stat.pid).collect();
    crate::cards::report(&root, &pids)
}

#[cfg(test)]
#[path = "meter_tests.rs"]
mod tests;
