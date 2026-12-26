//! What Tab offers.

use std::fs;

use crate::table::{Arg, Table};
use crate::words;

/// Most words offered at once.
const MOST: usize = 2000;
/// More matches than this are offered a segment at a time.
const FEW: usize = 12;

/// Start of the word at the cursor and what may replace it, quoted.
///
/// `list` gives the words of [`Arg::List`], `values` what may follow a name.
pub fn complete(
    table: &Table,
    line: &str,
    at: usize,
    list: impl Fn(&str) -> Vec<String>,
    values: impl Fn(&str) -> Vec<String>,
) -> (usize, Vec<String>) {
    let Some(before) = line.get(..at) else {
        return (line.len(), Vec::new());
    };
    let mut scan = words::scan(before);
    if scan.comment {
        return (at, Vec::new());
    }
    let (start, typed) = match scan.words.pop_if(|_| scan.in_word) {
        Some(word) => word,
        None => (at, String::new()),
    };
    let mut found = match scan.words.first() {
        None => commands(table, &typed),
        Some((_, name)) => {
            let arg = table
                .find(name)
                .ok()
                .and_then(|command| command.args.get(scan.words.len() - 1));
            match arg {
                Some(Arg::File(endings)) => files(&typed, endings),
                Some(Arg::One(words)) => beginning(words.iter().copied(), &typed),
                Some(Arg::List(name)) => segments(&list(name), &typed),
                Some(Arg::Free(_)) => match &scan.words[1..] {
                    [.., (_, name)] => beginning(values(name).iter().map(String::as_str), &typed),
                    [] => Vec::new(),
                },
                None => Vec::new(),
            }
        }
    };
    found.truncate(MOST);
    (start, words::quote_all(found))
}

fn beginning<'a>(words: impl Iterator<Item = &'a str>, typed: &str) -> Vec<String> {
    words
        .filter(|word| word.starts_with(typed))
        .map(str::to_owned)
        .collect()
}

/// Names; aliases only when no name fits.
fn commands(table: &Table, typed: &str) -> Vec<String> {
    let names = table.commands.iter().map(|command| command.name);
    let mut found = beginning(names, typed);
    if found.is_empty() {
        let aliases = table.commands.iter().flat_map(|command| command.aliases);
        found = beginning(aliases.copied(), typed);
    }
    found.sort();
    found
}

/// Whole words if there are few, else up to the next dot.
fn segments(list: &[String], typed: &str) -> Vec<String> {
    let matches: Vec<&str> = list
        .iter()
        .map(String::as_str)
        .filter(|word| word.starts_with(typed))
        .collect();
    if matches.len() <= FEW {
        return matches.into_iter().map(str::to_owned).collect();
    }
    let mut groups: Vec<(&str, &str, usize)> = Vec::new();
    for word in matches {
        let end = word[typed.len()..].find('.');
        let part = &word[..end.map_or(word.len(), |end| typed.len() + end + 1)];
        match groups.iter_mut().find(|group| group.0 == part) {
            Some(group) => group.2 += 1,
            None => groups.push((part, word, 1)),
        }
    }
    let shown = |(part, word, count)| if count == 1 { word } else { part };
    groups.into_iter().map(shown).map(str::to_owned).collect()
}

