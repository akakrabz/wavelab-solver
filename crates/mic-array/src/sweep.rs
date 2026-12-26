//! Sweeps and Monte Carlo runs over the sizes of a scene, the frequency and the temperature.

use crate::chance::{rank_correlation, sure_share};
use crate::solve::{air, fine, free_memory, Ask, Solver};
use crate::{percentile, Beam, Echoes, Free, Hears, Listed, Mode, Random, C64};
use parts::{Detail, Scene, V3};
use serde::{Deserialize, Serialize};
use sound_solver::{memory, Options, Progress, Stop};
use std::collections::{BTreeMap, HashSet};
use std::fmt::Write as _;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

/// Goes through `count` even values, both ends included.
///
/// `what` is a name of [`Scene::names`] (metres, radians), `frequency` (Hz), `temperature` (°C), or
/// `m3.gain` (dB) and `m3.phase` (radians) for an error of microphone m3. A `*` stands for any
/// text: `c*.height` sets all cans.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Steps {
    pub what: String,
    pub from: f64,
    pub to: f64,
    pub count: usize,
}

/// Changes at random around the value in the scene; names and units as in [`Steps`].
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Spread {
    pub what: String,
    pub kind: Spreading,
    /// Standard deviation, or half the width of the even spread.
    pub size: f64,
    /// All names that `what` stands for change by the same amount.
    pub together: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Spreading {
    Normal,
    Uniform,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Vary {
    /// One or two; with two, every value of the first with every value of the second.
    Steps(Vec<Steps>),
    Chance {
        spreads: Vec<Spread>,
        runs: usize,
        seed: u64,
    },
}

/// What the beamformer steers with.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Knows {
    /// Places and speed of sound only.
    #[default]
    Ideal,
    /// Patterns solved for the scene as it is drawn.
    Drawn,
    /// Patterns solved for each run: a perfect calibration of every board.
    Own,
}

/// A sweep, ready to run.
#[derive(Clone, Debug)]
pub struct Plan {
    /// As drawn; the runs change a copy.
    pub scene: Scene,
    pub frequencies: Vec<f64>,
    pub celsius: f64,
    /// None: [`fine`] with 4 edges per wavelength, enough for copies above −35 dB.
    pub detail: Option<Detail>,
    pub options: Options,
    pub mode: Mode,
    pub knows: Knows,
    /// The beamformer is told each run's microphone places and temperature (a change of design);
    /// otherwise it goes by the scene as drawn (a tolerance).
    pub told: bool,
    pub echoes: Echoes,
    pub vary: Vary,
    /// Runs at the same time; None: as many as processor and memory allow.
    pub jobs: Option<usize>,
}

/// A column of the table. All numbers of a [`Run`] are in these units.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Column {
    pub name: String,
    pub unit: String,
}

impl Column {
    fn new(name: impl Into<String>, unit: &str) -> Self {
        Self {
            name: name.into(),
            unit: unit.into(),
        }
    }

    /// `c1.x (mm)`
    pub fn label(&self) -> String {
        if self.unit.is_empty() {
            self.name.clone()
        } else {
            format!("{} ({})", self.name, self.unit)
        }
    }
}

/// One finished run.
#[derive(Clone, Debug, PartialEq)]
pub struct Run {
    /// From 0.
    pub number: usize,
    /// [`Table::inputs`]: the value for steps, the change for a random spread.
    pub inputs: Vec<f64>,
    /// [`Table::outputs`], or why this run gave nothing.
    pub figures: Result<Vec<f64>, String>,
}

/// Places of the main figures in [`Table::outputs`]; two per microphone follow.
pub mod figure {
    /// False copies as the beamformer shows them, dB: median and worst over the echo directions.
    pub const TYPICAL: usize = 0;
    pub const WORST: usize = 1;
    /// What the bodies add to them, without the array's own side lobes, dB.
    pub const TYPICAL_ADDED: usize = 2;
    pub const WORST_ADDED: usize = 3;
    /// Largest pointing error over the echo directions, degrees.
    pub const OFF: usize = 4;
    /// Sum of all microphones for an echo from straight ahead over one microphone in open air, dB.
    pub const GAIN: usize = 5;
    /// Width of that echo's peak 3 dB down, degrees.
    pub const WIDTH: usize = 6;
    /// Level (dB) of the first microphone against the steering, straight ahead; then its phase
    /// (degrees), the second one's level, and so on.
    pub const MICS: usize = 7;
}

/// The columns of [`Run::figures`].
pub fn outputs(mics: &[String]) -> Vec<Column> {
    let mut out = vec![
        Column::new("typical copy", "dB"),
        Column::new("worst copy", "dB"),
        Column::new("typical copy, bodies only", "dB"),
        Column::new("worst copy, bodies only", "dB"),
        Column::new("pointing error", "°"),
        Column::new("front gain", "dB"),
        Column::new("width", "°"),
    ];
    for m in mics {
        out.push(Column::new(format!("{m} level"), "dB"));
        out.push(Column::new(format!("{m} phase"), "°"));
    }
    out
}

