//! Follows the calls of one reply: waiting, asked about, running, finished.

use std::path::Path;

use serde::{Deserialize, Serialize};

use super::added::is_added;
use super::catalog::REACT;
use super::denied::DENIED;
use super::diff::Line;
use super::parse::Broken;
use super::path::refuse;
use super::{Approvals, Call, Outcome, ToolRunner, Undo, MAX_CALLS};

pub const NO_FOLDER: &str = "This project has no folder yet. Ask the user to choose one.";

#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub enum State {
    Waiting,
    /// The user has to allow it.
    Asking,
    Running,
    Done,
    Failed,
    Denied,
    Stopped,
}

impl State {
    pub fn ended(self) -> bool {
        !matches!(self, Self::Waiting | Self::Asking | Self::Running)
    }
}

#[derive(Clone)]
pub struct Activity {
    pub call: Result<Call, Broken>,
    pub state: State,
    /// What the model gets to read. Empty until the call has ended.
    pub result: String,
    /// Changes to a file: planned ones while asking, else what was done.
    pub changes: Vec<Line>,
    /// For a change that can be taken back.
    pub undo: Option<Undo>,
    pub undo_copy_failed: bool,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Progress {
    Working,
    Asking,
    /// Every call has a result.
    Finished,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Answer {
    Allow,
    AllowForChat,
    Deny,
}

impl Activity {
    pub fn new(call: Result<Call, Broken>) -> Self {
        Self {
            call,
            state: State::Waiting,
            result: String::new(),
            changes: Vec::new(),
            undo: None,
            undo_copy_failed: false,
        }
    }

    /// One line for the chat: "Read src/main.rs".
    pub fn label(&self) -> String {
        let Ok(call) = &self.call else {
            return "Invalid tool call, sent back to the model".to_owned();
        };
        let (tool, subject) = (call.tool, call.subject());
        let label = match self.state {
            State::Waiting | State::Running => format!("{} {subject}", tool.doing),
            State::Asking => format!("AnviLLM wants to {} {}", tool.wish, call.whole_subject()),
            State::Done if self.undo_copy_failed => {
                format!("{} {subject} · can't undo (no copy)", tool.done)
            }
            State::Done => format!("{} {subject}", tool.done),
            State::Failed => format!("{} {subject}", tool.failed),
            State::Denied => format!("Not allowed to {} {subject}", tool.wish),
            State::Stopped => format!("Stopped before it could {} {subject}", tool.wish),
        };
        // A tool of another program has no subject.
        label.trim_end().to_owned()
    }

    pub fn changes_files(&self) -> bool {
        self.call.as_ref().is_ok_and(|call| call.tool.changes_files)
    }

    /// It has an answer that another program sent.
    pub fn from_outside(&self) -> bool {
        matches!(self.state, State::Done | State::Failed) && self.call.as_ref().is_ok_and(|call| is_added(call.tool))
    }

    /// The emoji, when this is a reaction to the user's message.
    pub fn reaction(&self) -> Option<&str> {
        let call = self.call.as_ref().ok().filter(|call| call.tool.name == REACT)?;
        call.get("emoji").map(str::trim)
    }

    fn end(&mut self, state: State, result: &str) {
        self.state = state;
        self.result = result.to_owned();
    }

    fn finish(&mut self, outcome: Outcome) {
        self.end(if outcome.worked { State::Done } else { State::Failed }, &outcome.for_model);
        self.changes = outcome.changes;
        self.undo = outcome.undo;
        self.undo_copy_failed = outcome.undo_copy_failed;
    }
}

/// Take the calls one step further, in order and one at a time. Never waits. Without a folder,
/// no tool can run. An answer from another program makes the chat untrusted at once: for the next call of
/// the same message, and for all that follows.
pub fn advance(
    calls: &mut [Activity],
    approvals: &mut Approvals,
    folder: Option<&Path>,
    runner: &mut dyn ToolRunner,
) -> Progress {
    for (index, activity) in calls.iter_mut().enumerate() {
        match activity.state {
            State::Asking => return Progress::Asking,
            State::Running => match runner.poll() {
                Some(outcome) => {
                    activity.finish(outcome);
                    approvals.untrusted |= activity.from_outside();
                }
                None => return Progress::Working,
            },
            State::Waiting => {}
            _ => continue,
        }
        if activity.state != State::Waiting {
            continue;
        }
        let call = match &activity.call {
            _ if index >= MAX_CALLS => {
                activity.end(State::Failed, "Too many calls in one reply. Send this one again.");
                continue;
            }
            Err(Broken(message)) => {
                let message = message.clone();
                activity.end(State::Failed, &message);
                continue;
            }
            Ok(call) if call.tool.name == REACT => {
                activity.end(State::Done, "Shown.");
                continue;
            }
            Ok(call) => call,
        };
        let Some(folder) = folder else {
            activity.end(State::Failed, NO_FOLDER);
            continue;
        };
        if let Some(reason) = refuse(call) {
            activity.end(State::Failed, &reason);
            continue;
        }
        if !approvals.may_run(call) {
            match runner.preview(call, folder) {
                Ok(changes) => activity.changes = changes,
                Err(reason) => {
                    activity.end(State::Failed, &reason);
                    continue;
                }
            }
            activity.state = State::Asking;
            return Progress::Asking;
        }
        runner.start(call, folder);
        activity.state = State::Running;
        return Progress::Working;
    }
    Progress::Finished
}

/// The user's answer to the call that is being asked about.
pub fn answer(
    calls: &mut [Activity],
    answer: Answer,
    approvals: &mut Approvals,
    folder: Option<&Path>,
    runner: &mut dyn ToolRunner,
) {
    let Some(activity) = calls.iter_mut().find(|activity| activity.state == State::Asking) else {
        return;
    };
    let (Ok(call), Some(folder)) = (&activity.call, folder) else {
        return;
    };
    if answer == Answer::Deny {
        activity.changes.clear();
        activity.end(State::Denied, DENIED);
        // It keeps nothing of what it has shown for the question.
        runner.cancel();
        return;
    }
    if answer == Answer::AllowForChat {
        approvals.allow_for_chat(call);
    }
    runner.start(call, folder);
    activity.state = State::Running;
}

/// Give up on everything that has not ended.
pub fn stop(calls: &mut [Activity], runner: &mut dyn ToolRunner) {
    for activity in calls {
        match activity.state {
            State::Running => {
                if let Some(outcome) = runner.cancel() {
                    activity.finish(outcome);
                    continue;
                }
            }
            State::Waiting | State::Asking => activity.changes.clear(),
            _ => continue,
        }
        activity.end(State::Stopped, "The user stopped this.");
    }
}

/// Whether the model has to go on after these calls. A reaction beside a written answer needs
/// nothing more.
pub fn needs_answer(calls: &[Activity], text: &str) -> bool {
    text.trim().is_empty() || calls.iter().any(|activity| activity.reaction().is_none())
}
