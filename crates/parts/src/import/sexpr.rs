//! S-expressions as KiCad writes them. A damaged file gives an error with its line, never a panic.

use std::borrow::Cow;

/// Lists deeper than this are no board (KiCad's own files reach about 12).
const DEEP: usize = 64;

#[derive(Clone, Debug, PartialEq)]
pub enum Node<'a> {
    Atom(Cow<'a, str>),
    List(Vec<Node<'a>>),
}

impl<'a> Node<'a> {
    pub fn text(&self) -> Option<&str> {
        match self {
            Node::Atom(s) => Some(s),
            Node::List(_) => None,
        }
    }

    pub fn number(&self) -> Option<f64> {
        self.text()?.parse().ok().filter(|v: &f64| v.is_finite())
    }

    pub fn list(&self) -> &[Node<'a>] {
        match self {
            Node::Atom(_) => &[],
            Node::List(l) => l,
        }
    }

    /// The first word of a list.
    pub fn head(&self) -> &str {
        self.list().first().and_then(Node::text).unwrap_or("")
    }

    /// Every list inside this one that starts with `head`.
    pub fn all<'s>(&'s self, head: &'s str) -> impl Iterator<Item = &'s Node<'a>> {
        self.list().iter().filter(move |n| n.head() == head)
    }

    pub fn find(&self, head: &str) -> Option<&Node<'a>> {
        self.list().iter().find(|n| n.head() == head)
    }

    /// The word after the head.
    pub fn word(&self) -> Option<&str> {
        self.list().get(1).and_then(Node::text)
    }

    /// The word after `head` in the list inside this one, `(layer "F.Cu")`.
    pub fn value(&self, head: &str) -> Option<&str> {
        self.find(head)?.word()
    }

    /// The numbers after the head; words in between are skipped.
    pub fn numbers(&self) -> Vec<f64> {
        self.list()
            .iter()
            .skip(1)
            .filter_map(Node::number)
            .collect()
    }

    /// `(start 1 2)` inside this list.
    pub fn point(&self, head: &str) -> Option<[f64; 2]> {
        match self.find(head)?.numbers()[..] {
            [x, y, ..] => Some([x, y]),
            _ => None,
        }
    }
}

pub struct Reader<'a> {
    text: &'a str,
    at: usize,
}

impl<'a> Reader<'a> {
    pub fn new(text: &'a str) -> Self {
        let text = text.strip_prefix('\u{feff}').unwrap_or(text);
        Self { text, at: 0 }
    }

    fn line(&self) -> usize {
        let upto = &self.text.as_bytes()[..self.at.min(self.text.len())];
        1 + upto.iter().filter(|&&c| c == b'\n').count()
    }

    fn cut_off(&self) -> String {
        format!(
            "the file ends in the middle of a list (line {}): it is cut off or damaged",
            self.line()
        )
    }

    fn peek(&mut self) -> Option<u8> {
        let b = self.text.as_bytes();
        loop {
            match b.get(self.at)? {
                c if c.is_ascii_whitespace() => self.at += 1,
                // a comment, only as the first thing on its line
                b'#' if b[..self.at]
                    .iter()
                    .rev()
                    .take_while(|&&c| c != b'\n')
                    .all(u8::is_ascii_whitespace) =>
                {
                    self.at = b[self.at..]
                        .iter()
                        .position(|&c| c == b'\n')
                        .map_or(b.len(), |n| self.at + n);
                }
                &c => return Some(c),
            }
        }
    }

