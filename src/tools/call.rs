//! One tool call, as the model asked for it.

use serde_json::{Map, Value};

use super::added;
use super::catalog::{self, Kind, Tool};

/// Letters of a path or pattern in one line of text.
const LONGEST: usize = 80;

#[derive(Clone)]
pub struct Call {
    pub tool: &'static Tool,
    pub arguments: Vec<(String, String)>,
}

impl Call {
    /// A call that was read before. `None` if the tool no longer exists.
    pub fn known(tool: &str, arguments: Vec<(String, String)>) -> Option<Self> {
        catalog::find(tool).or_else(|| added::known(tool)).map(|tool| Self { tool, arguments })
    }

    pub fn get(&self, name: &str) -> Option<&str> {
        self.arguments.iter().find(|(key, _)| key == name).map(|(_, value)| value.as_str())
    }

    /// What the call is about, for one line of text: a file, a pattern or a command.
    pub fn subject(&self) -> String {
        self.about(LONGEST)
    }

    /// The same for a question. The end of a long path may be what matters, so nothing is cut off.
    pub fn whole_subject(&self) -> String {
        self.about(usize::MAX)
    }

    fn about(&self, longest: usize) -> String {
        let subject = self.get(self.tool.subject).unwrap_or_default();
        match self.command() {
            Some(words) => words.join(" "),
            None if subject == "." => "the project folder".to_owned(),
            None => {
                let line = subject.lines().next().unwrap_or_default();
                let short: String = line.chars().take(longest).collect();
                if short.len() < subject.trim_end().len() { short + "…" } else { short }
            }
        }
    }

    /// The arguments in JSON. A value that is not of its kind stays a text.
    pub fn values(&self) -> Map<String, Value> {
        let value = |(key, text): &(String, String)| {
            let kind = self.tool.parameters.iter().find(|parameter| parameter.name == key).map(|found| found.kind);
            let read = || serde_json::from_str::<Value>(text.trim()).ok();
            let value = match kind {
                Some(Kind::Number) => read().filter(Value::is_number),
                Some(Kind::Switch) => read().filter(Value::is_boolean),
                Some(Kind::Words) => read().filter(Value::is_array),
                Some(Kind::Schema { text: false, .. }) => read(),
                _ => None,
            };
            (key.clone(), value.unwrap_or_else(|| text.as_str().into()))
        };
        self.arguments.iter().map(value).collect()
    }

    /// The program and its arguments, when this call runs a command.
    pub fn command(&self) -> Option<Vec<String>> {
        self.get("argv").and_then(words)
    }
}

/// Reads `["cargo", "test"]`. The arguments stay apart, so none can act as a second command.
pub(super) fn words(json: &str) -> Option<Vec<String>> {
    let mut rest = json.trim().strip_prefix('[')?.strip_suffix(']')?.trim();
    let mut words = Vec::new();
    while !rest.is_empty() {
        let mut word = String::new();
        let mut letters = rest.strip_prefix('"')?.char_indices();
        let end = loop {
            match letters.next()? {
                (at, '"') => break at + 2,
                (_, '\\') => word.push(match letters.next()?.1 {
                    'n' => '\n',
                    't' => '\t',
                    'u' => return None,
                    other => other,
                }),
                (_, letter) => word.push(letter),
            }
        };
        words.push(word);
        rest = rest[end..].trim_start();
        match rest.strip_prefix(',') {
            Some(more) => rest = more.trim_start(),
            None if rest.is_empty() => {}
            None => return None,
        }
    }
    (!words.is_empty()).then_some(words)
}
