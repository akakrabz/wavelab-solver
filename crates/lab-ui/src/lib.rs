//! Pieces every Wavelab tool shares.
//!
//! Painter-based plots, number formatting, series colours, render style,
//! an animation clock, and settings as TOML.

pub mod boxes;
pub mod clock;
pub mod drag;
pub mod fit;
pub mod fmt;
pub mod knobs;
pub mod labels;
pub mod plot;
pub mod polar;
pub mod render;
pub mod scene3d;
pub mod settings;
pub mod theme;
pub mod tiles;
pub mod typed;
pub mod widgets;

pub use boxes::{NumberBox, Reads};
pub use clock::Clock;
pub use fit::{fit, solid};
pub use labels::{around, Labels};
pub use plot::{Legend, Plot};
pub use polar::Polar;
pub use render::{Look, RenderStyle};
pub use theme::Palette;
pub use tiles::Tiles;

/// An example of a tab, which sets the tab's state `S`.
pub struct Preset<S> {
    pub title: &'static str,
    pub about: &'static str,
    pub apply: fn(&mut S),
}
