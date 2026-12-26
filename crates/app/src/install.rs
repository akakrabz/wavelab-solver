//! `--install` and `--uninstall`: the command, the menu entry and the file type, for one user.
//!
//! Places follow the XDG base directory, desktop entry, icon theme and shared MIME
//! specifications. A list of what was written, with a checksum of each file, tells
//! our own files from the user's.

use std::ffi::{OsStr, OsString};
use std::fs;
use std::io;
use std::os::unix::ffi::{OsStrExt as _, OsStringExt as _};
use std::os::unix::fs::PermissionsExt as _;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode, Stdio};

use crate::project::reason;
use crate::GREETING;

const NAME: &str = "wavelab-solver";
const ENTRY: &str = include_str!("../../../packaging/wavelab-solver.desktop");
const FILE_TYPE: &[u8] = include_bytes!("../../../packaging/wavelab-solver-mime.xml");
const DRAWING: &[u8] = include_bytes!("../../../packaging/wavelab-solver.svg");
const PICTURE: &[u8] = include_bytes!("../../../packaging/wavelab-solver.png");

pub fn install_here() -> ExitCode {
    let source = match terminal::unpacked() {
        // no FUSE here, so the AppImage would not start from the menu; the program in it does
        true => std::env::current_exe(),
        false => terminal::this_program(),
    };
    let done = Home::current().and_then(|home| {
        let source =
            source.map_err(|e| format!("The running program was not found: {}", reason(e)))?;
        home.install(&source, &run_tool)
    });
    answer(done)
}

pub fn uninstall_here() -> ExitCode {
    answer(Home::current().and_then(|home| home.uninstall(&run_tool)))
}

fn answer(done: Result<String, String>) -> ExitCode {
    match done {
        Ok(text) => {
            println!("{text}");
            ExitCode::SUCCESS
        }
        Err(e) => {
            eprintln!("wavelab-solver: {e}");
            ExitCode::FAILURE
        }
    }
}

/// Runs a program of the desktop; whether there is one of this name.
type Tool<'a> = &'a dyn Fn(&str, &[&OsStr]) -> bool;

fn run_tool(name: &str, args: &[&OsStr]) -> bool {
    let mut command = Command::new(name);
    command.args(args).stdin(Stdio::null());
    let ended = command.stdout(Stdio::null()).stderr(Stdio::null()).status();
    !matches!(ended, Err(e) if e.kind() == io::ErrorKind::NotFound)
}

/// Where one user's files go.
struct Home {
    home: PathBuf,
    /// `$XDG_DATA_HOME`
    data: PathBuf,
    /// Whether a terminal finds what is in `~/.local/bin`.
    on_path: bool,
}

/// A file to be written.
struct Item {
    path: PathBuf,
    bytes: Vec<u8>,
    mode: u32,
}

/// What lies at a place where we want to write.
#[derive(PartialEq)]
enum Found {
    Nothing,
    /// This very content.
    Same,
    /// We wrote it, and nobody changed it since.
    Ours,
    /// Somebody else's.
    Foreign,
}

/// Paths and checksums of the files we wrote.
type List = Vec<(PathBuf, u64)>;

impl Home {
    fn current() -> Result<Self, String> {
        // SAFETY: a plain question about this process
        if unsafe { libc::geteuid() } == 0 && std::env::var_os("SUDO_USER").is_some() {
            return Err("Run this without sudo: it installs for you alone.".into());
        }
        Self::of(|name| std::env::var_os(name))
    }

    fn of(var: impl Fn(&str) -> Option<OsString>) -> Result<Self, String> {
        let folder = |name| var(name).map(PathBuf::from).filter(|p| p.is_absolute());
        let home = folder("HOME").ok_or("HOME is not set, so there is no home folder.")?;
        // a menu entry is one line of text
        let plain = |p: &Path| p.to_str().is_some_and(|s| !s.contains(char::is_control));
        let data = folder("XDG_DATA_HOME").unwrap_or_else(|| home.join(".local/share"));
        if let Some(odd) = [&home, &data].into_iter().find(|p| !plain(p)) {
            return Err(format!(
                "A menu entry cannot hold the name of the folder {}.",
                odd.display()
            ));
        }
        let bin = home.join(".local/bin");
        let path = var("PATH").unwrap_or_default();
        Ok(Self {
            on_path: std::env::split_paths(&path).any(|dir| dir == bin),
            home,
            data,
        })
    }

