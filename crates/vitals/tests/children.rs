//! Real child processes, in a program of their own so that nothing else starts any.

use std::io::Write;
use std::process::{Command, Stdio};
use std::thread::sleep;
use std::time::Duration;
use vitals::{Meter, Usage};

fn after(meter: &mut Meter, milliseconds: u64) -> Usage {
    sleep(Duration::from_millis(milliseconds));
    meter.read()
}

#[test]
fn children_count_while_they_live_and_after() {
    let mut meter = Meter::new();
    let alone = after(&mut meter, 150);
    assert_eq!(
        (alone.children, alone.children_cpu, alone.children_memory),
        (0, 0.0, 0)
    );

    // ended, but not waited for yet
    let mut ended = Command::new("true").spawn().unwrap();
    assert_eq!(after(&mut meter, 150).children, 0);
    ended.wait().unwrap();

    // a shell with a busy child of its own, until its input ends
    let script = "sh -c 'while :; do :; done' & read line; kill $!; wait";
    let mut shell = Command::new("sh")
        .args(["-c", script])
        .stdin(Stdio::piped())
        .spawn()
        .unwrap();
    after(&mut meter, 200);
    let busy = after(&mut meter, 500);
    assert_eq!(busy.children, 2, "{busy:?}");
    assert!(
        busy.children_cpu > 1.0 && busy.cpu >= busy.children_cpu,
        "{busy:?}"
    );
    assert!(
        busy.children_memory > 100_000 && busy.children_memory < busy.memory,
        "{busy:?}"
    );
    assert!(busy.threads >= alone.threads + 2, "{busy:?}");
    assert!(
        busy.to_string().contains("\nChildren    2 processes, "),
        "{busy}"
    );

    shell.stdin.take().unwrap().write_all(b"\n").unwrap();
    shell.wait().unwrap();
    let gone = after(&mut meter, 150);
    assert_eq!((gone.children, gone.children_memory), (0, 0), "{gone:?}");
    assert!(
        gone.children_cpu_time >= busy.children_cpu_time && gone.cpu_time >= busy.cpu_time,
        "{gone:?}"
    );
    let quiet = after(&mut meter, 150);
    assert!(
        quiet.children_cpu == 0.0 && quiet.children_cpu_time > 0.01,
        "{quiet:?}"
    );

    // many that end between and during readings
    for _ in 0..20 {
        let mut short: Vec<_> = (0..4)
            .map(|_| Command::new("true").spawn().unwrap())
            .collect();
        let usage = after(&mut meter, 7);
        let most = 100.0 * usage.machine_threads as f32;
        assert!(
            (0.0..=most).contains(&usage.cpu) && usage.children <= 4,
            "{usage:?}"
        );
        assert!(
            usage.memory < 1 << 30 && usage.memory_peak < 1 << 30,
            "{usage:?}"
        );
        for child in &mut short {
            child.wait().unwrap();
        }
    }

    // a program let go in its own session, such as the console's terminal
    let mut free = Command::new("setsid").args(["sleep", "5"]).spawn().unwrap();
    assert_eq!(after(&mut meter, 150).children, 0);
    free.kill().unwrap();
    free.wait().unwrap();
}
