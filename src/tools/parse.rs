//! Reads tool calls out of a reply, in the format of Qwen4's own chat template:
//!
//! ```text
//! <tool_call>
//! <function=read_file>
//! <parameter=path>
//! src/main.rs
//! </parameter>
//! </function>
//! </tool_call>
//! ```
//!
//! Some models leave out `<tool_call>`. Such a bare call counts only at the very end of a reply,
//! for a known tool and with its `</function>`, so that text about calls never becomes one.
//!
//! A call that can't be used becomes a [`Broken`], which tells the model what to change.

use super::behind_fence::call_behind;
use super::call::words;
use super::catalog::{self, REACT, RUN_COMMAND};
use super::opening::offered;
use super::quoted::end_of_example;
use super::unreadable::unreadable;
use super::value::value_end;
use super::Call;
use crate::fence::Fence;

pub(super) const OPEN: &str = "<tool_call>";
pub(super) const CLOSE: &str = "</tool_call>";
pub(super) const FUNCTION: &str = "<function=";
pub(super) const FUNCTION_END: &str = "</function>";
pub(super) const PARAMETER: &str = "<parameter=";
pub(super) const PARAMETER_END: &str = "</parameter>";
/// After a parameter's name: its value is a JSON text. The window writes this for calls of cloud
/// models whose value has the same tags inside.
pub const JSON_VALUE: &str = " as=json";

#[derive(Default)]
pub struct Reply {
    /// The text without its calls.
    pub text: String,
    pub calls: Vec<Result<Call, Broken>>,
    /// The start of a call that is still being written.
    pub open: Option<String>,
}

/// A message for the model about a call it has to repeat.
#[derive(Clone, Debug, PartialEq)]
pub struct Broken(pub String);

/// `complete` is false while the reply is still being written.
pub fn parse(source: &str, complete: bool) -> Reply {
    let mut reply = Reply::default();
    let mut rest = source;
    while let Some((at, bare)) = find_open(rest, complete) {
        reply.text.push_str(rest[..at].trim_end());
        if bare {
            match complete {
                true => reply.calls.extend(bare_calls(&rest[at..])),
                false => reply.open = Some(rest[at..].to_owned()),
            }
            return reply;
        }
        let body = &rest[at + OPEN.len()..];
        let (call, end) = read_call(body, false);
        match call {
            Some(call) => reply.calls.push(call),
            None if complete => reply.calls.push(Err(Broken(
                "The call was cut off before </tool_call>. Send it again, in parts if it is long."
                    .to_owned(),
            ))),
            None => reply.open = Some(body.to_owned()),
        }
        rest = &body[end..];
    }
    let hidden = if complete { 0 } else { started_tag(rest) };
    let text = &rest[..rest.len() - hidden];
    let after_call = !reply.calls.is_empty() || reply.open.is_some();
    match (after_call, text.trim()) {
        (false, _) => reply.text.push_str(text),
        (true, "") => {}
        (true, more) => {
            reply.text.push_str("\n\n");
            reply.text.push_str(more);
        }
    }
    reply
}

/// The next call that is not an example inside a code block, and whether it is a bare one.
fn find_open(text: &str, complete: bool) -> Option<(usize, bool)> {
    let mut at = 0;
    // The block of code that is open, and where its text begins.
    let mut code: Option<(Fence, usize)> = None;
    let mut paragraph = 0;
    while let Some(line) = text[at..].split_inclusive('\n').next() {
        let in_block = code.is_some();
        if let Some((fence, _)) = &code {
            if let Some(found) = call_behind(fence, line, &text[at..]) {
                return Some((at + found, false));
            }
            if fence.closes(line) {
                code = None;
            }
        } else if let Some((fence, _)) = Fence::opens(line) {
            code = Some((fence, at + line.len()));
        } else {
            if let Some(found) = line.find(OPEN) {
                if let Some(end) = end_of_example(text, paragraph, at + found, complete) {
                    (at, paragraph) = (end, end);
                    continue;
                }
                // `<tool_call>` in backticks is only talk about calls.
                if !line[..found].ends_with('`') {
                    return Some((at + found, false));
                }
            } else if starts_bare_call(line) && ends_with_calls(&text[at..], complete) {
                return Some((at, true));
            }
        }
        at += line.len();
        if in_block || code.is_some() || line.trim().is_empty() {
            paragraph = at;
        }
    }
    // Models forget to end a block of code. Calls at the very end of the reply are still meant.
    let (_, from) = code.filter(|_| complete)?;
    let found = text[from..].match_indices(OPEN).map(|(at, _)| from + at);
    let mut found = found.filter(|&at| text[..at].ends_with('\n') && only_calls(&text[at..]));
    found.next().map(|at| (at, false))
}

/// Whole calls and nothing else.
fn only_calls(mut text: &str) -> bool {
    while let Some(body) = text.trim_start().strip_prefix(OPEN) {
        match read_call(body, false) {
            (Some(Ok(_)), end) => text = &body[end..],
            _ => return false,
        }
    }
    text.trim().is_empty()
}

pub(super) fn starts_bare_call(line: &str) -> bool {
    let name = line.strip_prefix(FUNCTION).and_then(|line| line.split_once('>'));
    name.is_some_and(|(name, _)| catalog::find(name.trim()).is_some())
}

