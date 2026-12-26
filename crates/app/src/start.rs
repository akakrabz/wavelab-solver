//! What the command line asks for.

use std::io::IsTerminal as _;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::atomic::{AtomicBool, AtomicI32, Ordering};
use std::sync::{Arc, OnceLock};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use console::client::{self, App};
use console::{Arg, Hub, Kind, Note};

use crate::app::{StartOptions, WavelabApp};
use crate::commands::TABLE;
use crate::desk::{self, Desk};
use crate::libraries::{self, Missing, Screen};
use crate::window::Window;
use crate::{demos, install, shot, GREETING};

const HELP: &str = "\
Wavelab Solver: fields, waves, lines and antennas.

  wavelab-solver [PROJECT.wavelab]    open the window, and a console in your terminal
  wavelab-solver --run FILE           run a command file without a window
  wavelab-solver send COMMAND         run one command in the app that is open
  wavelab-solver console              one more console for the app that is open
                                      (--app PID after `send` or `console` picks one of several)
  wavelab-solver --install            put it in the menu, and open .wavelab files with a double click
                                      (for you alone; --uninstall takes it away)

  --no-console      open the window only
  --tab NAME        start on this tab, --preset NUMBER with this example (from 0)
  --demo NAME       start with a ready scene; `demo` in the console lists them
  --theme dark|light
  --shot FILE.png   save a picture of a tab and leave (--size 1360x880, --scale 2)
  --version, --help

In the console, `help` lists the commands.";

/// Options that take a value and set how the lab starts.
const LAB: [&str; 21] = [
    "example", "theme", "tool", "tab", "preset", "time", "view", "cam", "look", "bg", "sun",
    "ambient", "bare", "notation", "steer", "set", "shot", "size", "scale", "font", "layers",
];

#[derive(Debug, Default, PartialEq)]
struct Request {
    /// `--key value` pairs for [`StartOptions`].
    lab: Vec<(String, String)>,
    project: Option<PathBuf>,
    run: Option<PathBuf>,
    /// Name of a demo.
    demo: Option<String>,
    no_console: bool,
}

fn parse(args: &[String]) -> Result<Request, String> {
    let mut out = Request::default();
    let mut args = args.iter();
    while let Some(a) = args.next() {
        let mut value = || {
            let v = args.next().cloned();
            v.ok_or_else(|| format!("{a} needs a value"))
        };
        match a.strip_prefix("--") {
            Some("no-console") => out.no_console = true,
            Some("run") => out.run = Some(value()?.into()),
            Some("demo") => out.demo = Some(value()?),
            Some("bare") => {
                // alone it means on, and the next word is not its own
                let next = args.clone().next().map_or("", String::as_str);
                let v = match ["on", "1", "true", "off", "0", "false"].contains(&next) {
                    true => args.next().map_or("on", String::as_str),
                    false => "on",
                };
                out.lab.push(("bare".to_owned(), v.to_owned()));
            }
            Some(key) if LAB.contains(&key) => {
                let v = value()?;
                out.lab.push((key.to_owned(), v));
            }
            None if !a.starts_with('-') && out.project.is_none() => {
                out.project = Some(a.into());
            }
            _ => return Err(format!("unknown option {a}")),
        }
    }
    Ok(out)
}

