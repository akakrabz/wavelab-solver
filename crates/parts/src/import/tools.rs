//! Programs of others on this computer: KiCad, and CAD tools that read STEP.

use super::stl::{triangles, Triangle};
use std::collections::HashMap;
use std::ffi::OsStr;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::{Duration, Instant};

/// Boards with thousands of models take KiCad minutes.
const LIMIT: Duration = Duration::from_secs(600);

/// Path variables from KiCad's own settings, the newest version last.
pub fn kicad_paths() -> HashMap<String, String> {
    let home = std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config"));
    let config = std::env::var_os("KICAD_CONFIG_HOME").or(std::env::var_os("XDG_CONFIG_HOME"));
    let Some(folder) = config.map(PathBuf::from).or(home) else {
        return HashMap::new();
    };
    let mut files: Vec<PathBuf> = Vec::new();
    let versions = std::fs::read_dir(folder.join("kicad"));
    for v in versions.into_iter().flatten().flatten() {
        files.push(v.path().join("kicad_common.json"));
    }
    files.sort();
    let mut out = HashMap::new();
    for f in files {
        let Ok(text) = std::fs::read_to_string(f) else {
            continue;
        };
        // "environment": { "vars": { "NAME": "path", … } }
        let Some((_, vars)) = text.split_once("\"vars\"") else {
            continue;
        };
        let Some(vars) = vars.split_once('{').and_then(|v| v.1.split_once('}')) else {
            continue;
        };
        let words: Vec<&str> = vars.0.split('"').collect();
        for w in words.chunks(4) {
            if let [_, name, colon, value, ..] = w {
                if colon.trim() == ":" {
                    out.insert((*name).to_string(), value.replace("\\\\", "/"));
                }
            }
        }
    }
    out
}

/// A program on the search path.
fn find(names: &[&str]) -> Option<PathBuf> {
    let folders = std::env::var_os("PATH")?;
    let folders: Vec<PathBuf> = std::env::split_paths(&folders).collect();
    let all = names
        .iter()
        .flat_map(|n| folders.iter().map(move |f| f.join(n)));
    all.into_iter().find(|p| p.is_file())
}

/// A folder of our own that goes away with this value.
struct Scratch(PathBuf);

