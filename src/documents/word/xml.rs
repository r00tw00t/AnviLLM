//! Goes through XML from start to end. It knows only what Office files need: no document types, so no entities of
//! their own and nothing from outside, and only the last part of names such as `w:tbl`.

use std::borrow::Cow;

pub enum Event<'a> {
    Open { name: &'a str, attributes: &'a str, empty: bool },
    Close(&'a str),
    Text(Cow<'a, str>),
}

pub struct Reader<'a> {
    rest: &'a str,
    broken: bool,
}

impl<'a> Reader<'a> {
    pub fn new(text: &'a str) -> Self {
        Self { rest: text, broken: false }
    }

    pub fn broken(&self) -> bool {
        self.broken
    }

    fn until(&mut self, end: &str) -> Option<&'a str> {
        let Some(at) = self.rest.find(end) else {
            self.broken = true;
            return None;
        };
        let found = &self.rest[..at];
        self.rest = &self.rest[at + end.len()..];
        Some(found)
    }

    /// What stands in a tag. A value can have a `>` in it.
    fn tag(&mut self) -> Option<&'a str> {
        let mut quote = None;
        let Some(end) = self.rest.bytes().position(|byte| match quote {
            Some(open) => {
                if byte == open {
                    quote = None;
                }
                false
            }
            None if byte == b'"' || byte == b'\'' => {
                quote = Some(byte);
                false
            }
            None => byte == b'>',
        }) else {
            self.broken = true;
            return None;
        };
        let tag = &self.rest[..end];
        self.rest = &self.rest[end + 1..];
        Some(tag)
    }
}

impl<'a> Iterator for Reader<'a> {
    type Item = Event<'a>;

    /// Ends at the first thing that is not XML as Office writes it.
    fn next(&mut self) -> Option<Event<'a>> {
        loop {
            if self.rest.is_empty() {
                return None;
            }
            if !self.rest.starts_with('<') {
                let end = self.rest.find('<').unwrap_or(self.rest.len());
                let text = &self.rest[..end];
                self.rest = &self.rest[end..];
                return Some(Event::Text(plain(text)));
            }
            self.rest = &self.rest[1..];
            if let Some(rest) = self.rest.strip_prefix("!--") {
                self.rest = rest;
                self.until("-->")?;
            } else if let Some(rest) = self.rest.strip_prefix("![CDATA[") {
                self.rest = rest;
                return self.until("]]>").map(|text| Event::Text(text.into()));
            } else if self.rest.starts_with('?') {
                self.until("?>")?;
            } else if self.rest.starts_with('!') {
                self.broken = true;
                self.rest = "";
            } else if let Some(rest) = self.rest.strip_prefix('/') {
                self.rest = rest;
                return self.tag().map(|tag| Event::Close(local(tag.trim())));
            } else {
                let tag = self.tag()?;
                let (tag, empty) = tag.strip_suffix('/').map_or((tag, false), |tag| (tag, true));
                let (name, attributes) = tag.split_once(|letter: char| letter.is_ascii_whitespace()).unwrap_or((tag, ""));
                return Some(Event::Open { name: local(name), attributes, empty });
            }
        }
    }
}

fn local(name: &str) -> &str {
    name.rsplit(':').next().unwrap_or(name)
}

pub fn attribute<'a>(attributes: &'a str, wanted: &str) -> Option<Cow<'a, str>> {
    let mut rest = attributes;
    loop {
        let (name, after) = rest.split_once('=')?;
        let after = after.trim_start();
        let quote = after.chars().next().filter(|quote| matches!(quote, '"' | '\''))?;
        let (value, after) = after[1..].split_once(quote)?;
        if local(name.trim()) == wanted {
            return Some(plain(value));
        }
        rest = after;
    }
}

/// Whether a switch such as `<w:vanish/>` is on.
pub fn is_on(attributes: &str) -> bool {
    !attribute(attributes, "val").is_some_and(|value| matches!(&*value, "0" | "false" | "off"))
}

fn plain(text: &str) -> Cow<'_, str> {
    if !text.contains('&') {
        return text.into();
    }
    let mut whole = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = rest.find('&') {
        whole.push_str(&rest[..at]);
        rest = &rest[at..];
        // The longest is `&#x10FFFF;`
        let end = rest.bytes().take(12).position(|byte| byte == b';');
        match end.and_then(|end| Some((end, letter(&rest[1..end])?))) {
            Some((end, letter)) => {
                whole.push(letter);
                rest = &rest[end + 1..];
            }
            None => {
                whole.push('&');
                rest = &rest[1..];
            }
        }
    }
    whole.push_str(rest);
    whole.into()
}

fn letter(name: &str) -> Option<char> {
    match name {
        "amp" => Some('&'),
        "lt" => Some('<'),
        "gt" => Some('>'),
        "quot" => Some('"'),
        "apos" => Some('\''),
        _ => {
            let number = name.strip_prefix('#')?;
            let code = match number.strip_prefix(['x', 'X']) {
                Some(number) => u32::from_str_radix(number, 16),
                None => number.parse(),
            };
            char::from_u32(code.ok()?)
        }
    }
}
