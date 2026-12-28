//! Where AnviLLM keeps the user's things, and deleting there. Only files with names that AnviLLM
//! gives are deleted, one by one, and a folder only when nothing is left in it.

use std::path::{Path, PathBuf};

use crate::storage::Storage;
use crate::{downloads, options};

pub struct Places {
    /// Chats, their list, pictures and copies for undoing.
    pub saved: PathBuf,
    /// The settings of the model, beside the program.
    pub model_settings: PathBuf,
    /// Notes about the models that Auto tune loaded.
    pub downloads: PathBuf,
    /// Folders that Auto tune suggests for a model.
    pub model_folders: Vec<PathBuf>,
}

impl Places {
    pub fn here() -> Result<Self, String> {
        let unknown = || "Windows didn't return the location of this user's files.".to_owned();
        Ok(Self {
            saved: Storage::default_folder().ok_or_else(unknown)?,
            model_settings: options::place()?,
            downloads: downloads::notes().ok_or_else(unknown)?,
            model_folders: super::models::usual_folders(),
        })
    }
}

/// The files right in this folder whose name fits. A link to somewhere else is no folder of ours.
pub fn files(folder: &Path, fits: impl Fn(&str) -> bool) -> Vec<PathBuf> {
    if !folder.symlink_metadata().is_ok_and(|about| about.is_dir()) {
        return Vec::new();
    }
    let entries = std::fs::read_dir(folder).into_iter().flatten().flatten();
    let ours = entries.filter(|entry| entry.file_type().is_ok_and(|kind| kind.is_file()));
    ours.filter(|entry| entry.file_name().to_str().is_some_and(&fits)).map(|entry| entry.path()).collect()
}

/// Folders that are there and don't let anyone look inside. What lies in them stays, and the user has to hear it.
pub fn unreadable<'t>(folders: impl IntoIterator<Item = &'t Path>) -> Vec<String> {
    let there = folders.into_iter().filter(|folder| folder.symlink_metadata().is_ok_and(|about| about.is_dir()));
    there.filter_map(|folder| Some(format!("{} ({})", folder.display(), std::fs::read_dir(folder).err()?))).collect()
}

pub fn bytes(files: &[PathBuf]) -> u64 {
    files.iter().filter_map(|file| std::fs::metadata(file).ok()).map(|about| about.len()).sum()
}

/// Gives back what could not be deleted.
pub fn delete(files: &[PathBuf]) -> Vec<String> {
    let stays = |file: &PathBuf| match std::fs::remove_file(file) {
        Err(error) if error.kind() != std::io::ErrorKind::NotFound => Some(format!("{} ({error})", file.display())),
        _ => None,
    };
    files.iter().filter_map(stays).collect()
}

pub fn remove_if_empty(folder: &Path) {
    // Windows and Linux both refuse a folder that still holds something.
    let _ = std::fs::remove_file(folder.join("window.lock")).and_then(|()| std::fs::remove_dir(folder));
}

/// After deleting. Everything that still holds something stays.
pub fn tidy_up(places: &Places) {
    for name in ["chats", "pictures", "undo"] {
        let _ = std::fs::remove_dir(places.saved.join(name));
    }
    remove_if_empty(&places.saved);
    if let Some(all) = places.saved.parent() {
        let _ = std::fs::remove_dir(all);
    }
}
