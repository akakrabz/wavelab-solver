//! What a terminal shows: output above, progress and prompt below.

use std::io;
use std::os::fd::BorrowedFd;
use std::time::{Duration, Instant};

use rustix::event::{poll, PollFd, PollFlags};
use rustix::io::Errno;

use super::look::{Look, Palette, Resize};
use crate::text::{cell, cells, clean, fit, shared, shorten, wrap};
use crate::{Kind, Note};

pub struct Screen<'a> {
    out: BorrowedFd<'a>,
    look: Look,
    buf: String,
    progress: Option<Progress>,
    live: Option<Live>,
}

struct Progress {
    note: Note,
    /// When other output came after it.
    overtaken: Option<Instant>,
    /// Another command began meanwhile, so what comes may be the end of that one.
    mixed: bool,
}

/// The rows below the output, which are drawn again and again.
#[derive(PartialEq)]
struct Live {
    /// One row each: progress, and lines that wait.
    above: Vec<String>,
    line: String,
    /// Cursor in bytes.
    at: usize,
    /// Beginning of `line` in the prompt's colour.
    prompt: usize,
    /// Columns when it was drawn.
    width: usize,
}

/// What a text is, for its colour.
#[derive(Clone, Copy, PartialEq)]
pub enum Tone {
    Plain,
    Bold,
    Prompt,
    Dim,
    Good,
    Warn,
    Error,
}

/// Keeps the title there was; terminals without a pile of titles ignore it.
const TITLE_KEEP: &str = "\x1b[22;2t";
/// Empty, for those that ignore the second part.
pub const TITLE_BACK: &str = "\x1b]2;\x07\x1b[23;2t";
/// Longest title in columns.
const TITLE: usize = 80;

/// Prefix of a program's lines.
pub fn source(note: &Note) -> String {
    match clean(&note.from).replace(['\n', '\t'], " ") {
        from if from.is_empty() => from,
        from => format!("{from} │ "),
    }
}

/// Text of a note without what could steer a terminal.
pub fn lines(note: &Note) -> Vec<String> {
    let text = clean(&note.text);
    let text = text.strip_suffix('\n').unwrap_or(&text);
    text.split('\n').map(str::to_owned).collect()
}

/// Cursor and end as row and column, for text that starts at the left edge.
fn place(text: &str, at: usize, width: usize) -> ((usize, usize), (usize, usize)) {
    let (mut row, mut column) = (0, 0);
    let mut cursor = None;
    for (index, c) in text.char_indices() {
        if column + cell(c) > width {
            row += 1;
            column = 0;
        }
        if index >= at {
            cursor.get_or_insert((row, column));
        }
        column += cell(c);
    }
    if column >= width {
        row += 1;
        column = 0;
    }
    (cursor.unwrap_or((row, column)), (row, column))
}

/// The part of a line around the cursor that fits in one row; `cut` marks what is left out.
fn clip(line: &str, at: usize, room: usize, cut: &str) -> (String, usize) {
    let mut left = room.saturating_sub(2) * 2 / 3;
    let mut start = at;
    for (index, c) in line[..at].char_indices().rev() {
        if cell(c) > left {
            break;
        }
        left -= cell(c);
        start = index;
    }
    let mark = if start > 0 { cut } else { "" };
    let shown = shorten(&line[start..], room.saturating_sub(cells(mark) + 1), cut);
    (format!("{mark}{shown}"), mark.len() + at - start)
}

impl Live {
    /// Rows from its first to the cursor, in a window that may have changed since.
    fn height(&self, width: usize, resize: Resize) -> usize {
        let above = |width: usize| -> usize {
            let rows = self.above.iter().map(|row| cells(row).max(1));
            rows.map(|cells| cells.div_ceil(width)).sum()
        };
        let line = |width: usize| place(&self.line, self.at, width);
        let old = line(self.width);
        if width == self.width || resize == Resize::Cuts {
            return above(self.width) + old.0 .0;
        }
        // the last row was full, and the cursor went on with a newline
        let below = old.1 .1 == 0 && !self.line.is_empty() && self.at == self.line.len();
        let end = line(width).1;
        let whole = end.0 + usize::from(end.1 > 0);
        match resize {
            Resize::Wraps | Resize::Folds if below => above(width) + whole,
            Resize::Wraps => above(width) + line(width).0 .0,
            Resize::Folds => above(width),
            // rows may stay that should go, but no output is lost
            _ if below => above(self.width) + whole.min(old.0 .0),
            _ => above(self.width),
        }
    }
}

