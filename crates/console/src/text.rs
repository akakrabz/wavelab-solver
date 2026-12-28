//! Text on a terminal: width, wrapping and what must not reach it.

use unicode_width::UnicodeWidthChar;

/// Columns a character takes.
pub fn cell(c: char) -> usize {
    c.width().unwrap_or(0)
}

pub fn cells(text: &str) -> usize {
    text.chars().map(cell).sum()
}

/// Where a text goes that was too far to the right.
const NEAR: usize = 4;

/// Break a line at spaces; the rest lines up with its last column of text.
///
/// If that column leaves it too little room, the text goes below what is in front of it.
pub fn wrap(line: &str, width: usize) -> Vec<String> {
    if cells(line) <= width || line.contains('\t') {
        return vec![line.to_owned()];
    }
    let text = line.trim_start_matches(' ');
    let lead = line.len() - text.len();
    let near = NEAR.min(width / 4);
    if lead * 2 >= width {
        return fold(&" ".repeat(near), text, near, width);
    }
    let Some(gap) = text.find("  ") else {
        return fold(&line[..lead], text, lead, width);
    };
    let last = text[gap..].trim_start_matches(' ');
    let front = &line[..line.len() - last.len()];
    let column = cells(front);
    if column * 5 <= width * 3 {
        return fold(front, last, column, width);
    }
    let front = front.trim_end();
    let mut lines = fold(&front[..lead], &front[lead..], lead, width);
    lines.extend(fold(&" ".repeat(near), last, near, width));
    lines
}

/// Break `text` behind `front`; its later lines start in column `hang`.
fn fold(front: &str, text: &str, hang: usize, width: usize) -> Vec<String> {
    let room = width.saturating_sub(hang);
    let mut lines = Vec::new();
    let mut front = front.to_owned();
    let mut rest = text;
    while !rest.is_empty() {
        let (line, more) = rest.split_at(cut(rest, room));
        lines.push(front + line.trim_end());
        rest = more.trim_start_matches(' ');
        front = " ".repeat(hang);
    }
    lines
}

/// End of the part that fits in `room`, at a space if there is one.
fn cut(text: &str, room: usize) -> usize {
    let mut used = 0;
    let mut space = None;
    let mut inked = false;
    for (at, c) in text.char_indices() {
        if c == ' ' && inked {
            space = Some(at);
        }
        inked |= c != ' ';
        used += cell(c);
        if used > room {
            return space.unwrap_or(if at == 0 { c.len_utf8() } else { at });
        }
    }
    text.len()
}

/// Shorten to one row.
pub fn fit(text: &str, width: usize) -> String {
    shorten(text, width, "…")
}

/// Shorten to one row, with `mark` where something is left out.
pub fn shorten(text: &str, width: usize, mark: &str) -> String {
    if cells(text) <= width {
        return text.to_owned();
    }
    let mut used = cells(mark);
    if used > width {
        return String::new();
    }
    let fits = |&c: &char| {
        used += cell(c);
        used <= width
    };
    let mut short: String = text.chars().take_while(fits).collect();
    short += mark;
    short
}

/// Beginning that all words have in common.
pub fn shared(words: &[String]) -> &str {
    let first = words.first().map_or("", String::as_str);
    words.iter().fold(first, |shared, word| {
        let pairs = shared.char_indices().zip(word.chars());
        let last = pairs.take_while(|&((_, a), b)| a == b).last();
        &shared[..last.map_or(0, |((at, c), _)| at + c.len_utf8())]
    })
}

/// Take out everything that could steer a terminal; tabs and newlines stay.
pub fn clean(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut line = 0;
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '\n' => {
                out.push(c);
                line = out.len();
            }
            '\t' => out.push(c),
            // a program going back to write over its line
            '\r' => {
                if chars
                    .peek()
                    .is_some_and(|&next| !matches!(next, '\n' | '\r'))
                {
                    out.truncate(line);
                }
            }
            '\x1b' => match chars.next_if(|&next| next != '\n' && next != '\x1b') {
                Some('[') => control(&mut chars),
                Some(']' | 'P' | 'X' | '^' | '_') => string(&mut chars),
                Some(' '..='/') => {
                    while chars.next_if(|next| (' '..='/').contains(next)).is_some() {}
                    chars.next_if(|next| ('0'..='~').contains(next));
                }
                _ => {}
            },
            '\u{9b}' => control(&mut chars),
            '\u{90}' | '\u{98}' | '\u{9d}'..='\u{9f}' => string(&mut chars),
            // these reorder the text around them
            '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}' => {}
            c if c.is_control() => {}
            c => out.push(c),
        }
    }
    out
}

