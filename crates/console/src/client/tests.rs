//! Real clients on pseudo-terminals, and what a person would see there.

use std::collections::VecDeque;
use std::fs;
use std::io::{Read, Write};
use std::os::fd::{AsFd, OwnedFd};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use rustix::pty::{grantpt, ioctl_tiocgptpeer, openpt, unlockpt, OpenptFlags};
use rustix::termios::{tcgetattr, tcsetwinsize, LocalModes, Winsize};

use super::look::Look;
use super::{plain, session};
use crate::complete::tests::ASLEEP;
use crate::table::tests::TABLE;
use crate::wire::{encode, Tell};
use crate::{Hub, Job, Kind, Load, Note};

const PATIENCE: Duration = Duration::from_secs(10);

/// A terminal window, with a console in it on a thread or as a process.
struct Window {
    keys: OwnedFd,
    terminal: OwnedFd,
    screen: Arc<Mutex<vt100::Parser>>,
    /// All that was written to it.
    bytes: Arc<Mutex<Vec<u8>>>,
    client: Option<JoinHandle<std::io::Result<()>>>,
}

/// In the terminal that the app was started from.
const INSIDE: (&str, &str) = ("INSIDE", "1");

/// Ended with its test.
struct Program {
    child: Child,
    /// Its history goes here.
    state: PathBuf,
}

impl Drop for Program {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
        let _ = fs::remove_dir_all(&self.state);
    }
}

/// This test program again, as a console.
const CHILD: [&str; 4] = [
    "client::tests::child",
    "--exact",
    "--ignored",
    "--nocapture",
];

fn size(columns: u16, rows: u16) -> Winsize {
    Winsize {
        ws_col: columns,
        ws_row: rows,
        ws_xpixel: 0,
        ws_ypixel: 0,
    }
}

impl Window {
    /// None where there are no pseudo-terminals.
    fn empty(columns: u16) -> Option<Self> {
        let flags = OpenptFlags::RDWR | OpenptFlags::NOCTTY | OpenptFlags::CLOEXEC;
        let pair = openpt(flags).and_then(|keys| {
            grantpt(&keys)?;
            unlockpt(&keys)?;
            let terminal = ioctl_tiocgptpeer(&keys, flags)?;
            Ok((keys, terminal))
        });
        let Ok((keys, terminal)) = pair else {
            eprintln!("skipped: no pseudo-terminals here");
            return None;
        };
        tcsetwinsize(&terminal, size(columns, 24)).unwrap();
        let screen = Arc::new(Mutex::new(vt100::Parser::new(24, columns, 500)));
        let (output, shown) = (keys.try_clone().unwrap(), screen.clone());
        let bytes: Arc<Mutex<Vec<u8>>> = Arc::default();
        let kept = bytes.clone();
        thread::spawn(move || {
            let mut bytes = [0; 4096];
            while let Ok(n @ 1..) = rustix::io::read(&output, &mut bytes) {
                kept.lock().unwrap().extend_from_slice(&bytes[..n]);
                shown.lock().unwrap().process(&bytes[..n]);
            }
        });
        Some(Self {
            keys,
            terminal,
            screen,
            bytes,
            client: None,
        })
    }

    fn open(socket: &Path, columns: u16, history: Option<PathBuf>) -> Option<Self> {
        Self::with(socket, columns, history, &[("LANG", "C.UTF-8")])
    }

    /// The test's terminal does not wrap its rows again, like xterm.
    fn with(
        socket: &Path,
        columns: u16,
        history: Option<PathBuf>,
        vars: &[(&str, &str)],
    ) -> Option<Self> {
        let look = Look::of(|name| {
            let own = [("TERM", "xterm"), ("XTERM_VERSION", "XTerm(390)")];
            let mut vars = vars.iter().chain(&own);
            vars.find(|var| var.0 == name).map(|var| var.1.to_owned())
        });
        let inside = vars.contains(&INSIDE);
        let mut window = Self::empty(columns)?;
        let (socket, own) = (socket.to_owned(), window.terminal.try_clone().unwrap());
        window.client = Some(thread::spawn(move || {
            let setup = session::Setup {
                input: own.as_fd(),
                output: own.as_fd(),
                look,
                history,
                logo: &[],
                patience: Duration::ZERO,
                inside,
            };
            session::run(&socket, setup)
        }));
        Some(window)
    }

    /// Run a program that has this window as its controlling terminal.
    fn start(&self, socket: &Path, program: &str, arguments: &[&str]) -> Option<Program> {
        let end = || Stdio::from(self.terminal.try_clone().unwrap());
        let state = std::env::temp_dir().join(format!(
            "console-state-{}",
            socket.file_name().unwrap().display()
        ));
        let started = Command::new("setsid")
            .arg("--ctty")
            .arg(program)
            .args(arguments)
            .env("CONSOLE_TEST_SOCKET", socket)
            .env("XDG_STATE_HOME", &state)
            .env("TERM", "xterm")
            .env("LANG", "C.UTF-8")
            .env("PS1", "$ ")
            .stdin(end())
            .stdout(end())
            .stderr(end())
            .spawn();
        if started.is_err() {
            eprintln!("skipped: no setsid here");
        }
        started.ok().map(|child| Program { child, state })
    }

    fn press(&self, keys: &str) {
        let mut bytes = keys.as_bytes();
        while !bytes.is_empty() {
            let sent = rustix::io::write(&self.keys, bytes).unwrap();
            bytes = &bytes[sent..];
        }
    }

    /// Rows as they are, without blank ends, and whether the last one is the bar.
    fn raw(&self) -> (Vec<String>, bool) {
        let screen = self.screen.lock().unwrap();
        let screen = screen.screen();
        let (_, columns) = screen.size();
        let rows = screen.rows(0, columns).map(|row| row.trim_end().to_owned());
        let mut rows: Vec<String> = rows.collect();
        while rows.last().is_some_and(String::is_empty) {
            rows.pop();
        }
        // it begins with a name on a ground of its own
        let first = rows
            .len()
            .checked_sub(1)
            .and_then(|at| screen.cell(at as u16, 0));
        let bar = first.is_some_and(|cell| cell.bgcolor() != vt100::Color::Default);
        (rows, bar)
    }

    /// The words: without the bar, blank rows and the signs in front, but for that of a command.
    fn rows(&self) -> Vec<String> {
        let (mut rows, bar) = self.raw();
        if bar {
            rows.pop();
        }
        let plain = |row: String| match row.chars().next() {
            Some('❯' | '›') => row.replacen(['❯', '›'], ">", 1),
            Some('▎' | '✔' | '▲' | '✖' | '◆' | '⋯') => row.chars().skip(2).collect(),
            Some(' ') => row.strip_prefix("  ").unwrap_or(&row).to_owned(),
            _ => row,
        };
        let rows = rows.into_iter().filter(|row| !row.is_empty());
        rows.map(plain).collect()
    }

    fn bar(&self) -> Option<String> {
        let (mut rows, bar) = self.raw();
        rows.pop().filter(|_| bar)
    }

    fn written(&self) -> String {
        String::from_utf8_lossy(&self.bytes.lock().unwrap()).into_owned()
    }

