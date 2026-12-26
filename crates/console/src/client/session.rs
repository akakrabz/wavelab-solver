//! A person at a terminal.

use std::collections::VecDeque;
use std::io;
use std::os::fd::{AsFd, BorrowedFd};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use rustix::event::{PollFd, PollFlags};
use rustix::io::Errno;
use rustix::process::Signal;
use rustix::termios::{
    tcgetattr, tcsetattr, InputModes, LocalModes, OptionalActions, OutputModes, SpecialCodeIndex,
    Termios,
};

use super::editor::{Act, Editor};
use super::history::History;
use super::keys::{Decoder, Key};
use super::look::Look;
use super::screen::{Screen, Tone, TITLE_BACK};
use super::{foreground, own_command, wait, Link};
use crate::wire::{Ask, Tell};
use crate::words;

/// An app that has not greeted by now hangs.
const LATE: Duration = Duration::from_secs(1);
/// Tab gives up after this.
const COMPLETE: Duration = Duration::from_secs(1);
/// Overtaken progress of a job that others started goes after this.
const FADE: Duration = Duration::from_secs(2);
/// How often to look whether the terminal is ours again.
const BACKGROUND: Duration = Duration::from_millis(500);
/// How often to look for a new width while a line is on the screen.
const RESIZE: Duration = Duration::from_millis(250);
const PASTE_ON: &str = "\x1b[?2004h";
const PASTE_OFF: &str = "\x1b[?2004l";

/// Is a terminal in the modes set here?
static HELD: AtomicBool = AtomicBool::new(false);

/// For [`super::abandon`]: leave paste mode and the title, as far as they were set.
pub fn let_go() -> Option<String> {
    let title = Look::current().title.then_some(TITLE_BACK);
    let held = HELD.swap(false, Ordering::Relaxed);
    held.then(|| format!("{PASTE_OFF}{}\r\n", title.unwrap_or_default()))
}

pub struct Setup<'a> {
    pub input: BorrowedFd<'a>,
    pub output: BorrowedFd<'a>,
    pub look: Look,
    pub history: Option<PathBuf>,
    /// This is a thread of the app itself, in the terminal that the app was started from.
    pub inside: bool,
}

pub fn run(socket: &Path, setup: Setup) -> io::Result<()> {
    let mut session = Session {
        link: Link::open(socket)?,
        input: setup.input,
        inside: setup.inside,
        screen: Screen::new(setup.output, setup.look),
        editor: Editor::new(History::open(setup.history)),
        decoder: Decoder::default(),
        keys: VecDeque::new(),
        waiting: VecDeque::new(),
        state: State::Greeting,
        completing: None,
        answers: 0,
        app: String::new(),
        title: String::new(),
        hinted: false,
        began: Instant::now(),
        read: Instant::now(),
        saved: None,
    };
    match session.talk().and_then(|end| session.leave(end)) {
        // the window was closed
        Err(error) if error.raw_os_error() == Some(Errno::IO.raw_os_error()) => Ok(()),
        result => result,
    }
}

/// `stop` or its beginning, as the app would take it; no other command begins like this.
pub fn is_stop(line: &str) -> bool {
    begins(line, "stop", 2)
}

/// The same for `quit` and its other name.
pub fn is_quit(line: &str) -> bool {
    begins(line, "quit", 1) || begins(line, "exit", 3)
}

/// Is this line only the name, or at least so many letters of it?
fn begins(line: &str, name: &str, least: usize) -> bool {
    let words = words::split(line).unwrap_or_default();
    let [word] = words.as_slice() else {
        return false;
    };
    word.len() >= least && name.starts_with(&word.to_lowercase())
}

