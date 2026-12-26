//! The commands: names, help and what may follow them.

use crate::text;

/// What an argument may be, for completion.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Arg {
    /// A path; only these endings are offered (none: every file).
    File(&'static [&'static str]),
    /// One of these words.
    One(&'static [&'static str]),
    /// A list the app keeps up to date with [`crate::Hub::set_words`].
    List(&'static str),
    /// Anything; nothing to offer. The text names it in the usage line.
    Free(&'static str),
}

/// One command.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Command {
    pub name: &'static str,
    pub aliases: &'static [&'static str],
    /// Heading in `help`.
    pub group: &'static str,
    /// Such as `load FILE`.
    pub usage: &'static str,
    /// One line.
    pub about: &'static str,
    /// Longer text and examples for `help NAME`; may be empty.
    pub more: &'static str,
    pub args: &'static [Arg],
}

/// Every command of the app.
#[derive(Clone, Debug)]
pub struct Table {
    pub commands: &'static [Command],
}

/// Longer usage lines push their description to the next line.
const USAGE: usize = 28;

impl Command {
    fn names(&self) -> impl Iterator<Item = &'static str> {
        std::iter::once(self.name).chain(self.aliases.iter().copied())
    }
}

impl Table {
    /// By name, alias or an unambiguous beginning; the error suggests close names.
    pub fn find(&self, name: &str) -> Result<&'static Command, String> {
        let wanted = name.to_lowercase();
        let name = text::fit(name, 40);
        if wanted.is_empty() {
            return Err("There is no command here. Type `help` for the list.".into());
        }
        let find = |matches: &dyn Fn(&str) -> bool| -> Vec<&'static Command> {
            let any = |command: &&Command| command.names().any(matches);
            self.commands.iter().filter(any).collect()
        };
        let exact = self.commands.iter().find(|command| command.name == wanted);
        if let Some(command) = exact.or(find(&|name| name == wanted).first().copied()) {
            return Ok(command);
        }
        let begin = find(&|name| name.starts_with(&wanted));
        if let [command] = begin[..] {
            return Ok(command);
        }
        if !begin.is_empty() {
            // the alias, where that is what begins like this
            let word = |command: &&Command| command.names().find(|name| name.starts_with(&wanted));
            let words: Vec<_> = begin.iter().filter_map(word).collect();
            return Err(format!(
                "`{name}` could be {}. Type more of it.",
                either(&words)
            ));
        }
        let close = self.close(&wanted);
        Err(if close.is_empty() {
            format!("There is no command `{name}`. Type `help` for the list.")
        } else {
            format!(
                "There is no command `{name}`. Did you mean {}?",
                either(&close)
            )
        })
    }

    /// What to say when the words behind `name` do not fit its command.
    pub fn usage(&self, name: &str) -> String {
        let Ok(command) = self.find(name) else {
            return String::new();
        };
        let usage = format!("Usage: {}", command.usage);
        let wanted = name.to_lowercase();
        if command.names().any(|whole| whole == wanted) {
            return usage;
        }
        // `st z0 75` was not meant for `stop`
        let mut close = self.close(&wanted);
        close.retain(|other| command.names().all(|own| own != *other));
        let hint = match close[..] {
            [] => String::new(),
            _ => format!(" Did you mean {}?", either(&close)),
        };
        format!("`{name}` is short for `{}`.{hint} {usage}", command.name)
    }

    /// At most three names a typing error or two away.
    fn close(&self, wanted: &str) -> Vec<&'static str> {
        let allowed = (wanted.chars().count() / 3).clamp(1, 3);
        let mut found: Vec<(usize, &str)> = self
            .commands
            .iter()
            .filter_map(|command| {
                let (errors, name) = command
                    .names()
                    .map(|name| (typos(wanted, name), name))
                    .min_by_key(|&(errors, _)| errors)?;
                (errors <= allowed).then_some((errors, name))
            })
            .collect();
        found.sort_by_key(|&(errors, _)| errors);
        let best = found.first().map_or(0, |&(errors, _)| errors);
        found.retain(|&(errors, _)| errors == best);
        found.into_iter().take(3).map(|(_, name)| name).collect()
    }

    /// Text of `help`, or of `help NAME`.
    pub fn help(&self, name: Option<&str>) -> Result<String, String> {
        match name {
            Some(name) => self.find(name).map(about),
            None => Ok(self.overview()),
        }
    }

    fn overview(&self) -> String {
        let usages = self.commands.iter().map(|command| command.usage);
        let column = usages
            .map(text::cells)
            .filter(|&width| width <= USAGE)
            .max()
            .unwrap_or(0);
        let mut groups: Vec<&str> = Vec::new();
        for command in self.commands {
            if !groups.contains(&command.group) {
                groups.push(command.group);
            }
        }
        let mut out = String::new();
        for group in groups {
            out += &format!("{group}\n");
            for command in self
                .commands
                .iter()
                .filter(|command| command.group == group)
            {
                let width = text::cells(command.usage);
                let gap = if width > column {
                    format!("\n{}", " ".repeat(column + 4))
                } else {
                    " ".repeat(column - width + 2)
                };
                let entry = format!("  {}{gap}{}", command.usage, command.about);
                // long lines stay long: a terminal breaks them at its own width
                out += &format!("{entry}\n");
            }
            out.push('\n');
        }
        out + "`help NAME` tells more about one command. First letters of a name are enough."
    }
}

