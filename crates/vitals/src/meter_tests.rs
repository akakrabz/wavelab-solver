use super::*;
use crate::fake_root::FakeRoot;
use crate::nvml::tests::fake;
use std::thread::sleep;

/// Number, start in ticks, own and waited-for seconds.
fn scan(uptime: f64, processes: &[(u32, u64, f64, f64)]) -> Scan {
    let process = |&(pid, start, own, waited): &(u32, u64, f64, f64)| Process {
        stat: Stat {
            pid,
            start,
            ..Stat::default()
        },
        own,
        waited,
        disk: [(own * 100.0) as u64, 0],
    };
    let processes = processes.iter().map(process).collect();
    Scan {
        at: Instant::now(),
        uptime,
        processes,
        machine: Ticks::default(),
    }
}

fn children(before: &Scan, now: &Scan) -> f64 {
    let totals = Totals::new(before);
    ((totals.at(now, before).children - totals.children) * 1000.0).round() / 1000.0
}

#[test]
fn time_of_processes_that_come_and_go() {
    let before = scan(10.0, &[(1, 100, 5.0, 1.0), (2, 200, 3.0, 0.0)]);
    let grown = |now: &[(u32, u64, f64, f64)]| children(&before, &scan(11.0, now));
    assert_eq!(grown(&[(1, 100, 6.0, 1.0), (2, 200, 3.5, 0.0)]), 0.5);
    // the child ended at 3.2 s and the app has waited for it
    assert_eq!(grown(&[(1, 100, 6.0, 4.2)]), 0.2);
    // the child ended and nobody asked: its time is not taken back
    assert_eq!(grown(&[(1, 100, 6.0, 1.0)]), 0.0);
    // a new child counts whole, one that the last scan missed does not
    assert_eq!(
        grown(&[(1, 100, 6.0, 1.0), (2, 200, 3.0, 0.0), (3, 1050, 0.7, 0.1)]),
        0.8
    );
    assert_eq!(
        grown(&[(1, 100, 6.0, 1.0), (2, 200, 3.0, 0.0), (3, 900, 70.0, 0.0)]),
        0.0
    );
    // the same number again, for another process
    assert_eq!(grown(&[(1, 100, 6.0, 4.0), (2, 1090, 0.1, 0.0)]), 0.1);
    let totals = Totals::new(&before);
    assert_eq!((totals.own, totals.children), (5.0, 4.0));
    assert_eq!(totals.at(&scan(11.0, &[]), &before).own, 5.0);
}

#[test]
fn part_of_the_computer() {
    let ticks = |busy, all| Ticks {
        busy,
        all,
        threads: 2,
    };
    assert_eq!(part(ticks(150, 400), ticks(100, 200)), Some(25.0));
    assert_eq!(part(ticks(90, 400), ticks(100, 200)), Some(0.0));
    assert_eq!(part(ticks(300, 210), ticks(100, 200)), Some(100.0));
    assert_eq!(part(ticks(100, 200), ticks(100, 200)), None);
}

fn sane(usage: &Usage) {
    let most = 100.0 * usage.machine_threads as f32;
    assert!(
        (0.0..=most).contains(&usage.cpu) && (0.0..=100.0).contains(&usage.machine_cpu),
        "{usage:?}"
    );
    assert!(
        usage.cpu_time > 0.0 && usage.age >= 0.0 && usage.threads > 0,
        "{usage:?}"
    );
    assert!(
        usage.memory > 0 && usage.memory_peak >= usage.memory,
        "{usage:?}"
    );
    assert!(
        usage.machine_memory > 0 && usage.machine_memory < usage.machine_memory_total,
        "{usage:?}"
    );
}

#[test]
fn readings_close_together_repeat_percentages() {
    let mut meter = Meter::new();
    let first = meter.read();
    sane(&first);
    let spin = Instant::now();
    while spin.elapsed() < Duration::from_millis(20) {
        std::hint::black_box(0);
    }
    let second = meter.read();
    if meter.before.at.elapsed() < SHORTEST {
        assert_eq!(
            (second.cpu, second.machine_cpu),
            (first.cpu, first.machine_cpu)
        );
    }
    assert!(second.cpu_time > first.cpu_time);
    sleep(SHORTEST);
    sane(&meter.read());
}

