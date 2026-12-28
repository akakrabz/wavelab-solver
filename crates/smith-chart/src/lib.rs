//! Interactive Smith chart for egui.
//!
//! Immediate mode: grid rebuilt every frame,
//! so density follows zoom, nothing cached.
//!
//! [`show`] draws the chart; [`panels`] the controls.
//! All act on one [`SmithState`].

mod chart;
mod grid;
pub mod panels;
mod settings;
mod state;
mod view;

pub use chart::show;
pub use state::{Marker, Options, Overlay, SmithState, Tool};