pub fn main() -> ExitCode {
    let args: Vec<String> = std::env::args_os()
        .skip(1)
        .map(|a| a.to_string_lossy().into_owned())
        .collect();
    let first = args.first().map_or("", String::as_str);
    match first {
        "--help" | "-h" | "help" => {
            println!("{HELP}");
            return ExitCode::SUCCESS;
        }
        "--version" | "-V" | "version" => {
            println!("{GREETING}");
            return ExitCode::SUCCESS;
        }
        "--install" | "--uninstall" if args.len() > 1 => {
            eprintln!("wavelab-solver: {first} takes nothing else. Try --help");
            return ExitCode::from(2);
        }
        "--install" => return install::install_here(),
        "--uninstall" => return install::uninstall_here(),
        "console" => return attach(&args[1..]),
        "send" => return send(&args[1..]),
        // what `benchmark` runs
        "gpu-bench" => return gpu_bench::cli::main(args[1..].iter().cloned()),
        _ => {}
    }
    let request = match parse(&args) {
        Ok(r) => r,
        Err(e) => {
            eprintln!("wavelab-solver: {e}. Try --help");
            return ExitCode::from(2);
        }
    };
    let pairs = request.lab.iter().map(|(k, v)| (k.as_str(), v.as_str()));
    let start = StartOptions::from_pairs(pairs);
    let pairs = request.lab.iter().map(|(k, v)| (k.as_str(), v.as_str()));
    if let Err(e) = StartOptions::refuse(pairs).and_then(|()| start.check()) {
        eprintln!("wavelab-solver: {e}");
        return ExitCode::from(2);
    }
    let demo = request.demo.as_deref().map(demos::find).transpose();
    let demo = demo.and_then(|_| match (&request.demo, &start.shot) {
        (Some(_), Some(_)) => Err("--shot takes no --demo. Run a file with the commands \
             `demo NAME` and `picture FILE` instead: --run FILE"
            .to_owned()),
        _ => Ok(()),
    });
    if let Err(e) = demo {
        eprintln!(
            "wavelab-solver: {}",
            e.replace("`demo` lists", "`demo` in the console lists")
        );
        return ExitCode::from(2);
    }
    if let Some(file) = start.shot.clone() {
        return match shot::take(start, file.as_ref()) {
            Ok(report) => {
                print!("{report}");
                ExitCode::SUCCESS
            }
            Err(e) => {
                eprintln!("wavelab-solver: {e}");
                ExitCode::FAILURE
            }
        };
    }
    match &request.run {
        Some(file) => headless(&start, &request, file),
        None => window(start, &request),
    }
}

const NOT_OPEN: &str = "Wavelab Solver is not open. Start it with: wavelab-solver";

/// `--app PID` in front of the other words, if it is there.
fn app_option(args: &[String]) -> Result<(Option<u32>, &[String]), String> {
    match args {
        [flag, pid, rest @ ..] if flag == "--app" => match pid.parse() {
            Ok(pid) => Ok((Some(pid), rest)),
            Err(_) => Err(format!(
                "--app needs the process number of an open app, not `{pid}`."
            )),
        },
        [flag] if flag == "--app" => Err("--app needs the process number of an open app.".into()),
        _ => Ok((None, args)),
    }
}

/// The wanted app or else the newest, and what to say if that was a choice.
fn choose(apps: Vec<App>, wanted: Option<u32>) -> Result<(PathBuf, Option<String>), String> {
    let name = |app: &App| {
        let title = match app.title.as_str() {
            "" => "an unnamed project",
            title => title,
        };
        format!("{title} (--app {})", app.process)
    };
    let list = |apps: &[App]| apps.iter().map(name).collect::<Vec<_>>().join(", ");
    match (apps.as_slice(), wanted) {
        ([], _) => Err(NOT_OPEN.into()),
        (all, Some(pid)) => match all.iter().find(|app| app.process == pid) {
            Some(app) => Ok((app.socket.clone(), None)),
            None => Err(format!(
                "No open Wavelab Solver has the process number {pid}. Open now: {}.",
                list(all)
            )),
        },
        ([only], None) => Ok((only.socket.clone(), None)),
        ([newest, others @ ..], None) => {
            let text = format!(
                "{} apps are open. Using the newest, {}. Also open: {}.",
                apps.len(),
                name(newest),
                list(others)
            );
            Ok((newest.socket.clone(), Some(text)))
        }
    }
}

/// [`choose`] among the apps that run; the remark goes to standard error.
fn open_app(wanted: Option<u32>) -> Result<PathBuf, String> {
    let (socket, remark) = choose(client::running(), wanted)?;
    if let Some(text) = remark {
        eprintln!("{text}");
    }
    Ok(socket)
}

/// `console [--app PID | --socket FILE]`
fn attach(args: &[String]) -> ExitCode {
    let wrong = |e: &str| {
        eprintln!("{e}");
        ExitCode::from(2)
    };
    let socket = match args {
        [flag, file] if flag == "--socket" => Ok(file.into()),
        _ => match app_option(args) {
            Ok((pid, [])) => open_app(pid),
            Ok(_) => return wrong("Usage: wavelab-solver console [--app PID]"),
            Err(e) => return wrong(&e),
        },
    };
    let socket: PathBuf = match socket {
        Ok(socket) => socket,
        Err(e) => {
            eprintln!("{e}");
            return ExitCode::FAILURE;
        }
    };
    match client::run(&socket) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("The console could not reach the app: {e}");
            // its window would vanish with the message
            if std::io::stdin().is_terminal() {
                eprintln!("Press Enter to close.");
                std::io::stdin().read_line(&mut String::new()).ok();
            }
            ExitCode::FAILURE
        }
    }
}