    /// The window title as set last.
    fn title(&self) -> Option<String> {
        let written = self.written();
        let (_, last) = written.rsplit_once("\x1b]2;")?;
        Some(last.split_once('\x07')?.0.to_owned())
    }

    fn last(&self) -> String {
        self.rows().pop().unwrap_or_default()
    }

    fn cursor(&self) -> (u16, u16) {
        self.screen.lock().unwrap().screen().cursor_position()
    }

    fn until(&self, what: &str, done: impl Fn(&[String]) -> bool) -> Vec<String> {
        let start = Instant::now();
        loop {
            let rows = self.rows();
            if done(&rows) {
                return rows;
            }
            assert!(
                start.elapsed() < PATIENCE,
                "waiting for {what}:\n{}",
                rows.join("\n")
            );
            thread::sleep(Duration::from_millis(3));
        }
    }

    /// Wait for these words in a row of their own. Commands lose the signs around them.
    fn see(&self, row: &str) -> Vec<String> {
        let row = &row.replace('`', "");
        self.until(row, |rows| rows.iter().any(|line| line == row))
    }

    /// Wait for the prompt with this on it.
    fn prompt(&self, line: &str) {
        let row = format!("> {line}");
        self.until(&row, |rows| {
            rows.last().is_some_and(|last| last == row.trim_end())
        });
    }

    /// Does the terminal handle keys by itself, as for a shell?
    fn cooked(&self) -> bool {
        let modes = tcgetattr(&self.terminal).unwrap().local_modes;
        modes.contains(LocalModes::ICANON | LocalModes::ECHO | LocalModes::ISIG)
    }

    fn resize(&self, columns: u16) {
        tcsetwinsize(&self.terminal, size(columns, 24)).unwrap();
        self.screen
            .lock()
            .unwrap()
            .screen_mut()
            .set_size(24, columns);
    }

    fn wait(&mut self) -> std::io::Result<()> {
        let client = self.client.take().unwrap();
        let start = Instant::now();
        while !client.is_finished() {
            assert!(
                start.elapsed() < PATIENCE,
                "still there:\n{}",
                self.rows().join("\n")
            );
            thread::sleep(Duration::from_millis(3));
        }
        client.join().unwrap()
    }
}

fn hub() -> Hub {
    Hub::open("Wavelab Solver 0.1.0", TABLE, || {}).unwrap()
}

fn job(hub: &Hub) -> Job {
    let start = Instant::now();
    loop {
        if let Some(job) = hub.next() {
            return job;
        }
        assert!(start.elapsed() < PATIENCE, "no line came");
        thread::sleep(Duration::from_millis(3));
    }
}

fn until_stopped(job: &Job) {
    let start = Instant::now();
    while !job.stopped() {
        assert!(start.elapsed() < PATIENCE, "nobody said stop");
        thread::sleep(Duration::from_millis(3));
    }
}

fn count(rows: &[String], row: &str) -> usize {
    rows.iter().filter(|line| *line == row).count()
}

fn palace(kind: Kind, text: &str) -> Note {
    Note {
        from: "palace".into(),
        ..Note::new(kind, text)
    }
}

#[test]
fn a_line_and_its_answer() {
    let hub = hub();
    hub.say(Note::new(Kind::Good, "Ready."));
    let Some(window) = Window::open(hub.path(), 80, None) else {
        return;
    };
    window.prompt("");
    assert_eq!(
        window.rows(),
        [
            "Wavelab Solver 0.1.0",
            "help lists the commands, Tab completes names",
            "Ready.",
            ">"
        ]
    );
    window.press("load a.s2p\r");
    let job = job(&hub);
    assert_eq!(job.line, "load a.s2p");
    window.see("> load a.s2p");
    hub.say(palace(Kind::Out, "one\ntwo\n"));
    let rows = window.see("palace │ two");
    assert_eq!(rows[rows.len() - 2..], ["palace │ two", ">"]);
    job.done(true);
    window.prompt("");
    assert_eq!(count(&window.rows(), "> load a.s2p"), 1);
    // nothing to run
    window.press("\r  \r# note\r");
    window.see("> # note");
    assert!(hub.next().is_none());
}

/// What a person sees, signs, bar and all.
#[test]
fn the_whole_window() {
    let hub = hub();
    hub.set_open("line");
    hub.set_title("filter");
    hub.set_meter(|| Load {
        cpu: 37.4,
        gpu: None,
        memory: 3 << 30,
        ahead: 0,
    });
    let Some(window) = Window::open(hub.path(), 60, None) else {
        return;
    };
    window.prompt("");
    let until = |what: &str| {
        let has = |_: &[String]| window.bar().is_some_and(|bar| bar.contains(what));
        window.until(what, has);
        window.bar().unwrap()
    };
    let bar = until("cpu 37 %");
    assert!(bar.starts_with(" line   filter  "), "{bar}");
    let clock = bar.rsplit_once("3.0 GB  ").unwrap().1;
    assert_eq!((clock.len(), clock.find(':')), (5, Some(2)), "{bar}");

    window.press("solve\r");
    let solve = job(&hub);
    hub.say(Note::new(Kind::Progress, "Solving: matrix 40 %"));
    let bar = until("0:00  40 %");
    assert!(bar.contains(" solve  "), "{bar}");
    assert!(window.raw().0.contains(&"⋯ Solving: matrix".to_owned()));
    // a slider is dragged, and somebody looks at another tab
    for z0 in 50..90 {
        hub.push(format!("set line.z0 {z0}"));
        hub.next().unwrap().done(true);
    }
    hub.set_open("smith");
    hub.say(Note::new(Kind::Warn, "It is hot."));
    hub.say(Note::new(Kind::Good, "Solved."));
    solve.done(true);
    until("smith");
    let (rows, _) = window.raw();
    let end = [
        "",
        "❯ solve",
        "› set line.z0 89",
        "▲ It is hot.",
        "✔ Solved.",
        "❯",
    ];
    assert_eq!(rows[rows.len() - 7..rows.len() - 1], end);

    // what matters less goes first
    window.resize(24);
    let bar = until("cpu 37 %  ");
    assert!(!bar.contains("filter"), "{bar}");
}

/// The answers of a terminal that has some.
#[test]
fn what_the_terminal_tells() {
    let hub = hub();
    let Some(window) = Window::open(hub.path(), 60, None) else {
        return;
    };
    window.prompt("");
    let asked = |what: &str| window.written().matches(what).count();
    assert_eq!(asked("\x1b]11;?"), 1);
    window.until("the question", |_| asked("\x1b[6n") > 0);
    // light, and the prompt is in the third row of 24
    window.press("\x1b]11;rgb:ffff/ffff/ffff\x1b\\\x1b[3;3R");
    window.until("the last row", |_| window.raw().0.len() == 24);
    let band = |row: u16| {
        let screen = window.screen.lock().unwrap();
        let cell = screen.screen().cell(row, 59).unwrap();
        cell.bgcolor()
    };
    window.until("the ground of the prompt", |_| {
        ![band(22), band(23)].contains(&vt100::Color::Default)
    });
    window.press("a\r");
    let a = job(&hub);
    window.until("a hint", |rows| rows.last().unwrap() == "> Ctrl+C stops it");
    a.done(true);
    window.prompt("");
}

