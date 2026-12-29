//! Looks which skills are in the folder, and says in words what is wrong with one.

use std::collections::HashSet;
use std::path::{Path, PathBuf};

use super::front;
use super::read::{self, FILE};

/// As in the format's description.
const LONGEST_NAME: usize = 64;
const LONGEST_DESCRIPTION: usize = 1024;
/// More than anyone reads through in the settings.
const MOST: usize = 100;

#[derive(Clone, Default, PartialEq, Debug)]
pub struct Skill {
    /// Name of its folder.
    pub folder: String,
    /// What the model calls it.
    pub name: String,
    pub description: String,
    pub path: PathBuf,
    /// Why it can't be used, or nothing.
    pub problem: String,
}

/// By name, and what is wrong with the folder as a whole.
pub fn all(folder: &Path) -> (Vec<Skill>, String) {
    let entries = match std::fs::read_dir(folder) {
        Ok(entries) => entries,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Default::default(),
        Err(error) => return (Vec::new(), format!("The folder can't be read: {error}")),
    };
    let mut names: Vec<_> = entries.flatten().filter_map(|entry| Some((entry.file_name().into_string().ok()?, entry.path()))).collect();
    names.retain(|(name, path)| !name.starts_with('.') && can_show(name, path));
    names.sort();
    let too_many = names.len() > MOST;
    names.truncate(MOST);
    let mut taken = HashSet::new();
    let mut skills: Vec<_> = names.into_iter().filter_map(|(name, path)| one(name, path)).collect();
    for skill in skills.iter_mut().filter(|skill| skill.problem.is_empty()) {
        if !taken.insert(skill.name.clone()) {
            skill.problem = format!("Another skill is also called {}.", skill.name);
        }
    }
    let problem = if too_many { format!("Only the first {MOST} are shown.") } else { String::new() };
    (skills, problem)
}

/// Whether this entry can make a line in the settings at all.
fn can_show(name: &str, path: &Path) -> bool {
    let Ok(kind) = path.symlink_metadata().map(|about| about.file_type()) else { return false };
    kind.is_symlink() || kind.is_dir() || packed(name)
}

fn packed(name: &str) -> bool {
    [".zip", ".skill"].iter().any(|ending| name.to_lowercase().ends_with(ending))
}

/// `None` for something that was never meant to be a skill.
fn one(folder: String, path: PathBuf) -> Option<Skill> {
    let kind = path.symlink_metadata().ok()?.file_type();
    let skill = Skill { name: folder.clone(), folder, path, ..Skill::default() };
    let wrong = |problem: &str| Some(Skill { problem: problem.to_owned(), ..skill.clone() });
    if kind.is_symlink() {
        return wrong("This is a link to another location. Copy the folder itself here.");
    }
    if !kind.is_dir() {
        return if packed(&skill.folder) { wrong("Unpack it first. A skill is a folder.") } else { None };
    }
    let text = match read::whole(&skill.path, FILE) {
        Ok(text) => text,
        Err(_) if !skill.path.join(FILE).exists() => return wrong(&missing(&skill.path)),
        Err(problem) => return wrong(&problem),
    };
    let Some((front, body)) = front::split(&text) else {
        return wrong("SKILL.md must start with its name and description between two lines of ---.");
    };
    if front.description.is_empty() {
        return wrong("SKILL.md has no description, so the model can't know when to use it.");
    }
    if body.is_empty() {
        return wrong("SKILL.md has no instructions below its description.");
    }
    // Some give it a title in place of a name. The folder's name does then, if that is one.
    let name = [front.name, skill.folder.to_lowercase()].into_iter().find(|name| is_name(name));
    let Some(name) = name else {
        return wrong("Its name may only contain lowercase letters from a to z, numbers and single hyphens, such as my-skill.");
    };
    let description = front.description.chars().take(LONGEST_DESCRIPTION).collect();
    Some(Skill { name, description, ..skill })
}

fn is_name(name: &str) -> bool {
    let fits = |part: &str| !part.is_empty() && part.bytes().all(|sign| sign.is_ascii_lowercase() || sign.is_ascii_digit());
    name.len() <= LONGEST_NAME && name.split('-').all(fits)
}

/// Unpacking often puts a folder into a folder.
fn missing(path: &Path) -> String {
    let inside = std::fs::read_dir(path).into_iter().flatten().flatten();
    let deeper = inside.filter(|entry| entry.path().join(FILE).is_file()).find_map(|entry| entry.file_name().into_string().ok());
    match deeper {
        Some(name) => format!("The skill is one folder deeper. Move {name} out of this folder."),
        None => format!("There is no {FILE} in it."),
    }
}
