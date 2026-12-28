//! Asks GitHub for the newest version. The question holds nothing about the user, the computer or
//! the version that is running: the comparing happens here.

use std::sync::mpsc::RecvTimeoutError;
use std::time::{Duration, Instant};

use serde_json::Value;

use super::version::Version;
use crate::cloud::address::Address;
use crate::cloud::http::{start, Ask, Failure, Piece};

/// A cloud model may think for minutes, but somebody waits for this beside a button.
const LONGEST: Duration = Duration::from_secs(20);
/// An answer has about 10 KB, most of it the words about the version.
const MOST_BYTES: usize = 1 << 20;

const STRANGE: &str = "GitHub sent an unexpected answer. Try again later.";

/// This waits, so it needs a thread of its own.
pub fn newest(address: &str) -> Result<Version, String> {
    let headers = vec![("Accept", "application/vnd.github+json".to_owned())];
    let ask = Ask { address: Address::read(address)?, method: "GET", path: "", headers, body: Vec::new() };
    let until = Instant::now() + LONGEST;
    let running = start(ask);
    let (mut status, mut body) = (0, Vec::new());
    loop {
        let piece = match running.pieces.recv_timeout(until.saturating_duration_since(Instant::now())) {
            Ok(piece) => piece.map_err(no_answer)?,
            Err(RecvTimeoutError::Timeout) => return Err(no_answer(Failure::Slow)),
            Err(RecvTimeoutError::Disconnected) => return Err(no_answer(Failure::Broken)),
        };
        match piece {
            Piece::Head { status: number, .. } => status = number,
            Piece::Data(bytes) if body.len() + bytes.len() > MOST_BYTES => return Err(STRANGE.to_owned()),
            Piece::Data(bytes) => body.extend(bytes),
            Piece::End => break,
        }
    }
    read(status, &body)
}

fn read(status: u16, body: &[u8]) -> Result<Version, String> {
    match status {
        200 => {
            let about: Value = serde_json::from_slice(body).unwrap_or_default();
            about["tag_name"].as_str().and_then(Version::read).ok_or_else(|| STRANGE.to_owned())
        }
        // GitHub answers 60 such questions an hour for each internet connection.
        403 | 429 => Err("GitHub has temporarily limited requests from this internet connection. Try again in an hour.".to_owned()),
        500..=599 => Err("GitHub has a problem right now. Try again later.".to_owned()),
        _ => Err(format!("GitHub couldn't find the latest version (error {status}).")),
    }
}

fn no_answer(failure: Failure) -> String {
    match failure {
        Failure::Offline | Failure::NotReached => "GitHub can't be reached. You may be offline. AnviLLM works without internet.",
        Failure::Slow => "GitHub took too long to answer. Try again later.",
        Failure::NotSafe => "The connection to GitHub isn't secure, so it was closed.",
        Failure::Broken => "The connection to GitHub was lost. Try again.",
        Failure::Other(number) => return format!("GitHub can't be reached (error {number})."),
    }
    .to_owned()
}
