//! Word files (.docx): a ZIP with XML inside. The text comes out as simple Markdown, with headings, lists,
//! tables and footnotes.
//!
//! Left out: headers and footers, comments, deleted and hidden text, pictures.

use std::collections::HashMap;

use super::Document;
use body::Body;
use numbers::Numbers;
use styles::Styles;
use zip::Zip;

mod body;
mod numbers;
mod styles;
mod table;
#[cfg(test)]
pub mod tests;
mod xml;
mod zip;

/// How a file with a password begins. Word puts the locked file into this older container.
const LOCKED: &[u8] = &[0xD0, 0xCF, 0x11, 0xE0];

pub fn read(bytes: &[u8]) -> Result<Document, String> {
    if bytes.starts_with(LOCKED) {
        return Err("it needs a password, or is in Word's old format. Open it in Word and save a copy without a password as .docx".to_owned());
    }
    let mut zip = Zip::open(bytes).ok_or("it is not a Word file, or it is damaged")?;
    let main = main_part(&mut zip);
    let folder = main.rsplit_once('/').map_or("", |(folder, _)| folder);
    let mut part = |name: &str| zip.text(&format!("{folder}/{name}")).unwrap_or_default();
    let styles = Styles::read(&part("styles.xml"));
    let numbers = Numbers::read(&part("numbering.xml"));
    let mut notes = Vec::new();
    for (name, letter) in [("footnotes.xml", ""), ("endnotes.xml", "e")] {
        notes.extend(body::notes(&part(name), &styles).into_iter().map(|(id, text)| (format!("{letter}{id}"), text)));
    }
    let notes: HashMap<String, String> = notes.into_iter().collect();
    let text = zip.text(&main).ok_or("it is damaged, or too large to read")?;
    let mut body = Body::new(&styles, numbers);
    let whole = body.read(&text);
    let used = body.notes_used();
    let mut text = body.end();
    for id in used {
        if let Some(note) = notes.get(&id) {
            super::tidy::wrap(&format!("[^{id}]: {note}"), "  ", &mut text);
        }
    }
    if text.trim().is_empty() {
        return Err("it has no text. If it holds pictures of pages, add those as pictures".to_owned());
    }
    Ok(Document { text, pages: None, more: !whole })
}

/// Nearly always `word/document.xml`, but the file itself says which.
fn main_part(zip: &mut Zip) -> String {
    let links = zip.text("_rels/.rels").unwrap_or_default();
    let mut found = xml::Reader::new(&links).filter_map(|event| match event {
        xml::Event::Open { name: "Relationship", attributes, .. } => {
            let kind = xml::attribute(attributes, "Type")?;
            kind.ends_with("/officeDocument").then(|| xml::attribute(attributes, "Target")).flatten()
        }
        _ => None,
    });
    let found = found.next().map(|target| target.trim_start_matches('/').to_owned());
    found.unwrap_or_else(|| "word/document.xml".to_owned())
}
