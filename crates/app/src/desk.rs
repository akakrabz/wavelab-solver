//! The app behind the window: runs commands, keeps the project.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime};

use console::{Hub, Job, Kind, Note};
use egui::{Context, ViewportCommand};
use toml::{Table, Value};

use crate::app::{WavelabApp, Wish};
use crate::commands::TABLE;
use crate::demos::{self, Demo};
use crate::echo::{Act, Hand};
use crate::lessons::{self, Way};
use crate::module::Module;
use crate::sessions::{self, Session, Sessions};
use crate::{left, program, project, shot, tree};

/// Command files that run command files, at most.
const DEEPEST: usize = 16;
/// Time for commands between two frames.
const SLICE: Duration = Duration::from_millis(8);
/// Between copies kept in case of a crash.
const AUTOSAVE: Duration = Duration::from_secs(5);
/// Longest command file, bytes.
const LONGEST: u64 = 64 << 20;
/// Until a look whether a copy is written.
const COPYING: Duration = Duration::from_millis(500);
/// Between looks whether the title still tells the truth.
const RETITLE: Duration = Duration::from_secs(1);
/// Lines shown of what one action changed.
const ECHOED: usize = 8;
/// Endings of a project file, the usual one first.
const PROJECTS: &[&str] = &[project::ENDING, "toml"];

/// A command that takes a while.
enum Work {
    Thread {
        /// Hears how it went, at the end.
        done: Receiver<Ending>,
        /// Set to ask it to stop.
        stop: Arc<AtomicBool>,
        /// It may go on in the dark once it was asked. It sets `stop` itself before it
        /// shows or writes anything, and does neither if that was set already.
        silent: bool,
    },
    Wait(Instant),
    /// One reading, once there is something to compare with.
    Reading(Instant),
    Usage {
        next: Instant,
        end: Option<Instant>,
    },
    Measure {
        begin: Instant,
        end: Instant,
        /// For what was recorded.
        file: Option<PathBuf>,
    },
    /// A run of the Acoustics tab.
    Sound {
        run: Arc<dyn acoustics::Run>,
        /// Last line of progress.
        told: String,
    },
}

/// The error is empty if the console has heard it already.
type Ending = Result<(), String>;

enum Outcome {
    Done,
    Work(Work),
    /// Name and lines of a command file.
    Script(String, Vec<String>),
    /// A demo begins, or a step of a lesson.
    Scene {
        name: String,
        lines: Vec<String>,
        /// Lines of the file before them.
        before: usize,
        /// The command that leads there again.
        again: String,
    },
}

type Answer = Result<Outcome, String>;

struct Script {
    name: String,
    lines: std::vec::IntoIter<String>,
    line: usize,
    /// It is a demo or a step of a lesson: which opening of one, counted since the start.
    demo: Option<u64>,
}

/// A command file being written.
struct Recording {
    path: PathBuf,
    file: std::fs::File,
    lines: usize,
}

/// One typed line with all it started.
struct Task {
    job: Option<Job>,
    /// It takes a while; recorded once it went well.
    later: Option<String>,
    first: Option<String>,
    scripts: Vec<Script>,
    work: Option<Work>,
    stopped: bool,
    /// It has asked the app to close.
    quits: bool,
}

/// Time and size of a file: they change when somebody else writes it.
type Stamp = (SystemTime, u64);

/// What was open before the first demo.
struct Before {
    state: Table,
    saved: Table,
    file: Option<PathBuf>,
    stamp: Option<Stamp>,
}

/// The copy for a crash.
struct Autosave {
    checked: Instant,
    /// Something may have changed since.
    touched: bool,
    /// What it holds.
    done: Option<Session>,
    writing: Option<Writing>,
    /// The user knows that it does not work.
    warned: bool,
}

/// A thread at work on the copy, and what that will hold.
type Writing = (std::thread::JoinHandle<Result<(), String>>, Option<Session>);

impl Default for Autosave {
    fn default() -> Self {
        Self {
            checked: Instant::now(),
            touched: false,
            done: None,
            writing: None,
            warned: false,
        }
    }
}

impl Task {
    fn new(job: Job) -> Self {
        Self {
            first: Some(job.line.clone()),
            job: Some(job),
            later: None,
            scripts: Vec::new(),
            work: None,
            stopped: false,
            quits: false,
        }
    }

    /// The demo that it is about to go on with.
    fn demo(&self) -> Option<u64> {
        self.scripts.last().and_then(|s| s.demo)
    }

    fn stop(&mut self) {
        self.stopped = true;
        if let Some(Work::Thread { stop, silent, .. }) = &self.work {
            let first = !stop.swap(true, Ordering::AcqRel);
            if first && *silent {
                self.work = None;
            }
        }
    }
}

pub struct Desk {
    pub lab: WavelabApp,
    /// Shown in the window when no terminal could show it.
    pub notice: Arc<Mutex<Option<String>>>,
    /// A notice of ours, and the command that makes it out of date once it works.
    complaint: Option<(&'static str, String)>,
    ctx: Context,
    hub: Hub,
    file: Option<PathBuf>,
    /// State as saved, loaded or started with.
    saved: Table,
    meter: vitals::Meter,
    tasks: Vec<Task>,
    benchmarking: Arc<AtomicBool>,
    /// A file window is open.
    asking: Arc<AtomicBool>,
    hand: Hand,
    recording: Option<Recording>,
    /// Demos opened so far.
    demos: u64,
    /// The demo whose commands still run.
    staging: Option<u64>,
    before: Option<Before>,
    title: String,
    /// The state may have changed since the title was made, then.
    touched: bool,
    titled: Option<Instant>,
    /// Word from the last session, whether it ended with unsaved work.
    left: Option<PathBuf>,
    /// `stop` was typed; every task hears it after this round.
    stopping: bool,
    /// The task at work came from a button, whose user may not see the console.
    button: bool,
    /// Its command.
    command: Option<&'static str>,
    /// What `restore` reads; none without a window or a home folder.
    sessions: Option<Sessions>,
    autosave: Autosave,
    /// Of the project file as we know it.
    stamp: Option<Stamp>,
    /// When closing was refused because the session could not be kept.
    refused: Option<Instant>,
    /// Closing for good.
    leaving: bool,
    kept: bool,
    /// This program, to run parts of itself apart.
    program: Result<PathBuf, String>,
    window: bool,
    pub quitting: bool,
}

impl Desk {
    pub fn new(ctx: &Context, hub: Hub, lab: WavelabApp, window: bool) -> Self {
        let saved = lab.state(ctx).unwrap_or_default();
        acoustics::work::LIBS.get_or_init(|| solver_libs);
        if window {
            acoustics::work::measure();
        }
        let kept = project::state_dir().filter(|_| window);
        let mut desk = Self {
            lab,
            notice: Arc::default(),
            complaint: None,
            ctx: ctx.clone(),
            hub,
            file: None,
            saved,
            meter: vitals::Meter::new(),
            tasks: Vec::new(),
            benchmarking: Arc::default(),
            asking: Arc::default(),
            hand: Hand::default(),
            recording: None,
            demos: 0,
            staging: None,
            before: None,
            title: "Wavelab Solver".to_owned(),
            touched: false,
            titled: None,
            left: kept.as_ref().map(|d| d.join("left")),
            stopping: false,
            button: false,
            command: None,
            sessions: kept.map(|d| Sessions::new(d.join("sessions"))),
            autosave: Autosave::default(),
            stamp: None,
            refused: None,
            leaving: false,
            kept: false,
            program: std::env::current_exe().map_err(project::reason),
            window,
            quitting: false,
        };
        let tabs = desk.lab.tabs().iter().map(|m| m.name().to_owned());
        desk.hub.set_words("tab", tabs.collect());
        let names = TABLE.commands.iter().map(|c| c.name.to_owned());
        desk.hub.set_words("command", names.collect());
        desk.hub.set_words("demo", demos::words());
        desk.hub.set_words("lesson", lessons::words());
        desk.offer_settings();
        let mut meter = vitals::Meter::new();
        desk.hub.set_meter(move || {
            let load = load(&meter.read());
            profile::count("processor", profile::Unit::Percent, f64::from(load.cpu));
            profile::count("memory", profile::Unit::Bytes, load.memory as f64);
            load
        });
        // the second app and later ones have a number in their title from the start
        desk.touched = desk.hub.number() > 1;
        if desk.sessions.as_ref().is_some_and(Sessions::crashed) {
            let text =
                "Wavelab Solver ended unexpectedly last time. `restore` brings back what was open.";
            desk.say(Kind::Warn, text);
        }
        desk.remind();
        desk
    }

    /// Say that the last session ended with unsaved work, once.
    fn remind(&self) {
        if let Some(note) = self.left.as_ref().and_then(|f| left::take(f)) {
            self.out(note);
        }
    }

    /// Leave word for the next start; call it when the app closes.
    fn leave_word(&self) {
        let Some(file) = &self.left else { return };
        let unsaved = self.changes().map_or(0, |c| c.len());
        // the word there now is from another app that closed since we started
        if unsaved == 0 {
            return;
        }
        let name = self.file.as_ref().and_then(|f| f.file_name());
        left::put(file, unsaved, name.map(|n| n.to_string_lossy()).as_deref());
    }

    /// Names for Tab in the console.
    fn offer_settings(&mut self) {
        let (state, words) = lab_ui::settings::with_words(|| self.lab.state(&self.ctx));
        if let Ok(state) = state {
            // the look has commands with the same words
            let look = ["theme", "notation"].into_iter().filter_map(|name| {
                let words = match TABLE.find(name).ok()?.args {
                    [console::Arg::One(words)] => words.iter().map(|w| (*w).to_owned()).collect(),
                    _ => return None,
                };
                Some((format!("{}.{name}", project::LOOK_KEY), words))
            });
            let leaves = tree::leaves("", &Value::Table(state));
            let switches = leaves.iter().filter(|(_, v)| v.is_bool());
            let switches = switches.map(|(n, _)| (n.clone(), vec!["on".into(), "off".into()]));
            let values = words.into_iter().chain(look).chain(switches);
            self.hub.set_values(values.collect());
            let names = leaves.into_iter();
            let names = names.map(|(n, _)| n).filter(|n| n != project::OPEN_KEY);
            self.hub.set_words("setting", names.collect());
        }
    }

    /// The open tab.
    fn on_show(&self) -> &dyn Module {
        self.lab.tabs()[self.lab.open()].as_ref()
    }

    fn say(&self, kind: Kind, text: impl Into<String>) {
        self.hub.say(Note::new(kind, text));
    }

    fn out(&self, text: impl Into<String>) {
        self.say(Kind::Out, text);
    }

    fn complain(&mut self, text: &str) {
        self.say(Kind::Error, text);
        // no terminal would show it, or not to the right eyes
        if self.window && (self.button || self.hub.terminals() == 0) {
            notify(&self.notice, &self.ctx, text);
            self.complaint = self.command.map(|c| (c, text.to_owned()));
        }
    }

    /// `command` has worked: take back the notice that it did not.
    fn take_back(&mut self, command: &str) {
        if self.complaint.as_ref().is_none_or(|(c, _)| *c != command) {
            return;
        }
        let old = self.complaint.take().map(|(_, text)| text);
        if let Ok(mut n) = self.notice.lock() {
            // it may show something newer
            if *n == old {
                *n = None;
                self.ctx.request_repaint();
            }
        }
    }

    /// In the window and in every terminal.
    fn warn_window(&self, text: &str) {
        self.say(Kind::Warn, text);
        notify(&self.notice, &self.ctx, text);
    }

    /// The same until `save` works.
    fn warn_unsaved(&mut self, text: String) {
        self.warn_window(&text);
        self.complaint = Some(("save", text));
    }

    pub fn idle(&self) -> bool {
        self.tasks.is_empty()
    }

    fn save_trace(&self, recording: &profile::Recording, file: &Path) -> Result<(), String> {
        let name = file.display();
        let saved = recording.save(file, "Wavelab Solver");
        saved.map_err(|e| format!("Could not write {name}: {}", project::reason(e)))?;
        let threads = match recording.threads() {
            1 => "1 thread".to_owned(),
            n => format!("{n} threads"),
        };
        let mut text = format!(
            "Saved {name}: {:.1} s of {threads}. To see it, drop it on https://ui.perfetto.dev",
            recording.seconds(),
        );
        if recording.full {
            text += ". It became too long and ended before you stopped it";
        }
        self.hub.say(Note::new(Kind::Good, text).about(file));
        Ok(())
    }

    /// Drawing at full speed is wanted.
    pub fn measuring(&self) -> bool {
        let measure = |t: &Task| matches!(t.work, Some(Work::Measure { .. }));
        self.tasks.iter().any(measure)
    }

    /// Run what was typed. Call often; never blocks for long.
    pub fn tick(&mut self) {
        profiling::scope!("commands");
        while let Some(job) = self.hub.next() {
            self.tasks.push(Task::new(job));
        }
        for t in &mut self.tasks {
            // only for the eyes of a console that is gone; a benchmark goes on, as its result is kept
            let vain = matches!(t.work, Some(Work::Usage { .. } | Work::Wait(_)))
                && t.job.as_ref().is_some_and(Job::deserted);
            if !t.stopped && (vain || t.job.as_ref().is_some_and(Job::stopped)) {
                t.stop();
            }
        }
        let end = Instant::now() + SLICE;
        for mut task in std::mem::take(&mut self.tasks) {
            self.button = task.job.as_ref().is_some_and(|j| !j.typed);
            self.command = task.job.as_ref().and_then(|j| {
                let words = console::words::split(&j.line).ok()?;
                Some(TABLE.find(words.first()?).ok()?.name)
            });
            match self.advance(&mut task, end) {
                None => self.tasks.push(task),
                Some(ok) => {
                    // one that failed or was stopped stays as far as it came
                    if task.demo().is_some() && task.demo() == self.staging {
                        self.staged();
                    }
                    if let Some(command) = self.command.filter(|_| ok) {
                        self.take_back(command);
                    }
                    if let Some(line) = task.later.take().filter(|_| ok) {
                        self.record(&line);
                    }
                    if let Some(job) = task.job.take() {
                        job.done(ok);
                    }
                }
            }
        }
        (self.button, self.command) = (false, None);
        if std::mem::take(&mut self.stopping) {
            self.tasks.iter_mut().for_each(Task::stop);
        }
        self.hub.set_open(self.on_show().name());
        self.lab.read = self.hub.terminals() > 0;
        self.autosave();
        self.retitle();
        self.wake();
    }

    /// End what still runs, so that no program outlives the app.
    pub fn shut(&mut self) {
        let end = Instant::now() + Duration::from_secs(2);
        let silent = |t: &Task| matches!(t.work, Some(Work::Thread { silent: true, .. }));
        // a picture may be nearly done
        self.tasks
            .iter_mut()
            .filter(|t| !silent(t))
            .for_each(Task::stop);
        for mut t in self.tasks.drain(..) {
            if let Some(Work::Thread { done, .. }) = &t.work {
                let left = end.saturating_duration_since(Instant::now());
                let ok = matches!(done.recv_timeout(left), Ok(Ok(())));
                if ok && t.scripts.is_empty() {
                    if let Some(job) = t.job.take() {
                        job.done(true);
                    }
                }
            }
            t.stop();
        }
    }

    /// Come back when the next piece of work is due.
    fn wake(&self) {
        let now = Instant::now();
        let due = self.tasks.iter().map(|t| match &t.work {
            // it wakes us itself
            Some(Work::Thread { .. }) => Duration::from_millis(250),
            Some(Work::Wait(t) | Work::Reading(t)) => t.saturating_duration_since(now),
            Some(Work::Usage { next, .. }) => next.saturating_duration_since(now),
            Some(Work::Sound { .. }) => Duration::from_millis(100),
            Some(Work::Measure { .. }) | None => Duration::ZERO,
        });
        if let Some(d) = due.min() {
            self.ctx.request_repaint_after(d);
        }
    }

    /// Success or failure once the task is over.
    fn advance(&mut self, task: &mut Task, end: Instant) -> Option<bool> {
        loop {
            // another one took its place
            if task.demo().is_some() && task.demo() != self.staging && !task.stopped {
                task.stop();
            }
            if let Some(work) = &mut task.work {
                let ok = self.poll(work, task.stopped)?;
                let whole = ok && matches!(work, Work::Thread { .. });
                task.work = None;
                // the wish to stop came too late
                if whole && task.scripts.is_empty() {
                    return Some(true);
                }
                if !ok && !task.stopped {
                    return Some(false);
                }
            }
            if task.stopped {
                self.say(Kind::Warn, "Stopped.");
                return Some(false);
            }
            if self.quitting {
                if let Some(line) = &task.first {
                    self.complain(&format!("The app is closing, so this did not run: {line}"));
                    return Some(false);
                }
                // its own `quit` is no surprise
                let cut = task.scripts.iter().find(|s| s.lines.len() > 0);
                let Some(script) = cut.filter(|_| !task.quits) else {
                    return Some(true);
                };
                let (name, line) = (&script.name, script.line);
                self.complain(&format!(
                    "The app is closing, so {name} stopped after line {line}."
                ));
                return Some(false);
            }
            let mut place = String::new();
            let line = if let Some(line) = task.first.take() {
                line
            } else {
                let Some(script) = task.scripts.last_mut() else {
                    return Some(true);
                };
                let Some(line) = script.lines.next() else {
                    if script.demo.is_some() {
                        self.staged();
                        self.explain();
                    }
                    task.scripts.pop();
                    continue;
                };
                script.line += 1;
                place = format!("{}, line {}: ", script.name, script.line);
                if line.trim().is_empty() || line.trim_start().starts_with('#') {
                    continue;
                }
                // a scene is there to be looked at; `demo commands` tells how it was set
                if script.demo.is_none() {
                    self.say(Kind::Echo, line.trim());
                }
                line
            };
            let own = task.demo().is_some();
            let answer = self.step(&line, own);
            task.quits |= self.quitting;
            self.touch();
            if place.is_empty() {
                match &answer {
                    Ok(Outcome::Done) => self.record(&line),
                    Ok(Outcome::Scene { again, .. }) => task.later = Some(again.clone()),
                    Ok(_) => task.later = Some(line),
                    Err(_) => {}
                }
            }
            match answer {
                Ok(Outcome::Done) => {}
                Ok(Outcome::Work(w)) => task.work = Some(w),
                Ok(Outcome::Script(name, lines)) => {
                    if task.scripts.len() >= DEEPEST {
                        self.complain(&format!("{place}Command files run each other too deep."));
                        return Some(false);
                    }
                    task.scripts.push(Script {
                        name,
                        lines: lines.into_iter(),
                        line: 0,
                        demo: None,
                    });
                }
                Ok(Outcome::Scene {
                    name,
                    lines,
                    before,
                    ..
                }) => task.scripts.push(Script {
                    name,
                    lines: lines.into_iter(),
                    line: before,
                    demo: self.staging,
                }),
                Err(e) => {
                    self.complain(&format!("{place}{e}"));
                    return Some(false);
                }
            }
            // who quits is not asked again
            if Instant::now() > end && !self.quitting {
                return None;
            }
        }
    }

