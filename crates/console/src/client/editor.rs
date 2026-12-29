//! The line being typed.

use super::history::History;
use super::keys::Key;
use crate::text::{cell, shared};
use crate::words;

/// What the console must do after a key.
#[derive(Debug, PartialEq)]
pub enum Act {
    Edited,
    Run(String),
    Complete,
    /// Ctrl+C with nothing typed.
    Nothing,
    Leave,
    Clear,
    Suspend,
}

#[derive(Default)]
pub struct Editor {
    pub line: String,
    /// Cursor in bytes.
    pub at: usize,
    pub history: History,
    /// Shown history line and what was typed before.
    recall: Option<(usize, String)>,
    /// Last text cut out.
    cut: String,
    search: Option<Search>,
}

struct Search {
    text: String,
    /// History line shown.
    hit: Option<usize>,
    /// Line and cursor before the search.
    before: (String, usize),
}

impl Editor {
    pub fn new(history: History) -> Self {
        Self {
            history,
            ..Self::default()
        }
    }

    pub fn prompt(&self) -> String {
        match &self.search {
            None => "❯ ".into(),
            Some(search) if search.hit.is_none() && !search.text.is_empty() => {
                format!("not found \"{}\": ", search.text)
            }
            Some(search) => format!("search \"{}\": ", search.text),
        }
    }

    fn set(&mut self, line: String) {
        self.at = line.len();
        self.line = line;
    }

    /// Something typed, or a search.
    pub fn busy(&self) -> bool {
        self.search.is_some() || !self.line.is_empty()
    }

    /// Edit this line instead.
    pub fn put(&mut self, line: String) {
        self.take();
        self.set(line);
    }

    fn take(&mut self) -> String {
        self.at = 0;
        self.recall = None;
        self.search = None;
        std::mem::take(&mut self.line)
    }

    pub fn press(&mut self, key: Key) -> Act {
        let key = match self.search.take() {
            Some(search) => match self.searching(search, key) {
                Some(key) => key,
                None => return Act::Edited,
            },
            None => key,
        };
        match key {
            Key::Char(c) => {
                self.line.insert(self.at, c);
                self.at += c.len_utf8();
            }
            Key::Enter | Key::Pasted => return Act::Run(self.take()),
            Key::Tab => return Act::Complete,
            Key::Ctrl('c') if self.line.is_empty() => return Act::Nothing,
            Key::Ctrl('c') => drop(self.take()),
            Key::Ctrl('d') if self.line.is_empty() => return Act::Leave,
            Key::Ctrl('l') => return Act::Clear,
            Key::Ctrl('z') => return Act::Suspend,
            Key::Ctrl('r') => {
                self.search = Some(Search {
                    text: String::new(),
                    hit: None,
                    before: (self.line.clone(), self.at),
                });
            }
            Key::Left | Key::Ctrl('b') => self.at = self.left(),
            Key::Right | Key::Ctrl('f') => self.at = self.right(),
            Key::Home | Key::Ctrl('a') => self.at = 0,
            Key::End | Key::Ctrl('e') => self.at = self.line.len(),
            Key::WordLeft | Key::Alt('b') => self.at = self.word_left(char::is_alphanumeric),
            Key::WordRight | Key::Alt('f') => self.at = self.word_right(),
            Key::Backspace => {
                let to = self.at;
                self.at = self.left();
                self.line.drain(self.at..to);
            }
            Key::Delete | Key::Ctrl('d') => {
                let to = self.right();
                self.line.drain(self.at..to);
            }
            Key::Ctrl('w') => self.cut_back(self.word_left(|c| !c.is_whitespace())),
            Key::Ctrl('u') => self.cut_back(0),
            Key::Ctrl('k') => self.cut = self.line.split_off(self.at),
            Key::Alt('d') => self.cut = self.line.drain(self.at..self.word_right()).collect(),
            Key::Ctrl('y') => {
                self.line.insert_str(self.at, &self.cut);
                self.at += self.cut.len();
            }
            Key::Up | Key::Ctrl('p') => self.older(),
            Key::Down | Key::Ctrl('n') => self.newer(),
            Key::Ctrl(_)
            | Key::Alt(_)
            | Key::Esc
            | Key::Ground(_)
            | Key::Row(_)
            | Key::Kitty(_) => {}
        }
        Act::Edited
    }

    fn cut_back(&mut self, to: usize) {
        self.cut = self.line.drain(to..self.at).collect();
        self.at = to;
    }