/// `send [--app PID] COMMAND`
fn send(args: &[String]) -> ExitCode {
    let line = app_option(args).and_then(|(pid, words)| {
        let words = match words {
            [] => Err("Usage: wavelab-solver send [--app PID] COMMAND".to_owned()),
            [line] => console::words::split(line),
            words => Ok(words.to_vec()),
        };
        Ok((pid, from_here(&words?)))
    });
    let (pid, line) = match line {
        Ok(line) => line,
        Err(e) => {
            eprintln!("{e}");
            return ExitCode::from(2);
        }
    };
    let sent =
        open_app(pid).and_then(|socket| client::send(&socket, &[line]).map_err(|e| e.to_string()));
    match sent {
        Ok(true) => ExitCode::SUCCESS,
        Ok(false) => ExitCode::FAILURE,
        Err(e) => {
            eprintln!("{e}");
            ExitCode::FAILURE
        }
    }
}

/// One line; files named from this folder, not from the app's.
fn from_here(words: &[String]) -> String {
    let command = words.first().and_then(|w| TABLE.find(w).ok());
    let args = command.map_or(&[][..], |c| c.args);
    // the one word that may stand for a file and is none
    let ends = |w: &str| w == "stop" && command.is_some_and(|c| c.name == "record");
    // a flag may stand anywhere, and takes no place
    let mut places = args.iter();
    let whole = words.iter().enumerate().map(|(i, w)| {
        let place = (i > 0 && !w.starts_with("--")).then(|| places.next());
        let file = matches!(place.flatten(), Some(Arg::File(_))) && !ends(w);
        match std::path::absolute(w) {
            Ok(p) if file && !w.starts_with('~') => {
                // `.` is a folder; its whole path would look like a file's
                let end = match Path::new(w).file_name() {
                    None if !w.ends_with('/') => "/",
                    _ => "",
                };
                console::words::quote(&format!("{}{end}", p.display()))
            }
            _ => console::words::quote(w),
        }
    });
    whole.collect::<Vec<_>>().join(" ")
}

fn load_line(project: &Path) -> String {
    let file = project.display().to_string();
    format!("load {}", console::words::quote(&file))
}

/// The project and the demo that the command line names.
fn first_lines(request: &Request, project: Option<&Path>) -> Vec<String> {
    let demo = request.demo.as_ref();
    let demo = demo.map(|name| format!("demo {}", console::words::quote(name)));
    project.map(load_line).into_iter().chain(demo).collect()
}

fn headless(start: &StartOptions, request: &Request, file: &Path) -> ExitCode {
    let main = std::thread::current();
    // other terminals should find the window, not this
    let hub = match Hub::open_unlisted(GREETING, TABLE, move || main.unpark()) {
        Ok(h) => h,
        Err(e) => {
            eprintln!("wavelab-solver: the console could not start: {e}");
            return ExitCode::FAILURE;
        }
    };
    let ctx = egui::Context::default();
    let lab = WavelabApp::new(&ctx, start);
    let mut desk = Desk::new(&ctx, hub.clone(), lab, false);
    let mut lines = first_lines(request, request.project.as_deref());
    let script = console::words::quote(&file.display().to_string());
    lines.push(format!("run {script}"));
    let socket = hub.path().to_owned();
    let sender = std::thread::spawn(move || client::send(&socket, &lines));
    let mut time = 0.0;
    // a second terminal may have said `quit`
    while !(sender.is_finished() && desk.idle() || desk.quitting) {
        desk.tick();
        if desk.measuring() {
            draw_nowhere(&ctx, &mut desk, &mut time);
        } else {
            std::thread::park_timeout(Duration::from_millis(5));
        }
    }
    desk.shut();
    // that also ends the sender
    hub.close();
    let ok = matches!(sender.join(), Ok(Ok(true)));
    if ok {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    }
}

