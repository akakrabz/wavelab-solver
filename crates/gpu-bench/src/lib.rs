//! Is the graphics card worth using for field solving?
//!
//! Times NVIDIA's sparse solver cuDSS against the processor on the kind of matrix that Palace hands
//! to its direct solver. The command-line program and a "Benchmark" button in the app call the same
//! function:
//!
//! ```no_run
//! let control = gpu_bench::Control::default(); // share it with the Stop button
//! let report = gpu_bench::run(&gpu_bench::Options::default(), &control, &mut |event| {
//!     // runs on the calling thread: send it to the console or a progress bar
//!     println!("{event}");
//! });
//! println!("{report}");
//! ```
//!
//! `run` blocks for a minute or so, so an app calls it from a worker thread.

pub mod cli;
mod cpu;
pub mod fem;
mod gpu;

use serde::Serialize;
use std::fmt;
use std::path::PathBuf;
use std::sync::atomic::{AtomicI32, Ordering};

/// One frequency step of a sweep is taken as one factorisation and this many solves. Palace solves
/// once per step of its iteration; how many it needs depends on the model, so this is a round guess.
pub const SOLVES_PER_STEP: usize = 50;
/// Answers worse than this are marked as wrong.
const GOOD: f64 = 1e-6;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Size {
    /// A few seconds and well under 1 GB: does it work at all?
    Quick,
    Normal,
    /// Up to about a million unknowns. Needs a card with 8 GB or more.
    Full,
}
impl Size {
    /// Board thickness in cells; the block is `8t x 8t x t`.
    fn boards(self) -> &'static [usize] {
        match self {
            Self::Quick => &[4, 5],
            Self::Normal => &[6, 8, 10],
            Self::Full => &[6, 8, 10, 12, 13],
        }
    }
}

#[derive(Clone, Debug)]
pub struct Options {
    pub size: Size,
    /// Folder with cuBLAS and cuDSS; `None` looks in the system's library folders.
    pub libs: Option<PathBuf>,
    pub cpu: bool,
    pub gpu: bool,
    /// Card memory to leave alone for the desktop, in bytes.
    pub reserve: usize,
}
impl Default for Options {
    fn default() -> Self {
        Self {
            size: Size::Normal,
            libs: None,
            cpu: true,
            gpu: true,
            reserve: 1 << 30,
        }
    }
}

/// Lets another thread end a running benchmark.
#[derive(Default)]
pub struct Control(AtomicI32);
impl Control {
    pub fn stop(&self) {
        self.0.store(1, Ordering::Release);
    }
    pub fn stopped(&self) -> bool {
        self.0.load(Ordering::Acquire) != 0
    }
}

/// Something to show while the benchmark runs.
#[derive(Clone, Debug)]
pub enum Event {
    Started(String),
    /// `done` of `total` steps are finished.
    Step {
        done: usize,
        total: usize,
        what: String,
    },
    Warning(String),
}
impl fmt::Display for Event {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Started(s) => write!(f, "{s}"),
            Self::Step { done, total, what } => write!(f, "[{}/{total}] {what}", done + 1),
            Self::Warning(s) => write!(f, "warning: {s}"),
        }
    }
}

#[derive(Clone, Debug, Serialize)]
pub struct Card {
    pub name: String,
    pub memory_gb: f64,
    pub driver_cuda: String,
    pub cudss: String,
    /// Full-matrix multiplication, billions of operations per second.
    pub single_gflops: f64,
    pub double_gflops: f64,
    /// Copying inside the card, billions of bytes per second read and written.
    pub memory_gbps: f64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Method {
    /// Our multifrontal solver on all cores, double precision.
    Cpu,
    /// cuDSS in double precision, which is what Palace uses.
    GpuDouble,
    /// cuDSS in single precision. As a preconditioner, which is how Palace uses its direct solver,
    /// that is accurate enough; the error in the report is after five repairs in double precision.
    GpuSingle,
}
impl Method {
    fn label(self) -> &'static str {
        match self {
            Self::Cpu => "CPU",
            Self::GpuDouble => "GPU double",
            Self::GpuSingle => "GPU single",
        }
    }
}