    /// Start of the character before the cursor, accents included.
    fn left(&self) -> usize {
        let mut before = self.line[..self.at].char_indices().rev();
        before.find(|&(_, c)| cell(c) > 0).map_or(0, |(at, _)| at)
    }

    fn right(&self) -> usize {
        let mut after = self.line[self.at..].char_indices().skip(1);
        after
            .find(|&(_, c)| cell(c) > 0)
            .map_or(self.line.len(), |(at, _)| self.at + at)
    }

    fn word_left(&self, inside: impl Fn(char) -> bool) -> usize {
        let before = self.line[..self.at].trim_end_matches(|c| !inside(c));
        before.trim_end_matches(&inside).len()
    }

    fn word_right(&self) -> usize {
        let after = self.line[self.at..].trim_start_matches(|c: char| !c.is_alphanumeric());
        self.line.len() - after.trim_start_matches(char::is_alphanumeric).len()
    }

    fn older(&mut self) {
        let shown = self
            .recall
            .as_ref()
            .map_or(self.history.lines.len(), |it| it.0);
        let Some(line) = shown
            .checked_sub(1)
            .and_then(|at| self.history.lines.get(at))
        else {
            return;
        };
        let line = line.clone();
        let typed = match self.recall.take() {
            Some((_, typed)) => typed,
            None => std::mem::take(&mut self.line),
        };
        self.recall = Some((shown - 1, typed));
        self.set(line);
    }

    fn newer(&mut self) {
        let Some((shown, typed)) = self.recall.take() else {
            return;
        };
        match self.history.lines.get(shown + 1).cloned() {
            Some(line) => {
                self.recall = Some((shown + 1, typed));
                self.set(line);
            }
            None => self.set(typed),
        }
    }

    /// A key during Ctrl+R; given back if it ends the search.
    fn searching(&mut self, mut search: Search, key: Key) -> Option<Key> {
        let newest = self.history.lines.len();
        let from = match key {
            Key::Char(c) => {
                search.text.push(c);
                search.hit.map_or(newest, |hit| hit + 1)
            }
            Key::Backspace => {
                search.text.pop();
                newest
            }
            Key::Ctrl('r') => search.hit.unwrap_or(newest),
            Key::Esc | Key::Ctrl('g' | 'c') => {
                (self.line, self.at) = search.before;
                return None;
            }
            _ => return Some(key),
        };
        let wanted = search.text.to_lowercase();
        let lines = &self.history.lines;
        let place = |at: usize| {
            let line = &lines[at];
            // a repeat of what is shown is no news
            let repeat = key == Key::Ctrl('r') && *line == self.line;
            let place = line.to_lowercase().find(&wanted)?;
            (!wanted.is_empty() && !repeat).then_some((at, place))
        };
        match (0..from).rev().find_map(place) {
            Some((at, place)) => {
                search.hit = Some(at);
                self.line = lines[at].clone();
                self.at = place;
                while !self.line.is_char_boundary(self.at) {
                    self.at -= 1;
                }
            }
            // stay on the oldest one
            None if key == Key::Ctrl('r') => {}
            None => {
                search.hit = None;
                (self.line, self.at) = search.before.clone();
            }
        }
        self.search = Some(search);
        None
    }