/// One frame that nobody sees, for `performance`.
fn draw_nowhere(ctx: &egui::Context, desk: &mut Desk, time: &mut f64) {
    let begin = Instant::now();
    let size = egui::vec2(1360.0, 880.0);
    *time += 1.0 / 60.0;
    let input = egui::RawInput {
        screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, size)),
        time: Some(*time),
        ..Default::default()
    };
    let mut out = ctx.run_ui(input, |ui| {
        desk.lab.show(ui);
    });
    let shapes = std::mem::take(&mut out.shapes);
    ctx.tessellate(shapes, 1.0);
    out.drop_without_applying_deltas();
    desk.frames.add(begin, begin.elapsed());
}

fn window(start: StartOptions, request: &Request) -> ExitCode {
    let project = request.project.as_deref();
    let project = project.map(|p| std::path::absolute(p).unwrap_or_else(|_| p.to_owned()));
    // a double click starts in the root folder on some desktops
    if std::env::current_dir().is_ok_and(|d| d == Path::new("/")) {
        if let Some(home) = std::env::var_os("HOME") {
            std::env::set_current_dir(home).ok();
        }
    }
    let shared: Arc<OnceLock<egui::Context>> = Arc::default();
    let wake = {
        let shared = shared.clone();
        move || {
            if let Some(ctx) = shared.get() {
                ctx.request_repaint();
            }
        }
    };
    let hub = match Hub::open(GREETING, TABLE, wake) {
        Ok(h) => h,
        Err(e) => {
            eprintln!("wavelab-solver: the console could not start: {e}");
            return ExitCode::FAILURE;
        }
    };
    Relay::install(&hub);
    let terminal = own_terminal();
    report_panics(&hub, terminal);
    // SAFETY: a plain call; the function lives as long as the program
    unsafe { libc::atexit(crate::sessions::rescue) };
    quit_on_signals(&hub, terminal);
    // before the window, so that a console can say why there is none
    let console = terminal.map(|_| {
        let socket = hub.path().to_owned();
        std::thread::spawn(move || {
            client::run(&socket).ok();
        })
    });
    let own_console = terminal.is_none() && !request.no_console;
    let first = first_lines(request, project.as_deref());
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("Wavelab Solver")
            .with_app_id("wavelab-solver")
            .with_inner_size([1360.0, 880.0])
            .with_min_inner_size([760.0, 520.0]),
        ..Default::default()
    };
    let screen = Screen::of(|name| std::env::var(name).ok());
    let result = if let Some(e) = screen.and_then(libraries::missing) {
        // the window toolkit would crash, or blame the screen
        Err((Lack::Package(e.why), e.technical))
    } else {
        let hub = hub.clone();
        let ended = eframe::run_native(
            "Wavelab Solver",
            options,
            Box::new(move |cc| {
                shared.set(cc.egui_ctx.clone()).ok();
                let lab = WavelabApp::new(&cc.egui_ctx, &start);
                let desk = Desk::new(&cc.egui_ctx, hub.clone(), lab, true);
                if own_console {
                    desk.open_console();
                }
                for line in first {
                    hub.push(line);
                }
                Ok(Box::new(Window::new(desk)))
            }),
        );
        ended.map_err(|e| lack(&e, || screen.and_then(libraries::no_opengl)))
    };
    let code = match result {
        Ok(()) => ExitCode::SUCCESS,
        Err((lack, technical)) => {
            let text = no_window(&lack, &technical, |name| std::env::var(name).ok());
            hub.say(Note::new(Kind::Error, &text));
            // this can be over before the console has started
            if !(console.is_some() && await_terminal(&hub, Duration::from_secs(1), || false)) {
                eprintln!("wavelab-solver: {text}");
            }
            // a terminal needs a screen as well
            if own_console && lack != Lack::Screen {
                let failed = Arc::new(AtomicBool::new(false));
                let told = failed.clone();
                desk::open_console(&hub, move |_| told.store(true, Ordering::Relaxed));
                let gave_up = || failed.load(Ordering::Relaxed);
                await_terminal(&hub, Duration::from_secs(10), gave_up);
                std::thread::sleep(Duration::from_millis(300));
                // no goodbye: the terminal stays until its reader has seen why
                std::process::exit(1);
            }
            ExitCode::FAILURE
        }
    };
    hub.close();
    leave(console);
    restore(terminal);
    code
}

/// What a window lacks.
#[derive(Debug, PartialEq)]
enum Lack {
    Screen,
    OpenGl,
    /// Something to install, as [`libraries`] says it.
    Package(String),
    Other,
}