struct Session<'a> {
    link: Link,
    input: BorrowedFd<'a>,
    /// See [`Setup::inside`].
    inside: bool,
    screen: Screen<'a>,
    editor: Editor,
    decoder: Decoder,
    /// Not looked at yet.
    keys: VecDeque<Key>,
    /// Lines typed while another one runs.
    waiting: VecDeque<String>,
    state: State,
    /// Keys wait for the answer to Tab until then.
    completing: Option<Instant>,
    /// Completions still to come.
    answers: usize,
    /// Such as `Wavelab Solver`.
    app: String,
    /// Of the open project; may be empty.
    title: String,
    hinted: bool,
    began: Instant,
    /// Last time keys came.
    read: Instant,
    /// The terminal's modes while ours are set.
    saved: Option<Termios>,
}

#[derive(Clone, Copy, PartialEq)]
enum State {
    Greeting,
    Ready,
    Running {
        /// How often it was told to stop.
        stops: usize,
        /// Lines that the app has not finished; more than one after `quit`.
        left: usize,
    },
}

#[derive(Clone, Copy, PartialEq)]
enum End {
    Bye,
    Crashed,
    /// It never greeted, and the person did not want to wait.
    Unanswered,
    /// Ctrl+D.
    Left,
    /// The terminal is gone.
    Closed,
}

