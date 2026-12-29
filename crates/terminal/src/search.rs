//! Which terminals to try, the user's own choice first.

use crate::env::Env;
use crate::known::{fits_session, known, own_terminals, KNOWN, NO_COMMAND};
use crate::words::{ini_value, split};
use crate::Terminal;
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

/// Our own variable, for users who want another terminal here.
pub const OWN: &str = "$WAVELAB_TERMINAL";
/// Shows pictures, and what else the console can do.
const BEST: &str = "kitty";
const DESKTOP: &str = "desktop setting";
const XDG_LIST: &str = "xdg-terminals.list";

/// The terminals to try in order, and the chosen ones we could not use.
#[derive(Default, Debug)]
pub struct Search {
    pub terminals: Vec<Terminal>,
    pub unusable: Vec<String>,
}

/// A terminal as some setting names it.
struct Setting {
    words: Vec<String>,
    /// Words before the command, for a terminal we do not know.
    command: Vec<String>,
}

impl Setting {
    fn new(line: &str) -> Self {
        Self {
            words: split(line),
            command: Vec::new(),
        }
    }
}

pub fn search(env: &Env) -> Search {
    let mut search = Search::default();
    let mut named = |found, setting: Option<Setting>| {
        if let Some(setting) = setting {
            search.add(env, found, &setting);
        }
    };
    let variable = |name| env.text(name).map(Setting::new);
    named(OWN, variable(&OWN[1..]));
    // the console looks best in this one
    if env.program(BEST).is_some() {
        named("installed", Some(Setting::new(BEST)));
    }
    named(XDG_LIST, xdg_choice(env, &env.config_dirs()));
    // distributions ship lists too: GNOME goes by them, for others the user comes first
    let data = env.data_dirs().into_iter();
    let shipped: Vec<_> = data.map(|d| d.join("xdg-terminal-exec")).collect();
    if env.desktops().iter().any(|d| d == "gnome") {
        named(XDG_LIST, xdg_choice(env, &shipped));
    }
    named(DESKTOP, desktop_setting(env));
    named("x-terminal-emulator", debian_default(env));
    named("$TERMINAL", variable("TERMINAL"));
    named(XDG_LIST, xdg_choice(env, &shipped));

    let own = env.desktops();
    let own = own.iter().flat_map(|d| own_terminals(d)).copied();
    let rest = KNOWN.iter().map(|k| k.program);
    // without a list xdg-terminal-exec takes any terminal, in no set order
    for program in own.chain(rest).chain(["xdg-terminal-exec"]) {
        if fits_session(program, env) && env.program(program).is_some() {
            search.add(env, "installed", &Setting::new(program));
        }
    }
    search
}

impl Search {
    fn add(&mut self, env: &Env, found: &'static str, setting: &Setting) {
        let Some((name, extra)) = setting.words.split_first() else {
            return;
        };
        let Some(program) = env.program(name) else {
            let why = format!("{name} ({found}): no such program");
            self.unusable.push(why);
            return;
        };
        let file = program.file_name().unwrap_or_default().to_string_lossy();
        if NO_COMMAND.contains(&&*file) {
            let why = format!("{name} ({found}): cannot be started with a command");
            self.unusable.push(why);
            return;
        }
        let known = known(&program);
        let command: Vec<String> = match known {
            Some(k) => k.command.iter().map(|w| w.to_string()).collect(),
            None if file == "xdg-terminal-exec" => Vec::new(),
            None if setting.command.is_empty() => vec!["-e".into()],
            None => setting.command.clone(),
        };
        let mut before = extra.to_vec();
        if extra.is_empty() {
            let look = known.map_or(&[][..], |k| k.look);
            before.extend(look.iter().map(|w| w.to_string()));
        }
        // the user may have written `xterm -e`, or `wezterm start --class lab`
        let complete = extra
            .last()
            .is_some_and(|w| ["-e", "-x", "--"].contains(&w.as_str()));
        if !complete {
            before.extend(command.into_iter().filter(|w| !extra.contains(w)));
        }
        let terminal = Terminal {
            name: known.map_or_else(|| file.to_string(), |k| k.name.to_string()),
            before: before.into_iter().map(OsString::from).collect(),
            program,
            found,
            remark: None,
        };
        let same = |t: &Terminal| t.program == terminal.program && t.before == terminal.before;
        if !self.terminals.iter().any(same) {
            self.terminals.push(terminal);
        }
    }
}

