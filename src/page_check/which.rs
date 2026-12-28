//! Which page of an answer is looked at, and whether there is anything new to see.

use std::path::Path;

use crate::exchange;
use crate::tools::{Activity, State, OPEN_FILE};
use crate::transcript::Message;

const PAGES: [&str; 2] = ["html", "htm"];
/// A change to one of these can break the page that uses it.
const PARTS: [&str; 6] = ["css", "js", "mjs", "json", "svg", "glsl"];

/// The page of the last answer, and how often the model has heard about it. `None` when nothing
/// that belongs to a page was changed since the last look.
pub fn to_check(messages: &[Message]) -> Option<(String, usize)> {
    let answer = last_answer(messages);
    let new = answer.iter().rposition(|message| message.check.is_some()).map_or(0, |last| last + 1);
    let is_new = calls(&answer[new..]).filter_map(changed).any(|path| ends(path, &PAGES) || ends(path, &PARTS));
    if !is_new {
        return None;
    }
    let page = |path: &&str| ends(path, &PAGES);
    // What the model shows to the user counts most. "Make the button red" may only change a style
    // file, and the page is from an earlier answer.
    let opened = calls(answer).filter_map(opened).filter(page).last();
    let made = || calls(answer).filter_map(changed).filter(page).last();
    let earlier = || calls(messages).filter_map(changed).filter(page).last();
    let page = opened.or_else(made).or_else(earlier)?;
    Some((page.to_owned(), rounds(messages)))
}

/// How often the model has heard what was found in the last answer.
pub fn rounds(messages: &[Message]) -> usize {
    let checks = last_answer(messages).iter().filter_map(|message| message.check.as_ref());
    checks.filter(|check| !check.for_model.is_empty()).count()
}

pub fn last_answer(messages: &[Message]) -> &[Message] {
    messages.len().checked_sub(1).map_or(&[], |last| &messages[exchange::around(messages, last)])
}

pub fn calls(messages: &[Message]) -> impl Iterator<Item = &Activity> {
    messages.iter().flat_map(|message| &message.tools).filter(|activity| activity.state == State::Done)
}

pub fn changed(activity: &Activity) -> Option<&str> {
    activity.call.as_ref().ok().filter(|call| call.tool.changes_files)?.get("path")
}

fn opened(activity: &Activity) -> Option<&str> {
    activity.call.as_ref().ok().filter(|call| call.tool.name == OPEN_FILE)?.get("path")
}

fn ends(path: &str, endings: &[&str]) -> bool {
    let ending = Path::new(path).extension().and_then(|ending| ending.to_str());
    ending.is_some_and(|ending| endings.contains(&ending.to_lowercase().as_str()))
}