fn about(command: &'static Command) -> String {
    let mut out = format!("{}\n{}", command.usage, command.about);
    if !command.aliases.is_empty() {
        out += &format!("\nAlso: {}", command.aliases.join(", "));
    }
    let more = command.more.trim_matches('\n').trim_end();
    if !more.is_empty() {
        out += &format!("\n\n{more}");
    }
    out
}

/// `a`, `b` or `c`
fn either(names: &[&str]) -> String {
    let quoted: Vec<_> = names.iter().map(|name| format!("`{name}`")).collect();
    match quoted.split_last() {
        Some((last, rest)) if !rest.is_empty() => format!("{} or {last}", rest.join(", ")),
        _ => quoted.concat(),
    }
}

/// Letters to add, drop, change or swap to get from one to the other.
fn typos(a: &str, b: &str) -> usize {
    let a: Vec<char> = a.chars().take(64).collect();
    let b: Vec<char> = b.chars().collect();
    let mut rows = vec![(0..=b.len()).collect::<Vec<_>>()];
    for i in 1..=a.len() {
        let mut row = vec![i];
        for j in 1..=b.len() {
            let change = usize::from(a[i - 1] != b[j - 1]);
            let mut best = (rows[i - 1][j] + 1)
                .min(row[j - 1] + 1)
                .min(rows[i - 1][j - 1] + change);
            if i > 1 && j > 1 && a[i - 1] == b[j - 2] && a[i - 2] == b[j - 1] {
                best = best.min(rows[i - 2][j - 2] + 1);
            }
            row.push(best);
        }
        rows.push(row);
    }
    rows[a.len()][b.len()]
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    const fn command(
        name: &'static str,
        aliases: &'static [&'static str],
        group: &'static str,
        usage: &'static str,
        about: &'static str,
        args: &'static [Arg],
    ) -> Command {
        Command {
            name,
            aliases,
            group,
            usage,
            about,
            more: "",
            args,
        }
    }

    pub const TABLE: Table = Table {
        commands: &[
            Command {
                more: "\nExamples:\n  load line.s2p\n",
                ..command(
                    "load",
                    &["open"],
                    "Files",
                    "load FILE",
                    "Open a design or a Touchstone file",
                    &[Arg::File(&[".s2p", ".toml"])],
                )
            },
            command("save", &[], "Files", "save [FILE]", "Save the design", &[Arg::File(&[])]),
            command(
                "set",
                &[],
                "Design",
                "set NAME VALUE",
                "Change a value; units such as `mm` and `GHz` are understood, and so are plain numbers",
                &[Arg::List("values"), Arg::Free("VALUE")],
            ),
            command(
                "bench",
                &["benchmark", "start"],
                "Machine",
                "bench [quick|full]",
                "Measure this computer",
                &[Arg::One(&["quick", "full"])],
            ),
            command(
                "sweep",
                &[],
                "Design",
                "sweep NAME FROM TO STEPS [log|lin]",
                "Change one value step by step",
                &[Arg::List("values")],
            ),
            command("quit", &["exit"], "App", "quit", "Close the app", &[]),
            command("help", &["?"], "App", "help [NAME]", "This list", &[Arg::List("commands")]),
        ],
    };

    #[test]
    fn finding() {
        let found = |name| TABLE.find(name).map(|command| command.name);
        assert_eq!(found("load"), Ok("load"));
        assert_eq!(found("open"), Ok("load"));
        assert_eq!(found("l"), Ok("load"));
        assert_eq!(found("ex"), Ok("quit"));
        // the beginning of a name and of its own alias
        assert_eq!(found("ben"), Ok("bench"));
        assert_eq!(found("SAVE"), Ok("save"));
        assert_eq!(found("set"), Ok("set"));
        assert_eq!(found("?"), Ok("help"));
    }

    #[test]
    fn errors_help_on() {
        let error = |name| TABLE.find(name).unwrap_err();
        assert_eq!(
            error("s"),
            "`s` could be `save`, `set`, `start` or `sweep`. Type more of it."
        );
        assert_eq!(
            error("laod"),
            "There is no command `laod`. Did you mean `load`?"
        );
        assert_eq!(
            error("exti"),
            "There is no command `exti`. Did you mean `exit`?"
        );
        assert_eq!(
            error("sat"),
            "There is no command `sat`. Did you mean `set`?"
        );
        assert_eq!(
            error("simulate"),
            "There is no command `simulate`. Type `help` for the list."
        );
        assert!(error("").contains("`help`"));
        assert!(error(&"x".repeat(100_000)).contains("There is no command"));
    }

    #[test]
    fn short_names_that_do_not_fit() {
        assert_eq!(
            TABLE.usage("sweep"),
            "Usage: sweep NAME FROM TO STEPS [log|lin]"
        );
        assert_eq!(TABLE.usage("open"), "Usage: load FILE");
        assert_eq!(
            TABLE.usage("se"),
            "`se` is short for `set`. Usage: set NAME VALUE"
        );
        assert_eq!(
            TABLE.usage("st"),
            "`st` is short for `bench`. Did you mean `set`? Usage: bench [quick|full]"
        );
    }

    #[test]
    fn overview_in_columns() {
        let help = TABLE.help(None).unwrap();
        let expected = "\
Files
  load FILE           Open a design or a Touchstone file
  save [FILE]         Save the design

Design
  set NAME VALUE      Change a value; units such as `mm` and `GHz` are understood, and so are plain numbers
  sweep NAME FROM TO STEPS [log|lin]
                      Change one value step by step

Machine
  bench [quick|full]  Measure this computer

App
  quit                Close the app
  help [NAME]         This list

`help NAME` tells more about one command. First letters of a name are enough.";
        assert_eq!(help, expected);
    }

    #[test]
    fn help_for_one() {
        assert_eq!(
            TABLE.help(Some("lo")).unwrap(),
            "load FILE\nOpen a design or a Touchstone file\nAlso: open\n\nExamples:\n  load line.s2p"
        );
        assert!(TABLE.help(Some("laod")).unwrap_err().contains("`load`"));
        assert_eq!(TABLE.help(Some("quit")).unwrap().lines().count(), 3);
    }
}