/// The figures of one beam, in the order of [`outputs`].
pub fn figures(beam: &Beam, echoes: &Echoes, stop: &Stop) -> Result<Vec<f64>, String> {
    let survey = beam.survey(echoes, stop)?;
    let front = beam.echo(0.0, 0.0)?;
    let mut out = vec![
        survey.heard.typical,
        survey.heard.worst,
        survey.added.typical,
        survey.added.worst,
        survey.worst_off().to_degrees(),
        front.gain,
        front.width.map_or(f64::NAN, f64::to_degrees),
    ];
    for (level, phase) in beam.errors(0.0, 0.0)? {
        out.extend([level, phase.to_degrees()]);
    }
    Ok(out)
}

/// The finished runs of a plan.
#[derive(Clone, Debug, PartialEq)]
pub struct Table {
    pub inputs: Vec<Column>,
    pub outputs: Vec<Column>,
    /// In the order of their numbers.
    pub runs: Vec<Run>,
    /// How many the plan has; fewer in `runs` if it was stopped.
    pub planned: usize,
    /// One line on what was run, for the head of the file.
    pub about: String,
}

/// A figure is good up to, or from, a value.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Limit {
    Most(f64),
    Least(f64),
}

/// One figure over all runs.
#[derive(Clone, Debug, PartialEq)]
pub struct Summary {
    pub count: usize,
    pub failed: usize,
    pub mean: f64,
    /// Standard deviation.
    pub spread: f64,
    pub least: f64,
    /// 5, 50 and 95 of 100 runs lie below.
    pub low: f64,
    pub middle: f64,
    pub high: f64,
    pub most: f64,
    /// Share of runs within the limit and its 95 % interval; a failed run is not within it.
    pub good: Option<(f64, f64, f64)>,
    /// What moves the figure, strongest first.
    pub drivers: Vec<Driver>,
    /// Rank correlations smaller than this are likely chance (95 %).
    pub chance: f64,
}

/// How one input moves a figure: Spearman's rank correlations.
#[derive(Clone, Debug, PartialEq)]
pub struct Driver {
    pub input: usize,
    /// With the input itself: more of it, more of the figure.
    pub signed: f64,
    /// With the size of its change, either way: a figure that suffers on both sides.
    pub size: f64,
}

impl Driver {
    pub fn strength(&self) -> f64 {
        self.signed.abs().max(self.size.abs())
    }
}

/// What a run changes besides the scene.
#[derive(Clone, Debug, PartialEq)]
struct Case {
    scene: Scene,
    frequencies: Vec<f64>,
    celsius: f64,
    /// dB and radians per microphone.
    gains: Vec<(f64, f64)>,
}

impl Case {
    fn matches(pattern: &str, name: &str) -> bool {
        let mut pieces = pattern.split('*');
        let first = pieces.next().unwrap_or("");
        let Some(mut rest) = name.strip_prefix(first) else {
            return false;
        };
        let mut last = None;
        for piece in pieces {
            last = Some(piece);
            match rest.find(piece) {
                Some(i) => rest = &rest[i + piece.len()..],
                None => return false,
            }
        }
        match last {
            None => rest.is_empty(),
            Some(piece) => piece.is_empty() || name.ends_with(piece),
        }
    }

    /// Every name that can be varied.
    fn names(&self) -> Vec<String> {
        let mut all = self.scene.names();
        for p in &self.scene.ports {
            all.push(format!("{}.gain", p.name));
            all.push(format!("{}.phase", p.name));
        }
        all.extend(["frequency".into(), "temperature".into()]);
        all
    }

    fn find(&self, what: &str) -> Result<Vec<String>, String> {
        let mut found = self.names();
        found.retain(|n| Self::matches(what, n));
        if found.is_empty() {
            return Err(format!(
                "nothing here is called {what}; try a name like board.width, c1.x, c*.height, \
                 frequency or temperature"
            ));
        }
        Ok(found)
    }

    fn middle(&self) -> f64 {
        self.frequencies.iter().sum::<f64>() / self.frequencies.len().max(1) as f64
    }

    fn get(&self, name: &str) -> f64 {
        match name {
            "frequency" => self.middle(),
            "temperature" => self.celsius,
            _ => self.scene.get(name).unwrap_or(0.0),
        }
    }

    fn set(&mut self, name: &str, value: f64) {
        match name {
            "frequency" => {
                let shift = value - self.middle();
                self.frequencies.iter_mut().for_each(|f| *f += shift);
            }
            "temperature" => self.celsius = value,
            _ => {
                if self.scene.set(name, value) {
                    return;
                }
                let Some((mic, what)) = name.rsplit_once('.') else {
                    return;
                };
                if let Some(i) = self.scene.ports.iter().position(|p| p.name == mic) {
                    match what {
                        "gain" => self.gains[i].0 = value,
                        "phase" => self.gains[i].1 = value,
                        _ => {}
                    }
                }
            }
        }
    }

