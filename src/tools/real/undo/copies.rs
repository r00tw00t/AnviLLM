//! The old versions of changed files, in a folder beside the chats. They go with their chat, and
//! when they are old or take too much room.

use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::time::{SystemTime, UNIX_EPOCH};

const MOST_DAYS: u64 = 30;
const MOST_BYTES: u64 = 100 * 1024 * 1024;

static FOLDER: OnceLock<PathBuf> = OnceLock::new();

/// The file before the model's changes, or after them.
#[derive(Clone, Copy)]
pub enum Side {
    Before,
    After,
}

/// Until this is called no copies are made, and nothing can be undone.
pub fn keep_in(folder: PathBuf) {
    let _ = FOLDER.set(folder);
}

pub fn folder() -> Option<&'static Path> {
    FOLDER.get().map(PathBuf::as_path)
}

fn file(folder: &Path, copy: &str, side: Side) -> io::Result<PathBuf> {
    // The name comes from a saved chat, and must not lead anywhere else.
    if made_at(copy).is_none() {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    Ok(folder.join(match side {
        Side::Before => format!("{copy}.before"),
        Side::After => format!("{copy}.after"),
    }))
}

pub fn write(folder: &Path, copy: &str, side: Side, bytes: &[u8]) -> io::Result<()> {
    let file = file(folder, copy, side)?;
    std::fs::create_dir_all(folder)?;
    std::fs::write(file, bytes)
}

/// Undo must save the new file for Redo before removing it. Try that write now,
/// but keep no extra copy until the user actually undoes the change.
pub(super) fn check_after(folder: &Path, copy: &str, bytes: &[u8]) -> io::Result<()> {
    let path = file(folder, copy, Side::After)?;
    std::fs::create_dir_all(folder)?;
    let written = std::fs::File::create_new(&path)?.write_all(bytes);
    std::fs::remove_file(path)?;
    written
}

pub fn read(folder: &Path, copy: &str, side: Side) -> io::Result<Vec<u8>> {
    std::fs::read(file(folder, copy, side)?)
}

pub fn forget(folder: &Path, copy: &str) {
    for side in [Side::Before, Side::After] {
        if let Ok(file) = file(folder, copy, side) {
            let _ = std::fs::remove_file(file);
        }
    }
}

/// Names begin with the time in milliseconds, see `storage::new_id`.
fn made_at(copy: &str) -> Option<u64> {
    let right = copy.len() == 16 && copy.bytes().all(|letter| letter.is_ascii_hexdigit());
    right.then(|| u64::from_str_radix(&copy[..12], 16).ok()).flatten()
}

/// Whether the copy is still young enough to be there.
pub fn is_kept(copy: &str) -> bool {
    let now = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_millis() as u64;
    made_at(copy).is_some_and(|made| made + MOST_DAYS * 24 * 60 * 60 * 1000 > now)
}

/// Remove old copies, and the oldest ones when all together are too large.
pub fn tidy(folder: &Path) {
    tidy_to(folder, MOST_BYTES);
}

pub(super) fn tidy_to(folder: &Path, most: u64) {
    let Ok(files) = std::fs::read_dir(folder) else {
        return;
    };
    // Nothing but copies is ever removed.
    let mut copies: Vec<_> = files
        .flatten()
        .filter_map(|file| {
            let path = file.path();
            path.extension().filter(|ending| *ending == "before" || *ending == "after")?;
            let copy = path.file_stem()?.to_str()?.to_owned();
            made_at(&copy)?;
            Some((copy, file.metadata().ok()?.len(), path))
        })
        .collect();
    copies.sort_by(|a, b| b.0.cmp(&a.0));
    let mut all = 0;
    for (copy, size, path) in copies {
        all += size;
        if all > most || !is_kept(&copy) {
            let _ = std::fs::remove_file(path);
        }
    }
}
