//! A real hub with raw sockets for terminals.

use std::collections::HashMap;
use std::fs;
use std::io::{BufRead, BufReader, Write};
use std::os::unix::net::UnixStream;
use std::path::Path;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};

use console::wire::{Ask, Tell};
use console::{client, Arg, Command, Hub, Job, Kind, Load, Note, Table};

const TABLE: Table = Table {
    commands: &[Command {
        name: "set",
        aliases: &[],
        group: "Design",
        usage: "set NAME VALUE",
        about: "Change a value",
        more: "",
        args: &[Arg::List("values"), Arg::Free("VALUE")],
    }],
};

fn hub() -> Hub {
    Hub::open("Test 1", TABLE, || {}).unwrap()
}

fn out(text: impl Into<String>) -> Note {
    Note::new(Kind::Out, text)
}

struct Terminal {
    stream: UnixStream,
    lines: BufReader<UnixStream>,
}

impl Terminal {
    fn silent(path: &Path) -> Self {
        let stream = UnixStream::connect(path).unwrap();
        stream
            .set_read_timeout(Some(Duration::from_secs(10)))
            .unwrap();
        let lines = BufReader::new(stream.try_clone().unwrap());
        Self { stream, lines }
    }

    /// Connected, greeting read.
    fn new(path: &Path) -> Self {
        let mut terminal = Self::silent(path);
        assert!(matches!(terminal.next(), Some(Tell::Hello { .. })));
        terminal
    }

    fn ask(&mut self, ask: &Ask) {
        let line = serde_json::to_string(ask).unwrap() + "\n";
        self.stream.write_all(line.as_bytes()).unwrap();
    }

    fn run(&mut self, line: &str) {
        self.ask(&Ask::Run { line: line.into() });
    }

    /// None at the end. How things stand can come at any time, and is left out.
    fn next(&mut self) -> Option<Tell> {
        loop {
            match self.any() {
                Some(Tell::State { .. }) => {}
                other => return other,
            }
        }
    }

    fn any(&mut self) -> Option<Tell> {
        let mut line = String::new();
        match self.lines.read_line(&mut line) {
            Ok(0) => None,
            Ok(_) => Some(serde_json::from_str(&line).unwrap()),
            Err(error) if error.kind() == std::io::ErrorKind::ConnectionReset => None,
            Err(error) => panic!("{error}"),
        }
    }

    /// Wait until things stand like this: open tab, running commands, load.
    fn state(&mut self, like: impl Fn(&str, &[String], Option<f32>) -> bool) {
        loop {
            if let Some(Tell::State {
                place,
                running,
                load,
            }) = self.any()
            {
                let lines: Vec<String> = running.into_iter().map(|job| job.line).collect();
                if like(&place, &lines, load.map(|load| load.cpu)) {
                    return;
                }
            }
        }
    }

    fn note(&mut self) -> Note {
        match self.next() {
            Some(Tell::Note(note)) => note,
            other => panic!("{other:?}"),
        }
    }
}

fn until<T>(what: &str, mut find: impl FnMut() -> Option<T>) -> T {
    let start = Instant::now();
    loop {
        if let Some(found) = find() {
            return found;
        }
        assert!(
            start.elapsed() < Duration::from_secs(10),
            "waiting for {what}"
        );
        thread::sleep(Duration::from_millis(2));
    }
}

fn job(hub: &Hub) -> Job {
    until("a line", || hub.next())
}

/// The running commands, and the load, as every terminal hears of them.
#[test]
fn how_things_stand() {
    let hub = hub();
    hub.set_open("line");
    let mut early = Terminal::new(hub.path());
    early.state(|place, lines, _| place == "line" && lines.is_empty());
    hub.push("solve");
    let solve = job(&hub);
    early.state(|_, lines, _| lines == ["solve"]);
    hub.set_meter(|| Load {
        cpu: 12.5,
        ..Load::default()
    });
    early.state(|_, lines, load| lines == ["solve"] && load == Some(12.5));
    thread::sleep(Duration::from_millis(2100));
    // one that comes later knows how long it has run
    let mut late = Terminal::new(hub.path());
    let Some(Tell::State { running, .. }) = late.any() else {
        panic!("no state");
    };
    assert!((2.0..5.0).contains(&running[0].seconds), "{running:?}");
    solve.done(true);
    let Some(Tell::Ended { line, seconds, ok }) = late.next() else {
        panic!("no end");
    };
    assert!(line == "solve" && seconds > 2.0 && ok);
    early.state(|_, lines, _| lines.is_empty());
    // a short one goes without a word
    hub.push("save");
    job(&hub).done(true);
    hub.say(out("end"));
    assert!(matches!(late.next(), Some(Tell::Note(note)) if note.kind == Kind::Echo));
    assert_eq!(late.note(), out("end"));
}