/// The files called `name` in `dirs`; in each, one for the running desktop comes first.
fn lists(env: &Env, dirs: &[PathBuf], name: &str) -> Vec<String> {
    let desktops = env.desktops().into_iter();
    let own = desktops.map(|d| format!("{d}-{name}"));
    let names: Vec<String> = own.chain([name.into()]).collect();
    dirs.iter()
        .flat_map(|dir| names.iter().filter_map(move |n| read(&dir.join(n))))
        .collect()
}

/// The first terminal that the lists in `dirs` name and that is here; not their exclusions.
fn xdg_choice(env: &Env, dirs: &[PathBuf]) -> Option<Setting> {
    let texts = lists(env, dirs, XDG_LIST);
    let lines = texts.iter().flat_map(|text| text.lines()).map(str::trim);
    let mut list = lines
        .filter(|l| !l.is_empty() && !l.starts_with(['#', '/', '-', '+']))
        .peekable();
    list.peek()?;
    if env.program("xdg-terminal-exec").is_some() {
        return Some(Setting::new("xdg-terminal-exec"));
    }
    list.filter_map(|line| desktop_entry(env, line.split(':').next()?))
        .find(|s| s.words.first().is_some_and(|w| env.program(w).is_some()))
}

fn desktop_setting(env: &Env) -> Option<Setting> {
    let of_desktop = env.desktops().iter().find_map(|d| match d.as_str() {
        "kde" => kde(env),
        "xfce" => xfce(env),
        "gnome" | "unity" | "budgie" | "pantheon" => {
            gsettings(env, "org.gnome.desktop.default-applications.terminal")
        }
        "x-cinnamon" | "cinnamon" => {
            gsettings(env, "org.cinnamon.desktop.default-applications.terminal")
        }
        "mate" => gsettings(env, "org.mate.applications-terminal"),
        _ => None,
    });
    of_desktop.or_else(|| mime_default(env))
}

fn kde(env: &Env) -> Option<Setting> {
    let value = |key| {
        env.config_dirs()
            .iter()
            .filter_map(|dir| read(&dir.join("kdeglobals")))
            .find_map(|text| ini_value(&text, "General", key))
    };
    value("TerminalService")
        .and_then(|id| desktop_entry(env, &id))
        .or_else(|| value("TerminalApplication").map(|line| Setting::new(&line)))
        // what KDE itself uses when nothing is set
        .or_else(|| {
            let konsole = env.program("konsole");
            konsole.map(|_| Setting::new("konsole"))
        })
}

/// Xfce's setting names a helper file, which names the program.
fn xfce(env: &Env) -> Option<Setting> {
    let id = env
        .config_dirs()
        .iter()
        .filter_map(|dir| read(&dir.join("xfce4/helpers.rc")))
        .find_map(|text| ini_value(&text, "", "TerminalEmulator"))?;
    let helper = env
        .data_dirs()
        .iter()
        .find_map(|dir| read(&dir.join("xfce4/helpers").join(format!("{id}.desktop"))));
    let Some(helper) = helper else {
        return Some(Setting::new(&id));
    };
    let value = |key| ini_value(&helper, "Desktop Entry", key);
    let first = |list: String| list.split(';').next().unwrap_or_default().to_string();
    let line = first(value("X-XFCE-CommandsWithParameter")?);
    let binaries = value("X-XFCE-Binaries").unwrap_or_default();
    let binary = binaries
        .split(';')
        .find(|b| env.program(b).is_some())
        .unwrap_or(&binaries);
    let mut words: Vec<String> = split(&line)
        .into_iter()
        .take_while(|w| w != "%s")
        .map(|w| w.replace("%B", binary))
        .collect();
    let command = words.split_off(words.len().min(1));
    Some(Setting { words, command })
}

