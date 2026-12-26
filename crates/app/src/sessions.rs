//! What was open before, for `restore`: after a load, a quit or a crash.

use std::fs::File;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use toml::{Table, Value};

use crate::desk::at_rest;
use crate::project;

/// Files kept, the oldest go first.
const MOST: usize = 20;
/// Beside the state: the project file it belongs to, and how much of it was not saved there.
const FILE: &str = "file";
const UNSAVED: &str = "unsaved";
/// The running app's copy, in case it crashes.
const OPEN: &str = "open-";

/// A state with where it came from.
#[derive(Clone, Debug, PartialEq)]
pub struct Session {
    pub file: Option<PathBuf>,
    pub unsaved: usize,
    /// As in a project file, without its header.
    pub state: Table,
}

impl Session {
    /// The same but for what moves by itself.
    pub fn like(&self, other: &Self) -> bool {
        self.file == other.file && at_rest(self.state.clone()) == at_rest(other.state.clone())
    }

    fn table(&self) -> Table {
        let mut root = project::header();
        // no name is better than one that is nearly right
        if let Some(f) = self.file.as_ref().and_then(|f| f.to_str()) {
            root.insert(FILE.into(), f.into());
        }
        let unsaved = i64::try_from(self.unsaved).unwrap_or(i64::MAX);
        root.insert(UNSAVED.into(), unsaved.into());
        root.extend(self.state.clone());
        root
    }

    fn read(file: &Path) -> Result<Self, String> {
        let mut state = project::read(file)?;
        project::check(&mut state)?;
        let named = state.remove(FILE);
        let unsaved = state.remove(UNSAVED).and_then(|n| n.as_integer());
        Ok(Self {
            file: named.as_ref().and_then(Value::as_str).map(PathBuf::from),
            unsaved: unsaved.and_then(|n| n.try_into().ok()).unwrap_or(0),
            state,
        })
    }
}

/// What the disk does not have yet, should the app end without a word.
static AT_RISK: Mutex<Option<(Sessions, Session)>> = Mutex::new(None);

/// Set what [`rescue`] writes; none if all is safe.
pub fn at_risk(work: Option<(Sessions, Session)>) {
    *lock(&AT_RISK) = work;
}

