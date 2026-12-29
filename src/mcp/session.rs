//! Talks with one running server: finds out which version it speaks, lists its tools, calls one.
//! One request at a time, because the model's calls run one after the other too.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use serde_json::{json, Map, Value};

use super::program::{Incoming, Program};
use super::protocol::{me, note, reply, request, Era, Heard, Problem, BEFORE, NOW, OTHER_VERSION, WITH_HANDSHAKE};
use super::server::Listed;

/// `npx` and `uvx` first load the server from the internet.
const FIRST_ANSWER: Duration = Duration::from_secs(180);
/// Older servers may not answer a question they don't know, so they are soon asked the old way too.
const ASK_THE_OLD_WAY: Duration = Duration::from_secs(3);
const LISTING: Duration = Duration::from_secs(30);
/// Rendering a picture or building a game takes a while. The user can stop it at any time.
const CALL: Duration = Duration::from_secs(600);
/// How often it looks whether the user has stopped it.
const LOOK: Duration = Duration::from_millis(40);
const MOST_TOOLS: usize = 200;

#[derive(Debug)]
pub enum Trouble {
    /// The user has stopped it.
    Stopped,
    Slow(Duration),
    Gone,
    TooLong,
    Said(Problem),
    Strange(&'static str),
}

type Outcome<T> = Result<T, Trouble>;

pub struct Session {
    pub program: Arc<Program>,
    era: Era,
    last: u64,
}

impl Session {
    /// With a server that has just been started. `Gone` can mean that it has ended because it wants the
    /// handshake as its very first message: then start it anew and use `old_way`.
    pub fn open(program: Arc<Program>, old_way: bool, cancel: &AtomicBool) -> Outcome<Self> {
        let mut session = Self { program, era: Era::Now, last: 0 };
        let until = Instant::now() + FIRST_ANSWER;
        let mut asked = 0;
        if !old_way {
            asked = session.send("server/discover", json!({}))?;
            match session.wait(&[asked], Instant::now() + ASK_THE_OLD_WAY, cancel) {
                Ok((_, answer)) => {
                    if session.is_new(answer)? {
                        return Ok(session);
                    }
                }
                Err(Trouble::Slow(_)) => {}
                Err(other) => return Err(other),
            }
        }
        session.era = Era::Handshake;
        let hello = session.send("initialize", json!({ "protocolVersion": BEFORE, "capabilities": {}, "clientInfo": me() }))?;
        loop {
            // It may only have been slow to start, and answer the first question now.
            let (id, answer) = session.wait(&[asked, hello], until, cancel)?;
            if id == hello {
                let version = answer.map_err(Trouble::Said)?;
                if !version["protocolVersion"].as_str().is_some_and(|version| WITH_HANDSHAKE.contains(&version)) {
                    return Err(Trouble::Strange("it speaks a version of MCP that AnviLLM doesn't know"));
                }
                session.tell(note("notifications/initialized", json!({})))?;
                return Ok(session);
            }
            if session.is_new(answer)? {
                session.era = Era::Now;
                return Ok(session);
            }
        }
    }

    /// Whether this answer to `server/discover` comes from a server without handshake.
    fn is_new(&self, answer: Result<Value, Problem>) -> Outcome<bool> {
        let versions = match answer {
            Ok(result) => result["supportedVersions"].as_array().cloned().unwrap_or_default(),
            Err(problem) if problem.code == OTHER_VERSION => return Err(Trouble::Said(problem)),
            Err(_) => return Ok(false),
        };
        if versions.iter().any(|version| version == NOW) {
            return Ok(true);
        }
        match versions.iter().any(|version| WITH_HANDSHAKE.iter().any(|known| version == known)) || versions.is_empty() {
            true => Ok(false),
            false => Err(Trouble::Strange("it speaks a version of MCP that AnviLLM doesn't know")),
        }
    }

    pub fn tools(&mut self, cancel: &AtomicBool) -> Outcome<Vec<Listed>> {
        let mut tools = Vec::new();
        let mut params = json!({});
        loop {
            let mut page = self.ask("tools/list", params, LISTING, cancel)?;
            let Some(listed) = page.get_mut("tools").and_then(Value::as_array_mut) else {
                return Err(Trouble::Strange("it did not list its tools"));
            };
            let before = tools.len();
            tools.extend(listed.drain(..).filter_map(|tool| serde_json::from_value::<Listed>(tool).ok()));
            tools.truncate(MOST_TOOLS);
            match page["nextCursor"].as_str() {
                Some(next) if tools.len() > before && tools.len() < MOST_TOOLS => params = json!({ "cursor": next }),
                _ => return Ok(tools),
            }
        }
    }

    pub fn call(&mut self, tool: &str, arguments: &Map<String, Value>, cancel: &AtomicBool) -> Outcome<Value> {
        self.ask("tools/call", json!({ "name": tool, "arguments": arguments }), CALL, cancel)
    }

    fn ask(&mut self, method: &str, params: Value, most: Duration, cancel: &AtomicBool) -> Outcome<Value> {
        if cancel.load(Ordering::Relaxed) {
            return Err(Trouble::Stopped);
        }
        let id = self.send(method, params)?;
        let answer = self.wait(&[id], Instant::now() + most, cancel);
        if matches!(answer, Err(Trouble::Stopped | Trouble::Slow(_))) {
            let _ = self.tell(note("notifications/cancelled", json!({ "requestId": id })));
        }
        match answer {
            Ok((_, answer)) => answer.map_err(Trouble::Said),
            Err(Trouble::Slow(_)) => Err(Trouble::Slow(most)),
            Err(other) => Err(other),
        }
    }

    fn send(&mut self, method: &str, params: Value) -> Outcome<u64> {
        self.last += 1;
        self.tell(request(self.era, self.last, method, params))?;
        Ok(self.last)
    }

    fn tell(&self, message: String) -> Outcome<()> {
        self.program.send(message).then_some(()).ok_or(Trouble::Gone)
    }

    /// The first answer to one of these. Late ones to a request that was given up are dropped.
    fn wait(&self, ids: &[u64], until: Instant, cancel: &AtomicBool) -> Outcome<(u64, Result<Value, Problem>)> {
        loop {
            if cancel.load(Ordering::Relaxed) {
                return Err(Trouble::Stopped);
            }
            if Instant::now() >= until {
                return Err(Trouble::Slow(Duration::ZERO));
            }
            match self.program.next(LOOK) {
                Err(()) => return Err(Trouble::Gone),
                Ok(None) => {}
                Ok(Some(Incoming::TooLong)) => return Err(Trouble::TooLong),
                Ok(Some(Incoming::Heard(Heard::Answer { id, result }))) if ids.contains(&id) => return Ok((id, result)),
                Ok(Some(Incoming::Heard(Heard::Answer { .. }))) => {}
                // A new server may not ask, and must not get an answer.
                Ok(Some(Incoming::Heard(Heard::Question { id, method }))) => {
                    if self.era == Era::Handshake {
                        self.tell(reply(&id, &method))?;
                    }
                }
            }
        }
    }
}