type Chars<'a> = std::iter::Peekable<std::str::Chars<'a>>;

/// Colours, cursor moves: parameters, then one letter.
fn control(chars: &mut Chars) {
    while chars.next_if(|next| (' '..='?').contains(next)).is_some() {}
    chars.next_if(|next| ('@'..='~').contains(next));
}

/// Titles, links and the like: up to a terminator or the end of the line.
fn string(chars: &mut Chars) {
    while let Some(c) = chars.next_if(|&next| next != '\n') {
        match c {
            '\x07' | '\u{9c}' => return,
            '\x1b' => {
                chars.next_if_eq(&'\\');
                return;
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wrapping_keeps_the_column() {
        let line = "  load FILE   Open a design or a measured file";
        assert_eq!(wrap(line, 80), [line]);
        assert_eq!(
            wrap(line, 30),
            [
                "  load FILE   Open a design or",
                "              a measured file"
            ]
        );
        assert_eq!(
            wrap(line, 22),
            ["  load FILE", "    Open a design or a", "    measured file"]
        );
        // on its own below a long name
        let below = format!("{}Change one value step by step", " ".repeat(22));
        assert_eq!(wrap(&below, 60), [below.as_str()]);
        assert_eq!(wrap(&below, 40), ["    Change one value step by step"]);
        assert_eq!(
            wrap(&below, 30),
            ["    Change one value step by", "    step"]
        );
        assert_eq!(wrap("one two three", 7), ["one two", "three"]);
        assert_eq!(wrap("abcdefgh", 3), ["abc", "def", "gh"]);
        assert_eq!(wrap("日本語", 3), ["日", "本", "語"]);
        assert_eq!(wrap("日本", 1), ["日", "本"]);
        for width in 0..40 {
            let words: String = wrap(line, width).concat();
            assert_eq!(words.replace(' ', ""), line.replace(' ', ""), "{width}");
        }
    }

    #[test]
    fn a_very_long_line() {
        let start = std::time::Instant::now();
        assert_eq!(wrap(&"x".repeat(4_000_000), 80).len(), 50_000);
        assert!(start.elapsed().as_secs() < 5);
    }

    #[test]
    fn fitting() {
        assert_eq!(fit("abc", 3), "abc");
        assert_eq!(fit("abcd", 3), "ab…");
        assert_eq!(fit("日本語", 4), "日…");
    }

    #[test]
    fn sharing() {
        let shared = |words: &[&str]| {
            let words: Vec<String> = words.iter().map(|word| word.to_string()).collect();
            shared(&words).to_owned()
        };
        assert_eq!(shared(&["line.z0", "line.er", "lin"]), "lin");
        // the same first byte, but another letter
        assert_eq!(shared(&["aé", "aè"]), "a");
        assert_eq!(shared(&["a", "b"]), "");
        assert_eq!(shared(&[]), "");
    }

    #[test]
    fn nothing_steers_the_terminal() {
        for (dirty, plain) in [
            ("\x1b[31mred\x1b[0m\n", "red\n"),
            ("\x1b[2J\x1b[H\x1b[?1049hx", "x"),
            ("\x1b]0;title\x07x\x1b]8;;http://a\x1b\\link", "xlink"),
            ("\x1b]52;c;ZXZpbA==\nnext", "\nnext"),
            ("\x1bP1$q\x1b\\x\x1b(Bx\x1bcx", "xxx"),
            ("\u{9b}31mx\u{9d}0;t\u{9c}y", "xy"),
            ("a\x07b\x08c\0d\x7f", "abcd"),
            ("10 %\r20 %\r30 %", "30 %"),
            ("a\r\nb\r", "a\nb"),
            ("a\tb", "a\tb"),
            ("x\u{202e}y", "xy"),
            ("end\x1b", "end"),
            ("end\x1b[", "end"),
            ("\x1b\x1b[31mx", "x"),
            ("Ω │ 日本", "Ω │ 日本"),
        ] {
            assert_eq!(clean(dirty), plain, "{dirty:?}");
        }
    }
}
