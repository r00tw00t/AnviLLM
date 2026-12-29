//! The values that a server gets in its environment, such as a token. All of them lie in the store for
//! keys, because nobody but the user knows which ones are secret.

use super::server::Server;
use crate::cloud::key::{self, Key, Owner};

struct Secret<'a> {
    server: &'a str,
    name: &'a str,
}

impl Owner for Secret<'_> {
    fn place(&self) -> String {
        format!("mcp/{}/{}", self.server, self.name)
    }

    fn title(&self) -> String {
        format!("{} for {}", self.name, self.server)
    }

    fn read(&self, text: &str) -> Result<Key, String> {
        Key::read_value(text)
    }
}

/// Who keeps them, or `None` when they are gone with the window.
pub use key::keeper;

pub fn save(server: &str, name: &str, value: &str) -> Result<(), String> {
    let secret = Secret { server, name };
    key::save(&secret, &secret.read(value).map_err(|problem| format!("{name}: {problem}"))?)
}

pub fn load(server: &str, name: &str) -> Option<String> {
    key::load(&Secret { server, name }).map(|key| key.value().to_owned())
}

/// Reads the value and says why when the store could not be read.
pub fn try_load(server: &str, name: &str) -> Result<Option<String>, String> {
    key::try_load(&Secret { server, name })
        .map(|key| key.map(|key| key.value().to_owned()))
        .map_err(|problem| format!("The value of {name} could not be read: {problem}"))
}

pub fn forget(server: &str, name: &str) {
    key::forget(&Secret { server, name });
}

/// Shorter ones, such as a port, are also parts of other words.
const SHORTEST: usize = 8;

/// Name and value of each.
#[derive(Clone, Default)]
pub struct Values(Vec<(String, String)>);

impl Values {
    pub fn of(server: &Server) -> Result<Self, String> {
        let one = |name: &String| {
            let value = load(&server.name, name);
            let value = value.ok_or_else(|| format!("The value of {name} is missing. Type it again in the settings, Advanced, MCP servers, Edit."));
            Ok((name.clone(), value?))
        };
        server.values.iter().map(one).collect::<Result<_, String>>().map(Self)
    }

    /// Only the values that are there, for work that has to go on without them.
    pub fn present(server: &Server) -> Self {
        let one = |name: &String| load(&server.name, name).map(|value| (name.clone(), value));
        Self(server.values.iter().filter_map(one).collect())
    }

    #[cfg(test)]
    pub(super) fn made(pairs: &[(&str, &str)]) -> Self {
        Self(pairs.iter().map(|(name, value)| ((*name).to_owned(), (*value).to_owned())).collect())
    }

    pub fn check(name: &str, value: &str) -> Result<(), String> {
        Secret { server: "", name }.read(value).map(|_| ()).map_err(|problem| format!("{name}: {problem}"))
    }

    pub fn iter(&self) -> impl Iterator<Item = &(String, String)> {
        self.0.iter()
    }

    /// Whether a value is in this text, as it would be in something that must not change.
    pub fn appears_in(&self, text: &str) -> bool {
        self.0.iter().any(|(_, value)| value.len() >= SHORTEST && text.contains(value.as_str()))
    }

    /// A server may repeat a value in what it says. Neither the chat nor an error shows it.
    pub fn take_out_of(&self, text: String) -> String {
        let long: Vec<(&str, &str)> = self.0.iter().filter(|(_, value)| value.len() >= SHORTEST).map(|(name, value)| (name.as_str(), value.as_str())).collect();
        if long.is_empty() {
            return text;
        }
        let mut out = String::with_capacity(text.len());
        let mut at = 0;
        while at < text.len() {
            let rest = &text[at..];
            let mut found: Option<(&str, &str)> = None;
            for &(name, value) in &long {
                if rest.starts_with(value) && found.is_none_or(|(_, old)| value.len() > old.len()) {
                    found = Some((name, value));
                }
            }
            match found {
                Some((name, value)) => {
                    out.push('[');
                    out.push_str(name);
                    out.push(']');
                    at += value.len();
                }
                None => {
                    let letter = rest.chars().next().unwrap();
                    out.push(letter);
                    at += letter.len_utf8();
                }
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn values_are_kept_for_one_server_and_never_shown() {
        let mut server = Server::new("secrets-test", "x", Vec::new());
        server.values = vec!["TOKEN".to_owned()];
        assert!(Values::of(&server).err().unwrap().contains("TOKEN"));
        save("secrets-test", "TOKEN", "my secret å").unwrap();
        assert!(load("other-test", "TOKEN").is_none());
        let values = Values::of(&server).unwrap();
        assert_eq!(values.take_out_of("Wrong: my secret å!".to_owned()), "Wrong: [TOKEN]!");
        assert!(save("secrets-test", "TOKEN", "two\nlines").is_err());
        forget("secrets-test", "TOKEN");
        assert!(load("secrets-test", "TOKEN").is_none());
    }

    #[test]
    fn a_replacement_is_not_replaced_again() {
        let values = Values::made(&[("MASKEDWORD", "secretword"), ("BRACKET", "[MASKEDWORD]")]);
        assert_eq!(values.take_out_of("secretword".to_owned()), "[MASKEDWORD]");
    }

    #[test]
    fn repeated_values_are_taken_out_once() {
        let values = Values::made(&[("TOKENKEY_TOKENKEY_0", "TOKENKEY"), ("TOKENKEY_TOKENKEY_1", "TOKENKEY")]);
        let out = values.take_out_of("TOKENKEY".to_owned());
        assert_eq!(out, "[TOKENKEY_TOKENKEY_0]");
        assert!(out.len() < 100, "the marker is not rescanned: {}", out.len());
    }

    #[test]
    fn the_longest_configured_value_wins() {
        let values = Values::made(&[("SHORT", "abcdefgh"), ("LONG", "abcdefghij")]);
        assert_eq!(values.take_out_of("abcdefghij".to_owned()), "[LONG]");
    }
}