    /// Run a line, perhaps while somebody drags something in the window.
    ///
    /// `own`: it is a line of the demo on show.
    fn step(&mut self, line: &str, own: bool) -> Answer {
        let busy = self.hand.busy();
        // what was done by hand up to here came first
        self.end_action();
        let answer = self.run(line, own);
        self.touched = true;
        if busy {
            self.hand.begin(&self.ctx, self.state().ok());
        }
        answer
    }

    fn poll(&mut self, work: &mut Work, stopped: bool) -> Option<bool> {
        let now = Instant::now();
        match work {
            Work::Thread { done, .. } => match done.try_recv() {
                Ok(Ok(())) => Some(true),
                Ok(Err(e)) => {
                    if !e.is_empty() && !stopped {
                        self.complain(&e);
                    }
                    Some(false)
                }
                Err(TryRecvError::Empty) => None,
                Err(TryRecvError::Disconnected) => {
                    self.complain("It ended unexpectedly. This is a bug in Wavelab Solver.");
                    Some(false)
                }
            },
            Work::Wait(end) => (stopped || now >= *end).then_some(true),
            Work::Reading(end) => {
                if now < *end {
                    return None;
                }
                let text = self.meter.read().to_string();
                self.out(text);
                Some(true)
            }
            Work::Usage { next, end } => {
                if stopped || end.is_some_and(|e| now >= e) {
                    // the last reading stays on the screen
                    let last = usage_line(&self.meter.read());
                    self.out(last);
                    return Some(true);
                }
                if now >= *next {
                    let line = usage_line(&self.meter.read());
                    self.say(Kind::Progress, line);
                    *next = now + Duration::from_millis(500);
                }
                None
            }
            Work::Sound { run, told } => {
                if stopped {
                    run.stop();
                }
                if !run.over() {
                    let line = run.words();
                    if *told != line {
                        self.say(Kind::Progress, line.clone());
                        *told = line;
                    }
                    return None;
                }
                let outcome = run.outcome();
                // for a picture before the tab is drawn again
                if let Ok(lab) = self.sound() {
                    lab.collect();
                }
                match outcome {
                    Ok(text) => {
                        self.say(Kind::Good, text);
                        Some(true)
                    }
                    Err(_) if stopped => Some(false),
                    // the button in the window, or another console
                    Err(e) if e == acoustics::STOPPED => {
                        self.say(Kind::Warn, "Stopped.");
                        Some(false)
                    }
                    Err(e) => {
                        self.complain(&e);
                        Some(false)
                    }
                }
            }
            Work::Measure { begin, end, file } => {
                if !stopped && now < *end {
                    return None;
                }
                let title = self.on_show().title();
                // the user's own recording goes on
                let own = self.lab.pace.recording.is_none();
                let recording = own.then(profile::stop).flatten();
                match self.lab.pace.frames.since(*begin) {
                    Some(speed) => {
                        let window = if self.window {
                            ""
                        } else {
                            ", without a window"
                        };
                        let more = recording.as_ref();
                        let more = more.map(|it| crate::pace::report(it, speed.frames));
                        let more = more.unwrap_or_default();
                        self.out(format!("{title}{window}\n{speed}\n{more}"));
                        match (file, recording) {
                            (Some(file), Some(recording)) => {
                                let saved = self.save_trace(&recording, file);
                                Some(saved.map_err(|e| self.complain(&e)).is_ok())
                            }
                            _ => Some(true),
                        }
                    }
                    None if stopped => Some(false),
                    None => {
                        self.complain("Nothing was drawn: the window is hidden or minimised.");
                        Some(false)
                    }
                }
            }
        }
    }

    fn run(&mut self, line: &str, own: bool) -> Answer {
        let words = console::words::split(line)?;
        let Some((name, args)) = words.split_first() else {
            return Ok(Outcome::Done);
        };
        let command = TABLE.find(name)?;
        let args: Vec<&str> = args.iter().map(String::as_str).collect();
        let usage = || TABLE.usage(name);
        match (command.name, args.as_slice()) {
            ("load", args) => {
                let (discard, args) = flag(args, "--discard");
                let [file] = args.as_slice() else {
                    return Err(usage());
                };
                let file = path(file);
                let named = named(file.clone(), PROJECTS);
                let whole = file.is_file() || file.exists() && !named.exists();
                self.load(if whole { &file } else { &named }, discard)?;
            }
            ("save", args) => {
                let (replace, args) = flag(args, "--replace");
                match args.as_slice() {
                    [] => self.save(None, replace)?,
                    [file] => self.save(Some(named(new_file(file)?, PROJECTS)), replace)?,
                    _ => return Err(usage()),
                }
            }
            // the demo has a fresh lab already
            ("new", _) if own => {}
            ("new", []) => self.new_project(false)?,
            ("new", ["--discard"]) => self.new_project(true)?,
            ("restore", args) => {
                let (discard, args) = flag(args, "--discard");
                match args.as_slice() {
                    [] => self.restore(None, discard)?,
                    [n] => self.restore(Some(n), discard)?,
                    _ => return Err(usage()),
                }
            }
            ("sessions", []) => self.list_sessions(),
            ("project", []) => self.describe()?,
            ("picture", args) => {
                let (replace, args) = flag(args, "--replace");
                match args.as_slice() {
                    [file, rest @ ..] if rest.len() < 3 => {
                        return self.picture(file, rest, replace);
                    }
                    _ => return Err(usage()),
                }
            }
            ("tabs", []) => self.list_tabs(),
            ("tab", [name]) => {
                let i = self.find_tab(name)?;
                self.lab.go(i);
                // a demo has a title of its own
                if !own {
                    self.out(self.lab.tabs()[i].title());
                }
            }
            ("examples", rest @ ([] | [_])) => self.list_examples(rest)?,
            ("example", [_, ..]) => self.example(&args)?,
            ("demo", []) => self.list_demos(None),
            ("demo", ["end"]) => self.end_demos("demo")?,
            ("demo", ["commands"]) => {
                let lines = self.lab.shelf.commands();
                self.out(lines.ok_or("No demo is open.")?);
            }
            ("demo", args) => {
                let word = args.join(" ");
                if let Some(tab) = demos::folder(&word) {
                    self.list_demos(Some(tab));
                } else {
                    let i = self.find_demo(&word)?;
                    return self.open_demo(i);
                }
            }
            ("lesson", []) => self.list_lessons(),
            ("lesson", ["end"]) => self.end_demos("lesson")?,
            ("lesson", ["show"]) => return self.run(self.lab.guide.answer()?, false),
            ("lesson", args) => return self.open_lesson(&args.join(" ")),
            ("get", rest @ ([] | [_])) => self.get(rest.first().copied())?,
            ("set", [name, "=", value, rest @ ..]) | ("set", [name, value, rest @ ..]) => {
                self.set(name, &[&[*value], rest].concat().join(" "), own)?;
            }
            ("reset", rest @ ([] | [_])) => self.reset(rest)?,
            ("report", rest @ ([] | [_])) => self.report(rest)?,
            ("play" | "pause", []) => self.play(command.name == "play"),
            ("theme", [name]) => self.set("look.theme", name, own)?,
            ("notation", [name]) => self.set("look.notation", name, own)?,
            ("solve", []) => {
                let run = self.sound()?.solve()?;
                return Ok(self.follow(run));
            }
            ("sweep", args) => {
                let run = self.sound()?.sweep(args)?;
                return Ok(self.follow(run));
            }
            ("monte", args) => {
                let run = self.sound()?.monte(args)?;
                return Ok(self.follow(run));
            }
            ("part", args) => self.part(args, &usage)?,
            ("import", [file]) => self.import(&path(file), false)?,
            ("import", [file, "whole"]) => self.import(&path(file), true)?,
            ("export", args) => self.export(args, &usage)?,
            ("usage", []) => {
                self.meter.read();
                let end = Instant::now() + Duration::from_secs(1);
                return Ok(Outcome::Work(Work::Reading(end)));
            }
            ("usage", ["live", rest @ ..]) if rest.len() < 2 => {
                let end = match rest {
                    [s] => Some(Instant::now() + seconds(s)?),
                    _ => None,
                };
                return Ok(Outcome::Work(Work::Usage {
                    next: Instant::now(),
                    end,
                }));
            }
            ("performance", ["start"]) => {
                if self.lab.pace.recording.is_some() {
                    return Err(
                        "A recording is already running. `performance stop` saves it.".into(),
                    );
                }
                self.lab.pace.recording = Some(Instant::now());
                profile::start();
                self.say(Kind::Good, "Recording. `performance stop` saves it.");
            }
            ("performance", ["stop", rest @ ..]) => {
                let (replace, rest) = flag(rest, "--replace");
                let file = match rest.as_slice() {
                    [] => free_name("trace", TRACE),
                    [file] => new_trace(file, replace)?,
                    _ => return Err(usage()),
                };
                let begin = self.lab.pace.recording;
                let begin = begin.ok_or("Nothing is recorded. Start with: performance start")?;
                self.lab.pace.recording = None;
                let recording = profile::stop().ok_or("Nothing was recorded.")?;
                let frames = self.lab.pace.frames.count(begin);
                let report = crate::pace::report(&recording, frames);
                let drawn = match frames {
                    0 => String::new(),
                    n => format!("{n} frames\n"),
                };
                self.out(format!("{drawn}{report}").trim_start().to_owned());
                self.save_trace(&recording, &file)?;
            }
            ("performance", args) => {
                let (replace, args) = flag(args, "--replace");
                let (span, file) = match args.as_slice() {
                    [] => (Duration::from_secs(2), None),
                    [span] => (seconds(span)?, None),
                    [span, file] => (seconds(span)?, Some(new_trace(file, replace)?)),
                    _ => return Err(usage()),
                };
                if self.lab.pace.recording.is_none() {
                    profile::start();
                } else if file.is_some() {
                    return Err(
                        "A recording is already running. `performance stop FILE` saves it.".into(),
                    );
                }
                let begin = Instant::now();
                return Ok(Outcome::Work(Work::Measure {
                    begin,
                    end: begin + span,
                    file,
                }));
            }
            ("system", []) => {
                let hub = self.hub.clone();
                // a driver that hangs must not hold up `stop`
                return self.thread("system", true, move |stop| {
                    let text = vitals::System::read().to_string();
                    if !stop.swap(true, Ordering::AcqRel) {
                        hub.say(Note::new(Kind::Out, text));
                    }
                    Ok(())
                });
            }
            ("benchmark", ["setup"]) => return self.benchmark_setup(),
            ("benchmark", rest) => return self.benchmark(rest, &usage),
            ("run", [file]) => return script(&path(file)),
            ("stop", []) => self.stopping = true,
            ("wait", [s]) => return Ok(Outcome::Work(Work::Wait(Instant::now() + seconds(s)?))),
            ("print", args) => self.out(args.join(" ")),
            ("log", args) => {
                let (replace, args) = flag(args, "--replace");
                let [file] = args.as_slice() else {
                    return Err(usage());
                };
                self.write_log(&new_file(file)?, replace)?;
            }
            ("record", args) => {
                let (replace, args) = flag(args, "--replace");
                match args.as_slice() {
                    // `send` makes a whole path of it
                    [word] if Path::new(word).file_name().is_some_and(|n| n == "stop") => {
                        self.stop_recording()?;
                    }
                    [file] => self.start_recording(named(new_file(file)?, &["txt"]), replace)?,
                    _ => return Err(usage()),
                }
            }
            ("folder", []) => self.out(here().display().to_string()),
            ("folder", [to]) => {
                let to = path(to);
                let fail = |e| format!("Could not go to {}: {}", to.display(), project::reason(e));
                std::env::set_current_dir(&to).map_err(fail)?;
                self.out(here().display().to_string());
            }
            ("files", rest @ ([] | [_])) => {
                self.list_files(&rest.first().map_or_else(here, |f| path(f)))?;
            }
            // terminals answer this one themselves
            ("history", []) => self.out("Only a console window keeps a history."),
            ("console", []) if !self.window => {
                return Err("Without a window there is no console to open.".into());
            }
            ("console", []) => self.open_console(),
            ("clear", []) => self.hub.clear(),
            ("version", []) => self.out(crate::GREETING),
            ("help", rest @ ([] | [_])) => self.out(TABLE.help(rest.first().copied())?),
            ("quit", []) => {
                self.quitting = true;
                if self.window && !self.may_close() {
                    return Err("The app stays open.".into());
                }
            }
            _ => return Err(usage()),
        }
        Ok(Outcome::Done)
    }

    // Projects

    fn state(&self) -> Result<Table, String> {
        self.lab.state(&self.ctx)
    }

    /// Settings that differ from the saved ones: name, before, now.
    fn changes(&self) -> Result<Vec<(String, String, String)>, String> {
        Ok(self.changes_to(self.state()?))
    }

    fn changes_to(&self, now: Table) -> Vec<(String, String, String)> {
        let flat = |t: Table| -> BTreeMap<String, String> {
            let all = tree::leaves("", &Value::Table(at_rest(t)));
            all.into_iter().map(|(n, v)| (n, tree::show(&v))).collect()
        };
        let (old, new) = (flat(self.saved.clone()), flat(now));
        let names: BTreeSet<&String> = old.keys().chain(new.keys()).collect();
        let text = |value: Option<&String>| value.cloned().unwrap_or_else(|| "nothing".into());
        names
            .into_iter()
            .map(|n| (n, old.get(n), new.get(n)))
            .filter(|(n, was, is)| *n != project::OPEN_KEY && was != is)
            .map(|(n, was, is)| (n.clone(), text(was), text(is)))
            .collect()
    }

    fn load(&mut self, file: &Path, discard: bool) -> Result<(), String> {
        let fail = |e: String| format!("Could not open {}: {e}", file.display());
        let mut root = project::read(file).map_err(|e| {
            let there = std::fs::symlink_metadata(file).is_ok();
            let tip = if there {
                ""
            } else {
                " `files` lists what is here."
            };
            fail(e) + tip
        })?;
        project::check(&mut root).map_err(fail)?;
        self.make_room(discard)?;
        let odd = self.lab.set_state(&self.ctx, root).map_err(fail)?;
        self.forget_demos();
        self.settle(Some(file.to_owned()));
        self.say(Kind::Good, format!("Opened {}", file.display()));
        if !odd.is_empty() {
            let text = format!(
                "Left out what this version does not know: {}",
                odd.join(", ")
            );
            self.say(Kind::Warn, text);
        }
        Ok(())
    }

    fn save(&mut self, file: Option<PathBuf>, replace: bool) -> Result<(), String> {
        let file = file
            .or_else(|| self.file.clone())
            .ok_or("This project has no file yet. Give it a name: save NAME")?;
        let own = self.file.as_ref().is_some_and(|f| same_file(f, &file));
        if file.exists() && !own && !replace {
            return Err(exists(&file, "save"));
        }
        if own && !replace && file.exists() && stamp(&file) != self.stamp {
            return Err(format!(
                "{} was changed by another program since you opened it. To overwrite that: save --replace",
                file.display()
            ));
        }
        let mut root = project::header();
        root.extend(self.state()?);
        project::write(&file, &root)
            .map_err(|e| format!("Could not save {}: {e}", file.display()))?;
        self.settle(Some(std::path::absolute(&file).unwrap_or(file)));
        let name = self.file.as_deref().unwrap_or(Path::new("")).display();
        self.say(Kind::Good, format!("Saved {name}"));
        Ok(())
    }

    fn new_project(&mut self, discard: bool) -> Result<(), String> {
        self.make_room(discard)?;
        // the look belongs to the person, not to the project they leave
        let look = self.own_look();
        self.forget_demos();
        let fresh = Table::from_iter([(project::LOOK_KEY.to_owned(), look.into())]);
        self.lab.set_state(&self.ctx, fresh)?;
        self.settle(None);
        self.say(Kind::Good, "New project.");
        Ok(())
    }

    fn restore(&mut self, number: Option<&str>, discard: bool) -> Result<(), String> {
        let mut list = self.earlier().into_iter();
        let chosen = match number {
            None => list.find(|(.., present)| !present),
            Some(word) => {
                let n = word.parse::<usize>().ok().and_then(|n| n.checked_sub(1));
                n.and_then(|i| list.nth(i))
            }
        };
        let (when, Session { file, state, .. }, _) = chosen.ok_or_else(|| match number {
            None => "Nothing is kept from before.".to_owned(),
            Some(word) => format!("There is no session {word}. `sessions` lists them."),
        })?;
        self.make_room(discard)?;
        self.lab
            .set_state(&self.ctx, state)
            .map_err(|e| format!("Could not bring that session back: {e}"))?;
        self.forget_demos();
        // what was not saved then is not saved now
        let base = match &file {
            Some(f) => project::read(f).and_then(|mut t| {
                project::check(&mut t)?;
                WavelabApp::filled(t)
            }),
            None => WavelabApp::fresh(&self.ctx),
        };
        let name = file.as_ref().and_then(|f| f.file_name());
        let name = name.map_or("An unnamed project".into(), |n| n.to_string_lossy());
        let text = format!("{name} is back, as it was {}.", sessions::age(when));
        self.settle(file);
        self.saved = base.unwrap_or_default();
        self.say(Kind::Good, text);
        Ok(())
    }

    /// Kept sessions, newest first; is it what is open now?
    fn earlier(&self) -> Vec<(SystemTime, Session, bool)> {
        let list = self.sessions.as_ref().map(Sessions::list);
        let now = self.state().map(at_rest).unwrap_or_default();
        let list = list.unwrap_or_default().into_iter();
        list.map(|(when, s)| {
            let present = s.file == self.file && at_rest(s.state.clone()) == now;
            (when, s, present)
        })
        .collect()
    }