    fn program(&self) -> PathBuf {
        self.home.join(".local/bin").join(NAME)
    }

    fn list(&self) -> PathBuf {
        self.data.join(NAME).join("installed")
    }

    /// With `~` for the home folder.
    fn short(&self, path: &Path) -> String {
        match path.strip_prefix(&self.home) {
            Ok(rest) => format!("~/{}", rest.display()),
            Err(_) => path.display().to_string(),
        }
    }

    /// All files but the program.
    fn small_items(&self) -> Vec<Item> {
        let icons = self.data.join("icons/hicolor");
        let entry = entry(&self.program()).into_bytes();
        [
            (self.data.join("applications/wavelab-solver.desktop"), entry),
            (
                icons.join("scalable/apps/wavelab-solver.svg"),
                DRAWING.into(),
            ),
            (
                icons.join("256x256/apps/wavelab-solver.png"),
                PICTURE.into(),
            ),
            (
                self.data.join("mime/packages/wavelab-solver.xml"),
                FILE_TYPE.into(),
            ),
        ]
        .into_iter()
        .map(|(path, bytes)| Item {
            path,
            bytes,
            mode: 0o644,
        })
        .collect()
    }

    /// What was done, in three lines.
    fn install(&self, source: &Path, tool: Tool) -> Result<String, String> {
        let known = self.read_list();
        let to = self.program();
        let mut items = self.small_items();
        // started from its place, or through a link there that the user made
        let same = |file: PathBuf| source.canonicalize().is_ok_and(|s| s == file);
        let in_place = to.canonicalize().is_ok_and(same);
        if !in_place {
            let bytes = fs::read(source)
                .map_err(|e| format!("{} could not be read: {}", source.display(), reason(e)))?;
            let mode = 0o755;
            let path = to.clone();
            items.insert(0, Item { path, bytes, mode });
        }
        let found: Vec<Found> = items
            .iter()
            .map(|item| found(&item.path, Some(item), &known))
            .collect();
        let foreign: Vec<String> = std::iter::zip(&items, &found)
            .filter(|(_, found)| **found == Found::Foreign)
            .map(|(item, _)| self.short(&item.path))
            .collect();
        if !foreign.is_empty() {
            return Err(format!(
                "Nothing was installed. Not from --install, or changed since: {}. \
                 Move this away, then try again.",
                foreign.join(", ")
            ));
        }
        let first = match (in_place, items.first().zip(found.first())) {
            (false, Some((_, Found::Nothing))) => {
                format!("Installed {GREETING} as {}.", self.short(&to))
            }
            (false, Some((_, Found::Ours))) => {
                format!("Updated {} to this {GREETING}.", self.short(&to))
            }
            _ => format!("{} is this {GREETING} already.", self.short(&to)),
        };

        let mut list: List = items
            .iter()
            .map(|item| (item.path.clone(), checksum(&item.bytes)))
            .collect();
        // one that the user put there by hand stays theirs
        list.extend(
            known
                .into_iter()
                .filter(|(path, _)| in_place && *path == to),
        );
        let changed = std::iter::zip(items, found)
            .filter(|(_, found)| *found != Found::Same)
            .map(|(item, _)| item);
        let mut changed: Vec<Item> = changed.collect();
        changed.push(Item {
            path: self.list(),
            bytes: written(&list),
            mode: 0o644,
        });
        write_all(&changed).map_err(|(path, e)| {
            format!(
                "Nothing was installed. {} could not be written: {}",
                self.short(&path),
                reason(e)
            )
        })?;

        let lacking = self.refresh(tool);
        let second = if lacking.is_empty() {
            "It is in the menu now, and a double click opens .wavelab files.".to_owned()
        } else {
            format!(
                "It is in the menu now. For double clicks on .wavelab files install {} \
                 and run this again.",
                lacking.join(" and ")
            )
        };
        let command = match self.on_path {
            true => NAME.to_owned(),
            // a shell reads `~` whatever the home folder is called
            false => self.short(&to),
        };
        Ok(format!(
            "{first}\n{second}\nTo remove it: {command} --uninstall"
        ))
    }

