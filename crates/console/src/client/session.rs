//! A person at a terminal.

use std::collections::VecDeque;
use std::io;
use std::os::fd::BorrowedFd;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant, SystemTime};

use rustix::event::{PollFd, PollFlags};
use rustix::io::Errno;
use rustix::process::Signal;
use rustix::termios::{
    tcgetattr, tcsetattr, InputModes, LocalModes, OptionalActions, OutputModes, SpecialCodeIndex,
    Termios,
};

use super::bar::{self, Status};
use super::editor::{Act, Editor};
use super::history::History;
use super::keys::{Decoder, Key};
use super::look::Look;
use super::screen::{Below, Screen, TITLE_BACK};
use super::style::Ink;
use super::{foreground, own_command, Link};
use crate::sockets::wait;
use crate::text::clean;
use crate::wire::{Ask, Load, Tell};
use crate::words;

/// An app that has not greeted by now hangs.
const LATE: Duration = Duration::from_secs(1);
/// Tab gives up after this.
const COMPLETE: Duration = Duration::from_secs(1);
/// Overtaken progress of a job that others started goes after this.
const FADE: Duration = Duration::from_secs(2);
/// How often to look whether the terminal is ours again.
const BACKGROUND: Duration = Duration::from_millis(500);
/// How often to look for a new width.
const RESIZE: Duration = Duration::from_millis(250);
/// A step of the wheel that turns while something runs.
const TURN: Duration = Duration::from_millis(125);
/// What takes less is not worth a mention.
const BRIEF: Duration = Duration::from_millis(300);
/// Who waited this long may be doing something else.
const LONG: f32 = 10.0;
/// Readings of the load that are shown.
const LOADS: usize = 8;
/// In front of a line.
pub const PROMPT: &str = "❯ ";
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
    /// A square PNG.
    pub logo: &'a [u8],
    /// How long a terminal may take to say what it looks like.
    pub patience: Duration,
    /// This is a thread of the app itself, in the terminal that the app was started from.
    pub inside: bool,
}

