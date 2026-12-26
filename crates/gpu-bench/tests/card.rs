//! Tests that need an NVIDIA card. Run `scripts/gpu-bench.sh --quick` once to fetch the libraries, then
//! `WAVELAB_CUDA_LIBS=~/.cache/wavelab-solver/cuda13-cudss1.0.0 cargo test --release -- --ignored`
use gpu_bench::{run, Control, Event, Method, Options, Size};
use std::time::{Duration, Instant};

fn options(size: Size) -> Options {
    Options {
        size,
        libs: std::env::var_os("WAVELAB_CUDA_LIBS").map(Into::into),
        cpu: false,
        ..Default::default()
    }
}

#[test]
#[ignore = "needs an NVIDIA card"]
fn both_precisions_give_good_answers() {
    let r = run(&options(Size::Quick), &Control::default(), &mut |_| {});
    assert!(r.problems.is_empty(), "{:?}", r.problems);
    assert_eq!(r.timings.len(), 4);
    for t in &r.timings {
        assert!(t.good() && t.method != Method::Cpu, "{t:?}");
    }
}

#[test]
#[ignore = "needs an NVIDIA card"]
fn the_stop_button_ends_a_running_solve() {
    let control = Control::default();
    // press stop half a second into the largest solve
    let (tell, told) = std::sync::mpsc::channel();
    let (report, waited) = std::thread::scope(|s| {
        let control = &control;
        let button = s.spawn(move || {
            let () = told.recv().expect("the largest solve starts");
            std::thread::sleep(Duration::from_millis(500));
            control.stop();
            Instant::now()
        });
        let report = run(&options(Size::Normal), control, &mut |e| {
            if matches!(&e, Event::Step { what, .. } if what.starts_with("472,170") && what.ends_with("double"))
            {
                tell.send(()).unwrap();
            }
        });
        let end = Instant::now();
        (report, end - button.join().unwrap())
    });
    assert!(report.stopped);
    assert_eq!(
        report.timings.len(),
        4,
        "the two smaller sizes finish, the largest does not"
    );
    // that solve takes about 20 seconds when it is left alone
    assert!(waited < Duration::from_secs(8), "took {waited:?} to stop");
    println!("stopped after {waited:?}");
}
