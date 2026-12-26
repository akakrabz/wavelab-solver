//! Lines typed before, kept in a file.

use std::fs::{self, DirBuilder, OpenOptions};
use std::io::{self, Write};
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt};
use std::path::{Path, PathBuf};

/// Lines kept.
const MOST: usize = 3000;

#[derive(Default)]
pub struct History {
    pub lines: Vec<String>,
    /// None: not kept.
    file: Option<PathBuf>,
}

/// `$XDG_STATE_HOME/wavelab-solver/history`
pub fn place() -> Option<PathBuf> {
    let absolute = |name| {
        let dir = std::env::var_os(name).map(PathBuf::from);
        dir.filter(|dir| dir.is_absolute())
    };
    let state = absolute("XDG_STATE_HOME")
        .or_else(|| absolute("HOME").map(|home| home.join(".local/state")))?;
    Some(state.join("wavelab-solver/history"))
}

impl History {
    pub fn open(file: Option<PathBuf>) -> Self {
        let bytes = file.as_ref().and_then(|file| fs::read(file).ok());
        let text = String::from_utf8_lossy(&bytes.unwrap_or_default()).into_owned();
        let mut lines: Vec<String> = text
            .lines()
            .filter(|line| !line.trim().is_empty() && !line.contains(char::is_control))
            .map(str::to_owned)
            .collect();
        lines.dedup();
        if lines.len() > MOST {
            lines.drain(..lines.len() - MOST);
            if let Some(file) = &file {
                // only costs space if it fails
                let _ = shorten(file, &lines);
            }
        }
        Self { lines, file }
    }

    /// Add a line unless it repeats the last one; the error is about the file.
    pub fn add(&mut self, line: &str) -> io::Result<()> {
        if line.trim().is_empty() || self.lines.last().is_some_and(|last| last == line) {
            return Ok(());
        }
        self.lines.push(line.to_owned());
        let Some(file) = &self.file else {
            return Ok(());
        };
        let added = append(file, line);
        if added.is_err() {
            self.file = None;
        }
        added
    }
}

fn options() -> OpenOptions {
    let mut options = OpenOptions::new();
    options.create(true).mode(0o600);
    options
}

fn append(file: &Path, line: &str) -> io::Result<()> {
    if let Some(dir) = file.parent() {
        DirBuilder::new().recursive(true).mode(0o700).create(dir)?;
    }
    // one write, so that two consoles do not mix their lines
    let mut file = options().append(true).open(file)?;
    file.write_all(format!("{line}\n").as_bytes())
}

fn shorten(file: &Path, lines: &[String]) -> io::Result<()> {
    let new = file.with_extension(std::process::id().to_string());
    let mut out = options().write(true).truncate(true).open(&new)?;
    out.write_all((lines.join("\n") + "\n").as_bytes())?;
    fs::rename(&new, file)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn kept_and_shortened() {
        let dir = std::env::temp_dir().join(format!("console-history-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let file = dir.join("deep/history");
        let mut history = History::open(Some(file.clone()));
        for line in ["load a", "load a", " ", "save", "load a"] {
            history.add(line).unwrap();
        }
        assert_eq!(history.lines, ["load a", "save", "load a"]);
        assert_eq!(fs::read_to_string(&file).unwrap(), "load a\nsave\nload a\n");

        let long: String = (0..MOST + 10).map(|n| format!("set x {n}\n")).collect();
        fs::write(&file, long + "bad \x1b[2J\n\n").unwrap();
        let history = History::open(Some(file.clone()));
        assert_eq!(history.lines.len(), MOST);
        assert_eq!(history.lines[0], "set x 10");
        assert_eq!(fs::read_to_string(&file).unwrap().lines().count(), MOST);
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_file_that_cannot_be_written() {
        let mut history = History::open(Some("/dev/null/history".into()));
        assert!(history.add("one").is_err());
        assert!(history.add("two").is_ok());
        assert_eq!(history.lines, ["one", "two"]);
    }
}
