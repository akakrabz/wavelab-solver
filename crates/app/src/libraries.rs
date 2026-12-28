//! The system libraries that a window needs, and the packages that bring them.

use std::ffi::{CStr, CString};

/// A file, its package on Arch, and its package on Debian and Ubuntu.
type Library = (&'static str, &'static str, &'static str);

const XKB: Library = ("libxkbcommon.so.0", "libxkbcommon", "libxkbcommon0");
const EGL: Library = ("libEGL.so.1", "libglvnd", "libegl1");
const GL: Library = ("libGL.so.1", "libglvnd", "libgl1");
const WAYLAND: [Library; 3] = [
    ("libwayland-client.so.0", "wayland", "libwayland-client0"),
    ("libwayland-egl.so.1", "wayland", "libwayland-egl1"),
    XKB,
];
const X11: [Library; 6] = [
    ("libX11.so.6", "libx11", "libx11-6"),
    ("libX11-xcb.so.1", "libx11", "libx11-xcb1"),
    ("libXcursor.so.1", "libxcursor", "libxcursor1"),
    ("libXi.so.6", "libxi", "libxi6"),
    XKB,
    (
        "libxkbcommon-x11.so.0",
        "libxkbcommon-x11",
        "libxkbcommon-x11-0",
    ),
];
/// What libGL and libEGL hand the work to, by maker of the graphics card.
const DRIVERS: [&str; 4] = [
    "libGLX_mesa.so.0",
    "libEGL_mesa.so.0",
    "libGLX_nvidia.so.0",
    "libEGL_nvidia.so.0",
];

/// What kind of screen the window toolkit will ask for; it asks Wayland first.
#[derive(Clone, Copy, PartialEq)]
pub enum Screen {
    Wayland,
    X11,
}

impl Screen {
    pub fn of(var: impl Fn(&str) -> Option<String>) -> Option<Self> {
        let set = |name| var(name).is_some_and(|value| !value.is_empty());
        if set("WAYLAND_DISPLAY") || set("WAYLAND_SOCKET") {
            Some(Self::Wayland)
        } else {
            set("DISPLAY").then_some(Self::X11)
        }
    }
}

/// Why something is missing: for people, and the system's own words.
#[derive(Debug, PartialEq)]
pub struct Missing {
    pub why: String,
    pub technical: String,
}

/// What the window toolkit would not find. It opens the same files next, so this costs nothing.
pub fn missing(screen: Screen) -> Option<Missing> {
    missing_among(screen, open, &release())
}

/// Why there is no OpenGL, if that is a matter of packages.
pub fn no_opengl(screen: Screen) -> Option<Missing> {
    no_opengl_among(screen, open, &release())
}

/// Libraries that bring OpenGL: one of them is enough.
fn ways(screen: Screen) -> &'static [Library] {
    match screen {
        Screen::Wayland => &[EGL],
        Screen::X11 => &[GL, EGL],
    }
}

fn missing_among(
    screen: Screen,
    open: impl Fn(&str) -> Result<(), String>,
    release: &str,
) -> Option<Missing> {
    let wanted = match screen {
        Screen::Wayland => &WAYLAND[..],
        Screen::X11 => &X11[..],
    };
    let failed = wanted
        .iter()
        .filter_map(|lib| Some((*lib, open(lib.0).err()?)));
    let (mut lacking, said): (Vec<Library>, Vec<String>) = failed.unzip();
    let technical = said.into_iter().next()?;
    // the whole list at once, not OpenGL on the next try
    if ways(screen).iter().all(|lib| open(lib.0).is_err()) {
        lacking.extend(ways(screen));
    }
    Some(Missing {
        why: lack(&lacking, release),
        technical,
    })
}

fn no_opengl_among(
    screen: Screen,
    open: impl Fn(&str) -> Result<(), String>,
    release: &str,
) -> Option<Missing> {
    let ways = ways(screen);
    let failed: Vec<String> = ways.iter().filter_map(|lib| open(lib.0).err()).collect();
    if failed.len() == ways.len() {
        let technical = failed.into_iter().next()?;
        return Some(Missing {
            why: lack(ways, release),
            technical,
        });
    }
    // without it, libGL is the driver itself
    open("libGLdispatch.so.0").ok()?;
    let failed: Vec<String> = DRIVERS.iter().filter_map(|d| open(d).err()).collect();
    if failed.len() < DRIVERS.len() {
        return None;
    }
    let how = match Family::of(release) {
        Some(family) => format!("Install one with: {} {}", family.command(), family.mesa()),
        None => "Install Mesa with your package manager".to_owned(),
    };
    Some(Missing {
        why: format!(
            "No OpenGL driver is installed. {how} (or, for an NVIDIA card, NVIDIA's driver)."
        ),
        technical: failed.into_iter().next()?,
    })
}

