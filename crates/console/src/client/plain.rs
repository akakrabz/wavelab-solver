//! Scripts and pipes: no prompt, no colours.

use std::collections::VecDeque;
use std::io::{self, ErrorKind, Write};
use std::os::fd::BorrowedFd;
use std::path::Path;
use std::time::Duration;

use rustix::event::{PollFd, PollFlags};
use rustix::io::Errno;

use super::history::{self, History};
use super::screen::{lines, source};
use super::{foreground, own_command, Link};
use crate::sockets::wait;
use crate::wire::{Ask, Lines, Tell, ASK_LIMIT};
use crate::{words, Kind, Note};

/// Where the lines come from.
pub enum Source<'a> {
    /// Stop at the first that fails.
    Fixed(VecDeque<String>),
    Input(BorrowedFd<'a>),
}

/// Run lines and print the answers; true if all went well.
///
/// `letters` turns a text into what the locale can show.
pub fn run(
    socket: &Path,
    from: Source,
    letters: &dyn Fn(&str) -> String,
    out: &mut dyn Write,
    errors: &mut dyn Write,
) -> io::Result<bool> {
    let link = Link::open(socket)?;
    let (waiting, input) = match from {
        Source::Fixed(lines) => (lines, None),
        Source::Input(input) => (VecDeque::new(), Some(input)),
    };
    let mut plain = Plain {
        link,
        letters,
        out,
        errors,
        fixed: input.is_none(),
        progress: None,
    };
    plain.talk(waiting, input)
}

struct Plain<'a> {
    link: Link,
    letters: &'a dyn Fn(&str) -> String,
    out: &'a mut dyn Write,
    errors: &'a mut dyn Write,
    fixed: bool,
    /// Printed only if the job fails.
    progress: Option<Note>,
}

impl Plain<'_> {
    fn talk(
        &mut self,
        mut waiting: VecDeque<String>,
        mut input: Option<BorrowedFd>,
    ) -> io::Result<bool> {
        let mut well = true;
        // until the greeting
        let mut busy = true;
        // sent, and not answered yet
        let mut sent = None;
        let mut typed = Lines::default();
        loop {
            while !busy {
                let Some(line) = waiting.pop_front() else {
                    if input.is_none() {
                        return Ok(well);
                    }
                    break;
                };
                busy = self.start(&line)?;
                sent = busy.then_some(line);
            }
            self.out.flush()?;

            let app = PollFd::new(&self.link.stream, PollFlags::IN);
            let ready = match input.filter(|_| !busy) {
                Some(input) if foreground(input) => {
                    let keys = PollFd::from_borrowed_fd(input, PollFlags::IN);
                    wait(&mut [app, keys], None)?
                }
                Some(_) => wait(&mut [app], Some(Duration::from_millis(500)))?,
                None => wait(&mut [app], None)?,
            };
            if ready[0] {
                let open = self.link.read();
                while let Some(tell) = self.link.next() {
                    match tell {
                        Tell::Hello { .. } => busy = false,
                        Tell::Note(note) => self.note(note)?,
                        Tell::Done { ok } => {
                            self.settle(ok)?;
                            (busy, sent) = (false, None);
                            well &= ok;
                            if !ok && self.fixed {
                                self.out.flush()?;
                                return Ok(false);
                            }
                        }
                        Tell::Words { .. }
                        | Tell::Clear
                        | Tell::Title { .. }
                        | Tell::State { .. }
                        | Tell::Ended { .. } => {}
                        Tell::Bye => return self.closed(well, sent, waiting.front()),
                    }
                }
                if !open {
                    if !self.link.crashed() {
                        return self.closed(well, sent, waiting.front());
                    }
                    self.settle(false)?;
                    self.out.flush()?;
                    return Err(io::Error::new(
                        ErrorKind::ConnectionAborted,
                        "The app stopped unexpectedly, probably a crash.",
                    ));
                }
            }
            if let (Some(true), Some(from)) = (ready.get(1), input) {
                let mut bytes = [0; 4096];
                match rustix::io::read(from, &mut bytes) {
                    Ok(0) | Err(Errno::IO) => {
                        typed.push(b"\n");
                        input = None;
                    }
                    Ok(n) => typed.push(&bytes[..n]),
                    Err(Errno::INTR | Errno::AGAIN) => {}
                    Err(error) => return Err(error.into()),
                }
                while let Some(line) = typed.next() {
                    waiting.push_back(String::from_utf8_lossy(line).trim_end().to_owned());
                }
                if typed.rest().len() > ASK_LIMIT {
                    return Err(io::Error::new(
                        ErrorKind::InvalidData,
                        "A line of the input is longer than 1 MB. \
                         The console takes text with one command per line.",
                    ));
                }
            }
        }
    }

    /// True if the app has it now.
    fn start(&mut self, line: &str) -> io::Result<bool> {
        if words::split(line).is_ok_and(|words| words.is_empty()) {
            return Ok(false);
        }
        let kept = || History::open(history::place()).lines;
        if let Some(text) = own_command(line, kept) {
            writeln!(self.out, "{}", (self.letters)(&text))?;
            return Ok(false);
        }
        self.link.ask(&Ask::Run {
            line: line.to_owned(),
        });
        Ok(true)
    }

    /// The last line may well have been `quit`.
    fn closed(
        &mut self,
        well: bool,
        sent: Option<String>,
        left: Option<&String>,
    ) -> io::Result<bool> {
        self.settle(sent.is_none())?;
        self.out.flush()?;
        let text = match (sent, left) {
            (Some(line), _) => format!("The app closed before it answered `{line}`."),
            (None, Some(line)) if self.fixed => {
                format!("The app closed before it could run `{line}`.")
            }
            _ => return Ok(well),
        };
        Err(io::Error::new(ErrorKind::ConnectionAborted, text))
    }

    fn note(&mut self, note: Note) -> io::Result<()> {
        match note.kind {
            Kind::Progress => {
                self.progress = Some(note);
                Ok(())
            }
            // what others typed is not an answer to this script
            Kind::Echo if self.fixed => Ok(()),
            _ => self.print(&note),
        }
    }

    /// The job is over. How far it got only matters if it failed.
    fn settle(&mut self, ok: bool) -> io::Result<()> {
        let last = self.progress.take().filter(|_| !ok);
        let line = last.as_ref().map(lines).and_then(|mut lines| lines.pop());
        match line {
            Some(line) => writeln!(self.out, "Last progress: {}", (self.letters)(&line)),
            None => Ok(()),
        }
    }

    fn print(&mut self, note: &Note) -> io::Result<()> {
        let before = match note.kind {
            Kind::Echo => "> ".into(),
            _ => source(note),
        };
        let before = (self.letters)(&before);
        for line in lines(note) {
            let line = (self.letters)(&line);
            if note.kind == Kind::Error {
                self.out.flush()?;
                writeln!(self.errors, "{before}{line}")?;
            } else {
                writeln!(self.out, "{before}{line}")?;
            }
        }
        Ok(())
    }
}
