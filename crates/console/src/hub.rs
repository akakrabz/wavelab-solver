//! The app's side: socket, log and the queue of typed lines.

use std::collections::{HashMap, VecDeque};
use std::fs::File;
use std::io::{self, ErrorKind, Read, Write};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{channel, Receiver, SendError, Sender};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use rustix::event::{PollFd, PollFlags};

use crate::text::fit;
use crate::wire::{encode, Ask, Lines, Load, Running, Tell, ASK_LIMIT};
use crate::{complete, sockets, Kind, Note, Table};

/// Notes kept.
const LOG: usize = 5000;
/// Notes and bytes a new terminal gets.
const RECENT: usize = 200;
const RECENT_BYTES: usize = 1 << 20;
/// A terminal this far behind loses its oldest output.
const BEHIND: usize = 20_000;
const BEHIND_BYTES: usize = 8 << 20;
const TERMINALS: usize = 64;
/// Columns of a typed line that a message repeats.
const SHOWN: usize = 200;
/// Read or written per terminal and turn.
const CHUNK: usize = 64 << 10;
/// For the goodbye to reach slow terminals.
const GOODBYE: Duration = Duration::from_millis(500);
/// How often terminals hear how busy the computer is, while something runs and else.
const BUSY: Duration = Duration::from_secs(1);
const IDLE: Duration = Duration::from_secs(3);
/// A command that took longer is worth a word at its end.
const LONG: Duration = Duration::from_secs(2);

/// Shared by the window and its worker threads; clones are the same hub.
#[derive(Clone)]
pub struct Hub {
    owner: Arc<Owner>,
}

/// Closes the hub with its last clone.
struct Owner {
    shared: Arc<Shared>,
    thread: Mutex<Option<JoinHandle<()>>>,
}

struct Shared {
    path: PathBuf,
    table: Table,
    wake: Box<dyn Fn() + Send + Sync>,
    /// Among the running apps, with what holds it.
    number: Option<(usize, File)>,
    state: Mutex<State>,
    /// Wakes the socket thread.
    bell: UnixStream,
    rung: AtomicBool,
}

#[derive(Default)]
struct State {
    closed: bool,
    /// Of the open project.
    title: String,
    log: VecDeque<Note>,
    /// How many of the newest notes came after the last [`Hub::clear`].
    shown: usize,
    waiting: VecDeque<Entry>,
    running: Vec<Entry>,
    lists: HashMap<&'static str, Vec<String>>,
    /// See [`Hub::set_open`].
    open: String,
    values: HashMap<String, Vec<String>>,
    /// See [`Hub::set_meter`], and what it said last.
    meter: Option<Box<dyn FnMut() -> Load + Send>>,
    load: Option<Load>,
    terminals: Vec<Terminal>,
    /// Last number given to a job or terminal.
    last: u64,
}

struct Entry {
    id: u64,
    line: String,
    /// None: a button.
    terminal: Option<u64>,
    /// Somebody wants it to end.
    stopped: bool,
    /// When it came, then when it began.
    since: Instant,
}

impl Hub {
    /// Open a socket only this user can reach, and listen.
    ///
    /// `app` is the greeting, such as `Wavelab Solver 0.1.0`.
    /// `wake` is called from other threads whenever [`Hub::next`], [`Job::stopped`] or
    /// [`Job::deserted`] has something new.
    pub fn open(
        app: &str,
        table: Table,
        wake: impl Fn() + Send + Sync + 'static,
    ) -> io::Result<Self> {
        Self::start(app, table, wake, "")
    }

    /// The same, but [`crate::client::running`] does not list it: for a run without a window.
    pub fn open_unlisted(
        app: &str,
        table: Table,
        wake: impl Fn() + Send + Sync + 'static,
    ) -> io::Result<Self> {
        Self::start(app, table, wake, sockets::UNLISTED)
    }