/// What is missing, and the library's own text about it.
fn lack(e: &eframe::Error, no_opengl: impl Fn() -> Option<Missing>) -> (Lack, String) {
    use eframe::Error::{Glutin, NoGlutinConfigs, OpenGL, Winit, WinitEventLoop};
    let kind = match e {
        Winit(_) | WinitEventLoop(_) => Lack::Screen,
        Glutin(_) | NoGlutinConfigs(..) | OpenGL(_) => Lack::OpenGl,
        _ => Lack::Other,
    };
    let text = match e {
        // the whole text lists every property that was wished for
        NoGlutinConfigs(_, e) => format!("no OpenGL configuration fits: {e}"),
        e => e.to_string(),
    };
    match (kind == Lack::OpenGl).then(no_opengl).flatten() {
        Some(e) => (Lack::Package(e.why), format!("{text}; {}", e.technical)),
        None => (kind, text),
    }
}

/// Why there is no window and what to check, then the technical text on a second line.
fn no_window(lack: &Lack, technical: &str, var: impl Fn(&str) -> Option<String>) -> String {
    let var = |name| Some((name, var(name).filter(|value| !value.is_empty())?));
    let screens = ["WAYLAND_DISPLAY", "DISPLAY"].into_iter().filter_map(var);
    let screens: Vec<String> = screens.map(|(k, v)| format!("{k}={v}")).collect();
    let why = match lack {
        Lack::OpenGl => "The graphics driver offers no OpenGL that the app can use. \
             Check the driver; after an update of it, restart the computer."
            .to_owned(),
        Lack::Screen if screens.is_empty() => "There is no graphical session here: \
             neither DISPLAY nor WAYLAND_DISPLAY is set. Start the app from the desktop. \
             `wavelab-solver --run FILE` needs no window."
            .to_owned(),
        Lack::Screen => format!(
            "No screen answers at {}. Check that the graphical session runs and has this name.",
            screens.join(" or ")
        ),
        Lack::Package(why) => why.clone(),
        Lack::Other => "This may be a bug in Wavelab Solver.".to_owned(),
    };
    let technical = without_paths(technical);
    format!("The window could not open. {why}\nTechnical: {technical}")
}

/// Take out where in its source a library noticed an error.
fn without_paths(text: &str) -> String {
    let mut text = text.to_owned();
    while let Some(end) = text.find(".rs:") {
        let start = text[..end]
            .rfind(char::is_whitespace)
            .map_or(0, |at| at + 1);
        let place = text[end..].find(char::is_whitespace);
        let place = place.map_or(text.len(), |at| end + at + 1);
        text.replace_range(start..place, "");
    }
    text.replace("os error at ", "").trim_end().to_owned()
}

/// Is a console there before the time is up?
fn await_terminal(hub: &Hub, time: Duration, gave_up: impl Fn() -> bool) -> bool {
    let end = Instant::now() + time;
    while hub.terminals() == 0 && !gave_up() && Instant::now() < end {
        std::thread::sleep(Duration::from_millis(10));
    }
    hub.terminals() > 0
}

/// Let the console on this terminal say goodbye.
fn leave(console: Option<JoinHandle<()>>) {
    let end = Instant::now() + Duration::from_secs(1);
    if let Some(console) = console {
        while !console.is_finished() && Instant::now() < end {
            std::thread::sleep(Duration::from_millis(5));
        }
    }
}

/// Settings of the terminal this was typed in, if we may read from it.
fn own_terminal() -> Option<libc::termios> {
    if !std::io::stdin().is_terminal() || !std::io::stdout().is_terminal() {
        return None;
    }
    // SAFETY: plain calls on our standard input; the struct is filled on success
    unsafe {
        // started with `&`: reading would stop us
        if libc::tcgetpgrp(0) != libc::getpgrp() {
            return None;
        }
        let mut now = std::mem::zeroed();
        (libc::tcgetattr(0, &mut now) == 0).then_some(now)
    }
}

/// The line editor may be cut off in the middle.
fn restore(terminal: Option<libc::termios>) {
    if let Some(t) = terminal {
        // SAFETY: plain calls; the settings were read from the same terminal
        unsafe {
            // in the background this would stop us, and the shell has set it already
            if libc::tcgetpgrp(0) == libc::getpgrp() {
                client::abandon();
                libc::tcsetattr(0, libc::TCSANOW, &t);
            }
        }
    }
}