    /// Steps into a list and gives its head.
    pub fn enter(&mut self) -> Result<Cow<'a, str>, String> {
        match self.peek() {
            Some(b'(') => self.at += 1,
            Some(_) => return Err(format!("line {}: a list was expected", self.line())),
            None => return Err(self.cut_off()),
        }
        match self.peek() {
            Some(b'(' | b')') => Err(format!("line {}: a list without a name", self.line())),
            Some(_) => self.atom(),
            None => Err(self.cut_off()),
        }
    }

    /// The head of the next list inside the one entered, without reading it; `None` at its end.
    /// Words in between are passed over.
    pub fn next_head(&mut self) -> Result<Option<Cow<'a, str>>, String> {
        loop {
            match self.peek() {
                None => return Err(self.cut_off()),
                Some(b')') => {
                    self.at += 1;
                    return Ok(None);
                }
                Some(b'(') => {
                    let back = self.at;
                    let head = self.enter()?;
                    self.at = back;
                    return Ok(Some(head));
                }
                Some(_) => {
                    self.atom()?;
                }
            }
        }
    }

    pub fn node(&mut self) -> Result<Node<'a>, String> {
        self.deeper(0)
    }

    fn deeper(&mut self, depth: usize) -> Result<Node<'a>, String> {
        if depth > DEEP {
            return Err(format!("line {}: lists too deep", self.line()));
        }
        match self.peek() {
            None => Err(self.cut_off()),
            Some(b'(') => {
                self.at += 1;
                let mut out = Vec::new();
                loop {
                    match self.peek() {
                        None => return Err(self.cut_off()),
                        Some(b')') => {
                            self.at += 1;
                            return Ok(Node::List(out));
                        }
                        Some(_) => out.push(self.deeper(depth + 1)?),
                    }
                }
            }
            Some(b')') => Err(format!("line {}: one bracket too many", self.line())),
            Some(_) => Ok(Node::Atom(self.atom()?)),
        }
    }

    /// Passes over one list without keeping it.
    pub fn skip(&mut self) -> Result<(), String> {
        let mut open = 0;
        loop {
            match self.peek() {
                None => return Err(self.cut_off()),
                Some(b'(') => {
                    self.at += 1;
                    open += 1;
                }
                Some(b')') => {
                    self.at += 1;
                    open -= 1;
                    if open <= 0 {
                        return Ok(());
                    }
                }
                Some(_) => {
                    self.atom()?;
                }
            }
        }
    }

    fn atom(&mut self) -> Result<Cow<'a, str>, String> {
        let b = self.text.as_bytes();
        let start = self.at;
        match b[start] {
            b'"' => {
                let mut end = start + 1;
                let mut escaped = false;
                loop {
                    match b.get(end) {
                        None => return Err(self.cut_off()),
                        Some(b'"') => break,
                        Some(b'\\') => {
                            escaped = true;
                            end += 2;
                        }
                        Some(_) => end += 1,
                    }
                }
                self.at = end + 1;
                let raw = self.text.get(start + 1..end).unwrap_or("");
                Ok(if escaped {
                    Cow::Owned(unescape(raw))
                } else {
                    Cow::Borrowed(raw)
                })
            }
            // embedded files: one long word between bars
            b'|' => {
                let end = b[start + 1..].iter().position(|&c| c == b'|');
                let end = start + 1 + end.ok_or_else(|| self.cut_off())?;
                self.at = end + 1;
                Ok(Cow::Borrowed(&self.text[start + 1..end]))
            }
            _ => {
                let stop = |c: &u8| c.is_ascii_whitespace() || matches!(c, b'(' | b')' | b'"');
                let len = b[start..].iter().position(stop);
                self.at = len.map_or(b.len(), |n| start + n);
                Ok(Cow::Borrowed(&self.text[start..self.at]))
            }
        }
    }
}

fn unescape(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    let mut it = raw.chars();
    while let Some(c) = it.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        match it.next() {
            Some('n') => out.push('\n'),
            Some('t') => out.push('\t'),
            Some('r') => out.push('\r'),
            Some(c) => out.push(c),
            None => {}
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn words_strings_and_lists() {
        let mut r = Reader::new("# note\n(a \"x \\\"y\\\" (z)\" 1.5 (b -2 3) |QUJD\nRA==| c)");
        let n = r.node().unwrap();
        assert_eq!(n.head(), "a");
        assert_eq!(n.word(), Some("x \"y\" (z)"));
        assert_eq!(n.point("b"), Some([-2.0, 3.0]));
        assert_eq!(n.list()[4].text(), Some("QUJD\nRA=="));
        assert_eq!(n.list().len(), 6);
    }

    #[test]
    fn damage_is_an_error_with_a_line() {
        for bad in ["", "(a", "(a \"b", "(a \"b\\", "(a |b", ")", "(((", "a"] {
            let mut r = Reader::new(bad);
            assert!(r.enter().and_then(|_| r.skip()).is_err(), "{bad:?}");
        }
        let deep = "(".repeat(100_000);
        assert!(Reader::new(&deep).node().is_err());
        assert!(Reader::new("(a\n(b\n")
            .node()
            .unwrap_err()
            .contains("line 3"));
    }
}