    fn start(
        app: &str,
        table: Table,
        wake: impl Fn() + Send + Sync + 'static,
        mark: &str,
    ) -> io::Result<Self> {
        let (bell, ring) = UnixStream::pair()?;
        bell.set_nonblocking(true)?;
        ring.set_nonblocking(true)?;
        let (listener, path) = sockets::listen(mark)?;
        let shared = Arc::new(Shared {
            path,
            table,
            wake: Box::new(wake),
            number: (mark != sockets::UNLISTED).then(sockets::number).flatten(),
            state: Mutex::default(),
            bell,
            rung: AtomicBool::new(false),
        });
        // from here on, dropping the owner removes the socket
        let owner = Owner {
            shared: shared.clone(),
            thread: Mutex::new(None),
        };
        listener.set_nonblocking(true)?;
        let server = Server {
            app: app.to_owned(),
            shared,
            listener,
            ring,
            peers: Vec::new(),
            tabs: None,
        };
        let thread = thread::Builder::new()
            .name("console".into())
            .spawn(|| server.run())?;
        *lock(&owner.thread) = Some(thread);
        Ok(Self {
            owner: Arc::new(owner),
        })
    }

    /// Socket file.
    pub fn path(&self) -> &Path {
        &self.owner.shared.path
    }

    /// Next line to run, oldest first. Never blocks.
    ///
    /// Shows the line in the log and in every terminal but the one that typed it.
    pub fn next(&self) -> Option<Job> {
        let shared = &self.owner.shared;
        let mut state = shared.state();
        let mut entry = state.waiting.pop_front()?;
        entry.since = Instant::now();
        state.tell(&Note::new(Kind::Echo, &entry.line), entry.terminal);
        let job = Job {
            line: entry.line.clone(),
            typed: entry.terminal.is_some(),
            ticket: Ticket {
                id: entry.id,
                ok: None,
                shared: shared.clone(),
            },
        };
        state.running.push(entry);
        state.tell_state();
        drop(state);
        shared.ring();
        Some(job)
    }

    /// Queue one line as if typed, for buttons.
    ///
    /// One command even with a line break in it, as file names may have one.
    pub fn push(&self, line: impl Into<String>) {
        let line = line.into();
        if !line.trim().is_empty() {
            let shared = &self.owner.shared;
            shared.state().wait(line, None);
            (shared.wake)();
        }
    }

    /// Print in every terminal and keep in the log.
    pub fn say(&self, note: Note) {
        let shared = &self.owner.shared;
        let mut state = shared.state();
        // `next` has shown it already
        if note.kind == Kind::Echo && state.running.iter().any(|job| job.line == note.text) {
            return;
        }
        state.tell(&note, None);
        drop(state);
        shared.ring();
    }

    /// Kept output, oldest first; at most the last few thousand notes.
    pub fn log(&self) -> Vec<Note> {
        self.owner.shared.state().log.iter().cloned().collect()
    }

    /// Empty every terminal's screen; the log stays, but new terminals do not get it.
    pub fn clear(&self) {
        let shared = &self.owner.shared;
        let mut state = shared.state();
        state.shown = 0;
        for terminal in &mut state.terminals {
            terminal.clear();
        }
        state.tell_state();
        drop(state);
        shared.ring();
    }

    /// Name of the open project, for the terminals' titles; empty if it has none.
    ///
    /// Cheap to call again with the same name.
    pub fn set_title(&self, title: &str) {
        let shared = &self.owner.shared;
        let mut state = shared.state();
        if state.title == title {
            return;
        }
        state.title = title.to_owned();
        let item = Item::keep(&Tell::Title {
            title: title.to_owned(),
        });
        for terminal in &mut state.terminals {
            terminal.push(item.clone());
        }
        drop(state);
        shared.ring();
    }

    /// From 1, another for each app that runs, to tell them apart; 0 if it has none.
    pub fn number(&self) -> usize {
        self.owner.shared.number()
    }

