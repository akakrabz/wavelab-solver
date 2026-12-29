//! Records what the threads do, and saves it for <https://ui.perfetto.dev>.
//!
//! [`scope!`] marks a part of the program. egui and its window mark theirs the same way, so a
//! recording shows all of a frame. Nobody records: a mark costs less than a nanosecond.
//!
//! ```
//! profile::start();
//! {
//!     profile::scope!("work");
//! }
//! let recording = profile::stop().unwrap();
//! assert_eq!(recording.times()[0].name, "work");
//! ```

mod collect;
mod perfetto;

pub use collect::{count, frames, is_on, now, slice, start, stop, Recording, Time, Unit};
pub use profiling::scope;
