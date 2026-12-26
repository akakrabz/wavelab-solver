//! Solving on a thread, and what it will cost.

use mic_array::{Directions, Patterns, C64};
use parts::{Detail, Mesh, Scene, Shape};
use sound_solver::{Method, Options, Progress, Source, Step, Stop, Surface, System};
use std::f64::consts::{PI, TAU};
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::path::PathBuf;
use std::sync::{Arc, Mutex, OnceLock, Weak};
use std::time::{Duration, Instant};

use crate::setup::Inputs;

/// Between directions of the patterns, degrees.
const STEP_DEG: f64 = 2.0;
/// Directions between two looks at the stop switch.
const PART: usize = 2048;

/// Mesh for `per_wave` edges on a wavelength, finer around the microphones.
pub fn detail(scene: &Scene, c: f64, frequency: f64, per_wave: f64) -> Detail {
    mic_array::fine(scene, c, frequency, per_wave)
}

/// Roughly how many unknowns the mesh will have: one per node.
///
/// A closed surface has half as many nodes as triangles, and a triangle whose longest edge is h
/// covers about 0.36 h².
pub fn expected(scene: &Scene, detail: &Detail) -> usize {
    let h = detail.size;
    let grow = (detail.growth - 1.0).max(0.05);
    // nodes on an area with edges of h
    let even = |area: f64| area / (COVER * h * h);
    // a strip as wide as it is thin, and the finer rows beside it until the edges have grown to h
    let thin = |round: f64, t: f64| {
        if t >= h {
            return even(round * t);
        }
        let beside = (1.0 / t - 1.0 / h) / grow - (h - t) / grow / (h * h);
        round / COVER * (1.0 / t + 2.0 * beside)
    };
    let mut nodes = 0.0;
    for p in scene.parts.iter().filter(|p| p.on) {
        nodes += match &p.shape {
            Shape::Board {
                width,
                depth,
                thickness,
                ..
            } => even(2.0 * width * depth) + thin(2.0 * (width + depth), *thickness),
            Shape::Block {
                width,
                depth,
                height,
            } => even(width * depth) + thin(2.0 * (width + depth), *height),
            Shape::Can { diameter, height } => {
                even(PI / 4.0 * diameter * diameter) + thin(PI * diameter, *height)
            }
            Shape::Body { surface, scale, .. } => {
                even(surface.whole_area() * scale * scale).max(surface.nodes.len() as f64)
            }
        };
    }
    for (i, s) in detail.spots.iter().enumerate() {
        let (r, t) = (s.radius, s.size);
        if t >= h {
            continue;
        }
        let inside = PI * r * r / (COVER * t * t);
        // rings round a port by itself, or its share of the rows along a line of ports
        let alone =
            TAU / (COVER * grow) * ((r - t / grow) * (1.0 / t - 1.0 / h) + (h / t).ln() / grow);
        let far = |o: &parts::Spot| parts::norm(parts::sub(o.at, s.at));
        let next = detail.spots.iter().enumerate().filter(|(k, _)| *k != i);
        let next = next.map(|(_, o)| far(o)).fold(f64::INFINITY, f64::min);
        let row = 2.0 * next / (COVER * grow) * (1.0 / t - 1.0 / h);
        nodes += inside + alone.min(row).max(0.0);
    }
    nodes as usize
}

/// Area of a node in squares of the longest edge: triangles of 0.36 h², half as many nodes.
const COVER: f64 = 0.72;

/// Main memory that is free, bytes; none where the system does not say. Looked up once a second.
pub fn free_memory() -> Option<f64> {
    static SEEN: Mutex<Option<(Instant, Option<f64>)>> = Mutex::new(None);
    let mut seen = SEEN.lock().ok()?;
    if let Some((when, free)) = *seen {
        if when.elapsed() < Duration::from_secs(1) {
            return free;
        }
    }
    let read = || {
        let text = std::fs::read_to_string("/proc/meminfo").ok()?;
        let line = text.lines().find(|l| l.starts_with("MemAvailable:"))?;
        let kb: f64 = line.split_whitespace().nth(1)?.parse().ok()?;
        Some(kb * 1024.0)
    };
    let free = read();
    *seen = Some((Instant::now(), free));
    free
}

