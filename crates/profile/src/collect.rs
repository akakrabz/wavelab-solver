//! Marks from all threads, in lists that no other thread waits for.

use std::cell::OnceCell;
use std::collections::HashMap;
use std::fmt::{Debug, Write};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, LazyLock, Mutex, MutexGuard, Once, PoisonError};

use rustix::time::{clock_gettime, ClockId};
use tracing::field::{Field, Visit};
use tracing::level_filters::LevelFilter;
use tracing::span::{Attributes, Id, Record};
use tracing::subscriber::Interest;
use tracing::{callsite, Event, Metadata, Subscriber};

/// Marks kept, about 80 MB; then the recording ends by itself.
const MOST: usize = 5_000_000;

static ON: AtomicBool = AtomicBool::new(false);
static KEPT: AtomicUsize = AtomicUsize::new(0);
static ALL: LazyLock<Mutex<All>> = LazyLock::new(Mutex::default);

/// What a number counts.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Unit {
    Percent,
    Bytes,
    Milliseconds,
}

#[derive(Default)]
struct All {
    began: u64,
    names: Names,
    threads: Vec<Arc<Lane>>,
    /// Tracks without a thread: name, begin, end.
    slices: Vec<(&'static str, String, u64, u64)>,
    counts: Vec<(&'static str, Unit, u64, f64)>,
    frames: Vec<u64>,
}

/// Names and the program that each is from; a mark holds the place in the list.
#[derive(Default)]
struct Names {
    list: Vec<(String, String)>,
    /// Marks whose name never changes, by their place in the program.
    fixed: HashMap<callsite::Identifier, u32>,
    places: HashMap<(String, String), u32>,
}

impl Names {
    fn place(&mut self, name: String, from: &str) -> u32 {
        let from = from.split("::").next().unwrap_or("").replace('_', "-");
        *self.places.entry((name, from)).or_insert_with_key(|key| {
            self.list.push(key.clone());
            self.list.len() as u32 - 1
        })
    }
}

/// The marks of one thread.
struct Lane {
    name: String,
    /// The kernel's number.
    number: i32,
    marks: Mutex<Vec<Mark>>,
}

#[derive(Clone, Copy)]
struct Mark {
    at: u64,
    /// None: the end of the last one that began.
    name: Option<u32>,
}

thread_local! {
    static LANE: OnceCell<Arc<Lane>> = const { OnceCell::new() };
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Nanoseconds since the computer started, as Perfetto counts them.
pub fn now() -> u64 {
    let time = clock_gettime(ClockId::Boottime);
    time.tv_sec as u64 * 1_000_000_000 + time.tv_nsec as u64
}

pub fn is_on() -> bool {
    ON.load(Ordering::Relaxed)
}

/// Record from now on. An earlier recording that nobody took is gone.
pub fn start() {
    static ONCE: Once = Once::new();
    ONCE.call_once(|| {
        // fails only if the program has another one, and then nothing is recorded
        tracing::subscriber::set_global_default(Collector).ok();
    });
    let mut all = lock(&ALL);
    for lane in &all.threads {
        lock(&lane.marks).clear();
    }
    // threads that have ended
    all.threads.retain(|lane| Arc::strong_count(lane) > 1);
    all.slices.clear();
    all.counts.clear();
    all.frames.clear();
    all.began = now();
    KEPT.store(0, Ordering::Relaxed);
    ON.store(true, Ordering::Relaxed);
    drop(all);
    callsite::rebuild_interest_cache();
}

/// The end, and what was recorded; none if nothing was.
pub fn stop() -> Option<Recording> {
    let was = ON.swap(false, Ordering::Relaxed);
    let full = KEPT.load(Ordering::Relaxed) >= MOST;
    if !was && !full {
        return None;
    }
    KEPT.store(0, Ordering::Relaxed);
    callsite::rebuild_interest_cache();
    let mut all = lock(&ALL);
    let threads = all.threads.iter().map(|lane| Thread {
        name: lane.name.clone(),
        number: lane.number,
        marks: std::mem::take(&mut lock(&lane.marks)),
    });
    let threads: Vec<Thread> = threads.filter(|t| !t.marks.is_empty()).collect();
    let last = threads.iter().filter_map(|t| t.marks.last()).map(|m| m.at);
    let end = if was {
        now()
    } else {
        last.max().unwrap_or(all.began)
    };
    Some(Recording {
        began: all.began,
        end,
        full,
        names: all.names.list.clone(),
        threads,
        slices: std::mem::take(&mut all.slices),
        counts: std::mem::take(&mut all.counts),
        frames: std::mem::take(&mut all.frames),
    })
}

/// Frames so far.
pub fn frames() -> usize {
    lock(&ALL).frames.len()
}

/// A number that changes, such as the load.
pub fn count(name: &'static str, unit: Unit, value: f64) {
    if is_on() {
        lock(&ALL).counts.push((name, unit, now(), value));
    }
}

/// Something that no thread of ours did, on a track of its own.
pub fn slice(track: &'static str, name: impl Into<String>, begin: u64, end: u64) {
    if is_on() && begin <= end {
        lock(&ALL).slices.push((track, name.into(), begin, end));
    }
}

fn mark(name: Option<u32>) {
    if !is_on() {
        return;
    }
    if KEPT.fetch_add(1, Ordering::Relaxed) >= MOST {
        ON.store(false, Ordering::Relaxed);
        return;
    }
    // a thread that ends takes its place with it; its last marks are not worth a panic
    let _ = LANE.try_with(|lane| {
        let lane = lane.get_or_init(|| {
            let lane = Arc::new(Lane {
                name: std::thread::current().name().unwrap_or("").to_owned(),
                number: rustix::thread::gettid().as_raw_nonzero().get(),
                marks: Mutex::default(),
            });
            lock(&ALL).threads.push(lane.clone());
            lane
        });
        lock(&lane.marks).push(Mark { at: now(), name });
    });
}

/// Takes what the program marks. A mark's number is that of its name.
struct Collector;

/// The words of a mark.
#[derive(Default)]
struct Words {
    message: String,
    tag: String,
    frame: bool,
}

impl Visit for Words {
    fn record_debug(&mut self, field: &Field, value: &dyn Debug) {
        let to = match field.name() {
            "message" => &mut self.message,
            "tag" => &mut self.tag,
            "tracy.frame_mark" => return self.frame = true,
            _ => return,
        };
        let _ = write!(to, "{value:?}");
    }

    fn record_str(&mut self, field: &Field, value: &str) {
        self.record_debug(field, &format_args!("{value}"));
    }
}

/// `eframe::native::run::Window<T>::paint` without what leads to it and without `<T>`.
fn short(path: &str) -> String {
    // a method that a trait asks for: `<Window as Handler>::paint`
    let of_trait = path.strip_prefix('<').and_then(|it| it.split_once(" as "));
    let path = match of_trait.and_then(|(own, rest)| Some((own, rest.rsplit_once(">::")?.1))) {
        Some((own, call)) => format!("{own}::{call}"),
        None => path.to_owned(),
    };
    let mut depth = 0;
    let mut plain = path.replace("::{{closure}}", "").replace("::<", "<");
    plain.retain(|c| {
        depth += i32::from(c == '<');
        let keep = depth == 0;
        depth -= i32::from(c == '>');
        keep
    });
    let path = plain;
    let parts: Vec<&str> = path.rsplitn(3, "::").take(2).collect();
    match parts.as_slice() {
        // the name of a file says little
        [last, before] if before.starts_with(char::is_uppercase) => {
            format!("{before}::{last}")
        }
        [last, ..] => (*last).to_owned(),
        [] => path,
    }
}

impl Subscriber for Collector {
    fn register_callsite(&self, data: &'static Metadata<'static>) -> Interest {
        match self.enabled(data) {
            true => Interest::always(),
            false => Interest::never(),
        }
    }

    fn enabled(&self, data: &Metadata<'_>) -> bool {
        // egui makes these a hundred times in a frame, and they take no time
        let tiny = data.target() == "epaint::mesh" || data.name().starts_with("plugin");
        is_on() && !tiny && (data.is_span() || data.fields().field("tracy.frame_mark").is_some())
    }

    fn max_level_hint(&self) -> Option<LevelFilter> {
        Some(match is_on() {
            true => LevelFilter::INFO,
            false => LevelFilter::OFF,
        })
    }

    fn new_span(&self, span: &Attributes<'_>) -> Id {
        let data = span.metadata();
        let fixed = data.fields().field("tag").is_none();
        let mut all = lock(&ALL);
        let known = all.names.fixed.get(&data.callsite()).filter(|_| fixed);
        let place = known.copied().unwrap_or_else(|| {
            let mut words = Words::default();
            span.record(&mut words);
            let mut name = match words.message.as_str() {
                "" => data.name().to_owned(),
                path => short(path),
            };
            if !words.tag.is_empty() {
                name += &format!(": {}", words.tag);
            }
            let place = all.names.place(name, data.target());
            if fixed {
                all.names.fixed.insert(data.callsite(), place);
            }
            place
        });
        Id::from_u64(u64::from(place) + 1)
    }

    fn enter(&self, span: &Id) {
        mark(Some(span.into_u64() as u32 - 1));
    }

    fn exit(&self, _: &Id) {
        mark(None);
    }

    fn event(&self, event: &Event<'_>) {
        let mut words = Words::default();
        event.record(&mut words);
        if words.frame && is_on() {
            lock(&ALL).frames.push(now());
        }
    }

    fn record(&self, _: &Id, _: &Record<'_>) {}

    fn record_follows_from(&self, _: &Id, _: &Id) {}
}

/// All that happened between [`start`] and [`stop`]. Times are nanoseconds, as [`now`] gives them.
pub struct Recording {
    pub began: u64,
    pub end: u64,
    /// It became too long, and ended before it was stopped.
    pub full: bool,
    pub(crate) names: Vec<(String, String)>,
    pub(crate) threads: Vec<Thread>,
    pub(crate) slices: Vec<(&'static str, String, u64, u64)>,
    pub(crate) counts: Vec<(&'static str, Unit, u64, f64)>,
    /// When each frame of the window began.
    pub frames: Vec<u64>,
}

pub(crate) struct Thread {
    pub name: String,
    pub number: i32,
    marks: Vec<Mark>,
}

/// One end or beginning, with every end known.
pub(crate) enum Step {
    Begin(u32),
    End,
}

/// What the marks of one name took.
#[derive(Clone, Debug, PartialEq)]
pub struct Time {
    pub name: String,
    /// Seconds, without the marks inside.
    pub own: f64,
    pub count: usize,
    /// On the thread with the window.
    pub main: bool,
}

impl Thread {
    /// Its marks as pairs: what began before the recording is left out, and what goes on ends with it.
    pub fn steps(&self, end: u64) -> Vec<(u64, Step)> {
        let mut depth = 0;
        let mut steps = Vec::with_capacity(self.marks.len());
        for mark in &self.marks {
            match mark.name {
                Some(name) => {
                    depth += 1;
                    steps.push((mark.at, Step::Begin(name)));
                }
                None if depth > 0 => {
                    depth -= 1;
                    steps.push((mark.at, Step::End));
                }
                None => {}
            }
        }
        steps.extend((0..depth).map(|_| (end, Step::End)));
        steps
    }

    /// The first thread of a program has the program's number.
    pub fn is_main(&self) -> bool {
        self.number as u32 == std::process::id()
    }
}

impl Recording {
    pub fn seconds(&self) -> f64 {
        (self.end - self.began) as f64 / 1e9
    }

    pub fn threads(&self) -> usize {
        self.threads.len()
    }

    /// Where the time went, the most first.
    pub fn times(&self) -> Vec<Time> {
        let mut sums: HashMap<(u32, bool), (u64, usize)> = HashMap::new();
        for thread in &self.threads {
            let main = thread.is_main();
            // open marks, and the time since the last step belongs to the last of them
            let mut open: Vec<u32> = Vec::new();
            let mut last = 0;
            for (at, step) in thread.steps(self.end) {
                if let Some(name) = open.last() {
                    sums.entry((*name, main)).or_default().0 += at.saturating_sub(last);
                }
                last = at;
                match step {
                    Step::Begin(name) => {
                        sums.entry((name, main)).or_default().1 += 1;
                        open.push(name);
                    }
                    Step::End => drop(open.pop()),
                }
            }
        }
        let times = sums.into_iter().map(|((name, main), (own, count))| Time {
            name: self.names[name as usize].0.clone(),
            own: own as f64 / 1e9,
            count,
            main,
        });
        let mut times: Vec<Time> = times.collect();
        times.sort_by(|a, b| b.own.total_cmp(&a.own).then_with(|| a.name.cmp(&b.name)));
        times
    }

    /// Middle and longest slice on a track without a thread, in seconds.
    pub fn track(&self, name: &str) -> Option<[f64; 2]> {
        let own = self.slices.iter().filter(|slice| slice.0 == name);
        let mut long: Vec<u64> = own.map(|slice| slice.3 - slice.2).collect();
        long.sort_unstable();
        let last = *long.last()?;
        Some([long[long.len() / 2], last].map(|ns| ns as f64 / 1e9))
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use std::time::Duration;

    /// One recording at a time, as there is only one collector.
    pub fn alone() -> MutexGuard<'static, ()> {
        static ONE: Mutex<()> = Mutex::new(());
        lock(&ONE)
    }

    fn work(ms: u64) {
        std::thread::sleep(Duration::from_millis(ms));
    }

    fn drawn() {
        profiling::function_scope!();
        profiling::scope!("inside");
        work(4);
    }

    #[test]
    fn marks_of_all_threads() {
        let _one = alone();
        // nobody listens
        drawn();
        assert!(stop().is_none());
        profiling::scope!("begun before");
        start();
        assert!(is_on());
        for shape in ["round", "square"] {
            profiling::scope!("shape", shape);
            drawn();
            profiling::finish_frame!();
        }
        let named = std::thread::Builder::new().name("helper".into());
        let helper = named.spawn(|| {
            crate::scope!("help");
            work(3);
        });
        helper.unwrap().join().unwrap();
        count("load", Unit::Percent, 12.5);
        slice("card", "window", 1000, 3000);
        assert_eq!(frames(), 2);
        let end = {
            crate::scope!("never ended");
            work(2);
            stop().unwrap()
        };
        assert!(!is_on() && stop().is_none());
        assert!((0.012..2.0).contains(&end.seconds()) && !end.full);
        let times = end.times();
        let time = |name: &str| {
            let found = times.iter().find(|it| it.name == name);
            found
                .unwrap_or_else(|| panic!("{name} in {times:?}"))
                .clone()
        };
        assert_eq!(times[0].name, "inside");
        assert!(time("inside").own >= 0.008 && time("inside").count == 2);
        // its own time is what is not inside
        assert!(time("drawn").own < 0.004 && time("drawn").count == 2);
        assert_eq!(time("shape: round").count + time("shape: square").count, 2);
        assert!(time("help").own >= 0.003);
        assert!(time("never ended").own >= 0.002);
        assert!(!times.iter().any(|it| it.name == "begun before"));
        assert_eq!(end.track("card"), Some([2e-6, 2e-6]));
        assert_eq!(end.track("other"), None);
        // the next one begins empty
        start();
        assert!(stop().unwrap().times().is_empty());
    }

    #[test]
    fn names_are_short() {
        for (path, name) in [
            ("eframe::native::run::run_native", "run_native"),
            ("egui::context::Context::run_ui", "Context::run_ui"),
            ("a::Window::draw::{{closure}}", "Window::draw"),
            ("a::Window<'_>::draw::<T>", "Window::draw"),
            (
                "<a::Window<T> as b::Handler<c::Event>>::draw",
                "Window::draw",
            ),
            ("main", "main"),
        ] {
            assert_eq!(short(path), name);
        }
    }
}