/// Written to by the signal handler.
static SIGNALS: AtomicI32 = AtomicI32::new(-1);

extern "C" fn on_signal(_: libc::c_int) {
    // SAFETY: write is allowed in a handler
    unsafe { libc::write(SIGNALS.load(Ordering::Relaxed), [0u8].as_ptr().cast(), 1) };
}

/// A terminal that closes may send two signals, and a person may press twice.
const SAME: Duration = Duration::from_secs(2);

/// Ctrl+C in the shell, a closed terminal or a shutdown: quit in order.
///
/// One more, [`SAME`] or longer after the first, ends the app at once.
fn quit_on_signals(hub: &Hub, terminal: Option<libc::termios>) {
    use std::io::Read as _;
    use std::os::fd::IntoRawFd as _;
    let Ok((mut heard, bell)) = std::io::pipe() else {
        return;
    };
    SIGNALS.store(bell.into_raw_fd(), Ordering::Relaxed);
    let hub = hub.clone();
    std::thread::spawn(move || {
        let mut byte = [0];
        let mut first: Option<Instant> = None;
        while heard.read_exact(&mut byte).is_ok() {
            match first {
                None => {
                    first = Some(Instant::now());
                    hub.push("quit");
                }
                Some(at) if at.elapsed() < SAME => {}
                Some(_) => {
                    hub.close();
                    std::thread::sleep(Duration::from_millis(50));
                    restore(terminal);
                    std::process::exit(130);
                }
            }
        }
    });
    let handler = on_signal as extern "C" fn(libc::c_int);
    for signal in [libc::SIGINT, libc::SIGTERM, libc::SIGHUP] {
        // SAFETY: the handler only writes to a pipe; programs we start get the default back
        unsafe {
            let mut action: libc::sigaction = std::mem::zeroed();
            let known = libc::sigaction(signal, std::ptr::null(), &mut action) == 0;
            // `nohup` wants it so
            if known && action.sa_sigaction == libc::SIG_IGN {
                continue;
            }
            action = std::mem::zeroed();
            action.sa_sigaction = handler as usize;
            action.sa_flags = libc::SA_RESTART;
            libc::sigaction(signal, &action, std::ptr::null_mut());
        }
    }
}

/// A crash says so in the console before the app is gone.
fn report_panics(hub: &Hub, terminal: Option<libc::termios>) {
    let hub = hub.clone();
    let usual = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        hub.say(Note::new(
            Kind::Error,
            format!("Wavelab Solver has a bug: {info}"),
        ));
        usual(info);
        if std::thread::current().name() == Some("main") {
            std::thread::sleep(Duration::from_millis(300));
            restore(terminal);
            std::process::exit(101);
        }
    }));
}

/// Warnings of the libraries go to the console.
struct Relay {
    hub: Hub,
}

impl Relay {
    fn install(hub: &Hub) {
        let relay = Self { hub: hub.clone() };
        if log::set_boxed_logger(Box::new(relay)).is_ok() {
            log::set_max_level(log::LevelFilter::Warn);
        }
    }
}

impl log::Log for Relay {
    fn enabled(&self, m: &log::Metadata) -> bool {
        m.level() <= log::Level::Warn
    }

    fn log(&self, r: &log::Record) {
        if self.enabled(r.metadata()) {
            let kind = match r.level() {
                log::Level::Error => Kind::Error,
                _ => Kind::Warn,
            };
            let from = r.target().split(':').next().unwrap_or("").to_owned();
            let text = r.args().to_string();
            // `window` says the first in better words, the desk the second
            let known = from == "eframe" && text.starts_with("Exiting because of error");
            if known || crate::program::heard(r.target(), &text) {
                return;
            }
            self.hub.say(Note { kind, from, text });
        }
    }

    fn flush(&self) {}
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(line: &str) -> Vec<String> {
        line.split_whitespace().map(str::to_owned).collect()
    }

    #[test]
    fn a_demo_after_the_project() {
        let request = parse(&args("--demo stub my.wavelab --run a.txt")).unwrap();
        assert_eq!(request.demo.as_deref(), Some("stub"));
        let lines = first_lines(&request, request.project.as_deref());
        assert_eq!(lines, ["load my.wavelab", "demo stub"]);
        assert!(parse(&args("--demo"))
            .unwrap_err()
            .contains("needs a value"));
    }

