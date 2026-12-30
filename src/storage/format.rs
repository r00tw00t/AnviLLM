//! What is written to disk. These types only follow the app's own ones where they are turned
//! into each other, so the app can change without breaking saved chats.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use super::is_picture;
use crate::cloud::{Chosen, Service};
use crate::effort::Effort;
use crate::files::File;
use crate::page_check::{self, Check};
use crate::pictures;
use crate::skills;
use crate::tidy::Hidden;
use crate::tools::{Activity, Broken, Call, Line, State, Undo};
use crate::transcript::Message;
use crate::undoing::Told;

/// Raise it when older versions of the window could no longer read the files.
pub const VERSION: u32 = 1;

/// Projects, the order of the chats, and settings.
#[derive(Default, Serialize, Deserialize)]
pub struct List {
    pub version: u32,
    /// Not there until the user has chosen.
    #[serde(default, skip_serializing_if = "Effort::is_usual")]
    pub effort: Effort,
    /// `/rag` is on, and a folder of the user's choice.
    #[serde(default)]
    pub notes: bool,
    #[serde(default)]
    pub notes_folder: Option<PathBuf>,
    /// `None` until the user has chosen.
    #[serde(default)]
    pub notifications: Option<bool>,
    /// Whether the model may open what it has made, by its name in the settings.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub open_results: Option<String>,
    /// Pages of the model are opened in a hidden browser.
    #[serde(default, skip_serializing_if = "is_false")]
    pub check_pages: bool,
    /// Room is made early in long jobs. Missing in older files, where it is on.
    #[serde(default)]
    pub room_early: Option<bool>,
    /// Rounds of tools before the model pauses, by its name in the settings. An unknown one counts as none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tool_limit: Option<String>,
    #[serde(default, skip_serializing_if = "skills::Saved::is_nothing")]
    pub skills: skills::Saved,
    #[serde(default)]
    pub forge: Option<bool>,
    /// Neural paths in the brain. Missing in older files, where they are on.
    #[serde(default)]
    pub brain_paths: Option<bool>,
    /// By their names in the settings. An unknown one counts as none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text_size: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub font: Option<String>,
    /// Auto tune has no button in the sidebar.
    #[serde(default, skip_serializing_if = "is_false")]
    pub tune_hidden: bool,
    /// Buttons don't explain themselves.
    #[serde(default, skip_serializing_if = "is_false")]
    pub tips_off: bool,
    /// Models of cloud services, without their keys.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub cloud: Vec<Service>,
    /// The one of them that was in use. `None` for the model on this computer.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub chosen: Option<Chosen>,
    #[serde(default)]
    pub projects: Vec<SavedProject>,
    #[serde(default)]
    pub chats: Vec<ChatLine>,
}

#[derive(Clone, Serialize, Deserialize)]
pub struct SavedProject {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub open: bool,
    pub folder: Option<PathBuf>,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub instructions: String,
}

#[derive(Clone, Serialize, Deserialize)]
pub struct ChatLine {
    pub id: String,
    pub title: String,
    pub project: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shared: Option<String>,
}

/// One chat in a file of its own. It repeats its line of the list, so the list can be made
/// again from the chats.
#[derive(Serialize, Deserialize)]
pub struct SavedChat {
    pub version: u32,
    #[serde(flatten)]
    pub line: ChatLine,
    pub messages: Vec<SavedMessage>,
}

#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
pub struct SavedMessage {
    from_user: bool,
    #[serde(skip_serializing_if = "String::is_empty")]
    thinking: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    thought_ms: Option<u32>,
    text: String,
    /// Names of files in the folder `pictures`.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pictures: Vec<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    files: Vec<File>,
    #[serde(skip_serializing_if = "String::is_empty")]
    source: String,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    tools: Vec<SavedCall>,
    #[serde(skip_serializing_if = "Option::is_none")]
    check: Option<Check>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    undone: Vec<Told>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    programs: Vec<String>,
    #[serde(skip_serializing_if = "String::is_empty")]
    note: String,
    #[serde(skip_serializing_if = "is_false")]
    paused: bool,
    #[serde(skip_serializing_if = "is_false")]
    cloud: bool,
    #[serde(skip_serializing_if = "is_false")]
    results_hidden: bool,
    #[serde(skip_serializing_if = "is_false")]
    thoughts_hidden: bool,
    #[serde(skip_serializing_if = "String::is_empty")]
    tidied: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    time: Option<i64>,
}

