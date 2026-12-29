//! Other programs: their output in the console while they run.

use std::cell::RefCell;
use std::io::Read;
use std::os::unix::process::CommandExt as _;
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use console::{Hub, Kind, Note};

/// Time to end after being asked, before it is forced.
const PATIENCE: Duration = Duration::from_millis(1500);
/// Longest piece kept of one line, bytes.
const LINE: usize = 64 << 10;

/// Why a program did not do its work.
pub struct Failure {
    /// Its own error code; none if it did not start, crashed or was stopped.
    pub code: Option<i32>,
    pub text: String,
}

impl From<String> for Failure {
    fn from(text: String) -> Self {
        Self { code: None, text }
    }
}

/// Run to the end; what it prints goes to the console, marked with `from`.
///
/// Blocks, so call it on a thread. `stop` ends the program and all it started.
pub fn run(
    hub: &Hub,
    name: &str,
    from: &str,
    mut command: Command,
    stop: &AtomicBool,
) -> Result<(), Failure> {
    let (reader, writer) = std::io::pipe().map_err(|e| format!("{name}: {e}"))?;
    let both = writer.try_clone().map_err(|e| format!("{name}: {e}"))?;
    command
        .stdin(Stdio::null())
        .stdout(writer)
        .stderr(both)
        .process_group(0);
    // SAFETY: prctl is a plain system call, allowed between fork and exec
    unsafe {
        command.pre_exec(|| {
            // it must not outlive the app
            libc::prctl(libc::PR_SET_PDEATHSIG, libc::SIGTERM);
            Ok(())
        });
    }
    let started = command.spawn();
    // our copies of the pipe would keep it open
    drop(command);
    let mut child = started.map_err(|e| format!("{name} could not start: {e}."))?;
    let over = Arc::new(AtomicBool::new(false));
    let told = {
        let (hub, from, over) = (hub.clone(), from.to_owned(), over.clone());
        std::thread::spawn(move || {
            relay(reader, |kind, text| {
                if !over.load(Ordering::Relaxed) {
                    tell(&hub, &from, kind, text);
                }
            });
        })
    };
    let status = wait(&mut child, stop).map_err(|e| format!("{name}: {e}"))?;
    // a grandchild may still hold the pipe
    let end = Instant::now() + Duration::from_secs(1);
    while !told.is_finished() && Instant::now() < end {
        std::thread::sleep(Duration::from_millis(5));
    }
    // and must not speak up later
    over.store(true, Ordering::Relaxed);
    match status {
        Some(s) if s.success() => Ok(()),
        Some(s) => {
            use std::os::unix::process::ExitStatusExt as _;
            let text = match (s.code(), s.signal()) {
                (Some(c), _) => format!("{name} ended with error code {c}."),
                (None, Some(9)) => {
                    format!("{name} was killed, perhaps because memory ran out.")
                }
                (None, n) => format!("{name} crashed (signal {}).", n.unwrap_or(0)),
            };
            Err(Failure {
                code: s.code(),
                text,
            })
        }
        None => Err(format!("{name} was stopped.").into()),
    }
}

fn tell(hub: &Hub, from: &str, kind: Kind, text: String) {
    let starts = |word: &str| {
        let start = text.get(..word.len());
        start.is_some_and(|s| s.eq_ignore_ascii_case(word))
    };
    let kind = match kind {
        Kind::Out if starts("warning:") => Kind::Warn,
        Kind::Out if starts("error:") => Kind::Error,
        other => other,
    };
    hub.say(Note {
        from: from.to_owned(),
        ..Note::new(kind, text)
    });
}

/// Its end, or none if it was stopped.
fn wait(child: &mut Child, stop: &AtomicBool) -> std::io::Result<Option<std::process::ExitStatus>> {
    let group = -(child.id() as i32);
    let mut asked: Option<Instant> = None;
    loop {
        if let Some(status) = child.try_wait()? {
            // SAFETY: signals the group we made; whatever is left of it
            unsafe { libc::kill(group, libc::SIGKILL) };
            return Ok(asked.is_none().then_some(status));
        }
        let signal = match asked {
            None if stop.load(Ordering::Relaxed) => {
                asked = Some(Instant::now());
                Some(libc::SIGTERM)
            }
            Some(t) if t.elapsed() > PATIENCE => Some(libc::SIGKILL),
            _ => None,
        };
        if let Some(s) = signal {
            // SAFETY: as above, and the child is not reaped yet
            unsafe { libc::kill(group, s) };
        }
        std::thread::sleep(Duration::from_millis(20));
    }
}