impl Session<'_> {
    fn talk(&mut self) -> io::Result<End> {
        loop {
            let front = foreground(self.input);
            self.hold(front)?;
            if self.late() {
                if let Some(end) = self.unanswered()? {
                    return Ok(end);
                }
            }
            while self.state != State::Greeting && self.completing.is_none() {
                let Some(key) = self.keys.pop_front() else {
                    break;
                };
                if let Some(end) = self.press(key)? {
                    return Ok(end);
                }
            }
            while self.state == State::Ready {
                let Some(line) = self.waiting.pop_front() else {
                    break;
                };
                self.start(line);
            }
            if front && self.saved.is_none() {
                // back from Ctrl+Z: whose terminal is it now?
                continue;
            }
            let fading = match self.state {
                State::Running { .. } => None,
                _ => self.screen.fade(FADE),
            };
            if front {
                self.draw();
            }
            self.screen.flush()?;

            let now = Instant::now();
            let timeout = match () {
                _ if !front => Some(BACKGROUND),
                _ => {
                    let answer = self
                        .completing
                        .map(|end| end.saturating_duration_since(now));
                    let look = self.screen.typing().then_some(RESIZE);
                    let rest = self.decoder.patience();
                    let rest = rest.map(|time| time.saturating_sub(self.read.elapsed()));
                    let greeting = (self.state == State::Greeting && !self.late())
                        .then(|| LATE.saturating_sub(self.began.elapsed()));
                    let all = [answer, look, rest, greeting, fading];
                    all.into_iter().flatten().min()
                }
            };
            let app = PollFd::new(&self.link.stream, PollFlags::IN);
            let keys = PollFd::new(&self.input, PollFlags::IN);
            let ready = if front {
                wait(&mut [app, keys], timeout)?
            } else {
                wait(&mut [app], timeout)?
            };
            if ready[0] {
                let open = self.link.read();
                while let Some(tell) = self.link.next() {
                    if let Some(end) = self.hear(tell) {
                        return Ok(end);
                    }
                }
                if !open {
                    return Ok(if self.link.crashed() {
                        End::Crashed
                    } else {
                        End::Bye
                    });
                }
            }
            if ready.get(1) == Some(&true) {
                if !self.read()? {
                    return Ok(End::Closed);
                }
            } else if let Some(time) = self.decoder.patience() {
                if self.read.elapsed() >= time {
                    self.keys.extend(self.decoder.give_up());
                }
            }
            let stop = self.keys.contains(&Key::Ctrl('c'));
            if stop || self.completing.is_some_and(|end| end <= Instant::now()) {
                self.completing = None;
            }
        }
    }

    fn late(&self) -> bool {
        self.state == State::Greeting && self.began.elapsed() >= LATE
    }

    /// The keys that end or suspend a console work without the app.
    fn unanswered(&mut self) -> io::Result<Option<End>> {
        if self
            .keys
            .iter()
            .any(|key| matches!(key, Key::Ctrl('c' | 'd')))
        {
            return Ok(Some(End::Unanswered));
        }
        if self.keys.contains(&Key::Ctrl('z')) {
            self.keys.retain(|key| *key != Key::Ctrl('z'));
            self.suspend()?;
        }
        Ok(None)
    }

    /// Set the terminal's modes while it is ours.
    fn hold(&mut self, front: bool) -> io::Result<()> {
        if !front {
            // the shell has its own modes now
            if self.saved.take().is_some() {
                HELD.store(false, Ordering::Relaxed);
            }
            self.screen.forget();
        } else if self.saved.is_none() {
            let saved = tcgetattr(self.input)?;
            let mut raw = saved.clone();
            raw.input_modes -= InputModes::ICRNL
                | InputModes::INLCR
                | InputModes::IGNCR
                | InputModes::IXON
                | InputModes::ISTRIP;
            // no signals either: they would reach the whole app
            raw.local_modes -=
                LocalModes::ICANON | LocalModes::ECHO | LocalModes::ISIG | LocalModes::IEXTEN;
            raw.output_modes |= OutputModes::OPOST | OutputModes::ONLCR;
            raw.special_codes[SpecialCodeIndex::VMIN] = 1;
            raw.special_codes[SpecialCodeIndex::VTIME] = 0;
            tcsetattr(self.input, OptionalActions::Now, &raw)?;
            self.saved = Some(saved);
            HELD.store(true, Ordering::Relaxed);
            self.screen.control(PASTE_ON);
            self.name(true);
        }
        Ok(())
    }

    fn release(&mut self) {
        if let Some(saved) = self.saved.take() {
            HELD.store(false, Ordering::Relaxed);
            self.screen.control(PASTE_OFF);
            self.screen.title_back();
            let _ = self.screen.flush();
            // from the background this would stop the whole app
            if foreground(self.input) {
                let _ = tcsetattr(self.input, OptionalActions::Now, &saved);
            }
        }
    }

    /// Tell the terminal its title.
    fn name(&mut self, first: bool) {
        let app = match self.app.as_str() {
            "" => "Wavelab Solver",
            app => app,
        };
        let title = match self.title.as_str() {
            "" => format!("{app} console"),
            title => format!("{title} · {app} console"),
        };
        self.screen.title(&title, first);
    }

    fn draw(&mut self) {
        let typing = match self.state {
            State::Greeting => false,
            State::Ready => true,
            // the row stays free for output until somebody types
            State::Running { .. } => self.editor.busy() || !self.waiting.is_empty(),
        };
        if !typing {
            let text = "The app has not answered yet. Ctrl+C closes this console.";
            let late = self.late().then(|| text.to_owned());
            return self.screen.draw(late, None);
        }
        let prompt = self.editor.prompt();
        let line = (prompt.as_str(), self.editor.line.as_str(), self.editor.at);
        self.screen.draw(self.queue(), Some(line));
    }

    /// The lines that wait, as one row.
    fn queue(&self) -> Option<String> {
        // more would not fit
        const SHOWN: usize = 20;
        let lines = self.waiting.iter().take(SHOWN).map(String::as_str);
        let lines = lines.collect::<Vec<_>>().join(" · ");
        let (text, end) = match self.waiting.len() {
            0 => return None,
            1 => (format!("Waiting: {lines}"), "  (Up takes it back)"),
            count => (
                format!("{count} waiting: {lines}"),
                "  (Up takes back the last)",
            ),
        };
        Some(self.screen.with_end(&text, end))
    }

    /// False if the terminal is gone.
    fn read(&mut self) -> io::Result<bool> {
        if !foreground(self.input) {
            return Ok(true);
        }
        let mut bytes = [0; 4096];
        match rustix::io::read(self.input, &mut bytes) {
            Ok(0) | Err(Errno::IO) => Ok(false),
            Ok(n) => {
                self.read = Instant::now();
                self.decoder.feed(&bytes[..n], &mut self.keys);
                Ok(true)
            }
            Err(Errno::INTR | Errno::AGAIN) => Ok(true),
            Err(error) => Err(error.into()),
        }
    }

    fn press(&mut self, key: Key) -> io::Result<Option<End>> {
        let running = matches!(self.state, State::Running { .. });
        let pasted = key == Key::Pasted;
        match key {
            Key::Ctrl('c') if running => {
                self.stop();
                return Ok(None);
            }
            Key::Up | Key::Ctrl('p') if !self.editor.busy() => {
                if let Some(line) = self.waiting.pop_back() {
                    self.editor.put(line);
                    return Ok(None);
                }
            }
            _ => {}
        }
        match self.editor.press(key) {
            Act::Edited => {}
            Act::Run(line) => self.enter(line, pasted),
            Act::Complete => {
                self.link.ask(&Ask::Complete {
                    line: self.editor.line.clone(),
                    at: self.editor.at,
                });
                self.answers += 1;
                self.completing = Some(Instant::now() + COMPLETE);
            }
            Act::Nothing => {
                if !std::mem::replace(&mut self.hinted, true) {
                    self.screen.hint(if self.inside {
                        "`quit` closes the app."
                    } else {
                        "Ctrl+D leaves this console."
                    });
                }
                // a button's job, or one whose console is gone: the app knows
                self.link.ask(&Ask::Stop);
            }
            // the shell gets its terminal back only when the app ends
            Act::Leave if self.inside => {
                let text = "This terminal belongs to the app while it runs. `quit` closes the app.";
                self.screen.hint(text);
            }
            Act::Leave => return Ok(Some(End::Left)),
            Act::Clear => self.screen.clear(false),
            Act::Suspend => self.suspend()?,
        }
        Ok(None)
    }

    /// Enter was pressed: run the line, or have it wait.
    fn enter(&mut self, line: String, pasted: bool) {
        if let Err(error) = self.editor.history.add(&line) {
            self.screen
                .hint(&format!("Lines typed here will not be remembered: {error}"));
        }
        if self.state == State::Ready && self.waiting.is_empty() {
            self.start(line);
        } else if is_stop(&line) {
            self.screen.typed("> ", &line);
            self.stop();
        } else if !line.trim().is_empty() {
            // what runs may never end; pasted lines are meant to run one after the other
            let hurry = !pasted && is_quit(&line);
            self.waiting.push_back(line);
            if hurry {
                for line in std::mem::take(&mut self.waiting) {
                    self.start(line);
                }
            }
        }
    }

    fn start(&mut self, line: String) {
        self.screen.mix();
        self.screen.typed("> ", &line);
        if words::split(&line).is_ok_and(|words| words.is_empty()) {
            return;
        }
        if let Some(text) = own_command(&line, || &self.editor.history.lines) {
            self.screen.say(Tone::Plain, &text);
            return;
        }
        self.link.ask(&Ask::Run { line });
        match &mut self.state {
            State::Running { left, .. } => *left += 1,
            state => *state = State::Running { stops: 0, left: 1 },
        }
    }

    /// End what runs here, and forget what was to follow.
    fn stop(&mut self) {
        let State::Running { stops, left } = &mut self.state else {
            return;
        };
        *stops += 1;
        let ask = *stops == 1 || *left > 1;
        let text = match *stops {
            1 => "Stopping…",
            2 if self.inside => "Still stopping. `quit` closes the app.",
            2 => "Still stopping. Ctrl+D leaves this console; the app goes on.",
            _ => "",
        };
        self.editor.put(String::new());
        let gone = match std::mem::take(&mut self.waiting).len() {
            0 => String::new(),
            1 => "The line that waited will not run.".to_owned(),
            count => format!("The {count} lines that waited will not run."),
        };
        let text = [text, &gone].join(" ");
        if !text.trim().is_empty() {
            self.screen.hint(text.trim());
        }
        if ask {
            self.link.ask(&Ask::Stop);
        }
    }

    /// Like any program that gets Ctrl+Z; without a shell nothing happens.
    fn suspend(&mut self) -> io::Result<()> {
        self.screen.erase();
        self.release();
        rustix::process::kill_current_process_group(Signal::TSTP)?;
        // another thread may be the one that takes the signal
        std::thread::sleep(Duration::from_millis(20));
        Ok(())
    }

    fn hear(&mut self, tell: Tell) -> Option<End> {
        match tell {
            Tell::Hello {
                app,
                number,
                title,
                log,
            } => {
                self.screen.say(Tone::Bold, &crate::text::clean(&app));
                let text = "`help` lists the commands, Tab completes names and files.";
                self.screen.say(Tone::Plain, text);
                for note in &log {
                    self.screen.note(note);
                }
                // the title goes without the version
                self.app = match app.rsplit_once(' ') {
                    Some((name, last)) if last.starts_with(|c: char| c.is_ascii_digit()) => {
                        name.to_owned()
                    }
                    _ => app,
                };
                if number > 1 {
                    self.app += &format!(" {number}");
                }
                self.title = title;
                self.retitle();
                self.screen.fade(Duration::ZERO);
                self.state = State::Ready;
            }
            Tell::Title { title } => {
                self.title = title;
                self.retitle();
            }
            Tell::Note(note) => self.screen.note(&note),
            Tell::Done { .. } => {
                self.screen.settle();
                match &mut self.state {
                    State::Running { left, .. } if *left > 1 => *left -= 1,
                    State::Running { .. } => self.state = State::Ready,
                    _ => {}
                }
            }
            Tell::Words { start, words } => {
                self.answers = self.answers.saturating_sub(1);
                // an older answer came too late
                if self.answers == 0 && self.completing.take().is_some() {
                    let choices = self.editor.complete(start, words);
                    if !choices.is_empty() {
                        self.choose(&choices);
                    }
                }
            }
            Tell::Clear => self.screen.clear(true),
            Tell::Bye => return Some(End::Bye),
        }
        None
    }

    /// While the terminal is a shell's, its title is too.
    fn retitle(&mut self) {
        if self.saved.is_some() {
            self.name(false);
        }
    }

    fn choose(&mut self, choices: &[String]) {
        self.screen.typed(&self.editor.prompt(), &self.editor.line);
        let plain = |word: &String| words::split(word).ok()?.pop();
        let choices: Vec<String> = choices.iter().filter_map(plain).collect();
        self.screen.choices(&choices);
    }

    fn leave(&mut self, end: End) -> io::Result<()> {
        if end == End::Closed {
            return Ok(());
        }
        self.screen.settle();
        self.screen.erase();
        match self.waiting.len() {
            0 => {}
            1 => self.screen.hint("The line that waited did not run."),
            count => {
                let text = format!("The {count} lines that waited did not run.");
                self.screen.hint(&text);
            }
        }
        match end {
            End::Bye => self.screen.say(Tone::Plain, "The app has closed."),
            End::Left => {
                let text = "The app is still open. Its Console button opens a new console.";
                self.screen.say(Tone::Plain, text);
            }
            End::Unanswered => {
                let text = "The app did not answer. If its window does not react either, \
                            end the app and start it again.";
                self.screen.say(Tone::Plain, text);
            }
            End::Crashed => {
                let text = "The app stopped unexpectedly, probably a crash. \
                            The lines above are the last it sent.";
                self.screen.say(Tone::Error, text);
                self.screen
                    .say(Tone::Plain, "Press Enter to close this window.");
                self.screen.flush()?;
                self.wait_for_enter()?;
            }
            End::Closed => {}
        }
        self.screen.flush()
    }

    fn wait_for_enter(&mut self) -> io::Result<()> {
        self.keys.clear();
        let leaves = |key: &Key| matches!(key, Key::Enter | Key::Ctrl('c' | 'd'));
        while foreground(self.input) && !self.keys.iter().any(leaves) {
            wait(&mut [PollFd::new(&self.input.as_fd(), PollFlags::IN)], None)?;
            if !self.read()? {
                break;
            }
        }
        Ok(())
    }
}

impl Drop for Session<'_> {
    fn drop(&mut self) {
        self.release();
    }
}