    /// Names in the lists that begin with `part` and a dot may be typed without both. Cheap to repeat.
    pub fn set_open(&self, part: &str) {
        let shared = &self.owner.shared;
        let mut state = shared.state();
        if state.open != part {
            state.open = part.to_owned();
            state.tell_state();
            drop(state);
            shared.ring();
        }
    }

    /// What tells the terminals how busy the computer is; called about once a second on another thread
    /// while there are any.
    pub fn set_meter(&self, read: impl FnMut() -> Load + Send + 'static) {
        self.owner.shared.state().meter = Some(Box::new(read));
        self.owner.shared.ring();
    }

    /// Words offered for an `Arg::Free` behind one of these names.
    pub fn set_values(&self, values: HashMap<String, Vec<String>>) {
        self.owner.shared.state().values = values;
    }

    /// Words offered for `Arg::List(name)`.
    pub fn set_words(&self, name: &'static str, words: Vec<String>) {
        self.owner.shared.state().lists.insert(name, words);
    }

    /// Terminals connected now.
    pub fn terminals(&self) -> usize {
        self.owner.shared.state().terminals.len()
    }

    /// Tell the terminals goodbye and remove the socket. Dropping the last clone does the same.
    ///
    /// Lines that wait or run have failed; what is to succeed, such as `quit`, must be done before.
    /// Takes up to half a second if a terminal does not listen.
    pub fn close(&self) {
        self.owner.close();
    }
}

impl Owner {
    fn close(&self) {
        let thread = lock(&self.thread).take();
        let mut state = self.shared.state();
        if state.closed {
            return;
        }
        state.closed = true;
        // before the goodbye: a terminal that misses it looks for the file
        let _ = std::fs::remove_file(&self.shared.path);
        state.give_up();
        for terminal in &mut state.terminals {
            terminal.push(Item::keep(&Tell::Bye));
        }
        drop(state);
        self.shared.ring();
        let Some(thread) = thread.filter(|it| it.thread().id() != thread::current().id()) else {
            return;
        };
        // it may be inside `wake`, which is not ours
        let end = Instant::now() + 2 * GOODBYE;
        while !thread.is_finished() && Instant::now() < end {
            thread::sleep(Duration::from_millis(2));
        }
    }
}

impl Drop for Owner {
    fn drop(&mut self) {
        self.close();
    }
}

/// A line to run. The terminal that typed it gets its prompt back on [`Job::done`].
pub struct Job {
    pub line: String,
    /// In a terminal, not by a button.
    pub typed: bool,
    ticket: Ticket,
}

/// Reports the end of a job when dropped.
struct Ticket {
    id: u64,
    /// None: nobody said how it ended.
    ok: Option<bool>,
    shared: Arc<Shared>,
}

impl Job {
    /// Has a terminal asked to stop it?
    pub fn stopped(&self) -> bool {
        let state = self.ticket.shared.state();
        state.job(self.ticket.id).is_some_and(|job| job.stopped)
    }

    /// Is the terminal that typed it gone? The app is woken for it, and may end what nobody reads.
    pub fn deserted(&self) -> bool {
        let state = self.ticket.shared.state();
        let job = state.job(self.ticket.id);
        job.is_some_and(|job| state.deserted(job))
    }

    /// Finished. Dropping a job unfinished counts as failed, and its terminal is told.
    pub fn done(mut self, ok: bool) {
        self.ticket.ok = Some(ok);
    }
}

