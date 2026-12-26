//! Bytes from a terminal into keys.

use std::collections::VecDeque;
use std::time::Duration;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Key {
    Char(char),
    Enter,
    /// Enter inside pasted text.
    Pasted,
    Tab,
    Backspace,
    Delete,
    Left,
    Right,
    Up,
    Down,
    Home,
    End,
    WordLeft,
    WordRight,
    /// Lower-case letter.
    Ctrl(char),
    Alt(char),
    Esc,
}

/// Longest escape sequence worth waiting for.
const SEQUENCE: usize = 32;
const PASTE_END: &[u8] = b"\x1b[201~";
/// After the Esc key alone nothing more comes for this long.
const ESCAPE: Duration = Duration::from_millis(50);
/// Nobody types the longer beginnings by hand, so they get time for a slow connection.
const BEGUN: Duration = Duration::from_secs(1);
const CTRL_C: u8 = 3;

#[derive(Default)]
pub struct Decoder {
    bytes: VecDeque<u8>,
    pasting: bool,
}

impl Decoder {
    pub fn feed(&mut self, bytes: &[u8], keys: &mut VecDeque<Key>) {
        if self.pasting && bytes == [CTRL_C] {
            // a key, not text: the end of the paste was lost
            self.pasting = false;
            self.bytes.clear();
        }
        self.bytes.extend(bytes);
        let bytes = self.bytes.make_contiguous();
        let mut at = 0;
        while let Some((used, key)) = next(&bytes[at..], &mut self.pasting) {
            at += used;
            keys.extend(key);
        }
        self.bytes.drain(..at);
    }

    /// How long the rest of what has begun may take; none if nothing has, or in a paste, which always ends.
    pub fn patience(&self) -> Option<Duration> {
        match self.bytes.len() {
            0 => None,
            _ if self.pasting => None,
            1 | 2 if self.bytes[0] == 0x1b => Some(ESCAPE),
            _ => Some(BEGUN),
        }
    }

    /// Nothing more came: it was the Esc key, or rubbish.
    pub fn give_up(&mut self) -> Option<Key> {
        let escape = self.bytes == [0x1b];
        self.bytes.clear();
        escape.then_some(Key::Esc)
    }
}

/// Bytes used and their key; none until more bytes arrive.
fn next(bytes: &[u8], pasting: &mut bool) -> Option<(usize, Option<Key>)> {
    let first = *bytes.first()?;
    if *pasting {
        if bytes.starts_with(PASTE_END) {
            *pasting = false;
            return Some((PASTE_END.len(), None));
        }
        return match first {
            0x1b if PASTE_END.starts_with(bytes) => None,
            b'\r' if bytes.len() == 1 => None,
            b'\r' if bytes[1] == b'\n' => Some((2, Some(Key::Pasted))),
            b'\r' | b'\n' => Some((1, Some(Key::Pasted))),
            b'\t' => Some((1, Some(Key::Char(' ')))),
            _ => letter(bytes),
        };
    }
    let key = match first {
        0x1b => return escape(bytes, pasting),
        b'\r' | b'\n' => Key::Enter,
        b'\t' => Key::Tab,
        0x08 | 0x7f => Key::Backspace,
        0x01..=0x1a => Key::Ctrl(char::from(first - 1 + b'a')),
        _ => return letter(bytes),
    };
    Some((1, Some(key)))
}

/// One UTF-8 character; anything else is dropped.
fn letter(bytes: &[u8]) -> Option<(usize, Option<Key>)> {
    let len = match bytes[0] {
        0xc2..=0xdf => 2,
        0xe0..=0xef => 3,
        0xf0..=0xf4 => 4,
        _ => 1,
    };
    let whole = &bytes[..len.min(bytes.len())];
    match std::str::from_utf8(whole) {
        Ok(text) => {
            let key = text.chars().next().filter(|c| !c.is_control());
            Some((whole.len(), key.map(Key::Char)))
        }
        // the end is missing
        Err(error) if error.error_len().is_none() && whole.len() < len => None,
        Err(_) => Some((1, None)),
    }
}

fn escape(bytes: &[u8], pasting: &mut bool) -> Option<(usize, Option<Key>)> {
    match *bytes.get(1)? {
        b'[' => {
            // function keys of the Linux console
            if bytes.get(2) == Some(&b'[') {
                return bytes.get(3).map(|_| (4, None));
            }
            let end = bytes[2..].iter().position(|b| (0x40..=0x7e).contains(b));
            let Some(end) = end.map(|end| end + 2) else {
                return (bytes.len() > SEQUENCE).then_some((bytes.len(), None));
            };
            let numbers = std::str::from_utf8(&bytes[2..end]).unwrap_or_default();
            *pasting = bytes[end] == b'~' && numbers == "200";
            Some((end + 1, sequence(numbers, bytes[end])))
        }
        b'O' => bytes.get(2).map(|&last| (3, sequence("", last))),
        0x1b => Some((1, Some(Key::Esc))),
        0x08 | 0x7f => Some((2, Some(Key::Ctrl('w')))),
        _ => letter(&bytes[1..]).map(|(used, key)| {
            let alt = match key {
                Some(Key::Char(c)) => Some(Key::Alt(c.to_ascii_lowercase())),
                _ => None,
            };
            (used + 1, alt)
        }),
    }
}

