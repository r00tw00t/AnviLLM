//! The numbers of lists and headings. Word doesn't save "2.1" anywhere, only how to count.

use std::collections::HashMap;

use super::xml::{attribute, Event, Reader};

const LEVELS: usize = 9;

#[derive(Clone, Default)]
struct Level {
    format: String,
    /// Such as `%1.%2`.
    text: String,
    start: u32,
}

type Levels = [Level; LEVELS];

#[derive(Default)]
struct List {
    pattern: String,
    /// A list that starts anew counts by itself.
    own: bool,
    starts: HashMap<usize, u32>,
}

#[derive(Default)]
pub struct Numbers {
    patterns: HashMap<String, Levels>,
    lists: HashMap<String, List>,
    counts: HashMap<String, [Option<u32>; LEVELS]>,
}

impl Numbers {
    pub fn read(text: &str) -> Self {
        let mut numbers = Self::default();
        let (mut pattern, mut list) = (None::<String>, None::<String>);
        let mut at = 0;
        for event in Reader::new(text) {
            let Event::Open { name, attributes, .. } = event else {
                if let Event::Close("num") = event {
                    list = None;
                }
                continue;
            };
            let value = || attribute(attributes, "val").unwrap_or_default();
            match name {
                "abstractNum" => {
                    let id = attribute(attributes, "abstractNumId").unwrap_or_default().into_owned();
                    numbers.patterns.insert(id.clone(), Levels::default());
                    pattern = Some(id);
                }
                "num" => {
                    let id = attribute(attributes, "numId").unwrap_or_default().into_owned();
                    numbers.lists.insert(id.clone(), List::default());
                    (pattern, list) = (None, Some(id));
                }
                "lvl" | "lvlOverride" => at = attribute(attributes, "ilvl").and_then(|level| level.parse().ok()).unwrap_or(LEVELS),
                "abstractNumId" | "startOverride" => {
                    let Some(list) = list.as_ref().and_then(|id| numbers.lists.get_mut(id)) else { continue };
                    if name == "abstractNumId" {
                        list.pattern = value().into_owned();
                    } else if let Ok(start) = value().parse() {
                        list.own = true;
                        list.starts.insert(at, start);
                    }
                }
                "start" | "numFmt" | "lvlText" => {
                    let levels = pattern.as_ref().and_then(|id| numbers.patterns.get_mut(id));
                    let Some(level) = levels.and_then(|levels| levels.get_mut(at)) else { continue };
                    match name {
                        "start" => level.start = value().parse().unwrap_or(1),
                        "numFmt" => level.format = value().into_owned(),
                        _ => level.text = value().into_owned(),
                    }
                }
                _ => {}
            }
        }
        numbers
    }

    /// What stands before the next paragraph of this list. `None` when it has nothing there.
    pub fn next(&mut self, id: &str, level: usize) -> Option<String> {
        let list = self.lists.get(id)?;
        let levels = self.patterns.get(&list.pattern)?;
        let this = levels.get(level)?;
        let counts = self.counts.entry(if list.own { format!("own {id}") } else { list.pattern.clone() }).or_default();
        let start = |at: usize| list.starts.get(&at).copied().unwrap_or(levels[at].start);
        let count = counts[level].map_or(start(level), |count| count.saturating_add(1));
        counts[level] = Some(count);
        counts[level + 1..].fill(None);
        match this.format.as_str() {
            "bullet" => return Some("-".to_owned()),
            "none" => return None,
            _ => {}
        }
        let mut text = this.text.clone();
        for at in 0..=level {
            text = text.replace(&format!("%{}", at + 1), &written(counts[at].unwrap_or(start(at)), &levels[at].format));
        }
        Some(text.trim().to_owned()).filter(|text| !text.is_empty())
    }
}

fn written(count: u32, format: &str) -> String {
    match format {
        "lowerLetter" => letters(count),
        "upperLetter" => letters(count).to_uppercase(),
        "lowerRoman" => roman(count),
        "upperRoman" => roman(count).to_uppercase(),
        "decimalZero" => format!("{count:02}"),
        _ => count.to_string(),
    }
}

/// a to z, then aa to zz.
fn letters(count: u32) -> String {
    let Some(at) = count.checked_sub(1).filter(|at| *at < 26 * 20) else { return count.to_string() };
    String::from(char::from(b'a' + (at % 26) as u8)).repeat(at as usize / 26 + 1)
}

fn roman(count: u32) -> String {
    const SIGNS: [(u32, &str); 13] = [
        (1000, "m"), (900, "cm"), (500, "d"), (400, "cd"), (100, "c"), (90, "xc"), (50, "l"), (40, "xl"), (10, "x"), (9, "ix"),
        (5, "v"), (4, "iv"), (1, "i"),
    ];
    if !(1..4000).contains(&count) {
        return count.to_string();
    }
    let mut rest = count;
    let mut text = String::new();
    for (value, sign) in SIGNS {
        while rest >= value {
            text.push_str(sign);
            rest -= value;
        }
    }
    text
}
