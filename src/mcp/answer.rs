//! What a server answers, as a text that the model can read.

use serde_json::Value;

use crate::tools::hidden::is_hidden;

/// Letters that the model gets, from the start and the end. A page of a browser can have a hundred times
/// as many, and would fill the whole chat.
const HEAD: usize = 10_000;
const TAIL: usize = 5_000;

pub fn read(result: &Value, clean: impl Fn(String) -> String) -> Result<String, String> {
    match result["resultType"].as_str() {
        None | Some("complete") => {}
        Some("input_required") => return Err("It wants to ask the user something first, and AnviLLM can't do that.".to_owned()),
        Some(_) => return Err("It sent an answer that AnviLLM doesn't know.".to_owned()),
    }
    let blocks = result["content"].as_array().map(Vec::as_slice).unwrap_or_default();
    let mut text = blocks.iter().map(block).filter(|text| !text.trim().is_empty()).collect::<Vec<_>>().join("\n");
    if text.is_empty() {
        text = match &result["structuredContent"] {
            Value::Null => "It answered nothing.".to_owned(),
            other => other.to_string(),
        };
    }
    // Secrets go before the cut, so a value cannot stay half-written in the kept text.
    let text = shorten(&clean(visible(&text)));
    if result["isError"] == true { Err(text) } else { Ok(text) }
}

fn block(block: &Value) -> String {
    let word = |name: &str| block[name].as_str().unwrap_or_default();
    let kind = || block["mimeType"].as_str().or(block["resource"]["mimeType"].as_str()).unwrap_or("unknown kind");
    match word("type") {
        "text" => word("text").to_owned(),
        "image" => format!("[A picture, {}. AnviLLM can't show you pictures of tools yet. Ask for text, or for a file in the project.]", kind()),
        "audio" => format!("[A sound, {}, left out.]", kind()),
        "resource_link" => format!("[{}: {}]", word("name"), word("uri")),
        "resource" => match block["resource"]["text"].as_str() {
            Some(text) => text.to_owned(),
            None => format!("[A file, {}, left out: {}]", kind(), block["resource"]["uri"].as_str().unwrap_or_default()),
        },
        _ => String::new(),
    }
}

/// Without letters that nobody sees. Colors of a terminal go too.
pub fn visible(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut letters = text.chars().peekable();
    while let Some(letter) = letters.next() {
        match letter {
            '\u{1b}' if letters.peek() == Some(&'[') => while letters.next().is_some_and(|letter| !letter.is_ascii_alphabetic()) {},
            '\n' | '\t' => out.push(letter),
            _ if is_hidden(letter) => {}
            _ => out.push(letter),
        }
    }
    out
}

fn shorten(text: &str) -> String {
    let count = text.chars().count();
    if count <= HEAD + TAIL {
        return text.to_owned();
    }
    let at = |letters: usize| text.char_indices().nth(letters).map_or(text.len(), |(at, _)| at);
    let left = count - HEAD - TAIL;
    format!("{}\n[… {left} letters left out …]\n{}", &text[..at(HEAD)], &text[at(count - TAIL)..])
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn everything_becomes_text() {
        let content = json!([
            { "type": "text", "text": "\u{1b}[31mred\u{1b}[0m\u{202E}!" },
            { "type": "image", "mimeType": "image/png", "data": "AAAA" },
            { "type": "resource", "resource": { "uri": "file:///a", "text": "inside" } },
            { "type": "new one" },
        ]);
        let same = |text: String| text;
        let text = read(&json!({ "content": content }), same).unwrap();
        assert!(text.starts_with("red!\n[A picture, image/png") && text.ends_with("]\ninside"), "{text}");
        assert_eq!(read(&json!({ "content": [{ "type": "text", "text": "no" }], "isError": true }), same), Err("no".to_owned()));
        assert_eq!(read(&json!({ "content": [], "structuredContent": { "a": 1 } }), same).unwrap(), r#"{"a":1}"#);
        assert!(read(&json!({ "resultType": "input_required" }), same).is_err() && read(&json!(5), same).is_ok());
        let crossing = format!("{}SECRETVALUE{}", "x".repeat(HEAD - 4), "y".repeat(TAIL + 100));
        let body = json!({ "content": [{ "type": "text", "text": crossing }] });
        let redacted = read(&body, |text| text.replace("SECRETVALUE", "[TOKEN]")).unwrap();
        assert!(!redacted.contains("SECR") && !redacted.contains("VALU"), "{redacted}");
    }

    #[test]
    fn a_long_answer_keeps_its_start_and_end() {
        let text = format!("start{}end", "å".repeat(99_999));
        let short = shorten(&text);
        assert!(short.starts_with("start") && short.ends_with("end") && short.contains("85007 letters"), "{}", &short[short.len() - 20..]);
    }
}