impl Drop for Ticket {
    fn drop(&mut self) {
        let mut state = self.shared.state();
        if let Some(at) = state.running.iter().position(|job| job.id == self.id) {
            let job = state.running.remove(at);
            let spent = job.since.elapsed();
            if spent >= LONG {
                let item = Item::keep(&Tell::Ended {
                    line: fit(&job.line, SHOWN),
                    seconds: spent.as_secs_f32(),
                    ok: self.ok == Some(true),
                });
                for terminal in &mut state.terminals {
                    terminal.push(item.clone());
                }
            }
            state.tell_state();
            if let Some(terminal) = state.terminal(job.terminal) {
                match self.ok {
                    Some(ok) => terminal.push(Item::keep(&Tell::Done { ok })),
                    None => {
                        let text = format!("This was not finished: {}", fit(&job.line, SHOWN));
                        terminal.fail(Kind::Error, text);
                    }
                }
            }
        }
        drop(state);
        self.shared.ring();
    }
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Shared {
    fn state(&self) -> MutexGuard<'_, State> {
        lock(&self.state)
    }

    fn number(&self) -> usize {
        self.number.as_ref().map_or(0, |it| it.0)
    }

    fn ring(&self) {
        if !self.rung.swap(true, Ordering::AcqRel) {
            // full means it is ringing already
            let _ = (&self.bell).write(&[0]);
        }
    }
}

impl State {
    fn number(&mut self) -> u64 {
        self.last += 1;
        self.last
    }

    fn wait(&mut self, line: String, terminal: Option<u64>) {
        let id = self.number();
        self.waiting.push_back(Entry {
            id,
            line,
            terminal,
            stopped: false,
            since: Instant::now(),
        });
    }

    /// What the last row of every terminal needs.
    fn standing(&self) -> Item {
        let running = self.running.iter().map(|job| Running {
            line: fit(&job.line, SHOWN),
            seconds: job.since.elapsed().as_secs_f32(),
        });
        Item {
            class: Class::State,
            lines: 0,
            data: encode(&Tell::State {
                place: self.open.clone(),
                running: running.collect(),
                load: self.load.clone(),
            })
            .into(),
        }
    }

    fn tell_state(&mut self) {
        if !self.terminals.is_empty() {
            let item = self.standing();
            for terminal in &mut self.terminals {
                terminal.push(item.clone());
            }
        }
    }

    /// One that runs.
    fn job(&self, id: u64) -> Option<&Entry> {
        self.running.iter().find(|job| job.id == id)
    }

    /// A list, with short names for what is open.
    fn list(&self, name: &str) -> Vec<String> {
        let all = self.lists.get(name).map_or(&[][..], Vec::as_slice);
        let short = |name: &String| {
            let short = name.strip_prefix(&self.open)?.strip_prefix('.')?;
            Some(short.to_owned())
        };
        all.iter()
            .cloned()
            .chain(all.iter().filter_map(short))
            .collect()
    }

    /// What the setting `name` may be.
    fn values(&self, name: &str) -> Vec<String> {
        let name = name.to_lowercase();
        let long = format!("{}.{name}", self.open);
        let found = self.values.get(&name).or(self.values.get(&long));
        found.cloned().unwrap_or_default()
    }

    fn terminal(&mut self, id: Option<u64>) -> Option<&mut Terminal> {
        self.terminals.iter_mut().find(|it| Some(it.id) == id)
    }

    fn deserted(&self, job: &Entry) -> bool {
        let here = |id| self.terminals.iter().any(|it| it.id == id);
        job.terminal.is_some_and(|id| !here(id))
    }

    /// Log a note and send it to all terminals but one.
    fn tell(&mut self, note: &Note, except: Option<u64>) {
        if note.kind == Kind::Progress {
            // only the newest is of use, whatever other jobs printed since the last
            let progress = |old: &Note| old.kind == Kind::Progress;
            if let Some(at) = self.log.iter().rposition(progress) {
                self.shown -= usize::from(self.log.len() - at <= self.shown);
                self.log.remove(at);
            }
        }
        self.log.push_back(note.clone());
        if self.log.len() > LOG {
            self.log.pop_front();
        }
        self.shown = (self.shown + 1).min(self.log.len());
        let mut others = self.terminals.iter_mut().filter(|it| Some(it.id) != except);
        if let Some(first) = others.next() {
            let item = Item::note(note);
            others.for_each(|terminal| terminal.push(item.clone()));
            first.push(item);
        }
    }

