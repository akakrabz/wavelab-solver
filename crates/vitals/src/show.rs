//! How the figures look in a console, which breaks long lines at its own width.

use crate::{Gpu, System, Usage};
use std::fmt::{Display, Formatter, Result};

const LABEL: usize = 12;

/// `1.5 GB`
pub fn bytes(n: u64) -> String {
    if n < 1000 {
        return format!("{n} B");
    }
    let (mut value, mut unit) = (n as f64 / 1024.0, 0);
    // three digits: 1000 MB would need four
    while value >= 999.5 && unit < 5 {
        value /= 1024.0;
        unit += 1;
    }
    format!(
        "{} {}",
        digits(value),
        ["KB", "MB", "GB", "TB", "PB", "EB"][unit]
    )
}

/// Three significant digits without zeros at the end.
fn digits(value: f64) -> String {
    let places = match value {
        v if v < 0.9995 => 3,
        v if v < 9.995 => 2,
        v if v < 99.95 => 1,
        _ => 0,
    };
    let text = format!("{value:.places$}");
    if text.contains('.') {
        text.trim_end_matches('0').trim_end_matches('.').to_owned()
    } else {
        text
    }
}

/// `12 %`, or `0.8 %` below ten.
fn percent(value: f32) -> String {
    match value {
        v if v > 0.0 && v < 0.05 => "under 0.1 %".into(),
        v if v < 9.95 => format!("{v:.1} %").replace(".0", ""),
        v => format!("{v:.0} %"),
    }
}

/// `1 h 3 min`
fn duration(seconds: f64) -> String {
    let whole = seconds.round() as u64;
    match whole {
        0..10 => format!("{} s", format!("{seconds:.1}").trim_end_matches(".0")),
        10..60 => format!("{whole} s"),
        60..3600 => format!("{} min {} s", whole / 60, whole % 60),
        3600..86400 => format!("{} h {} min", whole / 3600, whole % 3600 / 60),
        _ => format!("{} days {} h", whole / 86400, whole % 86400 / 3600),
    }
}

/// `1 core`, `8 cores`
fn count(n: usize, one: &str, many: &str) -> String {
    format!("{n} {}", if n == 1 { one } else { many })
}

/// A bar `width` characters wide, such as `███▌░░░░` for 0.44.
pub fn bar(fraction: f32, width: usize) -> String {
    const PARTS: [char; 7] = ['▏', '▎', '▍', '▌', '▋', '▊', '▉'];
    let fraction = if fraction.is_nan() {
        0.0
    } else {
        fraction.clamp(0.0, 1.0)
    };
    let eighths = (f64::from(fraction) * width as f64 * 8.0).round() as usize;
    let full = eighths / 8;
    let part = (eighths % 8).checked_sub(1).map(|i| PARTS[i]);
    let empty = width - full - usize::from(part.is_some());
    "█"
        .chars()
        .cycle()
        .take(full)
        .chain(part)
        .chain("░".chars().cycle().take(empty))
        .collect()
}

/// Lines of a label and what is known, joined by commas.
#[derive(Default)]
struct Lines(Vec<String>);

impl Lines {
    fn add(&mut self, label: &str, parts: impl IntoIterator<Item = String>) {
        // some names of cards end in spaces, or have several between words
        let text = join(parts, ", ");
        let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
        if !text.is_empty() {
            self.0.push(format!("{label:LABEL$}{text}"));
        }
    }

    fn write(&self, f: &mut Formatter<'_>) -> Result {
        f.write_str(&self.0.join("\n"))
    }
}

/// The parts that are known.
fn join(parts: impl IntoIterator<Item = String>, between: &str) -> String {
    let known = parts.into_iter().filter(|part| !part.is_empty());
    known.collect::<Vec<_>>().join(between)
}

fn free(free: u64, all: u64) -> String {
    if all == 0 {
        return String::new();
    }
    format!("{} of {} free", bytes(free), bytes(all))
}

fn some<T>(value: Option<T>, text: impl FnOnce(T) -> String) -> String {
    value.map(text).unwrap_or_default()
}

fn nonempty(text: &str, before: &str) -> String {
    if text.is_empty() {
        String::new()
    } else {
        format!("{before}{text}")
    }
}

