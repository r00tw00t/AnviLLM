//! A chat as Markdown: who said what, with one short line for each tool. Thoughts, answers of
//! tools and what is in added files stay out.

use super::private::Private;
use super::user_text::{as_markdown, plain};
use crate::clock;
use crate::fence::Fence;
use crate::tools::{Activity, Call, State};
use crate::transcript::{without_call, Message};

/// Letters in the line of a tool.
const LONGEST: usize = 120;

pub fn chat(title: &str, day: &str, messages: &[Message], private: &Private) -> String {
    let title = plain(title.trim()).replace(['\n', '\r'], " ");
    let mut parts = vec![format!("# {title}"), format!("*Saved from AnviLLM, {day}*")];
    // An answer is several messages when tools ran in between, and has one heading.
    let mut answering = false;
    for message in messages {
        let said = if message.from_user { question(message) } else { answer(message, private) };
        if message.from_user {
            answering = false;
            let time = message.time.map(|time| format!(" · {}", clock::full(time))).unwrap_or_default();
            parts.push(format!("## You{time}"));
        } else if !answering && !said.is_empty() {
            answering = true;
            parts.push("## AnviLLM".to_owned());
        }
        parts.extend(said);
    }
    parts.join("\n\n") + "\n"
}

fn question(message: &Message) -> Vec<String> {
    let mut added: Vec<String> = message.files.iter().map(|file| line(&file.label())).collect();
    match message.pictures.len() {
        0 => {}
        1 => added.insert(0, "- *1 image, not in this file*".to_owned()),
        count => added.insert(0, format!("- *{count} images, not in this file*")),
    }
    [added.join("\n"), as_markdown(&closed(&message.text))].into_iter().filter(|part| !part.is_empty()).collect()
}

fn answer(message: &Message, private: &Private) -> Vec<String> {
    let mut tools: Vec<String> = message.tools.iter().map(|activity| line(&tool(activity, private))).collect();
    if let Some(check) = &message.check {
        tools.push(line(&private.shorten(&check.label)));
    }
    [closed(without_call(&message.text).trim()), tools.join("\n")].into_iter().filter(|part| !part.is_empty()).collect()
}

/// "Read src/main.rs". The path is made short before the label is, or half a name could be left.
fn tool(activity: &Activity, private: &Private) -> String {
    if let (Some(emoji), State::Done) = (activity.reaction(), activity.state) {
        return format!("Reacted with {emoji}");
    }
    let call = activity.call.as_ref().map_err(Clone::clone).map(|call| {
        let subject = call.get(call.tool.subject).map(|text| private.shorten(text));
        let arguments = subject.map(|text| (call.tool.subject.to_owned(), text));
        Call { tool: call.tool, arguments: arguments.into_iter().collect() }
    });
    Activity { state: activity.state, ..Activity::new(call) }.label()
}

/// A line of a list, as code, so no sign in a path or command means anything.
fn line(text: &str) -> String {
    let words = text.split_whitespace().collect::<Vec<_>>().join(" ");
    let mut short: String = words.chars().take(LONGEST).collect();
    if short.len() < words.len() {
        short.push('…');
    }
    // The frame is longer than any row of backticks inside.
    let longest = short.split(|letter| letter != '`').map(str::len).max().unwrap_or(0);
    let frame = "`".repeat(longest + 1);
    let space = if longest > 0 { " " } else { "" };
    format!("- {frame}{space}{short}{space}{frame}")
}

/// An answer that was stopped, or a question, can end inside a block of code. Everything after it would become code.
fn closed(text: &str) -> String {
    let mut open: Option<Fence> = None;
    for line in text.lines() {
        open = match open {
            Some(fence) => (!fence.closes(line)).then_some(fence),
            None => Fence::opens(line).map(|(fence, _)| fence),
        };
    }
    match open {
        Some(fence) => format!("{text}\n{}", fence.end()),
        None => text.to_owned(),
    }
}