    fn recent(&self) -> Vec<Note> {
        let mut bytes = 0;
        let fits = |note: &&Note| {
            bytes += note.text.len();
            bytes <= RECENT_BYTES
        };
        let count = self.shown.min(RECENT);
        let newest = self.log.iter().rev().take(count).take_while(fits);
        let mut recent: Vec<Note> = newest.cloned().collect();
        recent.reverse();
        recent
    }

    /// Nothing will answer the lines that are left.
    fn give_up(&mut self) {
        let running = std::mem::take(&mut self.running).into_iter();
        let running = running.map(|job| (job, "finished"));
        let waiting = std::mem::take(&mut self.waiting).into_iter();
        for (job, what) in running.chain(waiting.map(|job| (job, "started"))) {
            if let Some(terminal) = self.terminal(job.terminal) {
                let line = fit(&job.line, SHOWN);
                let text = format!("The app closed before this was {what}: {line}");
                terminal.fail(Kind::Error, text);
            }
        }
    }

    /// A line still waiting is taken back; a running one is marked. True if there was one.
    fn stop(&mut self, id: u64) -> bool {
        let own = |job: &Entry| job.terminal == Some(id);
        if let Some(at) = self.waiting.iter().position(own) {
            self.waiting.remove(at);
            if let Some(terminal) = self.terminal(Some(id)) {
                terminal.fail(Kind::Warn, "Cancelled before it started.");
            }
            return false;
        }
        if let Some(job) = self.running.iter_mut().find(|job| own(job)) {
            job.stopped = true;
            return true;
        }
        // a button's job has no terminal of its own
        let mut any = false;
        for job in self.running.iter_mut().filter(|it| it.terminal.is_none()) {
            job.stopped = true;
            any = true;
        }
        if let Some(text) = self.at_work().filter(|_| !any) {
            if let Some(terminal) = self.terminal(Some(id)) {
                terminal.push(Item::note(&Note::new(Kind::Out, text)));
            }
        }
        any
    }

    /// What runs, for a terminal that has nothing of its own to stop.
    fn at_work(&self) -> Option<String> {
        let lines = self.running.iter().map(|job| fit(&job.line, SHOWN));
        let lines: Vec<String> = lines.map(|line| format!("`{line}`")).collect();
        let (last, rest) = lines.split_last()?;
        Some(match rest {
            [] => format!("{last} is running. Type `stop` to end it."),
            _ => {
                let rest = rest.join(", ");
                format!("{rest} and {last} are running. Type `stop` to end them.")
            }
        })
    }
}

/// What one terminal has yet to receive.
struct Terminal {
    id: u64,
    items: VecDeque<Item>,
    notes: usize,
    bytes: usize,
    /// Lines dropped since the last note about it.
    skipped: usize,
}

#[derive(Clone)]
struct Item {
    class: Class,
    lines: usize,
    data: Arc<[u8]>,
}

#[derive(Clone, Copy, PartialEq)]
enum Class {
    /// Must arrive.
    Keep,
    Output,
    /// Of these only the newest is of use.
    Progress,
    State,
}

impl Item {
    fn keep(message: &Tell) -> Self {
        Self {
            class: Class::Keep,
            lines: 0,
            data: encode(message).into(),
        }
    }

    fn note(note: &Note) -> Self {
        Self {
            class: match note.kind {
                Kind::Progress => Class::Progress,
                _ => Class::Output,
            },
            lines: note.text.lines().count().max(1),
            data: encode(&Tell::Note(note.clone())).into(),
        }
    }
}

impl Terminal {
    fn new(id: u64) -> Self {
        Self {
            id,
            items: VecDeque::new(),
            notes: 0,
            bytes: 0,
            skipped: 0,
        }
    }

