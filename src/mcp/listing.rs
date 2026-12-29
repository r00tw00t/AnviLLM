//! Asks a server for its tools while the window goes on: after it was added, and when the user wants to
//! look again.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{channel, Receiver, TryRecvError};
use std::sync::Arc;

use super::server::{Listed, Server};
use super::{running, Mcp};

pub struct Asked {
    pub(super) name: String,
    /// The configuration that was asked. A result of another one is not used.
    config: Server,
    answer: Receiver<Result<Vec<Listed>, String>>,
    cancel: Arc<AtomicBool>,
}

/// The user has gone on to something else, or the server has.
impl Drop for Asked {
    fn drop(&mut self) {
        self.cancel.store(true, Ordering::Relaxed);
    }
}

impl Mcp {
    /// Starts the server for as long as that takes. `ready` is called on another thread, when it is time
    /// for [`Mcp::take_answers`].
    pub fn ask_for_tools(&mut self, at: usize, ready: impl FnOnce() + Send + 'static) {
        let Some(server) = self.servers.get(at).cloned() else { return };
        self.problems.remove(&server.name);
        let (send, answer) = channel();
        let cancel = Arc::<AtomicBool>::default();
        self.asked.retain(|asked| asked.name != server.name);
        self.asked.push(Asked { name: server.name.clone(), config: server.clone(), answer, cancel: cancel.clone() });
        std::thread::spawn(move || {
            let _ = send.send(list(&server, &cancel));
            ready();
        });
    }

    pub fn is_asked(&self, name: &str) -> bool {
        self.asked.iter().any(|asked| asked.name == name)
    }

    /// Whether something has arrived.
    pub fn take_answers(&mut self) -> bool {
        let mut arrived = Vec::new();
        self.asked.retain(|asked| match asked.answer.try_recv() {
            Err(TryRecvError::Empty) => true,
            Err(TryRecvError::Disconnected) => false,
            Ok(answer) => {
                arrived.push((asked.name.clone(), asked.config.clone(), answer));
                false
            }
        });
        let some = !arrived.is_empty();
        for (name, config, answer) in arrived {
            let current = self.servers.iter().position(|server| server.name == name && server.starts_like(&config));
            match answer {
                Ok(tools) => {
                    if let Some(at) = current {
                        self.servers[at].tools = tools;
                    }
                }
                Err(problem) => {
                    if current.is_some() {
                        drop(self.problems.insert(name, problem));
                    }
                }
            }
        }
        some
    }
}

/// It only stays when a chat keeps it. The claim goes with this function, even when it is cancelled.
fn list(server: &Server, cancel: &AtomicBool) -> Result<Vec<Listed>, String> {
    running::with_listed(server, cancel, |session| session.tools(cancel))
}
