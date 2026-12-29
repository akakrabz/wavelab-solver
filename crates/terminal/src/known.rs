//! How each terminal takes a title and a command.

use crate::env::Env;
use std::ffi::{OsStr, OsString};
use std::path::Path;

/// A terminal whose options we have checked.
pub struct Known {
    pub program: &'static str,
    pub name: &'static str,
    /// Words before the first title; none where it would, or may, stay whatever the command sets.
    title: &'static [&'static str],
    /// Words before the command, which follows as separate arguments.
    pub command: &'static [&'static str],
    /// Options for our window, unless the user has given some.
    pub look: &'static [&'static str],
    /// Rewrites some arguments, so odd ones must go through `sh`.
    pub rewrites: bool,
}

const fn row(
    program: &'static str,
    name: &'static str,
    title: &'static [&'static str],
    command: &'static [&'static str],
) -> Known {
    Known {
        program,
        name,
        title,
        command,
        look: &[],
        rewrites: false,
    }
}

const fn rewriting(mut known: Known) -> Known {
    known.rewrites = true;
    known
}

const fn looking(mut known: Known, look: &'static [&'static str]) -> Known {
    known.look = look;
    known
}

/// A name for the rules of window managers, room around the text, and no question when it is closed.
const KITTY: &[&str] = &[
    "--class=wavelab-console",
    "--override=confirm_os_window_close=0",
    "--override=window_padding_width=4",
    "--override=remember_window_size=no",
    "--override=initial_window_width=104c",
    "--override=initial_window_height=32c",
];

/// Best first, for a desktop without a terminal of its own.
///
/// Tried with odd arguments on Ubuntu 24.04 and 26.04, only COSMIC Terminal
/// is from its source. `-e`, `-x` and `--` take the rest of the line.
#[rustfmt::skip]
pub const KNOWN: &[Known] = &[
    looking(row("kitty", "kitty", &[], &["--"]), KITTY),
    row("ghostty", "Ghostty", &[], &["-e"]),
    row("alacritty", "Alacritty", &[], &["-e"]),
    row("wezterm", "WezTerm", &[], &["start", "--"]),
    row("foot", "foot", &["--title"], &["--"]),
    row("footclient", "foot", &["--title"], &["--"]),
    rewriting(row("konsole", "Konsole", &["-p", "tabtitle=%w"], &["--separate", "-e"])),
    row("ptyxis", "Ptyxis", &[], &["--new-window", "--"]),
    row("gnome-terminal", "GNOME Terminal", &["--title"], &["--window", "--"]),
    row("kgx", "GNOME Console", &["--title"], &["--"]),
    row("cosmic-term", "COSMIC Terminal", &[], &["-e"]),
    row("xfce4-terminal", "Xfce Terminal", &["--title"], &["-x"]),
    rewriting(row("tilix", "Tilix", &[], &["-e"])),
    row("terminator", "Terminator", &[], &["-x"]),
    row("mate-terminal", "MATE Terminal", &[], &["-x"]),
    rewriting(row("qterminal", "QTerminal", &[], &["-e"])),
    row("lxterminal", "LXTerminal", &[], &["-e"]),
    rewriting(row("deepin-terminal", "Deepin Terminal", &[], &["-e"])),
    row("urxvt", "rxvt-unicode", &["-title"], &["-e"]),
    row("st", "st", &["-t"], &["-e"]),
    row("xterm", "xterm", &["-T"], &["-e"]),
];

/// These cannot be started with a command to run.
pub const NO_COMMAND: &[&str] = &["warp-terminal", "yakuake"];

pub fn known(program: &Path) -> Option<&'static Known> {
    let name = program.file_name()?;
    KNOWN.iter().find(|k| name == OsStr::new(k.program))
}

/// The desktop's own terminals, by its lower case name.
pub fn own_terminals(desktop: &str) -> &'static [&'static str] {
    match desktop {
        "kde" => &["konsole"],
        "gnome" | "unity" | "budgie" => &["ptyxis", "gnome-terminal", "kgx", "tilix"],
        "x-cinnamon" | "cinnamon" => &["gnome-terminal"],
        "xfce" => &["xfce4-terminal"],
        "mate" => &["mate-terminal"],
        "cosmic" => &["cosmic-term"],
        "lxqt" => &["qterminal"],
        "lxde" => &["lxterminal"],
        "deepin" | "dde" => &["deepin-terminal"],
        "sway" | "river" => &["foot"],
        _ => &[],
    }
}

/// Whether the terminal can show a window in this session.
pub fn fits_session(program: &str, env: &Env) -> bool {
    match program {
        // footclient needs a server that few people run
        "footclient" => false,
        "foot" => env.get("WAYLAND_DISPLAY").is_some(),
        "xterm" | "urxvt" | "st" => env.get("DISPLAY").is_some(),
        _ => true,
    }
}

impl Known {
    pub fn title_args(&self, title: &str) -> Vec<OsString> {
        let title = title.trim_start_matches('-');
        let title: String = title.chars().filter(|c| !c.is_control()).collect();
        let Some((last, first)) = self.title.split_last().filter(|_| !title.is_empty()) else {
            return Vec::new();
        };
        let mut args: Vec<OsString> = first.iter().map(OsString::from).collect();
        args.push(last.into());
        // Konsole's is only told where to look
        if !last.contains('=') {
            args.push(title.into());
        }
        args
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn title(program: &str, title: &str) -> Vec<OsString> {
        known(Path::new(program)).unwrap().title_args(title)
    }

    #[test]
    fn titles_follow_each_terminal() {
        assert_eq!(title("/usr/bin/xterm", "My lab"), ["-T", "My lab"]);
        // the title that the command sets
        assert_eq!(title("konsole", "My lab"), ["-p", "tabtitle=%w"]);
        // these would keep the first one
        for program in ["kitty", "ghostty", "alacritty", "terminator", "ptyxis"] {
            assert!(title(program, "My lab").is_empty(), "{program}");
        }
        assert_eq!(title("xterm", "--x\n"), ["-T", "x"]);
        assert!(title("xterm", "").is_empty());
    }

    #[test]
    fn own_terminals_are_known() {
        for desktop in [
            "kde", "gnome", "cinnamon", "xfce", "mate", "cosmic", "lxqt", "lxde", "dde", "sway",
        ] {
            for program in own_terminals(desktop) {
                assert!(known(Path::new(program)).is_some(), "{program}");
            }
        }
    }
}