#[derive(Serialize, Deserialize)]
struct SavedCall {
    /// `None` for a call that could not be read; `result` says why.
    tool: Option<String>,
    arguments: Vec<(String, String)>,
    state: State,
    result: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    changes: Vec<Line>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    undo: Option<Undo>,
    #[serde(default, skip_serializing_if = "is_false")]
    undo_copy_failed: bool,
}

fn is_false(value: &bool) -> bool {
    !value
}

impl From<&Message> for SavedMessage {
    fn from(message: &Message) -> Self {
        Self {
            from_user: message.from_user,
            cloud: message.cloud,
            thinking: message.thinking.clone(),
            thought_ms: message.thought_ms,
            text: message.text.clone(),
            pictures: message.pictures.iter().map(|picture| picture.name.clone()).collect(),
            files: message.files.clone(),
            source: message.source.clone(),
            tools: message.tools.iter().map(SavedCall::from).collect(),
            check: message.check.clone(),
            undone: message.undone.clone(),
            programs: message.programs.clone(),
            note: message.note.clone(),
            paused: message.paused,
            results_hidden: message.hidden.results,
            thoughts_hidden: message.hidden.thoughts,
            tidied: message.tidied.clone(),
            time: message.time,
        }
    }
}

impl SavedChat {
    /// What the user and the model wrote, without thoughts and tools.
    pub fn text(&self) -> String {
        let parts = self.messages.iter().flat_map(|message| {
            message.files.iter().map(|file| if file.pasted { file.text.as_str() } else { file.name.as_str() }).chain([message.text.as_str()])
        });
        parts.collect::<Vec<_>>().join("\n")
    }

    pub fn picture_names(&self) -> impl Iterator<Item = &str> {
        let names = self.messages.iter().flat_map(|message| &message.pictures);
        names.map(String::as_str).filter(|name| is_picture(name))
    }
}

impl SavedChat {
    pub fn copies(&self) -> impl Iterator<Item = &str> {
        let calls = self.messages.iter().flat_map(|message| &message.tools);
        calls.filter_map(|call| Some(call.undo.as_ref()?.copy.as_str()))
    }
}

impl SavedMessage {
    pub fn into_message(self, folder: &Path) -> Message {
        let saved = self;
        let names = saved.pictures.into_iter().filter(|name| is_picture(name));
        Message {
            pictures: names.map(|name| pictures::load(folder, name)).collect(),
            files: saved.files,
            from_user: saved.from_user,
            // Before 0.22.2 only the line below the answer said it.
            cloud: saved.cloud || saved.note.contains(" in the cloud"),
            thinking: saved.thinking,
            thought_ms: saved.thought_ms,
            text: saved.text,
            source: saved.source,
            tools: saved.tools.into_iter().map(Activity::from).collect(),
            check: saved.check.map(page_check::ended),
            undone: saved.undone,
            programs: saved.programs,
            draft: None,
            note: saved.note,
            paused: saved.paused,
            hidden: Hidden { results: saved.results_hidden, thoughts: saved.thoughts_hidden },
            tidied: saved.tidied,
            time: saved.time,
        }
    }
}

impl From<&Activity> for SavedCall {
    fn from(activity: &Activity) -> Self {
        let call = activity.call.as_ref().ok();
        Self {
            tool: call.map(|call| call.tool.name.to_owned()),
            arguments: call.map(|call| call.arguments.clone()).unwrap_or_default(),
            state: activity.state,
            result: activity.result.clone(),
            changes: activity.changes.clone(),
            undo: activity.undo.clone(),
            undo_copy_failed: activity.undo_copy_failed,
        }
    }
}

impl From<SavedCall> for Activity {
    fn from(saved: SavedCall) -> Self {
        let call = saved.tool.and_then(|name| Call::known(&name, saved.arguments));
        let mut activity = Self::new(call.ok_or_else(|| Broken(saved.result.clone())));
        // The window was closed before this one ended, and nothing goes on by itself.
        activity.state = if saved.state.ended() { saved.state } else { State::Stopped };
        activity.result = saved.result;
        activity.changes = saved.changes;
        activity.undo = saved.undo;
        activity.undo_copy_failed = saved.undo_copy_failed;
        activity
    }
}
