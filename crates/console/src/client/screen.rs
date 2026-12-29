//! What a terminal shows: output above; the newest line, progress, prompt and bar below.

use std::io;
use std::os::fd::BorrowedFd;
use std::time::{Duration, Instant};

use rustix::event::{poll, PollFd, PollFlags};
use rustix::io::Errno;

use super::bar::{self, Status};
use super::look::{Look, Resize};
use super::picture::Picture;
use super::style::{command, Ground, Ink, Rgb, Row, Theme};
use crate::text::{cell, cells, clean, fit, shared, shorten, wrap};
use crate::{Kind, Note};

pub struct Screen<'a> {
    out: BorrowedFd<'a>,
    look: Look,
    /// Of `look`, or one whose colours are not used.
    theme: Theme,
    buf: String,
    /// The last line of the output. It stands out until the next one comes.
    newest: Option<Line>,
    /// What the row above it is.
    before: Before,
    progress: Option<Progress>,
    live: Option<Live>,
    /// Can this terminal show pictures? And how many it was shown.
    pictures: bool,
    shown: u32,
    /// A command was marked, but not where its output begins.
    marked: bool,
    /// Is the bar where it belongs, in the last row of the window?
    settled: Place,
}

#[derive(Clone, Copy, PartialEq)]
enum Before {
    /// Nothing, or a row left free.
    Air,
    Command,
    Output,
    /// A text that wants room below it.
    Guide,
}

#[derive(Clone, Copy, PartialEq)]
enum Place {
    Unknown,
    /// The terminal was asked where the cursor is, and nothing has moved since.
    Asked,
    Known,
}

struct Progress {
    note: Note,
    /// When other output came after it.
    overtaken: Option<Instant>,
    /// Another command began meanwhile, so what comes may be the end of that one.
    mixed: bool,
}

/// A line of the output, before it is fitted to the window.
#[derive(Clone)]
struct Line {
    /// In the first two columns.
    mark: String,
    tone: Ink,
    ink: Ink,
    text: String,
    shape: Shape,
    link: Option<String>,
}

#[derive(Clone, Copy, PartialEq)]
enum Shape {
    /// Words between backticks are commands.
    Text,
    Title,
    /// `guide`: of a text to read.
    Head {
        guide: bool,
    },
    /// Two columns: a name, then a number or words about it.
    Number,
    Words,
    /// Of a [`Kind::Guide`]; a word in front may say what the line is about.
    Guide,
    /// Of a program: left as it is. Holds the length of its name in front.
    Program(usize),
    /// `own`: typed here.
    Command {
        own: bool,
    },
}

/// The rows below the output, which are drawn again and again.
#[derive(PartialEq)]
struct Live {
    /// One row each, with its columns.
    above: Vec<(String, usize)>,
    /// How many of them are the newest line of the output.
    newest: usize,
    /// Prompt and what is typed, or what stands in for it.
    line: String,
    /// The same with colours.
    painted: String,
    /// Cursor in bytes of `line`.
    at: usize,
    bar: Option<String>,
    /// Columns and rows of the window when it was drawn.
    size: (usize, usize),
}

/// What is to stand below the output.
#[derive(Default)]
pub struct Below<'a> {
    /// The lines that wait.
    pub queue: Option<String>,
    /// Its sign, the line and the cursor in bytes.
    pub prompt: Option<(&'a str, &'a str, usize)>,
    /// In an empty prompt.
    pub hint: &'a str,
    pub bar: Option<Status<'a>>,
}

/// Columns of a text that is read with ease.
const READ: usize = 92;
/// Stands for a backtick, and has no width.
const MARK: char = '\u{200b}';
/// In front of output.
const BLANK: &str = "  ";
const TAB: usize = 8;

/// Keeps the title there was; terminals without a pile of titles ignore it.
const TITLE_KEEP: &str = "\x1b[22;2t";
/// Empty, for those that ignore the second part.
pub const TITLE_BACK: &str = "\x1b]2;\x07\x1b[23;2t";
/// Longest title in columns.
const TITLE: usize = 80;
/// Asks for the colour of the background, for the version, and for the place of the cursor.
const ASK_GROUND: &str = "\x1b]11;?\x1b\\";
const ASK_VERSION: &str = "\x1b[>q";
/// Marks of a shell: here begins a line to type in, or what it says.
const MARK_LINE: &str = "\x1b]133;A\x07";
const MARK_OUTPUT: &str = "\x1b]133;C\x07";
const ASK_PLACE: &str = "\x1b[6n";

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