/// What a solve will take, roughly.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Cost {
    pub unknowns: usize,
    /// The matrix, single precision.
    pub bytes: f64,
    pub seconds: f64,
}

/// Memory and time of a solve with so many unknowns and microphones.
///
/// The time is a guess: factorising as the solver itself predicts it, the rest from processor
/// seconds measured once with 7,948 unknowns, shared by all threads.
pub fn cost(unknowns: usize, mics: usize, method: Method) -> Cost {
    let n = unknowns as f64;
    let threads = std::thread::available_parallelism().map_or(4, |n| n.get()) as f64;
    let (processor, card) = predicted(unknowns, threads);
    let factor = match (method, card) {
        (Method::Auto, Some(card)) => card.min(processor),
        (Method::Card, Some(card)) => card,
        _ => processor,
    };
    let directions = (180.0 / STEP_DEG + 1.0) * (360.0 / STEP_DEG + 1.0);
    let work = n * n * (FILL + SEND * mics as f64) + n * directions * FAR;
    Cost {
        unknowns,
        bytes: sound_solver::memory(unknowns) as f64,
        seconds: factor + work / threads,
    }
}

/// Processor seconds for an entry of the matrix, for the same and one microphone, and for an unknown
/// and one direction.
const FILL: f64 = 0.68e-6;
const SEND: f64 = 0.039e-6;
const FAR: f64 = 1.7e-6;

/// Unknowns for which the machine is asked how long it takes.
const ASKED: usize = 15_000;
/// Its answer: seconds on the processor, and on the card if there is one.
static ANSWER: OnceLock<(f64, Option<f64>)> = OnceLock::new();

/// Find out how fast this machine is, on a thread; until then [`cost`] guesses.
pub fn measure() {
    let ask = || {
        let options = Options {
            libs: LIBS.get().and_then(|find| find()),
            ..Options::default()
        };
        let (processor, card) = sound_solver::dense::predict(ASKED, &options);
        ANSWER.set((processor, card.ok())).ok();
    };
    // without it the guess stays
    std::thread::Builder::new()
        .name("speed".into())
        .spawn(ask)
        .ok();
}

fn predicted(unknowns: usize, threads: f64) -> (f64, Option<f64>) {
    let n = unknowns as f64;
    match ANSWER.get() {
        // LU of a full matrix grows with n³
        Some((p, card)) => {
            let scale = (n / ASKED as f64).powi(3);
            (p * scale, card.map(|c| c * scale))
        }
        // 8/3 n³ real operations, some 12 billion a second and thread
        None => (8.0 / 3.0 * n * n * n / (12e9 * threads), None),
    }
}

/// Something that runs on a thread of its own.
pub struct Job<T> {
    pub stop: Stop,
    pub begun: Instant,
    state: Mutex<State<T>>,
}

struct State<T> {
    now: Option<Progress>,
    /// Time in seconds from the start to the start of each step.
    steps: Vec<(Step, f64)>,
    end: Option<(Result<Arc<T>, String>, Duration)>,
}