    fn check(&self) -> Result<(), String> {
        if self.frequencies.iter().any(|f| *f <= 0.0 || !f.is_finite()) {
            return Err("the frequency must be above 0".into());
        }
        if !(-60.0..=80.0).contains(&self.celsius) {
            return Err(format!(
                "the temperature is {:.1} °C; −60 to 80 °C make sense here",
                self.celsius
            ));
        }
        Ok(())
    }

    fn factors(&self) -> Vec<C64> {
        let one = |(gain, phase): &(f64, f64)| C64::from_polar(10f64.powf(gain / 20.0), *phase);
        self.gains.iter().map(one).collect()
    }
}

/// Unit shown for a name, and what to multiply the SI value with.
fn unit(name: &str) -> (&'static str, f64) {
    let last = name.rsplit('.').next().unwrap_or(name);
    match last {
        "frequency" => ("Hz", 1.0),
        "temperature" => ("°C", 1.0),
        "gain" => ("dB", 1.0),
        "phase" | "turn" => ("°", 180.0 / std::f64::consts::PI),
        "scale" => ("", 1.0),
        _ => ("mm", 1e3),
    }
}

/// One independent number per run and the names it moves.
struct Knob {
    names: Vec<String>,
    column: Column,
    scale: f64,
}

impl Plan {
    pub fn new(scene: Scene, vary: Vary) -> Self {
        Self {
            scene,
            frequencies: vec![40e3],
            celsius: 20.0,
            detail: None,
            options: Options::default(),
            mode: Mode::default(),
            knows: Knows::default(),
            told: false,
            echoes: Echoes::default(),
            vary,
            jobs: None,
        }
    }

    fn drawn(&self) -> Case {
        Case {
            gains: vec![(0.0, 0.0); self.scene.ports.len()],
            scene: self.scene.clone(),
            frequencies: self.frequencies.clone(),
            celsius: self.celsius,
        }
    }

    fn knobs(&self) -> Result<Vec<Knob>, String> {
        let drawn = self.drawn();
        let knob = |label: &str, names: Vec<String>, change: bool| {
            let (unit, scale) = unit(&names[0]);
            let label = if change {
                format!("change of {label}")
            } else {
                label.into()
            };
            Knob {
                names,
                column: Column::new(label, unit),
                scale,
            }
        };
        let mut out = Vec::new();
        match &self.vary {
            Vary::Steps(all) => {
                if all.is_empty() || all.len() > 2 {
                    return Err("a sweep goes over one or two values".into());
                }
                for s in all {
                    if s.count == 0 || !s.from.is_finite() || !s.to.is_finite() {
                        return Err(format!("the sweep of {} has no values", s.what));
                    }
                    out.push(knob(&s.what, drawn.find(&s.what)?, false));
                }
            }
            Vary::Chance { spreads, runs, .. } => {
                if spreads.is_empty() || *runs == 0 {
                    return Err(
                        "nothing changes at random: add a spread and at least one run".into(),
                    );
                }
                for s in spreads {
                    if s.size < 0.0 || !s.size.is_finite() {
                        return Err(format!("the spread of {} must be 0 or more", s.what));
                    }
                    let names = drawn.find(&s.what)?;
                    if s.together {
                        out.push(knob(&s.what, names, true));
                    } else {
                        for n in names {
                            let label = n.clone();
                            out.push(knob(&label, vec![n], true));
                        }
                    }
                }
            }
        }
        Ok(out)
    }

    pub fn inputs(&self) -> Result<Vec<Column>, String> {
        Ok(self.knobs()?.into_iter().map(|k| k.column).collect())
    }

    pub fn outputs(&self) -> Vec<Column> {
        let names: Vec<String> = self.scene.ports.iter().map(|p| p.name.clone()).collect();
        outputs(&names)
    }

    pub fn count(&self) -> usize {
        match &self.vary {
            Vary::Steps(all) => all.iter().map(|s| s.count).product(),
            Vary::Chance { runs, .. } => *runs,
        }
    }

    /// The numbers of every run, SI. Drawn before anything runs, so the order of the work and the
    /// number of runs change nothing in them.
    fn draws(&self, knobs: &[Knob]) -> Vec<Vec<f64>> {
        match &self.vary {
            Vary::Steps(all) => {
                let value = |s: &Steps, i: usize| {
                    let last = s.count.max(2) as f64 - 1.0;
                    s.from + (s.to - s.from) * i as f64 / last
                };
                let inner = all.get(1).map_or(1, |s| s.count);
                (0..self.count())
                    .map(|i| {
                        let at = [i / inner, i % inner];
                        all.iter().zip(at).map(|(s, i)| value(s, i)).collect()
                    })
                    .collect()
            }
            Vary::Chance {
                spreads,
                runs,
                seed,
            } => {
                let drawn = self.drawn();
                let mut size = Vec::with_capacity(knobs.len());
                for s in spreads {
                    let names = drawn.find(&s.what).map_or(1, |n| n.len());
                    let own = if s.together { 1 } else { names };
                    size.extend(std::iter::repeat_n((s.kind, s.size), own));
                }
                let mut random = Random::new(*seed);
                let mut draw = |(kind, size): &(Spreading, f64)| match kind {
                    Spreading::Normal => size * random.normal(),
                    Spreading::Uniform => {
                        // two steps as well, so that kinds can be changed one by one
                        let v = size * (2.0 * random.even() - 1.0);
                        random.even();
                        v
                    }
                };
                (0..*runs)
                    .map(|_| size.iter().map(&mut draw).collect())
                    .collect()
            }
        }
    }