#[test]
fn a_line_goes_round() {
    let woken = Arc::new(AtomicUsize::new(0));
    let count = woken.clone();
    let hub = Hub::open("Test 1", TABLE, move || {
        count.fetch_add(1, Ordering::SeqCst);
    })
    .unwrap();
    hub.say(out("before"));
    let mut one = Terminal::silent(hub.path());
    let hello = one.next().unwrap();
    let log = vec![out("before")];
    let app = "Test 1".to_owned();
    let title = String::new();
    let number = hub.number();
    let greeting = Tell::Hello {
        app,
        number,
        title,
        log,
    };
    assert_eq!(hello, greeting);
    let mut two = Terminal::new(hub.path());
    assert_eq!(hub.terminals(), 2);

    one.run("set a 1");
    let first = job(&hub);
    assert_eq!(first.line, "set a 1");
    until("the wake", || {
        (woken.load(Ordering::SeqCst) == 1).then_some(())
    });
    hub.say(out("a is 1"));
    first.done(true);
    assert_eq!(one.note(), out("a is 1"));
    assert_eq!(one.next(), Some(Tell::Done { ok: true }));
    assert_eq!(two.note(), Note::new(Kind::Echo, "set a 1"));
    assert_eq!(two.note(), out("a is 1"));

    // buttons, in order, shown everywhere
    hub.push("one");
    hub.push("  ");
    hub.push("two");
    let lines: Vec<String> = std::iter::from_fn(|| hub.next())
        .map(|job| job.line.clone())
        .collect();
    assert_eq!(lines, ["one", "two"]);
    for terminal in [&mut one, &mut two] {
        assert_eq!(terminal.note(), Note::new(Kind::Echo, "one"));
        assert_eq!(terminal.note(), Note::new(Kind::Echo, "two"));
    }
    // once for each, and not for the blank one
    assert_eq!(woken.load(Ordering::SeqCst), 3);

    // dropped without a word
    two.run("bad");
    drop(job(&hub));
    assert_eq!(two.note().text, "This was not finished: bad");
    assert_eq!(two.next(), Some(Tell::Done { ok: false }));
    let kinds: Vec<_> = hub.log().iter().map(|note| note.kind).collect();
    use Kind::{Echo, Out};
    assert_eq!(kinds, [Out, Echo, Out, Echo, Echo, Echo]);
}

#[test]
fn stop_reaches_the_right_job() {
    let hub = hub();
    let mut one = Terminal::new(hub.path());
    let mut two = Terminal::new(hub.path());
    // nothing runs
    one.ask(&Ask::Stop);
    one.run("bench");
    let long = job(&hub);

    // two waits behind the long job: its own line goes, the job stays
    two.run("save");
    two.ask(&Ask::Stop);
    assert_eq!(two.note(), Note::new(Kind::Echo, "bench"));
    assert!(two.note().text.starts_with("Cancelled"));
    assert_eq!(two.next(), Some(Tell::Done { ok: false }));
    assert!(hub.next().is_none() && !long.stopped());

    // one has a job of its own, so that of a button goes on
    hub.push("solve");
    let button = hub.next().unwrap();
    one.ask(&Ask::Stop);
    until("the wish", || long.stopped().then_some(()));
    assert!(!button.stopped());
    two.ask(&Ask::Stop);
    until("the wish", || button.stopped().then_some(()));
}

#[test]
fn a_terminal_that_leaves_its_job() {
    let woken = Arc::new(AtomicUsize::new(0));
    let count = woken.clone();
    let wake = move || {
        count.fetch_add(1, Ordering::SeqCst);
    };
    let hub = Hub::open("Test 1", TABLE, wake).unwrap();
    let mut one = Terminal::new(hub.path());
    let mut two = Terminal::new(hub.path());
    one.run("usage live");
    let live = job(&hub);
    two.run("bench");
    let bench = job(&hub);
    assert!(!live.deserted() && !bench.deserted());
    let before = until("both", || {
        let count = woken.load(Ordering::SeqCst);
        (count == 2).then_some(count)
    });
    drop(one);
    until("the wake", || {
        (woken.load(Ordering::SeqCst) > before).then_some(())
    });
    assert!(live.deserted() && !bench.deserted() && !live.stopped());

    // one without a job hears what there is, and stops nothing
    let mut three = Terminal::new(hub.path());
    three.ask(&Ask::Stop);
    let text = "`usage live` and `bench` are running. Type `stop` to end them.";
    assert_eq!(three.note(), out(text));
    live.done(true);
    three.ask(&Ask::Stop);
    let text = "`bench` is running. Type `stop` to end it.";
    assert_eq!(three.note(), out(text));
    assert!(!bench.stopped());
    bench.done(true);
    // a button's has no terminal to lose
    hub.push("solve");
    assert!(!hub.next().unwrap().deserted());
}

