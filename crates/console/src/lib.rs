//! Commands typed in a terminal and run by the app.
//!
//! The app owns a [`Hub`]: a socket, the log and the queue of typed lines.
//! A terminal runs [`client::run`], which edits lines and prints what comes back.

pub mod client;
mod complete;
mod hub;
mod sockets;
mod table;
mod text;
pub mod wire;
pub mod words;

pub use hub::{Hub, Job};
pub use table::{Arg, Command, Table};
pub use wire::{Kind, Load, Note};
