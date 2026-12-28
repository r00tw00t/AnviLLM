//! PDF files. They hold no text as such, only letters with their places on the page. `hayro-syntax` reads the file,
//! `content.rs` follows the drawing, `font.rs` knows which letter is meant and how wide it is, and `lines.rs` makes
//! lines and words of it.

use std::time::{Duration, Instant};

use hayro_syntax::{DecryptionError, LoadPdfError, Pdf};

use super::outline::page_mark;
use super::{Document, MOST_TEXT};
use content::Reader;

mod annotations;
mod content;
mod encoding;
mod font;
mod lines;
mod matrix;
mod names;
#[cfg(test)]
mod tests;
mod widths;

/// After this the text ends with the page that was read last. `apart.rs` waits longer.
const LONGEST: Duration = Duration::from_secs(20);

pub fn read(bytes: Vec<u8>) -> Result<Document, String> {
    let until = Instant::now() + LONGEST;
    let pdf = Pdf::new(bytes).map_err(|error| match error {
        LoadPdfError::Decryption(DecryptionError::PasswordProtected) => "it needs a password. Save a copy without one",
        LoadPdfError::Decryption(_) => "it is locked in a way that can't be opened here. Save a copy without protection",
        LoadPdfError::Invalid => "it is not a PDF file, or it is damaged",
    })?;
    let pages = pdf.pages();
    if pages.is_empty() {
        return Err("it has no pages, or it is damaged".to_owned());
    }
    let mut reader = Reader::new(until);
    let (mut text, mut more) = (String::new(), false);
    for (at, page) in pages.iter().enumerate() {
        if Instant::now() > until || text.len() > MOST_TEXT {
            more = true;
            break;
        }
        let words = reader.page(page);
        text.push_str(&page_mark(at + 1, pages.len()));
        text.push_str("\n\n");
        text.push_str(if words.is_empty() { "(no text on this page)" } else { &words });
        text.push_str("\n\n");
    }
    let (letters, unknown) = (reader.letters, reader.unknown);
    if letters == 0 {
        return Err("it has no text, only pictures of pages, as from a scanner. Add the pages you need as pictures instead".to_owned());
    }
    if unknown * 2 > letters {
        return Err("its fonts don't say which letters they show, so its text can't be read. Add the pages you need as pictures instead".to_owned());
    }
    text.truncate(text.trim_end().len());
    text.push('\n');
    Ok(Document { text, pages: Some(pages.len()), more: more || reader.stopped })
}
