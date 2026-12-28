//! One MCP server as the user has set it up, and what is known about its tools.

use std::path::PathBuf;

use serde::{Deserialize, Serialize};
use serde_json::Value;

/// Letters of a name. It stands before every one of its tools, so a long one costs room in the chat.
const LONGEST_NAME: usize = 24;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Server {
    pub name: String,
    pub command: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub arguments: Vec<String>,
    /// Where it starts. Without one, that is the user's own folder.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub folder: Option<PathBuf>,
    /// Names of the values it gets in its environment. The values lie in the store for keys.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub values: Vec<String>,
    #[serde(default = "yes")]
    pub on: bool,
    /// As it listed them the last time, so that it doesn't have to run before it is used.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tools: Vec<Listed>,
    /// Names of the tools that the model doesn't hear about.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub left_out: Vec<String>,
}

/// A tool in the server's own words.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Listed {
    pub name: String,
    #[serde(default)]
    pub description: String,
    #[serde(default, rename = "inputSchema")]
    pub schema: Value,
}

fn yes() -> bool {
    true
}

impl Server {
    pub fn new(name: &str, command: &str, arguments: Vec<String>) -> Self {
        Self {
            name: clean_name(name),
            command: command.to_owned(),
            arguments,
            folder: None,
            values: Vec::new(),
            on: true,
            tools: Vec::new(),
            left_out: Vec::new(),
        }
    }

    /// Whether another program would run, or the same one in another way.
    pub fn starts_like(&self, other: &Self) -> bool {
        self.command == other.command && self.arguments == other.arguments && self.folder == other.folder && self.values == other.values
    }

    pub fn uses(&self, tool: &Listed) -> bool {
        !self.left_out.contains(&tool.name)
    }
}

/// Only what fits in the name of a tool, for every model and service.
pub fn clean_name(name: &str) -> String {
    let fits = |letter: char| if letter.is_ascii_alphanumeric() || letter == '-' { letter } else { '_' };
    let letters: String = name.trim().chars().map(fits).collect();
    // Two of them stand between the names of server and tool.
    let words: Vec<_> = letters.split('_').filter(|word| !word.is_empty()).collect();
    words.join("_").chars().take(LONGEST_NAME).collect::<String>().trim_end_matches('_').to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_fit_in_the_name_of_a_tool() {
        for (name, clean) in [("Blender", "Blender"), (" my server! ", "my_server"), ("a__b", "a_b"), ("@x/y-z", "x_y-z"), ("å", ""), (&"a".repeat(99), &"a".repeat(24))] {
            assert_eq!(clean_name(name), clean, "{name}");
        }
    }
}