    #[test]
    fn sent_files_are_named_from_here() {
        let here = std::env::current_dir().unwrap();
        let line = from_here(&args("load my.wavelab"));
        let want = here.join("my.wavelab").display().to_string();
        assert!(line.contains(&want), "{line}");
        assert_eq!(from_here(&args("load ~/a")), "load ~/a");
        assert_eq!(from_here(&args("set line.z0 75")), "set line.z0 75");
        for line in [
            "save my.wavelab --replace",
            "save --replace my.wavelab",
            "log --replace my.wavelab",
            "picture --replace my.wavelab 300x200 1",
            "record my.wavelab",
            "record stop",
        ] {
            let sent = from_here(&args(line));
            assert_eq!(sent, line.replace("my.wavelab", &want));
        }
        assert_eq!(from_here(&args("save --replace")), "save --replace");
        let folder = format!("{}/", here.display());
        assert_eq!(from_here(&args("save .")), format!("save {folder}"));
        assert_eq!(from_here(&args("folder .")), format!("folder {folder}"));
    }

    /// The console ends a job by itself, so it must know the word as we do.
    #[test]
    fn the_console_knows_stop() {
        for word in ["st", "sto", "stop", "STOP", " stop "] {
            assert!(client::is_stop(word), "{word}");
            assert_eq!(TABLE.find(word.trim()).unwrap().name, "stop");
        }
        for word in ["s", "", "stopp", "stop now", "\"", "# stop"] {
            assert!(!client::is_stop(word), "{word}");
        }
        for word in ["q", "quit", "exi", "exit"] {
            assert!(client::is_quit(word), "{word}");
            assert_eq!(TABLE.find(word).unwrap().name, "quit");
        }
    }

    #[test]
    fn one_of_several_apps() {
        let app = |process: u32, title: &str| App {
            socket: format!("/run/{process}.sock").into(),
            process,
            title: title.into(),
        };
        let three = || vec![app(30, "filter"), app(20, ""), app(10, "line")];
        let socket = |pid: u32| PathBuf::from(format!("/run/{pid}.sock"));
        assert_eq!(choose(vec![], None).unwrap_err(), NOT_OPEN);
        assert_eq!(choose(vec![app(5, "a")], None), Ok((socket(5), None)));
        let (newest, remark) = choose(three(), None).unwrap();
        assert_eq!(newest, socket(30));
        assert_eq!(
            remark.unwrap(),
            "3 apps are open. Using the newest, filter (--app 30). \
             Also open: an unnamed project (--app 20), line (--app 10)."
        );
        assert_eq!(choose(three(), Some(10)), Ok((socket(10), None)));
        let gone = choose(three(), Some(11)).unwrap_err();
        assert!(gone.contains("number 11") && gone.contains("line (--app 10)"));

        let words = args("--app 20 set a 1");
        assert_eq!(app_option(&words), Ok((Some(20), &words[2..])));
        let words = args("print --app 20");
        assert_eq!(app_option(&words), Ok((None, &words[..])));
        for bad in ["--app", "--app x", "--app -1 stop"] {
            assert!(app_option(&args(bad)).is_err(), "{bad}");
        }
    }

    #[test]
    fn why_there_is_no_window() {
        let place = "/root/.cargo/registry/src/index.crates.io-1/winit-0.30.13/src/linux/mod.rs";
        assert_eq!(
            without_paths(&format!("winit error: os error at {place}:760: no display")),
            "winit error: no display"
        );
        assert_eq!(without_paths(&format!("a {place}:7")), "a");
        assert_eq!(without_paths("nothing to take out"), "nothing to take out");

        let internals = format!("winit EventLoopError: os error at {place}:7: no display");
        let none = |_: &str| None;
        let bare = no_window(&Lack::Screen, &internals, none);
        let (plain, technical) = bare.split_once('\n').unwrap();
        assert!(plain.contains("neither DISPLAY nor WAYLAND_DISPLAY is set"));
        assert_eq!(technical, "Technical: winit EventLoopError: no display");
        let empty = |_: &str| Some(String::new());
        assert_eq!(no_window(&Lack::Screen, &internals, empty), bare);
        let ninth = |name: &str| (name == "DISPLAY").then(|| ":9".to_owned());
        let text = no_window(&Lack::Screen, &internals, ninth);
        assert!(text.contains("No screen answers at DISPLAY=:9."), "{text}");
        let text = no_window(&Lack::OpenGl, "no OpenGL", ninth);
        assert!(text.contains("Check the driver"), "{text}");

        let broken = eframe::Error::AppCreation("no home".into());
        let (kind, technical) = lack(&broken, || None);
        assert!(kind == Lack::Other && technical.ends_with("no home"));
        let text = no_window(&Lack::Package("Install it.".into()), "no such file", ninth);
        assert_eq!(
            text,
            "The window could not open. Install it.\nTechnical: no such file"
        );
    }

