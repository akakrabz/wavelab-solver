//! What the app and a terminal tell each other: one JSON value per line.

use serde::{Deserialize, Serialize};

/// How a line of output is meant.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    /// A command, as typed or as a button ran it.
    Echo,
    Out,
    /// A text to read. What is not indented is a heading, and what stands between backticks a command.
    Guide,
    Good,
    Warn,
    Error,
    /// Replaces the progress line before it.
    Progress,
}

/// A piece of output; may hold several lines.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Note {
    pub kind: Kind,
    /// Program that wrote it, such as `palace`; empty for the app itself.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub from: String,
    pub text: String,
    /// Whole path of a file that the text is about.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub file: Option<String>,
}

impl Note {
    pub fn new(kind: Kind, text: impl Into<String>) -> Self {
        Self {
            kind,
            from: String::new(),
            text: text.into(),
            file: None,
        }
    }

    /// The same about a file: a click on it opens that, and a picture may be shown.
    pub fn about(self, file: &std::path::Path) -> Self {
        let whole = std::path::absolute(file).ok();
        let file = whole.and_then(|file| file.to_str().map(str::to_owned));
        Self { file, ..self }
    }
}

/// How busy the computer is with the app, and what a clock on the wall shows.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Load {
    /// Percent of all processor threads.
    pub cpu: f32,
    /// Percent of the graphics card.
    #[serde(default)]
    pub gpu: Option<f32>,
    /// Bytes.
    pub memory: u64,
    /// Seconds that local time is ahead of UTC.
    pub ahead: i32,
}

/// A command that runs.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Running {
    pub line: String,
    /// Since it began.
    pub seconds: f32,
}

/// Terminal to app.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Ask {
    Run {
        line: String,
    },
    /// Cursor position in bytes.
    Complete {
        line: String,
        at: usize,
    },
    Stop,
}

/// App to terminal.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Tell {
    /// First message: name and version, project, then recent output.
    Hello {
        app: String,
        /// From 1, to tell several running apps apart; 0 if it has none.
        #[serde(default)]
        number: usize,
        #[serde(default)]
        title: String,
        log: Vec<Note>,
    },
    Note(Note),
    /// The line this terminal asked for has finished.
    Done {
        ok: bool,
    },
    /// What goes on, for the last row. Comes with every change, and now and then.
    State {
        /// The open tab.
        place: String,
        /// Oldest first.
        running: Vec<Running>,
        load: Option<Load>,
    },
    /// A command that took a while is over, whoever began it.
    Ended {
        line: String,
        seconds: f32,
        ok: bool,
    },
    /// Another project is open.
    Title {
        title: String,
    },
    /// Words that may replace `line[start..at]`.
    Words {
        start: usize,
        words: Vec<String>,
    },
    /// Empty the screen.
    Clear,
    /// The app is closing.
    Bye,
}

/// Longest line a terminal may send, or a script may hold.
pub(crate) const ASK_LIMIT: usize = 1 << 20;
/// Longest line the app may send.
pub(crate) const TELL_LIMIT: usize = 1 << 28;

pub(crate) fn encode(message: &impl Serialize) -> Vec<u8> {
    // strings and numbers only, so this cannot fail
    let mut line = serde_json::to_vec(message).unwrap_or_default();
    line.push(b'\n');
    line
}

/// Bytes from a socket into whole lines.
#[derive(Default)]
pub(crate) struct Lines {
    bytes: Vec<u8>,
    start: usize,
    /// No newline before this.
    seen: usize,
}

impl Lines {
    pub fn push(&mut self, bytes: &[u8]) {
        self.bytes.drain(..self.start);
        self.seen -= self.start;
        self.start = 0;
        self.bytes.extend_from_slice(bytes);
    }

    pub fn next(&mut self) -> Option<&[u8]> {
        match self.bytes[self.seen..].iter().position(|&b| b == b'\n') {
            Some(at) => {
                let line = self.start..self.seen + at;
                self.start = line.end + 1;
                self.seen = self.start;
                Some(&self.bytes[line])
            }
            None => {
                self.seen = self.bytes.len();
                None
            }
        }
    }

    /// What came after the last newline.
    pub fn rest(&self) -> &[u8] {
        &self.bytes[self.start..]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lines_across_reads() {
        let mut lines = Lines::default();
        lines.push(b"one\ntw");
        assert_eq!(lines.next(), Some(&b"one"[..]));
        assert_eq!(lines.next(), None);
        lines.push(b"o\n\nthree");
        assert_eq!(lines.next(), Some(&b"two"[..]));
        assert_eq!(lines.next(), Some(&b""[..]));
        assert_eq!(lines.next(), None);
        assert_eq!(lines.rest(), b"three");
    }

    #[test]
    fn messages_survive() {
        let mut note = Note::new(Kind::Out, "a\nb \u{1b} \u{2028}");
        for from in ["", "palace"] {
            note.from = from.into();
            let line = encode(&Tell::Note(note.clone()));
            assert_eq!(line.iter().filter(|&&b| b == b'\n').count(), 1);
            assert_eq!(
                serde_json::from_slice::<Tell>(&line).unwrap(),
                Tell::Note(note.clone())
            );
        }
        let bye = encode(&Tell::Bye);
        assert_eq!(serde_json::from_slice::<Tell>(&bye).unwrap(), Tell::Bye);
    }
}
