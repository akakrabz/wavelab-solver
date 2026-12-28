//! Where the sockets are, and who may reach them.

use std::fs::{self, DirBuilder, File, Permissions};
use std::io::{self, ErrorKind, Read};
use std::os::unix::fs::{DirBuilderExt, MetadataExt, PermissionsExt};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant, SystemTime};

use rustix::event::{poll, PollFd, Timespec};
use rustix::fs::{flock, FlockOperation};

use crate::client::App;
use crate::wire::{Lines, Tell, TELL_LIMIT};

const NAME: &str = "wavelab-solver";
/// Before the process number of apps that [`running`] leaves out.
pub const UNLISTED: &str = "batch-";
/// An app that starts does not listen at once.
const STARTING: Duration = Duration::from_secs(5);
/// An app that is stopped does not greet.
const GREETING: Duration = Duration::from_millis(500);

fn user() -> u32 {
    rustix::process::geteuid().as_raw()
}

/// The user's runtime directory if it is safe, then `/tmp`.
fn folders() -> Vec<PathBuf> {
    let runtime = std::env::var_os("XDG_RUNTIME_DIR").map(PathBuf::from);
    let runtime = runtime.filter(|dir| dir.is_absolute() && private(dir).is_ok());
    let shared = Path::new("/tmp").join(format!("{NAME}-{}", user()));
    runtime
        .map(|dir| dir.join(NAME))
        .into_iter()
        .chain([shared])
        .collect()
}

/// A real directory of this user that nobody else can write to.
fn private(dir: &Path) -> io::Result<()> {
    let refuse = |why: &str| {
        Err(io::Error::new(
            ErrorKind::PermissionDenied,
            format!("{} {why}", dir.display()),
        ))
    };
    let meta = fs::symlink_metadata(dir)?;
    if !meta.is_dir() {
        refuse("is not a directory. Remove it and try again.")
    } else if meta.uid() != user() {
        refuse("belongs to another user, so the console will not use it.")
    } else if meta.mode() & 0o022 != 0 {
        refuse("can be changed by other users. Remove it and try again.")
    } else {
        Ok(())
    }
}

fn prepare(dir: &Path) -> io::Result<()> {
    match DirBuilder::new().mode(0o700).create(dir) {
        Err(error) if error.kind() != ErrorKind::AlreadyExists => Err(error),
        _ => private(dir),
    }
}

/// Listen on `PID.sock`, or `PID-1.sock` and so on for further hubs.
pub fn listen(mark: &str) -> io::Result<(UnixListener, PathBuf)> {
    // names are not used again: a missing file tells terminals that the app closed
    static NEXT: Mutex<usize> = Mutex::new(0);
    // held to the end, as a socket between bind and listen looks stale
    let mut next = NEXT.lock().unwrap_or_else(PoisonError::into_inner);
    let mut errors = Vec::new();
    for dir in folders() {
        match prepare(&dir).and_then(|()| listen_in(&dir, mark, &mut next)) {
            Ok(done) => return Ok(done),
            Err(error) => errors.push(error),
        }
    }
    let kind = errors.last().map_or(ErrorKind::Other, io::Error::kind);
    let why: Vec<_> = errors.iter().map(io::Error::to_string).collect();
    Err(io::Error::new(
        kind,
        format!("The console could not open its socket: {}", why.join("; ")),
    ))
}

/// The first number that no other running app of this user has, held while the file is open.
pub fn number() -> Option<(usize, File)> {
    let dir = folders().into_iter().find(|dir| prepare(dir).is_ok())?;
    number_in(&dir)
}

fn number_in(dir: &Path) -> Option<(usize, File)> {
    (1..100).find_map(|n| {
        // a lock goes with its process, however that ends
        let file = File::create(dir.join(format!("{n}.number"))).ok()?;
        flock(&file, FlockOperation::NonBlockingLockExclusive).ok()?;
        Some((n, file))
    })
}

