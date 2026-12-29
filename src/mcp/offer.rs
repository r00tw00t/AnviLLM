//! Tells the model which tools there are, and keeps which server each of them belongs to.

use std::collections::{HashMap, HashSet};
use std::sync::atomic::AtomicBool;
use std::sync::Arc;

use super::schema::parameters;
use super::secrets::Values;
use super::server::{Listed, Server};
use crate::tools::added::{self, Offer, BETWEEN};
use crate::tools::hidden::harmless;

/// Services take no longer names.
const LONGEST_NAME: usize = 64;
/// A tool that explains itself at such length would leave no room for the chat.
const LONGEST_ABOUT: usize = 4000;
pub(super) const LARGEST: usize = 24_000;

#[derive(Clone)]
pub struct Route {
    pub server: Arc<Server>,
    /// By the server's own name for it.
    pub tool: String,
    /// False once this publication is replaced, even on another thread.
    pub(super) alive: Arc<AtomicBool>,
}

pub type Routes = HashMap<String, Route>;

/// The exposed names of a server's tools, built once for all checks of that server.
pub struct Names(Vec<Option<String>>);

impl Names {
    pub fn new(server: &Server) -> Self {
        Self(exposed_names(server))
    }
}

/// `None` for a tool that can't be used.
fn offer(server: &Server, tool: &Listed, values: &Values, names: &Names) -> Option<Offer> {
    let name = exposed_name(server, tool, names)?;
    // A value that the server has configured never reaches the model through a description.
    let about: String = values.take_out_of(tool.description.trim().to_owned()).chars().take(LONGEST_ABOUT).collect();
    let offer = Offer { name, description: harmless(&about), parameters: parameters(&tool.schema, values)? };
    (offer.letters() < LARGEST).then_some(offer)
}

fn plain_name(server: &Server, tool: &Listed) -> String {
    let fits = |letter: char| if letter.is_ascii_alphanumeric() || "_-".contains(letter) { letter } else { '_' };
    server.name.chars().chain(BETWEEN.chars()).chain(tool.name.chars().map(fits)).take(LONGEST_NAME).collect()
}

/// A unique name for each tool of the server, even when two original names become alike.
fn exposed_name(server: &Server, tool: &Listed, names: &Names) -> Option<String> {
    let at = server.tools.iter().position(|other| std::ptr::eq(other, tool)).or_else(|| server.tools.iter().position(|other| other == tool));
    match at {
        Some(at) => names.0.get(at)?.clone(),
        None => {
            let base = plain_name(server, tool);
            (!tool.name.is_empty() && !server.tools.iter().any(|other| plain_name(server, other) == base)).then_some(base)
        }
    }
}

fn exposed_names(server: &Server) -> Vec<Option<String>> {
    let plain: Vec<String> = server.tools.iter().map(|tool| plain_name(server, tool)).collect();
    let mut names = vec![None; server.tools.len()];
    let mut used = HashSet::new();
    for (at, tool) in server.tools.iter().enumerate() {
        let alone = !tool.name.is_empty() && server.tools.iter().filter(|other| other.name == tool.name).count() == 1;
        if alone && plain.iter().filter(|base| **base == plain[at]).count() == 1 && used.insert(plain[at].clone()) {
            names[at] = Some(plain[at].clone());
        }
    }
    for (at, tool) in server.tools.iter().enumerate() {
        if names[at].is_some() || tool.name.is_empty() || server.tools.iter().filter(|other| other.name == tool.name).count() > 1 {
            continue;
        }
        for attempt in 0..100_u32 {
            let seed = match attempt {
                0 => format!("{}\0{}", server.name, tool.name),
                number => format!("{}\0{}\0{number}", server.name, tool.name),
            };
            let suffix = format!("_{:08x}", tag_of(&seed));
            let head: String = plain[at].chars().take(LONGEST_NAME - suffix.len()).collect();
            let candidate = format!("{head}{suffix}");
            if used.insert(candidate.clone()) {
                names[at] = Some(candidate);
                break;
            }
        }
    }
    names
}

/// FNV-1a, to tell apart two names that differ before normalization.
fn tag_of(text: &str) -> u32 {
    text.bytes().fold(0x811c_9dc5_u32, |hash, byte| (hash ^ u32::from(byte)).wrapping_mul(0x0100_0193))
}

/// Letters that the model reads for this tool in every chat, or `None` when it can't be used.
#[cfg(test)]
pub fn letters(server: &Server, tool: &Listed) -> Option<usize> {
    letters_with(server, tool, &Values::present(server), &Names::new(server))
}

pub fn letters_with(server: &Server, tool: &Listed, values: &Values, names: &Names) -> Option<usize> {
    offer(server, tool, values, names).map(|offer| offer.letters())
}

/// Tools of servers that are on. The model hears of these and no others.
pub fn publish<'a>(servers: impl Iterator<Item = &'a Server>) -> Routes {
    let mut routes = Routes::new();
    let mut offers = Vec::new();
    for server in servers.filter(|server| server.on) {
        let shared = Arc::new(Server { tools: Vec::new(), left_out: Vec::new(), ..server.clone() });
        let values = Values::present(server);
        let names = Names::new(server);
        for tool in server.tools.iter().filter(|tool| server.uses(tool)) {
            let Some(offer) = offer(server, tool, &values, &names).filter(|offer| !routes.contains_key(&offer.name)) else { continue };
            routes.insert(offer.name.clone(), Route { server: shared.clone(), tool: tool.name.clone(), alive: Arc::new(AtomicBool::new(true)) });
            offers.push(offer);
        }
    }
    added::offer(offers);
    routes
}
