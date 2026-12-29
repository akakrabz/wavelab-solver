//! A recording as a file for Perfetto: messages of `perfetto_trace.proto`, written by hand.

use std::collections::HashMap;
use std::io::{self, BufWriter, Write};
use std::path::Path;

use crate::collect::{Recording, Step, Unit};

/// A message, or a part of one.
#[derive(Default)]
struct Message(Vec<u8>);

impl Message {
    fn plain(&mut self, mut n: u64) {
        while n >= 0x80 {
            self.0.push(n as u8 | 0x80);
            n >>= 7;
        }
        self.0.push(n as u8);
    }

    /// Number of the field, and how its value is written.
    fn field(&mut self, field: u64, how: u64) {
        self.plain(field << 3 | how);
    }

    fn number(mut self, field: u64, n: u64) -> Self {
        self.field(field, 0);
        self.plain(n);
        self
    }

    fn real(mut self, field: u64, x: f64) -> Self {
        self.field(field, 1);
        self.0.extend(x.to_le_bytes());
        self
    }

    fn bytes(mut self, field: u64, bytes: &[u8]) -> Self {
        self.field(field, 2);
        self.plain(bytes.len() as u64);
        self.0.extend(bytes);
        self
    }

    fn text(self, field: u64, text: &str) -> Self {
        self.bytes(field, text.as_bytes())
    }

    fn part(self, field: u64, part: Self) -> Self {
        self.bytes(field, &part.0)
    }
}

/// All packets are from one writer.
const WRITER: u64 = 1;
/// Numbers of the tracks: the program, then what has no thread; threads come after.
const PROGRAM: u64 = 1;
const OTHERS: u64 = 1 << 32;

/// Kinds of a `TrackEvent`.
const BEGIN: u64 = 1;
const END: u64 = 2;
const COUNT: u64 = 4;

struct File<W>(W);

impl<W: Write> File<W> {
    fn packet(&mut self, packet: Message) -> io::Result<()> {
        let packet = packet.number(10, WRITER);
        self.0.write_all(&Message::default().part(1, packet).0)
    }

    fn track(&mut self, number: u64, track: Message) -> io::Result<()> {
        let track = track.number(1, number);
        self.packet(Message::default().part(60, track))
    }

    fn event(&mut self, at: u64, kind: u64, track: u64, event: Message) -> io::Result<()> {
        let event = event.number(9, kind).number(11, track);
        // 2: the names are those of the packet that has all of them
        let packet = Message::default().number(8, at).number(13, 2);
        self.packet(packet.part(11, event))
    }
}

impl Recording {
    /// Begin and end of each frame. A frame lasts as long as the outer mark that it began in.
    fn drawn(&self) -> Vec<(u64, u64)> {
        let mut depth = 0;
        let steps = self.threads.iter().filter(|thread| thread.is_main());
        let ends = steps.flat_map(|thread| thread.steps(self.end));
        let ends = ends.filter_map(|(at, step)| {
            depth += match step {
                Step::Begin(_) => 1,
                Step::End => -1,
            };
            (depth == 0).then_some(at)
        });
        let ends: Vec<u64> = ends.collect();
        let end_of = |begin| {
            let end = ends.get(ends.partition_point(|&end| end < begin));
            end.map_or(begin, |&end| end)
        };
        let frames = self.frames.iter().map(|&begin| (begin, end_of(begin)));
        frames.collect()
    }

    /// Save it for <https://ui.perfetto.dev>. `program` is its name there.
    pub fn save(&self, file: &Path, program: &str) -> io::Result<()> {
        let mut out = BufWriter::new(std::fs::File::create(file)?);
        self.write(&mut out, program)?;
        out.flush()
    }

