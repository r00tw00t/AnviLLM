//! Loads one large file over several connections at once, because a single one is often much
//! slower than the line. Notes beside the file say what is there of each piece, so all of them
//! go on where they were.

use std::io::{Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering::Relaxed};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};

use super::fetch::{Doing, Ended, Tell};
use crate::from_strata::download::{self, Failed};

pub const AT_ONCE: usize = 8;
/// Between two tries on a broken connection. The last one again and again.
const PAUSES: [u64; 5] = [1, 3, 10, 20, 30];
/// So many tries in a row while nothing came at all, which is about 15 minutes.
const TRIES: usize = 30;
const LOOK: Duration = Duration::from_millis(100);
/// So much is lost at most when the computer loses its power.
const NOTE: Duration = Duration::from_secs(5);

#[derive(Serialize, Deserialize)]
struct Notes {
    size: u64,
    piece: u64,
    /// The bytes that are there from the start of each piece.
    have: Vec<u64>,
}

fn notes_of(part: &Path) -> PathBuf {
    part.with_added_extension("json")
}

fn read(part: &Path, size: u64, piece: u64) -> Vec<u64> {
    let nothing = || vec![0; size.div_ceil(piece) as usize];
    let text = std::fs::read_to_string(notes_of(part)).ok().filter(|_| part.is_file());
    let notes = text.and_then(|text| serde_json::from_str::<Notes>(&text).ok());
    let right = |notes: &Notes| {
        let fits = |(at, &have): (usize, &u64)| have <= length(at, size, piece);
        (notes.size, notes.piece, notes.have.len()) == (size, piece, nothing().len()) && notes.have.iter().enumerate().all(fits)
    };
    notes.filter(right).map_or_else(nothing, |notes| notes.have)
}

fn length(at: usize, size: u64, piece: u64) -> u64 {
    piece.min(size - at as u64 * piece)
}

/// Bytes that have arrived already.
pub fn there(part: &Path, size: u64, piece: u64) -> u64 {
    read(part, size, piece).iter().sum()
}

/// Throws the notes away.
pub fn forget(part: &Path) -> std::io::Result<()> {
    match std::fs::remove_file(notes_of(part)) {
        Err(error) if error.kind() != std::io::ErrorKind::NotFound => Err(error),
        _ => Ok(()),
    }
}

struct Work<'a> {
    address: &'a str,
    part: &'a Path,
    size: u64,
    piece: u64,
    agent: ureq::Agent,
    have: Vec<AtomicU64>,
    /// The next piece that nobody has taken.
    next: AtomicUsize,
    /// Connections that wait for another try.
    waiting: AtomicUsize,
    stop: AtomicBool,
    problem: Mutex<Option<String>>,
}

impl Work<'_> {
    fn done(&self) -> u64 {
        self.have.iter().map(|have| have.load(Relaxed)).sum()
    }

    fn fail(&self, problem: String) {
        self.problem.lock().unwrap().get_or_insert(problem);
        self.stop.store(true, Relaxed);
    }

    /// One connection: takes piece after piece.
    fn run(&self) {
        loop {
            let at = self.next.fetch_add(1, Relaxed);
            if at >= self.have.len() || self.stop.load(Relaxed) {
                return;
            }
            self.bring(at);
        }
    }

    fn bring(&self, at: usize) {
        let (mut in_vain, mut seen) = (0, self.done());
        while !self.stop.load(Relaxed) {
            let problem = match self.attempt(at) {
                Ok(_) => return,
                Err(Failed::ForGood(problem)) => return self.fail(format!("The download can't continue: {problem}.")),
                Err(Failed::Connection(problem)) => problem,
            };
            // What the other connections bring counts too.
            let done = self.done();
            in_vain = if done > seen { 0 } else { in_vain + 1 };
            seen = done;
            if in_vain == TRIES {
                let kept = "What has been downloaded is kept. Press Download to resume.";
                return self.fail(format!("The connection could not be restored ({problem}). {kept}"));
            }
            self.waiting.fetch_add(1, Relaxed);
            let until = Instant::now() + Duration::from_secs(PAUSES[in_vain.min(PAUSES.len() - 1)]);
            while Instant::now() < until && !self.stop.load(Relaxed) {
                std::thread::sleep(LOOK);
            }
            self.waiting.fetch_sub(1, Relaxed);
        }
    }

    fn attempt(&self, at: usize) -> Result<bool, Failed> {
        let have = &self.have[at];
        let (start, length) = (at as u64 * self.piece, length(at, self.size, self.piece));
        let from = have.load(Relaxed);
        if from == length {
            return Ok(true);
        }
        let disk = |error: std::io::Error| Failed::ForGood(format!("{} can't be written: {error}", self.part.display()));
        let mut file = std::fs::OpenOptions::new().write(true).open(self.part).map_err(disk)?;
        file.seek(SeekFrom::Start(start + from)).map_err(disk)?;
        download::load(&self.agent, self.address, start + from, start + length, &mut |bytes| {
            file.write_all(bytes)?;
            have.fetch_add(bytes.len() as u64, Relaxed);
            Ok(!self.stop.load(Relaxed))
        })
    }

    /// First the file has to be on the drive, then the notes about it.
    fn note(&self, file: &std::fs::File) -> std::io::Result<()> {
        let have = self.have.iter().map(|have| have.load(Relaxed)).collect();
        file.sync_data()?;
        let notes = Notes { size: self.size, piece: self.piece, have };
        let (place, new) = (notes_of(self.part), self.part.with_added_extension("new"));
        std::fs::write(&new, serde_json::to_string(&notes)?)?;
        std::fs::rename(new, place)
    }
}

