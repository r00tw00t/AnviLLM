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

pub fn forget(server: &str, name: &str) {
    key::forget(&Secret { server, name });
}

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

    pub fn iter(&self) -> impl Iterator<Item = &(String, String)> {
        self.0.iter()
    }

    /// A server may repeat a value in what it says. Neither the chat nor an error shows it.
    pub fn take_out_of(&self, text: String) -> String {
        /// Shorter ones, such as a port, are also parts of other words.
        const SHORTEST: usize = 8;
        let long = self.0.iter().filter(|(_, value)| value.len() >= SHORTEST);
        long.fold(text, |text, (name, value)| if text.contains(value) { text.replace(value, &format!("[{name}]")) } else { text })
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
}
