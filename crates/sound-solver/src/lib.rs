//! Sound around rigid bodies in open air, one frequency at a time. No GUI.
//!
//! Boundary elements: only the surface is meshed, and sound leaves to infinity exactly. The matrix
//! depends on the shape and the frequency alone, so it is factorised once for all sources.
//!
//! SI units. Phasors e^(+jωt), so waves run as e^(−jkr)/r. Pressures are peak values in pascal.

mod adapt;
pub mod card;
pub mod dense;
mod emit;
mod fill;
mod matrix;
mod near;
mod pair;
mod panel;
mod rules;
mod run;
mod source;
mod system;

pub use adapt::{adapt, adapt_scene, Adapted, Ended, Goal, Round, Split};
pub use num_complex::Complex64 as C64;
pub use run::{Progress, Step, Stop};
pub use system::{memory, Air, Blend, Method, Options, Source, Surface, System};