/// Tabs as blanks.
fn expand(text: &str) -> String {
    if !text.contains('\t') {
        return text.to_owned();
    }
    let mut out = String::new();
    let mut column = 0;
    for c in text.chars() {
        let wide = match c {
            '\t' => TAB - column % TAB,
            c => cell(c),
        };
        match c {
            '\t' => out += &" ".repeat(wide),
            c => out.push(c),
        }
        column += wide;
    }
    out
}

/// A text that ends with the share that is done, `Solving: matrix 44 %`, in its two parts.
///
/// A bar in it goes: the last row has one.
fn percent(text: &str) -> Option<(String, f32)> {
    let front = text.trim_end().strip_suffix('%')?.trim_end();
    let digits = |c: char| c.is_ascii_digit() || c == '.';
    let (rest, number) = front.split_at(front.trim_end_matches(digits).len());
    let number: f32 = number.parse().ok()?;
    let blocks = |c: char| "█▉▊▋▌▍▎▏░".contains(c);
    let words = rest.split_whitespace();
    let words: Vec<&str> = words.filter(|it| !it.chars().all(blocks)).collect();
    (number <= 100.0).then(|| (words.join(" "), number))
}

/// Where the second of two columns begins.
fn columns(line: &str) -> Option<usize> {
    let lead = line.len() - line.trim_start_matches(' ').len();
    let gap = lead + line[lead..].find(BLANK)?;
    let rest = line[gap..].trim_start_matches(' ');
    (!rest.is_empty()).then(|| line.len() - rest.len())
}

/// How the lines of a longer output are meant.
fn shapes(lines: &[String]) -> Vec<Shape> {
    let number = |line: &&String| {
        let digits = |c: char| c.is_ascii_digit() || "-−+±∞".contains(c);
        columns(line).is_some_and(|at| line[at..].starts_with(digits))
    };
    let pairs = lines.iter().filter(|line| columns(line).is_some()).count();
    let shape = match 2 * lines.iter().filter(number).count() >= pairs {
        true => Shape::Number,
        false => Shape::Words,
    };
    let inner = |line: &String| line.starts_with(BLANK);
    let lead = |line: &String| line.len() - line.trim_start_matches(' ').len();
    // a name too long for its column has a line of its own
    let long = |n: usize| {
        let next = lines.get(n + 1).map_or(0, lead);
        next > lead(&lines[n]) + 8
    };
    let shapes = lines
        .iter()
        .enumerate()
        .map(|(n, line)| match columns(line) {
            Some(_) if pairs > 1 => shape,
            None if pairs > 1 && long(n) => shape,
            None if !inner(line) && lines.get(n + 1).is_some_and(inner) => {
                Shape::Head { guide: false }
            }
            _ => Shape::Text,
        });
    shapes.collect()
}

impl Line {
    fn new(ink: Ink, text: impl Into<String>) -> Self {
        Self {
            mark: BLANK.into(),
            tone: Ink::Accent,
            ink,
            text: text.into(),
            shape: Shape::Text,
            link: None,
        }
    }

    fn mark(mut self, tone: Ink, mark: &str) -> Self {
        (self.tone, self.mark) = (tone, format!("{mark} "));
        self
    }

    fn shape(mut self, shape: Shape) -> Self {
        self.shape = shape;
        self
    }

    fn is_typed(&self) -> bool {
        self.shape == Shape::Command { own: true }
    }

    /// The setting that a command changes.
    fn setting(&self) -> Option<&str> {
        let own = matches!(self.shape, Shape::Command { own: false });
        let rest = self.text.strip_prefix("set ").filter(|_| own)?;
        rest.split(' ').next()
    }