#[derive(Clone, Debug, Serialize)]
pub struct Timing {
    pub unknowns: usize,
    pub method: Method,
    /// Ordering and planning, once per mesh.
    pub analysis_s: f64,
    /// Factorisation, once per frequency.
    pub factor_s: f64,
    /// One right-hand side.
    pub solve_s: f64,
    pub residual: f64,
    pub factor_entries: f64,
    pub factor_gflops: f64,
    /// Peak card memory that cuDSS asked for.
    pub card_gb: Option<f64>,
    /// Pivots that cuDSS had to nudge. Many of them mean a poor factor.
    pub perturbed_pivots: Option<usize>,
}
impl Timing {
    /// Seconds for one frequency of a sweep.
    pub fn step_s(&self) -> f64 {
        self.factor_s + SOLVES_PER_STEP as f64 * self.solve_s
    }
    pub fn good(&self) -> bool {
        self.residual < GOOD
    }
}

#[derive(Clone, Debug, Serialize)]
pub struct Report {
    pub version: &'static str,
    pub size: Size,
    pub cpu_threads: usize,
    /// Which of the two were to be timed.
    pub cpu: bool,
    pub gpu: bool,
    pub card: Option<Card>,
    pub timings: Vec<Timing>,
    /// Sizes or parts that did not run, and why.
    pub problems: Vec<String>,
    pub stopped: bool,
}