impl<'a> Screen<'a> {
    pub fn new(out: BorrowedFd<'a>, look: Look) -> Self {
        Self {
            out,
            look,
            buf: String::new(),
            progress: None,
            live: None,
        }
    }

    /// Columns and rows.
    fn size(&self) -> (usize, usize) {
        let size = rustix::termios::tcgetwinsize(self.out).ok();
        let some = |n: u16, other: usize| if n == 0 { other } else { n.into() };
        size.map_or((80, 24), |size| {
            (some(size.ws_col, 80).max(2), some(size.ws_row, 24))
        })
    }

    fn paint(&self, tone: Tone, text: &str) -> String {
        let Some(palette) = self.look.palette else {
            return text.to_owned();
        };
        let Palette {
            prompt,
            dim,
            good,
            warn,
            error,
        } = *palette;
        let codes = match tone {
            _ if text.is_empty() => return String::new(),
            Tone::Plain => return text.to_owned(),
            Tone::Bold => "1".to_owned(),
            Tone::Prompt => format!("1;38;5;{prompt}"),
            Tone::Dim => format!("38;5;{dim}"),
            Tone::Good => format!("38;5;{good}"),
            Tone::Warn => format!("38;5;{warn}"),
            Tone::Error => format!("38;5;{error}"),
        };
        format!("\x1b[{codes}m{text}\x1b[0m")
    }

    /// Set the title; `first`: the one there was is wanted back.
    pub fn title(&mut self, text: &str, first: bool) {
        if self.look.title {
            let text = clean(text).replace(['\n', '\t'], " ");
            let text = self.look.show(&fit(&text, TITLE)).into_owned();
            let keep = if first { TITLE_KEEP } else { "" };
            self.buf += &format!("{keep}\x1b]2;{text}\x07");
        }
    }

    pub fn title_back(&mut self) {
        if self.look.title {
            self.buf += TITLE_BACK;
        }
    }

    /// Bytes for the terminal itself.
    pub fn control(&mut self, codes: &str) {
        self.buf += codes;
    }

    /// Take the live rows away, so that output can go there.
    pub fn erase(&mut self) {
        let Some(live) = self.live.take() else {
            return;
        };
        let up = live.height(self.size().0, self.look.resize);
        self.buf += "\r";
        if up > 0 {
            self.buf += &format!("\x1b[{up}A");
        }
        self.buf += "\x1b[J";
    }

    /// Text that fits in `width` columns of this terminal.
    pub fn row(&self, text: &str, width: usize) -> String {
        shorten(&self.look.show(text), width, &self.look.show("…"))
    }

    /// The same with an end that stays readable, if there is room for it.
    pub fn with_end(&self, text: &str, end: &str) -> String {
        let (width, _) = self.size();
        match (width - 1).checked_sub(cells(end)) {
            Some(room) if room >= 24 => self.row(text, room) + end,
            _ => text.to_owned(),
        }
    }

    /// The rows were lost, for example to a shell.
    pub fn forget(&mut self) {
        self.live = None;
    }

    fn put(&mut self, line: &str) {
        self.erase();
        self.buf += line;
        self.buf += "\n";
    }

    /// Something was typed, so that a new width shows.
    pub fn typing(&self) -> bool {
        let live = self.live.as_ref();
        live.is_some_and(|live| live.line.len() > live.prompt)
    }

    /// The console's own words.
    pub fn say(&mut self, tone: Tone, text: &str) {
        let (width, _) = self.size();
        let text = self.look.show(text).into_owned();
        for line in text.split('\n').flat_map(|line| wrap(line, width)) {
            self.put(&self.paint(tone, &line));
        }
    }

    pub fn hint(&mut self, text: &str) {
        self.say(Tone::Dim, text);
    }

    /// A line that was typed, now part of the output.
    pub fn typed(&mut self, prompt: &str, line: &str) {
        let (prompt, line) = (self.look.show(prompt), self.look.show(line));
        self.put(&format!("{}{line}", self.paint(Tone::Prompt, &prompt)));
    }