/// Files and directories that start like `typed`; its directory stays as typed.
fn files(typed: &str, endings: &[&str]) -> Vec<String> {
    if typed == "~" {
        return vec!["~/".into()];
    }
    let (dir, name) = typed.split_at(typed.rfind('/').map_or(0, |slash| slash + 1));
    let folder = if dir.is_empty() {
        ".".into()
    } else {
        words::path(dir)
    };
    #[cfg(test)]
    tests::wait_for(&folder);
    let mut found: Vec<String> = fs::read_dir(folder)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|entry| {
            let file = entry.file_name().into_string().ok()?;
            // it could take over the terminal
            if file.chars().any(char::is_control) {
                return None;
            }
            if !file.starts_with(name) || (file.starts_with('.') && !name.starts_with('.')) {
                return None;
            }
            // follows links
            if entry.path().is_dir() {
                return Some(format!("{dir}{file}/"));
            }
            let small = file.to_lowercase();
            let wanted = |ending: &&str| small.ends_with(&ending.to_lowercase());
            (endings.is_empty() || endings.iter().any(wanted)).then(|| format!("{dir}{file}"))
        })
        .collect();
    found.sort_by_cached_key(|file| (file.to_lowercase(), file.clone()));
    found
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use crate::table::tests::TABLE;
    use std::path::{Path, PathBuf};

    /// A folder with this file in it does not answer, like one on a dead network drive.
    pub const ASLEEP: &str = "asleep";

    pub fn wait_for(folder: &Path) {
        while folder.join(ASLEEP).exists() {
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
    }

    fn offer(line: &str) -> Vec<String> {
        offer_at(line, line.len()).1
    }

    fn offer_at(line: &str, at: usize) -> (usize, Vec<String>) {
        let list = |name: &str| match name {
            "values" => values(),
            "commands" => vec!["load".into(), "save".into()],
            _ => Vec::new(),
        };
        let choices = |name: &str| match name {
            "line.end" => vec!["short".into(), "open".into(), "a resistor".into()],
            _ => Vec::new(),
        };
        complete(&TABLE, line, at, list, choices)
    }

    fn values() -> Vec<String> {
        let parts = ["z0", "length", "er", "loss", "end.r", "end.x"];
        let line = parts.iter().map(|part| format!("line.{part}"));
        let ant = parts.iter().map(|part| format!("ant.{part}"));
        let rest = ["speed", "my own.x", "probe.gain"].map(str::to_owned);
        line.chain(ant).chain(rest).collect()
    }

    #[test]
    fn commands_first() {
        assert_eq!(offer_at("  sa", 4), (2, vec!["save".into()]));
        assert_eq!(offer("s"), ["save", "set", "sweep"]);
        assert_eq!(offer("ex"), ["exit"]);
        assert_eq!(offer("").len(), TABLE.commands.len());
        assert_eq!(offer_at("lo x", 2), (0, vec!["load".into()]));
        assert!(offer("# lo").is_empty());
        assert!(offer("nothing x").is_empty());
    }

    #[test]
    fn arguments_by_place() {
        assert_eq!(offer("bench "), ["quick", "full"]);
        assert_eq!(offer("benchmark q"), ["quick"]);
        assert_eq!(offer("be \"q"), ["quick"]);
        assert!(offer("bench quick ").is_empty());
        assert!(offer("set line.z0 ").is_empty());
        assert_eq!(
            offer("set line.end "),
            ["\"short\"", "\"open\"", "\"a resistor\""]
        );
        assert_eq!(offer("set line.end s"), ["short"]);
        assert!(offer("set line.end short ").is_empty());
        assert!(offer("quit ").is_empty());
        assert_eq!(offer("help l"), ["load"]);
    }

    #[test]
    fn names_that_could_command_the_terminal_are_left_out() {
        let dir = std::env::temp_dir().join(format!("console-names-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        for name in ["a\u{1b}]0;x\u{7}.wavelab", "a\nquit", "ab"] {
            fs::write(dir.join(name), "").unwrap();
        }
        let found = files(&format!("{}/a", dir.display()), &[]);
        assert_eq!(found, [dir.join("ab").display().to_string()]);
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn dots_one_at_a_time() {
        assert_eq!(
            offer("set "),
            ["line.", "ant.", "speed", "my own.x", "probe.gain"]
                .map(|word| words::quote_all(vec![word.into(), "my own.x".into()]).remove(0))
        );
        assert_eq!(offer("set line.").len(), 6);
        assert_eq!(offer("set line.e"), ["line.er", "line.end.r", "line.end.x"]);
        assert_eq!(offer("set sp"), ["speed"]);
        assert_eq!(offer("set my\\ o"), ["\"my own.x\""]);
    }

    #[test]
    fn odd_positions() {
        assert_eq!(offer_at("load", 99), (4, vec![]));
        assert_eq!(offer_at("é", 1), (2, vec![]));
    }

    #[test]
    fn paths() {
        let dir = std::env::temp_dir().join(format!("console-files-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join("my designs")).unwrap();
        fs::create_dir_all(dir.join("more")).unwrap();
        for file in [
            "my line.s2p",
            "LINE.S2P",
            "line.toml",
            "line.txt",
            ".hidden.s2p",
            "my designs/it's.s2p",
            "more/a.s2p",
        ] {
            fs::write(dir.join(file), "").unwrap();
        }
        std::os::unix::fs::symlink(dir.join("more"), dir.join("link")).unwrap();
        let root = dir.to_str().unwrap();
        let names = |line: &str| -> Vec<String> {
            let found = offer(&line.replace('@', root));
            let words = found.iter().flat_map(|word| words::split(word).unwrap());
            words
                .map(|word| word.replace(&format!("{root}/"), ""))
                .collect()
        };
        assert_eq!(
            names("load @/"),
            [
                "LINE.S2P",
                "line.toml",
                "link/",
                "more/",
                "my designs/",
                "my line.s2p"
            ]
        );
        assert_eq!(names("save @/line"), ["line.toml", "line.txt"]);
        assert_eq!(names("load @/."), [".hidden.s2p"]);
        assert_eq!(names("load \"@/my "), ["my designs/", "my line.s2p"]);
        assert_eq!(names("load @/my\\ l"), ["my line.s2p"]);
        // what was offered can be typed on
        assert_eq!(names("load \"@/my designs/\""), ["my designs/it's.s2p"]);
        assert_eq!(names("load \"@/my designs/\"it"), ["my designs/it's.s2p"]);
        assert_eq!(names("load @/link/"), ["link/a.s2p"]);
        assert!(names("load @/missing/").is_empty());
        assert_eq!(offer(&format!("load {root}/mo")), [format!("{root}/more/")]);
        assert_eq!(offer("load ~"), ["~/"]);
        fs::remove_dir_all(&dir).unwrap();
        // relative to the current directory
        assert_eq!(offer("load Cargo.t"), ["Cargo.toml"]);
        assert_eq!(offer("load ./Cargo.t"), ["./Cargo.toml"]);
        let home = PathBuf::from(std::env::var("HOME").unwrap());
        if fs::read_dir(home).is_ok_and(|mut all| all.next().is_some()) {
            assert!(offer("save ~/.").iter().all(|word| word.contains("~/.")));
        }
    }
}
