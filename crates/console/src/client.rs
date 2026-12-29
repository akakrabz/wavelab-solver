//! The terminal's side: line editor, colours, output.

mod bar;
mod editor;
mod history;
mod keys;
mod look;
mod picture;
mod plain;
mod screen;
mod session;
mod style;

#[cfg(test)]
mod tests;

use std::io::{self, BufWriter, ErrorKind, IsTerminal, Read, Write};
use std::os::fd::{AsFd, BorrowedFd};
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::time::Duration;

use look::Look;
pub use session::{is_quit, is_stop};

use crate::wire::{encode, Ask, Lines, Tell, TELL_LIMIT};
use crate::{sockets, words};

/// Prompt until the app closes, the user leaves or input ends.
///
/// Works in its own terminal window and on a thread of the app itself.
/// The app joins that thread after [`crate::Hub::close`], so that the
/// terminal gets its normal modes back. `logo` is a square PNG, or empty.
pub fn run(socket: &Path, logo: &[u8]) -> io::Result<()> {
    let (input, output) = (io::stdin(), io::stdout());
    let dumb = std::env::var_os("TERM").is_some_and(|term| term == "dumb");
    if input.is_terminal() && output.is_terminal() && !dumb {
        let setup = session::Setup {
            input: input.as_fd(),
            output: output.as_fd(),
            look: Look::current(),
            history: history::place(),
            logo,
            // most answer in no time, but one that has just been opened is busy
            patience: Duration::from_millis(250),
            inside: sockets::is_own(socket),
        };
        return session::run(socket, setup);
    }
    script(socket, plain::Source::Input(input.as_fd())).map(|_| ())
}

/// Tidy up standard output for an app that must end at once, with [`run`] still at work.
///
/// The terminal's modes are for the app to set, which can do so in the middle of anything.
pub fn abandon() {
    if let Some(end) = session::let_go() {
        let mut out = io::stdout();
        let _ = out.write_all(end.as_bytes()).and_then(|()| out.flush());
    }
}

/// Run lines without a prompt, print what they answer; true if all went well.
///
/// Stops at the first line that fails. Errors go to standard error.
pub fn send(socket: &Path, lines: &[String]) -> io::Result<bool> {
    let lines = lines.iter().cloned().collect();
    script(socket, plain::Source::Fixed(lines))
}

fn script(socket: &Path, from: plain::Source) -> io::Result<bool> {
    let mut out = BufWriter::new(io::stdout());
    let done = plain::run(socket, from, &letters(), &mut out, &mut io::stderr());
    match done.and_then(|well| out.flush().map(|()| well)) {
        // a reader that has seen enough, such as `head`, is no failure and wants no message
        Err(error) if error.kind() == ErrorKind::BrokenPipe => Ok(true),
        done => done,
    }
}

/// How to print a text to standard output in this locale.
fn letters() -> impl Fn(&str) -> String {
    let look = Look::current();
    let out = io::stdout();
    let size = rustix::termios::tcgetwinsize(&out).ok();
    let width = size.map_or(80, |size| match size.ws_col {
        0 => 80,
        columns => columns.into(),
    });
    let terminal = out.is_terminal();
    move |text| match terminal {
        true => crate::text::wrap(&look.show(text), width).join("\n"),
        false => look.print(text).into_owned(),
    }
}

/// An app that listens.
#[derive(Clone, Debug, PartialEq)]
pub struct App {
    pub socket: PathBuf,
    /// Its process number.
    pub process: u32,
    /// Of its project, as given to [`crate::Hub::set_title`]; may be empty.
    pub title: String,
}

/// Running apps of this user, newest first.
pub fn running() -> Vec<App> {
    sockets::running()
}

/// The connection to the app.
struct Link {
    stream: UnixStream,
    lines: Lines,
    path: PathBuf,
}

impl Link {
    fn open(path: &Path) -> io::Result<Self> {
        let stream = UnixStream::connect(path).map_err(|error| {
            let path = path.display();
            let text = format!("No running app answers at {path}: {error}. Start the app first.");
            io::Error::new(error.kind(), text)
        })?;
        Ok(Self {
            stream,
            lines: Lines::default(),
            path: path.to_owned(),
        })
    }

    /// If the app is gone, reading will tell.
    fn ask(&self, ask: &Ask) {
        let _ = (&self.stream).write_all(&encode(ask));
    }

    /// False if the app hung up.
    fn read(&mut self) -> bool {
        let mut bytes = [0; 64 << 10];
        match self.stream.read(&mut bytes) {
            Ok(0) => false,
            Ok(n) => {
                self.lines.push(&bytes[..n]);
                self.lines.rest().len() <= TELL_LIMIT
            }
            Err(error) => error.kind() == ErrorKind::Interrupted,
        }
    }

    /// Next message; unknown ones from a newer app are passed over.
    fn next(&mut self) -> Option<Tell> {
        loop {
            if let Ok(tell) = serde_json::from_slice(self.lines.next()?) {
                return Some(tell);
            }
        }
    }

    /// An app that closes removes its socket first.
    fn crashed(&self) -> bool {
        self.path.exists()
    }
}

/// May this process read the terminal? If not, trying would stop it.
fn foreground(terminal: BorrowedFd) -> bool {
    // no answer: not our controlling terminal, so no job control
    rustix::termios::tcgetpgrp(terminal).map_or(true, |group| group == rustix::process::getpgrp())
}

/// `history` needs no app.
fn own_command<L: AsRef<[String]>>(line: &str, lines: impl Fn() -> L) -> Option<String> {
    let words = words::split(line).ok()?;
    let (first, rest) = words.split_first()?;
    if first != "history" {
        return None;
    }
    let lines = lines();
    let lines = lines.as_ref();
    let count = match rest {
        [] => Some(lines.len()),
        [count] => count.parse().ok(),
        _ => None,
    };
    Some(match count {
        Some(count) => lines[lines.len().saturating_sub(count)..].join("\n"),
        None => "`history` takes only a number, such as `history 20`.".into(),
    })
}