#[test]
fn a_text_to_read() {
    let hub = hub();
    let Some(window) = Window::open(hub.path(), 40, None) else {
        return;
    };
    window.prompt("");
    let text =
        "TITLE · 1 of 2\nHeading\n\n  See  A line that is too long for one row.\n\n  `demo next`";
    hub.say(Note::new(Kind::Guide, text));
    hub.say(Note::new(Kind::Out, "Then"));
    window.see("Then");
    let (rows, _) = window.raw();
    let shown = [
        "",
        "◆ TITLE · 1 of 2",
        "  Heading",
        "",
        "  See  A line that is too long for one",
        "       row.",
        "",
        "  demo next",
        "",
        "▎ Then",
        "❯",
    ];
    assert_eq!(rows[3..rows.len() - 1], shown);
}

#[test]
fn output_while_typing() {
    for columns in [80, 20] {
        let hub = hub();
        let Some(window) = Window::open(hub.path(), columns, None) else {
            return;
        };
        window.prompt("");
        window.press("set line.z0 75 and more");
        window.press("\x1b[D\x1b[D\x1b[D");
        let typed = |rows: &[String]| rows.concat().ends_with("> set line.z0 75 and more");
        window.until("the line", typed);
        let sayers: Vec<_> = (0..4)
            .map(|n| {
                let hub = hub.clone();
                thread::spawn(move || {
                    for i in 0..50 {
                        hub.say(Note::new(Kind::Out, format!("thread {n} {i}")));
                    }
                })
            })
            .collect();
        for sayer in sayers {
            sayer.join().unwrap();
        }
        hub.say(Note::new(Kind::Out, "end"));
        window.see("end");
        window.until("the line again", typed);
        let rows = window.rows();
        let end = rows.iter().position(|row| row == "end").unwrap();
        assert_eq!(rows[end + 1..].concat(), "> set line.z0 75 and more");
        // the cursor is still before "ore"
        let place = 22;
        let (row, column) = window.cursor();
        assert_eq!(usize::from(column), place % usize::from(columns));
        assert_eq!(usize::from(row), end + 1 + place / usize::from(columns));
        window.press("X\r");
        assert_eq!(job(&hub).line, "set line.z0 75 and mXore");
    }
}

#[test]
fn a_full_row_and_a_resize() {
    let hub = hub();
    let Some(window) = Window::open(hub.path(), 20, None) else {
        return;
    };
    window.prompt("");
    // exactly to the edge
    window.press("abcdefghijklmnopqr");
    window.until("the row", |_| window.cursor().1 == 0);
    hub.say(Note::new(Kind::Out, "between"));
    let rows = window.see("between");
    assert_eq!(rows.last().unwrap(), "> abcdefghijklmnopqr");
    window.press("s\x7f\x7f");
    window.until("the end", |_| window.cursor().1 == 19);
    window.press("\x15");
    window.prompt("");
    assert_eq!(count(&window.rows(), "between"), 1);

    window.press("abc");
    window.prompt("abc");
    window.resize(50);
    hub.say(Note::new(Kind::Out, "a line that would not fit in twenty"));
    window.see("a line that would not fit in twenty");
    window.prompt("abc");
}

#[test]
fn a_line_taller_than_the_window() {
    let hub = hub();
    let Some(window) = Window::open(hub.path(), 20, None) else {
        return;
    };
    window.prompt("");
    let long = "0123456789".repeat(100);
    window.press(&long);
    window.until("one row", |rows| {
        rows.last().is_some_and(|row| row.starts_with("> …"))
    });
    window.press("\x01");
    window.until("the beginning", |rows| {
        rows.last()
            .is_some_and(|row| row.starts_with("> 0123") && row.ends_with('…'))
    });
    window.press("\r");
    assert_eq!(job(&hub).line, long);
}

#[test]
fn echoes_go_to_the_others() {
    let hub = hub();
    let (Some(one), Some(two)) = (
        Window::open(hub.path(), 80, None),
        Window::open(hub.path(), 80, None),
    ) else {
        return;
    };
    one.prompt("");
    two.prompt("");
    assert_eq!(hub.terminals(), 2);
    one.press("save\r");
    let from_one = job(&hub);
    two.see("> save");
    hub.push("bench quick");
    let from_button = job(&hub);
    // an app that echoes by itself does no harm
    hub.say(Note::new(Kind::Echo, "bench quick"));
    hub.say(Note::new(Kind::Out, "end"));
    for window in [&one, &two] {
        let rows = window.see("end");
        assert_eq!(count(&rows, "> save"), 1, "{rows:?}");
        assert_eq!(count(&rows, "> bench quick"), 1, "{rows:?}");
    }
    from_button.done(true);
    from_one.done(true);
    one.prompt("");
}

#[test]
fn progress_stays_in_one_place() {
    let hub = hub();
    let Some(window) = Window::open(hub.path(), 40, None) else {
        return;
    };
    window.prompt("");
    window.press("ab");
    window.prompt("ab");
    for percent in 0..=60 {
        hub.say(Note::new(Kind::Progress, format!("Solving {percent} %")));
        if percent % 20 == 0 {
            hub.say(palace(Kind::Out, &format!("step {percent}")));
        }
    }
    window.see("palace │ step 60");
    // above the prompt, below the output
    window.until("the end", |rows| {
        rows.ends_with(&["Solving".into(), "> ab".into()])
    });
    assert_eq!(
        window
            .rows()
            .iter()
            .filter(|row| row.contains("Solving"))
            .count(),
        1
    );
    // longer than the window: one row
    hub.say(palace(Kind::Progress, &"long ".repeat(30)));
    let rows = window.until("a short row", |rows| {
        rows.iter().any(|row| row.ends_with('…'))
    });
    assert_eq!(rows.iter().filter(|row| row.contains("long")).count(), 1);
    hub.say(Note::new(Kind::Progress, "Solving 100 %"));
    hub.say(Note::new(Kind::Good, "Solved."));
    let rows = window.see("Solved.");
    assert!(rows.ends_with(&["Solving 100 %".into(), "Solved.".into(), "> ab".into()]));

    // while a line of this terminal runs
    window.press("\r");
    let job = job(&hub);
    hub.say(Note::new(Kind::Progress, "First"));
    window.see("First");
    hub.say(Note::new(Kind::Progress, "Second"));
    window.see("Second");
    job.done(true);
    window.prompt("");
    let rows = window.rows();
    assert!(
        rows.ends_with(&["> ab".into(), "Second".into(), ">".into()]),
        "{rows:?}"
    );
}

#[test]
fn progress_of_others_fades() {
    let hub = hub();
    hub.push("bench");
    let job = job(&hub);
    hub.say(Note::new(Kind::Progress, "Testing 10 of 90"));
    let Some(window) = Window::open(hub.path(), 80, None) else {
        return;
    };
    window.prompt("");
    window.see("Testing 10 of 90");
    hub.say(Note::new(Kind::Warn, "Stopped."));
    job.done(false);
    window.see("Stopped.");
    window.until("the prompt alone", |rows| {
        rows.ends_with(&["Stopped.".into(), ">".into()])
    });
    // a new one never sees it
    let late = Window::open(hub.path(), 80, None).unwrap();
    late.prompt("");
    assert_eq!(late.rows()[2..], ["> bench", "Stopped.", ">"]);
}

