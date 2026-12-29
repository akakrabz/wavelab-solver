//! The bar at the bottom: what runs and for how long, how busy the computer is, the time.

use std::time::Duration;

use super::style::{Ink, Row, Theme};
use crate::text::shorten;
use crate::Load;

pub struct Status<'a> {
    /// The command that runs, and since when.
    pub job: Option<(&'a str, Duration)>,
    /// How much of it is done.
    pub percent: Option<f32>,
    /// The last that took a while, how long, and whether it went well.
    pub ended: Option<(&'a str, Duration, bool)>,
    /// The open tab.
    pub place: &'a str,
    /// The open project; may be empty.
    pub title: &'a str,
    pub load: Option<&'a Load>,
    /// Processor use of the last seconds, oldest first.
    pub loads: &'a [f32],
    /// Hour and minute.
    pub clock: Option<(u32, u32)>,
    /// Counts up while something runs.
    pub tick: usize,
    /// The terminal draws round ends by itself.
    pub round: bool,
    pub unicode: bool,
}

impl Status<'_> {
    /// Stands where something is left out.
    fn cut(&self) -> &'static str {
        if self.unicode {
            "…"
        } else {
            "..."
        }
    }
}

const SPIN: [&str; 8] = ["⣾", "⣽", "⣻", "⢿", "⡿", "⣟", "⣯", "⣷"];
const PLAIN: [&str; 4] = ["|", "/", "-", "\\"];
const STEPS: [char; 7] = ['▁', '▂', '▃', '▄', '▅', '▆', '▇'];
/// Columns of the bar for what is done.
const LEAST: usize = 6;
const MOST: usize = 28;

pub fn time(spent: Duration) -> String {
    let s = spent.as_secs();
    match s / 3600 {
        0 => format!("{}:{:02}", s / 60, s % 60),
        h => format!("{h}:{:02}:{:02}", s / 60 % 60, s % 60),
    }
}

/// Time left, once a guess is worth something.
fn left(percent: f32, spent: Duration) -> Option<String> {
    let known = (5.0..100.0).contains(&percent) && spent.as_secs() >= 3;
    known.then(|| format!("~{}", time(spent.mul_f32((100.0 - percent) / percent))))
}

/// A name on a ground of its own.
fn pill(text: &str, status: &Status, theme: &Theme) -> Row {
    let on = Ink::Own(theme.on_accent);
    let (start, end, pad) = match status.round {
        true => ("\u{e0b6}", "\u{e0b4}", ""),
        false => ("", "", " "),
    };
    Row::new(Ink::Accent, start)
        .piece(on, format!("{pad}{text}{pad}"), true, Some(theme.accent))
        .add(Ink::Accent, end)
}

/// Pieces with their rank: when there is no room, the lowest goes first.
type Side = Vec<(u8, Row)>;

const NAME: u8 = 8;

/// What runs, or what is open.
fn left_side(status: &Status, theme: &Theme) -> Side {
    let Some((line, spent)) = status.job else {
        let place = if status.place.is_empty() {
            "ready"
        } else {
            status.place
        };
        let mut side = vec![(NAME, pill(place, status, theme))];
        if let Some((line, spent, ok)) = status.ended {
            let sign = match ok {
                true => Row::new(Ink::Good, "✔ "),
                false => Row::new(Ink::Error, "✖ "),
            };
            side.push((5, sign.add(Ink::Text, time(spent))));
            side.push((1, Row::new(Ink::Dim, short(line, status))));
        }
        if !status.title.is_empty() {
            side.push((
                4,
                Row::new(Ink::Dim, shorten(status.title, 30, status.cut())),
            ));
        }
        return side;
    };
    let spin = match status.unicode {
        true => SPIN[status.tick % SPIN.len()],
        false => PLAIN[status.tick % PLAIN.len()],
    };
    let name = format!("{spin} {}", short(line, status));
    let mut side = vec![
        (NAME, pill(&name, status, theme)),
        (10, Row::new(Ink::Text, time(spent))),
    ];
    if let Some(percent) = status.percent {
        let text = format!("{percent:.0} %");
        side.push((9, Row::default().bold(Ink::Accent, text)));
        if let Some(left) = left(percent, spent) {
            side.push((4, Row::new(Ink::Dim, left)));
        }
    }
    side
}

/// The first words of a command.
fn short(line: &str, status: &Status) -> String {
    let words: Vec<&str> = line.split_whitespace().take(2).collect();
    shorten(&words.join(" "), 24, status.cut())
}