impl<T: Send + Sync + 'static> Job<T> {
    pub fn start(
        name: &str,
        work: impl FnOnce(&Self) -> Result<T, String> + Send + 'static,
    ) -> Result<Arc<Self>, String> {
        let job = Arc::new(Self {
            stop: Stop::default(),
            begun: Instant::now(),
            state: Mutex::new(State {
                now: None,
                steps: Vec::new(),
                end: None,
            }),
        });
        let mine = job.clone();
        let run = move || {
            let end = catch_unwind(AssertUnwindSafe(|| work(&mine)));
            let end = end.unwrap_or_else(|_| {
                Err("The solver failed unexpectedly. This is a bug in Wavelab Solver.".into())
            });
            if let Ok(mut s) = mine.state.lock() {
                s.end = Some((end.map(Arc::new), mine.begun.elapsed()));
            }
        };
        let thread = std::thread::Builder::new().name(name.into()).spawn(run);
        thread.map_err(|e| format!("Could not start the solver: {e}"))?;
        Ok(job)
    }

    pub fn tell(&self, p: Progress) {
        if let Ok(mut s) = self.state.lock() {
            if s.steps.last().is_none_or(|l| l.0 != p.step) {
                s.steps.push((p.step, self.begun.elapsed().as_secs_f64()));
            }
            s.now = Some(p);
        }
    }

    pub fn progress(&self) -> Option<Progress> {
        self.state.lock().ok()?.now.clone()
    }

    pub fn ended(&self) -> Option<Result<Arc<T>, String>> {
        self.state.lock().ok()?.end.as_ref().map(|e| e.0.clone())
    }

    pub fn took(&self) -> Option<Duration> {
        self.state.lock().ok()?.end.as_ref().map(|e| e.1)
    }

    /// `Matrix 45 %`
    pub fn words(&self) -> String {
        let step = |s: Step| match s {
            Step::Mesh => "mesh",
            Step::Matrix => "matrix",
            Step::Factor => "factorising",
            Step::Solve => "microphones",
            Step::Refine => "refining",
        };
        match self.progress() {
            None => "starting".into(),
            Some(p) => format!("{} {:.0} %", step(p.step), 100.0 * p.done.clamp(0.0, 1.0)),
        }
    }
}

/// A run that a console can follow.
pub trait Run: Send + Sync {
    /// How far it is.
    fn words(&self) -> String;
    fn stop(&self);
    fn over(&self) -> bool;
    /// What to say at the end; [`Stop::WORDS`] as the error if somebody stopped it.
    fn outcome(&self) -> Result<String, String>;
}

impl Run for Job<Solved> {
    fn words(&self) -> String {
        format!("Solving: {}", Job::words(self))
    }

    fn stop(&self) {
        self.stop.stop();
    }

    fn over(&self) -> bool {
        self.ended().is_some()
    }

    fn outcome(&self) -> Result<String, String> {
        match self.ended() {
            Some(Ok(s)) => Ok(s.summary()),
            Some(Err(e)) if e == Stop::WORDS => Err(e),
            Some(Err(e)) => Err(format!("Could not solve: {e}")),
            None => Err("It is not over yet.".into()),
        }
    }
}

impl Solved {
    /// What the console prints once a solve went well.
    pub fn summary(&self) -> String {
        let n = self.inputs.scene.ports.len();
        let who = if n == 1 {
            "one microphone".into()
        } else {
            format!("{n} microphones")
        };
        format!(
            "Solved for {who} at {}: {} unknowns in {}.",
            lab_ui::fmt::si(self.inputs.frequency, "Hz"),
            crate::panels::thousands(self.mesh.nodes.len()),
            crate::lab::seconds(self.took)
        )
    }
}

/// A scene solved for all its microphones.
pub struct Solved {
    pub inputs: Inputs,
    pub mesh: Arc<Mesh>,
    pub system: System,
    /// Each microphone sending.
    pub surfaces: Vec<Surface>,
    pub patterns: Arc<Patterns>,
    pub took: Duration,
}

/// Volume velocity of a sending microphone, m³/s.
pub const FLOW: f64 = 1e-6;

/// Folder with NVIDIA's libraries, told by the app.
pub static LIBS: OnceLock<fn() -> Option<PathBuf>> = OnceLock::new();