    fn push(&mut self, item: Item) {
        let brief = [Class::Progress, Class::State].contains(&item.class);
        if brief && self.items.back().is_some_and(|old| old.class == item.class) {
            if let Some(old) = self.items.pop_back() {
                self.forget(&old);
            }
        }
        self.notes += usize::from(item.class != Class::Keep);
        self.bytes += item.data.len();
        self.items.push_back(item);
        if self.notes > BEHIND || self.bytes > BEHIND_BYTES {
            self.catch_up();
        }
    }

    /// The line it typed has failed, and nothing else says why.
    fn fail(&mut self, kind: Kind, why: impl Into<String>) {
        self.push(Item::note(&Note::new(kind, why)));
        self.push(Item::keep(&Tell::Done { ok: false }));
    }

    fn forget(&mut self, item: &Item) {
        self.notes -= usize::from(item.class != Class::Keep);
        self.bytes -= item.data.len();
    }

    /// Drop the older half of the output, but not the newest note.
    fn catch_up(&mut self) {
        let mut kept = VecDeque::new();
        while let Some(item) = self.items.pop_front() {
            let behind = self.notes > BEHIND / 2 || self.bytes > BEHIND_BYTES / 2;
            if item.class == Class::Keep || !behind || self.items.is_empty() {
                kept.push_back(item);
            } else {
                self.forget(&item);
                self.skipped += item.lines;
            }
        }
        self.items = kept;
    }

    fn clear(&mut self) {
        self.items.retain(|item| item.class == Class::Keep);
        self.notes = 0;
        self.bytes = self.items.iter().map(|item| item.data.len()).sum();
        self.skipped = 0;
        self.push(Item::keep(&Tell::Clear));
    }

    /// Move about a chunk into `out`.
    fn take(&mut self, out: &mut Vec<u8>) {
        if self.skipped > 0 {
            let text = format!(
                "{} lines left out here: this terminal was paused or too slow.",
                std::mem::take(&mut self.skipped)
            );
            out.extend(encode(&Tell::Note(Note::new(Kind::Warn, text))));
        }
        while out.len() < CHUNK {
            let Some(item) = self.items.pop_front() else {
                break;
            };
            self.forget(&item);
            out.extend_from_slice(&item.data);
        }
    }
}

/// The socket thread.
struct Server {
    app: String,
    shared: Arc<Shared>,
    listener: UnixListener,
    /// Readable once somebody rang the bell.
    ring: UnixStream,
    peers: Vec<Peer>,
    /// To the thread that answers Tab, once there is one.
    tabs: Option<Sender<Tab>>,
}

/// Somebody pressed Tab.
struct Tab {
    terminal: u64,
    line: String,
    /// Cursor in bytes.
    at: usize,
}

struct Peer {
    id: u64,
    stream: UnixStream,
    lines: Lines,
    out: Vec<u8>,
    sent: usize,
    gone: bool,
}

impl Server {
    fn run(mut self) {
        let mut deadline: Option<Instant> = None;
        let mut measured: Option<Instant> = None;
        loop {
            let closed = self.shared.state().closed;
            if closed && deadline.is_none() {
                deadline = Some(Instant::now() + GOODBYE);
            }
            let measure = self.measure(&mut measured).filter(|_| !closed);
            let more = self.write();
            self.sweep();
            let left = deadline.map(|end| end.saturating_duration_since(Instant::now()));
            let idle = self.peers.iter().all(|peer| peer.out.is_empty()) && !more;
            if closed && (idle || left == Some(Duration::ZERO)) {
                break;
            }
            let wait = if more {
                Some(Duration::ZERO)
            } else {
                left.or(measure)
            };
            let Ok((ring, accept, ready)) = self.poll(wait) else {
                break;
            };
            if ring {
                let _ = self.ring.read(&mut [0; 16]);
                self.shared.rung.store(false, Ordering::Release);
            }
            for (at, ready) in ready.into_iter().enumerate() {
                if ready {
                    self.read(at);
                }
            }
            if accept && !closed {
                self.accept();
            }
            self.sweep();
        }
        self.shared.state().terminals.clear();
    }