    fn uninstall(&self, tool: Tool) -> Result<String, String> {
        let mut list = self.read_list();
        // the list may be lost; files that are exactly ours are still ours
        for item in self.small_items() {
            if !list.iter().any(|(path, _)| *path == item.path) {
                list.push((item.path, checksum(&item.bytes)));
            }
        }
        let program = self.program();
        let mut removed = Vec::new();
        let mut kept = Vec::new();
        for (path, _) in &list {
            match found(path, None, &list) {
                Found::Nothing => {}
                Found::Foreign => kept.push(self.short(path)),
                Found::Ours | Found::Same => {
                    fs::remove_file(path).map_err(|e| {
                        format!("{} could not be removed: {}", self.short(path), reason(e))
                    })?;
                    removed.push(path);
                }
            }
        }
        fs::remove_file(self.list()).ok();
        // only if nothing else is in it
        fs::remove_dir(self.data.join(NAME)).ok();
        let command = removed.contains(&&program);
        let mut text = if removed.is_empty() {
            "--install has put nothing into this home folder.".to_owned()
        } else {
            self.refresh(tool);
            let command = match command {
                true => format!("{}, ", self.short(&program)),
                false => String::new(),
            };
            format!(
                "Removed {command}the menu entry, the icons and the file type.\n\
                 Your projects and the last session are still there."
            )
        };
        if !kept.is_empty() {
            let kept = kept.join(", ");
            text += &format!("\nChanged after the installation, so left alone: {kept}.");
        } else if !command && program.symlink_metadata().is_ok() {
            let program = self.short(&program);
            text += &format!("\n{program} is not from --install, so it is still there.");
        }
        Ok(text)
    }

    /// Tell the desktop; the packages of the tools that a double click would need.
    fn refresh(&self, tool: Tool) -> Vec<&'static str> {
        let mut lacking = Vec::new();
        let mime = self.data.join("mime");
        if mime.is_dir() && !tool("update-mime-database", &[mime.as_os_str()]) {
            lacking.push("shared-mime-info");
        }
        let menu = self.data.join("applications");
        if menu.is_dir()
            && !tool(
                "update-desktop-database",
                &["-q".as_ref(), menu.as_os_str()],
            )
        {
            lacking.push("desktop-file-utils");
        }
        // Without a cache there is nothing to renew, and a new one would hide the icons
        // that other programs add later. A cache older than its folder is not used.
        let icons = self.data.join("icons/hicolor");
        if let Ok(folder) = fs::File::open(&icons) {
            folder.set_modified(std::time::SystemTime::now()).ok();
        }
        if icons.join("icon-theme.cache").exists() {
            tool(
                "gtk-update-icon-cache",
                &["-q".as_ref(), "-t".as_ref(), "-f".as_ref(), icons.as_ref()],
            );
        }
        lacking
    }

    fn read_list(&self) -> List {
        let text = fs::read(self.list()).unwrap_or_default();
        let lines = text.split(|b| *b == b'\n').filter_map(|line| {
            let (sum, path) = line.split_at_checked(17)?;
            let sum = std::str::from_utf8(sum).ok()?.strip_suffix(' ')?;
            let path = PathBuf::from(OsString::from_vec(path.to_vec()));
            Some((path, u64::from_str_radix(sum, 16).ok()?))
        });
        lines.collect()
    }
}

/// The menu entry, with the whole path: the menu may not look into `~/.local/bin`.
fn entry(program: &Path) -> String {
    let path = program.display().to_string();
    // a value of type string, then an argument in quotes inside such a value
    let string = |s: &str| s.replace('\\', "\\\\");
    let mut quoted = String::new();
    for c in path.chars() {
        match c {
            '"' | '`' | '$' | '\\' => quoted.extend(['\\', c]),
            '%' => quoted.push_str("%%"),
            c => quoted.push(c),
        }
    }
    let lines = ENTRY.lines().map(|line| match line.strip_prefix("Exec=") {
        Some(rest) => {
            let args = rest.strip_prefix(NAME).unwrap_or(" %f");
            format!(
                "TryExec={}\nExec=\"{}\"{args}\n",
                string(&path),
                string(&quoted)
            )
        }
        None => format!("{line}\n"),
    });
    lines.collect()
}

fn written(list: &List) -> Vec<u8> {
    let mut out = Vec::new();
    for (path, sum) in list {
        out.extend(format!("{sum:016x} ").into_bytes());
        out.extend(path.as_os_str().as_bytes());
        out.push(b'\n');
    }
    out
}

