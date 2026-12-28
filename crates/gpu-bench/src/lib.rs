//! Is the graphics card worth using for field solving?
//!
//! Times NVIDIA's sparse solver cuDSS against the processor on the kind of matrix that Palace hands
//! to its direct solver. The app's command `benchmark` runs [`cli::main`] in a process of its own.

pub mod cli;
mod cpu;
mod fem;
mod gpu;

use gpu::Gpu;
use std::fmt;
use std::path::PathBuf;

/// One frequency step of a sweep is taken as one factorisation and this many solves. Palace solves
/// once per step of its iteration; how many it needs depends on the model, so this is a round guess.
const SOLVES_PER_STEP: usize = 50;
/// Answers worse than this are marked as wrong.
const GOOD: f64 = 1e-6;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Size {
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

struct Options {
    size: Size,
    /// Folder with cuBLAS and cuDSS; `None` looks in the system's library folders.
    libs: Option<PathBuf>,
    cpu: bool,
    gpu: bool,
    /// Each step takes the line of the one before it.
    live: bool,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            size: Size::Normal,
            libs: None,
            cpu: true,
            gpu: true,
            live: false,
        }
    }
}

#[derive(Debug)]
struct Card {
    name: String,
    memory_gb: f64,
    driver_cuda: String,
    cudss: String,
    /// Full-matrix multiplication, billions of operations per second.
    single_gflops: f64,
    double_gflops: f64,
    /// Copying inside the card, billions of bytes per second read and written.
    memory_gbps: f64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Method {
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

#[derive(Debug)]
struct Timing {
    unknowns: usize,
    method: Method,
    /// Ordering and planning, once per mesh.
    analysis_s: f64,
    /// Factorisation, once per frequency.
    factor_s: f64,
    /// One right-hand side.
    solve_s: f64,
    residual: f64,
    /// Peak card memory that cuDSS asked for.
    card_gb: Option<f64>,
}

impl Timing {
    /// Seconds for one frequency of a sweep.
    fn step_s(&self) -> f64 {
        self.factor_s + SOLVES_PER_STEP as f64 * self.solve_s
    }

    fn good(&self) -> bool {
        self.residual < GOOD
    }
}

#[derive(Debug)]
struct Report {
    cpu_threads: usize,
    /// Which of the two were to be timed.
    cpu: bool,
    gpu: bool,
    card: Option<Card>,
    timings: Vec<Timing>,
    /// Sizes or parts that did not run, and why.
    problems: Vec<String>,
}

impl Report {
    fn new(options: &Options) -> Self {
        Self {
            cpu_threads: rayon::current_num_threads(),
            cpu: options.cpu,
            gpu: options.gpu,
            card: None,
            timings: vec![],
            problems: vec![],
        }
    }

    fn warn(&mut self, text: String) {
        eprintln!("warning: {text}");
        self.problems.push(text);
    }
}

/// Numbers the steps on the way.
struct Steps {
    done: usize,
    total: usize,
    live: bool,
}

impl Steps {
    fn next(&mut self, what: &str) {
        self.done += 1;
        let end = if self.live { '\r' } else { '\n' };
        eprint!("[{}/{}] {what}{end}", self.done, self.total);
    }
}

/// Run the benchmark. A missing card or library is a line in the report.
fn run(options: &Options) -> Report {
    let mut report = Report::new(options);
    let mut card = None;
    if options.gpu {
        match Gpu::open(options.libs.as_deref()) {
            Ok(gpu) => card = Some(gpu),
            Err(e) => report.warn(e),
        }
    }
    let mut methods = Vec::new();
    if options.cpu {
        methods.push(Method::Cpu);
    }
    if card.is_some() {
        methods.extend([Method::GpuDouble, Method::GpuSingle]);
    }
    let boards = options.size.boards();
    let mut steps = Steps {
        done: 0,
        total: boards.len() * methods.len() + usize::from(card.is_some()),
        live: options.live,
    };
    if let Some(gpu) = &card {
        eprintln!(
            "{} with {:.0} GB, cuDSS {}",
            gpu.name,
            gpu.memory_total as f64 / 1e9,
            gpu.cudss_version
        );
        steps.next("raw speed of the card");
        match gpu.measure() {
            Ok(card) => report.card = Some(card),
            Err(e) => report.warn(format!("raw speed: {e}")),
        }
    }

    // a method that failed once is left out at the larger sizes
    let mut failed = vec![];
    for &t in boards {
        let problem = fem::board(t);
        let n = problem.matrix.n;
        let b = fem::right_hand_side(n);
        for &method in &methods {
            if failed.contains(&method) {
                steps.done += 1;
                continue;
            }
            let what = format!("{} unknowns, {}", thousands(n), method.label());
            steps.next(&what);
            let timing = match (method, &card) {
                (Method::GpuDouble, Some(gpu)) => gpu.solve::<f64>(&problem.matrix, &b),
                (Method::GpuSingle, Some(gpu)) => gpu.solve::<f32>(&problem.matrix, &b),
                _ => cpu::run(&problem, &b),
            };
            match timing {
                Ok(timing) => {
                    if !timing.good() {
                        let error = timing.residual;
                        report.warn(format!("{what}: wrong answer, relative error {error:.0e}"));
                    }
                    report.timings.push(timing);
                }
                Err(why) => {
                    failed.push(method);
                    report.warn(format!("{what}: {why}"));
                }
            }
        }
    }
    report
}

impl Report {
    /// One frequency step at the largest size that both finished with a good answer: unknowns, seconds
    /// on the processor, seconds on the card.
    fn comparison(&self, method: Method) -> Option<(usize, f64, f64)> {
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

    fn verdict(&self) -> String {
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
            card_gb: None,
        }
    }
    fn report(timings: Vec<Timing>) -> Report {
        Report {
            timings,
            ..Report::new(&Options::default())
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
        let r = run(&options);
        assert!(
            r.timings.is_empty() && r.problems.len() == 1,
            "{:?}",
            r.problems
        );
    }

    /// Run `benchmark setup` in the app once to fetch the libraries, then
    /// `WAVELAB_CUDA_LIBS=~/.cache/wavelab-solver/cuda13-cudss1.0.0 cargo test --release -p gpu-bench -- --ignored`
    #[test]
    #[ignore = "needs an NVIDIA card"]
    fn both_precisions_give_good_answers() {
        let r = run(&Options {
            size: Size::Quick,
            libs: std::env::var_os("WAVELAB_CUDA_LIBS").map(Into::into),
            cpu: false,
            ..Default::default()
        });
        assert!(r.problems.is_empty(), "{:?}", r.problems);
        assert_eq!(r.timings.len(), 4);
        for t in &r.timings {
            assert!(t.good() && t.method != Method::Cpu, "{t:?}");
        }
    }

    #[test]
    fn the_processor_alone_finishes_every_size() {
        let r = run(&Options {
            size: Size::Quick,
            gpu: false,
            ..Default::default()
        });
        assert!(r.problems.is_empty(), "{:?}", r.problems);
        let sizes: Vec<_> = r.timings.iter().map(|t| t.unknowns).collect();
        assert_eq!(sizes, [32_580, 62_085]);
        assert!(r.timings.iter().all(Timing::good));
        assert!(r.verdict().contains("Only the CPU was timed"));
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
