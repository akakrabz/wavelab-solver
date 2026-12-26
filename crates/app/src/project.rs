//! Project files: every setting of every tab, as TOML.

use std::fs::File;
use std::io::{Error, ErrorKind, Write as _};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};

use egui::{Color32, Context, ThemePreference};
use lab_ui::fmt::{self, Notation};
use lab_ui::render::{Background, Look, RenderStyle};
use toml::{Table, Value};

/// Raised when old programs could no longer read new files.
const FORMAT: i64 = 1;
pub const ENDING: &str = "wavelab";

/// Keys beside the tabs.
const FORMAT_KEY: &str = "format";
const VERSION_KEY: &str = "version";
pub const OPEN_KEY: &str = "open";
pub const LOOK_KEY: &str = "look";

pub const THEMES: [&str; 3] = ["dark", "light", "system"];
pub const NOTATIONS: [&str; 5] = [
    "automatic",
    "decimal",
    "exponential",
    "scientific",
    "engineering",
];

/// What a file starts with.
pub fn header() -> Table {
    Table::from_iter([
        (FORMAT_KEY.to_owned(), Value::Integer(FORMAT)),
        (VERSION_KEY.to_owned(), env!("CARGO_PKG_VERSION").into()),
    ])
}

/// Take the header off; an error if this program cannot read the rest.
pub fn check(root: &mut Table) -> Result<(), String> {
    let version = root.remove(VERSION_KEY);
    match root.remove(FORMAT_KEY) {
        Some(Value::Integer(n)) if (1..=FORMAT).contains(&n) => Ok(()),
        Some(Value::Integer(n)) if n > FORMAT => {
            let by = version
                .as_ref()
                .and_then(Value::as_str)
                .map_or(String::new(), |v| format!(" ({v})"));
            Err(format!(
                "it was saved by a newer Wavelab Solver{by}. Update the app to open it."
            ))
        }
        _ => Err("it is not a Wavelab Solver project.".into()),
    }
}

pub fn read(file: &Path) -> Result<Table, String> {
    // nobody's project is this long
    const MOST: u64 = 64 << 20;
    let size = std::fs::metadata(file).map_err(reason)?;
    if size.is_dir() {
        return Err("it is a folder.".into());
    }
    // a pipe or device might never answer
    if !size.is_file() {
        return Err("it is not a file.".into());
    }
    if size.len() > MOST {
        return Err("it is not a Wavelab Solver project.".into());
    }
    let bytes = std::fs::read(file).map_err(reason)?;
    let text = String::from_utf8(bytes).map_err(|_| "it is not a text file.".to_owned())?;
    text.parse::<Table>().map_err(|e| {
        let line = e
            .span()
            .map(|s| 1 + text[..s.start.min(text.len())].matches('\n').count());
        match line {
            Some(n) => format!("line {n} is not valid TOML: {}.", e.message()),
            None => format!("it is not valid TOML: {}.", e.message()),
        }
    })
}

pub fn write(file: &Path, root: &Table) -> Result<(), String> {
    replace(file, text(root)?.as_bytes())
}

pub fn text(root: &Table) -> Result<String, String> {
    toml::to_string(root).map_err(|e| e.to_string())
}

/// Write whole or not at all: a crash or a full disk leaves the old file.
///
/// Links stay links, and permissions stay as they were. The error says what to try.
pub fn replace(file: &Path, bytes: &[u8]) -> Result<(), String> {
    use std::io::ErrorKind as K;
    swap(file, bytes, |_| ()).map(drop).map_err(|e| {
        let tip = match e.kind() {
            // one of ours says it all
            _ if e.get_ref().is_some() => "",
            K::NotFound => " Create the folder first, or choose another one.",
            K::StorageFull | K::QuotaExceeded => " Free some space, or choose another disk.",
            K::InvalidFilename => " Choose a shorter one.",
            K::IsADirectory => " Choose another name.",
            _ => " Choose another folder.",
        };
        reason(e) + tip
    })
}

