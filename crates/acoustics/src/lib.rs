//! Sound around a circuit board: scene, patterns, array and studies.
//!
//! [`Lab`] holds the tab: [`Setup`] is what a person sets and a project keeps, the rest is worked
//! out from it by `parts`, `sound-solver` and `mic-array` on threads.

mod array_view;
mod bodies;
mod face;
pub mod lab;
pub mod panels;
mod pattern_view;
pub mod presets;
mod scene_view;
mod settings;
pub mod setup;
mod solid;
mod sound;
mod stage;
mod study_view;
pub mod work;

pub use lab::{Lab, New};
pub use presets::{Preset, PRESETS};
pub use setup::{Setup, View};
pub use work::Run;

/// The error of a run that somebody stopped.
pub const STOPPED: &str = sound_solver::Stop::WORDS;

/// Files that `import` reads.
pub const ENDINGS: &[&str] = &["kicad_pcb", "stl", "step", "stp", "obj", "ply"];

/// Names of the tab's own settings: no part can have them.
pub const OWN: &[&str] = &[
    "array",
    "camera",
    "clock",
    "controls_panel",
    "detail",
    "frequency",
    "microphone",
    "pattern",
    "readout_panel",
    "show",
    "slice",
    "solve_on",
    "sound",
    "speed_of_sound",
    "started_from",
    "study",
    "temperature",
    "turntable",
    "unknowns",
    "view",
];
