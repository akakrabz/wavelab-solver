//! What each microphone hears from every direction, and what a beamformer makes of it. No GUI.
//!
//! SI units and radians throughout; levels in dB. Phasors e^(+jωt), as in `sound-solver`.

mod beam;
mod chance;
mod files;
mod hears;
mod looks;
mod methods;
mod patterns;
mod solve;
mod sweep;

pub use beam::{Beam, FalseCopy, Mode, Output, Survey, Tally};
pub use chance::{percentile, rank_correlation, Random};
pub use hears::{Bodies, Body, Free, Hears, Listed};
pub use looks::{bearings, Echoes, Frame, Looks};
pub use methods::Taper;
pub use patterns::{Directions, Patterns};
pub use solve::{air, fine, Ask, Solver};
pub use sound_solver::C64;
pub use sweep::{
    figure, figures, outputs, Column, Driver, Knows, Limit, Plan, Run, Spread, Spreading, Steps,
    Summary, Table, Vary,
};
