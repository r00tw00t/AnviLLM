//! Tool calls: reading them from a reply, deciding who may run them, and following them until
//! their results go back to the model.
//!
//! Nothing here knows about the window, so the engine can own this module later. The window
//! only shows the [`Activity`] list and passes on the user's answers.

use std::path::Path;

mod activity;
pub mod added;
mod approval;
mod behind_fence;
mod call;
mod catalog;
mod denied;
mod diff;
mod draft;
mod early;
pub mod hidden;
pub mod lent;
mod limit;
mod opening;
mod parse;
mod path;
mod quoted;
mod real;
mod simulated;
pub mod skill;
mod unreadable;
mod value;

pub use activity::{
    advance, answer, needs_answer, stop, Activity, Answer, Progress, State, NO_FOLDER,
};
pub use approval::{lasting, Approvals, Lasting, Mode};
pub use call::Call;
pub use catalog::{Kind, Parameter, Tool, OPEN_FILE, REACT, READ_SKILL, RUN_COMMAND};
pub use denied::{only_denied, DENIED};
pub use diff::{Change, Line};
pub use draft::describe;
pub use early::refuse as refuse_early;
pub use limit::Limit;
pub use opening::{is_looked_at, offered, opening, opens_later, set_opening, Opening};
pub use parse::{parse, Broken, JSON_VALUE};
pub use path::{is_device, problem as problem_of_path};
pub use real::{find_inside, load_text};
pub use real::{find_to_open, launch, RealRunner, ENVIRONMENT};
pub use real::{forget_copy, is_kept, keep_copies_in, tidy_copies, turn, Undo};
pub use simulated::SimulatedRunner;

/// Calls that may run from one reply.
const MAX_CALLS: usize = 8;

/// Carries out calls that were allowed.
pub trait ToolRunner {
    /// What the call would change, to show before it is allowed. An error means that it can't
    /// work, so nobody has to be asked.
    fn preview(&mut self, call: &Call, folder: &Path) -> Result<Vec<Line>, String>;
    /// `folder` is the project's folder, which the call must not leave.
    fn start(&mut self, call: &Call, folder: &Path);
    /// Why a call can't work, although the model has not written its long text yet. `None` when that is
    /// not certain.
    fn refuses(&mut self, _call: &Call, _folder: &Path) -> Option<String> {
        None
    }
    /// The result, once it is there. Must return at once.
    fn poll(&mut self) -> Option<Outcome>;
    /// Ends what is running. A file that is just being saved can't be called back, so its result comes out.
    fn cancel(&mut self) -> Option<Outcome>;
    /// The user has sent a message. What was begun and not finished counts no more.
    fn new_question(&mut self) {}
}

pub struct Outcome {
    pub worked: bool,
    /// What the model gets to read, and what a click on the line shows.
    pub for_model: String,
    /// Lines that were changed in a file.
    pub changes: Vec<Line>,
    /// For a change that can be taken back.
    pub undo: Option<Undo>,
    /// A real file was saved, but its undo copy could not be kept.
    pub undo_copy_failed: bool,
}

#[cfg(test)]
mod tests;