    fn case(&self, knobs: &[Knob], draw: &[f64]) -> Case {
        let mut case = self.drawn();
        let change = matches!(self.vary, Vary::Chance { .. });
        for (k, v) in knobs.iter().zip(draw) {
            for n in &k.names {
                let base = if change { case.get(n) } else { 0.0 };
                case.set(n, base + v);
            }
        }
        case
    }

    fn about(&self) -> String {
        let kind = match &self.vary {
            Vary::Steps(_) => "sweep".to_string(),
            Vary::Chance { seed, .. } => format!("random runs, seed {seed}"),
        };
        let steering = match (self.knows, self.told) {
            (Knows::Ideal, false) => "ideal steering for the drawn places and temperature",
            (Knows::Ideal, true) => "ideal steering for each run's places and temperature",
            (Knows::Drawn, false) => "steering by the patterns of the drawn board",
            (Knows::Drawn, true) => {
                "steering by the patterns of the drawn board at each run's temperature"
            }
            (Knows::Own, _) => "steering by each run's own patterns",
        };
        let khz: Vec<String> = self
            .frequencies
            .iter()
            .map(|f| format!("{}", f / 1e3))
            .collect();
        format!(
            "{kind}; {} kHz, {} °C; {steering}; {}; echoes from {} directions",
            khz.join(", "),
            self.celsius,
            match self.mode {
                Mode::Sum(t) => format!("sum with {t:?} weights"),
                Mode::Corrected(t) => format!("corrected sum with {t:?} weights"),
                Mode::Sharp { loading, smooth } =>
                    format!("sharp mode, loading {loading} dB, subarrays of {smooth}"),
                Mode::Sparse { most } => format!("sparse mode, at most {most} directions"),
            },
            self.echoes.len()
        )
    }

    /// Run everything with the solver. `each` gets the runs as they finish, from several threads.
    /// When stopped, the finished runs are kept.
    pub fn run(&self, each: &(dyn Fn(&Run) + Sync), stop: &Stop) -> Result<Table, String> {
        self.run_watched(each, &|_| {}, stop)
    }

    /// The same, telling also how far the solve at work is.
    pub fn run_watched(
        &self,
        each: &(dyn Fn(&Run) + Sync),
        progress: &(dyn Fn(Progress) + Sync),
        stop: &Stop,
    ) -> Result<Table, String> {
        let solver = Solver::new(self.options.clone());
        let solve = |ask: &Ask| solver.listen(ask, progress);
        let jobs = match self.jobs {
            Some(n) => n.max(1),
            None => {
                let mesh = parts::mesh(&self.scene, &self.detail_for(&self.drawn()))?;
                side_by_side(mesh.nodes.len())
            }
        };
        self.run_with(&solve, jobs, each, stop)
    }

    fn detail_for(&self, case: &Case) -> Detail {
        if let Some(detail) = &self.detail {
            return detail.clone();
        }
        // a microphone that moves by less than its own size keeps the mesh, and with it the matrix
        let near = |(a, b): (&parts::Port, &parts::Port)| {
            (a.x - b.x).abs() < b.radius && (a.y - b.y).abs() < b.radius && a.radius == b.radius
        };
        let ports = case.scene.ports.iter().zip(&self.scene.ports);
        let scene = if ports.clone().all(near) {
            &self.scene
        } else {
            &case.scene
        };
        let highest = case.frequencies.iter().copied().fold(1.0, f64::max);
        fine(scene, air(case.celsius).c, highest, 4.0)
    }