/// Run the benchmark. Never panics on a missing card or library: the report says what is missing.
pub fn run(options: &Options, control: &Control, on_event: &mut dyn FnMut(Event)) -> Report {
    let mut report = Report {
        version: env!("CARGO_PKG_VERSION"),
        size: options.size,
        cpu_threads: cpu::threads(),
        cpu: options.cpu,
        gpu: options.gpu,
        card: None,
        timings: vec![],
        problems: vec![],
        stopped: false,
    };
    let warn = |report: &mut Report, on_event: &mut dyn FnMut(Event), text: String| {
        on_event(Event::Warning(text.clone()));
        report.problems.push(text);
    };

    let mut card = None;
    if options.gpu {
        match gpu::Gpu::open(options.libs.as_deref()) {
            Ok(g) => {
                on_event(Event::Started(format!(
                    "{} with {:.0} GB, cuDSS {}",
                    g.name,
                    g.memory_total as f64 / 1e9,
                    g.cudss_version
                )));
                card = Some(g);
            }
            Err(e) => warn(&mut report, on_event, e),
        }
    }
    let methods: Vec<Method> = [
        (options.cpu, Method::Cpu),
        (card.is_some(), Method::GpuDouble),
        (card.is_some(), Method::GpuSingle),
    ]
    .into_iter()
    .filter_map(|(on, m)| on.then_some(m))
    .collect();
    let boards = options.size.boards();
    let total = boards.len() * methods.len() + card.is_some() as usize;
    let mut done = 0;

    if let Some(g) = &card {
        on_event(Event::Step {
            done,
            total,
            what: "raw speed of the card".into(),
        });
        done += 1;
        match g
            .multiply_speed()
            .and_then(|(s, d)| Ok((s, d, g.memory_speed()?)))
        {
            Ok((single_gflops, double_gflops, memory_gbps)) => {
                report.card = Some(Card {
                    name: g.name.clone(),
                    memory_gb: g.memory_total as f64 / 1e9,
                    driver_cuda: g.cuda_version.clone(),
                    cudss: g.cudss_version.clone(),
                    single_gflops,
                    double_gflops,
                    memory_gbps,
                })
            }
            Err(e) => warn(&mut report, on_event, format!("raw speed: {e}")),
        }
    }

    // a method that failed once is left out at the larger sizes
    let mut failed: Vec<Method> = vec![];
    'sizes: for &t in boards {
        let problem = fem::board(t, 20.0);
        let n = problem.matrix.n;
        let b = fem::right_hand_side(n);
        for &method in &methods {
            if control.stopped() {
                break 'sizes;
            }
            if failed.contains(&method) {
                done += 1;
                continue;
            }
            on_event(Event::Step {
                done,
                total,
                what: format!("{} unknowns, {}", thousands(n), method.label()),
            });
            done += 1;
            let result = match (method, &card) {
                (Method::Cpu, _) | (_, None) => cpu::run(&problem, &b, 5)
                    .map_err(gpu::Failure::Other)
                    .map(|r| Timing {
                        unknowns: n,
                        method,
                        analysis_s: r.analysis_s,
                        factor_s: r.factor_s,
                        solve_s: r.solve_s,
                        residual: r.residual,
                        factor_entries: r.factor_entries,
                        factor_gflops: r.flops / r.factor_s / 1e9,
                        card_gb: None,
                        perturbed_pivots: None,
                    }),
                (_, Some(g)) => if method == Method::GpuSingle {
                    g.solve::<f32>(&problem.matrix, &b, 10, 5, options.reserve, &control.0)
                } else {
                    g.solve::<f64>(&problem.matrix, &b, 10, 0, options.reserve, &control.0)
                }
                .map(|r| Timing {
                    unknowns: n,
                    method,
                    analysis_s: r.analysis_s,
                    factor_s: r.factor_s,
                    solve_s: r.solve_s,
                    residual: r.residual,
                    factor_entries: r.factor_entries,
                    factor_gflops: r.flops / r.factor_s / 1e9,
                    card_gb: Some(r.peak_bytes as f64 / 1e9),
                    perturbed_pivots: Some(r.perturbed_pivots),
                }),
            };
            match result {
                Ok(timing) => {
                    if !timing.good() {
                        warn(
                            &mut report,
                            on_event,
                            format!(
                                "{} unknowns, {}: wrong answer, relative error {:.0e}",
                                thousands(n),
                                method.label(),
                                timing.residual
                            ),
                        );
                    }
                    report.timings.push(timing);
                }
                Err(_) if control.stopped() => break 'sizes,
                Err(e) => {
                    failed.push(method);
                    let why = match e {
                        gpu::Failure::TooBig { need, free } => {
                            format!(
                                "needs {:.1} GB, {:.1} GB is free and {:.1} GB stays reserved for the desktop",
                                need as f64 / 1e9,
                                free as f64 / 1e9,
                                options.reserve as f64 / 1e9
                            )
                        }
                        gpu::Failure::Other(e) => e,
                    };
                    warn(
                        &mut report,
                        on_event,
                        format!("{} unknowns, {}: {why}", thousands(n), method.label()),
                    );
                }
            }
        }
    }
    report.stopped = control.stopped();
    report
}

impl Report {
    /// How many times faster the card does one frequency step, at the largest size both finished
    /// with a good answer: `(unknowns, cpu seconds, gpu seconds, gpu method)`.
    pub fn comparison(&self, method: Method) -> Option<(usize, f64, f64)> {
        let find = |m, n| {
            self.timings
                .iter()
                .find(|t| t.method == m && t.unknowns == n && t.good())
        };
        self.timings
            .iter()
            .rev()
            .filter(|t| t.method == method && t.good())
            .find_map(|g| {
                find(Method::Cpu, g.unknowns).map(|c| (g.unknowns, c.step_s(), g.step_s()))
            })
    }

    /// Only one of the two was to be timed.
    fn alone(&self, name: &str, method: Method) -> String {
        let mut good = self.timings.iter().filter(|t| t.method == method);
        match good.rfind(|t| t.good()) {
            Some(t) => format!(
                "Only the {name} was timed. One frequency step with {} unknowns takes {} on it.",
                thousands(t.unknowns),
                seconds(t.step_s())
            ),
            None => format!("Only the {name} was to be timed, and it finished no size."),
        }
    }

