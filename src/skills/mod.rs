//! Skills: instructions for one kind of work, which the model reads only when the work needs them.
//!
//! A skill is a folder with a file `SKILL.md`, in the common format of agentskills.io: a name and a
//! line about when to use it, then the instructions. The model hears the names and those lines, in
//! the description of one tool, and reads the rest with that tool. Without a skill that is switched
//! on there is no such tool, and the model is sent exactly what it was sent before.
//!
//! A skill is only text. Nothing in it is run by this, and it changes nothing about what tools ask.
//!
//! `find.rs` looks through the folder, `front.rs` reads the head of a `SKILL.md`, `read.rs` its text and
//! the files beside it, and `offer.rs` tells the model. `example.rs` is the one that comes along. What
//! the window shows is in `src/settings/skills.rs`, `src/menus/skills.rs` and `ui/settings/skills.slint`.

mod example;
mod find;
mod front;
mod offer;
mod read;
#[cfg(test)]
mod tests;

use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use crate::files::File;

pub use find::Skill;
pub use offer::{job, letters};

/// Beside the list of chats.
const FOLDER: &str = "skills";

/// What is kept in the list of chats and settings.
#[derive(Clone, Default, PartialEq, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Saved {
    pub on: bool,
    /// Folders of the skills that are switched on. A new one is not, because it can come from anywhere.
    pub used: Vec<String>,
}

impl Saved {
    pub fn is_nothing(&self) -> bool {
        *self == Self::default()
    }
}

#[derive(Default)]
pub struct Skills {
    pub saved: Saved,
    pub found: Vec<Skill>,
    /// `None` when nothing is saved, as in tests.
    pub folder: Option<PathBuf>,
    pub problem: String,
}

impl Skills {
    /// Before the model is loaded, because it reads the list of its tools then. `beside`: the folder of
    /// the chats.
    pub fn open(beside: Option<PathBuf>, saved: Saved) -> Self {
        let mut skills = Self { saved, folder: beside.map(|folder| folder.join(FOLDER)), ..Self::default() };
        if skills.saved.on {
            skills.look();
        }
        skills
    }

    /// Reads what is in the folder now.
    pub fn look(&mut self) {
        (self.found, self.problem) = match &self.folder {
            Some(folder) => find::all(folder),
            None => Default::default(),
        };
        self.publish();
    }

    pub fn switch(&mut self) {
        self.saved.on = !self.saved.on;
        if self.saved.on {
            let made = self.folder.as_deref().map_or(Ok(()), example::put_into_new);
            self.look();
            if let Err(error) = made {
                self.problem = format!("The skills folder could not be created: {error}");
            }
        } else {
            self.publish();
        }
    }

    pub fn switch_one(&mut self, at: usize) {
        let Some(skill) = self.found.get(at) else { return };
        match self.saved.used.iter().position(|used| *used == skill.folder) {
            Some(place) => drop(self.saved.used.remove(place)),
            None => self.saved.used.push(skill.folder.clone()),
        }
        self.publish();
    }

    pub fn is_used(&self, skill: &Skill) -> bool {
        self.saved.used.contains(&skill.folder)
    }

    /// Those the model hears about, and the user can pick.
    pub fn used(&self) -> impl Iterator<Item = &Skill> {
        self.found.iter().filter(|skill| self.saved.on && skill.problem.is_empty() && self.is_used(skill))
    }

    fn publish(&self) {
        offer::publish(self.used());
    }

    /// The whole text of a skill, for a message of the user, who has picked it.
    pub fn for_message(&self, name: &str) -> Option<Result<File, String>> {
        let skill = self.used().find(|skill| skill.name == name)?;
        Some(read::instructions(&skill.path).map(|text| File::from_skill(&skill.name, &text)))
    }
}
