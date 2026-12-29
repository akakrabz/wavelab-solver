//! What this terminal can show: its letters, colours and title.

use std::borrow::Cow;

use super::style::Theme;
use crate::text::cell;

/// What a terminal does with long rows when its width changes, tried with each.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Resize {
    /// Wraps them again, and the cursor stays on its letter.
    Wraps,
    /// The same, but the line with the cursor loses all rows down to the cursor's
    /// except one, as a shell is expected to draw it again: Konsole.
    Folds,
    /// Cuts them or leaves them as they are: xterm.
    Cuts,
    /// Wraps them again, but only down to the mark of a prompt; the rows from there on lose
    /// their letters and keep their places: kitty.
    Marked,
    Unknown,
}

#[derive(Clone, Debug)]
pub struct Look {
    /// None: no colours.
    pub theme: Option<Theme>,
    pub unicode: bool,
    /// Does it have a title that can be set?
    pub title: bool,
    pub resize: Resize,
    /// Pictures, notes on the desktop and marks to jump to are what kitty can do.
    pub kitty: bool,
}

impl Look {
    pub fn current() -> Self {
        Self::of(|name| std::env::var_os(name).map(|value| value.to_string_lossy().into_owned()))
    }

    /// From the environment; an empty variable counts as none.
    pub fn of(var: impl Fn(&str) -> Option<String>) -> Self {
        let var = |name: &str| var(name).filter(|value| !value.is_empty());
        let term = var("TERM").unwrap_or_default();
        let xterm = var("XTERM_VERSION").is_some();
        // a terminal started from another one keeps the other's variables
        let others = [
            "VTE_VERSION",
            "KITTY_WINDOW_ID",
            "ALACRITTY_WINDOW_ID",
            "WEZTERM_PANE",
            "GHOSTTY_RESOURCES_DIR",
        ];
        let others = others.iter().any(|name| var(name).is_some()) || term.starts_with("foot");
        let konsole = var("KONSOLE_VERSION").is_some();
        let tmux = term.starts_with("tmux") || term.starts_with("screen");
        let kitty = term == "xterm-kitty";
        let resize = match (xterm, konsole, others) {
            _ if kitty => Resize::Marked,
            _ if tmux && var("TMUX").is_some() => Resize::Wraps,
            (true, false, false) => Resize::Cuts,
            (false, true, false) => Resize::Folds,
            (false, false, true) => Resize::Wraps,
            _ => Resize::Unknown,
        };
        let own = (konsole || term.starts_with("rxvt")) && !xterm && !others;
        let ground = var("COLORFGBG").filter(|_| own);
        let ground = ground.and_then(|value| value.rsplit(';').next()?.parse::<u8>().ok());
        let dark = ground
            .filter(|ground| *ground < 16)
            .map(|ground| matches!(ground, 0..=6 | 8));
        let full = kitty
            || var("COLORTERM").is_some_and(|it| ["truecolor", "24bit"].contains(&it.as_str()));
        Self {
            theme: var("NO_COLOR").is_none().then(|| Theme::guess(dark, full)),
            unicode: unicode(var),
            // the kernel's own terminal may print the title instead
            title: !["linux", "vt", "eterm", "dumb"]
                .iter()
                .any(|kind| term.starts_with(kind)),
            resize,
            kitty,
        }
    }

    /// Text as this terminal can show it.
    pub fn show<'a>(&self, text: &'a str) -> Cow<'a, str> {
        if self.unicode {
            Cow::Borrowed(text)
        } else {
            ascii(text, true)
        }
    }

    /// The same for files and pipes, which keep letters that have no replacement.
    pub fn print<'a>(&self, text: &'a str) -> Cow<'a, str> {
        if self.unicode {
            Cow::Borrowed(text)
        } else {
            ascii(text, false)
        }
    }
}

/// The first of these variables that is set decides, as in every program.
fn unicode(var: impl Fn(&str) -> Option<String>) -> bool {
    let locale = ["LC_ALL", "LC_CTYPE", "LANG"].into_iter().find_map(var);
    locale.is_some_and(|locale| {
        let locale = locale.to_lowercase();
        locale.contains("utf-8") || locale.contains("utf8")
    })
}