    fn write(&self, out: impl Write, program: &str) -> io::Result<()> {
        let mut file = File(out);
        let process = u64::from(std::process::id());
        let own = Message::default().number(1, process).text(6, program);
        file.track(PROGRAM, Message::default().part(3, own))?;

        // names once, and numbers from 1 for them; 1: what came before counts no more
        let mut names = Message::default();
        let mut groups: Vec<&str> = Vec::new();
        for (n, (name, from)) in self.names.iter().enumerate() {
            let entry = Message::default().number(1, n as u64 + 1).text(2, name);
            names = names.part(2, entry);
            if !groups.contains(&from.as_str()) {
                groups.push(from);
                let entry = Message::default().number(1, groups.len() as u64);
                names = names.part(1, entry.text(2, from));
            }
        }
        let first = Message::default().number(8, self.began).number(13, 1 | 2);
        file.packet(first.part(12, names))?;

        for thread in &self.threads {
            let number = u64::from(thread.number.unsigned_abs());
            let track = PROGRAM + number;
            let name = match thread.name.as_str() {
                "" => "worker",
                "main" => "window",
                name => name,
            };
            let own = Message::default().number(1, process).number(2, number);
            let own = own.text(5, name);
            let track_of = Message::default().part(4, own).number(5, PROGRAM);
            file.track(track, track_of)?;
            for (at, step) in thread.steps(self.end) {
                let event = Message::default();
                match step {
                    Step::Begin(name) => {
                        let from = &self.names[name as usize].1;
                        let group = groups.iter().position(|it| it == from).unwrap_or(0);
                        let event = event.number(3, group as u64 + 1);
                        file.event(at, BEGIN, track, event.number(10, u64::from(name) + 1))?;
                    }
                    Step::End => file.event(at, END, track, event)?,
                }
            }
        }

        let mut others = HashMap::new();
        let mut other = |file: &mut File<_>, name: &'static str, own: Message| {
            let next = OTHERS + others.len() as u64;
            let track = *others.entry(name).or_insert(next);
            if track == next {
                file.track(track, own.text(2, name).number(5, PROGRAM))?;
            }
            io::Result::Ok(track)
        };
        // a gap between two is a window at rest
        for (n, (begin, end)) in self.drawn().into_iter().enumerate() {
            let track = other(&mut file, "Frames", Message::default())?;
            let ms = (end - begin) as f64 / 1e6;
            let name = Message::default().text(23, &format!("{ms:.1} ms"));
            let count = Message::default().text(10, "frame").number(4, n as u64 + 1);
            file.event(begin, BEGIN, track, name.part(4, count))?;
            file.event(end, END, track, Message::default())?;
        }
        for (track, name, begin, end) in &self.slices {
            let track = other(&mut file, track, Message::default())?;
            file.event(*begin, BEGIN, track, Message::default().text(23, name))?;
            file.event(*end, END, track, Message::default())?;
        }
        for (name, unit, at, value) in &self.counts {
            let unit = match unit {
                Unit::Percent => Message::default().text(6, "%"),
                Unit::Milliseconds => Message::default().text(6, "ms"),
                Unit::Bytes => Message::default().number(3, 3),
            };
            let track = other(&mut file, name, Message::default().part(8, unit))?;
            file.event(*at, COUNT, track, Message::default().real(44, *value))?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::collect::tests::alone;
    use crate::{count, scope, slice, start, stop};

    #[test]
    fn numbers_as_the_format_wants_them() {
        let message = Message::default().number(1, 150).text(2, "testing");
        assert_eq!(message.0, b"\x08\x96\x01\x12\x07testing");
        let whole = Message::default().part(3, Message::default().number(1, 150));
        assert_eq!(whole.0, b"\x1a\x03\x08\x96\x01");
        assert_eq!(Message::default().number(60, 0).0, b"\xe0\x03\x00");
        assert_eq!(Message::default().real(1, 1.0).0[..2], [9, 0]);
    }

    /// Fields of a message: number, and the value or the bytes.
    fn read(mut bytes: &[u8]) -> Vec<(u64, u64, &[u8])> {
        fn plain(bytes: &mut &[u8]) -> u64 {
            let mut n = 0;
            for shift in (0..).step_by(7) {
                let byte = bytes[0];
                *bytes = &bytes[1..];
                n |= u64::from(byte & 0x7f) << shift;
                if byte < 0x80 {
                    break;
                }
            }
            n
        }
        let mut found = Vec::new();
        while !bytes.is_empty() {
            let field = plain(&mut bytes);
            let (n, part) = match field & 7 {
                0 => (plain(&mut bytes), 0),
                1 => (0, 8),
                2 => (0, plain(&mut bytes) as usize),
                how => panic!("{how}"),
            };
            found.push((field >> 3, n, &bytes[..part]));
            bytes = &bytes[part..];
        }
        found
    }

    #[test]
    fn a_file_holds_every_track() {
        let _one = alone();
        start();
        for _ in 0..3 {
            profiling::finish_frame!();
            scope!("outer");
            scope!("inner");
        }
        count("memory", Unit::Bytes, 4e9);
        slice("Graphics card", "window", crate::now(), crate::now());
        let recording = stop().unwrap();
        let mut bytes = Vec::new();
        recording.write(&mut bytes, "Test").unwrap();
        let mut tracks = Vec::new();
        let mut events = HashMap::new();
        for (field, _, packet) in read(&bytes) {
            assert_eq!(field, 1);
            for (field, _, part) in read(packet) {
                match field {
                    60 => tracks.push(read(part)),
                    11 => {
                        let of = |n: u64| read(part).iter().find(|f| f.0 == n).unwrap().1;
                        *events.entry((of(11), of(9))).or_insert(0) += 1;
                    }
                    _ => {}
                }
            }
        }
        // the program, this thread, and three without a thread
        assert_eq!(tracks.len(), 5);
        let names = tracks.iter().flatten().filter(|field| field.0 == 2);
        let names: Vec<_> = names.map(|field| field.2).collect();
        assert_eq!(names, [&b"Frames"[..], b"Graphics card", b"memory"]);
        let thread = PROGRAM + u64::from(rustix::thread::gettid().as_raw_nonzero().get() as u32);
        for (track, kind, count) in [
            (thread, BEGIN, 6),
            (thread, END, 6),
            (OTHERS, BEGIN, 3),
            (OTHERS, END, 3),
            (OTHERS + 1, BEGIN, 1),
            (OTHERS + 2, COUNT, 1),
        ] {
            assert_eq!(events.get(&(track, kind)), Some(&count), "{track} {kind}");
        }
    }
}