pub fn run(socket: &Path, setup: Setup) -> io::Result<()> {
    let mut session = Session {
        link: Link::open(socket)?,
        input: setup.input,
        inside: setup.inside,
        logo: setup.logo,
        patience: setup.patience,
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
        place: String::new(),
        running: Vec::new(),
        ended: None,
        load: None,
        loads: Vec::new(),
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
    logo: &'a [u8],
    patience: Duration,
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
    /// The open tab.
    place: String,
    /// Commands at work in the app, and when they began.
    running: Vec<(String, Instant)>,
    /// The last that took a while, how long, and whether it went well.
    ended: Option<(String, Duration, bool)>,
    load: Option<Load>,
    /// Percent, oldest first.
    loads: Vec<f32>,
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

/// What has run for longest, unless it is hardly worth a mention.
fn job(running: &[(String, Instant)]) -> Option<(&str, Duration)> {
    let (line, since) = running.first()?;
    let spent = since.elapsed();
    (spent >= BRIEF).then_some((line, spent))
}

/// A name for the bar, where nothing may steer the terminal.
fn tidy(name: &str) -> String {
    clean(name).replace(['\n', '\t'], " ")
}

enum End {
    Bye,
    Crashed,
    /// It never greeted, and the person did not want to wait.
    Unanswered,
    /// Ctrl+D.
    Left,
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
            } else {
                self.screen.commit();
            }
            self.screen.flush()?;

            let app = PollFd::new(&self.link.stream, PollFlags::IN);
            let keys = PollFd::new(&self.input, PollFlags::IN);
            let ready = if front {
                let next = [fading, self.next_look()].into_iter().flatten().min();
                wait(&mut [app, keys], next)?
            } else {
                wait(&mut [app], Some(BACKGROUND))?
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
                self.read()?;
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

    /// When there is something to do although nothing has come.
    fn next_look(&self) -> Option<Duration> {
        let answer = self
            .completing
            .map(|end| end.saturating_duration_since(Instant::now()));
        let look = match job(&self.running) {
            Some(_) => TURN,
            None => RESIZE,
        };
        let rest = self.decoder.patience();
        let rest = rest.map(|time| time.saturating_sub(self.read.elapsed()));
        let greeting = (self.state == State::Greeting && !self.late())
            .then(|| LATE.saturating_sub(self.began.elapsed()));
        let look = Some(look);
        [answer, look, rest, greeting].into_iter().flatten().min()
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
            if self.screen.meet() {
                self.screen.flush()?;
                // the first lines should have the right colours
                let input = PollFd::new(&self.input, PollFlags::IN);
                if wait(&mut [input], Some(self.patience))?[0] {
                    self.read()?;
                }
            }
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

    /// Hour and minute.
    fn clock(&self) -> Option<(u32, u32)> {
        let ahead = self.load.as_ref()?.ahead;
        let now = SystemTime::now()
            .duration_since(SystemTime::UNIX_EPOCH)
            .ok()?;
        let minutes = now.as_secs().checked_add_signed(ahead.into())? / 60;
        Some(((minutes / 60 % 24) as u32, (minutes % 60) as u32))
    }

    fn draw(&mut self) {
        if self.state == State::Greeting {
            let text = "The app has not answered yet. Ctrl+C closes this console.";
            let queue = self.late().then(|| text.to_owned());
            return self.screen.draw(Below {
                queue,
                ..Below::default()
            });
        }
        let mine = matches!(self.state, State::Running { .. });
        let job = job(&self.running);
        let hint = match (mine, job) {
            (true, Some(_)) => "Ctrl+C stops it",
            (false, Some(_)) => "`stop` ends it",
            _ => "",
        };
        let ended = self.ended.as_ref();
        let status = Status {
            job,
            percent: self.screen.percent(),
            ended: ended.map(|(line, spent, ok)| (line.as_str(), *spent, *ok)),
            place: &self.place,
            title: &self.title,
            load: self.load.as_ref(),
            loads: &self.loads,
            clock: self.clock(),
            tick: job.map_or(0, |(_, spent)| {
                (spent.as_millis() / TURN.as_millis()) as usize
            }),
            round: self.screen.round(),
            unicode: true,
        };
        let prompt = self.editor.prompt();
        let below = Below {
            queue: self.queue(),
            prompt: Some((&prompt, &self.editor.line, self.editor.at)),
            hint,
            bar: Some(status),
        };
        self.screen.draw(below);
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

    /// Take in keys; [`Errno::IO`] if the terminal is gone.
    fn read(&mut self) -> io::Result<()> {
        if !foreground(self.input) {
            return Ok(());
        }
        let mut bytes = [0; 4096];
        match rustix::io::read(self.input, &mut bytes) {
            Ok(0) => return Err(Errno::IO.into()),
            Ok(n) => {
                self.read = Instant::now();
                self.decoder.feed(&bytes[..n], &mut self.keys);
                let screen = &mut self.screen;
                self.keys.retain(|key| {
                    match *key {
                        Key::Ground(ground) => screen.ground(ground),
                        Key::Row(row) => screen.found(row),
                        Key::Kitty(version) => screen.version(version),
                        _ => return true,
                    }
                    false
                });
            }
            Err(Errno::INTR | Errno::AGAIN) => {}
            Err(error) => return Err(error.into()),
        }
        Ok(())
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
            self.screen.typed(PROMPT, &line);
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
        self.screen.typed(PROMPT, &line);
        if words::split(&line).is_ok_and(|words| words.is_empty()) {
            return;
        }
        if let Some(text) = own_command(&line, || &self.editor.history.lines) {
            self.screen.say(Ink::Text, &text);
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
        self.screen.commit();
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
                self.screen.greet(&app, self.logo);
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
                self.title = tidy(&title);
                self.retitle();
                self.screen.fade(Duration::ZERO);
                self.state = State::Ready;
            }
            Tell::State {
                place,
                running,
                load,
            } => {
                self.place = tidy(&place);
                let now = Instant::now();
                let since = |seconds: f32| {
                    let spent = Duration::try_from_secs_f32(seconds).unwrap_or_default();
                    now.checked_sub(spent).unwrap_or(now)
                };
                let running = running.into_iter();
                self.running = running
                    .map(|job| (tidy(&job.line), since(job.seconds)))
                    .collect();
                if load.is_some() && load != self.load {
                    self.loads.extend(load.as_ref().map(|load| load.cpu));
                    let old = self.loads.len().saturating_sub(LOADS);
                    self.loads.drain(..old);
                    self.load = load;
                }
            }
            Tell::Ended { line, seconds, ok } => {
                let spent = Duration::try_from_secs_f32(seconds).unwrap_or_default();
                if seconds >= LONG {
                    let how = if ok { "Done after" } else { "Ended after" };
                    self.screen
                        .notify(&line, &format!("{how} {}", bar::time(spent)));
                }
                self.ended = Some((tidy(&line), spent, ok));
            }
            Tell::Title { title } => {
                self.title = tidy(&title);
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
            End::Bye => self.screen.say(Ink::Text, "The app has closed."),
            End::Left => {
                let text = "The app is still open. Its Console button opens a new console.";
                self.screen.say(Ink::Text, text);
            }
            End::Unanswered => {
                let text = "The app did not answer. If its window does not react either, \
                            end the app and start it again.";
                self.screen.say(Ink::Text, text);
            }
            End::Crashed => {
                let text = "The app stopped unexpectedly, probably a crash. \
                            The lines above are the last it sent.";
                self.screen.fail(text);
                self.screen
                    .say(Ink::Text, "Press Enter to close this window.");
                self.screen.commit();
                self.screen.flush()?;
                self.wait_for_enter()?;
            }
        }
        self.screen.commit();
        self.screen.flush()
    }

    fn wait_for_enter(&mut self) -> io::Result<()> {
        self.keys.clear();
        let leaves = |key: &Key| matches!(key, Key::Enter | Key::Ctrl('c' | 'd'));
        while foreground(self.input) && !self.keys.iter().any(leaves) {
            wait(&mut [PollFd::new(&self.input, PollFlags::IN)], None)?;
            self.read()?;
        }
        Ok(())
    }
}

impl Drop for Session<'_> {
    fn drop(&mut self) {
        self.release();
    }
}
