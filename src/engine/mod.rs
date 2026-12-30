//! The connection between the window and a model.
//!
//! The window holds a [`Connection`] and never waits for it. The model runs on a thread of its
//! own and may take its time. To add one, implement [`Model`] and return it from
//! [`chosen`].

mod connection;
mod count;
mod link;
#[cfg(all(feature = "local-server", any(not(feature = "strata"), test)))]
mod local_server;
mod prompt;
mod request;
#[cfg(all(test, feature = "strata"))]
mod real_calls;
#[cfg(all(test, feature = "strata"))]
mod real_context_end;
#[cfg(all(test, feature = "strata"))]
mod real_limits;
#[cfg(all(test, feature = "strata"))]
mod real_long_limits;
#[cfg(all(test, feature = "strata"))]
mod real_quality;
#[cfg(all(test, feature = "strata"))]
mod real_picture_limits;
#[cfg(all(test, feature = "strata"))]
mod real_picture_repeats;
#[cfg(all(test, feature = "strata"))]
mod real_picture_guess;
#[cfg(all(test, feature = "strata"))]
mod prompt_tokens;
mod scripted;
mod split;
#[cfg(feature = "strata")]
mod strata;
#[cfg(test)]
mod tests;

pub use connection::{Connection, News, State};
pub use link::{Info, Job, Link, Usage};
#[allow(unused_imports)] // For a real model.
pub use prompt::{own_letters, system, tools_json, SYSTEM};
#[allow(unused_imports)]
pub use request::{Request, Role, Turn};

/// A model, before it is loaded.
pub trait Model: Send + 'static {
    /// Shown in the message box.
    fn name(&self) -> String;
    /// Made-up replies, which may use made-up tools.
    fn simulated(&self) -> bool {
        false
    }
    /// Where the chat is sent, for a model outside this program. That can be another engine on this
    /// computer, see `src/cloud/place.rs`.
    fn cloud(&self) -> Option<String> {
        None
    }
    /// Tells services apart that would be called the same by [`Self::cloud`].
    fn origin(&self) -> Option<String> {
        None
    }
    /// What the window hears until [`Self::run`] says more.
    fn at_first(&self) -> State {
        State::Loading(None)
    }
    /// Load the model and answer with [`Link::serve`] until the window closes. This runs on a
    /// thread of its own. An error is shown to the user.
    fn run(self: Box<Self>, link: Link) -> Result<(), String>;
}

/// The model on this computer. `--simulated` gives the prepared replies in any build.
pub fn chosen() -> Box<dyn Model> {
    local_model(simulation_requested())
}

pub fn simulation_requested() -> bool {
    std::env::args_os().any(|argument| argument == "--simulated")
}

pub fn local_model(simulated: bool) -> Box<dyn Model> {
    if !simulated {
        #[cfg(feature = "strata")]
        return Box::new(strata::Strata::beside_program());
        #[cfg(all(feature = "local-server", not(feature = "strata")))]
        return Box::new(local_server::LocalServer);
    }
    Box::new(scripted::Scripted::default())
}
