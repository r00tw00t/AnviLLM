//! The servers that run now. One starts with the first call that needs it, and goes on until it is
//! switched off or AnviLLM closes, because some keep a browser or a scene open between calls.

use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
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
    /// A chat has used it, so it stays until it is switched off or the window closes.
    kept: AtomicBool,
    /// Chat calls that claimed it but have not been accepted yet.
    pending: AtomicUsize,
    /// Listings that are using it right now. A temporary one stops when the last one ends.
    listings: AtomicUsize,
}

static RUNNING: Mutex<Vec<(String, Arc<Entry>)>> = Mutex::new(Vec::new());
/// AnviLLM is closing, so nothing may start any more.
static CLOSED: AtomicBool = AtomicBool::new(false);

fn lock<T>(what: &Mutex<T>) -> MutexGuard<'_, T> {
    what.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Finds the entry, or makes it, and notes who uses it.
fn claim(name: &str, keep: bool) -> Arc<Entry> {
    let mut running = lock(&RUNNING);
    let entry = match running.iter().find(|(known, _)| known == name) {
        Some((_, entry)) => entry.clone(),
        None => {
            let entry = Arc::<Entry>::default();
            running.push((name.to_owned(), entry.clone()));
            entry
        }
    };
    if keep {
        entry.pending.fetch_add(1, Ordering::SeqCst);
    } else {
        entry.listings.fetch_add(1, Ordering::SeqCst);
    }
    entry
}

/// A listing's temporary claim, released however it ends.
struct Listing {
    name: String,
    entry: Arc<Entry>,
}

impl Listing {
    fn new(name: &str) -> (Self, Arc<Entry>) {
        let entry = claim(name, false);
        (Self { name: name.to_owned(), entry: entry.clone() }, entry)
    }
}

impl Drop for Listing {
    fn drop(&mut self) {
        let mut running = lock(&RUNNING);
        let Some(at) = running.iter().position(|(known, entry)| *known == self.name && Arc::ptr_eq(entry, &self.entry)) else { return };
        let entry = &running[at].1;
        let left = entry.listings.fetch_sub(1, Ordering::SeqCst).saturating_sub(1);
        if left != 0 || entry.kept.load(Ordering::SeqCst) || entry.pending.load(Ordering::SeqCst) != 0 {
            return;
        }
        let (_, entry) = running.swap_remove(at);
        entry.ended.store(true, Ordering::SeqCst);
        let program = lock(&entry.program).take();
        drop(running);
        if let Some(program) = program {
            std::thread::spawn(move || program.end(Instant::now() + POLITE));
        }
    }
}

/// Do something with a server, which is started first if it doesn't run.
#[cfg(test)]
pub fn with<T>(server: &Server, cancel: &AtomicBool, work: impl FnOnce(&mut Session) -> Result<T, Trouble>) -> Result<T, String> {
    with_checked(server, cancel, || Ok(()), work)
}

/// The same, but only while `check` agrees at the moment the session is taken.
pub fn with_checked<T>(
    server: &Server,
    cancel: &AtomicBool,
    check: impl Fn() -> Result<(), String>,
    work: impl FnOnce(&mut Session) -> Result<T, Trouble>,
) -> Result<T, String> {
    if cancel.load(Ordering::Relaxed) {
        return Err(format!("{} was stopped.", server.name));
    }
    let entry = claim(&server.name, true);
    let result = use_entry(&entry, server, cancel, true, check, work);
    release_pending(&server.name, &entry);
    result
}

/// A chat call that never ran does not keep a temporary server running.
fn release_pending(name: &str, entry: &Arc<Entry>) {
    let program = {
        let mut running = lock(&RUNNING);
        let left = entry.pending.fetch_sub(1, Ordering::SeqCst).saturating_sub(1);
        if left != 0 || entry.kept.load(Ordering::SeqCst) || entry.listings.load(Ordering::SeqCst) != 0 {
            return;
        }
        let Some(at) = running.iter().position(|(known, held)| *known == name && Arc::ptr_eq(held, entry)) else { return };
        let (_, entry) = running.swap_remove(at);
        entry.ended.store(true, Ordering::SeqCst);
        let program = lock(&entry.program).take();
        program
    };
    if let Some(program) = program {
        std::thread::spawn(move || program.end(Instant::now() + POLITE));
    }
}

/// The same for a listing: the server only stays while it was kept by a chat or another listing.
pub fn with_listed<T>(server: &Server, cancel: &AtomicBool, work: impl FnOnce(&mut Session) -> Result<T, Trouble>) -> Result<T, String> {
    if cancel.load(Ordering::Relaxed) {
        return Err(format!("{} was stopped.", server.name));
    }
    let (_listing, entry) = Listing::new(&server.name);
    use_entry(&entry, server, cancel, false, || Ok(()), work)
}

fn use_entry<T>(
    entry: &Arc<Entry>,
    server: &Server,
    cancel: &AtomicBool,
    keep: bool,
    check: impl Fn() -> Result<(), String>,
    work: impl FnOnce(&mut Session) -> Result<T, Trouble>,
) -> Result<T, String> {
    let values = Values::of(server)?;
    let mut place = lock(&entry.session);
    if entry.ended.load(Ordering::SeqCst) || CLOSED.load(Ordering::SeqCst) || cancel.load(Ordering::Relaxed) {
        return Err(format!("{} was stopped.", server.name));
    }
    check()?;
    if place.as_ref().is_none_or(|session| session.program.is_gone()) {
        *place = None;
        let began = begin(server, &values, entry, cancel);
        *place = Some(began.map_err(|(trouble, program)| {
            let reason = explain(&server.name, trouble, program.as_deref(), &values);
            // The next try begins from nothing.
            drop(program);
            lock(&entry.program).take();
            reason
        })?);
    }
    let session = place.as_mut().ok_or("It did not start.")?;
    // Startup can take long, so the route may have been switched off meanwhile.
    check()?;
    if keep {
        entry.kept.store(true, Ordering::SeqCst);
    }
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
        if cancel.load(Ordering::Relaxed) || entry.ended.load(Ordering::SeqCst) || CLOSED.load(Ordering::SeqCst) {
            return Err((Failed::With(Trouble::Stopped), None));
        }
        let program = Program::start(server, values).map_err(|problem| (Failed::NotStarted(problem), None))?;
        *lock(&entry.program) = Some(program.clone());
        // Looked at after it can be found, so that one of the two always ends it.
        if entry.ended.load(Ordering::SeqCst) || CLOSED.load(Ordering::SeqCst) || cancel.load(Ordering::Relaxed) {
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
