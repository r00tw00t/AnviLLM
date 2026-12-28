//! Picking a skill for a message: `/skill` opens a menu with those that are switched on, and `/` with the
//! name of one works too. It lies above the message box like an added file, and goes with the message.

use super::actions::{self, Action};
use super::{close, entry, Entry};
use crate::app::{App, Shared};
use crate::attaching::{self, Item};
use crate::AppWindow;

const COMMAND: &str = "/skill";

/// All that are switched on.
pub(super) fn entries(app: &App) -> Vec<Entry> {
    let skill = |(at, skill): (usize, &crate::skills::Skill)| Entry {
        hint: skill.description.clone().into(),
        ..entry(&skill.name, "", Action::Skill(at))
    };
    app.skills.used().enumerate().map(skill).collect()
}

/// Behind the commands that fit what is typed. Single skills only come once there is a letter, so that
/// they don't make the list of commands long.
pub(super) fn matching(app: &App, typed: &str) -> Vec<Entry> {
    let typed = typed.to_lowercase();
    let mut all = entries(app);
    if all.is_empty() {
        return all;
    }
    for entry in &mut all {
        entry.text.insert(0, '/');
    }
    all.retain(|entry| typed.len() > 1 && entry.text.starts_with(&typed));
    if COMMAND.starts_with(&typed) {
        all.insert(0, entry(COMMAND, "Choose a skill for the next message", Action::Skills));
    }
    all
}

/// Puts the skill above the message box. Returns false when it is not there, and says why.
pub(super) fn pick(ui: &AppWindow, app: &Shared, at: usize) -> bool {
    let file = {
        let app = app.borrow();
        let name = app.skills.used().nth(at).map(|skill| skill.name.clone());
        name.and_then(|name| app.skills.for_message(&name))
    };
    let problem = match file {
        Some(Ok(file)) => match attaching::add_ready(ui, app, Item::File(file)) {
            true => return true,
            false => "The message is full. Remove a file first".to_owned(),
        },
        Some(Err(problem)) => problem,
        None => return false,
    };
    actions::say(ui, app, &problem);
    false
}

/// What was typed begins with a skill: takes it, and gives back what is left for the model. A command
/// with the same name comes first.
pub(super) fn typed<'a>(ui: &AppWindow, app: &Shared, text: &'a str) -> Option<&'a str> {
    let (at, rest) = split(&app.borrow(), text)?;
    close(ui, app);
    if pick(ui, app, at) {
        return Some(rest);
    }
    // Nothing is sent without it, and nothing is lost.
    ui.invoke_put_text(text.into());
    Some("")
}

fn split<'a>(app: &App, text: &'a str) -> Option<(usize, &'a str)> {
    let text = text.trim().strip_prefix('/')?;
    let (name, rest) = text.split_once(char::is_whitespace).unwrap_or((text, ""));
    let at = app.skills.used().position(|skill| skill.name == name.to_lowercase())?;
    Some((at, rest.trim()))
}

pub(super) fn is_command(app: &App, text: &str) -> bool {
    text.trim().eq_ignore_ascii_case(COMMAND) && app.skills.used().next().is_some()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::{build, Contents};
    use crate::skills::Skill;

    #[test]
    fn skills_are_only_there_when_they_are_on() {
        let app = build(Default::default(), Contents::Examples { extra_chats: 0 });
        let app = &mut *app.borrow_mut();
        app.skills.found = vec![Skill { folder: "a".into(), name: "three-js".into(), description: "3D".into(), ..Skill::default() }];
        app.skills.saved.used = vec!["a".into()];
        assert!(matching(app, "/").is_empty() && !is_command(app, "/skill") && split(app, "/three-js x").is_none());
        app.skills.saved.on = true;
        let names = |typed: &str| matching(app, typed).into_iter().map(|entry| entry.text).collect::<Vec<_>>();
        assert_eq!(names("/"), ["/skill"]);
        assert_eq!(names("/s"), ["/skill"]);
        assert_eq!(names("/Th"), ["/three-js"]);
        assert!(names("/three-js make").is_empty());
        assert!(is_command(app, " /Skill "));
        assert_eq!(split(app, "/three-js  make a bell\nand ring it "), Some((0, "make a bell\nand ring it")));
        assert_eq!(split(app, "/three-js"), Some((0, "")));
        for text in ["/three", "three-js make", "/usr/three-js", "/three-js/x"] {
            assert_eq!(split(app, text), None, "{text}");
        }
    }
}