    /// Rows for a window with `width` columns. A program's line and a command may be longer.
    fn rows(&self, width: usize, colours: bool) -> Vec<Row> {
        let mark = || Row::new(self.tone, self.mark.clone());
        let front = |row: usize| match row {
            0 => mark(),
            _ => Row::new(Ink::Text, " ".repeat(cells(&self.mark))),
        };
        let mut rows = match self.shape {
            Shape::Command { own } => vec![Row::default()
                .bold(self.tone, self.mark.clone())
                .join(command(&self.text, own))],
            Shape::Program(name) => {
                let (name, text) = self.text.split_at(name);
                vec![mark().add(Ink::Dim, name).add(self.ink, text)]
            }
            _ => self.prose(width, colours, front),
        };
        for row in &mut rows {
            row.link.clone_from(&self.link);
        }
        rows
    }

    fn prose(&self, width: usize, colours: bool, front: impl Fn(usize) -> Row) -> Vec<Row> {
        let width = match self.shape {
            Shape::Guide => width.min(READ),
            _ => width,
        };
        let room = width.saturating_sub(cells(&self.mark)).max(1);
        // a sign without its partner is only a sign
        let pairs = colours && self.text.matches('`').count().is_multiple_of(2);
        let marked = match pairs {
            // these take no room, so the lines end where they would without them
            true => self.text.replace('`', &MARK.to_string()),
            false => self.text.clone(),
        };
        let head = match self.shape {
            Shape::Guide => columns(&marked).unwrap_or(0),
            Shape::Number | Shape::Words => columns(&marked).unwrap_or(marked.len()),
            _ => 0,
        };
        let mut inside = false;
        let mut rows = Vec::new();
        for (at, line) in wrap(&marked, room).iter().enumerate() {
            let mut row = front(at);
            // in a thin window the name alone may fill the row
            let (head, rest) = line.split_at(if at == 0 { head.min(line.len()) } else { 0 });
            row = match self.shape {
                Shape::Number => row.add(Ink::Dim, head),
                Shape::Words => row.add(Ink::Accent, head),
                _ => row.bold(Ink::Text, head),
            };
            for (n, part) in rest.split(MARK).enumerate() {
                inside ^= n > 0;
                row = match self.shape {
                    _ if inside => row.add(Ink::Accent, part),
                    Shape::Title => row.bold(Ink::Accent, part),
                    Shape::Head { .. } => row.bold(Ink::Text, part),
                    _ => row.add(self.ink, part),
                };
            }
            rows.push(row);
        }
        rows
    }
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
    /// Rows from the cursor to the last.
    fn below(&self) -> usize {
        let (cursor, end) = place(&self.line, self.at, self.size.0);
        end.0 - cursor.0 + usize::from(self.bar.is_some())
    }

    /// Everything but the bar.
    fn stands(&self, other: &Self) -> bool {
        (&self.above, &self.painted, self.at, self.size)
            == (&other.above, &other.painted, other.at, other.size)
            && self.bar.is_some() == other.bar.is_some()
    }

    /// Rows from its first to the cursor, in a window that may have changed since.
    fn height(&self, width: usize, resize: Resize) -> usize {
        let above = |width: usize| -> usize {
            let rows = self.above.iter().map(|row| row.1.max(1));
            rows.map(|cells| cells.div_ceil(width)).sum()
        };
        let line = |width: usize| place(&self.line, self.at, width);
        let old = line(self.size.0);
        if resize == Resize::Marked {
            let newest = self.above[..self.newest].iter();
            let newest: usize = newest.map(|row| row.1.max(1).div_ceil(width)).sum();
            return newest + self.above.len() - self.newest + old.0 .0;
        }
        if width == self.size.0 || resize == Resize::Cuts {
            return above(self.size.0) + old.0 .0;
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
            _ if below => above(self.size.0) + whole.min(old.0 .0),
            _ => above(self.size.0),
        }
    }
}