#[test]
fn completion_without_the_window() {
    let hub = hub();
    hub.set_words("values", vec!["line.z0".into(), "speed".into()]);
    let mut terminal = Terminal::new(hub.path());
    terminal.ask(&Ask::Complete {
        line: "set li".into(),
        at: 6,
    });
    let words = vec!["line.z0".to_owned()];
    assert_eq!(terminal.next(), Some(Tell::Words { start: 4, words }));
    // the short name of what is open, and what the setting may be
    let values = ["short", "open", "custom"].map(str::to_owned).to_vec();
    hub.set_values(HashMap::from([("line.load".to_owned(), values)]));
    let mut offered = |line: &str| {
        let (line, at) = (line.to_owned(), line.len());
        terminal.ask(&Ask::Complete { line, at });
        match terminal.next() {
            Some(Tell::Words { words, .. }) => words,
            other => panic!("{other:?}"),
        }
    };
    let none: [&str; 0] = [];
    assert_eq!(offered("set z"), none);
    assert_eq!(offered("set load s"), none);
    assert_eq!(offered("set line.load s"), ["short"]);
    hub.set_open("line");
    assert_eq!(offered("set z"), ["z0"]);
    assert_eq!(offered("set line.z"), ["line.z0"]);
    assert_eq!(offered("set Load o"), ["open"]);
    assert_eq!(offered("set load ").len(), 3);
    hub.set_open("ant");
    assert_eq!(offered("set z"), none);
    terminal.ask(&Ask::Complete {
        line: "é".into(),
        at: 1,
    });
    assert_eq!(
        terminal.next(),
        Some(Tell::Words {
            start: 2,
            words: vec![]
        })
    );
}

#[test]
fn a_reader_that_sleeps() {
    let hub = hub();
    let mut asleep = Terminal::silent(hub.path());
    until("the terminal", || (hub.terminals() == 1).then_some(()));
    asleep.run("bench");
    let long = job(&hub);
    let mut awake = Terminal::new(hub.path());
    let total = 60_000;
    let reader = thread::spawn(move || {
        let mut last = String::new();
        while last != format!("line {}", total - 1) {
            last = awake.note().text;
        }
    });
    let mut worst = Duration::ZERO;
    for n in 0..total {
        let start = Instant::now();
        hub.say(out(format!("line {n}")));
        worst = worst.max(start.elapsed());
        if n % 1000 == 0 {
            thread::sleep(Duration::from_millis(1));
        }
    }
    // a frame at the very most, on a busy machine
    assert!(worst < Duration::from_millis(100), "{worst:?}");
    reader.join().unwrap();
    long.done(true);

    // it wakes up: the oldest, a remark about the gap, and the newest in order
    assert!(matches!(asleep.next(), Some(Tell::Hello { .. })));
    let mut next = 0;
    let mut skipped = 0;
    loop {
        match asleep.next().unwrap() {
            Tell::Note(note) if note.kind == Kind::Warn => {
                assert!(note.text.contains("lines left out here"), "{}", note.text);
                let count = note.text.split(' ').next().unwrap();
                skipped += count.parse::<usize>().unwrap();
                next += count.parse::<usize>().unwrap();
            }
            Tell::Note(note) => {
                assert_eq!(note.text, format!("line {next}"));
                next += 1;
            }
            Tell::Done { ok } => {
                assert!(ok);
                break;
            }
            other => panic!("{other:?}"),
        }
    }
    assert_eq!(next, total);
    assert!(skipped > 10_000, "{skipped}");
}

#[test]
fn closing_with_a_sleeping_reader() {
    let hub = hub();
    let asleep = Terminal::silent(hub.path());
    until("the terminal", || (hub.terminals() == 1).then_some(()));
    for _ in 0..100 {
        hub.say(out("x".repeat(100_000)));
    }
    let start = Instant::now();
    hub.close();
    assert!(start.elapsed() < Duration::from_secs(2));
    assert!(!hub.path().exists());
    drop(asleep);
}

