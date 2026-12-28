//! Goes through the text of a Word file and collects its paragraphs.

use super::numbers::Numbers;
use super::styles::{outline, Styles};
use super::table::Table;
use super::xml::{attribute, is_on, Event, Reader};
use crate::documents::tidy::{clean, wrap};
use crate::documents::MOST_TEXT;

/// With everything in them: the second version of a picture's text, what was deleted or moved away, how something
/// looked before a change, and the small letters above Japanese words.
const SKIPPED: [&str; 10] =
    ["Fallback", "del", "moveFrom", "pPrChange", "rPrChange", "tblPrChange", "trPrChange", "tcPrChange", "sectPrChange", "rt"];
const MOST_INDENT: usize = 8;

#[derive(Default)]
struct Paragraph {
    text: String,
    style: Option<String>,
    heading: Option<usize>,
    list: Option<String>,
    level: Option<usize>,
}

/// The document, a cell of a table or a box with text.
#[derive(Default)]
struct Frame {
    /// How each one begins its further lines, whether it stands close to the one before, and its text.
    paragraphs: Vec<(String, bool, String)>,
    /// Of a cell.
    span: usize,
}

pub struct Body<'a> {
    styles: &'a Styles,
    numbers: Numbers,
    frames: Vec<Frame>,
    paragraphs: Vec<Paragraph>,
    tables: Vec<Table>,
    notes: Vec<String>,
    /// Depth inside something that is left out.
    skipped: usize,
    in_run: bool,
    in_text: bool,
    hidden: bool,
    letters: usize,
}

impl<'a> Body<'a> {
    pub fn new(styles: &'a Styles, numbers: Numbers) -> Self {
        Self {
            styles, numbers, frames: vec![Frame::default()], paragraphs: Vec::new(), tables: Vec::new(), notes: Vec::new(),
            skipped: 0, in_run: false, in_text: false, hidden: false, letters: 0,
        }
    }

    /// False when there is more than anyone will read.
    pub fn read(&mut self, text: &str) -> bool {
        for event in Reader::new(text) {
            self.take(event);
            if self.letters > MOST_TEXT {
                return false;
            }
        }
        true
    }

    fn take(&mut self, event: Event) {
        if self.skipped > 0 {
            match event {
                Event::Open { empty: false, .. } => self.skipped += 1,
                Event::Close(_) => self.skipped -= 1,
                _ => {}
            }
            return;
        }
        match event {
            Event::Open { name, empty: false, .. } if SKIPPED.contains(&name) => self.skipped = 1,
            Event::Open { name, attributes, empty } => {
                self.open(name, attributes);
                if empty {
                    self.close(name);
                }
            }
            Event::Close(name) => self.close(name),
            Event::Text(text) if self.in_text => self.write(&text),
            Event::Text(_) => {}
        }
    }

    fn write(&mut self, text: &str) {
        if let Some(paragraph) = self.paragraphs.last_mut().filter(|_| !self.hidden) {
            self.letters += text.len();
            clean(text, &mut paragraph.text);
        }
    }

    fn open(&mut self, name: &str, attributes: &str) {
        let value = || attribute(attributes, "val").map(|value| value.into_owned());
        match name {
            "p" => {
                self.letters += 1;
                self.paragraphs.push(Paragraph::default());
            }
            "r" => (self.in_run, self.hidden) = (true, false),
            "t" => self.in_text = true,
            "tbl" => self.tables.push(Table::default()),
            "tr" => self.tables.last_mut().into_iter().for_each(Table::row),
            "tc" | "txbxContent" => self.frames.push(Frame { span: 1, ..Frame::default() }),
            "gridSpan" => {
                if let (Some(frame), Some(span)) = (self.frames.last_mut(), value().and_then(|span| span.parse().ok())) {
                    frame.span = span;
                }
            }
            _ if self.in_run => match name {
                "vanish" => self.hidden = is_on(attributes),
                "tab" => self.write("\t"),
                "br" | "cr" => self.write("\n"),
                "noBreakHyphen" => self.write("-"),
                "footnoteReference" | "endnoteReference" => {
                    let letter = if name == "endnoteReference" { "e" } else { "" };
                    let id = format!("{letter}{}", attribute(attributes, "id").unwrap_or_default());
                    self.write(&format!("[^{id}]"));
                    self.notes.push(id);
                }
                _ => {}
            },
            _ => {
                let Some(paragraph) = self.paragraphs.last_mut() else { return };
                match name {
                    "pStyle" => paragraph.style = value(),
                    "numId" => paragraph.list = value(),
                    "ilvl" => paragraph.level = value().and_then(|level| level.parse().ok()),
                    "outlineLvl" => paragraph.heading = value().and_then(|level| outline(&level)),
                    _ => {}
                }
            }
        }
    }

