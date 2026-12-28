//! Qwen checks its own pages: after an answer that made or changed a web page, a hidden browser
//! opens it. What is wrong goes back to the model, which can repair it before the user looks. The
//! switch is in the settings under "Results", and off at first.

use std::path::PathBuf;
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{channel, Receiver, TryRecvError};
use std::sync::Arc;

use serde::{Deserialize, Serialize};

use crate::app::{App, Shared, Timers};
use crate::conversation::refresh;
use crate::finishing::{finish, End};
use crate::pictures::{self, Source};
use crate::transcript::Message;
use crate::{status, tools, AppWindow};
use history::History;
use look::{Problem, Seen};

mod browser;
pub mod getting;
mod history;
mod look;
#[cfg(test)]
mod tests;
mod which;
mod words;

/// So often the model hears what was found in one answer. One more look afterwards only tells the
/// user whether the last repair worked.
const MOST_ROUNDS: usize = 2;

/// A look at a page, as a message of its own in the chat.
#[derive(Clone, PartialEq, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Check {
    /// The line in the chat.
    pub label: String,
    pub state: State,
    /// Shown when the line is unfolded, above the picture.
    pub details: String,
    /// What the model hears. Empty when there is nothing for it to do.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub for_model: String,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, Serialize, Deserialize)]
pub enum State {
    Looking,
    Good,
    Bad,
    /// Stopped, or the page can't be judged.
    #[default]
    Unknown,
}

#[derive(Default)]
pub struct PageCheck {
    /// The switch in the settings.
    pub on: bool,
    running: Option<Running>,
    getting: Option<getting::Getting>,
    /// Why the last try to load the browser ended.
    problem: String,
}

struct Running {
    page: String,
    stop: Arc<AtomicBool>,
    seen: Receiver<Result<Seen, Problem>>,
}

impl PageCheck {
    pub fn running(&self) -> bool {
        self.running.is_some()
    }
}

/// A check that was saved. When the window was closed during it, nothing goes on by itself.
pub fn ended(check: Check) -> Check {
    match check.state {
        State::Looking => Check { label: format!("{} was stopped", check.label), state: State::Unknown, ..check },
        _ => check,
    }
}

/// The model has finished an answer. Whether its page is looked at now, so the answer goes on.
pub fn start(ui: &AppWindow, app: &Shared) -> bool {
    let started = app.borrow_mut().start_page_check(getting::program());
    if started {
        app.borrow_mut().scroll.follow_end();
        status::refresh(ui, app);
        refresh(ui, app);
    }
    started
}

impl App {
    fn start_page_check(&mut self, browser: Option<PathBuf>) -> bool {
        if !self.page_check.on || !self.busy || self.model.simulated() {
            return false;
        }
        let messages = &self.chats[self.current].messages;
        let Some((page, rounds)) = which::to_check(messages) else {
            return false;
        };
        let Some(folder) = self.folder() else { return false };
        // A page that is gone needs no check.
        let Ok(file) = tools::find_to_open(&folder, &page) else {
            return false;
        };
        let name = words::name(&page);
        let Some(browser) = browser else {
            self.add_check(words::unknown(name, "the hidden browser is not installed, see Settings, Results"));
            return false;
        };
        let picture = rounds < MOST_ROUNDS && self.model.info().is_some_and(|info| info.pictures);
        let stop = Arc::new(AtomicBool::new(false));
        let (send, seen) = channel();
        let stopped = stop.clone();
        std::thread::spawn(move || {
            let _ = send.send(look::look(&browser, &file, &folder, picture, &stopped));
        });
        self.add_check(words::looking(name));
        self.page_check.running = Some(Running { page, stop, seen });
        true
    }

    fn add_check(&mut self, check: Check) {
        let messages = &mut self.chats[self.current].messages;
        messages.push(Message { check: Some(check), ..Message::default() });
        self.transcript.update(messages, true);
    }

    /// The answer was stopped, or something else took its place.
    pub fn stop_page_check(&mut self) {
        let Some(running) = self.page_check.running.take() else {
            return;
        };
        running.stop.store(true, Ordering::Relaxed);
        let last = self.chats[self.current].messages.last_mut();
        if let Some(check) = last.and_then(|message| message.check.as_mut()) {
            *check = words::unknown(words::name(&running.page), "stopped");
        }
    }

    /// Take what the browser has found. Whether the model has to do something about it, or `None`
    /// while the browser still looks.
    fn take_what_was_seen(&mut self) -> Option<bool> {
        let seen = match self.page_check.running.as_ref()?.seen.try_recv() {
            Ok(seen) => seen,
            Err(TryRecvError::Empty) => return None,
            Err(TryRecvError::Disconnected) => Err(Problem::Other("the check failed".to_owned())),
        };
        let running = self.page_check.running.take()?;
        let messages = &self.chats[self.current].messages;
        let (rounds, history) = (which::rounds(messages), History::new(messages));
        let mut check = words::judge(words::name(&running.page), &seen, rounds < MOST_ROUNDS, &history);
        let picture = seen.ok().and_then(|seen| seen.picture);
        let had_picture = picture.is_some();
        let picture = picture.and_then(|bytes| pictures::prepare(Source::Bytes(bytes)).ok());
        let kept = picture.and_then(|picture| self.keep_picture(&picture));
        if had_picture && kept.is_none() {
            // The model would read about a picture that isn't there.
            check.for_model.clear();
        }
        let goes_on = !check.for_model.is_empty();
        if let Some(last) = self.chats[self.current].messages.last_mut() {
            last.pictures.extend(kept);
            last.check = Some(check);
        }
        Some(goes_on)
    }
}

/// One step of a check, many times a second.
pub fn work(ui: &AppWindow, app: &Shared, timers: &Rc<Timers>) {
    let goes_on = {
        let app = &mut *app.borrow_mut();
        let goes_on = app.take_what_was_seen();
        match goes_on {
            None => app.transcript.spin += 1,
            Some(false) => {}
            Some(true) => {
                app.make_room_between_tools();
                let (chat, pictures) = (app.chat_for_model(), app.picture_folder());
                app.model.go_on(&chat, &pictures, app.effort);
                app.save_chat();
            }
        }
        app.transcript.update(&app.chats[app.current].messages, true);
        goes_on
    };
    refresh(ui, app);
    match goes_on {
        None => {}
        Some(true) => status::refresh(ui, app),
        Some(false) => finish(ui, app, timers, End::Done),
    }
}
