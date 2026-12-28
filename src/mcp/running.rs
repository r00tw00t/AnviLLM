//! The servers that run now. One starts with the first call that needs it, and goes on until it is
//! switched off or AnviLLM closes, because some keep a browser or a scene open between calls.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use super::program::Program;
use super::secrets::Values;
use super::server::Server;
use super::session::{Session, Trouble};

/// For ending by itself, before it is ended.
const POLITE: Duration = Duration::from_millis(1500);

#[derive(Default)]
struct Entry {
    /// Held during a call, so a second one waits.
    session: Mutex<Option<Session>>,
    /// The same program. It can be ended while a call is waiting for it.
    program: Mutex<Option<Arc<Program>>>,
    ended: AtomicBool,
}

static RUNNING: Mutex<Vec<(String, Arc<Entry>)>> = Mutex::new(Vec::new());
/// AnviLLM is closing, so nothing may start any more.
static CLOSED: AtomicBool = AtomicBool::new(false);

fn lock<T>(what: &Mutex<T>) -> MutexGuard<'_, T> {
    what.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Do something with a server, which is started first if it doesn't run.
pub fn with<T>(server: &Server, cancel: &AtomicBool, work: impl FnOnce(&mut Session) -> Result<T, Trouble>) -> Result<T, String> {
    let values = Values::of(server)?;
    let entry = {
        let mut running = lock(&RUNNING);
        match running.iter().find(|(name, _)| *name == server.name) {
            Some((_, entry)) => entry.clone(),
            None => {
                let entry = Arc::<Entry>::default();
                running.push((server.name.clone(), entry.clone()));
                entry
            }
        }
    };
    let mut place = lock(&entry.session);
    if place.as_ref().is_none_or(|session| session.program.is_gone()) {
        *place = None;
        let began = begin(server, &values, &entry, cancel);
        *place = Some(began.map_err(|(trouble, program)| {
            let reason = explain(&server.name, trouble, program.as_deref(), &values);
            // The next try begins from nothing.
            drop(program);
            lock(&entry.program).take();
            reason
        })?);
    }
    let session = place.as_mut().ok_or("It did not start.")?;
    let program = session.program.clone();
    let result = work(session);
    if matches!(result, Err(Trouble::Slow(_) | Trouble::Gone)) {
        // It hangs or is gone. The next call gets a fresh one.
        *place = None;
        lock(&entry.program).take();
    }
    result.map_err(|trouble| explain(&server.name, Failed::With(trouble), Some(&program), &values))
}

enum Failed {
    NotStarted(String),
    With(Trouble),
}

type Began = Result<Session, (Failed, Option<Arc<Program>>)>;

fn begin(server: &Server, values: &Values, entry: &Entry, cancel: &AtomicBool) -> Began {
    let mut old_way = false;
    loop {
        let program = Program::start(server, values).map_err(|problem| (Failed::NotStarted(problem), None))?;
        *lock(&entry.program) = Some(program.clone());
        // Looked at after it can be found, so that one of the two always ends it.
        if entry.ended.load(Ordering::SeqCst) || CLOSED.load(Ordering::SeqCst) {
            program.end(Instant::now());
            return Err((Failed::With(Trouble::Stopped), None));
        }
        match Session::open(program.clone(), old_way, cancel) {
            Ok(session) => return Ok(session),
            Err(Trouble::Gone) if !old_way && !entry.ended.load(Ordering::SeqCst) => old_way = true,
            Err(trouble) => return Err((Failed::With(trouble), Some(program))),
        }
    }
}

/// For the user and for the model. What the server wrote last says more than its silence.
fn explain(name: &str, failed: Failed, program: Option<&Program>, values: &Values) -> String {
    let (text, words) = match failed {
        Failed::NotStarted(problem) => (format!("{name} did not start: {problem}"), false),
        Failed::With(Trouble::Stopped) => (format!("{name} was stopped."), false),
        Failed::With(Trouble::Slow(most)) if most.is_zero() => (format!("{name} did not answer."), true),
        Failed::With(Trouble::Slow(most)) => (format!("{name} did not answer within {} seconds, so it was ended.", most.as_secs()), true),
        Failed::With(Trouble::Gone) => (format!("{name} has ended by itself."), true),
        Failed::With(Trouble::TooLong) => (format!("The answer of {name} was too long."), false),
        Failed::With(Trouble::Said(problem)) => (format!("{name} says: {}", problem.message), false),
        Failed::With(Trouble::Strange(what)) => (format!("{name} can't be used: {what}."), true),
    };
    let last = program.filter(|_| words).map(Program::last_words).filter(|last| !last.is_empty());
    let text = last.map_or(text.clone(), |last| format!("{text}\n{last}"));
    values.take_out_of(super::answer::visible(&text))
}

pub fn is_running(name: &str) -> bool {
    let entry = lock(&RUNNING).iter().find(|(known, _)| known == name).map(|(_, entry)| entry.clone());
    entry.is_some_and(|entry| lock(&entry.program).as_ref().is_some_and(|program| !program.is_gone()))
}

/// Doesn't wait for it.
pub fn stop(name: &str) {
    let mut running = lock(&RUNNING);
    let Some(at) = running.iter().position(|(known, _)| known == name) else { return };
    let (_, entry) = running.swap_remove(at);
    entry.ended.store(true, Ordering::SeqCst);
    let program = lock(&entry.program).take();
    if let Some(program) = program {
        std::thread::spawn(move || program.end(Instant::now() + POLITE));
    }
}

/// When AnviLLM closes. Takes no longer than one server may.
pub fn stop_all() {
    CLOSED.store(true, Ordering::SeqCst);
    let entries = std::mem::take(&mut *lock(&RUNNING));
    let programs: Vec<_> = entries.iter().filter_map(|(_, entry)| {
        entry.ended.store(true, Ordering::SeqCst);
        lock(&entry.program).take()
    }).collect();
    for program in &programs {
        program.close();
    }
    let until = Instant::now() + POLITE;
    for program in programs {
        program.end(until);
    }
}