#[test]
fn many_threads_keep_their_order() {
    let hub = hub();
    let mut terminal = Terminal::new(hub.path());
    let threads: Vec<_> = (0..8)
        .map(|name| {
            let hub = hub.clone();
            thread::spawn(move || {
                for n in 0..500 {
                    hub.say(Note {
                        from: name.to_string(),
                        ..out(n.to_string())
                    });
                }
            })
        })
        .collect();
    let mut next = [0; 8];
    for _ in 0..8 * 500 {
        let note = terminal.note();
        let from: usize = note.from.parse().unwrap();
        assert_eq!(note.text, next[from].to_string());
        next[from] += 1;
    }
    for thread in threads {
        thread.join().unwrap();
    }
}

#[test]
fn rubbish_costs_only_that_terminal() {
    let hub = hub();
    let mut good = Terminal::new(hub.path());
    for rubbish in [
        b"hello\n".to_vec(),
        b"{\"run\":{}}\n".to_vec(),
        vec![0xff; 100].into_iter().chain(*b"\n").collect(),
        "[".repeat(100_000)
            .into_bytes()
            .into_iter()
            .chain(*b"\n")
            .collect(),
        // never ends
        vec![b'x'; 3 << 20],
        [
            b"{\"run\":{\"line\":\"",
            vec![b'x'; 2 << 20].as_slice(),
            b"\"}}\n",
        ]
        .concat(),
    ] {
        let mut bad = Terminal::new(hub.path());
        // it may hang up before all is sent
        let _ = bad.stream.write_all(&rubbish);
        while let Some(tell) = bad.next() {
            let told = matches!(&tell, Tell::Note(note) if note.kind == Kind::Error);
            assert!(told || tell == Tell::Bye, "{tell:?}");
        }
    }
    until("the good one", || (hub.terminals() == 1).then_some(()));
    // split and joined messages are fine
    let ask = b"{\"run\":{\"line\":\"set a 1\"}}\n{\"run\":{\"line\":\"set b 2\"}}\n";
    for piece in ask.chunks(7) {
        good.stream.write_all(piece).unwrap();
        thread::sleep(Duration::from_millis(1));
    }
    for line in ["set a 1", "set b 2"] {
        let job = job(&hub);
        assert_eq!(job.line, line);
        job.done(true);
        assert_eq!(good.next(), Some(Tell::Done { ok: true }));
    }
}

#[test]
fn the_log_is_short() {
    let hub = hub();
    for n in 0..5010 {
        hub.say(out(n.to_string()));
    }
    let log = hub.log();
    assert_eq!((log.len(), log[0].text.as_str()), (5000, "10"));
    for percent in 0..100 {
        hub.say(Note::new(Kind::Progress, percent.to_string()));
        if percent % 10 == 0 {
            hub.say(out("between"));
        }
    }
    let log = hub.log();
    let progress = log.iter().filter(|note| note.kind == Kind::Progress);
    assert_eq!(progress.count(), 1);
    assert_eq!(log.last().unwrap().text, "99");
    // whatever other jobs say meanwhile
    for (n, kind) in [Kind::Echo, Kind::Good, Kind::Error]
        .into_iter()
        .enumerate()
    {
        hub.say(Note::new(kind, "other"));
        hub.say(Note::new(Kind::Progress, n.to_string()));
    }
    let log = hub.log();
    let last: Vec<_> = log[log.len() - 5..].iter().map(|note| &note.text).collect();
    assert_eq!(last, ["between", "other", "other", "other", "2"]);

    let Some(Tell::Hello { log, .. }) = Terminal::silent(hub.path()).next() else {
        panic!("no greeting");
    };
    assert_eq!(log.len(), 200);
}

#[test]
fn new_terminals_do_not_get_what_was_cleared() {
    let hub = hub();
    let greeted = |hub: &Hub| -> Vec<String> {
        match Terminal::silent(hub.path()).next() {
            Some(Tell::Hello { log, .. }) => log.into_iter().map(|note| note.text).collect(),
            other => panic!("{other:?}"),
        }
    };
    let say = |kind, text: &str| hub.say(Note::new(kind, text));
    let none: [String; 0] = [];
    say(Kind::Out, "old");
    say(Kind::Progress, "1 %");
    assert_eq!(greeted(&hub), ["old", "1 %"]);
    hub.clear();
    assert_eq!(greeted(&hub), none);
    // progress takes the place of a line from before
    say(Kind::Progress, "2 %");
    assert_eq!(greeted(&hub), ["2 %"]);
    say(Kind::Out, "new");
    say(Kind::Progress, "3 %");
    say(Kind::Progress, "4 %");
    assert_eq!(greeted(&hub), ["new", "4 %"]);
    // the log keeps everything
    let log: Vec<_> = hub.log().into_iter().map(|note| note.text).collect();
    assert_eq!(log, ["old", "new", "4 %"]);
    for n in 0..6000 {
        say(Kind::Out, &n.to_string());
    }
    hub.clear();
    hub.clear();
    assert_eq!(greeted(&hub), none);
    assert_eq!(hub.log().len(), 5000);
    say(Kind::Out, "last");
    assert_eq!(greeted(&hub), ["last"]);
}