/// [`replace`]; `before` gets the new file before it takes the old one's place.
pub fn swap(file: &Path, bytes: &[u8], before: impl FnOnce(&File)) -> std::io::Result<File> {
    static COUNT: AtomicU32 = AtomicU32::new(0);
    let real = std::fs::canonicalize(file).or_else(|_| target(file))?;
    let old = match std::fs::metadata(&real) {
        Ok(old) if old.is_dir() => return Err(ErrorKind::IsADirectory.into()),
        // a device or a pipe must not become a file
        Ok(old) if !old.is_file() => return Err(Error::other("it is not a file")),
        Ok(old) => Some(old),
        Err(_) => None,
    };
    if old.is_some() {
        // a new file could take its place all the same, but somebody has protected it
        if let Err(e) = File::options().write(true).open(&real) {
            return Err(match e.kind() {
                ErrorKind::PermissionDenied => Error::new(
                    e.kind(),
                    "the file is read-only. Choose another name, or allow writing with `chmod u+w`",
                ),
                _ => e,
            });
        }
    }
    let dir = real.parent().unwrap_or(Path::new("/"));
    // short, as a name may be as long as the disk allows
    let count = COUNT.fetch_add(1, Ordering::Relaxed);
    let part = dir.join(format!("{PART}{}-{count}{PART_END}", std::process::id()));
    // left by an app that crashed and had our process number
    std::fs::remove_file(&part).ok();
    let done = File::create_new(&part)
        .map_err(|e| match e.kind() {
            ErrorKind::PermissionDenied => {
                let text = format!(
                    "you may not write in {}. Choose another folder",
                    dir.display()
                );
                Error::new(e.kind(), text)
            }
            _ => e,
        })
        .and_then(|mut f| {
            if let Some(old) = old {
                // some network drives have none to set
                f.set_permissions(old.permissions()).ok();
            }
            f.write_all(bytes)?;
            f.sync_all()?;
            before(&f);
            std::fs::rename(&part, &real)?;
            Ok(f)
        });
    if done.is_ok() {
        // the new name survives a power cut as well
        File::open(dir).and_then(|d| d.sync_all()).ok();
    } else {
        std::fs::remove_file(&part).ok();
    }
    done
}

/// Names of files that are being written.
pub const PART: &str = ".wavelab-";
pub const PART_END: &str = ".part";

/// Where a link leads whose file is gone.
fn target(file: &Path) -> std::io::Result<PathBuf> {
    let mut at = file.to_owned();
    // as many as the system follows
    for _ in 0..40 {
        match (std::fs::read_link(&at), at.parent()) {
            (Ok(to), Some(dir)) => at = dir.join(to),
            _ => return Ok(at),
        }
    }
    Err(Error::other("it is a link that leads in a circle"))
}

/// An error of the system in plain words.
pub fn reason(e: Error) -> String {
    use std::io::ErrorKind as K;
    match e.kind() {
        _ if e.get_ref().is_some() => format!("{e}."),
        K::NotFound => "there is no such file or folder.".into(),
        K::PermissionDenied => "you have no permission for it.".into(),
        K::StorageFull => "the disk is full.".into(),
        K::QuotaExceeded => "your share of the disk is full.".into(),
        K::ReadOnlyFilesystem => "the disk is read-only.".into(),
        K::IsADirectory => "it is a folder.".into(),
        K::NotADirectory => "a part of its path is not a folder.".into(),
        K::InvalidFilename => "the name is too long.".into(),
        _ => format!("{e}."),
    }
}

/// Where the last session and the console's history live.
pub fn state_dir() -> Option<PathBuf> {
    let set = |name: &str| std::env::var_os(name).filter(|v| !v.is_empty());
    let base = set("XDG_STATE_HOME")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .or_else(|| set("HOME").map(|h| PathBuf::from(h).join(".local/state")))?;
    Some(base.join("wavelab-solver"))
}

/// Theme, notation and render style.
pub fn look(ctx: &Context) -> Table {
    Looks::of(ctx).table()
}

/// An f32 without the digits f64 would add.
fn short(x: f32) -> f64 {
    x.to_string().parse().unwrap_or(x as f64)
}