    /// Put in what the words have in common; gives them back if that is nothing new, or not even begun.
    pub fn complete(&mut self, start: usize, mut words: Vec<String>) -> Vec<String> {
        let Some(typed) = self.line.get(start..self.at) else {
            return Vec::new();
        };
        let begun = !typed.is_empty();
        let Some(first) = words.first() else {
            return words;
        };
        let new = if words.len() == 1 {
            let whole = !first.trim_end_matches(['"', '\'']).ends_with(['/', '.']);
            let space = whole && !self.line[self.at..].starts_with(' ');
            format!("{first}{}", if space { " " } else { "" })
        } else {
            let common = shared(&words);
            let plain = |text: &str| {
                words::scan(text)
                    .words
                    .pop()
                    .map_or(String::new(), |it| it.1)
            };
            let (old, new) = (plain(typed), plain(common));
            if new.len() <= old.len() {
                return words;
            }
            // no quote before it is needed, unless the user began with one
            if words::quote(&new) == new && !typed.starts_with(['"', '\'']) {
                new
            } else {
                common.to_owned()
            }
        };
        self.line.replace_range(start..self.at, &new);
        self.at = start + new.len();
        if begun || words.len() == 1 {
            words.clear();
        }
        words
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn editor(history: &[&str]) -> Editor {
        let mut kept = History::open(None);
        for line in history {
            kept.add(line).unwrap();
        }
        Editor::new(kept)
    }

    fn typed(editor: &mut Editor, text: &str) {
        for c in text.chars() {
            assert_eq!(editor.press(Key::Char(c)), Act::Edited);
        }
    }

    /// The line with `|` at the cursor.
    fn shown(editor: &Editor) -> String {
        format!(
            "{}|{}",
            &editor.line[..editor.at],
            &editor.line[editor.at..]
        )
    }

    #[test]
    fn moving_and_cutting() {
        let mut editor = editor(&[]);
        typed(&mut editor, "set line.z0 75");
        for (key, expected) in [
            (Key::Left, "set line.z0 7|5"),
            (Key::Ctrl('a'), "|set line.z0 75"),
            (Key::WordRight, "set| line.z0 75"),
            (Key::WordRight, "set line|.z0 75"),
            (Key::Ctrl('e'), "set line.z0 75|"),
            (Key::WordLeft, "set line.z0 |75"),
            (Key::Ctrl('w'), "set |75"),
            (Key::Ctrl('y'), "set line.z0 |75"),
            (Key::Ctrl('k'), "set line.z0 |"),
            (Key::Ctrl('u'), "|"),
            (Key::Ctrl('y'), "set line.z0 |"),
            (Key::Backspace, "set line.z0|"),
            (Key::Home, "|set line.z0"),
            (Key::Delete, "|et line.z0"),
            (Key::Ctrl('d'), "|t line.z0"),
            (Key::Alt('d'), "| line.z0"),
            (Key::Ctrl('c'), "|"),
        ] {
            assert_eq!(editor.press(key), Act::Edited);
            assert_eq!(shown(&editor), expected, "{key:?}");
        }
        assert_eq!(editor.press(Key::Ctrl('c')), Act::Nothing);
        assert_eq!(editor.press(Key::Ctrl('d')), Act::Leave);
        for key in [
            Key::Left,
            Key::Right,
            Key::Backspace,
            Key::Delete,
            Key::Up,
            Key::Down,
        ] {
            assert_eq!(editor.press(key), Act::Edited);
        }
    }

    #[test]
    fn accents_and_wide_letters() {
        let mut editor = editor(&[]);
        typed(&mut editor, "e\u{301}日x");
        editor.press(Key::Left);
        editor.press(Key::Left);
        assert_eq!(shown(&editor), "e\u{301}|日x");
        editor.press(Key::Left);
        assert_eq!(shown(&editor), "|e\u{301}日x");
        editor.press(Key::Right);
        editor.press(Key::Backspace);
        assert_eq!(shown(&editor), "|日x");
    }

    #[test]
    fn arrows_walk_the_history() {
        let mut editor = editor(&["one", "two"]);
        typed(&mut editor, "dra");
        for (key, line) in [
            (Key::Up, "two"),
            (Key::Up, "one"),
            (Key::Up, "one"),
            (Key::Down, "two"),
            (Key::Down, "dra"),
            (Key::Down, "dra"),
            (Key::Up, "two"),
        ] {
            editor.press(key);
            assert_eq!(editor.line, line);
        }
        assert_eq!(editor.press(Key::Enter), Act::Run("two".into()));
        editor.press(Key::Up);
        assert_eq!(editor.line, "two");
    }

    #[test]
    fn searching_back() {
        let mut editor = editor(&["load a.s2p", "set line.z0 75", "load b.s2p", "save"]);
        typed(&mut editor, "dr");
        editor.press(Key::Ctrl('r'));
        typed(&mut editor, "LO");
        assert_eq!(editor.prompt(), "search \"LO\": ");
        assert_eq!(shown(&editor), "|load b.s2p");
        editor.press(Key::Ctrl('r'));
        assert_eq!(shown(&editor), "|load a.s2p");
        editor.press(Key::Ctrl('r'));
        assert_eq!(shown(&editor), "|load a.s2p");
        typed(&mut editor, "x");
        assert_eq!(editor.prompt(), "not found \"LOx\": ");
        assert_eq!(shown(&editor), "dr|");
        editor.press(Key::Backspace);
        assert_eq!(shown(&editor), "|load b.s2p");
        editor.press(Key::Esc);
        assert_eq!(
            (editor.prompt(), shown(&editor)),
            ("❯ ".into(), "dr|".into())
        );

        editor.press(Key::Ctrl('r'));
        typed(&mut editor, "z0");
        assert_eq!(shown(&editor), "set line.|z0 75");
        editor.press(Key::End);
        assert_eq!(
            (editor.prompt(), shown(&editor)),
            ("❯ ".into(), "set line.z0 75|".into())
        );
        editor.press(Key::Ctrl('r'));
        typed(&mut editor, "sav");
        assert_eq!(editor.press(Key::Enter), Act::Run("save".into()));
    }

    #[test]
    fn completing() {
        let mut editor = editor(&[]);
        let words = |list: &[&str]| list.iter().map(|word| word.to_string()).collect::<Vec<_>>();
        typed(&mut editor, "lo");
        assert!(editor.complete(0, words(&["load"])).is_empty());
        assert_eq!(shown(&editor), "load |");
        typed(&mut editor, "my");
        assert!(editor
            .complete(5, words(&["\"my dir/\"", "\"my file\""]))
            .is_empty());
        assert_eq!(shown(&editor), "load \"my |");
        let list = words(&["\"my dir/\"", "\"my file\""]);
        assert_eq!(editor.complete(5, list.clone()), list);
        editor.complete(5, words(&["\"my dir/\""]));
        assert_eq!(shown(&editor), "load \"my dir/\"|");
        // a quote only where the shared part needs one
        editor.press(Key::Ctrl('w'));
        editor.press(Key::Ctrl('w'));
        let other = words(&["\"my file\"", "\"line.s2p\""]);
        assert_eq!(editor.complete(5, other.clone()), other);
        assert_eq!(shown(&editor), "load |");
        let list = words(&["\"line a\"", "\"line.s2p\""]);
        // nothing typed yet, so the words are news as well
        assert_eq!(editor.complete(5, list.clone()), list);
        assert_eq!(shown(&editor), "load line|");
        editor.press(Key::Ctrl('w'));
        typed(&mut editor, "l");
        assert!(editor.complete(5, list.clone()).is_empty());
        assert_eq!(shown(&editor), "load line|");
        assert_eq!(editor.complete(5, list.clone()), list);
        editor.press(Key::Ctrl('w'));
        typed(&mut editor, "\"l");
        editor.complete(5, list);
        assert_eq!(shown(&editor), "load \"line|");
        // in the middle of a line, and nothing sensible
        editor.press(Key::Home);
        editor.press(Key::Right);
        editor.complete(0, words(&["list"]));
        assert_eq!(shown(&editor), "list |oad \"line");
        assert!(editor.complete(0, vec![]).is_empty());
        assert!(editor.complete(99, words(&["x"])).is_empty());
    }

    #[test]
    fn no_key_breaks_the_line() {
        use crate::text::cells;
        let keys: Vec<Key> = "aZ é日\u{301}😀\"'\\#/.İ"
            .chars()
            .map(Key::Char)
            .chain("abdefgkrnpuwycq".chars().map(Key::Ctrl))
            .chain("bdfx".chars().map(Key::Alt))
            .chain([
                Key::Left,
                Key::Right,
                Key::Home,
                Key::End,
                Key::Up,
                Key::Down,
            ])
            .chain([Key::WordLeft, Key::WordRight, Key::Backspace, Key::Delete])
            .chain([Key::Esc, Key::Enter, Key::Tab])
            .collect();
        let mut editor = editor(&["load é.s2p", "İİ日 x", "set \"my a\" 1"]);
        let mut random = 1u32;
        for _ in 0..200_000 {
            random = random.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            let key = keys[(random >> 16) as usize % keys.len()];
            match editor.press(key) {
                Act::Run(line) => editor.history.add(&line).unwrap(),
                Act::Complete => {
                    let start = editor.line[..editor.at].rfind(' ').map_or(0, |at| at + 1);
                    let words = ["é a", "éb", "日\"x"].map(str::to_owned).to_vec();
                    let words = crate::words::quote_all(words);
                    editor.complete(start, words[random as usize % 3..].to_vec());
                }
                _ => {}
            }
            assert!(
                editor.line.is_char_boundary(editor.at),
                "{key:?} {}",
                editor.line
            );
            assert!(cells(&editor.prompt()) > 0);
        }
    }
}
