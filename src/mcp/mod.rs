//! MCP servers: programs of others that give the model more tools, such as Blender or a browser.
//!
//! The user adds a server in the settings, under Advanced. AnviLLM starts it once to list its tools and
//! remembers those, so that it only runs again when the model calls one. Then it stays until it is
//! switched off or the window closes.
//!
//! `server.rs` is one server, `saved.rs` its file, `secrets.rs` its values, `paste.rs` and
//! `command_line.rs` read what the user writes. `offer.rs` and `schema.rs` tell the model about the tools.
//! `running.rs` keeps the programs, `program.rs` is one of them, `session.rs` talks with it in the
//! messages of `protocol.rs`, and `answer.rs` makes a text of what it says. `listing.rs` asks for the
//! tools while the window goes on. What the window shows is in `src/settings/mcp/` and `ui/settings/mcp.slint`.

mod answer;
pub mod command_line;
mod find;
mod listing;
mod offer;
pub mod paste;
mod program;
mod protocol;
mod running;
mod saved;
mod schema;
pub mod secrets;
mod server;
mod session;
#[cfg(test)]
mod tests;

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::AtomicBool;

use serde_json::{Map, Value};

use crate::context::LETTERS_IN_TOKEN;
use crate::tools::hidden::is_hidden;
use crate::tools::{Call, Change, Line};
use offer::{Route, Routes};

pub use running::{is_running, stop_all};
pub use saved::FILE;
pub use server::{clean_name, Listed, Server};

/// Which server a call goes to. The calls run far from the window, so it lies here.
#[cfg(not(test))]
fn routes<T>(work: impl FnOnce(&mut Routes) -> T) -> T {
    use std::sync::{LazyLock, Mutex, PoisonError};
    static ROUTES: LazyLock<Mutex<Routes>> = LazyLock::new(Mutex::default);
    work(&mut ROUTES.lock().unwrap_or_else(PoisonError::into_inner))
}

/// Tests run side by side, each with its own servers.
#[cfg(test)]
fn routes<T>(work: impl FnOnce(&mut Routes) -> T) -> T {
    thread_local!(static ROUTES: std::cell::RefCell<Routes> = std::cell::RefCell::default());
    ROUTES.with_borrow_mut(work)
}

#[derive(Default)]
pub struct Mcp {
    pub on: bool,
    pub servers: Vec<Server>,
    /// Servers that are being asked for their tools, by name.
    asked: Vec<listing::Asked>,
    /// Why the last try failed.
    problems: HashMap<String, String>,
    /// `None` when nothing is saved.
    folder: Option<PathBuf>,
}

impl Mcp {
    /// Before the model is loaded, because it reads the list of its tools then. Starts nothing.
    pub fn open(folder: Option<PathBuf>) -> Self {
        let saved = folder.as_deref().map(saved::load).unwrap_or_default();
        let mcp = Self { on: saved.on, servers: saved.servers, folder, ..Self::default() };
        if mcp.on {
            mcp.publish();
        }
        mcp
    }

    /// Something was changed: tell the model, end what should not run any more, and save.
    pub fn changed(&mut self) -> Result<(), String> {
        self.publish();
        for server in self.servers.iter().filter(|server| !self.on || !server.on) {
            running::stop(&server.name);
        }
        let Some(folder) = &self.folder else { return Ok(()) };
        let saved = saved::Saved { on: self.on, servers: self.servers.clone() };
        saved::save(folder, &saved).map_err(|error| format!("Not saved: {error}"))
    }

    fn publish(&self) {
        let new = offer::publish(self.servers.iter().filter(|_| self.on));
        routes(|routes| *routes = new);
    }

    /// Put a server in its place, or behind the others. Another command has other tools.
    pub fn put(&mut self, at: Option<usize>, server: Server) {
        match at.and_then(|at| self.servers.get_mut(at)) {
            Some(place) => {
                running::stop(&place.name);
                self.problems.remove(&place.name);
                *place = server;
            }
            None => self.servers.push(server),
        }
    }

    pub fn remove(&mut self, at: usize) {
        let server = self.servers.remove(at);
        running::stop(&server.name);
        self.problems.remove(&server.name);
        for name in &server.values {
            secrets::forget(&server.name, name);
        }
    }

    /// Tokens that this server's tools take in every chat, about.
    pub fn tokens(server: &Server) -> usize {
        let used = server.tools.iter().filter(|tool| server.uses(tool));
        used.filter_map(|tool| offer::letters(server, tool)).sum::<usize>().div_ceil(LETTERS_IN_TOKEN + 1)
    }

    pub fn can_be_used(server: &Server, tool: &Listed) -> bool {
        offer::letters(server, tool).is_some()
    }

    pub fn problem(&self, name: &str) -> &str {
        self.problems.get(name).map_or("", String::as_str)
    }
}

/// A call on its way to its server.
pub struct Job {
    route: Route,
    arguments: Map<String, Value>,
}

/// An error is for the model.
pub fn job(call: &Call) -> Result<Job, String> {
    let route = routes(|routes| routes.get(call.tool.name).cloned());
    let route = route.ok_or("The user has switched this tool off. Do not use it again.")?;
    Ok(Job { route, arguments: call.values() })
}

impl Job {
    /// Takes as long as the server does, so never on the window's thread.
    pub fn run(self, cancel: &AtomicBool) -> Result<String, String> {
        let Route { server, tool } = &self.route;
        let answer = running::with(server, cancel, |session| session.call(tool, &self.arguments, cancel))?;
        let values = secrets::Values::of(server)?;
        let clean = |text| values.take_out_of(text);
        answer::read(&answer).map(clean).map_err(clean)
    }
}

/// Everything the server would get, for the question before a call.
pub fn preview(call: &Call) -> Vec<Line> {
    let mut lines = Vec::new();
    for (name, value) in call.values() {
        let text = value.as_str().map_or_else(|| value.to_string(), str::to_owned);
        let mut rows = text.lines().map(show_hidden);
        match (rows.next(), text.lines().count()) {
            (first, 0 | 1) => lines.push(format!("{name}: {}", first.unwrap_or_default())),
            (first, _) => {
                lines.push(format!("{name}:"));
                lines.extend(first.into_iter().chain(rows));
            }
        }
    }
    lines.into_iter().map(|text| Line { change: Change::Same, number: None, text }).collect()
}

/// Nothing may hide from the user, such as letters that turn the direction of the text.
fn show_hidden(line: &str) -> String {
    let mut shown = String::with_capacity(line.len());
    for letter in line.chars() {
        match letter {
            '\t' => shown.push_str("    "),
            _ if is_hidden(letter) => shown.extend(letter.escape_unicode()),
            _ => shown.push(letter),
        }
    }
    shown
}