    /// The same with any other way to find what the microphones hear.
    pub fn run_with(
        &self,
        solve: &(dyn Fn(&Ask) -> Result<Listed, String> + Sync),
        jobs: usize,
        each: &(dyn Fn(&Run) + Sync),
        stop: &Stop,
    ) -> Result<Table, String> {
        let knobs = self.knobs()?;
        let draws = self.draws(&knobs);
        let drawn = self.drawn();
        if self.scene.ports.len() < 2 {
            return Err("the scene needs at least two microphones".into());
        }
        let places =
            |c: &Case| -> Vec<V3> { c.scene.ports.iter().map(|p| c.scene.place(p).0).collect() };
        let far = |case: &Case, looks: bool| -> Result<Arc<Listed>, String> {
            // the beamformer looks and the echoes come in the directions of the drawn array
            let front = Echoes::flat(0.0, 1);
            let (mut to, see) = Beam::asks(&places(&drawn), &self.echoes, None);
            let (ahead, across) = Beam::asks(&places(&drawn), &front, None);
            to.extend(ahead);
            if looks {
                to.extend(see);
                to.extend(across);
            }
            let mut seen = HashSet::new();
            to.retain(|d| seen.insert(d.map(f64::to_bits)));
            let detail = self.detail_for(case);
            solve(&Ask {
                scene: &case.scene,
                detail: &detail,
                air: air(case.celsius),
                frequencies: &case.frequencies,
                to: &to,
                stop,
            })
            .map(Arc::new)
        };
        // the drawn scene, solved once per frequency and temperature
        let kept: Mutex<BTreeMap<Vec<u64>, Arc<Listed>>> = Mutex::default();
        let of_drawn = |case: &Case| -> Result<Arc<Listed>, String> {
            let mut key = vec![case.celsius.to_bits()];
            key.extend(case.frequencies.iter().map(|f| f.to_bits()));
            let mut kept = kept.lock().map_err(|_| "another run failed")?;
            if let Some(found) = kept.get(&key) {
                return Ok(found.clone());
            }
            let found = far(case, self.knows != Knows::Ideal)?;
            kept.insert(key, found.clone());
            Ok(found)
        };
        let one = |case: &Case| -> Result<Vec<f64>, String> {
            case.check()?;
            let heard = if case.scene == self.scene {
                of_drawn(case)?
            } else {
                far(case, self.knows == Knows::Own)?
            };
            let factors = case.factors();
            let heard = Arc::new((*heard).clone().with_gains(&factors));
            let known: Arc<dyn Hears> = match self.knows {
                Knows::Own => heard.clone(),
                Knows::Ideal => {
                    let from = if self.told { case } else { &drawn };
                    Arc::new(Free {
                        places: places(from),
                        c: air(from.celsius).c,
                        frequencies: case.frequencies.clone(),
                    })
                }
                Knows::Drawn => of_drawn(&Case {
                    frequencies: case.frequencies.clone(),
                    celsius: if self.told {
                        case.celsius
                    } else {
                        self.celsius
                    },
                    ..drawn.clone()
                })?,
            };
            let beam = Beam::new(heard, known, self.mode)?;
            figures(&beam, &self.echoes, stop)
        };
        let next = AtomicUsize::new(0);
        let done: Mutex<Vec<Run>> = Mutex::default();
        let work = || {
            while !stop.stopped() {
                let number = next.fetch_add(1, Ordering::Relaxed);
                let Some(draw) = draws.get(number) else { break };
                let figures = one(&self.case(&knobs, draw));
                if stop.stopped() {
                    break;
                }
                let inputs = draw.iter().zip(&knobs).map(|(v, k)| v * k.scale).collect();
                let run = Run {
                    number,
                    inputs,
                    figures,
                };
                each(&run);
                if let Ok(mut done) = done.lock() {
                    done.push(run);
                }
            }
        };
        std::thread::scope(|s| {
            for _ in 1..jobs.clamp(1, draws.len().max(1)) {
                s.spawn(work);
            }
            work();
        });
        let mut runs = done.into_inner().unwrap_or_default();
        runs.sort_by_key(|r| r.number);
        Ok(Table {
            inputs: knobs.into_iter().map(|k| k.column).collect(),
            outputs: self.outputs(),
            runs,
            planned: draws.len(),
            about: self.about(),
        })
    }
}

/// Runs that fit side by side. A big factorisation uses all processors by itself.
fn side_by_side(unknowns: usize) -> usize {
    let processors = std::thread::available_parallelism().map_or(1, |n| n.get());
    let fit = (0.6 * free_memory() / memory(unknowns) as f64) as usize;
    if unknowns > 4000 {
        1
    } else {
        fit.clamp(1, processors)
    }
}

impl Table {
    /// One column over the runs that gave something: inputs of those runs and the figure.
    fn good(&self, output: usize) -> (Vec<&Run>, Vec<f64>) {
        let value = |r: &Run| r.figures.as_ref().ok()?.get(output).copied();
        self.runs
            .iter()
            .filter_map(|r| Some((r, value(r).filter(|v| v.is_finite())?)))
            .unzip()
    }