/// Other commands come and go while one keeps reporting.
#[test]
fn progress_leaves_nothing_behind() {
    let hub = hub();
    let (Some(one), Some(two)) = (
        Window::open(hub.path(), 80, None),
        Window::open(hub.path(), 80, None),
    ) else {
        return;
    };
    one.prompt("");
    two.prompt("");
    one.press("usage live\r");
    let live = job(&hub);
    let report = |n: usize| {
        let text = format!("Processor {n} of 90");
        hub.say(Note::new(Kind::Progress, text.clone()));
        one.see(&text);
        two.see(&text);
    };
    let lines = |window: &Window| {
        let rows = window.rows();
        rows.iter().filter(|row| row.contains("Processor")).count()
    };
    for n in 0..5 {
        report(10 * n);
        // in the window
        hub.push(format!("set a {n}"));
        hub.next().unwrap().done(true);
        report(10 * n + 1);
        hub.push(format!("save {n}"));
        let save = hub.next().unwrap();
        report(10 * n + 2);
        hub.say(Note::new(Kind::Good, format!("Saved {n}")));
        save.done(true);
        report(10 * n + 3);
        // in the other console
        two.press(&format!("set b {n}\r"));
        let set = job(&hub);
        report(10 * n + 4);
        set.done(true);
        two.prompt("");
        report(10 * n + 5);
        assert_eq!((lines(&one), lines(&two)), (1, 1), "{:?}", two.rows());
    }
    let kept = hub.log().into_iter();
    assert_eq!(kept.filter(|it| it.kind == Kind::Progress).count(), 1);
    hub.say(Note::new(Kind::Out, "Processor, the last"));
    live.done(true);
    one.prompt("");
    two.until("the last alone", |_| lines(&two) == 1);
    assert_eq!(lines(&one), 1, "{:?}", one.rows());
}

#[test]
fn stopping_a_long_job() {
    let hub = hub();
    let Some(window) = Window::open(hub.path(), 80, None) else {
        return;
    };
    window.prompt("");
    window.press("bench\r");
    let long = job(&hub);
    assert!(!long.stopped());
    window.press("typed ahead\r\x03");
    window.see("Stopping… The line that waited will not run.");
    until_stopped(&long);
    window.press("\x03\x03\x03");
    window.see("Still stopping. Ctrl+D leaves this console; the app goes on.");
    long.done(false);
    window.prompt("");
    let gone = "Stopping… The line that waited will not run.";
    assert_eq!(count(&window.rows(), gone), 1);
    // what was typed ahead went with it
    assert!(hub.next().is_none());

    // at the prompt it empties the line
    window.press("half");
    window.prompt("half");
    window.press("\x03");
    window.prompt("");
    window.press("\x03");
    window.see("Ctrl+D leaves this console.");

    // a job that is dropped gives the prompt back too
    window.press("bench\r");
    drop(job(&hub));
    window.see("This was not finished: bench");
    window.prompt("");
}

#[test]
fn stop_can_be_typed() {
    for columns in [80, 20] {
        let hub = hub();
        let Some(window) = Window::open(hub.path(), columns, None) else {
            return;
        };
        window.prompt("");
        window.press("bench\r");
        let long = job(&hub);
        window.press("sto");
        window.prompt("sto");
        // output goes above what is being typed
        for n in 0..300 {
            hub.say(Note::new(Kind::Out, format!("row {n}")));
            hub.say(Note::new(Kind::Progress, format!("{n} of 300")));
        }
        let rows = window.see("299 of 300");
        let end = ["row 299", "299 of 300", "> sto"].map(str::to_owned);
        assert!(rows.ends_with(&end), "{rows:?}");
        assert_eq!(window.cursor().1, 5);
        window.press("p\r");
        window.see("Stopping…");
        until_stopped(&long);
        long.done(false);
        window.prompt("");
        assert_eq!(count(&window.rows(), "> stop"), 1);
        // the app never got it as a command of its own
        assert!(hub.next().is_none());
    }
}

#[test]
fn what_others_left_running() {
    let hub = hub();
    let Some(mut window) = Window::open(hub.path(), 80, None) else {
        return;
    };
    window.press("bench full\r");
    let long = job(&hub);
    window.press("\x04");
    window.wait().unwrap();
    let window = Window::open(hub.path(), 80, None).unwrap();
    window.prompt("");
    window.press("half\x03\x03");
    window.see("`bench full` is running. Type `stop` to end it.");
    window.prompt("");
    assert!(long.deserted() && !long.stopped());
    window.press("stop\r");
    let typed = job(&hub);
    assert_eq!(typed.line, "stop");
    long.done(false);
    typed.done(true);
    // what a button started has no console of its own
    hub.push("bench quick");
    let button = job(&hub);
    window.see("> bench quick");
    window.press("\x03");
    until_stopped(&button);
}

#[test]
fn quitting_does_not_wait() {
    let hub = hub();
    let Some(window) = Window::open(hub.path(), 80, None) else {
        return;
    };
    window.prompt("");
    window.press("usage live\r");
    let live = job(&hub);
    // lines that wait go first, in order
    window.press("save a\r");
    window.see("Waiting: save a  (Up takes it back)");
    window.press("quit\r");
    let (save, quit) = (job(&hub), job(&hub));
    assert_eq!((save.line.as_str(), quit.line.as_str()), ("save a", "quit"));
    save.done(true);
    // the app may refuse, and then the first still runs
    quit.done(false);
    window.press("\x03");
    window.see("Stopping…");
    until_stopped(&live);
    live.done(false);
    window.prompt("");

    // pasted lines run one after the other
    window.press("\x1b[200~bench\nquit\n\x1b[201~");
    let long = job(&hub);
    window.see("Waiting: quit  (Up takes it back)");
    assert!(hub.next().is_none());
    long.done(true);
    assert_eq!(job(&hub).line, "quit");
}

#[test]
fn words_that_do_not_wait() {
    for word in ["q", "quit", " QUIT", "exi", "exit"] {
        assert!(super::is_quit(word), "{word}");
        assert_eq!(TABLE.find(word.trim()).unwrap().name, "quit");
    }
    for word in ["", "ex", "quits", "quit now", "# quit", "stop"] {
        assert!(!super::is_quit(word), "{word}");
    }
}

