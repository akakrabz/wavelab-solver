//! Transmission-line circuit visualizer.
//!
//! Sinusoidal steady state and bounce transients.
//! [`show`] draws; [`panels`] holds the controls.

pub mod panels;
mod presets;
mod schematic;
mod settings;
mod state;
mod steady;
mod transient;

pub use presets::PRESETS;
pub use state::{LineState, LoadKind, Mode, Show};

/// Draw the active mode.
pub fn show(ui: &mut egui::Ui, st: &mut LineState) {
    match st.mode {
        Mode::Steady => steady::show(ui, st),
        Mode::Transient => transient::show(ui, st),
    }
}
