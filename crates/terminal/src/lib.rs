//! Find and open the user's default terminal.

mod env;
mod known;
mod launch;
mod search;
#[cfg(test)]
mod testing;
mod words;

use env::Env;
use std::ffi::OsString;
use std::path::PathBuf;

/// A terminal program and how it takes a command.
#[derive(Clone, Debug, PartialEq)]
pub struct Terminal {
    /// Such as `Konsole`.
    pub name: String,
    pub program: PathBuf,
    /// Arguments before the command, such as `-e`.
    pub before: Vec<OsString>,
    /// How it was found, for messages: `desktop setting`, `$TERMINAL`, `installed`.
    pub found: &'static str,
    /// What to tell the user if the terminal in `WAVELAB_TERMINAL` could not be used.
    pub remark: Option<String>,
}

/// The user's default terminal, else any installed one.
pub fn find() -> Option<Terminal> {
    search::search(&Env::current()).terminals.into_iter().next()
}

/// Open a new window that runs `command` (program, then arguments).
///
/// Returns once the terminal has started, after at most 1.5 s per terminal
/// tried; the error says what was tried. If it is not the one the user asked
/// for, [`Terminal::remark`] says so.
///
/// `title` is only a start: the command is free to set another one, so
/// terminals that would hold on to the first do not get it. Pass everything as arguments: many
/// terminals do not hand our environment variables on.
pub fn open(title: &str, command: &[OsString]) -> Result<Terminal, String> {
    launch::open(&Env::current(), title, command)
}

/// The file to start this program again: the AppImage if we run from one.
pub fn this_program() -> std::io::Result<PathBuf> {
    Ok(Env::current().program_file(std::env::current_exe()?))
}

/// Whether we run from an AppImage that was unpacked, as is done where it cannot be mounted.
pub fn unpacked() -> bool {
    Env::current().unpacked()
}