#[test]
fn lines_wait_their_turn() {
    let hub = hub();
    let Some(window) = Window::open(hub.path(), 80, None) else {
        return;
    };
    window.prompt("");
    window.press("bench\r");
    let long = job(&hub);
    window.press("save a\r");
    window.see("Waiting: save a  (Up takes it back)");
    window.press("  \rsave b\rhalf");
    let rows = window.see("2 waiting: save a · save b  (Up takes back the last)");
    assert_eq!(rows.last().unwrap(), "> half");
    assert!(hub.next().is_none());
    // with something on the line, Up is for the history
    window.press("\x1b[A");
    window.prompt("save b");
    window.press("\x15\x1b[A");
    window.see("Waiting: save a  (Up takes it back)");
    window.prompt("save b");
    window.press("c\r");
    window.see("2 waiting: save a · save bc  (Up takes back the last)");
    long.done(true);
    for line in ["save a", "save bc"] {
        let job = job(&hub);
        assert_eq!(job.line, line);
        assert!(hub.next().is_none());
        window.see(&format!("> {line}"));
        job.done(true);
    }
    window.prompt("");
    assert!(!window.rows().iter().any(|row| row.contains("waiting")));

    // leaving says what will not happen
    window.press("bench\r");
    let long = job(&hub);
    window.press("save c\r\x04");
    window.see("The line that waited did not run.");
    long.done(true);
    assert!(hub.next().is_none());
}

#[test]
fn many_lines_pasted() {
    let hub = hub();
    let Some(window) = Window::open(hub.path(), 40, None) else {
        return;
    };
    window.prompt("");
    let lines: Vec<String> = (0..200).map(|n| format!("set line.z0 {n}")).collect();
    window.press(&format!("\x1b[200~{}\x1b[201~", lines.join("\n")));
    // the last one has no newline and is not run
    let last = lines.last().unwrap();
    for line in &lines[..199] {
        let job = job(&hub);
        assert_eq!(job.line, *line);
        if line.ends_with(" 7") {
            window.until("the count", |rows| {
                rows.iter().any(|row| row.starts_with("191 waiting: set"))
            });
            window.prompt(last);
        }
        job.done(true);
    }
    window.until("nothing but lines", |rows| {
        rows.len() == 23 && rows.iter().all(|row| row.starts_with("> set"))
    });
    window.prompt(last);

    // one key ends a paste that was a mistake
    window.press(&format!("\x15\x1b[200~{}\n\x1b[201~", lines.join("\n")));
    let first = job(&hub);
    window.until("the queue", |rows| {
        rows.iter().any(|row| row.starts_with("199 waiting"))
    });
    window.press("\x03");
    window.see("Stopping… The 199 lines that waited");
    first.done(false);
    window.prompt("");
    assert!(hub.next().is_none());
}

#[test]
fn a_paste_that_stalls() {
    let hub = hub();
    let Some(window) = Window::open(hub.path(), 80, None) else {
        return;
    };
    window.prompt("");
    // behind a line, and inside the mark at the end
    for piece in ["\x1b[200~set a 1\r", "set b 2\r\x1b[20", "1~"] {
        window.press(piece);
        thread::sleep(Duration::from_millis(150));
    }
    for line in ["set a 1", "set b 2"] {
        let job = job(&hub);
        assert_eq!(job.line, line);
        job.done(true);
    }
    window.prompt("");
    window.press("half");
    window.prompt("half");
    window.press("\x03");
    window.prompt("");
}

#[test]
fn titles() {
    let hub = hub();
    hub.set_title("filter");
    let Some(mut window) = Window::open(hub.path(), 80, None) else {
        return;
    };
    let titled = |window: &Window, title: &str| {
        window.until(title, |_| window.title().as_deref() == Some(title));
    };
    // other tests have apps too
    let console = |hub: &Hub| match hub.number() {
        1 => "Wavelab Solver console".to_owned(),
        n => format!("Wavelab Solver {n} console"),
    };
    let own = console(&hub);
    titled(&window, &format!("filter · {own}"));
    hub.set_title("a\x07\x1b]2;b\nc");
    titled(&window, &format!("a c · {own}"));
    hub.set_title("");
    titled(&window, &own);
    let second = Hub::open("Wavelab Solver 0.1.0", TABLE, || {}).unwrap();
    let other = Window::open(second.path(), 80, None).unwrap();
    titled(&other, &console(&second));
    assert_ne!(console(&second), own);
    drop(second);
    hub.set_title("other");
    let own = |app: &super::App| app.socket == hub.path();
    let app = super::running().into_iter().find(own).unwrap();
    assert_eq!(
        (app.title.as_str(), app.process),
        ("other", std::process::id())
    );
    window.prompt("");
    window.press("\x04");
    window.wait().unwrap();
    // kept before the first, and given back
    window.until("the title from before", |_| {
        window.written().matches("\x1b]2;\x07\x1b[23;2t").count() == 1
    });
    let written = window.written();
    assert_eq!(written.matches("\x1b[22;2t").count(), 1);
    assert!(written.find("\x1b[22;2t") < written.find("\x1b]2;"));

    // the kernel's terminal would print it
    let bare = [("TERM", "linux"), ("LANG", "C.UTF-8")];
    let window = Window::with(hub.path(), 80, None, &bare).unwrap();
    window.prompt("");
    assert_eq!(window.title(), None);
}

#[test]
fn a_locale_without_utf8() {
    let hub = hub();
    hub.say(Note::new(Kind::Error, "50 Ω → 75 Ω, ███▌░░ 60 % of 10⁻³ …"));
    hub.set_title("filter");
    let Some(window) = Window::with(hub.path(), 40, None, &[("LANG", "C")]) else {
        return;
    };
    window.prompt("");
    window.see("x 50 Ohm -> 75 Ohm, ###=.. 60 % of 10^-3");
    window.press("bench\r");
    let long = job(&hub);
    hub.say(palace(Kind::Progress, &"Ω ".repeat(40)));
    window.until("a short row", |rows| {
        rows.iter()
            .any(|row| row.starts_with(". palace | Ohm Ohm") && row.ends_with("..."))
    });
    window.press("a\rb\r\x03");
    window.see("| Stopping... The 2 lines that waited");
    long.done(false);
    window.prompt("");
    window.press(&"0123456789".repeat(100));
    window.until("one row", |rows| {
        rows.last().is_some_and(|row| row.starts_with("> ..."))
    });
    assert!(window.written().is_ascii());
}

#[test]
fn what_was_said_before_can_be_read() {
    let hub = hub();
    let notes = [
        Note::new(Kind::Error, "Could not open a.wavelab"),
        Note::new(Kind::Out, "50 ohm"),
        palace(Kind::Warn, "warning: hot"),
    ];
    notes.iter().for_each(|note| hub.say(note.clone()));
    let Some(window) = Window::open(hub.path(), 80, None) else {
        return;
    };
    window.prompt("");
    let old = window.written();
    notes.iter().for_each(|note| hub.say(note.clone()));
    window.until("them again", |rows| count(rows, "50 ohm") == 2);
    // as bright as if they had come now, and in no colour that a theme may change
    let written = window.written();
    for text in ["Could not open a.wavelab", "50 ohm", "warning: hot"] {
        let line = |text: &str, part: &str| {
            let line = text.lines().rfind(|line| line.contains(part)).unwrap();
            line.rsplit_once(['\x07', 'J'])
                .map_or(line, |(_, line)| line)
                .trim_end()
                .to_owned()
        };
        assert_eq!(line(&old, text), line(&written, text));
    }
    for sequence in written.split("\x1b[").skip(1) {
        let Some((codes, _)) = sequence.split_once('m') else {
            continue;
        };
        if codes.contains(|c: char| !c.is_ascii_digit() && c != ';') {
            continue;
        }
        let codes = codes.trim_start_matches("1;");
        let fixed = codes.starts_with("38;5;") || codes.starts_with("48;5;");
        assert!(fixed || ["0", "1"].contains(&codes), "{codes}");
    }
}