#[test]
fn titles_reach_every_terminal() {
    let hub = hub();
    let mut before = Terminal::new(hub.path());
    hub.set_title("filter");
    hub.set_title("filter");
    hub.set_title("line");
    for title in ["filter", "line"].map(str::to_owned) {
        assert_eq!(before.next(), Some(Tell::Title { title }));
    }
    let hello = Terminal::silent(hub.path()).next();
    assert!(matches!(hello, Some(Tell::Hello { title, .. }) if title == "line"));
}

#[test]
fn the_socket_goes_with_the_last_clone() {
    let first = hub();
    let path = first.path().to_owned();
    let listed = |path: &Path| client::running().iter().any(|app| app.socket == path);
    assert!(listed(&path));
    let clone = first.clone();
    drop(first);
    assert!(path.exists());
    let mut terminal = Terminal::new(&path);
    terminal.run("set a 1");
    let running = job(&clone);
    drop(clone);
    assert!(!path.exists());
    let failed = "The app closed before this was finished: set a 1";
    assert_eq!(terminal.note(), Note::new(Kind::Error, failed));
    assert_eq!(terminal.next(), Some(Tell::Done { ok: false }));
    assert_eq!(terminal.next(), Some(Tell::Bye));
    assert_eq!(terminal.next(), None);
    assert!(!listed(&path));
    // the app is slower than its hub
    running.done(true);

    let hub = hub();
    hub.close();
    hub.close();
    hub.say(out("still in the log"));
    hub.push("nobody");
    assert_eq!(hub.log().len(), 1);
    assert_eq!(hub.terminals(), 0);
}

#[test]
fn closing_answers_what_is_left() {
    let hub = hub();
    let mut quits = Terminal::new(hub.path());
    let mut runs = Terminal::new(hub.path());
    let mut waits = Terminal::new(hub.path());
    runs.run("bench");
    let long = job(&hub);
    quits.run("quit");
    job(&hub).done(true);
    hub.push("a button's");
    waits.run("save x");
    // Tab is answered in order, so the line has arrived
    waits.ask(&Ask::Complete {
        line: "s".into(),
        at: 1,
    });
    while !matches!(waits.next(), Some(Tell::Words { .. })) {}
    hub.close();
    long.done(true);
    assert!(hub.next().is_none());

    let last = |terminal: &mut Terminal| -> Vec<Tell> {
        let all: Vec<Tell> = std::iter::from_fn(|| terminal.next()).collect();
        let echo = |tell: &Tell| matches!(tell, Tell::Note(note) if note.kind == Kind::Echo);
        all.into_iter().filter(|tell| !echo(tell)).collect()
    };
    let failed = |text: &str| {
        let note = Note::new(Kind::Error, text);
        vec![Tell::Note(note), Tell::Done { ok: false }, Tell::Bye]
    };
    assert_eq!(last(&mut quits), [Tell::Done { ok: true }, Tell::Bye]);
    let text = "The app closed before this was finished: bench";
    assert_eq!(last(&mut runs), failed(text));
    let text = "The app closed before this was started: save x";
    assert_eq!(last(&mut waits), failed(text));
}

#[test]
fn newest_first() {
    let old = hub();
    thread::sleep(Duration::from_millis(20));
    let new = hub();
    let found = client::running();
    let place = |hub: &Hub| {
        let own = |app: &client::App| app.socket == hub.path();
        found.iter().position(own).unwrap()
    };
    assert!(place(&new) < place(&old));
}

#[test]
fn sending() {
    let hub = hub();
    let path = hub.path().to_owned();
    let lines = ["set a 1", "bad", "never"].map(str::to_owned);
    let sender = thread::spawn(move || client::send(&path, &lines).unwrap());
    let first = job(&hub);
    hub.say(out("a is 1"));
    first.done(true);
    job(&hub).done(false);
    assert!(!sender.join().unwrap());
    assert!(hub.next().is_none());
    let missing = Path::new("/tmp/no such socket");
    assert!(fs::symlink_metadata(missing).is_err());
    assert!(client::send(missing, &[]).is_err());
}