/// Name the files, and the command that brings them.
fn lack(files: &[Library], release: &str) -> String {
    let names: Vec<&str> = files.iter().map(|lib| lib.0).collect();
    let (noun, them) = match names.len() {
        1 => ("a system library", "it"),
        _ => ("system libraries", "them"),
    };
    let names = match names.split_last() {
        Some((last, rest)) if !rest.is_empty() => format!("{} and {last}", rest.join(", ")),
        _ => names.concat(),
    };
    let how = match Family::of(release) {
        Some(family) => {
            let mut packages: Vec<String> = files.iter().map(|lib| family.package(lib)).collect();
            packages.dedup();
            format!(
                "Install {them} with: {} {}",
                family.command(),
                packages.join(" ")
            )
        }
        None => format!("Install {them} with your package manager."),
    };
    format!("This computer lacks {noun}: {names}. {how}")
}

/// Systems that share their package names.
#[derive(Clone, Copy)]
enum Family {
    Arch,
    Debian,
    Fedora,
    Suse,
}

impl Family {
    /// From the text of `/etc/os-release`.
    fn of(release: &str) -> Option<Self> {
        let value = |name: &str| {
            let line = release.lines().find_map(|l| l.strip_prefix(name))?;
            Some(line.trim().trim_matches(['"', '\'']).to_owned())
        };
        let names = [value("ID="), value("ID_LIKE=")];
        let mut words = names.iter().flatten().flat_map(|v| v.split_whitespace());
        words.find_map(|word| match word {
            "arch" => Some(Self::Arch),
            "debian" | "ubuntu" => Some(Self::Debian),
            "fedora" | "rhel" => Some(Self::Fedora),
            "suse" | "opensuse" => Some(Self::Suse),
            _ => None,
        })
    }

    fn command(self) -> &'static str {
        match self {
            Self::Arch => "sudo pacman -S",
            Self::Debian => "sudo apt install",
            Self::Fedora => "sudo dnf install",
            Self::Suse => "sudo zypper install",
        }
    }

    /// The free OpenGL drivers.
    fn mesa(self) -> &'static str {
        match self {
            Self::Arch => "mesa",
            Self::Debian => "libgl1-mesa-dri libglx-mesa0 libegl-mesa0",
            Self::Fedora => "mesa-dri-drivers mesa-libGL mesa-libEGL",
            Self::Suse => "Mesa-dri Mesa-libGL1 Mesa-libEGL1",
        }
    }

    fn package(self, (file, arch, debian): &Library) -> String {
        match self {
            Self::Arch => (*arch).to_owned(),
            Self::Debian => (*debian).to_owned(),
            // RPM packages can be asked for by a file they provide
            Self::Fedora | Self::Suse => format!("'{file}()(64bit)'"),
        }
    }
}

fn release() -> String {
    let read = |file| std::fs::read_to_string(file).ok();
    read("/etc/os-release")
        .or_else(|| read("/usr/lib/os-release"))
        .unwrap_or_default()
}

