//! Surfaces from files, read once.

use parts::{import, Mesh, Shape};
use std::collections::HashMap;
use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::SystemTime;

/// When the file was written, and what was in it.
type Read = (Option<SystemTime>, Result<Arc<Mesh>, String>);

static READ: Mutex<Option<HashMap<String, Read>>> = Mutex::new(None);

/// The surface in a file, in metres, or why there is none.
pub fn read(file: &str) -> Result<Arc<Mesh>, String> {
    let written = std::fs::metadata(file).and_then(|m| m.modified()).ok();
    let mut all = READ.lock().map_err(|_| "a file could not be read")?;
    let all = all.get_or_insert_with(HashMap::new);
    if let Some((when, found)) = all.get(file) {
        if *when == written {
            return found.clone();
        }
    }
    let found = import::body(Path::new(file), import::SIZE).and_then(|(scene, _)| {
        let shape = scene.parts.into_iter().next().map(|p| p.shape);
        match shape {
            Some(Shape::Body { surface, .. }) => Ok(surface),
            _ => Err(format!("{file} holds no body")),
        }
    });
    all.insert(file.into(), (written, found.clone()));
    found
}

/// The surface in `file`; empty if it cannot be read.
pub fn surface(file: &str) -> Arc<Mesh> {
    if file.is_empty() {
        return Arc::default();
    }
    read(file).unwrap_or_default()
}

/// Remember a surface that was read just now.
pub fn keep(file: &str, surface: Arc<Mesh>) {
    let written = std::fs::metadata(file).and_then(|m| m.modified()).ok();
    if let Ok(mut all) = READ.lock() {
        let all = all.get_or_insert_with(HashMap::new);
        all.insert(file.into(), (written, Ok(surface)));
    }
}