    fn list_sessions(&self) {
        let list = self.earlier().into_iter().enumerate();
        let rows = list.map(|(i, (when, s, present))| {
            let unsaved = match s.unsaved {
                _ if present => "open now".to_owned(),
                0 => "saved".to_owned(),
                1 => "1 setting not saved".to_owned(),
                n => format!("{n} settings not saved"),
            };
            let name = s.file.as_ref().map(|f| f.display().to_string());
            let name = name.unwrap_or_else(|| "unnamed".into());
            format!(
                "{:>3}  {:<15} {name}, {unsaved}",
                i + 1,
                sessions::age(when)
            )
        });
        let rows: Vec<_> = rows.collect();
        self.out(if rows.is_empty() {
            "Nothing is kept from before.".to_owned()
        } else {
            rows.join("\n")
        });
    }

    /// The present state; none if there is nothing in it to lose.
    fn session(&self) -> Option<Session> {
        // half a demo is nobody's work
        if self.staging.is_some() {
            return None;
        }
        let state = self.state().ok()?;
        let unsaved = self.changes_to(state.clone()).len();
        if unsaved == 0 && self.file.is_none() {
            return None;
        }
        Some(Session {
            file: self.file.clone(),
            unsaved,
            state,
        })
    }

    /// Before something else takes the place of what is open.
    ///
    /// Unsaved work that cannot be kept stays, unless the user lets it go.
    fn make_room(&self, discard: bool) -> Result<(), String> {
        let Err(e) = self.keep_session() else {
            return Ok(());
        };
        if !discard && self.changes().is_ok_and(|c| !c.is_empty()) {
            return Err(format!(
                "What is open has changes that are not saved, and they could not be kept for `restore`: {e} \
                 Save them first, or add --discard to lose them."
            ));
        }
        let text = format!("What was open before could not be kept for `restore`: {e}");
        self.say(Kind::Warn, text);
        Ok(())
    }

    /// Keep the present state for `restore`.
    fn keep_session(&self) -> Result<(), String> {
        let Some(session) = self.session() else {
            return Ok(());
        };
        match &self.sessions {
            Some(dir) => dir.keep(&session),
            None if self.window => Err("there is no home folder.".into()),
            None => Ok(()),
        }
    }

    /// The app wants to close: false if the user should hear something first.
    pub fn may_close(&mut self) -> bool {
        if self.leaving {
            return true;
        }
        let kept = self.keep_session();
        self.kept = kept.is_ok();
        if let Err(e) = kept {
            // who asks again soon has read it
            let asked = self.refused.replace(Instant::now());
            if asked.is_none_or(|t| t.elapsed() > Duration::from_secs(120)) {
                self.quitting = false;
                self.warn_unsaved(format!(
                    "What is open could not be kept for `restore`: {e} Save it, or close again to lose it."
                ));
                return false;
            }
        }
        self.leaving = true;
        true
    }

    /// The window is gone.
    pub fn end(&mut self) {
        // perhaps without a word, with the display
        if !self.leaving {
            self.kept = self.keep_session().is_ok();
        }
        self.quitting = true;
        self.shut();
        // no promise that `restore` could not hold
        if self.kept {
            self.leave_word();
        }
        if self.window {
            sessions::at_risk(None);
        }
        if let Some((writing, _)) = self.autosave.writing.take() {
            let end = Instant::now() + Duration::from_secs(1);
            while !writing.is_finished() && Instant::now() < end {
                std::thread::sleep(Duration::from_millis(5));
            }
            if !writing.is_finished() {
                return;
            }
        }
        if let (true, Some(dir)) = (self.kept, &self.sessions) {
            dir.forget().ok();
        }
    }

    /// Settings may have changed: by a command, the mouse or a key.
    pub fn touch(&mut self) {
        self.autosave.touched = true;
    }

    fn autosave(&mut self) {
        let Some(dir) = self.sessions.clone() else {
            return;
        };
        if let Some((writing, session)) = self.autosave.writing.take() {
            if !writing.is_finished() {
                self.autosave.writing = Some((writing, session));
                self.ctx.request_repaint_after(COPYING);
                return;
            }
            let ended = writing.join();
            match ended.unwrap_or_else(|_| Err("this is a bug.".to_owned())) {
                Ok(()) => {
                    self.autosave.done = session;
                    if std::mem::take(&mut self.autosave.warned) {
                        self.take_back("save");
                    }
                }
                Err(e) => {
                    // a full disk may have room later
                    self.autosave.touched = true;
                    if session.is_some() && !std::mem::replace(&mut self.autosave.warned, true) {
                        self.warn_unsaved(format!(
                            "No copy of your work could be made in case of a crash: {e} Save it yourself."
                        ));
                    }
                }
            }
        }
        let auto = &mut self.autosave;
        if !auto.touched || self.quitting {
            return;
        }
        let left = AUTOSAVE.saturating_sub(auto.checked.elapsed());
        if !left.is_zero() {
            // nothing else may wake an idle window
            self.ctx.request_repaint_after(left);
            return;
        }
        (auto.checked, auto.touched) = (Instant::now(), false);
        let now = self.session().filter(|s| s.unsaved > 0);
        let same = match (&now, &self.autosave.done) {
            (Some(now), Some(done)) => now.like(done),
            (now, done) => now.is_none() && done.is_none(),
        };
        if same {
            return;
        }
        let session = now.clone();
        // a slow disk must not hold up the window
        let writing = std::thread::spawn(move || match now {
            Some(s) => dir.autosave(&s),
            None => dir.forget(),
        });
        self.autosave.writing = Some((writing, session));
        self.ctx.request_repaint_after(COPYING);
    }

    /// After a load, save or restore.
    fn settle(&mut self, file: Option<PathBuf>) {
        self.file = file.map(|f| std::path::absolute(&f).unwrap_or(f));
        self.saved = self.state().unwrap_or_default();
        self.stamp = self.file.as_deref().and_then(stamp);
        self.touch();
        self.offer_settings();
        let name = self.file.as_ref().and_then(|f| f.file_stem());
        let name = name.map(|n| n.to_string_lossy()).unwrap_or_default();
        self.hub.set_title(&name);
        self.renamed();
    }

    /// The title says nothing of unsaved changes yet.
    fn renamed(&mut self) {
        self.title.clear();
        self.touched = true;
        self.titled = None;
    }

    /// Project and whether it has unsaved changes, looked up only after something was done.
    fn retitle(&mut self) {
        if !self.touched {
            return;
        }
        let ago = self.titled.map(|t| t.elapsed());
        if let Some(rest) = ago.and_then(|a| RETITLE.checked_sub(a)) {
            self.ctx.request_repaint_after(rest);
            return;
        }
        self.touched = false;
        self.titled = Some(Instant::now());
        let now = self.session().filter(|s| s.unsaved > 0);
        let unsaved = now.is_some();
        if self.window {
            sessions::at_risk(self.sessions.clone().zip(now));
        }
        let name = self.file.as_ref().and_then(|f| f.file_stem());
        let title = match (name.map(|n| n.to_string_lossy()), unsaved) {
            (Some(n), true) => format!("• {n} · Wavelab Solver"),
            (Some(n), false) => format!("{n} · Wavelab Solver"),
            (None, true) => "• unnamed · Wavelab Solver".to_owned(),
            (None, false) => "Wavelab Solver".to_owned(),
        };
        // as its consoles say it
        let title = match self.hub.number() {
            0 | 1 => title,
            n => format!("{title} {n}"),
        };
        if title != self.title {
            self.title.clone_from(&title);
            self.ctx.send_viewport_cmd(ViewportCommand::Title(title));
        }
    }

    fn describe(&self) -> Result<(), String> {
        const SHOWN: usize = 12;
        let changes = self.changes()?;
        let mut text = match &self.file {
            Some(f) => format!("Project   {}", f.display()),
            None => "Project   not saved to a file yet".into(),
        };
        text += &match changes.len() {
            0 => "\nChanges   none".to_owned(),
            1 => "\nChanges   1 setting".to_owned(),
            n => format!("\nChanges   {n} settings"),
        };
        for (name, old, new) in changes.iter().take(SHOWN) {
            text += &format!("\n  {name}: {old} → {new}");
        }
        if changes.len() > SHOWN {
            text += &format!("\n  and {} more", changes.len() - SHOWN);
        }
        self.out(text);
        Ok(())
    }

    fn picture(&mut self, file: &str, rest: &[&str], replace: bool) -> Answer {
        let file = named(new_file(file)?, &["png"]);
        // `folder` may change before it is done
        let file = std::path::absolute(&file).unwrap_or(file);
        if file.exists() && !replace {
            return Err(exists(&file, "picture"));
        }
        let size = match rest.first() {
            None => [1360.0, 880.0],
            Some(s) => {
                let side = |t: &str| t.parse().ok().filter(|x| (120.0..=8192.0).contains(x));
                let both = s
                    .split_once(['x', '×'])
                    .and_then(|(w, h)| Some([side(w)?, side(h)?]));
                both.ok_or_else(|| {
                    format!("The size must look like 1360x880, sides 120 to 8192; got {s}")
                })?
            }
        };
        let scale = match rest.get(1) {
            None => 2.0,
            Some(s) => {
                let x = s.parse().ok().filter(|x| (0.5..=16.0).contains(x));
                x.ok_or_else(|| format!("SCALE must be between 0.5 and 16; got {s}"))?
            }
        };
        let state = self.state()?;
        let dark = self.ctx.global_style().visuals.dark_mode;
        let hub = self.hub.clone();
        self.thread("picture", true, move |stop| {
            let [w, h] = shot::picture(state, dark, &file, size, scale, stop)
                .map_err(|e| format!("Could not make the picture: {e}"))?;
            let text = format!("Saved {} ({w} × {h} pixels)", file.display());
            hub.say(Note::new(Kind::Good, text).about(&file));
            Ok(())
        })
    }

    // Tabs and settings

    fn find_tab(&self, word: &str) -> Result<usize, String> {
        let word = word.to_lowercase();
        let tabs = self.lab.tabs();
        if let Some(i) = tabs.iter().position(|m| m.name() == word) {
            return Ok(i);
        }
        let fits = |m: &dyn Module| {
            m.name().starts_with(&word) || m.title().to_lowercase().starts_with(&word)
        };
        let hits: Vec<usize> = (0..tabs.len())
            .filter(|i| fits(tabs[*i].as_ref()))
            .collect();
        if let [i] = hits[..] {
            return Ok(i);
        }
        let names: Vec<_> = tabs.iter().map(|m| m.name()).collect();
        let names = names.join(", ");
        Err(format!("There is no tab `{word}`. Tabs: {names}"))
    }

    /// The tab named, else the open one.
    fn tab_or_open(&self, args: &[&str]) -> Result<usize, String> {
        args.first()
            .map_or(Ok(self.lab.open()), |w| self.find_tab(w))
    }

    fn list_tabs(&self) {
        let open = self.lab.open();
        let rows = self.lab.tabs().iter().enumerate().map(|(i, m)| {
            let mark = if i == open { "*" } else { " " };
            format!("{mark} {:<12} {}", m.name(), m.title())
        });
        self.out(rows.collect::<Vec<_>>().join("\n"));
    }

    fn list_examples(&self, args: &[&str]) -> Result<(), String> {
        let m = &self.lab.tabs()[self.tab_or_open(args)?];
        let rows = m.examples().into_iter().enumerate();
        let rows: Vec<_> = rows.map(|(i, t)| format!("{:>3}  {t}", i + 1)).collect();
        self.out(format!("{}\n{}", m.title(), rows.join("\n")));
        Ok(())
    }

    fn example(&mut self, args: &[&str]) -> Result<(), String> {
        let named = args.len() > 1;
        let tab = match self.find_tab(args[0]) {
            Ok(i) if named => Some(i),
            // a title may begin like a tab
            _ => None,
        };
        let (tab, words) = match tab {
            Some(i) => (i, &args[1..]),
            None => (self.lab.open(), args),
        };
        let word = words.join(" ").to_lowercase();
        let titles = self.lab.tabs()[tab].examples();
        let hit = match word.parse::<usize>() {
            Ok(n) => n.checked_sub(1).filter(|i| *i < titles.len()),
            Err(_) => titles.iter().position(|t| t.to_lowercase().contains(&word)),
        };
        let name = self.lab.tabs()[tab].name();
        let i = hit.ok_or_else(|| {
            format!(
                "The tab {name} has no example `{word}`. `examples {name}` lists its {}.",
                titles.len()
            )
        })?;
        self.lab.open_example(tab, i);
        self.offer_settings();
        self.out(titles[i]);
        Ok(())
    }

    fn get(&self, name: Option<&str>) -> Result<(), String> {
        let state = self.state()?;
        let name = name.unwrap_or_else(|| self.on_show().name());
        let full = tree::full_name(&state, name);
        let found = full.and_then(|n| Some((tree::at(&state, &n)?, n)));
        let (value, full) = found.ok_or_else(|| tree::no_setting(&state, name))?;
        let rows = tree::leaves(&full, value);
        let width = rows.iter().map(|(n, _)| n.len()).max().unwrap_or(0);
        let rows = rows
            .iter()
            .map(|(n, v)| format!("{n:<width$} = {}", tree::show(v)));
        self.out(rows.collect::<Vec<_>>().join("\n"));
        Ok(())
    }

    /// `quiet`: without the new value.
    fn set(&mut self, name: &str, text: &str, quiet: bool) -> Result<(), String> {
        let edit = tree::edit(&self.state()?, name, text)?;
        let mut news = None;
        if edit.group == project::LOOK_KEY {
            project::Looks::parse(&edit.table)?.0.apply(&self.ctx);
        } else {
            let i = self.find_tab(&edit.group)?;
            self.lab.change(i, edit.table)?;
            news = self.lab.tab(i).news();
        }
        self.offer_settings();
        if !quiet {
            self.get(Some(&edit.name))?;
        }
        self.lab
            .remark(&edit.name)
            .into_iter()
            .for_each(|text| self.out(text));
        if let Some(news) = news {
            self.say(Kind::Warn, news);
        }
        Ok(())
    }

    fn reset(&mut self, args: &[&str]) -> Result<(), String> {
        let i = self.tab_or_open(args)?;
        self.lab.reset(i)?;
        self.offer_settings();
        let title = self.lab.tabs()[i].title();
        self.out(format!("{title} is back to its defaults."));
        Ok(())
    }

    fn report(&mut self, args: &[&str]) -> Result<(), String> {
        let i = self.tab_or_open(args)?;
        let window = self.window;
        let m = self.lab.tab(i);
        // without a window no clock runs: the numbers are of the time that is set
        let playing = m.clock().map(|c| {
            let on = c.playing;
            c.playing = on && window;
            on
        });
        let (title, rows) = (m.title(), m.report());
        if let (Some(clock), Some(on)) = (m.clock(), playing) {
            clock.playing = on;
        }
        let width = rows.iter().map(|(n, _)| n.chars().count()).max();
        let width = width.unwrap_or(0);
        let rows = rows.iter().map(|(n, v)| format!("  {n:<width$}  {v}"));
        let rows: Vec<_> = rows.collect();
        self.out(format!("{title}\n{}", rows.join("\n")));
        Ok(())
    }

    fn play(&mut self, on: bool) {
        if let Some(remark) = self.lab.play(on) {
            self.out(remark);
        }
        self.ctx.request_repaint();
    }

    // Demos

    fn list_demos(&self, tab: Option<usize>) {
        let titles: Vec<_> = self.lab.tabs().iter().map(|m| m.title()).collect();
        self.out(demos::list(tab, &titles, self.lab.shelf.now()));
        for fault in demos::faults() {
            self.say(Kind::Warn, fault);
        }
    }

    /// `next`, `back`, `random`, a name or a part of a title.
    fn find_demo(&self, word: &str) -> Result<usize, String> {
        let (count, now) = (demos::all().len(), self.lab.shelf.now());
        if count == 0 {
            return Err("There are no demos in this program.".into());
        }
        Ok(match word {
            "next" => now.map_or(0, |i| (i + 1) % count),
            "back" => now.map_or(count - 1, |i| (i + count - 1) % count),
            "random" => {
                let time = std::time::UNIX_EPOCH.elapsed().unwrap_or_default();
                let time = time.subsec_nanos() as usize / 1000;
                match now {
                    // any but this one
                    Some(i) if count > 1 => (i + 1 + time % (count - 1)) % count,
                    _ => time % count,
                }
            }
            name => demos::find(name)?,
        })
    }

    fn open_demo(&mut self, demo: usize) -> Answer {
        self.make_room(false)?;
        self.clear_stage()?;
        self.lab.present(&self.ctx, Some(demo), None);
        let Demo { name, text, .. } = &demos::all()[demo];
        let name = format!("demo {name}");
        Ok(Outcome::Scene {
            lines: text.lines().map(str::to_owned).collect(),
            before: 0,
            // `next` may be another one next time
            again: name.clone(),
            name,
        })
    }

    fn list_lessons(&self) {
        let titles: Vec<_> = self.lab.tabs().iter().map(|m| m.title()).collect();
        self.out(self.lab.guide.list(&titles));
        for fault in lessons::faults() {
            self.say(Kind::Warn, fault);
        }
    }

    /// `next`, `back`, a tab, a name or a part of a title.
    fn open_lesson(&mut self, word: &str) -> Answer {
        let (place, way) = self.lab.guide.find(word)?;
        match way {
            Way::Open => {
                self.make_room(false)?;
                self.clear_stage()?;
            }
            Way::Back => self.clear_stage()?,
            Way::Next => {
                self.keep_look();
                self.set_stage();
            }
        }
        self.lab.present(&self.ctx, None, Some(place));
        let (name, lines, before) = self.lab.guide.commands(place, way);
        Ok(Outcome::Scene {
            again: match way {
                Way::Open => name.clone(),
                _ => format!("lesson {word}"),
            },
            name,
            lines,
            before,
        })
    }

    /// A fresh lab for a demo or a lesson; what was open before the first one is kept.
    fn clear_stage(&mut self) -> Result<(), String> {
        if self.before.is_none() {
            self.before = Some(Before {
                state: self.state()?,
                saved: self.saved.clone(),
                file: self.file.clone(),
                stamp: self.stamp,
            });
        }
        // each begins in the usual look, but with the user's window and numbers
        let kept = |(k, _): &(String, Value)| k == "theme" || k == "notation";
        let look: Table = self.keep_look().into_iter().filter(kept).collect();
        let fresh = Table::from_iter([(project::LOOK_KEY.to_owned(), look.into())]);
        self.lab.set_state(&self.ctx, fresh)?;
        self.settle(None);
        self.set_stage();
        Ok(())
    }

