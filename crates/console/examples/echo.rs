//! An app without a window, to try the console by hand.
//!
//! `cargo run -p console --example echo` runs it on this terminal. From others:
//! `echo console` connects, `echo send "wait 1" save` runs lines, `echo running` lists.

use std::path::PathBuf;
use std::process::ExitCode;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::thread;
use std::time::Duration;

use console::{client, words, Arg, Command, Hub, Job, Kind, Note, Table};

const fn command(name: &'static str, usage: &'static str, about: &'static str) -> Command {
    Command {
        name,
        aliases: &[],
        group: "Console",
        usage,
        about,
        more: "",
        args: &[],
    }
}

const TABLE: Table = Table {
    commands: &[
        Command {
            group: "Files",
            aliases: &["open"],
            more: "Examples:\n  load line.s2p\n  load \"my designs/filter.toml\"",
            args: &[Arg::File(&[".s2p", ".toml"])],
            ..command("load", "load FILE", "Open a design or a measured file")
        },
        Command {
            group: "Files",
            args: &[Arg::File(&[])],
            ..command("save", "save [FILE]", "Save the design")
        },
        Command {
            group: "Design",
            args: &[Arg::List("values"), Arg::Free("VALUE")],
            ..command(
                "set",
                "set NAME VALUE",
                "Change a value, such as `set line.z0 75`",
            )
        },
        Command {
            group: "Simulation",
            ..command(
                "solve",
                "solve",
                "Pretend to run Palace; its output comes as it would",
            )
        },
        Command {
            group: "Simulation",
            args: &[Arg::One(&["1", "5", "60"])],
            ..command(
                "wait",
                "wait [SECONDS]",
                "Take 5 seconds, or as long as you say; Ctrl+C stops it",
            )
        },
        Command {
            group: "Simulation",
            ..command("button", "button", "Press a button that runs `wait 2`")
        },
        Command {
            aliases: &["?"],
            args: &[Arg::List("commands")],
            ..command("help", "help [NAME]", "List the commands, or explain one")
        },
        command("history", "history [COUNT]", "Show the lines typed before"),
        command("clear", "clear", "Empty the console"),
        command("crash", "crash", "End without a goodbye"),
        Command {
            aliases: &["exit"],
            ..command("quit", "quit", "Close the app")
        },
    ],
};

/// Seconds of pretended work; false if stopped.
fn work(hub: &Hub, stop: &AtomicBool, what: &str, seconds: f64, from: &str) -> bool {
    let steps = (seconds * 20.0).max(1.0) as usize;
    for step in 1..=steps {
        thread::sleep(Duration::from_millis(50));
        if stop.load(Ordering::Relaxed) {
            hub.say(Note::new(Kind::Warn, format!("{what} stopped.")));
            return false;
        }
        let percent = 100 * step / steps;
        hub.say(Note::new(Kind::Progress, format!("{what} {percent} %")));
        if !from.is_empty() && step % 10 == 0 {
            let text = format!(
                "\x1b[32m  {:3} KSP Residual norm {:.6e}\x1b[0m",
                step / 10,
                0.1_f64.powi(step as i32 / 10)
            );
            hub.say(Note {
                from: from.into(),
                ..Note::new(Kind::Out, text)
            });
        }
    }
    hub.say(Note::new(Kind::Good, format!("{what} done.")));
    true
}

