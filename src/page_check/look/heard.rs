//! Picks the page's own errors out of what the browser says.

use serde_json::Value;

const MOST: usize = 8;
const LONGEST: usize = 300;

#[derive(Default)]
pub struct Heard {
    /// Left out of messages, because it is long and the same everywhere.
    page_folder: String,
    pub loaded: bool,
    pub errors: Vec<String>,
    /// The browser itself could not draw 3D here. That is not a mistake of the page.
    pub no_3d: bool,
    /// The page wanted a lasting line to the internet, which `guard.rs` doesn't see.
    pub wanted_line: bool,
    /// Files of the project that are too large to be handed over. The user's own browser shows them.
    pub too_large: Vec<String>,
    /// Where the script was when it was held.
    pub held_at: Option<String>,
    /// For `nan.rs`: which error is about it, and the browser's name for it.
    pub shapes: Vec<(usize, String)>,
}

impl Heard {
    pub fn new(page_folder: String) -> Self {
        Self { page_folder, ..Self::default() }
    }

    pub fn take(&mut self, method: &str, about: &Value) {
        match method {
            "Page.loadEventFired" => self.loaded = true,
            "Runtime.exceptionThrown" => self.exception(&about["exceptionDetails"]),
            "Runtime.consoleAPICalled" if about["type"] == "error" || about["type"] == "assert" => {
                self.said(about);
            }
            "Log.entryAdded" if about["entry"]["level"] == "error" => {
                let entry = &about["entry"];
                let (text, address) = (word(&entry["text"]), word(&entry["url"]));
                match text.contains("Failed to load resource") {
                    // What was refused is known already, from `guard.rs`.
                    true if text.contains("BLOCKED_BY_CLIENT") => {}
                    true => self.add(&format!("{address} could not be loaded: {}", text.rsplit("net::").next().unwrap_or(text))),
                    false => self.add(text),
                }
            }
            "Debugger.paused" => {
                let place = &about["callFrames"][0];
                let line = place["location"]["lineNumber"].as_u64().map(|line| line + 1);
                let name = Some(word(&place["functionName"])).filter(|name| !name.is_empty());
                let name = name.map_or(String::new(), |name| format!(" in {name}"));
                self.held_at = line.map(|line| format!("line {line}{name}")).or(Some("an unknown place".to_owned()));
            }
            _ => {}
        }
    }

    /// An error that the page or its library has written to the console.
    fn said(&mut self, about: &Value) {
        let all = || about["args"].as_array().into_iter().flatten();
        // three.js is packed, and there the name of a kind of object is a single letter.
        let says_nothing = |thing: &Value| thing["type"] == "object" && word(&thing["description"]).len() <= 2;
        let words = all().filter(|thing| !says_nothing(thing));
        let words = words.filter_map(|word| word["value"].as_str().or(word["description"].as_str()));
        let text = words.map(|word| word.lines().next().unwrap_or_default()).collect::<Vec<_>>().join(" ");
        let frames = about["stackTrace"]["callFrames"].as_array().into_iter().flatten();
        let own = |frame: &&Value| !self.page_folder.is_empty() && word(&frame["url"]).starts_with(&self.page_folder);
        let place = frames.into_iter().find(own).and_then(|frame| {
            let file = word(&frame["url"]).rsplit('/').next()?;
            Some(format!(" ({file}, line {})", frame["lineNumber"].as_u64()? + 1))
        });
        let before = self.errors.len();
        self.add(&format!("{text}{}", place.unwrap_or_default()));
        let shape = all().find_map(|thing| thing["objectId"].as_str());
        if let (Some(shape), true) = (shape, text.contains("NaN") && self.errors.len() > before) {
            self.shapes.push((before, shape.to_owned()));
        }
    }

    /// A file of the project that the page wants and that isn't there.
    pub fn missing(&mut self, address: &str) {
        self.add(&format!("{address} could not be loaded: there is no such file"));
    }