    /// Read the meter if it is time to; returns when it is time again.
    fn measure(&self, last: &mut Option<Instant>) -> Option<Duration> {
        let mut state = self.shared.state();
        if state.terminals.is_empty() {
            return None;
        }
        let busy = state.running.iter().any(|job| job.since.elapsed() >= BUSY);
        let pause = if busy { BUSY } else { IDLE };
        let past = last.map_or(pause, |last| last.elapsed());
        if past < pause {
            // something may begin in between
            return Some((pause - past).min(BUSY));
        }
        // it takes a moment, so not under the lock
        let mut meter = state.meter.take()?;
        drop(state);
        let load = meter();
        *last = Some(Instant::now());
        let mut state = self.shared.state();
        state.meter.get_or_insert(meter);
        state.load = Some(load);
        state.tell_state();
        Some(BUSY)
    }

    /// Bell, new terminal, and which peers have something to read.
    ///
    /// A peer that only takes output again counts too: there is no harm in trying to read it.
    fn poll(&self, timeout: Option<Duration>) -> io::Result<(bool, bool, Vec<bool>)> {
        let mut fds = vec![
            PollFd::new(&self.ring, PollFlags::IN),
            PollFd::new(&self.listener, PollFlags::IN),
        ];
        fds.extend(self.peers.iter().map(|peer| {
            let mut events = PollFlags::IN;
            events.set(PollFlags::OUT, !peer.out.is_empty());
            PollFd::new(&peer.stream, events)
        }));
        let mut ready = sockets::wait(&mut fds, timeout)?;
        let peers = ready.split_off(2);
        Ok((ready[0], ready[1], peers))
    }

    fn accept(&mut self) {
        let stream = match self.listener.accept() {
            Ok((stream, _)) => stream,
            Err(error) if error.kind() == ErrorKind::WouldBlock => return,
            Err(_) => {
                // out of files, most likely; do not spin
                thread::sleep(Duration::from_millis(50));
                return;
            }
        };
        if self.peers.len() >= TERMINALS || stream.set_nonblocking(true).is_err() {
            return;
        }
        let mut state = self.shared.state();
        let id = state.number();
        let mut terminal = Terminal::new(id);
        terminal.push(Item::keep(&Tell::Hello {
            app: self.app.clone(),
            number: self.shared.number(),
            title: state.title.clone(),
            log: state.recent(),
        }));
        terminal.push(state.standing());
        if state.closed {
            terminal.push(Item::keep(&Tell::Bye));
        }
        state.terminals.push(terminal);
        self.peers.push(Peer {
            id,
            stream,
            lines: Lines::default(),
            out: Vec::new(),
            sent: 0,
            gone: false,
        });
    }

    /// Send what the terminals will take; is there more for a ready one?
    fn write(&mut self) -> bool {
        let mut state = self.shared.state();
        for peer in &mut self.peers {
            if peer.out.is_empty() {
                if let Some(terminal) = state.terminal(Some(peer.id)) {
                    terminal.take(&mut peer.out);
                }
            }
        }
        drop(state);
        let mut more = false;
        for peer in &mut self.peers {
            more |= !peer.out.is_empty() && peer.flush();
        }
        more
    }

    fn read(&mut self, at: usize) {
        let peer = &mut self.peers[at];
        let mut chunk = [0; CHUNK];
        match peer.stream.read(&mut chunk) {
            Ok(0) => peer.gone = true,
            Ok(n) => peer.lines.push(&chunk[..n]),
            Err(error) => {
                let later = matches!(error.kind(), ErrorKind::WouldBlock | ErrorKind::Interrupted);
                peer.gone |= !later;
                return;
            }
        }
        let mut wake = false;
        while let Some(line) = peer.lines.next() {
            let Ok(ask) = serde_json::from_slice(line) else {
                peer.reject();
                break;
            };
            wake |= self.shared.answer(peer.id, ask, &mut self.tabs);
        }
        if peer.lines.rest().len() > ASK_LIMIT {
            peer.reject();
        }
        if wake {
            (self.shared.wake)();
        }
    }

