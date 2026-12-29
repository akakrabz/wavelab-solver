//! Wavelab Solver: window, console and pictures.

mod acoustics_module;
mod antenna_module;
mod app;
#[cfg(test)]
mod bench;
mod commands;
mod demos;
mod desk;
#[cfg(test)]
mod drag_tests;
mod echo;
mod field3d_module;
mod frames;
mod install;
mod left;
mod lessons;
mod libraries;
mod line_module;
mod media_module;
mod module;
mod pace;
mod program;
mod project;
mod raster;
mod ring;
mod sessions;
mod shot;
#[cfg(test)]
mod small_tests;
mod smith_module;
mod start;
mod tab_frame;
#[cfg(test)]
mod text_tests;
mod tree;
mod ultrasound_module;
mod window;

pub const GREETING: &str = concat!("Wavelab Solver ", env!("CARGO_PKG_VERSION"));

fn main() -> std::process::ExitCode {
    start::main()
}