/// How busy the computer is, and the time.
fn right_side(status: &Status, theme: &Theme) -> Side {
    let mut side = Side::new();
    let ink = |load: f32| Ink::Own(theme.accent.to(theme.far, (load / 100.0).clamp(0.0, 1.0)));
    if let Some(load) = status.load {
        if status.unicode && !status.loads.is_empty() {
            let spark = status.loads.iter().fold(Row::default(), |row, load| {
                let step = (load / 100.0 * STEPS.len() as f32) as usize;
                row.add(ink(*load), STEPS[step.min(STEPS.len() - 1)])
            });
            side.push((3, spark));
        }
        let share = |name: &str, percent: f32| {
            Row::new(Ink::Dim, name).add(ink(percent), format!("{percent:.0} %"))
        };
        side.push((6, share("cpu ", load.cpu)));
        if let Some(gpu) = load.gpu {
            side.push((5, share("gpu ", gpu)));
        }
        let memory = load.memory as f64 / f64::from(1 << 30);
        side.push((2, Row::new(Ink::Dim, format!("{memory:.1} GB"))));
    }
    if let Some((h, m)) = status.clock {
        side.push((7, Row::new(Ink::Text, format!("{h:02}:{m:02}"))));
    }
    side
}

/// The bar for what is done, `count` columns long.
fn done(percent: f32, count: usize, theme: &Theme) -> Row {
    let full = (percent / 100.0 * count as f32).round() as usize;
    (0..count).fold(Row::default(), |row, n| match n < full {
        true => {
            let ink = theme.accent.to(theme.far, n as f32 / count as f32);
            row.add(Ink::Own(ink), "━")
        }
        false => row.add(Ink::Dim, "╌"),
    })
}

const GAP: usize = 2;

/// Columns of a side, with a gap behind each piece.
fn wide(side: &Side) -> usize {
    side.iter().map(|(_, row)| row.cells() + GAP).sum()
}

/// A row of `width` columns.
pub fn row(status: &Status, theme: &Theme, width: usize) -> Row {
    let mut start = left_side(status, theme);
    let mut end = right_side(status, theme);
    // the last piece needs no gap
    while wide(&start) + wide(&end) > width + GAP {
        let all = start.iter().chain(&end);
        let Some(least) = all.map(|(rank, _)| *rank).min() else {
            break;
        };
        start.retain(|(rank, _)| *rank != least);
        end.retain(|(rank, _)| *rank != least);
    }
    let room = width.saturating_sub(wide(&start) + wide(&end));
    if let Some(percent) = status.percent.filter(|_| status.job.is_some()) {
        if room >= LEAST {
            let at = usize::from(start.first().is_some_and(|(rank, _)| *rank == NAME));
            start.insert(at, (0, done(percent, room.min(MOST), theme)));
        }
    }
    let join = |side: Side| {
        side.into_iter().fold(Row::default(), |row, (_, next)| {
            let gap = if row.pieces.is_empty() { 0 } else { GAP };
            row.add(Ink::Text, " ".repeat(gap)).join(next)
        })
    };
    let (start, end) = (join(start), join(end));
    let gap = width.saturating_sub(start.cells() + end.cells());
    start
        .add(Ink::Text, " ".repeat(gap))
        .join(end)
        .fit(width, status.cut())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn text(status: &Status, width: usize) -> String {
        row(status, &Theme::guess(None, true), width).text()
    }

    #[test]
    fn it_fits_every_window() {
        let load = Load {
            cpu: 64.0,
            gpu: Some(97.0),
            memory: 3 << 30,
            ahead: 0,
        };
        let mut status = Status {
            job: Some(("solve 40k --again", Duration::from_secs(31))),
            percent: Some(42.0),
            ended: None,
            place: "acoustics",
            title: "bat16",
            load: Some(&load),
            loads: &[3.0, 50.0, 100.0],
            clock: Some((14, 7)),
            tick: 0,
            round: false,
            unicode: true,
        };
        for (width, shown) in [
            (
                90,
                " ⣾ solve 40k   ━━━━━━━╌╌╌╌╌╌╌╌╌  0:31  42 %  ~0:42  ▁▄▇  cpu 64 %  gpu 97 %  3.0 GB  14:07",
            ),
            (42, " ⣾ solve 40k   0:31  42 %  cpu 64 %  14:07"),
            (30, " ⣾ solve 40k   0:31  42 %"),
            (12, "0:31  42 %"),
            (5, "0:31"),
        ] {
            assert_eq!(text(&status, width).trim_end(), shown);
        }
        status.job = None;
        assert_eq!(text(&status, 18), " acoustics   14:07");
        status.ended = Some(("solve 40k", Duration::from_secs(75), true));
        let shown = text(&status, 60);
        assert!(shown.starts_with(" acoustics   ✔ 1:15  bat16  "), "{shown}");
        for job in [None, Some(("solve", Duration::from_secs(9000)))] {
            status.job = job;
            for width in 0..130 {
                let cells = row(&status, &Theme::guess(None, true), width).cells();
                assert_eq!(cells, width);
            }
        }
    }

    #[test]
    fn times() {
        for (s, shown) in [(0, "0:00"), (59, "0:59"), (61, "1:01"), (3725, "1:02:05")] {
            assert_eq!(time(Duration::from_secs(s)), shown);
        }
        assert_eq!(
            left(50.0, Duration::from_secs(10)).as_deref(),
            Some("~0:10")
        );
        assert_eq!(left(50.0, Duration::from_secs(1)), None);
        assert_eq!(left(2.0, Duration::from_secs(100)), None);
    }
}