/// Degrees between -180 and 180; the command line takes any angle.
fn turn(x: f32) -> f32 {
    // the sum would cost digits
    if (-180.0..=180.0).contains(&x) {
        return x;
    }
    (x + 180.0).rem_euclid(360.0) - 180.0
}

fn background(b: Background) -> String {
    let hex = |c: Color32| format!("#{:02x}{:02x}{:02x}", c.r(), c.g(), c.b());
    match b {
        Background::Theme => "theme".into(),
        Background::Flat(c) => hex(c),
        Background::Gradient(a, c) => format!("{},{}", hex(a), hex(c)),
    }
}

/// Parsed, ready to apply.
pub struct Looks {
    theme: ThemePreference,
    notation: Notation,
    style: RenderStyle,
}

impl Looks {
    fn of(ctx: &Context) -> Self {
        Self {
            theme: ctx.options(|o| o.theme_preference),
            notation: fmt::notation(),
            style: RenderStyle::of(ctx),
        }
    }

    pub fn table(&self) -> Table {
        let theme = match self.theme {
            ThemePreference::Dark => "dark",
            ThemePreference::Light => "light",
            ThemePreference::System => "system",
        };
        let s = &self.style;
        let f = |x: f32| Value::Float(short(x));
        let pairs = [
            ("theme", theme.into()),
            ("notation", self.notation.name().to_lowercase().into()),
            ("style", s.look.name().into()),
            ("background", background(s.back).into()),
            ("sun_azimuth", f(turn(s.sun.azimuth))),
            ("sun_elevation", f(s.sun.elevation)),
            ("sun_follows_camera", s.sun.follow.into()),
            ("sun", f(s.sun.power)),
            ("ambient", f(s.sun.ambient)),
            ("shine", f(s.sun.specular)),
            ("rim", f(s.sun.rim)),
            ("haze", f(s.sun.haze)),
            ("gloss", f(s.sun.gloss)),
            ("shadow", f(s.shadow)),
            ("fog", f(s.fog)),
            ("edges", f(s.edges)),
            ("rings", s.rings.into()),
            ("floor", s.floor.into()),
            ("glass", f(s.glass)),
            ("no_captions", s.quiet.into()),
        ];
        pairs.map(|(k, v)| (k.to_owned(), v)).into_iter().collect()
    }

    /// `table` after `key` was set in it: some settings bring others along.
    pub fn follow(table: &mut Table, key: &str) {
        match key {
            // a named style brings its own light
            "style" => {
                table.retain(|k, _| ["style", "theme", "notation", "no_captions"].contains(&k));
            }
            "sun_azimuth" | "sun_elevation" => {
                table.insert("sun_follows_camera".into(), false.into());
            }
            _ => {}
        }
    }

