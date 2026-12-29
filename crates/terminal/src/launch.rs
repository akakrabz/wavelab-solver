//! Starting a terminal so that it outlives us.

use crate::env::Env;
use crate::known::known;
use crate::search::{search, OWN};
use crate::words::{is_plain, shell_line};
use crate::Terminal;
use std::ffi::{c_int, OsString};
use std::fs::File;
use std::io::{Read, Seek};
use std::os::unix::fs::OpenOptionsExt;
use std::os::unix::process::CommandExt;
use std::path::Path;
use std::process::{Command, ExitStatus, Stdio};
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::{Duration, Instant};

/// A terminal that still runs after this has opened its window.
const SETTLED: Duration = Duration::from_millis(1500);

extern "C" {
    fn setsid() -> c_int;
    fn fcntl(fd: c_int, cmd: c_int, ...) -> c_int;
}

pub fn open(env: &Env, title: &str, command: &[OsString]) -> Result<Terminal, String> {
    if command.is_empty() {
        return Err("There is no command to run in the terminal.".into());
    }
    let command = own_command(env, command);
    let outside = env.outside_bundle();
    let search = search(env);
    let mut tried = search.unusable;
    // why the user's own choice was no good
    let mut refused = tried.iter().find(|why| why.contains(OWN)).cloned();
    for mut terminal in search.terminals {
        match launch(&outside, &terminal, &arguments(&terminal, title, &command)) {
            Ok(()) => {
                terminal.remark = refused.map(|why| {
                    let why = why.replace(&format!(" ({OWN})"), "");
                    format!(
                        "The terminal in WAVELAB_TERMINAL did not work ({why}), so this is {}.",
                        terminal.name
                    )
                });
                return Ok(terminal);
            }
            Err(why) => {
                let why = format!("{}: {why}", terminal.program.display());
                if terminal.found == OWN {
                    refused = Some(why.clone());
                }
                tried.push(why);
            }
        }
    }
    let advice = "set WAVELAB_TERMINAL to the terminal you use, for example WAVELAB_TERMINAL=kitty";
    if tried.is_empty() {
        return Err(format!(
            "No terminal program was found. Install one, for example Konsole or xterm, or {advice}."
        ));
    }
    Err(format!(
        "No terminal window could be opened. Tried:\n  {}\nInstall another terminal, or {advice}.",
        tried.join("\n  ")
    ))
}

/// An AppImage we had to unpack must be unpacked again by the terminal.
fn own_command(env: &Env, command: &[OsString]) -> Vec<OsString> {
    let mut command = command.to_vec();
    if env.unpacked() && env.get("APPIMAGE") == Some(&command[0]) {
        command.insert(1, "--appimage-extract-and-run".into());
    }
    command
}

fn arguments(terminal: &Terminal, title: &str, command: &[OsString]) -> Vec<OsString> {
    let known = known(&terminal.program);
    let mut args = match known {
        Some(known) => known.title_args(title),
        None => Vec::new(),
    };
    args.extend(terminal.before.iter().cloned());
    let rewrites = known.is_none_or(|k| k.rewrites);
    if rewrites && !command.iter().all(|w| is_plain(w)) {
        args.extend(["/bin/sh".into(), "-c".into(), shell_line(command)]);
    } else {
        args.extend(command.iter().cloned());
    }
    args
}

/// Start the terminal; an error if it gives up at once.
fn launch(env: &Env, terminal: &Terminal, args: &[OsString]) -> Result<(), String> {
    let mut said = unnamed_file(env);
    let stderr = said.as_ref().and_then(|f| f.try_clone().ok());
    let mut command = Command::new(&terminal.program);
    command
        .args(args)
        .env_clear()
        .envs(env.vars())
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(stderr.map_or_else(Stdio::null, Stdio::from));
    // SAFETY: only calls that are allowed between fork and exec
    unsafe { command.pre_exec(detach) };
    let mut child = command.spawn().map_err(|e| e.to_string())?;
    let start = Instant::now();
    while start.elapsed() < SETTLED {
        match child.try_wait().map_err(|e| e.to_string())? {
            Some(status) => {
                let said = said.as_mut().map(last_words).unwrap_or_default();
                return if opened(terminal, status, &said) {
                    Ok(())
                } else {
                    Err(format!(
                        "{status}{}{said}",
                        if said.is_empty() { "" } else { ", " }
                    ))
                };
            }
            None => std::thread::sleep(Duration::from_millis(10)),
        }
    }
    // collects the terminal when it closes, so that no zombie stays
    let _ = std::thread::Builder::new()
        .name("terminal".into())
        .stack_size(64 * 1024)
        .spawn(move || child.wait());
    Ok(())
}