/// The terminal in the settings of GNOME and its relatives.
fn gsettings(env: &Env, schema: &str) -> Option<Setting> {
    let value = |key| {
        let mut command = Command::new(env.program("gsettings")?);
        command
            .args(["get", schema, key])
            .env_clear()
            .envs(env.outside_bundle().vars());
        // printed as a quoted string
        split(&output(&mut command)?).into_iter().next()
    };
    let words = split(&value("exec")?);
    // often left over from a terminal that is gone, or no real choice
    let program = words.first()?;
    if program == "xdg-terminal-exec" || env.program(program).is_none() {
        return None;
    }
    let command = split(&value("exec-arg").unwrap_or_default());
    Some(Setting { words, command })
}

/// The choice COSMIC and some tools for small desktops store.
fn mime_default(env: &Env) -> Option<Setting> {
    lists(env, &env.config_dirs(), "mimeapps.list")
        .iter()
        .find_map(|text| ini_value(text, "Default Applications", "x-scheme-handler/terminal"))?
        .split(';')
        .find_map(|id| desktop_entry(env, id))
}

fn desktop_entry(env: &Env, id: &str) -> Option<Setting> {
    let id = id.strip_suffix(".desktop").unwrap_or(id);
    let text = env
        .data_dirs()
        .iter()
        .find_map(|dir| read(&dir.join("applications").join(format!("{id}.desktop"))))?;
    let value = |key| ini_value(&text, "Desktop Entry", key);
    let mut words = split(&value("Exec")?);
    words.retain(|w| !(w.len() == 2 && w.starts_with('%')));
    let command = value("X-TerminalArgExec").or_else(|| value("TerminalArgExec"));
    Some(Setting {
        words,
        command: command.into_iter().collect(),
    })
}

/// Debian's default, by its own name if we know it.
fn debian_default(env: &Env) -> Option<Setting> {
    let link = env.program("x-terminal-emulator")?;
    let file = link.canonicalize().unwrap_or(link.clone());
    // such as gnome-terminal.wrapper, beside the real one
    let real = PathBuf::from(file.to_str()?.trim_end_matches(".wrapper"));
    let program = if known(&real).is_some() { real } else { link };
    Some(Setting {
        words: vec![program.to_str()?.to_string()],
        command: Vec::new(),
    })
}

fn read(file: &Path) -> Option<String> {
    // a stray device or huge file must not stop us
    let meta = file.metadata().ok()?;
    if !meta.is_file() || meta.len() > 1 << 20 {
        return None;
    }
    Some(String::from_utf8_lossy(&std::fs::read(file).ok()?).into_owned())
}

