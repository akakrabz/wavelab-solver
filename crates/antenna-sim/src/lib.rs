//! Antenna patterns and uniform linear arrays.
//!
//! [`show`] draws the views; [`panels`] the controls.
//! All act on one [`AntennaState`].

mod cuts;
mod factor;
mod field;
mod jpole;
pub mod panels;
mod presets;
mod settings;
mod sketch;
mod solid;
mod state;
mod view;

pub use presets::PRESETS;
pub use state::{AntennaState, ElementKind, View, Which};
pub use view::show;
