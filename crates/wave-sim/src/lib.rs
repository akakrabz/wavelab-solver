//! Plane waves in lossless and lossy media.
//!
//! [`show`] draws the animation; [`panels`] the controls.
//! All act on one [`MediaState`].

pub mod panels;
mod presets;
mod settings;
mod state;
mod view;

pub use presets::PRESETS;
pub use state::{MediaState, Scene, Show, Signal, View};
pub use view::show;
