//! What a paragraph gets from its style: whether it is a heading, and its list.

use std::collections::HashMap;

use super::xml::{attribute, Event, Reader};

/// Styles are based on each other. More steps than this are a circle.
const DEEPEST: usize = 20;

#[derive(Default, Clone)]
struct Style {
    based_on: Option<String>,
    heading: Option<usize>,
    list: Option<String>,
    level: Option<usize>,
}

/// What counts for a paragraph with this style.
#[derive(Default, Clone, PartialEq, Debug)]
pub struct Look {
    /// From 1.
    pub heading: Option<usize>,
    pub list: Option<String>,
    pub level: Option<usize>,
}

#[derive(Default)]
pub struct Styles(HashMap<String, Style>);

impl Styles {
    pub fn read(text: &str) -> Self {
        let mut styles = HashMap::new();
        let mut open: Option<(String, Style)> = None;
        for event in Reader::new(text) {
            match event {
                Event::Open { name: "style", attributes, empty: false } => {
                    let id = attribute(attributes, "styleId").unwrap_or_default().into_owned();
                    open = Some((id, Style::default()));
                }
                Event::Open { name, attributes, .. } => {
                    let Some((_, style)) = &mut open else { continue };
                    let Some(value) = attribute(attributes, "val") else { continue };
                    match name {
                        "name" => style.heading = style.heading.or(heading_named(&value)),
                        "basedOn" => style.based_on = Some(value.into_owned()),
                        "outlineLvl" => style.heading = outline(&value).or(style.heading),
                        "numId" => style.list = Some(value.into_owned()),
                        "ilvl" => style.level = value.parse().ok(),
                        _ => {}
                    }
                }
                Event::Close("style") => styles.extend(open.take()),
                _ => {}
            }
        }
        Self(styles)
    }

    pub fn look(&self, id: &str) -> Look {
        let mut look = Look::default();
        let mut next = Some(id);
        for _ in 0..DEEPEST {
            let Some(style) = next.and_then(|id| self.0.get(id)) else { break };
            look.heading = look.heading.or(style.heading);
            look.level = look.level.or(style.level);
            look.list = look.list.or_else(|| style.list.clone());
            next = style.based_on.as_deref();
        }
        look
    }
}

/// Word keeps these names in English in every language.
fn heading_named(name: &str) -> Option<usize> {
    let name = name.to_lowercase();
    match name.strip_prefix("heading ") {
        Some(level) => level.parse().ok().filter(|level| (1..=9).contains(level)),
        None => (name == "title").then_some(1),
    }
}

/// Word counts from 0, and 9 is plain text.
pub fn outline(value: &str) -> Option<usize> {
    value.parse::<usize>().ok().filter(|level| *level < 9).map(|level| level + 1)
}
