//! Ultrasonic phased-array simulator.
//!
//! One shared `Setup`; one file per view.

pub mod panels;
pub mod presets;
mod settings;
pub mod setup;
pub mod views;

pub use presets::{Preset, PRESETS};
pub use settings::Given;
pub use setup::{Setup, Solved};
pub use views::{GivenViews, View, ViewCtx, Views};
