//! A folder that stands in for `/` in tests.

use crate::Root;
use std::fs;
use std::ops::Deref;
use std::os::unix::fs::symlink;
use std::path::Path;

pub(crate) struct FakeRoot(Root);

impl FakeRoot {
    pub fn new(name: &str, files: &[(&str, &str)]) -> Self {
        let path = std::env::temp_dir().join(format!("vitals-{}-{name}", std::process::id()));
        let _ = fs::remove_dir_all(&path);
        fs::create_dir_all(&path).unwrap();
        let root = Self(Root {
            path,
            nvml: "libnvidia-ml-is-not-here.so.1".into(),
        });
        files.iter().for_each(|(path, text)| root.write(path, text));
        root
    }

    pub fn write(&self, path: &str, text: &str) {
        let path = self.path.join(path);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }

    pub fn link(&self, path: &str, target: &str) {
        let path = self.path.join(path);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        symlink(target, path).unwrap();
    }

    pub fn with_nvml(mut self, library: &Path) -> Self {
        self.0.nvml = library.into();
        self
    }

    /// A card as the kernel shows it; `more` are files in its folder.
    pub fn card(self, slot: &str, id: &str, driver: &str, more: &[(&str, &str)]) -> Self {
        let folder = format!("sys/bus/pci/devices/{slot}");
        self.write(&format!("{folder}/class"), "0x030000\n");
        let about =
            format!("DRIVER={driver}\nPCI_CLASS=30000\nPCI_ID={id}\nPCI_SLOT_NAME={slot}\n");
        self.write(&format!("{folder}/uevent"), &about);
        more.iter()
            .for_each(|(name, text)| self.write(&format!("{folder}/{name}"), text));
        self
    }
}

impl Deref for FakeRoot {
    type Target = Root;
    fn deref(&self) -> &Root {
        &self.0
    }
}

impl Drop for FakeRoot {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0.path);
    }
}