#[test]
fn a_long_line_in_a_window_that_changes() {
    let hub = hub();
    let Some(window) = Window::open(hub.path(), 40, None) else {
        return;
    };
    window.prompt("");
    let output: Vec<String> = (0..5).map(|n| format!("output {n}")).collect();
    for line in &output {
        hub.say(Note::new(Kind::Out, line.clone()));
    }
    let long = "set line.z0 0123456789 0123456789 0123456789 日本語 end";
    window.press(long);
    let typed = |rows: &[String]| {
        let Some(at) = rows.iter().position(|row| row == "output 4") else {
            return false;
        };
        // a wide letter may leave the last column free
        let line: String = rows[at + 1..].concat().replace(' ', "");
        line == format!("> {long}").replace(' ', "")
    };
    window.until("the line", typed);
    // drawn again without a key or output
    for columns in [20, 33, 80, 40, 21, 40] {
        window.resize(columns);
        window.until("the line in its new window", typed);
        let rows = window.rows();
        for line in &output {
            assert_eq!(count(&rows, line), 1, "{columns}: {rows:?}");
        }
    }
    window.press("\x01X\r");
    assert_eq!(job(&hub).line, format!("X{long}"));
}

#[test]
fn typing_ahead() {
    let hub = hub();
    let Some(window) = Window::open(hub.path(), 80, None) else {
        return;
    };
    // before the greeting, during a job, and pasted
    window.press("save\rset a 1\rse");
    let first = job(&hub);
    thread::sleep(Duration::from_millis(30));
    assert!(hub.next().is_none());
    first.done(true);
    let second = job(&hub);
    assert_eq!(second.line, "set a 1");
    second.done(true);
    window.prompt("se");
    window.press("\x15\x1b[200~load\ta\nsave\n\x1b[201~");
    for line in ["load a", "save"] {
        let job = job(&hub);
        assert_eq!(job.line, line);
        job.done(true);
    }
    window.prompt("");
}

#[test]
fn completing() {
    let hub = hub();
    let words = ["line.z0", "line.er", "speed"].map(str::to_owned);
    hub.set_words("values", words.to_vec());
    let Some(window) = Window::open(hub.path(), 60, None) else {
        return;
    };
    window.prompt("");
    // keys right behind Tab wait for its answer
    window.press("lo\tx y");
    window.prompt("load x y");
    window.press("\x15set l\t");
    window.prompt("set line.");
    window.press("\t");
    let rows = window.see("line.z0  line.er");
    assert!(rows.contains(&"> set line.".to_owned()));
    window.prompt("set line.");
    window.press("z\t75\r");
    assert_eq!(job(&hub).line, "set line.z0 75");
}