/// Lines as they come; those ended by a carriage return are progress.
fn relay(mut from: impl Read, mut say: impl FnMut(Kind, String)) {
    let mut line: Vec<u8> = Vec::new();
    let mut buffer = [0; 4096];
    let mut flush = |line: &mut Vec<u8>, kind| {
        let text = String::from_utf8_lossy(line).trim_end().to_owned();
        line.clear();
        if kind == Kind::Out || !text.is_empty() {
            say(kind, text);
        }
    };
    // a carriage return before a line feed is a line's end
    let mut returned = false;
    while let Ok(n) = from.read(&mut buffer) {
        if n == 0 {
            break;
        }
        for &b in &buffer[..n] {
            if std::mem::take(&mut returned) && b != b'\n' {
                flush(&mut line, Kind::Progress);
            }
            match b {
                b'\n' => flush(&mut line, Kind::Out),
                b'\r' => returned = true,
                _ => {
                    line.push(b);
                    if line.len() >= LINE {
                        flush(&mut line, Kind::Out);
                    }
                }
            }
        }
        // show a bar as it moves, not one step late
        if std::mem::take(&mut returned) {
            flush(&mut line, Kind::Progress);
        }
    }
    if !line.is_empty() {
        flush(&mut line, Kind::Out);
    }
}

thread_local! {
    /// What the library behind file windows said while this thread waited for one.
    static FILE_WINDOW: RefCell<Option<Vec<String>>> = const { RefCell::new(None) };
}

/// Nobody closes a window faster than this.
const BLINK: Duration = Duration::from_millis(250);

/// Ask for a file with `ask`; none if the person changed their mind.
///
/// Blocks, so call it on a thread. Where there is no file window, the error is
/// what the system answered first: the library itself only logs that.
pub fn file_window<T>(ask: impl FnOnce() -> Option<T>) -> Result<Option<T>, String> {
    let start = Instant::now();
    FILE_WINDOW.replace(Some(Vec::new()));
    let chosen = ask();
    let said = FILE_WINDOW.take().unwrap_or_default();
    // its last resort, a program named zenity, did not start or ended at once
    let failed = said.iter().any(|s| s.contains("with zenity: "));
    if chosen.is_none() && (failed || start.elapsed() < BLINK) {
        return Err(said.into_iter().next().unwrap_or_default());
    }
    Ok(chosen)
}

/// A line some library logged: is it for [`file_window`]?
pub fn heard(from: &str, text: &str) -> bool {
    FILE_WINDOW.with_borrow_mut(|said| match said {
        Some(said) if from.starts_with("rfd") => {
            said.push(text.to_owned());
            true
        }
        _ => false,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_missing_file_window_is_no_change_of_mind() {
        // as rfd 0.18 logs it
        let log = |text: &str| assert!(heard("rfd::backend::xdg_desktop_portal", text));
        let slow = || std::thread::sleep(BLINK + Duration::from_millis(10));
        let gone = file_window(|| {
            log("SaveFile failed: Some(\"org.freedesktop.DBus.Error.ServiceUnknown\")");
            log("Using zenity fallback");
            slow();
            log("Failed to save file with zenity: No such file or directory (os error 2)");
            None::<()>
        });
        assert!(gone.unwrap_err().contains("ServiceUnknown"));
        // the last resort works, and the person closes it
        let closed = file_window(|| {
            log("Using zenity fallback");
            slow();
            None::<()>
        });
        assert_eq!(closed, Ok(None));
        assert_eq!(file_window(|| Some(1)), Ok(Some(1)));
        assert_eq!(file_window(|| None::<()>), Err(String::new()));
        // nobody asks: the console shows it
        assert!(!heard("rfd", "x"));
        assert_eq!(
            file_window(|| (!heard("winit", "x")).then_some(2)),
            Ok(Some(2))
        );
    }

    fn lines(bytes: &[u8]) -> Vec<(Kind, String)> {
        let mut out = Vec::new();
        relay(bytes, |k, t| out.push((k, t)));
        out
    }

    #[test]
    fn output_becomes_lines_and_progress() {
        let got = lines(b"a\r\n\n10 %\r20 %\rdone\nlast");
        let want = [
            (Kind::Out, "a"),
            (Kind::Out, ""),
            (Kind::Progress, "10 %"),
            (Kind::Progress, "20 %"),
            (Kind::Out, "done"),
            (Kind::Out, "last"),
        ];
        let want: Vec<_> = want.map(|(k, t)| (k, t.to_owned())).into();
        assert_eq!(got, want);
    }

    #[test]
    fn odd_bytes_and_endless_lines_do_no_harm() {
        assert_eq!(lines(&[0xff, b'x', b'\n']).len(), 1);
        let long = vec![b'z'; 3 * LINE];
        assert_eq!(lines(&long).len(), 3);
        assert!(lines(b"").is_empty());
    }
}
