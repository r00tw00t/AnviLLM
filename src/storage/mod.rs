//! Keeps chats and projects between starts, in files of the window's own.
//!
//! `list.json` has the projects, the order of the chats and the settings. Every chat has its
//! own file in `chats`, which is read when the chat is opened, so many old chats cost neither
//! time at the start nor memory.

use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

mod format;
mod keep;
mod late;

pub use keep::start;
pub use format::{ChatLine, List, SavedProject};
use format::{SavedChat, VERSION};

use crate::{pictures, tools};
use crate::transcript::Message;

#[derive(serde::Deserialize)]
struct Version {
    version: u32,
}

#[derive(Clone)]
pub struct Storage {
    folder: PathBuf,
    late: late::Late,
}

impl Storage {
    /// The user's own folder for data that stays on this computer.
    pub fn default_folder() -> Option<PathBuf> {
        if let Some(folder) = std::env::var_os("ANVILLM_WINDOW_DATA") {
            return Some(folder.into());
        }
        let base = if cfg!(windows) {
            PathBuf::from(std::env::var_os("LOCALAPPDATA")?)
        } else {
            PathBuf::from(std::env::var_os("HOME")?).join(".local/share")
        };
        // On trial beside the daily version, whose chats it must not touch.
        let name = if cfg!(feature = "strata") { "window-strata" } else { "window" };
        Some(base.join("AnviLLM").join(name))
    }

    /// Also says what was saved, or `None` at the very first start.
    pub fn open(folder: PathBuf) -> io::Result<(Self, Option<List>)> {
        std::fs::create_dir_all(folder.join("chats"))?;
        let storage = Self { folder, late: Default::default() };
        let list = storage.list()?;
        Ok((storage, list))
    }

    fn list(&self) -> io::Result<Option<List>> {
        let file = self.folder.join("list.json");
        // Asked first, because a newer list may be nothing that this version can read.
        if read::<Version>(&file).is_ok_and(|saved| saved.version > VERSION) {
            return Err(io::Error::other("the chats were saved by a newer version"));
        }
        let (found, mut list) = match read::<List>(&file) {
            Ok(list) => (true, list),
            Err(error) if error.kind() == io::ErrorKind::NotFound => (false, List::default()),
            Err(error) if error.kind() == io::ErrorKind::InvalidData => {
                std::fs::rename(&file, self.folder.join("list.broken.json"))?;
                (true, List::default())
            }
            Err(error) => return Err(error),
        };
        self.find_lost_chats(&mut list);
        Ok((found || !list.chats.is_empty()).then_some(list))
    }

    /// Chats with a file but no line, after a damaged list or two windows at once. They go
    /// first, where they are seen.
    fn find_lost_chats(&self, list: &mut List) {
        let Ok(files) = std::fs::read_dir(self.folder.join("chats")) else {
            return;
        };
        let names = files.flatten().map(|file| file.path());
        let ids = names.filter(|path| path.extension().is_some_and(|ending| ending == "json"));
        let mut lost: Vec<ChatLine> = ids
            .filter_map(|path| path.file_stem()?.to_str().map(str::to_owned))
            .filter(|id| is_id(id) && !list.chats.iter().any(|chat| chat.id == *id))
            .filter_map(|id| Some(ChatLine { id: id.clone(), ..self.read_chat(&id).ok()?.line }))
            .collect();
        // Ids begin with the time, so the newest comes first.
        lost.sort_by(|a, b| b.id.cmp(&a.id));
        list.chats.splice(0..0, lost);
        list.chats.retain(|chat| is_id(&chat.id));
    }

    pub fn save_list(&self, mut list: List) -> io::Result<()> {
        list.version = VERSION;
        write(&self.folder.join("list.json"), &list)
    }

    pub fn chat_file(&self, id: &str) -> PathBuf {
        self.folder.join("chats").join(format!("{id}.json"))
    }

    fn read_chat(&self, id: &str) -> io::Result<SavedChat> {
        let _ = self.late.wait();
        let chat = read::<SavedChat>(&self.chat_file(id))?;
        if chat.version > VERSION {
            return Err(io::Error::other("it was saved by a newer version"));
        }
        Ok(chat)
    }