/// What a short command prints, unless it fails or hangs.
fn output(command: &mut Command) -> Option<String> {
    let mut child = command
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .ok()?;
    let start = Instant::now();
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) if start.elapsed() < Duration::from_secs(2) => {
                std::thread::sleep(Duration::from_millis(5));
            }
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return None;
            }
        }
    };
    let text = std::io::read_to_string(child.stdout.take()?).ok()?;
    status.success().then_some(text)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::Lab;

    /// The first choice as `name: arguments (found)`.
    fn first(lab: &Lab) -> String {
        let search = search(&lab.env());
        search.terminals.first().map_or("none".into(), |t| {
            let before: Vec<_> = t.before.iter().map(|w| w.to_str().unwrap()).collect();
            format!("{}: {} ({})", t.name, before.join(" "), t.found)
        })
    }

    fn names(lab: &Lab) -> Vec<String> {
        let search = search(&lab.env());
        search.terminals.into_iter().map(|t| t.name).collect()
    }

    #[test]
    fn nothing_installed_finds_nothing() {
        let lab = Lab::new().set("XDG_CURRENT_DESKTOP", "KDE");
        let search = search(&lab.env());
        assert!(search.terminals.is_empty() && search.unusable.is_empty());
        assert!(super::search(&Env::default()).terminals.is_empty());
    }

    #[test]
    fn our_own_variable_wins_and_may_hold_arguments() {
        let lab = |line: &str| {
            Lab::new()
                .programs(&["kitty", "wezterm", "xterm", "konsole", "odd term"])
                .set("XDG_CURRENT_DESKTOP", "KDE")
                .set("WAVELAB_TERMINAL", line)
        };
        let found = |line: &str| first(&lab(line));
        let look = known("kitty".as_ref()).unwrap().look.join(" ");
        assert_eq!(
            found("kitty"),
            format!("kitty: {look} -- ($WAVELAB_TERMINAL)")
        );
        assert_eq!(
            found("kitty -o 'font_size=20'"),
            "kitty: -o font_size=20 -- ($WAVELAB_TERMINAL)"
        );
        assert_eq!(found("xterm -e"), "xterm: -e ($WAVELAB_TERMINAL)");
        assert_eq!(
            found("wezterm start --class lab"),
            "WezTerm: start --class lab -- ($WAVELAB_TERMINAL)"
        );
        assert_eq!(
            found("'odd term' -z"),
            "odd term: -z -e ($WAVELAB_TERMINAL)"
        );
        assert_eq!(found(" "), format!("kitty: {look} -- (installed)"));
    }

    #[test]
    fn a_choice_that_cannot_work_is_named() {
        let lab = Lab::new()
            .programs(&["warp-terminal", "xterm"])
            .set("DISPLAY", ":0")
            .set("WAVELAB_TERMINAL", "gone --big")
            .set("TERMINAL", "warp-terminal");
        let search = search(&lab.env());
        assert_eq!(
            search.unusable,
            [
                "gone ($WAVELAB_TERMINAL): no such program",
                "warp-terminal ($TERMINAL): cannot be started with a command",
            ]
        );
        assert_eq!(search.terminals[0].name, "xterm");
    }

    #[test]
    fn kde_service_then_application_then_konsole() {
        let lab = || {
            Lab::new()
                .programs(&["konsole", "alacritty", "ghostty"])
                .set("XDG_CURRENT_DESKTOP", "KDE")
        };
        assert_eq!(first(&lab()), "Konsole: --separate -e (desktop setting)");
        let system = lab().file(
            "etc/kdeglobals",
            "[General]\nTerminalApplication=alacritty --option 'a b'\n",
        );
        assert_eq!(
            first(&system),
            "Alacritty: --option a b -e (desktop setting)"
        );
        let own = system
            .file(
                "home/.config/kdeglobals",
                "[KDE]\nTerminalService=no.desktop\n[General]\nTerminalService=ghostty.desktop\n",
            )
            .file(
                "share/applications/ghostty.desktop",
                "[Desktop Entry]\nExec=ghostty --single-instance %U\n[Desktop Action new]\nExec=no\n",
            );
        assert_eq!(
            first(&own),
            "Ghostty: --single-instance -e (desktop setting)"
        );
    }

    #[test]
    fn a_removed_kde_choice_falls_back() {
        let lab = Lab::new()
            .programs(&["konsole"])
            .set("XDG_CURRENT_DESKTOP", "KDE")
            .file(
                "home/.config/kdeglobals",
                "[General]\nTerminalApplication=alacritty\n",
            );
        assert_eq!(first(&lab), "Konsole: --separate -e (installed)");
        assert_eq!(
            search(&lab.env()).unusable,
            ["alacritty (desktop setting): no such program"]
        );
    }

    #[test]
    fn an_unknown_terminal_uses_its_desktop_entry() {
        let lab = |entry: &str| {
            Lab::new()
                .programs(&["blip"])
                .set("XDG_CURRENT_DESKTOP", "KDE")
                .file(
                    "home/.config/kdeglobals",
                    "[General]\nTerminalService=org.blip\n",
                )
                .file("home/.local/share/applications/org.blip.desktop", entry)
        };
        let plain = lab("[Desktop Entry]\nExec=blip\n");
        assert_eq!(first(&plain), "blip: -e (desktop setting)");
        let told = lab("[Desktop Entry]\nExec=blip\nX-TerminalArgExec=--run\n");
        assert_eq!(first(&told), "blip: --run (desktop setting)");
    }

    #[test]
    fn gnome_setting_only_if_it_is_a_real_choice() {
        let lab = |exec: &str| {
            Lab::new()
                .programs(&["ptyxis", "kgx", "tilix", "xdg-terminal-exec"])
                .program(
                    "gsettings",
                    &format!(
                        "[ \"$2\" = org.gnome.desktop.default-applications.terminal ] || exit 1\n\
                         case $3 in exec) echo \"'{exec}'\";; *) echo \"'-x'\";; esac"
                    ),
                )
                .set("XDG_CURRENT_DESKTOP", "ubuntu:GNOME")
        };
        assert_eq!(first(&lab("tilix")), "Tilix: -e (desktop setting)");
        let stale = first(&lab("gnome-terminal"));
        assert_eq!(stale, "Ptyxis: --new-window -- (installed)");
        assert_eq!(first(&lab("xdg-terminal-exec")), stale);
    }

    #[test]
    fn a_broken_gsettings_is_no_choice() {
        let lab = |script: &str| {
            Lab::new()
                .programs(&["mate-terminal"])
                .program("gsettings", script)
                .set("XDG_CURRENT_DESKTOP", "MATE")
        };
        let own = "MATE Terminal: -x (installed)";
        assert_eq!(first(&lab("echo No such schema >&2; exit 1")), own);
        assert_eq!(first(&lab("exec /bin/sleep 60")), own);
        assert_eq!(first(&lab("echo \"''\"")), own);
    }

    #[test]
    fn cinnamon_gives_an_unknown_terminal_its_argument() {
        let lab = Lab::new()
            .programs(&["blip"])
            .program(
                "gsettings",
                "case $2.$3 in org.cinnamon.*.exec) echo \"'blip'\";; *) echo \"'--'\";; esac",
            )
            .set("XDG_CURRENT_DESKTOP", "X-Cinnamon");
        assert_eq!(first(&lab), "blip: -- (desktop setting)");
    }

    #[test]
    fn xfce_helpers() {
        let lab = |id: &str| {
            Lab::new()
                .programs(&["xfce4-terminal", "blip", "tilix"])
                .set("XDG_CURRENT_DESKTOP", "XFCE")
                .file(
                    "home/.config/xfce4/helpers.rc",
                    &format!("WebBrowser=firefox\nTerminalEmulator={id}\n"),
                )
                .file(
                    "share/xfce4/helpers/two.desktop",
                    "[Desktop Entry]\nX-XFCE-Binaries=gone;blip;\n\
                     X-XFCE-CommandsWithParameter=%B --run %s;\n",
                )
                .file(
                    "home/.local/share/xfce4/helpers/custom-TerminalEmulator.desktop",
                    "[Desktop Entry]\nX-XFCE-CommandsWithParameter=blip -k \"%s\"\n",
                )
        };
        assert_eq!(first(&lab("tilix")), "Tilix: -e (desktop setting)");
        assert_eq!(first(&lab("two")), "blip: --run (desktop setting)");
        assert_eq!(
            first(&lab("custom-TerminalEmulator")),
            "blip: -k (desktop setting)"
        );
        assert_eq!(first(&lab("")), "Xfce Terminal: -x (installed)");
    }

    #[test]
    fn mime_default_serves_desktops_without_a_setting() {
        let lab = Lab::new()
            .programs(&["cosmic-term", "alacritty"])
            .set("XDG_CURRENT_DESKTOP", "COSMIC")
            .file(
                "home/.config/mimeapps.list",
                "[Default Applications]\nx-scheme-handler/terminal=gone.desktop;Alacritty.desktop;\n",
            )
            .file(
                "share/applications/Alacritty.desktop",
                "[Desktop Entry]\nExec=alacritty\n",
            );
        assert_eq!(first(&lab), "Alacritty: -e (desktop setting)");
    }

    #[test]
    fn debian_default_by_its_real_name() {
        let lab = |target: &str| {
            let lab = Lab::new().programs(&["gnome-terminal", "gnome-terminal.wrapper", "blip"]);
            std::os::unix::fs::symlink(lab.bin(target), lab.bin("x-terminal-emulator")).unwrap();
            lab
        };
        assert_eq!(
            first(&lab("gnome-terminal.wrapper")),
            "GNOME Terminal: --window -- (x-terminal-emulator)"
        );
        assert_eq!(
            first(&lab("blip")),
            "x-terminal-emulator: -e (x-terminal-emulator)"
        );
    }

    #[test]
    fn xdg_list_first_only_if_it_names_a_terminal() {
        let lab = |file: &str, text: &str| {
            Lab::new()
                .programs(&["konsole", "xdg-terminal-exec"])
                .set("XDG_CURRENT_DESKTOP", "KDE")
                .file(file, text)
        };
        let chosen = "xdg-terminal-exec:  (xdg-terminals.list)";
        let konsole = "Konsole: --separate -e (desktop setting)";
        let packaged = "# defaults\n\n/execarg_default:a.desktop:-x\n-a.desktop\n +b.desktop\n";
        assert_eq!(first(&lab("etc/xdg-terminals.list", packaged)), konsole);
        assert_eq!(first(&lab("etc/xdg-terminals.list", "a.desktop")), chosen);
        let own = "home/.config/kde-xdg-terminals.list";
        assert_eq!(first(&lab(own, "a.desktop:new-window")), chosen);
        let other = "home/.config/sway-xdg-terminals.list";
        assert_eq!(first(&lab(other, "a.desktop")), konsole);
    }

    #[test]
    fn a_shipped_list_comes_after_the_users_own_choice() {
        let lab = |desktop: &str| {
            Lab::new()
                .programs(&["ghostty", "alacritty", "xdg-terminal-exec"])
                .set("XDG_CURRENT_DESKTOP", desktop)
                .set("TERMINAL", "alacritty")
                .file(
                    "share/xdg-terminal-exec/xdg-terminals.list",
                    "org.gnome.Ptyxis.desktop:new-window",
                )
        };
        let shipped = "xdg-terminal-exec:  (xdg-terminals.list)";
        assert_eq!(first(&lab("sway")), "Alacritty: -e ($TERMINAL)");
        assert_eq!(first(&lab("sway").set("TERMINAL", "")), shipped);
        assert_eq!(first(&lab("ubuntu:GNOME")), shipped);
    }

    #[test]
    fn xdg_list_works_without_its_program() {
        let lab = Lab::new()
            .programs(&["konsole", "ghostty"])
            .set("XDG_CURRENT_DESKTOP", "KDE")
            .file(
                "home/.config/xdg-terminals.list",
                "-konsole.desktop\ngone.desktop\nfoot.desktop\nghostty.desktop:new\n",
            )
            .file(
                "share/applications/foot.desktop",
                "[Desktop Entry]\nExec=foot\n",
            )
            .file(
                "share/applications/ghostty.desktop",
                "[Desktop Entry]\nExec=ghostty\n",
            );
        assert_eq!(first(&lab), "Ghostty: -e (xdg-terminals.list)");
    }

    #[test]
    fn kitty_comes_before_what_the_desktop_uses() {
        let lab = || {
            Lab::new()
                .programs(&["konsole", "kitty", "xterm"])
                .set("XDG_CURRENT_DESKTOP", "KDE")
                .set("TERMINAL", "xterm")
        };
        assert_eq!(names(&lab())[0], "kitty");
        let own = lab().set("WAVELAB_TERMINAL", "konsole");
        assert_eq!(names(&own)[0], "Konsole");
    }

    #[test]
    fn installed_ones_follow_the_desktop() {
        let all = ["xterm", "foot", "ghostty", "konsole", "qterminal"];
        let lab = |desktop: &str| {
            Lab::new()
                .programs(&all)
                .set("XDG_CURRENT_DESKTOP", desktop)
                .set("DISPLAY", ":0")
        };
        assert_eq!(names(&lab("LXQt"))[0], "QTerminal");
        assert_eq!(names(&lab("Hyprland"))[0], "Ghostty");
        assert_eq!(names(&lab("sway"))[0], "Ghostty");
        assert_eq!(names(&lab("sway").set("WAYLAND_DISPLAY", "w"))[0], "foot");
        assert_eq!(names(&lab("")).last().unwrap(), "xterm");
        assert_eq!(names(&lab("")).len(), 4);
    }

    #[test]
    fn a_file_that_is_not_executable_is_no_terminal() {
        let lab = Lab::new()
            .file("bin/kitty", "text")
            .set("TERMINAL", "kitty");
        assert_eq!(first(&lab), "none");
    }
}