impl<'a> Screen<'a> {
    pub fn new(out: BorrowedFd<'a>, look: Look) -> Self {
        Self {
            out,
            theme: look.theme.clone().unwrap_or(Theme::guess(None, false)),
            look,
            buf: String::new(),
            newest: None,
            before: Before::Air,
            progress: None,
            live: None,
            pictures: false,
            shown: 0,
            marked: false,
            settled: Place::Unknown,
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

    fn colours(&self) -> bool {
        self.look.theme.is_some()
    }

    /// The same in letters that the terminal has.
    fn letters(&self, mut row: Row) -> Row {
        for piece in &mut row.pieces {
            piece.text = self.look.show(&piece.text).into_owned();
        }
        row
    }

    /// The bytes for a row, and its columns.
    fn paint(&self, row: &Row, ground: Ground, width: usize) -> (String, usize) {
        let row = self.letters(row.clone());
        let painted = match self.colours() {
            true => self.theme.paint(&row, ground, width),
            false => row.text(),
        };
        (painted, row.cells())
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

    /// The terminal is ours, perhaps again: what does it look like? True if it may answer.
    pub fn meet(&mut self) -> bool {
        self.settled = Place::Unknown;
        // those without a title might print the question
        let asks = self.look.title && self.colours();
        if asks {
            // the version first, so that both are here once the colour is
            self.buf += if self.look.kitty { ASK_VERSION } else { "" };
            self.buf += ASK_GROUND;
        }
        asks
    }

    /// What the terminal said about its version.
    pub fn version(&mut self, version: [u32; 2]) {
        self.pictures = self.look.kitty && version >= [0, 28];
    }

    /// What the terminal said about its background.
    pub fn ground(&mut self, ground: Rgb) {
        self.theme = self.theme.on(ground);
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
        if self.look.kitty {
            // a new line in its place, without the mark
            self.buf += "\x1b[M";
        }
        self.settled = Place::Unknown;
    }

    /// A text for one row, with an end that stays readable if there is room for it.
    pub fn with_end(&self, text: &str, end: &str) -> String {
        let (width, _) = self.size();
        match (width - 1).checked_sub(cells(end) + 2) {
            Some(room) if room >= 24 => fit(text, room) + end,
            _ => text.to_owned(),
        }
    }

    /// The rows were lost, for example to a shell.
    pub fn forget(&mut self) {
        if self.live.take().is_some() {
            self.newest = None;
        }
    }

    /// The newest line becomes one like the others.
    pub fn commit(&mut self) {
        let Some(line) = self.newest.take() else {
            return;
        };
        self.erase();
        let (width, _) = self.size();
        // kitty can jump from one to the next, and show what the last one said
        let typed = line.is_typed();
        if self.look.kitty && (typed || self.marked) {
            self.buf += if typed { MARK_LINE } else { MARK_OUTPUT };
            self.marked = typed;
        }
        for row in line.rows(width, self.colours()) {
            self.print(&row);
        }
    }

    fn put(&mut self, line: Line) {
        // somebody drags a slider: only the last value counts
        let same = self.newest.as_ref().and_then(Line::setting);
        if same.is_some() && same == line.setting() {
            self.newest = Some(line);
            return;
        }
        let typed = line.is_typed();
        let kind = match line.shape {
            Shape::Command { .. } => Before::Command,
            Shape::Guide | Shape::Title | Shape::Head { guide: true } => Before::Guide,
            _ => Before::Output,
        };
        let apart = match (self.before, kind) {
            (Before::Air, _) | (Before::Command, Before::Command) => false,
            (Before::Guide, new) => new != Before::Guide,
            (_, Before::Command) => typed,
            (_, new) => new == Before::Guide,
        };
        self.commit();
        if apart {
            self.erase();
            self.buf += "\n";
        }
        self.before = kind;
        self.newest = Some(line);
    }

    /// The console's own words.
    pub fn say(&mut self, ink: Ink, text: &str) {
        for text in self.look.show(text).split('\n') {
            self.put(Line::new(ink, text));
        }
    }

    pub fn hint(&mut self, text: &str) {
        self.say(Ink::Dim, text);
    }

    /// Something went wrong here, not in the app.
    pub fn fail(&mut self, text: &str) {
        self.put(Line::new(Ink::Error, self.look.show(text)).mark(Ink::Error, "✖"));
    }

    /// The first lines.
    pub fn greet(&mut self, app: &str) {
        let app = clean(app).replace(['\n', '\t'], " ");
        let (name, version) = match app.rsplit_once(' ') {
            Some((name, last)) if last.starts_with(|c: char| c.is_ascii_digit()) => (name, last),
            _ => (app.as_str(), ""),
        };
        let title = Row::default()
            .fade(name, self.theme.accent, self.theme.far)
            .add(Ink::Dim, if version.is_empty() { "" } else { " " })
            .add(Ink::Dim, version);
        self.erase();
        self.before = Before::Output;
        self.print(&Row::new(Ink::Text, BLANK).join(title));
        self.hint("`help` lists the commands, Tab completes names");
    }

    /// A row that is output at once.
    fn print(&mut self, row: &Row) {
        let (width, _) = self.size();
        self.buf += &self.paint(row, Ground::None, width).0;
        self.buf += "\n";
    }

    /// A line that was typed, now part of the output.
    pub fn typed(&mut self, prompt: &str, line: &str) {
        let line = Line {
            mark: prompt.to_owned(),
            ..Line::new(Ink::Text, self.look.show(line))
        };
        self.put(line.shape(Shape::Command { own: true }));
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
        self.show(note);
        // before the lines are broken: some letters become words
        let source = self.look.show(&source(note)).into_owned();
        let texts = lines(note);
        let texts = texts.iter().map(|line| expand(&self.look.show(line)));
        let texts: Vec<String> = texts.collect();
        let shapes = shapes(&texts);
        for (n, text) in texts.iter().enumerate() {
            let line = |ink| Line::new(ink, format!("{source}{text}"));
            // the sign stands before the first line only
            let mark = |tone: Ink, ink: Ink, mark: &str| match n {
                0 => line(ink).mark(tone, mark),
                _ => line(ink),
            };
            let line = match note.kind {
                Kind::Echo => line(Ink::Dim)
                    .mark(Ink::Dim, "›")
                    .shape(Shape::Command { own: false }),
                Kind::Guide => match text.strip_prefix(BLANK) {
                    Some(text) => Line::new(Ink::Text, text).shape(Shape::Guide),
                    None if n == 0 => mark(Ink::Accent, Ink::Accent, "◆").shape(Shape::Title),
                    None if text.is_empty() => line(Ink::Text).shape(Shape::Guide),
                    None => line(Ink::Text).shape(Shape::Head { guide: true }),
                },
                Kind::Out => line(Ink::Text).shape(shapes[n]),
                Kind::Progress => line(Ink::Dim),
                Kind::Good => mark(Ink::Good, Ink::Text, "✔"),
                Kind::Warn => mark(Ink::Warn, Ink::Warn, "▲"),
                Kind::Error => mark(Ink::Error, Ink::Error, "✖"),
            };
            self.put(match source.len() {
                0 => Line {
                    link: note.file.as_deref().map(address),
                    ..line
                },
                name => line.shape(Shape::Program(name)),
            });
        }
    }

    /// The picture that a note is about, where the terminal can show it.
    fn show(&mut self, note: &Note) {
        const LEAST: usize = 6;
        const MOST: usize = 14;
        let rows = (self.size().1 / 2).min(MOST);
        let file = note.file.as_ref().filter(|it| it.ends_with(".png"));
        let png = file.filter(|_| self.pictures && rows >= LEAST);
        let png = png.and_then(|file| std::fs::read(file).ok());
        let Some(picture) = png.and_then(|png| self.picture(&png, rows)) else {
            return;
        };
        self.commit();
        self.erase();
        self.buf += &picture.codes;
        self.buf += "\n";
        for part in picture.rows {
            self.print(&Row::new(Ink::Text, BLANK).join(part));
        }
        self.before = Before::Output;
    }

    /// A PNG for this terminal, if it can show one.
    fn picture(&mut self, png: &[u8], rows: usize) -> Option<Picture> {
        if !self.pictures {
            return None;
        }
        // others in the same terminal have numbers too
        self.shown += 1;
        let id = (std::process::id() << 8) + self.shown;
        let (width, _) = self.size();
        let size = rustix::termios::tcgetwinsize(self.out).ok()?;
        let cell = |pixels: u16, count: u16, usual: f64| match f64::from(pixels) / f64::from(count)
        {
            size if size.is_finite() && size > 1.0 => size,
            _ => usual,
        };
        let cell = [
            cell(size.ws_xpixel, size.ws_col, 10.0),
            cell(size.ws_ypixel, size.ws_row, 20.0),
        ];
        Picture::new(png, id, rows, width - 2, cell)
    }

    /// Progress is over: leave its last state, unless output has followed it or it may be another job's.
    pub fn settle(&mut self) {
        if let Some(progress) = self.progress.take() {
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

    /// Does the terminal draw round ends by itself, whatever its font has?
    pub fn round(&self) -> bool {
        self.look.kitty && self.look.unicode
    }

    /// How much is done, if the last progress says so.
    pub fn percent(&self) -> Option<f32> {
        let note = &self.progress.as_ref()?.note;
        percent(lines(note).last()?).map(|it| it.1)
    }

    /// Empty the screen; what has scrolled off it goes only if asked for.
    pub fn clear(&mut self, all: bool) {
        (self.live, self.newest) = (None, None);
        self.before = Before::Air;
        // on from the last row, where the bar has its place
        let (_, height) = self.size();
        self.buf += &format!("\x1b[H\x1b[2J\x1b[{height};1H");
        if all {
            self.buf += "\x1b[3J";
        }
    }

    /// Words to choose from, in columns.
    pub fn choices(&mut self, words: &[String]) {
        let (width, height) = self.size();
        let width = width - cells(BLANK).min(width - 1);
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

    /// The rows above the prompt, at most `room`, and how many of them are the newest line.
    /// If there is no room for that, it goes up to the others.
    fn above(
        &mut self,
        queue: Option<String>,
        room: usize,
        bar: bool,
    ) -> (Vec<(String, usize)>, usize) {
        let (width, _) = self.size();
        let progress = self.progress.as_ref().and_then(|progress| {
            let last = lines(&progress.note)
                .into_iter()
                .rfind(|line| !line.is_empty());
            let line = last.unwrap_or_default().replace('\t', " ");
            let line = match percent(&line).filter(|_| bar) {
                Some((rest, _)) => rest,
                None => line,
            };
            let row = Row::new(Ink::Accent, "⋯ ").add(Ink::Dim, source(&progress.note));
            (!line.is_empty()).then(|| row.add(Ink::Text, line))
        });
        let queue = queue.map(|text| Row::new(Ink::Dim, format!("⋯ {text}")));
        let own = progress.into_iter().chain(queue);
        let own: Vec<_> = own
            .map(|row| self.letters(row).fit(width - 1, &self.look.show("…")))
            .map(|row| self.paint(&row, Ground::None, width))
            .collect();
        let rows = self.newest.as_ref().map(|line| {
            let rows = line.rows(width, self.colours());
            let blank = line.mark == BLANK && !matches!(line.shape, Shape::Program(_));
            // elsewhere a ground up to the edge counts as text when the window gets thinner
            let edge = matches!(self.look.resize, Resize::Cuts | Resize::Marked);
            let wide = if edge { width } else { 1 };
            let rows = rows.into_iter().map(|mut row| {
                // a line at the edge where there is no sign
                let first = row.pieces.first_mut().filter(|_| blank);
                if let Some(rest) =
                    first.and_then(|it| it.text.strip_prefix(' ').map(str::to_owned))
                {
                    row.pieces[0].text = rest;
                    let edge = Row::new(Ink::Accent, "▎");
                    row = Row {
                        link: row.link.take(),
                        ..edge.join(row)
                    };
                }
                self.paint(&row, Ground::Last, wide)
            });
            rows.collect::<Vec<_>>()
        });
        let mut rows = rows.unwrap_or_default();
        let tall: usize = rows.iter().map(|row| row.1.div_ceil(width).max(1)).sum();
        if tall + own.len() > room {
            self.commit();
            rows.clear();
        }
        let newest = rows.len();
        rows.extend(own);
        // without a newest line there may still be too many
        rows.drain(..rows.len().saturating_sub(room));
        (rows, newest)
    }

    /// Draw everything below the output; the cursor goes to its place in the prompt.
    pub fn draw(&mut self, below: Below) {
        let size @ (width, height) = self.size();
        let runs = below.bar.as_ref().is_some_and(|bar| bar.job.is_some());
        let alone = height == 1 && runs && below.prompt.is_some_and(|it| it.1.is_empty());
        let bar = below.bar.filter(|_| height > 1 || alone);
        let bar = bar.map(|status| {
            let status = Status {
                unicode: self.look.unicode,
                ..status
            };
            let row = bar::row(&status, &self.theme, width - usize::from(alone));
            self.paint(&row, Ground::Bar, width)
        });
        if let Some(row) = bar.clone().filter(|_| alone) {
            // a window of one row: what runs is worth more than an empty prompt
            self.commit();
            return self.stand(([row].into(), 0), size);
        }
        let bar = bar.map(|(painted, _)| painted);
        let spare = height - usize::from(bar.is_some());
        let live = if let Some((prompt, line, at)) = below.prompt {
            let prompt = self.look.show(prompt).into_owned();
            let mut at = self.look.show(&line[..at]).len();
            let mut line = self.look.show(line).into_owned();
            let mut rows = place(&format!("{prompt}{line}"), prompt.len() + at, width)
                .1
                 .0
                + 1;
            if rows > spare {
                let room = width.saturating_sub(cells(&prompt));
                (line, at) = clip(&line, at, room, &self.look.show("…"));
                rows = 1;
            }
            let hint = match line.is_empty() && self.theme.sure() && self.colours() {
                true => fit(below.hint, width.saturating_sub(cells(&prompt) + 1)),
                false => String::new(),
            };
            let room = spare.saturating_sub(rows);
            let (above, newest) = self.above(below.queue, room, bar.is_some());
            let row = Row::default()
                .bold(Ink::Accent, prompt.clone())
                .join(command(&line, true))
                .add(Ink::Dim, self.look.show(&hint));
            Live {
                above,
                newest,
                painted: self.paint(&row, Ground::Prompt, width).0,
                line: row.text(),
                at: prompt.len() + at,
                bar,
                size,
            }
        } else {
            let above = self.above(below.queue, spare.max(1), false);
            return self.stand(above, size);
        };
        self.replace(live);
    }

    /// Rows without a prompt; the cursor goes behind the last.
    fn stand(&mut self, (mut above, newest): (Vec<(String, usize)>, usize), size: (usize, usize)) {
        let Some((painted, wide)) = above.pop() else {
            return self.erase();
        };
        let line = " ".repeat(wide);
        self.replace(Live {
            newest: newest.min(above.len()),
            above,
            painted,
            at: line.len(),
            line,
            bar: None,
            size,
        });
    }

    fn replace(&mut self, live: Live) {
        match &self.live {
            Some(old) if *old == live => {}
            Some(old) if old.stands(&live) => self.tick(live),
            _ => self.lay(live),
        }
        if self.settled == Place::Unknown && self.look.title {
            self.buf += ASK_PLACE;
            self.settled = Place::Asked;
        }
    }

    /// Only the bar is new.
    fn tick(&mut self, live: Live) {
        let down = live.below();
        self.buf += &format!("\x1b[{down}B\r{}", live.bar.as_deref().unwrap_or_default());
        self.back(&live);
        self.live = Some(live);
    }

    fn lay(&mut self, live: Live) {
        self.erase();
        let typed = self.newest.as_ref().is_some_and(Line::is_typed);
        for (n, (row, _)) in live.above.iter().enumerate() {
            if self.look.kitty && n == 0 && live.newest > 0 && (typed || self.marked) {
                self.buf += if typed { MARK_LINE } else { MARK_OUTPUT };
            }
            if self.look.kitty && n == live.newest {
                self.buf += MARK_LINE;
            }
            self.buf += row;
            self.buf += "\n";
        }
        // from this mark on kitty leaves the rows to us when the window changes
        if self.look.kitty && live.newest == live.above.len() {
            self.buf += MARK_LINE;
        }
        self.buf += &live.painted;
        let (_, end) = place(&live.line, live.at, live.size.0);
        if end.1 == 0 && end.0 > 0 {
            // a full row: the cursor only moves on with the next letter
            self.buf += "\n";
        }
        if let Some(bar) = &live.bar {
            self.buf += "\n";
            self.buf += bar;
        }
        self.back(&live);
        self.live = Some(live);
        self.settled = Place::Unknown;
    }

    /// From the last row to the cursor's place in the prompt.
    fn back(&mut self, live: &Live) {
        let (cursor, end) = place(&live.line, live.at, live.size.0);
        if live.bar.is_none() && cursor == end {
            return;
        }
        let up = live.below();
        if up > 0 {
            self.buf += &format!("\x1b[{up}A");
        }
        self.buf += "\r";
        if cursor.1 > 0 {
            self.buf += &format!("\x1b[{}C", cursor.1);
        }
    }

    /// The cursor is in this row, from 1: push everything down so that the bar is in the last one.
    pub fn found(&mut self, row: usize) {
        let live = self.live.as_ref().filter(|_| self.settled == Place::Asked);
        let Some(live) = live else {
            return;
        };
        let (_, height) = self.size();
        if live.size.1 != height {
            return;
        }
        let down = height.saturating_sub(row + live.below());
        if down > 0 {
            let column = place(&live.line, live.at, live.size.0).0 .1 + 1;
            // kitty takes back what has scrolled away
            self.buf += &match self.look.kitty {
                true => format!("\x1b[{down}+T"),
                false => format!("\x1b[H\x1b[{down}L"),
            };
            self.buf += &format!("\x1b[{};{column}H", row + down);
        }
        self.settled = Place::Known;
    }

    /// Tell the desktop, if nobody looks at this window.
    pub fn notify(&mut self, title: &str, text: &str) {
        if self.look.kitty {
            let (title, text) = (clean(title), clean(text));
            self.buf += &format!("\x1b]99;i=wavelab:d=0:o=unfocused;{title}\x1b\\");
            self.buf += &format!("\x1b]99;i=wavelab:d=1:o=unfocused:p=body;{text}\x1b\\");
        }
    }

    /// Send what has gathered, in one go.
    pub fn flush(&mut self) -> io::Result<()> {
        // the other end draws it in one go too
        if self.look.kitty && !self.buf.is_empty() {
            self.buf = format!("\x1b[?2026h{}\x1b[?2026l", self.buf);
        }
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

/// Of a file, for a link.
fn address(file: &str) -> String {
    let mut out = String::from("file://");
    for byte in file.bytes() {
        match byte {
            b'/' | b'.' | b'-' | b'_' | b'~' => out.push(byte.into()),
            b if b.is_ascii_alphanumeric() => out.push(b.into()),
            b => out += &format!("%{b:02X}"),
        }
    }
    out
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
    fn every_line_fits_every_window() {
        let columns = "  tab: Field 3-D                                             9.38 ms";
        let words = "  Spot on the far wall   1.14 c at most, `report` says so";
        let guide = "Why  A line of E can end only on charge: `demo next` · λ/2";
        for (shape, text) in [
            (Shape::Number, columns),
            (Shape::Words, words),
            (
                Shape::Words,
                "one word without a second column, which is longer",
            ),
            (Shape::Guide, guide),
            (Shape::Text, words),
            (Shape::Title, guide),
        ] {
            let line = Line::new(Ink::Text, text).shape(shape);
            let letters = |s: &str| s.replace([' ', '`'], "");
            for width in 1..100 {
                let rows = line.rows(width, true);
                let pieces = rows.iter().flat_map(|row| &row.pieces);
                let shown: String = pieces.map(|piece| piece.text.as_str()).collect();
                assert_eq!(letters(&shown), letters(text), "{width}");
            }
        }
    }

    #[test]
    fn rows_in_a_window_that_changed() {
        let live = |line: &str, at: usize| Live {
            above: vec![(String::new(), 30)],
            newest: 1,
            line: line.into(),
            at,
            painted: String::new(),
            bar: Some(String::new()),
            size: (40, 24),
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
            (Resize::Marked, 25, 2 + 1, 2 + 2, 2 + 2),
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
    fn how_much_is_done() {
        for (text, rest, done) in [
            ("Solving 42 %", "Solving", 42.0),
            ("Solving: matrix  ███▌░░░░ 44.5%", "Solving: matrix", 44.5),
            ("100 % ", "", 100.0),
        ] {
            assert_eq!(percent(text), Some((rest.to_owned(), done)));
        }
        for text in ["3 of 9", "150 %", "40 % of a thread", "%", ""] {
            assert_eq!(percent(text), None, "{text}");
        }
    }

    #[test]
    fn tabs_become_blanks() {
        assert_eq!(expand("a\tbc\t日\td"), "a       bc      日      d");
    }

    #[test]
    fn names_of_files_in_links() {
        assert_eq!(address("/home/a b/λ.png"), "file:///home/a%20b/%CE%BB.png");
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