/// Runs at every exit, also at those we do not choose: the library that talks to the X server
/// ends the program when that is gone, and a panic ends it too.
pub extern "C" fn rescue() {
    let work = lock(&AT_RISK).take();
    if let Some((dir, session)) = work {
        dir.autosave(&session).ok();
    }
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// A folder of them.
#[derive(Clone, Debug)]
pub struct Sessions {
    dir: PathBuf,
    /// Our copy in case of a crash. We hold a lock on it, which ends with us.
    copy: Arc<Mutex<Option<File>>>,
}

impl Sessions {
    pub fn new(dir: PathBuf) -> Self {
        Self {
            dir,
            copy: Arc::default(),
        }
    }

    /// Newest first, with when they were kept.
    pub fn list(&self) -> Vec<(SystemTime, Session)> {
        let read = |(_, f): (u128, PathBuf)| {
            let when = std::fs::metadata(&f).ok()?.modified().ok()?;
            Some((when, Session::read(&f).ok()?))
        };
        self.files().into_iter().filter_map(read).collect()
    }

    /// Newest first, by the number in the name: clocks are set back at times.
    fn files(&self) -> Vec<(u128, PathBuf)> {
        let all = std::fs::read_dir(&self.dir).into_iter().flatten().flatten();
        let numbered = all.filter_map(|entry| {
            let name = entry.file_name().into_string().ok()?;
            let number = name.strip_suffix(".wavelab")?.split('-').next()?;
            Some((number.parse().ok()?, entry.path()))
        });
        let mut files: Vec<_> = numbered.collect();
        files.sort();
        files.reverse();
        files
    }

    /// A name that is newer than all others.
    fn next(&self, end: &str) -> PathBuf {
        let now = SystemTime::now().duration_since(UNIX_EPOCH);
        let last = self.files().first().map_or(0, |(n, _)| *n);
        let number = now.unwrap_or_default().as_nanos();
        let number = number.max(last.saturating_add(1));
        self.dir.join(format!("{number}-{end}.wavelab"))
    }

    pub fn keep(&self, session: &Session) -> Result<(), String> {
        let new = self.next(&std::process::id().to_string());
        self.write(&new, session, |_| ())?;
        // only now may others go
        let mut old: Vec<(PathBuf, usize)> = Vec::new();
        for (_, f) in self.files().into_iter().filter(|(_, f)| *f != new) {
            match Session::read(&f) {
                Ok(s) if s.like(session) => _ = std::fs::remove_file(f),
                Ok(s) => old.push((f, s.unsaved)),
                Err(_) => old.push((f, 0)),
            }
        }
        while old.len() >= MOST {
            // saved ones are on the disk elsewhere
            let least = old.iter().rposition(|(_, unsaved)| *unsaved == 0);
            let (f, _) = old.remove(least.unwrap_or(old.len() - 1));
            std::fs::remove_file(f).ok();
        }
        Ok(())
    }

    fn own(&self) -> PathBuf {
        self.dir
            .join(format!("{OPEN}{}.wavelab", std::process::id()))
    }

    fn write(
        &self,
        file: &Path,
        session: &Session,
        before: impl FnOnce(&File),
    ) -> Result<File, String> {
        let text = project::text(&session.table())?;
        std::fs::create_dir_all(&self.dir)
            .and_then(|()| project::swap(file, text.as_bytes(), before))
            .map_err(project::reason)
    }

    /// Remember the present state until [`Sessions::forget`].
    pub fn autosave(&self, session: &Session) -> Result<(), String> {
        let mut copy = lock(&self.copy);
        *copy = Some(self.write(&self.own(), session, |f| _ = take(f))?);
        Ok(())
    }

    pub fn forget(&self) -> Result<(), String> {
        let mut copy = lock(&self.copy);
        match std::fs::remove_file(self.own()) {
            Err(e) if self.own().exists() => Err(project::reason(e)),
            _ => {
                *copy = None;
                Ok(())
            }
        }
    }

    /// Did an app end without closing? Tells once; call before the first autosave.
    pub fn crashed(&self) -> bool {
        let all = std::fs::read_dir(&self.dir).into_iter().flatten().flatten();
        let mut left = Vec::new();
        for entry in all {
            let name = entry.file_name().into_string().unwrap_or_default();
            let when = entry.metadata().and_then(|m| m.modified()).ok();
            let pid = name
                .strip_prefix(OPEN)
                .and_then(|n| n.strip_suffix(".wavelab"));
            if pid.is_some_and(|pid| abandoned(&entry.path(), pid)) {
                left.push((when, entry.path()));
            }
            // half a file, from an app that ended while it wrote
            let part = name.starts_with(project::PART) && name.ends_with(project::PART_END);
            let age = when.and_then(|t| t.elapsed().ok());
            if part && age.is_some_and(|t| t > Duration::from_secs(3600)) {
                std::fs::remove_file(entry.path()).ok();
            }
        }
        // the one written last is the newest
        left.sort();
        let mut found = false;
        for (_, file) in left {
            // from now on one like the others
            found |= std::fs::rename(file, self.next("crash")).is_ok();
        }
        found
    }
}

/// Lock a file for this process; the error is [`std::io::ErrorKind::WouldBlock`] if another has it.
fn take(file: &File) -> std::io::Result<()> {
    use std::os::fd::AsRawFd as _;
    // SAFETY: a plain system call on an open file
    match unsafe { libc::flock(file.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) } {
        0 => Ok(()),
        _ => Err(std::io::Error::last_os_error()),
    }
}

/// Is the app gone that wrote this copy?
fn abandoned(copy: &Path, pid: &str) -> bool {
    let file = File::options().read(true).write(true).open(copy);
    match file.and_then(|f| take(&f)) {
        Ok(()) => true,
        Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => false,
        // some network drives have no locks; one with our own number is from an earlier life
        Err(_) => pid == std::process::id().to_string() || !alive(pid),
    }
}

/// Is this process number one of us?
fn alive(pid: &str) -> bool {
    let name = |p: &str| std::fs::read_to_string(format!("/proc/{p}/comm")).ok();
    let Some(name) = name(pid) else { return false };
    // one that ended, but whose parent has not looked yet, has a name and no program
    if std::fs::read_link(format!("/proc/{pid}/exe")).is_err() {
        return false;
    }
    // the second is what an AppImage starts
    ["wavelab-solver", "AppRun"].contains(&name.trim()) || Some(name) == self::own_name()
}

fn own_name() -> Option<String> {
    std::fs::read_to_string("/proc/self/comm").ok()
}

/// `3 minutes ago`
pub fn age(when: SystemTime) -> String {
    let s = when.elapsed().unwrap_or_default().as_secs();
    let (n, unit) = match s {
        0..60 => return "just now".into(),
        60..3600 => (s / 60, "minute"),
        3600..86_400 => (s / 3600, "hour"),
        _ => (s / 86_400, "day"),
    };
    format!("{n} {unit}{} ago", if n == 1 { "" } else { "s" })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    fn scratch(name: &str) -> Sessions {
        let dir = format!("wavelab-sessions-{name}-{}", std::process::id());
        let dir = std::env::temp_dir().join(dir);
        std::fs::remove_dir_all(&dir).ok();
        Sessions::new(dir)
    }

    fn session(z0: i64) -> Session {
        Session {
            file: Some("/a/b.wavelab".into()),
            unsaved: 2,
            state: Table::from_iter([("z0".to_owned(), z0.into())]),
        }
    }

    fn values(s: &Sessions) -> Vec<Session> {
        s.list().into_iter().map(|(_, s)| s).collect()
    }

    #[test]
    fn newest_first_no_twins_and_not_too_many() {
        let s = scratch("list");
        assert!(s.list().is_empty());
        for z in [1, 2, 3, 1] {
            s.keep(&session(z)).unwrap();
        }
        assert_eq!(values(&s), [session(1), session(3), session(2)]);
        // saved ones go before unsaved ones, however new
        for z in 10..40 {
            let saved = Session {
                unsaved: 0,
                ..session(z)
            };
            s.keep(&saved).unwrap();
        }
        let left = values(&s);
        assert_eq!(left.len(), MOST);
        assert_eq!(left[MOST - 3..], [session(1), session(3), session(2)]);
        // rubbish in the folder does no harm
        std::fs::write(s.dir.join("5-x.wavelab"), "= 1").unwrap();
        std::fs::write(s.dir.join("notes.wavelab"), "= 1").unwrap();
        assert_eq!(s.list().len(), MOST);
        // a clock that was wrong
        let ahead = s.dir.join(format!("{}-1.wavelab", u64::MAX));
        project::write(&ahead, &session(77).table()).unwrap();
        s.keep(&session(78)).unwrap();
        assert_eq!(values(&s)[..2], [session(78), session(77)]);
        std::fs::remove_dir_all(&s.dir).unwrap();
    }

    #[test]
    fn a_crash_is_noticed_once() {
        let s = scratch("crash");
        assert!(!s.crashed());
        s.autosave(&session(5)).unwrap();
        assert!(s.list().is_empty());
        // another app that starts now
        let next = Sessions::new(s.dir.clone());
        assert!(!next.crashed(), "the first one still runs");
        s.autosave(&session(5)).unwrap();
        assert!(!next.crashed(), "nor after another copy");
        // the lock ends with its app
        *lock(&s.copy) = None;
        assert!(next.crashed());
        assert!(!s.crashed());
        assert_eq!(values(&s), [session(5)]);
        s.autosave(&session(6)).unwrap();
        s.forget().unwrap();
        s.forget().unwrap();
        assert_eq!(s.list().len(), 1);
        // process 1 lives, but is not one of us
        std::fs::write(s.dir.join("open-1.wavelab"), "").unwrap();
        assert!(s.crashed());
        std::fs::remove_dir_all(&s.dir).unwrap();
    }

    #[test]
    fn two_that_crashed_come_back_in_their_order() {
        let s = scratch("both");
        let two = [Sessions::new(s.dir.clone()), Sessions::new(s.dir.clone())];
        for (i, one) in two.iter().enumerate() {
            one.autosave(&session(i as i64)).unwrap();
            // as if from another process
            let name = s.dir.join(format!("open-{}.wavelab", i + 1));
            std::fs::rename(one.own(), name).unwrap();
            std::thread::sleep(Duration::from_millis(20));
            *lock(&one.copy) = None;
        }
        let half = s
            .dir
            .join(format!("{}1-0{}", project::PART, project::PART_END));
        std::fs::write(&half, "").unwrap();
        assert!(s.crashed());
        assert_eq!(values(&s), [session(1), session(0)]);
        assert!(half.exists(), "somebody may be writing it");
        let old = SystemTime::now() - Duration::from_secs(7200);
        File::options()
            .write(true)
            .open(&half)
            .unwrap()
            .set_modified(old)
            .unwrap();
        assert!(!s.crashed() && !half.exists());
        std::fs::remove_dir_all(&s.dir).unwrap();
    }

    #[test]
    fn work_at_risk_is_written_at_the_end() {
        let s = scratch("risk");
        at_risk(Some((s.clone(), session(8))));
        rescue();
        rescue();
        *lock(&s.copy) = None;
        assert!(s.crashed());
        assert_eq!(values(&s), [session(8)]);
        at_risk(None);
        rescue();
        assert!(!s.crashed());
        std::fs::remove_dir_all(&s.dir).unwrap();
    }

    #[test]
    fn a_failed_write_is_an_error() {
        let s = scratch("file");
        // a plain file where the folder should be
        std::fs::write(&s.dir, "").unwrap();
        assert!(s.keep(&session(1)).is_err() && s.autosave(&session(1)).is_err());
        std::fs::remove_file(&s.dir).unwrap();
        s.keep(&session(1)).unwrap();
        std::fs::remove_dir_all(&s.dir).unwrap();
    }

    #[test]
    fn ages() {
        let ago = |s| age(SystemTime::now() - Duration::from_secs(s));
        assert_eq!(ago(3), "just now");
        assert_eq!(ago(61), "1 minute ago");
        assert_eq!(ago(7300), "2 hours ago");
        assert_eq!(ago(200_000), "2 days ago");
    }
}
