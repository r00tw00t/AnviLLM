//! Takes back what the model did to a file in one answer, and puts it back again.
//!
//! The file as it was is copied before the model's first change in an answer. A file that anyone
//! else has touched since then is never overwritten.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use super::change::Change;
use super::{place, text};
pub use copies::{folder, forget, is_kept, keep_in, tidy};
use copies::Side;

mod copies;
#[cfg(test)]
mod tests;

/// What is needed to take back the changes of an answer to one file. Every one of these changes
/// has it, with the same `copy`, and the last one counts.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct Undo {
    /// Name of the copies.
    pub copy: String,
    /// The chat's folder at that time, and the file in it.
    folder: PathBuf,
    pub name: String,
    /// Marks of the file before the first change and after this one. `None` when there was no file.
    before: Option<String>,
    after: String,
    /// The file is as it was before.
    #[serde(default)]
    pub undone: bool,
}

impl Undo {
    /// The model made the file, so undoing removes it.
    pub fn made_it(&self) -> bool {
        self.before.is_none()
    }
}

/// Call it right before the change is saved. `last` is the answer's change before this one to the
/// same file. Without a copy the change goes on, and can't be undone.
pub fn prepare(copies: Option<&Path>, change: &Change, last: Option<Undo>) -> Option<Undo> {
    let (old, new) = (change.old_file(), change.new_file());
    let (before, after) = (old.as_ref().map(|old| mark(old.as_bytes())), mark(new.as_bytes()));
    // Someone else changed it in between: that must survive, so a new copy begins here.
    if let Some(last) = last.filter(|last| before.as_ref() == Some(&last.after)) {
        return Some(Undo { after, ..last });
    }
    let copies = copies?;
    let copy = crate::storage::new_id();
    if let Some(old) = &old {
        copies::write(copies, &copy, Side::Before, old.as_bytes()).ok()?;
    } else {
        copies::check_after(copies, &copy, new.as_bytes()).ok()?;
    }
    let name = change.place.name.clone();
    let folder = change.place.root.clone();
    Some(Undo { copy, folder, name, before, after, undone: false })
}

/// Undo, or put the changes back when they were undone. On an error nothing has changed.
pub fn turn(undo: &mut Undo, folder: &Path) -> Result<(), String> {
    turn_in(copies::folder(), undo, folder)
}

fn turn_in(copies: Option<&Path>, undo: &mut Undo, folder: &Path) -> Result<(), String> {
    let name = undo.name.clone();
    let place = place::find_to_change(folder, &name)?;
    if place.root != undo.folder {
        return Err(format!("This chat uses a different folder now, so {name} was not changed"));
    }
    let failed = |error: std::io::Error| format!("{name} was not changed: {error}");
    let now = place.exists.then(|| std::fs::read(&place.path)).transpose().map_err(failed)?;
    let (from, to, side) = match undo.undone {
        false => (Some(&undo.after), undo.before.as_ref(), Side::Before),
        true => (undo.before.as_ref(), Some(&undo.after), Side::After),
    };
    let is = now.as_deref().map(mark);
    // Someone has already done it by hand, or the window was closed in the middle.
    if is.as_ref() != to {
        if is.as_ref() != from {
            return Err(format!("{name} was modified again after this, so it was not changed"));
        }
        if place.exists && place.path.metadata().is_ok_and(|info| info.permissions().readonly()) {
            return Err(format!("{name} is read-only, so it was not changed"));
        }
        let gone = || format!("{name} was not changed: its saved copy is gone");
        let copies = copies.ok_or_else(gone)?;
        let other = to.map(|to| {
            let copy = copies::read(copies, &undo.copy, side).ok();
            copy.filter(|copy| mark(copy) == *to).ok_or_else(gone)
        });
        let other = other.transpose()?;
        if let (false, Some(now)) = (undo.undone, &now) {
            copies::write(copies, &undo.copy, Side::After, now).map_err(failed)?;
        }
        match other {
            Some(other) => text::put(&place.path, &other, place.exists),
            None => std::fs::remove_file(&place.path),
        }
        .map_err(failed)?;
    }
    undo.undone = !undo.undone;
    Ok(())
}

/// Tells whether a file is still the same. Saved with the chat, so it may never change: FNV-1a.
fn mark(bytes: &[u8]) -> String {
    let start = 0xcbf2_9ce4_8422_2325_u64;
    let sum = bytes.iter().fold(start, |sum, byte| (sum ^ u64::from(*byte)).wrapping_mul(0x100_0000_01b3));
    format!("{:x}-{sum:016x}", bytes.len())
}