    /// Mean, spread and drivers of one output. None if no run gave it.
    pub fn summary(&self, output: usize, limit: Option<Limit>) -> Option<Summary> {
        let (runs, v) = self.good(output);
        if v.is_empty() {
            return None;
        }
        let n = v.len() as f64;
        let mean = v.iter().sum::<f64>() / n;
        let square: f64 = v.iter().map(|x| (x - mean).powi(2)).sum();
        let mut drivers: Vec<Driver> = (0..self.inputs.len())
            .map(|input| {
                let x: Vec<f64> = runs.iter().map(|r| r.inputs[input]).collect();
                let size: Vec<f64> = x.iter().map(|v| v.abs()).collect();
                let one_way = x.iter().all(|v| *v >= 0.0) || x.iter().all(|v| *v <= 0.0);
                Driver {
                    input,
                    signed: rank_correlation(&x, &v),
                    size: if one_way {
                        0.0
                    } else {
                        rank_correlation(&size, &v)
                    },
                }
            })
            .collect();
        drivers.sort_by(|a, b| b.strength().total_cmp(&a.strength()));
        let good = limit.map(|limit| {
            let fits = |x: &&f64| match limit {
                Limit::Most(m) => **x <= m,
                Limit::Least(m) => **x >= m,
            };
            let (good, all) = (v.iter().filter(fits).count(), self.runs.len());
            let (low, high) = sure_share(good, all);
            (good as f64 / all as f64, low, high)
        });
        Some(Summary {
            count: v.len(),
            failed: self.runs.len() - v.len(),
            mean,
            spread: if v.len() > 1 {
                (square / (n - 1.0)).sqrt()
            } else {
                0.0
            },
            least: percentile(&v, 0.0),
            low: percentile(&v, 5.0),
            middle: percentile(&v, 50.0),
            high: percentile(&v, 95.0),
            most: percentile(&v, 100.0),
            good,
            drivers,
            chance: 1.96 / (n - 1.0).max(1.0).sqrt(),
        })
    }