    pub fn note(&mut self, note: &Note) {
        match note.kind {
            Kind::Progress => {
                self.progress = Some(Progress {
                    note: note.clone(),
                    overtaken: None,
                    mixed: self.progress.as_ref().is_some_and(|old| old.mixed),
                });
                return;
            }
            Kind::Echo => self.mix(),
            Kind::Good | Kind::Error if !self.mixed() => self.settle(),
            _ => self.overtake(),
        }
        self.write(note);
    }

    fn mixed(&self) -> bool {
        self.progress.as_ref().is_some_and(|it| it.mixed)
    }

    fn overtake(&mut self) {
        if let Some(progress) = &mut self.progress {
            progress.overtaken.get_or_insert_with(Instant::now);
        }
    }

    /// A command begins, here or elsewhere. Progress on the screen is not its own.
    pub fn mix(&mut self) {
        self.overtake();
        if let Some(progress) = &mut self.progress {
            progress.mixed = true;
        }
    }

    fn write(&mut self, note: &Note) {
        let tone = match note.kind {
            Kind::Echo | Kind::Out | Kind::Progress => Tone::Plain,
            Kind::Good => Tone::Good,
            Kind::Warn => Tone::Warn,
            Kind::Error => Tone::Error,
        };
        let source = self.look.show(&source(note)).into_owned();
        let (width, _) = self.size();
        for line in lines(note) {
            let line = self.look.show(&line).into_owned();
            if note.kind == Kind::Echo {
                self.typed("> ", &line);
            } else if source.is_empty() {
                for line in wrap(&line, width) {
                    self.put(&self.paint(tone, &line));
                }
            } else {
                let source = self.paint(Tone::Dim, &source);
                self.put(&format!("{source}{}", self.paint(tone, &line)));
            }
        }
    }

    /// Progress is over: leave its last state, unless output has followed it or it may be another job's.
    pub fn settle(&mut self) {
        if let Some(progress) = self.progress.take() {
            self.erase();
            if progress.overtaken.is_none() && !progress.mixed {
                self.write(&progress.note);
            }
        }
    }

    /// Drop progress that nobody has renewed for a while; returns the time left.
    ///
    /// Only the terminal that started a job hears of its end.
    pub fn fade(&mut self, after: Duration) -> Option<Duration> {
        let since = self.progress.as_ref()?.overtaken?;
        let left = after
            .checked_sub(since.elapsed())
            .filter(|left| !left.is_zero());
        if left.is_none() {
            self.progress = None;
        }
        left
    }

    /// Empty the screen; what has scrolled off it goes only if asked for.
    pub fn clear(&mut self, all: bool) {
        self.live = None;
        self.buf += "\x1b[H\x1b[2J";
        if all {
            self.buf += "\x1b[3J";
        }
    }

    /// Words to choose from, in columns.
    pub fn choices(&mut self, words: &[String]) {
        let (width, height) = self.size();
        // the directory is on the line already
        let folder = shared(words).rfind('/').map_or(0, |slash| slash + 1);
        let words: Vec<&str> = words.iter().map(|word| &word[folder..]).collect();
        let column = words.iter().map(|word| cells(word)).max().unwrap_or(0) + 2;
        let across = (width / column).max(1);
        let down = words
            .len()
            .div_ceil(across)
            .min(height.saturating_sub(4).max(4));
        for row in 0..down {
            let row = words.iter().skip(row).step_by(down).take(across);
            let row: String = row
                .map(|word| format!("{word}{}", " ".repeat(column - cells(word))))
                .collect();
            self.hint(row.trim_end());
        }
        if let left @ 1.. = words.len().saturating_sub(down * across) {
            self.hint(&format!("… and {left} more"));
        }
    }

