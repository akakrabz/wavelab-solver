//! One typed line into words.

use std::path::PathBuf;

/// Words with their start, and what is still open at the end.
pub(crate) struct Scan {
    pub words: Vec<(usize, String)>,
    /// Quote that never closed, and where it is.
    pub quote: Option<(usize, char)>,
    /// The last word touches the end of the line.
    pub in_word: bool,
    pub comment: bool,
}

pub(crate) fn scan(line: &str) -> Scan {
    let mut words = Vec::new();
    let mut word: Option<(usize, String)> = None;
    let mut quote: Option<(usize, char)> = None;
    let mut comment = false;
    let mut chars = line.char_indices().peekable();
    while let Some((at, c)) = chars.next() {
        if quote.is_none() {
            if c.is_whitespace() {
                words.extend(word.take());
                continue;
            }
            if c == '#' && word.is_none() {
                comment = true;
                break;
            }
        }
        let text = &mut word.get_or_insert((at, String::new())).1;
        match (quote, c) {
            (Some((_, open)), _) if c == open => quote = None,
            (Some((_, '"')), '\\') => {
                let escaped = chars.next_if(|&(_, next)| matches!(next, '"' | '\\'));
                text.push(escaped.map_or('\\', |(_, next)| next));
            }
            (Some(_), _) => text.push(c),
            (None, '"' | '\'') => quote = Some((at, c)),
            (None, '\\') => text.push(chars.next().map_or('\\', |(_, next)| next)),
            (None, _) => text.push(c),
        }
    }
    let in_word = word.is_some();
    words.extend(word);
    Scan {
        words,
        quote,
        in_word,
        comment,
    }
}

/// Split at spaces; quotes keep them, `#` starts a comment, `\` escapes.
///
/// An empty line or a comment gives no words.
pub fn split(line: &str) -> Result<Vec<String>, String> {
    let scan = scan(line);
    if let Some((at, quote)) = scan.quote {
        let rest = &line[at..];
        let shown: String = rest.chars().take(30).collect();
        let more = if shown.len() < rest.len() { "…" } else { "" };
        return Err(format!(
            "The quote before {}{more} is not closed. Put another {quote} where the name ends.",
            &shown[1..]
        ));
    }
    Ok(scan.words.into_iter().map(|(_, word)| word).collect())
}

/// Quote a word so [`split`] gives it back.
pub fn quote(word: &str) -> String {
    quote_all(vec![word.to_owned()]).remove(0)
}

/// The same quoting for every word, so that they still share their beginning.
pub(crate) fn quote_all(words: Vec<String>) -> Vec<String> {
    let special = |c: char| c.is_whitespace() || matches!(c, '"' | '\'' | '\\');
    if words
        .iter()
        .all(|word| !word.is_empty() && !word.starts_with('#') && !word.contains(special))
    {
        return words;
    }
    let any = |set: &[char]| words.iter().any(|word| word.contains(set));
    let single = any(&['"', '\\']) && !any(&['\'']);
    let close = |word: &String| {
        if single {
            format!("'{word}'")
        } else {
            format!("\"{}\"", word.replace('\\', "\\\\").replace('"', "\\\""))
        }
    };
    words.iter().map(close).collect()
}

/// The path a word names; a leading `~` is the home directory.
pub(crate) fn path(word: &str) -> PathBuf {
    if let Some(rest) = word.strip_prefix('~') {
        if rest.is_empty() || rest.starts_with('/') {
            if let Some(home) = std::env::var_os("HOME").filter(|home| !home.is_empty()) {
                return PathBuf::from(home).join(rest.trim_start_matches('/'));
            }
        }
    }
    PathBuf::from(word)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn words(line: &str) -> Vec<String> {
        split(line).unwrap()
    }

    #[test]
    fn spaces_and_quotes() {
        assert_eq!(words("  set line.z0   75 "), ["set", "line.z0", "75"]);
        assert_eq!(words("load 'my file'.s2p"), ["load", "my file.s2p"]);
        assert_eq!(words(r#"load "a \"b\" \n""#), ["load", r#"a "b" \n"#]);
        assert_eq!(words(r"load my\ file\\x"), ["load", r"my file\x"]);
        assert_eq!(words(r"load 'a\'"), ["load", r"a\"]);
        assert_eq!(words("say '' \"\""), ["say", "", ""]);
        assert_eq!(words(r"end\"), [r"end\"]);
        assert_eq!(words("load\u{a0}x"), ["load", "x"]);
    }

    #[test]
    fn comments_start_a_word() {
        assert!(words("").is_empty());
        assert!(words("  # nothing").is_empty());
        assert_eq!(words("save # keep"), ["save"]);
        assert_eq!(words("load a#b.s2p"), ["load", "a#b.s2p"]);
        assert_eq!(words(r"load \#1 '#2'"), ["load", "#1", "#2"]);
    }

    #[test]
    fn an_open_quote_is_named() {
        let error = split("load \"my file.s2p").unwrap_err();
        assert_eq!(
            error,
            "The quote before my file.s2p is not closed. Put another \" where the name ends."
        );
        assert!(split("it's").unwrap_err().contains('\''));
        assert!(split(&format!("'{}", "é".repeat(99)))
            .unwrap_err()
            .contains('…'));
    }

    #[test]
    fn quoting_comes_back() {
        assert_eq!(quote("plain.s2p"), "plain.s2p");
        assert_eq!(quote("my file"), "\"my file\"");
        let odd = [
            "",
            " ",
            "#",
            "a#b",
            "it's",
            "say \"hi\"",
            "it's \"x\"",
            r"back\slash",
            r"end\",
            r#"\""#,
            "tab\there",
            "two\nlines",
            "ünï cøde",
            "'",
            "\"",
            "\\",
            "~/my dir/",
            "\u{a0}",
        ];
        for word in odd {
            assert_eq!(words(&quote(word)), [word], "{word:?}");
        }
        let line: Vec<_> = odd.iter().map(|word| quote(word)).collect();
        assert_eq!(words(&line.join(" ")), odd);
    }

    #[test]
    fn quoting_a_list_keeps_the_beginning() {
        let list = ["my.s2p", "my file", "my \"x\"", "my it's"].map(str::to_owned);
        let quoted = quote_all(list.to_vec());
        assert!(quoted.iter().all(|word| word.starts_with("\"my")));
        assert_eq!(words(&quoted.join(" ")), list);
    }

    #[test]
    fn home() {
        let home = std::env::var("HOME").unwrap();
        assert_eq!(path("~"), PathBuf::from(&home));
        assert_eq!(path("~/a b"), PathBuf::from(&home).join("a b"));
        assert_eq!(path("~x/y"), PathBuf::from("~x/y"));
        assert_eq!(path("a/~"), PathBuf::from("a/~"));
    }
}
