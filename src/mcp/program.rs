//! A running server: its process and the three threads that talk with it. They sleep until something
//! comes, and their stacks are small. Whatever the server does, nobody here waits for it without an end.

use std::io::{BufRead, BufReader, Read, Write};
use std::process::{ChildStderr, ChildStdin, ChildStdout, Command, Stdio};
use std::sync::mpsc::{channel, sync_channel, Receiver, Sender, SyncSender};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use super::find::find;
use super::protocol::{hear, Heard};
use super::secrets::Values;
use super::server::Server;
use crate::program_family::{Family, Room};
use crate::tools::ENVIRONMENT;

/// Longer than any answer with a picture should be.
const LONGEST_LINE: u64 = 16 * 1024 * 1024;
/// Kept from what it writes about its own state, for when it fails.
const LAST_WORDS: usize = 1500;
const STACK: usize = 256 * 1024;
/// What a server with a window, or with a browser, needs to know on Linux.
const ON_LINUX: &str = "USER LOGNAME SHELL LANG LC_ALL TERM TMPDIR DISPLAY WAYLAND_DISPLAY XAUTHORITY XDG_RUNTIME_DIR \
    XDG_SESSION_TYPE XDG_DATA_HOME XDG_CONFIG_HOME XDG_CACHE_HOME DBUS_SESSION_BUS_ADDRESS LD_LIBRARY_PATH";

/// Nothing more comes once the channel is closed.
pub enum Incoming {
    Heard(Heard),
    TooLong,
}

pub struct Program {
    input: Mutex<Option<Sender<String>>>,
    incoming: Mutex<Receiver<Incoming>>,
    family: Mutex<Family>,
    last_words: Arc<Mutex<Vec<u8>>>,
}

fn lock<T>(what: &Mutex<T>) -> MutexGuard<'_, T> {
    what.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Program {
    pub fn start(server: &Server, values: &Values) -> Result<Arc<Self>, String> {
        let known = |name: &str| ENVIRONMENT.split_whitespace().chain(ON_LINUX.split_whitespace()).any(|known| known.eq_ignore_ascii_case(name));
        let mut command = Command::new(find(&server.command)?);
        command
            .args(&server.arguments)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            // Keys and tokens of the user's other programs are none of its business.
            .env_clear()
            .envs(std::env::vars_os().filter(|(name, _)| known(&name.to_string_lossy())))
            .envs(values.iter().map(|(name, value)| (name, value)));
        let home = || std::env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" }).map(Into::into);
        if let Some(folder) = server.folder.clone().or_else(home).filter(|folder| server.folder.is_some() || folder.is_dir()) {
            if !folder.is_dir() {
                return Err(format!("Its folder {} is not there.", folder.display()));
            }
            command.current_dir(folder);
        }
        let mut family = Family::start(&mut command, Room::Server)?;
        let pipes = (family.child.stdin.take(), family.child.stdout.take(), family.child.stderr.take());
        let (Some(input), Some(output), Some(errors)) = pipes else {
            family.end();
            return Err("It can't be talked to.".to_owned());
        };
        let (send, to_write) = channel();
        // When nobody listens the server has to wait, so it can't fill the memory.
        let (tell, incoming) = sync_channel(8);
        let last_words = Arc::<Mutex<Vec<u8>>>::default();
        let words = last_words.clone();
        let threads = [
            thread("mcp-write", move || write(input, &to_write)),
            thread("mcp-read", move || read(output, &tell)),
            thread("mcp-errors", move || keep_end(errors, &words)),
        ];
        let program = Self { input: Mutex::new(Some(send)), incoming: Mutex::new(incoming), family: Mutex::new(family), last_words };
        threads.into_iter().collect::<std::io::Result<()>>().map_err(|error| error.to_string())?;
        Ok(Arc::new(program))
    }

    /// False when it is gone.
    pub fn send(&self, message: String) -> bool {
        lock(&self.input).as_ref().is_some_and(|input| input.send(message).is_ok())
    }

    /// `None`: nothing came in this time. An error: nothing will come any more.
    pub fn next(&self, wait: Duration) -> Result<Option<Incoming>, ()> {
        use std::sync::mpsc::RecvTimeoutError::{Disconnected, Timeout};
        match lock(&self.incoming).recv_timeout(wait) {
            Ok(incoming) => Ok(Some(incoming)),
            Err(Timeout) => Ok(None),
            Err(Disconnected) => Err(()),
        }
    }

    pub fn is_gone(&self) -> bool {
        lock(&self.input).is_none() || !matches!(lock(&self.family).child.try_wait(), Ok(None))
    }

    /// What it wrote last about its own state.
    pub fn last_words(&self) -> String {
        String::from_utf8_lossy(&lock(&self.last_words)).trim().to_owned()
    }

    /// The polite way to ask it to end.
    pub fn close(&self) {
        lock(&self.input).take();
    }

    /// Ends it with everything it has started, at the latest at this time.
    pub fn end(&self, until: Instant) {
        self.close();
        let mut family = lock(&self.family);
        while matches!(family.child.try_wait(), Ok(None)) && Instant::now() < until {
            std::thread::sleep(Duration::from_millis(15));
        }
        family.end();
    }
}

/// So that no way out leaves a process behind.
impl Drop for Program {
    fn drop(&mut self) {
        self.end(Instant::now());
    }
}

fn thread(name: &str, work: impl FnOnce() + Send + 'static) -> std::io::Result<()> {
    std::thread::Builder::new().name(name.to_owned()).stack_size(STACK).spawn(work).map(drop)
}

/// A server that doesn't read holds up only this thread. Its input is closed at the end.
fn write(mut input: ChildStdin, messages: &Receiver<String>) {
    for mut message in messages {
        message.push('\n');
        if input.write_all(message.as_bytes()).and_then(|()| input.flush()).is_err() {
            return;
        }
    }
}

fn read(output: ChildStdout, tell: &SyncSender<Incoming>) {
    let mut output = BufReader::new(output);
    let mut line = Vec::new();
    loop {
        line.clear();
        // A long answer doesn't keep its memory.
        line.shrink_to(8 * 1024);
        match output.by_ref().take(LONGEST_LINE).read_until(b'\n', &mut line) {
            Ok(1..) => {}
            _ => return,
        }
        let incoming = if line.len() as u64 == LONGEST_LINE && !line.ends_with(b"\n") {
            if skip_line(&mut output).is_err() {
                return;
            }
            Some(Incoming::TooLong)
        } else {
            hear(&line).map(Incoming::Heard)
        };
        if incoming.is_some_and(|incoming| tell.send(incoming).is_err()) {
            return;
        }
    }
}

fn skip_line(output: &mut impl BufRead) -> std::io::Result<()> {
    loop {
        let piece = output.fill_buf()?;
        if piece.is_empty() {
            return Ok(());
        }
        let end = piece.iter().position(|&letter| letter == b'\n');
        let length = end.map_or(piece.len(), |at| at + 1);
        output.consume(length);
        if end.is_some() {
            return Ok(());
        }
    }
}

fn keep_end(mut errors: ChildStderr, words: &Mutex<Vec<u8>>) {
    let mut piece = [0; 2048];
    while let Ok(length @ 1..) = errors.read(&mut piece) {
        let mut words = lock(words);
        words.extend_from_slice(&piece[..length]);
        let more = words.len().saturating_sub(LAST_WORDS);
        words.drain(..more);
    }
}
