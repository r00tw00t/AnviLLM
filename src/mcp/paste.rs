//! Reads the JSON that the pages of MCP servers show for other programs, such as
//! `{"mcpServers": {"blender": {"command": "uvx", "args": ["blender-mcp"]}}}`.

use serde_json::{Map, Value};

use super::server::Server;

/// The keys under which programs keep their list.
const LISTS: [&str; 3] = ["mcpServers", "servers", "context_servers"];

/// A server with the values for its environment, which it doesn't hold itself.
pub type Found = (Server, Vec<(String, String)>);

pub fn read(text: &str) -> Result<Vec<Found>, String> {
    let text = text.trim().trim_end_matches(',');
    // Pages often show only the inner part.
    let whole = serde_json::from_str::<Value>(text).or_else(|_| serde_json::from_str(&format!("{{{text}}}")));
    let whole = whole.map_err(|_| "This is not valid JSON".to_owned())?;
    let mut list = &whole;
    if let Some(inner) = whole.get("mcp") {
        list = inner;
    }
    if let Some(inner) = LISTS.iter().find_map(|name| list.get(name)) {
        list = inner;
    }
    let list = list.as_object().ok_or("There is no server in this JSON")?;
    if list.contains_key("command") {
        let command = list["command"].as_str().unwrap_or_default();
        let name = command.rsplit(['/', '\\']).next().unwrap_or_default().to_owned();
        return Ok(vec![one(&name, list)?]);
    }
    let servers = list.iter().filter_map(|(name, server)| Some((name, server.as_object()?)));
    let found = servers.map(|(name, server)| one(name, server)).collect::<Result<Vec<_>, _>>()?;
    if found.is_empty() { Err("There is no server in this JSON".to_owned()) } else { Ok(found) }
}

fn one(name: &str, server: &Map<String, Value>) -> Result<Found, String> {
    let Some(command) = server.get("command").and_then(Value::as_str).filter(|command| !command.trim().is_empty()) else {
        return Err(match server.contains_key("url") || server.contains_key("serverUrl") {
            true => format!("{name} has an address on the network. AnviLLM can only use servers that it starts itself"),
            false => format!("{name} has no command"),
        });
    };
    let arguments = server.get("args").and_then(Value::as_array).into_iter().flatten().map(plain).collect();
    let values = server.get("env").and_then(Value::as_object).into_iter().flatten();
    let values: Vec<_> = values.map(|(name, value)| (name.clone(), plain(value))).collect();
    let mut found = Server::new(name, command.trim(), arguments);
    found.folder = server.get("cwd").and_then(Value::as_str).map(Into::into);
    found.on = server.get("disabled") != Some(&Value::Bool(true));
    Ok((found, values))
}

fn plain(value: &Value) -> String {
    value.as_str().map_or_else(|| value.to_string(), str::to_owned)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_pages_show_is_understood() {
        let inner = r#""blender": { "command": "uvx", "args": ["blender-mcp", 1], "env": { "PORT": 9876 } }"#;
        for text in [
            format!(r#"{{"mcpServers": {{ {inner} }} }}"#),
            format!(r#"{{"mcp": {{"servers": {{ {inner} }} }} }}"#),
            format!("{{ {inner} }}"),
            format!(" {inner},\n"),
        ] {
            let found = read(&text).unwrap();
            let (server, values) = &found[0];
            assert_eq!((found.len(), server.name.as_str(), server.command.as_str()), (1, "blender", "uvx"), "{text}");
            assert_eq!(server.arguments, ["blender-mcp", "1"]);
            assert_eq!(*values, [("PORT".to_owned(), "9876".to_owned())]);
            assert!(server.values.is_empty() && server.on);
        }
        let bare = read(r#"{"command": "C:\\tools\\godot.exe", "args": []}"#).unwrap();
        assert_eq!(bare[0].0.name, "godot_exe");
        assert_eq!(read(r#"{"mcpServers": {"a": {"command": "x"}, "b": {"command": "y", "disabled": true}}}"#).unwrap().len(), 2);
    }

    #[test]
    fn what_does_not_work_is_said() {
        for (text, word) in [("", "no server"), ("hello", "not valid"), ("[1]", "no server"), (r#"{"a": {}}"#, "no command"), (r#"{"servers": {"a": {"url": "https://x"}}}"#, "network")] {
            assert!(read(text).unwrap_err().contains(word), "{text}: {:?}", read(text).err());
        }
    }
}
