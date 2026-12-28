//! The section for skills: the switch, and a line for each skill in the folder.

use slint::{ComponentHandle, ModelRc, VecModel};

use crate::app::{App, Shared};
use crate::connecting::{on, Handles};
use crate::context::tokens;
use crate::skills::{letters, Skill, Skills};
use crate::tools::skill;
use crate::{menus, AppWindow, SkillLine, SkillSettings};

/// Part of the chat above which the list is worth a warning.
const MUCH: usize = 20;
/// Letters of a description, about three lines.
const SHOWN: usize = 260;

pub fn connect(to: &Handles) {
    on!(to.SkillSettings.on_toggled, |ui, app, timers| change(&ui, &app, |app| app.skills.switch()));
    on!(to.SkillSettings.on_toggle_one, |ui, app, timers, at| change(&ui, &app, |app| app.skills.switch_one(at as usize)));
    on!(to.SkillSettings.on_look_again, |ui, app, timers| {
        look(&app);
        show(&ui, &app);
    });
    on!(to.SkillSettings.on_open_folder, |ui, app, timers| {
        open_folder(&app);
        show(&ui, &app);
    });
}

fn change(ui: &AppWindow, app: &Shared, work: impl FnOnce(&mut App)) {
    {
        let app = &mut *app.borrow_mut();
        work(app);
        app.save_list();
    }
    show(ui, app);
}

/// The folder may have changed since the last time.
pub fn look(app: &Shared) {
    let skills = &mut app.borrow_mut().skills;
    if skills.saved.on {
        skills.look();
    }
}

fn open_folder(app: &Shared) {
    let skills = &mut app.borrow_mut().skills;
    let Some(folder) = &skills.folder else { return };
    // The user may have deleted it.
    let _ = std::fs::create_dir_all(folder);
    skills.problem = menus::show_folder(folder).err().unwrap_or_default();
}

pub fn show(ui: &AppWindow, app: &Shared) {
    let settings = ui.global::<SkillSettings>();
    let app = app.borrow();
    let skills = &app.skills;
    settings.set_on(skills.saved.on);
    settings.set_problem(skills.problem.as_str().into());
    settings.set_skills(ModelRc::new(VecModel::from(skills.found.iter().map(|skill| line(skills, skill)).collect::<Vec<_>>())));
    settings.set_total(total(skills.used().count(), app.model.info().map(|info| info.context_tokens)).into());
}

fn line(skills: &Skills, skill: &Skill) -> SkillLine {
    let on = skills.is_used(skill);
    let mut about: String = skill.description.chars().take(SHOWN).collect();
    if about.len() < skill.description.len() {
        about = format!("{}…", about.trim_end());
    }
    let works = on && skill.problem.is_empty();
    SkillLine {
        name: skill.name.as_str().into(),
        about: about.into(),
        badge: if works { format!("{} tokens", tokens(letters(skill))) } else { String::new() }.into(),
        problem: skill.problem.as_str().into(),
        on,
    }
}

/// How much of every chat the list takes.
fn total(used: usize, context: Option<usize>) -> String {
    if used == 0 {
        return "No skill is on, so they take no tokens.".to_owned();
    }
    let tokens = tokens(skill::letters());
    let all = format!("The list of skills takes about {tokens} tokens in every chat. A skill's own text only counts in chats that use it.");
    match context.filter(|&context| tokens * MUCH > context) {
        Some(context) => format!("{all} That is {}% of the context. Turn off skills you don't need.", tokens * 100 / context),
        None => all,
    }
}
