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
    restart: Option<u32>,
}

type Levels = [Level; LEVELS];

#[derive(Default)]
struct List {
    pattern: String,
    /// A list that starts anew counts by itself.
    own: bool,
    starts: HashMap<usize, u32>,
    /// Level properties that this list changes.
    levels: HashMap<usize, Level>,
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
                    (pattern, at) = (Some(id), 0);
                }
                "num" => {
                    let id = attribute(attributes, "numId").unwrap_or_default().into_owned();
                    numbers.lists.insert(id.clone(), List::default());
                    (pattern, list, at) = (None, Some(id), 0);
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
                "start" | "numFmt" | "lvlText" | "lvlRestart" => {
                    let text = value().into_owned();
                    if let Some(level) = pattern.as_ref().and_then(|id| numbers.patterns.get_mut(id)).and_then(|levels| levels.get_mut(at)) {
                        set(level, name, &text);
                    } else if let Some(id) = list.as_ref() {
                        if let Some(list) = numbers.lists.get_mut(id) {
                            if name == "start" {
                                list.own = true;
                            }
                            set(list.levels.entry(at).or_default(), name, &text);
                        }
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
        let base = levels.get(level)?;
        let over = list.levels.get(&level);
        let format = over.map(|one| one.format.as_str()).filter(|format| !format.is_empty()).unwrap_or(&base.format);
        let text = over.map(|one| one.text.as_str()).filter(|text| !text.is_empty()).unwrap_or(&base.text);
        let counts = self.counts.entry(if list.own { format!("own {id}") } else { list.pattern.clone() }).or_default();
        let start = |at: usize| {
            if let Some(&start) = list.starts.get(&at) {
                return start;
            }
            let over = list.levels.get(&at);
            over.map(|one| one.start).filter(|start| *start > 0).unwrap_or(levels[at].start)
        };
        let count = counts[level].map_or(start(level), |count| count.saturating_add(1));
        counts[level] = Some(count);
        for deeper in level + 1..LEVELS {
            let rule = list.levels.get(&deeper).and_then(|one| one.restart).or(levels[deeper].restart);
            if rule.map_or(true, |number| number != 0 && (level as u32) < number) {
                counts[deeper] = None;
            }
        }
        match format {
            "bullet" => return Some("-".to_owned()),
            "none" => return None,
            _ => {}
        }
        let mut text = text.to_owned();
        for at in 0..=level {
            let sign = list.levels.get(&at).map(|one| one.format.as_str()).filter(|format| !format.is_empty()).unwrap_or(&levels[at].format);
            text = text.replace(&format!("%{}", at + 1), &written(counts[at].unwrap_or(start(at)), sign));
        }
        Some(text.trim().to_owned()).filter(|text| !text.is_empty())
    }
}

fn set(level: &mut Level, name: &str, value: &str) {
    match name {
        "start" => level.start = value.parse().unwrap_or(1),
        "numFmt" => level.format = value.to_owned(),
        "lvlText" => level.text = value.to_owned(),
        "lvlRestart" => level.restart = value.parse().ok(),
        _ => {}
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

#[cfg(test)]
mod tests {
    use super::*;

    fn numbering(override_xml: &str) -> String {
        format!(
            r#"<w:numbering><w:abstractNum w:abstractNumId="0"><w:lvl w:ilvl="0"><w:start w:val="1"/><w:numFmt w:val="upperRoman"/><w:lvlText w:val="label-%1"/></w:lvl></w:abstractNum><w:num w:numId="1"><w:abstractNumId w:val="0"/><w:lvlOverride w:ilvl="0"><w:lvl w:ilvl="0">{override_xml}</w:lvl></w:lvlOverride></w:num></w:numbering>"#
        )
    }

    #[test]
    fn a_list_override_keeps_only_the_fields_it_changes() {
        let numbers = Numbers::read(&numbering(r#"<w:numFmt w:val="decimal"/>"#));
        let level = numbers.lists["1"].levels.get(&0).unwrap();
        assert_eq!(level.format, "decimal");
        assert!(level.text.is_empty() && level.start == 0 && level.restart.is_none(), "inherited fields are not copied");
    }

    #[test]
    fn a_list_override_uses_the_inherited_label() {
        let mut numbers = Numbers::read(&numbering(r#"<w:numFmt w:val="decimal"/>"#));
        assert_eq!(numbers.next("1", 0).as_deref(), Some("label-1"));
    }
}
