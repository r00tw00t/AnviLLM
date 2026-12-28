//! Where a service is, such as `https://api.commandcode.ai/provider/v1`.

use super::place::is_here;

/// The start of all its addresses, taken apart.
#[derive(Clone, PartialEq, Debug)]
pub struct Address {
    /// With HTTPS. Without it the key could be read on the way, so that is only for a server on
    /// this computer.
    pub secure: bool,
    pub host: String,
    pub port: u16,
    pub path: String,
}

impl Address {
    pub fn read(text: &str) -> Result<Self, String> {
        let text = text.trim().trim_end_matches('/');
        if text.is_empty() {
            return Err("Enter the server address first".to_owned());
        }
        let text = text.strip_suffix("/chat/completions").unwrap_or(text);
        let (secure, rest) = match text.split_once("://") {
            Some((scheme, rest)) if scheme.eq_ignore_ascii_case("https") => (true, rest),
            Some((scheme, rest)) if scheme.eq_ignore_ascii_case("http") => (false, rest),
            _ => return Err("The address must start with https://".to_owned()),
        };
        let (place, path) = rest.find('/').map_or((rest, ""), |at| rest.split_at(at));
        let (host, port) = match place.split_once(':') {
            Some((host, port)) => (host, port.parse().map_err(|_| "The port in the address is not a number")?),
            None => (place, if secure { 443 } else { 80 }),
        };
        let fits = |letter: char| letter.is_ascii_alphanumeric() || ".-_~/%".contains(letter);
        if host.is_empty() || !host.chars().all(|letter| letter != '/' && fits(letter)) || !path.chars().all(fits) {
            return Err("This doesn't look like an address".to_owned());
        }
        let host = host.to_lowercase();
        if !secure && !is_here(&host) {
            return Err("Only https:// is safe for your API key. http:// only works for this computer".to_owned());
        }
        Ok(Self { secure, host, port, path: path.to_owned() })
    }

    /// A key belongs to this and never goes anywhere else.
    pub fn origin(&self) -> String {
        format!("{}://{}:{}", if self.secure { "https" } else { "http" }, self.host, self.port)
    }

    /// It answers on this computer, so nothing leaves it.
    pub fn is_here(&self) -> bool {
        is_here(&self.host)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_address_is_taken_apart() {
        let address = Address::read(" https://API.commandcode.ai/provider/v1/ ").unwrap();
        assert_eq!((address.host.as_str(), address.port), ("api.commandcode.ai", 443));
        assert_eq!(address.path, "/provider/v1");
        assert_eq!(address.origin(), "https://api.commandcode.ai:443");
        assert_eq!(Address::read("https://a.b/v1/chat/completions").unwrap().path, "/v1");
        let here = Address::read("http://127.0.0.1:8080/v1").unwrap();
        assert!(here.is_here() && here.port == 8080);
    }

    #[test]
    fn a_key_never_travels_openly_or_to_another_place() {
        for wrong in [
            "api.commandcode.ai/v1", "http://api.commandcode.ai/v1", "https://", "https://a.b:x/v1",
            "https://me:secret@evil.example/v1", "https://a.b/v1?key=1", "https://a.b/v1\r\nHost: c",
            "http://127.0.0.1.evil.example/v1", "ftp://a.b",
        ] {
            assert!(Address::read(wrong).is_err(), "{wrong}");
        }
    }
}