    /// The commands that come next are not the user's.
    fn set_stage(&mut self) {
        self.demos += 1;
        self.staging = Some(self.demos);
    }

    /// The user's look, which comes back at the end with what they changed since.
    fn keep_look(&mut self) -> Table {
        let own = self.own_look();
        if let Some(before) = &mut self.before {
            before
                .state
                .insert(project::LOOK_KEY.into(), own.clone().into());
        }
        own
    }

    /// The demo or the step is ready: from here on, changes are the user's.
    fn staged(&mut self) {
        self.staging = None;
        self.saved = self.state().unwrap_or_default();
        self.renamed();
        let tab = self.lab.tabs()[self.lab.open()].name();
        self.lab.guide.ready(&self.ctx, tab);
    }

    /// The words of the demo or the step on show.
    fn explain(&self) {
        let words = self.lab.shelf.words().or_else(|| self.lab.guide.words());
        if let Some(words) = words {
            self.say(Kind::Guide, words);
        }
    }

    /// Bring back what was open before the demos and lessons. `what` the user calls them.
    fn end_demos(&mut self, what: &str) -> Result<(), String> {
        if self.before.is_some() {
            self.make_room(false)?;
            self.keep_look();
        }
        let before = self.before.take();
        let before = before.ok_or_else(|| format!("No {what} is open."))?;
        self.lab.set_state(&self.ctx, before.state)?;
        self.forget_demos();
        self.settle(before.file);
        (self.saved, self.stamp) = (before.saved, before.stamp);
        self.say(
            Kind::Good,
            format!("What was open before the {what}s is back."),
        );
        Ok(())
    }

    /// Something else is open now.
    fn forget_demos(&mut self) {
        (self.staging, self.before) = (None, None);
        self.lab.present(&self.ctx, None, None);
    }

    /// The user's look: that from before the demos, with what they changed since.
    fn own_look(&self) -> Table {
        let now = project::look(&self.ctx);
        let table = |t: &Table| t.get(project::LOOK_KEY).and_then(Value::as_table).cloned();
        let Some(mut own) = self.before.as_ref().and_then(|b| table(&b.state)) else {
            return now;
        };
        // what a lesson asks for is no wish of the user's
        let goal = self.lab.guide.goal();
        let asked = goal.is_some_and(|g| g.path.starts_with(project::LOOK_KEY));
        // the demo's own commands are still at it
        if self.staging.is_none() && !asked {
            let staged = table(&self.saved).unwrap_or_default();
            own.extend(now.into_iter().filter(|(k, v)| staged.get(k) != Some(v)));
        }
        own
    }

    // Acoustics

    /// The Acoustics tab.
    fn sound(&mut self) -> Result<&mut acoustics::Lab, String> {
        let i = self.find_tab("acoustics")?;
        let lab = self.lab.tab(i).acoustics();
        Ok(lab.ok_or("The Acoustics tab is missing.")?)
    }

    fn go_to_sound(&mut self) {
        if let Ok(i) = self.find_tab("acoustics") {
            self.lab.go(i);
        }
    }

    /// Show the tab while this is worked out.
    fn follow(&mut self, run: Arc<dyn acoustics::Run>) -> Outcome {
        self.go_to_sound();
        self.offer_settings();
        Outcome::Work(Work::Sound {
            run,
            told: String::new(),
        })
    }

    fn part(&mut self, args: &[&str], usage: &dyn Fn() -> String) -> Result<(), String> {
        let lab = self.sound()?;
        let said = match args {
            [] => lab.list(),
            ["add", kind, rest @ ..] if rest.len() < 4 => {
                let kinds = acoustics::New::WORDS;
                let found = kinds.iter().find(|k| k.1 == *kind);
                let found = found.ok_or_else(|| {
                    format!("There is no kind of part {kind}. It takes: can, block, microphone")
                })?;
                let (name, at) = match rest {
                    [] => (None, None),
                    [name] => (Some(*name), None),
                    [x, y] => (None, Some([place(x)?, place(y)?])),
                    [name, x, y, ..] => (Some(*name), Some([place(x)?, place(y)?])),
                };
                let name = lab.add(found.0, name, at)?;
                format!("Added {name}. `get acoustics.{name}` lists its sizes.")
            }
            ["copy", name, rest @ ..] if rest.len() < 2 => {
                let new = lab.copy(name, rest.first().copied())?;
                format!("{new} is a copy of {name}.")
            }
            ["remove", name] => {
                lab.remove(name)?;
                format!("Removed {name}.")
            }
            _ => return Err(usage()),
        };
        self.go_to_sound();
        self.offer_settings();
        self.out(said);
        Ok(())
    }

    fn import(&mut self, file: &Path, one: bool) -> Result<(), String> {
        let lab = self.sound()?;
        let (good, notes) = lab.import(file, one)?;
        let warnings = lab.warnings();
        self.go_to_sound();
        self.offer_settings();
        self.say(Kind::Good, good);
        for note in notes {
            self.out(format!("- {note}"));
        }
        for text in warnings {
            self.say(Kind::Warn, text);
        }
        Ok(())
    }

    fn export(&mut self, args: &[&str], usage: &dyn Fn() -> String) -> Result<(), String> {
        let (replace, args) = flag(args, "--replace");
        let (file, study) = match args.as_slice() {
            [file] => (file, false),
            [file, "study"] => (file, true),
            _ => return Err(usage()),
        };
        let endings: &[&str] = if study { &["csv"] } else { &["npz", "csv"] };
        let file = named(new_file(file)?, endings);
        if file.exists() && !replace {
            return Err(exists(&file, "export"));
        }
        let text = self.sound()?.export(&file, study)?;
        self.hub.say(Note::new(Kind::Good, text).about(&file));
        Ok(())
    }

    // Computer

    /// Run on a thread; the task waits for it. For `silent` see [`Work::Thread`].
    fn thread(
        &self,
        name: &str,
        silent: bool,
        work: impl FnOnce(&AtomicBool) -> Ending + Send + 'static,
    ) -> Answer {
        let (tx, done) = mpsc::channel();
        let ctx = self.ctx.clone();
        let stop = Arc::new(AtomicBool::new(false));
        let flag = stop.clone();
        std::thread::Builder::new()
            .name(name.to_owned())
            .spawn(move || {
                tx.send(work(&flag)).ok();
                ctx.request_repaint();
            })
            .map_err(|e| format!("Could not start {name}: {}", project::reason(e)))?;
        Ok(Outcome::Work(Work::Thread { done, stop, silent }))
    }

    /// In a process of its own: a driver may crash and keeps much memory.
    fn benchmark(&self, args: &[&str], usage: &dyn Fn() -> String) -> Answer {
        let (mut size, mut only) = (Some("--quick"), None);
        for word in args {
            match *word {
                "quick" => size = Some("--quick"),
                "normal" => size = None,
                "full" => size = Some("--full"),
                "cpu" if only.is_none() => only = Some("--cpu-only"),
                "gpu" if only.is_none() => only = Some("--gpu-only"),
                _ => return Err(usage()),
            }
        }
        let fail = |e| format!("Could not start the benchmark: {e}");
        let mut command = std::process::Command::new(self.program.as_ref().map_err(fail)?);
        command.args(["gpu-bench", "--live"]).args(size).args(only);
        let libs = solver_libs();
        let card = Path::new("/proc/driver/nvidia").exists();
        // what cannot run must not make the rest a failure
        if only.is_none() && (!card || libs.is_none()) {
            command.arg("--cpu-only");
            self.out(if card {
                "Times the processor alone. For the graphics card, `benchmark setup` downloads NVIDIA's solver once (620 MB)."
            } else {
                "There is no NVIDIA card here, so this times the processor alone."
            });
        }
        if let Some(libs) = &libs {
            command.arg("--libs").arg(libs);
        }
        if self.benchmarking.swap(true, Ordering::AcqRel) {
            return Err("A benchmark is running already. `stop` ends it.".into());
        }
        let on = OnDrop(self.benchmarking.clone());
        let hint = card && libs.is_none() && only == Some("--gpu-only");
        self.program("The benchmark", "", command, move |hub, failure| {
            let _free = on;
            if hint {
                let text = "`benchmark setup` downloads what the graphics card needs (620 MB).";
                hub.say(Note::new(Kind::Out, text));
            }
            // code 1: it has said what was missing
            failure.filter(|f| f.code != Some(1))
        })
    }

    fn benchmark_setup(&self) -> Answer {
        let mut bash = std::process::Command::new("bash");
        bash.arg("-c")
            .arg(include_str!("../../../scripts/gpu-libs.sh"));
        self.program("The download", "setup", bash, |hub, failure| {
            if failure.is_none() {
                hub.say(Note::new(Kind::Good, "Ready. Try: benchmark"));
            }
            failure
        })
    }

    /// Run a program on a thread; `after` may explain or hide its failure.
    fn program(
        &self,
        name: &'static str,
        from: &'static str,
        command: std::process::Command,
        after: impl FnOnce(&Hub, Option<program::Failure>) -> Option<program::Failure> + Send + 'static,
    ) -> Answer {
        let hub = self.hub.clone();
        self.thread(name, false, move |stop| {
            let failure = program::run(&hub, name, from, command, stop).err();
            let ok = failure.is_none();
            if stop.load(Ordering::Relaxed) {
                // the task says that it was stopped
                return Err(String::new());
            }
            match after(&hub, failure) {
                Some(f) => Err(f.text),
                None if ok => Ok(()),
                None => Err(String::new()),
            }
        })
    }

    // Files and console

    fn write_log(&self, file: &Path, replace: bool) -> Result<(), String> {
        if file.exists() && !replace {
            return Err(exists(file, "log"));
        }
        let mut text = String::new();
        for n in self.hub.log() {
            let mark = match n.kind {
                Kind::Progress => continue,
                Kind::Echo => "> ",
                Kind::Warn => "Warning: ",
                Kind::Error => "Error: ",
                Kind::Out | Kind::Guide | Kind::Good => "",
            };
            for line in n.text.lines() {
                if !n.from.is_empty() {
                    text += &format!("{} | ", n.from);
                }
                text += &format!("{mark}{line}\n");
            }
        }
        project::replace(file, text.as_bytes())
            .map_err(|e| format!("Could not save {}: {e}", file.display()))?;
        let text = format!("Saved {}", file.display());
        self.hub.say(Note::new(Kind::Good, text).about(file));
        Ok(())
    }

    fn list_files(&self, dir: &Path) -> Result<(), String> {
        const SHOWN: usize = 200;
        let fail = |e| format!("Could not list {}: {}", dir.display(), project::reason(e));
        let mut names: Vec<String> = std::fs::read_dir(dir)
            .map_err(fail)?
            .flatten()
            .filter_map(|e| {
                let name = e.file_name().to_string_lossy().into_owned();
                if name.starts_with('.') {
                    return None;
                }
                if e.path().is_dir() {
                    return Some(format!("{name}/"));
                }
                let end = Path::new(&name).extension()?.to_str()?;
                let ours = [project::ENDING, "toml", "txt", "png"];
                ours.contains(&end).then_some(name)
            })
            .collect();
        names.sort();
        let more = names.len().saturating_sub(SHOWN);
        names.truncate(SHOWN);
        let mut text = dir.display().to_string();
        if names.is_empty() {
            text += "\n  nothing to open here";
        }
        for n in &names {
            text += &format!("\n  {n}");
        }
        if more > 0 {
            text += &format!("\n  and {more} more");
        }
        self.out(text);
        Ok(())
    }

    // Recording

    fn start_recording(&mut self, path: PathBuf, replace: bool) -> Result<(), String> {
        use std::io::Write as _;
        if let Some(r) = &self.recording {
            let name = r.path.display();
            return Err(format!("{name} is being recorded. `record stop` ends it."));
        }
        let path = std::path::absolute(&path).unwrap_or(path);
        if path.exists() && !replace {
            return Err(exists(&path, "record"));
        }
        // to open a pipe would wait for its reader
        if path.exists() && !path.is_file() {
            return Err(format!("{} is not a file.", path.display()));
        }
        let fail = |e| format!("Could not write {}: {}", path.display(), project::reason(e));
        // `play` and short names mean the open tab
        let tab = self.on_show().name();
        let mut file = std::fs::File::create(&path).map_err(fail)?;
        writeln!(file, "# {}\ntab {tab}", crate::GREETING).map_err(fail)?;
        let name = path.display();
        self.say(
            Kind::Good,
            format!("Recording to {name}. `record stop` ends it."),
        );
        let lines = 1;
        self.recording = Some(Recording { path, file, lines });
        Ok(())
    }

    fn stop_recording(&mut self) -> Result<(), String> {
        let r = self.recording.take();
        let r = r.ok_or("Nothing is being recorded. Start with: record FILE")?;
        let name = r.path.display().to_string();
        let quoted = console::words::quote(&name);
        let commands = if r.lines == 1 { "command" } else { "commands" };
        let text = format!("Saved {name}, {} {commands}. Try: run {quoted}", r.lines);
        self.say(Kind::Good, text);
        Ok(())
    }

    /// Add a line that went well.
    fn record(&mut self, line: &str) {
        use std::io::Write as _;
        let Some(r) = &mut self.recording else { return };
        let words = console::words::split(line).unwrap_or_default();
        let command = words.first().and_then(|w| TABLE.find(w).ok());
        // of no use, or in the way, when it is run again
        let apart = [
            "record", "quit", "stop", "clear", "history", "help", "console",
        ];
        if command.is_none_or(|c| apart.contains(&c.name)) || line.contains('\n') {
            return;
        }
        match writeln!(r.file, "{}", line.trim()) {
            Ok(()) => r.lines += 1,
            Err(e) => {
                let name = r.path.display();
                let text = format!("Could not write {name}: {}", project::reason(e));
                self.recording = None;
                self.complain(&(text + " The recording has ended."));
            }
        }
    }

    // Window

    /// Before a frame is drawn: if somebody acts, the state before counts.
    pub fn before_frame(&mut self) {
        let act = self.hand.hears(&self.ctx);
        if act == Act::Next {
            self.end_action();
        }
        if act != Act::Nothing && !self.hand.busy() {
            self.hand.begin(&self.ctx, self.state().ok());
        }
    }

    /// After a frame: once an action is over, the console shows its commands.
    pub fn after_frame(&mut self) {
        if self.hand.rests(&self.ctx) {
            self.end_action();
        }
    }

    fn end_action(&mut self) {
        if !self.hand.busy() {
            return;
        }
        let Ok(state) = self.state() else { return };
        let echo = self.hand.end(&self.ctx, &state);
        let all = echo.lines.len() + echo.missed;
        if all == 0 {
            return;
        }
        self.touched = true;
        // `… and 1 more` would take a line too
        let shown = if all > ECHOED { ECHOED - 1 } else { all };
        for line in echo.lines.iter().take(shown) {
            self.say(Kind::Echo, line);
        }
        if all > shown {
            let tab = self.on_show().name();
            let more = all - shown;
            self.out(format!(
                "… and {more} more settings. `get {tab}` lists them all."
            ));
        }
        for line in &echo.lines {
            self.record(line);
        }
        self.offer_settings();
    }

    /// Do what the window's buttons ask for.
    pub fn grant(&mut self, wishes: Vec<Wish>) {
        for wish in wishes {
            match wish {
                Wish::Line(line) if line == "save" && self.file.is_none() => {
                    self.ask_file(Wish::SaveAs);
                }
                Wish::Line(line) => self.hub.push(line),
                Wish::Console => self.hub.push("console"),
                Wish::Praise => self.say(Kind::Good, "Goal reached. `lesson next` goes on."),
                other => self.ask_file(other),
            }
        }
    }

    /// The system's file window, then a command with its answer.
    fn ask_file(&self, wish: Wish) {
        if self.asking.swap(true, Ordering::AcqRel) {
            self.warn_window("A file window is open already, perhaps behind this one.");
            return;
        }
        let over = OnDrop(self.asking.clone());
        let hub = self.hub.clone();
        let (notice, ctx) = (self.notice.clone(), self.ctx.clone());
        let dir = self.file.as_ref().and_then(|f| f.parent());
        let dir = dir.map_or_else(here, Path::to_owned);
        let name = match &self.file {
            Some(f) => f.file_stem().unwrap_or_default().to_string_lossy().into(),
            None => "untitled".to_owned(),
        };
        std::thread::spawn(move || {
            let _over = over;
            let by_hand = match wish {
                Wish::Open => "Type `load NAME` in the console instead.",
                Wish::SaveAs => "Not saved. Type `save NAME` in the console instead.",
                Wish::Import => "Type `import FILE` in the console instead.",
                Wish::Export => "Type `export NAME` in the console instead.",
                _ => "Type `picture NAME` in the console instead.",
            };
            let window = rfd::FileDialog::new().set_directory(dir);
            let projects =
                |w: rfd::FileDialog| w.add_filter("Wavelab Solver projects", &[project::ENDING]);
            // zenity answers a closed window with nothing at all
            let some = |p: &PathBuf| !p.as_os_str().is_empty();
            let open = |command: &str, w: rfd::FileDialog| {
                let file = w.pick_file().filter(some)?.display().to_string();
                Some(format!("{command} {}", console::words::quote(&file)))
            };
            let save = |command: &str, w: rfd::FileDialog, name: &str, endings: &[&str]| {
                let file = w.set_file_name(name).save_file().filter(some)?;
                Some(format!("{command} {}", asked(file, endings)))
            };
            let ask = || match wish {
                Wish::Open => open("load", projects(window)),
                Wish::Import => {
                    let window = window.add_filter("Boards and bodies", acoustics::ENDINGS);
                    open("import", window)
                }
                Wish::SaveAs => {
                    let name = format!("{name}.{}", project::ENDING);
                    save("save", projects(window), &name, PROJECTS)
                }
                Wish::Export => {
                    let window = window.add_filter("NumPy", &["npz"]);
                    let window = window.add_filter("Table", &["csv"]);
                    save("export", window, "patterns.npz", &["npz", "csv"])
                }
                _ => {
                    let window = window.add_filter("Pictures", &["png"]);
                    save("picture", window, &format!("{name}.png"), &["png"])
                }
            };
            match program::file_window(ask) {
                Ok(Some(line)) => hub.push(line),
                Ok(None) => {}
                Err(why) => {
                    let text = format!("This system has no file window. {by_hand} {PACKAGES}");
                    hub.say(Note::new(Kind::Error, &text));
                    if !why.is_empty() {
                        hub.say(Note::new(Kind::Out, format!("The system's answer: {why}")));
                    }
                    notify(&notice, &ctx, &text);
                }
            }
        });
    }

