//! Files that must not get lost. Reading tells a missing file from one that cannot be read, and
//! writing never leaves half a file behind.

use std::fs;
use std::io::{self, ErrorKind};
use std::path::{Path, PathBuf};

/// Reads a file. `None` if there is none. Whoever gets an error must not write over the file.
pub fn read(path: &Path) -> Result<Option<Vec<u8>>, String> {
    found(path, fs::read(path))
}

/// The same for text.
pub fn read_text(path: &Path) -> Result<Option<String>, String> {
    found(path, fs::read_to_string(path))
}

fn found<T>(path: &Path, result: io::Result<T>) -> Result<Option<T>, String> {
    match result {
        Ok(content) => Ok(Some(content)),
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(None),
        Err(e) => Err(format!("{}: {e}", path.display())),
    }
}

/// Writes a new file next to the old one, and then puts it in its place. If the game crashes or the
/// disk is full, the old one is still there. It does not wait for the disk, which would hold up a
/// frame, so a power cut can still take the newest changes.
pub fn write(path: &Path, content: impl AsRef<[u8]>) -> Result<(), String> {
    let new = with_ending(path, ".new");
    let result = fs::write(&new, content).and_then(|()| fs::rename(&new, path));
    result.map_err(|e| format!("{}: {e}", path.display()))
}

/// The path with something after its last name.
pub fn with_ending(path: &Path, ending: &str) -> PathBuf {
    let mut path = path.as_os_str().to_owned();
    path.push(ending);
    path.into()
}

#[cfg(test)]
#[path = "files.tests.rs"]
mod tests;
