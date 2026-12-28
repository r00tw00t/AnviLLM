//! "Save chat as...": a chat as a Markdown file, in a place the user picks. The chat itself is only
//! read. The system's window asks before a file is replaced.

use std::io::ErrorKind;
use std::path::{Path, PathBuf};

use slint::ComponentHandle;

use crate::app::{App, Shared};
use crate::{clock, dialogs, menus, AppWindow};

mod file_name;
mod markdown;
mod private;
#[cfg(test)]
mod tests;
mod user_text;
mod write;

use private::Private;

/// What is in the file is settled before the window opens, so a reply that goes on, or another
/// chat, changes nothing.
pub fn choose(ui: &AppWindow, app: &Shared, chat: usize) {
    let made = app.borrow().chat_as_markdown(chat);
    let (name, text) = match made {
        Ok(made) => made,
        Err(reason) => return menus::say(ui, app, &reason),
    };
    let file = dialogs::save_as(ui, app, &name);
    let (weak, app) = (ui.as_weak(), app.clone());
    let _ = slint::spawn_local(async move {
        let file = file.await;
        let Some(ui) = weak.upgrade() else {
            return;
        };
        if let Some(file) = file {
            menus::say(&ui, &app, &save(&file, &text));
        }
        ui.invoke_focus_input();
    });
}

/// Returns what the user is told.
fn save(file: &Path, text: &str) -> String {
    let name = file.file_name().unwrap_or(file.as_os_str()).to_string_lossy();
    match write::whole(file, text.as_bytes()) {
        Ok(()) => format!("Saved the chat as {name}"),
        Err(error) => match error.kind() {
            ErrorKind::PermissionDenied => format!("The chat was not saved: {name} can't be written to that folder. Try another one"),
            ErrorKind::StorageFull => "The chat was not saved: the disk is full".to_owned(),
            ErrorKind::NotFound => "The chat was not saved: the folder is no longer there".to_owned(),
            _ => format!("The chat was not saved: {error}"),
        },
    }
}

impl App {
    /// A name for the file, and what goes in it.
    fn chat_as_markdown(&self, index: usize) -> Result<(String, String), String> {
        const EMPTY: &str = "There is nothing to save in this chat yet";
        let chat = self.chats.get(index).ok_or(EMPTY)?;
        let read;
        // Other chats than the one on screen are only on the disk.
        let messages = match (&self.storage, chat.loaded) {
            (Some(storage), false) => {
                read = storage.load_chat(&chat.id).map_err(|error| format!("This chat could not be read: {error}"))?;
                &read
            }
            _ => &chat.messages,
        };
        if messages.is_empty() {
            return Err(EMPTY.to_owned());
        }
        let private = Private::new(home(), self.folder_of(index));
        let text = markdown::chat(&chat.title, &clock::day(clock::now()), messages, &private);
        Ok((file_name::suggested(&chat.title), text))
    }
}

fn home() -> Option<PathBuf> {
    std::env::home_dir()
}