    /// A new window of the user's terminal.
    pub fn open_console(&self) {
        // a shell that asks with `send` counts as one
        if self.hub.terminals() > 1 {
            self.out("All open consoles show the same.");
        }
        let notice = self.notice.clone();
        let ctx = self.ctx.clone();
        open_console(&self.hub, move |e| notify(&notice, &ctx, &e));
    }
}

/// Show a line in the window.
fn notify(notice: &Mutex<Option<String>>, ctx: &Context, text: &str) {
    if let Ok(mut n) = notice.lock() {
        *n = Some(text.to_owned());
    }
    ctx.request_repaint();
}

/// What brings the file window.
const PACKAGES: &str = "To get file windows, install xdg-desktop-portal with \
                        xdg-desktop-portal-kde (KDE) or xdg-desktop-portal-gtk (other desktops).";

/// Starts the terminal on a thread; `fail` hears why it could not.
pub fn open_console(hub: &Hub, fail: impl FnOnce(String) + Send + 'static) {
    let socket = hub.path().to_owned();
    let hub = hub.clone();
    std::thread::spawn(move || {
        let program = match terminal::this_program() {
            Ok(p) => p.into_os_string(),
            Err(e) => return fail(format!("Could not open a console: {e}")),
        };
        let command = [program, "console".into(), "--socket".into(), socket.into()];
        match terminal::open("Wavelab Solver console", &command) {
            Ok(t) => {
                if let Some(remark) = t.remark {
                    hub.say(Note::new(Kind::Warn, remark));
                }
            }
            Err(e) => {
                hub.say(Note::new(Kind::Warn, e.clone()));
                fail(e);
            }
        }
    });
}

/// Clears a flag at the end, also after a panic.
struct OnDrop(Arc<AtomicBool>);

impl Drop for OnDrop {
    fn drop(&mut self) {
        self.0.store(false, Ordering::Release);
    }
}

/// For the last row of the consoles.
fn load(u: &vitals::Usage) -> console::Load {
    console::Load {
        cpu: (u.cpu / u.machine_threads.max(1) as f32).min(100.0),
        gpu: u.gpu,
        memory: u.memory,
        ahead: vitals::ahead(),
    }
}

fn usage_line(u: &vitals::Usage) -> String {
    let mut text = format!(
        "Processor {} {:>5.1} % of a thread   memory {}",
        vitals::bar(u.cpu / 100.0, 10),
        u.cpu,
        vitals::bytes(u.memory)
    );
    // not at the end, where a percentage would say how much is done
    if let Some(g) = u.gpu {
        text += &format!("   card {g:.0} %");
    }
    if let Some(m) = u.gpu_memory {
        let front = if u.gpu.is_some() { " " } else { "   card " };
        text += &format!("{front}{}", vitals::bytes(m));
    } else if u.gpu.is_some() {
        text += " busy";
    }
    text
}

/// Without what changes by itself: animation times, panels fitted to the window.
pub fn at_rest(mut t: Table) -> Table {
    if t.contains_key("playing") {
        t.retain(|k, _| k == "speed");
    }
    t.retain(|k, _| !["controls_panel", "readout_panel"].contains(&k));
    for (_, v) in &mut t {
        if let Value::Table(inner) = v {
            *inner = at_rest(std::mem::take(inner));
        }
    }
    t
}

/// NVIDIA's libraries, where `benchmark setup` or the script puts them.
fn solver_libs() -> Option<PathBuf> {
    const FOLDER: &str = "cuda13-cudss1.0.0";
    let set = |name: &str| std::env::var_os(name).filter(|v| !v.is_empty());
    if let Some(d) = set("WAVELAB_CUDA_LIBS") {
        return Some(d.into());
    }
    let cache = set("XDG_CACHE_HOME")
        .map(PathBuf::from)
        .or_else(|| set("HOME").map(|h| PathBuf::from(h).join(".cache")));
    let cache = cache.map(|c| c.join("wavelab-solver").join(FOLDER));
    // a checkout may have its own; never the current folder, where anything may lie
    let own = terminal::this_program().ok();
    let checkout = own.as_ref().and_then(|p| {
        let mut above = p.ancestors().skip(1).take(4);
        above.find(|d| d.join("crates/gpu-bench/Cargo.toml").exists())
    });
    let checkout = checkout.map(|d| d.join(".nvidia").join(FOLDER));
    let whole = |d: &PathBuf| d.join("complete").exists();
    [cache, checkout].into_iter().flatten().find(whole)
}

fn here() -> PathBuf {
    std::env::current_dir().unwrap_or_else(|_| ".".into())
}

/// Read a command file.
fn script(file: &Path) -> Answer {
    let name = file.display();
    let fail = |e| format!("Could not read {name}: {}", project::reason(e));
    let meta = std::fs::metadata(file).map_err(fail)?;
    // a pipe might never end
    if !meta.is_file() {
        return Err(format!("{name} is not a file."));
    }
    if meta.len() > LONGEST {
        return Err(format!("{name} is too long to be a command file."));
    }
    let text = std::fs::read_to_string(file).map_err(fail)?;
    let lines = text.lines().map(str::to_owned).collect();
    let name = file.file_name().unwrap_or(file.as_os_str());
    Ok(Outcome::Script(name.to_string_lossy().into_owned(), lines))
}

/// `~` is the home folder.
fn path(word: &str) -> PathBuf {
    let home = std::env::var_os("HOME").map(PathBuf::from);
    match (word.strip_prefix('~'), home) {
        (Some(""), Some(h)) => h,
        (Some(rest), Some(h)) if rest.starts_with('/') => h.join(&rest[1..]),
        _ => PathBuf::from(word),
    }
}

/// With the first of `endings`, unless it has one of them.
fn named(file: PathBuf, endings: &[&str]) -> PathBuf {
    // `filter 2.4GHz` has a dot, but no ending
    let end = file.extension().and_then(|e| e.to_str());
    if end.is_some_and(|e| endings.iter().any(|x| x.eq_ignore_ascii_case(e))) {
        return file;
    }
    let mut name = file.into_os_string();
    name.push(".");
    name.push(endings[0]);
    name.into()
}

/// A name from the file window, quoted.
///
/// The window has asked about overwriting that name, not about the one with an ending.
fn asked(file: PathBuf, endings: &[&str]) -> String {
    let whole = named(file.clone(), endings);
    let quoted = console::words::quote(&whole.display().to_string());
    if whole == file {
        quoted + " --replace"
    } else {
        quoted
    }
}

fn exists(file: &Path, command: &str) -> String {
    let name = file.display().to_string();
    if file.is_dir() {
        return format!("{name} is a folder. Choose another name.");
    }
    let quoted = console::words::quote(&name);
    format!("{name} exists. To overwrite it: {command} {quoted} --replace")
}

fn stamp(file: &Path) -> Option<Stamp> {
    let m = std::fs::metadata(file).ok()?;
    Some((m.modified().ok()?, m.len()))
}

/// Ending of a recording for Perfetto.
const TRACE: &str = "pftrace";

fn new_trace(word: &str, replace: bool) -> Result<PathBuf, String> {
    let file = named(new_file(word)?, &[TRACE, "perfetto-trace"]);
    match file.exists() && !replace {
        true => Err(exists(&file, "performance stop")),
        false => Ok(file),
    }
}

/// `trace.pftrace`, or the first of `trace-2.pftrace` and so on that is free.
fn free_name(name: &str, ending: &str) -> PathBuf {
    let names = (2..).map(|n| format!("{name}-{n}.{ending}"));
    let mut names = std::iter::once(format!("{name}.{ending}")).chain(names);
    names
        .find(|name| !Path::new(name).exists())
        .unwrap_or_default()
        .into()
}

/// A file to write: `a/` is no name.
fn new_file(word: &str) -> Result<PathBuf, String> {
    let file = path(word);
    let folder = ["", ".", "..", "~"].contains(&word) || word.ends_with('/');
    if folder || file.file_name().is_none() {
        let dir = match word {
            "" => "",
            _ => &format!("{}/", word.trim_end_matches('/')),
        };
        return Err(format!("Give the file a name, such as {dir}first"));
    }
    Ok(file)
}

fn same_file(a: &Path, b: &Path) -> bool {
    let real = |p: &Path| std::fs::canonicalize(p).ok();
    real(a).is_some_and(|a| real(b) == Some(a))
}

/// Is `name` among the words? And the others.
fn flag<'a>(args: &[&'a str], name: &str) -> (bool, Vec<&'a str>) {
    let rest: Vec<_> = args.iter().copied().filter(|a| *a != name).collect();
    (rest.len() < args.len(), rest)
}

/// A place on a board, `12mm` or metres.
fn place(word: &str) -> Result<f64, String> {
    let x = lab_ui::typed::read(word, "m", "m");
    x.map_err(|_| format!("X and Y must be lengths such as 12mm; got {word}"))
}