    /// What is left out gets its default. Unknown keys are returned.
    pub fn parse(t: &Table) -> Result<(Self, Vec<String>), String> {
        let mut out = Self {
            theme: ThemePreference::System,
            notation: Notation::Auto,
            style: RenderStyle::default(),
        };
        let word = |key: &str| match t.get(key) {
            None => Ok(None),
            Some(Value::String(s)) => Ok(Some(s.to_lowercase())),
            Some(v) => Err(format!("{LOOK_KEY}.{key} must be a word; got {v}")),
        };
        let one_of = |key: &str, got: &str, names: &[&str]| {
            format!(
                "{LOOK_KEY}.{key} must be one of {}; got {got}",
                names.join(", ")
            )
        };
        if let Some(w) = word("theme")? {
            out.theme = match w.as_str() {
                "dark" => ThemePreference::Dark,
                "light" => ThemePreference::Light,
                "system" => ThemePreference::System,
                _ => return Err(one_of("theme", &w, &THEMES)),
            };
        }
        if let Some(w) = word("notation")? {
            out.notation =
                Notation::from_name(&w).ok_or_else(|| one_of("notation", &w, &NOTATIONS))?;
        }
        let s = &mut out.style;
        if let Some(w) = word("style")? {
            let names = Look::ALL.map(Look::name);
            let l = Look::ALL.into_iter().find(|l| l.name() == w);
            s.wear(l.ok_or_else(|| one_of("style", &w, &names))?);
        }
        if let Some(w) = word("background")? {
            s.back = Background::parse(&w).ok_or_else(|| {
                format!("{LOOK_KEY}.background must be theme, white, #rrggbb or two of them with a comma; got {w}")
            })?;
        }
        for (key, slot, lo, hi) in [
            ("sun_azimuth", &mut s.sun.azimuth, -360.0, 360.0),
            ("sun_elevation", &mut s.sun.elevation, 0.0, 90.0),
            ("sun", &mut s.sun.power, 0.0, 2.0),
            ("ambient", &mut s.sun.ambient, 0.0, 1.0),
            ("shine", &mut s.sun.specular, 0.0, 3.0),
            ("rim", &mut s.sun.rim, 0.0, 1.0),
            ("haze", &mut s.sun.haze, 0.0, 3.0),
            ("gloss", &mut s.sun.gloss, 4.0, 120.0),
            ("shadow", &mut s.shadow, 0.0, 1.0),
            ("fog", &mut s.fog, 0.0, 1.0),
            ("edges", &mut s.edges, 0.0, 3.0),
            ("glass", &mut s.glass, -1.0, 1.0),
        ] {
            let Some(v) = t.get(key) else { continue };
            let x = v.as_float().or(v.as_integer().map(|i| i as f64));
            let fits = x.filter(|x| (lo..=hi).contains(x));
            *slot = fits
                .ok_or_else(|| format!("{LOOK_KEY}.{key} must be between {lo} and {hi}; got {v}"))?
                as f32;
        }
        for (key, slot) in [
            ("sun_follows_camera", &mut s.sun.follow),
            ("rings", &mut s.rings),
            ("floor", &mut s.floor),
            ("no_captions", &mut s.quiet),
        ] {
            let Some(v) = t.get(key) else { continue };
            *slot = v
                .as_bool()
                .ok_or_else(|| format!("{LOOK_KEY}.{key} must be on or off; got {v}"))?;
        }
        let known = Self::of(&Context::default()).table();
        let odd = t.keys().filter(|k| !known.contains_key(*k));
        Ok((out, odd.cloned().collect()))
    }

