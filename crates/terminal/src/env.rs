//! The environment variables, and what an AppImage does to them.

use std::collections::BTreeMap;
use std::ffi::{OsStr, OsString};
use std::os::unix::ffi::{OsStrExt, OsStringExt};
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};

/// Environment variables, handed around so that tests can bring their own.
#[derive(Clone, Debug, Default)]
pub struct Env(BTreeMap<OsString, OsString>);

impl Env {
    pub fn current() -> Self {
        Self(std::env::vars_os().collect())
    }

    /// The value, unless missing or empty.
    pub fn get(&self, name: &str) -> Option<&OsStr> {
        let value = self.0.get(OsStr::new(name))?;
        (!value.is_empty()).then_some(value)
    }

    pub fn text(&self, name: &str) -> Option<&str> {
        self.get(name)?.to_str()
    }

    pub fn vars(&self) -> &BTreeMap<OsString, OsString> {
        &self.0
    }

    /// Lower case names of the running desktop, best first.
    pub fn desktops(&self) -> Vec<String> {
        ["XDG_CURRENT_DESKTOP", "XDG_SESSION_DESKTOP"]
            .iter()
            .find_map(|name| self.text(name))
            .unwrap_or_default()
            .split(':')
            .filter(|d| !d.is_empty())
            .map(str::to_lowercase)
            .collect()
    }

    pub fn config_dirs(&self) -> Vec<PathBuf> {
        self.dirs("XDG_CONFIG_HOME", ".config", "XDG_CONFIG_DIRS", "/etc/xdg")
    }

    pub fn data_dirs(&self) -> Vec<PathBuf> {
        let system = "/usr/local/share:/usr/share";
        self.dirs("XDG_DATA_HOME", ".local/share", "XDG_DATA_DIRS", system)
    }

    fn dirs(&self, home: &str, under_home: &str, list: &str, system: &str) -> Vec<PathBuf> {
        let own = self.get(home).map(PathBuf::from);
        let own = own.or_else(|| Some(Path::new(self.get("HOME")?).join(under_home)));
        let rest = std::env::split_paths(self.get(list).unwrap_or(OsStr::new(system)));
        // the base directory rules ignore relative paths
        own.into_iter()
            .chain(rest)
            .filter(|d| d.is_absolute())
            .collect()
    }

    /// The executable file for a name on `PATH`, or for a path.
    pub fn program(&self, name: &str) -> Option<PathBuf> {
        let runs = |p: &PathBuf| {
            p.metadata()
                .is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
        };
        if name.contains('/') {
            return Some(PathBuf::from(name)).filter(|p| p.is_absolute() && runs(p));
        }
        std::env::split_paths(self.get("PATH")?)
            .filter(|dir| dir.is_absolute())
            .map(|dir| dir.join(name))
            .find(runs)
    }

    /// The mounted or extracted AppImage we, or our parents, run from.
    fn bundle(&self) -> Option<PathBuf> {
        let dir = PathBuf::from(self.get("APPDIR")?);
        (dir.is_absolute() && dir.parent().is_some()).then_some(dir)
    }

    /// `$APPIMAGE` if `exe` lies inside it, else `exe`.
    pub fn program_file(&self, exe: PathBuf) -> PathBuf {
        let exe = successor(exe);
        let inside = self
            .bundle()
            // an unpacked bundle may be gone while we still run
            .map(|dir| dir.canonicalize().unwrap_or(dir))
            .is_some_and(|dir| exe.starts_with(dir));
        // a terminal that is an AppImage itself leaves its own $APPIMAGE to us
        match self.get("APPIMAGE").map(PathBuf::from) {
            Some(file) if inside && file.is_file() => file,
            _ => exe,
        }
    }

    /// Whether the AppImage was unpacked instead of mounted.
    pub fn unpacked(&self) -> bool {
        self.get("APPIMAGE_EXTRACT_AND_RUN").is_some()
            || self
                .bundle()
                .and_then(|dir| dir.file_name().map(OsStr::to_owned))
                .is_some_and(|n| n.as_bytes().starts_with(b"appimage_extracted_"))
    }

    /// Without what an AppImage added, so that host programs find host files.
    pub fn outside_bundle(&self) -> Self {
        let mut vars = self.0.clone();
        for name in ["APPDIR", "APPIMAGE", "ARGV0", "OWD"] {
            vars.remove(OsStr::new(name));
        }
        if let Some(dir) = self.bundle() {
            let inside = |part: &[u8]| Path::new(OsStr::from_bytes(part)).starts_with(&dir);
            vars.retain(|_, value| {
                let parts = value.as_bytes().split(|b| *b == b':');
                let kept: Vec<&[u8]> = parts.clone().filter(|p| !inside(p)).collect();
                if kept.len() == parts.count() {
                    return true;
                }
                *value = OsString::from_vec(kept.join(&b':'));
                !value.is_empty()
            });
        }
        Self(vars)
    }
}