fn seconds(word: &str) -> Result<Duration, String> {
    let number = word.strip_suffix('s').unwrap_or(word).parse().ok();
    let fits = number.filter(|x| (0.0..=86_400.0).contains(x));
    fits.map(Duration::from_secs_f64)
        .ok_or_else(|| format!("SECONDS must be between 0 and 86400; got {word}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::StartOptions;
    use crate::text_tests::texts;

    struct Rig {
        desk: Desk,
        dir: PathBuf,
        seen: usize,
    }

    impl Rig {
        fn new(name: &str) -> Self {
            let dir = format!("wavelab-desk-{name}-{}", std::process::id());
            let dir = std::env::temp_dir().join(dir);
            std::fs::create_dir_all(&dir).unwrap();
            // `send` in another shell must not find it
            let hub = Hub::open_unlisted("test", TABLE, || {}).unwrap();
            let ctx = Context::default();
            let lab = WavelabApp::new(&ctx, &StartOptions::default());
            let mut desk = Desk::new(&ctx, hub, lab, false);
            desk.sessions = Some(Sessions::new(dir.join("state")));
            Self { desk, dir, seen: 0 }
        }

        /// A script in place of our own program.
        fn stand_in(&mut self, script: &str) {
            use std::os::unix::fs::PermissionsExt;
            let file = self.dir.join("program");
            std::fs::write(&file, format!("#!/bin/sh\n{script}\n")).unwrap();
            std::fs::set_permissions(&file, PermissionsExt::from_mode(0o700)).unwrap();
            self.desk.program = Ok(file);
        }

        /// Run a line to its end; what it printed, and whether it complained.
        fn type_in(&mut self, line: &str) -> (String, bool) {
            self.desk
                .hub
                .push(line.replace("DIR", &self.dir.display().to_string()));
            self.finish()
        }

        fn finish(&mut self) -> (String, bool) {
            let end = Instant::now() + Duration::from_secs(60);
            loop {
                self.desk.tick();
                if self.desk.idle() {
                    break;
                }
                assert!(Instant::now() < end, "still running");
                std::thread::sleep(Duration::from_millis(2));
            }
            let log = self.desk.hub.log();
            let new = &log[self.seen.min(log.len())..];
            self.seen = log.len();
            let bad = new.iter().any(|n| n.kind == Kind::Error);
            let new = new.iter().filter(|n| n.kind != Kind::Echo);
            let text: Vec<_> = new.map(|n| n.text.as_str()).collect();
            (text.join("\n"), bad)
        }

        fn ok(&mut self, line: &str) -> String {
            let (text, bad) = self.type_in(line);
            assert!(!bad, "{line}: {text}");
            text
        }

        fn fails(&mut self, line: &str) -> String {
            let (text, bad) = self.type_in(line);
            assert!(bad, "{line} went through: {text}");
            text
        }
    }

    /// Somebody at the window, and a second app that runs what was recorded.
    struct Pair {
        used: Rig,
        told: Rig,
        time: f64,
        seen: usize,
        run: usize,
        ended: Table,
    }

    impl Pair {
        fn new(name: &str) -> Self {
            let (used, told) = (Rig::new(name), Rig::new(&format!("{name}-told")));
            let mut me = Self {
                used,
                told,
                time: 0.0,
                seen: 0,
                run: 0,
                ended: Table::new(),
            };
            // panels and views settle
            me.frame(vec![]);
            me.frame(vec![]);
            me.used.ok("record DIR/steps");
            me.echo();
            me
        }

        /// One frame; its texts and where they are.
        fn frame(&mut self, events: Vec<egui::Event>) -> Vec<(egui::Rect, String)> {
            self.time += 1.0 / 60.0;
            let busy = self.used.desk.hand.busy() || !events.is_empty();
            let size = egui::vec2(1360.0, 880.0);
            let input = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, size)),
                time: Some(self.time),
                events,
                ..Default::default()
            };
            self.used.desk.tick();
            let ctx = self.used.desk.ctx.clone();
            let desk = &mut self.used.desk;
            let mut out = ctx.run_ui(input, |ui| {
                desk.before_frame();
                let wishes = desk.lab.show(ui);
                desk.after_frame();
                for wish in wishes {
                    if let Wish::Line(line) = wish {
                        desk.hub.push(line);
                    }
                }
            });
            out.textures_delta.clear();
            if busy && !self.used.desk.hand.busy() {
                self.ended = self.used.desk.state().unwrap();
            }
            texts(std::mem::take(&mut out.shapes))
        }

        fn button(&mut self, at: egui::Pos2, pressed: bool) {
            self.frame(vec![
                egui::Event::PointerMoved(at),
                egui::Event::PointerButton {
                    pos: at,
                    button: egui::PointerButton::Primary,
                    pressed,
                    modifiers: egui::Modifiers::NONE,
                },
            ]);
        }

        fn click(&mut self, at: egui::Pos2) {
            self.frame(vec![egui::Event::PointerMoved(at)]);
            self.button(at, true);
            self.button(at, false);
        }

        fn drag(&mut self, from: egui::Pos2, by: egui::Vec2) {
            self.frame(vec![egui::Event::PointerMoved(from)]);
            self.button(from, true);
            for k in 1..=6 {
                let at = from + by * (k as f32 / 6.0);
                self.frame(vec![egui::Event::PointerMoved(at)]);
            }
            self.button(from + by, false);
        }

        fn key(&mut self, key: egui::Key) {
            for pressed in [true, false] {
                self.frame(vec![egui::Event::Key {
                    key,
                    physical_key: None,
                    pressed,
                    repeat: false,
                    modifiers: egui::Modifiers::NONE,
                }]);
            }
        }

        /// Middle of the first text like this.
        fn find(&mut self, text: &str) -> egui::Pos2 {
            let all = self.frame(vec![]);
            let hit = all.iter().find(|t| t.1 == text);
            hit.unwrap_or_else(|| panic!("no `{text}` in {all:?}"))
                .0
                .center()
        }

        /// The commands shown since the last call; the second app runs the recorded ones.
        fn echo(&mut self) -> Vec<String> {
            self.used.finish();
            let log = self.used.desk.hub.log();
            let new = &log[self.seen..];
            self.seen = log.len();
            let bad: Vec<_> = new.iter().filter(|n| n.kind == Kind::Error).collect();
            assert!(bad.is_empty(), "{bad:?}");
            let new = new.iter().filter(|n| n.kind == Kind::Echo);
            let lines = new.map(|n| n.text.clone()).collect();
            let file = std::fs::read_to_string(self.used.dir.join("steps.txt")).unwrap();
            for l in file.lines().skip(self.run) {
                self.told.type_in(l);
                self.run += 1;
            }
            lines
        }

        /// What the second app does not have as it was when the last action was over.
        ///
        /// Later on, a view may follow in its own way: `auto` becomes a number.
        fn off(&mut self) -> Vec<tree::Change> {
            let still = |mut t: Table| {
                for (_, tab) in t.iter_mut() {
                    let Value::Table(tab) = tab else { continue };
                    for (_, clock) in tab.iter_mut().filter(|(k, _)| k.contains("clock")) {
                        clock.as_table_mut().unwrap().remove("t");
                    }
                }
                t
            };
            if self.used.desk.hand.busy() {
                return Vec::new();
            }
            let told = &mut self.told.desk;
            let off = tree::changes(&still(told.state().unwrap()), &still(self.ended.clone()));
            let now = self.used.desk.state().unwrap();
            told.lab.set_state(&told.ctx, now).unwrap();
            off
        }
    }

    impl Drop for Rig {
        fn drop(&mut self) {
            std::fs::remove_dir_all(&self.dir).ok();
        }
    }

    fn tabs() -> Vec<&'static str> {
        let lab = WavelabApp::blank();
        lab.tabs().iter().map(|m| m.name()).collect()
    }

    #[test]
    fn a_project_survives_save_and_load() {
        let mut r = Rig::new("save");
        assert!(r.fails("save").contains("no file yet"));
        r.ok("tab line");
        assert_eq!(r.ok("set z0 75"), "line.z0 = 75.0");
        r.ok("theme light");
        r.ok("save DIR/first");
        assert!(r.dir.join("first.wavelab").exists());
        assert!(r.ok("project").contains("Changes   none"));
        r.ok("set line.z0 60");
        assert!(r.ok("project").contains("line.z0: 75.0 → 60.0"));
        r.ok("new");
        assert_eq!(r.ok("get line.z0"), "line.z0 = 50.0");
        assert!(r.ok("get look.theme").contains("light"), "the look stays");
        r.ok("load DIR/first");
        assert_eq!(r.ok("get line.z0"), "line.z0 = 75.0");
        assert_eq!(r.desk.lab.tabs()[r.desk.lab.open()].name(), "line");
        // the unsaved change; the empty project after it was not worth keeping
        r.ok("restore");
        assert_eq!(r.ok("get line.z0"), "line.z0 = 60.0");
        r.ok("restore");
        assert_eq!(r.ok("get line.z0"), "line.z0 = 75.0");
    }

    /// A file that somebody wrote by hand leaves most settings out.
    #[test]
    fn a_restored_saved_project_is_saved() {
        let mut r = Rig::new("short");
        std::fs::write(r.dir.join("a.wavelab"), "format = 1\n[line]\nz0 = 70.0\n").unwrap();
        r.ok("load DIR/a");
        r.ok("new");
        assert!(r.ok("sessions").contains("a.wavelab, saved"));
        r.ok("restore");
        let said = r.ok("project");
        assert!(said.contains("Changes   none"), "{said}");
        r.ok("set line.z0 71");
        r.ok("new");
        r.ok("restore");
        let said = r.ok("project");
        assert!(
            said.contains("Changes   1 setting") && said.contains("line.z0: 70.0 → 71.0"),
            "{said}"
        );
    }

    #[test]
    fn restored_work_is_still_unsaved_work() {
        let mut r = Rig::new("again");
        r.ok("save DIR/a");
        r.ok("set line.z0 61");
        r.ok("new");
        r.ok("restore");
        assert!(r.ok("project").contains("line.z0: 50.0 → 61.0"));
        r.ok("new");
        r.ok("set line.z0 62");
        r.ok("new");
        r.ok("restore");
        assert!(r.ok("project").contains("line.z0: 50.0 → 62.0"));
        // as if the app closed now
        r.desk.keep_session().unwrap();
        r.ok("new");
        r.ok("restore");
        assert_eq!(r.ok("get line.z0"), "line.z0 = 62.0");
    }

    #[test]
    fn several_sessions_are_kept() {
        let mut r = Rig::new("several");
        assert!(r.ok("sessions").contains("Nothing is kept"));
        assert!(r.fails("restore").contains("Nothing is kept"));
        r.ok("set line.z0 61");
        r.ok("save DIR/a");
        r.ok("set line.z0 62");
        // the wrong file, then the right one
        r.ok("new");
        r.ok("set line.z0 63");
        r.ok("load DIR/a");
        r.ok("new");
        // an empty project is not worth keeping
        assert!(r.desk.may_close());
        (r.desk.leaving, r.desk.quitting) = (false, false);
        let list = r.ok("sessions");
        let rows: Vec<_> = list.lines().collect();
        assert_eq!(rows.len(), 3, "{list}");
        assert!(rows[0].ends_with("a.wavelab, saved"), "{list}");
        assert!(rows[1].ends_with("unnamed, 1 setting not saved"), "{list}");
        assert!(rows[2].contains("a.wavelab, 1 setting"), "{list}");
        r.ok("restore 3");
        assert_eq!(r.ok("get line.z0"), "line.z0 = 62.0");
        // numbers hold while something is changed
        assert!(r.ok("sessions").contains("open now"));
        let second = r.ok("sessions").lines().nth(1).map(str::to_owned);
        r.ok("set line.z0 64");
        assert_eq!(r.ok("sessions").lines().nth(1).map(str::to_owned), second);
        assert!(r.fails("restore 9").contains("no session 9"));
        assert!(r.fails("restore x").contains("no session x"));
        assert!(r.fails("restore 0").contains("no session 0"));
    }

    #[test]
    fn a_refused_load_keeps_everything() {
        let mut r = Rig::new("refused");
        r.ok("set line.z0 61");
        r.ok("new");
        std::fs::write(r.dir.join("bad.wavelab"), "format = 1\nline = 3\n").unwrap();
        r.fails("load DIR/bad");
        r.ok("restore");
        assert_eq!(r.ok("get line.z0"), "line.z0 = 61.0");
    }

    #[test]
    fn unsaved_work_is_copied_in_case_of_a_crash() {
        let mut r = Rig::new("autosave");
        let copies = |r: &Rig| {
            let all = std::fs::read_dir(r.dir.join("state")).into_iter().flatten();
            let names = all.flatten().map(|e| e.file_name().into_string().unwrap());
            names.filter(|n| n.starts_with("open-")).count()
        };
        let later = |r: &mut Rig| {
            r.desk.autosave.checked = Instant::now() - AUTOSAVE;
            r.desk.tick();
            std::thread::sleep(Duration::from_millis(150));
            r.desk.tick();
        };
        later(&mut r);
        assert_eq!(copies(&r), 0);
        r.ok("set line.z0 61");
        later(&mut r);
        assert_eq!(copies(&r), 1);
        r.ok("save DIR/a");
        later(&mut r);
        assert_eq!(copies(&r), 0);
        // the same settings under another name are another project
        r.ok("set line.z0 62");
        later(&mut r);
        r.ok("save DIR/b");
        r.ok("load DIR/a");
        r.ok("set line.z0 62");
        later(&mut r);
        let done = r.desk.autosave.done.as_ref().unwrap();
        assert!(done.file.as_ref().unwrap().ends_with("a.wavelab"));
    }

    /// Nothing else wakes a window that nobody touches.
    #[test]
    fn an_idle_app_wakes_for_the_copy_and_then_sleeps() {
        let mut r = Rig::new("idle");
        let asked: Arc<Mutex<Vec<Duration>>> = Arc::default();
        let heard = asked.clone();
        let hear = move |i: egui::RequestRepaintInfo| heard.lock().unwrap().push(i.delay);
        r.desk.ctx.set_request_repaint_callback(hear);
        // what one frame asks for
        let frame = |r: &mut Rig| {
            asked.lock().unwrap().clear();
            let ctx = r.desk.ctx.clone();
            let mut out = ctx.run_ui(egui::RawInput::default(), |_| r.desk.tick());
            out.textures_delta.clear();
            asked.lock().unwrap().iter().min().copied()
        };
        r.ok("set line.z0 61");
        r.desk.touched = false;
        frame(&mut r);
        frame(&mut r);
        let next = frame(&mut r).expect("it would sleep for ever");
        assert!(next <= AUTOSAVE && next > AUTOSAVE / 2, "{next:?}");
        r.desk.autosave.checked = Instant::now() - AUTOSAVE;
        assert_eq!(frame(&mut r), Some(COPYING));
        while !r.desk.autosave.writing.as_ref().unwrap().0.is_finished() {
            std::thread::sleep(Duration::from_millis(5));
        }
        assert_eq!(frame(&mut r), None, "all is done");
        assert!(r.desk.autosave.done.is_some());
    }

    #[test]
    fn a_copy_that_fails_is_told_once_and_tried_again() {
        let mut r = Rig::new("nocopy");
        let state = r.dir.join("state");
        std::fs::write(&state, "").unwrap();
        r.ok("set line.z0 61");
        let later = |r: &mut Rig| {
            r.desk.autosave.checked = Instant::now() - AUTOSAVE;
            r.desk.tick();
            std::thread::sleep(Duration::from_millis(150));
            r.finish().0
        };
        assert!(later(&mut r).contains("No copy of your work"));
        assert_eq!(later(&mut r), "");
        std::fs::remove_file(&state).unwrap();
        assert_eq!(later(&mut r), "");
        assert!(r.desk.autosave.done.is_some(), "there is room again");
    }

    #[test]
    fn odd_names_and_places() {
        let mut r = Rig::new("odd");
        for name in [
            "with space",
            "it's",
            "a \"b\"",
            "filter 2.4GHz",
            "Ω line",
            "two\nlines",
            "#1",
        ] {
            let quoted = console::words::quote(&format!("{}/{name}", r.dir.display()));
            r.ok("set line.z0 61");
            r.ok(&format!("save {quoted}"));
            assert!(r.dir.join(format!("{name}.wavelab")).is_file(), "{name}");
            r.ok("new --discard");
            r.ok(&format!("load {quoted}"));
            assert_eq!(r.ok("get line.z0"), "line.z0 = 61.0", "{name}");
            r.ok(&format!("log {quoted}"));
            r.ok(&format!("picture {quoted} 200x150 1"));
            assert!(r.fails(&format!("log {quoted}")).contains("--replace"));
        }
        // as long as the disk allows, and longer
        let most = "n".repeat(255 - ".wavelab".len());
        r.ok(&format!("save DIR/{most}"));
        r.ok(&format!("load DIR/{most}"));
        let long = "n".repeat(300);
        for line in ["save", "log", "picture"] {
            let said = r.fails(&format!("{line} DIR/{long}"));
            assert!(said.contains("too long. Choose a shorter one"), "{said}");
        }
        assert!(r.fails(&format!("load DIR/{long}")).contains("too long"));
        for word in ["", ".", "..", "~", "DIR/", "DIR/.."] {
            for line in ["save", "log", "picture"] {
                let said = r.fails(&format!("{line} \"{word}\""));
                assert!(said.contains("Give the file a name"), "{word}: {said}");
            }
        }
        std::fs::create_dir(r.dir.join("sub.wavelab")).unwrap();
        std::fs::create_dir(r.dir.join("sub")).unwrap();
        assert!(r.fails("save DIR/sub.wavelab").contains("is a folder"));
        for line in ["save DIR/sub.wavelab --replace", "log DIR/sub --replace"] {
            let said = r.fails(line);
            assert!(
                said.contains("it is a folder. Choose another name"),
                "{said}"
            );
        }
        assert!(r.fails("load DIR/sub").contains("it is a folder"));
        assert!(r.fails("load DIR/none").contains("`files` lists"));
        let said = r.fails("save DIR/no/such/place");
        assert!(said.contains("Create the folder first"), "{said}");
        assert!(r.fails("log /dev/null --replace").contains("is not a file"));
        assert!(r.fails("record DIR/").contains("Give the file a name"));
    }

    /// A full disk, a read-only home: here a plain file in place of the folder.
    #[test]
    fn work_that_cannot_be_kept_stays() {
        let mut r = Rig::new("unkept");
        r.ok("save DIR/a");
        r.ok("set line.z0 61");
        let state = r.dir.join("state");
        std::fs::remove_dir_all(&state).ok();
        std::fs::write(&state, "").unwrap();
        for line in ["load DIR/a", "new"] {
            assert!(r.fails(line).contains("--discard"), "{line}");
            assert_eq!(r.ok("get line.z0"), "line.z0 = 61.0", "{line}");
        }
        r.desk.quitting = true;
        assert!(!r.desk.may_close() && !r.desk.quitting);
        assert!(r.desk.may_close(), "asked twice");
        (r.desk.leaving, r.desk.refused) = (false, None);
        r.ok("load DIR/a --discard");
        assert_eq!(r.ok("get line.z0"), "line.z0 = 50.0");
        // room again: closing keeps what is open
        std::fs::remove_file(&state).unwrap();
        r.ok("set line.z0 62");
        assert!(r.desk.may_close() && r.desk.kept);
        assert!(r.ok("sessions").contains("open now"));
    }

    #[test]
    fn a_file_somebody_else_wrote_is_not_overwritten() {
        let mut r = Rig::new("stamp");
        r.ok("save DIR/a");
        r.ok("set line.z0 61");
        std::fs::write(r.dir.join("a.wavelab"), "format = 1\n").unwrap();
        assert!(r.fails("save").contains("another program"));
        r.ok("save --replace");
        r.ok("save");
    }

    #[test]
    fn names_get_their_ending_once() {
        let ends = |s: &str| named(s.into(), PROJECTS).display().to_string();
        assert_eq!(ends("filter 2.4GHz"), "filter 2.4GHz.wavelab");
        assert_eq!(ends("a.wavelab"), "a.wavelab");
        assert_eq!(ends("a.TOML"), "a.TOML");
        // the file window asked about `foo`, not about `foo.wavelab`
        assert_eq!(asked("/a/foo".into(), PROJECTS), "/a/foo.wavelab");
        let whole = asked("/a/foo.wavelab".into(), PROJECTS);
        assert_eq!(whole, "/a/foo.wavelab --replace");
    }

    #[test]
    fn quit_says_when_it_cannot() {
        let mut r = Rig::new("stay");
        std::fs::write(r.dir.join("state"), "").unwrap();
        r.ok("set line.z0 61");
        r.desk.window = true;
        let said = r.fails("quit");
        assert!(said.contains("Save it, or close again"), "{said}");
        assert!(said.ends_with("The app stays open.") && !r.desk.quitting);
        r.ok("quit");
        assert!(r.desk.quitting && r.desk.leaving && !r.desk.kept);
        r.desk.window = false;
        sessions::at_risk(None);
    }

    #[test]
    fn a_line_after_quit_does_not_pretend() {
        let mut r = Rig::new("after");
        r.desk.hub.push("quit");
        r.desk.hub.push("save DIR/late");
        let (said, bad) = r.finish();
        assert!(bad && said.contains("did not run: save"), "{said}");
    }

    #[test]
    fn other_files_are_not_overwritten_by_accident() {
        let mut r = Rig::new("overwrite");
        std::fs::write(r.dir.join("mine.wavelab"), "precious").unwrap();
        assert!(r.fails("save DIR/mine").contains("--replace"));
        let text = std::fs::read_to_string(r.dir.join("mine.wavelab")).unwrap();
        assert_eq!(text, "precious");
        r.ok("save DIR/mine --replace");
        // its own file needs no flag
        r.ok("save DIR/mine");
        r.ok("save");
    }

    #[test]
    fn files_lists_what_a_command_takes() {
        let mut r = Rig::new("list");
        assert!(r.ok("files DIR").ends_with("nothing to open here"));
        for name in ["b.wavelab", "a.txt", "c.png", "d.s2p", ".e.png", "f"] {
            std::fs::write(r.dir.join(name), "").unwrap();
        }
        std::fs::create_dir(r.dir.join("sub")).unwrap();
        let list = r.ok("files DIR");
        let names: Vec<_> = list.lines().skip(1).map(str::trim).collect();
        assert_eq!(names, ["a.txt", "b.wavelab", "c.png", "sub/"]);
        assert!(r.fails("files DIR/none").contains("Could not list"));
    }

    #[test]
    fn a_broken_file_changes_nothing() {
        let mut r = Rig::new("broken");
        r.ok("set line.z0 61");
        let cases = [
            ("a", "format = 1\nline = 3\n", "group"),
            ("c", "format = 1\n[look]\ntheme = 'pink'\n", "look.theme"),
            ("d", "format = 9\n", "newer"),
            ("e", "nonsense", "line 1"),
        ];
        for (name, text, want) in cases {
            std::fs::write(r.dir.join(format!("{name}.wavelab")), text).unwrap();
            let said = r.fails(&format!("load DIR/{name}"));
            assert!(said.contains(want), "{name}: {said}");
            assert_eq!(r.ok("get line.z0"), "line.z0 = 61.0", "{name}");
        }
        assert!(r.fails("load DIR/none").contains("no such file"));
        // unknown names are left out with a warning
        std::fs::write(
            r.dir.join("n.wavelab"),
            "format = 1\nlasers = 2\n[line]\nz0 = 70.0\nnew_thing = 1\n",
        )
        .unwrap();
        let said = r.ok("load DIR/n");
        assert!(said.contains("lasers") && said.contains("line.new_thing"));
        assert_eq!(r.ok("get line.z0"), "line.z0 = 70.0");
    }

    #[test]
    fn settings_by_name() {
        let mut r = Rig::new("settings");
        assert!(r.fails("get line.zz0").contains("no setting"));
        assert!(r.fails("get z0x").contains("no setting"));
        assert!(r.fails("set line 4").contains("group"));
        assert!(r.fails("set nothing.z0 4").contains("no setting"));
        assert!(r.fails("set line.z0 -5").contains("z0"));
        assert!(r.fails("set line.z0 fast").contains("z0"));
        r.ok("set line.z0 = 0.1k");
        assert_eq!(r.ok("get line.z0"), "line.z0 = 100.0");
        r.ok("reset line");
        assert_eq!(r.ok("get line.z0"), "line.z0 = 50.0");
        r.ok("set look.style paper");
        assert!(r.ok("get look.background").contains("#ffffff"));
        r.ok("set look.sun_elevation 30");
        assert!(r.ok("get look.sun_follows_camera").contains("false"));
        assert!(r.fails("set look.fog 9").contains("between"));
        assert!(r.fails("set look.fogg 0.1").contains("no setting"));
        r.ok("notation eng");
        assert!(r.ok("get look.notation").contains("engineering"));
        r.ok("notation auto");
    }

    #[test]
    fn tabs_examples_and_reports() {
        let mut r = Rig::new("tabs");
        assert!(r.ok("tabs").contains("* smith"));
        for name in tabs() {
            r.ok(&format!("tab {name}"));
            assert!(r.ok("examples").contains("  2  "), "{name}");
            r.ok("example 2");
            assert!(r.ok("report").lines().count() > 2, "{name}");
        }
        assert!(r.fails("tab lasers").contains("Tabs: smith"));
        assert!(r.fails("example 99").contains("no example"));
        assert!(r.fails("example 0").contains("no example"));
        r.ok("example smith 1");
        assert!(r.ok("tabs").contains("* smith"));
        // nothing moves there, which is no reason to stop a command file
        assert!(r.ok("play").contains("Smith chart has no animation"));
        r.ok("tab antenna");
        assert!(r.ok("pause").contains("animated with view = wave"));
        r.ok("set view wave");
        assert!(r.ok("get antenna.clock.playing").contains("true"));
        assert!(!r.ok("pause").contains("Nothing"));
        assert!(r.ok("get antenna.clock.playing").contains("false"));
    }

    #[test]
    fn a_probe_beyond_the_box_is_mentioned() {
        let mut r = Rig::new("probe");
        r.ok("tab field");
        r.ok("set probe.on on");
        assert!(!r.ok("set probe.offset_wl [0, -3, 0]").contains("held"));
        let said = r.ok("set probe.offset_wl [0, -20, 0]");
        assert!(said.contains("held at the wall") && said.contains("[0, −20, 0] λ"));
        assert!(r.ok("report").contains("held at the wall"));
        // said once, not at every change
        assert!(!r.ok("set probe.inset off").contains("held"));
        assert!(!r.ok("set probe.offset_wl [0, -4, 0]").contains("held"));
        assert!(r.ok("set box_half_wl 2").contains("held at the wall"));
    }

    /// Without a window the clock stands, whatever `playing` says: an echo is in the report.
    #[test]
    fn a_report_without_a_window_is_of_the_time_that_is_set() {
        let mut r = Rig::new("moment");
        r.ok("example ultrasound obstacle");
        r.ok("set ultrasound.time.grid fast");
        assert!(r.ok("get ultrasound.clock.playing").contains("true"));
        let echo = |text: &str| {
            let row = text.lines().find(|l| l.contains("Strongest echo")).unwrap();
            row.split_whitespace().nth(2).unwrap().to_owned()
        };
        assert_eq!(echo(&r.ok("report")), "–");
        r.ok("set ultrasound.clock.t 4.5");
        let range: f64 = echo(&r.ok("report")).parse().unwrap();
        assert!((range - 10.0).abs() < 0.3, "{range} cm");
        assert!(r.ok("get ultrasound.clock.playing").contains("true"));
    }

    #[test]
    fn command_files_run_and_say_where_they_fail() {
        let mut r = Rig::new("files");
        let write = |r: &Rig, name: &str, text: &str| {
            let text = text.replace("DIR", &r.dir.display().to_string());
            std::fs::write(r.dir.join(name), text).unwrap();
        };
        write(
            &r,
            "a.txt",
            "# comment\n\nset line.z0 80\nrun DIR/b.txt\nprint end\n",
        );
        write(&r, "b.txt", "wait 0.05\nset line.z0 90");
        assert!(r.ok("run DIR/a.txt").ends_with("end"));
        assert_eq!(r.ok("get line.z0"), "line.z0 = 90.0");
        write(&r, "bad.txt", "print one\nset line.z0 -1\nprint two\n");
        let said = r.fails("run DIR/bad.txt");
        assert!(said.contains("bad.txt, line 2") && !said.contains("two"));
        write(&r, "loop.txt", "run DIR/loop.txt\n");
        assert!(r.fails("run DIR/loop.txt").contains("too deep"));
        assert!(r.fails("run DIR/none.txt").contains("Could not read"));
    }

    #[test]
    fn demos_give_back_what_was_open() {
        let [first, second, ..] = demos::all() else {
            return;
        };
        let mut r = Rig::new("demos");
        for line in ["theme light", "notation engineering", "set line.z0 75"] {
            r.ok(line);
        }
        let mine = r.ok("project");
        assert!(mine.contains("line.z0: 50.0 → 75.0"), "{mine}");
        assert!(r.fails("demo end").contains("No demo is open"));

        let said = r.ok(&format!("demo {}", first.name));
        assert!(
            said.contains(first.see) && said.contains(first.change),
            "{said}"
        );
        assert_eq!(r.desk.lab.open(), first.tab);
        assert!(r.ok("project").contains("Changes   none"));
        assert!(r.ok("demo").contains(&format!("* {}", first.name)));
        r.ok("demo next");
        assert_eq!(r.desk.lab.shelf.now(), Some(1));
        r.ok("demo back");
        assert_eq!(r.desk.lab.shelf.now(), Some(0));
        assert!(r.ok("get look.notation").contains("engineering"));
        // untouched demos do not push the user's own work out of the list
        assert_eq!(r.ok("sessions").lines().count(), 1);

        assert!(r.ok("demo end").contains("is back"));
        assert_eq!(r.ok("project"), mine);
        assert_eq!(r.desk.lab.shelf.now(), None);

        // what somebody changed in a demo is work
        r.ok(&format!("demo {}", second.name));
        r.ok("set line.z0 61");
        r.ok("theme dark");
        r.ok("demo next");
        assert_eq!(r.ok("sessions").lines().count(), 2);
        r.ok("restore");
        assert!(r.ok("get line.z0").contains("61"));
        assert_eq!(r.desk.lab.shelf.now(), None);

        // the look of a demo ends with it
        r.ok("theme light");
        r.ok("demo random");
        r.ok("new");
        assert!(r.ok("get look.theme").contains("light"));
        assert!(r.fails("demo no-such-thing").contains("no demo"));
        lab_ui::fmt::set_notation(lab_ui::fmt::Notation::Auto);
    }

    /// Two at once: the second one counts, whole and alone.
    #[test]
    fn a_demo_takes_the_place_of_another() {
        let [first, second, ..] = demos::all() else {
            return;
        };
        let mut r = Rig::new("twodemos");
        r.ok(&format!("demo {}", second.name));
        let want = at_rest(r.desk.state().unwrap());
        for demo in [first, second] {
            r.desk.hub.push(format!("demo {}", demo.name));
        }
        r.finish();
        assert_eq!(at_rest(r.desk.state().unwrap()), want);
        assert_eq!(r.desk.lab.shelf.now(), Some(1));
        assert!(r.desk.staging.is_none());

        r.ok("record DIR/steps.txt");
        r.ok("demo next");
        r.ok("record stop");
        let file = std::fs::read_to_string(r.dir.join("steps.txt")).unwrap();
        let name = demos::all()[2 % demos::all().len()].name;
        assert!(file.contains(&format!("demo {name}")), "{file}");
        assert!(!file.contains("demo next"), "{file}");
    }

    /// Run these demos, draw each, and run the commands that its texts name.
    fn run_demos(all: impl Iterator<Item = &'static Demo>) {
        let mut r = Rig::new("alldemos");
        let mut wrong = Vec::new();
        for demo in all {
            let begin = Instant::now();
            let lines = demos::tests::tried(demo);
            // another demo would take the place of this one
            let lines = lines.into_iter().filter(|l| !l.starts_with("demo "));
            let lines = lines.map(str::to_owned);
            for line in std::iter::once(format!("demo {}", demo.name)).chain(lines) {
                let (text, bad) = r.type_in(&line);
                if bad {
                    wrong.push(format!("{}, `{line}`: {text}", demo.name));
                }
                let input = egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(760.0, 520.0),
                    )),
                    ..Default::default()
                };
                let ctx = r.desk.ctx.clone();
                let mut out = ctx.run_ui(input, |ui| drop(r.desk.lab.show(ui)));
                out.textures_delta.clear();
            }
            println!("{:<28} {:.1} s", demo.name, begin.elapsed().as_secs_f64());
        }
        assert!(wrong.is_empty(), "\n{}", wrong.join("\n"));
    }

    /// Two of every tab, those that solve nothing.
    #[test]
    fn some_demos_run() {
        let slow = |d: &Demo| {
            let mut words = d.text.lines().filter_map(|l| l.split_whitespace().next());
            words.any(|w| ["solve", "sweep", "monte", "wait", "performance"].contains(&w))
        };
        let tabs = 0..WavelabApp::blank().tabs().len();
        run_demos(tabs.flat_map(|tab| {
            let here = demos::all().iter();
            here.filter(move |d| d.tab == tab && !slow(d)).take(2)
        }));
    }

    #[test]
    #[ignore = "a few minutes"]
    fn all_demos_run() {
        run_demos(demos::all().iter());
    }

    #[test]
    fn measuring_and_pictures() {
        let mut r = Rig::new("measure");
        assert!(r.ok("usage").contains("emory"));
        assert!(r.ok("system").lines().count() > 3);
        r.ok("usage live 0.2");
        // nobody draws in this test
        assert!(r.fails("performance 0.05").contains("Nothing was drawn"));
        assert!(r.fails("performance stop").contains("performance start"));
        r.ok("performance start");
        assert!(r.fails("performance start").contains("already"));
        assert!(r.fails("performance 1 DIR/t").contains("already"));
        r.ok("example line 1");
        assert!(r.ok("performance stop DIR/t").contains("t.pftrace: "));
        let trace = std::fs::read(r.dir.join("t.pftrace")).unwrap();
        let has = |word: &str| {
            trace
                .windows(word.len())
                .any(|part| part == word.as_bytes())
        };
        assert!(has("Wavelab Solver") && has("commands"));
        r.ok("performance start");
        assert!(r.fails("performance stop DIR/t").contains("--replace"));
        r.ok("performance stop DIR/t --replace");
        r.ok("example line 2");
        assert!(r.ok("picture DIR/p 300x200 1").contains("300 × 200"));
        assert!(r.dir.join("p.png").exists());
        assert!(r.fails("picture DIR/p").contains("--replace"));
        r.ok("picture DIR/p 300x200 1 --replace");
        assert!(r.ok("picture DIR/p.jpg 300x200 1").contains("p.jpg.png"));
        assert!(r.fails("picture DIR/q 3x2").contains("size"));
        r.ok("print hello");
        r.ok("log DIR/log");
        let log = std::fs::read_to_string(r.dir.join("log")).unwrap();
        assert!(log.contains("> print hello\nhello\n"), "{log}");
        assert!(r.fails("log DIR/log").contains("--replace"));
    }

    /// A console as the hub sees it.
    struct Console(std::io::BufReader<std::os::unix::net::UnixStream>);

    impl Console {
        fn new(desk: &Desk) -> Self {
            let stream = std::os::unix::net::UnixStream::connect(desk.hub.path());
            Self(std::io::BufReader::new(stream.unwrap()))
        }

        fn send(&mut self, json: String) {
            use std::io::Write as _;
            let stream = self.0.get_mut();
            stream.write_all((json + "\n").as_bytes()).unwrap();
        }

        /// What Tab offers at the end of a line.
        fn tab(&mut self, line: &str) -> Vec<String> {
            let at = line.len();
            self.send(format!(r#"{{"complete":{{"line":"{line}","at":{at}}}}}"#));
            loop {
                let mut line = String::new();
                std::io::BufRead::read_line(&mut self.0, &mut line).unwrap();
                let words = line.split_once(r#""words":["#);
                if let Some((words, _)) = words.and_then(|(_, rest)| rest.split_once(']')) {
                    let words = words.split(',').map(|word| word.trim_matches('"'));
                    return words.filter(|w| !w.is_empty()).map(str::to_owned).collect();
                }
            }
        }
    }

    #[test]
    fn a_closed_console_ends_only_what_nobody_reads() {
        let mut r = Rig::new("deserted");
        r.stand_in("sleep 0.3; echo result");
        for (line, last) in [
            ("usage live", "Stopped."),
            ("wait 50", "Stopped."),
            ("benchmark full", "result"),
        ] {
            let mut console = Console::new(&r.desk);
            console.send(format!(r#"{{"run":{{"line":"{line}"}}}}"#));
            while r.desk.tasks.first().is_none_or(|t| t.work.is_none()) {
                r.desk.tick();
            }
            drop(console);
            let (said, _) = r.finish();
            assert_eq!(said.lines().last(), Some(last), "{said}");
        }
    }

    #[test]
    fn tab_knows_short_names_and_values() {
        let mut r = Rig::new("tab");
        let mut console = Console::new(&r.desk);
        r.ok("tab line");
        assert_eq!(console.tab("set z"), ["z0"]);
        assert_eq!(console.tab("set line.load s"), ["short"]);
        assert_eq!(console.tab("set load s"), ["short"]);
        assert_eq!(console.tab("set show.parts o"), ["on", "off"]);
        assert_eq!(console.tab("set look.theme d"), ["dark"]);
        assert_eq!(console.tab("set look.notation e").len(), 2);
        // each of them can be typed
        for word in console.tab("set line.load ") {
            r.ok(&format!("set line.load {word}"));
        }
        r.ok("tab antenna");
        assert!(console.tab("set z").is_empty());
    }

    #[test]
    fn stop_ends_long_work() {
        let mut r = Rig::new("stop");
        r.desk.hub.push("wait 50");
        r.desk.tick();
        assert!(!r.desk.idle());
        let t = Instant::now();
        // typed in a second console or pressed in the window
        r.desk.hub.push("stop");
        r.finish();
        assert!(t.elapsed() < Duration::from_secs(5));
        r.desk.hub.push("performance 50");
        r.desk.tick();
        r.desk.hub.push("stop");
        assert_eq!(r.finish(), ("Stopped.".to_owned(), false));
        r.stand_in("echo start; sleep 60 & wait");
        r.desk.hub.push("benchmark full");
        r.desk.tick();
        assert!(r.desk.benchmarking.load(Ordering::Acquire));
        r.desk.hub.push("benchmark quick");
        r.desk.hub.push("stop");
        let (said, _) = r.finish();
        assert!(
            said.contains("running already") && said.contains("Stopped."),
            "{said}"
        );
        assert!(!r.desk.benchmarking.load(Ordering::Acquire));
        assert!(t.elapsed() < Duration::from_secs(5));
    }

    /// `stop` and `quit` while a picture is made: it ends at once, and no file comes later.
    #[test]
    fn a_stopped_picture_stays_away() {
        let mut r = Rig::new("nopicture");
        std::fs::write(r.dir.join("p.png"), "old").unwrap();
        r.desk.hub.push(format!(
            "picture {}/p 4000x3000 4 --replace",
            r.dir.display()
        ));
        r.desk.tick();
        assert!(!r.desk.idle());
        let t = Instant::now();
        r.desk.hub.push("stop");
        let (said, _) = r.finish();
        assert!(t.elapsed() < Duration::from_secs(5));
        assert!(
            said.contains("Stopped.") && !said.contains("Saved"),
            "{said}"
        );
        r.desk
            .hub
            .push(format!("picture {}/q 4000x3000 4", r.dir.display()));
        r.desk.tick();
        let t = Instant::now();
        r.desk.quitting = true;
        r.desk.shut();
        assert!(t.elapsed() < Duration::from_secs(5) && r.desk.idle());
        std::thread::sleep(Duration::from_millis(300));
        assert!(!r.dir.join("q.png").exists());
        assert_eq!(std::fs::read_to_string(r.dir.join("p.png")).unwrap(), "old");
        // a small one is still waited for
        r.desk.quitting = false;
        r.desk
            .hub
            .push(format!("picture {}/s 120x120 1", r.dir.display()));
        r.desk.tick();
        r.desk.shut();
        assert!(r.dir.join("s.png").exists());
    }

    #[test]
    fn quit_ends_a_benchmark_that_does_not_listen() {
        let mut r = Rig::new("deaf");
        // it notes its number and ignores the friendly signal
        r.stand_in("trap '' TERM; echo $$ > \"${0%/*}/pid\"; echo go; while :; do sleep 0.1; done");
        r.desk.hub.push("benchmark full");
        let pid = loop {
            r.desk.tick();
            let text = std::fs::read_to_string(r.dir.join("pid")).unwrap_or_default();
            if let Ok(pid) = text.trim().parse::<u32>() {
                break pid;
            }
            std::thread::sleep(Duration::from_millis(5));
        };
        let t = Instant::now();
        r.desk.quitting = true;
        r.desk.shut();
        assert!(t.elapsed() < Duration::from_secs(4), "{:?}", t.elapsed());
        assert!(!Path::new(&format!("/proc/{pid}")).exists());
        assert!(r.desk.idle() && !r.desk.benchmarking.load(Ordering::Acquire));
    }

    /// A program it started goes on by itself and holds the pipe.
    #[test]
    fn nothing_is_printed_after_the_end() {
        let mut r = Rig::new("late");
        r.stand_in("setsid sh -c 'sleep 1.6; echo late; sleep 0.2' & sleep 0.1; echo end");
        assert!(r.ok("benchmark cpu").ends_with("end"));
        std::thread::sleep(Duration::from_millis(1200));
        assert_eq!(r.finish().0, "");
    }

    #[test]
    fn programs_print_and_fail_in_the_console() {
        let mut r = Rig::new("programs");
        r.stand_in(r#"echo "$@"; printf '10 %%\r20 %%\r'; echo 'warning: hot' >&2"#);
        let said = r.ok("benchmark normal cpu");
        assert!(said.starts_with("gpu-bench --live --cpu-only"), "{said}");
        assert!(
            said.contains("20 %") && said.contains("warning: hot"),
            "{said}"
        );
        // it has explained itself
        r.stand_in("echo no card; exit 1");
        assert_eq!(r.ok("benchmark gpu").lines().next(), Some("no card"));
        r.stand_in("exit 7");
        assert!(r.fails("benchmark").contains("error code 7"));
        r.stand_in("kill -SEGV $$");
        assert!(r.fails("benchmark").contains("crashed (signal 11)"));
        r.desk.program = Ok("/nowhere/at/all".into());
        assert!(r.fails("benchmark").contains("could not start"));
        assert!(r.fails("benchmark cpu gpu").contains("Usage"));
        assert!(!r.desk.benchmarking.load(Ordering::Acquire));
    }

    #[test]
    fn what_a_hand_does_is_echoed() {
        let mut p = Pair::new("hand");
        let none: [&str; 0] = [];
        assert_eq!(p.echo(), none);
        let at = p.find("Transmission line");
        p.click(at);
        assert_eq!(p.echo(), ["tab line"]);
        // nothing there, while the waves run
        p.click(egui::pos2(1000.0, 870.0));
        assert_eq!(p.echo(), none);
        let at = p.find("Pause");
        p.click(at);
        assert_eq!(p.echo(), ["pause"]);
        let at = p.find("Play");
        p.click(at);
        assert_eq!(p.echo(), ["play"]);
        let at = p.find("Examples");
        p.click(at);
        assert_eq!(p.echo(), none);
        let title = p.used.desk.lab.tabs()[2].examples()[2];
        let at = p.find(title);
        p.click(at);
        assert_eq!(p.echo(), ["example line 3"]);
        let at = p.find("Readout");
        p.click(at);
        assert_eq!(p.echo(), ["set line.readout_panel off"]);
        assert_eq!(p.off(), []);
    }

    #[test]
    fn a_drag_is_echoed_once_it_is_over() {
        let mut p = Pair::new("drag");
        let at = p.find("Field 3-D");
        p.click(at);
        p.echo();
        let from = egui::pos2(700.0, 450.0);
        p.button(from, true);
        for k in 0..5 {
            p.frame(vec![egui::Event::PointerMoved(
                from + egui::vec2(8.0 * k as f32, 3.0 * k as f32),
            )]);
            assert!(p.echo().is_empty(), "the button is still down");
        }
        p.button(from + egui::vec2(40.0, 15.0), false);
        let lines = p.echo();
        assert_eq!(lines.len(), 2, "{lines:?}");
        assert!(lines[0].starts_with("set field.camera."), "{lines:?}");
        assert_eq!(p.off(), []);
        // the wheel: one line for a burst
        for _ in 0..3 {
            p.frame(vec![egui::Event::MouseWheel {
                unit: egui::MouseWheelUnit::Line,
                delta: egui::vec2(0.0, 1.0),
                phase: egui::TouchPhase::Move,
                source: egui::MouseWheelSource::Wheel,
                modifiers: egui::Modifiers::NONE,
            }]);
            assert!(p.echo().is_empty());
        }
        std::thread::sleep(Duration::from_millis(400));
        p.frame(vec![]);
        let lines = p.echo();
        assert!(
            lines.len() == 1 && lines[0].starts_with("set field.camera.distance_wl"),
            "{lines:?}"
        );
        assert_eq!(p.off(), []);
    }

    #[test]
    fn typing_a_number_is_one_line() {
        let mut p = Pair::new("typing");
        let none: [&str; 0] = [];
        let at = p.find("Transmission line");
        p.click(at);
        p.echo();
        // the box of the characteristic impedance
        let at = p.find("50.0");
        p.click(at);
        for c in ["6", "2", ".", "5"] {
            p.frame(vec![egui::Event::Text(c.into())]);
            assert_eq!(p.echo(), none);
        }
        p.key(egui::Key::Enter);
        let lines = p.echo();
        assert_eq!(lines.len(), 1, "{lines:?}");
        assert!(lines[0].ends_with(" 62.5"), "{lines:?}");
        assert_eq!(p.off(), []);
    }

    /// egui uses the text of a box a frame after Tab has left it.
    #[test]
    fn numbers_typed_one_after_the_other_are_all_echoed() {
        let mut p = Pair::new("tabs");
        p.used.ok("tab line");
        p.echo();
        let at = p.find("50.0");
        p.click(at);
        let mut lines = Vec::new();
        for (text, key) in [("0.075k", egui::Key::Tab), ("abc", egui::Key::Enter)] {
            p.frame(vec![egui::Event::Text(text.into())]);
            p.key(key);
            p.frame(vec![]);
            lines.extend(p.echo());
            // on to the next number
            while !p.used.desk.ctx.text_edit_focused() && key == egui::Key::Tab {
                p.key(egui::Key::Tab);
            }
        }
        assert_eq!(lines, ["set line.z0 75"]);
        assert_eq!(p.off(), []);
    }

    /// Buttons of the Smith chart that make or remove things.
    #[test]
    fn buttons_that_make_things_are_echoed() {
        let mut p = Pair::new("buttons");
        p.used.ok("tab smith");
        p.used.ok("example smith 1");
        p.echo();
        for (text, says) in [
            ("Add point", "set smith.points"),
            ("Show", "set smith.construction"),
            ("Add as point", "set smith.points"),
            ("Stub 1", "set smith.construction"),
            ("Section 2", "set smith.construction"),
            ("Clear construction", "set smith.construction"),
            ("✖", "set smith.points"),
            ("Clear all", "set smith.points"),
        ] {
            // the last one: the tool bar has an `Add point` too
            let words = p.frame(vec![]);
            let mut all = words.iter().filter(|w| w.1 == text);
            let at = all
                .next_back()
                .unwrap_or_else(|| panic!("no {text}"))
                .0
                .center();
            p.click(at);
            let lines = p.echo();
            assert!(
                lines.iter().any(|l| l.starts_with(says)),
                "{text}: {lines:?}"
            );
            assert_eq!(p.off(), [], "{text}");
        }
    }

    #[test]
    fn commands_during_an_action_are_not_echoed_twice() {
        let mut p = Pair::new("both");
        p.used.ok("tab field");
        p.echo();
        let from = egui::pos2(700.0, 450.0);
        p.button(from, true);
        p.frame(vec![egui::Event::PointerMoved(
            from + egui::vec2(30.0, 0.0),
        )]);
        p.used.desk.hub.push("set line.z0 80");
        p.frame(vec![egui::Event::PointerMoved(
            from + egui::vec2(60.0, 0.0),
        )]);
        p.button(from + egui::vec2(60.0, 0.0), false);
        let lines = p.echo();
        let z0 = lines.iter().filter(|l| l.contains("line.z0")).count();
        let yaw = lines
            .iter()
            .filter(|l| l.contains("camera.yaw_deg"))
            .count();
        assert_eq!((z0, yaw, lines.len()), (1, 2, 3), "{lines:?}");
        assert_eq!(p.off(), []);
    }

    /// Clicks and drags all over the window; the echoed lines must do the same.
    #[test]
    fn a_monkey_is_echoed_faithfully() {
        let more = std::env::var("MONKEY").ok().and_then(|n| n.parse().ok());
        let steps: usize = more.unwrap_or(25);
        let mut seed = 11_u64;
        let mut random = |n: usize| {
            seed = seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1);
            (seed >> 33) as usize % n
        };
        for tab in tabs() {
            let mut p = Pair::new(&format!("monkey-{tab}"));
            p.used.ok(&format!("tab {tab}"));
            p.echo();
            let mut told = 0;
            for step in 0..steps {
                if step % 25 == 24 {
                    let i = p.used.desk.find_tab(tab).unwrap();
                    let n = p.used.desk.lab.tabs()[i].examples().len();
                    let line = format!("example {tab} {}", 1 + random(n));
                    p.used.ok(&line);
                    p.echo();
                }
                // mostly on words, where the buttons are
                let words = p.frame(vec![]);
                p.off();
                let inside =
                    egui::Rect::from_min_size(egui::pos2(0.0, 26.0), egui::vec2(1355.0, 850.0));
                let words: Vec<_> = words
                    .iter()
                    .filter(|w| inside.contains(w.0.center()))
                    .collect();
                let at = if random(3) > 0 && !words.is_empty() {
                    words[random(words.len())].0.center()
                } else {
                    egui::pos2(random(1350) as f32, 30.0 + random(840) as f32)
                };
                let what = match random(3) {
                    0 => {
                        let by = egui::vec2(random(160) as f32 - 80.0, random(60) as f32 - 30.0);
                        p.drag(at, by);
                        format!("drag at {at} by {by}")
                    }
                    _ => {
                        p.click(at);
                        format!("click at {at}")
                    }
                };
                // a box somebody types in is done only after the key
                for key in [None, Some(egui::Key::Escape)] {
                    if let Some(key) = key {
                        p.key(key);
                    }
                    let lines = p.echo();
                    told += lines.len();
                    let off = p.off();
                    assert!(off.is_empty(), "{tab}, {step}, {what}: {lines:?}\n{off:?}");
                }
            }
            println!("{tab}: {told} lines");
            assert!(told > 0, "{tab}: nothing");
        }
    }

    #[test]
    fn many_changes_at_once_are_cut_short() {
        let mut p = Pair::new("many");
        p.used.ok("tab line");
        p.echo();
        // as if one button had done all this
        let desk = &mut p.used.desk;
        let before = desk.state().unwrap();
        for name in ["current", "envelope", "impedance", "parts"] {
            let on = before["line"]["show"][name].as_bool().unwrap();
            desk.set(
                &format!("line.show.{name}"),
                if on { "off" } else { "on" },
                false,
            )
            .unwrap();
        }
        for name in ["z0", "load_r", "load_x", "length_wl", "loss_db", "probe"] {
            desk.set(&format!("line.{name}"), "0.7e1", false)
                .or(desk.set(&format!("line.{name}"), "0.7", false))
                .unwrap();
        }
        desk.hand.begin(&desk.ctx, Some(before));
        p.seen = p.used.desk.hub.log().len();
        p.frame(vec![]);
        let log = p.used.desk.hub.log();
        assert!(
            log.last()
                .unwrap()
                .text
                .starts_with("… and 3 more settings."),
            "{log:?}"
        );
        assert_eq!(p.echo().len(), 7);
        assert_eq!(p.off(), [], "all are recorded");
    }

    /// A small board that is solved in a second.
    const SMALL: [&str; 4] = [
        "example acoustics 3",
        "set detail limit",
        "set unknowns 500",
        "set frequency 12kHz",
    ];

    #[test]
    fn parts_by_command() {
        let mut r = Rig::new("parts");
        r.ok("tab acoustics");
        assert_eq!(r.ok("set acoustics.c1.x 12mm"), "acoustics.c1.x = 0.012");
        assert_eq!(r.ok("set c1.height 1.5cm"), "acoustics.c1.height = 0.015");
        assert!(r
            .fails("set c1.width 3mm")
            .contains("only counts with kind = board"));
        assert!(r.fails("set c1.x 3m").contains("between -0.5 and 0.5 m"));
        assert!(r.fails("set c9.x 3mm").contains("There is no setting"));
        assert!(r.ok("part add can").contains("Added c4"));
        assert!(r.ok("part add block usb 10mm -20mm").contains("usb"));
        assert_eq!(r.ok("get usb.y"), "acoustics.usb.y = -0.02");
        assert!(r.ok("part copy usb").contains("usb1 is a copy"));
        assert!(r.fails("part add rock").contains("can, block, microphone"));
        assert!(r.fails("part add can c1").contains("already"));
        assert!(r.fails("part add can x 1 b").contains("X and Y"));
        assert!(r.fails("part remove c9").contains("There are: board, c1"));
        r.ok("part remove c2");
        assert!(r.fails("get c2.x").contains("There is no setting"));
        let list = r.ok("part");
        assert_eq!(list.lines().count(), 6 + 16, "{list}");
        // saved, forgotten and back again
        r.ok("save DIR/board");
        r.ok("new");
        assert!(r.fails("get acoustics.usb").contains("There is no setting"));
        r.ok("load DIR/board");
        assert_eq!(r.ok("part"), list);
        r.ok("reset acoustics");
        assert_eq!(r.ok("part").lines().count(), 4 + 16);
    }

    #[test]
    fn sound_is_solved_exported_and_grows_old() {
        let mut r = Rig::new("sound");
        assert!(r.fails("export DIR/a.npz").contains("solve"));
        SMALL.iter().for_each(|l| drop(r.ok(l)));
        assert!(r
            .ok("solve")
            .contains("Solved for one microphone at 12.00 kHz"));
        assert!(r.ok("report").contains("current"));
        assert!(r.ok("export DIR/a").contains("a.npz"));
        assert!(r.dir.join("a.npz").exists());
        assert!(r.fails("export DIR/a.npz").contains("--replace"));
        r.ok("export DIR/a.csv");
        r.ok("set c1.x 10mm");
        assert!(r.ok("report").contains("old: something changed since"));
        assert!(r.fails("export DIR/b.npz").contains("The results are old"));
        r.ok("set c1.x 9mm");
        assert!(r.ok("report").contains("current"), "back as it was");
        assert!(r.fails("sweep").contains("two microphones"));
        assert!(r.fails("export DIR/c study").contains("no finished study"));
        r.ok("part remove m1");
        assert!(r.fails("solve").contains("no microphone"));
    }

    #[test]
    fn a_study_by_command() {
        let mut r = Rig::new("study");
        SMALL.iter().for_each(|l| drop(r.ok(l)));
        r.ok("part copy m1");
        assert!(r.fails("sweep c1.x").contains("How far"));
        assert!(r.fails("sweep nothing.x 1mm 2mm").contains("nothing.x"));
        let said = r.ok("sweep c1.x ±1mm 3");
        assert!(
            said.contains("3 runs.") && said.contains("Worst false copy"),
            "{said}"
        );
        assert_eq!(
            r.ok("get study.sizes.0.from"),
            "acoustics.study.sizes.0.from = 0.008"
        );
        r.ok("export DIR/runs study");
        let text = std::fs::read_to_string(r.dir.join("runs.csv")).unwrap();
        assert!(text.contains("c1.x"), "{text}");
        let said = r.ok("monte 4 m*.gain=0.5 seed=3");
        assert!(said.contains("4 runs."), "{said}");
        assert_eq!(r.ok("get study.kind"), "acoustics.study.kind = \"random\"");
        assert!(r.fails("monte 0 c1.x=1mm").contains("1 to 20000 runs"));
    }

    #[test]
    fn a_recording_runs_again() {
        let mut r = Rig::new("record");
        assert!(r.fails("record stop").contains("Nothing is being recorded"));
        assert!(r.fails("record").contains("Usage"));
        assert!(r.fails("record /nowhere/x").contains("no such file"));
        r.ok("tab line");
        assert!(r.ok("record \"DIR/my steps\"").contains("my steps.txt"));
        assert!(r.fails("record DIR/other").contains("being recorded"));
        r.ok("set z0 77");
        r.fails("set z0 -4");
        r.ok("  notation sci  ");
        r.ok("wait 0.01");
        r.ok("help");
        assert!(r.ok("record /some/where/stop").contains("4 commands"));
        r.ok("set z0 78");
        let text = std::fs::read_to_string(r.dir.join("my steps.txt")).unwrap();
        let lines: Vec<_> = text.lines().skip(1).collect();
        assert_eq!(
            lines,
            ["tab line", "set z0 77", "notation sci", "wait 0.01"]
        );
        r.ok("tab smith");
        r.ok("run \"DIR/my steps.txt\"");
        assert_eq!(r.ok("get line.z0"), "line.z0 = 77.0");
        assert!(r.ok("get look.notation").contains("scientific"));
        assert!(r.fails("record \"DIR/my steps\"").contains("--replace"));
        r.ok("notation auto");
    }

    #[test]
    fn the_title_marks_unsaved_changes() {
        let mut r = Rig::new("title");
        let title = |r: &mut Rig| {
            // it looks once a second
            r.desk.titled = None;
            r.desk.tick();
            r.desk.title.clone()
        };
        assert_eq!(title(&mut r), "Wavelab Solver");
        r.ok("set line.z0 61");
        assert_eq!(title(&mut r), "• unnamed · Wavelab Solver");
        r.ok("save DIR/filter");
        assert_eq!(title(&mut r), "filter · Wavelab Solver");
        r.ok("tab line");
        r.ok("pause");
        assert_eq!(title(&mut r), "filter · Wavelab Solver");
        r.ok("set line.z0 62");
        assert_eq!(title(&mut r), "• filter · Wavelab Solver");
        r.ok("set line.z0 61");
        assert_eq!(title(&mut r), "filter · Wavelab Solver");
        // nothing was done: it does not look
        r.desk.titled = None;
        r.desk.tick();
        assert!(r.desk.titled.is_none());
        // within a second it waits
        r.ok("set line.z0 63");
        r.desk.titled = Some(Instant::now());
        r.desk.touched = true;
        r.desk.tick();
        assert!(r.desk.touched);
    }

    #[test]
    fn the_next_start_hears_of_unsaved_work() {
        let mut r = Rig::new("word");
        let file = r.dir.join("state/left");
        r.desk.left = Some(file.clone());
        r.ok("set line.z0 61");
        r.desk.end();
        r.desk.quitting = false;
        assert!(file.exists());
        r.ok("save DIR/x");
        r.desk.remind();
        assert!(!file.exists());
        let said = r.finish().0;
        assert!(
            said.contains("1 unsaved change in an unnamed project. `restore`"),
            "{said}"
        );
        r.desk.end();
        r.desk.quitting = false;
        assert!(!file.exists(), "all is saved");
        // word from another app that closed in the meantime
        left::put(&file, 2, None);
        r.desk.end();
        assert!(file.exists());
        std::fs::remove_file(&file).unwrap();
        // work the user gave up
        r.desk.quitting = false;
        r.ok("set line.z0 62");
        std::fs::remove_dir_all(r.dir.join("state")).unwrap();
        std::fs::write(r.dir.join("state"), "").unwrap();
        r.desk.left = Some(r.dir.join("left"));
        r.desk.quitting = true;
        assert!(!r.desk.may_close() && r.desk.may_close());
        r.desk.end();
        assert!(!r.dir.join("left").exists());
    }

    #[test]
    fn wrong_names_list_the_right_ones() {
        let mut r = Rig::new("names");
        for n in project::NOTATIONS {
            assert!(r.fails("notation roman").contains(n));
            assert!(r.fails("notation").contains(n));
            assert!(r.ok("help notation").contains(n));
            r.ok(&format!("notation {n}"));
        }
        for n in project::THEMES {
            assert!(r.fails("theme pink").contains(n));
            assert!(r.fails("theme").contains(n));
            r.ok(&format!("theme {n}"));
        }
        r.ok("notation auto");
        r.ok("tab line");
        for name in ["foo", "line.foo", "line.show.foo", "line.z0.foo", "z0.foo"] {
            for said in [
                r.fails(&format!("set {name} 3")),
                r.fails(&format!("get {name}")),
            ] {
                assert!(
                    said.contains("foo") && !said.contains("line.line"),
                    "{said}"
                );
            }
        }
        assert!(r.fails("set foo 3").contains("line.foo is not a setting"));
        assert!(r.fails("set line.z0.foo 3").contains("`line.z0.foo`"));
        assert!(r.fails("console").contains("window"));
    }

    #[test]
    fn a_notice_goes_once_the_command_works() {
        let mut r = Rig::new("notice");
        r.desk.window = true;
        let notice = r.desk.notice.clone();
        let shown = || notice.lock().unwrap().clone().unwrap_or_default();
        std::fs::create_dir(r.dir.join("sub")).unwrap();
        r.ok("save DIR/sub/a");
        std::fs::remove_dir_all(r.dir.join("sub")).unwrap();
        r.fails("save");
        assert!(shown().contains("Create the folder first"), "{}", shown());
        r.ok("tab line");
        assert!(shown().contains("Create the folder first"), "still true");
        std::fs::create_dir(r.dir.join("sub")).unwrap();
        r.ok("save");
        assert_eq!(shown(), "");
        // a newer one stays
        r.fails("save DIR/no/such");
        r.fails("load DIR/none");
        r.ok("save");
        assert!(shown().contains("Could not open"));
        r.desk.window = false;
        sessions::at_risk(None);
    }

    /// Someone else closes the app while a file runs.
    #[test]
    fn a_command_file_that_is_cut_off_says_so() {
        let mut r = Rig::new("cut");
        let long = "print x\n".repeat(50_000);
        std::fs::write(r.dir.join("long.txt"), long).unwrap();
        r.desk.hub.push(format!("run {}/long.txt", r.dir.display()));
        r.desk.tick();
        assert!(!r.desk.idle());
        r.desk.hub.push("quit");
        let (said, bad) = r.finish();
        let last = said.lines().last().unwrap_or_default();
        assert!(
            bad && last.starts_with("The app is closing, so long.txt stopped after line"),
            "{last}"
        );
    }

    /// The round of a slow line ends right behind it.
    #[test]
    fn a_file_that_ends_in_quit_is_done_with_it() {
        let mut r = Rig::new("last");
        std::fs::write(r.dir.join("q.txt"), "print a\nquit\n").unwrap();
        r.desk.hub.push(format!("run {}/q.txt", r.dir.display()));
        let job = r.desk.hub.next().unwrap();
        let mut task = Task::new(job);
        let past = Instant::now() - SLICE;
        assert_eq!(r.desk.advance(&mut task, past), None);
        assert_eq!(r.desk.advance(&mut task, past), None);
        assert_eq!(r.desk.advance(&mut task, past), Some(true));
    }

    #[test]
    fn quit_ends_a_command_file() {
        let mut r = Rig::new("quit");
        std::fs::write(r.dir.join("q.txt"), "quit\nprint later\n").unwrap();
        assert!(!r.ok("run DIR/q.txt").contains("later"));
        assert!(r.desk.quitting);
    }
}
