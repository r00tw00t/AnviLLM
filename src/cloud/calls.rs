//! Tool calls in the form that services use, and back. The window keeps every call the way Qwen
//! writes it (see `tools/parse.rs`), so a chat can go from one model to another and back.

use serde_json::Value;

use super::json::Inside;
use crate::tools::{self, JSON_VALUE};

/// The calls of an answer as they arrive: in pieces, and maybe several at once.
#[derive(Default)]
pub struct Arriving {
    calls: Vec<Part>,
    /// The one that is being written out. Those after it wait until it is whole.
    at: usize,
}

#[derive(Default)]
struct Part {
    index: Option<u64>,
    id: String,
    name: String,
    arguments: String,
    /// Up to here the arguments are written out.
    read: usize,
    /// In what came after that. A file counts as one long value, with its line ends as `\n`.
    lines: usize,
    opened: bool,
    text: Inside,
}

impl Arriving {
    pub fn any(&self) -> bool {
        !self.calls.is_empty()
    }

    /// Take one piece in, and give back what can be written out by now.
    pub fn piece(&mut self, piece: &Value) -> String {
        let text = |value: &Value| value.as_str().unwrap_or_default().to_owned();
        let (index, id, function) = (piece["index"].as_u64(), text(&piece["id"]), &piece["function"]);
        let named = function["name"].as_str().is_some_and(|name| !name.is_empty());
        let same = self.calls.iter().rposition(|part| !id.is_empty() && part.index == index && part.id == id);
        let known = same.or(self.calls.iter().rposition(|part| match index {
            // Some services count every call as 0. A new id with a name begins a new one then.
            Some(_) => part.index == index && !(named && !id.is_empty() && !part.id.is_empty()),
            // Without a number, a new id or name begins a new call.
            None => (id.is_empty() || part.id == id) && function["name"].is_null(),
        }));
        let part = match known {
            Some(at) => &mut self.calls[at],
            None => {
                self.calls.push(Part { index, id, ..Part::default() });
                self.calls.last_mut().expect("just added")
            }
        };
        if part.name.is_empty() {
            part.name = plain_name(&text(&function["name"]));
        }
        let more = match &function["arguments"] {
            // Some send them whole.
            whole @ Value::Object(_) => whole.to_string(),
            more => text(more),
        };
        part.lines += line_ends(&part.arguments, &more);
        part.arguments += &more;
        // Reading the values again for every piece of a long file would take longer and longer.
        let may_end = part.text.ends_value(&more);
        self.write(false, may_end)
    }

    /// Letters of all calls.
    pub fn size(&self) -> usize {
        self.calls.iter().map(|part| part.arguments.len()).sum()
    }

    /// Lines and letters of the call at hand that could not be written out yet.
    pub fn waiting(&self) -> (usize, usize) {
        self.calls.get(self.at).map_or((0, 0), |part| (part.lines, part.arguments.len() - part.read))
    }

    /// The answer is done, so nothing more comes.
    pub fn finish(&mut self) -> String {
        self.write(true, true)
    }

    fn write(&mut self, done: bool, may_end: bool) -> String {
        let mut out = String::new();
        while let Some(part) = self.calls.get_mut(self.at) {
            if !part.opened && !part.name.is_empty() {
                part.opened = true;
                out += &format!("\n\n<tool_call>\n<function={}>\n", part.name);
            }
            if !part.opened || !(may_end || done) {
                break;
            }
            let whole = part.write_values(&mut out);
            if whole || (done && part.arguments.trim().is_empty()) {
                out += "</function>\n</tool_call>";
            } else if done {
                // It was cut off. Said like this, the model gets to know and can repeat it.
                out += "[cut off]\n</function>\n</tool_call>";
            } else {
                break;
            }
            self.at += 1;
        }
        out
    }
}

impl Part {
    /// Write out the values that have arrived whole. True when all of them have.
    fn write_values(&mut self, out: &mut String) -> bool {
        loop {
            let rest = self.arguments[self.read..].trim_start();
            let rest = if self.read == 0 { rest.strip_prefix('{') } else { Some(rest) };
            let Some(rest) = rest.map(|rest| rest.trim_start().trim_start_matches(',').trim_start()) else {
                return false;
            };
            if rest.starts_with('}') {
                return true;
            }
            let Some((key, value, left)) = member(rest) else {
                return false;
            };
            self.read = self.arguments.len() - left.len();
            self.lines = line_ends("", &self.arguments[self.read..]);
            write_value(out, &plain_name(&key), &value);
        }
    }
}

/// How often `\n` stands in the new piece, or across its start. A `\\n` in a file is rare and counts too.
fn line_ends(before: &str, piece: &str) -> usize {
    let across = before.ends_with('\\') && piece.starts_with('n');
    piece.matches("\\n").count() + usize::from(across)
}

/// One `"key": value` that is followed by something, and what follows.
fn member(text: &str) -> Option<(String, Value, &str)> {
    let mut keys = serde_json::Deserializer::from_str(text).into_iter::<String>();
    let key = keys.next()?.ok()?;
    let rest = text[keys.byte_offset()..].trim_start().strip_prefix(':')?;
    let mut values = serde_json::Deserializer::from_str(rest).into_iter::<Value>();
    let value = values.next()?.ok()?;
    let rest = rest[values.byte_offset()..].trim_start();
    // A number could still go on.
    rest.starts_with([',', '}']).then_some((key, value, rest))
}

fn write_value(out: &mut String, key: &str, value: &Value) {
    let text = match value {
        Value::Null => return,
        Value::String(text) => text.clone(),
        other => other.to_string(),
    };
    // A text that looks like JSON must be sent as a JSON text, so its type stays a text.
    let encoded = match value {
        Value::String(text) => text.contains("</parameter>") || text.ends_with('\r') || serde_json::from_str::<Value>(text).is_ok(),
        _ => text.contains("</parameter>") || text.ends_with('\r'),
    };
    if encoded {
        // A string is encoded as a JSON string; another value stays its own JSON.
        let json = match value {
            Value::String(_) => Value::from(text).to_string(),
            other => other.to_string(),
        };
        let json = json.replace('<', "\\u003c");
        *out += &format!("<parameter={key}{JSON_VALUE}>\n{json}\n</parameter>\n");
    } else {
        *out += &format!("<parameter={key}>\n{text}\n</parameter>\n");
    }
}

/// Names go between the signs of a tag, so nothing else may be in them.
fn plain_name(name: &str) -> String {
    name.chars().filter(|letter| letter.is_ascii_alphanumeric() || "_-.".contains(*letter)).collect()
}

/// An answer of any model, apart: its text, and its calls the way services want to read them.
pub fn apart(source: &str, next: &mut usize) -> (String, Vec<Value>) {
    let reply = tools::parse(source, true);
    let calls = reply.calls.iter().map(|call| {
        *next += 1;
        let (name, arguments) = match call {
            Ok(call) => (call.tool.name, Value::from(call.values()).to_string()),
            // Its result tells the model what was wrong with it.
            Err(_) => ("unreadable_call", "{}".to_owned()),
        };
        // Nine letters and numbers, which even the strictest service takes.
        let id = format!("call{next:05}");
        serde_json::json!({ "id": id, "type": "function", "function": { "name": name, "arguments": arguments } })
    });
    let calls = calls.collect();
    (reply.text.trim().to_owned(), calls)
}

#[cfg(test)]
mod tests;
