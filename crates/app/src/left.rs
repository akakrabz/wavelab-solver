//! Word for the next start: the last session ended with unsaved work.

use std::path::Path;

use crate::sessions::age;

/// Write it, or take back an older one if all was saved.
pub fn put(file: &Path, unsaved: usize, name: Option<&str>) {
    if unsaved == 0 {
        std::fs::remove_file(file).ok();
        return;
    }
    if let Some(dir) = file.parent() {
        std::fs::create_dir_all(dir).ok();
    }
    // the session itself is kept elsewhere; no use in telling of a failure
    std::fs::write(file, format!("{unsaved}\n{}", name.unwrap_or(""))).ok();
}

/// The line for the console, once.
pub fn take(file: &Path) -> Option<String> {
    let when = std::fs::metadata(file).ok()?.modified().ok()?;
    let text = std::fs::read_to_string(file);
    std::fs::remove_file(file).ok();
    let text = text.ok()?;
    let (unsaved, name) = text.split_once('\n')?;
    let (changes, them) = match unsaved.parse::<usize>().ok()? {
        0 => return None,
        1 => ("1 unsaved change".to_owned(), "it"),
        n => (format!("{n} unsaved changes"), "them"),
    };
    let name = if name.is_empty() {
        "an unnamed project"
    } else {
        name
    };
    let when = age(when);
    Some(format!(
        "The app closed {when} with {changes} in {name}. `restore` brings {them} back."
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn told_once_and_only_if_true() {
        let dir = std::env::temp_dir().join(format!("wavelab-left-{}", std::process::id()));
        let file = dir.join("left");
        assert_eq!(take(&file), None);
        put(&file, 3, Some("filter.wavelab"));
        let said = take(&file).unwrap();
        assert!(said.contains("just now with 3 unsaved changes in filter.wavelab"));
        assert_eq!(take(&file), None);
        put(&file, 1, None);
        put(&file, 0, None);
        assert_eq!(take(&file), None, "saved after all");
        put(&file, 1, None);
        let said = take(&file).unwrap();
        assert!(said.contains("1 unsaved change in an unnamed project. `restore` brings it"));
        std::fs::write(&file, "junk").unwrap();
        assert_eq!(take(&file), None);
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