    const CHILD: &str = "start::tests::signalled";

    /// Alone in a process, as signals are for all threads.
    #[test]
    #[ignore = "run by the next test as a process of its own"]
    fn signalled() {
        let Some(wait) = std::env::var_os("SIGNALS_WANTED") else {
            return;
        };
        let hub = Hub::open_unlisted("Test", TABLE, || {}).unwrap();
        quit_on_signals(&hub, None);
        println!("listening");
        if wait == "none" {
            std::thread::sleep(Duration::from_millis(500));
            assert!(hub.next().is_none());
            return hub.close();
        }
        let end = Instant::now() + Duration::from_secs(10);
        let job = loop {
            if let Some(job) = hub.next() {
                break job;
            }
            assert!(Instant::now() < end, "no signal came");
            std::thread::sleep(Duration::from_millis(1));
        };
        assert_eq!(job.line, "quit");
        // an app that saves its session
        std::thread::sleep(match wait.to_str() {
            Some("late") => Duration::from_secs(20),
            _ => Duration::from_millis(500),
        });
        assert!(hub.next().is_none());
        hub.close();
    }

    #[test]
    fn a_closed_terminal_signals_twice() {
        use std::io::BufRead as _;
        use std::process::{Command, Stdio};
        let run = |wanted: &str, before: &str, pauses: &[u64]| {
            let mut child = Command::new("/bin/sh")
                .args(["-c", &format!("{before} exec \"$0\" \"$@\"")])
                .arg(std::env::current_exe().unwrap())
                .args([CHILD, "--exact", "--ignored", "--nocapture"])
                .env("SIGNALS_WANTED", wanted)
                .stdout(Stdio::piped())
                .stderr(Stdio::null())
                .spawn()
                .unwrap();
            let out = std::io::BufReader::new(child.stdout.take().unwrap());
            let mut lines = out.lines().map_while(Result::ok);
            assert!(lines.any(|line| line.ends_with("listening")));
            for &pause in pauses {
                std::thread::sleep(Duration::from_millis(pause));
                // SAFETY: a signal to our own child, which has not been waited for
                unsafe { libc::kill(child.id() as i32, libc::SIGHUP) };
            }
            lines.for_each(drop);
            child.wait().unwrap().code()
        };
        assert_eq!(run("quit", "", &[0, 1, 50]), Some(0));
        // somebody who means it
        assert_eq!(run("late", "", &[0, 2300]), Some(130));
        // as `nohup` starts it
        assert_eq!(run("none", "trap '' HUP;", &[0, 1]), Some(0));
    }

    #[test]
    fn the_command_line() {
        let r = parse(&args("--tab line --no-console my.wavelab")).unwrap();
        assert!(r.no_console);
        assert_eq!(r.project.as_deref(), Some(Path::new("my.wavelab")));
        assert_eq!(r.lab, [("tab".to_owned(), "line".to_owned())]);
        assert_eq!(parse(&[]).unwrap(), Request::default());
        let lab = |line: &str| parse(&args(line)).unwrap().lab;
        let pair = |k: &str, v: &str| (k.to_owned(), v.to_owned());
        let size = pair("size", "300x200");
        assert_eq!(
            lab("--bare --size 300x200"),
            [pair("bare", "on"), size.clone()]
        );
        assert_eq!(
            lab("--bare off --size 300x200"),
            [pair("bare", "off"), size]
        );
        assert_eq!(lab("--bare"), [pair("bare", "on")]);
        let r = parse(&args("--bare my.wavelab")).unwrap();
        assert_eq!(r.project.as_deref(), Some(Path::new("my.wavelab")));
        for bad in ["--tabb line", "--run", "a b", "-x"] {
            assert!(parse(&args(bad)).is_err(), "{bad}");
        }
    }
}