/// The new file, if ours was replaced while we run: Linux then adds a mark to the old name.
fn successor(exe: PathBuf) -> PathBuf {
    let name = exe.as_os_str().as_bytes();
    let new = name.strip_suffix(b" (deleted)").map(OsStr::from_bytes);
    match new.map(PathBuf::from) {
        Some(new) if new.is_file() && !exe.exists() => new,
        _ => exe,
    }
}

#[cfg(test)]
impl<K: Into<OsString>, V: Into<OsString>> FromIterator<(K, V)> for Env {
    fn from_iter<I: IntoIterator<Item = (K, V)>>(vars: I) -> Self {
        Self(
            vars.into_iter()
                .map(|(k, v)| (k.into(), v.into()))
                .collect(),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bundle_paths_go_and_the_users_stay() {
        let env: Env = [
            ("APPDIR", "/tmp/.mount_Wave"),
            ("APPIMAGE", "/home/u/Wavelab.AppImage"),
            ("ARGV0", "./Wavelab.AppImage"),
            ("OWD", "/home/u"),
            ("LD_LIBRARY_PATH", "/tmp/.mount_Wave/usr/lib:/opt/cuda/lib"),
            ("PYTHONHOME", "/tmp/.mount_Wave/usr"),
            ("QT_PLUGIN_PATH", "/tmp/.mount_Wave/usr/plugins:"),
            ("QT_QPA_PLATFORMTHEME", "kde"),
            ("GTK_THEME", "Breeze:dark"),
            ("LOOKALIKE", "/tmp/.mount_WaveOther/lib"),
            ("PATH", "/tmp/.mount_Wave/usr/bin:/usr/bin"),
        ]
        .into_iter()
        .collect();
        let clean = env.outside_bundle();
        let left: Vec<_> = clean
            .vars()
            .iter()
            .map(|(k, v)| (k.to_str().unwrap(), v.to_str().unwrap()))
            .collect();
        assert_eq!(
            left,
            [
                ("GTK_THEME", "Breeze:dark"),
                ("LD_LIBRARY_PATH", "/opt/cuda/lib"),
                ("LOOKALIKE", "/tmp/.mount_WaveOther/lib"),
                ("PATH", "/usr/bin"),
                ("QT_QPA_PLATFORMTHEME", "kde"),
            ]
        );
    }

    #[test]
    fn without_a_bundle_nothing_else_changes() {
        let env: Env = [("LD_LIBRARY_PATH", "/opt/lib"), ("APPDIR", "/")]
            .into_iter()
            .collect();
        let clean = env.outside_bundle();
        assert_eq!(clean.vars().len(), 1);
        assert_eq!(clean.text("LD_LIBRARY_PATH"), Some("/opt/lib"));
    }

    #[test]
    fn program_file_is_the_appimage_only_when_we_are_inside_it() {
        let dir = std::env::temp_dir().join(format!("terminal-bundle-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("mount")).unwrap();
        let image = dir.join("My App.AppImage");
        std::fs::write(&image, "").unwrap();
        let mount = dir.join("mount").canonicalize().unwrap();
        let env: Env = [("APPDIR", mount.as_path()), ("APPIMAGE", image.as_path())]
            .into_iter()
            .collect();
        let inside = mount.join("usr/bin/wavelab-solver");
        let outside = PathBuf::from("/usr/bin/wavelab-solver");
        assert_eq!(env.program_file(inside.clone()), image);
        assert_eq!(env.program_file(outside.clone()), outside);
        assert_eq!(Env::default().program_file(outside.clone()), outside);
        std::fs::remove_dir(&mount).unwrap();
        assert_eq!(env.program_file(inside.clone()), image);
        std::fs::remove_file(&image).unwrap();
        assert_eq!(env.program_file(inside.clone()), inside);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_program_replaced_while_it_runs_is_found_again() {
        let dir = std::env::temp_dir().join(format!("terminal-replaced-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let new = dir.join("wavelab solver");
        let old = dir.join("wavelab solver (deleted)");
        let env = Env::default();
        // nothing took its place
        assert_eq!(env.program_file(old.clone()), old);
        std::fs::write(&new, "").unwrap();
        assert_eq!(env.program_file(old.clone()), new);
        assert_eq!(env.program_file(new.clone()), new);
        // somebody's file may really have this name
        std::fs::write(&old, "").unwrap();
        assert_eq!(env.program_file(old.clone()), old);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn relative_directories_are_ignored() {
        let env: Env = [("HOME", "/home/u"), ("XDG_CONFIG_DIRS", "etc:/etc/xdg")]
            .into_iter()
            .collect();
        assert_eq!(
            env.config_dirs(),
            [Path::new("/home/u/.config"), Path::new("/etc/xdg")]
        );
    }
}
