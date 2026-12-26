//! Prints the computer, then what this program uses for five seconds.
//!
//! `cargo build -p vitals --example show`, then `target/debug/examples/show`. With a program and its
//! arguments behind it, that runs as a child. (`cargo run` passes on the time that cargo itself used.)

use std::process::{Command, Stdio};
use std::time::{Duration, Instant};
use vitals::{bar, graphics_report, Meter, System};

fn main() {
    let clock = Instant::now();
    let system = System::read();
    println!(
        "{system}\n\n(read in {:.1} ms)\n",
        clock.elapsed().as_secs_f64() * 1e3
    );
    println!("How the graphics cards answered:\n{}", graphics_report());

    let clock = Instant::now();
    let mut meter = Meter::new();
    println!(
        "Starting the meter took {:.2} ms.\n",
        clock.elapsed().as_secs_f64() * 1e3
    );
    let mut arguments = std::env::args_os().skip(1);
    let mut child = arguments.next().and_then(|program| {
        let child = Command::new(&program)
            .args(arguments)
            .stdout(Stdio::null())
            .spawn();
        child
            .map_err(|e| eprintln!("Could not start {}: {e}", program.display()))
            .ok()
    });
    for second in 0..=5 {
        let clock = Instant::now();
        let usage = meter.read();
        let took = clock.elapsed().as_secs_f64() * 1e3;
        println!("After {second} s (read in {took:.2} ms)\n{usage}");
        println!(
            "            {} computer",
            bar(usage.machine_cpu / 100.0, 40)
        );
        println!(
            "            {} memory",
            bar(usage.memory as f32 / usage.memory_peak.max(1) as f32, 40)
        );
        println!(
            "            {} graphics\n",
            usage.gpu.map_or("unknown".into(), |g| bar(g / 100.0, 40))
        );
        std::thread::sleep(Duration::from_secs(1));
    }
    if let Some(child) = &mut child {
        // it may have ended by itself
        let _ = child.kill();
        let _ = child.wait();
    }
}
