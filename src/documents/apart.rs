//! Reads one document in a process of its own, which is this program with `--read-document`. The open file is its
//! input, so it never learns a path, and its output is the text as JSON.

use std::fs::File;
use std::io::{Read, Write};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{channel, RecvTimeoutError};
use std::time::{Duration, Instant};

use super::{text_of, Document, Kind, MOST_BYTES, MOST_TEXT};
use crate::program_family::{Family, Room};

const ASK: &str = "--read-document";
/// The reader itself stops earlier and gives what it has, see `pdf/mod.rs`. This is for one that hangs.
const LONGEST: Duration = Duration::from_secs(40);
const LOOK: Duration = Duration::from_millis(50);
/// JSON writes some letters as six.
const MOST_ANSWER: u64 = 6 * MOST_TEXT as u64;
/// For files with much inside each other.
const STACK: usize = 16 * 1024 * 1024;
#[cfg(not(windows))]
const MOST_MEMORY_KB: u64 = 1536 * 1024;

const BROKEN: &str = "it is damaged, or too large to read";

type Answer = Result<Document, String>;

/// `true` when that is what the program was started for, and it has nothing else to do.
pub fn done_if_asked() -> bool {
    let mut words = std::env::args().skip(1);
    if words.next().as_deref() != Some(ASK) {
        return false;
    }
    let Some(kind) = words.next().and_then(|word| Kind::named(&word)) else {
        return true;
    };
    let work = move || -> Option<()> {
        let mut bytes = Vec::new();
        std::io::stdin().lock().take(MOST_BYTES).read_to_end(&mut bytes).ok()?;
        let answer = serde_json::to_vec(&text_of(kind, bytes)).ok()?;
        std::io::stdout().lock().write_all(&answer).ok()
    };
    if let Ok(thread) = std::thread::Builder::new().stack_size(STACK).spawn(work) {
        // After a crash there is no answer, and that says enough.
        let _ = thread.join();
    }
    true
}

pub fn read(kind: Kind, file: File, cancel: &AtomicBool) -> Answer {
    // A test isn't this program. `tests/documents.rs` tries the real one.
    if cfg!(test) {
        return read_here(kind, file);
    }
    let program = std::env::current_exe().map_err(|error| error.to_string())?;
    ask(limited(&program), kind, file, cancel)
}

fn read_here(kind: Kind, mut file: File) -> Answer {
    let mut bytes = Vec::new();
    file.read_to_end(&mut bytes).map_err(|error| error.to_string())?;
    text_of(kind, bytes)
}

/// On Windows `Room::Document` holds the memory.
#[cfg(windows)]
fn limited(program: &std::path::Path) -> Command {
    Command::new(program)
}

#[cfg(not(windows))]
fn limited(program: &std::path::Path) -> Command {
    let mut command = Command::new("sh");
    command.arg("-c").arg(format!("ulimit -v {MOST_MEMORY_KB}; ulimit -c 0; exec \"$0\" \"$@\"")).arg(program);
    command
}

fn ask(mut command: Command, kind: Kind, file: File, cancel: &AtomicBool) -> Answer {
    command.args([ASK, kind.word()]).stdin(Stdio::from(file)).stdout(Stdio::piped()).stderr(Stdio::null());
    let mut family = Family::start(&mut command, Room::Document)?;
    let Some(output) = family.child.stdout.take() else {
        family.end();
        return Err(BROKEN.to_owned());
    };
    let (send, receive) = channel();
    std::thread::spawn(move || {
        let mut answer = Vec::new();
        let _ = output.take(MOST_ANSWER).read_to_end(&mut answer);
        let _ = send.send(answer);
    });
    let until = Instant::now() + LONGEST;
    let answer = loop {
        match receive.recv_timeout(LOOK) {
            Ok(answer) => break serde_json::from_slice(&answer).unwrap_or_else(|_| Err(BROKEN.to_owned())),
            Err(RecvTimeoutError::Disconnected) => break Err(BROKEN.to_owned()),
            Err(RecvTimeoutError::Timeout) if cancel.load(Ordering::Relaxed) => break Err("reading it was stopped".to_owned()),
            Err(RecvTimeoutError::Timeout) if Instant::now() > until => break Err("reading it took too long".to_owned()),
            Err(RecvTimeoutError::Timeout) => {}
        }
    };
    family.end();
    answer
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;

    /// A made-up reader.
    fn answer(script: &str, cancel: bool) -> Answer {
        let mut command = Command::new("sh");
        command.arg("-c").arg(script);
        ask(command, Kind::Word, File::open("/dev/null").unwrap(), &AtomicBool::new(cancel))
    }

    #[test]
    fn whatever_the_reader_does_there_is_an_answer() {
        let good = r#"echo '{"Ok":{"text":"Hi","pages":2,"more":false}}'"#;
        assert_eq!(answer(good, false), Ok(Document { text: "Hi".to_owned(), pages: Some(2), more: false }));
        assert_eq!(answer(r#"echo '{"Err":"it is bad"}'"#, false), Err("it is bad".to_owned()));
        for script in ["kill -9 $$", "echo nonsense", "exit 3"] {
            assert_eq!(answer(script, false), Err(BROKEN.to_owned()), "{script}");
        }
        let start = Instant::now();
        assert!(answer("sleep 30", true).unwrap_err().contains("stopped") && start.elapsed() < Duration::from_secs(5));
    }
}