/// Loads what is missing of `address` into `part`.
pub fn load(address: &str, part: &Path, size: u64, piece: u64, tell: Tell) -> Result<(), Ended> {
    let disk = |error: std::io::Error| Ended::Problem(format!("{} can't be written: {error}", part.display()));
    let have = read(part, size, piece);
    let fresh = have.iter().all(|&have| have == 0);
    let file = std::fs::OpenOptions::new().create(true).write(true).truncate(fresh).open(part).map_err(disk)?;
    let work = Work {
        address,
        part,
        size,
        piece,
        agent: download::agent(address, AT_ONCE),
        have: have.into_iter().map(AtomicU64::new).collect(),
        next: AtomicUsize::new(0),
        waiting: AtomicUsize::new(0),
        stop: AtomicBool::new(false),
        problem: Mutex::new(None),
    };
    let mut wanted = true;
    std::thread::scope(|threads| {
        let connections: Vec<_> = (0..AT_ONCE).map(|_| threads.spawn(|| work.run())).collect();
        let mut noted = Instant::now();
        while connections.iter().any(|connection| !connection.is_finished()) {
            let open = connections.iter().filter(|connection| !connection.is_finished()).count();
            let waits = work.waiting.load(Relaxed) >= open.max(1);
            if wanted && !tell(if waits { Doing::Waiting } else { Doing::Loading }, work.done()) {
                wanted = false;
                work.stop.store(true, Relaxed);
            }
            if noted.elapsed() > NOTE {
                if let Err(error) = work.note(&file) {
                    work.fail(format!("The download can't continue: {error}."));
                }
                noted = Instant::now();
            }
            std::thread::sleep(LOOK);
        }
    });
    let noted = work.note(&file);
    if let Some(problem) = work.problem.into_inner().unwrap() {
        return Err(Ended::Problem(problem));
    }
    noted.map_err(disk)?;
    if wanted { Ok(()) } else { Err(Ended::Stopped) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn notes_that_dont_fit_count_for_nothing() {
        let part = std::env::temp_dir().join(format!("anvillm-pieces-{}.part", std::process::id()));
        std::fs::write(&part, "").unwrap();
        let note = |text: &str| std::fs::write(notes_of(&part), text).unwrap();
        note(r#"{"size": 25, "piece": 10, "have": [10, 3, 5]}"#);
        assert_eq!(there(&part, 25, 10), 18);
        assert_eq!((there(&part, 26, 10), there(&part, 25, 5)), (0, 0), "of another file");
        note(r#"{"size": 25, "piece": 10, "have": [10, 3, 6]}"#);
        assert_eq!(there(&part, 25, 10), 0, "more than there can be");
        note(r#"{"size": 25, "pie"#);
        assert_eq!(there(&part, 25, 10), 0);
        std::fs::remove_file(&part).unwrap();
        note(r#"{"size": 25, "piece": 10, "have": [10, 3, 5]}"#);
        assert_eq!(there(&part, 25, 10), 0, "the file itself is gone");
        forget(&part).unwrap();
        forget(&part).unwrap();
    }
}