/// Leave our session and keep our open files to ourselves.
fn detach() -> std::io::Result<()> {
    const F_SETFD: c_int = 2;
    const FD_CLOEXEC: c_int = 1;
    // SAFETY: both only touch this process; a closed number is an error we skip
    unsafe {
        if setsid() == -1 {
            return Err(std::io::Error::last_os_error());
        }
        // the AppImage runtime leaves descriptors open that keep its mount busy
        for fd in 3..1024 {
            fcntl(fd, F_SETFD, FD_CLOEXEC);
        }
    }
    Ok(())
}

/// Whether a window opened: some codes tell only how the command ended.
fn opened(terminal: &Terminal, status: ExitStatus, said: &str) -> bool {
    let program = terminal.program.file_name().unwrap_or_default();
    status.success()
        || match program.to_str() {
            Some("foot") => status.code().is_some_and(|c| c != 230),
            Some("footclient") => status.code().is_some_and(|c| c != 220),
            Some("st") => said.contains("child exited"),
            // its first instance always ends with this code
            Some("mate-terminal") => status.code() == Some(255),
            _ => false,
        }
}

/// A file for error messages; a pipe would break once we are gone.
fn unnamed_file(env: &Env) -> Option<File> {
    static COUNT: AtomicU32 = AtomicU32::new(0);
    let count = COUNT.fetch_add(1, Ordering::Relaxed);
    let name = format!("wavelab-terminal-{}-{count}", std::process::id());
    let dirs = [env.get("XDG_RUNTIME_DIR"), env.get("TMPDIR")];
    let dirs = dirs.into_iter().flatten().map(Path::new);
    dirs.chain([Path::new("/tmp")]).find_map(|dir| {
        let path = dir.join(&name);
        let file = File::options()
            .read(true)
            .append(true)
            .create_new(true)
            .mode(0o600)
            .open(&path)
            .ok()?;
        std::fs::remove_file(&path).ok()?;
        Some(file)
    })
}

