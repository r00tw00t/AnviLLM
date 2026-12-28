//! Tells the model which skills there are, and reads the one it asks for.

use std::collections::HashMap;
use std::path::PathBuf;

use super::{read, Skill};
use crate::tools::hidden::harmless;
use crate::tools::{skill, Call};

/// Where each skill is that the model may read. Calls run far from the window, so it lies here.
type Places = HashMap<String, PathBuf>;

#[cfg(not(test))]
fn places<T>(work: impl FnOnce(&mut Places) -> T) -> T {
    use std::sync::{LazyLock, Mutex, PoisonError};
    static PLACES: LazyLock<Mutex<Places>> = LazyLock::new(Mutex::default);
    work(&mut PLACES.lock().unwrap_or_else(PoisonError::into_inner))
}

/// Tests run side by side, each with its own skills.
#[cfg(test)]
fn places<T>(work: impl FnOnce(&mut Places) -> T) -> T {
    thread_local!(static PLACES: std::cell::RefCell<Places> = std::cell::RefCell::default());
    PLACES.with_borrow_mut(work)
}

/// These, and no others, from now on.
pub fn publish<'a>(skills: impl Iterator<Item = &'a Skill>) {
    let (mut list, mut new) = (String::new(), Places::new());
    for skill in skills {
        list += &line(skill);
        new.insert(skill.name.clone(), skill.path.clone());
    }
    skill::offer(&list);
    places(|places| *places = new);
}

fn line(skill: &Skill) -> String {
    format!("\n- {}: {}", skill.name, harmless(&skill.description))
}

/// Letters that one skill adds to every chat.
pub fn letters(skill: &Skill) -> usize {
    line(skill).len()
}

/// A call on its way. An error is for the model.
pub fn job(call: &Call) -> Result<impl FnOnce() -> Result<String, String> + Send + 'static, String> {
    let name = call.get("name").unwrap_or_default().trim();
    let place = places(|places| places.get(name).cloned());
    let place = place.ok_or_else(|| {
        let mut names: Vec<_> = places(|places| places.keys().cloned().collect());
        names.sort();
        match names.is_empty() {
            true => "The user has switched skills off. Go on without them.".to_owned(),
            false => format!("There is no skill {name}. These are there: {}.", names.join(", ")),
        }
    })?;
    let from = call.get("offset").map(str::trim).filter(|from| !from.is_empty()).map_or(Ok(1), str::parse::<usize>);
    let from = from.map_err(|_| "offset must be a whole number.")?.max(1);
    let file = call.get("file").map(str::to_owned);
    Ok(move || read::part(&place, file.as_deref(), from))
}