/// Load a library and keep it, or say what the system says.
fn open(file: &str) -> Result<(), String> {
    let name = CString::new(file).map_err(|e| e.to_string())?;
    // SAFETY: a plain name; the text of dlerror is copied before the next call
    unsafe {
        if !libc::dlopen(name.as_ptr(), libc::RTLD_LAZY | libc::RTLD_LOCAL).is_null() {
            return Ok(());
        }
        let said = libc::dlerror();
        if said.is_null() {
            return Err(format!("{file} could not be loaded"));
        }
        Err(CStr::from_ptr(said).to_string_lossy().into_owned())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const CACHY: &str = "NAME=\"CachyOS Linux\"\nID=cachyos\nID_LIKE=arch\n";
    const MINT: &str = "ID=linuxmint\nID_LIKE=\"ubuntu debian\"\n";

    fn without(gone: &'static [&'static str]) -> impl Fn(&str) -> Result<(), String> {
        move |file| match gone.contains(&file) {
            true => Err(format!("{file}: cannot open shared object file")),
            false => Ok(()),
        }
    }

    #[test]
    fn one_library() {
        let lack = without(&["libxkbcommon-x11.so.0"]);
        let got = missing_among(Screen::X11, &lack, CACHY).unwrap();
        assert_eq!(
            got.why,
            "This computer lacks a system library: libxkbcommon-x11.so.0. \
             Install it with: sudo pacman -S libxkbcommon-x11"
        );
        assert!(got
            .technical
            .starts_with("libxkbcommon-x11.so.0: cannot open"));
        // Wayland does without
        assert_eq!(missing_among(Screen::Wayland, &lack, CACHY), None);
    }

    #[test]
    fn a_bare_system() {
        let nothing = |file: &str| Err(format!("{file}: no such file"));
        let why = missing_among(Screen::X11, nothing, MINT).unwrap().why;
        assert!(why.contains("libraries: libX11.so.6, "), "{why}");
        assert!(
            why.contains("libxkbcommon-x11.so.0, libGL.so.1 and libEGL.so.1. Install them"),
            "{why}"
        );
        let end = "sudo apt install libx11-6 libx11-xcb1 libxcursor1 libxi6 \
                   libxkbcommon0 libxkbcommon-x11-0 libgl1 libegl1";
        assert!(why.ends_with(end), "{why}");
        // two files of one package
        let why = missing_among(Screen::Wayland, nothing, CACHY).unwrap().why;
        assert!(
            why.ends_with("pacman -S wayland libxkbcommon libglvnd"),
            "{why}"
        );
        let why = missing_among(Screen::Wayland, nothing, "ID=fedora")
            .unwrap()
            .why;
        assert!(
            why.contains("dnf install 'libwayland-client.so.0()(64bit)' '"),
            "{why}"
        );
        let why = missing_among(Screen::Wayland, nothing, "").unwrap().why;
        assert!(why.ends_with("with your package manager."), "{why}");
    }

    #[test]
    fn why_there_is_no_opengl() {
        assert_eq!(no_opengl_among(Screen::X11, without(&[]), CACHY), None);
        let gone = without(&["libGL.so.1"]);
        assert_eq!(no_opengl_among(Screen::X11, gone, CACHY), None);
        let gone = without(&["libGL.so.1", "libEGL.so.1"]);
        let why = no_opengl_among(Screen::X11, gone, CACHY).unwrap().why;
        assert!(
            why.ends_with("libGL.so.1 and libEGL.so.1. Install them with: sudo pacman -S libglvnd")
        );
        let gone = without(&["libEGL.so.1"]);
        let why = no_opengl_among(Screen::Wayland, gone, MINT).unwrap().why;
        assert!(why.ends_with("sudo apt install libegl1"), "{why}");
        // the front is there, but no driver behind it
        let why = no_opengl_among(Screen::X11, without(&DRIVERS), CACHY)
            .unwrap()
            .why;
        assert!(why.starts_with(
            "No OpenGL driver is installed. Install one with: sudo pacman -S mesa (or"
        ));
        let why = no_opengl_among(Screen::X11, without(&DRIVERS), "")
            .unwrap()
            .why;
        assert!(
            why.contains("Install Mesa with your package manager (or"),
            "{why}"
        );
        let nvidia = without(&["libGLX_mesa.so.0", "libEGL_mesa.so.0"]);
        assert_eq!(no_opengl_among(Screen::X11, nvidia, CACHY), None);
    }

    #[test]
    fn the_screen_as_the_window_toolkit_sees_it() {
        let screen = |set: &'static [(&str, &str)]| {
            Screen::of(|name| {
                let var = set.iter().find(|(k, _)| *k == name);
                var.map(|(_, v)| (*v).to_owned())
            })
        };
        assert!(screen(&[]).is_none());
        assert!(screen(&[("DISPLAY", ":0")]) == Some(Screen::X11));
        assert!(
            screen(&[("DISPLAY", ":0"), ("WAYLAND_DISPLAY", "wayland-0")]) == Some(Screen::Wayland)
        );
        assert!(screen(&[("DISPLAY", ":0"), ("WAYLAND_DISPLAY", "")]) == Some(Screen::X11));
    }

    #[test]
    fn the_system_says_what_it_cannot_load() {
        assert_eq!(open("libc.so.6"), Ok(()));
        let said = open("libnothing-of-this-name.so.0").unwrap_err();
        assert!(said.contains("libnothing-of-this-name.so.0"), "{said}");
    }
}