#[test]
fn a_busy_thread_is_seen() {
    let mut meter = Meter::new();
    let before = clock(std::process::id()).unwrap();
    let start = Instant::now();
    while start.elapsed() < Duration::from_millis(300) {
        std::hint::black_box(0);
    }
    let usage = meter.read();
    let used = clock(std::process::id()).unwrap() - before;
    let expected = 100.0 * used / start.elapsed().as_secs_f64();
    let ticks = Process::read(&Root::default(), std::process::id())
        .unwrap()
        .stat
        .own as f64
        / HZ;
    assert!((clock(std::process::id()).unwrap() - ticks).abs() < 0.1);
    // other tests may run at the same time and count too
    assert!(
        f64::from(usage.cpu) > 0.8 * expected && usage.cpu > 5.0,
        "{} and {expected}",
        usage.cpu
    );
}

#[test]
fn a_reading_is_quick() {
    let mut meter = Meter::new();
    meter.read();
    let time = |_| {
        let clock = Instant::now();
        std::hint::black_box(meter.read());
        clock.elapsed()
    };
    let best = (0..50).map(time).min().unwrap();
    assert!(best < Duration::from_millis(2), "{best:?}");
}

#[test]
fn graphics_through_the_whole_meter() {
    let Some(library) = fake("meter", &[]) else {
        return;
    };
    let root = FakeRoot::new("meter", &[])
        .card("0000:01:00.0", "10DE:2504", "nvidia", &[])
        .with_nvml(&library);
    root.link("proc", "/proc");
    let mut meter = Meter::at(root.clone());
    let mut usage = meter.read();
    // a busy computer may need longer than one reading waits
    for _ in 0..50 {
        if usage.gpu_memory.is_some() {
            break;
        }
        sleep(SHORTEST);
        usage = meter.read();
    }
    sane(&usage);
    assert_eq!((usage.gpu_memory, usage.gpu), (Some(512 << 20), Some(63.0)));
    let _ = std::fs::remove_file(library);
}

#[test]
fn the_library_is_closed_when_nobody_asks() {
    let Some(library) = fake("closing", &[]) else {
        return;
    };
    let root = FakeRoot::new("closing", &[])
        .card("0000:01:00.0", "10DE:2504", "nvidia", &[])
        .with_nvml(&library);
    root.link("proc", "/proc");
    let loaded = || {
        let maps = std::fs::read_to_string("/proc/self/maps").unwrap();
        maps.contains(library.to_str().unwrap())
    };
    let mut worker = Worker::start(root.clone(), Duration::from_secs(2)).unwrap();
    // and it opens again for the next question
    for _ in 0..2 {
        worker.ask();
        let slow = worker.take(Duration::from_secs(20)).unwrap().unwrap();
        assert_eq!(slow.cards.memory, Some(512 << 20));
        assert!(loaded());
        let clock = Instant::now();
        while loaded() {
            assert!(clock.elapsed() < Duration::from_secs(10), "still open");
            sleep(Duration::from_millis(20));
        }
    }
    let _ = std::fs::remove_file(library);
}

#[test]
fn old_figures_are_not_taken_for_new() {
    let mut meter = Meter::new();
    meter.read();
    sleep(PAUSE);
    // asks, and does not come back for the answer until much later
    meter.read();
    sleep(2 * PAUSE + SHORTEST);
    meter.read();
    let worker = meter.worker.as_ref().unwrap();
    assert!(worker.late || !worker.older_than(PAUSE));
}

#[test]
fn nothing_readable_is_no_panic() {
    let mut meter = Meter::at(FakeRoot::new("nothing", &[]).clone());
    assert_eq!(meter.read().memory, 0);
    sleep(SHORTEST);
    assert_eq!(meter.read().cpu, 0.0);
}