    pub fn too_large(&mut self, address: &str) {
        let name = address.replace(&self.page_folder, "");
        if !self.too_large.contains(&name) {
            self.too_large.push(name);
        }
    }

    /// Pages that are opened from the disk can't have script modules in files of their own.
    pub fn module(&mut self, address: &str) {
        self.add(&format!("{address} could not be loaded: a page that is opened from the disk can't load modules from files (CORS)"));
    }

    fn exception(&mut self, about: &Value) {
        let text = about["exception"]["description"].as_str().or(about["exception"]["value"].as_str());
        let text = text.unwrap_or(word(&about["text"])).lines().next().unwrap_or_default();
        let file = word(&about["url"]).rsplit('/').next().unwrap_or_default();
        let place = match about["lineNumber"].as_u64() {
            Some(line) if !file.is_empty() => format!(" ({file}, line {})", line + 1),
            Some(line) => format!(" (line {})", line + 1),
            None => String::new(),
        };
        self.add(&format!("{text}{place}"));
    }

    fn add(&mut self, text: &str) {
        let lower = text.to_lowercase();
        // `guard.rs` has refused what these are about.
        if text.contains("BLOCKED_BY_CLIENT") {
            return;
        }
        if text.contains("PROXY_CONNECTION_FAILED") || text.contains("NAME_NOT_RESOLVED") {
            self.wanted_line = true;
            return;
        }
        if lower.contains("webgl") && lower.contains("context") {
            self.no_3d = true;
            return;
        }
        let text: String = text.replace(&self.page_folder, "").split_whitespace().collect::<Vec<_>>().join(" ");
        let short: String = text.chars().take(LONGEST).collect();
        if !short.is_empty() && self.errors.len() < MOST && !self.errors.contains(&short) {
            self.errors.push(short);
        }
    }
}

fn word(value: &Value) -> &str {
    value.as_str().unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn errors_are_short_and_say_where() {
        let mut heard = Heard::new("file:///a/".to_owned());
        let error = json!({ "exceptionDetails": { "text": "Uncaught", "lineNumber": 6, "url": "file:///a/b.html",
            "exception": { "description": "ReferenceError: camera is not defined\n    at f (file:///a/b.html:7:2)" } } });
        for _ in 0..3 {
            heard.take("Runtime.exceptionThrown", &error);
        }
        heard.take("Runtime.consoleAPICalled", &json!({ "type": "error", "args": [{ "value": "No" }, { "value": "data" }] }));
        heard.take("Runtime.consoleAPICalled", &json!({ "type": "log", "args": [{ "value": "fine" }] }));
        let gone = json!({ "entry": { "level": "error", "text": "Failed to load resource: net::ERR_FILE_NOT_FOUND", "url": "file:///a/x.js" } });
        heard.take("Log.entryAdded", &gone);
        assert_eq!(heard.errors, [
            "ReferenceError: camera is not defined (b.html, line 7)", "No data", "x.js could not be loaded: ERR_FILE_NOT_FOUND",
        ]);
        for at in 0..20 {
            heard.add(&format!("{at} {}", "long ".repeat(200)));
        }
        assert!(heard.errors.len() == MOST && heard.errors.iter().all(|error| error.len() <= LONGEST));
    }

    #[test]
    fn what_the_hidden_browser_lacks_is_no_mistake_of_the_page() {
        let mut heard = Heard::default();
        heard.add("THREE.WebGLRenderer: Error creating WebGL context.");
        heard.add("WebSocket connection to 'wss://a.b/' failed: net::ERR_PROXY_CONNECTION_FAILED");
        heard.take("Log.entryAdded", &json!({ "entry": { "level": "error", "text": "Failed to load resource: net::ERR_BLOCKED_BY_CLIENT" } }));
        assert!(heard.no_3d && heard.wanted_line && heard.errors.is_empty());
    }
}
