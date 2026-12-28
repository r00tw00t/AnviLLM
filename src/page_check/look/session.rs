//! Asks the browser and hears what it says meanwhile. Messages are JSON with a zero after each.

use std::collections::HashMap;
use std::io::{BufRead, BufReader};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{channel, Receiver, RecvTimeoutError};
use std::time::{Duration, Instant};

use serde_json::{json, Value};

use super::files;
use super::guard::{Answer, Guard};
use super::heard::Heard;
use super::pipe::Ends;
use super::sender::Sender;
use crate::base64;

/// How often it looks whether the user has pressed stop.
const LOOK: Duration = Duration::from_millis(50);

#[derive(Debug, PartialEq)]
pub enum Problem {
    Stopped,
    /// No answer to this in the time that was given.
    Slow(String),
    Other(String),
}

pub struct Session<'a> {
    sender: Sender,
    news: Receiver<Value>,
    answers: HashMap<u64, Value>,
    asked: u64,
    last: String,
    stop: &'a AtomicBool,
    /// The script was stopped on purpose, to see where it is.
    pub holding: bool,
    pub guard: Guard,
    pub heard: Heard,
}

impl<'a> Session<'a> {
    pub fn new(ends: Ends, guard: Guard, stop: &'a AtomicBool) -> Self {
        let (send, news) = channel();
        let mut from = BufReader::new(ends.from_browser);
        // It ends with the browser, which closes its side.
        std::thread::spawn(move || loop {
            let mut message = Vec::new();
            match from.read_until(0, &mut message) {
                Ok(1..) => {}
                _ => return,
            }
            message.pop();
            let Ok(message) = serde_json::from_slice(&message) else { continue };
            if send.send(message).is_err() {
                return;
            }
        });
        let heard = Heard::new(guard.page_folder());
        Self { sender: Sender::new(ends.to_browser), news, answers: HashMap::new(), asked: 0, last: String::new(), stop, holding: false, guard, heard }
    }

    /// Says something without waiting for the answer. `tab` is empty for the browser itself.
    pub fn tell(&mut self, tab: &str, method: &str, parameters: Value) -> Result<u64, Problem> {
        self.asked += 1;
        self.last = method.to_owned();
        let mut message = json!({ "id": self.asked, "method": method, "params": parameters });
        if !tab.is_empty() {
            message["sessionId"] = tab.into();
        }
        let mut bytes = message.to_string().into_bytes();
        bytes.push(0);
        self.sender.send(bytes, method, self.stop)?;
        Ok(self.asked)
    }

    pub fn ask(&mut self, tab: &str, method: &str, parameters: Value, most: Duration) -> Result<Value, Problem> {
        let id = self.tell(tab, method, parameters)?;
        self.answer(id, most)
    }

    /// The answer to something that was told.
    pub fn answer(&mut self, id: u64, most: Duration) -> Result<Value, Problem> {
        let until = Instant::now() + most;
        while !self.answers.contains_key(&id) {
            if Instant::now() >= until {
                return Err(Problem::Slow(self.last.clone()));
            }
            self.hear(until)?;
        }
        let mut answer = self.answers.remove(&id).unwrap_or_default();
        match answer["error"]["message"].as_str() {
            Some(problem) => Err(Problem::Other(problem.to_owned())),
            None => Ok(answer["result"].take()),
        }
    }

    /// Goes on hearing until `done` says so. `false` when that took too long.
    pub fn wait(&mut self, most: Duration, done: impl Fn(&Heard) -> bool) -> Result<bool, Problem> {
        let until = Instant::now() + most;
        while !done(&self.heard) {
            if Instant::now() >= until {
                return Ok(false);
            }
            self.hear(until)?;
        }
        Ok(true)
    }

    fn hear(&mut self, until: Instant) -> Result<(), Problem> {
        if self.stop.load(Ordering::Relaxed) {
            return Err(Problem::Stopped);
        }
        let left = until.saturating_duration_since(Instant::now());
        let mut message = match self.news.recv_timeout(left.min(LOOK)) {
            Ok(message) => message,
            Err(RecvTimeoutError::Timeout) => return Ok(()),
            Err(RecvTimeoutError::Disconnected) => return Err(gone()),
        };
        if let Some(id) = message["id"].as_u64() {
            self.answers.insert(id, message);
            // Answers that nobody waits for.
            self.answers.retain(|&other, _| other + 64 > id);
            return Ok(());
        }
        let about = message["params"].take();
        let tab = message["sessionId"].as_str().unwrap_or_default().to_owned();
        match message["method"].as_str().unwrap_or_default() {
            "Fetch.requestPaused" => self.answer_request(&tab, &about)?,
            "Target.attachedToTarget" => self.greet(&about)?,
            // Nobody is there to click it away.
            "Page.javascriptDialogOpening" => {
                self.tell(&tab, "Page.handleJavaScriptDialog", json!({ "accept": true }))?;
            }
            // A word in the page itself can do this too.
            "Debugger.paused" if !self.holding => {
                self.tell(&tab, "Debugger.resume", json!({}))?;
            }
            method => self.heard.take(method, &about),
        }
        Ok(())
    }

