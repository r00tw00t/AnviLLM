//! What went before in the same answer: whether an error has come back after a repair, and which
//! changes of the model's own may have caused it.

use super::State;
use super::which::{calls, changed, last_answer};
use crate::tools::{Activity, Change, Line};
use crate::transcript::Message;

/// Of a change the model reads this many of its new lines, and only so much of each.
const MOST_LINES: usize = 4;
const LONGEST: usize = 140;
/// A larger change is a new page, and no place to look at first.
const LARGE: usize = 60;

#[derive(Default)]
pub struct History {
    /// The errors of the check before this one.
    errors: Vec<String>,
    /// So often the model has been told about errors.
    pub repairs: usize,
    /// The last change before the errors were first seen.
    pub first: Option<String>,
    /// The last change since the check before this one.
    pub repair: Option<String>,
}

impl History {
    /// `messages` may already end with the check that is running.
    pub fn new(messages: &[Message]) -> Self {
        let answer = last_answer(messages);
        let bad: Vec<usize> = (0..answer.len()).filter(|&at| state(&answer[at]) == Some(State::Bad)).collect();
        let told = bad.iter().filter(|&&at| answer[at].check.as_ref().is_some_and(|check| !check.for_model.is_empty()));
        let Some(last) = bad.last().copied() else {
            return Self { first: last_change(answer), ..Self::default() };
        };
        // A check in between without errors: these began after it.
        let good = answer[..last].iter().rposition(|message| state(message) == Some(State::Good));
        let start = good.map_or(0, |good| good + 1);
        let first = bad.iter().copied().find(|&at| at >= start).unwrap_or(last);
        let errors = answer[last].check.iter().flat_map(|check| check.details.lines()).map(str::to_owned).collect();
        Self { errors, repairs: told.count(), first: last_change(&answer[..first]), repair: last_change(&answer[last..]) }
    }

    pub fn had(&self, error: &str) -> bool {
        self.errors.iter().any(|before| core(before) == core(error))
    }
}

fn state(message: &Message) -> Option<State> {
    message.check.as_ref().map(|check| check.state)
}

/// Lines move and counts change with a repair, and it is still the same error.
fn core(error: &str) -> String {
    error.split(" It is a ").next().unwrap_or(error).chars().filter(|letter| !letter.is_ascii_digit()).collect()
}

fn last_change(messages: &[Message]) -> Option<String> {
    describe(calls(messages).filter(|activity| changed(activity).is_some()).last()?)
}

/// `lines 12 to 14 of bell.html`, and the lines themselves.
fn describe(activity: &Activity) -> Option<String> {
    let file = super::words::name(changed(activity)?);
    let new = activity.changes.iter().filter(|line| line.change == Change::Added);
    let new: Vec<(usize, &Line)> = new.filter_map(|line| Some((line.number?, line))).collect();
    let (first, last) = (new.first()?.0, new.last()?.0);
    if new.len() > LARGE {
        return None;
    }
    let place = if first == last { format!("line {first}") } else { format!("lines {first} to {last}") };
    let texts = new.iter().map(|(_, line)| line.text.trim()).filter(|text| !text.is_empty()).take(MOST_LINES);
    let texts: String = texts.map(|text| format!("\n    {}", text.chars().take(LONGEST).collect::<String>())).collect();
    let more = if new.len() > MOST_LINES { "\n    ..." } else { "" };
    Some(format!("{place} of {file}:{texts}{more}"))
}