/// Run one line; false ends the app.
fn answer(hub: &Hub, job: Job, stop: &Arc<AtomicBool>) -> bool {
    let words = words::split(&job.line);
    let found = words.and_then(|words| match words.split_first() {
        Some((name, rest)) => Ok(Some((TABLE.find(name)?.name, rest.to_vec()))),
        None => Ok(None),
    });
    let (name, rest) = match found {
        Ok(Some(found)) => found,
        Ok(None) => {
            job.done(true);
            return true;
        }
        Err(error) => {
            hub.say(Note::new(Kind::Error, error));
            job.done(false);
            return true;
        }
    };
    let first = rest.first().map(String::as_str);
    let result = match name {
        "help" => TABLE.help(first).map(|text| Note::new(Kind::Out, text)),
        "load" | "save" => match first.map(PathBuf::from) {
            Some(path) if name == "load" => std::fs::metadata(&path)
                .map(|meta| {
                    Note::new(
                        Kind::Good,
                        format!("Opened {}, {} bytes.", path.display(), meta.len()),
                    )
                })
                .map_err(|error| format!("Could not open {}: {error}", path.display())),
            None if name == "load" => Err("`load` needs a file, such as `load line.s2p`.".into()),
            _ => Ok(Note::new(Kind::Good, "Saved.")),
        },
        "set" if rest.len() == 2 => Ok(Note::new(Kind::Out, format!("{} = {}", rest[0], rest[1]))),
        "set" => Err("`set` needs a name and a value, such as `set line.z0 75`.".into()),
        "wait" | "solve" => {
            let seconds = first.and_then(|text| text.parse().ok()).unwrap_or(5.0);
            let (hub, stop) = (hub.clone(), stop.clone());
            stop.store(false, Ordering::Relaxed);
            thread::spawn(move || {
                let ok = if name == "solve" {
                    work(&hub, &stop, "Solving", seconds, "palace")
                } else {
                    work(&hub, &stop, "Waiting", seconds, "")
                };
                job.done(ok);
            });
            return true;
        }
        "button" => {
            hub.push("wait 2");
            job.done(true);
            return true;
        }
        "clear" => {
            hub.clear();
            job.done(true);
            return true;
        }
        "crash" => std::process::abort(),
        _ => {
            job.done(true);
            return name != "quit";
        }
    };
    let ok = result.is_ok();
    hub.say(result.unwrap_or_else(|error| Note::new(Kind::Error, error)));
    job.done(ok);
    true
}

fn app() -> std::io::Result<()> {
    let hub = Hub::open("Echo app 0.1.0", TABLE, || {})?;
    let parts = ["z0", "length", "er", "loss"];
    let names = ["line", "stub", "via", "trace"];
    let values = names
        .iter()
        .flat_map(|name| parts.iter().map(move |part| format!("{name}.{part}")));
    hub.set_words("values", values.collect());
    let names = TABLE.commands.iter().map(|command| command.name.to_owned());
    hub.set_words("commands", names.collect());
    let path = hub.path().to_owned();
    let console = thread::spawn(move || client::run(&path));
    let stop = Arc::new(AtomicBool::new(false));
    // the window's frames
    'frames: loop {
        if hub.take_stop() {
            stop.store(true, Ordering::Relaxed);
        }
        while let Some(job) = hub.next() {
            if !answer(&hub, job, &stop) {
                break 'frames;
            }
        }
        thread::sleep(Duration::from_millis(16));
    }
    hub.close();
    console.join().unwrap_or(Ok(()))
}

fn main() -> ExitCode {
    let mut words = std::env::args().skip(1);
    let first = words.next();
    let newest = || {
        let none = || std::io::Error::other("No app is running.");
        let newest = client::running().into_iter().next();
        newest.map(|app| app.socket).ok_or_else(none)
    };
    let result = match first.as_deref() {
        None => app().map(|()| true),
        Some("running") => {
            for app in client::running() {
                println!("{} {}", app.socket.display(), app.title);
            }
            Ok(true)
        }
        Some("console") => words
            .next()
            .map_or_else(newest, |path| Ok(PathBuf::from(path)))
            .and_then(|path| client::run(&path))
            .map(|()| true),
        Some("send") => {
            let lines: Vec<String> = words.collect();
            newest().and_then(|path| client::send(&path, &lines))
        }
        Some(other) => Err(std::io::Error::other(format!(
            "There is no way to `{other}`."
        ))),
    };
    match result {
        Ok(true) => ExitCode::SUCCESS,
        Ok(false) => ExitCode::FAILURE,
        Err(error) => {
            eprintln!("{error}");
            ExitCode::FAILURE
        }
    }
}