/// FNV-1a: enough to notice that somebody changed a file.
fn checksum(bytes: &[u8]) -> u64 {
    bytes.iter().fold(0xcbf2_9ce4_8422_2325, |sum, byte| {
        (sum ^ u64::from(*byte)).wrapping_mul(0x0100_0000_01b3)
    })
}

fn found(path: &Path, wanted: Option<&Item>, known: &List) -> Found {
    let Ok(about) = path.symlink_metadata() else {
        return Found::Nothing;
    };
    // a link is somebody's own arrangement
    if !about.is_file() {
        return Found::Foreign;
    }
    let Ok(bytes) = fs::read(path) else {
        return Found::Foreign;
    };
    let sum = checksum(&bytes);
    let same = wanted.filter(|item| item.bytes == bytes);
    if same.is_some_and(|item| about.permissions().mode() & 0o777 == item.mode) {
        Found::Same
    } else if same.is_some() || known.iter().any(|(p, s)| p == path && *s == sum) {
        Found::Ours
    } else {
        Found::Foreign
    }
}

/// All or nothing: every file is complete beside its place before the first takes it.
fn write_all(items: &[Item]) -> Result<(), (PathBuf, io::Error)> {
    let beside = |path: &Path| {
        let mut name = OsString::from(".");
        name.push(path.file_name().unwrap_or_default());
        name.push(format!(".{}", std::process::id()));
        path.with_file_name(name)
    };
    let prepare = |item: &Item| {
        if let Some(folder) = item.path.parent() {
            fs::create_dir_all(folder)?;
        }
        let new = beside(&item.path);
        fs::write(&new, &item.bytes)?;
        fs::set_permissions(&new, fs::Permissions::from_mode(item.mode))
    };
    let place = |item: &Item| fs::rename(beside(&item.path), &item.path);
    let steps = [&prepare as &dyn Fn(&Item) -> io::Result<()>, &place];
    for step in steps {
        for item in items {
            if let Err(e) = step(item) {
                for item in items {
                    fs::remove_file(beside(&item.path)).ok();
                }
                return Err((item.path.clone(), e));
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;
    use std::sync::atomic::{AtomicU32, Ordering};

    /// A pretend home folder and what the desktop's tools were asked to do.
    struct Lab {
        dir: PathBuf,
        home: Home,
        asked: RefCell<Vec<String>>,
        tools: bool,
    }

    impl Lab {
        fn new(folder: &str) -> Self {
            static COUNT: AtomicU32 = AtomicU32::new(0);
            let n = COUNT.fetch_add(1, Ordering::Relaxed);
            let dir = std::env::temp_dir().join(format!("install-{}-{n}", std::process::id()));
            fs::create_dir_all(dir.join(folder)).unwrap();
            let dir = dir.canonicalize().unwrap();
            let home = dir.join(folder);
            let home = Home::of(|name| (name == "HOME").then(|| home.clone().into())).unwrap();
            Self {
                dir,
                home,
                asked: RefCell::default(),
                tools: true,
            }
        }

        fn image(&self, name: &str, content: &str) -> PathBuf {
            let file = self.dir.join(name);
            fs::write(&file, content).unwrap();
            file
        }

        fn tool(&self) -> impl Fn(&str, &[&OsStr]) -> bool + '_ {
            |name, _| {
                self.asked.borrow_mut().push(name.to_owned());
                self.tools
            }
        }

        fn install(&self, source: &Path) -> Result<String, String> {
            self.home.install(source, &self.tool())
        }

        fn uninstall(&self) -> Result<String, String> {
            self.home.uninstall(&self.tool())
        }

        /// Every file below the home folder.
        fn files(&self) -> Vec<String> {
            let mut folders = vec![self.home.home.clone()];
            let mut files = Vec::new();
            while let Some(folder) = folders.pop() {
                for entry in fs::read_dir(folder).unwrap() {
                    let path = entry.unwrap().path();
                    match path.is_dir() {
                        true => folders.push(path),
                        false => files.push(self.home.short(&path)),
                    }
                }
            }
            files.sort();
            files
        }

        fn read(&self, name: &str) -> String {
            fs::read_to_string(self.home.home.join(name)).unwrap()
        }
    }

    impl Drop for Lab {
        fn drop(&mut self) {
            fs::remove_dir_all(&self.dir).ok();
        }
    }

    const BIN: &str = ".local/bin/wavelab-solver";
    const MENU: &str = ".local/share/applications/wavelab-solver.desktop";
    const ALL: [&str; 6] = [
        "~/.local/bin/wavelab-solver",
        "~/.local/share/applications/wavelab-solver.desktop",
        "~/.local/share/icons/hicolor/256x256/apps/wavelab-solver.png",
        "~/.local/share/icons/hicolor/scalable/apps/wavelab-solver.svg",
        "~/.local/share/mime/packages/wavelab-solver.xml",
        "~/.local/share/wavelab-solver/installed",
    ];

    #[test]
    fn all_of_it_comes_and_goes() {
        let lab = Lab::new("home");
        let image = lab.image("My lab (1).AppImage", "one");
        let said = lab.install(&image).unwrap();
        assert_eq!(said.lines().count(), 3, "{said}");
        assert!(said.starts_with("Installed Wavelab Solver"), "{said}");
        assert!(said.contains("as ~/.local/bin/wavelab-solver."), "{said}");
        assert!(
            said.ends_with("To remove it: ~/.local/bin/wavelab-solver --uninstall"),
            "{said}"
        );
        assert_eq!(lab.files(), ALL);
        assert_eq!(lab.read(BIN), "one");
        let mode = lab.home.program().metadata().unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o755);
        // the picture folder has no cache that would need renewing
        let asked = lab.asked.take();
        assert_eq!(asked, ["update-mime-database", "update-desktop-database"]);

        let said = lab.uninstall().unwrap();
        assert!(said.starts_with("Removed ~/.local/bin/wavelab-solver, the menu"));
        assert!(lab.files().is_empty());
        assert!(!lab.home.data.join(NAME).exists());
        assert_eq!(lab.asked.take(), asked);
        let said = lab.uninstall().unwrap();
        assert_eq!(said, "--install has put nothing into this home folder.");
    }

    #[test]
    fn again_and_a_newer_one() {
        let lab = Lab::new("home");
        lab.install(&lab.image("old.AppImage", "old")).unwrap();
        let said = lab.install(&lab.image("old.AppImage", "old")).unwrap();
        assert!(said.contains("already."), "{said}");
        let said = lab.install(&lab.image("new.AppImage", "new")).unwrap();
        assert!(said.starts_with("Updated ~/.local/bin/"), "{said}");
        assert_eq!(lab.read(BIN), "new");
        // from its own place
        let said = lab.install(&lab.home.program()).unwrap();
        assert!(said.contains("already."), "{said}");
        assert_eq!(lab.files(), ALL);
        lab.uninstall().unwrap();
        assert!(lab.files().is_empty());
    }

    #[test]
    fn files_of_the_user_stay() {
        let lab = Lab::new("home");
        let image = lab.image("a.AppImage", "one");
        fs::create_dir_all(lab.home.home.join(".local/bin")).unwrap();
        fs::write(lab.home.program(), "my own script").unwrap();
        let said = lab.install(&image).unwrap_err();
        assert!(said.starts_with("Nothing was installed."), "{said}");
        assert!(
            said.contains("since: ~/.local/bin/wavelab-solver. Move"),
            "{said}"
        );
        assert_eq!(lab.files(), ALL[..1]);

        fs::remove_file(lab.home.program()).unwrap();
        lab.install(&image).unwrap();
        // somebody sets a variable for the graphics card
        let menu = lab.read(MENU).replace("Exec=\"", "Exec=env A=1 \"");
        fs::write(lab.home.home.join(MENU), &menu).unwrap();
        let said = lab.install(&lab.image("a.AppImage", "two")).unwrap_err();
        assert!(said.contains(MENU), "{said}");
        assert_eq!(lab.read(BIN), "one");
        let said = lab.uninstall().unwrap();
        assert!(said.contains("left alone: ~/.local/share/app"), "{said}");
        assert_eq!(lab.files(), ALL[1..2]);
        assert_eq!(lab.read(MENU), menu);
    }

    #[test]
    fn a_program_put_there_by_hand() {
        let lab = Lab::new("home");
        fs::create_dir_all(lab.home.home.join(".local/bin")).unwrap();
        fs::write(lab.home.program(), "one").unwrap();
        lab.install(&lab.home.program()).unwrap();
        assert_eq!(lab.files(), ALL);
        let said = lab.uninstall().unwrap();
        assert!(said.starts_with("Removed the menu entry"), "{said}");
        assert!(said.ends_with("so it is still there."), "{said}");
        assert_eq!(lab.files(), ALL[..1]);

        // the same through a link
        fs::remove_file(lab.home.program()).unwrap();
        let image = lab.image("kept elsewhere.AppImage", "one");
        std::os::unix::fs::symlink(&image, lab.home.program()).unwrap();
        lab.install(&image).unwrap();
        lab.uninstall().unwrap();
        assert_eq!(lab.home.program().canonicalize().unwrap(), image);
        // but a link to something else is not ours to replace
        let other = lab.image("other", "two");
        assert!(lab.install(&other).is_err());
        assert_eq!(fs::read(&image).unwrap(), b"one");
    }

    #[test]
    fn a_lost_list() {
        let lab = Lab::new("home");
        let image = lab.image("a.AppImage", "one");
        lab.install(&image).unwrap();
        fs::remove_file(lab.home.list()).unwrap();
        lab.install(&image).unwrap();
        assert_eq!(lab.files(), ALL);
        fs::write(lab.home.list(), "no list\n\n0123456789abcdef\n").unwrap();
        let said = lab.uninstall().unwrap();
        assert!(said.ends_with("so it is still there."), "{said}");
        assert_eq!(lab.files(), ALL[..1]);
    }

    #[test]
    fn nothing_is_left_half_done() {
        let lab = Lab::new("home");
        let image = lab.image("a.AppImage", "one");
        // root may write anywhere, so a file in the way stands for a read-only home
        fs::create_dir_all(&lab.home.data).unwrap();
        fs::write(lab.home.data.join("mime"), "").unwrap();
        let said = lab.install(&image).unwrap_err();
        assert!(
            said.contains("wavelab-solver.xml could not be written"),
            "{said}"
        );
        assert_eq!(lab.files(), ["~/.local/share/mime"]);
        assert!(lab.asked.take().is_empty());
        let gone = lab.dir.join("gone");
        assert!(lab
            .install(&gone)
            .unwrap_err()
            .contains("could not be read"));
    }

    #[test]
    fn missing_tools_and_an_icon_cache() {
        let mut lab = Lab::new("home");
        lab.tools = false;
        let icons = lab.home.data.join("icons/hicolor");
        fs::create_dir_all(&icons).unwrap();
        fs::write(icons.join("icon-theme.cache"), "").unwrap();
        let said = lab.install(&lab.image("a", "one")).unwrap();
        assert!(said.contains("install shared-mime-info and desktop-file-utils and run"));
        assert_eq!(said.lines().count(), 3);
        assert_eq!(lab.asked.take()[2], "gtk-update-icon-cache");
    }

    #[test]
    fn odd_folders() {
        let lab = Lab::new("ho me/50% \\ \"$x`");
        lab.install(&lab.image("a", "one")).unwrap();
        let menu = lab.read(MENU);
        let line = |key: &str| menu.lines().find_map(|l| l.strip_prefix(key)).unwrap();
        let dir = lab.dir.display();
        assert_eq!(
            line("Exec="),
            format!(r#""{dir}/ho me/50%% \\\\ \\"\\$x\\`/{BIN}" %f"#)
        );
        assert_eq!(
            line("TryExec="),
            format!(r#"{dir}/ho me/50% \\ "$x`/{BIN}"#)
        );

        let of = |home: &str, data: &str| {
            Home::of(|name| match name {
                "HOME" => Some(home.into()),
                "XDG_DATA_HOME" => Some(data.into()),
                "PATH" => Some("/usr/bin:/h/.local/bin".into()),
                _ => None,
            })
        };
        let home = of("/h", "relative").unwrap();
        assert!(home.on_path && home.data == Path::new("/h/.local/share"));
        assert_eq!(of("/h", "/data").unwrap().data, Path::new("/data"));
        assert!(!of("/other", "").unwrap().on_path);
        assert!(of("", "").is_err() && of("h", "").is_err() && of("/a\nb", "").is_err());
    }

    #[test]
    fn the_entry_keeps_the_packaged_one() {
        let made = entry(Path::new("/home/u/.local/bin/wavelab-solver"));
        let exec = "\nTryExec=/home/u/.local/bin/wavelab-solver\
                    \nExec=\"/home/u/.local/bin/wavelab-solver\" %f\n";
        assert!(made.contains(exec), "{made}");
        assert_eq!(made.replace(exec, "\nExec=wavelab-solver %f\n"), ENTRY);
    }
}
