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
use std::sync::atomic::{AtomicBool, Ordering};

use serde_json::{Map, Value};

use crate::context::LETTERS_IN_TOKEN;
use crate::tools::hidden::is_hidden;
use crate::tools::{Call, Change, Line};
use offer::Routes;

pub use running::{is_running, stop_all};
pub use saved::FILE;
pub use server::{clean_name, Listed, Server};
pub use offer::{Names, Route};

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

/// The servers and the switch of the list, before a change.
pub struct Snapshot {
    on: bool,
    servers: Vec<Server>,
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
    /// A file that could not be read, so that nothing is written over it.
    unreadable: Option<String>,
}

impl Mcp {
    /// Before the model is loaded, because it reads the list of its tools then. Starts nothing.
    pub fn open(folder: Option<PathBuf>) -> Self {
        let (saved, unreadable) = match folder.as_deref().map(saved::load) {
            Some(Ok(saved)) => (saved, None),
            Some(Err(problem)) => (saved::Saved::default(), Some(problem)),
            None => (saved::Saved::default(), None),
        };
        let mcp = Self { on: saved.on, servers: saved.servers, folder, unreadable, ..Self::default() };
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
        self.asked.retain(|asked| self.on && self.servers.iter().any(|server| server.name == asked.name && server.on));
        let Some(folder) = &self.folder else { return Ok(()) };
        if let Some(problem) = &self.unreadable {
            return Err(format!("Not saved: {problem}"));
        }
        let saved = saved::Saved { on: self.on, servers: self.servers.clone() };
        saved::save(folder, &saved).map_err(|error| format!("Not saved: {error}"))
    }

    fn publish(&self) {
        let mut new = offer::publish(self.servers.iter().filter(|_| self.on));
        routes(|routes| {
            for (name, old) in routes.iter() {
                let kept = new.get(name).is_some_and(|fresh| old.same_target(fresh));
                if !kept {
                    old.alive.store(false, Ordering::SeqCst);
                }
            }
            for (name, fresh) in new.iter_mut() {
                if let Some(old) = routes.get(name).filter(|old| old.same_target(fresh)) {
                    fresh.alive = old.alive.clone();
                }
            }
            *routes = new;
        });
    }

    /// What is in memory now, to put back when the list can't be saved.
    pub fn snapshot(&self) -> Snapshot {
        Snapshot { on: self.on, servers: self.servers.clone() }
    }

    pub fn restore(&mut self, snapshot: Snapshot) {
        let was_on = |server: &Server, on: bool| on && server.on;
        for server in self.servers.iter().filter(|server| was_on(server, self.on)) {
            let kept = snapshot.servers.iter().any(|one| one.name == server.name && was_on(one, snapshot.on));
            if !kept {
                running::stop(&server.name);
            }
        }
        (self.on, self.servers) = (snapshot.on, snapshot.servers);
        self.publish();
        for server in self.servers.iter().filter(|server| !was_on(server, self.on)) {
            running::stop(&server.name);
        }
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

    /// Takes a server out, without touching its saved values. The caller forgets them when the list is saved.
    pub fn take(&mut self, at: usize) -> Server {
        let server = self.servers.remove(at);
        running::stop(&server.name);
        self.problems.remove(&server.name);
        server
    }

    /// Tokens that this server's tools take in every chat, about.
    #[cfg(test)]
    pub fn tokens(server: &Server) -> usize {
        Self::tokens_with(server, &Self::values(server), &Names::new(server))
    }

    pub fn values(server: &Server) -> secrets::Values {
        secrets::Values::present(server)
    }

    pub fn tokens_with(server: &Server, values: &secrets::Values, names: &Names) -> usize {
        let used = server.tools.iter().filter(|tool| server.uses(tool));
        used.filter_map(|tool| offer::letters_with(server, tool, values, names)).sum::<usize>().div_ceil(LETTERS_IN_TOKEN + 1)
    }

    #[cfg(test)]
    pub fn can_be_used(server: &Server, tool: &Listed) -> bool {
        offer::letters(server, tool).is_some()
    }

    pub fn can_be_used_with(server: &Server, tool: &Listed, values: &secrets::Values, names: &Names) -> bool {
        offer::letters_with(server, tool, values, names).is_some()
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

impl Route {
    /// The same server configuration and the same tool, not only the same offered name.
    fn same_target(&self, other: &Route) -> bool {
        self.tool == other.tool && self.server.name == other.server.name && self.server.starts_like(&other.server)
    }
}

fn current(name: &str) -> Option<Route> {
    routes(|routes| routes.get(name).cloned())
}

fn still_live(route: &Route) -> Result<(), String> {
    match route.alive.load(Ordering::SeqCst) {
        true => Ok(()),
        false => Err("The user has switched this tool off, or changed its server. Do not use it again.".to_owned()),
    }
}

/// The route the model is about to use, for the approval that is shown for it.
pub fn route(call: &Call) -> Result<Route, String> {
    current(call.tool.name).ok_or_else(|| "The user has switched this tool off. Do not use it again.".to_owned())
}

/// A call on the route the user was asked about.
pub fn job_on(call: &Call, approved: Route) -> Result<Job, String> {
    let route = match current(call.tool.name) {
        Some(now) if now.same_target(&approved) => now,
        _ => return Err("The MCP server or its tool changed while waiting for permission. Send the call again.".to_owned()),
    };
    Ok(Job { route, arguments: call.values() })
}

/// An error is for the model.
pub fn job(call: &Call) -> Result<Job, String> {
    let route = route(call)?;
    Ok(Job { route, arguments: call.values() })
}

impl Job {
    /// Takes as long as the server does, so never on the window's thread.
    pub fn run(self, cancel: &AtomicBool) -> Result<String, String> {
        let Route { server, tool, .. } = &self.route;
        let answer = running::with_checked(server, cancel, || still_live(&self.route), |session| {
            session.call(tool, &self.arguments, cancel)
        })?;
        let values = secrets::Values::of(server)?;
        answer::read(&answer, |text| values.take_out_of(text))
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
