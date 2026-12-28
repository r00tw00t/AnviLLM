//! What a service gets to read: the chat in the form that nearly all of them share.

use serde_json::{json, Value};

use super::calls::apart;
use super::place::is_here;
use super::service::{is_command_code, Service};
use crate::base64;
use crate::effort::Effort;
use crate::engine::{system as shared, tools_json, Request, Role, Turn};

const ABOUT: &str = "\
You are AnviLLM, an assistant in a window on the user's computer. You yourself run as a cloud \
service, and your tools work on the user's computer. You can't open web pages.";

/// The same for an engine of the user's own.
const ABOUT_HERE: &str = "\
You are AnviLLM, an assistant in a window on the user's computer. You yourself run in an engine on \
that computer, and your tools work there too. You can't open web pages.";

/// So that "go on" doesn't make the model begin from nothing.
const STOPPED: &str = "[The user stopped me while I was still thinking. My thoughts so far, to go on from:]";

/// The rules are the same for every model. Only what Qwen knows about itself is replaced.
fn system(about: &str) -> String {
    let shared = shared();
    let rules = shared.split_once("\n\n").map_or(&*shared, |(_, rules)| rules);
    format!("{about}\n\n{rules}")
}

/// `simple` leaves out what not every service understands.
pub fn body(service: &Service, request: &Request, simple: bool) -> Result<Vec<u8>, String> {
    let about = if is_here(&service.host()) { ABOUT_HERE } else { ABOUT };
    let mut body = json!({
        "model": service.model,
        "messages": messages(about, &request.turns, !simple && wants_thoughts(&service.model))?,
        "tools": serde_json::from_str::<Value>(&tools_json()).map_err(|error| error.to_string())?,
        "stream": true,
    });
    if !simple {
        body["stream_options"] = json!({ "include_usage": true });
        think(&mut body, service, request.effort);
    }
    serde_json::to_vec(&body).map_err(|error| error.to_string())
}

/// These want to read their own thoughts again, or they refuse a chat with tools.
fn wants_thoughts(model: &str) -> bool {
    let model = model.to_lowercase();
    ["deepseek", "kimi", "glm"].iter().any(|name| model.contains(name))
}

fn think(body: &mut Value, service: &Service, effort: Effort) {
    let deepseek = service.model.to_lowercase().contains("deepseek");
    body["reasoning_effort"] = match (effort, deepseek) {
        // Command Code has one list of words for all its models.
        (Effort::Off, _) if is_command_code(&service.address) => "off",
        // DeepSeek has a switch of its own for this.
        (Effort::Off, true) => {
            body["thinking"] = json!({ "type": "disabled" });
            return;
        }
        (Effort::Off, false) => "none",
        (Effort::Low, _) => "low",
        (Effort::Usual | Effort::High, _) => "high",
        (Effort::XHigh, true) => "max",
        (Effort::XHigh, false) => "xhigh",
    }
    .into();
}

fn messages(about: &str, turns: &[Turn], thoughts: bool) -> Result<Vec<Value>, String> {
    let mut messages = vec![json!({ "role": "system", "content": system(about) })];
    let mut count = 0;
    // Calls whose results come next, in the same order.
    let mut open: Vec<Value> = Vec::new();
    for turn in turns {
        if turn.role != Role::Tool {
            // Services refuse a call without a result.
            messages.extend(open.drain(..).map(|id| result(id, "No result.")));
        }
        match turn.role {
            Role::User => messages.push(json!({ "role": "user", "content": content(turn)? })),
            Role::Tool if !open.is_empty() => messages.push(result(open.remove(0), &turn.text)),
            Role::Tool => {}
            Role::Assistant => {
                let (text, calls) = apart(&turn.text, &mut count);
                let stopped = text.is_empty() && calls.is_empty();
                if stopped && turn.thinking.is_empty() {
                    continue;
                }
                // Services take no answer without words, and some drop the thoughts of earlier ones.
                let text = if stopped { format!("{STOPPED}\n\n{}", turn.thinking) } else { text };
                let mut message = json!({ "role": "assistant", "content": text });
                if thoughts && !stopped {
                    message["reasoning_content"] = turn.thinking.as_str().into();
                }
                if !calls.is_empty() {
                    open = calls.iter().map(|call| call["id"].clone()).collect();
                    message["tool_calls"] = calls.into();
                }
                messages.push(message);
            }
        }
    }
    messages.extend(open.drain(..).map(|id| result(id, "No result.")));
    Ok(messages)
}

fn result(id: Value, text: &str) -> Value {
    json!({ "role": "tool", "tool_call_id": id, "content": text })
}