/// Work on `inputs`, telling how far it is.
pub fn solve(
    inputs: &Inputs,
    tell: &(dyn Fn(Progress) + Sync),
    stop: &Stop,
) -> Result<Solved, String> {
    let begun = Instant::now();
    let step = |step, done| tell(Progress { step, done });
    let scene = &inputs.scene;
    if scene.ports.is_empty() {
        return Err("There is no microphone to solve for. Add one first.".into());
    }
    step(Step::Mesh, 0.0);
    let mesh = Arc::new(parts::mesh(scene, &inputs.detail)?);
    stop.check()?;
    let options = Options {
        method: inputs.method,
        libs: LIBS.get().and_then(|find| find()),
    };
    let f = inputs.frequency;
    let system = System::build(mesh.clone(), inputs.air, f, &options, tell, stop)?;
    step(Step::Solve, 0.0);
    let sources = scene.ports.iter().map(|p| {
        let (at, facing) = scene.place(p);
        Source::Piston {
            at,
            facing,
            radius: p.radius,
            velocity: C64::new(FLOW / (PI * p.radius * p.radius), 0.0),
        }
    });
    let surfaces = system.solve(&sources.collect::<Vec<_>>(), stop)?;
    let directions = sphere(STEP_DEG);
    let to = directions.list();
    // reciprocity: far field F of volume velocity Q answers F·4π/(jωρQ) as a microphone
    let unit = 4.0 * PI / (C64::new(0.0, 2.0 * PI * f * inputs.air.rho) * FLOW);
    let on: Vec<&Surface> = surfaces.iter().collect();
    let mut rows = vec![Vec::with_capacity(to.len()); on.len()];
    for (i, some) in to.chunks(PART).enumerate() {
        stop.check()?;
        step(Step::Solve, 0.2 + 0.8 * (i * PART) as f32 / to.len() as f32);
        for (row, far) in rows.iter_mut().zip(system.far_many(&on, some)) {
            row.extend(far.into_iter().map(|v| v * unit));
        }
    }
    let response = rows.into_iter().flatten().collect();
    let patterns = Patterns {
        names: scene.ports.iter().map(|p| p.name.clone()).collect(),
        places: scene.ports.iter().map(|p| scene.place(p).0).collect(),
        frequencies: vec![f],
        directions,
        c: inputs.air.c,
        response,
    };
    Ok(Solved {
        inputs: inputs.clone(),
        mesh,
        system,
        surfaces,
        patterns: Arc::new(patterns),
        took: begun.elapsed(),
    })
}

/// Every direction, both poles and both ends of the turn included.
pub fn sphere(step_deg: f64) -> Directions {
    let n = (180.0 / step_deg).round() as usize;
    let at = |i: usize| i as f64 * PI / n as f64;
    Directions {
        theta: (0..=n).map(at).collect(),
        phi: (0..=2 * n).map(at).collect(),
    }
}

/// The last results, for a picture of the tab that is made elsewhere in this program.
static LAST: Mutex<Option<Weak<Solved>>> = Mutex::new(None);

pub fn publish(s: &Arc<Solved>) {
    if let Ok(mut last) = LAST.lock() {
        *last = Some(Arc::downgrade(s));
    }
}

/// Results for exactly these inputs, if somebody in this program holds them.
pub fn found(inputs: &Inputs) -> Option<Arc<Solved>> {
    let last = LAST.lock().ok()?.as_ref()?.upgrade()?;
    (last.inputs == *inputs).then_some(last)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::setup::Setup;

    #[test]
    fn a_job_ends_stops_and_survives_a_panic() {
        let wait = |job: &Arc<Job<u8>>| loop {
            if let Some(end) = job.ended() {
                return end.map(|n| *n);
            }
            std::thread::sleep(Duration::from_millis(1));
        };
        let job = Job::start("t", |_| Ok(3)).unwrap();
        assert_eq!(wait(&job), Ok(3));
        let job = Job::<u8>::start("t", |j| loop {
            j.stop.check()?;
            std::thread::sleep(Duration::from_millis(1));
        });
        let job = job.unwrap();
        assert_eq!(job.ended().map(|_| ()), None);
        job.stop.stop();
        assert_eq!(wait(&job), Err("stopped".into()));
        let job = Job::<u8>::start("t", |_| panic!("on purpose")).unwrap();
        assert!(wait(&job).unwrap_err().contains("bug"));
    }

    /// The expected number is what the mesher makes, roughly.
    #[test]
    fn the_expected_unknowns_are_about_right() {
        for per_wave in [2.0, 4.0] {
            let s = Setup::default();
            let d = detail(&s.scene, 343.2, 40e3, per_wave);
            let n = parts::mesh(&s.scene, &d).unwrap().nodes.len() as f64;
            let guess = expected(&s.scene, &d) as f64;
            println!("{per_wave}: {n} nodes, {guess} expected");
            assert!((0.8..1.25).contains(&(guess / n)), "{guess} for {n}");
        }
    }
}