    fn answer_request(&mut self, tab: &str, about: &Value) -> Result<(), Problem> {
        let id = &about["requestId"];
        let address = about["request"]["url"].as_str().unwrap_or_default();
        let kind = about["resourceType"].as_str().unwrap_or_default();
        match self.guard.decide(address, kind) {
            Answer::Load => self.tell(tab, "Fetch.continueRequest", json!({ "requestId": id })).map(|_| ()),
            Answer::Refuse => self.refuse(tab, id),
            Answer::Missing => {
                self.heard.missing(address);
                self.refuse(tab, id)
            }
            Answer::Give(script) => self.give(tab, id, "text/javascript", script, true),
            // The browser asks for these with the sender's name, and on the user's screen it refuses them.
            Answer::File(_) if kind == "Script" && about["request"]["headers"]["Origin"].is_string() => {
                self.heard.module(address);
                self.refuse(tab, id)
            }
            Answer::File(file) => match files::read(&file) {
                files::File::Here(bytes) => self.give(tab, id, files::kind(&file), &bytes, false),
                files::File::TooLarge => {
                    self.heard.too_large(address);
                    self.refuse(tab, id)
                }
                files::File::Unreadable => self.refuse(tab, id),
            },
        }
    }

    fn refuse(&mut self, tab: &str, id: &Value) -> Result<(), Problem> {
        self.tell(tab, "Fetch.failRequest", json!({ "requestId": id, "errorReason": "BlockedByClient" })).map(|_| ())
    }

    /// `for_all`: it stands for something on the internet that every page may use.
    fn give(&mut self, tab: &str, id: &Value, kind: &str, bytes: &[u8], for_all: bool) -> Result<(), Problem> {
        let mut headers = vec![json!({ "name": "Content-Type", "value": kind })];
        if for_all {
            headers.push(json!({ "name": "Access-Control-Allow-Origin", "value": "*" }));
        }
        let answer = json!({
            "requestId": id,
            "responseCode": 200,
            "responseHeaders": headers,
            "body": base64::write(bytes),
        });
        self.tell(tab, "Fetch.fulfillRequest", answer).map(|_| ())
    }

    /// The browser has begun something new. Frames and workers of the page get the same guard
    /// before they run, and other windows are closed.
    fn greet(&mut self, about: &Value) -> Result<(), Problem> {
        let tab = about["sessionId"].as_str().unwrap_or_default().to_owned();
        let target = &about["targetInfo"];
        if target["type"] == "page" && about["waitingForDebugger"] == true {
            self.tell("", "Target.closeTarget", json!({ "targetId": target["targetId"] }))?;
            return Ok(());
        }
        if about["waitingForDebugger"] == true {
            self.watch(&tab)?;
            self.tell(&tab, "Runtime.runIfWaitingForDebugger", json!({}))?;
        }
        Ok(())
    }

    /// Everything a page or a part of it needs before it may run.
    pub fn watch(&mut self, tab: &str) -> Result<u64, Problem> {
        for method in ["Runtime.enable", "Log.enable", "Page.enable", "Debugger.enable"] {
            self.tell(tab, method, json!({}))?;
        }
        // Calls between browsers go around every other lock.
        let no_calls = "for (const name of ['RTCPeerConnection', 'webkitRTCPeerConnection']) delete globalThis[name];";
        self.tell(tab, "Page.addScriptToEvaluateOnNewDocument", json!({ "source": no_calls }))?;
        let parts = json!({ "autoAttach": true, "waitForDebuggerOnStart": true, "flatten": true });
        self.tell(tab, "Target.setAutoAttach", parts)?;
        self.tell(tab, "Fetch.enable", json!({ "patterns": [{ "urlPattern": "*" }] }))
    }
}

pub fn gone() -> Problem {
    Problem::Other("the browser closed unexpectedly".to_owned())
}
