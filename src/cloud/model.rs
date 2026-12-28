//! A cloud model behind the same connection as the one on this computer. It talks to the network only while it
//! answers a message.

use std::cell::Cell;
use std::sync::mpsc::RecvTimeoutError;
use std::time::{Duration, Instant};

use super::body::body;
use super::http::{self, Ask, Piece};
use super::key::{self, Key};
use super::limits;
use super::problem;
use super::service::{is_command_code, Service};
use super::stream::{Answer, Lines, Out};
use crate::context::tokens;
use crate::effort::Offered;
use crate::engine::{Info, Job, Link, Model, Usage};

/// How often it looks whether the user has pressed stop.
const LOOK: Duration = Duration::from_millis(50);

pub struct CloudModel {
    service: Service,
    key: Option<Key>,
    /// The service has refused something that not everyone understands.
    simple: Cell<bool>,
}

impl CloudModel {
    pub fn new(service: Service, key: Option<Key>) -> Self {
        Self { service, key, simple: Cell::new(false) }
    }
}

impl Model for CloudModel {
    fn name(&self) -> String {
        self.service.name.clone()
    }

    fn cloud(&self) -> Option<String> {
        Some(self.service.host())
    }

    fn origin(&self) -> Option<String> {
        Some(self.service.origin())
    }

    fn run(mut self: Box<Self>, link: Link) -> Result<(), String> {
        self.key = self.key.or_else(|| key::load(&self.service.place().ok()?));
        let info = Info { context_tokens: self.service.context, pictures: self.service.pictures, efforts: Offered::ALL };
        link.serve(info, |job| self.answer(job));
        Ok(())
    }
}

/// How a request ended.
enum End {
    Done(Usage),
    Refused { status: u16, body: Vec<u8>, retry_after: Option<u32> },
}

impl CloudModel {
    fn answer(&self, job: &Job) -> Result<Usage, String> {
        loop {
            let (status, body, retry_after) = match self.ask(job)? {
                End::Done(usage) => return Ok(usage),
                End::Refused { status, body, retry_after } => (status, body, retry_after),
            };
            if matches!(status, 400 | 422) && !self.simple.get() && about_extras(&body) {
                self.simple.set(true);
                continue;
            }
            return Err(problem::refused(status, &body, retry_after, &self.service.host(), self.key.as_ref()));
        }
    }

    fn headers(&self, conversation: &str) -> Vec<(&'static str, String)> {
        let mut headers = vec![("Content-Type", "application/json".to_owned()), ("Accept", "text/event-stream".to_owned())];
        headers.extend(self.key.as_ref().map(|key| ("Authorization", key.header())));
        if is_command_code(&self.service.address) {
            headers.push(("CommandCode-Session-Id", conversation.to_owned()));
            headers.extend(self.service.private.then(|| ("x-cmd-zdr", "1".to_owned())));
        }
        headers
    }

    fn ask(&self, job: &Job) -> Result<End, String> {
        let host = self.service.host();
        if self.key.is_none() && !self.service.place()?.is_here() {
            return Err(format!("There is no API key for {host}. {}", key::MISSING));
        }
        let body = body(&self.service, &job.request, self.simple.get())?;
        let letters = body.len();
        let running = http::start(Ask {
            address: self.service.place()?,
            method: "POST",
            path: "/chat/completions",
            headers: self.headers(&job.request.conversation),
            body,
        });
        let (mut lines, mut answer, mut refused) = (Lines::default(), Answer::default(), None);
        let (mut started, mut written) = (None, 0);
        while !job.stopped() {
            let piece = match running.pieces.recv_timeout(LOOK) {
                Ok(piece) => piece,
                Err(RecvTimeoutError::Timeout) => continue,
                Err(RecvTimeoutError::Disconnected) => Err(http::Failure::Broken),
            };
            let bytes = match piece {
                Ok(Piece::Head { status: 200, .. }) => continue,
                Ok(Piece::Head { status, retry_after }) => {
                    refused = Some((status, retry_after, Vec::new()));
                    continue;
                }
                Ok(Piece::Data(bytes)) => bytes,
                Ok(Piece::End) => break,
                // The whole answer is there, whatever happens to the connection.
                Err(_) if answer.ended => break,
                Err(failure) => return Err(problem::failed(failure, &host)),
            };
            if let Some((_, _, body)) = &mut refused {
                limits::add(body, &bytes, &host)?;
                continue;
            }
            for event in lines.push(&bytes) {
                let news = answer.read(&event).map_err(|said| problem::shown(&said, self.key.as_ref()))?;
                for new in news {
                    match new {
                        Out::Coming { lines, letters } => job.coming(lines, letters),
                        Out::Think(text) => {
                            started.get_or_insert_with(Instant::now);
                            written += text.len();
                            job.write_thoughts(&text);
                        }
                        Out::Write(text) => {
                            started.get_or_insert_with(Instant::now);
                            written += text.len();
                            job.write(&text);
                        }
                    }
                }
            }
            limits::answer(lines.waiting(), written + answer.waiting(), &host)?;
        }
        if let Some((status, retry_after, body)) = refused {
            return Ok(End::Refused { status, body, retry_after });
        }
        if !answer.ended && !job.stopped() {
            return Err(format!("The answer from {host} was cut off. Try again"));
        }
        // Not every service counts.
        let (read, written) = answer.counts.unwrap_or((tokens(letters), tokens(written)));
        let writing = started.map_or(Duration::ZERO, |started: Instant| started.elapsed());
        Ok(End::Done(Usage { written, writing, context: read + written, read: None, cut: answer.cut, unseen: 0 }))
    }
}

/// The service complains about how thinking or counting was asked for.
/// Some name the field beside the message, and some only say that a value is not one of theirs.
fn about_extras(body: &[u8]) -> bool {
    let body = String::from_utf8_lossy(body).to_lowercase();
    ["reasoning", "thinking", "stream_options", "expected one of"].iter().any(|word| body.contains(word))
}