    pub fn verdict(&self) -> String {
        let Some((n, cpu, gpu)) = self.comparison(Method::GpuDouble) else {
            return match (self.cpu, self.gpu) {
                (true, false) => self.alone("CPU", Method::Cpu),
                (false, true) => self.alone("GPU", Method::GpuDouble),
                _ => "No verdict: the CPU and the GPU did not both finish the same size.".into(),
            };
        };
        let ratio = cpu / gpu;
        let advice = if ratio >= 2.0 {
            "The card is worth using for the direct solver."
        } else if ratio >= 1.0 {
            "The card helps a little. The CPU version is enough to start with."
        } else {
            "The CPU is faster. Skip the GPU add-on for this card."
        };
        let mut text = format!("{advice}\nOne frequency step with {} unknowns takes {} on the CPU and {} on the GPU ({ratio:.1}x).", thousands(n), seconds(cpu), seconds(gpu));
        if let Some((n, cpu, gpu)) = self.comparison(Method::GpuSingle) {
            text += &format!("\nIn single precision the GPU needs {} at {} unknowns ({:.1}x). Palace cannot use cuDSS that way today.", seconds(gpu), thousands(n), cpu / gpu);
        }
        text + "\nThis times the direct solver only. The rest of a Palace run is not measured here."
    }
}

impl fmt::Display for Report {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if let Some(c) = &self.card {
            writeln!(
                f,
                "Card      {}, {:.0} GB (driver supports CUDA {}, cuDSS {})",
                c.name, c.memory_gb, c.driver_cuda, c.cudss
            )?;
            writeln!(
                f,
                "Multiply  {:.0} GFLOPS single, {:.0} GFLOPS double ({:.0}x slower)",
                c.single_gflops,
                c.double_gflops,
                c.single_gflops / c.double_gflops
            )?;
            writeln!(f, "Memory    {:.0} GB/s", c.memory_gbps)?;
        }
        writeln!(
            f,
            "CPU       {} threads, multifrontal solver\n",
            self.cpu_threads
        )?;
        if !self.timings.is_empty() {
            // 63 columns at most, as consoles can be narrow
            let on_card = self.timings.iter().any(|t| t.card_gb.is_some());
            writeln!(
                f,
                "{:>9}  {:<10} {:>8} {:>7} {:>7} {:>7}{}",
                "unknowns",
                "method",
                "analysis",
                "factor",
                "solve",
                "step",
                if on_card { "  on card" } else { "" }
            )?;
            let mut last = 0;
            for t in &self.timings {
                if last != 0 && last != t.unknowns {
                    writeln!(f)?;
                }
                last = t.unknowns;
                let card = t.card_gb.map_or(String::new(), |g| format!("{g:.2} GB"));
                let row = format!(
                    "{:>9}  {:<10} {:>8} {:>7} {:>7} {:>7}  {card:>7}",
                    thousands(t.unknowns),
                    t.method.label(),
                    seconds(t.analysis_s),
                    seconds(t.factor_s),
                    seconds(t.solve_s),
                    seconds(t.step_s()),
                );
                writeln!(f, "{}", row.trim_end())?;
                if !t.good() {
                    writeln!(f, "           This answer is WRONG, by {:.0e}.", t.residual)?;
                }
            }
            writeln!(f, "\nstep = one frequency: one factorisation and {SOLVES_PER_STEP} solves; analysis runs once per mesh.")?;
            if self.timings.iter().all(Timing::good) {
                let worst = self.timings.iter().map(|t| t.residual);
                let worst = worst.fold(0.0, f64::max);
                writeln!(
                    f,
                    "Every answer was checked: the largest error is {worst:.0e}."
                )?;
            }
        }
        for p in &self.problems {
            writeln!(f, "Not done: {p}")?;
        }
        if self.stopped {
            writeln!(f, "Stopped early.")?;
        }
        write!(f, "\n{}", self.verdict())
    }
}