impl Scratch {
    fn new() -> Result<Self, String> {
        static NEXT: AtomicU32 = AtomicU32::new(0);
        let n = NEXT.fetch_add(1, Ordering::Relaxed);
        let name = format!("wavelab-import-{}-{n}", std::process::id());
        let path = std::env::temp_dir().join(name);
        let mut make = std::fs::DirBuilder::new();
        #[cfg(unix)]
        std::os::unix::fs::DirBuilderExt::mode(&mut make, 0o700);
        // fails if somebody else made it first
        make.create(&path)
            .map_err(|e| format!("cannot make the folder {}: {e}", path.display()))?;
        Ok(Self(path))
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// Runs a program to its end and gives what it wrote; stops it after `limit`.
fn run(command: &mut Command, limit: Duration) -> Result<String, String> {
    let name = Path::new(command.get_program()).file_name().map_or_else(
        || command.get_program().to_string_lossy().to_string(),
        |n| n.to_string_lossy().to_string(),
    );
    command
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let mut child = command
        .spawn()
        .map_err(|e| format!("cannot start {name}: {e}"))?;
    // full pipes would stop the program
    let read = |mut from: Box<dyn Read + Send>| {
        std::thread::spawn(move || {
            let mut out = Vec::new();
            let _ = from.read_to_end(&mut out);
            String::from_utf8_lossy(&out).into_owned()
        })
    };
    let pipes = [
        child.stdout.take().map(|p| read(Box::new(p))),
        child.stderr.take().map(|p| read(Box::new(p))),
    ];
    let start = Instant::now();
    let status = loop {
        match child.try_wait() {
            Ok(Some(s)) => break s,
            Ok(None) if start.elapsed() > limit => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(format!(
                    "{name} did not finish within {} s and was stopped",
                    limit.as_secs()
                ));
            }
            Ok(None) => std::thread::sleep(Duration::from_millis(30)),
            Err(e) => return Err(format!("{name}: {e}")),
        }
    };
    let said: Vec<String> = pipes
        .into_iter()
        .flatten()
        .filter_map(|t| t.join().ok())
        .collect();
    let said = said.join("\n").trim().to_string();
    if status.success() {
        return Ok(said);
    }
    // the last words tell what went wrong
    let lines: Vec<&str> = said.lines().filter(|l| !l.trim().is_empty()).collect();
    let last = lines[lines.len().saturating_sub(12)..].join("\n");
    let how = status.code().map_or("was stopped".to_string(), |c| {
        format!("failed with code {c}")
    });
    Err(format!("{name} {how}: {last}"))
}

/// What to do without a tool: KiCad's own words, versions 9 and 10.
const BY_HAND: &str = "In KiCad's PCB editor choose File > Export > \
    \"STEP/GLB/BREP/XAO/PLY/STL...\", set Format to STL, and open that file here. Or in a terminal, \
    with KiCad 9 or later: kicad-cli pcb export stl --subst-models --output board.stl \
    board.kicad_pcb";

/// The whole board as KiCad draws it, millimetres turned to metres, `centre` (in the file) at 0.
pub fn kicad_stl(board: &Path, centre: [f64; 2]) -> Result<Vec<Triangle>, String> {
    let program = std::env::var_os("KICAD_CLI").map(PathBuf::from);
    let mac = Path::new("/Applications/KiCad/KiCad.app/Contents/MacOS/kicad-cli");
    let program = program
        .or_else(|| find(&["kicad-cli", "kicad-cli.exe"]))
        .or_else(|| mac.is_file().then(|| mac.to_path_buf()))
        .ok_or_else(|| {
            format!("kicad-cli was not found. It comes with KiCad 7 and later. {BY_HAND}")
        })?;
    // a relative path that starts with a dash would be taken for an option
    let board = std::fs::canonicalize(board).map_err(|e| format!("{}: {e}", board.display()))?;
    let scratch = Scratch::new()?;
    let out = scratch.0.join("board.stl");
    let origin = format!("{:.6}x{:.6}mm", centre[0], centre[1]);
    let mut command = Command::new(&program);
    command
        .args([
            "pcb",
            "export",
            "stl",
            "--force",
            "--subst-models",
            "--no-dnp",
        ])
        .args(["--user-origin", &origin, "--output"])
        .args([out.as_os_str(), board.as_os_str()]);
    let said = run(&mut command, LIMIT);
    if !out.is_file() {
        let mut version = Command::new(&program);
        let version = run(version.arg("version"), Duration::from_secs(20)).unwrap_or_default();
        let version = version.lines().last().unwrap_or("").trim().to_string();
        let major: u32 = version
            .split('.')
            .next()
            .and_then(|v| v.parse().ok())
            .unwrap_or(99);
        if major < 9 {
            return Err(format!(
                "this kicad-cli is version {version}; writing STL needs KiCad 9 or later. Open the \
                 .kicad_pcb file itself instead, that needs no other program"
            ));
        }
        let said = said.unwrap_or_else(|e| e);
        return Err(format!("kicad-cli wrote no STL file. It said: {said}"));
    }
    triangles(&out)
}

/// Triangles of a STEP file, by gmsh or FreeCAD.
pub fn step(path: &Path) -> Result<Vec<Triangle>, String> {
    let full = std::fs::canonicalize(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let scratch = Scratch::new()?;
    let out = scratch.0.join("model.stl");
    let mut tried = Vec::new();
    if let Some(gmsh) = find(&["gmsh"]) {
        let mut command = Command::new(gmsh);
        // 16 triangles to a full turn, edges from 0.2 to 5 mm
        command
            .args([
                full.as_os_str(),
                OsStr::new("-2"),
                OsStr::new("-o"),
                out.as_os_str(),
            ])
            .args([
                "-format", "stl", "-bin", "-clcurv", "16", "-clmin", "0.2", "-clmax", "5", "-v",
                "2",
            ]);
        match run(&mut command, LIMIT).and_then(|_| triangles(&out)) {
            Ok(t) => return Ok(t),
            Err(e) => tried.push(e),
        }
    }
    let names = ["freecadcmd", "FreeCADCmd", "freecad.cmd"];
    if let Some(freecad) = find(&names) {
        let script = scratch.0.join("step.py");
        let code = "import os, Part, MeshPart\n\
                    s = Part.Shape()\n\
                    s.read(os.environ['WAVELAB_IN'])\n\
                    m = MeshPart.meshFromShape(Shape=s, LinearDeflection=0.05, AngularDeflection=0.4)\n\
                    m.write(os.environ['WAVELAB_OUT'])\n";
        std::fs::write(&script, code).map_err(|e| format!("{}: {e}", script.display()))?;
        let mut command = Command::new(freecad);
        command
            .arg(&script)
            .env("WAVELAB_IN", &full)
            .env("WAVELAB_OUT", &out);
        match run(&mut command, LIMIT).and_then(|_| triangles(&out)) {
            Ok(t) => return Ok(t),
            Err(e) => tried.push(e),
        }
    }
    let name = path.display();
    if tried.is_empty() {
        return Err(format!(
            "{name}: a STEP file holds exact curved surfaces; Wavelab needs gmsh or FreeCAD to turn \
             them into triangles, and neither is installed. For a board from KiCad open the \
             .kicad_pcb file itself, that needs no other program. {BY_HAND}"
        ));
    }
    Err(format!(
        "{name}: {}. Without this tool: {BY_HAND}",
        tried.join("; ")
    ))
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;

    #[test]
    fn programs_are_stopped_and_their_words_kept() {
        let ok = run(Command::new("echo").arg("a; b"), LIMIT).unwrap();
        assert_eq!(ok, "a; b");
        let bad = run(Command::new("ls").arg("/no/such/place"), LIMIT).unwrap_err();
        assert!(bad.starts_with("ls failed with code") && bad.contains("/no/such/place"));
        let start = Instant::now();
        let slow = run(Command::new("sleep").arg("20"), Duration::from_millis(100));
        assert!(slow.unwrap_err().contains("did not finish"));
        assert!(start.elapsed() < Duration::from_secs(5));
        assert!(run(&mut Command::new("no-such-program"), LIMIT).is_err());
    }

    #[test]
    fn scratch_folders_go_away() {
        let s = Scratch::new().unwrap();
        let p = s.0.clone();
        std::fs::write(p.join("x"), "x").unwrap();
        drop(s);
        assert!(!p.exists());
    }
}