    /// Draw progress, lines that wait and, if there is one, the prompt; the cursor goes to `at`.
    pub fn draw(&mut self, waiting: Option<String>, prompt: Option<(&str, &str, usize)>) {
        let (width, height) = self.size();
        let progress = self.progress.as_ref().map(|progress| {
            let last = lines(&progress.note)
                .into_iter()
                .rfind(|line| !line.is_empty());
            let line = last.unwrap_or_default().replace('\t', " ");
            format!("{}{line}", source(&progress.note))
        });
        let mut above: Vec<String> = progress
            .into_iter()
            .chain(waiting)
            .map(|row| self.row(&row, width - 1))
            .collect();
        let live = if let Some((prompt, line, at)) = prompt {
            let prompt = self.look.show(prompt);
            let at = self.look.show(&line[..at]).len();
            let line = self.look.show(line);
            let mut text = format!("{prompt}{line}");
            let mut at = prompt.len() + at;
            let rows = place(&text, at, width).1 .0 + 1;
            let spare = height.saturating_sub(rows);
            above.drain(..above.len().saturating_sub(spare));
            if rows > height {
                let room = width.saturating_sub(cells(&prompt));
                let mark = self.look.show("…");
                let (line, place) = clip(&line, at - prompt.len(), room, &mark);
                text = format!("{prompt}{line}");
                at = prompt.len() + place;
            }
            Live {
                above,
                line: text,
                at,
                prompt: prompt.len(),
                width,
            }
        } else if let Some(line) = above.pop() {
            Live {
                above,
                at: line.len(),
                prompt: 0,
                line,
                width,
            }
        } else {
            return self.erase();
        };
        if self.live.as_ref() == Some(&live) {
            return;
        }
        self.erase();
        for row in &live.above {
            self.buf += row;
            self.buf += "\n";
        }
        self.buf += &self.paint(Tone::Prompt, &live.line[..live.prompt]);
        self.buf += &live.line[live.prompt..];
        let ((row, column), end) = place(&live.line, live.at, width);
        if end.1 == 0 && end.0 > 0 {
            // a full row: the cursor only moves on with the next letter
            self.buf += "\n";
        }
        if (row, column) != end {
            if end.0 > row {
                self.buf += &format!("\x1b[{}A", end.0 - row);
            }
            self.buf += "\r";
            if column > 0 {
                self.buf += &format!("\x1b[{column}C");
            }
        }
        self.live = Some(live);
    }

    /// Send what has gathered, in one go.
    pub fn flush(&mut self) -> io::Result<()> {
        let mut bytes = self.buf.as_bytes();
        while !bytes.is_empty() {
            match rustix::io::write(self.out, bytes) {
                Ok(n) => bytes = &bytes[n..],
                Err(Errno::INTR) => {}
                // others can switch the terminal to non-blocking
                Err(Errno::AGAIN) => {
                    let _ = poll(&mut [PollFd::new(&self.out, PollFlags::OUT)], None);
                }
                Err(error) => return Err(error.into()),
            }
        }
        self.buf.clear();
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn placing() {
        assert_eq!(place("> abc", 3, 80), ((0, 3), (0, 5)));
        assert_eq!(place("abcd", 4, 4), ((1, 0), (1, 0)));
        assert_eq!(place("abcde", 4, 4), ((1, 0), (1, 1)));
        // a wide letter does not fit in the last column
        assert_eq!(place("abc日x", 3, 4), ((1, 0), (1, 3)));
        assert_eq!(place("", 0, 4), ((0, 0), (0, 0)));
    }

    #[test]
    fn rows_in_a_window_that_changed() {
        let live = |line: &str, at: usize| Live {
            above: vec!["x".repeat(30)],
            line: line.into(),
            at,
            prompt: 2,
            width: 40,
        };
        // 100 letters, then exactly two rows with the cursor on a third
        let (long, full) = ("a".repeat(100), "a".repeat(80));
        for (resize, width, middle, end, below) in [
            (Resize::Wraps, 40, 2, 3, 3),
            (Resize::Wraps, 25, 2 + 1, 2 + 4, 2 + 4),
            (Resize::Wraps, 200, 1, 1, 1 + 1),
            (Resize::Folds, 40, 2, 3, 3),
            (Resize::Folds, 25, 2, 2, 2 + 4),
            (Resize::Folds, 200, 1, 1, 1 + 1),
            (Resize::Cuts, 25, 2, 3, 3),
            (Resize::Cuts, 200, 2, 3, 3),
            (Resize::Unknown, 40, 2, 3, 3),
            (Resize::Unknown, 25, 1, 1, 3),
            (Resize::Unknown, 200, 1, 1, 2),
        ] {
            let found = [live(&long, 45), live(&long, 100), live(&full, 80)]
                .map(|live| live.height(width, resize));
            assert_eq!(found, [middle, end, below], "{resize:?} {width}");
        }
    }

    #[test]
    fn clipping() {
        let line = "abcdefghijklmnopqrstuvwxyz";
        for at in 0..=line.len() {
            let (shown, place) = clip(line, at, 12, "…");
            assert!(cells(&shown) < 12, "{shown}");
            assert!(shown[place..]
                .chars()
                .next()
                .is_none_or(|c| line[at..].starts_with(c) || c == '…'));
        }
    }
}