/// Lines for the console.
impl Display for System {
    fn fmt(&self, f: &mut Formatter<'_>) -> Result {
        let mut lines = Lines::default();
        lines.add(
            "System",
            [self.os.clone(), nonempty(&self.kernel, "kernel ")],
        );
        lines.add("Desktop", [self.desktop.clone()]);
        let cores = match (self.cores, self.efficient_cores) {
            (0, _) => String::new(),
            (n, 0) => count(n, "core", "cores"),
            (n, small) => format!(
                "{n} cores ({} performance and {small} efficient)",
                n - small
            ),
        };
        let threads = if self.threads == 0 {
            String::new()
        } else {
            count(self.threads, "thread", "threads")
        };
        lines.add("Processor", [self.cpu.clone(), cores, threads]);
        lines.add("Memory", [free(self.memory_free, self.memory)]);
        lines.add("Swap", [free(self.swap_free, self.swap)]);
        let limits = [
            some(self.thread_limit, |n| match digits(n.into()).as_str() {
                "1" => "1 thread".into(),
                n => format!("{n} threads"),
            }),
            some(self.memory_limit, |n| format!("{} of memory", bytes(n))),
        ];
        let limits = join(limits, " and ");
        lines.add("Limit", [nonempty(&limits, "this program may use ")]);
        for gpu in &self.gpus {
            let Gpu {
                name,
                driver,
                memory,
                memory_used,
                busy,
                temperature,
                power,
            } = gpu;
            lines.add("Graphics", [name.clone(), nonempty(driver, "driver ")]);
            lines.add(
                "",
                [
                    free(memory.saturating_sub(*memory_used), *memory),
                    some(*busy, |b| format!("{} busy", percent(b))),
                    some(*temperature, |t| format!("{t:.0} °C")),
                    some(*power, |p| format!("{} W", digits(p.into()))),
                ],
            );
        }
        lines.write(f)
    }
}

/// Lines for the console.
impl Display for Usage {
    fn fmt(&self, f: &mut Formatter<'_>) -> Result {
        let mut lines = Lines::default();
        let whole = match self.machine_threads {
            0 => String::new(),
            n => format!("{} of the computer", percent(self.cpu / n as f32)),
        };
        lines.add(
            "Processor",
            [format!("{} of one thread", percent(self.cpu)), whole],
        );
        let (work, age) = (duration(self.cpu_time), duration(self.age));
        lines.add(
            "",
            [format!(
                "{work} of processor time in the {age} since the start"
            )],
        );
        lines.add(
            "Memory",
            [
                bytes(self.memory),
                format!("{} at most", bytes(self.memory_peak)),
            ],
        );
        let card = match (self.gpu, self.gpu_memory) {
            (None | Some(0.0), Some(0)) => "not used".into(),
            (gpu, memory) => {
                let gpu = some(gpu, |g| format!("{} of a card", percent(g)));
                let memory = some(memory, |m| format!("{} of its memory", bytes(m)));
                join([gpu, memory], ", ")
            }
        };
        lines.add("Graphics", [card]);
        if self.read + self.written > 0 {
            lines.add(
                "Disk",
                [
                    format!("{} read", bytes(self.read)),
                    format!("{} written", bytes(self.written)),
                ],
            );
        }
        lines.add("Threads", [self.threads.to_string()]);
        if self.children > 0 {
            let cpu = format!("{} of one thread", percent(self.children_cpu));
            // not known in the first moments of a process
            let memory = match self.children_memory {
                0 => String::new(),
                n => format!("{} of the memory", bytes(n)),
            };
            let who = count(self.children, "process", "processes");
            lines.add("Children", [who, cpu, memory]);
        }
        let mut computer = vec![format!("{} busy", percent(self.machine_cpu))];
        if self.machine_memory_total > 0 {
            let (used, all) = (self.machine_memory, self.machine_memory_total);
            computer.push(format!("{} of {} memory in use", bytes(used), bytes(all)));
        }
        lines.add("Computer", computer);
        lines.write(f)
    }
}

#[cfg(test)]
#[path = "show_tests.rs"]
mod tests;