    fn sweep(&mut self) {
        if self.peers.iter().any(|peer| peer.gone) {
            self.peers.retain(|peer| !peer.gone);
            let mut state = self.shared.state();
            let here = |id| self.peers.iter().any(|peer| peer.id == id);
            state.terminals.retain(|terminal| here(terminal.id));
            let deserted = state.running.iter().any(|job| state.deserted(job));
            drop(state);
            if deserted {
                (self.shared.wake)();
            }
        }
    }
}

impl Peer {
    /// True if all of it went out.
    fn flush(&mut self) -> bool {
        while self.sent < self.out.len() {
            match self.stream.write(&self.out[self.sent..]) {
                Ok(n) => self.sent += n,
                Err(error) if error.kind() == ErrorKind::Interrupted => {}
                Err(error) if error.kind() == ErrorKind::WouldBlock => return false,
                Err(_) => {
                    self.gone = true;
                    return false;
                }
            }
        }
        self.out.clear();
        self.sent = 0;
        true
    }

    /// It does not speak our language: say so if it listens, and hang up.
    fn reject(&mut self) {
        let note = Note::new(
            Kind::Error,
            "This terminal sent something the app cannot read, so it was disconnected.",
        );
        self.out.extend(encode(&Tell::Note(note)));
        self.out.extend(encode(&Tell::Bye));
        self.flush();
        self.gone = true;
    }
}

impl Shared {
    /// Hand Tab to a thread of its own: a folder on a network drive may take minutes to answer.
    fn complete_later(self: &Arc<Self>, tabs: &mut Option<Sender<Tab>>, tab: Tab) {
        let sender = tabs.get_or_insert_with(|| {
            let (sender, asked) = channel();
            let shared = self.clone();
            // it ends with the socket thread; if it cannot start, `send` fails below
            let _ = thread::Builder::new()
                .name("console tab".into())
                .spawn(move || shared.complete_all(&asked));
            sender
        });
        if let Err(SendError(tab)) = sender.send(tab) {
            *tabs = None;
            self.offer(&tab, (tab.at, Vec::new()));
        }
    }

    /// Answer Tab in the order of the questions.
    fn complete_all(&self, asked: &Receiver<Tab>) {
        while let Ok(first) = asked.recv() {
            let mut tabs = vec![first];
            tabs.extend(asked.try_iter());
            for (index, tab) in tabs.iter().enumerate() {
                // after a slow folder: a terminal waits for its newest question only
                let mut newer = tabs[index + 1..].iter();
                let found = if newer.any(|newer| newer.terminal == tab.terminal) {
                    (tab.at, Vec::new())
                } else {
                    let list = |name: &str| self.state().list(name);
                    let values = |name: &str| self.state().values(name);
                    complete::complete(&self.table, &tab.line, tab.at, list, values)
                };
                self.offer(tab, found);
            }
        }
    }

    fn offer(&self, tab: &Tab, (start, words): (usize, Vec<String>)) {
        if let Some(terminal) = self.state().terminal(Some(tab.terminal)) {
            terminal.push(Item::keep(&Tell::Words { start, words }));
        }
        self.ring();
    }

    /// True if the app has something new to look at.
    fn answer(self: &Arc<Self>, terminal: u64, ask: Ask, tabs: &mut Option<Sender<Tab>>) -> bool {
        match ask {
            Ask::Run { line } => {
                self.state().wait(line, Some(terminal));
                true
            }
            Ask::Stop => self.state().stop(terminal),
            Ask::Complete { line, at } => {
                self.complete_later(tabs, Tab { terminal, line, at });
                false
            }
        }
    }
}