/// While the reply is being written, what is not finished may still become a call.
fn ends_with_calls(mut text: &str, complete: bool) -> bool {
    loop {
        text = text.trim_start();
        if !starts_bare_call(text) {
            let begun = || CLOSE.starts_with(text) || started_tag(text) == text.len();
            return text.is_empty() || (!complete && begun());
        }
        match read_call(text, true) {
            (Some(_), end) => text = &text[end..],
            (None, _) => return !complete,
        }
    }
}

/// All calls of a text that has nothing else in it.
fn bare_calls(mut text: &str) -> Vec<Result<Call, Broken>> {
    let mut calls = Vec::new();
    while let (Some(call), end) = read_call(text, true) {
        calls.push(call);
        text = text[end..].trim_start();
        if text.is_empty() {
            break;
        }
    }
    calls
}

/// Length of a tag at the end of the text that is only partly written.
fn started_tag(text: &str) -> usize {
    let line = &text[text.rfind('\n').map_or(0, |at| at + 1)..];
    let name_missing = line.starts_with(FUNCTION) && !line.contains('>');
    if !line.is_empty() && (FUNCTION.starts_with(line) || name_missing) {
        return line.len();
    }
    (1..OPEN.len()).rev().find(|&length| text.ends_with(&OPEN[..length])).unwrap_or(0)
}

/// The call, or `None` while its end is missing, and where the text goes on.
pub(super) fn read_call(body: &str, bare: bool) -> (Option<Result<Call, Broken>>, usize) {
    let broken = |message: &str, end: usize| (Some(Err(Broken(message.to_owned()))), end);
    let start = body.trim_start();
    let Some(function) = start.strip_prefix(FUNCTION) else {
        return match body.find(CLOSE) {
            Some(end) => broken(
                "The call has no <function=name>. Use the format from the tool instructions.",
                end + CLOSE.len(),
            ),
            None => (None, body.len()),
        };
    };
    let Some((name, mut rest)) = function.split_once('>') else {
        return (None, body.len());
    };
    let position = |rest: &str| body.len() - rest.len();
    let mut arguments: Vec<(String, String)> = Vec::new();
    let mut twice = None;
    loop {
        rest = rest.trim_start();
        // Small models often leave out </function>, and what is meant is still clear.
        let ended = rest.strip_prefix(FUNCTION_END);
        rest = ended.unwrap_or(rest).trim_start();
        let after = rest.strip_prefix(CLOSE);
        if let Some(after) = if bare { ended.map(|_| after.unwrap_or(rest)) } else { after } {
            let call = match twice {
                Some(key) => Err(Broken(format!("{name} has two values for {key}. Send one."))),
                None => check(name.trim(), arguments),
            };
            return (Some(call), position(after));
        }
        let Some((key, value)) = rest.strip_prefix(PARAMETER).and_then(|p| p.split_once('>'))
        else {
            return match rest.find(CLOSE) {
                Some(end) => broken(
                    &format!("{name} has text outside its parameters. Send the call again."),
                    position(&rest[end + CLOSE.len()..]),
                ),
                None => (None, body.len()),
            };
        };
        let Some(end) = value_end(value, bare) else {
            return (None, body.len());
        };
        let (name, json) = key.trim().strip_suffix(JSON_VALUE).map_or((key.trim(), false), |name| (name, true));
        if arguments.iter().any(|(known, _)| known == name) {
            twice = Some(name.to_owned());
        }
        let text = without_frame(&value[..end]);
        let decoded = json.then(|| serde_json::from_str(text).ok()).flatten();
        arguments.push((name.to_owned(), decoded.unwrap_or_else(|| text.to_owned())));
        rest = &value[end + PARAMETER_END.len()..];
    }
}

/// The template puts every value on lines of its own.
pub(super) fn without_frame(value: &str) -> &str {
    let value = value.strip_prefix("\r\n").or(value.strip_prefix('\n')).unwrap_or(value);
    value.strip_suffix("\r\n").or(value.strip_suffix('\n')).unwrap_or(value)
}

fn check(name: &str, arguments: Vec<(String, String)>) -> Result<Call, Broken> {
    let Some(tool) = offered().find(|tool| tool.name == name) else {
        let names: Vec<_> = offered().map(|tool| tool.name).collect();
        return Err(Broken(format!("There is no tool {name}. There are: {}.", names.join(", "))));
    };
    for parameter in tool.parameters.iter().filter(|parameter| parameter.required) {
        if !arguments.iter().any(|(key, _)| key == parameter.name) {
            return Err(Broken(format!(
                "{name} needs {} ({}).",
                parameter.name, parameter.description
            )));
        }
    }
    for (key, _) in &arguments {
        if !tool.parameters.iter().any(|parameter| parameter.name == key) {
            return Err(Broken(format!("{name} has no parameter {key}.")));
        }
    }
    let call = Call { tool, arguments };
    if name == RUN_COMMAND && call.get("argv").and_then(words).is_none() {
        return Err(Broken(unreadable(call.get("argv"))));
    }
    let emoji = |text: &str| {
        let length = text.chars().count();
        (1..=10).contains(&length) && text.chars().any(|c| !c.is_ascii() && !c.is_alphanumeric())
    };
    if name == REACT && !call.get("emoji").map(str::trim).is_some_and(emoji) {
        return Err(Broken("emoji must be one emoji and nothing else.".to_owned()));
    }
    Ok(call)
}
