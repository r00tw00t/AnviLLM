//! `/rag`: before a question goes to the model, pieces of the user's notes and earlier chats that
//! fit it are added to the message.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use slint::ComponentHandle;

use crate::app::{App, Shared};
use crate::files::File;
use crate::projects::own_folder;
use crate::storage::Storage;
use crate::{status, AppWindow};

mod library;
#[cfg(test)]
mod tests;

use library::Library;

const MOST_PIECES: usize = 4;

pub struct Notes {
    pub on: bool,
    pub folder: PathBuf,
    library: Arc<Mutex<Library>>,
}

impl Default for Notes {
    fn default() -> Self {
        Self { on: false, folder: own_folder("notes"), library: Arc::default() }
    }
}

impl Notes {
    /// On a thread of its own. `done` gets the number of files and chats.
    fn read(&self, storage: Option<Storage>, done: impl FnOnce(usize) + Send + 'static) {
        let (library, folder) = (self.library.clone(), self.folder.clone());
        std::thread::spawn(move || {
            if let Ok(mut library) = library.lock() {
                refresh(&mut library, &folder, storage.as_ref(), true);
                done(library.count());
            }
        });
    }
}

/// `/rag` switches the notes on and off. With a folder, they are on and come from there.
pub fn switch(ui: &AppWindow, app: &Shared, folder: Option<&str>) {
    let notice = {
        let app = &mut *app.borrow_mut();
        match folder.map(|folder| PathBuf::from(folder.trim().trim_matches('"'))) {
            Some(folder) if !folder.is_dir() => Some(format!("The folder {} was not found", folder.display())),
            Some(folder) => {
                app.notes = Notes { on: true, folder, ..Notes::default() };
                None
            }
            None => {
                app.notes.on = !app.notes.on;
                (!app.notes.on).then(|| "Notes are off".to_owned())
            }
        }
    };
    if notice.is_none() {
        read_notes(ui, app, true);
    }
    app.borrow_mut().save_list();
    app.borrow_mut().notice = notice.or(Some("Reading your notes".to_owned()));
    status::refresh(ui, app);
}

/// Have the notes ready for the first question after a start.
pub fn prepare(ui: &AppWindow, app: &Shared) {
    if app.borrow().notes.on {
        read_notes(ui, app, false);
    }
}

/// Read them, and say how many there are.
fn read_notes(ui: &AppWindow, app: &Shared, announce: bool) {
    let app = app.borrow();
    let _ = std::fs::create_dir_all(own_folder("notes"));
    let folder = app.notes.folder.clone();
    let weak = ui.as_weak();
    app.notes.read(app.storage.clone(), move |count| {
        if !announce {
            return;
        }
        let text = format!("Notes are on: {count} files and chats. Put new notes in {}", folder.display());
        let _ = weak.upgrade_in_event_loop(move |ui| ui.invoke_say(text.into()));
    });
}

/// Gives how many PDF and Word files are new or changed, and wait for a moment with `time`.
fn refresh(library: &mut Library, folder: &Path, storage: Option<&Storage>, time: bool) -> usize {
    let chats = storage.map(Storage::chat_files).unwrap_or_default();
    library.refresh(folder, &chats, time, |path| storage?.title_and_text(path))
}

impl App {
    /// What the notes say about a question, as one file for the model.
    pub fn look_in_notes(&self, question: &str) -> Option<File> {
        // Notes and other chats are the user's own, and never go to a cloud service by themselves.
        if !self.notes.on || self.model.cloud().is_some() {
            return None;
        }
        // While they are read for the first time, the message doesn't wait for them.
        let mut library = self.notes.library.try_lock().ok()?;
        let left = refresh(&mut library, &self.notes.folder, self.storage.as_ref(), false);
        let current = self.storage.as_ref().map(|storage| storage.chat_file(&self.chats[self.current].id));
        let found = library.find(question, current.as_deref(), MOST_PIECES);
        drop(library);
        if left > 0 {
            // Ready for the next question.
            self.notes.read(self.storage.clone(), |_| {});
        }
        File::from_notes(found.into_iter().map(|piece| (piece.place, piece.text)).collect())
    }
}
