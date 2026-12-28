//! Wave, line and Smith-chart math.
//!
//! Impedances are normalized to `Z0`.
//! Γ is a voltage ratio.

mod antenna;
mod circuit;
mod jpole;
mod line;
mod matching;
mod nearfield;
mod planewave;
mod reflection;
mod transient;
mod turns;
mod waves;

pub use antenna::*;
pub use circuit::*;
pub use jpole::*;
pub use line::*;
pub use matching::*;
pub use nearfield::*;
pub use num_complex::Complex64 as C64;
pub use planewave::*;
pub use reflection::*;
pub use transient::*;
use turns::{cos_sin_turns, cos_sin_turns_f32};

/// Speed of light in vacuum, m/s.
pub const C0: f64 = 299_792_458.0;
