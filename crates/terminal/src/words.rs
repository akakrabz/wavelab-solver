//! Reading and writing command lines and the ini files desktops use.

use std::ffi::{OsStr, OsString};
use std::os::unix::ffi::{OsStrExt, OsStringExt};

/// Split a command line at spaces, honouring quotes and backslashes.
pub fn split(line: &str) -> Vec<String> {
    let mut words = Vec::new();
    let mut word: Option<String> = None;
    let mut quote = None;
    let mut chars = line.chars();
    while let Some(c) = chars.next() {
        match (quote, c) {
            (Some(q), _) if c == q => quote = None,
            (Some('\''), _) => word.get_or_insert_default().push(c),
            (None, '\'' | '"') => {
                quote = Some(c);
                word.get_or_insert_default();
            }
            (_, '\\') => word
                .get_or_insert_default()
                .push(chars.next().unwrap_or('\\')),
            (None, _) if c.is_whitespace() => words.extend(word.take()),
            _ => word.get_or_insert_default().push(c),
        }
    }
    words.extend(word);
    words
}

/// Whether every terminal passes this argument on unchanged.
pub fn is_plain(word: &OsStr) -> bool {
    !word.is_empty()
        && word
            .as_bytes()
            .iter()
            .all(|b| b.is_ascii_alphanumeric() || b"/._-+=:,@%".contains(b))
}

/// One line for `sh` that becomes exactly this command.
pub fn shell_line(command: &[OsString]) -> OsString {
    let mut line = b"exec".to_vec();
    for word in command {
        line.push(b' ');
        if is_plain(word) {
            line.extend(word.as_bytes());
            continue;
        }
        line.push(b'\'');
        for &b in word.as_bytes() {
            match b {
                b'\'' => line.extend(br"'\''"),
                // Konsole expands $NAME in arguments, Tilix escapes quotes again
                b'$' | b'\\' => line.extend([b, b'\'', b'\'']),
                _ => line.push(b),
            }
        }
        line.push(b'\'');
    }
    OsString::from_vec(line)
}

/// The value of `key` in `[group]`; an empty group means before any heading.
pub fn ini_value(text: &str, group: &str, key: &str) -> Option<String> {
    let mut here = group.is_empty();
    for line in text.lines().map(str::trim) {
        if let Some(name) = line.strip_prefix('[').and_then(|l| l.strip_suffix(']')) {
            here = name == group;
        } else if let Some((name, value)) = line.split_once('=').filter(|_| here) {
            // KDE marks some keys, such as `Name[$e]`
            let name = name.trim();
            let name = name.split_once("[$").map_or(name, |(n, _)| n);
            let value = value.trim();
            if name == key && !value.is_empty() {
                return Some(value.replace(r"\s", " ").replace(r"\\", r"\"));
            }
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    fn os(words: &[&str]) -> Vec<OsString> {
        words.iter().map(OsString::from).collect()
    }

    #[test]
    fn splits_like_a_shell() {
        assert_eq!(split("  kitty   -1 "), ["kitty", "-1"]);
        assert_eq!(
            split(r#"'/opt/my term/t' --title "a \"b\"" c\ d '' "#),
            ["/opt/my term/t", "--title", r#"a "b""#, "c d", ""]
        );
        assert_eq!(split("\"open quote"), ["open quote"]);
        assert_eq!(split("end\\"), ["end\\"]);
        assert!(split(" \t").is_empty());
    }

    #[test]
    fn shell_line_survives_sh() {
        let words = [
            "a b", "it's", "\"q\"", "$HOME", "*", "", "\\", "a\\\"b", "x\ny", "`id`", "ü~", "\\$A",
        ];
        let mut command = os(&["printf", "%s\\0"]);
        command.extend(os(&words));
        let out = std::process::Command::new("/bin/sh")
            .arg("-c")
            .arg(shell_line(&command))
            .output()
            .unwrap();
        let got = String::from_utf8(out.stdout).unwrap();
        assert_eq!(got, words.map(|w| format!("{w}\0")).concat());
    }

    #[test]
    fn shell_line_keeps_bytes_that_are_not_text() {
        let line = shell_line(&[OsString::from_vec(b"a\xff".to_vec())]);
        assert_eq!(line.as_bytes(), b"exec 'a\xff'");
    }

    #[test]
    fn no_dollar_name_is_left_for_konsole_to_expand() {
        let line = shell_line(&os(&["$HOME"]));
        assert_eq!(line, "exec '$''HOME'");
    }

    #[test]
    fn ini_reads_only_its_group() {
        let text = "Top=1\n# Top=2\n[A]\nKey = no\n[General]\nOther=x\nKey[$e]=/opt/a\\sb\nKey=2\n";
        assert_eq!(ini_value(text, "", "Top").as_deref(), Some("1"));
        assert_eq!(
            ini_value(text, "General", "Key").as_deref(),
            Some("/opt/a b")
        );
        assert_eq!(ini_value(text, "", "Key"), None);
        assert_eq!(ini_value("[General]\nKey=\n", "General", "Key"), None);
        assert_eq!(ini_value("\0garbage", "General", "Key"), None);
    }
}