/// Arrows and the like, with Ctrl or Alt as `1;5` in front.
fn sequence(numbers: &str, last: u8) -> Option<Key> {
    let (first, modifier) = numbers.split_once(';').unwrap_or((numbers, ""));
    let word = matches!(modifier, "3" | "5" | "7");
    Some(match (last, first) {
        (b'A', _) => Key::Up,
        (b'B', _) => Key::Down,
        (b'C', _) if word => Key::WordRight,
        (b'D', _) if word => Key::WordLeft,
        (b'C', _) => Key::Right,
        (b'D', _) => Key::Left,
        (b'H', _) | (b'~', "1" | "7") => Key::Home,
        (b'F', _) | (b'~', "4" | "8") => Key::End,
        (b'~', "3") if word => Key::Alt('d'),
        (b'~', "3") => Key::Delete,
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn keys(bytes: &[u8]) -> Vec<Key> {
        let mut found = VecDeque::new();
        Decoder::default().feed(bytes, &mut found);
        // the same when it arrives byte by byte
        let mut slow = VecDeque::new();
        let mut decoder = Decoder::default();
        for byte in bytes {
            decoder.feed(&[*byte], &mut slow);
        }
        assert_eq!(found, slow);
        found.into()
    }

    #[test]
    fn plain_and_control() {
        use Key::*;
        assert_eq!(
            keys("aé日😀".as_bytes()),
            [Char('a'), Char('é'), Char('日'), Char('😀')]
        );
        assert_eq!(
            keys(b"\x01\x05\x12\t\r\x7f"),
            [Ctrl('a'), Ctrl('e'), Ctrl('r'), Tab, Enter, Backspace]
        );
        assert_eq!(keys(b"\0\x1f\xffa\xc3("), [Char('a'), Char('(')]);
    }

    #[test]
    fn sequences() {
        use Key::*;
        assert_eq!(
            keys(b"\x1b[A\x1bOB\x1b[C\x1b[1;5D\x1b[1;3C"),
            [Up, Down, Right, WordLeft, WordRight]
        );
        assert_eq!(
            keys(b"\x1b[H\x1b[4~\x1b[3~\x1bOF\x1b[7~"),
            [Home, End, Delete, End, Home]
        );
        assert_eq!(keys(b"\x1bb\x1bF\x1b\x7f"), [Alt('b'), Alt('f'), Ctrl('w')]);
        // unknown ones leave nothing behind
        assert_eq!(
            keys(b"\x1b[15~\x1b[?1;2cx\x1b[[Ay\x1b[I"),
            [Char('x'), Char('y')]
        );
    }

    #[test]
    fn the_escape_key() {
        let mut found = VecDeque::new();
        let mut decoder = Decoder::default();
        decoder.feed(b"\x1b", &mut found);
        assert!(found.is_empty());
        assert_eq!(decoder.patience(), Some(ESCAPE));
        assert_eq!(decoder.give_up(), Some(Key::Esc));
        decoder.feed(b"\x1b[1;", &mut found);
        assert_eq!(decoder.give_up(), None);
        assert_eq!(decoder.patience(), None);
        decoder.feed(&[b"\x1b[".as_slice(), &[b'1'; 40]].concat(), &mut found);
        assert!(decoder.patience().is_none() && found.is_empty());
    }

    #[test]
    fn pasted_text() {
        use Key::*;
        assert_eq!(
            keys(b"\x1b[200~a\tb\r\nc\n\x1b[31md\x1b[201~\t"),
            [Char('a'), Char(' '), Char('b'), Pasted, Char('c'), Pasted]
                .into_iter()
                .chain("[31md".chars().map(Char))
                .chain([Tab])
                .collect::<Vec<_>>()
        );
    }

    /// A slow connection may stop anywhere, for as long as it likes.
    #[test]
    fn a_paste_that_stalls() {
        let bytes = "\x1b[200~é one\r\ntwo\r\x1b[201~\t".as_bytes();
        let whole = keys(bytes);
        for at in 1..bytes.len() {
            let mut found = VecDeque::new();
            let mut decoder = Decoder::default();
            decoder.feed(&bytes[..at], &mut found);
            if at > 2 {
                // time enough, and none is up inside the text
                assert!(decoder.patience().is_none_or(|time| time == BEGUN), "{at}");
                assert_eq!(decoder.patience().is_some(), at < 6, "{at}");
            }
            decoder.feed(&bytes[at..], &mut found);
            assert_eq!(found, whole, "{at}");
        }
    }

    #[test]
    fn a_paste_without_its_end() {
        use Key::*;
        let mut found = VecDeque::new();
        let mut decoder = Decoder::default();
        decoder.feed(b"\x1b[200~a\x03b\x1b[20", &mut found);
        // in the text it is rubbish, alone it is a key
        assert_eq!(found, [Char('a'), Char('b')]);
        decoder.feed(b"\x03", &mut found);
        decoder.feed(b"\r", &mut found);
        assert_eq!(found, [Char('a'), Char('b'), Ctrl('c'), Enter]);
    }
}
