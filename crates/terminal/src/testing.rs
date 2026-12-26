//! A pretend home, with pretend terminals that write down how they were run.

use crate::env::Env;
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::{Duration, Instant};

pub struct Lab {
    pub dir: PathBuf,
    vars: Vec<(OsString, OsString)>,
}

impl Lab {
    pub fn new() -> Self {
        static COUNT: AtomicU32 = AtomicU32::new(0);
        let n = COUNT.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!("terminal-lab-{}-{n}", std::process::id()));
        std::fs::create_dir_all(dir.join("bin")).unwrap();
        let lab = Self {
            vars: Vec::new(),
            dir: dir.canonicalize().unwrap(),
        };
        let at = |name: &str| lab.dir.join(name).into_os_string();
        let vars = [
            ("PATH", at("bin")),
            ("HOME", at("home")),
            ("TMPDIR", at("bin")),
            ("XDG_CONFIG_DIRS", at("etc")),
            ("XDG_DATA_DIRS", at("share")),
        ];
        vars.into_iter().fold(lab, |lab, (k, v)| lab.set(k, v))
    }

    pub fn set(mut self, name: &str, value: impl Into<OsString>) -> Self {
        self.vars.push((name.into(), value.into()));
        self
    }

    pub fn file(self, name: &str, text: &str) -> Self {
        let path = self.dir.join(name);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
        self
    }

    /// Written by another process: a test that forks meanwhile would keep it busy.
    pub fn program(self, name: &str, script: &str) -> Self {
        let made = Command::new("/bin/sh")
            .args([
                "-c",
                r#"printf '%s\n' '#!/bin/sh' "$2" >"$1"; chmod +x "$1""#,
            ])
            .args(["sh".as_ref(), self.dir.join("bin").join(name).as_os_str()])
            .arg(script)
            .status()
            .unwrap();
        assert!(made.success());
        self
    }

    pub fn programs(self, names: &[&str]) -> Self {
        names.iter().fold(self, |lab, name| lab.program(name, ""))
    }

    /// A terminal that writes its arguments to `NAME.args`, then runs `then`.
    pub fn terminal(self, name: &str, then: &str) -> Self {
        let out = self.dir.join(name);
        let out = out.display();
        let script = format!(
            "for a; do printf '%s\\0' \"$a\"; done >'{out}.new'\n\
             mv='{out}.args'; /bin/mv '{out}.new' \"$mv\"\n{then}"
        );
        self.program(name, &script)
    }

    pub fn env(&self) -> Env {
        self.vars.iter().cloned().collect()
    }

    pub fn bin(&self, name: &str) -> PathBuf {
        self.dir.join("bin").join(name)
    }

    /// What a pretend terminal was given, once it has started.
    pub fn given(&self, name: &str) -> Vec<String> {
        let text = wait_for(&self.dir.join(format!("{name}.args")));
        let mut args: Vec<String> = text.split('\0').map(str::to_string).collect();
        args.pop();
        args
    }
}

impl Drop for Lab {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

pub fn wait_for(file: &Path) -> String {
    let start = Instant::now();
    loop {
        match std::fs::read_to_string(file) {
            Ok(text) => return text,
            Err(e) if start.elapsed() > Duration::from_secs(10) => {
                panic!("{}: {e}", file.display())
            }
            Err(_) => std::thread::sleep(Duration::from_millis(10)),
        }
    }
}
