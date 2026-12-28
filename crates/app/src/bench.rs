//! Every scene drawn without a window, and how long its frames take:
//! `cargo test -p wavelab-solver frame_times -- --ignored --nocapture`, with `SCENE=ant` for some.

use std::time::{Duration, Instant};

use crate::app::{StartOptions, WavelabApp};
use crate::module::testing::{corners, Screen};

/// Name and command-line options.
const SCENES: [(&str, &str); 20] = [
    ("smith", "--tab smith --example 3"),
    ("waves", "--tab waves --preset 4"),
    ("waves pulse", "--tab waves --preset 11"),
    ("waves 3d", "--tab waves --preset 4 --view 3d"),
    ("line steady", "--tab trans --preset 0"),
    ("line bounce", "--tab trans --preset 6"),
    ("ant cuts", "--tab ant --preset 11"),
    ("ant 3d", "--tab ant --preset 11 --view 3d"),
    ("ant wave", "--tab ant --preset 11 --view wave"),
    ("field slice", "--tab field --preset 3 --layers slice"),
    ("field glyph", "--tab field --preset 3 --layers glyph"),
    ("field flow", "--tab field --preset 3 --layers flow"),
    ("field shell", "--tab field --preset 3 --layers shell"),
    ("field probe", "--tab field --preset 3 --layers probe"),
    (
        "field all",
        "--tab field --preset 3 --layers slice,glyph,flow,shell,probe",
    ),
    ("us beam", "--tab ultra --preset 0 --view beam"),
    ("us scan", "--tab ultra --preset 1 --view beam"),
    ("us 3d", "--tab ultra --preset 1 --view 3-d"),
    ("us pulse", "--tab ultra --preset 0 --view time"),
    ("us image", "--tab ultra --preset 2 --view imag"),
];

fn open(screen: &Screen, options: &str) -> WavelabApp {
    let start = StartOptions::from_args(options.split(' ').map(String::from));
    WavelabApp::new(&screen.ctx, &start)
}

/// One frame: milliseconds to build it and to cut it into triangles, and their corners.
fn frame(screen: &mut Screen, app: &mut WavelabApp) -> (f64, f64, usize) {
    let mut build = Duration::ZERO;
    let shapes = screen.frame(Vec::new(), |ui| {
        let begin = Instant::now();
        app.show(ui);
        build += begin.elapsed();
    });
    let begin = Instant::now();
    let drawn = screen.ctx.tessellate(shapes, 1.0);
    let cut = begin.elapsed();
    let ms = |t: Duration| 1e3 * t.as_secs_f64();
    (ms(build), ms(cut), corners(&drawn).count())
}

#[test]
#[ignore = "timing report, run by hand"]
fn frame_times() {
    let only = std::env::var("SCENE").unwrap_or_default();
    println!(
        "{:<14}{:>9}{:>9}{:>9}{:>9}",
        "scene", "rebuild", "ui", "tess", "verts"
    );
    for (name, options) in SCENES.iter().filter(|s| s.0.contains(&only)) {
        let mut screen = Screen::new(1360.0, 880.0);
        let mut app = open(&screen, options);
        frame(&mut screen, &mut app);
        // the least of several: other programs only add
        let least = |times: Vec<f64>| times.into_iter().fold(f64::INFINITY, f64::min);
        let rebuild = (0..5).map(|_| {
            app = open(&screen, options);
            frame(&mut screen, &mut app).0
        });
        let rebuild = least(rebuild.collect());
        let runs: Vec<_> = (0..90).map(|_| frame(&mut screen, &mut app)).collect();
        let build = least(runs.iter().map(|r| r.0).collect());
        let cut = least(runs.iter().map(|r| r.1).collect());
        println!(
            "{name:<14}{rebuild:>9.2}{build:>9.2}{cut:>9.2}{:>9}",
            runs[0].2
        );
    }
}

#[test]
fn scenes_draw() {
    for (name, options) in SCENES {
        let mut screen = Screen::new(1360.0, 880.0);
        let mut app = open(&screen, options);
        frame(&mut screen, &mut app);
        let (_, _, corners) = frame(&mut screen, &mut app);
        assert!(corners > 500, "{name}: {corners}");
    }
}