fn listen_in(dir: &Path, mark: &str, next: &mut usize) -> io::Result<(UnixListener, PathBuf)> {
    let pid = std::process::id();
    loop {
        let path = dir.join(match *next {
            0 => format!("{mark}{pid}.sock"),
            more => format!("{mark}{pid}-{more}.sock"),
        });
        if fs::symlink_metadata(&path).is_ok() {
            // a container can have the same process number and still run
            if UnixStream::connect(&path).is_ok() {
                *next += 1;
                continue;
            }
            fs::remove_file(&path)?;
        }
        let listener = UnixListener::bind(&path).map_err(|error| {
            io::Error::new(error.kind(), format!("{}: {error}", path.display()))
        })?;
        fs::set_permissions(&path, Permissions::from_mode(0o600))?;
        *next += 1;
        return Ok((listener, path));
    }
}

/// Apps that answer, newest first; dead sockets are removed.
pub fn running() -> Vec<App> {
    let safe = folders().into_iter().filter(|dir| private(dir).is_ok());
    let mut found: Vec<(SystemTime, App)> = safe.flat_map(|dir| running_in(&dir)).collect();
    found.sort_by(|(a, one), (b, two)| (b, &two.socket).cmp(&(a, &one.socket)));
    found.into_iter().map(|(_, app)| app).collect()
}

fn running_in(dir: &Path) -> Vec<(SystemTime, App)> {
    let entries = fs::read_dir(dir).into_iter().flatten().flatten();
    entries
        .filter_map(|entry| {
            let path = entry.path();
            let (pid, listed) = owner(&path)?;
            let made = entry.metadata().and_then(|meta| meta.modified()).ok()?;
            match greeting(&path) {
                Ok(Some(title)) if listed => {
                    let app = App {
                        socket: path,
                        process: pid,
                        title,
                    };
                    return Some((made, app));
                }
                Err(error) if error.kind() == ErrorKind::ConnectionRefused => {
                    let gone = !Path::new("/proc").join(pid.to_string()).exists();
                    // a crashed app nobody has cleared away, or another program with its number
                    let old = made.elapsed().is_ok_and(|age| age > STARTING);
                    if gone || old {
                        let _ = fs::remove_file(&path);
                    }
                }
                _ => {}
            }
            None
        })
        .collect()
}

/// Process a socket file is named after, and whether others may find it.
fn owner(path: &Path) -> Option<(u32, bool)> {
    let name = path.file_name()?.to_str()?.strip_suffix(".sock")?;
    let bare = name.strip_prefix(UNLISTED).unwrap_or(name);
    let pid = bare.split('-').next()?.parse().ok()?;
    Some((pid, bare == name))
}

/// Does this process listen there?
pub fn is_own(path: &Path) -> bool {
    owner(path).is_some_and(|(pid, _)| pid == std::process::id())
}

/// The app's title, if it greets.
fn greeting(path: &Path) -> io::Result<Option<String>> {
    let mut stream = UnixStream::connect(path)?;
    let end = Instant::now() + GREETING;
    let mut lines = Lines::default();
    let mut bytes = [0; 64 << 10];
    loop {
        let left = end.saturating_duration_since(Instant::now());
        if left.is_zero() || lines.rest().len() > TELL_LIMIT {
            return Ok(None);
        }
        stream.set_read_timeout(Some(left))?;
        match stream.read(&mut bytes) {
            Ok(n @ 1..) => lines.push(&bytes[..n]),
            _ => return Ok(None),
        }
        if let Some(line) = lines.next() {
            return Ok(match serde_json::from_slice(line) {
                Ok(Tell::Hello { title, .. }) => Some(title),
                // another version, but an app
                _ => Some(String::new()),
            });
        }
    }
}

