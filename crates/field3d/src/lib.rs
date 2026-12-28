//! An emitter's fields in a 3-D box.
//!
//! [`show`] draws; [`panels`] holds controls.
//! Layers live in `layers`, one per file.

mod layers;
mod model;
pub mod panels;
mod presets;
mod settings;
mod source;
mod state;
mod vec3;
mod view;

#[cfg(test)]
mod frame_tests;

pub use presets::PRESETS;
pub use state::FieldState;
pub use view::show;
