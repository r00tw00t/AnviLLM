//! Moves the app's chats and projects to and from the files.

use super::{new_id, ChatLine, List, SavedProject, Storage};
use crate::app::{App, Chat};
use crate::cloud::Chosen;
use crate::fonts::{self, Font};
use crate::projects::Project;
use crate::tools::{self, Limit};
use crate::transcript::Message;
use crate::undoing;
use crate::welcome;
use crate::zoom::TextSize;

impl App {
    /// Take over what was saved. Chats are read when they are opened.
    pub fn restore(&mut self, list: List) {
        self.effort = list.effort;
        self.notify.on = list.notifications.unwrap_or(true);
        self.room_early = list.room_early.unwrap_or(true);
        self.page_check.on = list.check_pages;
        self.tool_limit = list.tool_limit.and_then(|name| Limit::named(&name)).unwrap_or_default();
        self.forge.on = list.forge.unwrap_or(true);
        self.brain.show_paths(list.brain_paths.unwrap_or(true));
        self.text_size = list.text_size.and_then(|name| TextSize::named(&name)).unwrap_or_default();
        fonts::pick(list.font.and_then(|name| Font::named(&name)));
        self.tune.hidden = list.tune_hidden;
        self.tips_off = list.tips_off;
        self.notes.on = list.notes;
        if let Some(folder) = list.notes_folder {
            self.notes.folder = folder;
        }
        self.chats = list
            .chats
            .into_iter()
            .map(|line| Chat {
                project: line
                    .project
                    .and_then(|id| list.projects.iter().position(|project| project.id == id)),
                id: line.id,
                title: line.title,
                messages: Vec::new(),
                loaded: false,
                unsaved: false,
                context: None,
                shared: line.shared,
                conversation: None,
            })
            .collect();
        self.projects = list
            .projects
            .into_iter()
            .map(|saved| Project {
                id: saved.id,
                name: saved.name,
                open: saved.open,
                folder: saved.folder,
                instructions: saved.instructions,
            })
            .collect();
        // Every start begins with a clean slate. It is only saved once something is written in it.
        self.chats.insert(0, Chat::new(None));
        self.cloud.services = list.cloud;
        self.renew_welcome_title();
    }

    /// Read a chat before it is shown, and let go of the others. One that could not be saved stays
    /// in memory until it is.
    pub fn load_chat(&mut self, index: usize) {
        if self.storage.is_none() {
            return;
        }
        for at in (0..self.chats.len()).filter(|at| *at != index) {
            if self.chats[at].unsaved {
                self.save_messages(at);
            }
            let chat = &mut self.chats[at];
            if chat.loaded && !chat.unsaved && !chat.messages.is_empty() {
                chat.messages = Vec::new();
                chat.loaded = false;
            }
        }
        let Some(storage) = &self.storage else {
            return;
        };
        let chat = &mut self.chats[index];
        if chat.loaded {
            return;
        }
        chat.loaded = true;
        match storage.load_chat(&chat.id) {
            Ok(messages) => {
                chat.messages = messages;
                if !self.model.simulated() {
                    welcome::renew(&mut chat.messages);
                }
            }
            Err(error) => {
                // What is written here goes to a new file, so the old one is never overwritten.
                chat.id = new_id();
                chat.messages = vec![Message {
                    text: format!("This chat could not be read: {error}"),
                    ..Message::default()
                }];
            }
        }
    }

    /// Save the chat on screen and its line in the list.
    pub fn save_chat(&mut self) {
        if self.storage.is_none() || self.chats[self.current].messages.is_empty() {
            return;
        }
        self.save_messages(self.current);
        self.save_list();
    }

    fn save_messages(&mut self, at: usize) {
        let chat = &self.chats[at];
        let Some(storage) = &self.storage else {
            return;
        };
        let result = storage.save_chat(self.line(chat), &chat.messages);
        self.chats[at].unsaved = result.is_err();
        self.note_problem(result);
    }

    /// Between rounds of tools, when more will follow. The list has not changed since the question,
    /// and the end of the answer saves everything once more and says how that went.
    pub fn save_chat_later(&mut self) {
        let chat = &self.chats[self.current];
        let (Some(storage), false) = (&self.storage, chat.messages.is_empty()) else {
            return;
        };
        if let Err(error) = storage.save_chat_later(self.line(chat), &chat.messages) {
            self.save_problem = Some(format!("Not saved: {error}"));
        }
    }

    pub fn save_list(&mut self) {
        let Some(storage) = &self.storage else {
            return;
        };
        let written = self.chats.iter().filter(|chat| !chat.is_new());
        let list = List {
            version: 0,
            effort: self.effort,
            notifications: Some(self.notify.on),
            open_results: Some(tools::opening().name().to_owned()),
            room_early: Some(self.room_early),
            check_pages: self.page_check.on,
            tool_limit: Some(self.tool_limit.name()),
            skills: self.skills.saved.clone(),
            forge: Some(self.forge.on),
            brain_paths: Some(self.brain.has_paths()),
            text_size: Some(self.text_size.name().to_owned()),
            font: Some(fonts::picked().name.to_owned()),
            tune_hidden: self.tune.hidden,
            tips_off: self.tips_off,
            notes: self.notes.on,
            notes_folder: Some(self.notes.folder.clone()),
            cloud: self.cloud.services.clone(),
            chosen: self.cloud.active.and_then(|at| self.cloud.services.get(at)).map(Chosen::new),
            projects: self
                .projects
                .iter()
                .map(|project| SavedProject {
                    id: project.id.clone(),
                    name: project.name.clone(),
                    open: project.open,
                    folder: project.folder.clone(),
                    instructions: project.instructions.clone(),
                })
                .collect(),
            chats: written.map(|chat| self.line(chat)).collect(),
        };
        let result = storage.save_list(list);
        self.note_problem(result);
    }

    /// Remove a chat for good, also from the disk.
    pub fn delete_chat(&mut self, index: usize) {
        let chat = self.chats.remove(index);
        if self.chats.is_empty() {
            self.chats.push(Chat::new(None));
        }
        let deleted = self.storage.as_ref().map_or(Ok(()), |storage| storage.delete_chat(&chat.id));
        self.save_list();
        // Said last, because a list that was saved takes older words away.
        if let Err(error) = deleted {
            self.save_problem = Some(format!("A chat was not deleted and comes back at the next start: {error}"));
        }
    }

    fn line(&self, chat: &Chat) -> ChatLine {
        ChatLine {
            id: chat.id.clone(),
            title: chat.title.clone(),
            project: chat.project.map(|project| self.projects[project].id.clone()),
            shared: chat.shared.clone(),
        }
    }

    /// Shown in the status line until saving works again. That the list could be saved says
    /// nothing about a chat that could not.
    fn note_problem(&mut self, result: std::io::Result<()>) {
        match result {
            Err(error) => self.save_problem = Some(format!("Not saved: {error}")),
            Ok(()) if self.chats.iter().any(|chat| chat.unsaved) => {}
            Ok(()) => self.save_problem = None,
        }
    }
}

/// The files, and what was saved in them.
type Opened = std::io::Result<(Storage, Option<List>)>;

/// Take over what is in the files. Without them the window still works.
pub fn start(app: &mut App, opened: Opened) {
    match opened {
        Ok((storage, list)) => {
            undoing::start(&storage);
            app.storage = Some(storage);
            match list {
                Some(list) => app.restore(list),
                // The welcome is a chat like any other from now on.
                None => app.save_chat(),
            }
        }
        Err(error) => app.save_problem = Some(format!("Nothing is saved: {error}")),
    }
}