/// Which are ready, or have ended? None are when the time is up.
pub fn wait(fds: &mut [PollFd], timeout: Option<Duration>) -> io::Result<Vec<bool>> {
    let timeout = timeout.and_then(|time| Timespec::try_from(time).ok());
    match poll(fds, timeout.as_ref()) {
        Ok(_) => Ok(fds.iter().map(|fd| !fd.revents().is_empty()).collect()),
        Err(rustix::io::Errno::INTR) => Ok(vec![false; fds.len()]),
        Err(error) => Err(error.into()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("console-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        dir
    }

    #[test]
    fn only_a_private_directory() {
        let dir = scratch("private");
        prepare(&dir).unwrap();
        assert_eq!(fs::metadata(&dir).unwrap().mode() & 0o777, 0o700);
        prepare(&dir).unwrap();

        fs::set_permissions(&dir, Permissions::from_mode(0o770)).unwrap();
        let error = prepare(&dir).unwrap_err();
        assert_eq!(error.kind(), ErrorKind::PermissionDenied);
        assert!(error.to_string().contains("other users"), "{error}");
        fs::set_permissions(&dir, Permissions::from_mode(0o700)).unwrap();

        let link = scratch("link");
        let _ = fs::remove_file(&link);
        std::os::unix::fs::symlink(&dir, &link).unwrap();
        assert!(prepare(&link).is_err());
        fs::remove_file(&link).unwrap();
        fs::remove_dir(&dir).unwrap();
        assert!(prepare(&dir.join("deeper")).is_err());
    }

    #[test]
    fn someone_elses_directory() {
        if user() != 0 {
            assert!(private(Path::new("/"))
                .unwrap_err()
                .to_string()
                .contains("another user"));
            return;
        }
        let dir = scratch("other");
        prepare(&dir).unwrap();
        std::os::unix::fs::chown(&dir, Some(12345), None).unwrap();
        assert!(prepare(&dir)
            .unwrap_err()
            .to_string()
            .contains("another user"));
        fs::remove_dir(&dir).unwrap();
    }

    #[test]
    fn the_first_free_number() {
        let dir = scratch("numbers");
        prepare(&dir).unwrap();
        let first = number_in(&dir).unwrap();
        let second = number_in(&dir).unwrap();
        assert_eq!((first.0, second.0), (1, 2));
        drop(first);
        assert_eq!(number_in(&dir).unwrap().0, 1);
        drop(second);
        // no socket, so no app
        assert!(running_in(&dir).is_empty());
        fs::remove_dir_all(&dir).unwrap();
        assert!(number_in(&dir).is_none());
    }

    #[test]
    fn stale_sockets_go() {
        let dir = scratch("stale");
        prepare(&dir).unwrap();
        let (first, path) = listen_in(&dir, "", &mut 0).unwrap();
        assert_eq!(fs::metadata(&path).unwrap().mode() & 0o777, 0o600);
        // left behind by an earlier process with this number
        drop(first);
        let (second, again) = listen_in(&dir, "", &mut 0).unwrap();
        assert_eq!(again, path);
        let (_third, other) = listen_in(&dir, "", &mut 0).unwrap();
        assert_ne!(other, path);
        let (_fourth, batch) = listen_in(&dir, UNLISTED, &mut 0).unwrap();
        let pid = std::process::id();
        assert_eq!(owner(&batch), Some((pid, false)));
        assert_eq!(owner(&other), Some((pid, true)));

        // larger than any process number
        let dead = ["99999999.sock", "batch-99999999.sock"].map(|name| dir.join(name));
        for path in &dead {
            drop(UnixListener::bind(path).unwrap());
        }
        fs::write(dir.join("notes.txt"), "keep").unwrap();
        drop(second);
        // no live one says hello, and only the dead ones go
        assert!(running_in(&dir).is_empty());
        assert!(!dead.iter().any(|path| path.exists()));
        assert!(batch.exists() && path.exists() && dir.join("notes.txt").exists());
        fs::remove_dir_all(&dir).unwrap();
    }
}
