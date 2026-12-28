//! `edit_file` and `write_file`: works out the new text first, so it can be shown before
//! anything is saved.

use std::path::Path;

use super::edit::{edit, Edited};
use super::place::{self, Place};
use super::text::{self, Text};
use crate::documents::Kind;
use crate::tools::catalog::WRITE_FILE;
use crate::tools::Call;

const MOST_BYTES: usize = 2 * 1024 * 1024;

pub struct Change {
    pub place: Place,
    old: Option<Text>,
    pub new: String,
    /// For the model, when the change was not made quite the way it asked.
    note: Option<String>,
}

impl Change {
    pub fn old(&self) -> &str {
        self.old.as_ref().map_or("", |old| &old.text)
    }

    /// `None` for a new file.
    pub fn before(&self) -> Option<&str> {
        self.old.as_ref().map(|old| old.text.as_str())
    }

    /// What is on the disk now, and what will be.
    pub fn old_file(&self) -> Option<String> {
        self.old.as_ref().map(|old| text::whole(&old.text, Some(old)))
    }

    pub fn new_file(&self) -> String {
        text::whole(&self.new, self.old.as_ref())
    }

    pub fn save(&self) -> Result<String, String> {
        text::put(&self.place.path, self.new_file().as_bytes(), self.old.is_some())
            .map_err(|error| format!("{} was not saved: {error}", self.place.name))?;
        let note = self.note.as_ref().map_or(String::new(), |note| format!(" {note}"));
        Ok(format!("Saved {}, {} lines.{note}", self.place.name, self.new.lines().count()))
    }
}

/// Why a new file is refused.
pub const THERE_ALREADY: &str =
    "is there already. Use edit_file, or write_file with mode replace or append.";

/// `content` replaces the call's own, for a file that came in parts.
pub fn plan(call: &Call, folder: &Path, content: Option<(&str, &str)>) -> Result<Change, String> {
    let path = call.get("path").unwrap_or_default();
    let place = place::find_to_change(folder, path)?;
    // Text under such a name would be a broken file.
    if !place.exists && matches!(Kind::of(&place.path), Some(Kind::Pdf | Kind::Word)) {
        return Err(format!("{path} can't be written: these tools only write text files. Offer the user .html or .md instead."));
    }
    let old = place.exists.then(|| text::load(&place.path, &place.name)).transpose()?;
    if place.exists && place.path.metadata().is_ok_and(|info| info.permissions().readonly()) {
        return Err(format!("{path} is read-only. Ask the user."));
    }
    let before = old.as_ref().map(|old| old.text.as_str());
    let Edited { text: new, note } = if call.tool.name == WRITE_FILE {
        let mode = call.get("mode").unwrap_or("create").trim();
        let (mode, content) = content.unwrap_or((mode, call.get("content").unwrap_or_default()));
        Edited { text: write(path, before, mode, content)?, note: None }
    } else {
        let before = before.ok_or_else(|| format!("There is no file {path}."))?;
        let get = |name| call.get(name).unwrap_or_default();
        edit(before, get("old_string"), get("new_string"))?
    };
    if before == Some(new.as_str()) {
        return Err(format!("This would change nothing in {path}."));
    }
    if new.len() > MOST_BYTES {
        return Err("The file would get larger than 2 MB.".to_owned());
    }
    Ok(Change { place, old, new, note })
}

fn write(path: &str, old: Option<&str>, mode: &str, content: &str) -> Result<String, String> {
    // The call's format takes the last line's end away.
    let mut new = content.replace("\r\n", "\n");
    if !new.is_empty() && !new.ends_with('\n') {
        new.push('\n');
    }
    match (mode, old) {
        ("create", Some(_)) => Err(format!(
            "{path} {THERE_ALREADY}"
        )),
        ("append", Some(old)) if !old.is_empty() && !old.ends_with('\n') => Ok(format!("{old}\n{new}")),
        ("append", Some(old)) => Ok(format!("{old}{new}")),
        ("create" | "replace" | "append", _) => Ok(new),
        _ => Err("mode must be create, replace or append.".to_owned()),
    }
}