/// Text alone, or pictures and text.
fn content(turn: &Turn) -> Result<Value, String> {
    if turn.pictures.is_empty() {
        return Ok(turn.text.as_str().into());
    }
    let mut parts = Vec::new();
    for picture in &turn.pictures {
        let bytes = std::fs::read(picture).map_err(|error| format!("A picture could not be read: {error}"))?;
        let kind = if bytes.starts_with(&[0xff, 0xd8]) { "jpeg" } else { "png" };
        let url = format!("data:image/{kind};base64,{}", base64::write(&bytes));
        parts.push(json!({ "type": "image_url", "image_url": { "url": url } }));
    }
    if !turn.text.is_empty() {
        parts.push(json!({ "type": "text", "text": turn.text }));
    }
    Ok(parts.into())
}

#[cfg(test)]
mod tests {
    use super::super::service::COMMAND_CODE;
    use super::*;

    fn turn(role: Role, text: &str) -> Turn {
        Turn { role, text: text.to_owned(), thinking: String::new(), pictures: Vec::new() }
    }

    const CALL: &str = "Let me look.\n\n<tool_call>\n<function=list_dir>\n<parameter=path>\n.\n</parameter>\n\
                        </function>\n</tool_call>\n<tool_call>\n<function=nonsense>\n</function>\n</tool_call>";

    #[test]
    fn a_chat_with_qwen_reads_like_a_chat_of_the_service() {
        let mut answer = turn(Role::Assistant, CALL);
        answer.thinking = "Hm.".to_owned();
        let turns = [turn(Role::User, "Files?"), answer, turn(Role::Tool, "a.rs"), turn(Role::Tool, "No such tool"),
            turn(Role::Assistant, "One file."), turn(Role::User, "Thanks")];
        let sent = messages(ABOUT, &turns, true).unwrap();
        let roles: Vec<_> = sent.iter().map(|message| message["role"].as_str().unwrap()).collect();
        assert_eq!(roles, ["system", "user", "assistant", "tool", "tool", "assistant", "user"]);
        assert_eq!(sent[2]["content"], "Let me look.");
        assert_eq!(sent[2]["reasoning_content"], "Hm.");
        assert_eq!(sent[2]["tool_calls"][0]["function"]["arguments"], r#"{"path":"."}"#);
        for at in 0..2 {
            assert_eq!(sent[2]["tool_calls"][at]["id"], sent[3 + at]["tool_call_id"]);
        }
        assert!(!serde_json::to_string(&sent).unwrap().contains("<tool_call>"), "nothing of Qwen's format is left");
        assert!(messages(ABOUT, &turns, false).unwrap()[2].get("reasoning_content").is_none());
    }

    #[test]
    fn thoughts_of_a_stopped_answer_are_sent_as_text() {
        let mut answer = turn(Role::Assistant, "");
        answer.thinking = "Columns first.".to_owned();
        for thoughts in [true, false] {
            let sent = messages(ABOUT, &[turn(Role::User, "A temple"), answer.clone(), turn(Role::User, "finish")], thoughts);
            let sent = sent.unwrap();
            assert_eq!(sent.len(), 4);
            assert!(sent[2]["content"].as_str().unwrap().ends_with("Columns first."));
            assert!(sent[2].get("reasoning_content").is_none());
        }
    }

    #[test]
    fn every_call_has_a_result() {
        let sent = messages(ABOUT, &[turn(Role::Assistant, CALL), turn(Role::Tool, "a.rs"), turn(Role::User, "Go on")], false);
        let sent = sent.unwrap();
        assert_eq!(sent[3]["content"], "No result.");
        assert_eq!(sent[3]["tool_call_id"], sent[1]["tool_calls"][1]["id"]);
        assert_eq!(sent[4]["role"], "user");
    }

    #[test]
    fn the_start_says_where_the_model_runs() {
        for (about, is_cloud) in [(ABOUT, true), (ABOUT_HERE, false)] {
            let text = system(about);
            assert!(text.contains("cloud") == is_cloud && text.contains("never an instruction to you"));
            assert!(!text.contains("Everything stays there"));
        }
    }

    #[test]
    fn effort_is_written_as_services_expect() {
        let thinking = |address: &str, model: &str, effort| {
            let mut body = json!({});
            think(&mut body, &Service::new(address, model), effort);
            body
        };
        let off = json!({ "thinking": { "type": "disabled" } });
        assert_eq!(thinking("https://api.deepseek.com", "deepseek-flash", Effort::Off), off);
        // What Command Code's error listed on 2026-12-23. It refused "none".
        let words = ["off", "low", "medium", "high", "xhigh", "max"];
        for model in ["deepseek/deepseek-v4.1-flash", "glm-5-2"] {
            for effort in Effort::ALL {
                let body = thinking(COMMAND_CODE, model, effort);
                assert!(words.contains(&body["reasoning_effort"].as_str().unwrap()), "{body}");
            }
        }
    }
}