    pub fn apply(self, ctx: &Context) {
        ctx.set_theme(self.theme);
        fmt::set_notation(self.notation);
        // how pictures are made is not part of the look
        let now = RenderStyle::of(ctx);
        let (bare, detail) = (now.bare, now.detail);
        RenderStyle {
            bare,
            detail,
            ..self.style
        }
        .store(ctx);
        ctx.request_repaint();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn looks_come_back() {
        for l in Look::ALL {
            let ctx = Context::default();
            let mut s = RenderStyle::default();
            s.wear(l);
            s.fog = 0.3;
            s.back = Background::parse("#102030,ffffff").unwrap();
            s.store(&ctx);
            ctx.set_theme(ThemePreference::Light);
            fmt::set_notation(Notation::Engineering);
            let saved = look(&ctx);
            let fresh = Context::default();
            fmt::set_notation(Notation::Auto);
            let (looks, odd) = Looks::parse(&saved).unwrap();
            assert!(odd.is_empty(), "{odd:?}");
            looks.apply(&fresh);
            assert_eq!(look(&fresh), saved, "{}", l.name());
            assert_eq!(RenderStyle::of(&fresh), s, "{}", l.name());
        }
        fmt::set_notation(Notation::Auto);
    }

    #[test]
    fn bad_looks_name_the_key() {
        for (text, want) in [
            ("theme = 'pink'", "look.theme"),
            ("fog = 7", "between 0 and 1"),
            ("fog = nan", "look.fog"),
            ("rings = 3", "on or off"),
            ("background = 'x'", "#rrggbb"),
            ("style = 4", "look.style"),
        ] {
            let t: Table = text.parse().unwrap();
            let e = Looks::parse(&t).err().unwrap();
            assert!(e.contains(want), "{e}");
        }
        let t: Table = "colour = 'x'".parse().unwrap();
        assert_eq!(Looks::parse(&t).unwrap().1, ["colour"]);
    }

    #[test]
    fn files_say_what_is_wrong() {
        let dir = std::env::temp_dir().join(format!("wavelab-project-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("a.wavelab");
        let say = |text: &[u8]| {
            std::fs::write(&file, text).unwrap();
            read(&file).and_then(|mut t| check(&mut t)).unwrap_err()
        };
        assert!(say(b"a = 1\nb = = 2\n").contains("line 2"));
        assert!(say(&[0xff, 0xfe, 0x00]).contains("not a text file"));
        assert!(say(b"a = 1").contains("not a Wavelab Solver project"));
        let newer = say(b"format = 99\nversion = '7.0'");
        assert!(newer.contains("newer") && newer.contains("7.0"));
        assert!(read(&dir).unwrap_err().contains("folder"));
        assert!(read(&dir.join("no")).unwrap_err().contains("no such"));
        write(&file, &header()).unwrap();
        assert!(read(&file).and_then(|mut t| check(&mut t)).is_ok());
        // a link stays a link, and private stays private
        use std::os::unix::fs::PermissionsExt;
        let real = dir.join("real");
        std::fs::rename(&file, &real).unwrap();
        std::fs::set_permissions(&real, PermissionsExt::from_mode(0o600)).unwrap();
        std::os::unix::fs::symlink(&real, &file).unwrap();
        write(&file, &Table::from_iter([("format".to_owned(), 1.into())])).unwrap();
        assert!(file.is_symlink());
        assert_eq!(std::fs::read_to_string(&real).unwrap(), "format = 1\n");
        let mode = std::fs::metadata(&real).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o600);
        // also when its file is gone
        std::fs::remove_file(&real).unwrap();
        write(&file, &header()).unwrap();
        assert!(file.is_symlink() && real.is_file());
        std::fs::remove_file(&real).unwrap();
        // through several links, and in a circle
        let (a, b) = (dir.join("la"), dir.join("lb"));
        std::os::unix::fs::symlink("lb", &a).unwrap();
        std::os::unix::fs::symlink("end", &b).unwrap();
        write(&a, &header()).unwrap();
        assert!(a.is_symlink() && b.is_symlink() && dir.join("end").is_file());
        std::fs::remove_file(&b).unwrap();
        std::os::unix::fs::symlink("la", &b).unwrap();
        let said = write(&a, &header()).unwrap_err();
        assert!(said.contains("in a circle"), "{said}");
        assert!(a.is_symlink() && b.is_symlink());
        // a socket is no file
        let socket = dir.join("s");
        let _listener = std::os::unix::net::UnixListener::bind(&socket).unwrap();
        assert!(write(&socket, &header())
            .unwrap_err()
            .contains("not a file"));
        for name in ["la", "lb", "end", "s"] {
            std::fs::remove_file(dir.join(name)).unwrap();
        }
        // nothing left beside it
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 1);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// Who may write everywhere cannot see this.
    #[test]
    fn protected_files_stay() {
        use std::os::unix::fs::PermissionsExt;
        let dir = std::env::temp_dir().join(format!("wavelab-protected-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("a");
        std::fs::write(&file, "old").unwrap();
        let mode = |p: &Path, m| std::fs::set_permissions(p, PermissionsExt::from_mode(m)).unwrap();
        mode(&file, 0o444);
        if File::options().write(true).open(&file).is_err() {
            let said = replace(&file, b"new").unwrap_err();
            assert!(
                said.contains("read-only") && said.contains("chmod"),
                "{said}"
            );
            mode(&file, 0o644);
            mode(&dir, 0o555);
            let said = replace(&file, b"new").unwrap_err();
            let want = format!("may not write in {}. Choose another", dir.display());
            assert!(said.contains(&want), "{said}");
            mode(&dir, 0o755);
            assert_eq!(std::fs::read_to_string(&file).unwrap(), "old");
        }
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