    /// A line on what was run, a header with units, then a row per run.
    pub fn csv(&self) -> String {
        let mut out = format!("# {}\n", self.about);
        if self.runs.len() < self.planned {
            let _ = writeln!(
                out,
                "# stopped after {} of {}",
                self.runs.len(),
                self.planned
            );
        }
        let labels = self.inputs.iter().chain(&self.outputs).map(Column::label);
        let quoted = labels.map(|l| {
            if l.contains(',') {
                format!("\"{l}\"")
            } else {
                l
            }
        });
        let _ = writeln!(out, "run,{},problem", quoted.collect::<Vec<_>>().join(","));
        for r in &self.runs {
            let _ = write!(out, "{}", r.number + 1);
            for v in &r.inputs {
                let _ = write!(out, ",{v}");
            }
            match &r.figures {
                Ok(v) => {
                    for v in v {
                        let _ = write!(out, ",{v}");
                    }
                    out.push_str(",\n");
                }
                Err(e) => {
                    let empty = ",".repeat(self.outputs.len());
                    let _ = writeln!(out, "{empty},\"{}\"", e.replace('"', "'"));
                }
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Bodies, Body};
    use parts::Shape;

    /// Every can as a small scatterer: not true, but quick, and it moves with the scene.
    fn dots(ask: &Ask) -> Result<Listed, String> {
        let s = ask.scene;
        let cans = s.parts.iter().filter_map(|p| match p.shape {
            Shape::Can { diameter, height } => Some(Body::Dot {
                at: [p.x, p.y, 0.5 * height],
                size: 0.5 * diameter,
            }),
            _ => None,
        });
        let bodies = Bodies {
            free: Free {
                places: s.ports.iter().map(|p| s.place(p).0).collect(),
                c: ask.air.c,
                frequencies: ask.frequencies.to_vec(),
            },
            bodies: cans.collect(),
        };
        let mut response = Vec::new();
        for f in 0..ask.frequencies.len() {
            response.extend(bodies.hear(f, ask.to)?);
        }
        let Free {
            places,
            c,
            frequencies,
        } = bodies.free;
        Listed::new(places, c, frequencies, ask.to, response)
    }

    fn spread(what: &str, size: f64, together: bool) -> Spread {
        Spread {
            what: what.into(),
            kind: Spreading::Normal,
            size,
            together,
        }
    }

    fn chance(spreads: Vec<Spread>, runs: usize, seed: u64) -> Plan {
        let vary = Vary::Chance {
            spreads,
            runs,
            seed,
        };
        Plan {
            echoes: Echoes::flat(1.0, 9),
            ..Plan::new(Scene::bat16(), vary)
        }
    }

    fn run(plan: &Plan, jobs: usize) -> Table {
        plan.run_with(&dots, jobs, &|_| {}, &Stop::default())
            .unwrap()
    }

    #[test]
    fn stars_stand_for_any_text() {
        let yes = [
            ("c*.x", "c12.x"),
            ("*", "frequency"),
            ("m*.gain", "m3.gain"),
            ("c1.x", "c1.x"),
        ];
        let no = [
            ("c*.x", "c1.y"),
            ("c1.x", "c1.xx"),
            ("c*.x", "board.x"),
            ("*.x", "x"),
        ];
        assert!(yes.iter().all(|(p, n)| Case::matches(p, n)));
        assert!(no.iter().all(|(p, n)| !Case::matches(p, n)));
    }

    #[test]
    fn two_steps_go_through_every_pair() {
        let step = |what: &str, from, to, count| Steps {
            what: what.into(),
            from,
            to,
            count,
        };
        let mut plan = chance(Vec::new(), 1, 0);
        plan.vary = Vary::Steps(vec![
            step("c1.x", -0.03, -0.02, 2),
            step("frequency", 39e3, 41e3, 3),
        ]);
        let t = run(&plan, 2);
        // with a second frequency the figures are means of both
        plan.frequencies = vec![40e3, 40e3];
        let twice = run(&plan, 2);
        let close = |a: &Run, b: &Run| {
            let all = a.figures.iter().flatten().zip(b.figures.iter().flatten());
            all.map(|(a, b)| (a - b).abs()).fold(0.0, f64::max) < 1e-6
        };
        assert!(t.runs.iter().zip(&twice.runs).all(|(a, b)| close(a, b)));
        let inputs: Vec<_> = t.runs.iter().map(|r| r.inputs.clone()).collect();
        assert_eq!(inputs.len(), 6);
        assert_eq!(inputs[1], [-30.0, 40e3]);
        assert_eq!(inputs[5], [-20.0, 41e3]);
        assert_eq!(t.inputs[0].label(), "c1.x (mm)");
        assert!(t.runs.iter().all(|r| r.figures.is_ok()));
        let csv = t.csv();
        let rows: Vec<&str> = csv.lines().filter(|l| !l.starts_with('#')).collect();
        assert_eq!(rows.len(), 7);
        let commas = |l: &str| l.matches(',').count();
        // two names have a comma inside
        assert!(rows[1..].iter().all(|r| commas(r) == commas(rows[0]) - 2));
    }

    #[test]
    fn the_same_seed_gives_the_same_runs_in_any_order() {
        let plan = |runs, seed| chance(vec![spread("c*.x", 1e-3, false)], runs, seed);
        let (a, b) = (run(&plan(12, 5), 1), run(&plan(12, 5), 3));
        assert_eq!(a, b);
        assert_ne!(a.runs[0].inputs, run(&plan(1, 6), 1).runs[0].inputs);
        // more runs go on where fewer stop
        assert_eq!(run(&plan(4, 5), 1).runs[..], a.runs[..4]);
    }

    #[test]
    fn a_group_moves_as_one() {
        let seen = Mutex::new(Vec::new());
        let solve = |ask: &Ask| {
            let at = |n: &str| ask.scene.get(n).unwrap();
            seen.lock()
                .unwrap()
                .push([at("c1.x") + 0.03, at("c2.x") + 0.012, at("c3.x") - 0.032]);
            dots(ask)
        };
        let plan = chance(vec![spread("c*.x", 1e-3, true)], 5, 1);
        let t = plan.run_with(&solve, 1, &|_| {}, &Stop::default()).unwrap();
        assert_eq!(t.inputs.len(), 1);
        for (moved, r) in seen.lock().unwrap().iter().zip(&t.runs) {
            assert!(
                moved.iter().all(|m| (m * 1e3 - r.inputs[0]).abs() < 1e-9),
                "{moved:?}"
            );
        }
    }

    /// With σ of phase error on each microphone, what is left after the common phase spreads by
    /// σ·√(1 − 1/n); gains are found again exactly.
    #[test]
    fn microphone_errors_come_out_as_they_went_in() {
        let sigma = 4f64.to_radians();
        let mut plan = chance(vec![spread("m*.phase", sigma, false)], 400, 11);
        plan.scene.parts.truncate(1);
        plan.echoes = Echoes::flat(0.0, 1);
        let t = run(&plan, 2);
        assert_eq!(t.inputs.len(), 16);
        let s = t.summary(figure::MICS + 1, None).unwrap();
        let expected = 4.0 * (1.0 - 1.0 / 16.0f64).sqrt();
        assert!(
            (s.spread - expected).abs() < 0.45,
            "{} {expected}",
            s.spread
        );
        assert_eq!(t.inputs[s.drivers[0].input].name, "change of m1.phase");
        assert!(s.drivers[0].signed > 0.9 && s.drivers[1].strength() < 0.3);
    }

    #[test]
    fn warm_air_turns_the_beam_as_snell_says() {
        let mut plan = chance(Vec::new(), 1, 0);
        plan.scene.parts.truncate(1);
        plan.vary = Vary::Steps(vec![Steps {
            what: "temperature".into(),
            from: 20.0,
            to: 35.0,
            count: 2,
        }]);
        let t = run(&plan, 1);
        let off = |i: usize| t.runs[i].figures.as_ref().unwrap()[figure::OFF];
        // the phase step along the line is k·d·sin a, so sin a shrinks as c grows
        let edge = 1.0f64;
        let expected = edge - (edge.sin() * (293.15f64 / 308.15).sqrt()).asin();
        assert!(off(0) < 1e-3);
        assert!(
            (off(1) - expected.to_degrees()).abs() < 0.02,
            "{} {expected}",
            off(1)
        );
        plan.told = true;
        let t = run(&plan, 1);
        assert!(t.runs[1].figures.as_ref().unwrap()[figure::OFF] < 1e-3);
    }

    #[test]
    fn a_calibration_holds_for_its_own_board_only() {
        let mut plan = chance(vec![spread("c*.*", 0.5e-3, false)], 6, 2);
        plan.scene.parts.truncate(3);
        let worst = |plan: &Plan| {
            let t = run(plan, 2);
            assert!(
                t.runs.iter().all(|r| r.figures.is_ok()),
                "{:?}",
                t.runs[0].figures
            );
            t.summary(figure::TYPICAL_ADDED, None).unwrap().middle
        };
        let ideal = worst(&plan);
        plan.knows = Knows::Drawn;
        let drawn = worst(&plan);
        println!("ideal {ideal:.1} dB, drawn board {drawn:.1} dB");
        plan.knows = Knows::Own;
        let own = Plan {
            mode: Mode::Sharp {
                loading: 20.0,
                smooth: 0,
            },
            ..plan
        };
        let t = run(&own, 2);
        // a perfect steering vector leaves only the noise floor: −(20 + 12) dB
        let sharp = t.summary(figure::TYPICAL, None).unwrap().middle;
        assert!(sharp < -28.0, "{sharp}");
    }

    /// With the real solver, on a small board.
    #[test]
    fn the_solver_runs_a_plan() {
        let vary = Vary::Chance {
            spreads: vec![
                spread("m*.x", 0.1e-3, false),
                spread("c1.height", 1e-3, true),
            ],
            runs: 2,
            seed: 4,
        };
        let plan = Plan {
            detail: Some(Detail::even(4e-3)),
            frequencies: vec![25e3],
            echoes: Echoes::flat(0.5, 3),
            ..Plan::new(crate::solve::tests::small(), vary)
        };
        let t = plan.run(&|_| {}, &Stop::default()).unwrap();
        assert_eq!((t.runs.len(), t.inputs.len()), (2, 3));
        let gain = |i: usize| t.runs[i].figures.as_ref().unwrap()[figure::GAIN];
        // about 6 dB on a plate, less on a small one; another height, another gain
        assert!(
            gain(0) > 2.0 && gain(0) < 9.0 && gain(0) != gain(1),
            "{}",
            gain(0)
        );
    }

    #[test]
    fn stopping_keeps_what_is_done() {
        let stop = Stop::default();
        let seen = AtomicUsize::new(0);
        let each = |_: &Run| {
            if seen.fetch_add(1, Ordering::Relaxed) == 2 {
                stop.stop();
            }
        };
        let plan = chance(vec![spread("c1.x", 1e-3, false)], 500, 1);
        let t = plan.run_with(&dots, 1, &each, &stop).unwrap();
        assert_eq!((t.runs.len(), t.planned), (3, 500));
        assert!(t.csv().contains("stopped after 3 of 500"));
    }

    #[test]
    fn a_run_that_fails_is_told_and_counted() {
        let solve = |ask: &Ask| {
            if ask.scene.get("c1.x") > Some(-0.03) {
                Err("c1 and c2 overlap".into())
            } else {
                dots(ask)
            }
        };
        let plan = chance(vec![spread("c1.x", 1e-3, false)], 10, 1);
        let t = plan.run_with(&solve, 1, &|_| {}, &Stop::default()).unwrap();
        let s = t.summary(figure::GAIN, Some(Limit::Most(100.0))).unwrap();
        assert!(s.failed > 0 && s.count + s.failed == 10);
        assert!((s.good.unwrap().0 - s.count as f64 / 10.0).abs() < 1e-12);
        assert!(t.csv().contains("\"c1 and c2 overlap\""));
    }

    #[test]
    fn drivers_are_found_even_when_both_ways_hurt() {
        let mut random = Random::new(9);
        let columns = |n: usize| (0..n).map(|i| Column::new(format!("x{i}"), "mm")).collect();
        let runs = (0..200)
            .map(|number| {
                let x: Vec<f64> = (0..3).map(|_| random.normal()).collect();
                let y = 0.3 * x[0] - 3.0 * x[1];
                Run {
                    number,
                    figures: Ok(vec![y, x[2] * x[2]]),
                    inputs: x,
                }
            })
            .collect();
        let t = Table {
            inputs: columns(3),
            outputs: columns(2),
            runs,
            planned: 200,
            about: String::new(),
        };
        let s = t.summary(0, Some(Limit::Most(0.0))).unwrap();
        assert!(s.drivers[0].input == 1 && s.drivers[0].signed < -0.95);
        assert!((s.spread - 9.09f64.sqrt()).abs() < 0.3);
        let (share, low, high) = s.good.unwrap();
        assert!(low < 0.5 && high > 0.5 && (share - 0.5).abs() < 0.1);
        let s = t.summary(1, None).unwrap();
        assert!(s.drivers[0].input == 2 && s.drivers[0].size > 0.999);
        assert!(s.drivers[0].signed.abs() < 0.2);
    }

    #[test]
    fn unknown_names_are_refused_with_a_hint() {
        let plan = chance(vec![spread("can1.x", 1e-3, false)], 3, 1);
        let e = plan
            .run_with(&dots, 1, &|_| {}, &Stop::default())
            .unwrap_err();
        assert!(e.contains("can1.x") && e.contains("c1.x"), "{e}");
    }
}
