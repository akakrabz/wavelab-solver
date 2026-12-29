//! The console's commands: names and help here, work in [`crate::desk`].

use console::{Arg, Command, Table};

use crate::project::{NOTATIONS, THEMES};

pub const TABLE: Table = Table { commands: COMMANDS };

const PROJECT: &str = "Project";
const LAB: &str = "Tabs and settings";
const SOUND: &str = "Acoustics";
const MACHINE: &str = "Computer and speed";
const CONSOLE: &str = "Console";

const FILES: &[&str] = &["wavelab", "toml"];
const TAB: Arg = Arg::List("tab");
const SETTING: Arg = Arg::List("setting");

const fn command(
    name: &'static str,
    aliases: &'static [&'static str],
    group: &'static str,
    usage: &'static str,
    about: &'static str,
    args: &'static [Arg],
    more: &'static str,
) -> Command {
    Command {
        name,
        aliases,
        group,
        usage,
        about,
        more,
        args,
    }
}

#[rustfmt::skip]
const COMMANDS: &[Command] = &[
    command("load", &["open"], PROJECT, "load FILE [--discard]", "Open a project",
        &[Arg::File(FILES), Arg::One(&["--discard"])],
        "The ending .wavelab may be left out. What was open before comes back with `restore`.\n\
         If it cannot be kept, a full disk for example, nothing is loaded unless you add --discard."),
    command("save", &[], PROJECT, "save [FILE] [--replace]", "Save every tab to a project file",
        &[Arg::File(FILES), Arg::One(&["--replace"])],
        "Without FILE, saves to the open project. A different file that exists is kept unless you add --replace,\n\
         and so is a project that another program changed in the meantime."),
    command("new", &[], PROJECT, "new [--discard]", "Start over with an empty project",
        &[Arg::One(&["--discard"])],
        "What was open before comes back with `restore`.\n\
         If it cannot be kept, a full disk for example, it stays open unless you add --discard."),
    command("restore", &[], PROJECT, "restore [NUMBER] [--discard]", "Bring back what was open before",
        &[Arg::Free("NUMBER"), Arg::One(&["--discard"])],
        "Before the last load or new, or when the app was closed or crashed. Alone: the latest.\n\
         `sessions` lists the last 20 with their numbers.\n\
         If what is open now cannot be kept, it stays open unless you add --discard."),
    command("sessions", &[], PROJECT, "sessions", "List what was open before, for `restore`",
        &[], ""),
    command("project", &["info"], PROJECT, "project", "Which file is open and what changed since it was saved",
        &[], ""),
    command("picture", &["shot"], PROJECT, "picture FILE [WIDTHxHEIGHT] [SCALE]", "Save the open tab as a PNG picture",
        &[Arg::File(&["png"]), Arg::Free("WIDTHxHEIGHT"), Arg::Free("SCALE"), Arg::One(&["--replace"])],
        "The size is in points, 1360x880 if left out; SCALE is pixels per point, 2 if left out.\n\
         A picture that exists is kept unless you add --replace.\n\
         Example: picture smith.png 900x900 3"),

    command("tabs", &[], LAB, "tabs", "List the tabs", &[], ""),
    command("tab", &["go"], LAB, "tab NAME", "Show a tab", &[TAB], "Example: tab smith"),
    command("examples", &[], LAB, "examples [TAB]", "List a tab's examples", &[TAB], ""),
    command("example", &["ex"], LAB, "example [TAB] NUMBER", "Load an example",
        &[TAB, Arg::Free("NUMBER")],
        "Uses the open tab if none is named. A part of the title works too.\n\
         Examples: example 2, example line short"),
    command("demo", &["demos"], LAB, "demo [NAME|TAB|next|back|random|commands|end]", "Open a ready scene, or list them all",
        &[Arg::List("demo")],
        "Alone: all demos by tab. With a tab: those of that tab. A part of the title works too.\n\
         The console says what to see, why it is so, and what to try.\n\
         `demo commands` lists what the scene is made of.\n\
         `demo end` brings back what was open before the demos, and your own theme and look.\n\
         Examples: demo line, demo next, demo random"),
    command("lesson", &["lessons", "guide"], LAB, "lesson [NAME|TAB|next|back|show|end]", "Open a lesson of the guide, or list them all",
        &[Arg::List("lesson")],
        "Alone: all lessons by tab. With a tab: its first lesson. A part of the title works too.\n\
         The console says what to do; `lesson show` does it for you.\n\
         `lesson end` brings back what was open before, and your own theme and look.\n\
         Examples: lesson smith, lesson smith/2, lesson next"),
    command("get", &["show"], LAB, "get [SETTING]", "Print settings",
        &[SETTING],
        "Alone: the open tab. With a tab or group: everything in it. The open tab's name may be left out.\n\
         Examples: get line.z0, get z0, get look"),
    command("set", &[], LAB, "set SETTING VALUE", "Change a setting",
        &[SETTING, Arg::Free("VALUE")],
        "Numbers may have a unit with a prefix: 2.4GHz, 300mm, 1.2k. A lone m is metres for a length.\n\
         Switches take on and off. Lists look like [25, -50].\n\
         Examples: set line.z0 75, set look.theme dark"),
    command("reset", &[], LAB, "reset [TAB]", "Put a tab back to its defaults", &[TAB], ""),
    command("report", &["read"], LAB, "report [TAB]", "Print the numbers of the readout panel", &[TAB], ""),
    command("play", &[], LAB, "play", "Run the open tab's animation", &[], ""),
    command("pause", &[], LAB, "pause", "Hold the open tab's animation", &[], ""),
    command("theme", &[], LAB, "theme dark|light|system", "Dark or light window", &[Arg::One(&THEMES)],
        "system follows the desktop."),
    command("notation", &[], LAB, "notation automatic|decimal|exponential|scientific|engineering", "How readouts write numbers",
        &[Arg::One(&NOTATIONS)],
        "Three letters are enough: notation eng"),

    command("solve", &[], SOUND, "solve", "Work out the sound around the board of the Acoustics tab",
        &[], "One solve serves every microphone. Ctrl+C or `stop` ends it."),
    command("part", &["parts"], SOUND, "part [add KIND [NAME] [X Y] | copy NAME [NEW] | remove NAME]", "List, add, copy or remove parts of the board",
        &[Arg::One(&["add", "copy", "remove"]), Arg::One(&["can", "block", "microphone"]), Arg::Free("NAME")],
        "KIND is can, block or microphone; X and Y are its place on the board, 0 0 the middle.\n\
         Sizes are settings: set acoustics.c1.height 16mm\n\
         Examples: part add can c4 12mm -8mm, part copy c1, part remove c2"),
    command("import", &[], SOUND, "import FILE [whole]", "Read a board or a body into the Acoustics tab",
        &[Arg::File(&["kicad_pcb", "stl", "step", "stp", "obj", "ply"]), Arg::One(&["whole"])],
        "A KiCad board takes the place of the one on show, with a block or a can for each part. What was found, guessed\n\
         and left out is said in full. A body (.stl, .step, .obj, .ply) is added to the board, in millimetres.\n\
         With `whole`, KiCad itself (kicad-cli) draws the board with its 3-D models, as one body."),
    command("export", &[], SOUND, "export FILE [study] [--replace]", "Save what each microphone hears from every direction",
        &[Arg::File(&["npz", "csv"]), Arg::One(&["study", "--replace"])],
        "One complex number per frequency, microphone and direction, as .npz (NumPy) or .csv. Needs a solve first.\n\
         With `study`: every run of the last sweep or monte as .csv."),
    command("sweep", &[], SOUND, "sweep [NAME FROM TO [STEPS]]", "Go through a size step by step and see the false copies",
        &[SETTING, Arg::Free("FROM"), Arg::Free("TO"), Arg::Free("STEPS")],
        "NAME is a size of a part, such as c1.x or board.width, or frequency or temperature. 9 steps if left out.\n\
         ±SIZE in place of FROM and TO goes to both sides of what it is now. A second size may follow. c*.height is all cans.\n\
         Alone: as set in the panel. Ctrl+C or `stop` ends it and keeps the runs so far.\n\
         Examples: sweep c1.x -33mm -27mm 7, sweep c1.x ±3mm 7, sweep c1.x ±3mm 7 c1.height 10mm 20mm 5"),
    command("monte", &["random"], SOUND, "monte [RUNS] [NAME=SPREAD ...] [seed=N]", "Change sizes at random: what do tolerances do?",
        &[Arg::Free("RUNS"), Arg::Free("NAME=SPREAD")],
        "SPREAD is a standard deviation. m1.gain (dB) and m1.phase (degrees) are errors of a microphone, m*.gain of all.\n\
         Alone: as set in the panel. The same seed gives the same numbers again. Ctrl+C or `stop` keeps the runs so far.\n\
         Examples: monte 200 c1.x=0.5mm c1.y=0.5mm, monte 500 m*.gain=0.5 m*.phase=3"),

    command("usage", &["top"], MACHINE, "usage [live [SECONDS]]", "What this app uses: processor, memory, graphics card",
        &[Arg::One(&["live"]), Arg::Free("SECONDS")],
        "`usage live` keeps reading until Ctrl+C."),
    command("performance", &["perf"], MACHINE, "performance [SECONDS [FILE] | start | stop [FILE]]", "Time the drawing, and record what every thread does",
        &[Arg::One(&["start", "stop"]), Arg::File(&["pftrace"]), Arg::One(&["--replace"])],
        "Alone or with SECONDS: draws as fast as the screen allows, and tells what took the time.\n\
         With FILE it also saves a trace of all threads and the graphics card, for https://ui.perfetto.dev.\n\
         `performance start` records until `performance stop`, for example during a solve.\n\
         A trace that exists is kept unless you add --replace.\n\
         Examples: performance 5, performance 5 beam.pftrace, performance stop solve.pftrace"),
    command("system", &["sys"], MACHINE, "system", "What this computer has: processor, memory, graphics card",
        &[], ""),
    command("benchmark", &["bench"], MACHINE, "benchmark [quick|normal|full] [cpu|gpu]", "Time the field solver on processor and graphics card",
        &[Arg::One(&["quick", "normal", "full", "setup"]), Arg::One(&["cpu", "gpu"])],
        "quick takes seconds and is what runs if you leave it out, normal about a minute, full needs an 8 GB card.\n\
         The graphics card needs NVIDIA's solver libraries: `benchmark setup` downloads them once (620 MB).\n\
         Ctrl+C or `stop` ends it."),

    command("run", &["source"], CONSOLE, "run FILE", "Run the commands in a text file",
        &[Arg::File(&[])],
        "One command per line, # starts a comment. Stops at the first error.\n\
         Without a window: wavelab-solver --run FILE"),
    command("record", &[], CONSOLE, "record FILE|stop [--replace]", "Write what is typed and clicked to a command file",
        &[Arg::File(&["txt"]), Arg::One(&["--replace"])],
        "`record stop` ends it. `run FILE` does the same steps again.\n\
         A file that exists is kept unless you add --replace. Lines that fail are left out."),
    command("stop", &[], CONSOLE, "stop", "Stop what is running, like Ctrl+C", &[], ""),
    command("wait", &[], CONSOLE, "wait SECONDS", "Pause, for command files", &[Arg::Free("SECONDS")], ""),
    command("print", &["echo"], CONSOLE, "print TEXT", "Print a text, for command files", &[Arg::Free("TEXT")], ""),
    command("log", &[], CONSOLE, "log FILE [--replace]", "Save the console's output to a text file",
        &[Arg::File(&["txt", "log"]), Arg::One(&["--replace"])], ""),
    command("folder", &["cd", "pwd"], CONSOLE, "folder [FOLDER]", "Show or change the folder that file names start from",
        &[Arg::File(&["/"])], ""),
    command("files", &["ls", "dir"], CONSOLE, "files [FOLDER]", "List projects, command files and pictures",
        &[Arg::File(&["/"])], ""),
    command("console", &[], CONSOLE, "console", "Open one more console window", &[], ""),
    command("history", &[], CONSOLE, "history", "Print the lines typed before", &[], ""),
    command("clear", &["cls"], CONSOLE, "clear", "Empty the screen", &[], ""),
    command("version", &[], CONSOLE, "version", "Which Wavelab Solver this is", &[], ""),
    command("help", &["?"], CONSOLE, "help [COMMAND]", "List the commands or explain one", &[Arg::List("command")], ""),
    command("quit", &["exit"], CONSOLE, "quit", "Close the app",
        &[],
        "The session is kept: `restore` brings it back next time. Ctrl+D leaves only the console."),
];

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn names_are_unique_and_the_help_is_complete() {
        let mut seen = HashSet::new();
        for c in COMMANDS {
            for n in c.aliases.iter().chain([&c.name]) {
                assert!(seen.insert(*n), "{n} twice");
            }
            assert!(c.usage.starts_with(c.name), "{}", c.usage);
            assert!(!c.about.ends_with('.') && c.about.len() < 70, "{}", c.about);
        }
        for n in NOTATIONS {
            assert!(TABLE.help(Some("notation")).unwrap().contains(n), "{n}");
        }
    }
}
