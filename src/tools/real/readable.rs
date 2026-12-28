//! What the reading tools can read: text files, and the text of PDF and Word files. Those are in the project's
//! folder, or lent by the user (`../lent.rs`).

use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
use std::sync::{Mutex, PoisonError};
use std::time::SystemTime;

use super::{place, text};
use crate::documents::{self, Kind};
use crate::tools::lent;

pub struct Readable {
    pub text: String,
    pub document: bool,
    /// The file has more than could be read.
    pub more: bool,
}

pub struct Found {
    pub path: PathBuf,
    pub name: String,
}

/// The file that a reading tool means.
pub fn find(folder: &Path, path: &str) -> Result<Found, String> {
    if let Some(lent) = lent::find(path) {
        let found = Found { path: lent?, name: path.replace('\\', "/") };
        return match found.path.is_file() {
            true => Ok(found),
            false => Err(format!("{path} is no longer where the user added it from. Ask them to add it again.")),
        };
    }
    let place = place::existing(folder, path)?;
    Ok(Found { path: place.path, name: place.name })
}

pub fn is_document(path: &Path) -> bool {
    Kind::of(path).is_some() && path.is_file()
}

pub fn load(path: &Path, name: &str, cancel: &AtomicBool) -> Result<Readable, String> {
    if !is_document(path) {
        return text::load(path, name).map(|file| Readable { text: file.text, document: false, more: false });
    }
    let about = path.metadata().map_err(|error| format!("{name}: {error}"))?;
    let stamp = (path.to_owned(), about.modified().ok(), about.len());
    if let Some(last) = last().as_ref().filter(|last| last.0 == stamp) {
        return Ok(Readable { text: last.1.clone(), document: true, more: last.2 });
    }
    let document = documents::read(path, cancel).map_err(|reason| format!("{name} can't be read: {reason}."))?;
    *last() = Some((stamp, document.text.clone(), document.more));
    Ok(Readable { text: document.text, document: true, more: document.more })
}

type Last = Option<((PathBuf, Option<SystemTime>, u64), String, bool)>;

/// The model reads a long document in many calls, one after the other.
fn last() -> std::sync::MutexGuard<'static, Last> {
    static LAST: Mutex<Last> = Mutex::new(None);
    LAST.lock().unwrap_or_else(PoisonError::into_inner)
}

/// With the next question. At most the 4 MB of one document stay until then.
pub fn forget() {
    *last() = None;
}