#[test]
fn a_folder_that_does_not_answer() {
    let hub = hub();
    let dir = std::env::temp_dir().join(format!("console-slow-{}", std::process::id()));
    fs::create_dir_all(&dir).unwrap();
    fs::write(dir.join("line.s2p"), "").unwrap();
    let asleep = dir.join(ASLEEP);
    fs::write(&asleep, "").unwrap();
    let (Some(one), Some(two)) = (
        Window::open(hub.path(), 200, None),
        Window::open(hub.path(), 80, None),
    ) else {
        return;
    };
    one.prompt("");
    two.prompt("");
    let typed = format!("load {}/", dir.display());
    one.press(&format!("{typed}\t"));
    one.prompt(&typed);
    thread::sleep(Duration::from_millis(50));

    // everything else goes on
    two.press("bench\r");
    let long = job(&hub);
    two.press("\x03");
    until_stopped(&long);
    long.done(false);
    two.prompt("");
    let late = Window::open(hub.path(), 80, None).unwrap();
    late.prompt("");
    // the one that asked gives up, and may ask again
    one.press("li");
    one.prompt(&format!("{typed}li"));
    one.press("\t\t");
    thread::sleep(Duration::from_millis(50));
    fs::remove_file(&asleep).unwrap();
    one.until("the file", |rows| {
        rows.last().unwrap().ends_with("line.s2p")
    });

    fs::write(&asleep, "").unwrap();
    two.press(&format!("{typed}\t"));
    thread::sleep(Duration::from_millis(50));
    let start = Instant::now();
    hub.close();
    assert!(start.elapsed() < Duration::from_millis(900));
    fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn history_across_consoles() {
    let hub = hub();
    let dir = std::env::temp_dir().join(format!("console-client-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    let file = dir.join("history");
    let Some(mut window) = Window::open(hub.path(), 80, Some(file.clone())) else {
        return;
    };
    for line in ["save a", "save b", "save b"] {
        window.press(&format!("{line}\r"));
        job(&hub).done(true);
    }
    window.press("\x04");
    window.wait().unwrap();
    assert_eq!(fs::read_to_string(&file).unwrap(), "save a\nsave b\n");

    let window = Window::open(hub.path(), 80, Some(file)).unwrap();
    window.prompt("");
    window.press("\x1b[A\x1b[A");
    window.prompt("save a");
    window.press("\x03\x12E B");
    window.until("the search", |rows| {
        rows.last().unwrap() == "search \"E B\": save b"
    });
    window.press("\r");
    assert_eq!(job(&hub).line, "save b");
    window.see("> save b");
    drop(window);
    fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn the_history_command() {
    let hub = hub();
    let Some(window) = Window::open(hub.path(), 80, None) else {
        return;
    };
    window.press("save\r");
    job(&hub).done(true);
    window.press("history\r");
    window.until("two lines", |rows| {
        rows.ends_with(&[
            "> history".into(),
            "save".into(),
            "history".into(),
            ">".into(),
        ])
    });
    window.press("history 1\r");
    window.until("one line", |rows| {
        rows.ends_with(&["> history 1".into(), "history 1".into(), ">".into()])
    });
    assert!(hub.next().is_none());
}

#[test]
fn leaving_and_closing() {
    let hub = hub();
    let Some(mut window) = Window::open(hub.path(), 80, None) else {
        return;
    };
    window.prompt("");
    assert!(!window.cooked());
    window.press("\x04");
    window.wait().unwrap();
    window.see("The app is still open. Its Console button opens a new console.");
    assert!(window.cooked());
    let start = Instant::now();
    while hub.terminals() > 0 {
        assert!(start.elapsed() < PATIENCE);
        thread::sleep(Duration::from_millis(3));
    }

    // Ctrl+D works during a long job as well
    let mut window = Window::open(hub.path(), 80, None).unwrap();
    window.press("bench\r");
    let long = job(&hub);
    window.see("> bench");
    window.press("\x04");
    window.wait().unwrap();
    long.done(true);

    let mut window = Window::open(hub.path(), 80, None).unwrap();
    window.prompt("");
    window.press("half a line");
    window.prompt("half a line");
    hub.close();
    window.wait().unwrap();
    window.until("goodbye", |rows| {
        rows.last().unwrap() == "The app has closed."
    });
    assert!(window.cooked());
}

#[test]
fn the_terminal_of_the_app_itself() {
    let hub = hub();
    let vars = [INSIDE, ("LANG", "C.UTF-8")];
    let Some(mut window) = Window::with(hub.path(), 80, None, &vars) else {
        return;
    };
    window.prompt("");
    window.press("\x03");
    window.see("`quit` closes the app.");
    window.press("\x04");
    window.see("This terminal belongs to the app while it runs. `quit` closes the app.");
    window.prompt("");
    assert!(!window.written().contains("Ctrl+D"));
    window.press("quit\r");
    let quit = job(&hub);
    assert_eq!(quit.line, "quit");
    quit.done(true);
    hub.close();
    window.wait().unwrap();
    window.see("The app has closed.");
    assert!(window.cooked());
}

/// An app that dies: it says hello and a note, but no goodbye.
fn crash(name: &str) -> (PathBuf, JoinHandle<UnixStream>) {
    let path = std::env::temp_dir().join(format!("console-{name}-{}.sock", std::process::id()));
    let _ = fs::remove_file(&path);
    let listener = UnixListener::bind(&path).unwrap();
    let app = thread::spawn(move || {
        let (mut stream, _) = listener.accept().unwrap();
        let hello = Tell::Hello {
            app: "Test".into(),
            number: 0,
            title: String::new(),
            log: vec![],
        };
        stream.write_all(&encode(&hello)).unwrap();
        // something this version does not know
        stream.write_all(b"{\"future\":1}\n").unwrap();
        let note = Tell::Note(Note::new(Kind::Out, "last words"));
        stream.write_all(&encode(&note)).unwrap();
        stream
    });
    (path, app)
}

#[test]
fn a_crash_keeps_the_window() {
    let (path, app) = crash("crash");
    let Some(mut window) = Window::open(&path, 80, None) else {
        return;
    };
    window.press("half");
    window.prompt("half");
    drop(app.join().unwrap());
    let rows = window.see("Press Enter to close this window.");
    assert!(
        rows.iter().any(|row| row.contains("stopped unexpectedly")),
        "{rows:?}"
    );
    assert!(rows.contains(&"last words".to_owned()));
    window.press("x");
    thread::sleep(Duration::from_millis(50));
    assert!(!window.client.as_ref().unwrap().is_finished());
    window.press("\r");
    window.wait().unwrap();
    fs::remove_file(path).unwrap();
}

#[test]
fn an_app_that_does_not_greet() {
    let path = std::env::temp_dir().join(format!("console-mute-{}.sock", std::process::id()));
    let _ = fs::remove_file(&path);
    let _app = UnixListener::bind(&path).unwrap();
    for key in ["\x03", "\x04"] {
        let Some(mut window) = Window::open(&path, 80, None) else {
            return;
        };
        window.see("The app has not answered yet. Ctrl+C closes this console.");
        window.press("typed");
        window.press(key);
        window.wait().unwrap();
        let rows = window
            .see("The app did not answer. If its window does not react either, end the app and");
        assert!(!rows[0].contains("not answered yet"), "{rows:?}");
        assert!(window.cooked());
    }
    fs::remove_file(path).unwrap();
}

#[test]
fn a_program_cannot_take_over() {
    let hub = hub();
    let Some(window) = Window::open(hub.path(), 80, None) else {
        return;
    };
    window.prompt("");
    hub.say(Note::new(Kind::Out, "before"));
    hub.say(palace(
        Kind::Out,
        "\x1b[2J\x1b[H\x1b[31mred\x1b[0m\x1b]0;title\x07\ta\n\x1b[?1049h10 %\r20 %",
    ));
    hub.say(palace(Kind::Progress, "\x1b[5A\x1b[Kup\u{9b}2J"));
    let rows = window.see("palace │ 20 %");
    assert!(rows.contains(&"before".to_owned()));
    assert!(rows
        .iter()
        .any(|row| row.starts_with("palace │ red") && row.ends_with('a')));
    window.until("progress", |rows| {
        rows.ends_with(&["palace │ up".into(), ">".into()])
    });
    let screen = window.screen.lock().unwrap();
    assert!(!screen.screen().alternate_screen());
}

#[test]
fn clearing() {
    let hub = hub();
    let Some(window) = Window::open(hub.path(), 80, None) else {
        return;
    };
    window.prompt("");
    hub.say(Note::new(Kind::Out, "old"));
    window.see("old");
    window.press("ab");
    window.prompt("ab");
    // Ctrl+L leaves what has scrolled away, `clear` does not
    window.press("\x0c");
    window.until("an empty screen", |rows| rows == ["> ab"]);
    assert!(!window.written().contains("\x1b[3J"));
    hub.say(Note::new(Kind::Out, "old"));
    window.see("old");
    hub.clear();
    window.until("an empty screen", |rows| rows == ["> ab"]);
    assert_eq!(window.written().matches("\x1b[3J").count(), 1);
    assert_eq!(hub.log().len(), 2);

    // a new console starts with what came after it
    hub.say(Note::new(Kind::Out, "new"));
    let late = Window::open(hub.path(), 80, None).unwrap();
    late.prompt("");
    assert_eq!(late.rows()[2..], ["new", ">"]);
}

/// A script's output and errors, with an app that answers each line.
fn script(lines: &[&str]) -> (std::io::Result<bool>, String, String) {
    let hub = hub();
    hub.say(Note::new(Kind::Out, "from before"));
    let path = hub.path().to_owned();
    let lines: VecDeque<String> = lines.iter().map(|line| line.to_string()).collect();
    let client = thread::spawn(move || {
        let (mut out, mut errors) = (Vec::new(), Vec::new());
        let from = plain::Source::Fixed(lines);
        let result = plain::run(&path, from, &str::to_owned, &mut out, &mut errors);
        let text = |bytes| String::from_utf8(bytes).unwrap();
        (result, text(out), text(errors))
    });
    let mut hub = Some(hub);
    while !client.is_finished() {
        let Some(job) = hub.as_ref().and_then(Hub::next) else {
            thread::sleep(Duration::from_millis(1));
            continue;
        };
        let app = hub.as_ref().unwrap();
        match job.line.as_str() {
            "quit" => {
                job.done(true);
                hub = None;
            }
            // while the line runs
            "die" => hub = None,
            "bad" => {
                app.say(Note::new(Kind::Progress, "1 %"));
                app.say(Note::new(Kind::Progress, "2 %"));
                app.say(Note::new(Kind::Error, "It is bad."));
                job.done(false);
            }
            line => {
                for percent in [10, 20, 30] {
                    app.say(Note::new(Kind::Progress, format!("{percent} %")));
                }
                app.say(palace(Kind::Out, &format!("\x1b[31mran\x1b[0m {line}")));
                app.say(Note::new(Kind::Progress, "done"));
                job.done(true);
            }
        }
    }
    client.join().unwrap()
}

#[test]
fn scripts() {
    let (result, out, errors) = script(&["a", "", "# comment", "b"]);
    assert!(result.unwrap());
    // progress is for people
    let ran = |name| format!("palace │ ran {name}\n");
    assert_eq!((out, errors.as_str()), (ran("a") + &ran("b"), ""));

    let (result, out, errors) = script(&["a", "bad", "b"]);
    assert!(!result.unwrap());
    // but how far a failure got is worth a line
    let failed = ran("a") + "Last progress: 2 %\n";
    assert_eq!((out, errors), (failed, "It is bad.\n".into()));

    let (result, out, _) = script(&["a", "quit"]);
    assert!(result.unwrap());
    assert_eq!(out, ran("a"));
    // however far the last line came before the goodbye
    let (result, _, errors) = script(&["quit", "b"]);
    let said = match result {
        Ok(well) => {
            assert!(!well);
            errors
        }
        Err(error) => error.to_string(),
    };
    assert!(said.starts_with("The app closed before"), "{said}");

    let (result, out, errors) = script(&["a", "die"]);
    assert!(!result.unwrap());
    assert_eq!(out, ran("a"));
    assert_eq!(errors, "The app closed before this was finished: die\n");
}

#[test]
fn a_script_and_a_crash() {
    let (path, app) = crash("script");
    let dying = thread::spawn(move || drop(app.join().unwrap()));
    let mut out = Vec::new();
    let from = plain::Source::Fixed(["save".to_owned()].into());
    let error = plain::run(&path, from, &str::to_owned, &mut out, &mut Vec::new()).unwrap_err();
    assert!(error.to_string().contains("crash"), "{error}");
    assert_eq!(out, b"last words\n");
    dying.join().unwrap();
    fs::remove_file(&path).unwrap();
    let error = super::run(&path, &[]).unwrap_err();
    assert!(
        error.to_string().contains("Start the app first."),
        "{error}"
    );
}

#[test]
fn a_goodbye_is_no_answer() {
    let (path, app) = crash("goodbye");
    let app = thread::spawn(move || {
        let mut stream = app.join().unwrap();
        // the line has come
        assert!(stream.read(&mut [0; 64]).unwrap() > 0);
        stream.write_all(&encode(&Tell::Bye)).unwrap();
        stream
    });
    let from = plain::Source::Fixed(["save x".to_owned()].into());
    let result = plain::run(
        &path,
        from,
        &str::to_owned,
        &mut Vec::new(),
        &mut Vec::new(),
    );
    let error = result.unwrap_err().to_string();
    assert_eq!(error, "The app closed before it answered `save x`.");
    app.join().unwrap();
    fs::remove_file(&path).unwrap();
}

#[test]
fn lines_from_a_pipe() {
    let hub = hub();
    let (input, mut typing) = std::io::pipe().unwrap();
    let path = hub.path().to_owned();
    let client = thread::spawn(move || {
        let mut out = Vec::new();
        let from = plain::Source::Input(input.as_fd());
        let result = plain::run(&path, from, &str::to_owned, &mut out, &mut Vec::new());
        (result, String::from_utf8(out).unwrap())
    });
    typing.write_all(b"bad\nsa").unwrap();
    job(&hub).done(false);
    // goes on after a failure, and the last line needs no newline
    typing.write_all(b"ve").unwrap();
    drop(typing);
    let last = job(&hub);
    assert_eq!(last.line, "save");
    hub.say(Note::new(Kind::Out, "saved"));
    last.done(true);
    let (result, out) = client.join().unwrap();
    assert!(!result.unwrap());
    assert_eq!(out, "saved\n");
}

/// Such as `/dev/zero`.
#[test]
fn a_pipe_that_is_no_text() {
    let hub = hub();
    let (input, mut typing) = std::io::pipe().unwrap();
    let path = hub.path().to_owned();
    let client = thread::spawn(move || {
        let from = plain::Source::Input(input.as_fd());
        let (mut out, mut errors) = (Vec::new(), Vec::new());
        plain::run(&path, from, &str::to_owned, &mut out, &mut errors)
    });
    let taken = (0..1000).take_while(|_| typing.write_all(&[0; 1 << 16]).is_ok());
    assert!(taken.count() < 1000);
    drop(typing);
    let error = client.join().unwrap().unwrap_err().to_string();
    assert!(error.contains("longer than 1 MB"), "{error}");
    assert!(hub.next().is_none());
}

#[test]
#[ignore = "run by other tests as a process with a terminal of its own"]
fn child() {
    if let Some(socket) = std::env::var_os("CONSOLE_TEST_SOCKET") {
        super::run(Path::new(&socket), &[]).unwrap();
    }
}

#[test]
fn a_process_in_its_own_window() {
    let hub = hub();
    let Some(window) = Window::empty(80) else {
        return;
    };
    let own = std::env::current_exe().unwrap();
    let Some(mut program) = window.start(hub.path(), own.to_str().unwrap(), &CHILD) else {
        return;
    };
    window.prompt("");
    window.press("abc");
    window.prompt("abc");
    // no shell to go back to, so nothing happens
    window.press("\x1a");
    thread::sleep(Duration::from_millis(100));
    assert!(!window.cooked());
    window.prompt("abc");
    window.press("de");
    window.prompt("abcde");
    window.press("\r");
    job(&hub).done(true);
    window.prompt("");
    hub.close();
    window.see("The app has closed.");
    assert!(program.child.wait().unwrap().success());
}

#[test]
fn put_to_sleep_by_a_shell() {
    let hub = hub();
    let Some(window) = Window::empty(80) else {
        return;
    };
    let Some(_shell) = window.start(hub.path(), "bash", &["--norc", "--noprofile", "-i"]) else {
        return;
    };
    // `setsid` starts without bash as well, but then nothing prompts
    let start = Instant::now();
    while window.last() != "$" {
        if start.elapsed() > Duration::from_secs(5) {
            eprintln!("skipped: no bash here");
            return;
        }
        thread::sleep(Duration::from_millis(3));
    }
    let own = std::env::current_exe().unwrap();
    window.press(&format!("'{}' {}\r", own.display(), CHILD.join(" ")));
    window.prompt("");
    window.press("half a li");
    window.prompt("half a li");
    window.press("\x1a");
    window.until("the shell", |rows| rows.last().unwrap() == "$");
    let mut worst = Duration::ZERO;
    for n in 0..30_000 {
        let start = Instant::now();
        hub.say(Note::new(Kind::Out, format!("line {n}")));
        worst = worst.max(start.elapsed());
    }
    assert!(worst < Duration::from_millis(100), "{worst:?}");
    assert_eq!(window.last(), "$");
    window.press("fg\r");
    window.see("line 29999");
    window.prompt("half a li");
    window.press("ne\r");
    let long = job(&hub);
    assert_eq!(long.line, "half a line");

    // at once, although a line runs; then on in the background
    window.press("\x1a");
    window.until("the shell", |rows| rows.last().unwrap() == "$");
    window.press("bg\r");
    window.until("the shell", |rows| rows.last().unwrap() == "$");
    hub.say(Note::new(Kind::Out, "from behind"));
    window.until("output", |rows| {
        rows.iter().any(|row| row.ends_with("from behind"))
    });
    window.press("echo a$((1 + 1))b\r");
    window.see("a2b");
    long.done(true);
    window.press("fg\r");
    window.prompt("");
    window.press("\x04");
    window.see("The app is still open. Its Console button opens a new console.");
    window.until("the shell", |rows| rows.last().unwrap() == "$");
}
