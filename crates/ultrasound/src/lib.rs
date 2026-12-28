//! Ultrasonic phased-array simulator.
//!
//! One shared `Setup`; one file per view.

pub mod panels;
mod presets;
mod settings;
mod setup;
pub mod views;

pub use presets::{Preset, PRESETS};
pub use settings::Given;
pub use setup::{Config, Setup, Solved};
pub use views::{GivenViews, ViewCtx, Views};
