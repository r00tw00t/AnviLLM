//! Loads the one file and goes on where it stopped the last time. It gets nowhere before its
//! SHA-256 is right.

use std::fs::{File, OpenOptions};
use std::io::{Read, Write};
use std::path::Path;
use std::sync::mpsc::RecvTimeoutError;
use std::time::Duration;

use sha2::{Digest, Sha256};

use super::Source;
use crate::cloud::address::Address;
use crate::cloud::http::{start, Ask, Failure, Piece};

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Doing {
    Loading,
    Checking,
    Unpacking,
}

/// How often it asks whether to go on while nothing arrives.
const LOOK: Duration = Duration::from_millis(100);

/// Said when `tell` didn't want to go on.
pub const STOPPED: &str = "Stopped";

/// The name while it is on its way. Parts of two versions never mix.
pub fn part(source: &Source) -> String {
    format!("{}.part", source.version)
}

pub fn load(source: &Source, part: &Path, tell: &mut dyn FnMut(Doing, u64) -> bool) -> Result<(), String> {
    let mut have = std::fs::metadata(part).map_or(0, |part| part.len());
    if have > source.bytes {
        std::fs::remove_file(part).map_err(cant)?;
        have = 0;
    }
    if have < source.bytes {
        arrive(source, part, have, tell)?;
    }
    if !is_right(source, part, tell)? {
        std::fs::remove_file(part).map_err(cant)?;
        return Err("The download was damaged and has been deleted. Try again".to_owned());
    }
    Ok(())
}

fn arrive(source: &Source, part: &Path, have: u64, tell: &mut dyn FnMut(Doing, u64) -> bool) -> Result<(), String> {
    let mut headers = Vec::new();
    if have > 0 {
        headers.push(("Range", format!("bytes={have}-")));
    }
    let running = start(Ask { address: Address::read(&source.address)?, method: "GET", path: "", headers, body: Vec::new() });
    let (mut file, mut done) = (None, have);
    loop {
        let piece = match running.pieces.recv_timeout(LOOK) {
            Ok(piece) => piece,
            Err(RecvTimeoutError::Timeout) if tell(Doing::Loading, done) => continue,
            Err(RecvTimeoutError::Timeout) => return Err(STOPPED.to_owned()),
            Err(RecvTimeoutError::Disconnected) => Err(Failure::Broken),
        };
        match piece.map_err(words)? {
            Piece::Head { status, .. } => {
                // A server that doesn't know parts sends everything again.
                let goes_on = status == 206 && have > 0;
                if status != 200 && !goes_on {
                    return Err(format!("The server returned error {status}"));
                }
                let mut open = OpenOptions::new();
                open.create(true).write(true).append(goes_on).truncate(!goes_on);
                file = Some(open.open(part).map_err(cant)?);
                done = if goes_on { have } else { 0 };
            }
            Piece::Data(data) => {
                done += data.len() as u64;
                if done > source.bytes {
                    return Err("The server sent an unexpected answer".to_owned());
                }
                file.as_mut().ok_or("The server sent an unexpected answer")?.write_all(&data).map_err(cant)?;
            }
            Piece::End => break,
        }
        if !tell(Doing::Loading, done) {
            return Err(STOPPED.to_owned());
        }
    }
    if done < source.bytes { Err(words(Failure::Broken)) } else { Ok(()) }
}

fn is_right(source: &Source, part: &Path, tell: &mut dyn FnMut(Doing, u64) -> bool) -> Result<bool, String> {
    let mut file = File::open(part).map_err(cant)?;
    let (mut hash, mut buffer, mut done) = (Sha256::new(), vec![0; 1 << 20], 0);
    loop {
        if !tell(Doing::Checking, done) {
            return Err(STOPPED.to_owned());
        }
        match file.read(&mut buffer).map_err(cant)? {
            0 => break,
            count => {
                hash.update(&buffer[..count]);
                done += count as u64;
            }
        }
    }
    let found: String = hash.finalize().iter().map(|byte| format!("{byte:02x}")).collect();
    Ok(found == source.sha256)
}

fn cant(error: std::io::Error) -> String {
    format!("The file can't be read or written ({error})")
}

fn words(failure: Failure) -> String {
    match failure {
        Failure::Offline => "There is no internet connection".to_owned(),
        Failure::NotReached => "The server can't be reached".to_owned(),
        Failure::Slow => "The server took too long to answer".to_owned(),
        Failure::NotSafe => "The connection isn't secure, so nothing was downloaded".to_owned(),
        Failure::Broken => "The connection was lost. What has been downloaded is kept".to_owned(),
        Failure::Other(number) => format!("The connection failed ({number})"),
    }
}