/// The last lines of what the terminal said, on one line.
fn last_words(file: &mut File) -> String {
    let mut text = Vec::new();
    let _ = file.rewind();
    let _ = file.take(64 * 1024).read_to_end(&mut text);
    let text = String::from_utf8_lossy(&text);
    let lines: Vec<&str> = text
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty() && !l.contains("WARNING"))
        .collect();
    let last = lines[lines.len().saturating_sub(2)..].join(" ");
    last.chars().filter(|c| !c.is_control()).take(300).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{wait_for, Lab};
    use std::os::fd::AsRawFd;

    const ODD: [&str; 7] = ["/opt/my app", "it's", "\"q\"", "$HOME", "*", "", "-e"];

    fn os(words: &[&str]) -> Vec<OsString> {
        words.iter().map(OsString::from).collect()
    }

    #[test]
    fn arguments_reach_a_plain_terminal_untouched() {
        let lab = Lab::new().terminal("kitty", "");
        let used = open(&lab.env(), "My lab", &os(&ODD)).unwrap();
        assert_eq!(used.name, "kitty");
        let given = lab.given("kitty");
        let command = given.iter().position(|word| word == "--").unwrap();
        assert_eq!(given[command + 1..], ODD);
    }

    #[test]
    fn odd_arguments_go_through_sh_where_a_terminal_rewrites_them() {
        let lab = Lab::new().terminal("konsole", "shift 4; \"$@\"");
        let out = lab.dir.join("out");
        let script = format!(
            "printf '%s|' \"$@\" >'{0}.new'; /bin/mv '{0}.new' '{0}'",
            out.display()
        );
        let mut command = os(&["/bin/sh", "-c", &script, "sh"]);
        command.extend(os(&ODD));
        open(&lab.env(), "T", &command).unwrap();
        assert_eq!(wait_for(&out), ODD.map(|w| format!("{w}|")).concat());
        let given = lab.given("konsole");
        let start = ["-p", "tabtitle=%w", "--separate", "-e", "/bin/sh", "-c"];
        assert_eq!(given[..6], start);
        assert_eq!(given.len(), 7);
        assert!(!given[6].contains("$HOME"));
    }

    #[test]
    fn simple_commands_stay_simple() {
        let lab = Lab::new().terminal("konsole", "");
        open(
            &lab.env(),
            "",
            &os(&["/opt/lab", "--console", "/run/a.sock"]),
        )
        .unwrap();
        assert_eq!(
            lab.given("konsole"),
            ["--separate", "-e", "/opt/lab", "--console", "/run/a.sock"]
        );
    }

    #[test]
    fn the_terminal_is_on_its_own_with_a_clean_environment() {
        let out = "\"$PATH|$HOME|$LD_LIBRARY_PATH|$APPIMAGE|$ARGV0\"";
        let lab = Lab::new();
        let to = lab.dir.join("seen");
        let to = to.display();
        let script = format!(
            "read -r pid _ _ _ _ session _ </proc/$$/stat\n\
             {{ echo {out}; [ \"$pid\" = \"$session\" ] && echo own; \
             for f in /proc/$$/fd/*; do echo \"${{f##*/}} $(/usr/bin/readlink $f)\"; done; \
             }} >'{to}.new'; /bin/mv '{to}.new' '{to}'"
        );
        let bin = lab.dir.join("bin");
        let bin = bin.display().to_string();
        let lab = lab
            .program("kitty", &script)
            .set("APPDIR", "/tmp/.mount_Wave")
            .set("APPIMAGE", "/opt/Wavelab.AppImage")
            .set("ARGV0", "Wavelab")
            .set("LD_LIBRARY_PATH", "/tmp/.mount_Wave/usr/lib")
            .set("PATH", format!("/tmp/.mount_Wave/usr/bin:{bin}"));
        // like the descriptors the AppImage runtime leaves behind
        let left = File::open("/dev/zero").unwrap();
        assert_ne!(unsafe { fcntl(left.as_raw_fd(), 2, 0) }, -1);
        open(&lab.env(), "T", &os(&["true"])).unwrap();
        let seen = wait_for(&lab.dir.join("seen"));
        let home = lab.dir.join("home");
        assert!(
            seen.starts_with(&format!("{bin}|{}|||\nown\n", home.display())),
            "{seen}"
        );
        assert!(seen.contains("\n0 /dev/null\n"), "{seen}");
        assert!(!seen.contains("/dev/zero"), "{seen}");
    }

    #[test]
    fn a_terminal_that_fails_at_once_gives_way_to_the_next() {
        let lab = Lab::new()
            .terminal(
                "kitty",
                "echo 'Gtk-WARNING: noise' >&2; echo 'no display' >&2; exit 1",
            )
            .terminal("alacritty", "");
        let used = open(&lab.env(), "T", &os(&["true"])).unwrap();
        assert_eq!(used.name, "Alacritty");
        assert_eq!(lab.given("kitty").last().unwrap(), "true");
    }

    #[test]
    fn the_error_says_what_was_tried() {
        let lab = Lab::new()
            .terminal("kitty", "echo 'cannot open display :9' >&2; exit 1")
            .terminal("alacritty", "kill -9 $$")
            .set("WAVELAB_TERMINAL", "gone");
        let why = open(&lab.env(), "T", &os(&["true"])).unwrap_err();
        for part in [
            "gone ($WAVELAB_TERMINAL): no such program",
            "/kitty: exit status: 1, cannot open display :9\n",
            "/alacritty: signal: 9",
            "WAVELAB_TERMINAL=kitty",
        ] {
            assert!(why.contains(part), "{part} is not in {why}");
        }
        let none = open(&Lab::new().env(), "T", &os(&["true"])).unwrap_err();
        assert!(none.starts_with("No terminal program was found."), "{none}");
        assert!(open(&lab.env(), "T", &[]).is_err());
    }

    #[test]
    fn a_program_that_is_no_program_is_an_error() {
        let lab = Lab::new().program("kitty", "");
        let broken = lab.dir.join("bin/alacritty");
        let status = Command::new("/bin/sh")
            .args([
                "-c",
                "printf '#!/no/such/shell\\n' >\"$0\"; chmod +x \"$0\"",
            ])
            .arg(&broken)
            .status();
        assert!(status.unwrap().success());
        let lab = lab.set("WAVELAB_TERMINAL", "alacritty");
        assert_eq!(open(&lab.env(), "T", &os(&["true"])).unwrap().name, "kitty");
    }

    #[test]
    fn a_running_terminal_keeps_its_error_file_and_leaves_no_zombie() {
        let lab = Lab::new();
        let done = lab.dir.join("done");
        let script = format!(
            "/bin/sleep 2; echo late >&2 && echo $$ >'{0}.new'; /bin/mv '{0}.new' '{0}'",
            done.display()
        );
        let lab = lab.terminal("kitty", &script);
        let start = Instant::now();
        open(&lab.env(), "T", &os(&["true"])).unwrap();
        assert!(start.elapsed() >= SETTLED && !done.exists());
        let pid = wait_for(&done);
        let process = Path::new("/proc").join(pid.trim());
        let start = Instant::now();
        while process.exists() {
            assert!(start.elapsed() < Duration::from_secs(5), "a zombie stays");
            std::thread::sleep(Duration::from_millis(10));
        }
        let left: Vec<_> = std::fs::read_dir(lab.dir.join("bin")).unwrap().collect();
        assert_eq!(left.len(), 1, "a file stays behind");
    }

    #[test]
    fn exit_codes_that_come_from_the_command_are_no_failure() {
        for (program, code, opens) in [
            ("foot", 3, true),
            ("foot", 230, false),
            ("mate-terminal", 255, true),
            ("mate-terminal", 1, false),
            ("kitty", 3, false),
        ] {
            let lab = Lab::new()
                .terminal(program, &format!("exit {code}"))
                .set("TERMINAL", program);
            let result = open(&lab.env(), "T", &os(&["true"]));
            assert_eq!(result.is_ok(), opens, "{program} {code}");
        }
    }

    #[test]
    fn an_unpacked_appimage_is_unpacked_again() {
        let lab = |dir: &str| {
            Lab::new()
                .terminal("kitty", "")
                .set("APPDIR", dir)
                .set("APPIMAGE", "/opt/Wavelab.AppImage")
        };
        let run = |lab: Lab, command: &[&str]| {
            open(&lab.env(), "", &os(command)).unwrap();
            let given = lab.given("kitty");
            let command = given.iter().position(|word| word == "--").unwrap();
            given[command + 1..].to_vec()
        };
        let ours = ["/opt/Wavelab.AppImage", "--console"];
        assert_eq!(run(lab("/tmp/.mount_a"), &ours), ours);
        let unpacked = [
            "/opt/Wavelab.AppImage",
            "--appimage-extract-and-run",
            "--console",
        ];
        assert_eq!(run(lab("/tmp/appimage_extracted_1f"), &ours), unpacked);
        assert_eq!(run(lab("/tmp/appimage_extracted_1f"), &["top"]), ["top"]);
    }

    #[test]
    fn a_choice_that_does_not_work_is_told() {
        let lab = |own: &str| {
            Lab::new()
                .terminal("kitty", "")
                .terminal("alacritty", "echo 'no display' >&2; exit 1")
                .set("TERMINAL", "gone")
                .set("WAVELAB_TERMINAL", own)
        };
        let remark = |own: &str| {
            let used = open(&lab(own).env(), "T", &os(&["true"])).unwrap();
            assert_eq!(used.name, "kitty");
            used.remark
        };
        assert_eq!(
            remark("nonsense -e").unwrap(),
            "The terminal in WAVELAB_TERMINAL did not work (nonsense: no such program), \
             so this is kitty."
        );
        let failed = remark("alacritty").unwrap();
        assert!(failed.contains("exit status: 1, no display"), "{failed}");
        // the other settings are not ours to complain about
        assert_eq!(remark("kitty"), None);
        assert_eq!(remark(""), None);
    }
}
