//! Ready-made boards.

use lab_ui::Clock;
use parts::{Part, Port, Scene, Shape};

use crate::setup::{Across, Setup, Sound, View};

/// A scene to load in one click.
pub struct Preset {
    pub title: &'static str,
    pub about: &'static str,
    pub apply: fn(&mut Setup),
}

const MM: f64 = 1e-3;

fn plate(width: f64, depth: f64) -> Part {
    let shape = Shape::Board {
        width: width * MM,
        depth: depth * MM,
        thickness: 1.6 * MM,
        corner: 1.0 * MM,
        outline: Vec::new(),
    };
    Part::new("board", shape, 0.0, 0.0)
}

fn can(name: &str, x: f64, y: f64) -> Part {
    let shape = Shape::Can {
        diameter: 12.5 * MM,
        height: 20.0 * MM,
    };
    Part::new(name, shape, x * MM, y * MM)
}

fn port(name: &str, x: f64, y: f64, radius: f64) -> Port {
    Port {
        name: name.into(),
        x: x * MM,
        y: y * MM,
        radius: radius * MM,
        bottom: false,
    }
}

/// All as new, so that an example always looks the same; the clock's speed stays.
fn open(st: &mut Setup, scene: Scene, mic: &str) {
    let clock = Clock { t: 0.0, ..st.clock };
    let mut new = Setup {
        mic: mic.into(),
        clock,
        ..Setup::default()
    };
    new.show_scene(scene);
    new.mic = mic.into();
    new.slice.at = new.slice_through_mic();
    *st = new;
}

pub const PRESETS: &[Preset] = &[
    Preset {
        title: "bat16",
        about: "16 microphones half a wavelength apart at 40 kHz, and three cans that reflect. \
                The places and heights of the cans are guesses until the board file is here, so \
                numbers from this example are no measurement of the real board.",
        apply: |s| open(s, Scene::bat16(), "m8"),
    },
    Preset {
        title: "bat16 without cans",
        about: "The same board with nothing on it: what is left is the work of its edges.",
        apply: |s| {
            let mut scene = Scene::bat16();
            scene.parts.truncate(1);
            open(s, scene, "m8");
        },
    },
    Preset {
        title: "One can beside one microphone",
        about: "A 12.5 mm can 15 mm from a microphone. Its echo meets the direct sound, so the \
                microphone hears some directions twice as loud and others hardly at all.",
        apply: |s| {
            let scene = Scene {
                parts: vec![plate(60.0, 50.0), can("c1", 9.0, 0.0)],
                ports: vec![port("m1", -6.0, 0.0, 0.5)],
            };
            open(s, scene, "m1");
        },
    },
    Preset {
        title: "Piston on a small plate",
        about: "A piston of 5 mm radius in a 40 mm plate. On a plate without end its beam follows \
                the textbook, 2 J1(ka sin θ)/(ka sin θ); here the edges add ripples and let sound \
                round to the back.",
        apply: |s| {
            let scene = Scene {
                parts: vec![plate(40.0, 40.0)],
                ports: vec![port("p1", 0.0, 0.0, 5.0)],
            };
            open(s, scene, "p1");
        },
    },
    Preset {
        title: "Sender on the board's edge",
        about: "A 10 mm sender of a sonar 1 mm from the long edge of a bare board, beside one \
                microphone. The edge bends the beam: it no longer points straight up.",
        apply: |s| {
            let scene = Scene {
                parts: vec![plate(130.0, 85.0)],
                ports: vec![port("m1", -20.0, 30.0, 0.5), port("s1", 0.0, 36.5, 5.0)],
            };
            open(s, scene, "s1");
            s.slice.across = Across::X;
            s.slice.at = s.slice_through_mic();
            s.sound = Sound::One;
            s.view = View::Scene;
        },
    },
];