    fn close(&mut self, name: &str) {
        match name {
            "p" => self.end_paragraph(),
            "r" => (self.in_run, self.hidden) = (false, false),
            "t" => self.in_text = false,
            "tc" if self.frames.len() > 1 => {
                let Some(frame) = self.frames.pop() else { return };
                let texts: Vec<_> = frame.paragraphs.into_iter().map(|(_, _, text)| text).collect();
                self.tables.last_mut().into_iter().for_each(|table| table.cell(&texts, frame.span));
            }
            "txbxContent" if self.frames.len() > 1 => {
                let inside = self.frames.pop().map(|frame| frame.paragraphs).unwrap_or_default();
                self.frame().paragraphs.extend(inside);
            }
            "tbl" => {
                let lines = self.tables.pop().map(Table::lines).unwrap_or_default();
                let rows = lines.into_iter().enumerate().map(|(at, line)| (String::new(), at > 0, line));
                self.frame().paragraphs.extend(rows);
            }
            _ => {}
        }
    }

    fn frame(&mut self) -> &mut Frame {
        if self.frames.is_empty() {
            self.frames.push(Frame::default());
        }
        let last = self.frames.len() - 1;
        &mut self.frames[last]
    }

    fn end_paragraph(&mut self) {
        let Some(paragraph) = self.paragraphs.pop() else { return };
        let look = paragraph.style.as_deref().map(|style| self.styles.look(style)).unwrap_or_default();
        let level = paragraph.level.or(look.level).unwrap_or(0);
        // List 0 means none, against what the style says.
        let list = paragraph.list.or(look.list).filter(|list| list != "0");
        let text = paragraph.text.trim();
        if text.is_empty() {
            return;
        }
        let mark = list.as_deref().and_then(|list| self.numbers.next(list, level));
        let in_table = self.frames.len() > 1;
        let heading = paragraph.heading.or(look.heading).filter(|_| !in_table);
        let entry = match (heading, mark) {
            (Some(heading), mark) => {
                let number = mark.filter(|mark| mark != "-").map_or(String::new(), |mark| format!("{mark} "));
                (String::new(), false, format!("{} {number}{}", "#".repeat(heading.min(6)), text.replace('\n', " ")))
            }
            (None, Some(mark)) => {
                let indent = "  ".repeat(level.min(MOST_INDENT));
                let close = self.frame().paragraphs.last().is_some_and(|(before, _, _)| !before.is_empty());
                (format!("{indent}  "), close, format!("{indent}{mark} {text}"))
            }
            (None, None) => (String::new(), false, text.to_owned()),
        };
        self.frame().paragraphs.push(entry);
    }

    /// In the order in which the text names them, each once.
    pub fn notes_used(&mut self) -> Vec<String> {
        let mut seen = std::collections::HashSet::new();
        std::mem::take(&mut self.notes).into_iter().filter(|id| seen.insert(id.clone())).collect()
    }

    pub fn end(self) -> String {
        let mut text = String::new();
        for (indent, close, paragraph) in self.frames.into_iter().flat_map(|frame| frame.paragraphs) {
            if !close && !text.is_empty() {
                text.push('\n');
            }
            // A row of a table stays whole, unless it is very long.
            if paragraph.starts_with('|') && paragraph.len() < 900 {
                text.push_str(&paragraph);
                text.push('\n');
            } else {
                wrap(&paragraph, &indent, &mut text);
            }
        }
        if !text.is_empty() {
            text.push('\n');
        }
        text
    }
}

/// The footnotes with their ids.
pub fn notes(text: &str, styles: &Styles) -> Vec<(String, String)> {
    let mut notes = Vec::new();
    let mut open: Option<(String, Body)> = None;
    for event in Reader::new(text) {
        match event {
            Event::Open { name: "footnote" | "endnote", attributes, empty: false } => {
                let id = attribute(attributes, "id").unwrap_or_default().into_owned();
                open = Some((id, Body::new(styles, Numbers::default())));
            }
            Event::Close("footnote" | "endnote") => {
                notes.extend(open.take().map(|(id, body)| (id, body.end().split_whitespace().collect::<Vec<_>>().join(" "))));
            }
            event => {
                if let Some((_, body)) = &mut open {
                    body.take(event);
                }
            }
        }
    }
    notes.retain(|(_, text)| !text.is_empty());
    notes
}