/// Replace what the app is known to print; `all`: a `?` for anything else.
fn ascii(text: &str, all: bool) -> Cow<'_, str> {
    if text.is_ascii() {
        return Cow::Borrowed(text);
    }
    let mut out = String::with_capacity(text.len());
    let mut raised = false;
    for c in text.chars() {
        let power = superscript(c);
        if let Some(c) = power {
            if !raised {
                out.push('^');
            }
            out.push(c);
        } else if c.is_ascii() {
            out.push(c);
        } else if let Some(word) = spelled(c) {
            out += word;
        } else if !all {
            out.push(c);
        } else if cell(c) > 0 {
            out.push('?');
        }
        raised = power.is_some();
    }
    Cow::Owned(out)
}

fn superscript(c: char) -> Option<char> {
    let at = "⁰¹²³⁴⁵⁶⁷⁸⁹⁺⁻".chars().position(|other| other == c)?;
    "0123456789+-".chars().nth(at)
}

#[rustfmt::skip]
fn spelled(c: char) -> Option<&'static str> {
    Some(match c {
        '…' => "...",
        '⋯' => ".",
        '◆' => "*",
        '━' => "=",
        '╌' => "-",
        '❯' | '›' => ">",
        '✔' => "+",
        '✖' => "x",
        '▲' => "!",
        '▎' => "|",
        '·' | '–' | '—' | '−' | '‐' | '‑' | '─' => "-",
        '×' => "x",
        '÷' => "/",
        '±' => "+/-",
        '≈' => "~",
        '≤' => "<=",
        '≥' => ">=",
        '→' => "->",
        '←' => "<-",
        '↔' => "<->",
        '√' => "sqrt",
        '∞' => "inf",
        '∠' => "at ",
        '½' => "1/2",
        '°' => "deg",
        '′' | '‘' | '’' => "'",
        '″' | '“' | '”' | '„' => "\"",
        '\u{a0}' | '\u{2009}' | '\u{202f}' => " ",
        // bars keep their width
        '█' | '▓' => "#",
        '▉' | '▊' | '▋' | '▌' => "=",
        '▍' | '▏' => "-",
        '▒' => ":",
        '░' => ".",
        '│' => "|",
        '├' | '┤' | '┼' | '┌' | '┐' | '└' | '┘' | '┬' | '┴' => "+",
        'Ω' | '\u{2126}' => "Ohm",
        'µ' | 'μ' => "u",
        'α' => "alpha", 'β' => "beta", 'γ' => "gamma", 'δ' => "delta", 'ε' => "eps",
        'η' => "eta", 'θ' => "theta", 'λ' => "lambda", 'π' => "pi", 'ρ' => "rho",
        'σ' => "sigma", 'τ' => "tau", 'φ' => "phi", 'ψ' => "psi", 'ω' => "omega",
        'Γ' => "Gamma", 'Δ' => "Delta", 'Σ' => "Sigma", 'Φ' => "Phi",
        'ℓ' => "l",
        '₀' => "0", '₁' => "1", '₂' => "2", '₃' => "3", '₄' => "4",
        '₅' => "5", '₆' => "6", '₇' => "7", '₈' => "8", '₉' => "9",
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn look(vars: &[(&str, &str)]) -> Look {
        Look::of(|name| {
            let mut vars = vars.iter();
            vars.find(|var| var.0 == name).map(|var| var.1.to_owned())
        })
    }

    #[test]
    fn the_locale_decides_about_letters() {
        for (vars, unicode) in [
            (&[("LANG", "en_US.UTF-8")][..], true),
            (&[("LANG", "C.utf8")], true),
            (&[("LANG", "C")], false),
            (&[], false),
            (&[("LANG", "de_DE.UTF-8"), ("LC_ALL", "C")], false),
            (&[("LANG", "C"), ("LC_CTYPE", "en_US.UTF-8")], true),
            (&[("LC_ALL", ""), ("LANG", "en_US.UTF-8")], true),
            (&[("LC_CTYPE", "de_DE@euro"), ("LANG", "C.UTF-8")], false),
        ] {
            assert_eq!(look(vars).unicode, unicode, "{vars:?}");
        }
    }

    #[test]
    fn plain_letters_for_a_plain_locale() {
        let look = look(&[("LANG", "C")]);
        for (text, plain) in [
            ("Processor ███▌░░░░ 44 %", "Processor ###=.... 44 %"),
            ("50 Ω → 75 Ω…", "50 Ohm -> 75 Ohm..."),
            ("palace │ 10⁻¹² m²", "palace | 10^-12 m^2"),
            ("300 × 200, −3 dB, Z₀", "300 x 200, -3 dB, Z0"),
            ("日本 e\u{301} é", "?? e ?"),
        ] {
            assert_eq!(look.show(text), plain);
            assert!(look.show(text).is_ascii());
        }
        // a script may need the name of the file
        assert_eq!(look.print("/home/zoé/Ω…"), "/home/zoé/Ohm...");
        let look = self::look(&[("LANG", "C.UTF-8")]);
        assert_eq!(look.show("Ω…日"), "Ω…日");
        assert_eq!(look.print("Ω…日"), "Ω…日");
    }

    #[test]
    fn colours_follow_the_background() {
        let guess = |dark| Some(Theme::guess(dark, false));
        let konsole = ("KONSOLE_VERSION", "230805");
        for (vars, theme) in [
            (&[konsole, ("COLORFGBG", "15;0")][..], guess(Some(true))),
            (&[konsole, ("COLORFGBG", "0;15")], guess(Some(false))),
            (&[konsole], guess(None)),
            (
                &[("TERM", "rxvt-unicode"), ("COLORFGBG", "0;default;15")],
                guess(Some(false)),
            ),
            (&[("TERM", "rxvt"), ("COLORFGBG", "0;default")], guess(None)),
            // the variable is from the terminal this one was started in
            (
                &[
                    konsole,
                    ("COLORFGBG", "15;0"),
                    ("XTERM_VERSION", "XTerm(390)"),
                ],
                guess(None),
            ),
            (&[("COLORFGBG", "15;0")], guess(None)),
            (&[konsole, ("COLORFGBG", "15;0"), ("NO_COLOR", "1")], None),
            (&[("NO_COLOR", "")], guess(None)),
        ] {
            assert_eq!(look(vars).theme, theme, "{vars:?}");
        }
    }

    #[test]
    fn what_kitty_can_do() {
        let kitty = look(&[("TERM", "xterm-kitty")]);
        assert!(kitty.kitty);
        assert_eq!(kitty.theme, Some(Theme::guess(None, true)));
        // tmux stands in between
        assert!(!look(&[("TERM", "tmux-256color"), ("KITTY_WINDOW_ID", "1")]).kitty);
        let full = look(&[("TERM", "xterm-256color"), ("COLORTERM", "truecolor")]);
        assert_eq!(full.theme, Some(Theme::guess(None, true)));
    }

    #[test]
    fn titles_and_windows() {
        assert!(look(&[("TERM", "xterm-256color")]).title);
        assert!(!look(&[("TERM", "linux")]).title);
        let xterm = ("XTERM_VERSION", "XTerm(390)");
        for (vars, resize) in [
            (&[xterm][..], Resize::Cuts),
            (&[("KONSOLE_VERSION", "230805")], Resize::Folds),
            (&[("TERM", "foot")], Resize::Wraps),
            (
                &[xterm, ("TMUX", "/tmp/a,1,0"), ("TERM", "screen")],
                Resize::Wraps,
            ),
            (&[xterm, ("VTE_VERSION", "7600")], Resize::Unknown),
            (&[("TERM", "st-256color")], Resize::Unknown),
        ] {
            assert_eq!(look(vars).resize, resize, "{vars:?}");
        }
    }
}
