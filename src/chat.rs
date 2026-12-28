//! One chat, as the window knows it.

use crate::context::Counted;
use crate::storage::new_id;
use crate::transcript::Message;

/// The title until the first question.
pub const NEW_CHAT: &str = "New chat";

pub struct Chat {
    /// Name of its file.
    pub id: String,
    pub title: String,
    pub project: Option<usize>,
    /// Empty while the chat is only on the disk.
    pub messages: Vec<Message>,
    pub loaded: bool,
    /// The last try to save it failed, so the messages are only in memory.
    pub unsaved: bool,
    /// The model's count after the last answer.
    pub context: Option<Counted>,
    /// The service that has got everything in this chat. `None` once something was only said to
    /// a model on this computer.
    pub shared: Option<String>,
    /// A random name for cloud services, made when one is used.
    pub conversation: Option<String>,
}

impl Chat {
    pub fn new(project: Option<usize>) -> Self {
        let title = NEW_CHAT.to_owned();
        Self { id: new_id(), title, project, messages: Vec::new(), loaded: true, unsaved: false, context: None, shared: None, conversation: None }
    }

    /// Nothing was written in it yet.
    pub fn is_new(&self) -> bool {
        self.loaded && self.messages.is_empty()
    }
}