fn thousands(n: usize) -> String {
    let s = n.to_string();
    let mut out = String::new();
    for (i, c) in s.chars().enumerate() {
        if i > 0 && (s.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    out
}

fn seconds(s: f64) -> String {
    match s {
        s if s >= 100.0 => format!("{s:.0} s"),
        s if s >= 1.0 => format!("{s:.1} s"),
        s if s >= 0.1 => format!("{:.0} ms", s * 1e3),
        s => format!("{:.1} ms", s * 1e3),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn timing(method: Method, unknowns: usize, factor_s: f64, residual: f64) -> Timing {
        Timing {
            unknowns,
            method,
            analysis_s: 1.0,
            factor_s,
            solve_s: 0.0,
            residual,
            factor_entries: 1.0,
            factor_gflops: 1.0,
            card_gb: None,
            perturbed_pivots: None,
        }
    }
    fn report(timings: Vec<Timing>) -> Report {
        Report {
            version: "",
            size: Size::Quick,
            cpu_threads: 1,
            cpu: true,
            gpu: true,
            card: None,
            timings,
            problems: vec![],
            stopped: false,
        }
    }

    #[test]
    fn verdict_uses_the_largest_size_with_two_good_answers() {
        let r = report(vec![
            timing(Method::Cpu, 1000, 4.0, 1e-12),
            timing(Method::GpuDouble, 1000, 1.0, 1e-12),
            timing(Method::Cpu, 2000, 9.0, 1e-12),
            timing(Method::GpuDouble, 2000, 1.0, 0.5),
        ]);
        assert_eq!(r.comparison(Method::GpuDouble), Some((1000, 4.0, 1.0)));
        assert!(r.verdict().contains("worth using") && r.verdict().contains("4.0x"));
        let text = r.to_string();
        assert!(text.contains("WRONG") && !text.contains("Every answer"));
        // fits a narrow console
        let mut card = timing(Method::GpuSingle, 1_234_567, 123.4, 1e-12);
        (card.analysis_s, card.solve_s, card.card_gb) = (0.0532, 0.162, Some(12.34));
        let text = report(vec![card]).to_string();
        let row = "1,234,567  GPU single  53.2 ms   123 s  162 ms   132 s  12.34 GB";
        assert!(
            text.contains(row) && text.contains("Every answer"),
            "{text}"
        );
    }

    #[test]
    fn no_verdict_without_a_comparison() {
        assert!(report(vec![timing(Method::Cpu, 10, 1.0, 1e-12)])
            .verdict()
            .starts_with("No verdict"));
    }

    #[test]
    fn one_side_alone_needs_no_verdict() {
        let mut r = report(vec![
            timing(Method::Cpu, 1000, 4.0, 1e-12),
            timing(Method::Cpu, 2000, 9.0, 1e-12),
        ]);
        r.gpu = false;
        assert_eq!(
            r.verdict(),
            "Only the CPU was timed. One frequency step with 2,000 unknowns takes 9.0 s on it."
        );
        (r.cpu, r.gpu) = (false, true);
        assert!(r.verdict().contains("GPU was to be timed"));
    }

    #[test]
    fn missing_libraries_are_reported_not_fatal() {
        let options = Options {
            size: Size::Quick,
            libs: Some("/no/such/folder".into()),
            cpu: false,
            ..Default::default()
        };
        let r = run(&options, &Control::default(), &mut |_| {});
        assert!(
            r.timings.is_empty() && r.problems.len() == 1,
            "{:?}",
            r.problems
        );
    }

    #[test]
    fn stops_when_asked() {
        let control = Control::default();
        let options = Options {
            size: Size::Quick,
            gpu: false,
            ..Default::default()
        };
        let r = run(&options, &control, &mut |_| control.stop());
        assert!(r.stopped && r.timings.len() == 1);
    }

    #[test]
    fn numbers_read_well() {
        assert_eq!(thousands(1_025_037), "1,025,037");
        assert_eq!(
            (seconds(0.0123), seconds(0.5), seconds(2.34)),
            ("12.3 ms".into(), "500 ms".into(), "2.3 s".into())
        );
    }
}
