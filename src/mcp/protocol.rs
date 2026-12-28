//! The messages of the Model Context Protocol, https://modelcontextprotocol.io/specification/2026-07-28.
//! Each is one line of JSON. Servers from before July 2026 want to shake hands first, and get their
//! requests without the part that says who is asking.

use serde_json::{json, Value};

pub const NOW: &str = "2026-07-28";
pub const BEFORE: &str = "2025-11-25";
/// Versions with the handshake. For tools they are all the same.
pub const WITH_HANDSHAKE: [&str; 4] = [BEFORE, "2025-06-18", "2025-03-26", "2024-11-05"];
/// The server is a new one, but doesn't speak the version that was asked for.
pub const OTHER_VERSION: i64 = -32022;
const UNKNOWN_METHOD: i64 = -32601;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Era {
    /// Every request says all about itself.
    Now,
    Handshake,
}

/// An error that the server has sent.
#[derive(Clone, Debug, PartialEq)]
pub struct Problem {
    pub code: i64,
    pub message: String,
}

/// What a server says. Everything else it sends, such as how far it has got, needs no answer.
#[derive(Debug)]
pub enum Heard {
    Answer { id: u64, result: Result<Value, Problem> },
    /// Only older servers ask something.
    Question { id: Value, method: String },
}

pub fn me() -> Value {
    json!({ "name": "AnviLLM", "version": env!("CARGO_PKG_VERSION") })
}

pub fn request(era: Era, id: u64, method: &str, mut params: Value) -> String {
    if era == Era::Now {
        params["_meta"] = json!({
            "io.modelcontextprotocol/protocolVersion": NOW,
            "io.modelcontextprotocol/clientInfo": me(),
            // Nothing beyond tools: no questions to the user, and no use of the model.
            "io.modelcontextprotocol/clientCapabilities": {},
        });
    }
    json!({ "jsonrpc": "2.0", "id": id, "method": method, "params": params }).to_string()
}

pub fn note(method: &str, params: Value) -> String {
    json!({ "jsonrpc": "2.0", "method": method, "params": params }).to_string()
}

/// The only question with an answer is whether AnviLLM is still there.
pub fn reply(id: &Value, method: &str) -> String {
    match method {
        "ping" => json!({ "jsonrpc": "2.0", "id": id, "result": {} }),
        _ => json!({ "jsonrpc": "2.0", "id": id, "error": { "code": UNKNOWN_METHOD, "message": "AnviLLM only uses tools" } }),
    }
    .to_string()
}

/// `None` for a line that needs nothing. Some servers also print other text here.
pub fn hear(line: &[u8]) -> Option<Heard> {
    let mut message: Value = serde_json::from_slice(line).ok()?;
    if let Some(method) = message.get("method") {
        let method = method.as_str()?.to_owned();
        let id = message.get("id").filter(|id| !id.is_null())?.clone();
        return Some(Heard::Question { id, method });
    }
    let id = message.get("id")?.as_u64()?;
    let result = match message.get("error") {
        Some(error) if !error.is_null() => Err(Problem {
            code: error["code"].as_i64().unwrap_or_default(),
            message: error["message"].as_str().unwrap_or("It gave no reason").to_owned(),
        }),
        _ => Ok(message.get_mut("result")?.take()),
    };
    Some(Heard::Answer { id, result })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_new_servers_get_the_part_about_who_asks() {
        let read = |era| serde_json::from_str::<Value>(&request(era, 7, "tools/list", json!({ "cursor": "a" }))).unwrap();
        let (new, old) = (read(Era::Now), read(Era::Handshake));
        assert_eq!(new["params"]["_meta"]["io.modelcontextprotocol/protocolVersion"], NOW);
        assert!(new["params"]["_meta"]["io.modelcontextprotocol/clientCapabilities"].is_object());
        assert_eq!(old["params"], json!({ "cursor": "a" }));
        assert!(!request(Era::Now, 1, "a", json!({ "text": "two\nlines" })).contains('\n'), "a message is one line");
    }

    #[test]
    fn rubbish_and_news_need_nothing() {
        for line in ["", "Server started!", "[]", "5", "{}", r#"{"id":"x","result":{}}"#, r#"{"id":1}"#, r#"{"method":"notifications/progress","params":{}}"#, "\u{0}"] {
            assert!(hear(line.as_bytes()).is_none(), "{line}");
        }
        assert!(matches!(hear(br#"{"id":3,"result":{"a":1}}"#), Some(Heard::Answer { id: 3, result: Ok(_) })));
        assert!(matches!(hear(br#"{"id":3,"error":{"code":-1}}"#), Some(Heard::Answer { result: Err(_), .. })));
        assert!(matches!(hear(br#"{"id":"a","method":"ping"}"#), Some(Heard::Question { .. })));
    }
}