    pub fn chat_files(&self) -> Vec<PathBuf> {
        let files = std::fs::read_dir(self.folder.join("chats"));
        let paths = files.into_iter().flatten().flatten().map(|file| file.path());
        paths.filter(|path| path.extension().is_some_and(|ending| ending == "json")).collect()
    }

    pub fn title_and_text(&self, file: &Path) -> Option<(String, String)> {
        let chat = self.read_chat(file.file_stem()?.to_str().filter(|id| is_id(id))?).ok()?;
        Some((chat.line.title.clone(), chat.text()))
    }

    /// Id and text of every chat, in small letters. Chats that can't be read are left out.
    pub fn texts(&self) -> Vec<(String, String)> {
        let files = self.chat_files();
        let ids = files.iter().filter_map(|path| path.file_stem()?.to_str());
        let chats = ids.filter(|id| is_id(id)).filter_map(|id| self.read_chat(id).ok());
        chats.map(|chat| (chat.line.id.clone(), chat.text().to_lowercase())).collect()
    }

    pub fn load_chat(&self, id: &str) -> io::Result<Vec<Message>> {
        Ok(self.read_chat(id)?.messages.into_iter().map(|saved| saved.into_message(&self.pictures())).collect())
    }

    pub fn save_chat(&self, line: ChatLine, messages: &[Message]) -> io::Result<()> {
        let messages = messages.iter().map(Into::into).collect();
        let file = self.chat_file(&line.id);
        // This one is newer, so only its own result counts.
        let _ = self.late.wait();
        write(&file, &SavedChat { version: VERSION, line, messages })
    }

    /// The same without waiting for the disk. An error is the one of the save before.
    pub fn save_chat_later(&self, line: ChatLine, messages: &[Message]) -> io::Result<()> {
        let messages = messages.iter().map(Into::into).collect();
        let file = self.chat_file(&line.id);
        self.late.start(file, SavedChat { version: VERSION, line, messages })
    }

    pub fn pictures(&self) -> PathBuf {
        self.folder.join("pictures")
    }

    /// Old versions of files that the model has changed.
    pub fn copies(&self) -> PathBuf {
        self.folder.join("undo")
    }

    /// The chat's own file goes first. When it has to stay, its pictures and copies stay with it.
    pub fn delete_chat(&self, id: &str) -> io::Result<()> {
        let _ = self.late.wait();
        let chat = self.read_chat(id);
        match std::fs::remove_file(self.chat_file(id)) {
            Err(error) if error.kind() != io::ErrorKind::NotFound => return Err(error),
            _ => {}
        }
        if let Ok(chat) = chat {
            for name in chat.picture_names() {
                pictures::delete(&self.pictures(), name);
            }
            for copy in chat.copies() {
                tools::forget_copy(&self.copies(), copy);
            }
        }
        Ok(())
    }
}

/// A new name for a chat or project: the time, and a number in case two are made at once.
pub fn new_id() -> String {
    static COUNT: AtomicU32 = AtomicU32::new(0);
    let time = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_millis();
    format!("{time:012x}{:04x}", COUNT.fetch_add(1, Ordering::Relaxed) & 0xffff)
}

/// Like an id, with the ending of a picture.
fn is_picture(name: &str) -> bool {
    let parts = name.split_once('.');
    parts.is_some_and(|(id, ending)| is_id(id) && ["png", "jpg"].contains(&ending))
}

/// Ids become file names, so a changed list must not lead anywhere else.
fn is_id(id: &str) -> bool {
    !id.is_empty() && id.len() <= 32 && id.bytes().all(|letter| letter.is_ascii_alphanumeric())
}

fn read<T: serde::de::DeserializeOwned>(file: &Path) -> io::Result<T> {
    let bytes = std::fs::read(file)?;
    serde_json::from_slice(&bytes)
        .map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error))
}

/// Write beside the old file and swap them, so a crash never leaves half a file.
fn write(file: &Path, value: &impl serde::Serialize) -> io::Result<()> {
    let bytes = serde_json::to_vec(value).map_err(io::Error::other)?;
    let new = file.with_extension("new");
    let mut out = std::fs::File::create(&new)?;
    out.write_all(&bytes)?;
    out.sync_all()?;
    drop(out);
    std::fs::rename(&new, file)
}

#[cfg(test)]
mod tests;
